use super::planner::item_needs_gpu_mask;
pub(crate) use super::masking::composite_gpu_masked_item;
pub(crate) use super::text_roi::{try_composite_composition_cached, try_composite_shape_roi, try_composite_text_roi};
pub(crate) use super::video_quad::{try_composite_gpu_image_quad, try_composite_gpu_video_quad};
use crate::gpu::GpuEngine;
use crate::provider::{AssetStore, FrameProvider};
use crate::text::fonts::FontRegistry;
use crate::text::layout::draw_text_doc_into_scene;
use crate::vector::cache::{
    draw_static_rgba_into_scene, draw_transient_video_into_scene, map_blend_mode, VectorCache,
};
use crate::vector::effects::{draw_drop_shadows_for_shape, draw_inner_shadows_for_shape};
use crate::vector::shapes::{
    unwarped_item_size,
    build_item_affine, build_polygon_path, build_rounded_bezpath, build_rounded_rect_path, build_variable_width_stroke_outline, build_vector_network_fill_path, build_vector_network_path,
    build_rounded_rect_path_from_rect, cropped_local_rect, draw_paint_fill, draw_paint_stroke,
    draw_stroke, draw_stroke_with_width, effective_crop_bounds,
    map_stroke_spec, warp_bezpath,
};
use rona_core::{
    BlendMode, FillRule, MediaFit, Paint, RenderItem, ResolvedContent, ResolvedShapeGeometry,
    ResolvedStroke, StrokeAlign,
};
use std::path::PathBuf;
use std::sync::Arc;
use uuid::Uuid;
use vello::kurbo::{self, Affine, BezPath, Point, Rect, Shape};
use vello::peniko::{BlendMode as PenikoBlendMode, Color, Compose, Fill, Mix};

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

/// Downsample dimensions for blurred canvas background shared between preview and export.
pub fn blurred_bg_dims(w: u32, h: u32) -> (u32, u32) {
    if w <= 360 && h <= 360 {
        return (w.max(1), h.max(1));
    }
    let bw = ((w as f32 * 0.25).round() as u32).clamp(64, w.max(1));
    let bh = ((h as f32 * 0.25).round() as u32).clamp(64, h.max(1));
    (bw, bh)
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

            let doc_feather = resolved_mask.feather.max(0.0);
            let blur_scale = (sx_scale * sy_scale).sqrt().max(0.0);
            let scaled_feather = doc_feather * blur_scale;

            if scaled_feather > 0.5 {
                if matches!(
                    resolved_mask.item.content,
                    ResolvedContent::Shape(ResolvedShapeGeometry::Rect)
                ) {
                    let rw = &resolved_mask.item.local_bounds.width();
                    let rh = &resolved_mask.item.local_bounds.height();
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
                    let rect = Rect::new(
                        -*rw as f64 * 0.5,
                        -*rh as f64 * 0.5,
                        *rw as f64 * 0.5,
                        *rh as f64 * 0.5,
                    );
                    let r = resolved_mask.item.style.corners.radius[0] as f64;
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
        
        ptr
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

    let eff_blend = item.style.blend_mode;
    let comp_handles_own_opacity = false && (item.style.blend_mode == BlendMode::Normal || true)
        && eff_blend == BlendMode::Normal
        && item.masks.is_empty()
        && gpu_accum.is_some();
    let text_handles_own_opacity = match &item.content {
        ResolvedContent::Text(doc) => {
            eff_blend == BlendMode::Normal
                && item.masks.is_empty()
                && gpu_accum.is_some()
                && (item.style.shadows.iter().any(|sh| sh.blur > 0.5)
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

    let mut draw_shape_with_style = |scene: &mut vello::Scene,
                                     shape: &kurbo::BezPath,
                                     fill_rule: Fill,
                                     bounds: Rect,
                                     shadow_radius: f64,
                                     allow_fast_rounded_rect: bool,
                                     body_fill: Option<&Paint>,
                                     body_stroke: Option<&ResolvedStroke>| {
        let warped_storage: Option<kurbo::BezPath> = item
            .style
            .warp
            .as_ref()
            .filter(|w| w.is_valid())
            .map(|w| warp_bezpath(shape, bounds, w));
        let is_warped = warped_storage.is_some();
        let shape: &kurbo::BezPath = warped_storage.as_ref().unwrap_or(shape);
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
        draw_drop_shadows_for_shape(
            scene,
            shape,
            fill_rule,
            tr,
            &item.style.shadows,
            shadow_radius,
            allow_fast_rounded_rect && !is_warped,
            !needs_layer && !is_cropped,
            engine,
            out_w,
            out_h,
            &mut gpu_accum,
        );
        let has_opaque_fill = body_fill
            .into_iter()
            .chain(item.style.fills.iter())
            .any(|p| match p {
                Paint::Solid(c) => c.to_rgba8().is_some_and(|rgba| rgba[3] == 255),
                _ => false,
            });
        for st in body_stroke.into_iter().chain(item.style.strokes.iter()) {
            if st.align == StrokeAlign::Outside && st.width > 0.001 {
                if has_opaque_fill {
                    draw_stroke_with_width(scene, st, st.width * 2.0, tr, shape, bounds, 1.0);
                } else {
                    let pad = (st.width as f64) * 2.5 + 4.0;
                    let outer_clip = bounds.inflate(pad, pad);
                    scene.push_layer(Fill::NonZero, Mix::Normal, 1.0, tr, &outer_clip);
                    draw_stroke_with_width(scene, st, st.width * 2.0, tr, shape, bounds, 1.0);
                    scene.push_layer(
                        fill_rule,
                        PenikoBlendMode::new(Mix::Normal, Compose::DestOut),
                        1.0,
                        tr,
                        shape,
                    );
                    scene.fill(fill_rule, tr, Color::WHITE, None, shape);
                    scene.pop_layer();
                    scene.pop_layer();
                }
            }
        }
        if let Some(p) = body_fill {
            draw_paint_fill(scene, p, fill_rule, tr, shape, bounds, 1.0);
        }
        for p in &item.style.fills {
            draw_paint_fill(scene, p, fill_rule, tr, shape, bounds, 1.0);
        }
        draw_inner_shadows_for_shape(scene, shape, tr, &item.style.shadows, bw, bh);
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

    match &item.content {
        ResolvedContent::Shape(ResolvedShapeGeometry::Rect) => {
            let (bw, bh) = unwarped_item_size(item);
            let effective_cr = item.style.corners.radius;
            let shape = build_rounded_rect_path(bw, bh, effective_cr, item.style.corners.smoothing);
            let bounds = Rect::new(-bw * 0.5, -bh * 0.5, bw * 0.5, bh * 0.5);
            let avg_r = (effective_cr[0] + effective_cr[1] + effective_cr[2] + effective_cr[3])
                as f64
                * 0.25;
            let uniform_corners = (effective_cr[0] - effective_cr[1]).abs() < 0.25
                && (effective_cr[0] - effective_cr[2]).abs() < 0.25
                && (effective_cr[0] - effective_cr[3]).abs() < 0.25;
            draw_shape_with_style(
                scene,
                &shape,
                Fill::NonZero,
                bounds,
                avg_r,
                uniform_corners,
                None,
                None,
            );
        }
        ResolvedContent::Shape(ResolvedShapeGeometry::Ellipse) => {
            let (uw, uh) = unwarped_item_size(item);
            let erx = (uw * 0.5).max(0.0);
            let ery = (uh * 0.5).max(0.0);
            let ellipse = kurbo::Ellipse::new(Point::ZERO, (erx, ery), 0.0).to_path(0.1);
            let bounds = Rect::new(-erx, -ery, erx, ery);
            let is_circle = (erx - ery).abs() <= 0.5;
            draw_shape_with_style(
                scene,
                &ellipse,
                Fill::NonZero,
                bounds,
                erx.min(ery),
                is_circle,
                None,
                None,
            );
        }
        ResolvedContent::Shape(ResolvedShapeGeometry::Polygon {
            sides,
            inner_radius,
            corner_rounding,
        }) => {
            let count = (*sides).max(3);
            let (uw, uh) = unwarped_item_size(item);
            let outer_r = (uw.min(uh) * 0.5).max(0.0) as f32;
            let raw_pts: Vec<[f64; 2]> = if let Some(ir) = inner_radius {
                let total = count * 2;
                (0..total)
                    .map(|i| {
                        let r = if i % 2 == 0 {
                            outer_r
                        } else if *ir <= 1.0 {
                            outer_r * (*ir).clamp(0.05, 0.99)
                        } else {
                            (*ir).min(outer_r * 0.99)
                        } as f64;
                        let a = -std::f64::consts::FRAC_PI_2
                            + (i as f64 / total as f64) * std::f64::consts::TAU;
                        [r * a.cos(), r * a.sin()]
                    })
                    .collect()
            } else {
                (0..count)
                    .map(|i| {
                        let r = outer_r as f64;
                        let a = -std::f64::consts::FRAC_PI_2
                            + (i as f64 / count as f64) * std::f64::consts::TAU;
                        [r * a.cos(), r * a.sin()]
                    })
                    .collect()
            };
            let path = build_polygon_path(&raw_pts, *corner_rounding as f64);
            let r = outer_r as f64;
            let bounds = Rect::new(-r, -r, r, r);
            draw_shape_with_style(
                scene,
                &path,
                Fill::NonZero,
                bounds,
                0.0,
                false,
                None,
                None,
            );
        }
        ResolvedContent::Shape(ResolvedShapeGeometry::Line { from, to }) => {

            let line =
                kurbo::Line::new((from.x as f64, from.y as f64), (to.x as f64, to.y as f64)).to_path(0.1);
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
                false,
                None,
                None,
            );
        }
        ResolvedContent::Shape(ResolvedShapeGeometry::Path {
            d,
            view_box,
            trim_start,
            trim_end,
            trim_offset,
            fill_rule,
            network,
        }) => {
            let vb_scale = if let Some([_, _, vw, vh]) = view_box {
                if *vw > 1e-3 && *vh > 1e-3 {
                    let (lbw, lbh) = unwarped_item_size(item);
                    ((lbw / (*vw as f64)) + (lbh / (*vh as f64))) * 0.5
                } else {
                    1.0
                }
            } else {
                1.0
            };
            let corner_r = item
                .style
                .corners
                .radius
                .iter()
                .copied()
                .fold(0.0_f32, f32::max) as f64
                / vb_scale.max(1e-3);
            let smoothing = item.style.corners.smoothing as f64;

            let owned_path: Option<BezPath> = network.as_ref().filter(|n| !n.is_empty()).map(|vn| build_vector_network_path(vn, corner_r, smoothing));
            let cached_path = if owned_path.is_none() {
                cache.parse_svg_path(d)
            } else {
                None
            };
            let rounded_path_owned;
            let effective_path_opt: Option<&BezPath> = if let Some(ref p) = owned_path {
                Some(p)
            } else if let Some(ref p) = cached_path {
                if corner_r > 0.05 {
                    rounded_path_owned = build_rounded_bezpath(p.as_ref(), corner_r, smoothing);
                    Some(&rounded_path_owned)
                } else {
                    Some(p.as_ref())
                }
            } else {
                None
            };

            if let Some(effective_path) = effective_path_opt {
                let bbox = effective_path.bounding_box();
                let bw = bbox.width().max(1.0);
                let bh = bbox.height().max(1.0);
                let bounds = Rect::new(bbox.x0, bbox.y0, bbox.x0 + bw, bbox.y0 + bh);
                let warp_bounds = if let Some([vx, vy, vw, vh]) = view_box {
                    if *vw > 1e-3 && *vh > 1e-3 {
                        Rect::new(*vx as f64, *vy as f64, (*vx + *vw) as f64, (*vy + *vh) as f64)
                    } else {
                        bounds
                    }
                } else {
                    bounds
                };
                let active_warp = item.style.warp.as_ref().filter(|w| w.is_valid());
                let warped_effective_owned = active_warp.map(|w| warp_bezpath(effective_path, warp_bounds, w));
                let effective_path = warped_effective_owned.as_ref().unwrap_or(effective_path);
                // Jika `view_box` diisi, skalakan 1:1 mengikuti `Node.frame` tanpa trade-off;
                // jika kosong, fallback pusatkan via `bbox.center()`.
                let path_tr = if let Some([vx, vy, vw, vh]) = view_box {
                    if *vw > 1e-3 && *vh > 1e-3 {
                        let (lbw, lbh) = unwarped_item_size(item);
                        let sx = lbw / (*vw as f64);
                        let sy = lbh / (*vh as f64);
                        tr * Affine::scale_non_uniform(sx, sy)
                            * Affine::translate((
                                -((*vx as f64) + (*vw as f64) * 0.5),
                                -((*vy as f64) + (*vh as f64) * 0.5),
                            ))
                    } else {
                        tr * Affine::translate((-bbox.center().x, -bbox.center().y))
                    }
                } else {
                    tr * Affine::translate((-bbox.center().x, -bbox.center().y))
                };
                let vello_rule = match fill_rule {
                    FillRule::EvenOdd => Fill::EvenOdd,
                    FillRule::NonZero => Fill::NonZero,
                };
                if is_cropped {
                    let clip_rect = Rect::new(
                        warp_bounds.x0 + warp_bounds.width() * cl,
                        warp_bounds.y0 + warp_bounds.height() * ct,
                        warp_bounds.x0 + warp_bounds.width() * cr,
                        warp_bounds.y0 + warp_bounds.height() * cb,
                    );
                    scene.push_layer(Fill::NonZero, Mix::Normal, 1.0, path_tr, &clip_rect);
                }
                draw_drop_shadows_for_shape(
                    scene,
                    effective_path,
                    vello_rule,
                    path_tr,
                    &item.style.shadows,
                    0.0,
                    false,
                    !needs_layer && !is_cropped,
                    engine,
                    out_w,
                    out_h,
                    &mut gpu_accum,
                );

                let region_fill_owned = network
                    .as_ref()
                    .filter(|vn| !vn.regions.is_empty())
                    .map(|vn| {
                        let raw = build_vector_network_fill_path(vn);
                        if let Some(w) = active_warp {
                            warp_bezpath(&raw, warp_bounds, w)
                        } else {
                            raw
                        }
                    });
                let fill_target = region_fill_owned.as_ref().unwrap_or(effective_path);
                let is_trimmed = *trim_start > 0.001 || *trim_end < 0.999;
                let has_var_width = network.as_ref().is_some_and(|vn| vn.has_variable_width());
                let path_has_opaque_fill = item.style.fills.iter().any(|p| match p {
                    Paint::Solid(c) => c.to_rgba8().is_some_and(|rgba| rgba[3] == 255),
                    _ => false,
                });
                let draw_path_stroke_pass = |scene: &mut vello::Scene, st: &ResolvedStroke, width_mult: f32| {
                    if !is_trimmed && has_var_width {
                        if let Some(vn) = network.as_ref() {
                            let raw_vw = build_variable_width_stroke_outline(
                                vn,
                                ((st.width * width_mult) as f64) / vb_scale.max(1e-3),
                                st.line_cap,
                                st.line_join,
                                st.miter_limit as f64,
                            );
                            let vw_outline = if let Some(w) = active_warp {
                                warp_bezpath(&raw_vw, warp_bounds, w)
                            } else {
                                raw_vw
                            };
                            draw_paint_fill(
                                scene,
                                &st.paint,
                                Fill::NonZero,
                                path_tr,
                                &vw_outline,
                                bounds,
                                1.0,
                            );
                        }
                    } else if is_trimmed {
                        let s = trim_start.clamp(0.0, 1.0) as f64;
                        let e = trim_end.clamp(s as f32, 1.0) as f64;
                        let span = e - s;
                        if span > 1e-4 {
                            let total_len = effective_path.perimeter(0.1).max(1e-3);
                            let dash_len = span * total_len;
                            let gap_len = total_len;
                            let period = dash_len + gap_len;
                            let start_pos =
                                ((s + (*trim_offset as f64)) * total_len).rem_euclid(total_len);
                            let dash_off = (-start_pos).rem_euclid(period);
                            let mut vstroke = map_stroke_spec(st);
                            vstroke.width *= width_mult as f64;
                            vstroke.dash_pattern = vec![dash_len, gap_len].into();
                            vstroke.dash_offset = dash_off;
                            draw_paint_stroke(
                                scene,
                                &st.paint,
                                &vstroke,
                                path_tr,
                                effective_path,
                                bounds,
                                1.0,
                            );
                        }
                    } else if (width_mult - 1.0).abs() > 1e-3 {
                        draw_stroke_with_width(scene, st, st.width * width_mult, path_tr, effective_path, bounds, 1.0);
                    } else {
                        draw_stroke(scene, st, path_tr, effective_path, bounds, 1.0);
                    }
                };
                for st in &item.style.strokes {
                    if st.align == StrokeAlign::Outside && st.width > 0.001 {
                        if path_has_opaque_fill {
                            draw_path_stroke_pass(scene, st, 2.0);
                        } else {
                            let pad = (st.width as f64) * 2.5 + 4.0;
                            let outer_clip = bounds.inflate(pad, pad);
                            scene.push_layer(Fill::NonZero, Mix::Normal, 1.0, path_tr, &outer_clip);
                            draw_path_stroke_pass(scene, st, 2.0);
                            scene.push_layer(
                                vello_rule,
                                PenikoBlendMode::new(Mix::Normal, Compose::DestOut),
                                1.0,
                                path_tr,
                                fill_target,
                            );
                            scene.fill(vello_rule, path_tr, Color::WHITE, None, fill_target);
                            scene.pop_layer();
                            scene.pop_layer();
                        }
                    }
                }
                for b in &item.style.fills {
                    let p = b;
                    draw_paint_fill(scene, p, vello_rule, path_tr, fill_target, bounds, 1.0);
                }
                draw_inner_shadows_for_shape(scene, fill_target, path_tr, &item.style.shadows, bw, bh);
                for st in &item.style.strokes {
                    if st.width <= 0.001 {
                        continue;
                    }
                    match st.align {
                        StrokeAlign::Outside => {}
                        StrokeAlign::Center => draw_path_stroke_pass(scene, st, 1.0),
                        StrokeAlign::Inside => {
                            scene.push_layer(vello_rule, Mix::Normal, 1.0, path_tr, fill_target);
                            draw_path_stroke_pass(scene, st, 2.0);
                            scene.pop_layer();
                        }
                    }
                }
                if is_cropped {
                    scene.pop_layer();
                }
            }
        }
        ResolvedContent::Text(doc) => {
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
                text_item_op,
                text_accum,
            );
        }
        ResolvedContent::Image {
            asset_id,
            src,
            fit,
            focal,
        } => {
            let bw = &item.local_bounds.width();
            let bh = &item.local_bounds.height();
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
                let sw = img.width.max(1) as f64;
                let sh = img.height.max(1) as f64;
                let lbw = (*bw as f64).max(1e-3);
                let lbh = (*bh as f64).max(1e-3);
                let fx = focal.x.clamp(0.0, 1.0) as f64;
                let fy = focal.y.clamp(0.0, 1.0) as f64;
                let (draw_w, draw_h, ox, oy) = match *fit {
                    MediaFit::Fill => (lbw, lbh, 0.0, 0.0),
                    MediaFit::Contain => {
                        let s = (lbw / sw).min(lbh / sh);
                        let rw = sw * s;
                        let rh = sh * s;
                        (rw, rh, (lbw - rw) * 0.5, (lbh - rh) * 0.5)
                    }
                    MediaFit::Cover => {
                        let s = (lbw / sw).max(lbh / sh);
                        let rw = sw * s;
                        let rh = sh * s;
                        (rw, rh, (lbw - rw) * fx, (lbh - rh) * fy)
                    }
                    MediaFit::None => (sw, sh, (lbw - sw) * 0.5, (lbh - sh) * 0.5),
                };
                let effective_cr = item.style.corners.radius;
                let clip_shape = if is_cropped {
                    build_rounded_rect_path_from_rect(
                        cropped_local_rect(lbw, lbh, item),
                        effective_cr,
                        item.style.corners.smoothing,
                    )
                } else {
                    build_rounded_rect_path(lbw, lbh, effective_cr, item.style.corners.smoothing)
                };
                let img_bounds = Rect::new(-lbw * 0.5, -lbh * 0.5, lbw * 0.5, lbh * 0.5);
                let avg_r = (effective_cr[0] + effective_cr[1] + effective_cr[2] + effective_cr[3])
                    as f64
                    * 0.25;
                let uniform_corners = effective_cr.windows(2).all(|w| (w[0] - w[1]).abs() < 0.01)
                    && item.style.corners.smoothing < 0.01;
                draw_drop_shadows_for_shape(
                    scene,
                    &clip_shape,
                    Fill::NonZero,
                    tr,
                    &item.style.shadows,
                    avg_r,
                    uniform_corners,
                    !needs_layer,
                    engine,
                    out_w,
                    out_h,
                    &mut gpu_accum,
                );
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
                    || matches!(*fit, MediaFit::Cover | MediaFit::None)
                    || effective_cr.iter().any(|&r| r > 0.01)
                    || !item.style.shadows.is_empty();
                if clip_img {
                    scene.push_layer(Fill::NonZero, Mix::Normal, 1.0, tr, &clip_shape);
                }
                // Pick pre-filtered mip level matching rendered pixel size (eliminates Nyquist aliasing in Vello)
                let tc = tr.as_coeffs();
                let tr_sx = tc[0].hypot(tc[1]);
                let tr_sy = tc[2].hypot(tc[3]);
                let (mw, mh, mrgba) = img.select_mip(draw_w * tr_sx, draw_h * tr_sy);
                let img_tr = tr
                    * Affine::translate((-lbw * 0.5 + ox, -lbh * 0.5 + oy))
                    * Affine::scale_non_uniform(
                        draw_w / mw.max(1) as f64,
                        draw_h / mh.max(1) as f64,
                    );
                draw_static_rgba_into_scene(
                    scene,
                    cache,
                    mrgba,
                    mw,
                    mh,
                    img_tr,
                    1.0,
                );
                if !item.style.shadows.is_empty() {
                    draw_inner_shadows_for_shape(
                        scene,
                        &clip_shape,
                        tr,
                        &item.style.shadows,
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
        ResolvedContent::Video {
            asset_id,
            src,
            fit,
            media_time,
            ..
        } => {
            let bw = &item.local_bounds.width();
            let bh = &item.local_bounds.height();
            if let Some(fp) = frames.as_deref_mut() {
                let aid = asset_id.unwrap_or_else(|| {
                    use std::hash::{Hash, Hasher};
                    let mut h = std::collections::hash_map::DefaultHasher::new();
                    src.hash(&mut h);
                    Uuid::from_u128(h.finish() as u128)
                });
                let sampled_video: Option<(u32, u32, Arc<Vec<u8>>, bool)> =
                    if let Some((src_w, src_h, vbuf_arc)) =
                        fp.sample_video_frame_native(aid, *media_time)
                    {
                        Some((src_w, src_h, vbuf_arc, true))
                    } else {
                        let base_w = (bw * sx_scale).round().max(1.0) as u32;
                        let base_h = (bh * sy_scale).round().max(1.0) as u32;
                        fp.sample_video_frame_fit(aid, *media_time, base_w, base_h, *fit)
                            .map(|vbuf_arc| (base_w, base_h, vbuf_arc, false))
                    };
                if let Some((vid_w, vid_h, vbuf_arc, is_native)) = sampled_video {
                    let lbw = (*bw as f64).max(1e-3);
                    let lbh = (*bh as f64).max(1e-3);
                    let sw = vid_w.max(1) as f64;
                    let sh = vid_h.max(1) as f64;
                    let (draw_w, draw_h, ox, oy) = if is_native {
                        match *fit {
                            MediaFit::Fill => (lbw, lbh, 0.0, 0.0),
                            MediaFit::Contain => {
                                let s = (lbw / sw).min(lbh / sh);
                                let rw = sw * s;
                                let rh = sh * s;
                                (rw, rh, (lbw - rw) * 0.5, (lbh - rh) * 0.5)
                            }
                            MediaFit::Cover => {
                                let s = (lbw / sw).max(lbh / sh);
                                let rw = sw * s;
                                let rh = sh * s;
                                (rw, rh, (lbw - rw) * 0.5, (lbh - rh) * 0.5)
                            }
                            MediaFit::None => (sw, sh, (lbw - sw) * 0.5, (lbh - sh) * 0.5),
                        }
                    } else {
                        (lbw, lbh, 0.0, 0.0)
                    };
                    let has_cr = item.style.corners.radius.iter().any(|&v| v > 0.01);
                    let clip_shape = if is_cropped {
                        build_rounded_rect_path_from_rect(
                            cropped_local_rect(lbw, lbh, item),
                            item.style.corners.radius,
                            item.style.corners.smoothing,
                        )
                    } else {
                        build_rounded_rect_path(lbw, lbh, item.style.corners.radius, item.style.corners.smoothing)
                    };
                    let vid_bounds = Rect::new(-lbw * 0.5, -lbh * 0.5, lbw * 0.5, lbh * 0.5);
                    let cr_v = item.style.corners.radius;
                    let avg_r = (cr_v[0] + cr_v[1] + cr_v[2] + cr_v[3]) as f64 * 0.25;
                    let uniform_corners = cr_v.windows(2).all(|w| (w[0] - w[1]).abs() < 0.01)
                        && item.style.corners.smoothing < 0.01;
                    draw_drop_shadows_for_shape(
                        scene,
                        &clip_shape,
                        Fill::NonZero,
                        tr,
                        &item.style.shadows,
                        avg_r,
                        uniform_corners,
                        !needs_layer,
                        engine,
                        out_w,
                        out_h,
                        &mut gpu_accum,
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
                    let clip_vid = is_cropped
                        || (is_native && matches!(*fit, MediaFit::Cover | MediaFit::None))
                        || has_cr
                        || item.style.clip_content
                        || !item.style.shadows.is_empty();
                    if clip_vid {
                        scene.push_layer(Fill::NonZero, Mix::Normal, 1.0, tr, &clip_shape);
                    }
                    // GPU-side Affine scaling & MediaFit positioning (0 CPU swscale on resize!)
                    let vid_tr = tr
                        * Affine::translate((-lbw * 0.5 + ox, -lbh * 0.5 + oy))
                        * Affine::scale_non_uniform(draw_w / sw, draw_h / sh);
                    // Transient video frame: never pollutes static RGBA blob cache
                    draw_transient_video_into_scene(scene, vbuf_arc, vid_w, vid_h, vid_tr, 1.0);
                    draw_inner_shadows_for_shape(
                        scene,
                        &clip_shape,
                        tr,
                        &item.style.shadows,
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
        ResolvedContent::Empty
       
        | ResolvedContent::Effect(_)
        | ResolvedContent::Transition(_) => {}
        ResolvedContent::Composition {
            source_width,
            source_height,
            plan,
            ..
        } => {
            let (lbw, lbh) = unwarped_item_size(item);
            let sw = (*source_width).max(1) as f64;
            let sh = (*source_height).max(1) as f64;
            let comp_tr = tr
                * Affine::scale_non_uniform(lbw / sw, lbh / sh)
                * Affine::translate((-sw * 0.5, -sh * 0.5));
            let clip_rect = Rect::new(0.0, 0.0, sw, sh);
            scene.push_layer(Fill::NonZero, Mix::Normal, 1.0, comp_tr, &clip_rect);
            for sub in &plan.items {
                if matches!(
                    sub.content,
                    ResolvedContent::Empty
                        | ResolvedContent::Effect(_)
                        | ResolvedContent::Transition(_)
                ) {
                    continue;
                }
                draw_item_into_scene(
                    scene,
                    sub,
                    *source_width,
                    *source_height,
                    out_w,
                    out_h,
                    sx_scale,
                    sy_scale,
                    Some(comp_tr),
                    assets,
                    frames,
                    engine,
                    fonts,
                    cache,
                    sub.opacity,
                    None,
                );
            }
            scene.pop_layer();
        }
    }

    if needs_layer {
        scene.pop_layer();
    }
}
