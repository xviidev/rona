pub mod caseflip_logo;
pub mod evetry_logo;

use rona_core::{
    AnimProp, Bindable, CanvasSpec, EasingKind, FillRule, InputDef, InputKind, Keyframe, LoopMode,
    Paint, Rona, RonaAnimation, RonaBody, RonaManifest, RonaPackage, RonaPlacement,
    RonaStyle, RonaTarget, RonaTiming,
};
use uuid::Uuid;

use super::BUILTIN_RONA_VERSION;

pub fn all_builtin() -> Vec<(&'static str, fn() -> RonaPackage)> {
    vec![
        ("evetry-logo.rona", evetry_logo::build),
        ("caseflip-animated.rona", caseflip_logo::build),
        ("evetry-logo-forma.rona", evetry_logo::build_static),
        ("caseflip-logo-forma.rona", caseflip_logo::build_static),
    ]
}

pub(crate) fn build_reveal_layers(
    prefix: &str,
    path_d: &str,
    view_w: f32,
    _view_h: f32,
    icon_width: f32,
    wordmark_left: f32,
    center_icon_offset: f32,
    lean_degrees: f32,
) -> Vec<Rona> {
    let icon_u = icon_width / view_w;
    let wm_u0 = wordmark_left / view_w;
    let smoothstep = EasingKind::CubicBezier([1.0 / 3.0, 0.0, 2.0 / 3.0, 1.0]);
    let make_path_node = |node_name: &str| {
        let mut n = Rona::new(
            node_name,
            RonaBody::Shape(rona_core::ShapeGeometry::Path {
                d: Bindable::Static(path_d.to_string()),
                trim_start: 0.0,
                trim_end: 1.0,
                trim_offset: 0.0,
                fill_rule: FillRule::NonZero,
            }),
        );
        n.style.fills.push(Bindable::input("color", Paint::Solid("#ffffff".to_string())));
        n
    };

    let kf = |time: f64,
              x: Option<f32>,
              y: Option<f32>,
              scale: Option<f32>,
              rotation_deg: Option<f32>,
              clip_left: Option<f32>,
              clip_right: Option<f32>,
              easing: EasingKind| {
        Keyframe::at(time)
            .with_opt_f32(AnimProp::X, x)
            .with_opt_f32(AnimProp::Y, y)
            .with_opt_f32(AnimProp::ScaleX, scale)
            .with_opt_f32(AnimProp::ScaleY, scale)
            .with_opt_f32(AnimProp::RotationDeg, rotation_deg)
            .with_opt_f32(AnimProp::ClipLeft, clip_left)
            .with_opt_f32(AnimProp::ClipRight, clip_right)
            .with_easing(easing)
    };

    // Samakan persis dengan `logoReveal(time, { period: 3.35 })` di element-templates.ts:
    // iconHold = 0.55, fullLogoHold = 2.0, motionDuration = 0.80.
    let period = 3.35_f64;
    let icon_hold = 0.55_f64;
    let full_logo_hold = 2.0_f64;
    let motion_dur = period - icon_hold - full_logo_hold;
    let t_open_start = icon_hold;
    let t_open_end = icon_hold + motion_dur * (0.13 / 0.42);
    let t_wm_in_end = icon_hold + motion_dur * (0.23 / 0.42);
    let t_wm_out_start = t_wm_in_end + full_logo_hold;
    let t_wm_out_end = t_wm_out_start + motion_dur * (0.09 / 0.42);
    let t_close_end = period;

    let smooth = |u: f32| -> f32 {
        let p = u.clamp(0.0, 1.0);
        p * p * (3.0 - 2.0 * p)
    };

    let mut icon_kfs = vec![kf(
        0.0,
        Some(center_icon_offset),
        Some(0.0),
        Some(1.0),
        Some(0.0),
        Some(0.0),
        Some(icon_u),
        EasingKind::Linear,
    )];
    const STEPS: usize = 8;
    for i in 0..=STEPS {
        let u = i as f32 / STEPS as f32;
        let t = t_open_start + (t_open_end - t_open_start) * u as f64;
        let open = smooth(u);
        let lean = -4.0 * open * (1.0 - open);
        let effort = lean.abs();
        icon_kfs.push(kf(
            t,
            Some(center_icon_offset * (1.0 - open)),
            Some(1.15 * effort),
            Some(1.0 - 0.05 * effort),
            Some(lean * lean_degrees),
            Some(0.0),
            Some(icon_u),
            EasingKind::Linear,
        ));
    }
    for i in 0..=STEPS {
        let u = i as f32 / STEPS as f32;
        let t = t_wm_out_end + (t_close_end - t_wm_out_end) * u as f64;
        let close = smooth(u);
        let lean = 4.0 * close * (1.0 - close);
        let effort = lean.abs();
        icon_kfs.push(kf(
            t,
            Some(center_icon_offset * close),
            Some(1.15 * effort),
            Some(1.0 - 0.05 * effort),
            Some(lean * lean_degrees),
            Some(0.0),
            Some(icon_u),
            EasingKind::Linear,
        ));
    }

    let icon_layer = Rona::new(format!("{prefix}-icon"), RonaBody::Empty)
        .with_anim(RonaAnimation {
            looping: rona_core::LoopSpec { mode: LoopMode::Repeat, duration: Some(period), count: None, fit_to_duration: true },
            keyframes: icon_kfs,
            ..Default::default()
        })
        .with_child(make_path_node(&format!("{prefix}-icon-path")));

    let wordmark_layer = Rona::new(format!("{prefix}-wordmark"), RonaBody::Empty)
        .with_anim(RonaAnimation {
            looping: rona_core::LoopSpec { mode: LoopMode::Repeat, duration: Some(period), count: None, fit_to_duration: true },
            keyframes: vec![
                kf(0.0, Some(0.0), None, None, None, Some(wm_u0), Some(wm_u0), EasingKind::Linear),
                kf(t_open_end, Some(0.0), None, None, None, Some(wm_u0), Some(wm_u0), smoothstep.clone()),
                kf(t_wm_in_end, Some(0.0), None, None, None, Some(wm_u0), Some(1.0), EasingKind::Linear),
                kf(t_wm_out_start, Some(0.0), None, None, None, Some(wm_u0), Some(1.0), smoothstep.clone()),
                kf(t_wm_out_end, Some(0.0), None, None, None, Some(wm_u0), Some(wm_u0), EasingKind::Linear),
                kf(period, Some(0.0), None, None, None, Some(wm_u0), Some(wm_u0), EasingKind::Linear),
            ],
            ..Default::default()
        })
        .with_child(make_path_node(&format!("{prefix}-wordmark-path")));

    vec![icon_layer, wordmark_layer]
}

fn default_enter_exit_keyframes() -> Vec<Keyframe> {
    let smoothstep = EasingKind::CubicBezier([1.0 / 3.0, 0.0, 2.0 / 3.0, 1.0]);
    let kf = |time: f64, from_end: bool, scale: f32, opacity: f32, easing: EasingKind| {
        Keyframe::at(time)
            .with_from_end(from_end)
            .with_f32(AnimProp::ScaleX, scale)
            .with_f32(AnimProp::ScaleY, scale)
            .with_f32(AnimProp::Opacity, opacity)
            .with_easing(easing)
    };
    vec![
        kf(0.0, false, 0.92, 0.0, smoothstep.clone()),
        kf(0.22, false, 1.0, 1.0, EasingKind::Linear),
        kf(0.20, true, 1.0, 1.0, smoothstep),
        kf(0.0, true, 1.0, 0.0, EasingKind::Linear),
    ]
}

pub(crate) fn build_element_package(
    id: Uuid,
    name: &str,
    description: &str,
    canvas_w: u32,
    canvas_h: u32,
    placement: RonaPlacement,
    opacity: f32,
    layers: Vec<Rona>,
) -> RonaPackage {
    let mut root = Rona::new(name, RonaBody::Empty)
        .with_timing(RonaTiming {
            start: 0.0,
            duration: Some(3.5),
            ..Default::default()
        })
        .with_placement(placement)
        .with_style(RonaStyle {
            opacity,
            ..Default::default()
        })
        .with_anim(RonaAnimation {
            keyframes: default_enter_exit_keyframes(),
            ..Default::default()
        })
        .with_canvas(CanvasSpec {
            width: canvas_w,
            height: canvas_h,
            fps: 30,
            background: None,
        })
        .with_children(layers);
    root.id = id;
    root.inputs.push(InputDef {
        key: "color".to_string(),
        label: "Warna Logo".to_string(),
        kind: InputKind::Color,
        default_value: serde_json::Value::String("#ffffff".to_string()),
        group: None,
        description: None,
    });

    let mut manifest = RonaManifest::from_root(&root);
    manifest
        .extensions
        .insert("builtin_version".to_string(), serde_json::json!(BUILTIN_RONA_VERSION));
    manifest.description = description.to_string();
    manifest.category = "Logo".to_string();
    manifest.tags = vec!["brand".to_string(), "logo".to_string()];

    RonaPackage {
        manifest,
        root,
        assets: Default::default(),
        thumbnail_png: None,
    }
}

/// Membangun paket logo vektor statis (tanpa animasi) khusus target Forma.
pub(crate) fn build_static_logo_package(
    id: Uuid,
    name: &str,
    description: &str,
    path_d: &str,
    canvas_w: u32,
    canvas_h: u32,
    placement: RonaPlacement,
) -> RonaPackage {
    let mut path_node = Rona::new(name,
        RonaBody::Shape(rona_core::ShapeGeometry::Path {
            d: Bindable::Static(path_d.to_string()),
            trim_start: 0.0,
            trim_end: 1.0,
            trim_offset: 0.0,
            fill_rule: FillRule::NonZero,
        }),
    )
    .with_placement(RonaPlacement::default());
    path_node.style.fills = vec![Bindable::input("color", Paint::Solid("#ffffff".to_string()))];

    let mut root = Rona::new(name, RonaBody::Empty)
        .with_placement(placement)
        .with_canvas(CanvasSpec {
            width: canvas_w,
            height: canvas_h,
            fps: 30,
            background: None,
        })
        .with_children(vec![path_node]);
    root.id = id;
    root.inputs.push(InputDef {
        key: "color".to_string(),
        label: "Warna Logo".to_string(),
        kind: InputKind::Color,
        default_value: serde_json::Value::String("#ffffff".to_string()),
        group: None,
        description: None,
    });

    let mut manifest = RonaManifest::from_root(&root);
    manifest
        .extensions
        .insert("builtin_version".to_string(), serde_json::json!(BUILTIN_RONA_VERSION));
    manifest.description = description.to_string();
    manifest.category = "Logo".to_string();
    manifest.tags = vec!["brand".to_string(), "logo".to_string()];
    manifest.targets = vec![RonaTarget::from_static("forma")];

    RonaPackage {
        manifest,
        root,
        assets: Default::default(),
        thumbnail_png: None,
    }
}
