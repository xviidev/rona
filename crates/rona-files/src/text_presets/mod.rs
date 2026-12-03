use rona_core::{
    Bindable, CanvasSpec, DropShadow, EasingKind, InputDef, InputKind, MotionPreset,
    MotionPresetKind, Paint, Rona, RonaAnimation, RonaBody, RonaKind, RonaManifest, RonaPackage,
    RonaStyle, RonaTiming, StrokeSpec, TextAlign, TextBackground, TextDoc, TextSpan,
};

/// Kumpulan template teks `.rona` bawaan (statis maupun animasi ala CapCut).
pub fn builtin_text_templates() -> Vec<RonaPackage> {
    vec![
        make_text_template(
            "Judul Besar",
            "Bold · 64 px · Tengah",
            "Judul Utama",
            "Segoe UI",
            64.0,
            800,
            "#ffffff",
            None,
            None,
            None,
            Some(MotionPreset {
                kind: MotionPresetKind::PopIn,
                duration: 0.4,
                easing: EasingKind::EaseOutBack,
                ..Default::default()
            }),
        ),
        make_text_template(
            "Subjudul",
            "Medium · 40 px · Bersih",
            "Subjudul Video",
            "Segoe UI",
            40.0,
            500,
            "#e4e4e7",
            None,
            None,
            None,
            Some(MotionPreset {
                kind: MotionPresetKind::FadeIn,
                duration: 0.35,
                easing: EasingKind::EaseOut,
                ..Default::default()
            }),
        ),
        make_text_template(
            "Teks Isi / Subtitle",
            "32 px · Pill Gelap",
            "Ketik teks di sini...",
            "Segoe UI",
            32.0,
            500,
            "#ffffff",
            Some("#0c0c0f"),
            None,
            None,
            None,
        ),
        make_text_template(
            "Label Sorotan",
            "Bold · 36 px · Pill Kuning",
            "SOROTAN",
            "Segoe UI",
            36.0,
            800,
            "#0c0c0f",
            Some("#fbbf24"),
            None,
            None,
            Some(MotionPreset {
                kind: MotionPresetKind::SlideIn,
                duration: 0.35,
                direction_deg: 180.0,
                easing: EasingKind::EaseOutCubic,
                ..Default::default()
            }),
        ),
        make_text_template(
            "Judul Outline",
            "Black · 58 px · Garis Pinggir",
            "TEKS TEBAL",
            "Segoe UI",
            58.0,
            900,
            "#ffffff",
            None,
            Some("#0c0c0f"),
            Some(DropShadow::default()),
            Some(MotionPreset {
                kind: MotionPresetKind::Typewriter,
                duration: 0.8,
                easing: EasingKind::Linear,
                ..Default::default()
            }),
        ),
        make_text_template(
            "Caseflip Hook Teks",
            "Regular · 32 px · Figtree",
            "Teks",
            "Figtree",
            32.0,
            400,
            "#ffffff",
            None,
            None,
            None,
            None,
        ),
    ]
}

#[allow(clippy::too_many_arguments)]
fn make_text_template(
    name: &str,
    description: &str,
    default_text: &str,
    font_family: &str,
    font_size: f32,
    font_weight: u16,
    color: &str,
    bg_color: Option<&str>,
    stroke_color: Option<&str>,
    shadow: Option<DropShadow>,
    in_preset: Option<MotionPreset>,
) -> RonaPackage {
    let mut root = Rona::new(
        RonaKind::Template,
        name,
        RonaBody::Text(TextDoc {
            spans: vec![TextSpan {
                text: Bindable::input("text", default_text.to_string()),
                fill: Some(Bindable::input("color", Paint::Solid(color.to_string()))),
                ..Default::default()
            }],
            font_family: font_family.to_string(),
            font_size,
            font_weight,
            italic: false,
            fill: Paint::Solid(color.to_string()),
            stroke: stroke_color.map(|sc| StrokeSpec {
                paint: Paint::Solid(sc.to_string()),
                width: 6.0,
                ..Default::default()
            }),
            align: TextAlign::Center,
            vertical_align: rona_core::VerticalAlign::Middle,
            line_height: 1.2,
            letter_spacing: 0.0,
            overflow: rona_core::TextOverflow::Wrap,
            background: bg_color.map(|bg| TextBackground {
                paint: Paint::Solid(bg.to_string()),
                padding_x: 12.0,
                padding_y: 6.0,
                corner_radius: 10.0,
                mode: Default::default(),
            }),
        }),
    )
    .with_timing(RonaTiming {
        start: 0.0,
        duration: Some(3.0),
        ..Default::default()
    })
    .with_style(RonaStyle {
        drop_shadows: shadow.into_iter().collect(),
        ..Default::default()
    })
    .with_anim(RonaAnimation {
        in_presets: in_preset.into_iter().collect(),
        ..Default::default()
    })
    .with_canvas(CanvasSpec::default());

    root.inputs.push(InputDef {
        key: "text".to_string(),
        label: "Isi Teks".to_string(),
        kind: InputKind::Text,
        default_value: serde_json::Value::String(default_text.to_string()),
        group: None,
        description: None,
    });
    root.inputs.push(InputDef {
        key: "color".to_string(),
        label: "Warna Teks".to_string(),
        kind: InputKind::Color,
        default_value: serde_json::Value::String(color.to_string()),
        group: None,
        description: None,
    });

    let mut manifest = RonaManifest::from_root(&root);
    manifest.description = description.to_string();
    manifest.category = "Text".to_string();

    RonaPackage {
        manifest,
        root,
        assets: Default::default(),
        thumbnail_png: None,
    }
}
