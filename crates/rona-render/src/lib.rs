pub mod context;
pub mod provider;
#[cfg(feature = "svg")]
pub mod svg;
pub mod target;
pub mod text;

mod gpu;
mod pipeline;
mod vector;

pub use context::{RenderConfig, RenderContext, RenderError};
pub use pipeline::compositing::blurred_bg_dims;
pub use provider::{AssetStore, CustomNodeRenderer, FrameProvider, TransitionSource};
#[cfg(feature = "svg")]
pub use svg::{
    page_to_svg, render_items_to_svg, render_items_to_svg_with_fonts, render_plan_to_svg,
};
pub use target::{AsyncExportTicket, ExportFormat, RenderOutput, RenderTarget};
pub use text::{
    FontRegistry, GpuGlyph, GpuGlyphRun, TextLayoutMetrics, TextLineMetrics, TextStyleSpec,
    BUNDLED_FALLBACK_FONT, MAX_LINE_HEIGHT, MIN_LINE_HEIGHT,
};
pub use wgpu;

pub mod prelude {
    pub use crate::context::{RenderConfig, RenderContext, RenderError};
    pub use crate::provider::{AssetStore, CustomNodeRenderer, FrameProvider, TransitionSource};
    pub use crate::target::{AsyncExportTicket, ExportFormat, RenderOutput, RenderTarget};
    pub use crate::text::{FontRegistry, TextLayoutMetrics, TextLineMetrics, TextStyleSpec};
}

/// Validates WGSL compute shader structure without requiring an active GPU context.
/// For full GPU compilation validation, prefer `RenderContext::validate_wgsl`.
pub fn validate_wgsl(source: &str) -> Result<(), RenderError> {
    RenderContext::validate_wgsl_static(source)
}

/// Saves a straight-RGBA8 buffer to a PNG file on disk.
pub fn save_rgba_png(path: &std::path::Path, rgba: &[u8], w: u32, h: u32) -> Result<(), RenderError> {
    image::save_buffer(path, rgba, w, h, image::ColorType::Rgba8)
        .map_err(|e| RenderError::Io(format!("Failed to save PNG: {e}")))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pipeline::planner::try_plain_single_video_bypass;
    use crate::vector::cache::LruCache;
    use rona_core::{
        evaluate_rona, Bindable, CanvasBackground, CanvasSpec, DropShadow, FilterEffect,
        InnerShadow, MaskCombineMode, MaskKind, MaskSpec, MediaFit, Paint, RenderItem, RenderPlan,
        ResolvedNodeBody, ResolvedTextDoc, ResolvedTextSpan, Rona, RonaBody, RonaKind,
        RonaPlacement, RonaStyle, RonaTiming, TextAlign, TransitionKind,
    };
    use std::collections::HashMap;
    use std::sync::Arc;
    use uuid::Uuid;

    #[test]
    fn lru_cache_promotes_hits_and_respects_byte_budget() {
        let mut cache = LruCache::new(4, 100);
        cache.insert(1, 40, "one");
        cache.insert(2, 40, "two");
        assert_eq!(cache.get(1), Some("one"));
        cache.insert(3, 40, "three");
        assert_eq!(cache.get(2), None);
        assert_eq!(cache.get(1), Some("one"));
        assert_eq!(cache.get(3), Some("three"));
        assert_eq!(cache.total_bytes, 80);
    }

    #[test]
    fn render_context_text_renders_nonzero_pixels() {
        let mut ctx = RenderContext::new_headless(
            RenderConfig::new(640, 240).with_background("#000000FF"),
        )
        .expect("Headless RenderContext failed");
        let item = RenderItem {
            node_id: Uuid::new_v4(),
            kind: RonaKind::Text,
            name: "Hello".to_string(),
            local_time: 1.0,
            duration: 5.0,
            z_index: 0,
            world_x: 0.0,
            world_y: 0.0,
            scale_x: 1.0,
            scale_y: 1.0,
            rotation_deg: 0.0,
            skew_x: 0.0,
            skew_y: 0.0,
            anchor_x: 0.5,
            anchor_y: 0.5,
            opacity: 1.0,
            filters: Vec::new(),
            transform: rona_core::EvalTransform::default(),
            style: RonaStyle::default(),
            masks: Vec::new(),
            body: ResolvedNodeBody::Text(ResolvedTextDoc {
                spans: vec![ResolvedTextSpan {
                    text: "HELLO GPU".to_string(),
                    fill: Paint::Solid("#FFFFFFFF".to_string()),
                    font_family: "Default".to_string(),
                    font_size: 64.0,
                    font_weight: 700,
                    italic: false,
                    underline: false,
                    strikethrough: false,
                    highlight: None,
                    stroke: None,
                    scale: 1.0,
                    active_progress: 0.0,
                    ..Default::default()
                }],
                font_family: "Default".to_string(),
                font_size: 64.0,
                font_weight: 700,
                italic: false,
                fill: Paint::Solid("#FFFFFFFF".to_string()),
                stroke: None,
                align: TextAlign::Center,
                vertical_align: rona_core::VerticalAlign::Middle,
                line_height: 1.2,
                letter_spacing: 0.0,
                max_width: None,
                max_height: None,
                overflow: rona_core::TextOverflow::Wrap,
                background: None,
                text_reveal: 1.0,
            }),
        };
        let plan = RenderPlan {
            time: 1.0,
            background: None,
            items: vec![item],
            audio_items: Vec::new(),
        };
        let rgba = ctx
            .render_to_rgba(&plan, None, &AssetStore::empty())
            .expect("GPU render text failed");
        let bright = rgba
            .chunks_exact(4)
            .filter(|px| px[0] > 20 || px[1] > 20 || px[2] > 20)
            .count();
        assert!(bright > 50, "Expected visible white text pixels, got {bright}");
    }

    #[test]
    fn gpu_multi_mask_and_luminance_mask_zero_midframe_readbacks() {
        let mut ctx = RenderContext::new_headless(RenderConfig::new(200, 200))
            .expect("Headless RenderContext failed");

        let mask1 = Rona::new(
            RonaKind::Element,
            "__mask_rect",
            RonaBody::Rect {
                width: 100.0,
                height: 100.0,
                corner_radius: [0.0; 4],
                fill: Some(Bindable::Static(Paint::Solid("#ffffffff".to_string()))),
                stroke: None,
            },
        );
        let mask1_id = mask1.id;

        let mask2 = Rona::new(
            RonaKind::Element,
            "__mask_sub",
            RonaBody::Circle {
                radius: 20.0,
                fill: Some(Bindable::Static(Paint::Solid("#ffffffff".to_string()))),
                stroke: None,
            },
        )
        .with_placement(RonaPlacement::default());
        let mask2_id = mask2.id;

        let mut target_style = RonaStyle::default();
        target_style.masks = vec![
            MaskSpec {
                mask_node_id: Some(mask1_id),
                kind: MaskKind::Luminance,
                mode: MaskCombineMode::Add,
                feather: 6.0,
            },
            MaskSpec {
                mask_node_id: Some(mask2_id),
                kind: MaskKind::Alpha,
                mode: MaskCombineMode::Subtract,
                feather: 2.0,
            },
        ];

        let target = Rona::new(
            RonaKind::Element,
            "TargetRect",
            RonaBody::Rect {
                width: 200.0,
                height: 200.0,
                corner_radius: [0.0; 4],
                fill: Some(Bindable::Static(Paint::Solid("#ff0055ff".to_string()))),
                stroke: None,
            },
        )
        .with_style(target_style)
        .with_child(mask1)
        .with_child(mask2);

        let root = Rona::new(RonaKind::Project, "LumMaskTest", RonaBody::Empty)
            .with_canvas(CanvasSpec {
                width: 200,
                height: 200,
                fps: 30,
                background: None,
            })
            .with_child(target);

        let plan = evaluate_rona(&root, 0.0, &HashMap::new());
        let before = ctx.readback_count();
        let rgba = ctx
            .render_to_rgba(&plan, None, &AssetStore::empty())
            .expect("GPU luminance mask render failed");
        let delta = ctx.readback_count() - before;
        assert_eq!(
            delta, 1,
            "Luminance + feathered circle mask must use 0 mid-frame readbacks (only 1 final), got {delta}"
        );

        let alpha_at = |x: u32, y: u32| -> u8 { rgba[((y * 200 + x) * 4 + 3) as usize] };
        assert!(alpha_at(10, 10) < 10, "Corner outside mask should be transparent");
        assert!(alpha_at(65, 65) > 200, "Inside mask ring should be opaque");
        assert!(alpha_at(100, 100) < 20, "Center inside subtract circle should be transparent");
    }

    #[test]
    fn gpu_zero_midframe_readbacks() {
        struct StubProvider {
            rgba_a: Arc<Vec<u8>>,
            rgba_b: Arc<Vec<u8>>,
            plan_a: Option<RenderPlan>,
            plan_b: Option<RenderPlan>,
        }
        impl FrameProvider for StubProvider {
            fn sample_video_frame(
                &mut self,
                _asset_id: Uuid,
                _media_time: f64,
                width: u32,
                height: u32,
            ) -> Option<Arc<Vec<u8>>> {
                if (width as usize) * (height as usize) * 4 == self.rgba_a.len() {
                    Some(Arc::clone(&self.rgba_a))
                } else {
                    Some(Arc::new(vec![180u8; (width as usize) * (height as usize) * 4]))
                }
            }
            fn sample_transition_sources(
                &mut self,
                _target_a: Option<Uuid>,
                _target_b: Option<Uuid>,
                _timeline_time: f64,
                _width: u32,
                _height: u32,
            ) -> Option<(TransitionSource, TransitionSource)> {
                let a = self
                    .plan_a
                    .clone()
                    .map(|p| TransitionSource::Plan(Box::new(p)))
                    .unwrap_or_else(|| TransitionSource::RawRgba(Arc::clone(&self.rgba_a)));
                let b = self
                    .plan_b
                    .clone()
                    .map(|p| TransitionSource::Plan(Box::new(p)))
                    .unwrap_or_else(|| TransitionSource::RawRgba(Arc::clone(&self.rgba_b)));
                Some((a, b))
            }
        }

        let w = 64u32;
        let h = 64u32;
        let mut ctx = RenderContext::new_headless(
            RenderConfig::new(w, h).with_background("#000000ff"),
        )
        .expect("Headless RenderContext failed");

        let mut rgba_a = vec![0u8; (w * h * 4) as usize];
        let mut rgba_b = vec![0u8; (w * h * 4) as usize];
        for px in rgba_a.chunks_exact_mut(4) {
            px.copy_from_slice(&[200, 60, 40, 255]);
        }
        for px in rgba_b.chunks_exact_mut(4) {
            px.copy_from_slice(&[40, 120, 220, 255]);
        }

        // 1. Filtered video clip (ChromaKey + Lut3D + Vignette)
        let aid = Uuid::new_v4();
        let mut vstyle = RonaStyle::default();
        vstyle.filters.push(FilterEffect::Brightness { delta: 0.1 });
        vstyle.filters.push(FilterEffect::Lut3D {
            asset_rel_path: "warm.cube".to_string(),
            intensity: 0.5,
        });
        vstyle.filters.push(FilterEffect::Vignette {
            intensity: 0.4,
            radius: 0.7,
        });
        let vid_node = Rona::new(
            RonaKind::Clip,
            "FilteredVid",
            RonaBody::Video {
                asset_id: Some(aid),
                src: Bindable::static_val("a.mp4".to_string()),
                width: w as f32,
                height: h as f32,
                fit: MediaFit::Contain,
                in_point: 0.0,
                speed: 1.0,
                volume: 1.0,
                muted: false,
                reversed: false,
                loop_media: false,
                freeze_frame: None,
            },
        )
        .with_style(vstyle);

        let root_flt = Rona::new(RonaKind::Project, "FltTest", RonaBody::Empty)
            .with_canvas(CanvasSpec {
                width: w,
                height: h,
                fps: 30,
                background: None,
            })
            .with_child(vid_node.clone());
        let plan_flt = evaluate_rona(&root_flt, 0.0, &HashMap::new());
        let mut fp = StubProvider {
            rgba_a: Arc::new(rgba_a),
            rgba_b: Arc::new(rgba_b),
            plan_a: Some(plan_flt.clone()),
            plan_b: Some(plan_flt.clone()),
        };

        let before = ctx.readback_count();
        let out_flt = ctx
            .render_to_rgba(&plan_flt, Some(&mut fp), &AssetStore::empty())
            .expect("Filtered video render failed");
        assert_eq!(ctx.readback_count() - before, 1, "Filtered video must have 0 mid-frame readbacks");
        let ci = ((h / 2) * w + (w / 2)) as usize * 4;
        assert!(out_flt[ci] > 100 && out_flt[ci + 3] == 255);

        // 2. BlurredSource background
        ctx.set_config(RenderConfig::new(w, h));
        let root_bg = Rona::new(RonaKind::Project, "BlurBgTest", RonaBody::Empty)
            .with_canvas(CanvasSpec {
                width: w,
                height: h,
                fps: 30,
                background: Some(CanvasBackground::BlurredSource {
                    blur: 12.0,
                    opacity: 1.0,
                    tint: None,
                }),
            })
            .with_child(vid_node);
        let plan_bg = evaluate_rona(&root_bg, 0.0, &HashMap::new());
        let before = ctx.readback_count();
        let _ = ctx
            .render_to_rgba(&plan_bg, Some(&mut fp), &AssetStore::empty())
            .expect("BlurredSource render failed");
        assert_eq!(ctx.readback_count() - before, 1, "BlurredSource must have 0 mid-frame readbacks");

        // 3. GPU-resident Transition with TransitionSource::Plan on both sides
        ctx.set_config(RenderConfig::new(w, h).with_background("#000000ff"));
        let tr_node = Rona::new(
            RonaKind::Clip,
            "Tr",
            RonaBody::Transition {
                kind: TransitionKind::Crossfade,
                duration: 1.0,
                easing: Default::default(),
                direction_deg: 0.0,
                target_a: None,
                target_b: None,
                custom_wgsl: None,
                uniforms: HashMap::new(),
            },
        );
        let root_tr = Rona::new(RonaKind::Project, "TrTest", RonaBody::Empty)
            .with_canvas(CanvasSpec {
                width: w,
                height: h,
                fps: 30,
                background: None,
            })
            .with_child(tr_node);
        let plan_tr = evaluate_rona(&root_tr, 0.25, &HashMap::new());
        let before = ctx.readback_count();
        let _ = ctx
            .render_to_rgba(&plan_tr, Some(&mut fp), &AssetStore::empty())
            .expect("Transition Plan render failed");
        assert_eq!(ctx.readback_count() - before, 1, "GPU-resident TransitionSource::Plan must have 0 mid-frame readbacks");

        // 4. Blurred text shadow (0 mid-frame readbacks!)
        let mut tstyle = RonaStyle::default();
        tstyle.drop_shadows.push(DropShadow {
            color: "#000000cc".to_string(),
            offset_x: 3.0,
            offset_y: 3.0,
            blur: 6.0,
            spread: 0.0,
        });
        let text_node = Rona::new(
            RonaKind::Text,
            "ShadowTxt",
            RonaBody::Text(rona_core::TextDoc::plain("HI")),
        )
        .with_style(tstyle);
        let root_txt = Rona::new(RonaKind::Project, "TxtShadowTest", RonaBody::Empty)
            .with_canvas(CanvasSpec {
                width: w,
                height: h,
                fps: 30,
                background: None,
            })
            .with_child(text_node);
        let plan_txt = evaluate_rona(&root_txt, 0.0, &HashMap::new());
        let before = ctx.readback_count();
        let _ = ctx
            .render_to_rgba(&plan_txt, None, &AssetStore::empty())
            .expect("Text shadow render failed");
        assert_eq!(ctx.readback_count() - before, 1, "Blurred text shadow must have 0 mid-frame readbacks");
    }

    #[test]
    fn async_nv12_ring_double_buffered_export_works() {
        let mut ctx = RenderContext::new_headless(
            RenderConfig::new(64, 64).with_background("#204080ff"),
        )
        .expect("Headless RenderContext failed");

        let rect = Rona::new(
            RonaKind::Element,
            "Box",
            RonaBody::Rect {
                width: 32.0,
                height: 32.0,
                corner_radius: [4.0; 4],
                fill: Some(Bindable::Static(Paint::Solid("#ff8800ff".to_string()))),
                stroke: None,
            },
        );
        let root = Rona::new(RonaKind::Project, "Nv12Test", RonaBody::Empty)
            .with_canvas(CanvasSpec {
                width: 64,
                height: 64,
                fps: 30,
                background: None,
            })
            .with_child(rect);
        let plan = evaluate_rona(&root, 0.0, &HashMap::new());

        // Pipelined: submit frame 0 (slot 0), submit frame 1 (slot 1), then collect 0 and 1
        let t0 = ctx
            .submit_export_frame(&plan, None, &AssetStore::empty(), ExportFormat::Nv12 { bt709: true })
            .expect("submit frame 0");
        assert_eq!(t0.slot, 0);
        let t1 = ctx
            .submit_export_frame(&plan, None, &AssetStore::empty(), ExportFormat::Nv12 { bt709: true })
            .expect("submit frame 1");
        assert_eq!(t1.slot, 1);

        let b0 = ctx.collect_export_frame(t0).expect("collect frame 0");
        let b1 = ctx.collect_export_frame(t1).expect("collect frame 1");
        assert_eq!(b0.len(), 64 * 64 * 3 / 2);
        assert_eq!(b1.len(), 64 * 64 * 3 / 2);
        assert_eq!(b0, b1);
    }

    #[test]
    fn asset_store_zero_clone_overlay_lookup_works() {
        let mut base = HashMap::new();
        base.insert("a.png".to_string(), vec![1u8, 2, 3]);
        base.insert("shared.png".to_string(), vec![10u8]);

        let mut overlay = HashMap::new();
        overlay.insert("shared.png".to_string(), vec![99u8]);
        overlay.insert("b.png".to_string(), vec![4u8, 5]);

        let store = AssetStore::empty().with_bundled_assets(&base);
        let child = store.with_bundled_overlay(&overlay);

        assert_eq!(child.bundled_asset("a.png"), Some([1u8, 2, 3].as_slice()));
        assert_eq!(child.bundled_asset("shared.png"), Some([99u8].as_slice()));
        assert_eq!(child.bundled_asset("b.png"), Some([4u8, 5].as_slice()));
        assert_eq!(store.bundled_asset("shared.png"), Some([10u8].as_slice()));
    }

    #[test]
    fn diag_nv12_video_plus_masked_overlay_export_not_black() {
        let mut ctx = RenderContext::new_headless(RenderConfig::new(64, 64))
            .expect("headless GPU context");
        let vid_id = uuid::Uuid::new_v4();
        let vid = rona_core::Rona::new(
            rona_core::RonaKind::Clip,
            "Video",
            rona_core::RonaBody::Video {
                asset_id: Some(vid_id),
                src: rona_core::Bindable::Static(String::new()),
                width: 64.0,
                height: 64.0,
                fit: rona_core::MediaFit::Cover,
                in_point: 0.0,
                speed: 1.0,
                volume: 1.0,
                muted: true,
                reversed: false,
                loop_media: false,
                freeze_frame: None,
            },
        );
        let mask_shape = rona_core::Rona::new(
            rona_core::RonaKind::Element,
            "CircleMask",
            rona_core::RonaBody::Circle {
                radius: 16.0,
                fill: Some(rona_core::Bindable::Static(rona_core::Paint::Solid(
                    "#FFFFFFFF".to_string(),
                ))),
                stroke: None,
            },
        );
        let mask_id = mask_shape.id;
        let mut overlay = rona_core::Rona::new(
            rona_core::RonaKind::Element,
            "Overlay",
            rona_core::RonaBody::Rect {
                width: 64.0,
                height: 64.0,
                corner_radius: [0.0; 4],
                fill: Some(rona_core::Bindable::Static(rona_core::Paint::Solid(
                    "#FF2020".to_string(),
                ))),
                stroke: None,
            },
        );
        overlay.style.masks = vec![rona_core::MaskSpec {
            mask_node_id: Some(mask_id),
            kind: rona_core::MaskKind::Alpha,
            mode: rona_core::MaskCombineMode::Add,
            feather: 4.0,
        }];
        let root = rona_core::Rona::new(
            rona_core::RonaKind::Page,
            "Root",
            rona_core::RonaBody::Empty,
        )
        .with_child(vid)
        .with_child(mask_shape)
        .with_child(overlay);

        // Bright green-ish NV12 frame (Y=180, U=64, V=64)
        let mut nv12 = vec![180u8; 64 * 64];
        nv12.extend(std::iter::repeat(64u8).take(64 * 32));
        let nv12_arc = std::sync::Arc::new(nv12);
        struct Nv12Prov(std::sync::Arc<Vec<u8>>);
        impl FrameProvider for Nv12Prov {
            fn sample_video_frame(&mut self, _: uuid::Uuid, _: f64, _: u32, _: u32) -> Option<std::sync::Arc<Vec<u8>>> { None }
            fn sample_video_frame_nv12_fit(&mut self, _: uuid::Uuid, _: f64, _: u32, _: u32, _: rona_core::MediaFit) -> Option<(std::sync::Arc<Vec<u8>>, bool, bool)> {
                Some((std::sync::Arc::clone(&self.0), true, true))
            }
        }
        let mut prov = Nv12Prov(nv12_arc);
        let plan = rona_core::evaluate_rona(&root, 0.0, &std::collections::HashMap::new());
        // Frame 0 (overlay_cache miss -> capture + composite)
        let t0 = ctx.submit_export_frame(&plan, Some(&mut prov), &AssetStore::empty(), ExportFormat::Nv12 { bt709: true }).unwrap();
        let out0 = ctx.collect_export_frame(t0).unwrap();
        // Frame 1 (overlay_cache hit -> 1-pass nv12_overlay_nv12!)
        let t1 = ctx.submit_export_frame(&plan, Some(&mut prov), &AssetStore::empty(), ExportFormat::Nv12 { bt709: true }).unwrap();
        let out1 = ctx.collect_export_frame(t1).unwrap();
        assert!(out0[2 * 64 + 2] > 150, "frame 0 corner should show background video, got {}", out0[2 * 64 + 2]);
        assert!(out1[2 * 64 + 2] > 150, "frame 1 corner should show background video, got {}", out1[2 * 64 + 2]);
        // Center has red overlay (~Y=63), corner has green bg (~Y=180)
        assert!(out0[32 * 64 + 32] < 120, "frame 0 center should show red overlay, got {}", out0[32 * 64 + 32]);
        assert!(out1[32 * 64 + 32] < 120, "frame 1 center should show red overlay, got {}", out1[32 * 64 + 32]);
    }

    #[test]
    fn diag_nv12_masked_video_export_not_black() {
        let mut ctx = RenderContext::new_headless(RenderConfig::new(64, 64))
            .expect("headless GPU context");
        let vid_id = uuid::Uuid::new_v4();
        let mask_shape = rona_core::Rona::new(
            rona_core::RonaKind::Element,
            "CircleMask",
            rona_core::RonaBody::Circle {
                radius: 20.0,
                fill: Some(rona_core::Bindable::Static(rona_core::Paint::Solid(
                    "#FFFFFFFF".to_string(),
                ))),
                stroke: None,
            },
        );
        let mask_id = mask_shape.id;
        let mut vid = rona_core::Rona::new(
            rona_core::RonaKind::Clip,
            "Video",
            rona_core::RonaBody::Video {
                asset_id: Some(vid_id),
                src: rona_core::Bindable::Static(String::new()),
                width: 64.0,
                height: 64.0,
                fit: rona_core::MediaFit::Cover,
                in_point: 0.0,
                speed: 1.0,
                volume: 1.0,
                muted: true,
                reversed: false,
                loop_media: false,
                freeze_frame: None,
            },
        );
        vid.style.masks = vec![rona_core::MaskSpec {
            mask_node_id: Some(mask_id),
            kind: rona_core::MaskKind::Alpha,
            mode: rona_core::MaskCombineMode::Add,
            feather: 4.0,
        }];
        let root = rona_core::Rona::new(
            rona_core::RonaKind::Page,
            "Root",
            rona_core::RonaBody::Empty,
        )
        .with_child(mask_shape)
        .with_child(vid);

        // Bright white NV12 frame (Y=235, UV=128)
        let mut nv12 = vec![235u8; 64 * 64];
        nv12.extend(std::iter::repeat(128u8).take(64 * 32));
        let nv12_arc = std::sync::Arc::new(nv12);
        struct Nv12Prov(std::sync::Arc<Vec<u8>>);
        impl FrameProvider for Nv12Prov {
            fn sample_video_frame(&mut self, _: uuid::Uuid, _: f64, _: u32, _: u32) -> Option<std::sync::Arc<Vec<u8>>> { None }
            fn sample_video_frame_nv12_fit(&mut self, _: uuid::Uuid, _: f64, _: u32, _: u32, _: rona_core::MediaFit) -> Option<(std::sync::Arc<Vec<u8>>, bool, bool)> {
                Some((std::sync::Arc::clone(&self.0), true, true))
            }
        }
        let mut prov = Nv12Prov(nv12_arc);
        let plan = rona_core::evaluate_rona(&root, 0.0, &std::collections::HashMap::new());
        let ticket = ctx
            .submit_export_frame(&plan, Some(&mut prov), &AssetStore::empty(), ExportFormat::Nv12 { bt709: true })
            .expect("submit export");
        let out = ctx.collect_export_frame(ticket).expect("collect export");
        let center_y = out[32 * 64 + 32];
        let corner_y = out[2 * 64 + 2];
        assert!(center_y > 200, "center Y should be bright white, got {center_y}");
        assert!(corner_y < 30, "corner Y should be black (masked out), got {corner_y}");
    }

    #[test]
    fn gpu_feathered_mask_with_post_filter_does_not_collide_uniforms() {
        let mut ctx = RenderContext::new_headless(RenderConfig::new(64, 64))
            .expect("headless GPU context should initialize");
        let mask_shape = rona_core::Rona::new(
            rona_core::RonaKind::Element,
            "CircleMask",
            rona_core::RonaBody::Circle {
                radius: 16.0,
                fill: Some(rona_core::Bindable::Static(rona_core::Paint::Solid(
                    "#FFFFFFFF".to_string(),
                ))),
                stroke: None,
            },
        );
        let mask_id = mask_shape.id;
        let mut target = rona_core::Rona::new(
            rona_core::RonaKind::Element,
            "Target",
            rona_core::RonaBody::Rect {
                width: 64.0,
                height: 64.0,
                corner_radius: [0.0; 4],
                fill: Some(rona_core::Bindable::Static(rona_core::Paint::Solid(
                    "#804020".to_string(),
                ))),
                stroke: None,
            },
        );
        target.style.masks = vec![rona_core::MaskSpec {
            mask_node_id: Some(mask_id),
            kind: rona_core::MaskKind::Alpha,
            mode: rona_core::MaskCombineMode::Add,
            feather: 4.0,
        }];
        target
            .style
            .filters
            .push(rona_core::FilterEffect::Brightness { delta: 0.35 });
        let root = rona_core::Rona::new(
            rona_core::RonaKind::Page,
            "Root",
            rona_core::RonaBody::Empty,
        )
        .with_child(mask_shape)
        .with_child(target);
        let plan = rona_core::evaluate_rona(&root, 0.0, &std::collections::HashMap::new());
        let rgba = ctx
            .render_to_rgba(&plan, None, &AssetStore::empty())
            .expect("feathered mask + post filter render");
        let center = (32 * 64 + 32) * 4;
        let corner = (2 * 64 + 2) * 4;
        // Center must be brightened (~0x80 + 0.35*255 ≈ 217) and opaque; corner must be masked out (alpha ≈ 0)
        assert!(
            rgba[center] >= 195 && rgba[center + 3] >= 240,
            "expected brightened opaque center, got {:?}",
            &rgba[center..center + 4]
        );
        assert!(
            rgba[corner + 3] <= 20,
            "expected transparent masked corner, got {:?}",
            &rgba[corner..corner + 4]
        );
    }

    #[test]
    fn video_quad_gpu_transform_crop_rounded_corner_works() {
        struct Nv12CountingProvider {
            aid: uuid::Uuid,
            nv12_calls: usize,
            rgba_calls: usize,
        }
        impl FrameProvider for Nv12CountingProvider {
            fn sample_video_frame(&mut self, _: uuid::Uuid, _: f64, _: u32, _: u32) -> Option<Arc<Vec<u8>>> {
                self.rgba_calls += 1;
                None
            }
            fn sample_video_frame_fit(&mut self, _: uuid::Uuid, _: f64, _: u32, _: u32, _: rona_core::MediaFit) -> Option<Arc<Vec<u8>>> {
                self.rgba_calls += 1;
                None
            }
            fn sample_video_frame_nv12_fit(
                &mut self,
                asset_id: uuid::Uuid,
                _media_time: f64,
                w: u32,
                h: u32,
                _fit: rona_core::MediaFit,
            ) -> Option<(Arc<Vec<u8>>, bool, bool)> {
                if asset_id != self.aid {
                    return None;
                }
                self.nv12_calls += 1;
                let y_len = (w * h) as usize;
                let uv_len = y_len / 2;
                let mut nv12 = vec![235u8; y_len + uv_len];
                for b in &mut nv12[y_len..] {
                    *b = 128; // neutral white
                }
                Some((Arc::new(nv12), true, true))
            }
        }

        let aid = uuid::Uuid::new_v4();
        let mut ctx = RenderContext::new_headless(RenderConfig::new(64, 64))
            .expect("headless GPU context");
        let mut vid = rona_core::Rona::new(
            rona_core::RonaKind::Element,
            "PipVideo",
            rona_core::RonaBody::Video {
                asset_id: Some(aid),
                src: rona_core::Bindable::Static("pip.mp4".to_string()),
                width: 64.0,
                height: 64.0,
                fit: rona_core::MediaFit::Cover,
                in_point: 0.0,
                speed: 1.0,
                volume: 1.0,
                muted: true,
                reversed: false,
                freeze_frame: None,
                loop_media: false,
            },
        );
        vid.placement.x = 8.0;
        vid.placement.y = -4.0;
        vid.placement.scale_x = 0.5;
        vid.placement.scale_y = 0.5;
        vid.placement.rotation_deg = 15.0;
        vid.style.corner_radius = [6.0; 4];
        vid.style.opacity = 0.9;

        let root = rona_core::Rona::new(rona_core::RonaKind::Page, "Root", rona_core::RonaBody::Empty)
            .with_child(vid);
        let plan = rona_core::evaluate_rona(&root, 0.0, &std::collections::HashMap::new());
        let mut prov = Nv12CountingProvider { aid, nv12_calls: 0, rgba_calls: 0 };
        let rgba = ctx
            .render_to_rgba(&plan, Some(&mut prov), &AssetStore::empty())
            .expect("video quad render");
        assert!(prov.nv12_calls >= 1, "expected NV12 path to be used");
        assert_eq!(prov.rgba_calls, 0, "video quad must not fall back to CPU RGBA decode");
        // PiP center is at (32+8, 32-4) = (40, 28) -> bright white; top-left (2, 2) -> transparent/black
        let pip_c = (28 * 64 + 40) * 4;
        let bg_c = (2 * 64 + 2) * 4;
        assert!(rgba[pip_c] > 200 && rgba[pip_c + 3] > 200, "PiP center should be bright, got {:?}", &rgba[pip_c..pip_c + 4]);
        assert!(rgba[bg_c + 3] < 20, "background outside PiP should be transparent, got {:?}", &rgba[bg_c..bg_c + 4]);
    }

    #[test]
    fn analytic_sdf_mask_rect_circle_ellipse_polygon_feather_works() {
        struct Nv12WhiteProvider {
            aid: uuid::Uuid,
            rgba_calls: usize,
        }
        impl FrameProvider for Nv12WhiteProvider {
            fn sample_video_frame(&mut self, _: uuid::Uuid, _: f64, _: u32, _: u32) -> Option<Arc<Vec<u8>>> {
                self.rgba_calls += 1;
                None
            }
            fn sample_video_frame_fit(&mut self, _: uuid::Uuid, _: f64, _: u32, _: u32, _: rona_core::MediaFit) -> Option<Arc<Vec<u8>>> {
                self.rgba_calls += 1;
                None
            }
            fn sample_video_frame_nv12_fit(&mut self, aid: uuid::Uuid, _: f64, w: u32, h: u32, _: rona_core::MediaFit) -> Option<(Arc<Vec<u8>>, bool, bool)> {
                if aid != self.aid { return None; }
                let y_len = (w * h) as usize;
                let mut nv12 = vec![235u8; y_len + y_len / 2];
                for b in &mut nv12[y_len..] { *b = 128; }
                Some((Arc::new(nv12), true, true))
            }
        }

        let aid = uuid::Uuid::new_v4();
        let mut ctx = RenderContext::new_headless(RenderConfig::new(64, 64))
            .expect("headless GPU context");
        let fill = Some(rona_core::Bindable::Static(rona_core::Paint::Solid("#FFFFFFFF".to_string())));

        let shapes = vec![
            ("Rect", rona_core::RonaBody::Rect { width: 32.0, height: 32.0, corner_radius: [6.0; 4], fill: fill.clone(), stroke: None }),
            ("Circle", rona_core::RonaBody::Circle { radius: 16.0, fill: fill.clone(), stroke: None }),
            ("Ellipse", rona_core::RonaBody::Ellipse { rx: 20.0, ry: 12.0, fill: fill.clone(), stroke: None }),
            ("Polygon", rona_core::RonaBody::Polygon {
                sides: 5,
                radius: 20.0,
                inner_radius: Some(10.0),
                corner_rounding: 0.0,
                fill: fill.clone(),
                stroke: None,
            }),
        ];

        for (label, body) in shapes {
            for &feather in &[0.0_f32, 6.0_f32] {
                let mask_node = rona_core::Rona::new(rona_core::RonaKind::Element, label, body.clone());
                let mask_id = mask_node.id;
                let mut vid = rona_core::Rona::new(
                    rona_core::RonaKind::Element,
                    "MaskedVid",
                    rona_core::RonaBody::Video {
                        asset_id: Some(aid),
                        src: rona_core::Bindable::Static("v.mp4".to_string()),
                        width: 64.0,
                        height: 64.0,
                        fit: rona_core::MediaFit::Cover,
                        in_point: 0.0,
                        speed: 1.0,
                        volume: 1.0,
                        muted: true,
                        reversed: false,
                        freeze_frame: None,
                        loop_media: false,
                    },
                );
                vid.style.masks = vec![rona_core::MaskSpec {
                    mask_node_id: Some(mask_id),
                    kind: rona_core::MaskKind::Alpha,
                    mode: rona_core::MaskCombineMode::Add,
                    feather,
                }];
                let root = rona_core::Rona::new(rona_core::RonaKind::Page, "Root", rona_core::RonaBody::Empty)
                    .with_child(mask_node)
                    .with_child(vid);
                let plan = rona_core::evaluate_rona(&root, 0.0, &std::collections::HashMap::new());
                let mut prov = Nv12WhiteProvider { aid, rgba_calls: 0 };
                let rgba = ctx
                    .render_to_rgba(&plan, Some(&mut prov), &AssetStore::empty())
                    .expect("analytic sdf mask render");
                assert_eq!(prov.rgba_calls, 0, "{label} (feather={feather}) must stay on NV12");
                let center = (32 * 64 + 32) * 4;
                let corner = (2 * 64 + 2) * 4;
                assert!(
                    rgba[center] > 200 && rgba[center + 3] > 200,
                    "{label} (feather={feather}) center should be visible, got {:?}",
                    &rgba[center..center + 4]
                );
                assert!(
                    rgba[corner + 3] < 20,
                    "{label} (feather={feather}) corner should be masked out, got {:?}",
                    &rgba[corner..corner + 4]
                );
            }
        }
    }

    #[test]
    fn nv12_filtered_video_and_nv12_transition_work() {
        struct Nv12FilterAndTrProvider {
            aid: uuid::Uuid,
            rgba_calls: usize,
        }
        impl FrameProvider for Nv12FilterAndTrProvider {
            fn sample_video_frame(&mut self, _: uuid::Uuid, _: f64, _: u32, _: u32) -> Option<Arc<Vec<u8>>> {
                self.rgba_calls += 1;
                None
            }
            fn sample_video_frame_fit(&mut self, _: uuid::Uuid, _: f64, _: u32, _: u32, _: rona_core::MediaFit) -> Option<Arc<Vec<u8>>> {
                self.rgba_calls += 1;
                None
            }
            fn sample_video_frame_nv12_fit(&mut self, aid: uuid::Uuid, _: f64, w: u32, h: u32, _: rona_core::MediaFit) -> Option<(Arc<Vec<u8>>, bool, bool)> {
                if aid != self.aid { return None; }
                let y_len = (w * h) as usize;
                let mut nv12 = vec![126u8; y_len + y_len / 2]; // mid-gray ~128
                for b in &mut nv12[y_len..] { *b = 128; }
                Some((Arc::new(nv12), true, true))
            }
            fn sample_transition_sources(
                &mut self,
                _: Option<uuid::Uuid>,
                _: Option<uuid::Uuid>,
                _: f64,
                w: u32,
                h: u32,
            ) -> Option<(TransitionSource, TransitionSource)> {
                let y_len = (w * h) as usize;
                // Clip A: dark gray (Y=40), Clip B: bright white (Y=235)
                let mut a = vec![40u8; y_len + y_len / 2];
                for b in &mut a[y_len..] { *b = 128; }
                let mut b = vec![235u8; y_len + y_len / 2];
                for x in &mut b[y_len..] { *x = 128; }
                Some((
                    TransitionSource::RawNv12 { data: Arc::new(a), bt709: true, tv_range: true },
                    TransitionSource::RawNv12 { data: Arc::new(b), bt709: true, tv_range: true },
                ))
            }
        }

        let aid = uuid::Uuid::new_v4();
        let mut ctx = RenderContext::new_headless(RenderConfig::new(64, 64))
            .expect("headless GPU context");

        // 1. NV12 filtered video
        let mut vid = rona_core::Rona::new(
            rona_core::RonaKind::Element,
            "FilteredNv12",
            rona_core::RonaBody::Video {
                asset_id: Some(aid),
                src: rona_core::Bindable::Static("f.mp4".to_string()),
                width: 64.0,
                height: 64.0,
                fit: rona_core::MediaFit::Cover,
                in_point: 0.0,
                speed: 1.0,
                volume: 1.0,
                muted: true,
                reversed: false,
                freeze_frame: None,
                loop_media: false,
            },
        );
        vid.style.filters.push(rona_core::FilterEffect::Brightness { delta: 0.35 });
        let root_f = rona_core::Rona::new(rona_core::RonaKind::Page, "RootF", rona_core::RonaBody::Empty)
            .with_child(vid);
        let plan_f = rona_core::evaluate_rona(&root_f, 0.0, &std::collections::HashMap::new());
        let mut prov = Nv12FilterAndTrProvider { aid, rgba_calls: 0 };
        let rgba_f = ctx.render_to_rgba(&plan_f, Some(&mut prov), &AssetStore::empty()).expect("filtered nv12");
        assert_eq!(prov.rgba_calls, 0, "filtered video must stay on NV12");
        assert!(rgba_f[0] > 180, "brightened mid-gray NV12 should be >180, got {}", rgba_f[0]);

        // 2. RawNv12 transition (Crossfade at progress 0.5 between dark & white -> mid-gray)
        let tr = rona_core::Rona::new(
            rona_core::RonaKind::Element,
            "TrNv12",
            rona_core::RonaBody::Transition {
                kind: rona_core::TransitionKind::Crossfade,
                duration: 1.0,
                direction_deg: 0.0,
                target_a: None,
                target_b: None,
                easing: Default::default(),
                custom_wgsl: None,
                uniforms: Default::default(),
            },
        );
        let root_t = rona_core::Rona::new(rona_core::RonaKind::Page, "RootT", rona_core::RonaBody::Empty)
            .with_child(tr);
        let plan_t = rona_core::evaluate_rona(&root_t, 0.5, &std::collections::HashMap::new());
        let rgba_t = ctx.render_to_rgba(&plan_t, Some(&mut prov), &AssetStore::empty()).expect("nv12 transition");
        assert_eq!(prov.rgba_calls, 0, "NV12 transition must not touch RGBA");
        let c = (32 * 64 + 32) * 4;
        assert!(
            rgba_t[c] > 100 && rgba_t[c] < 185,
            "50% crossfade between dark and white NV12 should be mid-gray, got {:?}",
            &rgba_t[c..c + 4]
        );
    }

    #[test]
    fn text_roi_over_nv12_video_renders_correctly() {
        struct Nv12DarkProvider {
            aid: uuid::Uuid,
        }
        impl FrameProvider for Nv12DarkProvider {
            fn sample_video_frame(&mut self, _: uuid::Uuid, _: f64, _: u32, _: u32) -> Option<Arc<Vec<u8>>> {
                None
            }
            fn sample_video_frame_nv12_fit(&mut self, aid: uuid::Uuid, _: f64, w: u32, h: u32, _: rona_core::MediaFit) -> Option<(Arc<Vec<u8>>, bool, bool)> {
                if aid != self.aid { return None; }
                let y_len = (w * h) as usize;
                let mut nv12 = vec![16u8; y_len + y_len / 2]; // black video
                for b in &mut nv12[y_len..] { *b = 128; }
                Some((Arc::new(nv12), true, true))
            }
        }

        let aid = uuid::Uuid::new_v4();
        let mut ctx = RenderContext::new_headless(RenderConfig::new(640, 360))
            .expect("headless GPU context");
        let vid = rona_core::Rona::new(
            rona_core::RonaKind::Element,
            "BgVid",
            rona_core::RonaBody::Video {
                asset_id: Some(aid),
                src: rona_core::Bindable::Static("bg.mp4".to_string()),
                width: 640.0,
                height: 360.0,
                fit: rona_core::MediaFit::Cover,
                in_point: 0.0,
                speed: 1.0,
                volume: 1.0,
                muted: true,
                reversed: false,
                freeze_frame: None,
                loop_media: false,
            },
        );
        let mut doc = rona_core::TextDoc::plain("HELLO ROI");
        doc.font_size = 42.0;
        doc.fill = rona_core::Paint::Solid("#FFFFFFFF".to_string());
        doc.spans[0].timing = Some(rona_core::SpanTiming { start_sec: 0.0, end_sec: 1.0 });
        let mut txt = rona_core::Rona::new(
            rona_core::RonaKind::Element,
            "Subtitle",
            rona_core::RonaBody::Text(doc),
        );
        txt.placement.y = 100.0; // lower third
        let root = rona_core::Rona::new(rona_core::RonaKind::Page, "Root", rona_core::RonaBody::Empty)
            .with_child(vid)
            .with_child(txt);
        let plan = rona_core::evaluate_rona(&root, 0.5, &std::collections::HashMap::new());
        let mut prov = Nv12DarkProvider { aid };
        let rgba = ctx
            .render_to_rgba(&plan, Some(&mut prov), &AssetStore::empty())
            .expect("text roi over nv12");
        // Lower-third band (y in 220..340) must have bright white text pixels; top band (y < 60) stays dark
        let mut bright_in_roi = 0usize;
        for y in 220..340 {
            for x in 100..540 {
                let off = (y * 640 + x) * 4;
                if rgba[off] > 200 && rgba[off + 1] > 200 && rgba[off + 2] > 200 {
                    bright_in_roi += 1;
                }
            }
        }
        assert!(bright_in_roi > 50, "expected bright subtitle pixels in ROI band, got {bright_in_roi}");
        assert!(rgba[(10 * 640 + 10) * 4] < 20, "top-left outside ROI should stay dark");
    }


    #[test]
    fn text_blurred_drop_shadow_is_actually_blurred_in_1080p() {
        let mut ctx = RenderContext::new_headless(
            RenderConfig::new(1080, 1920).with_background("#0e1109"),
        )
        .expect("headless RenderContext");

        let mut text = rona_core::Rona::new(
            rona_core::RonaKind::Element,
            "Judul Besar",
            rona_core::RonaBody::Text(rona_core::TextDoc {
                spans: vec![rona_core::TextSpan {
                    text: rona_core::Bindable::Static("Judul Besar".to_string()),
                    fill: Some(rona_core::Bindable::Static(rona_core::Paint::Solid(
                        "#ffffff".to_string(),
                    ))),
                    ..Default::default()
                }],
                font_size: 110.0,
                font_weight: 800,
                ..Default::default()
            }),
        );
        text.style.drop_shadows.push(rona_core::DropShadow {
            color: "#cc0022".to_string(),
            offset_x: 0.0,
            offset_y: 12.0,
            blur: 20.0,
            spread: 0.0,
        });

        let root = rona_core::Rona::new(
            rona_core::RonaKind::Project,
            "root",
            rona_core::RonaBody::Empty,
        )
        .with_canvas(rona_core::CanvasSpec {
            width: 1080,
            height: 1920,
            fps: 30,
            background: None,
        })
        .with_child(text);

        let plan = rona_core::evaluate_rona(&root, 0.0, &std::collections::HashMap::new());
        let rgba = ctx
            .render_to_rgba(&plan, None, &AssetStore::empty())
            .expect("render_to_rgba");
        assert_eq!(rgba.len(), 1080 * 1920 * 4);

        let mut mid_red_pixels = 0usize;
        let mut distinct_red_levels = std::collections::HashSet::new();
        for px in rgba.chunks_exact(4) {
            let (r, g, b) = (px[0], px[1], px[2]);
            if r > g.saturating_add(12) && r > b.saturating_add(8) && g < 40 {
                if r >= 25 && r <= 120 {
                    mid_red_pixels += 1;
                    distinct_red_levels.insert(r);
                }
            }
        }
        assert!(
            mid_red_pixels > 500 && distinct_red_levels.len() >= 25,
            "Expected soft Gaussian-blurred text shadow in 1080p, got only {} mid-red pixels and {} distinct levels",
            mid_red_pixels,
            distinct_red_levels.len()
        );

        
    }

    #[test]
    fn translucent_component_ref_shadow_uses_gpu_silhouette_and_respects_crop() {
        let mut ctx = RenderContext::new_headless(
            RenderConfig::new(640, 360).with_background("#0e1109"),
        )
        .expect("headless RenderContext");

        let make_path = |name: &str, cl: f32, cr: f32| {
            let mut n = rona_core::Rona::new(
                rona_core::RonaKind::Element,
                name,
                rona_core::RonaBody::Path {
                    d: rona_core::Bindable::Static(
                        "M4 4 L20 4 L20 20 L4 20 Z M40 4 L70 4 L70 20 L40 20 Z".to_string(),
                    ),
                    fill: Some(rona_core::Bindable::Static(rona_core::Paint::Solid(
                        "#ffffff".to_string(),
                    ))),
                    stroke: None,
                    trim_start: 0.0,
                    trim_end: 1.0,
                    trim_offset: 0.0,
                    fill_rule: rona_core::FillRule::NonZero,
                },
            );
            n.style.crop = Some(rona_core::CropRect {
                left: cl,
                right: (1.0 - cr).max(0.0),
                top: 0.0,
                bottom: 0.0,
            });
            n
        };

        let comp_root = rona_core::Rona::new(
            rona_core::RonaKind::Project,
            "comp",
            rona_core::RonaBody::Empty,
        )
        .with_canvas(rona_core::CanvasSpec {
            width: 75,
            height: 24,
            fps: 30,
            background: None,
        })
        .with_child(make_path("icon", 0.0, 0.32))
        .with_child(make_path("wordmark", 0.5, 0.5));

        let comp_pkg = rona_core::RonaPackage::new(comp_root);
        let comp_id = comp_pkg.manifest.id;

        let mut comp_ref = rona_core::Rona::new(
            rona_core::RonaKind::Element,
            "logo_ref",
            rona_core::RonaBody::ComponentRef {
                target_id: comp_id,
                package_rel_path: None,
                input_overrides: std::collections::HashMap::new(),
            },
        )
        .with_placement(rona_core::RonaPlacement {
            width_ratio: Some(300.0 / 640.0),
            ..Default::default()
        });
        comp_ref.style.opacity = 0.65;
        comp_ref.style.drop_shadows.push(rona_core::DropShadow {
            color: "#cc0022".to_string(),
            offset_x: 0.0,
            offset_y: 8.0,
            blur: 14.0,
            spread: 0.0,
        });

        let root = rona_core::Rona::new(
            rona_core::RonaKind::Project,
            "root",
            rona_core::RonaBody::Empty,
        )
        .with_canvas(rona_core::CanvasSpec {
            width: 640,
            height: 360,
            fps: 30,
            background: None,
        })
        .with_child(comp_ref);

        let plan = rona_core::evaluate_rona(&root, 0.0, &std::collections::HashMap::new());
        let elements = [comp_pkg];
        let assets = AssetStore::empty().with_elements(&elements);
        let rgba = ctx
            .render_to_rgba(&plan, None, &assets)
            .expect("render_to_rgba");

        
        let mut icon_shadow_red = 0u8;
        for y in 182..215 {
            for x in 275..315 {
                let idx = (y * 640 + x) * 4;
                if rgba[idx] > rgba[idx + 1].saturating_add(15) {
                    icon_shadow_red = icon_shadow_red.max(rgba[idx]);
                }
            }
        }
        assert!(
            icon_shadow_red >= 40,
            "Expected visible blurred red shadow under visible icon, max_r={}",
            icon_shadow_red
        );

        let mut wordmark_leaked_red = 0u8;
        for y in 160..215 {
            for x in 325..375 {
                let idx = (y * 640 + x) * 4;
                if rgba[idx] > rgba[idx + 1].saturating_add(8) {
                    wordmark_leaked_red = wordmark_leaked_red.max(rgba[idx]);
                }
            }
        }
        assert_eq!(
            wordmark_leaked_red, 0,
            "Cropped-out wordmark leaked red shadow (max_r={})!",
            wordmark_leaked_red
        );

        
    }

    #[test]
    fn multiscale_pyramid_large_blur_is_smooth_and_untruncated() {
        let mut ctx = RenderContext::new_headless(RenderConfig::new(256, 256))
            .expect("headless GPU context");
        let mut rect = rona_core::Rona::new(
            rona_core::RonaKind::Element,
            "LargeBlurBox",
            rona_core::RonaBody::Rect {
                width: 48.0,
                height: 48.0,
                corner_radius: [8.0; 4],
                fill: Some(rona_core::Bindable::Static(rona_core::Paint::Solid("#FF2020FF".into()))),
                stroke: None,
            },
        );
        // radius = 48.0 -> sigma = 36.0 (> 18.0 -> triggers 2x/4x premultiplied Rgba16Float pyramid!)
        rect.style.filters.push(rona_core::FilterEffect::Blur { radius: 48.0 });
        let root = rona_core::Rona::new(rona_core::RonaKind::Page, "Root", rona_core::RonaBody::Empty)
            .with_child(rect);
        let plan = rona_core::evaluate_rona(&root, 0.0, &std::collections::HashMap::new());
        let rgba = ctx
            .render_to_rgba(&plan, None, &AssetStore::empty())
            .expect("multiscale pyramid blur");
        let center_a = rgba[(128 * 256 + 128) * 4 + 3];
        let mid_a = rgba[(128 * 256 + 178) * 4 + 3]; // 50px from center
        let far_a = rgba[(128 * 256 + 218) * 4 + 3]; // 90px from center (beyond old 64px cap!)
        assert!(center_a > mid_a && mid_a > far_a, "expected smooth monotonic falloff: center={center_a}, mid={mid_a}, far={far_a}");
        assert!(far_a > 0, "expected untruncated Gaussian tail at 90px from center, got {far_a}");
    }

    #[test]
    fn looping_component_ref_does_not_freeze_in_overlay_cache() {
        let mut ctx = RenderContext::new_headless(RenderConfig::new(64, 64))
            .expect("headless GPU context should initialize");
        let comp_id = uuid::Uuid::new_v4();
        let mut mover = rona_core::Rona::new(
            rona_core::RonaKind::Element,
            "Mover",
            rona_core::RonaBody::Rect {
                width: 16.0,
                height: 16.0,
                corner_radius: [0.0; 4],
                fill: Some(rona_core::Bindable::Static(rona_core::Paint::Solid(
                    "#FF0000".to_string(),
                ))),
                stroke: None,
            },
        );
        mover.anim = rona_core::RonaAnimation {
            loop_mode: rona_core::LoopMode::Repeat,
            loop_duration: Some(2.0),
            fit_loop_to_duration: false,
            keyframes: vec![
                rona_core::Keyframe::at(0.0).with_f32(rona_core::AnimProp::X, 0.0),
                rona_core::Keyframe::at(1.0).with_f32(rona_core::AnimProp::X, 40.0),
                rona_core::Keyframe::at(2.0).with_f32(rona_core::AnimProp::X, 0.0),
            ],
            ..Default::default()
        };
        let comp_root = rona_core::Rona::new(
            rona_core::RonaKind::Page,
            "Comp",
            rona_core::RonaBody::Empty,
        )
        .with_child(mover);
        let mut el = rona_core::RonaPackage::new(comp_root);
        el.manifest.id = comp_id;
        el.manifest.canvas.width = 64;
        el.manifest.canvas.height = 64;
        let elements = vec![el];
        let store = AssetStore::empty().with_elements(&elements);

        let root = rona_core::Rona::new(
            rona_core::RonaKind::Page,
            "Root",
            rona_core::RonaBody::Empty,
        )
        .with_child(rona_core::Rona::new(
            rona_core::RonaKind::Element,
            "Ref",
            rona_core::RonaBody::ComponentRef {
                target_id: comp_id,
                package_rel_path: None,
                input_overrides: Default::default(),
            },
        ));

        // Evaluate past the 2.0s loop period (e.g. t = 4.0s vs t = 5.0s)
        let plan_a = rona_core::evaluate_rona(&root, 4.0, &std::collections::HashMap::new());
        let plan_b = rona_core::evaluate_rona(&root, 5.0, &std::collections::HashMap::new());
        let rgba_a = ctx.render_to_rgba(&plan_a, None, &store).expect("render t=4.0");
        let rgba_b = ctx.render_to_rgba(&plan_b, None, &store).expect("render t=5.0");
        assert_ne!(
            rgba_a, rgba_b,
            "LoopMode::Repeat ComponentRef must keep animating past loop period without freezing in overlay_cache"
        );
    }

    #[test]
    fn custom_wgsl_bridge_on_texture_pipeline_works() {
        let mut ctx = RenderContext::new_headless(RenderConfig::new(32, 32))
            .expect("headless GPU context should initialize");
        // Legacy storage-buffer custom WGSL shader that swaps R and B channels
        let wgsl = r#"
@group(0) @binding(0) var<storage, read_write> pixels: array<u32>;
@group(0) @binding(1) var<uniform> params: vec4<f32>;
@compute @workgroup_size(8, 8, 1)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    let w = u32(params.x);
    let h = u32(params.y);
    if (gid.x >= w || gid.y >= h) { return; }
    let idx = gid.y * w + gid.x;
    let p = pixels[idx];
    let r = p & 255u;
    let g = (p >> 8u) & 255u;
    let b = (p >> 16u) & 255u;
    let a = (p >> 24u) & 255u;
    pixels[idx] = b | (g << 8u) | (r << 16u) | (a << 24u);
}
"#;
        let mut rect = rona_core::Rona::new(
            rona_core::RonaKind::Element,
            "Rect",
            rona_core::RonaBody::Rect {
                width: 32.0,
                height: 32.0,
                corner_radius: [0.0; 4],
                fill: Some(rona_core::Bindable::Static(rona_core::Paint::Solid(
                    "#FF2010".to_string(),
                ))),
                stroke: None,
            },
        );
        rect.style.filters.push(rona_core::FilterEffect::Shader {
            name: "swap_rb".to_string(),
            source: rona_core::ShaderSource::wgsl(wgsl),
            uniforms: Default::default(),
            mix: 1.0,
            requires: Default::default(),
        });
        let root = rona_core::Rona::new(
            rona_core::RonaKind::Page,
            "Root",
            rona_core::RonaBody::Empty,
        )
        .with_child(rect);
        let plan = rona_core::evaluate_rona(&root, 0.0, &std::collections::HashMap::new());
        let rgba = ctx
            .render_to_rgba(&plan, None, &AssetStore::empty())
            .expect("custom WGSL bridge render");
        assert_eq!(rgba.len(), 32 * 32 * 4);
        let center = (16 * 32 + 16) * 4;
        // Original #FF2010 (R=255, G=32, B=16) -> swapped (R=16, G=32, B=255)
        assert!(rgba[center] <= 24, "expected swapped R~16, got {}", rgba[center]);
        assert!(rgba[center + 2] >= 245, "expected swapped B~255, got {}", rgba[center + 2]);
    }

    #[test]
    fn zero_copy_gpu_texture_video_provider_and_direct_vello_tex_composite_work() {
        let mut ctx = RenderContext::new_headless(RenderConfig::new(64, 64))
            .expect("headless GPU context should initialize");
        // Create a real GPU texture filled with solid green (#00FF00) simulating an Android MediaCodec AHardwareBuffer surface
        let tex = ctx.device().create_texture(&wgpu::TextureDescriptor {
            label: Some("test_zero_copy_video_tex"),
            size: wgpu::Extent3d {
                width: 64,
                height: 64,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            format: wgpu::TextureFormat::Rgba8Unorm,
            view_formats: &[],
        });
        let green_row: Vec<u8> = [0u8, 255, 0, 255].repeat(64 * 64);
        ctx.queue().write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &tex,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            &green_row,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(64 * 4),
                rows_per_image: Some(64),
            },
            wgpu::Extent3d {
                width: 64,
                height: 64,
                depth_or_array_layers: 1,
            },
        );
        let view = tex.create_view(&wgpu::TextureViewDescriptor::default());

        struct ZeroCopyTexProvider {
            view: wgpu::TextureView,
        }
        impl FrameProvider for ZeroCopyTexProvider {
            fn sample_video_frame(
                &mut self,
                _asset_id: uuid::Uuid,
                _media_time: f64,
                _width: u32,
                _height: u32,
            ) -> Option<std::sync::Arc<Vec<u8>>> {
                panic!("CPU fallback should not be called when zero-copy GPU texture is provided");
            }
            fn sample_video_texture_fit(
                &mut self,
                _asset_id: uuid::Uuid,
                _media_time: f64,
                _width: u32,
                _height: u32,
                _fit: rona_core::MediaFit,
            ) -> Option<(wgpu::TextureView, u32, u32)> {
                Some((self.view.clone(), 64, 64))
            }
        }

        let vid_id = uuid::Uuid::new_v4();
        let root = rona_core::Rona::new(
            rona_core::RonaKind::Page,
            "Root",
            rona_core::RonaBody::Empty,
        )
        .with_child(rona_core::Rona::new(
            rona_core::RonaKind::Clip,
            "Video",
            rona_core::RonaBody::Video {
                asset_id: Some(vid_id),
                src: rona_core::Bindable::Static(String::new()),
                width: 64.0,
                height: 64.0,
                fit: rona_core::MediaFit::Cover,
                in_point: 0.0,
                speed: 1.0,
                volume: 1.0,
                muted: true,
                reversed: false,
                loop_media: false,
                freeze_frame: None,
            },
        ))
        .with_child(rona_core::Rona::new(
            rona_core::RonaKind::Element,
            "RedBox",
            rona_core::RonaBody::Rect {
                width: 24.0,
                height: 24.0,
                corner_radius: [0.0; 4],
                fill: Some(rona_core::Bindable::Static(rona_core::Paint::Solid(
                    "#FF0000".to_string(),
                ))),
                stroke: None,
            },
        ));
        let plan = rona_core::evaluate_rona(&root, 0.0, &std::collections::HashMap::new());
        let mut prov = ZeroCopyTexProvider { view };
        let rgba = ctx
            .render_to_rgba(&plan, Some(&mut prov), &AssetStore::empty())
            .expect("zero-copy GPU texture + direct Vello tex_composite should render");

        // Corner pixel (2,2) must be green from zero-copy GPU texture
        let corner = ((2 * 64 + 2) * 4) as usize;
        assert!(rgba[corner] < 10 && rgba[corner + 1] > 245 && rgba[corner + 2] < 10);
        // Center pixel (32,32) must be red from direct 1-pass Vello tex_composite
        let center = ((32 * 64 + 32) * 4) as usize;
        assert!(rgba[center] > 245 && rgba[center + 1] < 10 && rgba[center + 2] < 10);
        // Only the 1 final readback from render_to_rgba (0 mid-frame readbacks!)
        assert_eq!(ctx.readback_count(), 1);
    }

    #[test]
    fn plain_single_video_bypass_triggers_only_for_unmodified_full_frame() {
        struct StubFrames {
            rgba: Arc<Vec<u8>>,
        }
        impl FrameProvider for StubFrames {
            fn sample_video_frame(
                &mut self,
                _asset_id: Uuid,
                _media_time: f64,
                _width: u32,
                _height: u32,
            ) -> Option<Arc<Vec<u8>>> {
                Some(Arc::clone(&self.rgba))
            }
        }

        let aid = Uuid::new_v4();
        let mut root = Rona::new(RonaKind::Project, "Bypass Test", RonaBody::Empty).with_canvas(
            CanvasSpec {
                width: 16,
                height: 16,
                fps: 30,
                background: None,
            },
        );
        let clip = Rona::new(
            RonaKind::Clip,
            "Plain Video",
            RonaBody::Video {
                asset_id: Some(aid),
                src: Bindable::static_val("clip.mp4".to_string()),
                width: 16.0,
                height: 16.0,
                fit: MediaFit::Contain,
                in_point: 0.0,
                speed: 1.0,
                volume: 1.0,
                muted: false,
                reversed: false,
                loop_media: false,
                freeze_frame: None,
            },
        )
        .with_timing(RonaTiming {
            start: 0.0,
            duration: Some(2.0),
            ..Default::default()
        });
        root.children.push(clip);

        let plan = evaluate_rona(&root, 0.5, &HashMap::new());
        let mut stub = StubFrames {
            rgba: Arc::new(vec![42u8; 16 * 16 * 4]),
        };
        let mut fp_opt: Option<&mut dyn FrameProvider> = Some(&mut stub);
        let hit =
            try_plain_single_video_bypass(&plan, 16, 16, 16, 16, Some("#000000"), &mut fp_opt);
        assert!(hit.is_some());
        assert_eq!(hit.unwrap()[0], 42);

        root.children[0]
            .style
            .filters
            .push(FilterEffect::Blur { radius: 4.0 });
        let plan_fx = evaluate_rona(&root, 0.5, &HashMap::new());
        let mut fp_opt2: Option<&mut dyn FrameProvider> = Some(&mut stub);
        let hit_fx =
            try_plain_single_video_bypass(&plan_fx, 16, 16, 16, 16, Some("#000000"), &mut fp_opt2);
        assert!(hit_fx.is_none());
    }

    #[test]
    fn gpu_motion_blur_and_inner_shadow_render() {
        let mut ctx = RenderContext::new_headless(RenderConfig::new(100, 100))
            .expect("Headless RenderContext failed");
        let mut st = RonaStyle::default();
        st.inner_shadows.push(InnerShadow {
            color: "#000000cc".to_string(),
            offset_x: 4.0,
            offset_y: 4.0,
            blur: 0.0,
            choke: 0.0,
        });
        st.filters.push(FilterEffect::MotionBlur {
            angle_deg: 0.0,
            distance: 6.0,
        });
        st.filters.push(FilterEffect::Glow {
            color: "#ffffff".to_string(),
            radius: 4.0,
            intensity: 0.5,
        });

        let rect = Rona::new(
            RonaKind::Element,
            "Box",
            RonaBody::Rect {
                width: 60.0,
                height: 60.0,
                corner_radius: [8.0; 4],
                fill: Some(Bindable::Static(Paint::Solid("#3388ffff".to_string()))),
                stroke: None,
            },
        )
        .with_style(st);

        let root = Rona::new(RonaKind::Project, "FxTest", RonaBody::Empty)
            .with_canvas(CanvasSpec {
                width: 100,
                height: 100,
                fps: 30,
                background: None,
            })
            .with_child(rect);

        let plan = evaluate_rona(&root, 0.0, &HashMap::new());
        let rgba = ctx
            .render_to_rgba(&plan, None, &AssetStore::empty())
            .expect("MotionBlur/Glow/InnerShadow render failed");
        let center_i = (50 * 100 + 50) * 4;
        assert!(rgba[center_i + 3] > 200, "Center should be opaque");
    }

    #[test]
    fn component_ref_svg_path_is_centered_at_canvas_origin() {
        let mut ctx = RenderContext::new_headless(
            RenderConfig::new(200, 200).with_background("#000000ff"),
        )
        .expect("Headless RenderContext failed");

        // Component 100x100 with an SVG Path covering [0..100, 0..100] (top-left origin)
        let path_node = Rona::new(
            RonaKind::Element,
            "LogoPath",
            RonaBody::Path {
                d: Bindable::Static("M 0 0 L 100 0 L 100 100 L 0 100 Z".to_string()),
                fill: Some(Bindable::Static(Paint::Solid("#00ff88ff".to_string()))),
                stroke: None,
                trim_start: 0.0,
                trim_end: 1.0,
                trim_offset: 0.0,
                fill_rule: rona_core::FillRule::NonZero,
            },
        );
        let comp_root = Rona::new(RonaKind::Project, "LogoComp", RonaBody::Empty)
            .with_canvas(CanvasSpec {
                width: 100,
                height: 100,
                fps: 30,
                background: None,
            })
            .with_child(path_node);
        let pkg = rona_core::RonaPackage::new(comp_root);
        let target_id = pkg.manifest.id;

        let comp_ref = Rona::new(
            RonaKind::Element,
            "LogoInstance",
            RonaBody::ComponentRef {
                target_id,
                package_rel_path: None,
                input_overrides: HashMap::new(),
            },
        );
        let root = Rona::new(RonaKind::Project, "Doc", RonaBody::Empty)
            .with_canvas(CanvasSpec {
                width: 200,
                height: 200,
                fps: 30,
                background: None,
            })
            .with_child(comp_ref);

        let plan = evaluate_rona(&root, 0.0, &HashMap::new());
        let elements = [pkg];
        let store = AssetStore::empty().with_elements(&elements);
        let rgba = ctx
            .render_to_rgba(&plan, None, &store)
            .expect("ComponentRef SVG Path render failed");

        let green_at = |x: u32, y: u32| -> u8 { rgba[((y * 200 + x) * 4 + 1) as usize] };
        // Centered at [50..150, 50..150]: (60, 60) must be green, (175, 175) must be black!
        assert!(
            green_at(60, 60) > 200,
            "Top-left quadrant of centered ComponentRef (60,60) must be filled, got {}",
            green_at(60, 60)
        );
        assert!(
            green_at(140, 140) > 200,
            "Bottom-right inside ComponentRef (140,140) must be filled, got {}",
            green_at(140, 140)
        );
        assert!(
            green_at(175, 175) < 20,
            "Outside ComponentRef (175,175) must stay black (no +cw/2 shift!), got {}",
            green_at(175, 175)
        );
    }

    #[test]
    fn component_ref_rotated_path_pivot() {
        let mut ctx = RenderContext::new_headless(
            RenderConfig::new(200, 200).with_background("#000000ff"),
        )
        .expect("Headless RenderContext failed");

        // Mixed ComponentRef (Path + Rect) so it takes the general compositing branch.
        // Path is a horizontal bar [0..100, 40..60] rotated 90 deg around component center (50, 50)
        // -> should become a vertical bar [40..60, 0..100] centered at canvas [90..110, 50..150].
        let mut path_node = Rona::new(
            RonaKind::Element,
            "RotatedBar",
            RonaBody::Path {
                d: Bindable::Static("M 0 40 L 100 40 L 100 60 L 0 60 Z".to_string()),
                fill: Some(Bindable::Static(Paint::Solid("#00ff88ff".to_string()))),
                stroke: None,
                trim_start: 0.0,
                trim_end: 1.0,
                trim_offset: 0.0,
                fill_rule: rona_core::FillRule::NonZero,
            },
        );
        path_node.placement.rotation_deg = 90.0;

        let tiny_rect = Rona::new(
            RonaKind::Element,
            "Marker",
            RonaBody::Rect {
                width: 2.0,
                height: 2.0,
                corner_radius: [0.0; 4],
                fill: Some(Bindable::Static(Paint::Solid("#00000001".to_string()))),
                stroke: None,
            },
        );

        let comp_root = Rona::new(RonaKind::Project, "MixedComp", RonaBody::Empty)
            .with_canvas(CanvasSpec {
                width: 100,
                height: 100,
                fps: 30,
                background: None,
            })
            .with_child(tiny_rect)
            .with_child(path_node);
        let pkg = rona_core::RonaPackage::new(comp_root);
        let target_id = pkg.manifest.id;

        let comp_ref = Rona::new(
            RonaKind::Element,
            "MixedInstance",
            RonaBody::ComponentRef {
                target_id,
                package_rel_path: None,
                input_overrides: HashMap::new(),
            },
        );
        let root = Rona::new(RonaKind::Project, "Doc", RonaBody::Empty)
            .with_canvas(CanvasSpec {
                width: 200,
                height: 200,
                fps: 30,
                background: None,
            })
            .with_child(comp_ref);

        let plan = evaluate_rona(&root, 0.0, &HashMap::new());
        let elements = [pkg];
        let store = AssetStore::empty().with_elements(&elements);
        let rgba = ctx
            .render_to_rgba(&plan, None, &store)
            .expect("Mixed rotated ComponentRef render failed");

        let green_at = |x: u32, y: u32| -> u8 { rgba[((y * 200 + x) * 4 + 1) as usize] };
        // Vertical bar at x=100, y in [50..150]: (100, 60) and (100, 140) must be green;
        // horizontal arms (60, 100) and (140, 100) must be black.
        assert!(
            green_at(100, 60) > 200 && green_at(100, 140) > 200,
            "Rotated vertical bar endpoints (100,60)={} (100,140)={} must be filled",
            green_at(100, 60),
            green_at(100, 140)
        );
        assert!(
            green_at(60, 100) < 20 && green_at(140, 100) < 20,
            "Horizontal positions (60,100)={} (140,100)={} must stay black after 90-deg center rotation",
            green_at(60, 100),
            green_at(140, 100)
        );
    }

    #[test]
    fn karaoke_active_span_z_order() {
        let mut ctx = RenderContext::new_headless(
            RenderConfig::new(240, 120).with_background("#000000ff"),
        )
        .expect("Headless RenderContext failed");

        let item = RenderItem {
            node_id: Uuid::new_v4(),
            kind: RonaKind::Text,
            name: "KaraokeZOrder".to_string(),
            local_time: 0.5,
            duration: 2.0,
            z_index: 0,
            world_x: 0.0,
            world_y: 0.0,
            scale_x: 1.0,
            scale_y: 1.0,
            rotation_deg: 0.0,
            skew_x: 0.0,
            skew_y: 0.0,
            anchor_x: 0.5,
            anchor_y: 0.5,
            opacity: 1.0,
            filters: Vec::new(),
            transform: rona_core::EvalTransform::default(),
            style: RonaStyle::default(),
            masks: Vec::new(),
            body: ResolvedNodeBody::Text(ResolvedTextDoc {
                spans: vec![
                    ResolvedTextSpan {
                        text: "AA".to_string(),
                        fill: Paint::Solid("#ffff00ff".to_string()),
                        font_family: "Default".to_string(),
                        font_size: 40.0,
                        font_weight: 700,
                        highlight: Some(Paint::Solid("#ffff00ff".to_string())),
                        offset_x: 30.0,
                        active_progress: 1.0,
                        ..Default::default()
                    },
                    ResolvedTextSpan {
                        text: "BB".to_string(),
                        fill: Paint::Solid("#0000ffff".to_string()),
                        font_family: "Default".to_string(),
                        font_size: 40.0,
                        font_weight: 700,
                        highlight: Some(Paint::Solid("#0000ffff".to_string())),
                        active_progress: 0.0,
                        ..Default::default()
                    },
                ],
                font_family: "Default".to_string(),
                font_size: 40.0,
                font_weight: 700,
                italic: false,
                fill: Paint::Solid("#ffffffff".to_string()),
                stroke: None,
                align: TextAlign::Center,
                vertical_align: rona_core::VerticalAlign::Middle,
                line_height: 1.2,
                letter_spacing: 0.0,
                max_width: None,
                max_height: None,
                overflow: rona_core::TextOverflow::Wrap,
                background: None,
                text_reveal: 1.0,
            }),
        };
        let plan = RenderPlan {
            time: 0.5,
            background: None,
            items: vec![item],
            audio_items: Vec::new(),
        };
        let rgba = ctx
            .render_to_rgba(&plan, None, &AssetStore::empty())
            .expect("Karaoke z-order render failed");
        let idx = (60 * 240 + 120) * 4;
        assert!(
            rgba[idx] > 180 && rgba[idx + 1] > 180 && rgba[idx + 2] < 80,
            "Active yellow span must render above subsequent blue span at overlap, got rgba={:?}",
            &rgba[idx..idx + 4]
        );
    }

    #[test]
    fn component_ref_applies_drop_shadow_and_outside_stroke() {
        let mut ctx = RenderContext::new_headless(
            RenderConfig::new(200, 200).with_background("#000000ff"),
        )
        .expect("Headless RenderContext failed");

        let path_node = Rona::new(
            RonaKind::Element,
            "LogoPath",
            RonaBody::Path {
                d: Bindable::Static("M 20 20 L 80 20 L 80 80 L 20 80 Z".to_string()),
                fill: Some(Bindable::Static(Paint::Solid("#222222ff".to_string()))),
                stroke: None,
                trim_start: 0.0,
                trim_end: 1.0,
                trim_offset: 0.0,
                fill_rule: rona_core::FillRule::NonZero,
            },
        );
        let comp_root = Rona::new(RonaKind::Project, "LogoComp", RonaBody::Empty)
            .with_canvas(CanvasSpec {
                width: 100,
                height: 100,
                fps: 30,
                background: None,
            })
            .with_child(path_node);
        let pkg = rona_core::RonaPackage::new(comp_root);
        let target_id = pkg.manifest.id;

        let mut st = RonaStyle::default();
        st.strokes.push(rona_core::StrokeSpec {
            paint: Paint::Solid("#ff0000ff".to_string()),
            width: 10.0,
            align: rona_core::StrokeAlign::Outside,
            ..Default::default()
        });
        st.drop_shadows.push(DropShadow {
            color: "#00ff00ff".to_string(),
            offset_x: 20.0,
            offset_y: 20.0,
            blur: 0.0,
            spread: 0.0,
        });

        let comp_ref = Rona::new(
            RonaKind::Element,
            "LogoInstance",
            RonaBody::ComponentRef {
                target_id,
                package_rel_path: None,
                input_overrides: HashMap::new(),
            },
        )
        .with_style(st);

        let root = Rona::new(RonaKind::Project, "Doc", RonaBody::Empty)
            .with_canvas(CanvasSpec {
                width: 200,
                height: 200,
                fps: 30,
                background: None,
            })
            .with_child(comp_ref);

        let plan = evaluate_rona(&root, 0.0, &HashMap::new());
        let elements = [pkg];
        let store = AssetStore::empty().with_elements(&elements);
        let rgba = ctx
            .render_to_rgba(&plan, None, &store)
            .expect("ComponentRef shadow+stroke render failed");

        let red_pixels = rgba
            .chunks_exact(4)
            .filter(|px| px[0] > 180 && px[1] < 50 && px[2] < 50)
            .count();
        let green_pixels = rgba
            .chunks_exact(4)
            .filter(|px| px[1] > 180 && px[0] < 50 && px[2] < 50)
            .count();
        assert!(red_pixels > 50, "ComponentRef outside stroke must render red pixels, got {red_pixels}");
        assert!(green_pixels > 50, "ComponentRef drop shadow must render green pixels, got {green_pixels}");
    }

    #[test]
    fn component_ref_shadow_blur_silhouette() {
        let mut ctx = RenderContext::new_headless(
            RenderConfig::new(200, 200).with_background("#000000ff"),
        )
        .expect("Headless RenderContext failed");

        // L-shaped SVG path inside 100x100 component with clip_content = true:
        // top-right quadrant [50..100, 0..50] is EMPTY inside the bounding box.
        let path_node = Rona::new(
            RonaKind::Element,
            "LShape",
            RonaBody::Path {
                d: Bindable::Static("M 0 0 L 25 0 L 25 75 L 100 75 L 100 100 L 0 100 Z".to_string()),
                fill: Some(Bindable::Static(Paint::Solid("#222222ff".to_string()))),
                stroke: None,
                trim_start: 0.0,
                trim_end: 1.0,
                trim_offset: 0.0,
                fill_rule: rona_core::FillRule::NonZero,
            },
        );
        let mut comp_root = Rona::new(RonaKind::Project, "LComp", RonaBody::Empty)
            .with_canvas(CanvasSpec {
                width: 100,
                height: 100,
                fps: 30,
                background: None,
            })
            .with_child(path_node);
        comp_root.style.clip_content = true;
        let pkg = rona_core::RonaPackage::new(comp_root);
        let target_id = pkg.manifest.id;

        let mut st = RonaStyle::default();
        st.clip_content = true;
        st.drop_shadows.push(DropShadow {
            color: "#ff0000ff".to_string(),
            offset_x: 0.0,
            offset_y: 45.0,
            blur: 2.0,
            spread: 0.0,
        });

        let comp_ref = Rona::new(
            RonaKind::Element,
            "LInstance",
            RonaBody::ComponentRef {
                target_id,
                package_rel_path: None,
                input_overrides: HashMap::new(),
            },
        )
        .with_style(st);

        let root = Rona::new(RonaKind::Project, "Doc", RonaBody::Empty)
            .with_canvas(CanvasSpec {
                width: 200,
                height: 200,
                fps: 30,
                background: None,
            })
            .with_child(comp_ref);

        let plan = evaluate_rona(&root, 0.0, &HashMap::new());
        let elements = [pkg];
        let store = AssetStore::empty().with_elements(&elements);
        let rgba = ctx
            .render_to_rgba(&plan, None, &store)
            .expect("Blurred ComponentRef shadow render failed");

        let red_at = |x: u32, y: u32| -> u8 { rgba[((y * 200 + x) * 4) as usize] };
        // Shadow of bottom bar of L-shape (shifted +45y -> around y=182, x=120) must be red!
        assert!(
            red_at(120, 182) > 120,
            "Blurred shadow below L-shape bar (120,182) must be red, got {}",
            red_at(120, 182)
        );
        // Empty cutout inside L-shape bounding box (around x=130, y=115) must stay dark (NOT a red box!)
        assert!(
            red_at(130, 115) < 30,
            "Empty cutout inside L-shape bounding box (130,115) must stay black (not blurred box!), got {}",
            red_at(130, 115)
        );
    }

    #[test]
    fn test_sfnt_vertical_metrics_and_shrink_to_fit() {
        let vm = crate::text::fonts::parse_sfnt_vertical_metrics(BUNDLED_FALLBACK_FONT, 0);
        assert!(
            (vm.ascent_ratio - 0.7598).abs() < 0.01,
            "DejaVuSans typo ascent ratio should be ~0.76, got {}",
            vm.ascent_ratio
        );
        assert!(
            (vm.descent_ratio - 0.2402).abs() < 0.01,
            "DejaVuSans typo descent ratio should be ~0.24, got {}",
            vm.descent_ratio
        );

        let mut fonts = FontRegistry::new();
        let doc = rona_core::TextDoc {
            spans: vec![rona_core::TextSpan::plain(
                "Nama Panjang Sekali Untuk Sertifikat Forma",
            )],
            font_family: "Default".to_string(),
            font_size: 72.0,
            line_height: 1.2,
            overflow: rona_core::TextOverflow::ShrinkToFit,
            ..Default::default()
        };
        let (bw, bh) =
            crate::text::layout::measure_text_doc_bounds(&doc, Some(260.0), None, &mut fonts);
        assert!(
            bw <= 276.0,
            "ShrinkToFit bounding width should stay near box_w (260 + default pad), got {bw}"
        );
        assert!(
            bh < 72.0,
            "ShrinkToFit bounding height should shrink below base font_size 72, got {bh}"
        );
    }
}
