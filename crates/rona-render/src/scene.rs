use crate::cache::{
    draw_rgba_arc_into_scene, draw_rgba_arc_uncached_into_scene, draw_rgba_image_into_scene,
    fit_resize_rgba_cached, load_image_cached, load_image_from_bytes_cached, load_rona_cached,
    map_blend_mode,
};
use crate::shapes::{
    build_item_affine, build_polygon_path, build_rounded_rect_path,
    build_rounded_rect_path_from_rect, cropped_local_rect,
    draw_drop_shadows_for_shape, draw_inner_shadows_for_shape, draw_paint_fill, draw_paint_stroke,
    draw_stroke, draw_stroke_with_width, effective_crop_bounds, item_local_bounds_size,
    map_stroke_spec,
};
use crate::text_scene::{draw_text_doc_into_scene, parse_svg_path_cached};
use crate::{gpu, text, CustomNodeRenderer, FrameProvider};
use rona_core::{
    evaluate_rona_with_duration, BlendMode, FillRule, FilterEffect, Paint,
    RenderItem, RenderPlan, ResolvedNodeBody, RonaPackage, StrokeAlign, StrokeSpec,
};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use uuid::Uuid;
use vello::kurbo::{self, Affine, Point, Rect, Shape};
use vello::peniko::{Color, Fill, Mix};

/// Lookup aset tertanam zero-allocation dengan dukungan overlay bertingkat untuk `ComponentRef`.
#[derive(Clone, Copy)]
pub(crate) struct AssetLookup<'a> {
    current: &'a HashMap<String, Vec<u8>>,
    parent: Option<&'a AssetLookup<'a>>,
}

impl<'a> AssetLookup<'a> {
    pub(crate) fn new(base: &'a HashMap<String, Vec<u8>>) -> Self {
        Self {
            current: base,
            parent: None,
        }
    }

    pub(crate) fn child(&'a self, overlay: &'a HashMap<String, Vec<u8>>) -> Self {
        if overlay.is_empty() {
            *self
        } else {
            Self {
                current: overlay,
                parent: Some(self),
            }
        }
    }

    pub(crate) fn get(&self, key: &str) -> Option<&'a Vec<u8>> {
        if let Some(v) = self.current.get(key) {
            return Some(v);
        }
        let mut cur = self.parent;
        while let Some(p) = cur {
            if let Some(v) = p.current.get(key) {
                return Some(v);
            }
            cur = p.parent;
        }
        None
    }
}

/// State akumulator GPU-resident yang diteruskan ke `draw_item_into_scene` agar sub-item berfilter
/// di dalam `ComponentRef` dapat langsung di-flush ke `accum_buf` tanpa CPU readback perantara.
pub(crate) struct GpuAccumState<'a> {
    pub active: &'a mut bool,
    pub base_color_rgba: &'a mut [u8; 4],
    pub scene_has_content: &'a mut bool,
}

impl<'a> GpuAccumState<'a> {
    pub(crate) fn flush_scene(
        &mut self,
        runner: &gpu::WgpuShaderRunner,
        scene: &mut vello::Scene,
        w: u32,
        h: u32,
    ) -> Result<(), String> {
        if !*self.active {
            runner.gpu_accum_begin(w, h, *self.base_color_rgba)?;
            *self.base_color_rgba = [0, 0, 0, 0];
            *self.active = true;
        }
        if *self.scene_has_content {
            runner.gpu_accum_composite_vello_scene(
                scene,
                w,
                h,
                &[],
                BlendMode::Normal,
                1.0,
            )?;
            scene.reset();
            *self.scene_has_content = false;
        }
        Ok(())
    }
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn render_canvas_background<'f>(
    scene: &mut vello::Scene,
    runner: &gpu::WgpuShaderRunner,
    bg: &rona_core::ResolvedCanvasBackground,
    plan: &RenderPlan,
    dw: u32,
    dh: u32,
    w: u32,
    h: u32,
    sx_scale: f32,
    sy_scale: f32,
    elements: &[RonaPackage],
    asset_paths: &HashMap<Uuid, PathBuf>,
    bundled_assets: AssetLookup<'_>,
    frames: &mut Option<&mut (dyn FrameProvider + 'f)>,
    custom_renderer: Option<&dyn CustomNodeRenderer>,
    text_renderer: &mut Option<&mut text::TextRenderer>,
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
                runner,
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
                elements,
                asset_paths,
                bundled_assets,
                frames,
                custom_renderer,
                text_renderer,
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
                runner,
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
                elements,
                asset_paths,
                bundled_assets,
                frames,
                custom_renderer,
                text_renderer,
                gpu_accum,
            )?;
        }
        rona_core::ResolvedCanvasBackground::BlurredSource {
            blur,
            opacity,
            tint,
        } => {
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
                    runner,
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
                    elements,
                    asset_paths,
                    bundled_assets,
                    frames,
                    custom_renderer,
                    text_renderer,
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

/// Dimensi downsample untuk `CanvasBackground::BlurredSource` agar konsisten antara
/// pre-sampling (`export.rs`) dan kompositor (`render_media_bg_item`).
pub fn blurred_bg_dims(w: u32, h: u32) -> (u32, u32) {
    if w <= 360 && h <= 360 {
        return (w.max(1), h.max(1));
    }
    let bw = ((w as f32 * 0.25).round() as u32).clamp(64, w.max(1));
    let bh = ((h as f32 * 0.25).round() as u32).clamp(64, h.max(1));
    (bw, bh)
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn render_media_bg_item<'f>(
    scene: &mut vello::Scene,
    runner: &gpu::WgpuShaderRunner,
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
    elements: &[RonaPackage],
    asset_paths: &HashMap<Uuid, PathBuf>,
    bundled_assets: AssetLookup<'_>,
    frames: &mut Option<&mut (dyn FrameProvider + 'f)>,
    custom_renderer: Option<&dyn CustomNodeRenderer>,
    text_renderer: &mut Option<&mut text::TextRenderer>,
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
        // Downsample 4x (16x lebih sedikit piksel) untuk blur latar belakang yang jauh lebih cepat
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
            elements,
            asset_paths,
            bundled_assets,
            frames,
            custom_renderer,
            Some(runner),
            text_renderer,
            1.0,
            None,
        );
        if let Some(ga) = gpu_accum.as_deref_mut() {
            // 100% GPU-resident: blur pada bw x bh + bilinear upsample ke accum_buf (0 CPU readback!)
            ga.flush_scene(runner, scene, w, h)?;
            runner.gpu_accum_composite_blurred_bg(&sub_scene, bw, bh, w, h, scaled_blur, op)?;
        } else {
            let rgba = runner.render_vello_scene_with_filters_rgba(
                &sub_scene,
                bw,
                bh,
                Color::TRANSPARENT,
                &[rona_core::FilterEffect::Blur { radius: scaled_blur }],
            )?;
            let up_tr = Affine::scale_non_uniform(w as f64 / bw as f64, h as f64 / bh as f64);
            draw_rgba_image_into_scene(scene, rgba, bw, bh, up_tr, op);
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
            elements,
            asset_paths,
            bundled_assets,
            frames,
            custom_renderer,
            Some(runner),
            text_renderer,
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
    elements: &[RonaPackage],
    asset_paths: &HashMap<Uuid, PathBuf>,
    bundled_assets: AssetLookup<'_>,
    frames: &mut Option<&mut (dyn FrameProvider + 'f)>,
    custom_renderer: Option<&dyn CustomNodeRenderer>,
    runner: Option<&gpu::WgpuShaderRunner>,
    text_renderer: &mut Option<&mut text::TextRenderer>,
    opacity: f32,
    mut gpu_accum: Option<&mut GpuAccumState<'_>>,
) {
    let op = opacity.clamp(0.0, 1.0);
    if op <= 0.004 {
        return;
    }

    if !item.masks.is_empty() {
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
            elements,
            asset_paths,
            bundled_assets,
            frames,
            custom_renderer,
            runner,
            text_renderer,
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
        // Start mask accumulator with full white when first mask subtracts from canvas or is an inverted mask (unless double-inverted by Subtract).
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
            let is_luminance = matches!(
                resolved_mask.kind,
                rona_core::MaskKind::Luminance | rona_core::MaskKind::InvertedLuminance
            );
            let (outer_invert_add, compose_opt) = if idx == 0 {
                if first_needs_white {
                    (false, Some(vello::peniko::Compose::DestOut))
                } else {
                    (false, None)
                }
            } else if is_inverted {
                match resolved_mask.mode {
                    // Add (1 - mask): composite an inverted sub-layer with SrcOver
                    rona_core::MaskCombineMode::Add => (true, Some(vello::peniko::Compose::DestOut)),
                    // Intersect with (1 - mask): dst * (1 - mask) = DestOut
                    rona_core::MaskCombineMode::Intersect => (false, Some(vello::peniko::Compose::DestOut)),
                    // Subtract (1 - mask): dst * mask = DestIn
                    rona_core::MaskCombineMode::Subtract => (false, Some(vello::peniko::Compose::DestIn)),
                    // Exclude (XOR) with inverted mask
                    rona_core::MaskCombineMode::Exclude => (true, Some(vello::peniko::Compose::Xor)),
                }
            } else {
                match resolved_mask.mode {
                    rona_core::MaskCombineMode::Add => (false, None),
                    rona_core::MaskCombineMode::Subtract => (false, Some(vello::peniko::Compose::DestOut)),
                    rona_core::MaskCombineMode::Intersect => (false, Some(vello::peniko::Compose::DestIn)),
                    rona_core::MaskCombineMode::Exclude => (false, Some(vello::peniko::Compose::Xor)),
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
                    rona_core::FilterEffect::Blur { radius } => Some(radius.max(0.0)),
                    _ => None,
                })
                .fold(resolved_mask.feather.max(0.0), f32::max);
            let blur_scale = ((sx_scale + sy_scale) * 0.5).max(0.01);
            let scaled_feather = doc_feather * blur_scale;

            if is_luminance {
                if let Some(r) = runner {
                    let mw = if scaled_feather > 0.5 {
                        (out_w / 2).max(64).min(out_w)
                    } else {
                        out_w.max(1)
                    };
                    let mh = if scaled_feather > 0.5 {
                        (out_h / 2).max(64).min(out_h)
                    } else {
                        out_h.max(1)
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
                        elements,
                        asset_paths,
                        bundled_assets,
                        frames,
                        custom_renderer,
                        runner,
                        text_renderer,
                        resolved_mask.item.opacity,
                        None,
                    );
                    let blur_filters: Vec<FilterEffect> = if m_feather > 0.5 {
                        vec![FilterEffect::Blur { radius: m_feather }]
                    } else {
                        Vec::new()
                    };
                    if let Ok(lum_rgba) = r.render_vello_scene_luminance_mask_rgba(
                        &mask_scene,
                        mw,
                        mh,
                        Color::TRANSPARENT,
                        &blur_filters,
                    ) {
                        let up_tr = Affine::scale_non_uniform(
                            out_w as f64 / mw as f64,
                            out_h as f64 / mh as f64,
                        );
                        draw_rgba_image_into_scene(scene, lum_rgba, mw, mh, up_tr, 1.0);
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
                        elements,
                        asset_paths,
                        bundled_assets,
                        frames,
                        custom_renderer,
                        runner,
                        text_renderer,
                        resolved_mask.item.opacity,
                        None,
                    );
                }
            } else if scaled_feather > 0.5 {
                if let ResolvedNodeBody::Rect {
                    width: rw,
                    height: rh,
                    corner_radius,
                    ..
                } = &resolved_mask.item.body
                {
                    // Zero-readback: gambar feathered rect mask langsung di Vello
                    let mask_tr = if let Some(ptr) = parent_tr {
                        ptr * build_item_affine(
                            &resolved_mask.item,
                            0.0,
                            0.0,
                            1.0,
                            1.0,
                            doc_w,
                            elements,
                            text_renderer,
                        )
                    } else {
                        build_item_affine(
                            &resolved_mask.item,
                            out_w as f64 * 0.5,
                            out_h as f64 * 0.5,
                            sx_scale as f64,
                            sy_scale as f64,
                            doc_w,
                            elements,
                            text_renderer,
                        )
                    };
                    let rect = Rect::new(
                        -*rw as f64 * 0.5,
                        -*rh as f64 * 0.5,
                        *rw as f64 * 0.5,
                        *rh as f64 * 0.5,
                    );
                    let r = (corner_radius[0] as f64).max(resolved_mask.item.style.corner_radius[0] as f64);
                    let alpha = (resolved_mask.item.opacity.clamp(0.0, 1.0) * 255.0).round() as u8;
                    scene.draw_blurred_rounded_rect(
                        mask_tr,
                        rect,
                        Color::from_rgba8(255, 255, 255, alpha),
                        r,
                        doc_feather as f64,
                    );
                } else if let Some(r) = runner {
                    // Downsample 2x (4x lebih sedikit piksel) untuk non-rect feathered mask
                    let mw = (out_w / 2).max(64).min(out_w);
                    let mh = (out_h / 2).max(64).min(out_h);
                    let msx = sx_scale * (mw as f32 / out_w.max(1) as f32);
                    let msy = sy_scale * (mh as f32 / out_h.max(1) as f32);
                    let m_feather = (scaled_feather * (mw as f32 / out_w.max(1) as f32)).max(0.5);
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
                        elements,
                        asset_paths,
                        bundled_assets,
                        frames,
                        custom_renderer,
                        runner,
                        text_renderer,
                        resolved_mask.item.opacity,
                        None,
                    );
                    if let Ok(blurred_mask) = r.render_vello_scene_with_filters_rgba(
                        &mask_scene,
                        mw,
                        mh,
                        Color::TRANSPARENT,
                        &[rona_core::FilterEffect::Blur { radius: m_feather }],
                    ) {
                        let up_tr = Affine::scale_non_uniform(
                            out_w as f64 / mw as f64,
                            out_h as f64 / mh as f64,
                        );
                        draw_rgba_image_into_scene(
                            scene,
                            blurred_mask,
                            mw,
                            mh,
                            up_tr,
                            1.0,
                        );
                    }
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
                    elements,
                    asset_paths,
                    bundled_assets,
                    frames,
                    custom_renderer,
                    runner,
                    text_renderer,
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
        ptr * build_item_affine(item, 0.0, 0.0, 1.0, 1.0, doc_w, elements, text_renderer)
    } else {
        let cx = out_w as f64 * 0.5;
        let cy = out_h as f64 * 0.5;
        build_item_affine(
            item,
            cx,
            cy,
            sx_scale as f64,
            sy_scale as f64,
            doc_w,
            elements,
            text_renderer,
        )
    };

    let eff_blend = item.style.blend_mode;
    let needs_layer = eff_blend != BlendMode::Normal || op < 0.996;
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
        draw_drop_shadows_for_shape(
            scene,
            shape,
            tr,
            &item.style.drop_shadows,
            shadow_radius,
            sx_scale,
        );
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
            let avg_r = (effective_cr[0] + effective_cr[1] + effective_cr[2] + effective_cr[3]) as f64 * 0.25;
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
            let line = kurbo::Line::new((*x1 as f64, *y1 as f64), (*x2 as f64, *y2 as f64)).to_path(0.1);
            let bb = line.bounding_box();
            let bounds = Rect::new(
                bb.x0,
                bb.y0,
                bb.x0 + bb.width().max(1.0),
                bb.y0 + bb.height().max(1.0),
            );
            draw_shape_with_style(scene, &line, Fill::NonZero, bounds, 0.0, None, Some(stroke));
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
            if let Some(path) = parse_svg_path_cached(d) {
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
                draw_drop_shadows_for_shape(scene, path.as_ref(), tr, &item.style.drop_shadows, 0.0, sx_scale);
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
                            let start_pos = ((s + (*trim_offset as f64)) * total_len).rem_euclid(total_len);
                            // Match SVG negative dashoffset parity (non-negative modulo period).
                            let dash_off = (-start_pos).rem_euclid(period);
                            let mut vstroke = map_stroke_spec(st);
                            vstroke.dash_pattern = vec![dash_len, gap_len].into();
                            vstroke.dash_offset = dash_off;
                            draw_paint_stroke(scene, &st.paint, &vstroke, tr, path.as_ref(), bounds, 1.0);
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
            draw_text_doc_into_scene(
                scene,
                tr,
                item,
                doc,
                runner,
                text_renderer,
                sx_scale,
                sy_scale,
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
                .and_then(|aid| asset_paths.get(&aid))
                .and_then(|path| load_image_cached(cache_id, path))
                .or_else(|| {
                    if !src.is_empty() {
                        if let Some(bytes) = bundled_assets.get(src.as_str()) {
                            return load_image_from_bytes_cached(cache_id, bytes);
                        }
                        let p = PathBuf::from(src);
                        if p.exists() {
                            return load_image_cached(cache_id, &p);
                        }
                    }
                    None
                });
            if let Some(img) = img_opt {
                let base_w = (bw * sx_scale).round().max(1.0) as u32;
                let base_h = (bh * sy_scale).round().max(1.0) as u32;
                let resized = fit_resize_rgba_cached(cache_id, &img, base_w, base_h, *fit, *focal_point);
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
                let avg_r = (effective_cr[0] + effective_cr[1] + effective_cr[2] + effective_cr[3]) as f64 * 0.25;
                draw_drop_shadows_for_shape(scene, &clip_shape, tr, &item.style.drop_shadows, avg_r, sx_scale);
                for st in &item.style.strokes {
                    if st.align == StrokeAlign::Outside && st.width > 0.001 {
                        draw_stroke_with_width(scene, st, st.width * 2.0, tr, &clip_shape, img_bounds, 1.0);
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
                // Filter media ditangani 100% di GPU via jalur `accum_buf` (0 CPU readback).
                draw_rgba_arc_into_scene(scene, Arc::clone(&resized), base_w, base_h, img_tr, 1.0);
                if !item.style.inner_shadows.is_empty() {
                    draw_inner_shadows_for_shape(scene, &clip_shape, tr, &item.style.inner_shadows, lbw, lbh);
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
                        StrokeAlign::Center => draw_stroke(scene, st, tr, &clip_shape, img_bounds, 1.0),
                        StrokeAlign::Inside => {
                            scene.push_layer(Fill::NonZero, Mix::Normal, 1.0, tr, &clip_shape);
                            draw_stroke_with_width(scene, st, st.width * 2.0, tr, &clip_shape, img_bounds, 1.0);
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
                    draw_drop_shadows_for_shape(scene, &clip_shape, tr, &item.style.drop_shadows, avg_r, sx_scale);
                    for st in &item.style.strokes {
                        if st.align == StrokeAlign::Outside && st.width > 0.001 {
                            draw_stroke_with_width(scene, st, st.width * 2.0, tr, &clip_shape, vid_bounds, 1.0);
                        }
                    }
                    let clip_vid = is_cropped || has_cr || item.style.clip_content;
                    if clip_vid {
                        scene.push_layer(Fill::NonZero, Mix::Normal, 1.0, tr, &clip_shape);
                    }
                    let vid_tr = tr
                        * Affine::translate((-lbw * 0.5, -lbh * 0.5))
                        * Affine::scale_non_uniform(lbw / base_w as f64, lbh / base_h as f64);
                    // Frame video berubah setiap frame: gunakan Blob langsung tanpa RGBA_BLOB_CACHE
                    // agar tidak menggusur gambar statis/elemen dari cache 512 MB.
                    draw_rgba_arc_uncached_into_scene(
                        scene,
                        vbuf_arc,
                        base_w,
                        base_h,
                        vid_tr,
                        1.0,
                    );
                    draw_inner_shadows_for_shape(scene, &clip_shape, tr, &item.style.inner_shadows, lbw, lbh);
                    if clip_vid {
                        scene.pop_layer();
                    }
                    for st in &item.style.strokes {
                        if st.width <= 0.001 {
                            continue;
                        }
                        match st.align {
                            StrokeAlign::Outside => {}
                            StrokeAlign::Center => draw_stroke(scene, st, tr, &clip_shape, vid_bounds, 1.0),
                            StrokeAlign::Inside => {
                                scene.push_layer(Fill::NonZero, Mix::Normal, 1.0, tr, &clip_shape);
                                draw_stroke_with_width(scene, st, st.width * 2.0, tr, &clip_shape, vid_bounds, 1.0);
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
            let loaded_arc: Option<Arc<RonaPackage>> = if elements.iter().any(|e| e.manifest.id == *target_id) {
                None
            } else if let Some(rel) = package_rel_path {
                load_rona_cached(std::path::Path::new(rel))
            } else {
                None
            };
            let loaded_pkg: Option<&RonaPackage> = elements
                .iter()
                .find(|e| e.manifest.id == *target_id)
                .or(loaded_arc.as_deref());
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
                let comp_clip = item.style.clip_content || el.root.style.clip_content;
                let comp_clip_shape = if comp_clip {
                    let comp_clip_rect = Rect::new(0.0, 0.0, cw, ch);
                    let s = build_rounded_rect_path_from_rect(
                        comp_clip_rect,
                        item.style.corner_radius,
                    );
                    scene.push_layer(Fill::NonZero, Mix::Normal, 1.0, comp_tr, &s);
                    Some(s)
                } else {
                    None
                };
                if all_paths {
                    let sub_doc_w = el.manifest.canvas.width.max(1);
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
                            if let Some(path) = parse_svg_path_cached(d) {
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
                                    let (sbw, sbh) =
                                        item_local_bounds_size(sub_item, sub_doc_w, elements, text_renderer);
                                    sub_tr = sub_tr
                                        * Affine::translate((
                                            -(sub_item.anchor_x as f64 - 0.5) * sbw,
                                            -(sub_item.anchor_y as f64 - 0.5) * sbh,
                                        ));
                                }
                                sub_tr = sub_tr * Affine::translate((-cw * 0.5, -ch * 0.5));
                                let sub_cropped = cl > 0.001 || cr < 0.999 || ct > 0.001 || cb < 0.999;
                                let sub_blend = sub_item.style.blend_mode;
                                let sub_layer =
                                    sub_cropped || sop < 0.996 || sub_blend != BlendMode::Normal;
                                if sub_layer {
                                    let clip_rect = Rect::new(cl * cw, ct * ch, cr * cw, cb * ch);
                                    scene.push_layer(
                                        Fill::NonZero,
                                        map_blend_mode(sub_blend),
                                        sop,
                                        sub_tr,
                                        &clip_rect,
                                    );
                                }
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
                                if let Some(p) = fill.as_ref() {
                                    draw_paint_fill(scene, p, vello_rule, sub_tr, path.as_ref(), path_bounds, 1.0);
                                }
                                if let Some(st) = stroke.as_ref() {
                                    draw_stroke(scene, st, sub_tr, path.as_ref(), path_bounds, 1.0);
                                }
                                if sub_layer {
                                    scene.pop_layer();
                                }
                            }
                        }
                    }
                } else {
                    // Zero-allocation overlay lookup untuk aset tertanam elemen (tidak ada clone HashMap/Vec<u8>).
                    let sub_assets = bundled_assets.child(&el.assets);
                    let sub_center_tr = comp_tr * Affine::translate((cw * 0.5, ch * 0.5));
                    let sub_doc_w = el.manifest.canvas.width.max(1);
                    let sub_doc_h = el.manifest.canvas.height.max(1);
                    let can_flush_accum = !needs_layer && item.masks.is_empty();
                    for sub_item in &sub_plan.items {
                        let sop = (op * sub_item.opacity).clamp(0.0, 1.0);
                        if sop <= 0.004 || matches!(sub_item.body, ResolvedNodeBody::Empty) {
                            continue;
                        }
                        if !sub_item.filters.is_empty() {
                            if let Some(r) = runner {
                                if can_flush_accum {
                                    if let Some(ga) = gpu_accum.as_deref_mut() {
                                        if comp_clip {
                                            scene.pop_layer();
                                        }
                                        let flush_ok = ga.flush_scene(r, scene, out_w, out_h).is_ok();
                                        if comp_clip {
                                            if let Some(ref s) = comp_clip_shape {
                                                scene.push_layer(Fill::NonZero, Mix::Normal, 1.0, comp_tr, s);
                                            }
                                        }
                                        if flush_ok {
                                            let mut sub_scene = vello::Scene::new();
                                            if let Some(ref s) = comp_clip_shape {
                                                sub_scene.push_layer(Fill::NonZero, Mix::Normal, 1.0, comp_tr, s);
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
                                                elements,
                                                asset_paths,
                                                sub_assets,
                                                frames,
                                                custom_renderer,
                                                runner,
                                                text_renderer,
                                                1.0,
                                                None,
                                            );
                                            if comp_clip {
                                                sub_scene.pop_layer();
                                            }
                                            if r.gpu_accum_composite_vello_scene(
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
                                let mut sub_scene = vello::Scene::new();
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
                                    elements,
                                    asset_paths,
                                    sub_assets,
                                    frames,
                                    custom_renderer,
                                    runner,
                                    text_renderer,
                                    1.0,
                                    None,
                                );
                                if let Ok(item_rgba) = r.render_vello_scene_with_filters_rgba(
                                    &sub_scene,
                                    out_w,
                                    out_h,
                                    Color::TRANSPARENT,
                                    &sub_item.filters,
                                ) {
                                    let sub_blend = sub_item.style.blend_mode;
                                    if sub_blend != BlendMode::Normal {
                                        let clip = Rect::new(0.0, 0.0, out_w as f64, out_h as f64);
                                        scene.push_layer(
                                            Fill::NonZero,
                                            map_blend_mode(sub_blend),
                                            1.0,
                                            Affine::IDENTITY,
                                            &clip,
                                        );
                                        draw_rgba_image_into_scene(
                                            scene,
                                            item_rgba,
                                            out_w,
                                            out_h,
                                            Affine::IDENTITY,
                                            sop,
                                        );
                                        scene.pop_layer();
                                    } else {
                                        draw_rgba_image_into_scene(
                                            scene,
                                            item_rgba,
                                            out_w,
                                            out_h,
                                            Affine::IDENTITY,
                                            sop,
                                        );
                                    }
                                    continue;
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
                            elements,
                            asset_paths,
                            sub_assets,
                            frames,
                            custom_renderer,
                            runner,
                            text_renderer,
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
            if let Some(cr) = custom_renderer {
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
