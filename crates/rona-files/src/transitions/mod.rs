use rona_core::{
    EasingKind, Rona, RonaBody, RonaKind, RonaManifest, RonaPackage, RonaTarget, RonaTiming,
    TransitionKind,
};

/// Kumpulan preset transisi `.rona` bawaan untuk dipakai di antar-klip timeline.
pub fn builtin_transitions() -> Vec<RonaPackage> {
    vec![
        make_transition("Crossfade", "Transisi pudar silang halus", TransitionKind::Crossfade, 0.5, 0.0),
        make_transition("Dip to Black", "Pudar ke hitam lalu muncul", TransitionKind::DipToBlack, 0.5, 0.0),
        make_transition("Dip to White", "Pudar ke putih lalu muncul", TransitionKind::DipToWhite, 0.5, 0.0),
        make_transition("Wipe Kanan", "Sapu layar dari kiri ke kanan", TransitionKind::Wipe, 0.5, 0.0),
        make_transition("Wipe Kiri", "Sapu layar dari kanan ke kiri", TransitionKind::Wipe, 0.5, 180.0),
        make_transition("Slide Masuk", "Geser masuk klip berikutnya", TransitionKind::Slide, 0.45, 180.0),
        make_transition("Zoom In", "Perbesar cepat ke klip baru", TransitionKind::ZoomIn, 0.4, 0.0),
        make_transition("Zoom Out", "Perkecil ke klip baru", TransitionKind::ZoomOut, 0.4, 0.0),
        make_transition("Glitch", "Efek distorsi digital cepat", TransitionKind::Glitch, 0.35, 0.0),
    ]
}

fn make_transition(
    name: &str,
    description: &str,
    kind: TransitionKind,
    duration: f64,
    direction_deg: f32,
) -> RonaPackage {
    let root = Rona::new(
        RonaKind::Transition,
        name,
        RonaBody::Transition {
            kind,
            duration,
            direction_deg,
            easing: EasingKind::EaseInOutCubic,
            target_a: None,
            target_b: None,
            custom_wgsl: None,
            uniforms: Default::default(),
        },
    )
    .with_timing(RonaTiming {
        start: 0.0,
        duration: Some(duration),
        ..Default::default()
    });

    let mut manifest = RonaManifest::from_root(&root);
    manifest.description = description.to_string();
    manifest.category = "Transition".to_string();
    manifest.targets = vec![RonaTarget::from_static("reel")];

    RonaPackage {
        manifest,
        root,
        assets: Default::default(),
        thumbnail_png: None,
    }
}
