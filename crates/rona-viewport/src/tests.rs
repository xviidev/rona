//! Unit tests untuk `rona-viewport`: kamera 2D, playback clock, magnet & smart guides,
//! gizmo drag/resize/rotate/marquee, dan sesi viewport dengan dirty-tracking.

use rona_core::{
    Bindable, Content, Frame, Length, Node, Paint, Rect2D, Scene, ShapeGeometry, Vec2,
};

use crate::{
    Camera2D, GuideKind, Modifiers, PlaybackClock, SnapConfig, SnapEngine,
    ViewportEvent, ViewportInput, ViewportSession,
};

fn make_box_node(name: &str, x: f32, y: f32, w: f32, h: f32) -> Node {
    let mut n = Node::new(name, Content::Shape(ShapeGeometry::Rect));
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
    let mut scene = Scene::new("cancel-test", 1000, 1000);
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
    let mut scene = Scene::new("percent-kf", 1000, 1000);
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
