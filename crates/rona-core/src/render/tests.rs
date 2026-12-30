use std::collections::HashMap;

use serde_json::json;
use uuid::Uuid;

use crate::prelude::*;

#[test]
fn scene_background_is_just_a_node_and_serde_roundtrips() {
    let mut scene = Scene::new("Demo", 1080, 1920, 30);
    let mut bg = Node::new("Background", Content::shape(ShapeGeometry::Rect))
        .with_role("background")
        .with_frame(Frame::full().with_z(0));
    bg.style
        .set_primary_fill(Some(Bindable::Static(Paint::solid("#111118"))));

    let mut title = Node::new("Title", Content::Text(TextDoc::plain("Halo ${name}")))
        .with_frame(Frame::rect(100.0, 200.0, 600.0, 120.0).with_z(1));
    title
        .style
        .set_primary_fill(Some(Bindable::input("accent", Paint::solid("#FFFFFF"))));

    scene.root.children.push(bg);
    scene.root.children.push(title);

    let json = serde_json::to_string_pretty(&scene).expect("serialize scene");
    let decoded: Scene = serde_json::from_str(&json).expect("deserialize scene");
    assert_eq!(scene, decoded);

    // Pastikan Bindable::Static diserialisasi ringkas tanpa wrapper "type": "static"
    assert!(json.contains("#111118"));
    assert!(json.contains("\"$input\": \"accent\""));

    let mut inputs = HashMap::new();
    inputs.insert("name".into(), json!("Rona"));
    inputs.insert("accent".into(), json!("#FF3366"));

    let plan = evaluate_scene(&decoded, 0.0, &EvalContext::new().with_inputs(inputs));
    assert_eq!(plan.width, 1080);
    assert_eq!(plan.height, 1920);
    // Root + Background + Title = 3 items (termasuk container root untuk viewer/gizmo)
    assert_eq!(plan.items.len(), 3);

    let bg_item = plan.items.iter().find(|i| i.name == "Background").unwrap();
    assert_eq!(bg_item.local_bounds.width(), 1080.0);
    assert_eq!(bg_item.local_bounds.height(), 1920.0);

    let title_item = plan.items.iter().find(|i| i.name == "Title").unwrap();
    match &title_item.content {
        ResolvedContent::Text(doc) => {
            assert_eq!(doc.plain_text(), "Halo Rona");
            assert_eq!(doc.fill, Paint::solid("#FF3366"));
        }
        other => panic!("Expected Text, got {other:?}"),
    }
}

#[test]
fn per_property_tracks_have_independent_easing_and_looping() {
    let mut scene = Scene::new("Anim", 1000, 1000, 60);
    let mut box_node = Node::new("Box", Content::shape(ShapeGeometry::Rect))
        .with_frame(Frame::rect(0.0, 0.0, 100.0, 100.0))
        .with_timing(0.0, Some(10.0));

    // Track rotation berulang (Repeat) tiap 1 detik
    box_node.anim = Animation::new()
        .with_track(
            prop::TRANSFORM_ROTATION,
            Track::from_keyframes([
                TrackKeyframe::new(0.0, 0.0_f32),
                TrackKeyframe::new(1.0, 360.0_f32),
            ])
            .with_loop(LoopSpec {
                mode: LoopMode::Repeat,
                duration: Some(1.0),
                count: None,
                fit_to_duration: false,
            }),
        )
        // Track width tidak berulang (Clamp) dari 100 -> 300 dengan EaseOut
        .with_track(
            prop::FRAME_WIDTH,
            Track::from_keyframes([
                TrackKeyframe::new(0.0, 100.0_f32).with_easing(EasingKind::CubicBezier([0.0, 0.0, 0.58, 1.0])),
                TrackKeyframe::new(2.0, 300.0_f32),
            ]),
        )
        // Track opacity fade-out 1 detik sebelum akhir (from_end = true)
        .with_track(
            prop::STYLE_OPACITY,
            Track::from_keyframes([
                TrackKeyframe::new(1.0, 1.0_f32).with_from_end(true),
                TrackKeyframe::new(0.0, 0.0_f32).with_from_end(true),
            ]),
        );

    scene.root.children.push(box_node);

    // Pada t = 2.5s: rotation di tengah siklus ke-3 (180 deg), width sudah clamp di 300, opacity masih 1.0
    let plan = evaluate_scene_simple(&scene, 2.5);
    let item = plan.items.iter().find(|i| i.name == "Box").unwrap();
    assert!((item.local_bounds.width() - 300.0).abs() < 1e-3);
    assert!((item.anim.get_f32(prop::TRANSFORM_ROTATION).unwrap() - 180.0).abs() < 1e-3);
    assert!((item.opacity - 1.0).abs() < 1e-3);

    // Pada t = 9.5s (0.5s sebelum akhir): opacity harus 0.5
    let plan_end = evaluate_scene_simple(&scene, 9.5);
    let item_end = plan_end.items.iter().find(|i| i.name == "Box").unwrap();
    assert!((item_end.opacity - 0.5).abs() < 1e-3);
}

#[test]
fn hybrid_layout_flex_flow_and_absolute_badge() {
    let mut scene = Scene::new("Layout", 1000, 400, 30);
    let mut container = Node::empty("Row")
        .with_frame(Frame::rect(0.0, 0.0, 600.0, 200.0))
        .with_layout(Layout::row(20.0).with_padding(Edges::all(10.0)));

    let a = Node::new("A", Content::shape(ShapeGeometry::Rect))
        .with_frame(Frame::sized(100.0, 80.0).with_position(PositionMode::Flow));
    let b = Node::new("B", Content::shape(ShapeGeometry::Rect))
        .with_frame(Frame::sized(100.0, 80.0).with_position(PositionMode::Flow));
    // Badge keluar dari arus Flex (Absolute)
    let badge = Node::new("Badge", Content::shape(ShapeGeometry::Ellipse))
        .with_frame(Frame::rect(550.0, 5.0, 30.0, 30.0).with_position(PositionMode::Absolute));

    container.children = vec![a, b, badge];
    scene.root.children.push(container);

    let plan = evaluate_scene_simple(&scene, 0.0);
    let item_a = plan.items.iter().find(|i| i.name == "A").unwrap();
    let item_b = plan.items.iter().find(|i| i.name == "B").unwrap();
    let item_badge = plan.items.iter().find(|i| i.name == "Badge").unwrap();

    assert!((item_a.world_bounds.min_x - 10.0).abs() < 1e-3);
    assert!((item_b.world_bounds.min_x - 130.0).abs() < 1e-3); // 10 + 100 + 20
    assert!((item_badge.world_bounds.min_x - 550.0).abs() < 1e-3);
    assert!((item_badge.world_bounds.min_y - 5.0).abs() < 1e-3);
}

#[test]
fn effect_contract_handles_visual_base_vendor_and_audio_effects() {
    let mut scene = Scene::new("FX", 1920, 1080, 30);

    let mut video = Node::new(
        "Clip",
        Content::Video {
            asset_id: None,
            src: Bindable::Static("assets/clip.mp4".into()),
            fit: MediaFit::Cover,
            in_point: 0.0,
            speed: 1.0,
            reversed: false,
            loop_media: false,
            freeze_frame: None,
        },
    )
    .with_frame(Frame::full());

    // Visual effect (vendor:*) dengan animasi parameter "effect.radius"
    let mut blur = Node::new(
        "BlurFX",
        Content::Effect(
            EffectSpec::new("vendor:custom_blur")
                .with_param("radius", ParamValue::Float(8.0))
                .with_shader(ShaderSource::wgsl("// wgsl")),
        ),
    )
    .with_frame(Frame::rect(100.0, 100.0, 400.0, 300.0));
    blur.anim = Animation::new().with_track(
        prop::effect_param("radius"),
        Track::from_keyframes([
            TrackKeyframe::new(0.0, 4.0_f32),
            TrackKeyframe::new(2.0, 24.0_f32),
        ]),
    );

    // Audio effect (base:audio/eq) sebagai anak video
    let eq = Node::new(
        "EQ",
        Content::Effect(
            EffectSpec::new(base_id::EFFECT_AUDIO_EQ).with_param("low_db", ParamValue::Float(6.0)),
        ),
    );

    video.children = vec![blur, eq];
    scene.root.children.push(video);

    // Global adjustment layer di root tetap menjadi item ResolvedContent::Effect tersendiri
    let global_fx = Node::new(
        "GlobalVignette",
        Content::Effect(EffectSpec::new("base:vignette").with_param("strength", ParamValue::Float(0.5))),
    );
    scene.root.children.push(global_fx);

    let plan = evaluate_scene_simple(&scene, 1.0);
    // Per-layer visual effect menempel pada video item, tidak bocor sebagai efek global
    let video_item = plan.items.iter().find(|i| i.name == "Clip").unwrap();
    assert_eq!(video_item.effects.len(), 1);
    assert_eq!(video_item.effects[0].id, "vendor:custom_blur");
    assert_eq!(
        video_item.effects[0].params.get("radius").and_then(ParamValue::as_f32),
        Some(14.0)
    );
    assert!(plan.items.iter().all(|i| i.name != "BlurFX"));

    // Global adjustment layer tetap hadir di plan.items sebagai ResolvedContent::Effect
    let global_item = plan.items.iter().find(|i| i.name == "GlobalVignette").unwrap();
    match &global_item.content {
        ResolvedContent::Effect(eff) => {
            assert_eq!(eff.id, "base:vignette");
            assert_eq!(eff.params.get("strength").and_then(ParamValue::as_f32), Some(0.5));
        }
        other => panic!("Expected global Effect, got {other:?}"),
    }

    assert_eq!(plan.audio_items.len(), 1);
    assert_eq!(plan.audio_items[0].effects.len(), 1);
    assert_eq!(plan.audio_items[0].effects[0].id, base_id::EFFECT_AUDIO_EQ);
}

#[test]
fn stateless_script_runtime_injection_works_without_globals() {
    struct MockScript;
    impl ScriptRuntime for MockScript {
        fn engine_name(&self) -> &'static str {
            "mock"
        }

        fn run_eval(
            &self,
            _source: &str,
            scene: &mut Scene,
            ctx: &ScriptEvalContext,
        ) -> Result<ScriptRuntimeOutput, String> {
            let n = Node::new(
                "Spawned",
                Content::shape(ShapeGeometry::Rect),
            )
            .with_frame(Frame::rect(ctx.time as f32 * 100.0, 0.0, 50.0, 50.0));
            scene.root.children.push(n);
            Ok(ScriptRuntimeOutput {
                mutations_applied: 1,
                ..Default::default()
            })
        }
    }

    let mut scene = Scene::new("Scripted", 800, 600, 30);
    scene.root.script = Some("spawn();".into());

    let rt = MockScript;
    let plan = evaluate_scene(&scene, 2.0, &EvalContext::new().with_script_runtime(&rt));
    let spawned = plan.items.iter().find(|i| i.name == "Spawned").unwrap();
    assert!((spawned.world_bounds.min_x - 200.0).abs() < 1e-3);
    // Scene asli tidak termutasi
    assert!(scene.root.children.is_empty());
}

#[test]
fn hit_test_and_selection_bounds_work_for_gizmos() {
    let mut scene = Scene::new("Gizmo", 1000, 1000, 30);
    let a = Node::new("BoxA", Content::shape(ShapeGeometry::Rect))
        .with_frame(Frame::rect(100.0, 100.0, 200.0, 100.0).with_z(1));
    let b = Node::new("CircleB", Content::shape(ShapeGeometry::Ellipse))
        .with_frame(Frame::rect(250.0, 100.0, 100.0, 100.0).with_z(2));
    let id_a = a.id;
    let id_b = b.id;
    scene.root.children = vec![a, b];

    let plan = evaluate_scene_simple(&scene, 0.0);
    // Titik (300, 150) berada di tengah CircleB (z=2) di atas BoxA (z=1)
    assert_eq!(plan.hit_test(300.0, 150.0).map(|i| i.node_id), Some(id_b));
    // Titik (150, 150) hanya mengenai BoxA
    assert_eq!(plan.hit_test(150.0, 150.0).map(|i| i.node_id), Some(id_a));
    // Multi-select bounds mencakup [100..350, 100..200]
    let sel = plan.selection_bounds(&[id_a, id_b]).unwrap();
    assert!((sel.min_x - 100.0).abs() < 1e-3);
    assert!((sel.max_x - 350.0).abs() < 1e-3);
    assert!((sel.min_y - 100.0).abs() < 1e-3);
    assert!((sel.max_y - 200.0).abs() < 1e-3);
}

#[test]
fn package_zip_roundtrip_and_schema_version_is_1() {
    assert_eq!(CURRENT_SCHEMA_VERSION, 1);
    let mut scene = Scene::new("Pkg", 1080, 1080, 30);
    scene.root.children.push(
        Node::new("Rect", Content::shape(ShapeGeometry::Rect))
            .with_frame(Frame::rect(10.0, 20.0, 300.0, 400.0)),
    );
    let mut pkg = Package::from_scene(scene);
    pkg.assets
        .insert("assets/sample.bin".into(), vec![1, 2, 3, 4]);
    pkg.thumbnail_png = Some(vec![0x89, 0x50, 0x4E, 0x47]);

    let bytes = save_package_bytes(&pkg).expect("save zip");
    let loaded = load_package_bytes(&bytes).expect("load zip");
    assert_eq!(loaded.manifest.schema_version, 1);
    assert_eq!(loaded.scene, pkg.scene);
    assert_eq!(loaded.assets, pkg.assets);
    assert_eq!(loaded.thumbnail_png, pkg.thumbnail_png);
}

#[test]
fn validation_catches_core_invariants_and_determinism_has_no_nan() {
    let mut bad = Scene::new("Bad", 0, 1080, 30);
    let dup_id = Uuid::new_v4();
    let mut n1 = Node::new("N1", Content::Effect(EffectSpec::new("")));
    n1.id = dup_id;
    n1.timing.duration = Some(-1.0);
    n1.style.opacity = f32::NAN;
    n1.style.masks.push(MaskSpec {
        mask_node_id: Some(dup_id),
        kind: MaskKind::Alpha,
        mode: MaskCombineMode::Add,
        feather: 0.0,
        keep_mask_visible: false,
    });
    let mut n2 = Node::new("N2", Content::Transition(TransitionSpec::new("")));
    n2.id = dup_id;
    bad.root.children = vec![n1, n2];

    let issues = bad.validate();
    let codes: Vec<ValidationCode> = issues.iter().map(|i| i.code).collect();
    assert!(codes.contains(&ValidationCode::InvalidSceneSpec));
    assert!(codes.contains(&ValidationCode::DuplicateNodeId));
    assert!(codes.contains(&ValidationCode::NegativeDuration));
    assert!(codes.contains(&ValidationCode::NonFiniteFloat));
    assert!(codes.contains(&ValidationCode::SelfMaskReference));
    assert!(codes.contains(&ValidationCode::EmptyEffectId));
    assert!(codes.contains(&ValidationCode::EmptyTransitionId));
    assert!(!bad.is_valid());

    // Determinisme + zero NaN bahkan dengan input NaN
    let p1 = evaluate_scene_simple(&bad, 0.0);
    let p2 = evaluate_scene_simple(&bad, 0.0);
    assert_eq!(p1, p2);
    for item in &p1.items {
        assert!(item.opacity.is_finite());
        assert!(item.world_matrix.iter().all(|v| v.is_finite()));
    }
}

#[test]
fn ops_reparent_and_cycle_guard() {
    let mut scene = Scene::new("Ops", 1000, 1000, 30);
    let g1 = Node::empty("G1");
    let g2 = Node::empty("G2");
    let child = Node::new("Child", Content::shape(ShapeGeometry::Rect));
    let id_g1 = g1.id;
    let id_g2 = g2.id;
    let id_child = child.id;

    insert_node(&mut scene, None, None, g1);
    insert_node(&mut scene, Some(id_g1), None, g2);
    insert_node(&mut scene, Some(id_g2), None, child);

    // Tidak boleh memindahkan G1 ke dalam turunannya (G2)
    assert!(!move_node(&mut scene, id_g1, id_g2, None));
    // Memindahkan Child ke G1 harus berhasil
    assert!(move_node(&mut scene, id_child, id_g1, Some(0)));

    let parents = build_parent_index(&scene);
    assert_eq!(parents.get(&id_child), Some(&Some(id_g1)));
}

#[test]
fn clip_content_propagates_parent_mask_to_children_and_nested_grandchildren() {
    use crate::primitives::CornerSpec;
    use crate::style::{MaskCombineMode, MaskKind};

    let mut scene = Scene::new("ClipTest", 1280, 720, 30);
    // Pastikan root punya clip_content=true namun tidak menyuntikkan mask ke anak root.
    assert!(scene.root.style.clip_content);

    let mut parent = Node::new("Status Pill", Content::shape(ShapeGeometry::Rect))
        .with_frame(Frame::rect(100.0, 120.0, 300.0, 100.0));
    parent.style.clip_content = true;
    parent.style.corners = CornerSpec { radius: [24.0; 4], smoothing: 0.0 };
    let parent_id = parent.id;

    let mut mid = Node::new("Inner Card", Content::shape(ShapeGeometry::Ellipse))
        .with_frame(Frame::rect(20.0, 10.0, 160.0, 80.0));
    mid.style.clip_content = true;
    let mid_id = mid.id;

    let leaf = Node::new("Accent Orb", Content::shape(ShapeGeometry::Ellipse))
        .with_frame(Frame::rect(-40.0, -20.0, 200.0, 200.0));
    let leaf_id = leaf.id;

    mid.children.push(leaf);
    parent.children.push(mid);
    scene.root.children.push(parent);

    let plan = evaluate_scene(&scene, 0.0, &EvalContext::default());
    let parent_item = plan.items.iter().find(|it| it.node_id == parent_id).unwrap();
    let mid_item = plan.items.iter().find(|it| it.node_id == mid_id).unwrap();
    let leaf_item = plan.items.iter().find(|it| it.node_id == leaf_id).unwrap();

    // Parent langsung di bawah root tidak boleh dapat mask tambahan dari scene.root
    assert!(parent_item.masks.is_empty());

    // Child langsung mendapat 1 Alpha/Add mask dengan bentuk & sudut radius milik parent
    assert_eq!(mid_item.masks.len(), 1);
    assert_eq!(mid_item.masks[0].kind, MaskKind::Alpha);
    assert_eq!(mid_item.masks[0].mode, MaskCombineMode::Add);
    assert_eq!(mid_item.masks[0].item.style.corners, CornerSpec { radius: [24.0; 4], smoothing: 0.0 });
    assert_eq!(mid_item.masks[0].item.world_matrix, parent_item.world_matrix);

    // Grandchild mendapat 2 mask: parent (Add) + mid (Intersect)
    assert_eq!(leaf_item.masks.len(), 2);
    assert_eq!(leaf_item.masks[0].mode, MaskCombineMode::Add);
    assert_eq!(leaf_item.masks[1].mode, MaskCombineMode::Intersect);
    assert_eq!(
        leaf_item.masks[1].item.content,
        ResolvedContent::Shape(ResolvedShapeGeometry::Ellipse)
    );
}

#[test]
fn view_box_and_composition_precomp_evaluate_cleanly() {
    let mut sub = Scene::new("Logo Precomp", 200, 42, 30);
    sub.root.timing.duration = Some(2.0);
    let icon = Node::new(
        "Icon",
        Content::shape(ShapeGeometry::Path {
            d: Bindable::Static("M 0 0 L 42 0 L 42 42 L 0 42 Z".to_string()),
            view_box: Some([0.0, 0.0, 42.0, 42.0]),
            trim_start: 0.0,
            trim_end: 1.0,
            trim_offset: 0.0,
            fill_rule: FillRule::NonZero,
            network: None,
        }),
    )
    .with_frame(Frame::rect(0.0, 0.0, 42.0, 42.0))
    .with_timing(0.0, Some(2.0));
    sub.root.children.push(icon);

    let mut main = Scene::new("Main", 1920, 1080, 30);
    main.root.timing.duration = Some(10.0);
    let comp = Node::new(
        "Logo Evetry",
        Content::Composition {
            element_id: Some("base:element/evetry_logo".into()),
            scene: Some(Box::new(sub)),
            in_point: 0.0,
            speed: 1.0,
            loop_media: true,
            inputs: HashMap::new(),
        },
    )
    .with_frame(Frame::rect(100.0, 100.0, 400.0, 84.0))
    .with_timing(0.0, Some(10.0));
    let comp_id = comp.id;
    main.root.children.push(comp);

    // Evaluasi pada t = 2.5s (melewati durasi 2.0s → loop ke 0.5s)
    let plan = evaluate_scene(&main, 2.5, &EvalContext::default());
    let visual: Vec<_> = plan
        .items
        .iter()
        .filter(|it| !matches!(it.content, ResolvedContent::Empty))
        .collect();
    // Hanya 1 item visual Pre-Comp di main scene (anak internal tidak bocor ke tree utama)
    assert_eq!(visual.len(), 1);
    assert_eq!(visual[0].node_id, comp_id);
    match &visual[0].content {
        ResolvedContent::Composition {
            element_id,
            source_width,
            source_height,
            plan: sub_plan,
        } => {
            assert_eq!(element_id.as_deref(), Some("base:element/evetry_logo"));
            assert_eq!((*source_width, *source_height), (200, 42));
            let sub_visual: Vec<_> = sub_plan
                .items
                .iter()
                .filter(|it| !matches!(it.content, ResolvedContent::Empty))
                .collect();
            assert_eq!(sub_visual.len(), 1);
            assert!((sub_visual[0].local_time - 0.5).abs() < 1e-4);
            match &sub_visual[0].content {
                ResolvedContent::Shape(ResolvedShapeGeometry::Path { view_box, .. }) => {
                    assert_eq!(*view_box, Some([0.0, 0.0, 42.0, 42.0]));
                }
                other => panic!("expected Path, got {other:?}"),
            }
        }
        other => panic!("expected Composition, got {other:?}"),
    }
}

#[test]
fn clip_content_with_zero_width_hides_children_completely() {
    let mut scene = Scene::new("ClipZero", 200, 42, 30);
    scene.root.timing.duration = Some(4.0);
    let mut clip = Node::new("Wordmark Clip", Content::Empty)
        .with_frame(Frame::rect(56.0, 0.0, 0.0, 42.0))
        .with_timing(0.0, Some(4.0));
    clip.style.clip_content = true;
    let wm = Node::new("Wordmark", Content::shape(ShapeGeometry::Rect))
        .with_frame(Frame::rect(0.0, 9.0, 144.0, 24.0))
        .with_timing(0.0, Some(4.0));
    let wm_id = wm.id;
    clip.children.push(wm);
    scene.root.children.push(clip);

    let plan = evaluate_scene(&scene, 0.0, &EvalContext::default());
    assert!(
        plan.items.iter().all(|it| it.node_id != wm_id),
        "Wordmark inside 0-width clip_content container must not be emitted"
    );
}

#[test]
fn composition_propagates_internal_audio_to_main_plan() {
    let mut sub = Scene::new("Audio Precomp", 200, 42, 30);
    sub.root.timing.duration = Some(2.0);
    let sfx = Node::new(
        "Whoosh",
        Content::Audio {
            asset_id: None,
            src: Bindable::Static("whoosh.wav".to_string()),
            in_point: 0.0,
            speed: 1.0,
            loop_media: false,
        },
    )
    .with_timing(0.0, Some(2.0));
    sub.root.children.push(sfx);

    let mut main = Scene::new("Main", 1920, 1080, 30);
    main.root.timing.duration = Some(5.0);
    let mut comp = Node::new(
        "Intro Precomp",
        Content::Composition {
            element_id: None,
            scene: Some(Box::new(sub)),
            in_point: 0.0,
            speed: 1.5,
            loop_media: true,
            inputs: HashMap::new(),
        },
    )
    .with_frame(Frame::rect(0.0, 0.0, 400.0, 84.0))
    .with_timing(0.0, Some(5.0));
    comp.audio.volume = 0.5;
    main.root.children.push(comp);

    let plan = evaluate_scene(&main, 1.0, &EvalContext::default());
    assert_eq!(plan.audio_items.len(), 1);
    assert_eq!(plan.audio_items[0].src, "whoosh.wav");
    assert!((plan.audio_items[0].volume - 0.5).abs() < 1e-4);
    assert!((plan.audio_items[0].speed - 1.5).abs() < 1e-4);
}

#[test]
fn mutual_mask_cycle_and_excessive_tree_depth_are_caught_and_never_overflow() {
    use crate::style::{eval_warp_surface, MaskCombineMode, MaskKind, MaskSpec};
    use crate::validate::{ValidationCode, MAX_SCENE_DEPTH};

    // 1. Siklus mask 2-node (A -> B -> A)
    let mut scene = Scene::new("MaskCycleTest", 640, 360, 30);
    let mut a = Node::new("A", Content::shape(ShapeGeometry::Rect))
        .with_frame(Frame::rect(0.0, 0.0, 100.0, 100.0));
    let mut b = Node::new("B", Content::shape(ShapeGeometry::Ellipse))
        .with_frame(Frame::rect(0.0, 0.0, 100.0, 100.0));
    let a_id = a.id;
    let b_id = b.id;
    a.style.masks.push(MaskSpec {
        mask_node_id: Some(b_id),
        kind: MaskKind::Alpha,
        mode: MaskCombineMode::Add,
        feather: 0.0,
        keep_mask_visible: true,
    });
    b.style.masks.push(MaskSpec {
        mask_node_id: Some(a_id),
        kind: MaskKind::Alpha,
        mode: MaskCombineMode::Add,
        feather: 0.0,
        keep_mask_visible: true,
    });
    scene.root.children.push(a);
    scene.root.children.push(b);

    let issues = scene.validate();
    assert!(
        issues.iter().any(|i| i.code == ValidationCode::MaskCycle),
        "expected MaskCycle validation error, got {issues:?}"
    );
    // Evaluator juga harus selamat tanpa stack overflow meskipun dipanggil langsung.
    let plan = evaluate_scene(&scene, 0.0, &EvalContext::default());
    assert!(plan.items.len() >= 2);

    // 2. Pohon melebihi MAX_SCENE_DEPTH
    let mut leaf = Node::new("Leaf", Content::shape(ShapeGeometry::Rect));
    for idx in 0..(MAX_SCENE_DEPTH + 10) {
        leaf = Node::empty(format!("Wrap {idx}")).with_child(leaf);
    }
    let mut deep_scene = Scene::new("Deep", 320, 320, 30);
    deep_scene.root.children.push(leaf);
    let deep_issues = deep_scene.validate();
    assert!(
        deep_issues
            .iter()
            .any(|i| i.code == ValidationCode::MaxDepthExceeded),
        "expected MaxDepthExceeded, got {deep_issues:?}"
    );
    let deep_plan = evaluate_scene(&deep_scene, 0.0, &EvalContext::default());
    assert!(deep_plan.items.len() <= MAX_SCENE_DEPTH + 2);

    // 3. eval_warp_surface aman untuk grid tak valid (0x0, 1x4, panjang points salah)
    assert_eq!(
        eval_warp_surface(0, 0, &[], 0.25, 0.75, 1.0),
        Vec2::new(0.25, 0.75)
    );
    assert_eq!(
        eval_warp_surface(1, 4, &[Vec2::ZERO; 4], 0.5, 0.5, 1.0),
        Vec2::new(0.5, 0.5)
    );
    assert_eq!(
        eval_warp_surface(4, 4, &[Vec2::ZERO; 3], 0.3, 0.6, 1.0),
        Vec2::new(0.3, 0.6)
    );
}

#[test]
fn test_extended_keyframe_bindings_and_shape_morph_serde() {
    use crate::anim::{prop, Track, TrackKeyframe};
    use crate::morph::{MorphTarget, ShapeMorph};
    use crate::style::{DashSpec, ShadowSpec, StrokeSpec};

    let mut scene = Scene::new("KeyframeBindings", 1000, 1000, 30);
    let mut poly = Node::new(
        "Star",
        Content::Shape {
            geometry: ShapeGeometry::Polygon {
                sides: 5,
                inner_radius: Some(0.4),
                corner_rounding: 0.0,
            },
            morph: Some(ShapeMorph {
                targets: vec![MorphTarget::new("t1", "Circle", "M 0 0 L 100 0 L 100 100 Z")],
                ..Default::default()
            }),
        },
    )
    .with_frame(Frame::rect(0.0, 0.0, 200.0, 200.0));

    let mut st = StrokeSpec::solid(Color::hex("#FFFFFF"), 4.0);
    st.dash = Some(DashSpec { pattern: vec![8.0, 4.0], offset: 0.0 });
    poly.style.strokes.push(st);
    poly.style.shadows.push(ShadowSpec::drop(Color::hex("#000000"), Vec2::new(0.0, 4.0), 10.0, 0.0));

    let mut t_stroke = Track::new();
    t_stroke.keyframes.push(TrackKeyframe::new(0.0, Color::hex("#FF0000")));
    poly.anim.tracks.insert(prop::STYLE_STROKE.to_string(), t_stroke);

    let mut t_dash = Track::new();
    t_dash.keyframes.push(TrackKeyframe::new(0.0, 12.5_f32));
    poly.anim.tracks.insert(prop::STYLE_STROKE_DASH_OFFSET.to_string(), t_dash);

    let mut t_blur = Track::new();
    t_blur.keyframes.push(TrackKeyframe::new(0.0, 24.0_f32));
    poly.anim.tracks.insert(prop::STYLE_SHADOW_BLUR.to_string(), t_blur);

    let mut t_crop = Track::new();
    t_crop.keyframes.push(TrackKeyframe::new(0.0, 0.25_f32));
    poly.anim.tracks.insert(prop::STYLE_CROP_LEFT.to_string(), t_crop);

    let mut t_inner = Track::new();
    t_inner.keyframes.push(TrackKeyframe::new(0.0, 0.7_f32));
    poly.anim.tracks.insert(prop::POLYGON_INNER_RADIUS.to_string(), t_inner);

    // Roundtrip serde of Content::Shape with morph
    let json = serde_json::to_string(&poly).expect("serialize shape with morph");
    let back: Node = serde_json::from_str(&json).expect("deserialize shape with morph");
    assert_eq!(back, poly);

    let poly_id = poly.id;
    scene.root.children.push(poly);

    let evaluated = evaluate_scene(&scene, 0.0, &EvalContext::default());
    let item = evaluated.items.iter().find(|i| i.node_id == poly_id).expect("poly item");
    assert_eq!(item.style.strokes[0].paint, Paint::Solid(Color::hex("#FF0000")));
    assert!((item.style.strokes[0].dash.as_ref().unwrap().offset - 12.5).abs() < 1e-3);
    assert!((item.style.shadows[0].blur - 24.0).abs() < 1e-3);
    assert!((item.style.crop.unwrap().left - 0.25).abs() < 1e-3);
    match &item.content {
        ResolvedContent::Shape(ResolvedShapeGeometry::Polygon { inner_radius, .. }) => {
            assert!((inner_radius.unwrap() - 0.7).abs() < 1e-3);
        }
        other => panic!("expected Polygon, got {other:?}"),
    }
}
