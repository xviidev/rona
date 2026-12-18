pub(crate) mod compositing;
pub(crate) mod planner;
pub(crate) mod transition;

use crate::gpu::GpuEngine;
use crate::provider::{AssetStore, FrameProvider};
use crate::text::fonts::FontRegistry;
use crate::vector::cache::VectorCache;
use compositing::{
    composite_gpu_masked_item, draw_item_into_scene, render_canvas_background,
    try_composite_gpu_video_quad, try_composite_text_roi, GpuAccumState,
};
use planner::{
    bg_is_plain_black, item_needs_gpu_mask, plain_fullframe_video_params, plan_requires_gpu_graph,
    try_plain_single_video_bypass, try_plain_single_video_nv12_bypass,
};
use rona_core::{parse_hex_rgba, BlendMode, RenderPlan, ResolvedNodeBody};
use transition::execute_gpu_transition;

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

#[allow(clippy::too_many_arguments)]
pub(crate) fn execute_render_plan<'f>(
    plan: &RenderPlan,
    doc_w: u32,
    doc_h: u32,
    out_w: u32,
    out_h: u32,
    bg_hex: Option<&str>,
    assets: &AssetStore<'_>,
    mut frames: Option<&mut (dyn FrameProvider + 'f)>,
    engine: &GpuEngine,
    fonts: &mut FontRegistry,
    cache: &mut VectorCache,
    allow_rgba_shortcut: bool,
) -> Result<BuiltFrame, String> {
    let dw = doc_w.max(1);
    let dh = doc_h.max(1);
    let w = out_w.max(1);
    let h = out_h.max(1);
    let sx_scale = w as f32 / dw as f32;
    let sy_scale = h as f32 / dh as f32;

    // Fast path 1: single unmodified full-frame video skips Vello completely (NV12 preferred when GPU-resident)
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

    let mut base_color_rgba = bg_hex.and_then(parse_hex_rgba).unwrap_or([0, 0, 0, 0]);

    let opaque_tr_idx = plan.items.iter().rposition(|it| {
        matches!(it.body, ResolvedNodeBody::Transition { .. })
            && it.opacity >= 0.996
            && it.style.blend_mode == BlendMode::Normal
            && it.filters.is_empty()
    });

    let mut gpu_accum_active = plan_requires_gpu_graph(plan);
    let mut skipped_base_video_idx: Option<usize> = None;

    // Fast path 2: base-video upload directly to accum_buf so Vello only draws transparent overlays
    if opaque_tr_idx.is_none() && bg_is_plain_black(plan, bg_hex) {
        if let Some((first_idx, first_item)) = plan
            .items
            .iter()
            .enumerate()
            .find(|(_, it)| it.opacity > 0.004 && !matches!(it.body, ResolvedNodeBody::Empty))
        {
            if let Some((aid, fit, media_time)) =
                plain_fullframe_video_params(first_item, dw, dh, true, true)
            {
                if let Some(fp) = frames.as_deref_mut() {
                    let tex_done = if first_item.filters.is_empty() {
                        if let Some((tex_view, src_w, src_h)) =
                            fp.sample_video_texture_fit(aid, media_time, w, h, fit)
                        {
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
                    } else if w % 4 == 0 && h % 2 == 0 {
                        if let Some((nv12, bt709, tv_range)) =
                            fp.sample_video_frame_nv12_fit(aid, media_time, w, h, fit)
                        {
                            if nv12.len() >= (w as usize) * (h as usize) * 3 / 2 {
                                if first_item.filters.is_empty() {
                                    engine.gpu_accum_upload_nv12(&nv12, w, h, bt709, tv_range)?;
                                } else {
                                    engine.gpu_accum_upload_filtered_nv12(
                                        &nv12,
                                        w,
                                        h,
                                        bt709,
                                        tv_range,
                                        &first_item.filters,
                                        true,
                                        first_item.style.blend_mode,
                                        first_item.opacity.clamp(0.0, 1.0),
                                    )?;
                                }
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
                    if !nv12_done {
                        if let Some(rgba) = fp.sample_video_frame_fit(aid, media_time, w, h, fit) {
                            if rgba.len() == (w as usize) * (h as usize) * 4 {
                                if first_item.filters.is_empty() {
                                    engine.gpu_accum_upload_rgba(&rgba, w, h)?;
                                } else {
                                    engine.gpu_accum_upload_filtered_rgba(
                                        &rgba,
                                        w,
                                        h,
                                        &first_item.filters,
                                        true,
                                        first_item.style.blend_mode,
                                        first_item.opacity.clamp(0.0, 1.0),
                                    )?;
                                }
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

    engine.current_frame_time_bits.store((plan.time as f32).to_bits(), std::sync::atomic::Ordering::Relaxed);
    let mut scene = vello::Scene::new();
    let mut scene_has_content = false;

    if bg_hex.is_none() && skipped_base_video_idx.is_none() {
        if let Some(ref bg) = plan.background {
            let mut ga = GpuAccumState {
                active: &mut gpu_accum_active,
                base_color_rgba: &mut base_color_rgba,
                scene_has_content: &mut scene_has_content,
            };
            render_canvas_background(
                &mut scene,
                engine,
                bg,
                plan,
                dw,
                dh,
                w,
                h,
                sx_scale,
                sy_scale,
                assets,
                &mut frames,
                fonts,
                cache,
                Some(&mut ga),
            )?;
        }
    }

    // Determine if trailing overlay items (logo ComponentRef, subtitles, text, shadows, shapes)
    // can be cached in VRAM (`overlay_cache_buf`) so static/semi-static overlays skip Vello + blur
    // on 95%+ of frames with 100% bit-exact Porter-Duff Normal compositing.
    let last_dynamic_idx = plan.items.iter().rposition(|it| {
        it.opacity > 0.004
            && matches!(
                it.body,
                ResolvedNodeBody::Video { .. }
                    | ResolvedNodeBody::Transition { .. }
                    | ResolvedNodeBody::Adjustment
                    | ResolvedNodeBody::ShaderEffect { .. }
            )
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
                if it.opacity <= 0.004 || matches!(it.body, ResolvedNodeBody::Empty) {
                    continue;
                }
                has_visible = true;
                if it.style.blend_mode != BlendMode::Normal {
                    return false;
                }
                if matches!(
                    it.body,
                    ResolvedNodeBody::Video { .. }
                        | ResolvedNodeBody::Transition { .. }
                        | ResolvedNodeBody::Adjustment
                        | ResolvedNodeBody::ShaderEffect { .. }
                ) {
                    return false;
                }
                if it.filters.iter().any(|f| {
                    matches!(f, rona_core::FilterEffect::Noise { .. } | rona_core::FilterEffect::Shader { .. })
                }) {
                    return false;
                }
            }
            // Jangan tangkap ke overlay_cache saat overlay sendiri sedang beranimasi frame-by-frame
            // (hemat 2x queue.submit + 33MB copy VRAM per frame animasi!)
            let is_animating_now = tail.iter().any(|it| {
                if it.opacity <= 0.004 {
                    return false;
                }
                match &it.body {
                    ResolvedNodeBody::ComponentRef { target_id, .. } => assets
                        .find_element(*target_id)
                        .is_some_and(|el| rona_tree_is_animating_at(&el.root, it.local_time, it.duration)),
                    ResolvedNodeBody::Text(doc) => doc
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
                let ov_key = compute_overlay_cache_key(&plan.items[ov_start..], dw, dh, w, h, assets);
                if engine.gpu_accum_composite_cached_overlay(ov_key, w, h)? {
                    return Ok(BuiltFrame::GpuAccumulated {
                        width: w,
                        height: h,
                    });
                }
                // Pisahkan prefix overlay statis (mis. logo CaseFlip + shadow) dari trailing Text/subtitle yang sering berubah
                let mut dyn_split = plan.items.len();
                while dyn_split > ov_start {
                    let prev = &plan.items[dyn_split - 1];
                    if prev.opacity <= 0.004 || matches!(prev.body, ResolvedNodeBody::Empty) {
                        dyn_split -= 1;
                        continue;
                    }
                    if matches!(prev.body, ResolvedNodeBody::Text(_)) {
                        dyn_split -= 1;
                    } else {
                        break;
                    }
                }
                let has_static_prefix = dyn_split > ov_start
                    && dyn_split < plan.items.len()
                    && plan.items[ov_start..dyn_split]
                        .iter()
                        .any(|it| it.opacity > 0.004 && !matches!(it.body, ResolvedNodeBody::Empty));
                if has_static_prefix {
                    let st_key = compute_overlay_cache_key(
                        &plan.items[ov_start..dyn_split],
                        dw,
                        dh,
                        w,
                        h,
                        assets,
                    );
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
        if let Some(until) = skip_static_until {
            if idx < until {
                continue;
            }
        }
        if skipped_base_video_idx == Some(idx) {
            continue;
        }
        let op = item.opacity.clamp(0.0, 1.0);
        if op <= 0.004 || matches!(item.body, ResolvedNodeBody::Empty) {
            continue;
        }
        if let Some(tr_i) = opaque_tr_idx {
            if idx < tr_i
                && matches!(item.body, ResolvedNodeBody::Video { .. })
                && !plan.items[idx + 1..tr_i].iter().any(|mid| {
                    matches!(
                        mid.body,
                        ResolvedNodeBody::ShaderEffect { .. } | ResolvedNodeBody::Adjustment
                    )
                })
            {
                continue;
            }
        }

        match &item.body {
            ResolvedNodeBody::Adjustment if !item.filters.is_empty() => {
                let mut ga = GpuAccumState {
                    active: &mut gpu_accum_active,
                    base_color_rgba: &mut base_color_rgba,
                    scene_has_content: &mut scene_has_content,
                };
                ga.flush_scene(engine, &mut scene, w, h)?;
                engine.gpu_accum_apply_adjustment(
                    w,
                    h,
                    &item.filters,
                    item.style.blend_mode,
                    op,
                )?;
            }
            ResolvedNodeBody::Adjustment => {}
            ResolvedNodeBody::ShaderEffect {
                source,
                mix,
                uniforms,
                ..
            } if *mix > 0.004 => {
                let wgsl_src = source.inline_code().map(ToOwned::to_owned).or_else(|| {
                    source.file_path().and_then(|p| {
                        assets
                            .bundled_asset(p)
                            .and_then(|b| std::str::from_utf8(b).ok())
                            .map(ToOwned::to_owned)
                            .or_else(|| engine.read_wgsl_file_cached(p))
                    })
                });
                if let Some(src) = wgsl_src.as_deref() {
                    let mut extra = [0.0_f32; 16];
                    let mut keys: Vec<&String> = uniforms.keys().collect();
                    keys.sort();
                    let mut eidx = 0usize;
                    for k in keys {
                        if eidx >= 16 {
                            break;
                        }
                        match uniforms.get(k) {
                            Some(rona_core::ShaderUniform::Float(v)) => {
                                extra[eidx] = *v;
                                eidx += 1;
                            }
                            Some(rona_core::ShaderUniform::Vec2(v)) if eidx + 2 <= 16 => {
                                extra[eidx] = v[0];
                                extra[eidx + 1] = v[1];
                                eidx += 2;
                            }
                            Some(rona_core::ShaderUniform::Vec3(v)) if eidx + 3 <= 16 => {
                                extra[eidx..eidx + 3].copy_from_slice(v);
                                eidx += 3;
                            }
                            Some(rona_core::ShaderUniform::Vec4(v)) if eidx + 4 <= 16 => {
                                extra[eidx..eidx + 4].copy_from_slice(v);
                                eidx += 4;
                            }
                            Some(rona_core::ShaderUniform::Color(hex)) if eidx + 4 <= 16 => {
                                if let Some([r, g, b, a]) = parse_hex_rgba(hex) {
                                    extra[eidx] = r as f32 / 255.0;
                                    extra[eidx + 1] = g as f32 / 255.0;
                                    extra[eidx + 2] = b as f32 / 255.0;
                                    extra[eidx + 3] = a as f32 / 255.0;
                                    eidx += 4;
                                }
                            }
                            _ => {}
                        }
                    }
                    let mut ga = GpuAccumState {
                        active: &mut gpu_accum_active,
                        base_color_rgba: &mut base_color_rgba,
                        scene_has_content: &mut scene_has_content,
                    };
                    ga.flush_scene(engine, &mut scene, w, h)?;
                    engine.gpu_accum_apply_shader_effect(
                        w,
                        h,
                        src,
                        plan.time as f32,
                        *mix * op,
                        &extra,
                    )?;
                }
            }
            ResolvedNodeBody::Transition {
                kind,
                progress,
                direction_deg,
                target_a,
                target_b,
                custom_wgsl,
                ..
            } => {
                let sources = frames.as_deref_mut().and_then(|fp| {
                    fp.sample_transition_sources(*target_a, *target_b, plan.time, w, h)
                });
                if let Some((in_a, in_b)) = sources {
                    let mut ga = GpuAccumState {
                        active: &mut gpu_accum_active,
                        base_color_rgba: &mut base_color_rgba,
                        scene_has_content: &mut scene_has_content,
                    };
                    ga.flush_scene(engine, &mut scene, w, h)?;
                    execute_gpu_transition(
                        in_a,
                        in_b,
                        dw,
                        dh,
                        w,
                        h,
                        *kind,
                        *progress,
                        *direction_deg,
                        custom_wgsl.as_deref(),
                        &item.filters,
                        item.style.blend_mode,
                        op,
                        assets,
                        &mut frames,
                        engine,
                        fonts,
                        cache,
                    )?;
                }
            }
            _ => {
                if !item.filters.is_empty() {
                    let mut ga = GpuAccumState {
                        active: &mut gpu_accum_active,
                        base_color_rgba: &mut base_color_rgba,
                        scene_has_content: &mut scene_has_content,
                    };
                    ga.flush_scene(engine, &mut scene, w, h)?;

                    // Direct-GPU path for filtered video: full-frame NV12 -> VideoQuad GPU -> RGBA fallback
                    let mut uploaded_direct = false;
                    if let Some((aid, fit, media_time)) =
                        plain_fullframe_video_params(item, dw, dh, true, false)
                    {
                        if let Some(fp) = frames.as_deref_mut() {
                            if w % 4 == 0 && h % 2 == 0 {
                                if let Some((nv12, bt709, tv_range)) =
                                    fp.sample_video_frame_nv12_fit(aid, media_time, w, h, fit)
                                {
                                    if nv12.len() >= (w as usize) * (h as usize) * 3 / 2 {
                                        engine.gpu_accum_upload_filtered_nv12(
                                            &nv12,
                                            w,
                                            h,
                                            bt709,
                                            tv_range,
                                            &item.filters,
                                            false,
                                            item.style.blend_mode,
                                            op,
                                        )?;
                                        uploaded_direct = true;
                                    }
                                }
                            }
                            if !uploaded_direct {
                                if let Some(rgba) =
                                    fp.sample_video_frame_fit(aid, media_time, w, h, fit)
                                {
                                    if rgba.len() == (w as usize) * (h as usize) * 4 {
                                        engine.gpu_accum_upload_filtered_rgba(
                                            &rgba,
                                            w,
                                            h,
                                            &item.filters,
                                            false,
                                            item.style.blend_mode,
                                            op,
                                        )?;
                                        uploaded_direct = true;
                                    }
                                }
                            }
                        }
                    }
                    if !uploaded_direct && item.masks.is_empty() {
                        uploaded_direct = try_composite_gpu_video_quad(
                            item,
                            dw,
                            w,
                            h,
                            sx_scale,
                            sy_scale,
                            None,
                            assets,
                            &mut frames,
                            engine,
                            fonts,
                            cache,
                            &item.filters,
                            op,
                            &mut scene,
                            &mut ga,
                        )?;
                    }

                    if !uploaded_direct {
                        if item_needs_gpu_mask(item) {
                            composite_gpu_masked_item(
                                item,
                                dw,
                                dh,
                                w,
                                h,
                                sx_scale,
                                sy_scale,
                                None,
                                assets,
                                &mut frames,
                                engine,
                                fonts,
                                cache,
                                &item.filters,
                                op,
                            )?;
                        } else {
                            let mut sub_scene = vello::Scene::new();
                            draw_item_into_scene(
                                &mut sub_scene,
                                item,
                                dw,
                                dh,
                                w,
                                h,
                                sx_scale,
                                sy_scale,
                                None,
                                assets,
                                &mut frames,
                                engine,
                                fonts,
                                cache,
                                1.0,
                                None,
                            );
                            engine.gpu_accum_composite_vello_scene(
                                &sub_scene,
                                w,
                                h,
                                &item.filters,
                                item.style.blend_mode,
                                op,
                            )?;
                        }
                    }
                } else {
                    let is_comp = matches!(item.body, ResolvedNodeBody::ComponentRef { .. });
                    let mut ga = GpuAccumState {
                        active: &mut gpu_accum_active,
                        base_color_rgba: &mut base_color_rgba,
                        scene_has_content: &mut scene_has_content,
                    };
                    if matches!(item.body, ResolvedNodeBody::Video { .. })
                        && item.masks.is_empty()
                        && try_composite_gpu_video_quad(
                            item,
                            dw,
                            w,
                            h,
                            sx_scale,
                            sy_scale,
                            None,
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
                    if *ga.active
                        && capturing_overlay_cache_key.is_none()
                        && matches!(item.body, ResolvedNodeBody::Text(_))
                        && try_composite_text_roi(
                            item,
                            dw,
                            dh,
                            w,
                            h,
                            sx_scale,
                            sy_scale,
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
                    draw_item_into_scene(
                        &mut scene,
                        item,
                        dw,
                        dh,
                        w,
                        h,
                        sx_scale,
                        sy_scale,
                        None,
                        assets,
                        &mut frames,
                        engine,
                        fonts,
                        cache,
                        op,
                        Some(&mut ga),
                    );
                    if !is_comp && !item_needs_gpu_mask(item) {
                        scene_has_content = true;
                    }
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

struct OverlayDebugHasher<'a>(&'a mut std::collections::hash_map::DefaultHasher);
impl std::fmt::Write for OverlayDebugHasher<'_> {
    fn write_str(&mut self, s: &str) -> std::fmt::Result {
        std::hash::Hasher::write(self.0, s.as_bytes());
        Ok(())
    }
}

fn rona_tree_is_animating_at(node: &rona_core::Rona, local_t: f64, dur: f64) -> bool {
    if node
        .anim
        .presets.active
        .iter()
        .any(|p| p.kind != rona_core::MotionPresetKind::None)
    {
        return true;
    }
    if node.anim.presets.enter.iter().any(|p| {
        p.kind != rona_core::MotionPresetKind::None && local_t <= p.delay + p.duration + 0.05
    }) {
        return true;
    }
    if node.anim.presets.exit.iter().any(|p| {
        p.kind != rona_core::MotionPresetKind::None && local_t >= (dur - p.duration - 0.05).max(0.0)
    }) {
        return true;
    }
    if !node.anim.keyframes.is_empty() {
        if node.anim.looping.mode != rona_core::LoopMode::Clamp {
            return true;
        }
        let min_t = node
            .anim
            .keyframes
            .iter()
            .map(|k| k.time)
            .fold(f64::INFINITY, f64::min);
        let max_t = node
            .anim
            .keyframes
            .iter()
            .map(|k| k.time)
            .fold(f64::NEG_INFINITY, f64::max);
        if local_t >= min_t - 0.05 && local_t <= max_t + 0.05 {
            return true;
        }
    }
    if let rona_core::RonaBody::Text(ref doc) = node.body {
        if doc.spans.iter().any(|s| s.timing.is_some()) {
            return true;
        }
    }
    node.children.iter().any(|c| {
        if c.timing.start > 0.001 && (local_t - c.timing.start).abs() <= 0.1 {
            return true;
        }
        if let Some(cd) = c.timing.duration {
            if (local_t - (c.timing.start + cd)).abs() <= 0.1 {
                return true;
            }
        }
        let child_t = (local_t - c.timing.start).max(0.0);
        let child_dur = c.timing.duration.unwrap_or(dur);
        rona_tree_is_animating_at(c, child_t, child_dur)
    })
}

fn compute_overlay_cache_key(
    items: &[rona_core::RenderItem],
    dw: u32,
    dh: u32,
    w: u32,
    h: u32,
    assets: &AssetStore<'_>,
) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    dw.hash(&mut hasher);
    dh.hash(&mut hasher);
    w.hash(&mut hasher);
    h.hash(&mut hasher);
    for it in items {
        if it.opacity <= 0.004 || matches!(it.body, ResolvedNodeBody::Empty) {
            continue;
        }
        use std::fmt::Write as _;
        it.node_id.hash(&mut hasher);
        it.world_x.to_bits().hash(&mut hasher);
        it.world_y.to_bits().hash(&mut hasher);
        it.scale_x.to_bits().hash(&mut hasher);
        it.scale_y.to_bits().hash(&mut hasher);
        it.rotation_deg.to_bits().hash(&mut hasher);
        it.skew_x.to_bits().hash(&mut hasher);
        it.skew_y.to_bits().hash(&mut hasher);
        it.anchor_x.to_bits().hash(&mut hasher);
        it.anchor_y.to_bits().hash(&mut hasher);
        it.opacity.to_bits().hash(&mut hasher);
        let mut dw_h = OverlayDebugHasher(&mut hasher);
        let _ = write!(dw_h, "{:?}|{:?}|{:?}|{:?}", &it.style, &it.filters, &it.masks, &it.body);
        if let ResolvedNodeBody::ComponentRef { target_id, .. } = &it.body {
            let is_animated = assets
                .find_element(*target_id)
                .map(|el| rona_tree_is_animating_at(&el.root, it.local_time, it.duration))
                .unwrap_or(true);
            if is_animated {
                (it.local_time * 1000.0).round().to_bits().hash(&mut hasher);
                (it.duration * 1000.0).round().to_bits().hash(&mut hasher);
            }
        }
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
    assets: &AssetStore<'_>,
    frames: &mut Option<&mut (dyn FrameProvider + 'f)>,
    engine: &GpuEngine,
    format: crate::target::ExportFormat,
) -> Result<Option<crate::target::AsyncExportTicket>, String> {
    if w % 4 != 0 || h % 2 != 0 || !bg_is_plain_black(plan, bg_hex) {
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

    let Some((first_idx, first_item)) = plan
        .items
        .iter()
        .enumerate()
        .find(|(_, it)| it.opacity > 0.004 && !matches!(it.body, ResolvedNodeBody::Empty))
    else {
        return Ok(None);
    };
    if !first_item.filters.is_empty() {
        return Ok(None);
    }
    let Some((aid, fit, media_time)) =
        plain_fullframe_video_params(first_item, dw, dh, false, true)
    else {
        return Ok(None);
    };
    let tail = &plan.items[first_idx + 1..];
    let mut has_visible = false;
    for it in tail {
        if it.opacity <= 0.004 || matches!(it.body, ResolvedNodeBody::Empty) {
            continue;
        }
        has_visible = true;
        if it.style.blend_mode != BlendMode::Normal
            || matches!(
                it.body,
                ResolvedNodeBody::Video { .. }
                    | ResolvedNodeBody::Transition { .. }
                    | ResolvedNodeBody::Adjustment
                    | ResolvedNodeBody::ShaderEffect { .. }
            )
            || it.filters.iter().any(|f| {
                matches!(
                    f,
                    rona_core::FilterEffect::Noise { .. } | rona_core::FilterEffect::Shader { .. }
                )
            })
        {
            return Ok(None);
        }
    }
    if !has_visible {
        return Ok(None);
    }
    let ov_key = compute_overlay_cache_key(tail, dw, dh, w, h, assets);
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
