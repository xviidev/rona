//! GPU-accelerated video quad (NV12/RGBA affine PiP + SDF rounded corners + crop) compositing.

use super::compositing::GpuAccumState;
use crate::gpu::color::VideoQuadParams;
use crate::gpu::GpuEngine;
use crate::provider::{AssetStore, FrameProvider};
use crate::registry::GpuEffectOp;
use crate::text::fonts::FontRegistry;
use crate::vector::cache::VectorCache;
use crate::vector::shapes::{build_item_affine, effective_crop_bounds};
use rona_core::RenderItem;
use uuid::Uuid;
use vello::kurbo::Affine;

/// Builds `VideoQuadParams` matching `build_item_affine` + `effective_crop_bounds` + `corner_radius`.
#[allow(clippy::too_many_arguments)]
pub(crate) fn try_build_video_quad_params(
    item: &RenderItem,
    doc_w: u32,
    _out_w: u32,
    _out_h: u32,
    sx_scale: f32,
    sy_scale: f32,
    parent_tr: Option<Affine>,
    assets: &AssetStore<'_>,
    fonts: &mut FontRegistry,
    cache: &mut VectorCache,
) -> Option<(Uuid, u32, u32, rona_core::MediaFit, f64, VideoQuadParams)> {
    let (aid, bw, bh, fit, media_time) = super::planner::gpu_video_quad_params(item)?;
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
    let det = tr.determinant();
    if !det.is_finite() || det.abs() < 1e-10 {
        return None;
    }
    let inv = tr.inverse().as_coeffs();
    if inv.iter().any(|v| !v.is_finite()) {
        return None;
    }
    let (cl, cr, ct, cb) = effective_crop_bounds(item);
    let base_w = (bw * sx_scale).round().max(1.0) as u32;
    let base_h = (bh * sy_scale).round().max(1.0) as u32;
    Some((
        aid,
        base_w,
        base_h,
        fit,
        media_time,
        VideoQuadParams {
            inv_a: inv[0] as f32,
            inv_b: inv[1] as f32,
            inv_c: inv[2] as f32,
            inv_d: inv[3] as f32,
            inv_e: inv[4] as f32,
            inv_f: inv[5] as f32,
            lbw: bw,
            lbh: bh,
            crop: [cl as f32, cr as f32, ct as f32, cb as f32],
            radii: item.style.corners.radius,
        },
    ))
}

/// Attempts to composite an unmasked Video item directly on GPU via `video_quad.wgsl`
/// (from zero-copy `wgpu::TextureView` or NV12), bypassing Vello completely.
/// Returns `Ok(true)` if rendered on GPU, or `Ok(false)` to fall back to Vello.
#[allow(clippy::too_many_arguments)]
pub(crate) fn try_composite_gpu_video_quad<'f>(
    item: &RenderItem,
    doc_w: u32,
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
    if !item.masks.is_empty() {
        return Ok(false);
    }
    let Some((aid, base_w, base_h, fit, media_time, quad)) = try_build_video_quad_params(
        item, doc_w, out_w, out_h, sx_scale, sy_scale, parent_tr, assets, fonts, cache,
    ) else {
        return Ok(false);
    };
    let Some(fp) = frames.as_deref_mut() else {
        return Ok(false);
    };
    if let Some((tex_view, src_w, src_h)) =
        fp.sample_video_texture_fit(aid, media_time, base_w, base_h, fit)
    {
        gpu_accum.flush_scene(engine, scene, out_w, out_h)?;
        engine.gpu_accum_composite_video_quad_texture(
            &tex_view,
            src_w,
            src_h,
            out_w,
            out_h,
            quad,
            filters,
            item.style.blend_mode,
            opacity,
        )?;
        return Ok(true);
    }
    if let Some((src_w, src_h, nv12, bt709, tv_range)) =
        fp.sample_video_frame_nv12_native(aid, media_time)
    {
        let src_aspect = src_w.max(1) as f32 / src_h.max(1) as f32;
        let box_aspect = quad.lbw.max(1.0) / quad.lbh.max(1.0);
        let aspect_matches = (src_aspect - box_aspect).abs() <= 0.015 * src_aspect.max(1.0);
        let can_direct_quad = fit == rona_core::MediaFit::Fill || aspect_matches;
        if can_direct_quad
            && src_w >= 4
            && src_h >= 2
            && src_w % 4 == 0
            && src_h % 2 == 0
            && nv12.len() >= (src_w as usize) * (src_h as usize) * 3 / 2
        {
            gpu_accum.flush_scene(engine, scene, out_w, out_h)?;
            engine.gpu_accum_composite_video_quad_nv12(
                &nv12,
                src_w,
                src_h,
                bt709,
                tv_range,
                out_w,
                out_h,
                quad,
                filters,
                item.style.blend_mode,
                opacity,
            )?;
            return Ok(true);
        }
    }
    if base_w % 4 == 0 && base_h % 2 == 0 {
        if let Some((nv12, bt709, tv_range)) =
            fp.sample_video_frame_nv12_fit(aid, media_time, base_w, base_h, fit)
        {
            if nv12.len() >= (base_w as usize) * (base_h as usize) * 3 / 2 {
                gpu_accum.flush_scene(engine, scene, out_w, out_h)?;
                engine.gpu_accum_composite_video_quad_nv12(
                    &nv12,
                    base_w,
                    base_h,
                    bt709,
                    tv_range,
                    out_w,
                    out_h,
                    quad,
                    filters,
                    item.style.blend_mode,
                    opacity,
                )?;
                return Ok(true);
            }
        }
    }
    Ok(false)
}

/// Attempts to composite an unmasked static `Content::Image` item directly on GPU via
/// `video_quad.wgsl` using the VRAM-cached texture in `pool.asset_tex_cache` (0 Vello!).
/// Falls back to Vello for strokes, shadows, warps, corner smoothing, or aspect-mismatched Cover/None.
#[allow(clippy::too_many_arguments)]
pub(crate) fn try_composite_gpu_image_quad(
    item: &rona_core::RenderItem,
    doc_w: u32,
    out_w: u32,
    out_h: u32,
    sx_scale: f32,
    sy_scale: f32,
    parent_tr: Option<Affine>,
    assets: &AssetStore<'_>,
    engine: &GpuEngine,
    fonts: &mut FontRegistry,
    cache: &mut VectorCache,
    filters: &[GpuEffectOp],
    opacity: f32,
    scene: &mut vello::Scene,
    gpu_accum: &mut GpuAccumState<'_>,
) -> Result<bool, String> {
    if !item.masks.is_empty()
        || !item.style.strokes.is_empty()
        || !item.style.shadows.is_empty()
        || item.style.corners.smoothing >= 0.01
        || item.style.warp.as_ref().is_some_and(|w| w.is_valid())
    {
        return Ok(false);
    }
    let rona_core::ResolvedContent::Image {
        asset_id,
        ref src,
        fit,
        ..
    } = item.content
    else {
        return Ok(false);
    };
    let bw = item.local_bounds.width();
    let bh = item.local_bounds.height();
    if bw <= 0.5 || bh <= 0.5 {
        return Ok(false);
    }

    let cache_id = asset_id.unwrap_or_else(|| {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        src.hash(&mut h);
        Uuid::from_u128(h.finish() as u128)
    });
    let img_opt = asset_id
        .and_then(|aid| assets.asset_path(aid))
        .and_then(|path| cache.load_image(cache_id, path))
        .or_else(|| {
            if !src.is_empty() {
                if let Some(bytes) = assets.bundled_asset(src.as_str()) {
                    return cache.load_image_from_bytes(cache_id, bytes);
                }
                let p = std::path::PathBuf::from(src);
                if p.exists() {
                    return cache.load_image(cache_id, &p);
                }
            }
            None
        });
    let Some(img) = img_opt else {
        return Ok(false);
    };
    let sw = img.width.max(1) as f32;
    let sh = img.height.max(1) as f32;
    let src_aspect = sw / sh;
    let box_aspect = bw / bh;
    let aspect_matches = (src_aspect - box_aspect).abs() <= 0.015 * src_aspect.max(1.0);
    let has_radii = item.style.corners.radius.iter().any(|&r| r > 0.01);
    let (cl, cr, ct, cb) = effective_crop_bounds(item);
    let is_cropped = cl > 0.001 || cr < 0.999 || ct > 0.001 || cb < 0.999;

    let (eff_bw, eff_bh, eff_crop, eff_radii) = match fit {
        rona_core::MediaFit::Fill => (bw, bh, [cl as f32, cr as f32, ct as f32, cb as f32], item.style.corners.radius),
        rona_core::MediaFit::Cover if aspect_matches => {
            (bw, bh, [cl as f32, cr as f32, ct as f32, cb as f32], item.style.corners.radius)
        }
        rona_core::MediaFit::Contain if aspect_matches => {
            (bw, bh, [cl as f32, cr as f32, ct as f32, cb as f32], item.style.corners.radius)
        }
        rona_core::MediaFit::Contain if !has_radii && !is_cropped => {
            let s = (bw / sw).min(bh / sh);
            ((sw * s).max(1.0), (sh * s).max(1.0), [0.0, 1.0, 0.0, 1.0], [0.0; 4])
        }
        _ => return Ok(false),
    };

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
    let det = tr.determinant();
    if !det.is_finite() || det.abs() < 1e-10 {
        return Ok(false);
    }
    let inv = tr.inverse().as_coeffs();
    if inv.iter().any(|v| !v.is_finite()) {
        return Ok(false);
    }
    let quad = VideoQuadParams {
        inv_a: inv[0] as f32,
        inv_b: inv[1] as f32,
        inv_c: inv[2] as f32,
        inv_d: inv[3] as f32,
        inv_e: inv[4] as f32,
        inv_f: inv[5] as f32,
        lbw: eff_bw,
        lbh: eff_bh,
        crop: eff_crop,
        radii: eff_radii,
    };
    let tc = tr.as_coeffs();
    let tr_sx = tc[0].hypot(tc[1]);
    let tr_sy = tc[2].hypot(tc[3]);
    let (mw, mh, mrgba) = img.select_mip(eff_bw as f64 * tr_sx, eff_bh as f64 * tr_sy);
    let tex_cache_key = (std::sync::Arc::as_ptr(&mrgba) as u64)
        ^ ((mw as u64) << 32)
        ^ ((mh as u64) << 16);

    gpu_accum.flush_scene(engine, scene, out_w, out_h)?;
    engine.gpu_accum_composite_cached_rgba_quad(
        tex_cache_key,
        &mrgba,
        mw,
        mh,
        out_w,
        out_h,
        quad,
        filters,
        item.style.blend_mode,
        opacity,
    )?;
    Ok(true)
}

