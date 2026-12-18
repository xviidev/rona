    use super::*;
    use crate::{
        apply_easing, eval_keyframes, lerp_hex_color, load_rona, resolve_loop_time, save_rona,
        Bindable, EasingKind, FillRule, InputDef, InputKind, Keyframe, LayoutSpec, LoopMode,
        MaskCombineMode, MaskKind, MotionPreset, MotionPresetKind, RepeatSpec, RonaAnimation,
        RonaPackage, RonaPlacement, RonaStyle, RonaTarget, SpanActiveStyle, SpanTiming, TextDoc,
        TextSpan,
    };

    #[test]
    fn easing_and_color_lerp_work() {
        assert!((apply_easing(&EasingKind::Linear, 0.5) - 0.5).abs() < 1e-5);
        assert_eq!(apply_easing(&EasingKind::Hold, 0.99), 0.0);
        assert_eq!(apply_easing(&EasingKind::Hold, 1.0), 1.0);
        let bez = apply_easing(&EasingKind::CubicBezier([0.42, 0.0, 0.58, 1.0]), 0.5);
        assert!((bez - 0.5).abs() < 0.05);
        let spring = apply_easing(
            &EasingKind::SpringPhysics {
                stiffness: 200.0,
                damping: 12.0,
                mass: 1.0,
            },
            1.0,
        );
        assert_eq!(spring, 1.0);
        assert_eq!(lerp_hex_color("#000000", "#FFFFFF", 0.5), "#808080");
    }

    #[test]
    fn pingpong_and_from_end_keyframes_work() {
        assert!((resolve_loop_time(3.0, 2.0, LoopMode::PingPong) - 1.0).abs() < 1e-6);

        let k0 = Keyframe::at(0.0)
            .with_f32(crate::AnimProp::X, 0.0)
            .with_f32(crate::AnimProp::Opacity, 0.0);

        let k_end = Keyframe::at(0.5)
            .with_from_end(true)
            .with_f32(crate::AnimProp::X, 100.0)
            .with_f32(crate::AnimProp::Opacity, 1.0);

        let tr = eval_keyframes(&[k0, k_end], 1.5, 2.0, &EvalTransform::default());
        assert!((tr.x - 100.0).abs() < 1e-4);
        assert!((tr.opacity - 1.0).abs() < 1e-4);
    }

    #[test]
    fn evaluate_rona_tree_and_rona_roundtrip() {
        let text_node = Rona::new(
            RonaKind::Text,
            "Judul Utama",
            RonaBody::Text(TextDoc {
                spans: vec![TextSpan::plain("{{upper(title)}}")],
                font_family: "Inter".into(),
                font_size: 72.0,
                font_weight: 700,
                italic: false,
                fill: Paint::Solid("#FFFFFF".into()),
                stroke: None,
                align: TextAlign::Center,
                vertical_align: VerticalAlign::Middle,
                line_height: 1.2,
                letter_spacing: 2.0,
                overflow: TextOverflow::Wrap,
                text_transform: crate::TextTransform::None,
                background: None,
            }),
        )
        .with_placement(RonaPlacement {
            x: 20.0,
            y: 30.0,
            ..Default::default()
        })
        .with_anim(RonaAnimation::new().with_in_preset(MotionPreset {
            kind: MotionPresetKind::Typewriter,
            duration: 1.0,
            easing: EasingKind::Linear,
            ..Default::default()
        }));

        let mut audio_node = Rona::new(
            RonaKind::Audio,
            "BGM",
            RonaBody::Audio {
                asset_id: None,
                src: Bindable::Static("bgm.mp3".into()),
                in_point: 2.0,
                speed: 1.0,
                loop_media: true,
            },
        );
        audio_node.audio.volume = 0.8;
        audio_node.audio.fade_in = 1.0;

        let mut root = Rona::new(RonaKind::Template, "Template Teks", RonaBody::Empty)
            .with_timing(RonaTiming {
                start: 0.0,
                duration: Some(4.0),
                ..Default::default()
            })
            .with_placement(RonaPlacement {
                x: 100.0,
                y: 200.0,
                ..Default::default()
            })
            .with_child(text_node)
            .with_child(audio_node);

        root.inputs.push(InputDef {
            key: "title".into(),
            label: "Judul".into(),
            kind: InputKind::Text,
            default_value: Value::String("Halo".into()),
            group: None,
            description: None,
        });

        let mut overrides = HashMap::new();
        overrides.insert("title".into(), Value::String("rona".into()));

        let plan = evaluate_rona(&root, 0.5, &overrides);
        assert_eq!(plan.items.len(), 2);
        assert_eq!(plan.audio_items.len(), 1);
        assert!((plan.audio_items[0].volume - 0.4).abs() < 1e-4);

        let text_item = &plan.items[1];
        assert!((text_item.world_x - 120.0).abs() < 1e-4);
        assert!((text_item.world_y - 230.0).abs() < 1e-4);
        match &text_item.body {
            ResolvedNodeBody::Text(doc) => {
                assert_eq!(doc.plain_text(), "RONA");
                assert!((doc.text_reveal - 0.5).abs() < 1e-4);
            }
            other => panic!("unexpected body: {other:?}"),
        }

        let mut pkg = RonaPackage::new(root);
        pkg.manifest.targets = vec![RonaTarget::new("reel")];
        pkg.assets
            .insert("bgm.mp3".into(), b"fake-mp3-data".to_vec());
        let tmp_path = std::env::temp_dir().join(format!("rona_test_{}.rona", Uuid::new_v4()));
        save_rona(&tmp_path, &pkg).expect("save_rona should succeed");
        let loaded = load_rona(&tmp_path).expect("load_rona should succeed");
        let _ = std::fs::remove_file(&tmp_path);

        assert_eq!(loaded.root.name, "Template Teks");
        assert_eq!(loaded.root.node_count(), 3);
        assert!(loaded.manifest.supports_target(&RonaTarget::new("reel")));
        assert!(!loaded.manifest.supports_target(&RonaTarget::new("forma")));
        assert_eq!(
            loaded.assets.get("bgm.mp3").map(Vec::as_slice),
            Some(b"fake-mp3-data".as_slice())
        );
    }

    #[test]
    fn parent_clip_color_solo_and_component_overrides_work() {
        use crate::{AnimProp, FillRule};

        let path_child = Rona::new(
            RonaKind::Element,
            "Path",
            RonaBody::Path {
                d: Bindable::Static("M0 0 L10 10".into()),
                fill: Some(Bindable::input("color", Paint::Solid("#ffffff".into()))),
                stroke: Some(StrokeSpec::default()),
                trim_start: 0.0,
                trim_end: 1.0,
                trim_offset: 0.0,
                fill_rule: FillRule::NonZero,
            },
        )
        .with_anim(RonaAnimation {
            keyframes: vec![Keyframe::at(0.0).with_color(AnimProp::Color, "#ff0055")],
            ..Default::default()
        });
        let parent_layer = Rona::new(RonaKind::Layer, "Reveal", RonaBody::Empty)
            .with_anim(RonaAnimation {
                keyframes: vec![
                    Keyframe::at(0.0)
                        .with_f32(AnimProp::ClipLeft, 0.25)
                        .with_f32(AnimProp::ClipRight, 0.75)
                        .with_f32(AnimProp::StrokeWidth, 6.0),
                ],
                ..Default::default()
            })
            .with_child(path_child);

        let muted_sibling = Rona::new(
            RonaKind::Layer,
            "NonSolo",
            RonaBody::Rect {
                width: 10.0,
                height: 10.0,
                corner_radius: [0.0; 4],
                fill: None,
                stroke: None,
            },
        );

        let solo_layer = Rona::new(
            RonaKind::Layer,
            "Solo",
            RonaBody::ComponentRef {
                target_id: Uuid::new_v4(),
                package_rel_path: None,
                input_overrides: HashMap::new(),
            },
        )
        .with_timing(RonaTiming {
            duration: Some(20.0),
            ..Default::default()
        })
        .with_anim(RonaAnimation {
            keyframes: vec![Keyframe::at(0.0).with_color(AnimProp::Color, "#00ff88")],
            ..Default::default()
        });

        let parent_solo = parent_layer;

        let rich = Rona::new(
            RonaKind::Text,
            "Rich",
            RonaBody::Text(TextDoc {
                spans: vec![TextSpan {
                    text: Bindable::input("label", "Default".into()),
                    fill: Some(Bindable::input("accent", Paint::Solid("#111111".into()))),
                    ..Default::default()
                }],
                font_family: "Inter".into(),
                font_size: 24.0,
                ..Default::default()
            }),
        )
        .with_timing(RonaTiming {
            ..Default::default()
        })
        .with_anim(RonaAnimation {
            keyframes: vec![Keyframe::at(0.0).with_f32(AnimProp::FontSize, 42.0)],
            ..Default::default()
        });

        let mut hidden_sibling = muted_sibling;
        hidden_sibling.visible = false;
        let root = Rona::new(RonaKind::Project, "Root", RonaBody::Empty)
            .with_child(parent_solo)
            .with_child(hidden_sibling)
            .with_child(solo_layer)
            .with_child(rich);

        assert_eq!(root.effective_duration(), Some(20.0));
        assert_eq!(root.collect_asset_ids().len(), 1);
        let cloned = root.clone_with_new_ids();
        assert_ne!(cloned.id, root.id);

        let mut params = HashMap::new();
        params.insert("label".into(), Value::String("Rona".into()));
        params.insert("accent".into(), Value::String("#2244ff".into()));
        let plan = evaluate_rona(&root, 0.0, &params);

        // muted_sibling skipped because siblings have solo=true
        assert!(!plan.items.iter().any(|i| i.name == "NonSolo"));

        let path_item = plan.items.iter().find(|i| i.name == "Path").unwrap();
        assert!((path_item.transform.clip_left - 0.25).abs() < 1e-5);
        assert!((path_item.transform.clip_right - 0.75).abs() < 1e-5);
        if let ResolvedNodeBody::Path { fill, .. } = &path_item.body {
            assert_eq!(fill.as_ref().unwrap().primary_hex(), "#ff0055");
        } else {
            panic!("expected Path");
        }

        let comp_item = plan.items.iter().find(|i| i.name == "Solo").unwrap();
        if let ResolvedNodeBody::ComponentRef { input_overrides, .. } = &comp_item.body {
            assert_eq!(
                input_overrides.get("color").and_then(|v| v.as_str()),
                Some("#00ff88")
            );
            assert_eq!(
                input_overrides.get("label").and_then(|v| v.as_str()),
                Some("Rona")
            );
        } else {
            panic!("expected ComponentRef");
        }

        let rich_item = plan.items.iter().find(|i| i.name == "Rich").unwrap();
        if let ResolvedNodeBody::Text(doc) = &rich_item.body {
            assert_eq!(doc.font_size, 42.0);
            assert_eq!(doc.spans[0].text, "Rona");
            assert_eq!(doc.spans[0].fill.primary_hex(), "#2244ff");
        } else {
            panic!("expected Text");
        }
    }

    #[test]
    fn custom_body_bindings_shader_uniforms_stacked_presets_and_layout_work() {
        use crate::{AnimProp, LayoutSpec, ShaderUniform};

        let mut custom_data = HashMap::new();
        custom_data.insert("rows".into(), serde_json::json!(3));
        let custom_node = Rona::new(
            RonaKind::Custom("chart".into()),
            "Chart",
            RonaBody::Custom {
                kind: "bar_chart".into(),
                data: custom_data,
            },
        )
        .with_binding("title", "chart_title")
        .with_anim(
            RonaAnimation::new()
                .with_in_preset(
                    MotionPreset::new(MotionPresetKind::FadeIn)
                        .with_duration(0.5)
                        .with_easing(EasingKind::Linear),
                )
                .with_in_presets([MotionPreset::new(MotionPresetKind::SlideIn)
                    .with_duration(0.5)
                    .with_easing(EasingKind::Linear)])
                .with_keyframe(Keyframe::at(0.0).with_f32(AnimProp::Custom("progress".into()), 0.5)),
        );

        let rect_bound = Rona::new(
            RonaKind::Element,
            "BoundRect",
            RonaBody::Rect {
                width: 50.0,
                height: 20.0,
                corner_radius: [0.0; 4],
                fill: None,
                stroke: None,
            },
        )
        .with_binding("width", "box_w")
        .with_binding("height", "box_h");

        let box_b = Rona::new(
            RonaKind::Element,
            "BoxB",
            RonaBody::Rect {
                width: 80.0,
                height: 40.0,
                corner_radius: [0.0; 4],
                fill: None,
                stroke: None,
            },
        );

        let shader = Rona::new(
            RonaKind::Effect,
            "Glow",
            RonaBody::ShaderEffect {
                name: "glow".into(),
                source: crate::node::ShaderSource::default(),
                uniforms: HashMap::new(),
                mix: 0.5,
                requires: Vec::new(),
            },
        )
        .with_anim(
            RonaAnimation::new().with_keyframe(
                Keyframe::at(0.0)
                    .with_f32(AnimProp::Custom("radius".into()), 12.0)
                    .with_f32(AnimProp::Custom("mix".into()), 0.8),
            ),
        );

        let row_container = Rona::new(RonaKind::Group, "Row", RonaBody::Empty)
            .with_layout(LayoutSpec {
                direction: LayoutDirection::Row,
                align: LayoutAlign::Center,
                gap: 10.0,
                padding: [5.0, 0.0, 0.0, 10.0],
                ..Default::default()
            })
            .with_child(rect_bound)
            .with_child(box_b);

        let root = Rona::new(RonaKind::Project, "Root", RonaBody::Empty)
            .with_timing(RonaTiming {
                duration: Some(2.0),
                ..Default::default()
            })
            .with_child(custom_node)
            .with_child(row_container)
            .with_child(shader);

        let mut params = HashMap::new();
        params.insert("chart_title".into(), Value::String("Sales".into()));
        params.insert("box_w".into(), serde_json::json!(100.0));
        params.insert("box_h".into(), serde_json::json!(20.0));

        // Check Bindable<i32>, Bindable<[f32; 2]>, Bindable<Value>
        assert_eq!(Bindable::input("missing", 7).resolve_i32(&params), 7);
        params.insert("pos".into(), serde_json::json!([12.5, 24.0]));
        assert_eq!(
            Bindable::input("pos", [0.0, 0.0]).resolve_vec2(&params),
            [12.5, 24.0]
        );

        let plan = evaluate_rona(&root, 0.25, &params);

        // Stacked in_presets: FadeIn (0.5) * SlideIn (0.75) = 0.375, and SlideIn shifts x > 0
        let chart = plan.items.iter().find(|i| i.name == "Chart").unwrap();
        assert!((chart.opacity - 0.375).abs() < 1e-4);
        assert!(chart.world_x > 10.0);
        if let ResolvedNodeBody::Custom { kind, data } = &chart.body {
            assert_eq!(kind, "bar_chart");
            assert_eq!(data.get("title").and_then(|v| v.as_str()), Some("Sales"));
            assert!((data.get("progress").and_then(|v| v.as_f64()).unwrap() - 0.5).abs() < 1e-4);
        } else {
            panic!("expected Custom");
        }

        // Row container width = pad_left(10) + BoundRect(50) + gap(10) + BoxB(80) + pad_right(0) = 150
        // Centered origin_x = -75.0 -> BoundRect center = -75 + 10 + 25 = -40.0
        let br = plan.items.iter().find(|i| i.name == "BoundRect").unwrap();
        assert!((br.world_x - (-40.0)).abs() < 1e-4);
        if let ResolvedNodeBody::Rect { width, height, .. } = &br.body {
            assert_eq!(*width, 100.0);
            assert_eq!(*height, 20.0);
        } else {
            panic!("expected Rect");
        }

        // BoxB center = -75 + 10 + 50 + 10 + 40 = 35.0
        let bb = plan.items.iter().find(|i| i.name == "BoxB").unwrap();
        assert!((bb.world_x - 35.0).abs() < 1e-4);

        // ShaderEffect picks up animated uniforms & mix
        let sh = plan.items.iter().find(|i| i.name == "Glow").unwrap();
        if let ResolvedNodeBody::ShaderEffect { uniforms, mix, .. } = &sh.body {
            assert_eq!(uniforms.get("radius"), Some(&ShaderUniform::Float(12.0)));
            assert!((*mix - 0.8).abs() < 1e-4);
        } else {
            panic!("expected ShaderEffect");
        }
    }

    #[test]
    #[allow(deprecated)]
    fn canvas_background_and_mask_evaluation_work() {
        use crate::{CanvasSpec, MaskKind, MaskSpec};

        let mask_circle = Rona::new(
            RonaKind::Element,
            "MaskShape",
            RonaBody::Circle {
                radius: 80.0,
                fill: Some(Bindable::Static(Paint::Solid("#ffffffff".into()))),
                stroke: None,
            },
        );
        let mask_id = mask_circle.id;

        let mut target_style = RonaStyle::default();
        target_style.masks.push(MaskSpec {
            mask_node_id: Some(mask_id),
            kind: MaskKind::Alpha,
            mode: MaskCombineMode::Add,
            feather: 8.0,
            keep_mask_visible: false,
        });
        let mask_rect2 = Rona::new(
            RonaKind::Element,
            "MaskShape2",
            RonaBody::Rect {
                width: 60.0,
                height: 60.0,
                corner_radius: [0.0; 4],
                fill: Some(Bindable::Static(Paint::Solid("#ffffffff".into()))),
                stroke: None,
            },
        );
        let mask_id2 = mask_rect2.id;
        target_style.masks.push(MaskSpec {
            mask_node_id: Some(mask_id2),
            kind: MaskKind::Alpha,
            mode: MaskCombineMode::Subtract,
            feather: 2.0,
            keep_mask_visible: false,
        });
        let target_rect = Rona::new(
            RonaKind::Element,
            "MaskedContent",
            RonaBody::Rect {
                width: 200.0,
                height: 200.0,
                corner_radius: [0.0; 4],
                fill: Some(Bindable::Static(Paint::Solid("#ff0055ff".into()))),
                stroke: None,
            },
        )
        .with_style(target_style);

        let root = Rona::new(RonaKind::Project, "MaskProject", RonaBody::Empty)
            .with_canvas(CanvasSpec {
                width: 1080,
                height: 1920,
                fps: 30,
                background: Some(CanvasBackground::BlurredSource {
                    blur: 32.0,
                    opacity: 0.85,
                    tint: Some("#00000044".into()),
                }),
            })
            .with_child(mask_circle)
            .with_child(mask_rect2)
            .with_child(target_rect);

        let plan = evaluate_rona(&root, 0.0, &HashMap::new());
        assert_eq!(
            plan.background,
            Some(ResolvedCanvasBackground::BlurredSource {
                blur: 32.0,
                opacity: 0.85,
                tint: Some("#00000044".into()),
            })
        );
        // Standalone mask node is hidden from top-level items and attached to MaskedContent.mask
        assert!(!plan.items.iter().any(|i| i.name == "MaskShape"));
        assert!(!plan.items.iter().any(|i| i.name == "MaskShape2"));
        let masked = plan
            .items
            .iter()
            .find(|i| i.name == "MaskedContent")
            .expect("MaskedContent should be present");
        assert_eq!(masked.masks.len(), 2);
        assert_eq!(masked.masks[0].kind, MaskKind::Alpha);
        assert!((masked.masks[0].feather - 8.0).abs() < 1e-4);
        assert_eq!(masked.masks[0].item.name, "MaskShape");
        assert_eq!(masked.masks[1].mode, MaskCombineMode::Subtract);
        assert_eq!(masked.masks[1].item.name, "MaskShape2");
    }

    #[test]
    fn color_adjust_static_and_keyframed_work() {
        use crate::{AnimProp, ColorAdjust};

        let mut style = RonaStyle::default();
        style.set_color_adjust(Some(ColorAdjust {
            exposure: 0.5,
            temperature: 0.25,
            fade: 0.1,
            ..Default::default()
        }));

        let node = Rona::new(RonaKind::Clip, "GradedVideo", RonaBody::Empty)
            .with_timing(RonaTiming {
                start: 0.0,
                duration: Some(2.0),
                ..Default::default()
            })
            .with_style(style)
            .with_anim(
                RonaAnimation::new().with_keyframes([
                    Keyframe::at(0.0).with_f32(AnimProp::Vibrance, 0.0),
                    Keyframe::at(2.0).with_f32(AnimProp::Vibrance, 0.8),
                ]),
            );

        let plan = evaluate_rona(&node, 1.0, &HashMap::new());
        let item = &plan.items[0];
        let adj = item
            .filters
            .iter()
            .find_map(|f| match f {
                FilterEffect::Adjust(a) => Some(a),
                _ => None,
            })
            .expect("FilterEffect::Adjust should be emitted");
        assert!((adj.exposure - 0.5).abs() < 1e-4);
        assert!((adj.temperature - 0.25).abs() < 1e-4);
        assert!((adj.fade - 0.1).abs() < 1e-4);
        assert!((adj.vibrance - 0.4).abs() < 1e-4);
    }

    #[test]
    fn matrix_2d_transform_and_component_ref_resolver_work() {
        let mut parent = Rona::new(RonaKind::Group, "RotScaledGroup", RonaBody::Empty);
        parent.placement.rotation_deg = 90.0;
        parent.placement.scale_x = 2.0;
        parent.placement.scale_y = 1.0;

        let mut child = Rona::new(
            RonaKind::Layer,
            "ChildRect",
            RonaBody::Rect {
                width: 40.0,
                height: 20.0,
                fill: None,
                stroke: None,
                corner_radius: [0.0; 4],
            },
        );
        child.placement.x = 10.0;
        child.placement.y = 0.0;
        parent.children.push(child);

        let plan = evaluate_rona(&parent, 0.0, &HashMap::new());
        let child_item = plan
            .items
            .iter()
            .find(|it| it.name == "ChildRect")
            .expect("child should exist");
        // Rotasi 90Â° lalu scale_x=2 pada offset lokal (10, 0) -> (0, 20)
        assert!(child_item.world_x.abs() < 1e-3, "world_x={}", child_item.world_x);
        assert!((child_item.world_y - 20.0).abs() < 1e-3, "world_y={}", child_item.world_y);

        // Uji evaluate_rona_with_packages untuk ComponentRef
        let mut pkg_root = Rona::new(RonaKind::Project, "Badge", RonaBody::Empty);
        pkg_root.children.push(Rona::new(
            RonaKind::Layer,
            "InnerText",
            RonaBody::Rect {
                width: 100.0,
                height: 50.0,
                fill: None,
                stroke: None,
                corner_radius: [0.0; 4],
            },
        ));
        let pkg = crate::RonaPackage::new(pkg_root);
        let pkg_id = pkg.manifest.id;
        let host = Rona::new(
            RonaKind::Layer,
            "HostRef",
            RonaBody::ComponentRef {
                target_id: pkg_id,
                package_rel_path: None,
                input_overrides: HashMap::new(),
            },
        );
        let resolved_plan =
            evaluate_rona_with_packages(&host, 0.0, None, &HashMap::new(), 1080.0, 1920.0, &[pkg]);
        assert!(resolved_plan.items.iter().any(|it| it.name == "InnerText"));
        assert!(!resolved_plan
            .items
            .iter()
            .any(|it| matches!(it.body, ResolvedNodeBody::ComponentRef { .. })));
    }

    #[test]
    fn test_nested_layout_row_in_column() {
        use crate::LayoutSpec;

        let row_a = Rona::new(
            RonaKind::Element,
            "RowA",
            RonaBody::Rect {
                width: 40.0,
                height: 20.0,
                corner_radius: [0.0; 4],
                fill: None,
                stroke: None,
            },
        );
        let row_b = Rona::new(
            RonaKind::Element,
            "RowB",
            RonaBody::Rect {
                width: 60.0,
                height: 30.0,
                corner_radius: [0.0; 4],
                fill: None,
                stroke: None,
            },
        );
        // Row content size: w = 10 + 40 + 10 + 60 + 15 = 135, h = 5 + 30 + 5 = 40
        let row = Rona::new(RonaKind::Group, "InnerRow", RonaBody::Empty)
            .with_layout(LayoutSpec {
                direction: LayoutDirection::Row,
                align: LayoutAlign::Center,
                gap: 10.0,
                padding: [5.0, 15.0, 5.0, 10.0],
                ..Default::default()
            })
            .with_child(row_a)
            .with_child(row_b);

        let footer = Rona::new(
            RonaKind::Element,
            "ColFooter",
            RonaBody::Rect {
                width: 100.0,
                height: 50.0,
                corner_radius: [0.0; 4],
                fill: None,
                stroke: None,
            },
        );
        // Column content size: w = 8 + max(135, 100) + 12 = 155, h = 10 + 40 + 20 + 50 + 14 = 134
        let col = Rona::new(RonaKind::Group, "OuterCol", RonaBody::Empty)
            .with_layout(LayoutSpec {
                direction: LayoutDirection::Column,
                align: LayoutAlign::Center,
                gap: 20.0,
                padding: [10.0, 12.0, 14.0, 8.0],
                ..Default::default()
            })
            .with_child(row)
            .with_child(footer);

        let (col_w, col_h) = node_layout_size(&col);
        assert!((col_w - 155.0).abs() < 1e-4, "col_w={col_w}");
        assert!((col_h - 134.0).abs() < 1e-4, "col_h={col_h}");

        let plan = evaluate_rona(&col, 0.0, &HashMap::new());
        let a = plan.items.iter().find(|i| i.name == "RowA").unwrap();
        let b = plan.items.iter().find(|i| i.name == "RowB").unwrap();
        let f = plan.items.iter().find(|i| i.name == "ColFooter").unwrap();

        // OuterCol origin = (-77.5, -67.0); InnerRow center = (-2.0, -37.0)
        // RowA center = (-2.0 - 37.5, -37.0) = (-39.5, -37.0)
        // RowB center = (-2.0 + 22.5, -37.0) = (20.5, -37.0)
        // ColFooter center = (-2.0, 28.0)
        assert!((a.world_x - (-39.5)).abs() < 1e-4, "a.world_x={}", a.world_x);
        assert!((a.world_y - (-37.0)).abs() < 1e-4, "a.world_y={}", a.world_y);
        assert!((b.world_x - 20.5).abs() < 1e-4, "b.world_x={}", b.world_x);
        assert!((b.world_y - (-37.0)).abs() < 1e-4, "b.world_y={}", b.world_y);
        assert!((f.world_x - (-2.0)).abs() < 1e-4, "f.world_x={}", f.world_x);
        assert!((f.world_y - 28.0).abs() < 1e-4, "f.world_y={}", f.world_y);

        // Verify non-overlapping horizontal gap (10px) and vertical gap (20px)
        let a_right = a.world_x + 20.0;
        let b_left = b.world_x - 30.0;
        assert!((b_left - a_right - 10.0).abs() < 1e-4);

        let row_bottom = (-37.0) + 20.0;
        let footer_top = f.world_y - 25.0;
        assert!((footer_top - row_bottom - 20.0).abs() < 1e-4);

        // Verify estimated bounds for Text, RichText, and Line
        let line_node = Rona::new(
            RonaKind::Element,
            "Divider",
            RonaBody::Line {
                x1: -60.0,
                y1: 5.0,
                x2: 60.0,
                y2: 15.0,
                stroke: StrokeSpec::default(),
            },
        );
        let (lw, lh) = node_layout_size(&line_node);
        assert!((lw - 120.0).abs() < 1e-4);
        assert!((lh - 10.0).abs() < 1e-4);

        let text_node = Rona::new(
            RonaKind::Text,
            "Label",
            RonaBody::Text(TextDoc {
                spans: vec![TextSpan::plain("Hello\nWorld")],
                font_size: 20.0,
                font_weight: 600,
                line_height: 1.2,
                ..Default::default()
            }),
        );
        let (tw, th) = node_layout_size(&text_node);
        assert!(tw > 0.0, "text width should be positive: {tw}");
        assert!((th - 48.0).abs() < 1e-4, "two lines at 20*1.2 = 48.0, got {th}");

        let rich_node = Rona::new(
            RonaKind::Text,
            "RichLabel",
            RonaBody::Text(TextDoc {
                spans: vec![TextSpan {
                    text: Bindable::Static("Rona Engine".into()),
                    font_size: Some(24.0),
                    ..Default::default()
                }],
                font_size: 16.0,
                line_height: 1.25,
                align: TextAlign::Left,
                ..Default::default()
            }),
        )
        .with_placement(crate::RonaPlacement {
            width: Some(120.0),
            ..Default::default()
        });
        let (rw, rh) = node_layout_size(&rich_node);
        assert!((rw - 120.0).abs() < 1e-4, "wrapped TextDoc width={rw}");
        assert!(rh >= 30.0, "wrapped TextDoc height={rh}");
    }

    #[test]
    fn test_mat2d_decompose_preserves_skew_y_and_x_flip() {
        // Pure skew_y roundtrip
        let m_skew = Mat2D::from_trs(12.0, -8.0, 0.0, 0.0, 15.0, 1.5, 2.0);
        let (tx, ty, sx, sy, rot, skx, sky) = m_skew.decompose();
        assert!((tx - 12.0).abs() < 1e-4);
        assert!((ty - (-8.0)).abs() < 1e-4);
        assert!((sx - 1.5).abs() < 1e-4);
        assert!((sy - 2.0).abs() < 1e-4);
        assert!(rot.abs() < 1e-4, "expected rot=0, got {rot}");
        assert!(skx.abs() < 1e-4, "expected skew_x=0, got {skx}");
        assert!((sky - 15.0).abs() < 1e-3, "expected skew_y=15, got {sky}");

        // Horizontal flip (scale_x = -1.0) without spurious 180-degree rotation
        let m_flip = Mat2D::from_trs(5.0, 7.0, 0.0, 0.0, 0.0, -1.0, 1.0);
        let (tx, ty, sx, sy, rot, skx, sky) = m_flip.decompose();
        assert!((tx - 5.0).abs() < 1e-4);
        assert!((ty - 7.0).abs() < 1e-4);
        assert!((sx - (-1.0)).abs() < 1e-4, "expected scale_x=-1, got {sx}");
        assert!((sy - 1.0).abs() < 1e-4, "expected scale_y=1, got {sy}");
        assert!(rot.abs() < 1e-4, "expected no 180Â° rotation, got {rot}");
        assert!(skx.abs() < 1e-4);
        assert!(sky.abs() < 1e-4);

        // Combined x-flip and skew_y
        let m_both = Mat2D::from_trs(0.0, 0.0, 0.0, 0.0, 20.0, -1.0, 1.0);
        let (_, _, sx, sy, rot, skx, sky) = m_both.decompose();
        assert!((sx - (-1.0)).abs() < 1e-4, "expected scale_x=-1, got {sx}");
        assert!((sy - 1.0).abs() < 1e-4);
        assert!(rot.abs() < 1e-4, "expected rot=0, got {rot}");
        assert!(skx.abs() < 1e-4);
        assert!((sky - 20.0).abs() < 1e-3, "expected skew_y=20, got {sky}");
    }

    #[test]
    fn test_mask_blur_keyframe_animates_to_zero() {
        use crate::{AnimProp, MaskKind, MaskSpec};

        let mask_node = Rona::new(
            RonaKind::Element,
            "AnimatedMask",
            RonaBody::Circle {
                radius: 50.0,
                fill: Some(Bindable::Static(Paint::Solid("#ffffffff".into()))),
                stroke: None,
            },
        )
        .with_timing(RonaTiming {
            start: 0.0,
            duration: Some(2.0),
            ..Default::default()
        })
        .with_anim(
            RonaAnimation::new().with_keyframes([
                Keyframe::at(0.0).with_f32(AnimProp::Blur, 20.0),
                Keyframe::at(1.0).with_f32(AnimProp::Blur, 0.0),
            ]),
        );
        let mask_id = mask_node.id;

        let mut target_style = RonaStyle::default();
        target_style.masks.push(MaskSpec {
            mask_node_id: Some(mask_id),
            kind: MaskKind::Alpha,
            mode: MaskCombineMode::Add,
            feather: 12.0,
            keep_mask_visible: false,
        });

        let target = Rona::new(
            RonaKind::Element,
            "MaskedTarget",
            RonaBody::Rect {
                width: 200.0,
                height: 200.0,
                corner_radius: [0.0; 4],
                fill: Some(Bindable::Static(Paint::Solid("#ff0055ff".into()))),
                stroke: None,
            },
        )
        .with_timing(RonaTiming {
            start: 0.0,
            duration: Some(2.0),
            ..Default::default()
        })
        .with_style(target_style);

        let root = Rona::new(RonaKind::Project, "MaskBlurProject", RonaBody::Empty)
            .with_timing(RonaTiming {
                start: 0.0,
                duration: Some(2.0),
                ..Default::default()
            })
            .with_child(mask_node)
            .with_child(target);

        let plan_start = evaluate_rona(&root, 0.0, &HashMap::new());
        let item_start = plan_start
            .items
            .iter()
            .find(|i| i.name == "MaskedTarget")
            .unwrap();
        assert_eq!(item_start.masks.len(), 1);
        assert!((item_start.masks[0].feather - 20.0).abs() < 1e-4);

        let plan_end = evaluate_rona(&root, 1.0, &HashMap::new());
        let item_end = plan_end
            .items
            .iter()
            .find(|i| i.name == "MaskedTarget")
            .unwrap();
        assert_eq!(item_end.masks.len(), 1);
        assert!(
            item_end.masks[0].feather.abs() < 1e-4,
            "expected animated blur feather=0.0, got {}",
            item_end.masks[0].feather
        );
    }

    #[test]
    fn test_clone_with_new_ids_remaps_masks_and_transitions() {
        use crate::{MaskKind, MaskSpec};

        let clip_a = Rona::new(
            RonaKind::Clip,
            "ClipA",
            RonaBody::Rect {
                width: 100.0,
                height: 100.0,
                corner_radius: [0.0; 4],
                fill: None,
                stroke: None,
            },
        );
        let clip_b = Rona::new(
            RonaKind::Clip,
            "ClipB",
            RonaBody::Rect {
                width: 100.0,
                height: 100.0,
                corner_radius: [0.0; 4],
                fill: None,
                stroke: None,
            },
        );
        let mask_node = Rona::new(
            RonaKind::Element,
            "MaskNode",
            RonaBody::Circle {
                radius: 40.0,
                fill: None,
                stroke: None,
            },
        );

        let orig_a_id = clip_a.id;
        let orig_b_id = clip_b.id;
        let orig_mask_id = mask_node.id;

        let mut masked_style = RonaStyle::default();
        masked_style.masks.push(MaskSpec {
            mask_node_id: Some(orig_mask_id),
            kind: MaskKind::Alpha,
            mode: MaskCombineMode::Add,
            feather: 4.0,
            keep_mask_visible: false,
        });
        let masked_layer = Rona::new(RonaKind::Layer, "MaskedLayer", RonaBody::Empty)
            .with_style(masked_style);

        let transition = Rona::new(
            RonaKind::Transition,
            "Crossfade",
            RonaBody::Transition {
                kind: TransitionKind::Crossfade,
                duration: 0.5,
                direction_deg: 0.0,
                easing: EasingKind::Linear,
                target_a: Some(orig_a_id),
                target_b: Some(orig_b_id),
                custom_wgsl: None,
                uniforms: HashMap::new(),
            },
        );

        let root = Rona::new(RonaKind::Project, "Timeline", RonaBody::Empty)
            .with_child(clip_a)
            .with_child(clip_b)
            .with_child(mask_node)
            .with_child(masked_layer)
            .with_child(transition);

        let cloned = root.clone_with_new_ids();
        assert_ne!(cloned.id, root.id);

        let cloned_a = cloned.children.iter().find(|c| c.name == "ClipA").unwrap();
        let cloned_b = cloned.children.iter().find(|c| c.name == "ClipB").unwrap();
        let cloned_mask = cloned.children.iter().find(|c| c.name == "MaskNode").unwrap();
        let cloned_masked = cloned
            .children
            .iter()
            .find(|c| c.name == "MaskedLayer")
            .unwrap();
        let cloned_tr = cloned
            .children
            .iter()
            .find(|c| c.name == "Crossfade")
            .unwrap();

        assert_ne!(cloned_a.id, orig_a_id);
        assert_ne!(cloned_b.id, orig_b_id);
        assert_ne!(cloned_mask.id, orig_mask_id);

        assert_eq!(cloned_masked.style.masks[0].mask_node_id, Some(cloned_mask.id));

        match &cloned_tr.body {
            RonaBody::Transition {
                target_a, target_b, ..
            } => {
                assert_eq!(*target_a, Some(cloned_a.id));
                assert_eq!(*target_b, Some(cloned_b.id));
            }
            other => panic!("expected Transition, got {other:?}"),
        }
    }

    #[test]
    fn test_text_doc_karaoke_span_timing_and_active_progress() {
        let doc = TextDoc {
            spans: vec![
                TextSpan {
                    text: Bindable::Static("Halo ".into()),
                    timing: Some(SpanTiming {
                        start_sec: 0.0,
                        end_sec: 1.0,
                    }),
                    active_style: Some(SpanActiveStyle {
                        fill: Some(Paint::Solid("#FFE600".into())),
                        highlight: Some(Paint::Solid("#FF0055FF".into())),
                        scale: Some(1.2),
                        ..Default::default()
                    }),
                    ..Default::default()
                },
                TextSpan {
                    text: Bindable::Static("Rona".into()),
                    timing: Some(SpanTiming {
                        start_sec: 1.0,
                        end_sec: 2.0,
                    }),
                    active_style: Some(SpanActiveStyle {
                        fill: Some(Paint::Solid("#00FFAA".into())),
                        highlight: None,
                        scale: Some(1.15),
                        ..Default::default()
                    }),
                    ..Default::default()
                },
            ],
            fill: Paint::Solid("#FFFFFF".into()),
            ..Default::default()
        };

        let node = Rona::new(RonaKind::Clip, "Karaoke", RonaBody::Text(doc)).with_timing(
            RonaTiming {
                start: 0.0,
                duration: Some(3.0),
                ..Default::default()
            },
        );

        // At t = 0.04 (halfway through 0.08s ease-in ramp): active_progress = 0.5
        let plan_ramp = evaluate_rona(&node, 0.04, &HashMap::new());
        if let ResolvedNodeBody::Text(ref resolved) = plan_ramp.items[0].body {
            assert!((resolved.spans[0].active_progress - 0.5).abs() < 1e-4);
            assert!((resolved.spans[0].scale - 1.1).abs() < 1e-4);
            assert!(resolved.spans[0].highlight.is_some());
            assert_eq!(resolved.spans[1].active_progress, 0.0);
            assert_eq!(resolved.spans[1].scale, 1.0);
        } else {
            panic!("expected Text");
        }

        // At t = 0.5 (peak of span 0): active_progress = 1.0, full active fill & scale
        let plan_peak = evaluate_rona(&node, 0.5, &HashMap::new());
        if let ResolvedNodeBody::Text(ref resolved) = plan_peak.items[0].body {
            assert!((resolved.spans[0].active_progress - 1.0).abs() < 1e-4);
            assert_eq!(resolved.spans[0].fill, Paint::Solid("#FFE600".into()));
            assert_eq!(
                resolved.spans[0].highlight,
                Some(Paint::Solid("#FF0055FF".into()))
            );
            assert!((resolved.spans[0].scale - 1.2).abs() < 1e-4);
        } else {
            panic!("expected Text");
        }

        // At t = 1.5 (peak of span 1): span 0 inactive, span 1 active
        let plan_second = evaluate_rona(&node, 1.5, &HashMap::new());
        if let ResolvedNodeBody::Text(ref resolved) = plan_second.items[0].body {
            assert_eq!(resolved.spans[0].active_progress, 0.0);
            assert_eq!(resolved.spans[0].fill, Paint::Solid("#FFFFFF".into()));
            assert_eq!(resolved.spans[0].highlight, None);
            assert!((resolved.spans[1].active_progress - 1.0).abs() < 1e-4);
            assert_eq!(resolved.spans[1].fill, Paint::Solid("#00FFAA".into()));
            assert!((resolved.spans[1].scale - 1.15).abs() < 1e-4);
        } else {
            panic!("expected Text");
        }
    }

    #[test]
    fn test_interpolate_template_expressions() {
        let mut inputs = HashMap::new();
        inputs.insert("nama".into(), Value::String("Budi Santoso".into()));
        inputs.insert("peran".into(), Value::String("pembicara utama".into()));
        inputs.insert("kode".into(), Value::String("RONA-2026".into()));
        inputs.insert("tahun".into(), serde_json::json!(2026));
        inputs.insert("aktif".into(), serde_json::json!(true));

        assert_eq!(
            interpolate_template("Halo {{nama}}, {{upper(peran)}}!", &inputs),
            "Halo Budi Santoso, PEMBICARA UTAMA!"
        );
        assert_eq!(
            interpolate_template("{{lower(kode)}} - {{title(peran)}} ({{tahun}}/{{aktif}})", &inputs),
            "rona-2026 - Pembicara Utama (2026/true)"
        );
        assert_eq!(
            interpolate_template("Tetap {{tidak_ada}} utuh", &inputs),
            "Tetap {{tidak_ada}} utuh"
        );
    }

    #[test]
    fn test_rich_text_input_markup_expansion() {
        let mut root = Rona::new(
            RonaKind::Element,
            "RichCard",
            RonaBody::Text(TextDoc {
                spans: vec![TextSpan {
                    text: crate::Bindable::input("headline", "Default".to_string()),
                    ..Default::default()
                }],
                ..Default::default()
            }),
        );
        root.inputs.push(InputDef {
            key: "headline".to_string(),
            label: "Judul".to_string(),
            kind: InputKind::RichText {
                features: crate::style::RichTextFeatures {
                    bold: true,
                    italic: true,
                    underline: false,
                    strikethrough: false,
                    highlight: true,
                    list: true,
                    color: true,
                },
            },
            default_value: serde_json::json!("Promo **Besar**"),
            group: None,
            description: None,
        });
        let mut overrides = HashMap::new();
        let spans_val = vec![
            TextSpan::plain("â€¢ Diskon "),
            TextSpan {
                text: crate::Bindable::Static("50%".to_string()),
                font_weight: Some(700),
                ..Default::default()
            },
            TextSpan {
                text: crate::Bindable::Static("hari ini".to_string()),
                highlight: Some("#F59E0B55".to_string()),
                ..Default::default()
            },
            TextSpan {
                text: crate::Bindable::Static("Gratis".to_string()),
                fill: Some(crate::Bindable::Static(Paint::Solid("#FF0000".to_string()))),
                ..Default::default()
            },
        ];
        overrides.insert(
            "headline".to_string(),
            serde_json::to_value(&spans_val).unwrap(),
        );
        let plan = evaluate_rona(&root, 0.0, &overrides);
        let ResolvedNodeBody::Text(doc) = &plan.items[0].body else {
            panic!("Expected Text body");
        };
        assert!(doc.spans.iter().any(|s| s.text.contains("â€¢ Diskon ")));
        assert!(doc.spans.iter().any(|s| s.text == "50%" && s.font_weight >= 700));
        assert!(doc.spans.iter().any(|s| s.text == "hari ini" && s.highlight.is_some()));
        assert!(doc.spans.iter().any(|s| s.text == "Gratis" && s.fill == Paint::Solid("#FF0000".to_string())));
    }

    #[test]
    fn test_visible_boolean_binding() {
        let badge = Rona::new(
            RonaKind::Element,
            "Badge",
            RonaBody::Rect {
                width: 120.0,
                height: 40.0,
                corner_radius: [8.0; 4],
                fill: Some(Bindable::Static(Paint::Solid("#FFAA00".into()))),
                stroke: None,
            },
        )
        .with_binding("visible", "show_badge");

        let root = Rona::new(RonaKind::Template, "Card", RonaBody::Empty)
            .with_input(InputDef {
                key: "show_badge".into(),
                label: "Tampilkan Badge".into(),
                kind: InputKind::Boolean,
                default_value: Value::Bool(true),
                group: None,
                description: None,
            })
            .with_child(badge);

        // Default true -> badge rendered
        let plan_shown = evaluate_rona(&root, 0.0, &HashMap::new());
        assert!(plan_shown.items.iter().any(|i| i.name == "Badge"));

        // Override false -> badge hidden
        let mut hide_inputs = HashMap::new();
        hide_inputs.insert("show_badge".into(), Value::Bool(false));
        let plan_hidden = evaluate_rona(&root, 0.0, &hide_inputs);
        assert!(!plan_hidden.items.iter().any(|i| i.name == "Badge"));
    }

    #[test]
    fn test_evaluate_batch_templates() {
        let name_node = Rona::new(
            RonaKind::Text,
            "RecipientName",
            RonaBody::Text(TextDoc::plain("{{title(nama)}} - {{upper(peran)}}")),
        );
        let root = Rona::new(RonaKind::Template, "Sertifikat", RonaBody::Empty)
            .with_child(name_node);

        let rows: Vec<HashMap<String, Value>> = vec![
            HashMap::from([
                ("nama".into(), Value::String("ani wijaya".into())),
                ("peran".into(), Value::String("peserta".into())),
            ]),
            HashMap::from([
                ("nama".into(), Value::String("budi hartono".into())),
                ("peran".into(), Value::String("narasumber".into())),
            ]),
            HashMap::from([
                ("nama".into(), Value::String("citra dewi".into())),
                ("peran".into(), Value::String("panitia".into())),
            ]),
        ];

        let plans = evaluate_batch(&root, 0.0, &rows);
        assert_eq!(plans.len(), 3);

        let expected = [
            "Ani Wijaya - PESERTA",
            "Budi Hartono - NARASUMBER",
            "Citra Dewi - PANITIA",
        ];
        for (plan, exp) in plans.iter().zip(expected.iter()) {
            let item = plan
                .items
                .iter()
                .find(|i| i.name == "RecipientName")
                .expect("RecipientName should exist");
            match &item.body {
                ResolvedNodeBody::Text(doc) => assert_eq!(doc.plain_text(), *exp),
                other => panic!("expected Text, got {other:?}"),
            }
        }
    }

    #[test]
    fn test_text_overflow_shrink_to_fit_via_placement_width() {
        let shrink_node = Rona::new(
            RonaKind::Text,
            "Title",
            RonaBody::Text(crate::TextDoc {
                spans: vec![crate::TextSpan::plain(
                    "Judul Sangat Panjang Untuk Template Forma",
                )],
                font_size: 64.0,
                line_height: 1.2,
                overflow: TextOverflow::ShrinkToFit,
                ..Default::default()
            }),
        )
        .with_placement(crate::RonaPlacement {
            width: Some(240.0),
            ..Default::default()
        });
        let (sw, sh) = node_layout_size(&shrink_node);
        assert!((sw - 240.0).abs() < 1e-4, "shrink width={sw}");
        assert!(sh < 64.0 * 1.2, "shrink height should scale down, got {sh}");
    }

    #[test]
    fn test_image_asset_input_uuid_resolution() {
        let chosen_id = Uuid::new_v4();
        let img = Rona::new(
            RonaKind::Layer,
            "PhotoSlot",
            RonaBody::Image {
                asset_id: None,
                src: crate::Bindable::input("photo", String::new()),
                width: 400.0,
                height: 300.0,
                fit: MediaFit::Cover,
                focal_point: [0.5, 0.5],
                corner_radius: [0.0; 4],
            },
        );
        let root = Rona::new(RonaKind::Page, "Page", RonaBody::Empty).with_child(img);
        let mut inputs = HashMap::new();
        inputs.insert("photo".to_string(), Value::String(chosen_id.to_string()));
        let plan = evaluate_rona(&root, 0.0, &inputs);
        let item = plan
            .items
            .iter()
            .find(|i| i.name == "PhotoSlot")
            .expect("PhotoSlot should exist");
        match &item.body {
            ResolvedNodeBody::Image { asset_id, src, .. } => {
                assert_eq!(*asset_id, Some(chosen_id));
                assert_eq!(src, &chosen_id.to_string());
            }
            other => panic!("expected Image, got {other:?}"),
        }
    }

    #[test]
    fn test_rich_text_markup_in_template_placeholder_and_static_doc() {
        let node = Rona::new(
            RonaKind::Text,
            "RichTitle",
            RonaBody::Text(crate::TextDoc {
                spans: vec![crate::TextSpan::plain(
                    r##"Halo {{bold("Dunia")}} {{text_color("Rona", "#f5b33d")}} 2 * 3 = 6"##,
                )],
                font_size: 48.0,
                font_weight: 400,
                ..Default::default()
            }),
        );
        let page = Rona::new(RonaKind::Page, "Page", RonaBody::Empty).with_child(node);
        let plan = evaluate_rona(&page, 0.0, &HashMap::new());
        let item = plan
            .items
            .iter()
            .find(|i| i.name == "RichTitle")
            .expect("RichTitle should exist");
        match &item.body {
            ResolvedNodeBody::Text(doc) => {
                assert_eq!(doc.plain_text(), "Halo Dunia Rona 2 * 3 = 6");
                assert!(doc.spans.iter().any(|s| s.text == "Dunia" && s.font_weight >= 700));
                assert!(doc
                    .spans
                    .iter()
                    .any(|s| s.text == "Rona" && s.fill.primary_hex().eq_ignore_ascii_case("#f5b33d")));
                assert!(doc.spans.iter().any(|s| s.text.contains("2 * 3 = 6") && !s.italic));
            }
            other => panic!("expected Text, got {other:?}"),
        }
    }

    #[test]
    fn test_rich_text_unclosed_delimiters_and_plain_text_input() {
        let base = crate::TextSpan::plain("");
        let all = crate::style::RichTextFeatures::default();

        // Unclosed `*` & `**` & `[color=...]` must render literally (never swallowed)
        let s1 = crate::parse_rich_text_markup("Harga *100k dan 2 * 3 = 6", &base, &all);
        let joined1: String = s1.iter().map(|sp| sp.text.fallback().as_str()).collect();
        assert_eq!(joined1, "Harga *100k dan 2 * 3 = 6");
        assert!(s1.iter().all(|sp| !sp.italic));

        let s2 = crate::parse_rich_text_markup("Promo **tanpa tutup dan [color=#FFF]teks", &base, &all);
        let joined2: String = s2.iter().map(|sp| sp.text.fallback().as_str()).collect();
        assert_eq!(joined2, "Promo **tanpa tutup dan [color=#FFF]teks");
        assert!(s2.iter().all(|sp| sp.font_weight.is_none()));

        // Paired `*italic*` and escaped `\*`
        let s3 = crate::parse_rich_text_markup("Halo *miring* dan \\*bintang\\*", &base, &all);
        assert!(s3.iter().any(|sp| sp.text.fallback() == "miring" && sp.italic));
        assert!(s3.iter().any(|sp| sp.text.fallback().contains("*bintang*") && !sp.italic));

        // InputKind::Text must NOT parse rich text markup even if value contains **bold**
        let node = Rona::new(
            RonaKind::Text,
            "PlainTitle",
            RonaBody::Text(crate::TextDoc {
                spans: vec![crate::TextSpan::plain("{{title}}")],
                font_size: 40.0,
                font_weight: 400,
                ..Default::default()
            }),
        );
        let page = Rona::new(RonaKind::Page, "Page", RonaBody::Empty).with_child(node);
        let extra_defs = vec![InputDef {
            key: "title".to_string(),
            label: "Judul".to_string(),
            kind: InputKind::Text,
            default_value: Value::String("**Tetap Mentah** *bintang*".to_string()),
            group: None,
            description: None,
        }];
        let mut inputs = HashMap::new();
        inputs.insert("title".to_string(), Value::String("**Tetap Mentah** *bintang*".to_string()));
        let plan = evaluate_rona_with_input_defs(&page, 0.0, &inputs, &extra_defs);
        let plain_item = plan.items.iter().find(|i| i.name == "PlainTitle").unwrap();
        let ResolvedNodeBody::Text(doc) = &plain_item.body else {
            panic!("Expected Text body");
        };
        assert_eq!(doc.plain_text(), "**Tetap Mentah** *bintang*");
        assert!(doc.spans.iter().all(|s| !s.italic && s.font_weight < 700));
    }

    #[test]
    fn test_repeat_spec_and_bindable_background() {
        let rep_group = Rona::new(RonaKind::Group, "Rows", RonaBody::Empty)
            .with_repeat(crate::RepeatSpec {
                input_key: "items".into(),
                limit: 3,
                step_x: 0.0,
                step_y: 100.0,
                ..Default::default()
            })
            .with_child(Rona::new(
                RonaKind::Text,
                "RowLabel",
                RonaBody::Text(crate::TextDoc {
                    spans: vec![crate::TextSpan::plain("{{item.name}}")],
                    ..Default::default()
                }),
            ));

        let page = Rona::new(RonaKind::Page, "Page", RonaBody::Empty)
            .with_canvas(crate::CanvasSpec {
                width: 1080,
                height: 1350,
                fps: 30,
                background: Some(CanvasBackground::solid("#161616")),
            })
            .with_child(rep_group);

        let mut inputs = HashMap::new();
        inputs.insert("background".into(), Value::String("#222328".into()));
        inputs.insert(
            "items".into(),
            serde_json::json!([
                { "name": "Produk A" },
                { "name": "Produk B" }
            ]),
        );

        let plan = evaluate_rona(&page, 0.0, &inputs);
        match plan.background {
            Some(ResolvedCanvasBackground::Paint(Paint::Solid(ref hex))) => {
                assert_eq!(hex, "#222328");
            }
            other => panic!("expected solid #222328 background, got {other:?}"),
        }
        let rows: Vec<_> = plan.items.iter().filter(|i| i.name == "RowLabel").collect();
        assert_eq!(rows.len(), 2);
        assert!((rows[1].world_y - rows[0].world_y - 100.0).abs() < 1e-4);
    }
    #[test]
    fn expand_text_span_templates_upper_and_concat_preserve_rich_input_spans() {
        let mut inputs = HashMap::new();
        let mut s1 = crate::TextSpan::plain("halo ");
        s1.fill = Some(crate::Bindable::Static(crate::Paint::Solid("#EF4444".into())));
        let mut s2 = crate::TextSpan::plain("dunia");
        s2.font_weight = Some(700);
        inputs.insert("title".to_string(), serde_json::to_value(vec![s1, s2]).unwrap());

        let base = crate::TextSpan::plain("{{upper(title)}}");
        let expanded = expand_text_span_templates(&base, &inputs);
        assert_eq!(expanded.len(), 2);
        assert_eq!(expanded[0].text.resolve(&inputs), "HALO ");
        assert_eq!(
            expanded[0].fill,
            Some(crate::Bindable::Static(crate::Paint::Solid("#EF4444".into())))
        );
        assert_eq!(expanded[1].text.resolve(&inputs), "DUNIA");
        assert_eq!(expanded[1].font_weight, Some(700));

        // Plain-string interpolation must never leak raw JSON
        let plain = interpolate_template("Judul: {{upper(title)}}", &inputs);
        assert_eq!(plain, "Judul: HALO DUNIA");

        // Concatenation with rich spans preserves both sides
        let concat_base = crate::TextSpan::plain("{{bold(\"Hi \") + upper(title) + \"!\"}}");
        let concat_exp = expand_text_span_templates(&concat_base, &inputs);
        let full: String = concat_exp.iter().map(|s| s.text.resolve(&inputs)).collect();
        assert_eq!(full, "Hi HALO DUNIA!");
        assert_eq!(concat_exp[0].font_weight, Some(700));
        assert_eq!(
            concat_exp[1].fill,
            Some(crate::Bindable::Static(crate::Paint::Solid("#EF4444".into())))
        );
    }


    #[test]
    fn text_transform_title_case_respects_id_en_minor_words_and_spans() {
        use crate::TextTransform;
        assert_eq!(
            TextTransform::TitleCase.apply("cara belajar rust dan gpu di rumah"),
            "Cara Belajar Rust dan Gpu di Rumah"
        );
        assert_eq!(
            TextTransform::TitleCase.apply("di balik layar: rahasia dari editor"),
            "Di Balik Layar: Rahasia dari Editor"
        );
        assert_eq!(
            TextTransform::TitleCase.apply("the lord of the rings"),
            "The Lord of the Rings"
        );
        assert_eq!(
            TextTransform::Capitalize.apply("belajar rust dan gpu"),
            "Belajar Rust Dan Gpu"
        );
        assert_eq!(
            TextTransform::SentenceCase.apply("halo dunia. ini RONA! keren?"),
            "Halo dunia. Ini rona! Keren?"
        );
        assert_eq!(
            TextTransform::ToggleCase.apply("Rona AI"),
            "rONA ai"
        );

        // Multi-span karaoke subtitle context preservation
        let mut spans = vec![
            "belajar".to_string(),
            " ".to_string(),
            "rust".to_string(),
            " ".to_string(),
            "dan".to_string(),
            " ".to_string(),
            "gpu".to_string(),
        ];
        TextTransform::TitleCase.apply_spans(&mut spans);
        assert_eq!(spans.concat(), "Belajar Rust dan Gpu");
    }


    #[test]
    fn hierarchical_audio_bus_and_video_soundtrack_mix_plan() {
        let mut bus = Rona::group("MasterBus")
            .with_timing(RonaTiming {
                start: 0.0,
                duration: Some(10.0),
            })
            .with_audio(crate::RonaAudio {
                muted: false,
                volume: 0.5,
                fade_in: 2.0,
                fade_out: 0.0,
                pan: -0.25,
                eq: crate::AudioEq {
                    gain_db: 3.0,
                    low_db: 2.0,
                    mid_db: 0.0,
                    high_db: -1.0,
                },
            });

        let mut voice = Rona::from_body(
            "Narator",
            RonaBody::Audio {
                asset_id: None,
                src: Bindable::Static("voice.wav".into()),
                in_point: 1.0,
                speed: 1.0,
                loop_media: false,
            },
        );
        voice.audio.volume = 0.8;
        voice.audio.pan = 0.5;
        voice.audio.eq.low_db = 1.5;

        let mut vid = Rona::from_body(
            "Broll",
            RonaBody::Video {
                asset_id: None,
                src: Bindable::Static("broll.mp4".into()),
                width: 1920.0,
                height: 1080.0,
                fit: MediaFit::Cover,
                in_point: 0.0,
                speed: 1.0,
                reversed: true,
                loop_media: false,
                freeze_frame: None,
            },
        );
        vid.audio.volume = 0.6;

        let frozen_vid = Rona::from_body(
            "StillFrame",
            RonaBody::Video {
                asset_id: None,
                src: Bindable::Static("still.mp4".into()),
                width: 1920.0,
                height: 1080.0,
                fit: MediaFit::Cover,
                in_point: 0.0,
                speed: 1.0,
                reversed: false,
                loop_media: false,
                freeze_frame: Some(2.5),
            },
        );

        bus.children.push(voice);
        bus.children.push(vid);
        bus.children.push(frozen_vid);

        let root = Rona::canvas_root("MixDoc", 1920, 1080, 30).with_child(bus);
        // At t = 1.0s: bus fade_in = 1.0/2.0 = 0.5, so bus effective gain = 0.5 * 0.5 = 0.25
        let plan = evaluate_rona(&root, 1.0, &HashMap::new());
        // Only voice + active video emit audio_items (frozen_vid does not!)
        assert_eq!(plan.audio_items.len(), 2);

        let voice_mix = plan.audio_items.iter().find(|a| a.name == "Narator").unwrap();
        assert!(!voice_mix.from_video);
        assert!((voice_mix.volume - 0.25 * 0.8).abs() < 1e-5);
        assert!((voice_mix.pan - 0.25).abs() < 1e-5); // -0.25 + 0.5
        assert!((voice_mix.eq.gain_db - 3.0).abs() < 1e-5);
        assert!((voice_mix.eq.low_db - 3.5).abs() < 1e-5); // 2.0 + 1.5

        let vid_mix = plan.audio_items.iter().find(|a| a.name == "Broll").unwrap();
        assert!(vid_mix.from_video);
        assert!(vid_mix.reversed);
        assert!((vid_mix.volume - 0.25 * 0.6).abs() < 1e-5);
    }

    #[test]
    fn layout_justify_wrap_repeat_grid_and_height_ratio() {
        let make_chip = |name: &str, w: f32, h: f32| {
            Rona::from_body(
                name,
                RonaBody::Rect {
                    width: w,
                    height: h,
                    corner_radius: [0.0; 4],
                    fill: None,
                    stroke: None,
                },
            )
        };

        // 1. SpaceBetween row inside 300px wide container with two 50px chips -> centers at -125 and +125
        let nav = Rona::group("Nav")
            .with_placement(RonaPlacement {
                width: Some(300.0),
                height: Some(40.0),
                ..Default::default()
            })
            .with_layout(
                LayoutSpec::row(0.0)
                    .with_justify(LayoutJustify::SpaceBetween)
                    .with_align(LayoutAlign::Center),
            )
            .with_child(make_chip("Left", 50.0, 20.0))
            .with_child(make_chip("Right", 50.0, 20.0));

        // 2. Flex-wrap row: max width 130px, three 50px chips with gap 10 -> line 1 has 2 chips, line 2 has 1 chip
        let wrapped = Rona::group("Wrapped")
            .with_placement(RonaPlacement {
                width: Some(130.0),
                ..Default::default()
            })
            .with_layout(LayoutSpec::row(10.0).with_wrap(true))
            .with_child(make_chip("W1", 50.0, 30.0))
            .with_child(make_chip("W2", 50.0, 30.0))
            .with_child(make_chip("W3", 50.0, 30.0));
        let (ww, wh) = node_layout_size(&wrapped);
        assert!((ww - 130.0).abs() < 1e-4);
        assert!((wh - 70.0).abs() < 1e-4); // 30 + 10 + 30

        // 3. Repeat grid (`columns: 2`) with primitive array `["Alpha", "Beta", "Gamma"]`
        let grid = Rona::group("BadgeGrid")
            .with_repeat(RepeatSpec::new("tags").with_step(120.0, 60.0).with_columns(2))
            .with_child(Rona::from_body(
                "BadgeText",
                RonaBody::Text(TextDoc {
                    spans: vec![TextSpan::plain("{{item_index0}}:{{item}}/{{item_count}}")],
                    ..Default::default()
                }),
            ));

        // 4. Symmetric width_ratio + height_ratio on Rect inside 1000x500 canvas
        let responsive_rect = Rona::from_body(
            "Responsive",
            RonaBody::Rect {
                width: 10.0,
                height: 10.0,
                corner_radius: [0.0; 4],
                fill: None,
                stroke: None,
            },
        )
        .with_placement(RonaPlacement {
            width_ratio: Some(0.4),
            height_ratio: Some(0.5),
            ..Default::default()
        });

        let root = Rona::canvas_root("Doc", 1000, 500, 30)
            .with_child(nav)
            .with_child(wrapped)
            .with_child(grid)
            .with_child(responsive_rect);

        let mut inputs = HashMap::new();
        inputs.insert("tags".into(), serde_json::json!(["Alpha", "Beta", "Gamma"]));

        let plan = evaluate_rona(&root, 0.0, &inputs);
        let left = plan.items.iter().find(|i| i.name == "Left").unwrap();
        let right = plan.items.iter().find(|i| i.name == "Right").unwrap();
        assert!((left.world_x - (-125.0)).abs() < 1e-4);
        assert!((right.world_x - 125.0).abs() < 1e-4);

        let badges: Vec<&RenderItem> = plan.items.iter().filter(|i| i.name == "BadgeText").collect();
        assert_eq!(badges.len(), 3);
        // (col, row): (0,0), (1,0), (0,1)
        assert!((badges[0].world_x - 0.0).abs() < 1e-4 && (badges[0].world_y - 0.0).abs() < 1e-4);
        assert!((badges[1].world_x - 120.0).abs() < 1e-4 && (badges[1].world_y - 0.0).abs() < 1e-4);
        assert!((badges[2].world_x - 0.0).abs() < 1e-4 && (badges[2].world_y - 60.0).abs() < 1e-4);
        if let ResolvedNodeBody::Text(ref doc) = badges[2].body {
            assert_eq!(doc.plain_text(), "2:Gamma/3");
        } else {
            panic!("expected Text");
        }

        let resp = plan.items.iter().find(|i| i.name == "Responsive").unwrap();
        if let ResolvedNodeBody::Rect { width, height, .. } = resp.body {
            assert!((width - 400.0).abs() < 1e-4);
            assert!((height - 250.0).abs() < 1e-4);
        } else {
            panic!("expected Rect");
        }
    }
