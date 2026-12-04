use super::planner::item_needs_gpu_mask;
use crate::gpu::color::VideoQuadParams;
use crate::gpu::masks::{GpuMaskLayer, GpuMaskSource, GpuMaskTarget, SdfMaskDesc};
use crate::gpu::GpuEngine;
use crate::provider::{AssetStore, FrameProvider};
use crate::text::fonts::FontRegistry;
use crate::text::layout::{cached_text_doc_bounds, draw_text_doc_into_scene, try_draw_text_doc_glyph_atlas};
use crate::vector::cache::{
    draw_static_rgba_into_scene, draw_transient_video_into_scene, map_blend_mode, VectorCache,
};
use crate::vector::effects::{draw_drop_shadows_for_shape, draw_inner_shadows_for_shape};
use crate::vector::shapes::{
    build_item_affine, build_polygon_path, build_rounded_rect_path,
    build_rounded_rect_path_from_rect, cropped_local_rect, draw_paint_fill, draw_paint_stroke,
    draw_stroke, draw_stroke_with_width, effective_crop_bounds,
    map_stroke_spec,
};
use rona_core::{
    evaluate_rona_with_duration, BlendMode, FillRule, FilterEffect, Paint, RenderItem, RenderPlan,
    ResolvedNodeBody, RonaPackage, StrokeAlign, StrokeSpec,
};
use std::path::PathBuf;
use std::sync::Arc;
use uuid::Uuid;
use vello::kurbo::{self, Affine, Point, Rect, Shape};
use vello::peniko::{Color, Fill, Mix};

/// State for the GPU-resident accumulator (`accum_buf` in `GpuSurfacePool`).
pub(crate) struct GpuAccumState<'a> {
    pub(crate) active: &'a mut bool,
    pub(crate) base_color_rgba: &'a mut [u8; 4],
    pub(crate) scene_has_content: &'a mut bool,
}

impl<'a> GpuAccumState<'a> {
    pub(crate) fn flush_scene(
        &mut self,
        engine: &GpuEngine,
        scene: &mut vello::Scene,
        w: u32,
        h: u32,
    ) -> Result<(), String> {
        if !*self.active {
            engine.gpu_accum_begin(w, h, *self.base_color_rgba)?;
            *self.base_color_rgba = [0, 0, 0, 0];
            *self.active = true;
        }
        if *self.scene_has_content {
            engine.gpu_accum_composite_vello_scene(scene, w, h, &[], BlendMode::Normal, 1.0)?;
            scene.reset();
            *self.scene_has_content = false;
        }
        Ok(())
    }
}

/// Downsample dimensions for `CanvasBackground::BlurredSource` shared between preview and export.
pub fn blurred_bg_dims(w: u32, h: u32) -> (u32, u32) {
    if w <= 360 && h <= 360 {
        return (w.max(1), h.max(1));
    }
    let bw = ((w as f32 * 0.25).round() as u32).clamp(64, w.max(1));
    let bh = ((h as f32 * 0.25).round() as u32).clamp(64, h.max(1));
    (bw, bh)
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn render_canvas_background<'f>(
    scene: &mut vello::Scene,
    engine: &GpuEngine,
    bg: &rona_core::ResolvedCanvasBackground,
    plan: &RenderPlan,
    dw: u32,
    dh: u32,
    w: u32,
    h: u32,
    sx_scale: f32,
    sy_scale: f32,
    assets: &AssetStore<'_>,
    frames: &mut Option<&mut (dyn FrameProvider + 'f)>,
    fonts: &mut FontRegistry,
    cache: &mut VectorCache,
    mut gpu_accum: Option<&mut GpuAccumState<'_>>,
) -> Result<(), String> {
    let full_rect = Rect::new(0.0, 0.0, w as f64, h as f64);
    match bg {
        rona_core::ResolvedCanvasBackground::Paint(paint) => {
            draw_paint_fill(
                scene,
                paint,
                Fill::NonZero,
                Affine::IDENTITY,
                &full_rect,
                full_rect,
                1.0,
            );
            if let Some(ga) = gpu_accum.as_deref_mut() {
                *ga.scene_has_content = true;
            }
        }
        rona_core::ResolvedCanvasBackground::Image {
            asset_id,
            src,
            fit,
            blur,
            opacity,
        } => {
            render_media_bg_item(
                scene,
                engine,
                ResolvedNodeBody::Image {
                    asset_id: *asset_id,
                    src: src.clone(),
                    width: dw as f32,
                    height: dh as f32,
                    fit: *fit,
                    focal_point: [0.5, 0.5],
                    corner_radius: [0.0; 4],
                },
                *blur,
                *opacity,
                None,
                dw,
                dh,
                w,
                h,
                sx_scale,
                sy_scale,
                assets,
                frames,
                fonts,
                cache,
                gpu_accum,
            )?;
        }
        rona_core::ResolvedCanvasBackground::Video {
            asset_id,
            src,
            fit,
            media_time,
            blur,
            opacity,
        } => {
            render_media_bg_item(
                scene,
                engine,
                ResolvedNodeBody::Video {
                    asset_id: *asset_id,
                    src: src.clone(),
                    width: dw as f32,
                    height: dh as f32,
                    fit: *fit,
                    media_time: *media_time,
                    speed: 1.0,
                    volume: 0.0,
                    muted: true,
                },
                *blur,
                *opacity,
                None,
                dw,
                dh,
                w,
                h,
                sx_scale,
                sy_scale,
                assets,
                frames,
                fonts,
                cache,
                gpu_accum,
            )?;
        }
        rona_core::ResolvedCanvasBackground::BlurredSource {
            blur,
            opacity,
            tint,
        } => {
            if let Some((aid, media_time, vw, vh, fit)) = plan.items.iter().find_map(|it| match &it.body {
                ResolvedNodeBody::Video {
                    asset_id: Some(aid),
                    width,
                    height,
                    fit,
                    media_time,
                    ..
                } => Some((*aid, *media_time, *width, *height, *fit)),
                _ => None,
            }) {
                let vw_u = (vw * sx_scale).round().max(2.0) as u32;
                let vh_u = (vh * sy_scale).round().max(2.0) as u32;
                if vw_u % 4 == 0 && vh_u % 2 == 0 {
                    if let Some((nv12, bt709, tv_range)) = frames
                        .as_deref_mut()
                        .and_then(|fp| fp.sample_video_frame_nv12_fit(aid, media_time, vw_u, vh_u, fit))
                    {
                        if nv12.len() >= (vw_u as usize) * (vh_u as usize) * 3 / 2 {
                            let blur_scale = ((sx_scale + sy_scale) * 0.5).max(0.01);
                            let scaled_blur = (*blur * blur_scale).max(0.0);
                            let (bw, bh) = if scaled_blur > 0.5 {
                                blurred_bg_dims(w, h)
                            } else {
                                (w, h)
                            };
                            let op = opacity.clamp(0.0, 1.0);
                            if op > 0.004 {
                                if let Some(ga) = gpu_accum.as_deref_mut() {
                                    if ga.flush_scene(engine, scene, w, h).is_ok()
                                        && engine
                                            .gpu_accum_composite_blurred_nv12(
                                                &nv12,
                                                vw_u,
                                                vh_u,
                                                bt709,
                                                tv_range,
                                                bw,
                                                bh,
                                                w,
                                                h,
                                                scaled_blur,
                                                op,
                                            )
                                            .is_ok()
                                    {
                                        if let Some(tint_hex) = tint {
                                            if let Some(rgba) = rona_core::parse_hex_rgba(tint_hex) {
                                                let bg_rect = vello::kurbo::Rect::new(0.0, 0.0, w as f64, h as f64);
                                                scene.fill(
                                                    Fill::NonZero,
                                                    Affine::IDENTITY,
                                                    Color::from_rgba8(rgba[0], rgba[1], rgba[2], rgba[3]),
                                                    None,
                                                    &bg_rect,
                                                );
                                                *ga.scene_has_content = true;
                                            }
                                        }
                                        return Ok(());
                                    }
                                }
                            }
                        }
                    }
                }
            }
            let source_body = plan.items.iter().find_map(|it| match &it.body {
                ResolvedNodeBody::Video {
                    asset_id,
                    src,
                    media_time,
                    speed,
                    ..
                } => Some(ResolvedNodeBody::Video {
                    asset_id: *asset_id,
                    src: src.clone(),
                    width: dw as f32,
                    height: dh as f32,
                    fit: rona_core::MediaFit::Cover,
                    media_time: *media_time,
                    speed: *speed,
                    volume: 0.0,
                    muted: true,
                }),
                ResolvedNodeBody::Image { asset_id, src, .. } => Some(ResolvedNodeBody::Image {
                    asset_id: *asset_id,
                    src: src.clone(),
                    width: dw as f32,
                    height: dh as f32,
                    fit: rona_core::MediaFit::Cover,
                    focal_point: [0.5, 0.5],
                    corner_radius: [0.0; 4],
                }),
                _ => None,
            });
            if let Some(body) = source_body {
                render_media_bg_item(
                    scene,
                    engine,
                    body,
                    *blur,
                    *opacity,
                    tint.as_deref(),
                    dw,
                    dh,
                    w,
                    h,
                    sx_scale,
                    sy_scale,
                    assets,
                    frames,
                    fonts,
                    cache,
                    gpu_accum,
                )?;
            } else if let Some(hex) = tint.as_deref() {
                draw_paint_fill(
                    scene,
                    &Paint::Solid(hex.to_string()),
                    Fill::NonZero,
                    Affine::IDENTITY,
                    &full_rect,
                    full_rect,
                    *opacity,
                );
                if let Some(ga) = gpu_accum.as_deref_mut() {
                    *ga.scene_has_content = true;
                }
            }
        }
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn render_media_bg_item<'f>(
    scene: &mut vello::Scene,
    engine: &GpuEngine,
    body: ResolvedNodeBody,
    blur: f32,
    opacity: f32,
    tint: Option<&str>,
    dw: u32,
    dh: u32,
    w: u32,
    h: u32,
    sx_scale: f32,
    sy_scale: f32,
    assets: &AssetStore<'_>,
    frames: &mut Option<&mut (dyn FrameProvider + 'f)>,
    fonts: &mut FontRegistry,
    cache: &mut VectorCache,
    mut gpu_accum: Option<&mut GpuAccumState<'_>>,
) -> Result<(), String> {
    let op = opacity.clamp(0.0, 1.0);
    if op <= 0.004 {
        return Ok(());
    }
    #[allow(deprecated)]
    let synthetic = RenderItem {
        node_id: Uuid::nil(),
        kind: rona_core::RonaKind::Element,
        name: "__canvas_bg".to_string(),
        local_time: 0.0,
        duration: 0.0,
        z_index: i32::MIN,
        world_x: 0.0,
        world_y: 0.0,
        scale_x: 1.0,
        scale_y: 1.0,
        rotation_deg: 0.0,
        skew_x: 0.0,
        skew_y: 0.0,
        anchor_x: 0.5,
        anchor_y: 0.5,
        opacity: op,
        filters: Vec::new(),
        transform: rona_core::EvalTransform::default(),
        style: rona_core::RonaStyle::default(),
        masks: Vec::new(),
        body,
    };
    if blur > 0.5 {
        let (bw, bh) = blurred_bg_dims(w, h);
        let bsx = sx_scale * (bw as f32 / w.max(1) as f32);
        let bsy = sy_scale * (bh as f32 / h.max(1) as f32);
        let scaled_blur = (blur * (bw as f32 / w.max(1) as f32)).max(0.5);
        let mut sub_scene = vello::Scene::new();
        draw_item_into_scene(
            &mut sub_scene,
            &synthetic,
            dw,
            dh,
            bw,
            bh,
            bsx,
            bsy,
            None,
            assets,
            frames,
            engine,
            fonts,
            cache,
            1.0,
            None,
        );
        if let Some(ga) = gpu_accum.as_deref_mut() {
            // 100% GPU-resident: blur at bw x bh + bilinear upsample directly into accum_buf (0 CPU readbacks)
            ga.flush_scene(engine, scene, w, h)?;
            engine.gpu_accum_composite_blurred_bg(&sub_scene, bw, bh, w, h, scaled_blur, op)?;
        }
    } else {
        draw_item_into_scene(
            scene,
            &synthetic,
            dw,
            dh,
            w,
            h,
            sx_scale,
            sy_scale,
            None,
            assets,
            frames,
            engine,
            fonts,
            cache,
            op,
            None,
        );
        if let Some(ga) = gpu_accum.as_deref_mut() {
            *ga.scene_has_content = true;
        }
    }
    if let Some(hex) = tint {
        let full_rect = Rect::new(0.0, 0.0, w as f64, h as f64);
        let tint_alpha = if hex.trim().len() <= 7 { 0.45 * op } else { op };
        draw_paint_fill(
            scene,
            &Paint::Solid(hex.to_string()),
            Fill::NonZero,
            Affine::IDENTITY,
            &full_rect,
            full_rect,
            tint_alpha,
        );
        if let Some(ga) = gpu_accum.as_deref_mut() {
            *ga.scene_has_content = true;
        }
    }
    Ok(())
}

/// Builds `VideoQuadParams` matching `build_item_affine` + `effective_crop_bounds` + `corner_radius`.
#[allow(clippy::too_many_arguments)]
pub(crate) fn try_build_video_quad_params(
    item: &RenderItem,
    doc_w: u32,
    out_w: u32,
    out_h: u32,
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
            out_w as f64 * 0.5,
            out_h as f64 * 0.5,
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
            radii: item.style.corner_radius,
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
    filters: &[FilterEffect],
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

/// Attempts to lower a primitive `ResolvedMask` (`Rect`/`RoundedRect`/`Circle`/`Ellipse`/`Polygon` 3..16 verts)
/// into an Analytic GPU SDF descriptor (`SdfMaskDesc`) — 0 Vello, 0 Gaussian blur pass!
#[allow(clippy::too_many_arguments)]
fn try_build_sdf_mask_desc(
    resolved_mask: &rona_core::ResolvedMask,
    doc_w: u32,
    out_w: u32,
    out_h: u32,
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
        || !m_item.style.drop_shadows.is_empty()
        || !m_item.style.inner_shadows.is_empty()
        || !m_item.masks.is_empty()
        || !m_item
            .filters
            .iter()
            .all(|f| matches!(f, FilterEffect::Blur { .. }))
    {
        return None;
    }

    let solid_fill_alpha = |fill: &Option<Paint>| -> Option<f32> {
        match fill {
            Some(Paint::Solid(hex)) => rona_core::parse_hex_rgba(hex).map(|c| c[3] as f32 / 255.0),
            _ => None,
        }
    };

    let (cl, cr, ct, cb) = effective_crop_bounds(m_item);
    let is_cropped = cl > 0.001 || cr < 0.999 || ct > 0.001 || cb < 0.999;

    let (shape_kind, fill_a, shape_a, shape_b, verts, vert_count) = match &m_item.body {
        ResolvedNodeBody::Rect {
            width,
            height,
            corner_radius,
            fill,
            ..
        } => {
            let fa = solid_fill_alpha(fill)?;
            let rw = *width as f64;
            let rh = *height as f64;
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
                radii[i] = corner_radius[i].max(m_item.style.corner_radius[i]).max(0.0);
            }
            (0u32, fa, [hw, hh, cx, cy], radii, [[0.0; 2]; 16], 0u32)
        }
        ResolvedNodeBody::Circle { radius, fill, .. } => {
            if is_cropped {
                return None;
            }
            let fa = solid_fill_alpha(fill)?;
            (1u32, fa, [radius.max(0.0), 0.0, 0.0, 0.0], [0.0; 4], [[0.0; 2]; 16], 0u32)
        }
        ResolvedNodeBody::Ellipse { rx, ry, fill, .. } => {
            if is_cropped {
                return None;
            }
            let fa = solid_fill_alpha(fill)?;
            (2u32, fa, [rx.max(0.0), ry.max(0.0), 0.0, 0.0], [0.0; 4], [[0.0; 2]; 16], 0u32)
        }
        ResolvedNodeBody::Polygon {
            sides,
            radius,
            inner_radius,
            corner_rounding,
            fill,
            ..
        } => {
            let count = (*sides).max(3) as usize;
            let total = if inner_radius.is_some() { count * 2 } else { count };
            if is_cropped || *corner_rounding > 0.01 || total < 3 || total > 16 {
                return None;
            }
            let fa = solid_fill_alpha(fill)?;
            let mut v = [[0.0_f32; 2]; 16];
            for i in 0..total {
                let r = if let Some(ir) = inner_radius {
                    if i % 2 == 0 { *radius } else { *ir }
                } else {
                    *radius
                } as f64;
                let a = -std::f64::consts::FRAC_PI_2
                    + (i as f64 / total as f64) * std::f64::consts::TAU;
                v[i] = [(r * a.cos()) as f32, (r * a.sin()) as f32];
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
            out_w as f64 * 0.5,
            out_h as f64 * 0.5,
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
        || !item.filters.is_empty()
        || item.style.blend_mode != BlendMode::Normal
        || item.style.crop.is_some()
    {
        return Ok(false);
    }
    let ResolvedNodeBody::Text(ref doc) = item.body else {
        return Ok(false);
    };
    // Never route blurred text shadows through `draw_item_into_scene(..., None)`, which would
    // disable GPU Gaussian blur and render razor-sharp unblurred shadows.
    let has_blurred_shadow = item.style.drop_shadows.iter().any(|sh| sh.blur > 0.5)
        || doc
            .spans
            .iter()
            .any(|sp| sp.drop_shadow.as_ref().is_some_and(|sh| sh.blur > 0.5));
    if has_blurred_shadow {
        return Ok(false);
    }
    // Fast path 1: 100% GPU Glyph Atlas (1 instanced RenderPass draw call, 0 Vello!)
    let tr_atlas = build_item_affine(
        item,
        out_w as f64 * 0.5,
        out_h as f64 * 0.5,
        sx_scale as f64,
        sy_scale as f64,
        doc_w,
        assets.elements,
        fonts,
        cache,
    );
    if !*gpu_accum.scene_has_content {
        if try_draw_text_doc_glyph_atlas(item, doc, tr_atlas, out_w, out_h, opacity, fonts, engine)? {
            return Ok(true);
        }
    }
    let (bw, bh) = cached_text_doc_bounds(doc, fonts);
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
        .drop_shadows
        .iter()
        .map(|sh| sh.blur * 3.0 + sh.offset_x.abs().max(sh.offset_y.abs()) + sh.spread.abs())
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
        .map(|bg| bg.padding_x.max(bg.padding_y))
        .unwrap_or(0.0);
    let pad = (max_stroke * 2.0 + max_shadow + bg_pad + doc.font_size * (0.65 + (max_span_scale - 1.0) * 1.5)) as f64;

    let tr = build_item_affine(
        item,
        out_w as f64 * 0.5,
        out_h as f64 * 0.5,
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
        out_w as f64 * 0.5 - rx0 as f64,
        out_h as f64 * 0.5 - ry0 as f64,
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
    post_filters: &[FilterEffect],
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

    let held_target = if parent_tr.is_none() && out_w % 4 == 0 && out_h % 2 == 0 {
        if let Some((nv12, bt709, tv_range)) =
            super::planner::plain_fullframe_video_params(&unmasked, doc_w, doc_h, true, true)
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

    let blur_scale = ((sx_scale + sy_scale) * 0.5).max(0.01);
    let mut gpu_masks: Vec<GpuMaskLayer> = Vec::with_capacity(item.masks.len());
    for resolved_mask in &item.masks {
        let doc_feather = resolved_mask
            .item
            .filters
            .iter()
            .filter_map(|f| match f {
                FilterEffect::Blur { radius } => Some(radius.max(0.0)),
                _ => None,
            })
            .fold(resolved_mask.feather.max(0.0), f32::max);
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

#[allow(clippy::too_many_arguments)]
pub(crate) fn draw_item_into_scene<'f>(
    scene: &mut vello::Scene,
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
    mut gpu_accum: Option<&mut GpuAccumState<'_>>,
) {
    let op = opacity.clamp(0.0, 1.0);
    if op <= 0.004 {
        return;
    }

    if !item.masks.is_empty() {
        // Luminance or non-rect feathered masks run 100% GPU-resident via `gpu::masks` (zero readback!)
        if item_needs_gpu_mask(item) {
            if let Some(ga) = gpu_accum.as_deref_mut() {
                if ga.flush_scene(engine, scene, out_w, out_h).is_ok()
                    && composite_gpu_masked_item(
                        item,
                        doc_w,
                        doc_h,
                        out_w,
                        out_h,
                        sx_scale,
                        sy_scale,
                        parent_tr,
                        assets,
                        frames,
                        engine,
                        fonts,
                        cache,
                        &[],
                        op,
                    )
                    .is_ok()
                {
                    return;
                }
            }
        }

        // Pure vector alpha / feathered-rect masks stay directly in Vello (also zero readback!)
        let active_masks = &item.masks;
        let full_clip = Rect::new(0.0, 0.0, out_w as f64, out_h as f64);
        let eff_blend = map_blend_mode(item.style.blend_mode);
        scene.push_layer(Fill::NonZero, eff_blend, op, Affine::IDENTITY, &full_clip);
        let mut unmasked = item.clone();
        unmasked.masks.clear();
        unmasked.style.blend_mode = BlendMode::Normal;
        draw_item_into_scene(
            scene,
            &unmasked,
            doc_w,
            doc_h,
            out_w,
            out_h,
            sx_scale,
            sy_scale,
            parent_tr,
            assets,
            frames,
            engine,
            fonts,
            cache,
            1.0,
            None,
        );
        scene.push_layer(
            Fill::NonZero,
            vello::peniko::BlendMode::new(Mix::Normal, vello::peniko::Compose::DestIn),
            1.0,
            Affine::IDENTITY,
            &full_clip,
        );

        let first_inverted = matches!(
            active_masks[0].kind,
            rona_core::MaskKind::InvertedAlpha | rona_core::MaskKind::InvertedLuminance
        );
        let first_sub_mode = active_masks[0].mode == rona_core::MaskCombineMode::Subtract;
        let first_needs_white = first_inverted ^ first_sub_mode;
        if first_needs_white {
            scene.fill(
                Fill::NonZero,
                Affine::IDENTITY,
                Color::WHITE,
                None,
                &full_clip,
            );
        }

        for (idx, resolved_mask) in active_masks.iter().enumerate() {
            let is_inverted = matches!(
                resolved_mask.kind,
                rona_core::MaskKind::InvertedAlpha | rona_core::MaskKind::InvertedLuminance
            );
            let (outer_invert_add, compose_opt) = if idx == 0 {
                if first_needs_white {
                    (false, Some(vello::peniko::Compose::DestOut))
                } else {
                    (false, None)
                }
            } else if is_inverted {
                match resolved_mask.mode {
                    rona_core::MaskCombineMode::Add => {
                        (true, Some(vello::peniko::Compose::DestOut))
                    }
                    rona_core::MaskCombineMode::Intersect => {
                        (false, Some(vello::peniko::Compose::DestOut))
                    }
                    rona_core::MaskCombineMode::Subtract => {
                        (false, Some(vello::peniko::Compose::DestIn))
                    }
                    rona_core::MaskCombineMode::Exclude => {
                        (true, Some(vello::peniko::Compose::Xor))
                    }
                }
            } else {
                match resolved_mask.mode {
                    rona_core::MaskCombineMode::Add => (false, None),
                    rona_core::MaskCombineMode::Subtract => {
                        (false, Some(vello::peniko::Compose::DestOut))
                    }
                    rona_core::MaskCombineMode::Intersect => {
                        (false, Some(vello::peniko::Compose::DestIn))
                    }
                    rona_core::MaskCombineMode::Exclude => {
                        (false, Some(vello::peniko::Compose::Xor))
                    }
                }
            };

            if outer_invert_add {
                scene.push_layer(Fill::NonZero, Mix::Normal, 1.0, Affine::IDENTITY, &full_clip);
                scene.fill(
                    Fill::NonZero,
                    Affine::IDENTITY,
                    Color::WHITE,
                    None,
                    &full_clip,
                );
            }
            if let Some(compose) = compose_opt {
                scene.push_layer(
                    Fill::NonZero,
                    vello::peniko::BlendMode::new(Mix::Normal, compose),
                    1.0,
                    Affine::IDENTITY,
                    &full_clip,
                );
            }

            let doc_feather = resolved_mask
                .item
                .filters
                .iter()
                .filter_map(|f| match f {
                    FilterEffect::Blur { radius } => Some(radius.max(0.0)),
                    _ => None,
                })
                .fold(resolved_mask.feather.max(0.0), f32::max);
            let blur_scale = ((sx_scale + sy_scale) * 0.5).max(0.01);
            let scaled_feather = doc_feather * blur_scale;

            if scaled_feather > 0.5 {
                if let ResolvedNodeBody::Rect {
                    width: rw,
                    height: rh,
                    corner_radius,
                    ..
                } = &resolved_mask.item.body
                {
                    let mask_tr = if let Some(ptr) = parent_tr {
                        ptr * build_item_affine(
                            &resolved_mask.item,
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
                            &resolved_mask.item,
                            out_w as f64 * 0.5,
                            out_h as f64 * 0.5,
                            sx_scale as f64,
                            sy_scale as f64,
                            doc_w,
                            assets.elements,
                            fonts,
                            cache,
                        )
                    };
                    let rect = Rect::new(
                        -*rw as f64 * 0.5,
                        -*rh as f64 * 0.5,
                        *rw as f64 * 0.5,
                        *rh as f64 * 0.5,
                    );
                    let r = (corner_radius[0] as f64)
                        .max(resolved_mask.item.style.corner_radius[0] as f64);
                    let alpha = (resolved_mask.item.opacity.clamp(0.0, 1.0) * 255.0).round() as u8;
                    scene.draw_blurred_rounded_rect(
                        mask_tr,
                        rect,
                        Color::from_rgba8(255, 255, 255, alpha),
                        r,
                        doc_feather as f64,
                    );
                } else {
                    draw_item_into_scene(
                        scene,
                        &resolved_mask.item,
                        doc_w,
                        doc_h,
                        out_w,
                        out_h,
                        sx_scale,
                        sy_scale,
                        parent_tr,
                        assets,
                        frames,
                        engine,
                        fonts,
                        cache,
                        resolved_mask.item.opacity,
                        None,
                    );
                }
            } else {
                draw_item_into_scene(
                    scene,
                    &resolved_mask.item,
                    doc_w,
                    doc_h,
                    out_w,
                    out_h,
                    sx_scale,
                    sy_scale,
                    parent_tr,
                    assets,
                    frames,
                    engine,
                    fonts,
                    cache,
                    resolved_mask.item.opacity,
                    None,
                );
            }

            if compose_opt.is_some() {
                scene.pop_layer();
            }
            if outer_invert_add {
                scene.pop_layer();
            }
        }
        scene.pop_layer();
        scene.pop_layer();
        return;
    }

    let tr = if let Some(ptr) = parent_tr {
        let base = ptr
            * build_item_affine(
                item,
                0.0,
                0.0,
                1.0,
                1.0,
                doc_w,
                assets.elements,
                fonts,
                cache,
            );
        // Standard pivot-sandwich: T(+cw/2, +ch/2) * R * Skew * S * Anchor * T(-cw/2, -ch/2)
        // for SVG Path sub-items whose coordinates live in [0..cw, 0..ch] component viewBox space.
        if matches!(item.body, ResolvedNodeBody::Path { .. }) {
            base * Affine::translate((-(doc_w as f64) * 0.5, -(doc_h as f64) * 0.5))
        } else {
            base
        }
    } else {
        build_item_affine(
            item,
            out_w as f64 * 0.5,
            out_h as f64 * 0.5,
            sx_scale as f64,
            sy_scale as f64,
            doc_w,
            assets.elements,
            fonts,
            cache,
        )
    };

    let eff_blend = item.style.blend_mode;
    let comp_handles_own_opacity = matches!(item.body, ResolvedNodeBody::ComponentRef { .. })
        && eff_blend == BlendMode::Normal
        && item.masks.is_empty()
        && gpu_accum.is_some();
    let text_handles_own_opacity = match &item.body {
        ResolvedNodeBody::Text(doc) => {
            eff_blend == BlendMode::Normal
                && item.masks.is_empty()
                && gpu_accum.is_some()
                && (item.style.drop_shadows.iter().any(|sh| sh.blur > 0.5)
                    || doc
                        .spans
                        .iter()
                        .any(|sp| sp.drop_shadow.as_ref().is_some_and(|sh| sh.blur > 0.5)))
        }
        _ => false,
    };
    let needs_layer = eff_blend != BlendMode::Normal
        || (op < 0.996 && !comp_handles_own_opacity && !text_handles_own_opacity);
    if needs_layer {
        let clip = Rect::new(0.0, 0.0, out_w as f64, out_h as f64);
        scene.push_layer(
            Fill::NonZero,
            map_blend_mode(eff_blend),
            op,
            Affine::IDENTITY,
            &clip,
        );
    }

    let (cl, cr, ct, cb) = effective_crop_bounds(item);
    let is_cropped = cl > 0.001 || cr < 0.999 || ct > 0.001 || cb < 0.999;
    if is_cropped && (cr - cl <= 1e-4 || cb - ct <= 1e-4) {
        if needs_layer {
            scene.pop_layer();
        }
        return;
    }

    let draw_shape_with_style = |scene: &mut vello::Scene,
                                 shape: &kurbo::BezPath,
                                 fill_rule: Fill,
                                 bounds: Rect,
                                 shadow_radius: f64,
                                 body_fill: Option<&Paint>,
                                 body_stroke: Option<&StrokeSpec>| {
        let bw = bounds.width().max(1.0);
        let bh = bounds.height().max(1.0);
        if is_cropped {
            let clip_rect = Rect::new(
                bounds.x0 + bw * cl,
                bounds.y0 + bh * ct,
                bounds.x0 + bw * cr,
                bounds.y0 + bh * cb,
            );
            scene.push_layer(Fill::NonZero, Mix::Normal, 1.0, tr, &clip_rect);
        }
        draw_drop_shadows_for_shape(scene, shape, tr, &item.style.drop_shadows, shadow_radius);
        for st in body_stroke.into_iter().chain(item.style.strokes.iter()) {
            if st.align == StrokeAlign::Outside && st.width > 0.001 {
                draw_stroke_with_width(scene, st, st.width * 2.0, tr, shape, bounds, 1.0);
            }
        }
        if let Some(p) = body_fill {
            draw_paint_fill(scene, p, fill_rule, tr, shape, bounds, 1.0);
        }
        for p in &item.style.fills {
            draw_paint_fill(scene, p, fill_rule, tr, shape, bounds, 1.0);
        }
        draw_inner_shadows_for_shape(scene, shape, tr, &item.style.inner_shadows, bw, bh);
        for st in body_stroke.into_iter().chain(item.style.strokes.iter()) {
            if st.width <= 0.001 {
                continue;
            }
            match st.align {
                StrokeAlign::Outside => {}
                StrokeAlign::Center => draw_stroke(scene, st, tr, shape, bounds, 1.0),
                StrokeAlign::Inside => {
                    scene.push_layer(Fill::NonZero, Mix::Normal, 1.0, tr, shape);
                    draw_stroke_with_width(scene, st, st.width * 2.0, tr, shape, bounds, 1.0);
                    scene.pop_layer();
                }
            }
        }
        if is_cropped {
            scene.pop_layer();
        }
    };

    match &item.body {
        ResolvedNodeBody::Rect {
            width,
            height,
            corner_radius,
            fill,
            stroke,
        } => {
            let bw = *width as f64;
            let bh = *height as f64;
            let effective_cr = if corner_radius.iter().any(|&v| v > 0.01) {
                *corner_radius
            } else {
                item.style.corner_radius
            };
            let shape = build_rounded_rect_path(bw, bh, effective_cr);
            let bounds = Rect::new(-bw * 0.5, -bh * 0.5, bw * 0.5, bh * 0.5);
            let avg_r = (effective_cr[0] + effective_cr[1] + effective_cr[2] + effective_cr[3])
                as f64
                * 0.25;
            draw_shape_with_style(
                scene,
                &shape,
                Fill::NonZero,
                bounds,
                avg_r,
                fill.as_ref(),
                stroke.as_ref(),
            );
        }
        ResolvedNodeBody::Circle {
            radius,
            fill,
            stroke,
        } => {
            let r = (*radius).max(0.0) as f64;
            let circle = kurbo::Circle::new(Point::ZERO, r).to_path(0.1);
            let bounds = Rect::new(-r, -r, r, r);
            draw_shape_with_style(
                scene,
                &circle,
                Fill::NonZero,
                bounds,
                r,
                fill.as_ref(),
                stroke.as_ref(),
            );
        }
        ResolvedNodeBody::Ellipse {
            rx,
            ry,
            fill,
            stroke,
        } => {
            let erx = (*rx).max(0.0) as f64;
            let ery = (*ry).max(0.0) as f64;
            let ellipse = kurbo::Ellipse::new(Point::ZERO, (erx, ery), 0.0).to_path(0.1);
            let bounds = Rect::new(-erx, -ery, erx, ery);
            draw_shape_with_style(
                scene,
                &ellipse,
                Fill::NonZero,
                bounds,
                erx.min(ery),
                fill.as_ref(),
                stroke.as_ref(),
            );
        }
        ResolvedNodeBody::Polygon {
            sides,
            radius,
            inner_radius,
            corner_rounding,
            fill,
            stroke,
        } => {
            let count = (*sides).max(3);
            let raw_pts: Vec<[f64; 2]> = if let Some(ir) = inner_radius {
                let total = count * 2;
                (0..total)
                    .map(|i| {
                        let r = if i % 2 == 0 { *radius } else { *ir } as f64;
                        let a = -std::f64::consts::FRAC_PI_2
                            + (i as f64 / total as f64) * std::f64::consts::TAU;
                        [r * a.cos(), r * a.sin()]
                    })
                    .collect()
            } else {
                (0..count)
                    .map(|i| {
                        let r = *radius as f64;
                        let a = -std::f64::consts::FRAC_PI_2
                            + (i as f64 / count as f64) * std::f64::consts::TAU;
                        [r * a.cos(), r * a.sin()]
                    })
                    .collect()
            };
            let path = build_polygon_path(&raw_pts, *corner_rounding as f64);
            let r = *radius as f64;
            let bounds = Rect::new(-r, -r, r, r);
            draw_shape_with_style(
                scene,
                &path,
                Fill::NonZero,
                bounds,
                0.0,
                fill.as_ref(),
                stroke.as_ref(),
            );
        }
        ResolvedNodeBody::Line {
            x1,
            y1,
            x2,
            y2,
            stroke,
        } => {
            let line =
                kurbo::Line::new((*x1 as f64, *y1 as f64), (*x2 as f64, *y2 as f64)).to_path(0.1);
            let bb = line.bounding_box();
            let bounds = Rect::new(
                bb.x0,
                bb.y0,
                bb.x0 + bb.width().max(1.0),
                bb.y0 + bb.height().max(1.0),
            );
            draw_shape_with_style(
                scene,
                &line,
                Fill::NonZero,
                bounds,
                0.0,
                None,
                Some(stroke),
            );
        }
        ResolvedNodeBody::Path {
            d,
            fill,
            stroke,
            trim_start,
            trim_end,
            trim_offset,
            fill_rule,
        } => {
            if let Some(path) = cache.parse_svg_path(d) {
                let bbox = path.bounding_box();
                let bw = bbox.width().max(1.0);
                let bh = bbox.height().max(1.0);
                let bounds = Rect::new(bbox.x0, bbox.y0, bbox.x0 + bw, bbox.y0 + bh);
                let vello_rule = match fill_rule {
                    FillRule::EvenOdd => Fill::EvenOdd,
                    FillRule::NonZero => Fill::NonZero,
                };
                if is_cropped {
                    let clip_rect = Rect::new(
                        bbox.x0 + bw * cl,
                        bbox.y0 + bh * ct,
                        bbox.x0 + bw * cr,
                        bbox.y0 + bh * cb,
                    );
                    scene.push_layer(Fill::NonZero, Mix::Normal, 1.0, tr, &clip_rect);
                }
                draw_drop_shadows_for_shape(scene, path.as_ref(), tr, &item.style.drop_shadows, 0.0);
                if let Some(p) = fill.as_ref() {
                    draw_paint_fill(scene, p, vello_rule, tr, path.as_ref(), bounds, 1.0);
                }
                for p in &item.style.fills {
                    draw_paint_fill(scene, p, vello_rule, tr, path.as_ref(), bounds, 1.0);
                }
                if let Some(st) = stroke.as_ref() {
                    let is_trimmed = *trim_start > 0.001 || *trim_end < 0.999;
                    if is_trimmed {
                        let s = trim_start.clamp(0.0, 1.0) as f64;
                        let e = trim_end.clamp(s as f32, 1.0) as f64;
                        let span = e - s;
                        if span > 1e-4 {
                            let total_len = path.perimeter(0.1).max(1e-3);
                            let dash_len = span * total_len;
                            let gap_len = total_len;
                            let period = dash_len + gap_len;
                            let start_pos =
                                ((s + (*trim_offset as f64)) * total_len).rem_euclid(total_len);
                            let dash_off = (-start_pos).rem_euclid(period);
                            let mut vstroke = map_stroke_spec(st);
                            vstroke.dash_pattern = vec![dash_len, gap_len].into();
                            vstroke.dash_offset = dash_off;
                            draw_paint_stroke(
                                scene,
                                &st.paint,
                                &vstroke,
                                tr,
                                path.as_ref(),
                                bounds,
                                1.0,
                            );
                        }
                    } else {
                        draw_stroke(scene, st, tr, path.as_ref(), bounds, 1.0);
                    }
                }
                for st in &item.style.strokes {
                    draw_stroke(scene, st, tr, path.as_ref(), bounds, 1.0);
                }
                if is_cropped {
                    scene.pop_layer();
                }
            }
        }
        ResolvedNodeBody::Text(doc) => {
            let mut no_accum: Option<&mut GpuAccumState<'_>> = None;
            let text_accum = if !needs_layer {
                &mut gpu_accum
            } else {
                &mut no_accum
            };
            let text_item_op = if text_handles_own_opacity { op } else { 1.0 };
            draw_text_doc_into_scene(
                scene,
                tr,
                item,
                doc,
                engine,
                fonts,
                cache,
                out_w,
                out_h,
                sx_scale,
                sy_scale,
                text_item_op,
                text_accum,
            );
        }
        ResolvedNodeBody::Image {
            asset_id,
            src,
            width: bw,
            height: bh,
            fit,
            focal_point,
            corner_radius,
        } => {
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
                        let p = PathBuf::from(src);
                        if p.exists() {
                            return cache.load_image(cache_id, &p);
                        }
                    }
                    None
                });
            if let Some(img) = img_opt {
                let base_w = (bw * sx_scale).round().max(1.0) as u32;
                let base_h = (bh * sy_scale).round().max(1.0) as u32;
                let resized =
                    cache.fit_resize_rgba(cache_id, &img, base_w, base_h, *fit, *focal_point);
                let lbw = *bw as f64;
                let lbh = *bh as f64;
                let effective_cr = if corner_radius.iter().any(|&v| v > 0.01) {
                    *corner_radius
                } else {
                    item.style.corner_radius
                };
                let clip_shape = if is_cropped {
                    build_rounded_rect_path_from_rect(
                        cropped_local_rect(lbw, lbh, item),
                        effective_cr,
                    )
                } else {
                    build_rounded_rect_path(lbw, lbh, effective_cr)
                };
                let img_bounds = Rect::new(-lbw * 0.5, -lbh * 0.5, lbw * 0.5, lbh * 0.5);
                let avg_r = (effective_cr[0] + effective_cr[1] + effective_cr[2] + effective_cr[3])
                    as f64
                    * 0.25;
                draw_drop_shadows_for_shape(scene, &clip_shape, tr, &item.style.drop_shadows, avg_r);
                for st in &item.style.strokes {
                    if st.align == StrokeAlign::Outside && st.width > 0.001 {
                        draw_stroke_with_width(
                            scene,
                            st,
                            st.width * 2.0,
                            tr,
                            &clip_shape,
                            img_bounds,
                            1.0,
                        );
                    }
                }
                let clip_img = is_cropped
                    || effective_cr.iter().any(|&r| r > 0.01)
                    || !item.style.inner_shadows.is_empty();
                if clip_img {
                    scene.push_layer(Fill::NonZero, Mix::Normal, 1.0, tr, &clip_shape);
                }
                let img_tr = tr
                    * Affine::translate((-lbw * 0.5, -lbh * 0.5))
                    * Affine::scale_non_uniform(lbw / base_w as f64, lbh / base_h as f64);
                draw_static_rgba_into_scene(
                    scene,
                    cache,
                    Arc::clone(&resized),
                    base_w,
                    base_h,
                    img_tr,
                    1.0,
                );
                if !item.style.inner_shadows.is_empty() {
                    draw_inner_shadows_for_shape(
                        scene,
                        &clip_shape,
                        tr,
                        &item.style.inner_shadows,
                        lbw,
                        lbh,
                    );
                }
                if clip_img {
                    scene.pop_layer();
                }
                for st in &item.style.strokes {
                    if st.width <= 0.001 {
                        continue;
                    }
                    match st.align {
                        StrokeAlign::Outside => {}
                        StrokeAlign::Center => {
                            draw_stroke(scene, st, tr, &clip_shape, img_bounds, 1.0)
                        }
                        StrokeAlign::Inside => {
                            scene.push_layer(Fill::NonZero, Mix::Normal, 1.0, tr, &clip_shape);
                            draw_stroke_with_width(
                                scene,
                                st,
                                st.width * 2.0,
                                tr,
                                &clip_shape,
                                img_bounds,
                                1.0,
                            );
                            scene.pop_layer();
                        }
                    }
                }
            }
        }
        ResolvedNodeBody::Video {
            asset_id,
            src,
            width: bw,
            height: bh,
            fit,
            media_time,
            ..
        } => {
            if let Some(fp) = frames.as_deref_mut() {
                let aid = asset_id.unwrap_or_else(|| {
                    use std::hash::{Hash, Hasher};
                    let mut h = std::collections::hash_map::DefaultHasher::new();
                    src.hash(&mut h);
                    Uuid::from_u128(h.finish() as u128)
                });
                let base_w = (bw * sx_scale).round().max(1.0) as u32;
                let base_h = (bh * sy_scale).round().max(1.0) as u32;
                if let Some(vbuf_arc) =
                    fp.sample_video_frame_fit(aid, *media_time, base_w, base_h, *fit)
                {
                    let lbw = *bw as f64;
                    let lbh = *bh as f64;
                    let has_cr = item.style.corner_radius.iter().any(|&v| v > 0.01);
                    let clip_shape = if is_cropped {
                        build_rounded_rect_path_from_rect(
                            cropped_local_rect(lbw, lbh, item),
                            item.style.corner_radius,
                        )
                    } else {
                        build_rounded_rect_path(lbw, lbh, item.style.corner_radius)
                    };
                    let vid_bounds = Rect::new(-lbw * 0.5, -lbh * 0.5, lbw * 0.5, lbh * 0.5);
                    let avg_r = (item.style.corner_radius[0]
                        + item.style.corner_radius[1]
                        + item.style.corner_radius[2]
                        + item.style.corner_radius[3]) as f64
                        * 0.25;
                    draw_drop_shadows_for_shape(
                        scene,
                        &clip_shape,
                        tr,
                        &item.style.drop_shadows,
                        avg_r,
                    );
                    for st in &item.style.strokes {
                        if st.align == StrokeAlign::Outside && st.width > 0.001 {
                            draw_stroke_with_width(
                                scene,
                                st,
                                st.width * 2.0,
                                tr,
                                &clip_shape,
                                vid_bounds,
                                1.0,
                            );
                        }
                    }
                    let clip_vid = is_cropped || has_cr || item.style.clip_content;
                    if clip_vid {
                        scene.push_layer(Fill::NonZero, Mix::Normal, 1.0, tr, &clip_shape);
                    }
                    let vid_tr = tr
                        * Affine::translate((-lbw * 0.5, -lbh * 0.5))
                        * Affine::scale_non_uniform(lbw / base_w as f64, lbh / base_h as f64);
                    // Transient video frame: never pollutes static RGBA blob cache
                    draw_transient_video_into_scene(scene, vbuf_arc, base_w, base_h, vid_tr, 1.0);
                    draw_inner_shadows_for_shape(
                        scene,
                        &clip_shape,
                        tr,
                        &item.style.inner_shadows,
                        lbw,
                        lbh,
                    );
                    if clip_vid {
                        scene.pop_layer();
                    }
                    for st in &item.style.strokes {
                        if st.width <= 0.001 {
                            continue;
                        }
                        match st.align {
                            StrokeAlign::Outside => {}
                            StrokeAlign::Center => {
                                draw_stroke(scene, st, tr, &clip_shape, vid_bounds, 1.0)
                            }
                            StrokeAlign::Inside => {
                                scene.push_layer(Fill::NonZero, Mix::Normal, 1.0, tr, &clip_shape);
                                draw_stroke_with_width(
                                    scene,
                                    st,
                                    st.width * 2.0,
                                    tr,
                                    &clip_shape,
                                    vid_bounds,
                                    1.0,
                                );
                                scene.pop_layer();
                            }
                        }
                    }
                }
            }
        }
        ResolvedNodeBody::ComponentRef {
            target_id,
            package_rel_path,
            input_overrides,
        } => {
            let found_el = assets.find_element(*target_id);
            let loaded_arc: Option<Arc<RonaPackage>> = if found_el.is_some() {
                None
            } else if let Some(rel) = package_rel_path {
                cache.load_rona(std::path::Path::new(rel))
            } else {
                None
            };
            let loaded_pkg: Option<&RonaPackage> = found_el.or(loaded_arc.as_deref());
            if let Some(el) = loaded_pkg {
                let cw = el.manifest.canvas.width.max(1) as f64;
                let ch = el.manifest.canvas.height.max(1) as f64;
                let dw = doc_w.max(1) as f32;
                let dh = doc_h.max(1) as f32;
                let ratio_scale = el.root.placement.resolve_scale_in(cw as f32, dw) as f64;
                let (rx_off, ry_off) = el.root.placement.resolve_offset_in(dw, dh);
                let sub_plan = evaluate_rona_with_duration(
                    &el.root,
                    item.local_time,
                    Some(item.duration),
                    input_overrides,
                );
                let comp_tr = Affine::translate((
                    (rx_off as f64) * (sx_scale as f64),
                    (ry_off as f64) * (sy_scale as f64),
                )) * tr
                    * Affine::scale(ratio_scale)
                    * Affine::translate((-cw * 0.5, -ch * 0.5));
                let comp_clip = item.style.clip_content || el.root.style.clip_content;
                let comp_clip_shape = if comp_clip {
                    let comp_clip_rect = Rect::new(0.0, 0.0, cw, ch);
                    let s =
                        build_rounded_rect_path_from_rect(comp_clip_rect, item.style.corner_radius);
                    scene.push_layer(Fill::NonZero, Mix::Normal, 1.0, comp_tr, &s);
                    Some(s)
                } else {
                    None
                };

                let all_paths = sub_plan.items.iter().all(|s| match &s.body {
                    ResolvedNodeBody::Empty => true,
                    ResolvedNodeBody::Path {
                        trim_start,
                        trim_end,
                        trim_offset,
                        ..
                    } => {
                        s.style.fills.is_empty()
                            && s.style.strokes.is_empty()
                            && s.style.drop_shadows.is_empty()
                            && s.style.inner_shadows.is_empty()
                            && s.filters.is_empty()
                            && s.masks.is_empty()
                            && *trim_start <= 0.001
                            && *trim_end >= 0.999
                            && trim_offset.abs() <= 0.001
                    }
                    _ => false,
                });

                // Zero-clone AssetStore overlay for ComponentRef bundled assets
                let sub_assets = assets.with_bundled_overlay(&el.assets);
                let sub_center_tr = comp_tr * Affine::translate((cw * 0.5, ch * 0.5));
                let sub_doc_w = el.manifest.canvas.width.max(1);
                let sub_doc_h = el.manifest.canvas.height.max(1);
                let can_flush_accum = !needs_layer && item.masks.is_empty();

                if all_paths {
                    // Collect transformed sub-paths once so item-level drop_shadows, inner_shadows,
                    // and strokes on ComponentRef elements (e.g. SVG logos) work cleanly.
                    struct CompSubPath<'a> {
                        path: Arc<vello::kurbo::BezPath>,
                        sub_tr: Affine,
                        path_bounds: Rect,
                        vello_rule: Fill,
                        fill: Option<&'a Paint>,
                        stroke: Option<&'a StrokeSpec>,
                        cl: f64,
                        cr: f64,
                        ct: f64,
                        cb: f64,
                        sub_blend: BlendMode,
                        sop: f32,
                    }
                    let mut sub_paths: Vec<CompSubPath<'_>> = Vec::new();
                    for sub_item in &sub_plan.items {
                        let sop = (op * sub_item.opacity).clamp(0.0, 1.0);
                        if sop <= 0.004 {
                            continue;
                        }
                        if let ResolvedNodeBody::Path {
                            d,
                            fill,
                            stroke,
                            fill_rule,
                            ..
                        } = &sub_item.body
                        {
                            if let Some(path) = cache.parse_svg_path(d) {
                                let (cl, cr, ct, cb) = effective_crop_bounds(sub_item);
                                if cr - cl <= 1e-4 || cb - ct <= 1e-4 {
                                    continue;
                                }
                                let mut sub_tr = comp_tr
                                    * Affine::translate((
                                        cw * 0.5 + sub_item.world_x as f64,
                                        ch * 0.5 + sub_item.world_y as f64,
                                    ))
                                    * Affine::rotate((sub_item.rotation_deg as f64).to_radians());
                                if sub_item.skew_x.abs() > 0.01 || sub_item.skew_y.abs() > 0.01 {
                                    let kx = (sub_item.skew_x as f64).to_radians().tan();
                                    let ky = (sub_item.skew_y as f64).to_radians().tan();
                                    sub_tr = sub_tr * Affine::new([1.0, ky, kx, 1.0, 0.0, 0.0]);
                                }
                                sub_tr = sub_tr
                                    * Affine::scale_non_uniform(
                                        sub_item.scale_x as f64,
                                        sub_item.scale_y as f64,
                                    );
                                if (sub_item.anchor_x - 0.5).abs() > 0.01
                                    || (sub_item.anchor_y - 0.5).abs() > 0.01
                                {
                                    let (sbw, sbh) = crate::vector::shapes::item_local_bounds_size(
                                        sub_item,
                                        sub_doc_w,
                                        assets.elements,
                                        fonts,
                                        cache,
                                    );
                                    sub_tr = sub_tr
                                        * Affine::translate((
                                            -(sub_item.anchor_x as f64 - 0.5) * sbw,
                                            -(sub_item.anchor_y as f64 - 0.5) * sbh,
                                        ));
                                }
                                // SVG Path coordinates live in [0..cw, 0..ch] top-left space
                                sub_tr = sub_tr * Affine::translate((-cw * 0.5, -ch * 0.5));
                                let vello_rule = match fill_rule {
                                    FillRule::EvenOdd => Fill::EvenOdd,
                                    FillRule::NonZero => Fill::NonZero,
                                };
                                let path_bb = path.bounding_box();
                                let path_bounds = Rect::new(
                                    path_bb.x0,
                                    path_bb.y0,
                                    path_bb.x0 + path_bb.width().max(1.0),
                                    path_bb.y0 + path_bb.height().max(1.0),
                                );
                                sub_paths.push(CompSubPath {
                                    path,
                                    sub_tr,
                                    path_bounds,
                                    vello_rule,
                                    fill: fill.as_ref(),
                                    stroke: stroke.as_ref(),
                                    cl,
                                    cr,
                                    ct,
                                    cb,
                                    sub_blend: sub_item.style.blend_mode,
                                    sop,
                                });
                            }
                        }
                    }

                    // 1. Batched GPU blurred drop shadows (or direct crisp drop shadows) for ComponentRef
                    if !item.style.drop_shadows.is_empty() && !sub_paths.is_empty() {
                        let comp_inv_scale = (ratio_scale.abs().max(0.05)) as f64;
                        for sh in &item.style.drop_shadows {
                            if let Some([r, g, b, a]) = rona_core::parse_hex_rgba(&sh.color) {
                                let sh_col = Color::from_rgba8(r, g, b, a);
                                let sh_off = Affine::translate((
                                    (sh.offset_x as f64) * (sx_scale as f64),
                                    (sh.offset_y as f64) * (sy_scale as f64),
                                ));
                                if sh.blur > 0.5 && can_flush_accum {
                                    if let Some(ga) = gpu_accum.as_deref_mut() {
                                        if comp_clip {
                                            scene.pop_layer();
                                        }
                                        let flushed = ga.flush_scene(engine, scene, out_w, out_h).is_ok();
                                        if comp_clip {
                                            if let Some(ref cs) = comp_clip_shape {
                                                scene.push_layer(Fill::NonZero, Mix::Normal, 1.0, comp_tr, cs);
                                            }
                                        }
                                        if flushed {
                                            let blur_r = (sh.blur * ((sx_scale + sy_scale) * 0.5).max(0.25)).max(0.5);
                                            let mut min_x = f64::INFINITY;
                                            let mut min_y = f64::INFINITY;
                                            let mut max_x = f64::NEG_INFINITY;
                                            let mut max_y = f64::NEG_INFINITY;
                                            for sp in &sub_paths {
                                                if sp.fill.is_none() && sp.stroke.is_none() {
                                                    continue;
                                                }
                                                let s_tr = sh_off * sp.sub_tr;
                                                let sub_cropped = sp.cl > 0.001
                                                    || sp.cr < 0.999
                                                    || sp.ct > 0.001
                                                    || sp.cb < 0.999;
                                                let b = if sub_cropped {
                                                    let clip_r = Rect::new(
                                                        sp.cl * cw,
                                                        sp.ct * ch,
                                                        sp.cr * cw,
                                                        sp.cb * ch,
                                                    );
                                                    let ix0 = sp.path_bounds.x0.max(clip_r.x0);
                                                    let iy0 = sp.path_bounds.y0.max(clip_r.y0);
                                                    let ix1 = sp.path_bounds.x1.min(clip_r.x1);
                                                    let iy1 = sp.path_bounds.y1.min(clip_r.y1);
                                                    if ix1 <= ix0 || iy1 <= iy0 {
                                                        continue;
                                                    }
                                                    Rect::new(ix0, iy0, ix1, iy1)
                                                } else {
                                                    sp.path_bounds
                                                };
                                                for (px, py) in [
                                                    (b.x0, b.y0),
                                                    (b.x1, b.y0),
                                                    (b.x0, b.y1),
                                                    (b.x1, b.y1),
                                                ] {
                                                    let pt = s_tr * vello::kurbo::Point::new(px, py);
                                                    min_x = min_x.min(pt.x);
                                                    min_y = min_y.min(pt.y);
                                                    max_x = max_x.max(pt.x);
                                                    max_y = max_y.max(pt.y);
                                                }
                                            }
                                            let pad = (blur_r as f64 * 3.25 + sh.spread.abs() as f64 * 1.5 + 8.0).ceil();
                                            let rx0 = ((min_x - pad).floor() as i64).clamp(0, out_w as i64) as u32;
                                            let ry0 = ((min_y - pad).floor() as i64).clamp(0, out_h as i64) as u32;
                                            let rx1 = ((max_x + pad).ceil() as i64).clamp(0, out_w as i64) as u32;
                                            let ry1 = ((max_y + pad).ceil() as i64).clamp(0, out_h as i64) as u32;
                                            let rw = rx1.saturating_sub(rx0);
                                            let rh = ry1.saturating_sub(ry0);
                                            let use_roi = min_x.is_finite()
                                                && rw >= 4
                                                && rh >= 4
                                                && (rw as u64) * (rh as u64) * 2 < (out_w as u64) * (out_h as u64);
                                            let roi_shift = if use_roi {
                                                Affine::translate((-(rx0 as f64), -(ry0 as f64)))
                                            } else {
                                                Affine::IDENTITY
                                            };

                                            let mut sh_scene = vello::Scene::new();
                                            for sp in &sub_paths {
                                                if sp.fill.is_none() && sp.stroke.is_none() {
                                                    continue;
                                                }
                                                let s_tr = roi_shift * sh_off * sp.sub_tr;
                                                let sub_cropped = sp.cl > 0.001
                                                    || sp.cr < 0.999
                                                    || sp.ct > 0.001
                                                    || sp.cb < 0.999;
                                                let rel_sub_op = (sp.sop / op.max(0.004)).clamp(0.0, 1.0);
                                                let push_sh_clip = sub_cropped || rel_sub_op < 0.996;
                                                if push_sh_clip {
                                                    let clip_rect = Rect::new(
                                                        sp.cl * cw,
                                                        sp.ct * ch,
                                                        sp.cr * cw,
                                                        sp.cb * ch,
                                                    );
                                                    sh_scene.push_layer(
                                                        Fill::NonZero,
                                                        Mix::Normal,
                                                        rel_sub_op,
                                                        s_tr,
                                                        &clip_rect,
                                                    );
                                                }
                                                if sp.fill.is_some() {
                                                    sh_scene.fill(sp.vello_rule, s_tr, sh_col, None, sp.path.as_ref());
                                                } else if let Some(nat_st) = sp.stroke {
                                                    sh_scene.stroke(
                                                        &vello::kurbo::Stroke::new(nat_st.width.max(1.0) as f64),
                                                        s_tr,
                                                        sh_col,
                                                        None,
                                                        sp.path.as_ref(),
                                                    );
                                                }
                                                if sh.spread.abs() > 0.1 {
                                                    let sw = (sh.spread.abs() as f64 * 2.0 / comp_inv_scale).max(1.0);
                                                    sh_scene.stroke(
                                                        &vello::kurbo::Stroke::new(sw),
                                                        s_tr,
                                                        sh_col,
                                                        None,
                                                        sp.path.as_ref(),
                                                    );
                                                }
                                                if push_sh_clip {
                                                    sh_scene.pop_layer();
                                                }
                                            }
                                            let blur_ok = if use_roi {
                                                engine
                                                    .gpu_accum_composite_vello_scene_roi(
                                                        &sh_scene,
                                                        out_w,
                                                        out_h,
                                                        rx0,
                                                        ry0,
                                                        rw,
                                                        rh,
                                                        &[FilterEffect::Blur { radius: blur_r }],
                                                        op,
                                                    )
                                                    .is_ok()
                                            } else {
                                                engine
                                                    .gpu_accum_composite_vello_scene(
                                                        &sh_scene,
                                                        out_w,
                                                        out_h,
                                                        &[FilterEffect::Blur { radius: blur_r }],
                                                        BlendMode::Normal,
                                                        op,
                                                    )
                                                    .is_ok()
                                            };
                                            if blur_ok {
                                                continue;
                                            }
                                        }
                                    }
                                }
                                for sp in &sub_paths {
                                    draw_drop_shadows_for_shape(
                                        scene,
                                        sp.path.as_ref(),
                                        sp.sub_tr,
                                        std::slice::from_ref(sh),
                                        0.0,
                                    );
                                }
                            }
                        }
                    }

                    // 2. Outside strokes on ComponentRef
                    let comp_stroke_scale = ratio_scale.abs().max(0.05) as f32;
                    if !item.style.strokes.is_empty() {
                        for sp in &sub_paths {
                            for st in &item.style.strokes {
                                if st.width > 0.001 && st.align == StrokeAlign::Outside {
                                    draw_stroke_with_width(
                                        scene,
                                        st,
                                        (st.width * 2.0) / comp_stroke_scale,
                                        sp.sub_tr,
                                        sp.path.as_ref(),
                                        sp.path_bounds,
                                        sp.sop,
                                    );
                                }
                            }
                        }
                    }

                    // 3. Fills, native strokes, inner shadows, and Center/Inside item strokes
                    for sp in &sub_paths {
                        let sub_cropped =
                            sp.cl > 0.001 || sp.cr < 0.999 || sp.ct > 0.001 || sp.cb < 0.999;
                        let sub_layer =
                            sub_cropped || sp.sop < 0.996 || sp.sub_blend != BlendMode::Normal;
                        if sub_layer {
                            let clip_rect =
                                Rect::new(sp.cl * cw, sp.ct * ch, sp.cr * cw, sp.cb * ch);
                            scene.push_layer(
                                Fill::NonZero,
                                map_blend_mode(sp.sub_blend),
                                sp.sop,
                                sp.sub_tr,
                                &clip_rect,
                            );
                        }
                        if let Some(p) = sp.fill {
                            draw_paint_fill(
                                scene,
                                p,
                                sp.vello_rule,
                                sp.sub_tr,
                                sp.path.as_ref(),
                                sp.path_bounds,
                                1.0,
                            );
                        }
                        if !item.style.inner_shadows.is_empty() {
                            draw_inner_shadows_for_shape(
                                scene,
                                sp.path.as_ref(),
                                sp.sub_tr,
                                &item.style.inner_shadows,
                                sp.path_bounds.width(),
                                sp.path_bounds.height(),
                            );
                        }
                        if let Some(st) = sp.stroke {
                            draw_stroke(
                                scene,
                                st,
                                sp.sub_tr,
                                sp.path.as_ref(),
                                sp.path_bounds,
                                1.0,
                            );
                        }
                        for st in &item.style.strokes {
                            if st.width <= 0.001 || st.align == StrokeAlign::Outside {
                                continue;
                            }
                            let eff_w = st.width / comp_stroke_scale;
                            match st.align {
                                StrokeAlign::Outside => {}
                                StrokeAlign::Center => {
                                    draw_stroke_with_width(
                                        scene,
                                        st,
                                        eff_w,
                                        sp.sub_tr,
                                        sp.path.as_ref(),
                                        sp.path_bounds,
                                        1.0,
                                    );
                                }
                                StrokeAlign::Inside => {
                                    scene.push_layer(sp.vello_rule, Mix::Normal, 1.0, sp.sub_tr, sp.path.as_ref());
                                    draw_stroke_with_width(
                                        scene,
                                        st,
                                        eff_w * 2.0,
                                        sp.sub_tr,
                                        sp.path.as_ref(),
                                        sp.path_bounds,
                                        1.0,
                                    );
                                    scene.pop_layer();
                                }
                            }
                        }
                        if sub_layer {
                            scene.pop_layer();
                        }
                        if let Some(ga) = gpu_accum.as_deref_mut() {
                            *ga.scene_has_content = true;
                        }
                    }
                } else {
                for sub_item in &sub_plan.items {
                    let sop = (op * sub_item.opacity).clamp(0.0, 1.0);
                    if sop <= 0.004 || matches!(sub_item.body, ResolvedNodeBody::Empty) {
                        continue;
                    }
                    if !sub_item.filters.is_empty() && can_flush_accum {
                        if let Some(ga) = gpu_accum.as_deref_mut() {
                            if comp_clip {
                                scene.pop_layer();
                            }
                            let flush_ok = ga.flush_scene(engine, scene, out_w, out_h).is_ok();
                            if comp_clip {
                                if let Some(ref s) = comp_clip_shape {
                                    scene.push_layer(Fill::NonZero, Mix::Normal, 1.0, comp_tr, s);
                                }
                            }
                            if flush_ok {
                                let mut sub_scene = vello::Scene::new();
                                if let Some(ref s) = comp_clip_shape {
                                    sub_scene.push_layer(
                                        Fill::NonZero,
                                        Mix::Normal,
                                        1.0,
                                        comp_tr,
                                        s,
                                    );
                                }
                                draw_item_into_scene(
                                    &mut sub_scene,
                                    sub_item,
                                    sub_doc_w,
                                    sub_doc_h,
                                    out_w,
                                    out_h,
                                    sx_scale,
                                    sy_scale,
                                    Some(sub_center_tr),
                                    &sub_assets,
                                    frames,
                                    engine,
                                    fonts,
                                    cache,
                                    1.0,
                                    None,
                                );
                                if comp_clip {
                                    sub_scene.pop_layer();
                                }
                                if engine
                                    .gpu_accum_composite_vello_scene(
                                        &sub_scene,
                                        out_w,
                                        out_h,
                                        &sub_item.filters,
                                        sub_item.style.blend_mode,
                                        sop,
                                    )
                                    .is_ok()
                                {
                                    continue;
                                }
                            }
                        }
                    }

                    let sub_gpu_accum = if can_flush_accum && !comp_clip {
                        gpu_accum.as_deref_mut()
                    } else {
                        None
                    };
                    draw_item_into_scene(
                        scene,
                        sub_item,
                        sub_doc_w,
                        sub_doc_h,
                        out_w,
                        out_h,
                        sx_scale,
                        sy_scale,
                        Some(sub_center_tr),
                        &sub_assets,
                        frames,
                        engine,
                        fonts,
                        cache,
                        sop,
                        sub_gpu_accum,
                    );
                    if let Some(ga) = gpu_accum.as_deref_mut() {
                        *ga.scene_has_content = true;
                    }
                }
                }
                if comp_clip {
                    scene.pop_layer();
                }
            }
        }
        ResolvedNodeBody::Custom { kind, data } => {
            if let Some(cr) = assets.custom_renderer {
                cr.render_gpu(scene, tr, item, kind, data);
            }
        }
        ResolvedNodeBody::Empty
        | ResolvedNodeBody::Transition { .. }
        | ResolvedNodeBody::Adjustment
        | ResolvedNodeBody::ShaderEffect { .. } => {}
    }

    if needs_layer {
        scene.pop_layer();
    }
}
