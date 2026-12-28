pub(crate) mod compositing;
pub(crate) mod masking;
pub(crate) mod planner;
pub(crate) mod text_roi;
pub(crate) mod transition;
pub(crate) mod video_quad;

use crate::gpu::GpuEngine;
use crate::provider::{AssetStore, FrameProvider};
use crate::registry::EffectRegistry;
use crate::text::fonts::FontRegistry;
use crate::vector::cache::VectorCache;
use compositing::{
    draw_item_into_scene, try_composite_composition_cached, try_composite_gpu_image_quad,
    try_composite_gpu_video_quad, try_composite_shape_roi, try_composite_text_roi, GpuAccumState,
};
use planner::{
    bg_is_plain_black, item_needs_gpu_mask, plain_fullframe_video_params,
    plan_benefits_from_gpu_fast_paths, plan_requires_gpu_graph, try_plain_single_video_bypass,
    try_plain_single_video_nv12_bypass,
};
use rona_core::{parse_hex_rgba, BlendMode, RenderPlan, ResolvedContent};
use transition::execute_gpu_transition;

#[allow(clippy::large_enum_variant)]
pub(crate) enum BuiltFrame {
    Scene {
        scene: vello::Scene,
        base_color_rgba: [u8; 4],
    },
    /// 100% GPU-resident composition result in `accum_buf` VRAM (zero mid-frame CPU readbacks).
    GpuAccumulated {
        width: u32,
        height: u32,
    },
    /// Direct raw RGBA fast-path when caller wants RGBA bytes for a single unmodified video.
    PreRenderedRgba(Vec<u8>),
}

fn item_outside_view_rect(item: &rona_core::RenderItem, vx0: f64, vy0: f64, vdw: f64, vdh: f64) -> bool {
    match &item.content {
        ResolvedContent::Effect(_)
        | ResolvedContent::Transition(_)
        | ResolvedContent::Composition { .. }
        | ResolvedContent::Empty => return false,
        ResolvedContent::Text(doc) if doc.path.is_some() => return false,
        _ => {}
    }
    if item.style.warp.as_ref().is_some_and(|w| w.is_valid()) {
        return false;
    }
    let wb = &item.world_bounds;
    if !wb.min_x.is_finite()
        || !wb.min_y.is_finite()
        || !wb.max_x.is_finite()
        || !wb.max_y.is_finite()
    {
        return false;
    }
    let max_stroke = item
        .style
        .strokes
        .iter()
        .map(|s| s.width as f64)
        .fold(0.0_f64, f64::max);
    let mut max_shadow = item
        .style
        .shadows
        .iter()
        .filter(|sh| !sh.inset)
        .map(|sh| {
            sh.blur as f64 * 3.0
                + (sh.offset.x.abs().max(sh.offset.y.abs()) as f64)
                + (sh.spread.abs() as f64)
        })
        .fold(0.0_f64, f64::max);
    let mut text_margin = 0.0_f64;
    if let ResolvedContent::Text(doc) = &item.content {
        let max_span_scale = doc
            .spans
            .iter()
            .map(|sp| sp.scale as f64)
            .fold(1.0_f64, f64::max);
        for sp in &doc.spans {
            if let Some(sh) = &sp.drop_shadow {
                let sm = sh.blur as f64 * 3.0
                    + (sh.offset.x.abs().max(sh.offset.y.abs()) as f64)
                    + (sh.spread.abs() as f64);
                max_shadow = max_shadow.max(sm);
            }
        }
        text_margin = (doc.font_size as f64) * (0.65 + (max_span_scale - 1.0).max(0.0) * 1.5) + 16.0;
    }
    let margin = max_stroke * 2.0 + max_shadow + text_margin + 4.0;
    let ix0 = wb.min_x as f64 - margin;
    let iy0 = wb.min_y as f64 - margin;
    let ix1 = wb.max_x as f64 + margin;
    let iy1 = wb.max_y as f64 + margin;
    ix1 < vx0 || ix0 > vx0 + vdw || iy1 < vy0 || iy0 > vy0 + vdh
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn execute_render_plan<'f>(
    plan: &RenderPlan,
    doc_w: u32,
    doc_h: u32,
    out_w: u32,
    out_h: u32,
    view_rect: Option<[f64; 4]>,
    bg_hex: Option<&str>,
    assets: &AssetStore<'_>,
    mut frames: Option<&mut (dyn FrameProvider + 'f)>,
    engine: &GpuEngine,
    registry: &EffectRegistry,
    fonts: &mut FontRegistry,
    cache: &mut VectorCache,
    allow_rgba_shortcut: bool,
) -> Result<BuiltFrame, String> {
    let dw = doc_w.max(1);
    let dh = doc_h.max(1);
    let w = out_w.max(1);
    let h = out_h.max(1);
    let (vx0, vy0, vdw, vdh, root_tr) = match view_rect {
        Some([x0, y0, vw, vh]) if vw.is_finite() && vh.is_finite() && vw > 1e-3 && vh > 1e-3 => {
            let sx = w as f64 / vw;
            let sy = h as f64 / vh;
            (
                x0,
                y0,
                vw,
                vh,
                Some(vello::kurbo::Affine::scale_non_uniform(sx, sy) * vello::kurbo::Affine::translate((-x0, -y0))),
            )
        }
        _ => (0.0, 0.0, dw as f64, dh as f64, None),
    };
    let sx_scale = (w as f64 / vdw) as f32;
    let sy_scale = (h as f64 / vdh) as f32;

    // Fast path 1: single unmodified full-frame video skips Vello completely (NV12 preferred when GPU-resident)
    if root_tr.is_none() {
        if !allow_rgba_shortcut {
            if let Some((nv12, bt709, tv_range)) =
                try_plain_single_video_nv12_bypass(plan, dw, dh, w, h, bg_hex, &mut frames)
            {
                engine.gpu_accum_upload_nv12(&nv12, w, h, bt709, tv_range)?;
                return Ok(BuiltFrame::GpuAccumulated {
                    width: w,
                    height: h,
                });
            }
        }
        if let Some(rgba) = try_plain_single_video_bypass(plan, dw, dh, w, h, bg_hex, &mut frames) {
            if allow_rgba_shortcut {
                return Ok(BuiltFrame::PreRenderedRgba(
                    std::sync::Arc::try_unwrap(rgba).unwrap_or_else(|a| (*a).clone()),
                ));
            }
            engine.gpu_accum_upload_rgba(&rgba, w, h)?;
            return Ok(BuiltFrame::GpuAccumulated {
                width: w,
                height: h,
            });
        }
    }

    let mut base_color_rgba = bg_hex.and_then(parse_hex_rgba).unwrap_or([0, 0, 0, 0]);

    let opaque_tr_idx = plan.items.iter().rposition(|it| {
        matches!(it.content, ResolvedContent::Transition(_))
            && it.opacity >= 0.996
            && it.style.blend_mode == BlendMode::Normal
    });
    let mut suppressed_transition_targets: Vec<uuid::Uuid> = Vec::new();
    for it in &plan.items {
        if it.opacity > 0.004 {
            if let ResolvedContent::Transition(ref tr) = it.content {
                if let Some(a) = tr.target_a {
                    suppressed_transition_targets.push(a);
                }
                if let Some(b) = tr.target_b {
                    suppressed_transition_targets.push(b);
                }
            }
        }
    }

    let mut gpu_accum_active =
        plan_requires_gpu_graph(plan) || plan_benefits_from_gpu_fast_paths(plan, w, h);
    let mut skipped_base_video_idx: Option<usize> = None;

    // Fast path 2: base-video upload directly to accum_buf so Vello only draws transparent overlays.
    // Allows any `bg_hex` when the base video fully covers the canvas (full-doc mode only).
    if opaque_tr_idx.is_none() && root_tr.is_none() {
        let plain_bg = bg_is_plain_black(plan, bg_hex);
        if let Some((first_idx, first_item)) = plan.items.iter().enumerate().find(|(_, it)| {
            it.opacity > 0.004
                && !matches!(it.content, ResolvedContent::Empty)
        }) {
            if let Some((aid, fit, media_time)) =
                plain_fullframe_video_params(first_item, dw, dh, true)
            {
                let fit_covers = matches!(fit, rona_core::MediaFit::Cover | rona_core::MediaFit::Fill);
                if let Some(fp) = frames.as_deref_mut() {
                    let tex_done = if let Some((tex_view, src_w, src_h)) =
                        fp.sample_video_texture_fit(aid, media_time, w, h, fit)
                    {
                        let src_ar = src_w.max(1) as f32 / src_h.max(1) as f32;
                        let out_ar = w as f32 / h.max(1) as f32;
                        let ar_matches = (src_ar - out_ar).abs() <= 0.015 * out_ar.max(1.0);
                        if plain_bg || fit_covers || ar_matches {
                            engine.gpu_accum_upload_texture(&tex_view, src_w, src_h, w, h, fit)?;
                            base_color_rgba = [0, 0, 0, 0];
                            gpu_accum_active = true;
                            skipped_base_video_idx = Some(first_idx);
                            true
                        } else {
                            false
                        }
                    } else {
                        false
                    };
                    let nv12_done = if tex_done {
                        true
                    } else if (plain_bg || fit_covers) && w.is_multiple_of(4) && h.is_multiple_of(2) {
                        if let Some((nv12, bt709, tv_range)) =
                            fp.sample_video_frame_nv12_fit(aid, media_time, w, h, fit)
                        {
                            if nv12.len() >= (w as usize) * (h as usize) * 3 / 2 {
                                engine.gpu_accum_upload_nv12(&nv12, w, h, bt709, tv_range)?;
                                base_color_rgba = [0, 0, 0, 0];
                                gpu_accum_active = true;
                                skipped_base_video_idx = Some(first_idx);
                                true
                            } else {
                                false
                            }
                        } else {
                            false
                        }
                    } else {
                        false
                    };
                    if !nv12_done && (plain_bg || fit_covers) {
                        if let Some(rgba) = fp.sample_video_frame_fit(aid, media_time, w, h, fit) {
                            if rgba.len() == (w as usize) * (h as usize) * 4 {
                                engine.gpu_accum_upload_rgba(&rgba, w, h)?;
                                base_color_rgba = [0, 0, 0, 0];
                                gpu_accum_active = true;
                                skipped_base_video_idx = Some(first_idx);
                            }
                        }
                    }
                }
            }
        }
    }

    if gpu_accum_active && skipped_base_video_idx.is_none() {
        engine.gpu_accum_begin(w, h, base_color_rgba)?;
        base_color_rgba = [0, 0, 0, 0];
    }

    engine
        .current_frame_time_bits
        .store((plan.time as f32).to_bits(), std::sync::atomic::Ordering::Relaxed);
    let mut scene = vello::Scene::new();
    let mut scene_has_content = false;

    // Determine if trailing overlay items (subtitles, text, shadows, shapes) can be cached in VRAM
    let last_dynamic_idx = plan.items.iter().rposition(|it| {
        it.opacity > 0.004
            && (!it.effects.is_empty()
                || matches!(
                    it.content,
                    ResolvedContent::Video { .. }
                        | ResolvedContent::Transition(_)
                        | ResolvedContent::Effect(_)
                ))
    });
    let overlay_cache_start: Option<usize> = {
        let start = if let Some(tr_i) = opaque_tr_idx {
            Some(tr_i + 1)
        } else if let Some(v_i) = skipped_base_video_idx {
            Some(v_i + 1)
        } else {
            last_dynamic_idx.map(|i| i + 1)
        };
        start.filter(|&s| {
            let tail = &plan.items[s..];
            let mut has_visible = false;
            for it in tail {
                if it.opacity <= 0.004
                    || matches!(it.content, ResolvedContent::Empty)
                {
                    continue;
                }
                has_visible = true;
                if it.style.blend_mode != BlendMode::Normal {
                    return false;
                }
                if !it.effects.is_empty()
                    || matches!(
                        it.content,
                        ResolvedContent::Video { .. }
                            | ResolvedContent::Transition(_)
                            | ResolvedContent::Effect(_)
                    )
                {
                    return false;
                }
            }
            let is_animating_now = tail.iter().any(|it| {
                if it.opacity <= 0.004 {
                    return false;
                }
                match &it.content {
                    ResolvedContent::Text(doc) => doc
                        .spans
                        .iter()
                        .any(|sp| sp.active_progress > 0.001 && sp.active_progress < 0.999),
                    _ => false,
                }
            });
            has_visible && !is_animating_now
        })
    };
    if overlay_cache_start.is_some() && !gpu_accum_active {
        gpu_accum_active = true;
        if skipped_base_video_idx.is_none() {
            engine.gpu_accum_begin(w, h, base_color_rgba)?;
            base_color_rgba = [0, 0, 0, 0];
        }
    }

    let mut capturing_overlay_cache_key: Option<u64> = None;
    let mut skip_static_until: Option<usize> = None;
    let mut save_static_at: Option<(usize, u64)> = None;

    for (idx, item) in plan.items.iter().enumerate() {
        if let Some((split_idx, st_key)) = save_static_at {
            if idx == split_idx {
                if scene_has_content {
                    engine.gpu_accum_composite_vello_scene(&scene, w, h, &[], BlendMode::Normal, 1.0)?;
                    scene.reset();
                    scene_has_content = false;
                }
                engine.gpu_overlay_cache_save_static(st_key, w, h)?;
                save_static_at = None;
            }
        }
        if let Some(ov_start) = overlay_cache_start {
            if idx == ov_start && capturing_overlay_cache_key.is_none() {
                if scene_has_content {
                    engine.gpu_accum_composite_vello_scene(&scene, w, h, &[], BlendMode::Normal, 1.0)?;
                    scene.reset();
                    scene_has_content = false;
                }
                let ov_key = compute_overlay_cache_key(&plan.items[ov_start..], dw, dh, w, h, view_rect);
                if engine.gpu_accum_composite_cached_overlay(ov_key, w, h)? {
                    return Ok(BuiltFrame::GpuAccumulated {
                        width: w,
                        height: h,
                    });
                }
                // Only capture into `overlay_cache_tex` when the exact same overlay stack repeats
                // on consecutive frames (static subtitles/logos). Animated overlays skip capture
                // completely, avoiding 4 full-canvas copies and keeping opaque HW blending active!
                if engine.should_capture_overlay_cache(ov_key, w, h) {
                let mut dyn_split = plan.items.len();
                while dyn_split > ov_start {
                    let prev = &plan.items[dyn_split - 1];
                    if prev.opacity <= 0.004
                        || matches!(
                            prev.content,
                            ResolvedContent::Empty
                        )
                    {
                        dyn_split -= 1;
                        continue;
                    }
                    if matches!(prev.content, ResolvedContent::Text(_)) {
                        dyn_split -= 1;
                    } else {
                        break;
                    }
                }
                let has_static_prefix = dyn_split > ov_start
                    && dyn_split < plan.items.len()
                    && plan.items[ov_start..dyn_split].iter().any(|it| {
                        it.opacity > 0.004
                            && !matches!(
                                it.content,
                                ResolvedContent::Empty
                            )
                    });
                if has_static_prefix {
                    let st_key =
                        compute_overlay_cache_key(&plan.items[ov_start..dyn_split], dw, dh, w, h, view_rect);
                    if engine.gpu_overlay_cache_begin_with_static(st_key, w, h)? {
                        skip_static_until = Some(dyn_split);
                    } else {
                        save_static_at = Some((dyn_split, st_key));
                    }
                } else {
                    engine.gpu_overlay_cache_begin(w, h)?;
                }
                capturing_overlay_cache_key = Some(ov_key);
                }
            }
        }
        if let Some(until) = skip_static_until {
            if idx < until {
                continue;
            }
        }
        if skipped_base_video_idx == Some(idx) {
            continue;
        }
        let op = item.opacity.clamp(0.0, 1.0);
        if op <= 0.004
            || matches!(item.content, ResolvedContent::Empty)
        {
            continue;
        }
        if suppressed_transition_targets.contains(&item.node_id) {
            continue;
        }
        if let Some(tr_i) = opaque_tr_idx {
            if idx < tr_i
                && matches!(item.content, ResolvedContent::Video { .. })
                && !plan.items[idx + 1..tr_i]
                    .iter()
                    .any(|mid| matches!(mid.content, ResolvedContent::Effect(_)))
            {
                continue;
            }
        }

        match &item.content {
            ResolvedContent::Effect(effect) => {
                let cam_scale = (sx_scale * sy_scale).sqrt();
                let ops = registry.resolve_effect_ops(effect, assets, cam_scale, |p| {
                    engine.read_wgsl_file_cached(p)
                });
                if !ops.is_empty() {
                    let mut ga = GpuAccumState {
                        active: &mut gpu_accum_active,
                        base_color_rgba: &mut base_color_rgba,
                        scene_has_content: &mut scene_has_content,
                    };
                    ga.flush_scene(engine, &mut scene, w, h)?;
                    engine.gpu_accum_apply_adjustment(
                        w,
                        h,
                        &ops,
                        item.style.blend_mode,
                        op,
                    )?;
                }
            }
            ResolvedContent::Transition(tr) => {
                let sources = frames.as_deref_mut().and_then(|fp| {
                    fp.sample_transition_sources(tr.target_a, tr.target_b, plan.time, w, h)
                });
                if let Some((in_a, in_b)) = sources {
                    let mut ga = GpuAccumState {
                        active: &mut gpu_accum_active,
                        base_color_rgba: &mut base_color_rgba,
                        scene_has_content: &mut scene_has_content,
                    };
                    ga.flush_scene(engine, &mut scene, w, h)?;
                    let tr_op = registry.resolve_transition(tr, assets, |p| {
                        engine.read_wgsl_file_cached(p)
                    });
                    execute_gpu_transition(
                        in_a,
                        in_b,
                        dw,
                        dh,
                        w,
                        h,
                        &tr_op,
                        tr.progress,
                        &[],
                        item.style.blend_mode,
                        op,
                        assets,
                        &mut frames,
                        engine,
                        registry,
                        fonts,
                        cache,
                    )?;
                }
            }
            _ => {
                let mut item_ops = Vec::new();
                let cam_scale = (sx_scale * sy_scale).sqrt();
                for ef in &item.effects {
                    item_ops.extend(registry.resolve_effect_ops(ef, assets, cam_scale, |p| {
                        engine.read_wgsl_file_cached(p)
                    }));
                }
                if root_tr.is_some() && item_outside_view_rect(item, vx0, vy0, vdw, vdh) {
                    continue;
                }
                let mut ga = GpuAccumState {
                    active: &mut gpu_accum_active,
                    base_color_rgba: &mut base_color_rgba,
                    scene_has_content: &mut scene_has_content,
                };
                if matches!(item.content, ResolvedContent::Video { .. })
                    && item.masks.is_empty()
                    && try_composite_gpu_video_quad(
                        item,
                        dw,
                        w,
                        h,
                        sx_scale,
                        sy_scale,
                        root_tr,
                        assets,
                        &mut frames,
                        engine,
                        fonts,
                        cache,
                        &item_ops,
                        op,
                        &mut scene,
                        &mut ga,
                    )?
                {
                    continue;
                }
                if matches!(item.content, ResolvedContent::Image { .. })
                    && item.masks.is_empty()
                    && try_composite_gpu_image_quad(
                        item,
                        dw,
                        w,
                        h,
                        sx_scale,
                        sy_scale,
                        root_tr,
                        assets,
                        engine,
                        fonts,
                        cache,
                        &item_ops,
                        op,
                        &mut scene,
                        &mut ga,
                    )?
                {
                    continue;
                }
                if !item_ops.is_empty() {
                    ga.flush_scene(engine, &mut scene, w, h)?;
                    let mut iso_item = item.clone();
                    iso_item.style.blend_mode = BlendMode::Normal;
                    let mut item_scene = vello::Scene::new();
                    draw_item_into_scene(
                        &mut item_scene,
                        &iso_item,
                        dw,
                        dh,
                        w,
                        h,
                        sx_scale,
                        sy_scale,
                        root_tr,
                        assets,
                        &mut frames,
                        engine,
                        fonts,
                        cache,
                        1.0,
                        None,
                    );
                    engine.gpu_accum_composite_vello_scene(
                        &item_scene,
                        w,
                        h,
                        &item_ops,
                        item.style.blend_mode,
                        op,
                    )?;
                    continue;
                }
                if *ga.active
                    && matches!(item.content, ResolvedContent::Text(_))
                    && try_composite_text_roi(
                        item,
                        dw,
                        dh,
                        w,
                        h,
                        sx_scale,
                        sy_scale,
                        root_tr,
                        assets,
                        &mut frames,
                        engine,
                        fonts,
                        cache,
                        op,
                        &mut scene,
                        &mut ga,
                    )?
                {
                    continue;
                }
                if *ga.active
                    && matches!(item.content, ResolvedContent::Shape(_))
                    && try_composite_shape_roi(
                        item,
                        dw,
                        dh,
                        w,
                        h,
                        sx_scale,
                        sy_scale,
                        root_tr,
                        assets,
                        &mut frames,
                        engine,
                        fonts,
                        cache,
                        op,
                        &mut scene,
                        &mut ga,
                    )?
                {
                    continue;
                }
                if *ga.active
                    && matches!(item.content, ResolvedContent::Composition { .. })
                    && try_composite_composition_cached(
                        item,
                        dw,
                        dh,
                        w,
                        h,
                        sx_scale,
                        sy_scale,
                        root_tr,
                        assets,
                        &mut frames,
                        engine,
                        fonts,
                        cache,
                        &[],
                        op,
                        &mut scene,
                        &mut ga,
                    )?
                {
                    continue;
                }
                draw_item_into_scene(
                    &mut scene,
                    item,
                    dw,
                    dh,
                    w,
                    h,
                    sx_scale,
                    sy_scale,
                    root_tr,
                    assets,
                    &mut frames,
                    engine,
                    fonts,
                    cache,
                    op,
                    Some(&mut ga),
                );
                if !item_needs_gpu_mask(item) {
                    scene_has_content = true;
                }
            }
        }
    }

    if gpu_accum_active {
        if scene_has_content {
            engine.gpu_accum_composite_vello_scene(&scene, w, h, &[], BlendMode::Normal, 1.0)?;
        }
        if let Some(ov_key) = capturing_overlay_cache_key {
            engine.gpu_overlay_cache_finish_and_composite(ov_key, w, h)?;
        }
        return Ok(BuiltFrame::GpuAccumulated {
            width: w,
            height: h,
        });
    }
    Ok(BuiltFrame::Scene {
        scene,
        base_color_rgba,
    })
}

fn hash_paint_fast<H: std::hash::Hasher>(paint: &rona_core::Paint, hasher: &mut H) {
    use std::hash::Hash;
    match paint {
        rona_core::Paint::Solid(c) => {
            0u8.hash(hasher);
            c.0.hash(hasher);
        }
        rona_core::Paint::LinearGradient { start, end, stops } => {
            1u8.hash(hasher);
            start.x.to_bits().hash(hasher);
            start.y.to_bits().hash(hasher);
            end.x.to_bits().hash(hasher);
            end.y.to_bits().hash(hasher);
            stops.len().hash(hasher);
            for st in stops {
                st.offset.to_bits().hash(hasher);
                st.color.0.hash(hasher);
            }
        }
        rona_core::Paint::RadialGradient {
            center,
            radius,
            focal,
            stops,
        } => {
            2u8.hash(hasher);
            center.x.to_bits().hash(hasher);
            center.y.to_bits().hash(hasher);
            radius.to_bits().hash(hasher);
            focal.is_some().hash(hasher);
            if let Some(f) = focal {
                f.x.to_bits().hash(hasher);
                f.y.to_bits().hash(hasher);
            }
            stops.len().hash(hasher);
            for st in stops {
                st.offset.to_bits().hash(hasher);
                st.color.0.hash(hasher);
            }
        }
        rona_core::Paint::ConicGradient {
            center,
            start_angle_deg,
            stops,
        } => {
            3u8.hash(hasher);
            center.x.to_bits().hash(hasher);
            center.y.to_bits().hash(hasher);
            start_angle_deg.to_bits().hash(hasher);
            stops.len().hash(hasher);
            for st in stops {
                st.offset.to_bits().hash(hasher);
                st.color.0.hash(hasher);
            }
        }
    }
}

fn hash_stroke_fast<H: std::hash::Hasher>(st: &rona_core::ResolvedStroke, hasher: &mut H) {
    use std::hash::Hash;
    hash_paint_fast(&st.paint, hasher);
    st.width.to_bits().hash(hasher);
    (st.line_cap as u8).hash(hasher);
    (st.line_join as u8).hash(hasher);
    st.miter_limit.to_bits().hash(hasher);
    (st.align as u8).hash(hasher);
    st.dash.is_some().hash(hasher);
    if let Some(ref d) = st.dash {
        d.offset.to_bits().hash(hasher);
        d.pattern.len().hash(hasher);
        for p in &d.pattern {
            p.to_bits().hash(hasher);
        }
    }
}

fn hash_shadow_fast<H: std::hash::Hasher>(sh: &rona_core::ResolvedShadow, hasher: &mut H) {
    use std::hash::Hash;
    sh.inset.hash(hasher);
    sh.color.0.hash(hasher);
    sh.offset.x.to_bits().hash(hasher);
    sh.offset.y.to_bits().hash(hasher);
    sh.blur.to_bits().hash(hasher);
    sh.spread.to_bits().hash(hasher);
}

fn hash_text_bg_fast<H: std::hash::Hasher>(
    bg: &rona_core::ResolvedTextBackground,
    hasher: &mut H,
) {
    use std::hash::Hash;
    hash_paint_fast(&bg.paint, hasher);
    bg.padding.x.to_bits().hash(hasher);
    bg.padding.y.to_bits().hash(hasher);
    bg.corner_radius.to_bits().hash(hasher);
    (bg.mode as u8).hash(hasher);
}

fn hash_render_item_fast<H: std::hash::Hasher>(it: &rona_core::RenderItem, hasher: &mut H) {
    use std::hash::Hash;
    it.node_id.hash(hasher);
    it.world_bounds.min_x.to_bits().hash(hasher);
    it.world_bounds.min_y.to_bits().hash(hasher);
    it.world_bounds.max_x.to_bits().hash(hasher);
    it.world_bounds.max_y.to_bits().hash(hasher);
    it.world_pos.x.to_bits().hash(hasher);
    it.world_pos.y.to_bits().hash(hasher);
    it.scale.x.to_bits().hash(hasher);
    it.scale.y.to_bits().hash(hasher);
    it.rotation.to_bits().hash(hasher);
    it.skew.x.to_bits().hash(hasher);
    it.skew.y.to_bits().hash(hasher);
    it.anchor.x.to_bits().hash(hasher);
    it.anchor.y.to_bits().hash(hasher);
    it.opacity.to_bits().hash(hasher);
    (it.style.blend_mode as u8).hash(hasher);
    it.masks.len().hash(hasher);
    for m in &it.masks {
        (m.kind as u8).hash(hasher);
        (m.mode as u8).hash(hasher);
        m.feather.to_bits().hash(hasher);
        m.keep_mask_visible.hash(hasher);
        hash_render_item_fast(&m.item, hasher);
    }
    hash_item_local_content(it, hasher);
}

/// Transform- and opacity-invariant binary hash of a `RenderItem`'s local visual content & style.
/// Used by the per-node VRAM layer cache so slide/scale/rotate/fade animations hit 100% cache.
pub(crate) fn hash_item_local_content<H: std::hash::Hasher>(
    it: &rona_core::RenderItem,
    hasher: &mut H,
) {
    use std::hash::Hash;
    it.local_bounds.min_x.to_bits().hash(hasher);
    it.local_bounds.min_y.to_bits().hash(hasher);
    it.local_bounds.max_x.to_bits().hash(hasher);
    it.local_bounds.max_y.to_bits().hash(hasher);

    let s = &it.style;
    s.opacity.to_bits().hash(hasher);
    s.clip_content.hash(hasher);
    for r in s.corners.radius {
        r.to_bits().hash(hasher);
    }
    s.corners.smoothing.to_bits().hash(hasher);
    if let Some(c) = s.crop {
        1u8.hash(hasher);
        c.left.to_bits().hash(hasher);
        c.right.to_bits().hash(hasher);
        c.top.to_bits().hash(hasher);
        c.bottom.to_bits().hash(hasher);
    } else {
        0u8.hash(hasher);
    }
    if let Some(ref w) = s.warp {
        1u8.hash(hasher);
        w.cols.hash(hasher);
        w.rows.hash(hasher);
        w.intensity.to_bits().hash(hasher);
        w.points.len().hash(hasher);
        for p in &w.points {
            p.x.to_bits().hash(hasher);
            p.y.to_bits().hash(hasher);
        }
    } else {
        0u8.hash(hasher);
    }
    s.fills.len().hash(hasher);
    for f in &s.fills {
        hash_paint_fast(f, hasher);
    }
    s.strokes.len().hash(hasher);
    for st in &s.strokes {
        hash_stroke_fast(st, hasher);
    }
    s.shadows.len().hash(hasher);
    for sh in &s.shadows {
        hash_shadow_fast(sh, hasher);
    }

    match &it.content {
        ResolvedContent::Empty => 0u8.hash(hasher),
        ResolvedContent::Shape(geom) => {
            1u8.hash(hasher);
            match geom {
                rona_core::ResolvedShapeGeometry::Rect => 0u8.hash(hasher),
                rona_core::ResolvedShapeGeometry::Ellipse => 1u8.hash(hasher),
                rona_core::ResolvedShapeGeometry::Polygon {
                    sides,
                    inner_radius,
                    corner_rounding,
                } => {
                    2u8.hash(hasher);
                    sides.hash(hasher);
                    inner_radius.map(f32::to_bits).hash(hasher);
                    corner_rounding.to_bits().hash(hasher);
                }
                rona_core::ResolvedShapeGeometry::Line { from, to } => {
                    3u8.hash(hasher);
                    from.x.to_bits().hash(hasher);
                    from.y.to_bits().hash(hasher);
                    to.x.to_bits().hash(hasher);
                    to.y.to_bits().hash(hasher);
                }
                rona_core::ResolvedShapeGeometry::Path {
                    d,
                    view_box,
                    trim_start,
                    trim_end,
                    trim_offset,
                    fill_rule,
                    network,
                } => {
                    4u8.hash(hasher);
                    d.hash(hasher);
                    if let Some(vb) = view_box {
                        1u8.hash(hasher);
                        for v in vb {
                            v.to_bits().hash(hasher);
                        }
                    } else {
                        0u8.hash(hasher);
                    }
                    trim_start.to_bits().hash(hasher);
                    trim_end.to_bits().hash(hasher);
                    trim_offset.to_bits().hash(hasher);
                    (*fill_rule as u8).hash(hasher);
                    if let Some(net) = network {
                        1u8.hash(hasher);
                        net.vertices.len().hash(hasher);
                        for v in &net.vertices {
                            v.x.to_bits().hash(hasher);
                            v.y.to_bits().hash(hasher);
                            v.corner_radius.to_bits().hash(hasher);
                            (v.mirroring as u8).hash(hasher);
                        }
                        net.segments.len().hash(hasher);
                        for sg in &net.segments {
                            sg.start.hash(hasher);
                            sg.end.hash(hasher);
                            sg.tangent_start.x.to_bits().hash(hasher);
                            sg.tangent_start.y.to_bits().hash(hasher);
                            sg.tangent_end.x.to_bits().hash(hasher);
                            sg.tangent_end.y.to_bits().hash(hasher);
                        }
                        net.regions.len().hash(hasher);
                        for rg in &net.regions {
                            rg.filled.hash(hasher);
                            (rg.fill_rule as u8).hash(hasher);
                            rg.loops.hash(hasher);
                        }
                        net.width_profile.len().hash(hasher);
                        for wp in &net.width_profile {
                            wp.seg_index.hash(hasher);
                            wp.t.to_bits().hash(hasher);
                            wp.left_width.to_bits().hash(hasher);
                            wp.right_width.to_bits().hash(hasher);
                        }
                    } else {
                        0u8.hash(hasher);
                    }
                }
            }
        }
        ResolvedContent::Text(doc) => {
            2u8.hash(hasher);
            doc.font_family.hash(hasher);
            doc.font_size.to_bits().hash(hasher);
            doc.font_weight.hash(hasher);
            doc.italic.hash(hasher);
            (doc.align as u8).hash(hasher);
            (doc.vertical_align as u8).hash(hasher);
            doc.line_height.to_bits().hash(hasher);
            doc.letter_spacing.to_bits().hash(hasher);
            doc.max_width.map(f32::to_bits).hash(hasher);
            doc.max_height.map(f32::to_bits).hash(hasher);
            (doc.overflow as u8).hash(hasher);
            doc.text_reveal.to_bits().hash(hasher);
            hash_paint_fast(&doc.fill, hasher);
            doc.stroke.is_some().hash(hasher);
            if let Some(ref st) = doc.stroke {
                hash_stroke_fast(st, hasher);
            }
            doc.background.is_some().hash(hasher);
            if let Some(ref bg) = doc.background {
                hash_text_bg_fast(bg, hasher);
            }
            doc.path.is_some().hash(hasher);
            if let Some(ref p) = doc.path {
                p.d.hash(hasher);
                p.start_offset.to_bits().hash(hasher);
                p.baseline_offset.to_bits().hash(hasher);
                (p.align as u8).hash(hasher);
                (p.side as u8).hash(hasher);
                (p.effect as u8).hash(hasher);
                p.fit_to_path.hash(hasher);
                p.flip.hash(hasher);
            }
            doc.spans.len().hash(hasher);
            for sp in &doc.spans {
                sp.text.hash(hasher);
                sp.font_family.hash(hasher);
                sp.font_size.to_bits().hash(hasher);
                sp.font_weight.hash(hasher);
                sp.italic.hash(hasher);
                sp.underline.hash(hasher);
                sp.strikethrough.hash(hasher);
                sp.opacity.to_bits().hash(hasher);
                sp.scale.to_bits().hash(hasher);
                sp.rotation.to_bits().hash(hasher);
                sp.offset.x.to_bits().hash(hasher);
                sp.offset.y.to_bits().hash(hasher);
                sp.active_progress.to_bits().hash(hasher);
                hash_paint_fast(&sp.fill, hasher);
                sp.stroke.is_some().hash(hasher);
                if let Some(ref st) = sp.stroke {
                    hash_stroke_fast(st, hasher);
                }
                sp.background.is_some().hash(hasher);
                if let Some(ref bg) = sp.background {
                    hash_text_bg_fast(bg, hasher);
                }
                sp.highlight.is_some().hash(hasher);
                if let Some(ref hl) = sp.highlight {
                    hash_paint_fast(hl, hasher);
                }
                sp.drop_shadow.is_some().hash(hasher);
                if let Some(ref sh) = sp.drop_shadow {
                    hash_shadow_fast(sh, hasher);
                }
            }
        }
        ResolvedContent::Image {
            asset_id,
            src,
            fit,
            focal,
        } => {
            3u8.hash(hasher);
            asset_id.hash(hasher);
            src.hash(hasher);
            (*fit as u8).hash(hasher);
            focal.x.to_bits().hash(hasher);
            focal.y.to_bits().hash(hasher);
        }
        ResolvedContent::Video {
            asset_id,
            src,
            fit,
            media_time,
            ..
        } => {
            4u8.hash(hasher);
            asset_id.hash(hasher);
            src.hash(hasher);
            (*fit as u8).hash(hasher);
            media_time.to_bits().hash(hasher);
        }
        ResolvedContent::Composition {
            element_id,
            source_width,
            source_height,
            plan,
        } => {
            5u8.hash(hasher);
            element_id.hash(hasher);
            source_width.hash(hasher);
            source_height.hash(hasher);
            plan.time.to_bits().hash(hasher);
            plan.items.len().hash(hasher);
            for sub in &plan.items {
                hash_render_item_fast(sub, hasher);
            }
        }
        ResolvedContent::Effect(_) => 6u8.hash(hasher),
        ResolvedContent::Transition(_) => 7u8.hash(hasher),
    }
}

fn compute_overlay_cache_key(
    items: &[rona_core::RenderItem],
    dw: u32,
    dh: u32,
    w: u32,
    h: u32,
    view_rect: Option<[f64; 4]>,
) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    dw.hash(&mut hasher);
    dh.hash(&mut hasher);
    w.hash(&mut hasher);
    h.hash(&mut hasher);
    if let Some(vr) = view_rect {
        1u8.hash(&mut hasher);
        for v in vr {
            v.to_bits().hash(&mut hasher);
        }
    } else {
        0u8.hash(&mut hasher);
    }
    for it in items {
        if it.opacity <= 0.004
            || matches!(it.content, ResolvedContent::Empty)
        {
            continue;
        }
        hash_render_item_fast(it, &mut hasher);
    }
    hasher.finish()
}

/// Attempts a 0-submit (direct NV12 passthrough) or 1-submit fused GPU export when the frame is
/// an unmodified full-frame NV12 video with either zero overlays or a cached VRAM overlay hit.
#[allow(clippy::too_many_arguments)]
pub(crate) fn try_fused_nv12_export<'f>(
    slot: usize,
    plan: &RenderPlan,
    dw: u32,
    dh: u32,
    w: u32,
    h: u32,
    bg_hex: Option<&str>,
    frames: &mut Option<&mut (dyn FrameProvider + 'f)>,
    engine: &GpuEngine,
    format: crate::target::ExportFormat,
) -> Result<Option<crate::target::AsyncExportTicket>, String> {
    if !w.is_multiple_of(4) || !h.is_multiple_of(2) {
        return Ok(None);
    }
    if let Some((nv12, src_bt709, src_tv_range)) =
        try_plain_single_video_nv12_bypass(plan, dw, dh, w, h, bg_hex, frames)
    {
        if let crate::target::ExportFormat::Nv12 { bt709 } = format {
            if src_bt709 == bt709 && src_tv_range {
                let byte_len = (w as u64) * (h as u64) * 3 / 2;
                return Ok(Some(crate::target::AsyncExportTicket {
                    slot: slot % 3,
                    format,
                    byte_len,
                    unpadded_bpr: w * 4,
                    padded_bpr: w * 4,
                    height: h,
                    submission_index: None,
                    rx: None,
                    pre_encoded: Some(nv12),
                    readback_buf: None,
                }));
            }
        }
        return engine
            .submit_export_nv12_fused_cached_overlay(
                slot,
                &nv12,
                src_bt709,
                src_tv_range,
                None,
                w,
                h,
                format,
            )
            .map(Some);
    }

    let Some((first_idx, first_item)) = plan.items.iter().enumerate().find(|(_, it)| {
        it.opacity > 0.004
            && !matches!(it.content, ResolvedContent::Empty)
    }) else {
        return Ok(None);
    };
    let Some((aid, fit, media_time)) = plain_fullframe_video_params(first_item, dw, dh, true) else {
        return Ok(None);
    };
    if !bg_is_plain_black(plan, bg_hex) && !matches!(fit, rona_core::MediaFit::Cover | rona_core::MediaFit::Fill) {
        return Ok(None);
    }
    let tail = &plan.items[first_idx + 1..];
    let mut has_visible = false;
    for it in tail {
        if it.opacity <= 0.004
            || matches!(it.content, ResolvedContent::Empty)
        {
            continue;
        }
        has_visible = true;
        if it.style.blend_mode != BlendMode::Normal
            || !it.effects.is_empty()
            || matches!(
                it.content,
                ResolvedContent::Video { .. }
                    | ResolvedContent::Transition(_)
                    | ResolvedContent::Effect(_)
            )
        {
            return Ok(None);
        }
    }
    if !has_visible {
        return Ok(None);
    }
    let ov_key = compute_overlay_cache_key(tail, dw, dh, w, h, None);
    if !engine.has_cached_overlay(ov_key, w, h) {
        return Ok(None);
    }
    let Some(fp) = frames.as_deref_mut() else {
        return Ok(None);
    };
    let Some((nv12, src_bt709, src_tv_range)) =
        fp.sample_video_frame_nv12_fit(aid, media_time, w, h, fit)
    else {
        return Ok(None);
    };
    if nv12.len() < (w as usize) * (h as usize) * 3 / 2 {
        return Ok(None);
    }
    engine
        .submit_export_nv12_fused_cached_overlay(
            slot,
            &nv12,
            src_bt709,
            src_tv_range,
            Some(ov_key),
            w,
            h,
            format,
        )
        .map(Some)
}
