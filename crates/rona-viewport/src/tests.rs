//! Unit tests untuk `rona-viewport`: kamera 2D, playback clock, magnet & smart guides,
//! gizmo drag/resize/rotate/marquee, dan sesi viewport dengan dirty-tracking.

use rona_core::{
    Bindable, Content, Frame, Length, Node, Paint, Rect2D, Scene, ShapeGeometry, Vec2,
};

use crate::{
    Camera2D, GuideKind, Modifiers, PlaybackClock, SnapConfig, SnapEngine,
    ViewportEvent, ViewportInput, ViewportSession,
};


fn make_two_box_scene() -> (Scene, uuid::Uuid, uuid::Uuid) {
    let mut scene = Scene::new("two-boxes", 1000, 1000, 30);
    let a = make_box_node("A", 200.0, 200.0, 120.0, 120.0);
    let b = make_box_node("B", 500.0, 200.0, 120.0, 120.0);
    let id_a = a.id;
    let id_b = b.id;
    scene.root.children.push(a);
    scene.root.children.push(b);
    (scene, id_a, id_b)
}

fn make_box_node(name: &str, x: f32, y: f32, w: f32, h: f32) -> Node {
    let mut n = Node::new(name, Content::shape(ShapeGeometry::Rect));
    n.frame = Frame::sized(w, h);
    n.frame.x = Length::Px(x);
    n.frame.y = Length::Px(y);
    n.style.fills.push(Bindable::Static(Paint::solid("#4F46E5")));
    n
}

#[test]
fn camera_fit_scene_and_zoom_at_cursor_preserve_world_anchor() {
    let mut cam = Camera2D::new(1000, 600);
    cam.fit_scene(1920, 1080, 40.0);
    assert!(cam.zoom > 0.4 && cam.zoom < 0.6);

    let cursor = Vec2::new(620.0, 310.0);
    let world_before = cam.screen_to_world(cursor);
    cam.zoom_at(cursor, 2.0);
    let world_after = cam.screen_to_world(cursor);

    assert!((world_before.x - world_after.x).abs() < 1e-3);
    assert!((world_before.y - world_after.y).abs() < 1e-3);
}

#[test]
fn playback_clock_ticks_loops_steps_and_syncs_audio() {
    let mut clock = PlaybackClock::new(30, Some(2.0));
    clock.play();
    assert!(clock.tick(1.5));
    assert!((clock.time - 1.5).abs() < 1e-6);
    assert_eq!(clock.current_frame_index(), 45);

    // Loop wrap around 2.0s
    assert!(clock.tick(0.75));
    assert!((clock.time - 0.25).abs() < 1e-6);

    clock.pause();
    assert!(!clock.tick(0.5));

    clock.step_frame(3);
    assert!((clock.time - 0.35).abs() < 1e-4);

    assert!(clock.sync_audio_time(1.25));
    assert!((clock.time - 1.25).abs() < 1e-6);
}

#[test]
fn snap_engine_snaps_scene_center_equal_spacing_and_angles() {
    let snap = SnapEngine::new(SnapConfig::default());

    // 1. Snap ke tengah scene (1000x1000 -> center = 500, 500)
    let near_center = Rect2D::new(452.0, 448.0, 552.0, 548.0); // center (502, 498)
    let res = snap.snap_move(near_center, (1000, 1000), &[], 1.0, false);
    assert!((res.adjustment.x - (-2.0)).abs() < 1e-4);
    assert!((res.adjustment.y - 2.0).abs() < 1e-4);
    assert!(res.guides.iter().any(|g| g.kind == GuideKind::SceneCenter));

    // 2. Equal spacing antara 2 sibling sejajar: [0..100] dan [300..400], moving [148..248]
    // Jarak kiri = 48, kanan = 52 -> koreksi +2 agar kedua jarak = 50px
    let left = Rect2D::new(0.0, 100.0, 100.0, 200.0);
    let right = Rect2D::new(300.0, 100.0, 400.0, 200.0);
    let mid = Rect2D::new(148.0, 100.0, 248.0, 200.0);
    let sp = snap.snap_move(mid, (1000, 1000), &[left, right], 1.0, false);
    assert!((sp.adjustment.x - 2.0).abs() < 1e-4);
    assert!(sp.guides.iter().any(|g| g.kind == GuideKind::EqualSpacing));

    // 3. Angle snap
    assert_eq!(snap.snap_angle_deg(88.5, false, false), 90.0);
    assert_eq!(snap.snap_angle_deg(37.0, true, false), 30.0);
    assert_eq!(snap.snap_angle_deg(88.5, false, true), 88.5);
}

#[test]
fn viewport_session_selects_drags_with_magnet_and_builds_overlay() {
    let mut scene = Scene::new("ViewportDemo", 1000, 1000, 30);
    let card = make_box_node("Card", 100.0, 100.0, 200.0, 100.0);
    let card_id = card.id;
    scene.root = scene.root.with_child(card);

    let mut session = ViewportSession::new(scene, 1000, 1000);
    // Set kamera 1:1 untuk pengujian koordinat langsung
    session.camera.zoom = 1.0;
    session.camera.pan = Vec2::ZERO;

    // Klik di tengah Card (200, 150)
    let evs = session.apply_input(ViewportInput::PointerDown {
        pos: Vec2::new(200.0, 150.0),
        pan: false,
        modifiers: Modifiers::default(),
    });
    assert!(evs.iter().any(|e| matches!(
        e,
        ViewportEvent::SelectionChanged { ids } if ids == &vec![card_id]
    )));

    // Drag mendekati center X scene (500): geser +298px -> center jadi 498 -> magnet menarik ke 500!
    let move_evs = session.apply_input(ViewportInput::PointerMove {
        pos: Vec2::new(498.0, 150.0),
        modifiers: Modifiers::default(),
    });
    assert!(move_evs
        .iter()
        .any(|e| matches!(e, ViewportEvent::NodesTransformed { .. })));

    let overlay = session.overlay();
    assert!(overlay.selection_box.is_some());
    assert_eq!(overlay.handles.len(), 10);
    assert!(overlay.guides.iter().any(|g| g.kind == GuideKind::SceneCenter));

    // Lepas pointer → commit transform
    let up_evs = session.apply_input(ViewportInput::PointerUp {
        pos: Vec2::new(498.0, 150.0),
        modifiers: Modifiers::default(),
    });
    assert!(up_evs
        .iter()
        .any(|e| matches!(e, ViewportEvent::TransformCommitted { .. })));

    // Pastikan posisi akhir Card tepat di tengah X scene (x = 400 untuk lebar 200 -> center 500)
    if let Length::Px(x) = session.scene.root.children[0].frame.x {
        assert!((x - 400.0).abs() < 1e-3, "expected x=400.0, got {x}");
    } else {
        panic!("expected Length::Px");
    }
}

#[test]
fn viewport_marquee_selects_multiple_nodes() {
    let mut scene = Scene::new("MarqueeDemo", 1000, 1000, 30);
    let a = make_box_node("A", 100.0, 100.0, 80.0, 80.0);
    let b = make_box_node("B", 250.0, 120.0, 80.0, 80.0);
    let c = make_box_node("C", 800.0, 800.0, 80.0, 80.0);
    let (id_a, id_b) = (a.id, b.id);
    scene.root = scene.root.with_child(a).with_child(b).with_child(c);

    let mut session = ViewportSession::new(scene, 1000, 1000);
    session.camera.zoom = 1.0;
    session.camera.pan = Vec2::ZERO;

    session.apply_input(ViewportInput::PointerDown {
        pos: Vec2::new(50.0, 50.0),
        pan: false,
        modifiers: Modifiers::default(),
    });
    session.apply_input(ViewportInput::PointerMove {
        pos: Vec2::new(400.0, 300.0),
        modifiers: Modifiers::default(),
    });
    assert!(session.overlay().marquee_rect.is_some());

    let up = session.apply_input(ViewportInput::PointerUp {
        pos: Vec2::new(400.0, 300.0),
        modifiers: Modifiers::default(),
    });
    assert!(up.iter().any(|e| matches!(
        e,
        ViewportEvent::SelectionChanged { ids } if ids.len() == 2 && ids.contains(&id_a) && ids.contains(&id_b)
    )));
}


#[test]
fn snap_angle_preserves_full_turn_winding() {
    let engine = SnapEngine::default();
    assert!((engine.snap_angle_deg(362.0, false, false) - 360.0).abs() < 1e-4);
    assert!((engine.snap_angle_deg(-2.0, false, false) - 0.0).abs() < 1e-4);
    assert!((engine.snap_angle_deg(722.0, false, false) - 720.0).abs() < 1e-4);
}

#[test]
fn clock_reverse_loop_range_stops_when_not_looping() {
    let mut clock = PlaybackClock::new(30, Some(10.0));
    clock.loop_range = Some((2.0, 5.0));
    clock.loop_playback = false;
    clock.set_rate(-1.0);
    clock.seek(2.5);
    clock.play();

    clock.tick(1.0);
    assert!((clock.time - 2.0).abs() < 1e-6);
    assert!(!clock.is_playing);
}

#[test]
fn camera_ignores_nan_inputs_and_computes_scene_crop() {
    let mut cam = Camera2D::new(800, 600);
    cam.set_viewport(800, 600, f32::NAN);
    assert!(cam.scale_factor.is_finite());
    cam.pan_by(Vec2::new(f32::NAN, 10.0));
    assert!(cam.pan.x.is_finite() && cam.pan.y.is_finite());
    cam.zoom_at(Vec2::new(f32::NAN, 100.0), 2.0);
    assert!(cam.zoom.is_finite());

    cam.fit_scene(1920, 1080, 0.0);
    let crop = cam.visible_scene_crop(1920, 1080).expect("crop visible");
    assert!(crop.min_x >= 0.0 && crop.max_x <= 1920.0);
}

#[test]
fn cancel_drag_restores_original_node_position() {
    let mut scene = Scene::new("cancel-test", 1000, 1000, 30);
    let node = make_box_node("Box", 100.0, 100.0, 200.0, 120.0);
    scene.root.children.push(node);

    let mut session = ViewportSession::new(scene, 1000, 1000);
    session.camera.zoom = 1.0;
    session.camera.pan = Vec2::ZERO;

    session.apply_input(ViewportInput::PointerDown {
        pos: Vec2::new(150.0, 150.0),
        pan: false,
        modifiers: Modifiers::default(),
    });
    session.apply_input(ViewportInput::PointerMove {
        pos: Vec2::new(350.0, 250.0),
        modifiers: Modifiers::default(),
    });
    let cancel_ev = session.apply_input(ViewportInput::CancelDrag);
    assert!(cancel_ev.iter().any(|e| matches!(e, ViewportEvent::DragCancelled)));
    assert_eq!(session.scene.root.children[0].frame.x, Length::Px(100.0));
    assert_eq!(session.scene.root.children[0].frame.y, Length::Px(100.0));
}

#[test]
fn auto_keyframe_and_percent_units_update_on_drag() {
    let mut scene = Scene::new("percent-kf", 1000, 1000, 30);
    let mut node = make_box_node("Pct", 0.0, 0.0, 200.0, 100.0);
    node.frame.x = Length::Percent(10.0);
    node.frame.y = Length::Percent(20.0);
    scene.root.children.push(node);

    let mut session = ViewportSession::new(scene, 1000, 1000);
    session.camera.zoom = 1.0;
    session.camera.pan = Vec2::ZERO;
    session.apply_input(ViewportInput::SetAutoKeyframe { enabled: true });
    session.apply_input(ViewportInput::Seek { time: 1.0 });

    session.apply_input(ViewportInput::PointerDown {
        pos: Vec2::new(150.0, 240.0),
        pan: false,
        modifiers: Modifiers::default(),
    });
    session.apply_input(ViewportInput::PointerMove {
        pos: Vec2::new(250.0, 240.0),
        modifiers: Modifiers { bypass_snap: true, ..Modifiers::default() },
    });
    session.apply_input(ViewportInput::PointerUp {
        pos: Vec2::new(250.0, 240.0),
        modifiers: Modifiers::default(),
    });

    let n = &session.scene.root.children[0];
    assert!(matches!(n.frame.x, Length::Percent(p) if (p - 20.0).abs() < 0.5));
    assert!(n.anim.tracks.contains_key(rona_core::anim::prop::FRAME_X));
}

#[test]
fn viewport_config_controls_multiselect_marquee_and_readonly() {
    use crate::{InteractionConfig, ViewportConfig};

    let (scene, id_a, id_b) = make_two_box_scene();
    let mut sess = ViewportSession::new(scene, 800, 600);
    sess.apply_config(ViewportConfig::simple());

    // Single-select only: SelectNodes dengan 2 ID otomatis dipangkas ke 1
    sess.apply_input(ViewportInput::SelectNodes {
        ids: vec![id_a, id_b],
    });
    assert_eq!(sess.gizmo.selected.len(), 1);
    assert_eq!(sess.gizmo.selected[0], id_a);

    // Marquee nonaktif: drag di area kosong tidak boleh masuk mode Marquee
    let empty_pos = sess.camera.world_to_screen(Vec2::new(50.0, 50.0));
    sess.apply_input(ViewportInput::PointerDown {
        pos: empty_pos,
        pan: false,
        modifiers: Modifiers::default(),
    });
    assert_eq!(sess.gizmo.drag_mode(), crate::DragMode::None);

    // Read-only + locked preview: pan, zoom, dan select semuanya diblokir
    sess.apply_config(ViewportConfig::locked_preview());
    let prev_zoom = sess.camera.zoom;
    let prev_pan = sess.camera.pan;
    sess.apply_input(ViewportInput::ZoomAt {
        pos: Vec2::new(400.0, 300.0),
        factor: 2.0,
    });
    sess.apply_input(ViewportInput::Pan {
        delta: Vec2::new(40.0, 20.0),
    });
    sess.apply_input(ViewportInput::SelectNodes { ids: vec![id_a] });
    assert!((sess.camera.zoom - prev_zoom).abs() < 1e-6);
    assert_eq!(sess.camera.pan, prev_pan);
    assert!(sess.gizmo.selected.is_empty());

    // Backward-compatible deserialization dari JSON parsial
    let partial: InteractionConfig =
        serde_json::from_str(r#"{"allow_multiselect": false}"#).expect("partial json ok");
    assert!(!partial.allow_multiselect);
    assert!(partial.allow_select);
    assert!(partial.allow_move);

    // Roundtrip full ViewportConfig
    let cfg = ViewportConfig::video();
    let json = serde_json::to_string(&cfg).expect("serialize ViewportConfig");
    let decoded: ViewportConfig = serde_json::from_str(&json).expect("deserialize ViewportConfig");
    assert_eq!(cfg, decoded);
}

#[test]
fn gizmo_config_toggles_overlay_elements() {
    use crate::ViewportConfig;

    let (scene, id_a, _) = make_two_box_scene();
    let mut sess = ViewportSession::new(scene, 800, 600);
    let mut cfg = ViewportConfig::design();
    cfg.gizmo.show_selection_box = false;
    cfg.gizmo.show_member_outlines = false;
    cfg.gizmo.show_hover_outline = false;
    cfg.gizmo.show_corner_handles = false;
    cfg.gizmo.show_edge_handles = false;
    cfg.gizmo.show_rotate_handle = false;
    cfg.gizmo.show_pivot_handle = false;
    sess.apply_config(cfg);
    sess.apply_input(ViewportInput::SelectNodes { ids: vec![id_a] });

    let ov = sess.overlay();
    assert!(ov.selection_box.is_none());
    assert!(ov.member_outlines.is_empty());
    assert!(ov.hover_outline.is_none());
    assert!(ov.handles.is_empty());
}

#[test]
fn multiselect_resize_scales_positions_and_sizes_proportionally() {
    let mut scene = Scene::new("multi-resize", 1000, 1000, 30);
    let a = make_box_node("A", 200.0, 200.0, 100.0, 100.0);
    let b = make_box_node("B", 400.0, 200.0, 200.0, 100.0);
    let id_a = a.id;
    let id_b = b.id;
    scene.root.children.push(a);
    scene.root.children.push(b);

    let mut sess = ViewportSession::new(scene, 1000, 1000);
    sess.camera.zoom = 1.0;
    sess.camera.pan = Vec2::ZERO;
    sess.apply_input(ViewportInput::SelectNodes {
        ids: vec![id_a, id_b],
    });

    // Grup awal: x ∈ [200, 600] (W=400), y ∈ [200, 300] (H=100).
    // Tarik handle East (600, 250) ke kanan sejauh +200px → W=600 (sx = 1.5).
    sess.apply_input(ViewportInput::PointerDown {
        pos: Vec2::new(600.0, 250.0),
        pan: false,
        modifiers: Modifiers::default(),
    });
    sess.apply_input(ViewportInput::PointerMove {
        pos: Vec2::new(800.0, 250.0),
        modifiers: Modifiers::default(),
    });
    let ov = sess.overlay();
    assert_eq!(ov.hud.as_ref().map(|h| h.text.as_str()), Some("W: 600 × H: 100"));

    sess.apply_input(ViewportInput::PointerUp {
        pos: Vec2::new(800.0, 250.0),
        modifiers: Modifiers::default(),
    });

    let node_a = sess.scene.root.children.iter().find(|n| n.id == id_a).unwrap();
    let node_b = sess.scene.root.children.iter().find(|n| n.id == id_b).unwrap();

    // Box A tetap di x=200, lebar jadi 150 (100 * 1.5)
    assert!((node_a.frame.x.resolve_or(1000.0, 0.0) - 200.0).abs() < 1e-2);
    assert!((node_a.frame.width.value.resolve_or(1000.0, 0.0) - 150.0).abs() < 1e-2);
    // Box B bergeser ke x=500 (200 + 200*1.5), lebar jadi 300 (200 * 1.5)
    assert!((node_b.frame.x.resolve_or(1000.0, 0.0) - 500.0).abs() < 1e-2);
    assert!((node_b.frame.width.value.resolve_or(1000.0, 0.0) - 300.0).abs() < 1e-2);
}

#[test]
fn selected_text_on_path_emits_screen_path_guide_overlay() {
    let mut scene = Scene::new("PathGuideTest", 1080, 1080, 30);
    let mut doc = rona_core::TextDoc::plain("RONA PATH");
    doc.path = Some(rona_core::TextPathSpec {
        d: "M 0 120 Q 180 0 360 120".into(),
        ..Default::default()
    });
    let node = Node::new("CurvedTitle", Content::Text(doc))
        .with_frame(Frame::at(200.0, 200.0))
        .with_timing(0.0, Some(5.0));
    let nid = node.id;
    scene.root.children.push(node);

    let mut session = ViewportSession::new(scene, 1280, 720);
    session.gizmo.selected = vec![nid];

    let overlay = session.overlay();
    assert_eq!(overlay.path_guides.len(), 1);
    assert_eq!(overlay.path_guides[0].node_id, nid);
    assert!(overlay.path_guides[0].points.len() >= 4);
    assert!(!overlay.path_guides[0].closed);
}

#[test]
fn multiselect_resize_scales_text_font_size_even_for_fixed_box_text() {
    let mut scene = Scene::new("MultiTextResize", 1000, 1000, 30);
    let card = make_box_node("Card", 100.0, 100.0, 200.0, 100.0);
    let mut doc = rona_core::TextDoc::plain("JUDUL BESAR");
    doc.font_size = 40.0;
    let text = Node::new("Title", Content::Text(doc))
        .with_frame(Frame::rect(100.0, 220.0, 200.0, 80.0))
        .with_timing(0.0, Some(5.0));
    let id_card = card.id;
    let id_text = text.id;
    scene.root.children.push(card);
    scene.root.children.push(text);

    let mut sess = ViewportSession::new(scene, 1000, 1000);
    sess.camera.zoom = 1.0;
    sess.camera.pan = Vec2::ZERO;
    sess.apply_input(ViewportInput::SelectNodes {
        ids: vec![id_card, id_text],
    });
    let overlay = sess.overlay();
    let se = overlay
        .handles
        .iter()
        .find(|h| h.kind == crate::GizmoHandleKind::SouthEast)
        .expect("SE handle")
        .screen_pos;

    // Drag SE corner +100px horizontally (200 -> 300 = 1.5x)
    sess.apply_input(ViewportInput::PointerDown {
        pos: se,
        pan: false,
        modifiers: Modifiers::default(),
    });
    sess.apply_input(ViewportInput::PointerMove {
        pos: Vec2::new(se.x + 100.0, se.y + 100.0),
        modifiers: Modifiers::default(),
    });
    sess.apply_input(ViewportInput::PointerUp {
        pos: Vec2::new(se.x + 100.0, se.y + 100.0),
        modifiers: Modifiers::default(),
    });

    let text_node = sess
        .scene
        .root
        .children
        .iter()
        .find(|n| n.id == id_text)
        .expect("text node");
    if let Content::Text(ref td) = text_node.content {
        assert!(
            td.font_size > 55.0 && td.font_size < 65.0,
            "expected font_size scaled ~1.5x to ~60.0, got {}",
            td.font_size
        );
    } else {
        panic!("expected text");
    }
    let w = text_node.frame.width.value.resolve_or(1000.0, 0.0);
    assert!((w - 300.0).abs() < 2.0, "expected fixed text width ~300.0, got {w}");
}

#[test]
fn warped_node_resize_normalizes_by_warp_deformed_bounds() {
    let mut scene = Scene::new("WarpedResize", 1000, 1000, 30);
    let mut card = make_box_node("WarpedCard", 200.0, 200.0, 200.0, 100.0);
    let mut mesh = rona_core::WarpMesh::identity(4, 4);
    for pt in mesh.points.iter_mut().take(4) {
        pt.y -= 0.4; // deformed height = 1.4x base height (140px)
    }
    card.style.warp = Some(mesh);
    let id = card.id;
    scene.root.children.push(card);

    let mut sess = ViewportSession::new(scene, 1000, 1000);
    sess.camera.zoom = 1.0;
    sess.camera.pan = Vec2::ZERO;
    sess.apply_input(ViewportInput::SelectNodes { ids: vec![id] });
    let overlay = sess.overlay();
    let south = overlay
        .handles
        .iter()
        .find(|h| h.kind == crate::GizmoHandleKind::South)
        .expect("South handle")
        .screen_pos;

    // Drag South edge down by +14 world px => base height should grow by ~10px (14 / 1.4), NOT 14px
    sess.apply_input(ViewportInput::PointerDown {
        pos: south,
        pan: false,
        modifiers: Modifiers::default(),
    });
    sess.apply_input(ViewportInput::PointerMove {
        pos: Vec2::new(south.x, south.y + 14.0),
        modifiers: Modifiers::default(),
    });
    sess.apply_input(ViewportInput::PointerUp {
        pos: Vec2::new(south.x, south.y + 14.0),
        modifiers: Modifiers::default(),
    });

    let card_node = &sess.scene.root.children[0];
    let h = card_node.frame.height.value.resolve_or(1000.0, 0.0);
    assert!(
        (h - 110.0).abs() < 1.5,
        "expected base height ~110.0 (100 + 14/1.4), got {h}"
    );
}

#[test]
fn text_uses_6_handles_in_auto_mode_and_scales_font_on_fixed_box_corner_drag() {
    let mut scene = Scene::new("SixHandleText", 1000, 1000, 30);
    let auto_text = Node::new("AutoText", Content::Text(rona_core::TextDoc::plain("Auto")))
        .with_frame(Frame::at(100.0, 100.0))
        .with_timing(0.0, Some(5.0));
    let mut fixed_doc = rona_core::TextDoc::plain("Fixed Box");
    fixed_doc.font_size = 40.0;
    let fixed_text = Node::new("FixedText", Content::Text(fixed_doc))
        .with_frame(Frame::rect(100.0, 300.0, 200.0, 100.0))
        .with_timing(0.0, Some(5.0));
    let id_auto = auto_text.id;
    let id_fixed = fixed_text.id;
    scene.root.children.push(auto_text);
    scene.root.children.push(fixed_text);

    let mut sess = ViewportSession::new(scene, 1000, 1000);
    sess.camera.zoom = 1.0;
    sess.camera.pan = Vec2::ZERO;

    // Point Type (Auto width & height) menampilkan 8 handle penuh gaya Adobe Illustrator
    sess.apply_input(ViewportInput::SelectNodes { ids: vec![id_auto] });
    let ov_auto = sess.overlay();
    assert!(ov_auto.handles.iter().any(|h| h.kind == crate::GizmoHandleKind::North));
    assert!(ov_auto.handles.iter().any(|h| h.kind == crate::GizmoHandleKind::South));
    assert!(ov_auto.handles.iter().any(|h| h.kind == crate::GizmoHandleKind::East));
    assert!(ov_auto.handles.iter().any(|h| h.kind == crate::GizmoHandleKind::West));

    // Fixed Box text shows North & South handles, AND corner drag still scales font_size proportionally
    sess.apply_input(ViewportInput::SelectNodes { ids: vec![id_fixed] });
    let ov_fixed = sess.overlay();
    assert!(ov_fixed.handles.iter().any(|h| h.kind == crate::GizmoHandleKind::North));
    assert!(ov_fixed.handles.iter().any(|h| h.kind == crate::GizmoHandleKind::South));
    let se = ov_fixed
        .handles
        .iter()
        .find(|h| h.kind == crate::GizmoHandleKind::SouthEast)
        .expect("SE")
        .screen_pos;
    sess.apply_input(ViewportInput::PointerDown {
        pos: se,
        pan: false,
        modifiers: Modifiers::default(),
    });
    sess.apply_input(ViewportInput::PointerMove {
        pos: Vec2::new(se.x + 100.0, se.y + 50.0),
        modifiers: Modifiers::default(),
    });
    sess.apply_input(ViewportInput::PointerUp {
        pos: Vec2::new(se.x + 100.0, se.y + 50.0),
        modifiers: Modifiers::default(),
    });
    let fixed_node = sess.scene.root.children.iter().find(|n| n.id == id_fixed).unwrap();
    if let Content::Text(ref td) = fixed_node.content {
        assert!(td.font_size > 55.0 && td.font_size < 65.0, "expected ~60.0, got {}", td.font_size);
    } else {
        panic!("expected text");
    }
}

#[test]
fn snap_resize_snaps_edges_and_equal_dimensions() {
    let snap = SnapEngine::new(SnapConfig::default());
    let sibling = Rect2D::new(50.0, 300.0, 250.0, 420.0); // width = 200, height = 120

    // 1. Equal width snap: candidate width 196 -> snaps to sibling width 200
    let cand_w = Rect2D::new(400.0, 100.0, 596.0, 200.0);
    let res_w = snap.snap_resize(
        cand_w,
        crate::ResizeSnapAxes {
            right: true,
            ..Default::default()
        },
        (1000, 1000),
        &[sibling],
        1.0,
        false,
    );
    assert!(res_w.snapped_x);
    assert!((res_w.rect.width() - 200.0).abs() < 1e-3);
    assert!(res_w.guides.iter().any(|g| g.kind == GuideKind::EqualSize));

    // 2. Equal height snap: candidate height 124 -> snaps to sibling height 120
    let cand_h = Rect2D::new(400.0, 100.0, 550.0, 224.0);
    let res_h = snap.snap_resize(
        cand_h,
        crate::ResizeSnapAxes {
            bottom: true,
            ..Default::default()
        },
        (1000, 1000),
        &[sibling],
        1.0,
        false,
    );
    assert!(res_h.snapped_y);
    assert!((res_h.rect.height() - 120.0).abs() < 1e-3);
    assert!(res_h.guides.iter().any(|g| g.kind == GuideKind::EqualSize));

    // 3. Edge alignment snap: right edge near sibling.max_x (250)
    let cand_edge = Rect2D::new(120.0, 100.0, 246.0, 180.0);
    let res_edge = snap.snap_resize(
        cand_edge,
        crate::ResizeSnapAxes {
            right: true,
            ..Default::default()
        },
        (1000, 1000),
        &[sibling],
        1.0,
        false,
    );
    assert!(res_edge.snapped_x);
    assert!((res_edge.rect.max_x - 250.0).abs() < 1e-3);
    assert!(res_edge.guides.iter().any(|g| g.kind == GuideKind::ObjectEdge));
}

#[test]
fn scale_tool_k_scales_bounds_text_stroke_corners_and_shadow() {
    let mut scene = Scene::new("ScaleToolK", 1000, 1000, 30);
    let mut card = make_box_node("Card", 100.0, 100.0, 200.0, 100.0);
    card.style.strokes.push(rona_core::StrokeSpec {
        width: 4.0,
        ..Default::default()
    });
    card.style.corners = rona_core::CornerSpec::all(12.0);
    card.style.shadows.push(rona_core::ShadowSpec {
        offset: Vec2::new(2.0, 6.0),
        blur: 10.0,
        spread: 2.0,
        ..Default::default()
    });
    let card_id = card.id;
    scene.root.children.push(card);

    let mut session = ViewportSession::new(scene, 1000, 1000);
    session.camera.pan = Vec2::ZERO;
    session.camera.zoom = 1.0;
    session.apply_input(ViewportInput::SelectNodes { ids: vec![card_id] });

    let east = session
        .overlay()
        .handles
        .iter()
        .find(|h| h.kind == crate::GizmoHandleKind::East)
        .expect("East handle")
        .screen_pos;

    // Drag East handle by +100px (1.5x) in Scale Mode (K)
    let mods = Modifiers {
        scale_mode: true,
        bypass_snap: true,
        ..Default::default()
    };
    session.apply_input(ViewportInput::PointerDown {
        pos: east,
        pan: false,
        modifiers: mods,
    });
    session.apply_input(ViewportInput::PointerMove {
        pos: Vec2::new(east.x + 100.0, east.y),
        modifiers: mods,
    });
    session.apply_input(ViewportInput::PointerUp {
        pos: Vec2::new(east.x + 100.0, east.y),
        modifiers: mods,
    });

    let updated = session.scene.root.children.iter().find(|n| n.id == card_id).unwrap();
    let w = updated.frame.width.value.resolve_or(1000.0, 0.0);
    let h = updated.frame.height.value.resolve_or(1000.0, 0.0);
    assert!((w - 300.0).abs() < 1.5, "expected width ~300, got {w}");
    assert!((h - 150.0).abs() < 1.5, "expected height ~150 (proportional in K mode), got {h}");
    assert!(
        (updated.style.strokes[0].width - 6.0).abs() < 0.25,
        "expected stroke width ~6.0, got {}",
        updated.style.strokes[0].width
    );
    assert!(
        (updated.style.corners.radius[0] - 18.0).abs() < 0.5,
        "expected corner radius ~18.0, got {}",
        updated.style.corners.radius[0]
    );
    assert!(
        (updated.style.shadows[0].blur - 15.0).abs() < 0.5,
        "expected shadow blur ~15.0, got {}",
        updated.style.shadows[0].blur
    );
}

#[test]
fn text_corner_resize_is_monotonic_and_never_flickers() {
    let mut scene = Scene::new("TextCornerStable", 1000, 1000, 30);
    let mut txt = Node::new("Title", rona_core::Content::Text(rona_core::TextDoc::plain("EVETRY STUDIO")));
    if let rona_core::Content::Text(ref mut doc) = txt.content {
        doc.font_size = 48.0;
    }
    txt.frame = Frame::at(100.0, 100.0);
    let txt_id = txt.id;
    scene.root = scene.root.with_child(txt);

    let mut session = ViewportSession::new(scene, 1000, 1000);
    session.camera.zoom = 1.0;
    session.camera.pan = Vec2::ZERO;
    session.apply_input(ViewportInput::SelectNodes { ids: vec![txt_id] });

    let se = session
        .overlay()
        .handles
        .iter()
        .find(|h| h.kind == crate::GizmoHandleKind::SouthEast)
        .expect("SE handle")
        .screen_pos;

    let mods = Modifiers { bypass_snap: true, ..Default::default() };
    session.apply_input(ViewportInput::PointerDown { pos: se, pan: false, modifiers: mods });

    // Point Type (gaya Illustrator): tarik keluar non-uniform dalam 6 langkah →
    // `transform.scale.x` dan `scale.y` naik monoton tanpa kedip/osilasi dan tanpa mengubah frame Auto.
    let mut prev_sx = 1.0_f32;
    let mut prev_sy = 1.0_f32;
    for step in 1..=6 {
        let pos = Vec2::new(se.x + step as f32 * 25.0, se.y + step as f32 * 3.0);
        session.apply_input(ViewportInput::PointerMove { pos, modifiers: mods });
        let node = session.scene.root.children.iter().find(|n| n.id == txt_id).unwrap();
        let sx = node.transform.scale.x;
        let sy = node.transform.scale.y;
        assert!(sx >= prev_sx - 1e-4, "scale.x berkedip di step {step}: prev={prev_sx}, now={sx}");
        assert!(sy >= prev_sy - 1e-4, "scale.y berkedip di step {step}: prev={prev_sy}, now={sy}");
        prev_sx = sx;
        prev_sy = sy;
    }
    assert!(prev_sx > 1.3, "expected scale.x to grow significantly, got {prev_sx}");
}

#[test]
fn rotation_with_offcenter_anchor_snaps_to_special_degrees_and_guides_through_pivot() {
    let mut scene = Scene::new("OffcenterRotate", 1000, 1000, 30);
    let mut rect = Node::new("Box", Content::shape(ShapeGeometry::Rect))
        .with_frame(Frame::rect(300.0, 300.0, 200.0, 100.0));
    // Anchor di sudut kiri-atas (0, 0), rotasi awal 12° (bukan 0°)
    rect.transform.anchor = Vec2::new(0.0, 0.0);
    rect.transform.rotation = 12.0;
    let rect_id = rect.id;
    scene.root = scene.root.with_child(rect);

    let mut session = ViewportSession::new(scene, 1000, 1000);
    session.camera.zoom = 1.0;
    session.camera.pan = Vec2::ZERO;
    session.apply_input(ViewportInput::SelectNodes { ids: vec![rect_id] });

    let ov0 = session.overlay();
    let rot_handle = ov0
        .handles
        .iter()
        .find(|h| h.kind == crate::GizmoHandleKind::Rotate)
        .expect("Rotate handle")
        .screen_pos;
    let pivot_pos = ov0
        .handles
        .iter()
        .find(|h| h.kind == crate::GizmoHandleKind::Pivot)
        .expect("Pivot handle")
        .screen_pos;

    let mods = Modifiers::default();
    session.apply_input(ViewportInput::PointerDown { pos: rot_handle, pan: false, modifiers: mods });

    // Putar handle searah jarum jam sebesar +77° sekitar pivot (12° + 77° = 89° -> harus snap ke 90.0°!)
    let dx0 = rot_handle.x - pivot_pos.x;
    let dy0 = rot_handle.y - pivot_pos.y;
    let (sin_d, cos_d) = 77.0_f32.to_radians().sin_cos();
    let target_pos = Vec2::new(
        pivot_pos.x + dx0 * cos_d - dy0 * sin_d,
        pivot_pos.y + dx0 * sin_d + dy0 * cos_d,
    );
    session.apply_input(ViewportInput::PointerMove { pos: target_pos, modifiers: mods });

    let node = session.scene.root.children.iter().find(|n| n.id == rect_id).unwrap();
    assert!(
        (node.transform.rotation - 90.0).abs() < 0.01,
        "Expected absolute snap to 90.0°, got {}",
        node.transform.rotation
    );

    let ov1 = session.overlay();
    let guide = ov1
        .guides
        .iter()
        .find(|g| g.kind == crate::GuideKind::AngleSnap)
        .expect("Expected AngleSnap guide line when snapped to 90°");
    // Pada sudut 90°, garis petunjuk vertikal harus melewati X = pivot_pos.x!
    assert!(
        (guide.from.x - pivot_pos.x).abs() < 1.5 && (guide.to.x - pivot_pos.x).abs() < 1.5,
        "AngleSnap guide harus melewati pivot ({}, {}), got from=({}, {}) to=({}, {})",
        pivot_pos.x,
        pivot_pos.y,
        guide.from.x,
        guide.from.y,
        guide.to.x,
        guide.to.y
    );
}

#[test]
fn pivot_drag_requires_modifier_key_by_default() {
    let mut scene = Scene::new("PivotGuard", 1000, 1000, 30);
    let rect = Node::new("Box", Content::shape(ShapeGeometry::Rect))
        .with_frame(Frame::rect(200.0, 200.0, 200.0, 100.0));
    let rect_id = rect.id;
    scene.root = scene.root.with_child(rect);

    let mut session = ViewportSession::new(scene, 1000, 1000);
    session.camera.zoom = 1.0;
    session.camera.pan = Vec2::ZERO;
    session.apply_input(ViewportInput::SelectNodes { ids: vec![rect_id] });

    let pivot = session
        .overlay()
        .handles
        .iter()
        .find(|h| h.kind == crate::GizmoHandleKind::Pivot)
        .expect("Pivot handle")
        .screen_pos;

    // 1. Klik & seret tepat di titik pivot TANPA edit_pivot -> harus menggeser objek (Move), bukan anchor!
    let plain = Modifiers { bypass_snap: true, ..Default::default() };
    session.apply_input(ViewportInput::PointerDown { pos: pivot, pan: false, modifiers: plain });
    session.apply_input(ViewportInput::PointerMove { pos: Vec2::new(pivot.x + 40.0, pivot.y), modifiers: plain });
    session.apply_input(ViewportInput::PointerUp { pos: Vec2::new(pivot.x + 40.0, pivot.y), modifiers: plain });

    let n1 = session.scene.root.children.iter().find(|n| n.id == rect_id).unwrap();
    assert!((n1.transform.anchor.x - 0.5).abs() < 1e-4, "Anchor tidak boleh bergeser tanpa tombol modifier!");

    // 2. Klik & seret titik pivot DENGAN edit_pivot: true -> anchor harus bergeser!
    let pivot2 = session
        .overlay()
        .handles
        .iter()
        .find(|h| h.kind == crate::GizmoHandleKind::Pivot)
        .expect("Pivot handle")
        .screen_pos;
    let with_pivot_key = Modifiers { edit_pivot: true, ..Default::default() };
    session.apply_input(ViewportInput::PointerDown { pos: pivot2, pan: false, modifiers: with_pivot_key });
    session.apply_input(ViewportInput::PointerMove { pos: Vec2::new(pivot2.x + 50.0, pivot2.y), modifiers: with_pivot_key });
    session.apply_input(ViewportInput::PointerUp { pos: Vec2::new(pivot2.x + 50.0, pivot2.y), modifiers: with_pivot_key });

    let n2 = session.scene.root.children.iter().find(|n| n.id == rect_id).unwrap();
    assert!(
        (n2.transform.anchor.x - 0.75).abs() < 0.05,
        "Anchor seharusnya bergeser ke ~0.75 saat edit_pivot ditahan, got {}",
        n2.transform.anchor.x
    );
}

#[test]
fn rotated_node_resize_pins_opposite_corner_with_offcenter_anchor() {
    let mut scene = Scene::new("RotatedResizePin", 1000, 1000, 30);
    let mut rect = Node::new("Box", Content::shape(ShapeGeometry::Rect))
        .with_frame(Frame::rect(300.0, 300.0, 200.0, 100.0));
    rect.transform.rotation = 45.0;
    rect.transform.anchor = Vec2::new(0.2, 0.8);
    let rect_id = rect.id;
    scene.root = scene.root.with_child(rect);

    let mut session = ViewportSession::new(scene, 1000, 1000);
    session.camera.zoom = 1.0;
    session.camera.pan = Vec2::ZERO;
    session.apply_input(ViewportInput::SelectNodes { ids: vec![rect_id] });

    let ov0 = session.overlay();
    let nw_before = ov0.selection_box.as_ref().unwrap().corners[0];
    let se_before = ov0.selection_box.as_ref().unwrap().corners[2];

    let mods = Modifiers { bypass_snap: true, ..Default::default() };
    session.apply_input(ViewportInput::PointerDown { pos: se_before, pan: false, modifiers: mods });
    session.apply_input(ViewportInput::PointerMove {
        pos: Vec2::new(se_before.x + 60.0, se_before.y + 40.0),
        modifiers: mods,
    });
    session.apply_input(ViewportInput::PointerUp {
        pos: Vec2::new(se_before.x + 60.0, se_before.y + 40.0),
        modifiers: mods,
    });

    let ov1 = session.overlay();
    let nw_after = ov1.selection_box.as_ref().unwrap().corners[0];
    let drift = ((nw_after.x - nw_before.x).powi(2) + (nw_after.y - nw_before.y).powi(2)).sqrt();
    assert!(
        drift < 0.5,
        "Sudut berlawanan (NW) bergeser saat resize objek terotasi + anchor off-center! drift={drift:.3}px"
    );
}

#[test]
fn pivot_drag_on_rotated_node_keeps_visual_position_fixed() {
    let mut scene = Scene::new("RotatedPivotDrag", 1000, 1000, 30);
    let mut rect = Node::new("Box", Content::shape(ShapeGeometry::Rect))
        .with_frame(Frame::rect(300.0, 300.0, 200.0, 100.0));
    rect.transform.rotation = 90.0;
    let rect_id = rect.id;
    scene.root = scene.root.with_child(rect);

    let mut session = ViewportSession::new(scene, 1000, 1000);
    session.camera.zoom = 1.0;
    session.camera.pan = Vec2::ZERO;
    session.apply_input(ViewportInput::SelectNodes { ids: vec![rect_id] });

    let ov0 = session.overlay();
    let corners_before = ov0.selection_box.as_ref().unwrap().corners;
    let pivot0 = ov0
        .handles
        .iter()
        .find(|h| h.kind == crate::GizmoHandleKind::Pivot)
        .unwrap()
        .screen_pos;

    let mods = Modifiers { edit_pivot: true, ..Default::default() };
    session.apply_input(ViewportInput::PointerDown { pos: pivot0, pan: false, modifiers: mods });
    session.apply_input(ViewportInput::PointerMove {
        pos: Vec2::new(pivot0.x + 25.0, pivot0.y + 40.0),
        modifiers: mods,
    });
    session.apply_input(ViewportInput::PointerUp {
        pos: Vec2::new(pivot0.x + 25.0, pivot0.y + 40.0),
        modifiers: mods,
    });

    let ov1 = session.overlay();
    let corners_after = ov1.selection_box.as_ref().unwrap().corners;
    for i in 0..4 {
        let d = ((corners_after[i].x - corners_before[i].x).powi(2)
            + (corners_after[i].y - corners_before[i].y).powi(2))
        .sqrt();
        assert!(
            d < 0.5,
            "Sudut #{i} meloncat {d:.3}px saat anchor digeser pada objek terotasi 90°!"
        );
    }
}

#[test]
fn smart_guides_skip_center_to_edge_noise_and_support_3obj_trailing_and_vertical_spacing() {
    let snap = SnapEngine::new(SnapConfig::default());

    // 1. Center↔Edge tidak boleh menarik magnet (objek B min_x = 300, objek A center = 302 -> tidak boleh snap!)
    let a = Rect2D::new(252.0, 100.0, 352.0, 180.0); // center_x = 302
    let b = Rect2D::new(300.0, 300.0, 400.0, 380.0); // min_x = 300, center_x = 350
    let res_noise = snap.snap_move(a, (1000, 1000), &[b], 1.0, false);
    assert!(
        res_noise.guides.is_empty(),
        "Center↔Edge seharusnya tidak memicu magnet, got {:?}",
        res_noise.guides
    );

    // 2. Equal Spacing 3 objek pola ujung kanan: A(100..180), B(210..290) [gap=30], M(322..402) -> snap ke 320!
    let ra = Rect2D::new(100.0, 200.0, 180.0, 260.0);
    let rb = Rect2D::new(210.0, 200.0, 290.0, 260.0);
    let rm = Rect2D::new(322.0, 200.0, 402.0, 260.0);
    let res_trail = snap.snap_move(rm, (1000, 1000), &[ra, rb], 1.0, false);
    assert!((res_trail.adjustment.x - (-2.0)).abs() < 1e-3, "expected dx=-2, got {}", res_trail.adjustment.x);
    let eq_count = res_trail.guides.iter().filter(|g| g.kind == GuideKind::EqualSpacing).count();
    assert_eq!(eq_count, 2, "Harus menampilkan 2 garis celah equal spacing untuk 3 objek");

    // 3. Equal Spacing Vertikal 3 objek pola ujung bawah: A(y:100..160), B(y:184..244) [gap=24], M(y:270..330) -> snap ke 268!
    let va = Rect2D::new(200.0, 100.0, 300.0, 160.0);
    let vb = Rect2D::new(200.0, 184.0, 300.0, 244.0);
    let vm = Rect2D::new(200.0, 270.0, 300.0, 330.0);
    let res_v = snap.snap_move(vm, (1000, 1000), &[va, vb], 1.0, false);
    assert!((res_v.adjustment.y - (-2.0)).abs() < 1e-3, "expected dy=-2, got {}", res_v.adjustment.y);
    let eq_v_count = res_v.guides.iter().filter(|g| g.kind == GuideKind::EqualSpacing).count();
    assert_eq!(eq_v_count, 2, "Harus menampilkan 2 garis celah equal spacing vertikal");
}

#[test]
fn shrink_past_minimum_clamps_cleanly_without_popping_back_to_original_size() {
    let mut scene = Scene::new("ShrinkClampTest", 1920, 1080, 30);
    let mut td = rona_core::TextDoc::plain("Judul Besar");
    td.font_size = 96.0;
    let txt = Node::new(
        "Judul",
        Content::Text(td),
    )
    .with_frame(Frame::rect(400.0, 300.0, 600.0, 140.0));
    let tid = txt.id;
    scene.root = scene.root.with_child(txt);

    let mut session = ViewportSession::new(scene, 1280, 720);
    session.camera.zoom = 1.0;
    session.camera.pan = Vec2::ZERO;
    session.apply_input(ViewportInput::SelectNodes { ids: vec![tid] });

    let ov0 = session.overlay();
    let se = ov0
        .handles
        .iter()
        .find(|h| h.kind == crate::GizmoHandleKind::SouthEast)
        .expect("SE handle")
        .screen_pos;
    let nw = ov0
        .handles
        .iter()
        .find(|h| h.kind == crate::GizmoHandleKind::NorthWest)
        .expect("NW handle")
        .screen_pos;

    let mods = Modifiers { bypass_snap: true, ..Default::default() };
    session.apply_input(ViewportInput::PointerDown { pos: se, pan: false, modifiers: mods });

    // Tarik sudut SE tepat ke dekat NW (~12px) → harus tetap kecil, tidak meloncat kembali ke 600px
    let near_nw = Vec2::new(nw.x + 12.0, nw.y + 4.0);
    session.apply_input(ViewportInput::PointerMove { pos: near_nw, modifiers: mods });
    let after_tiny = session.scene.root.children.iter().find(|n| n.id == tid).unwrap();
    let w_tiny = match after_tiny.frame.width.value {
        Length::Px(w) => w,
        _ => panic!("expected px width"),
    };
    assert!(
        w_tiny < 40.0,
        "lebar frame saat sangat kecil harus tetap kecil, bukan membesar kembali: {w_tiny}"
    );

    // Tarik sudut SE melewati sudut NW (negatif) → kotak Area Type ter-flip bersih menyeberangi NW,
    // sudut SE lama tetap menempel ke sisi NW yang dipin dan tidak memantul ke kanan!
    let far_past_nw = Vec2::new(nw.x - 180.0, nw.y - 42.0);
    session.apply_input(ViewportInput::PointerMove { pos: far_past_nw, modifiers: mods });
    let ov_flipped = session.overlay();
    let flipped_rect = ov_flipped.selection_box.expect("selection box").screen_rect;
    assert!(
        (flipped_rect.max_x - nw.x).abs() < 2.0,
        "tepi kanan kotak flip harus tepat menempel di NW.x ({}), got {}",
        nw.x,
        flipped_rect.max_x
    );
    assert!(
        flipped_rect.min_x < nw.x - 50.0,
        "kotak harus menyeberang ke kiri NW setelah flip, min_x={} vs nw.x={}",
        flipped_rect.min_x,
        nw.x
    );

    // Geser ke bawah sementara X masih di kiri NW → kotak tetap ter-flip di kiri NW (tepi kanan == NW.x)
    let cross_axis = Vec2::new(nw.x - 120.0, se.y + 80.0);
    session.apply_input(ViewportInput::PointerMove { pos: cross_axis, modifiers: mods });
    let ov_cross = session.overlay();
    let cross_rect = ov_cross.selection_box.expect("selection box").screen_rect;
    assert!(
        (cross_rect.max_x - nw.x).abs() < 2.0 && cross_rect.min_x < nw.x - 40.0,
        "flip X harus tetap menempel di kiri NW ({}), got [{}, {}]",
        nw.x,
        cross_rect.min_x,
        cross_rect.max_x
    );
}

#[test]
fn effect_and_locked_nodes_are_click_through_in_viewport() {
    let mut scene = Scene::new("EffectClickThrough", 1920, 1080, 30);
    let shape = Node::new("Kotak", Content::shape(ShapeGeometry::Rect))
        .with_frame(Frame::rect(200.0, 200.0, 300.0, 200.0));
    let shape_id = shape.id;

    let mut locked_top = Node::new("Terkunci", Content::shape(ShapeGeometry::Rect))
        .with_frame(Frame::rect(150.0, 150.0, 400.0, 300.0));
    locked_top.locked = true;

    let fx = Node::new(
        "BlurFull",
        Content::Effect(rona_core::EffectSpec::new("base:gaussian_blur")),
    )
    .with_frame(Frame::rect(0.0, 0.0, 1920.0, 1080.0));

    scene.root = scene.root.with_child(shape).with_child(locked_top).with_child(fx);

    let mut session = ViewportSession::new(scene, 1280, 720);
    session.camera.zoom = 1.0;
    session.camera.pan = Vec2::ZERO;

    let target_pt = session.camera.world_to_screen(Vec2::new(350.0, 300.0));
    // Hover harus langsung menembus Effect & layer terkunci menuju Kotak di bawahnya
    session.apply_input(ViewportInput::PointerMove { pos: target_pt, modifiers: Modifiers::default() });
    assert_eq!(session.gizmo.hovered, Some(shape_id), "hover harus tembus Effect & locked");

    // Klik harus memilih Kotak, bukan Effect atau layer terkunci
    session.apply_input(ViewportInput::PointerDown { pos: target_pt, pan: false, modifiers: Modifiers::default() });
    assert_eq!(session.gizmo.selected, vec![shape_id], "klik harus memilih Kotak di bawah Effect");

    // Klik di area kosong (masih dalam area Effect 1920x1080) harus membersihkan seleksi, bukan memilih Effect
    let empty_pt = session.camera.world_to_screen(Vec2::new(50.0, 50.0));
    session.apply_input(ViewportInput::PointerUp { pos: target_pt, modifiers: Modifiers::default() });
    session.apply_input(ViewportInput::PointerDown { pos: empty_pt, pan: false, modifiers: Modifiers::default() });
    assert!(session.gizmo.selected.is_empty(), "klik di atas Effect kosong tidak boleh menyeleksi Effect");
}

#[test]
fn text_corner_resize_diagonal_projection_tracks_mouse_tightly() {
    let mut scene = Scene::new("TextDiagTrack", 1920, 1080, 30);
    let mut td = rona_core::TextDoc::plain("Teks Lebar Sekali");
    td.font_size = 48.0;
    let txt = Node::new("TeksLebar", Content::Text(td))
        .with_frame(Frame::rect(200.0, 200.0, 320.0, 64.0));
    let tid = txt.id;
    scene.root = scene.root.with_child(txt);

    let mut session = ViewportSession::new(scene, 1280, 720);
    session.camera.zoom = 1.0;
    session.camera.pan = Vec2::ZERO;
    session.apply_input(ViewportInput::SelectNodes { ids: vec![tid] });

    let ov0 = session.overlay();
    let se = ov0
        .handles
        .iter()
        .find(|h| h.kind == crate::GizmoHandleKind::SouthEast)
        .unwrap()
        .screen_pos;
    let mods = Modifiers { bypass_snap: true, ..Default::default() };
    session.apply_input(ViewportInput::PointerDown { pos: se, pan: false, modifiers: mods });
    // Geser (+40, +40): dengan proyeksi diagonal, lebar harus tumbuh ~+46px (sekitar 366px), BUKAN meloncat +200px (520px)!
    session.apply_input(ViewportInput::PointerMove {
        pos: Vec2::new(se.x + 40.0, se.y + 40.0),
        modifiers: mods,
    });
    let after = session.scene.root.children.iter().find(|n| n.id == tid).unwrap();
    let w = match after.frame.width.value {
        Length::Px(v) => v,
        _ => panic!("expected px"),
    };
    assert!(
        w > 345.0 && w < 390.0,
        "lebar teks harus menempel dekat posisi mouse (~366px), bukan meloncat jauh: got {w:.1}"
    );
}

#[test]
fn rotated_cursor_small_box_edge_hiding_and_move_deadzone() {
    let mut scene = Scene::new("CursorAndDeadzone", 1000, 1000, 30);
    let mut big = Node::new("Rot90", Content::shape(ShapeGeometry::Rect))
        .with_frame(Frame::rect(200.0, 200.0, 160.0, 100.0));
    big.transform.rotation = 90.0;
    let big_id = big.id;

    let tiny = Node::new("Tiny", Content::shape(ShapeGeometry::Rect))
        .with_frame(Frame::rect(500.0, 500.0, 20.0, 20.0));
    let tiny_id = tiny.id;
    scene.root = scene.root.with_child(big).with_child(tiny);

    let mut session = ViewportSession::new(scene, 1000, 1000);
    session.camera.zoom = 1.0;
    session.camera.pan = Vec2::ZERO;

    // 1. Objek terotasi 90° → handle North harus pakai kursor ResizeEW (horizontal)
    session.apply_input(ViewportInput::SelectNodes { ids: vec![big_id] });
    let ov_rot = session.overlay();
    let north = ov_rot
        .handles
        .iter()
        .find(|h| h.kind == crate::GizmoHandleKind::North)
        .expect("North handle");
    assert_eq!(north.cursor, crate::CursorHint::ResizeEw, "handle North pada rotasi 90° harus ResizeEW");

    // 2. Objek kecil 20x20 → edge handles N/S/E/W disembunyikan agar tidak menumpuk
    session.apply_input(ViewportInput::SelectNodes { ids: vec![tiny_id] });
    let ov_tiny = session.overlay();
    let has_edges = ov_tiny.handles.iter().any(|h| {
        matches!(
            h.kind,
            crate::GizmoHandleKind::North
                | crate::GizmoHandleKind::South
                | crate::GizmoHandleKind::East
                | crate::GizmoHandleKind::West
        )
    });
    assert!(!has_edges, "kotak 20x20 tidak boleh menampilkan edge handles yang menumpuk");

    // 3. Move deadzone 3px: goyangan 1.5px saat klik tidak boleh memindahkan objek
    let center = session.camera.world_to_screen(Vec2::new(280.0, 250.0));
    session.apply_input(ViewportInput::SelectNodes { ids: vec![big_id] });
    let x0 = match session.scene.root.children[0].frame.x { Length::Px(v) => v, _ => 0.0 };
    session.apply_input(ViewportInput::PointerDown { pos: center, pan: false, modifiers: Modifiers::default() });
    session.apply_input(ViewportInput::PointerMove { pos: Vec2::new(center.x + 1.5, center.y + 1.0), modifiers: Modifiers::default() });
    let x_jitter = match session.scene.root.children[0].frame.x { Length::Px(v) => v, _ => 0.0 };
    assert!((x_jitter - x0).abs() < 1e-4, "goyangan <3px tidak boleh menggeser objek");
    session.apply_input(ViewportInput::PointerMove { pos: Vec2::new(center.x + 15.0, center.y), modifiers: Modifiers { bypass_snap: true, ..Default::default() } });
    let x_moved = match session.scene.root.children[0].frame.x { Length::Px(v) => v, _ => 0.0 };
    assert!((x_moved - (x0 + 15.0)).abs() < 0.5, "drag >3px harus menggeser objek secara mulus");
}

#[test]
fn figma_pointer_locked_flip_on_rotated_offcenter_rect_and_point_type() {
    // 1. Kotak terotasi 35° dengan anchor off-center (0.2, 0.8):
    //    Tarik sudut SE melewati sudut NW → flip X & Y, NW tetap diam, sudut SE menempel 1:1 ke pointer!
    let mut scene = Scene::new("PointerLockedFlip", 1280, 720, 30);
    let mut r = Node::new("RotRect", Content::shape(ShapeGeometry::Rect))
        .with_frame(Frame::rect(400.0, 260.0, 200.0, 120.0));
    r.transform.rotation = 35.0;
    r.transform.anchor = Vec2::new(0.2, 0.8);
    let rid = r.id;

    let mut pt_doc = rona_core::TextDoc::plain("Lorem Ipsum");
    pt_doc.font_size = 60.0;
    let pt = Node::new("PointText", Content::Text(pt_doc))
        .with_frame(Frame::at(200.0, 200.0));
    let ptid = pt.id;

    scene.root = scene.root.with_child(r).with_child(pt);

    let mut sess = ViewportSession::new(scene, 1280, 720);
    sess.camera.zoom = 1.0;
    sess.camera.pan = Vec2::ZERO;
    let mods = Modifiers { bypass_snap: true, ..Default::default() };

    sess.apply_input(ViewportInput::SelectNodes { ids: vec![rid] });
    let ov0 = sess.overlay();
    let [nw0, _ne0, se0, _sw0] = ov0.selection_box.as_ref().unwrap().corners;

    // Tarik SE melewati NW ke seberang berlawanan: pointer = nw0 - (se0 - nw0) * 0.5
    let target_ptr = Vec2::new(
        nw0.x - (se0.x - nw0.x) * 0.5,
        nw0.y - (se0.y - nw0.y) * 0.5,
    );
    sess.apply_input(ViewportInput::PointerDown { pos: se0, pan: false, modifiers: mods });
    sess.apply_input(ViewportInput::PointerMove { pos: target_ptr, modifiers: mods });

    let node_after = sess.scene.root.children.iter().find(|n| n.id == rid).unwrap();
    assert!(node_after.transform.scale.x < 0.0, "scale.x harus negatif setelah flip X");
    assert!(node_after.transform.scale.y < 0.0, "scale.y harus negatif setelah flip Y");

    let ov1 = sess.overlay();
    let [nw1, _ne1, se1, _sw1] = ov1.selection_box.as_ref().unwrap().corners;
    assert!(
        (nw1.x - nw0.x).abs() < 1.0 && (nw1.y - nw0.y).abs() < 1.0,
        "sudut NW yang dipin harus diam di ({}, {}), got ({}, {})",
        nw0.x, nw0.y, nw1.x, nw1.y
    );
    assert!(
        (se1.x - target_ptr.x).abs() < 1.0 && (se1.y - target_ptr.y).abs() < 1.0,
        "sudut SE yang ditarik harus menempel 1:1 di pointer ({}, {}), got ({}, {})",
        target_ptr.x, target_ptr.y, se1.x, se1.y
    );
    sess.apply_input(ViewportInput::PointerUp { pos: target_ptr, modifiers: mods });

    // 2. Point Type (gaya Illustrator): stretch vertikal via handle South & flip horizontal via East
    sess.apply_input(ViewportInput::SelectNodes { ids: vec![ptid] });
    let ov_pt0 = sess.overlay();
    let r0 = ov_pt0.selection_box.as_ref().unwrap().screen_rect;
    let south0 = ov_pt0.handles.iter().find(|h| h.kind == crate::GizmoHandleKind::South).unwrap().screen_pos;
    let target_south = Vec2::new(south0.x, south0.y + r0.height());
    sess.apply_input(ViewportInput::PointerDown { pos: south0, pan: false, modifiers: mods });
    sess.apply_input(ViewportInput::PointerMove { pos: target_south, modifiers: mods });
    sess.apply_input(ViewportInput::PointerUp { pos: target_south, modifiers: mods });

    let pt_after = sess.scene.root.children.iter().find(|n| n.id == ptid).unwrap();
    assert!(pt_after.frame.width.is_auto(), "Point Type width harus tetap Auto");
    assert!(pt_after.frame.height.is_auto(), "Point Type height harus tetap Auto");
    assert!((pt_after.transform.scale.x - 1.0).abs() < 0.05, "scale.x harus tetap ~1.0, got {}", pt_after.transform.scale.x);
    assert!((pt_after.transform.scale.y - 2.0).abs() < 0.1, "scale.y harus ~2.0, got {}", pt_after.transform.scale.y);

    // Flip Point Type ke kiri lewat handle East melewati tepi West
    let ov_pt1 = sess.overlay();
    let r1 = ov_pt1.selection_box.as_ref().unwrap().screen_rect;
    let east1 = ov_pt1.handles.iter().find(|h| h.kind == crate::GizmoHandleKind::East).unwrap().screen_pos;
    let target_flip_left = Vec2::new(r1.min_x - r1.width() * 0.5, east1.y);
    sess.apply_input(ViewportInput::PointerDown { pos: east1, pan: false, modifiers: mods });
    sess.apply_input(ViewportInput::PointerMove { pos: target_flip_left, modifiers: mods });
    sess.apply_input(ViewportInput::PointerUp { pos: target_flip_left, modifiers: mods });

    let pt_flipped = sess.scene.root.children.iter().find(|n| n.id == ptid).unwrap();
    assert!(
        pt_flipped.transform.scale.x < -0.4 && pt_flipped.transform.scale.x > -0.6,
        "Point Type scale.x harus ~ -0.5 setelah flip horizontal, got {}",
        pt_flipped.transform.scale.x
    );
    let ov_pt2 = sess.overlay();
    let r2 = ov_pt2.selection_box.as_ref().unwrap().screen_rect;
    assert!(
        (r2.max_x - r1.min_x).abs() < 1.5,
        "tepi West yang dipin harus tetap di {}, got max_x={}",
        r1.min_x, r2.max_x
    );
    assert!(
        (r2.min_x - target_flip_left.x).abs() < 1.5,
        "handle East yang ditarik harus menempel di pointer {}, got min_x={}",
        target_flip_left.x, r2.min_x
    );
}

#[test]
fn play_mode_hides_all_overlay_controls_and_blocks_canvas_selection_until_paused() {
    let mut scene = Scene::new("PlayModeTest", 1280, 720, 30);
    let mut rect = Node::new("Box", Content::shape(ShapeGeometry::Rect));
    rect.frame = Frame::rect(200.0, 150.0, 300.0, 200.0);
    let rid = rect.id;
    scene.root.children.push(rect);

    let mut sess = ViewportSession::new(scene, 1280, 720);
    sess.camera.zoom = 1.0;
    sess.camera.pan = Vec2::ZERO;
    sess.apply_input(ViewportInput::SelectNodes { ids: vec![rid] });

    // Sebelum play: selection box & handles tampil penuh
    let ov_paused = sess.overlay();
    assert!(ov_paused.selection_box.is_some());
    assert!(!ov_paused.handles.is_empty());

    // Masuk mode Play: seluruh kontrol overlay hilang
    sess.apply_input(ViewportInput::SetPlaying { playing: true });
    let ov_play = sess.overlay();
    assert!(ov_play.selection_box.is_none());
    assert!(ov_play.hover_outline.is_none());
    assert!(ov_play.handles.is_empty());
    assert!(ov_play.guides.is_empty());
    assert!(ov_play.member_outlines.is_empty());
    assert!(ov_play.marquee_rect.is_none());
    assert!(ov_play.hud.is_none());
    assert_eq!(ov_play.cursor, crate::CursorHint::Default);

    // Klik di luar maupun di atas objek saat Play tidak mengubah seleksi atau menggeser objek
    let mods = Modifiers::default();
    let evs = sess.apply_input(ViewportInput::PointerDown {
        pos: Vec2::new(10.0, 10.0),
        pan: false,
        modifiers: mods,
    });
    assert!(evs.iter().all(|e| !matches!(e, ViewportEvent::SelectionChanged { .. })));
    assert_eq!(sess.gizmo.selected, vec![rid]);

    // Pause: kontrol seleksi & handles langsung kembali tampil
    sess.apply_input(ViewportInput::SetPlaying { playing: false });
    let ov_resumed = sess.overlay();
    assert!(ov_resumed.selection_box.is_some());
    assert!(!ov_resumed.handles.is_empty());
}

#[test]
fn vector_edit_mode_end_to_end() {
    let mut scene = Scene::new("VectorEditTest", 1280, 720, 30);
    let mut rect = Node::new("Card", Content::shape(ShapeGeometry::Rect));
    rect.frame = Frame::rect(200.0, 150.0, 300.0, 200.0);
    let rid = rect.id;
    scene.root.children.push(rect);

    let mut sess = ViewportSession::new(scene, 1280, 720);
    sess.camera.zoom = 1.0;
    sess.camera.pan = Vec2::ZERO;

    // 1. Enter Vector Edit Mode -> auto-converts Rect to Path with 4-vertex VectorNetwork
    let evs = sess.apply_input(ViewportInput::EnterVectorEdit {
        node_id: rid,
        tool: None,
    });
    assert!(evs.iter().any(|e| matches!(
        e,
        ViewportEvent::VectorEditChanged {
            node_id: Some(id),
            tool: Some(crate::VectorEditTool::Move)
        } if *id == rid
    )));

    let ov = sess.overlay();
    assert!(ov.selection_box.is_none(), "OBB gizmo hidden in vector edit mode");
    assert!(ov.handles.is_empty(), "Transform handles hidden in vector edit mode");
    let ve_ov = ov.vector_edit.expect("vector_edit overlay present");
    assert_eq!(ve_ov.node_id, rid);
    assert_eq!(ve_ov.vertices.len(), 4);
    assert_eq!(ve_ov.segments.len(), 4);

    // 2. Move tool: drag vertex 0 by (+20, +15)
    let v0_screen = ve_ov.vertices[0].screen_pos;
    let mods = Modifiers::default();
    sess.apply_input(ViewportInput::PointerDown {
        pos: v0_screen,
        pan: false,
        modifiers: mods,
    });
    sess.apply_input(ViewportInput::PointerMove {
        pos: Vec2::new(v0_screen.x + 20.0, v0_screen.y + 15.0),
        modifiers: mods,
    });
    let up_evs = sess.apply_input(ViewportInput::PointerUp {
        pos: Vec2::new(v0_screen.x + 20.0, v0_screen.y + 15.0),
        modifiers: mods,
    });
    assert!(up_evs.iter().any(|e| matches!(
        e,
        ViewportEvent::VectorNetworkCommitted { node_id } if *node_id == rid
    )));

    let ov_after_move = sess.overlay();
    let v0_moved = ov_after_move.vector_edit.as_ref().unwrap().vertices[0].screen_pos;
    assert!((v0_moved.x - (v0_screen.x + 20.0)).abs() < 0.5);
    assert!((v0_moved.y - (v0_screen.y + 15.0)).abs() < 0.5);

    // 3. SetSelectedVertexRadius -> updates vertex 0 corner_radius
    let rad_evs = sess.apply_input(ViewportInput::SetSelectedVertexRadius { radius: 18.0 });
    assert!(rad_evs.iter().any(|e| matches!(
        e,
        ViewportEvent::VectorNetworkCommitted { node_id } if *node_id == rid
    )));
    let ov_rad = sess.overlay();
    assert!((ov_rad.vector_edit.as_ref().unwrap().vertices[0].corner_radius - 18.0).abs() < 0.01);

    // 4. Cut tool: split top segment (midpoint between v0 and v1) -> 5 vertices, 5 segments
    sess.apply_input(ViewportInput::SetVectorTool {
        tool: crate::VectorEditTool::Cut,
    });
    let seg0 = &ov_rad.vector_edit.as_ref().unwrap().segments[0];
    let mid = Vec2::new((seg0.p0.x + seg0.p3.x) * 0.5, (seg0.p0.y + seg0.p3.y) * 0.5);
    let cut_evs = sess.apply_input(ViewportInput::PointerDown {
        pos: mid,
        pan: false,
        modifiers: mods,
    });
    assert!(cut_evs.iter().any(|e| matches!(
        e,
        ViewportEvent::VectorNetworkCommitted { node_id } if *node_id == rid
    )));
    let ov_cut = sess.overlay();
    assert_eq!(ov_cut.vector_edit.as_ref().unwrap().vertices.len(), 5);
    assert_eq!(ov_cut.vector_edit.as_ref().unwrap().segments.len(), 5);

    // 5. Pen tool: click empty space -> adds 6th vertex
    sess.apply_input(ViewportInput::SetVectorTool {
        tool: crate::VectorEditTool::Pen,
    });
    sess.apply_input(ViewportInput::PointerDown {
        pos: Vec2::new(600.0, 260.0),
        pan: false,
        modifiers: mods,
    });
    sess.apply_input(ViewportInput::PointerUp {
        pos: Vec2::new(600.0, 260.0),
        modifiers: mods,
    });
    let ov_pen = sess.overlay();
    assert_eq!(ov_pen.vector_edit.as_ref().unwrap().vertices.len(), 6);

    // 6. Exit Vector Edit Mode -> overlay.vector_edit is None & normal OBB returns
    let exit_evs = sess.apply_input(ViewportInput::ExitVectorEdit);
    assert!(exit_evs.iter().any(|e| matches!(
        e,
        ViewportEvent::VectorEditChanged {
            node_id: None,
            tool: None
        }
    )));
    let ov_exit = sess.overlay();
    assert!(ov_exit.vector_edit.is_none());
    assert!(ov_exit.selection_box.is_some());
}

#[test]
fn vector_edit_lasso_constrain_and_mirroring() {
    let mut scene = Scene::new("LassoTest", 1280, 720, 30);
    let mut rect = Node::new("Box", Content::shape(ShapeGeometry::Rect));
    rect.frame = Frame::rect(200.0, 150.0, 300.0, 200.0);
    let rid = rect.id;
    scene.root.children.push(rect);

    let mut sess = ViewportSession::new(scene, 1280, 720);
    sess.camera.zoom = 1.0;
    sess.camera.pan = Vec2::ZERO;
    sess.apply_input(ViewportInput::EnterVectorEdit {
        node_id: rid,
        tool: Some(crate::VectorEditTool::Lasso),
    });

    let ov0 = sess.overlay();
    let verts = &ov0.vector_edit.as_ref().unwrap().vertices;
    // Top two vertices are v0 (200, 150) and v1 (500, 150)
    let v0 = verts[0].screen_pos;
    let v1 = verts[1].screen_pos;

    // 1. Draw lasso polygon around top two vertices only
    let mods = Modifiers::default();
    sess.apply_input(ViewportInput::PointerDown {
        pos: Vec2::new(v0.x - 20.0, v0.y - 20.0),
        pan: false,
        modifiers: mods,
    });
    sess.apply_input(ViewportInput::PointerMove {
        pos: Vec2::new(v1.x + 20.0, v1.y - 20.0),
        modifiers: mods,
    });
    sess.apply_input(ViewportInput::PointerMove {
        pos: Vec2::new(v1.x + 20.0, v1.y + 20.0),
        modifiers: mods,
    });
    sess.apply_input(ViewportInput::PointerMove {
        pos: Vec2::new(v0.x - 20.0, v0.y + 20.0),
        modifiers: mods,
    });
    // While dragging, lasso_polygon is populated for canvas preview
    let ov_mid = sess.overlay();
    assert!(ov_mid.vector_edit.as_ref().unwrap().lasso_polygon.len() >= 4);

    sess.apply_input(ViewportInput::PointerUp {
        pos: Vec2::new(v0.x - 20.0, v0.y + 20.0),
        modifiers: mods,
    });
    let ov_after = sess.overlay();
    let ve = ov_after.vector_edit.as_ref().unwrap();
    assert!(ve.lasso_polygon.is_empty());
    assert_eq!(ve.selected_vertices, vec![0, 1]);

    // 2. Shift-constrained drag of selected vertices (move +35 x, +10 y -> locks to +35 x, 0 y)
    let shift = Modifiers {
        constrain: true,
        ..Default::default()
    };
    sess.apply_input(ViewportInput::PointerDown {
        pos: v0,
        pan: false,
        modifiers: Modifiers::default(),
    });
    sess.apply_input(ViewportInput::PointerMove {
        pos: Vec2::new(v0.x + 35.0, v0.y + 10.0),
        modifiers: shift,
    });
    sess.apply_input(ViewportInput::PointerUp {
        pos: Vec2::new(v0.x + 35.0, v0.y + 10.0),
        modifiers: shift,
    });
    let ov_shifted = sess.overlay();
    let v0_new = ov_shifted.vector_edit.as_ref().unwrap().vertices[0].screen_pos;
    assert!((v0_new.x - (v0.x + 35.0)).abs() < 0.5);
    assert!((v0_new.y - v0.y).abs() < 0.5, "Shift constrain should lock Y delta to 0");

    // 3. SetSelectedVertexMirroring updates mirroring on both selected vertices
    let m_evs = sess.apply_input(ViewportInput::SetSelectedVertexMirroring {
        mirroring: rona_core::HandleMirroring::Angle,
    });
    assert!(m_evs.iter().any(|e| matches!(
        e,
        ViewportEvent::VectorNetworkCommitted { node_id } if *node_id == rid
    )));
    let ov_mir = sess.overlay();
    assert_eq!(
        ov_mir.vector_edit.as_ref().unwrap().vertices[0].mirroring,
        rona_core::HandleMirroring::Angle
    );
    assert_eq!(
        ov_mir.vector_edit.as_ref().unwrap().vertices[1].mirroring,
        rona_core::HandleMirroring::Angle
    );
}

#[test]
fn vector_edit_paint_shape_builder_and_variable_width() {
    let mut scene = Scene::new("Stage3Test", 1280, 720, 30);
    // Buat 2 kotak bersebelahan dengan dinding tengah di x=100
    let mut net = rona_core::VectorNetwork::new();
    let v0 = net.add_vertex(0.0, 0.0, 0.0);
    let v1 = net.add_vertex(100.0, 0.0, 0.0);
    let v2 = net.add_vertex(200.0, 0.0, 0.0);
    let v3 = net.add_vertex(200.0, 100.0, 0.0);
    let v4 = net.add_vertex(100.0, 100.0, 0.0);
    let v5 = net.add_vertex(0.0, 100.0, 0.0);
    net.add_segment(v0, v1, Vec2::ZERO, Vec2::ZERO);
    net.add_segment(v1, v2, Vec2::ZERO, Vec2::ZERO);
    net.add_segment(v2, v3, Vec2::ZERO, Vec2::ZERO);
    net.add_segment(v3, v4, Vec2::ZERO, Vec2::ZERO);
    net.add_segment(v4, v5, Vec2::ZERO, Vec2::ZERO);
    net.add_segment(v5, v0, Vec2::ZERO, Vec2::ZERO);
    net.add_segment(v1, v4, Vec2::ZERO, Vec2::ZERO);

    let d_str = net.to_svg_path();
    let mut path_node = Node::new(
        "DualBox",
        Content::Shape { geometry: ShapeGeometry::Path {
            d: rona_core::Bindable::static_val(d_str),
            view_box: Some([0.0, 0.0, 200.0, 100.0]),
            trim_start: 0.0,
            trim_end: 1.0,
            trim_offset: 0.0,
            fill_rule: rona_core::FillRule::NonZero,
            network: Some(net),
        }, morph: None },
    );
    path_node.frame = Frame::rect(100.0, 100.0, 200.0, 100.0);
    let nid = path_node.id;
    scene.root.children.push(path_node);

    let mut sess = ViewportSession::new(scene, 1280, 720);
    sess.camera.zoom = 1.0;
    sess.camera.pan = Vec2::ZERO;
    let mods = Modifiers::default();

    // 1. Paint tool: click left face (150, 150) toggles its fill off
    sess.apply_input(ViewportInput::EnterVectorEdit {
        node_id: nid,
        tool: Some(crate::VectorEditTool::Paint),
    });
    let ov_paint0 = sess.overlay();
    assert_eq!(ov_paint0.vector_edit.as_ref().unwrap().regions.len(), 2);
    let evs = sess.apply_input(ViewportInput::PointerDown {
        pos: Vec2::new(150.0, 150.0),
        pan: false,
        modifiers: mods,
    });
    assert!(evs.iter().any(|e| matches!(e, ViewportEvent::VectorNetworkCommitted { .. })));
    let ov_paint1 = sess.overlay();
    assert_eq!(
        ov_paint1.vector_edit.as_ref().unwrap().regions.iter().filter(|r| r.filled).count(),
        1
    );

    // 2. Shape Builder tool: drag from left face (150, 150) to right face (250, 150) merges them
    sess.apply_input(ViewportInput::SetVectorTool {
        tool: crate::VectorEditTool::ShapeBuilder,
    });
    sess.apply_input(ViewportInput::PointerDown {
        pos: Vec2::new(150.0, 150.0),
        pan: false,
        modifiers: mods,
    });
    sess.apply_input(ViewportInput::PointerMove {
        pos: Vec2::new(250.0, 150.0),
        modifiers: mods,
    });
    let merge_evs = sess.apply_input(ViewportInput::PointerUp {
        pos: Vec2::new(250.0, 150.0),
        modifiers: mods,
    });
    assert!(merge_evs.iter().any(|e| matches!(e, ViewportEvent::VectorNetworkCommitted { .. })));
    let ov_merged = sess.overlay();
    assert_eq!(ov_merged.vector_edit.as_ref().unwrap().regions.len(), 1);

    // 3. Variable Width tool: click top segment (150, 100) and drag outward to (150, 82)
    sess.apply_input(ViewportInput::SetVectorTool {
        tool: crate::VectorEditTool::VariableWidth,
    });
    sess.apply_input(ViewportInput::PointerDown {
        pos: Vec2::new(150.0, 100.0),
        pan: false,
        modifiers: mods,
    });
    sess.apply_input(ViewportInput::PointerMove {
        pos: Vec2::new(150.0, 82.0),
        modifiers: mods,
    });
    let vw_evs = sess.apply_input(ViewportInput::PointerUp {
        pos: Vec2::new(150.0, 82.0),
        modifiers: mods,
    });
    assert!(vw_evs.iter().any(|e| matches!(e, ViewportEvent::VectorNetworkCommitted { .. })));
    let ov_vw = sess.overlay();
    let handles = &ov_vw.vector_edit.as_ref().unwrap().width_handles;
    assert_eq!(handles.len(), 1);
    assert!(handles[0].width > 30.0);
}

#[test]
fn vector_edit_move_mode_shows_all_bezier_handles_and_supports_double_click_and_alt_pull() {
    let mut scene = Scene::new("HandleMoveTest", 1280, 720, 30);
    let mut rect = Node::new("Box", Content::shape(ShapeGeometry::Rect));
    rect.frame = Frame::rect(200.0, 150.0, 300.0, 200.0);
    let rid = rect.id;
    scene.root.children.push(rect);

    let mut sess = ViewportSession::new(scene, 1280, 720);
    sess.camera.zoom = 1.0;
    sess.camera.pan = Vec2::ZERO;
    sess.apply_input(ViewportInput::EnterVectorEdit {
        node_id: rid,
        tool: Some(crate::VectorEditTool::Move),
    });

    let ov0 = sess.overlay();
    let v0 = ov0.vector_edit.as_ref().unwrap().vertices[0].screen_pos;
    assert!(ov0.vector_edit.as_ref().unwrap().handles.is_empty());

    // 1. Double-click vertex 0 in Move mode -> pops out 2 mirrored Bezier handles immediately
    let dc_evs = sess.apply_input(ViewportInput::DoubleClick { pos: v0 });
    assert!(dc_evs.iter().any(|e| matches!(e, ViewportEvent::VectorNetworkCommitted { .. })));
    let ov1 = sess.overlay();
    let h1 = &ov1.vector_edit.as_ref().unwrap().handles;
    assert_eq!(h1.len(), 2, "double-click vertex must create 2 Bezier handles");

    // 2. Click empty space in Move mode -> blur / auto-exits Vector Edit cleanly
    let mods = Modifiers::default();
    sess.apply_input(ViewportInput::PointerDown {
        pos: Vec2::new(20.0, 20.0),
        pan: false,
        modifiers: mods,
    });
    sess.apply_input(ViewportInput::PointerUp {
        pos: Vec2::new(20.0, 20.0),
        modifiers: mods,
    });
    assert!(sess.overlay().vector_edit.is_none(), "clicking empty canvas must blur/exit Vector Edit");

    // 2b. Re-enter Vector Edit Move mode (no vertex selected) -> handles STILL stay visible & draggable
    sess.apply_input(ViewportInput::EnterVectorEdit {
        node_id: rid,
        tool: Some(crate::VectorEditTool::Move),
    });
    let ov2 = sess.overlay();
    assert_eq!(ov2.vector_edit.as_ref().unwrap().handles.len(), 2);

    // 3. Drag a handle directly in Move mode with Alt (from_center) -> breaks mirroring & moves handle
    let target_h = ov2.vector_edit.as_ref().unwrap().handles[0].handle_pos;
    let alt_mods = Modifiers {
        from_center: true,
        ..Default::default()
    };
    sess.apply_input(ViewportInput::PointerDown {
        pos: target_h,
        pan: false,
        modifiers: alt_mods,
    });
    sess.apply_input(ViewportInput::PointerMove {
        pos: Vec2::new(target_h.x + 25.0, target_h.y - 15.0),
        modifiers: alt_mods,
    });
    sess.apply_input(ViewportInput::PointerUp {
        pos: Vec2::new(target_h.x + 25.0, target_h.y - 15.0),
        modifiers: alt_mods,
    });
    let ov3 = sess.overlay();
    assert_eq!(
        ov3.vector_edit.as_ref().unwrap().vertices[0].mirroring,
        rona_core::HandleMirroring::None
    );
}

#[test]
fn vector_edit_recomputes_tight_frame_bounds_and_pen_creates_standalone_path_node() {
    let mut scene = Scene::new("BoundsAndPenTest", 1280, 720, 30);
    let mut rect = Node::new("Card", Content::shape(ShapeGeometry::Rect));
    rect.frame = Frame::rect(200.0, 200.0, 200.0, 100.0);
    let rid = rect.id;
    scene.root.children.push(rect);

    let mut sess = ViewportSession::new(scene, 1280, 720);
    sess.camera.zoom = 1.0;
    sess.camera.pan = Vec2::ZERO;
    let mods = Modifiers::default();

    // 1. Enter Vector Edit Mode on Rect & drag top-left vertex (-60, -50) outside original frame
    sess.apply_input(ViewportInput::EnterVectorEdit {
        node_id: rid,
        tool: Some(crate::VectorEditTool::Move),
    });
    let v0 = sess.overlay().vector_edit.as_ref().unwrap().vertices[0].screen_pos;
    sess.apply_input(ViewportInput::PointerDown { pos: v0, pan: false, modifiers: mods });
    sess.apply_input(ViewportInput::PointerMove {
        pos: Vec2::new(v0.x - 60.0, v0.y - 50.0),
        modifiers: mods,
    });
    sess.apply_input(ViewportInput::PointerUp {
        pos: Vec2::new(v0.x - 60.0, v0.y - 50.0),
        modifiers: mods,
    });
    sess.apply_input(ViewportInput::ExitVectorEdit);

    // Gizmo selection_box & node.frame MUST expand to [140..400, 150..300] (260x150)
    let ov_after = sess.overlay();
    let sbox = ov_after.selection_box.expect("selection box after exit");
    assert!((sbox.screen_rect.min_x - 140.0).abs() < 1.5, "min_x={}", sbox.screen_rect.min_x);
    assert!((sbox.screen_rect.min_y - 150.0).abs() < 1.5, "min_y={}", sbox.screen_rect.min_y);
    assert!((sbox.screen_rect.max_x - 400.0).abs() < 1.5, "max_x={}", sbox.screen_rect.max_x);
    assert!((sbox.screen_rect.max_y - 300.0).abs() < 1.5, "max_y={}", sbox.screen_rect.max_y);

    // 2. StartPenDrawing -> clicking canvas creates a BRAND-NEW Path node (children.len() == 2)
    sess.apply_input(ViewportInput::StartPenDrawing);
    assert!(sess.pen_drawing_armed);
    sess.apply_input(ViewportInput::PointerDown {
        pos: Vec2::new(500.0, 200.0),
        pan: false,
        modifiers: mods,
    });
    sess.apply_input(ViewportInput::PointerUp {
        pos: Vec2::new(500.0, 200.0),
        modifiers: mods,
    });
    assert_eq!(sess.scene.root.children.len(), 2, "Pen tool must create a separate Path node");

    // Place 2nd anchor with drag -> pulls outgoing handle (pending_out_tangent)
    sess.apply_input(ViewportInput::PointerDown {
        pos: Vec2::new(620.0, 220.0),
        pan: false,
        modifiers: mods,
    });
    sess.apply_input(ViewportInput::PointerMove {
        pos: Vec2::new(660.0, 260.0),
        modifiers: mods,
    });
    sess.apply_input(ViewportInput::PointerUp {
        pos: Vec2::new(660.0, 260.0),
        modifiers: mods,
    });
    assert!(
        sess.vector_edit.as_ref().unwrap().pending_out_tangent.is_some(),
        "Illustrator Pen must keep outgoing tangent handle for next segment"
    );

    // Finish open path -> frame recomputes tightly around drawn path
    sess.apply_input(ViewportInput::ExitVectorEdit);
    let new_node = &sess.scene.root.children[1];
    let fw = new_node.frame.width.value.resolve_or(1280.0, 0.0);
    assert!(fw < 250.0 && fw > 100.0, "Drawn path frame width should be tight, got {}", fw);
}

#[test]
fn crop_warp_and_mask_recalculate_outlines_and_gizmo_bounds() {
    use rona_core::{Edges, MaskCombineMode, MaskKind, MaskSpec, WarpMesh};

    let mut scene = Scene::new("crop-warp-mask", 1000, 1000, 30);

    // 1. Cropped Rect: 200x200 at (100, 100) with 25% crop on left & right → effective width = 100
    let mut cropped = make_box_node("Cropped", 100.0, 100.0, 200.0, 200.0);
    cropped.style.crop = Some(Edges {
        top: 0.0,
        right: 0.25,
        bottom: 0.0,
        left: 0.25,
    });
    let cropped_id = cropped.id;

    // 2. Warped Rect: 200x100 at (400, 100) with Arc warp → member_outlines produces dense curved path
    let mut warped = make_box_node("Warped", 400.0, 100.0, 200.0, 100.0);
    let mut wm = WarpMesh::identity(3, 3); wm.points[1].y = -0.35; wm.intensity = rona_core::Bindable::Static(1.0); warped.style.warp = Some(wm);
    let warped_id = warped.id;

    // 3. Masked Rect: 200x200 at (100, 400) masked by 80x80 Ellipse at (160, 460)
    let mut mask_node = make_box_node("MaskCircle", 160.0, 460.0, 80.0, 80.0);
    mask_node.content = Content::shape(ShapeGeometry::Ellipse);
    let mask_id = mask_node.id;

    let mut masked = make_box_node("Masked", 100.0, 400.0, 200.0, 200.0);
    masked.style.masks.push(MaskSpec {
        mask_node_id: Some(mask_id),
        kind: MaskKind::Alpha,
        mode: MaskCombineMode::Add,
        feather: 0.0,
        keep_mask_visible: false,
    });
    let masked_id = masked.id;

    scene.root.children.push(cropped);
    scene.root.children.push(warped);
    scene.root.children.push(mask_node);
    scene.root.children.push(masked);

    let mut sess = ViewportSession::new(scene, 1000, 1000);
    sess.camera.zoom = 1.0;
    sess.camera.pan = Vec2::ZERO;

    // Verify Cropped gizmo bounds shrink to half width (100px instead of 200px)
    sess.apply_input(ViewportInput::SelectNodes { ids: vec![cropped_id] });
    let ov_crop = sess.overlay();
    let sb_crop = ov_crop.selection_box.expect("cropped selection box");
    assert!(
        (sb_crop.screen_rect.width() - 100.0).abs() < 2.0,
        "cropped gizmo width should be ~100px, got {}",
        sb_crop.screen_rect.width()
    );

    // Verify Warped node emits dense curved outline path (> 16 points)
    sess.apply_input(ViewportInput::SelectNodes { ids: vec![warped_id] });
    let ov_warp = sess.overlay();
    let mo_warp = ov_warp.member_outlines.first().expect("warped member outline");
    assert!(
        !mo_warp.paths.is_empty() && mo_warp.paths[0].points.len() > 16,
        "warped rect should emit subdivided curved outline"
    );

    // Verify Masked node shrinks gizmo tightly to ~80x80 mask circle and produces curved outline
    sess.apply_input(ViewportInput::SelectNodes { ids: vec![masked_id] });
    let ov_mask = sess.overlay();
    let sb_mask = ov_mask.selection_box.expect("masked selection box");
    assert!(
        (sb_mask.screen_rect.width() - 80.0).abs() < 3.0
            && (sb_mask.screen_rect.height() - 80.0).abs() < 3.0,
        "masked gizmo bounds should shrink to ~80x80, got {}x{}",
        sb_mask.screen_rect.width(),
        sb_mask.screen_rect.height()
    );
    let mo_mask = ov_mask.member_outlines.first().expect("masked member outline");
    assert!(!mo_mask.paths.is_empty(), "masked node should emit curved mask outline");
}

#[test]
fn interactive_crop_edit_drag_symmetric_pan_cancel_and_apply() {
    use crate::crop_edit::CropHandleKind;
    use crate::overlay_render::{build_overlay_vello_scene, GizmoStyle};
    use rona_core::Length;

    let mut scene = Scene::new("CropEditTest", 1000, 1000, 30);
    let node = make_box_node("Photo", 200.0, 200.0, 400.0, 200.0);
    let node_id = node.id;
    scene.root.children.push(node);

    let mut sess = ViewportSession::new(scene, 1000, 1000);
    sess.camera.zoom = 1.0;
    sess.camera.pan = Vec2::ZERO;

    // 1. Enter Interactive Crop Mode
    let evs = sess.apply_input(ViewportInput::EnterCropEdit { node_id });
    assert!(evs.iter().any(|e| matches!(e, ViewportEvent::CropEditChanged { node_id: Some(id) } if *id == node_id)));
    let ov = sess.overlay();
    assert!(ov.selection_box.is_none());
    assert!(ov.handles.is_empty());
    let ce = ov.crop_edit.as_ref().expect("crop_edit overlay active");
    assert_eq!(ce.handles.len(), 8);

    // Verify Vello renders crop overlay cleanly
    let vello_sc = build_overlay_vello_scene(&ov, 2.0, &GizmoStyle::default());
    assert!(!vello_sc.encoding().is_empty());

    // 2. Drag West handle inward by +80px (20% of 400px width)
    let west = ce.handles.iter().find(|h| h.kind == CropHandleKind::West).unwrap().screen_pos;
    sess.apply_input(ViewportInput::PointerDown {
        pos: west,
        pan: false,
        modifiers: Modifiers::default(),
    });
    sess.apply_input(ViewportInput::PointerMove {
        pos: Vec2::new(west.x + 80.0, west.y),
        modifiers: Modifiers::default(),
    });
    sess.apply_input(ViewportInput::PointerUp {
        pos: Vec2::new(west.x + 80.0, west.y),
        modifiers: Modifiers::default(),
    });
    let crop1 = sess.scene.root.children[0].style.crop.expect("crop set");
    assert!((crop1.left - 0.2).abs() < 0.01, "expected left ~0.2, got {}", crop1.left);
    assert!(crop1.right.abs() < 0.01);

    // 3. Drag East handle inward by -40px (10%) with Alt (from_center) -> symmetric +0.1 on both right & left
    let ov2 = sess.overlay();
    let east = ov2.crop_edit.as_ref().unwrap().handles.iter().find(|h| h.kind == CropHandleKind::East).unwrap().screen_pos;
    let sym_mod = Modifiers { from_center: true, ..Modifiers::default() };
    sess.apply_input(ViewportInput::PointerDown { pos: east, pan: false, modifiers: sym_mod });
    sess.apply_input(ViewportInput::PointerMove { pos: Vec2::new(east.x - 40.0, east.y), modifiers: sym_mod });
    sess.apply_input(ViewportInput::PointerUp { pos: Vec2::new(east.x - 40.0, east.y), modifiers: sym_mod });
    let crop2 = sess.scene.root.children[0].style.crop.expect("crop set");
    assert!((crop2.right - 0.1).abs() < 0.01, "expected right ~0.1, got {}", crop2.right);
    assert!((crop2.left - 0.3).abs() < 0.01, "expected left ~0.3, got {}", crop2.left);

    // 4. Drag Inside (+40px right) -> pans content +40px while crop window stays fixed on screen
    let ov3 = sess.overlay();
    let cc_before = ov3.crop_edit.as_ref().unwrap().crop_corners;
    let inside_pt = Vec2::new((cc_before[0].x + cc_before[2].x) * 0.5, (cc_before[0].y + cc_before[2].y) * 0.5);
    sess.apply_input(ViewportInput::PointerDown { pos: inside_pt, pan: false, modifiers: Modifiers::default() });
    sess.apply_input(ViewportInput::PointerMove { pos: Vec2::new(inside_pt.x + 40.0, inside_pt.y), modifiers: Modifiers::default() });
    sess.apply_input(ViewportInput::PointerUp { pos: Vec2::new(inside_pt.x + 40.0, inside_pt.y), modifiers: Modifiers::default() });
    let crop3 = sess.scene.root.children[0].style.crop.expect("crop set");
    assert!((crop3.left - 0.2).abs() < 0.01, "expected left ~0.2 after pan, got {}", crop3.left);
    assert!((crop3.right - 0.2).abs() < 0.01, "expected right ~0.2 after pan, got {}", crop3.right);
    match sess.scene.root.children[0].frame.x {
        Length::Px(x) => assert!((x - 240.0).abs() < 1.0, "expected frame.x ~240, got {}", x),
        other => panic!("unexpected length {:?}", other),
    }

    // 5. CancelCropEdit restores original uncropped state and position
    let cancel_evs = sess.apply_input(ViewportInput::CancelCropEdit);
    assert!(cancel_evs.iter().any(|e| matches!(e, ViewportEvent::DragCancelled)));
    assert!(cancel_evs.iter().any(|e| matches!(e, ViewportEvent::CropEditChanged { node_id: None })));
    assert!(sess.scene.root.children[0].style.crop.is_none());
    assert_eq!(sess.scene.root.children[0].frame.x, Length::Px(200.0));

    // 6. Re-enter, crop West by 100px (25%), and click outside to apply (CropCommitted)
    sess.apply_input(ViewportInput::EnterCropEdit { node_id });
    let ov4 = sess.overlay();
    let west4 = ov4.crop_edit.as_ref().unwrap().handles.iter().find(|h| h.kind == CropHandleKind::West).unwrap().screen_pos;
    sess.apply_input(ViewportInput::PointerDown { pos: west4, pan: false, modifiers: Modifiers::default() });
    sess.apply_input(ViewportInput::PointerMove { pos: Vec2::new(west4.x + 100.0, west4.y), modifiers: Modifiers::default() });
    sess.apply_input(ViewportInput::PointerUp { pos: Vec2::new(west4.x + 100.0, west4.y), modifiers: Modifiers::default() });
    let apply_evs = sess.apply_input(ViewportInput::PointerDown {
        pos: Vec2::new(10.0, 10.0),
        pan: false,
        modifiers: Modifiers::default(),
    });
    assert!(apply_evs.iter().any(|e| matches!(e, ViewportEvent::CropCommitted { node_id: id } if *id == node_id)));
    assert!(sess.overlay().crop_edit.is_none());
    let final_crop = sess.scene.root.children[0].style.crop.expect("final crop preserved");
    assert!((final_crop.left - 0.25).abs() < 0.01);
}

#[test]
fn warped_rounded_path_outline_matches_fillet_corners_not_sharp_polygon() {
    let mut scene = Scene::new("RoundedPathWarpTest", 1000, 1000, 30);
    let mut rect = make_box_node("Rounded", 200.0, 200.0, 200.0, 200.0);
    rect.style.corners.radius = [32.0; 4];
    let mut wm = rona_core::WarpMesh::identity(3, 3);
    wm.points[1].y = -0.35;
    wm.intensity = rona_core::Bindable::Static(1.0);
    rect.style.warp = Some(wm);
    let id = rect.id;
    scene.root.children.push(rect);

    let mut sess = ViewportSession::new(scene, 1000, 1000);
    sess.camera.zoom = 1.0;
    sess.camera.pan = Vec2::ZERO;

    // Enter Direct Selection (converts Rect -> Path with VectorNetwork preserving corner_radius)
    sess.apply_input(ViewportInput::SelectNodes { ids: vec![id] });
    sess.apply_input(ViewportInput::EnterVectorEdit {
        node_id: id,
        tool: Some(crate::VectorEditTool::Move),
    });
    sess.apply_input(ViewportInput::ExitVectorEdit);

    // Outline must follow the filleted corners (so no outline point hits the sharp (0,0) corner)
    let ov = sess.overlay();
    let mo = ov.member_outlines.first().expect("member outline present");
    assert!(!mo.paths.is_empty(), "warped rounded path must emit curved outline");
    let pts = &mo.paths[0].points;
    assert!(pts.len() > 24, "outline should have dense curved fillet points, got {}", pts.len());
    // Also verify all 4 vertices preserved corner_radius == 32.0
    if let rona_core::Content::Shape { geometry: rona_core::ShapeGeometry::Path { network: Some(ref net), .. }, .. } =
        sess.scene.root.children[0].content
    {
        assert_eq!(net.vertices.len(), 4);
        for v in &net.vertices {
            assert!((v.corner_radius - 32.0).abs() < 1e-3);
        }
    } else {
        panic!("expected Path with VectorNetwork");
    }
}


#[test]
fn script_control_mask_colors_and_clamps_per_axis_gizmo() {
    use std::collections::HashMap;
    use std::sync::Arc;
    use crate::GizmoHandleKind;
    use rona_core::{ScriptControlMask, ScriptEvalContext, ScriptRuntime, ScriptRuntimeOutput};

    struct FixedMaskRuntime {
        node_id: uuid::Uuid,
        mask: ScriptControlMask,
    }
    impl ScriptRuntime for FixedMaskRuntime {
        fn engine_name(&self) -> &'static str {
            "mock"
        }
        fn run_eval(
            &self,
            _source: &str,
            _scene: &mut Scene,
            _ctx: &ScriptEvalContext,
        ) -> Result<ScriptRuntimeOutput, String> {
            let mut controlled_nodes = HashMap::new();
            controlled_nodes.insert(self.node_id, self.mask);
            Ok(ScriptRuntimeOutput {
                controlled_nodes,
                ..Default::default()
            })
        }
    }

    // Case A: Rotation-only overwrite — Rotate handle is amber+locked, selection box is normal, Move is free.
    {
        let mut scene = Scene::new("rot-only", 1000, 1000, 30);
        let node = make_box_node("RotBox", 200.0, 200.0, 200.0, 120.0);
        let nid = node.id;
        scene.root.children.push(node);
        scene.root.script = Some("// mock".to_string());

        let mut session = ViewportSession::new(scene, 1000, 1000).with_script_runtime(Arc::new(
            FixedMaskRuntime {
                node_id: nid,
                mask: ScriptControlMask {
                    overwrite: ScriptControlMask::ROTATION,
                    relative: 0,
                },
            },
        ));
        session.camera.zoom = 1.0;
        session.camera.pan = Vec2::ZERO;
        session.gizmo.set_selection(vec![nid]);

        let ov = session.overlay();
        assert!(!ov.selection_box.as_ref().unwrap().script_controlled);
        let rot_handle = ov
            .handles
            .iter()
            .find(|h| h.kind == GizmoHandleKind::Rotate)
            .expect("rotate handle");
        assert!(rot_handle.script_controlled);
        assert!(rot_handle.script_locked);
        let east_handle = ov
            .handles
            .iter()
            .find(|h| h.kind == GizmoHandleKind::East)
            .expect("east handle");
        assert!(!east_handle.script_controlled);
        assert!(!east_handle.script_locked);

        // Attempting to drag the locked rotate handle does NOT start DragMode::Rotate.
        session.apply_input(ViewportInput::PointerDown {
            pos: rot_handle.screen_pos,
            pan: false,
            modifiers: Modifiers::default(),
        });
        assert_eq!(session.gizmo.drag_mode(), crate::gizmo::DragMode::None);

        // Moving body on X & Y still works freely.
        session.apply_input(ViewportInput::PointerDown {
            pos: Vec2::new(260.0, 260.0),
            pan: false,
            modifiers: Modifiers::default(),
        });
        session.apply_input(ViewportInput::PointerMove {
            pos: Vec2::new(340.0, 310.0),
            modifiers: Modifiers::default(),
        });
        session.apply_input(ViewportInput::PointerUp {
            pos: Vec2::new(340.0, 310.0),
            modifiers: Modifiers::default(),
        });
        assert_eq!(session.scene.root.children[0].frame.x, Length::Px(280.0));
        assert_eq!(session.scene.root.children[0].frame.y, Length::Px(250.0));
    }

    // Case B: POS_X overwrite, POS_Y free — selection box is amber, drag clamps X=0 while Y moves freely.
    {
        let mut scene = Scene::new("x-only", 1000, 1000, 30);
        let node = make_box_node("XLockBox", 200.0, 200.0, 200.0, 120.0);
        let nid = node.id;
        scene.root.children.push(node);
        scene.root.script = Some("// mock".to_string());

        let mut session = ViewportSession::new(scene, 1000, 1000).with_script_runtime(Arc::new(
            FixedMaskRuntime {
                node_id: nid,
                mask: ScriptControlMask {
                    overwrite: ScriptControlMask::POS_X,
                    relative: 0,
                },
            },
        ));
        session.camera.zoom = 1.0;
        session.camera.pan = Vec2::ZERO;
        session.gizmo.set_selection(vec![nid]);

        let ov = session.overlay();
        assert!(ov.selection_box.as_ref().unwrap().script_controlled);

        session.apply_input(ViewportInput::PointerDown {
            pos: Vec2::new(260.0, 260.0),
            pan: false,
            modifiers: Modifiers::default(),
        });
        session.apply_input(ViewportInput::PointerMove {
            pos: Vec2::new(360.0, 330.0),
            modifiers: Modifiers::default(),
        });
        session.apply_input(ViewportInput::PointerUp {
            pos: Vec2::new(360.0, 330.0),
            modifiers: Modifiers::default(),
        });
        // X stays locked at 200.0, Y moves by +70.0 to 270.0
        assert_eq!(session.scene.root.children[0].frame.x, Length::Px(200.0));
        assert_eq!(session.scene.root.children[0].frame.y, Length::Px(270.0));
    }

    // Case C: POS_X relative (+=) — selection box is amber, yet BOTH X and Y remain draggable.
    {
        let mut scene = Scene::new("x-rel", 1000, 1000, 30);
        let node = make_box_node("XRelBox", 200.0, 200.0, 200.0, 120.0);
        let nid = node.id;
        scene.root.children.push(node);
        scene.root.script = Some("// mock".to_string());

        let mut session = ViewportSession::new(scene, 1000, 1000).with_script_runtime(Arc::new(
            FixedMaskRuntime {
                node_id: nid,
                mask: ScriptControlMask {
                    overwrite: 0,
                    relative: ScriptControlMask::POS_X,
                },
            },
        ));
        session.camera.zoom = 1.0;
        session.camera.pan = Vec2::ZERO;
        session.gizmo.set_selection(vec![nid]);

        let ov = session.overlay();
        assert!(ov.selection_box.as_ref().unwrap().script_controlled);

        session.apply_input(ViewportInput::PointerDown {
            pos: Vec2::new(260.0, 260.0),
            pan: false,
            modifiers: Modifiers::default(),
        });
        session.apply_input(ViewportInput::PointerMove {
            pos: Vec2::new(310.0, 290.0),
            modifiers: Modifiers::default(),
        });
        session.apply_input(ViewportInput::PointerUp {
            pos: Vec2::new(310.0, 290.0),
            modifiers: Modifiers::default(),
        });
        assert_eq!(session.scene.root.children[0].frame.x, Length::Px(250.0));
        assert_eq!(session.scene.root.children[0].frame.y, Length::Px(230.0));
    }
}
