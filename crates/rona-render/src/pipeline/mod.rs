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
    draw_item_into_scene, try_composite_gpu_video_quad, try_composite_text_roi, GpuAccumState,
};
use planner::{
    bg_is_plain_black, item_needs_gpu_mask, plain_fullframe_video_params, plan_requires_gpu_graph,
    try_plain_single_video_bypass, try_plain_single_video_nv12_bypass,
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
    registry: &EffectRegistry,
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

    let mut gpu_accum_active = plan_requires_gpu_graph(plan);
    let mut skipped_base_video_idx: Option<usize> = None;

    // Fast path 2: base-video upload directly to accum_buf so Vello only draws transparent overlays
    if opaque_tr_idx.is_none() && bg_is_plain_black(plan, bg_hex) {
        if let Some((first_idx, first_item)) = plan.items.iter().enumerate().find(|(_, it)| {
            it.opacity > 0.004
                && !matches!(it.content, ResolvedContent::Empty)
        }) {
            if let Some((aid, fit, media_time)) =
                plain_fullframe_video_params(first_item, dw, dh, true)
            {
                if let Some(fp) = frames.as_deref_mut() {
                    let tex_done = if let Some((tex_view, src_w, src_h)) =
                        fp.sample_video_texture_fit(aid, media_time, w, h, fit)
                    {
                        engine.gpu_accum_upload_texture(&tex_view, src_w, src_h, w, h, fit)?;
                        base_color_rgba = [0, 0, 0, 0];
                        gpu_accum_active = true;
                        skipped_base_video_idx = Some(first_idx);
                        true
                    } else {
                        false
                    };
                    let nv12_done = if tex_done {
                        true
                    } else if w.is_multiple_of(4) && h.is_multiple_of(2) {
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
                    if !nv12_done {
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
                let ov_key = compute_overlay_cache_key(&plan.items[ov_start..], dw, dh, w, h);
                if engine.gpu_accum_composite_cached_overlay(ov_key, w, h)? {
                    return Ok(BuiltFrame::GpuAccumulated {
                        width: w,
                        height: h,
                    });
                }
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
                        compute_overlay_cache_key(&plan.items[ov_start..dyn_split], dw, dh, w, h);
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
                let ops = registry.resolve_effect_ops(effect, assets, |p| {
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
                for ef in &item.effects {
                    item_ops.extend(registry.resolve_effect_ops(ef, assets, |p| {
                        engine.read_wgsl_file_cached(p)
                    }));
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
                        None,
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
                    && capturing_overlay_cache_key.is_none()
                    && matches!(item.content, ResolvedContent::Text(_))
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

struct OverlayDebugHasher<'a>(&'a mut std::collections::hash_map::DefaultHasher);
impl std::fmt::Write for OverlayDebugHasher<'_> {
    fn write_str(&mut self, s: &str) -> std::fmt::Result {
        std::hash::Hasher::write(self.0, s.as_bytes());
        Ok(())
    }
}

fn compute_overlay_cache_key(
    items: &[rona_core::RenderItem],
    dw: u32,
    dh: u32,
    w: u32,
    h: u32,
) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    dw.hash(&mut hasher);
    dh.hash(&mut hasher);
    w.hash(&mut hasher);
    h.hash(&mut hasher);
    for it in items {
        if it.opacity <= 0.004
            || matches!(it.content, ResolvedContent::Empty)
        {
            continue;
        }
        use std::fmt::Write as _;
        it.node_id.hash(&mut hasher);
        it.local_bounds.min_x.to_bits().hash(&mut hasher);
        it.local_bounds.min_y.to_bits().hash(&mut hasher);
        it.local_bounds.max_x.to_bits().hash(&mut hasher);
        it.local_bounds.max_y.to_bits().hash(&mut hasher);
        it.world_bounds.min_x.to_bits().hash(&mut hasher);
        it.world_bounds.min_y.to_bits().hash(&mut hasher);
        it.world_bounds.max_x.to_bits().hash(&mut hasher);
        it.world_bounds.max_y.to_bits().hash(&mut hasher);
        it.world_pos.x.to_bits().hash(&mut hasher);
        it.world_pos.y.to_bits().hash(&mut hasher);
        it.scale.x.to_bits().hash(&mut hasher);
        it.scale.y.to_bits().hash(&mut hasher);
        it.rotation.to_bits().hash(&mut hasher);
        it.skew.x.to_bits().hash(&mut hasher);
        it.skew.y.to_bits().hash(&mut hasher);
        it.anchor.x.to_bits().hash(&mut hasher);
        it.anchor.y.to_bits().hash(&mut hasher);
        it.opacity.to_bits().hash(&mut hasher);
        let mut dw_h = OverlayDebugHasher(&mut hasher);
        let _ = write!(dw_h, "{:?}|{:?}|{:?}", it.style, it.masks, it.content);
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
    if !w.is_multiple_of(4) || !h.is_multiple_of(2) || !bg_is_plain_black(plan, bg_hex) {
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
    let ov_key = compute_overlay_cache_key(tail, dw, dh, w, h);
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
