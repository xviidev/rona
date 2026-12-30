//! Tight bounding-box ROI compositing & Transform-Invariant Per-Node VRAM Layer Cache
//! for `Text`, `Shape`, and `Composition` nodes on GPU.

use super::compositing::{draw_item_into_scene, GpuAccumState};
use super::hash_item_local_content;
use crate::gpu::color::VideoQuadParams;
use crate::gpu::GpuEngine;
use crate::provider::{AssetStore, FrameProvider};
use crate::registry::GpuEffectOp;
use crate::text::fonts::FontRegistry;
use crate::text::layout::{cached_text_doc_bounds, try_draw_text_doc_glyph_atlas};
use crate::vector::cache::VectorCache;
use crate::vector::shapes::{build_item_affine, item_local_bounds_size, unwarped_item_size};
use rona_core::{BlendMode, RenderItem, RenderPlan, ResolvedContent};
use std::hash::{Hash, Hasher};
use vello::kurbo::{Affine, Point};

/// Maximum single cached layer texture dimension (px) and total pixel area (2048x1024 = 8 MiB).
const MAX_CACHED_LAYER_DIM: u32 = 2048;
const MAX_CACHED_LAYER_PIXELS: u64 = 2048 * 1024;

/// Quantizes relative item scale into discrete tiers so pop/scale animations
/// (e.g. `0.0 -> 1.0` pop-in) rasterize **once** and reuse the cached VRAM texture across frames.
pub(crate) fn quantize_layer_raster_scale(rel_scale: f32) -> f32 {
    let s = rel_scale.clamp(0.25, 4.0);
    if s <= 1.05 {
        1.0
    } else if s <= 1.55 {
        1.5
    } else if s <= 2.05 {
        2.0
    } else if s <= 3.05 {
        3.0
    } else {
        4.0
    }
}

/// Computes a transform-invariant cache key for a layer's local visual content & quantized texture size.
pub(crate) fn compute_layer_cache_key(
    item: &RenderItem,
    tex_w: u32,
    tex_h: u32,
    hw: f64,
    hh: f64,
) -> u64 {
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    0x4C41_5952_u32.hash(&mut hasher);
    tex_w.hash(&mut hasher);
    tex_h.hash(&mut hasher);
    ((hw * 16.0).round() as i64).hash(&mut hasher);
    ((hh * 16.0).round() as i64).hash(&mut hasher);
    hash_item_local_content(item, &mut hasher);
    hasher.finish()
}

/// Shared transform-invariant VRAM layer cache helper for `Text`, `Shape`, and `Composition`:
/// - Rasterizes `item` in its unrotated, untranslated local coordinate space `[-hw..+hw, -hh..+hh]`
///   into a quantized `(tex_w, tex_h)` premultiplied texture once.
/// - Composites on every subsequent frame (including slide/scale/rotate/fade animations) via a
///   single `video_quad.wgsl` GPU pass (0 Vello re-rasterization, 0 font shaping).
#[allow(clippy::too_many_arguments)]
fn try_composite_cached_layer_quad<'f>(
    item: &RenderItem,
    hw: f64,
    hh: f64,
    tr: Affine,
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
    filters: &[GpuEffectOp],
    opacity: f32,
    scene: &mut vello::Scene,
    gpu_accum: &mut GpuAccumState<'_>,
) -> Result<bool, String> {
    let local_w = (hw * 2.0).max(0.0);
    let local_h = (hh * 2.0).max(0.0);
    if !local_w.is_finite() || !local_h.is_finite() || local_w <= 1.0 || local_h <= 1.0 {
        return Ok(false);
    }
    let det = tr.determinant();
    if !det.is_finite() || det.abs() < 1e-10 {
        return Ok(false);
    }
    let inv = tr.inverse().as_coeffs();
    if inv.iter().any(|v| !v.is_finite()) {
        return Ok(false);
    }

    let c = tr.as_coeffs();
    let tr_sx = c[0].hypot(c[1]) as f32;
    let tr_sy = c[2].hypot(c[3]) as f32;
    let canvas_scale = sx_scale.max(sy_scale).max(0.1);
    let rel_scale = tr_sx.max(tr_sy) / canvas_scale;
    let raster_scale = canvas_scale * quantize_layer_raster_scale(rel_scale);

    let tex_w = (local_w * raster_scale as f64).ceil() as u32;
    let tex_h = (local_h * raster_scale as f64).ceil() as u32;
    // Never exceed the active pool dimensions `(out_w, out_h)` so cached-layer rasterization
    // never triggers a global `GpuSurfacePool` reallocation (which can OOM during async export).
    if tex_w < 2
        || tex_h < 2
        || tex_w > out_w
        || tex_h > out_h
        || tex_w > MAX_CACHED_LAYER_DIM
        || tex_h > MAX_CACHED_LAYER_DIM
        || (tex_w as u64) * (tex_h as u64) > MAX_CACHED_LAYER_PIXELS
    {
        return Ok(false);
    }

    let cache_key = compute_layer_cache_key(item, tex_w, tex_h, hw, hh);
    let ow_f = out_w.max(1) as f64;
    let oh_f = out_h.max(1) as f64;
    let to_ndc = |p: Point| -> [f32; 2] {
        [
            ((p.x / ow_f) * 2.0 - 1.0) as f32,
            (1.0 - (p.y / oh_f) * 2.0) as f32,
        ]
    };
    let ndc_corners = [
        to_ndc(tr * Point::new(-hw, -hh)),
        to_ndc(tr * Point::new(hw, -hh)),
        to_ndc(tr * Point::new(hw, hh)),
        to_ndc(tr * Point::new(-hw, hh)),
    ];
    let quad = VideoQuadParams {
        inv_a: inv[0] as f32,
        inv_b: inv[1] as f32,
        inv_c: inv[2] as f32,
        inv_d: inv[3] as f32,
        inv_e: inv[4] as f32,
        inv_f: inv[5] as f32,
        lbw: local_w as f32,
        lbh: local_h as f32,
        crop: [0.0, 1.0, 0.0, 1.0],
        radii: [0.0; 4],
    };

    gpu_accum.flush_scene(engine, scene, out_w, out_h)?;

    if engine.has_cached_layer(cache_key, tex_w, tex_h) {
        engine.gpu_accum_composite_cached_layer(
            cache_key,
            tex_w,
            tex_h,
            None,
            None,
            out_w,
            out_h,
            quad,
            ndc_corners,
            filters,
            item.style.blend_mode,
            opacity,
        )?;
        return Ok(true);
    }

    // Cache miss: rasterize item once in local-identity space [-hw..+hw, -hh..+hh] -> [0..tex_w, 0..tex_h]
    let (item_bw, item_bh) = item_local_bounds_size(item, doc_w, assets.elements, fonts, cache);
    let mut local_item = item.clone();
    local_item.world_matrix = [
        1.0,
        0.0,
        0.0,
        1.0,
        -(item_bw * 0.5) as f32,
        -(item_bh * 0.5) as f32,
    ];
    local_item.opacity = 1.0;
    local_item.style.blend_mode = BlendMode::Normal;

    let raster_tr = Affine::scale_non_uniform(tex_w as f64 / local_w, tex_h as f64 / local_h)
        * Affine::translate((hw, hh));

    // If this text node has blurred drop shadows (e.g. subtitle presets with shadow_blur > 0.5),
    // rasterize the shadow silhouette separately in local ROI space so the GPU applies real
    // Gaussian blur ONCE on cache miss and caches the combined shadow+text texture in VRAM!
    let mut local_shadow_scene_opt: Option<(vello::Scene, f32)> = None;
    if matches!(local_item.content, ResolvedContent::Text(_)) {
        let blurred_shadows: Vec<rona_core::ResolvedShadow> = local_item
            .style
            .shadows
            .iter()
            .filter(|sh| !sh.inset && sh.blur > 0.5)
            .cloned()
            .collect();
        if !blurred_shadows.is_empty() {
            let max_blur = blurred_shadows
                .iter()
                .map(|sh| sh.blur)
                .fold(0.0_f32, f32::max);
            let blur_px = (max_blur * raster_scale).max(0.5);
            let mut sh_scene = vello::Scene::new();
            for sh in &blurred_shadows {
                let mut sh_item = local_item.clone();
                sh_item.style.shadows.clear();
                sh_item.style.strokes.clear();
                sh_item.style.fills = vec![rona_core::Paint::Solid(sh.color.clone())];
                if let ResolvedContent::Text(ref mut sdoc) = sh_item.content {
                    sdoc.background = None;
                    sdoc.stroke = None;
                    for sp in &mut sdoc.spans {
                        sp.fill = rona_core::Paint::Solid(sh.color.clone());
                        sp.stroke = None;
                        sp.background = None;
                        sp.drop_shadow = None;
                    }
                }
                let sh_tr = raster_tr * Affine::translate((sh.offset.x as f64, sh.offset.y as f64));
                draw_item_into_scene(
                    &mut sh_scene,
                    &sh_item,
                    doc_w,
                    doc_h,
                    tex_w,
                    tex_h,
                    raster_scale,
                    raster_scale,
                    Some(sh_tr),
                    assets,
                    frames,
                    engine,
                    fonts,
                    cache,
                    1.0,
                    None,
                );
            }
            local_item.style.shadows.retain(|sh| sh.inset || sh.blur <= 0.5);
            local_shadow_scene_opt = Some((sh_scene, blur_px));
        }
    }

    let mut local_scene = vello::Scene::new();
    draw_item_into_scene(
        &mut local_scene,
        &local_item,
        doc_w,
        doc_h,
        tex_w,
        tex_h,
        raster_scale,
        raster_scale,
        Some(raster_tr),
        assets,
        frames,
        engine,
        fonts,
        cache,
        1.0,
        None,
    );
    let shadow_arg = local_shadow_scene_opt
        .as_ref()
        .map(|(sc, br)| (sc, *br));
    engine.gpu_accum_composite_cached_layer(
        cache_key,
        tex_w,
        tex_h,
        Some(&local_scene),
        shadow_arg,
        out_w,
        out_h,
        quad,
        ndc_corners,
        filters,
        item.style.blend_mode,
        opacity,
    )?;
    Ok(true)
}

/// Renders a single unmasked, unfiltered `Text` overlay via:
/// 1. Expanded `GpuGlyphAtlas` (1 instanced draw call — supports rotation, solid pill backgrounds,
///    span highlights, hard shadows, and both opaque & transparent `accum` targets).
/// 2. Transform-Invariant Per-Node VRAM Layer Cache (for stroked/gradient/complex text).
/// 3. Fallback tight-ROI Vello scene compositing.
#[allow(clippy::too_many_arguments)]
pub(crate) fn try_composite_text_roi<'f>(
    item: &RenderItem,
    doc_w: u32,
    doc_h: u32,
    out_w: u32,
    out_h: u32,
    sx_scale: f32,
    sy_scale: f32,
    parent_tr: Option<Affine>,
    assets: &AssetStore<'_>,
    frames: &mut Option<&mut (dyn FrameProvider + 'f)>,
    engine: &GpuEngine,
    fonts: &mut FontRegistry,
    cache: &mut VectorCache,
    opacity: f32,
    scene: &mut vello::Scene,
    gpu_accum: &mut GpuAccumState<'_>,
) -> Result<bool, String> {
    if out_w.max(out_h) < 512
        || !item.masks.is_empty()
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
    // Span-level blurred shadows fall back to full draw_text_doc_into_scene; node-level
    // blurred shadows (used by all subtitle presets) are now cached via `try_composite_cached_layer_quad`
    // with real tight-ROI GPU Gaussian blur on cache miss (0 re-blur on subsequent frames!).
    let has_span_blurred_shadow = doc
        .spans
        .iter()
        .any(|sp| sp.drop_shadow.as_ref().is_some_and(|sh| sh.blur > 0.5));
    if has_span_blurred_shadow {
        return Ok(false);
    }
    let has_blurred_shadow = item.style.shadows.iter().any(|sh| !sh.inset && sh.blur > 0.5);
    let is_karaoke_transitioning = doc
        .spans
        .iter()
        .any(|sp| sp.active_progress > 0.001 && sp.active_progress < 0.999);

    let tr = if let Some(ptr) = parent_tr {
        ptr * build_item_affine(item, 0.0, 0.0, 1.0, 1.0, doc_w, assets.elements, fonts, cache)
    } else {
        build_item_affine(
            item,
            0.0,
            0.0,
            sx_scale as f64,
            sy_scale as f64,
            doc_w,
            assets.elements,
            fonts,
            cache,
        )
    };

    // Fast path 1: 100% GPU Glyph Atlas (1 instanced RenderPass draw call, 0 Vello!).
    // Works on BOTH opaque `accum` (direct HW blend) and transparent `accum` (e.g. `overlay_cache`).
    if !has_blurred_shadow && item.style.blend_mode == BlendMode::Normal {
        if *gpu_accum.scene_has_content {
            gpu_accum.flush_scene(engine, scene, out_w, out_h)?;
        }
        if try_draw_text_doc_glyph_atlas(item, doc, tr, out_w, out_h, opacity, fonts, engine)? {
            return Ok(true);
        }
    }

    let (lbw, lbh) = unwarped_item_size(item);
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
        .max(doc.stroke.as_ref().map(|s| s.width).unwrap_or(0.0))
        .max(
            doc.spans
                .iter()
                .filter_map(|sp| sp.stroke.as_ref().map(|s| s.width))
                .fold(0.0_f32, f32::max),
        );
    let max_shadow = item
        .style
        .shadows
        .iter()
        .filter(|sh| !sh.inset)
        .map(|sh| sh.blur * 3.0 + sh.offset.x.abs().max(sh.offset.y.abs()) + sh.spread.abs())
        .fold(0.0_f32, f32::max)
        .max(
            doc.spans
                .iter()
                .filter_map(|sp| sp.drop_shadow.as_ref())
                .filter(|sh| !sh.inset)
                .map(|sh| sh.blur * 3.0 + sh.offset.x.abs().max(sh.offset.y.abs()) + sh.spread.abs())
                .fold(0.0_f32, f32::max),
        );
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
        .unwrap_or(0.0)
        .max(
            doc.spans
                .iter()
                .filter_map(|sp| sp.background.as_ref().map(|bg| bg.padding.x.max(bg.padding.y)))
                .fold(0.0_f32, f32::max),
        );
    let pad = (max_stroke * 2.0
        + max_shadow
        + bg_pad
        + doc.font_size * (0.65 + (max_span_scale - 1.0) * 1.5)) as f64;
    let hw = bw * 0.5 + pad;
    let hh = bh * 0.5 + pad;

    // Fast path 2: Transform-Invariant Per-Node VRAM Layer Cache (0 Vello re-raster on slide/scale/rotate/fade!)
    // Skip caching 1-frame transient karaoke transitions so VRAM doesn't churn during async export.
    if !is_karaoke_transitioning
        && try_composite_cached_layer_quad(
        item, hw, hh, tr, doc_w, doc_h, out_w, out_h, sx_scale, sy_scale, assets, frames, engine,
        fonts, cache, &[], opacity, scene, gpu_accum,
    )? {
        return Ok(true);
    }

    if has_blurred_shadow || item.style.blend_mode != BlendMode::Normal {
        return Ok(false);
    }

    // Fallback: tight screen-space ROI Vello render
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
    let base_parent = parent_tr.unwrap_or_else(|| Affine::scale_non_uniform(sx_scale as f64, sy_scale as f64));
    let roi_parent = Affine::translate((-(rx0 as f64), -(ry0 as f64))) * base_parent;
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

/// Renders an unmasked, unfiltered `Shape` overlay via Transform-Invariant Per-Node VRAM Layer
/// Cache first (0 Vello re-raster on slide/scale/rotate/fade), falling back to tight-ROI Vello.
#[allow(clippy::too_many_arguments)]
pub(crate) fn try_composite_shape_roi<'f>(
    item: &RenderItem,
    doc_w: u32,
    doc_h: u32,
    out_w: u32,
    out_h: u32,
    sx_scale: f32,
    sy_scale: f32,
    parent_tr: Option<Affine>,
    assets: &AssetStore<'_>,
    frames: &mut Option<&mut (dyn FrameProvider + 'f)>,
    engine: &GpuEngine,
    fonts: &mut FontRegistry,
    cache: &mut VectorCache,
    opacity: f32,
    scene: &mut vello::Scene,
    gpu_accum: &mut GpuAccumState<'_>,
) -> Result<bool, String> {
    if out_w.max(out_h) < 512
        || !item.masks.is_empty()
        || item.style.shadows.iter().any(|sh| sh.blur > 0.5)
    {
        return Ok(false);
    }
    let ResolvedContent::Shape(ref geom) = item.content else {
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

    // Fast path 1: Transform-Invariant Per-Node VRAM Layer Cache (skip warp, 1D lines & pure vector Paths
    // so vector paths always rasterize directly via Vello at exact viewport zoom resolution).
    let is_warped = item.style.warp.as_ref().is_some_and(|w| w.is_valid());
    let is_line_or_path = matches!(
        geom,
        rona_core::ResolvedShapeGeometry::Line { .. } | rona_core::ResolvedShapeGeometry::Path { .. }
    );
    if !is_warped && !is_line_or_path {
        let (bw, bh) = item_local_bounds_size(item, doc_w, assets.elements, fonts, cache);
        if bw > 0.5 && bh > 0.5 {
            let tr = if let Some(ptr) = parent_tr {
                ptr * build_item_affine(
                    item,
                    0.0,
                    0.0,
                    1.0,
                    1.0,
                    doc_w,
                    assets.elements,
                    fonts,
                    cache,
                )
            } else {
                build_item_affine(
                    item,
                    0.0,
                    0.0,
                    sx_scale as f64,
                    sy_scale as f64,
                    doc_w,
                    assets.elements,
                    fonts,
                    cache,
                )
            };
            let hw = bw * 0.5 + pad;
            let hh = bh * 0.5 + pad;
            if try_composite_cached_layer_quad(
                item, hw, hh, tr, doc_w, doc_h, out_w, out_h, sx_scale, sy_scale, assets, frames,
                engine, fonts, cache, &[], opacity, scene, gpu_accum,
            )? {
                return Ok(true);
            }
        }
    }

    if item.style.blend_mode != BlendMode::Normal {
        return Ok(false);
    }

    // Fallback: tight screen-space ROI Vello render for small shapes (< 33% canvas)
    let sx = sx_scale as f64;
    let sy = sy_scale as f64;
    let base_parent = parent_tr.unwrap_or_else(|| Affine::scale_non_uniform(sx, sy));
    let wb = &item.world_bounds;
    let pad_px = pad * sx.max(sy).max(1.0);
    let wb_corners = [
        base_parent * Point::new(wb.min_x as f64, wb.min_y as f64),
        base_parent * Point::new(wb.max_x as f64, wb.min_y as f64),
        base_parent * Point::new(wb.max_x as f64, wb.max_y as f64),
        base_parent * Point::new(wb.min_x as f64, wb.max_y as f64),
    ];
    let min_x = wb_corners.iter().map(|c| c.x).fold(f64::INFINITY, f64::min) - pad_px;
    let min_y = wb_corners.iter().map(|c| c.y).fold(f64::INFINITY, f64::min) - pad_px;
    let max_x = wb_corners.iter().map(|c| c.x).fold(f64::NEG_INFINITY, f64::max) + pad_px;
    let max_y = wb_corners.iter().map(|c| c.y).fold(f64::NEG_INFINITY, f64::max) + pad_px;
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
    let roi_parent = Affine::translate((-(rx0 as f64), -(ry0 as f64))) * base_parent;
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

fn plan_has_dynamic_media(plan: &RenderPlan) -> bool {
    plan.items.iter().any(|sub| match &sub.content {
        ResolvedContent::Video { .. }
        | ResolvedContent::Transition(_)
        | ResolvedContent::Effect(_) => true,
        ResolvedContent::Composition { plan: inner, .. } => plan_has_dynamic_media(inner),
        _ => false,
    })
}

/// Renders an unmasked `Composition` (composite component) via the Transform-Invariant Per-Node
/// VRAM Layer Cache so static or outer-animated composite components rasterize **once** instead
/// of re-rendering all nested Vello sub-layers every frame.
#[allow(clippy::too_many_arguments)]
pub(crate) fn try_composite_composition_cached<'f>(
    item: &RenderItem,
    doc_w: u32,
    doc_h: u32,
    out_w: u32,
    out_h: u32,
    sx_scale: f32,
    sy_scale: f32,
    parent_tr: Option<Affine>,
    assets: &AssetStore<'_>,
    frames: &mut Option<&mut (dyn FrameProvider + 'f)>,
    engine: &GpuEngine,
    fonts: &mut FontRegistry,
    cache: &mut VectorCache,
    filters: &[GpuEffectOp],
    opacity: f32,
    scene: &mut vello::Scene,
    gpu_accum: &mut GpuAccumState<'_>,
) -> Result<bool, String> {
    if out_w.max(out_h) < 512
        || !item.masks.is_empty()
        || item.style.crop.is_some()
        || item.style.warp.as_ref().is_some_and(|w| w.is_valid())
    {
        return Ok(false);
    }
    let ResolvedContent::Composition { ref plan, .. } = item.content else {
        return Ok(false);
    };
    // Skip caching compositions that contain live video/effects/transitions (frame-unique)
    if plan_has_dynamic_media(plan) {
        return Ok(false);
    }
    let (lbw, lbh) = unwarped_item_size(item);
    if lbw <= 0.5 || lbh <= 0.5 {
        return Ok(false);
    }
    let tr = if let Some(ptr) = parent_tr {
        ptr * build_item_affine(item, 0.0, 0.0, 1.0, 1.0, doc_w, assets.elements, fonts, cache)
    } else {
        build_item_affine(
            item,
            0.0,
            0.0,
            sx_scale as f64,
            sy_scale as f64,
            doc_w,
            assets.elements,
            fonts,
            cache,
        )
    };
    try_composite_cached_layer_quad(
        item,
        lbw * 0.5,
        lbh * 0.5,
        tr,
        doc_w,
        doc_h,
        out_w,
        out_h,
        sx_scale,
        sy_scale,
        assets,
        frames,
        engine,
        fonts,
        cache,
        filters,
        opacity,
        scene,
        gpu_accum,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use rona_core::{
        evaluate_scene, Content, EvalContext, Node, Rect2D, ResolvedShapeGeometry, Scene,
        ShapeGeometry, TextDoc, Vec2,
    };

    fn make_sample_text_item(text: &str) -> RenderItem {
        let mut scene = Scene::new("test", 1920, 1080, 30);
        scene.root.children.push(Node::new("Title", Content::Text(TextDoc::plain(text))));
        let plan = evaluate_scene(&scene, 0.0, &EvalContext::default());
        plan.items.into_iter().find(|it| matches!(it.content, ResolvedContent::Text(_))).expect("evaluated text item")
    }

    fn make_sample_shape_item(geom: ShapeGeometry) -> RenderItem {
        let mut scene = Scene::new("test", 1920, 1080, 30);
        scene.root.children.push(Node::new("Badge", Content::shape(geom)));
        let plan = evaluate_scene(&scene, 0.0, &EvalContext::default());
        plan.items.into_iter().find(|it| matches!(it.content, ResolvedContent::Shape(_))).expect("evaluated shape item")
    }

    #[test]
    fn layer_cache_key_is_invariant_to_transform_opacity_and_blend_mode() {
        let a = make_sample_text_item("Hello Rona");
        let mut b = a.clone();
        b.world_pos = Vec2::new(640.0, 360.0);
        b.world_bounds = Rect2D::new(440.0, 320.0, 840.0, 400.0);
        b.world_matrix = [0.8, 0.2, -0.2, 0.8, 440.0, 320.0];
        b.scale = Vec2::new(0.85, 0.85);
        b.rotation = 15.0;
        b.opacity = 0.42;
        b.style.blend_mode = BlendMode::Screen;

        let ka = compute_layer_cache_key(&a, 512, 128, 220.0, 60.0);
        let kb = compute_layer_cache_key(&b, 512, 128, 220.0, 60.0);
        assert_eq!(ka, kb, "moving/rotating/fading an item must reuse its cached layer key");

        let mut c = a.clone();
        if let ResolvedContent::Text(ref mut doc) = c.content {
            doc.spans[0].text = "Hello World".to_string();
        }
        let kc = compute_layer_cache_key(&c, 512, 128, 220.0, 60.0);
        assert_ne!(ka, kc, "changing text content must invalidate the layer cache key");
    }

    #[test]
    fn layer_cache_key_tracks_shape_content_changes() {
        let shape_a = make_sample_shape_item(ShapeGeometry::Rect);
        let mut shape_b = shape_a.clone();
        shape_b.world_pos = Vec2::new(900.0, 500.0);
        shape_b.rotation = 45.0;
        shape_b.opacity = 0.5;
        assert_eq!(
            compute_layer_cache_key(&shape_a, 256, 256, 100.0, 100.0),
            compute_layer_cache_key(&shape_b, 256, 256, 100.0, 100.0)
        );
        shape_b.content = ResolvedContent::Shape(ResolvedShapeGeometry::Ellipse);
        assert_ne!(
            compute_layer_cache_key(&shape_a, 256, 256, 100.0, 100.0),
            compute_layer_cache_key(&shape_b, 256, 256, 100.0, 100.0)
        );
    }

    #[test]
    fn raster_scale_quantization_keeps_pop_in_animations_in_single_tier() {
        assert_eq!(quantize_layer_raster_scale(0.1), 1.0);
        assert_eq!(quantize_layer_raster_scale(0.5), 1.0);
        assert_eq!(quantize_layer_raster_scale(1.0), 1.0);
        assert_eq!(quantize_layer_raster_scale(1.04), 1.0);
        assert_eq!(quantize_layer_raster_scale(1.3), 1.5);
        assert_eq!(quantize_layer_raster_scale(1.8), 2.0);
        assert_eq!(quantize_layer_raster_scale(2.5), 3.0);
        assert_eq!(quantize_layer_raster_scale(4.5), 4.0);
    }

    #[test]
    fn gpu_fast_paths_activate_for_text_only_scenes_at_hd_and_vertical() {
        use crate::pipeline::planner::plan_benefits_from_gpu_fast_paths;
        let mut scene = Scene::new("text_only", 1080, 1920, 30);
        let mut t = Node::new("subtitle", Content::Text(TextDoc::plain("Halo Dunia")));
        t.id = uuid::Uuid::from_u128(99);
        scene.root.children.push(t);
        let plan = evaluate_scene(&scene, 0.0, &EvalContext::new());
        assert!(plan_benefits_from_gpu_fast_paths(&plan, 1080, 1920));
        assert!(plan_benefits_from_gpu_fast_paths(&plan, 405, 720));
        assert!(!plan_benefits_from_gpu_fast_paths(&plan, 256, 256));
    }

    #[test]
    fn measure_text_doc_bounds_cache_returns_identical_metrics() {
        let mut fonts = FontRegistry::new();
        let doc = TextDoc::plain("Halo Export Cepat");
        let first = crate::text::layout::measure_text_doc_bounds(&doc, Some(800.0), None, &mut fonts);
        let second = crate::text::layout::measure_text_doc_bounds(&doc, Some(800.0), None, &mut fonts);
        assert_eq!(first, second);
        assert!(first.0 >= 48.0 && first.1 >= 24.0);
    }
}
