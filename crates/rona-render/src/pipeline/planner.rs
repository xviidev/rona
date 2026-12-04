use crate::provider::FrameProvider;
use rona_core::{parse_hex_rgba, BlendMode, MediaFit, RenderItem, RenderPlan, ResolvedNodeBody};
use std::sync::Arc;
use uuid::Uuid;

pub(crate) fn bg_is_plain_black(plan: &RenderPlan, bg_hex: Option<&str>) -> bool {
    match bg_hex {
        Some(hex) => parse_hex_rgba(hex).is_some_and(|c| c[0] == 0 && c[1] == 0 && c[2] == 0),
        None => match &plan.background {
            None => true,
            Some(rona_core::ResolvedCanvasBackground::Paint(rona_core::Paint::Solid(hex))) => {
                parse_hex_rgba(hex).is_some_and(|c| c[0] == 0 && c[1] == 0 && c[2] == 0)
            }
            _ => false,
        },
    }
}

/// Checks if a `RenderItem` is a video clip eligible for 100% GPU `video_quad.wgsl` rendering
/// (supports arbitrary position/PiP, scale, rotation, skew, anchor, crop, rounded corners,
/// opacity, blend modes, filters, and masks — only excludes vector strokes & shadows).
pub(crate) fn gpu_video_quad_params(item: &RenderItem) -> Option<(Uuid, f32, f32, MediaFit, f64)> {
    if !item.style.strokes.is_empty()
        || !item.style.drop_shadows.is_empty()
        || !item.style.inner_shadows.is_empty()
    {
        return None;
    }
    let ResolvedNodeBody::Video {
        asset_id: Some(aid),
        width: bw,
        height: bh,
        fit,
        media_time,
        ..
    } = item.body
    else {
        return None;
    };
    if bw <= 0.0 || bh <= 0.0 {
        return None;
    }
    Some((aid, bw, bh, fit, media_time))
}

/// Checks if a `RenderItem` is a full-frame unmodified video eligible for direct GPU upload
/// (bypassing Vello rasterization). When `allow_filters == true`, filtered full-frame videos
/// still qualify for direct VRAM upload -> in-place filter chain -> accum.
pub(crate) fn plain_fullframe_video_params(
    item: &RenderItem,
    dw: u32,
    dh: u32,
    allow_filters: bool,
    require_opaque_normal: bool,
) -> Option<(Uuid, MediaFit, f64)> {
    if (require_opaque_normal
        && (item.opacity < 0.996 || item.style.blend_mode != BlendMode::Normal))
        || (!allow_filters && !item.filters.is_empty())
        || !item.masks.is_empty()
        || !item.style.strokes.is_empty()
        || !item.style.drop_shadows.is_empty()
        || !item.style.inner_shadows.is_empty()
        || item.style.corner_radius.iter().any(|&r| r > 0.01)
        || item.style.crop.is_some_and(|c| {
            c.left > 0.001 || c.right > 0.001 || c.top > 0.001 || c.bottom > 0.001
        })
        || (item.transform.scale_x - 1.0).abs() > 1e-3
        || (item.transform.scale_y - 1.0).abs() > 1e-3
        || item.transform.x.abs() > 0.5
        || item.transform.y.abs() > 0.5
        || item.transform.rotation_deg.abs() > 0.05
        || item.transform.skew_x.abs() > 0.01
        || item.transform.skew_y.abs() > 0.01
        || (item.transform.anchor_x - 0.5).abs() > 0.01
        || (item.transform.anchor_y - 0.5).abs() > 0.01
    {
        return None;
    }

    let ResolvedNodeBody::Video {
        asset_id: Some(aid),
        width: vw,
        height: vh,
        fit,
        media_time,
        ..
    } = item.body
    else {
        return None;
    };

    if (vw - dw as f32).abs() > 1.0 || (vh - dh as f32).abs() > 1.0 {
        return None;
    }

    Some((aid, fit, media_time))
}

/// Fast path: if the plan contains a single unmodified full-frame video with plain black background,
/// skip Vello entirely and return the sampled RGBA frame directly.
/// Fast path NV12: single unmodified full-frame video with plain black background uploads NV12 directly to GPU.
pub(crate) fn try_plain_single_video_nv12_bypass<'f>(
    plan: &RenderPlan,
    dw: u32,
    dh: u32,
    w: u32,
    h: u32,
    bg_hex: Option<&str>,
    frames: &mut Option<&mut (dyn FrameProvider + 'f)>,
) -> Option<(Arc<Vec<u8>>, bool, bool)> {
    if w % 4 != 0 || h % 2 != 0 || !bg_is_plain_black(plan, bg_hex) {
        return None;
    }
    let mut candidate: Option<&RenderItem> = None;
    for it in &plan.items {
        if it.opacity <= 0.004 || matches!(it.body, ResolvedNodeBody::Empty) {
            continue;
        }
        if candidate.is_some() {
            return None;
        }
        candidate = Some(it);
    }
    let item = candidate?;
    let (aid, fit, media_time) = plain_fullframe_video_params(item, dw, dh, false, true)?;
    let fp = frames.as_deref_mut()?;
    let (nv12, bt709, tv_range) = fp.sample_video_frame_nv12_fit(aid, media_time, w, h, fit)?;
    let expected = (w as usize) * (h as usize) * 3 / 2;
    if nv12.len() >= expected {
        Some((nv12, bt709, tv_range))
    } else {
        None
    }
}

pub(crate) fn try_plain_single_video_bypass<'f>(
    plan: &RenderPlan,
    dw: u32,
    dh: u32,
    w: u32,
    h: u32,
    bg_hex: Option<&str>,
    frames: &mut Option<&mut (dyn FrameProvider + 'f)>,
) -> Option<Arc<Vec<u8>>> {
    if !bg_is_plain_black(plan, bg_hex) {
        return None;
    }

    let mut candidate: Option<&RenderItem> = None;
    for it in &plan.items {
        if it.opacity <= 0.004 || matches!(it.body, ResolvedNodeBody::Empty) {
            continue;
        }
        if candidate.is_some() {
            return None;
        }
        candidate = Some(it);
    }
    let item = candidate?;
    let (aid, fit, media_time) = plain_fullframe_video_params(item, dw, dh, false, true)?;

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
    let has_blur_bg = matches!(
        plan.background,
        Some(
            rona_core::ResolvedCanvasBackground::BlurredSource { blur, .. }
                | rona_core::ResolvedCanvasBackground::Image { blur, .. }
                | rona_core::ResolvedCanvasBackground::Video { blur, .. }
        ) if blur > 0.5
    );
    if has_blur_bg {
        return true;
    }
    plan.items.iter().any(|it| {
        it.opacity > 0.004
            && (matches!(it.body, ResolvedNodeBody::ShaderEffect { mix, .. } if mix > 0.004)
                || (matches!(it.body, ResolvedNodeBody::Adjustment) && !it.filters.is_empty())
                || matches!(it.body, ResolvedNodeBody::Transition { .. })
                || !it.filters.is_empty()
                || item_needs_gpu_mask(it)
                || (matches!(it.body, ResolvedNodeBody::ComponentRef { .. })
                    && it.style.drop_shadows.iter().any(|sh| sh.blur > 0.5)))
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
        let feather = m
            .item
            .filters
            .iter()
            .filter_map(|f| match f {
                rona_core::FilterEffect::Blur { radius } => Some(radius.max(0.0)),
                _ => None,
            })
            .fold(m.feather.max(0.0), f32::max);
        let is_rect = matches!(m.item.body, ResolvedNodeBody::Rect { .. });
        is_lum || (feather > 0.5 && !is_rect)
    })
}
