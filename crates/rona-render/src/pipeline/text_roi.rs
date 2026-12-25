//! Tight bounding-box ROI compositing for text nodes on GPU.

use super::compositing::{draw_item_into_scene, GpuAccumState};
use crate::gpu::GpuEngine;
use crate::provider::{AssetStore, FrameProvider};
use crate::text::fonts::FontRegistry;
use crate::text::layout::{cached_text_doc_bounds, try_draw_text_doc_glyph_atlas};
use crate::vector::cache::VectorCache;
use crate::vector::shapes::build_item_affine;
use rona_core::{BlendMode, RenderItem, ResolvedContent};
use vello::kurbo::{Affine, Point};

/// Renders a single unmasked, unfiltered `Text` overlay inside its tight screen-space
/// bounding box (ROI) via `gpu_accum_composite_vello_scene_roi`, avoiding full-canvas Vello
/// rasterization on 720p/1080p/4K frames when the text covers <50% of the canvas.
#[allow(clippy::too_many_arguments)]
pub(crate) fn try_composite_text_roi<'f>(
    item: &RenderItem,
    doc_w: u32,
    doc_h: u32,
    out_w: u32,
    out_h: u32,
    sx_scale: f32,
    sy_scale: f32,
    assets: &AssetStore<'_>,
    frames: &mut Option<&mut (dyn FrameProvider + 'f)>,
    engine: &GpuEngine,
    fonts: &mut FontRegistry,
    cache: &mut VectorCache,
    opacity: f32,
    scene: &mut vello::Scene,
    gpu_accum: &mut GpuAccumState<'_>,
) -> Result<bool, String> {
    if out_w < 512
        || !item.masks.is_empty()
        || item.style.blend_mode != BlendMode::Normal
        || item.style.crop.is_some()
    {
        return Ok(false);
    }
    let ResolvedContent::Text(ref doc) = item.content else {
        return Ok(false);
    };
    if doc.path.is_some() || item.style.warp.as_ref().is_some_and(|w| w.is_valid()) {
        return Ok(false);
    }
    // Never route blurred text shadows through `draw_item_into_scene(..., None)`, which would
    // disable GPU Gaussian blur and render razor-sharp unblurred shadows.
    let has_blurred_shadow = item.style.shadows.iter().any(|sh| sh.blur > 0.5)
        || doc
            .spans
            .iter()
            .any(|sp| sp.drop_shadow.as_ref().is_some_and(|sh| sh.blur > 0.5));
    if has_blurred_shadow {
        return Ok(false);
    }
    // Fast path 1: 100% GPU Glyph Atlas (1 instanced RenderPass draw call, 0 Vello!).
    // Hardware `ALPHA_BLENDING` hanya akurat saat `accum` opaque (`dst.a == 1.0`), sehingga
    // selama `overlay_cache` merekam ke buffer transparan kita lanjut ke ROI Vello straight-alpha.
    if engine.is_accum_opaque() {
        let tr_atlas = build_item_affine(
            item,
            0.0,
            0.0,
            sx_scale as f64,
            sy_scale as f64,
            doc_w,
            assets.elements,
            fonts,
            cache,
        );
        if *gpu_accum.scene_has_content {
            gpu_accum.flush_scene(engine, scene, out_w, out_h)?;
        }
        if try_draw_text_doc_glyph_atlas(item, doc, tr_atlas, out_w, out_h, opacity, fonts, engine)? {
            return Ok(true);
        }
    }
    let (lbw, lbh) = crate::vector::shapes::unwarped_item_size(item);
    let (tbw, tbh) = cached_text_doc_bounds(doc, fonts);
    let bw = lbw.max(tbw);
    let bh = lbh.max(tbh);
    if bw <= 0.5 || bh <= 0.5 {
        return Ok(false);
    }
    let max_stroke = item
        .style
        .strokes
        .iter()
        .map(|s| s.width)
        .fold(0.0_f32, f32::max)
        .max(doc.stroke.as_ref().map(|s| s.width).unwrap_or(0.0));
    let max_shadow = item
        .style
        .shadows
        .iter()
        .filter(|sh| !sh.inset)
        .map(|sh| sh.blur * 3.0 + sh.offset.x.abs().max(sh.offset.y.abs()) + sh.spread.abs())
        .fold(0.0_f32, f32::max);
    let max_span_scale = doc
        .spans
        .iter()
        .map(|sp| sp.scale)
        .fold(1.0_f32, f32::max)
        .max(1.0);
    let bg_pad = doc
        .background
        .as_ref()
        .map(|bg| bg.padding.x.max(bg.padding.y))
        .unwrap_or(0.0);
    let pad = (max_stroke * 2.0 + max_shadow + bg_pad + doc.font_size * (0.65 + (max_span_scale - 1.0) * 1.5)) as f64;

    let tr = build_item_affine(
        item,
        0.0,
        0.0,
        sx_scale as f64,
        sy_scale as f64,
        doc_w,
        assets.elements,
        fonts,
        cache,
    );
    let hw = bw * 0.5 + pad;
    let hh = bh * 0.5 + pad;
    let corners = [
        tr * Point::new(-hw, -hh),
        tr * Point::new(hw, -hh),
        tr * Point::new(hw, hh),
        tr * Point::new(-hw, hh),
    ];
    let min_x = corners.iter().map(|c| c.x).fold(f64::INFINITY, f64::min);
    let min_y = corners.iter().map(|c| c.y).fold(f64::INFINITY, f64::min);
    let max_x = corners.iter().map(|c| c.x).fold(f64::NEG_INFINITY, f64::max);
    let max_y = corners.iter().map(|c| c.y).fold(f64::NEG_INFINITY, f64::max);
    if !min_x.is_finite() || !min_y.is_finite() || !max_x.is_finite() || !max_y.is_finite() {
        return Ok(false);
    }
    let rx0 = (min_x.floor() as i64).clamp(0, out_w as i64) as u32;
    let ry0 = (min_y.floor() as i64).clamp(0, out_h as i64) as u32;
    let rx1 = (max_x.ceil() as i64).clamp(0, out_w as i64) as u32;
    let ry1 = (max_y.ceil() as i64).clamp(0, out_h as i64) as u32;
    if rx1 <= rx0 + 3 || ry1 <= ry0 + 3 {
        return Ok(false);
    }
    let rw = rx1 - rx0;
    let rh = ry1 - ry0;
    if (rw as u64) * (rh as u64) >= ((out_w as u64) * (out_h as u64)) / 2 {
        return Ok(false);
    }

    gpu_accum.flush_scene(engine, scene, out_w, out_h)?;
    let roi_parent = Affine::translate((
        -(rx0 as f64),
        -(ry0 as f64),
    )) * Affine::scale_non_uniform(sx_scale as f64, sy_scale as f64);
    let mut roi_scene = vello::Scene::new();
    draw_item_into_scene(
        &mut roi_scene,
        item,
        doc_w,
        doc_h,
        rw,
        rh,
        sx_scale,
        sy_scale,
        Some(roi_parent),
        assets,
        frames,
        engine,
        fonts,
        cache,
        1.0,
        None,
    );
    engine.gpu_accum_composite_vello_scene_roi(
        &roi_scene,
        out_w,
        out_h,
        rx0,
        ry0,
        rw,
        rh,
        &[],
        opacity,
    )?;
    Ok(true)
}

/// Renders a small unmasked, unfiltered `Shape` overlay inside its tight screen-space
/// bounding box (ROI) via `gpu_accum_composite_vello_scene_roi`, avoiding full-canvas Vello
/// rasterization when the shape covers < 33% of the canvas.
#[allow(clippy::too_many_arguments)]
pub(crate) fn try_composite_shape_roi<'f>(
    item: &RenderItem,
    doc_w: u32,
    doc_h: u32,
    out_w: u32,
    out_h: u32,
    sx_scale: f32,
    sy_scale: f32,
    assets: &AssetStore<'_>,
    frames: &mut Option<&mut (dyn FrameProvider + 'f)>,
    engine: &GpuEngine,
    fonts: &mut FontRegistry,
    cache: &mut VectorCache,
    opacity: f32,
    scene: &mut vello::Scene,
    gpu_accum: &mut GpuAccumState<'_>,
) -> Result<bool, String> {
    if out_w < 512
        || !item.masks.is_empty()
        || item.style.blend_mode != BlendMode::Normal
        || item.style.shadows.iter().any(|sh| sh.blur > 0.5)
    {
        return Ok(false);
    }
    let ResolvedContent::Shape(_) = item.content else {
        return Ok(false);
    };
    let max_stroke = item
        .style
        .strokes
        .iter()
        .map(|s| s.width)
        .fold(0.0_f32, f32::max);
    let max_shadow = item
        .style
        .shadows
        .iter()
        .filter(|sh| !sh.inset)
        .map(|sh| sh.offset.x.abs().max(sh.offset.y.abs()) + sh.spread.abs())
        .fold(0.0_f32, f32::max);
    let pad = (max_stroke * 2.0 + max_shadow + 8.0) as f64;
    let sx = sx_scale as f64;
    let sy = sy_scale as f64;
    let wb = &item.world_bounds;
    let min_x = wb.min_x as f64 * sx - pad;
    let min_y = wb.min_y as f64 * sy - pad;
    let max_x = wb.max_x as f64 * sx + pad;
    let max_y = wb.max_y as f64 * sy + pad;
    if !min_x.is_finite() || !min_y.is_finite() || !max_x.is_finite() || !max_y.is_finite() {
        return Ok(false);
    }
    let rx0 = (min_x.floor() as i64).clamp(0, out_w as i64) as u32;
    let ry0 = (min_y.floor() as i64).clamp(0, out_h as i64) as u32;
    let rx1 = (max_x.ceil() as i64).clamp(0, out_w as i64) as u32;
    let ry1 = (max_y.ceil() as i64).clamp(0, out_h as i64) as u32;
    if rx1 <= rx0 + 3 || ry1 <= ry0 + 3 {
        return Ok(false);
    }
    let rw = rx1 - rx0;
    let rh = ry1 - ry0;
    if (rw as u64) * (rh as u64) * 3 >= (out_w as u64) * (out_h as u64) {
        return Ok(false);
    }

    gpu_accum.flush_scene(engine, scene, out_w, out_h)?;
    let roi_parent =
        Affine::translate((-(rx0 as f64), -(ry0 as f64))) * Affine::scale_non_uniform(sx, sy);
    let mut roi_scene = vello::Scene::new();
    draw_item_into_scene(
        &mut roi_scene,
        item,
        doc_w,
        doc_h,
        rw,
        rh,
        sx_scale,
        sy_scale,
        Some(roi_parent),
        assets,
        frames,
        engine,
        fonts,
        cache,
        1.0,
        None,
    );
    engine.gpu_accum_composite_vello_scene_roi(
        &roi_scene,
        out_w,
        out_h,
        rx0,
        ry0,
        rw,
        rh,
        &[],
        opacity,
    )?;
    Ok(true)
}

