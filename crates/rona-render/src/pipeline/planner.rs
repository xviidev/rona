use crate::provider::FrameProvider;
use rona_core::{
    parse_hex_rgba, BlendMode, MediaFit, RenderItem, RenderPlan, ResolvedContent,
    ResolvedShapeGeometry,
};
use std::sync::Arc;
use uuid::Uuid;

pub(crate) fn bg_is_plain_black(_plan: &RenderPlan, bg_hex: Option<&str>) -> bool {
    match bg_hex {
        Some(hex) => parse_hex_rgba(hex).is_some_and(|c| c[0] == 0 && c[1] == 0 && c[2] == 0),
        None => true,
    }
}

/// Checks if a `RenderItem` is a video clip eligible for 100% GPU `video_quad.wgsl` rendering
/// (supports arbitrary position/PiP, scale, rotation, skew, anchor, crop, rounded corners,
/// opacity, blend modes, and masks — only excludes vector strokes & shadows).
pub(crate) fn gpu_video_quad_params(item: &RenderItem) -> Option<(Uuid, f32, f32, MediaFit, f64)> {
    if !item.style.strokes.is_empty() || !item.style.shadows.is_empty() {
        return None;
    }
    let ResolvedContent::Video {
        asset_id: Some(aid),
        fit,
        media_time,
        ..
    } = item.content
    else {
        return None;
    };
    let bw = item.local_bounds.width();
    let bh = item.local_bounds.height();
    if bw <= 0.0 || bh <= 0.0 {
        return None;
    }
    Some((aid, bw, bh, fit, media_time))
}

/// Checks if a `RenderItem` is a full-frame unmodified video eligible for direct GPU upload
/// (bypassing Vello rasterization).
pub(crate) fn plain_fullframe_video_params(
    item: &RenderItem,
    dw: u32,
    dh: u32,
    require_opaque_normal: bool,
) -> Option<(Uuid, MediaFit, f64)> {
    if (require_opaque_normal
        && (item.opacity < 0.996 || item.style.blend_mode != BlendMode::Normal))
        || !item.masks.is_empty()
        || !item.effects.is_empty()
        || !item.style.strokes.is_empty()
        || !item.style.shadows.is_empty()
        || item.style.corners.radius.iter().any(|&r| r > 0.01)
        || item.style.crop.is_some_and(|c| {
            c.left > 0.001 || c.right > 0.001 || c.top > 0.001 || c.bottom > 0.001
        })
        || (item.scale.x - 1.0).abs() > 1e-3
        || (item.scale.y - 1.0).abs() > 1e-3
        || item.world_pos.x.abs() > 0.5
        || item.world_pos.y.abs() > 0.5
        || item.rotation.abs() > 0.05
        || item.skew.x.abs() > 0.01
        || item.skew.y.abs() > 0.01
        || (item.anchor.x - 0.5).abs() > 0.01
        || (item.anchor.y - 0.5).abs() > 0.01
    {
        return None;
    }

    let ResolvedContent::Video {
        asset_id: Some(aid),
        fit,
        media_time,
        ..
    } = item.content
    else {
        return None;
    };

    let vw = item.local_bounds.width();
    let vh = item.local_bounds.height();
    if (vw - dw as f32).abs() > 1.0 || (vh - dh as f32).abs() > 1.0 {
        return None;
    }

    Some((aid, fit, media_time))
}

/// Fast path NV12: single unmodified full-frame video uploads NV12 directly to GPU.
/// Allows any `bg_hex` when `fit` is `Cover` or `Fill` (100% canvas coverage).
pub(crate) fn try_plain_single_video_nv12_bypass<'f>(
    plan: &RenderPlan,
    dw: u32,
    dh: u32,
    w: u32,
    h: u32,
    bg_hex: Option<&str>,
    frames: &mut Option<&mut (dyn FrameProvider + 'f)>,
) -> Option<(Arc<Vec<u8>>, bool, bool)> {
    if !w.is_multiple_of(4) || !h.is_multiple_of(2) {
        return None;
    }
    let mut candidate: Option<&RenderItem> = None;
    for it in &plan.items {
        if it.opacity <= 0.004
            || matches!(it.content, ResolvedContent::Empty)
        {
            continue;
        }
        if candidate.is_some() {
            return None;
        }
        candidate = Some(it);
    }
    let item = candidate?;
    let (aid, fit, media_time) = plain_fullframe_video_params(item, dw, dh, true)?;
    if !bg_is_plain_black(plan, bg_hex) && !matches!(fit, MediaFit::Cover | MediaFit::Fill) {
        return None;
    }
    let fp = frames.as_deref_mut()?;
    let (nv12, bt709, tv_range) = fp.sample_video_frame_nv12_fit(aid, media_time, w, h, fit)?;
    let expected = (w as usize) * (h as usize) * 3 / 2;
    if nv12.len() >= expected {
        Some((nv12, bt709, tv_range))
    } else {
        None
    }
}

/// Fast path RGBA: if the plan contains a single unmodified full-frame video,
/// skip Vello entirely and return the sampled RGBA frame directly.
pub(crate) fn try_plain_single_video_bypass<'f>(
    plan: &RenderPlan,
    dw: u32,
    dh: u32,
    w: u32,
    h: u32,
    bg_hex: Option<&str>,
    frames: &mut Option<&mut (dyn FrameProvider + 'f)>,
) -> Option<Arc<Vec<u8>>> {
    let mut candidate: Option<&RenderItem> = None;
    for it in &plan.items {
        if it.opacity <= 0.004
            || matches!(it.content, ResolvedContent::Empty)
        {
            continue;
        }
        if candidate.is_some() {
            return None;
        }
        candidate = Some(it);
    }
    let item = candidate?;
    let (aid, fit, media_time) = plain_fullframe_video_params(item, dw, dh, true)?;
    if !bg_is_plain_black(plan, bg_hex) && !matches!(fit, MediaFit::Cover | MediaFit::Fill) {
        return None;
    }

    let fp = frames.as_deref_mut()?;
    let rgba = fp.sample_video_frame_fit(aid, media_time, w, h, fit)?;
    let expected = (w as usize) * (h as usize) * 4;
    if rgba.len() == expected {
        Some(rgba)
    } else {
        None
    }
}

/// Checks whether the plan requires the GPU accumulator graph (`accum_buf` in `GpuSurfacePool`).
pub(crate) fn plan_requires_gpu_graph(plan: &RenderPlan) -> bool {
    plan.items.iter().any(|it| {
        it.opacity > 0.004
            && (matches!(
                it.content,
                ResolvedContent::Effect(_) | ResolvedContent::Transition(_)
            ) || !it.effects.is_empty()
                || item_needs_gpu_mask(it))
    })
}

/// Returns true when activating `gpu_accum` unlocks hardware fast paths (`GpuGlyphAtlas`,
/// per-node VRAM layer cache, cached image/video quads) for scenes without a 1:1 base video.
pub(crate) fn plan_benefits_from_gpu_fast_paths(plan: &RenderPlan, out_w: u32, out_h: u32) -> bool {
    if out_w.max(out_h) < 512 {
        return false;
    }
    plan.items.iter().any(|it| {
        it.opacity > 0.004
            && matches!(
                it.content,
                ResolvedContent::Text(_)
                    | ResolvedContent::Composition { .. }
                    | ResolvedContent::Shape(_)
                    | ResolvedContent::Image { .. }
                    | ResolvedContent::Video { .. }
            )
    })
}

/// Returns true if an item's masks need the GPU-resident mask shader pass (luminance or non-rect feather).
pub(crate) fn item_needs_gpu_mask(item: &RenderItem) -> bool {
    if item.masks.is_empty() {
        return false;
    }
    if gpu_video_quad_params(item).is_some() {
        return true;
    }
    item.masks.iter().any(|m| {
        let is_lum = matches!(
            m.kind,
            rona_core::MaskKind::Luminance | rona_core::MaskKind::InvertedLuminance
        );
        let feather = m.feather.max(0.0);
        let is_rect = matches!(
            m.item.content,
            ResolvedContent::Shape(ResolvedShapeGeometry::Rect)
        );
        is_lum || (feather > 0.5 && !is_rect)
    })
}
