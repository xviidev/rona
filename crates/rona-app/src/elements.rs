use rona_core::element::{
    ElementCategory, ElementDefinition, ElementManifest, ElementPackage, ElementParam,
    ElementParamKind, ElementPlacement, LoadedElement,
};
use rona_core::scene::{
    Bindable, BlendMode, CanvasSpec, EasingKind, Keyframe, LineCap, LineJoin, LoopMode, Paint,
    SceneLayer, SceneNode,
};
use std::path::Path;
use uuid::Uuid;

const BUILTIN_ELEMENT_VERSION: u32 = 4;

const EVETRY_LOGO_PATH: &str = "M18.4 12v6.8H7L22.9 2.9V.6h-4.5L.2 18.8v4.5h22.7V7.4zM7 .6.2 7.4v6.8L13.8.6zm25.7 17.8V5.5h8.8v2.4h-6.1v2.6H41V13h-5.6v3h6.1v2.4zM44.6 6l.3-.5h2.4L50.2 16h.3l2.9-10.4h2.3l.4.4-3.7 12.4h-4.2zm15.3 12.4V5.5h8.8v2.4h-6.1v2.6h5.6V13h-5.6v3h6.1v2.4zm12-10.5V5.5h10.5v2.4h-3.9v10.4h-2.7V7.9zm14.4 10.5V5.5h6.3q3.1 0 3.1 3.1v2.1q0 2.3-1.7 2.9l2.1 4.1-.3.6h-2.3l-2.3-4.5H89v4.5zm2.7-6.9h3.5q.6 0 .6-.6V8.5q0-.6-.6-.6H89zM99 6l.3-.5h2.3l2.8 5.5 2.8-5.5h2.3l.3.5-4.1 7.8v4.5H103v-4.5z";

const CASEFLIP_LOGO_PATH: &str = "M1.92 4.92 C1.92 2.73 3.7 0.96 5.88 0.96 L11.85 0.96 C14.04 0.96 15.81 2.73 15.81 4.92 L15.81 19.08 C15.81 21.27 14.04 23.04 11.85 23.04 L5.88 23.04 C3.7 23.04 1.92 21.27 1.92 19.08 Z M5.88 1.95 C4.25 1.95 2.92 3.28 2.92 4.92 L2.92 19.08 C2.92 20.72 4.25 22.05 5.88 22.05 L11.85 22.05 C13.49 22.05 14.82 20.72 14.82 19.08 L14.82 4.92 C14.82 3.28 13.49 1.95 11.85 1.95 Z M3.28 4.97 C3.28 3.49 4.47 2.3 5.94 2.3 L11.8 2.3 C13.27 2.3 14.46 3.49 14.46 4.97 L14.46 19.06 C14.46 20.53 13.27 21.72 11.8 21.72 L5.94 21.72 C4.47 21.72 3.28 20.53 3.28 19.06 Z M5.94 3.3 C5.02 3.3 4.27 4.05 4.27 4.97 L4.27 19.06 C4.27 19.98 5.02 20.72 5.94 20.72 L11.8 20.72 C12.72 20.72 13.46 19.98 13.46 19.06 L13.46 4.97 C13.46 4.05 12.72 3.3 11.8 3.3 Z M5.25 5.43 C5.25 4.81 5.75 4.31 6.36 4.31 L8.7 4.31 C9.31 4.31 9.81 4.81 9.81 5.43 L9.81 7.76 C9.81 8.38 9.31 8.88 8.7 8.88 L6.36 8.88 C5.75 8.88 5.25 8.38 5.25 7.76 Z M6.65 5 C6.26 5 5.93 5.33 5.93 5.73 L5.93 7.47 C5.93 7.87 6.26 8.19 6.65 8.19 C7.05 8.19 7.38 7.87 7.38 7.47 L7.38 5.73 C7.38 5.33 7.05 5 6.65 5 Z M26.5 14.12 C26.4 14.68 26.24 15.18 26 15.62 C25.76 16.07 25.46 16.43 25.11 16.72 C24.75 17 24.35 17.21 23.9 17.36 C23.46 17.5 22.98 17.57 22.48 17.57 C21.3 17.57 20.32 17.17 19.54 16.37 C19.07 15.91 18.78 15.38 18.65 14.79 C18.53 14.2 18.46 13.45 18.46 12.54 L18.46 12.18 L18.46 11.83 C18.46 10.92 18.53 10.17 18.65 9.57 C18.78 8.98 19.07 8.45 19.54 7.99 C19.94 7.59 20.37 7.29 20.85 7.1 C21.32 6.9 21.87 6.8 22.48 6.8 C23.01 6.8 23.49 6.87 23.93 7.02 C24.37 7.16 24.77 7.37 25.12 7.66 C25.47 7.94 25.76 8.3 26 8.74 C26.24 9.18 26.4 9.68 26.5 10.25 L23.85 10.25 C23.76 9.91 23.61 9.63 23.41 9.43 C23.2 9.22 22.9 9.12 22.49 9.12 C22.27 9.12 22.07 9.16 21.9 9.24 C21.72 9.33 21.58 9.43 21.47 9.56 C21.38 9.68 21.3 9.82 21.25 9.98 C21.19 10.14 21.15 10.39 21.12 10.72 C21.09 11.05 21.07 11.54 21.07 12.18 C21.07 13.04 21.1 13.64 21.17 13.99 C21.23 14.34 21.33 14.61 21.47 14.8 C21.7 15.1 22.04 15.25 22.49 15.25 C22.89 15.25 23.19 15.15 23.4 14.94 C23.61 14.73 23.76 14.46 23.85 14.12 Z M33.98 17.48 L31.6 17.48 L31.6 16.83 C31.34 17.08 31.07 17.27 30.82 17.38 C30.56 17.49 30.23 17.55 29.82 17.55 C29.01 17.55 28.37 17.31 27.9 16.84 C27.43 16.37 27.19 15.75 27.19 14.97 C27.19 14.54 27.29 14.15 27.48 13.8 C27.68 13.46 27.98 13.17 28.39 12.96 C28.8 12.75 29.31 12.64 29.92 12.64 L31.54 12.64 L31.54 12.44 C31.54 12.07 31.44 11.81 31.26 11.67 C31.07 11.52 30.76 11.44 30.33 11.44 C30.03 11.44 29.79 11.48 29.62 11.56 C29.44 11.64 29.25 11.78 29.05 11.97 L27.53 10.46 C27.95 10.04 28.37 9.76 28.79 9.61 C29.22 9.46 29.77 9.39 30.45 9.39 C31.61 9.39 32.48 9.63 33.08 10.11 C33.68 10.59 33.98 11.32 33.98 12.29 Z M31.54 14.47 L31.54 14.27 L30.3 14.27 C30.07 14.27 29.88 14.33 29.74 14.44 C29.6 14.56 29.53 14.71 29.53 14.91 C29.53 15.1 29.6 15.26 29.74 15.38 C29.88 15.51 30.08 15.58 30.33 15.58 C30.57 15.58 30.76 15.56 30.9 15.52 C31.04 15.49 31.17 15.4 31.3 15.28 C31.46 15.13 31.54 14.86 31.54 14.47 Z M41.86 14.86 C41.86 15.47 41.71 15.97 41.4 16.38 C41.09 16.78 40.67 17.08 40.15 17.28 C39.63 17.47 39.04 17.57 38.4 17.57 C37.91 17.57 37.48 17.54 37.11 17.5 C36.75 17.45 36.37 17.35 36 17.18 C35.62 17.02 35.26 16.76 34.91 16.41 L36.5 14.83 C36.94 15.28 37.59 15.5 38.44 15.5 C38.68 15.5 38.91 15.46 39.14 15.38 C39.37 15.3 39.48 15.16 39.48 14.98 C39.48 14.68 39.29 14.51 38.9 14.47 L37.67 14.36 C37.2 14.31 36.79 14.2 36.44 14.03 C36.09 13.86 35.82 13.61 35.63 13.28 C35.44 12.96 35.35 12.54 35.35 12.03 C35.35 11.61 35.44 11.23 35.61 10.89 C35.79 10.55 36.03 10.27 36.32 10.06 C36.62 9.84 36.96 9.67 37.34 9.56 C37.72 9.45 38.11 9.39 38.53 9.39 C39.24 9.39 39.85 9.46 40.36 9.6 C40.87 9.74 41.31 10 41.68 10.37 L40.18 11.87 C39.86 11.55 39.3 11.39 38.49 11.39 C38.22 11.39 38.02 11.44 37.89 11.54 C37.76 11.63 37.7 11.74 37.7 11.86 C37.7 12.11 37.87 12.26 38.22 12.3 L39.45 12.42 C40 12.47 40.45 12.61 40.81 12.83 C41.17 13.05 41.43 13.33 41.61 13.68 C41.78 14.03 41.86 14.42 41.86 14.86 Z M50.01 14.27 L45.23 14.27 C45.23 14.62 45.35 14.91 45.61 15.15 C45.86 15.4 46.2 15.52 46.64 15.52 C47.04 15.52 47.36 15.46 47.59 15.36 C47.82 15.25 48.05 15.08 48.28 14.85 L49.74 16.3 C49.3 16.74 48.86 17.06 48.4 17.26 C47.95 17.47 47.36 17.57 46.64 17.57 C44.1 17.57 42.83 16.2 42.83 13.48 C42.83 12.19 43.16 11.19 43.82 10.47 C44.48 9.75 45.35 9.39 46.41 9.39 C47.16 9.39 47.81 9.56 48.35 9.89 C48.9 10.22 49.31 10.68 49.59 11.25 C49.87 11.82 50.01 12.46 50.01 13.18 Z M47.6 12.64 C47.6 12.4 47.56 12.2 47.47 12.02 C47.39 11.84 47.26 11.69 47.08 11.57 C46.9 11.45 46.68 11.39 46.41 11.39 C46.14 11.39 45.92 11.45 45.74 11.57 C45.56 11.69 45.43 11.84 45.36 12.02 C45.27 12.2 45.23 12.4 45.23 12.64 Z M55.53 11.66 L54.2 11.66 L54.2 17.48 L51.76 17.48 L51.76 11.66 L51.02 11.66 L51.02 9.79 L51.76 9.79 L51.76 9.09 C51.76 8.7 51.84 8.33 52.02 7.96 C52.2 7.6 52.47 7.3 52.84 7.07 C53.22 6.84 53.68 6.72 54.24 6.72 L55.53 6.72 L55.53 8.78 L54.68 8.78 C54.36 8.78 54.2 8.94 54.2 9.27 L54.2 9.79 L55.53 9.79 Z M60.53 17.48 L59.24 17.48 C58.68 17.48 58.21 17.36 57.84 17.13 C57.47 16.9 57.19 16.61 57.02 16.24 C56.84 15.87 56.75 15.5 56.75 15.11 L56.75 6.89 L59.19 6.89 L59.19 14.94 C59.19 15.26 59.35 15.42 59.68 15.42 L60.53 15.42 Z M64.33 8.66 L61.89 8.66 L61.89 6.8 L64.33 6.8 Z M64.33 17.48 L61.89 17.48 L61.89 9.79 L64.33 9.79 Z M73.08 13.48 L73.08 13.85 C73.08 14.56 73.03 15.16 72.95 15.64 C72.86 16.12 72.66 16.52 72.34 16.84 C71.84 17.32 71.2 17.57 70.41 17.57 C69.66 17.57 69.06 17.34 68.62 16.9 L68.62 20.06 L66.18 20.06 L66.18 9.48 L68.55 9.48 L68.55 10.13 C69.04 9.64 69.66 9.39 70.39 9.39 C71.19 9.39 71.84 9.63 72.34 10.11 C72.66 10.43 72.86 10.83 72.95 11.32 C73.03 11.8 73.08 12.39 73.08 13.11 Z M70.64 13.48 C70.64 13.06 70.62 12.71 70.57 12.43 C70.52 12.16 70.43 11.95 70.29 11.81 C70.14 11.66 69.92 11.59 69.63 11.59 C69.21 11.59 68.94 11.74 68.81 12.04 C68.68 12.34 68.62 12.82 68.62 13.48 C68.62 13.9 68.64 14.25 68.69 14.52 C68.73 14.79 68.83 15 68.97 15.15 C69.11 15.29 69.33 15.37 69.63 15.37 C69.92 15.37 70.14 15.29 70.29 15.15 C70.43 15 70.52 14.79 70.57 14.52 C70.62 14.25 70.64 13.9 70.64 13.48 Z";

/// Memastikan elemen `.rnef` bawaan tersedia di `%APPDATA%/Evetry/Rona/elements/`
/// lalu memindai seluruh `.rnef` dari direktori tersebut.
pub fn load_all_elements() -> Vec<LoadedElement> {
    let Some(dir) = ElementPackage::default_elements_dir() else {
        return Vec::new();
    };
    if !dir.exists() {
        let _ = std::fs::create_dir_all(&dir);
    }

    ensure_builtin_rnef(&dir.join("evetry-logo.rnef"), build_evetry_logo);
    ensure_builtin_rnef(&dir.join("caseflip-animated.rnef"), build_caseflip_animated);

    let mut list = ElementPackage::scan_dir(&dir);
    list.sort_by(|a, b| a.manifest.title.cmp(&b.manifest.title));
    list
}

fn ensure_builtin_rnef(path: &Path, builder: fn() -> (ElementManifest, ElementDefinition)) {
    let needs_write = if path.exists() {
        ElementPackage::load_rnef(path)
            .map(|el| el.manifest.version < BUILTIN_ELEMENT_VERSION)
            .unwrap_or(true)
    } else {
        true
    };
    if needs_write {
        let (m, d) = builder();
        let _ = ElementPackage::save_rnef(path, &m, &d, None);
    }
}

fn build_reveal_layers(
    prefix: &str,
    path_d: &str,
    view_w: f32,
    view_h: f32,
    icon_width: f32,
    center_icon_offset: f32,
) -> Vec<SceneLayer> {
    let icon_u = icon_width / view_w;
    let make_path_node = |node_id: &str| SceneNode::Path {
        id: Some(node_id.to_string()),
        x: view_w * 0.5,
        y: view_h * 0.5,
        scale: 1.0,
        rotation_deg: 0.0,
        anchor: [0.5, 0.5],
        d: path_d.to_string(),
        fill: Some(Bindable::Value(Paint::Solid {
            color: "{{color}}".to_string(),
        })),
        stroke: None,
        stroke_width: 0.0,
        line_cap: LineCap::Round,
        line_join: LineJoin::Round,
        trim_start: 0.0,
        trim_end: 1.0,
        shadow: None,
        opacity: 1.0,
    };

    let kf = |time: f64,
              x: Option<f32>,
              y: Option<f32>,
              scale_y: Option<f32>,
              rotation_deg: Option<f32>,
              clip_left: Option<f32>,
              clip_right: Option<f32>,
              easing: EasingKind| Keyframe {
        time,
        from_end: false,
        x,
        y,
        scale_x: None,
        scale_y,
        rotation_deg,
        skew_x: None,
        skew_y: None,
        opacity: None,
        trim_start: None,
        trim_end: None,
        clip_left,
        clip_right,
        clip_top: None,
        clip_bottom: None,
        easing,
    };

    vec![
        SceneLayer {
            id: format!("{prefix}-icon"),
            visible: true,
            blend_mode: BlendMode::Normal,
            filters: vec![],
            nodes: vec![make_path_node(&format!("{prefix}-icon-path"))],
            loop_period: Some(3.35),
            loop_mode: LoopMode::Repeat,
            time_offset: 0.0,
            time_scale: 1.0,
            keyframes: vec![
                kf(0.0, Some(center_icon_offset), Some(0.0), Some(1.0), Some(0.0), Some(0.0), Some(icon_u), EasingKind::Linear),
                kf(0.55, Some(center_icon_offset), Some(0.0), Some(1.0), Some(0.0), Some(0.0), Some(icon_u), EasingKind::Linear),
                kf(0.68, Some(center_icon_offset * 0.45), Some(1.15), Some(0.95), Some(-1.0), Some(0.0), Some(icon_u), EasingKind::EaseInOut),
                kf(0.82, Some(0.0), Some(0.0), Some(1.0), Some(0.0), Some(0.0), Some(icon_u), EasingKind::EaseOut),
                kf(3.00, Some(0.0), Some(0.0), Some(1.0), Some(0.0), Some(0.0), Some(icon_u), EasingKind::Linear),
                kf(3.17, Some(center_icon_offset * 0.55), Some(1.15), Some(0.95), Some(1.0), Some(0.0), Some(icon_u), EasingKind::EaseInOut),
                kf(3.35, Some(center_icon_offset), Some(0.0), Some(1.0), Some(0.0), Some(0.0), Some(icon_u), EasingKind::EaseOut),
            ],
        },
        SceneLayer {
            id: format!("{prefix}-wordmark"),
            visible: true,
            blend_mode: BlendMode::Normal,
            filters: vec![],
            nodes: vec![make_path_node(&format!("{prefix}-wordmark-path"))],
            loop_period: Some(3.35),
            loop_mode: LoopMode::Repeat,
            time_offset: 0.0,
            time_scale: 1.0,
            keyframes: vec![
                kf(0.0, Some(0.0), None, None, None, Some(icon_u), Some(icon_u), EasingKind::Linear),
                kf(0.80, Some(0.0), None, None, None, Some(icon_u), Some(icon_u), EasingKind::Linear),
                kf(1.00, Some(0.0), None, None, None, Some(icon_u), Some(1.0), EasingKind::CubicBezier([0.22, 1.0, 0.36, 1.0])),
                kf(2.98, Some(0.0), None, None, None, Some(icon_u), Some(1.0), EasingKind::Linear),
                kf(3.16, Some(0.0), None, None, None, Some(icon_u), Some(icon_u), EasingKind::EaseInOut),
                kf(3.35, Some(0.0), None, None, None, Some(icon_u), Some(icon_u), EasingKind::Linear),
            ],
        },
    ]
}

fn default_enter_exit_keyframes() -> Vec<Keyframe> {
    let kf = |time: f64, from_end: bool, scale: f32, opacity: f32, easing: EasingKind| Keyframe {
        time,
        from_end,
        x: None,
        y: None,
        scale_x: Some(scale),
        scale_y: Some(scale),
        rotation_deg: None,
        skew_x: None,
        skew_y: None,
        opacity: Some(opacity),
        trim_start: None,
        trim_end: None,
        clip_left: None,
        clip_right: None,
        clip_top: None,
        clip_bottom: None,
        easing,
    };
    vec![
        kf(0.0, false, 0.92, 0.0, EasingKind::EaseOut),
        kf(0.22, false, 1.0, 1.0, EasingKind::CubicBezier([0.22, 1.0, 0.36, 1.0])),
        kf(0.20, true, 1.0, 1.0, EasingKind::Linear),
        kf(0.0, true, 1.0, 0.0, EasingKind::EaseInOut),
    ]
}

fn build_evetry_logo() -> (ElementManifest, ElementDefinition) {
    let manifest = ElementManifest {
        version: BUILTIN_ELEMENT_VERSION,
        id: Uuid::from_u128(0x6e76_6574_7279_4c6f_676f_0000_0000_0001),
        title: "Logo Evetry".to_string(),
        description: "Wordmark vektor resmi Evetry dengan animasi reveal.".to_string(),
        category: ElementCategory::Logo,
        target_tools: vec![],
        default_duration: Some(3.5),
        fonts: vec![],
        params: vec![ElementParam {
            key: "color".to_string(),
            label: "Warna Logo".to_string(),
            kind: ElementParamKind::Color {
                default_hex: "#ffffff".to_string(),
            },
        }],
    };

    let definition = ElementDefinition {
        canvas: CanvasSpec {
            width: 110,
            height: 24,
            aspect_ratio: Some("110:24".to_string()),
        },
        placement: ElementPlacement {
            width_ratio: Some(0.19),
            x_ratio: 0.5,
            y_ratio: 0.18,
            opacity: 1.0,
        },
        keyframes: default_enter_exit_keyframes(),
        layers: build_reveal_layers("evetry", EVETRY_LOGO_PATH, 110.0, 24.0, 24.0, 43.45),
    };

    (manifest, definition)
}

fn build_caseflip_animated() -> (ElementManifest, ElementDefinition) {
    let manifest = ElementManifest {
        version: BUILTIN_ELEMENT_VERSION,
        id: Uuid::from_u128(0x6361_7365_666c_6970_4c6f_676f_0000_0002),
        title: "Caseflip Animasi".to_string(),
        description: "Logo Caseflip dengan animasi reveal & wipe halus.".to_string(),
        category: ElementCategory::Logo,
        target_tools: vec![],
        default_duration: Some(3.5),
        fonts: vec![],
        params: vec![ElementParam {
            key: "color".to_string(),
            label: "Warna Logo".to_string(),
            kind: ElementParamKind::Color {
                default_hex: "#ffffff".to_string(),
            },
        }],
    };

    let definition = ElementDefinition {
        canvas: CanvasSpec {
            width: 75,
            height: 24,
            aspect_ratio: Some("75:24".to_string()),
        },
        placement: ElementPlacement {
            width_ratio: Some(0.16),
            x_ratio: 0.5,
            y_ratio: 0.5 - 775.0 / 1920.0,
            opacity: 0.75,
        },
        keyframes: default_enter_exit_keyframes(),
        layers: build_reveal_layers("caseflip", CASEFLIP_LOGO_PATH, 75.0, 24.0, 17.0, 28.6),
    };

    (manifest, definition)
}
