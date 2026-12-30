//! GPU-resident SDF and raster alpha/luminance masking pipeline.

use super::compositing::draw_item_into_scene;
use super::video_quad::try_build_video_quad_params;
use crate::gpu::color::VideoQuadParams;
use crate::gpu::masks::{GpuMaskLayer, GpuMaskSource, GpuMaskTarget, SdfMaskDesc};
use crate::gpu::GpuEngine;
use crate::provider::{AssetStore, FrameProvider};
use crate::registry::GpuEffectOp;
use crate::text::fonts::FontRegistry;
use crate::vector::cache::VectorCache;
use crate::vector::shapes::{build_item_affine, effective_crop_bounds};
use rona_core::{BlendMode, Paint, RenderItem, ResolvedContent, ResolvedShapeGeometry};
use std::sync::Arc;
use vello::kurbo::Affine;

/// Attempts to lower a primitive `ResolvedMask` (`Rect`/`RoundedRect`/`Circle`/`Ellipse`/`Polygon` 3..16 verts)
/// into an Analytic GPU SDF descriptor (`SdfMaskDesc`) — 0 Vello, 0 Gaussian blur pass!
#[allow(clippy::too_many_arguments)]
fn try_build_sdf_mask_desc(
    resolved_mask: &rona_core::ResolvedMask,
    doc_w: u32,
    _out_w: u32,
    _out_h: u32,
    sx_scale: f32,
    sy_scale: f32,
    parent_tr: Option<Affine>,
    assets: &AssetStore<'_>,
    fonts: &mut FontRegistry,
    cache: &mut VectorCache,
) -> Option<SdfMaskDesc> {
    if !matches!(
        resolved_mask.kind,
        rona_core::MaskKind::Alpha | rona_core::MaskKind::InvertedAlpha
    ) {
        return None;
    }
    let m_item = &resolved_mask.item;
    if !m_item.style.strokes.is_empty()
        || !m_item.style.shadows.is_empty()
        || !m_item.masks.is_empty()
    {
        return None;
    }

    let solid_fill_alpha = |fills: &[Paint]| -> Option<f32> {
        match fills.first() {
            Some(Paint::Solid(col)) => col.to_rgba8().map(|c| c[3] as f32 / 255.0),
            _ => None,
        }
    };

    let (cl, cr, ct, cb) = effective_crop_bounds(m_item);
    let is_cropped = cl > 0.001 || cr < 0.999 || ct > 0.001 || cb < 0.999;

    let (shape_kind, fill_a, shape_a, shape_b, verts, vert_count) = match &m_item.content {
        ResolvedContent::Shape(ResolvedShapeGeometry::Rect) => {
            let fa = solid_fill_alpha(&m_item.style.fills)?;
            let rw = m_item.local_bounds.width() as f64;
            let rh = m_item.local_bounds.height() as f64;
            let x0 = -0.5 * rw + cl * rw;
            let x1 = -0.5 * rw + cr * rw;
            let y0 = -0.5 * rh + ct * rh;
            let y1 = -0.5 * rh + cb * rh;
            let hw = ((x1 - x0) * 0.5).max(0.0) as f32;
            let hh = ((y1 - y0) * 0.5).max(0.0) as f32;
            let cx = ((x0 + x1) * 0.5) as f32;
            let cy = ((y0 + y1) * 0.5) as f32;
            let mut radii = [0.0_f32; 4];
            for i in 0..4 {
                radii[i] = m_item.style.corners.radius[i].max(0.0);
            }
            (0u32, fa, [hw, hh, cx, cy], radii, [[0.0; 2]; 16], 0u32)
        }
        ResolvedContent::Shape(ResolvedShapeGeometry::Ellipse) => {
            if is_cropped {
                return None;
            }
            let fa = solid_fill_alpha(&m_item.style.fills)?;
            let rx = (m_item.local_bounds.width() * 0.5).max(0.0);
            let ry = (m_item.local_bounds.height() * 0.5).max(0.0);
            if (rx - ry).abs() < 0.01 {
                (1u32, fa, [rx, 0.0, 0.0, 0.0], [0.0; 4], [[0.0; 2]; 16], 0u32)
            } else {
                (2u32, fa, [rx, ry, 0.0, 0.0], [0.0; 4], [[0.0; 2]; 16], 0u32)
            }
        }
        ResolvedContent::Shape(ResolvedShapeGeometry::Polygon {
            sides,
            inner_radius,
            corner_rounding,
        }) => {
            let count = (*sides).max(3) as usize;
            let total = if inner_radius.is_some() { count * 2 } else { count };
            if is_cropped || *corner_rounding > 0.01 || !(3..=16).contains(&total) {
                return None;
            }
            let fa = solid_fill_alpha(&m_item.style.fills)?;
            let outer_r = (m_item.local_bounds.width().min(m_item.local_bounds.height()) * 0.5).max(0.0);
            let mut v = [[0.0_f32; 2]; 16];
            for (i, slot) in v.iter_mut().enumerate().take(total) {
                let r = if let Some(ir) = inner_radius {
                    if i.is_multiple_of(2) {
                        outer_r
                    } else if *ir <= 1.0 {
                        outer_r * (*ir).clamp(0.05, 0.99)
                    } else {
                        (*ir).min(outer_r * 0.99)
                    }
                } else {
                    outer_r
                } as f64;
                let a = -std::f64::consts::FRAC_PI_2
                    + (i as f64 / total as f64) * std::f64::consts::TAU;
                *slot = [(r * a.cos()) as f32, (r * a.sin()) as f32];
            }
            (3u32, fa, [0.0; 4], [0.0; 4], v, total as u32)
        }
        _ => return None,
    };

    let mask_tr = if let Some(ptr) = parent_tr {
        ptr * build_item_affine(
            m_item,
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
            m_item,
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
    let det = mask_tr.determinant();
    if !det.is_finite() || det.abs() < 1e-10 {
        return None;
    }
    let inv = mask_tr.inverse().as_coeffs();
    if inv.iter().any(|v| !v.is_finite()) {
        return None;
    }

    Some(SdfMaskDesc {
        shape_kind,
        inv_a: inv[0] as f32,
        inv_b: inv[1] as f32,
        inv_c: inv[2] as f32,
        inv_d: inv[3] as f32,
        inv_e: inv[4] as f32,
        inv_f: inv[5] as f32,
        opacity: (m_item.opacity.clamp(0.0, 1.0) * fill_a).clamp(0.0, 1.0),
        shape_a,
        shape_b,
        verts,
        vert_count,
    })
}


/// Composites a masked item 100% GPU-resident in `GpuSurfacePool` (zero mid-frame CPU readbacks).
#[allow(clippy::too_many_arguments)]
pub(crate) fn composite_gpu_masked_item<'f>(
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
    post_filters: &[GpuEffectOp],
    opacity: f32,
) -> Result<(), String> {
    let mut unmasked = item.clone();
    unmasked.masks.clear();
    unmasked.style.blend_mode = BlendMode::Normal;

    enum HeldTarget {
        Nv12FullFrame(Arc<Vec<u8>>, bool, bool),
        Nv12VideoQuad(Arc<Vec<u8>>, u32, u32, bool, bool, VideoQuadParams),
        TextureVideoQuad(wgpu::TextureView, u32, u32, VideoQuadParams),
        Vello(vello::Scene),
    }

    let held_target = if parent_tr.is_none() && out_w.is_multiple_of(4) && out_h.is_multiple_of(2) {
        if let Some((nv12, bt709, tv_range)) =
            super::planner::plain_fullframe_video_params(&unmasked, doc_w, doc_h, true)
                .and_then(|(aid, fit, media_time)| {
                    frames.as_deref_mut().and_then(|fp| {
                        fp.sample_video_frame_nv12_fit(aid, media_time, out_w, out_h, fit)
                    })
                })
                .filter(|(nv12, _, _)| nv12.len() >= (out_w as usize) * (out_h as usize) * 3 / 2)
        {
            Some(HeldTarget::Nv12FullFrame(nv12, bt709, tv_range))
        } else {
            None
        }
    } else {
        None
    };

    let held_target = if let Some(ht) = held_target {
        ht
    } else if let Some((aid, base_w, base_h, fit, media_time, quad)) = try_build_video_quad_params(
        &unmasked, doc_w, out_w, out_h, sx_scale, sy_scale, parent_tr, assets, fonts, cache,
    ) {
        if let Some((tex_view, src_w, src_h)) = frames
            .as_deref_mut()
            .and_then(|fp| fp.sample_video_texture_fit(aid, media_time, base_w, base_h, fit))
        {
            HeldTarget::TextureVideoQuad(tex_view, src_w, src_h, quad)
        } else if base_w % 4 == 0 && base_h % 2 == 0 {
            if let Some((nv12, bt709, tv_range)) = frames
                .as_deref_mut()
                .and_then(|fp| fp.sample_video_frame_nv12_fit(aid, media_time, base_w, base_h, fit))
                .filter(|(nv12, _, _)| nv12.len() >= (base_w as usize) * (base_h as usize) * 3 / 2)
            {
                HeldTarget::Nv12VideoQuad(nv12, base_w, base_h, bt709, tv_range, quad)
            } else {
                let mut s = vello::Scene::new();
                draw_item_into_scene(
                    &mut s, &unmasked, doc_w, doc_h, out_w, out_h, sx_scale, sy_scale, parent_tr,
                    assets, frames, engine, fonts, cache, 1.0, None,
                );
                HeldTarget::Vello(s)
            }
        } else {
            let mut s = vello::Scene::new();
            draw_item_into_scene(
                &mut s, &unmasked, doc_w, doc_h, out_w, out_h, sx_scale, sy_scale, parent_tr,
                assets, frames, engine, fonts, cache, 1.0, None,
            );
            HeldTarget::Vello(s)
        }
    } else {
        let mut s = vello::Scene::new();
        draw_item_into_scene(
            &mut s, &unmasked, doc_w, doc_h, out_w, out_h, sx_scale, sy_scale, parent_tr,
            assets, frames, engine, fonts, cache, 1.0, None,
        );
        HeldTarget::Vello(s)
    };

    let blur_scale = (sx_scale * sy_scale).sqrt().max(0.0);
    let mut gpu_masks: Vec<GpuMaskLayer> = Vec::with_capacity(item.masks.len());
    for resolved_mask in &item.masks {
        let doc_feather = resolved_mask.feather.max(0.0);
        let scaled_feather = doc_feather * blur_scale;

        if let Some(sdf_desc) = try_build_sdf_mask_desc(
            resolved_mask,
            doc_w,
            out_w,
            out_h,
            sx_scale,
            sy_scale,
            parent_tr,
            assets,
            fonts,
            cache,
        ) {
            gpu_masks.push(GpuMaskLayer {
                source: GpuMaskSource::Sdf(sdf_desc),
                kind: resolved_mask.kind,
                mode: resolved_mask.mode,
                feather: scaled_feather,
            });
            continue;
        }

        let (mw, mh) = if out_w >= 960 && scaled_feather >= 8.0 {
            (
                (out_w / 4).max(64).min(out_w),
                (out_h / 4).max(64).min(out_h),
            )
        } else if scaled_feather > 0.5 {
            (
                (out_w / 2).max(64).min(out_w),
                (out_h / 2).max(64).min(out_h),
            )
        } else {
            (out_w.max(1), out_h.max(1))
        };
        let msx = sx_scale * (mw as f32 / out_w.max(1) as f32);
        let msy = sy_scale * (mh as f32 / out_h.max(1) as f32);
        let m_feather = (scaled_feather * (mw as f32 / out_w.max(1) as f32)).max(0.0);
        let m_parent_tr = parent_tr.map(|ptr| {
            Affine::scale_non_uniform(
                mw as f64 / out_w.max(1) as f64,
                mh as f64 / out_h.max(1) as f64,
            ) * ptr
        });
        let mut mask_scene = vello::Scene::new();
        draw_item_into_scene(
            &mut mask_scene,
            &resolved_mask.item,
            doc_w,
            doc_h,
            mw,
            mh,
            msx,
            msy,
            m_parent_tr,
            assets,
            frames,
            engine,
            fonts,
            cache,
            resolved_mask.item.opacity,
            None,
        );
        gpu_masks.push(GpuMaskLayer {
            source: GpuMaskSource::Vello {
                scene: mask_scene,
                width: mw,
                height: mh,
            },
            kind: resolved_mask.kind,
            mode: resolved_mask.mode,
            feather: m_feather,
        });
    }

    let target_ref = match &held_target {
        HeldTarget::Nv12FullFrame(buf, bt709, tv) => GpuMaskTarget::Nv12FullFrame {
            data: buf.as_slice(),
            bt709: *bt709,
            tv_range: *tv,
        },
        HeldTarget::Nv12VideoQuad(buf, sw, sh, bt709, tv, quad) => GpuMaskTarget::Nv12VideoQuad {
            data: buf.as_slice(),
            src_w: *sw,
            src_h: *sh,
            bt709: *bt709,
            tv_range: *tv,
            quad: *quad,
        },
        HeldTarget::TextureVideoQuad(view, sw, sh, quad) => GpuMaskTarget::TextureVideoQuad {
            view,
            src_w: *sw,
            src_h: *sh,
            quad: *quad,
        },
        HeldTarget::Vello(scene) => GpuMaskTarget::Vello(scene),
    };
    engine.gpu_accum_composite_masked_scene(
        target_ref,
        &gpu_masks,
        out_w,
        out_h,
        post_filters,
        item.style.blend_mode,
        opacity,
    )
}

