use rona_core::{
    Bindable, CanvasSpec, CaptionStyle, ShadowSpec, Paint, Rona, RonaBody, RonaManifest,
    RonaPackage, RonaPlacement, RonaStyle, RonaTiming, SpanActiveStyle, SpanTiming, StrokeAlign,
    StrokeSpec, TextAlign, TextDoc, TextSpan,
};

/// Kumpulan template subtitle `.rona` bawaan untuk Reel (karaoke per-kata & klasik).
pub fn builtin_subtitle_templates() -> Vec<RonaPackage> {
    vec![
        make_subtitle_template(
            "Hormozi Pop",
            "Tebal · Kuning Pop · Outline",
            "Segoe UI",
            64.0,
            900,
            "#FFFFFF",
            "#FFE600",
            None,
            1.15,
            Some(StrokeSpec {
                paint: Paint::Solid("#000000".to_string()),
                width: 6.5,
                align: StrokeAlign::Outside,
                ..Default::default()
            }),
            576.0,
        ),
        make_subtitle_template(
            "Sorotan Pill",
            "Bold · Pill Indigo · Kontras",
            "Segoe UI",
            58.0,
            800,
            "#FFFFFF",
            "#FFFFFF",
            Some("#6366F1"),
            1.08,
            Some(StrokeSpec {
                paint: Paint::Solid("#09090B".to_string()),
                width: 4.0,
                align: StrokeAlign::Outside,
                ..Default::default()
            }),
            576.0,
        ),
        make_subtitle_template(
            "Neon Hijau",
            "Bold · Sorotan Hijau Cerah",
            "Segoe UI",
            62.0,
            800,
            "#FFFFFF",
            "#22C55E",
            None,
            1.12,
            Some(StrokeSpec {
                paint: Paint::Solid("#000000".to_string()),
                width: 5.5,
                align: StrokeAlign::Outside,
                ..Default::default()
            }),
            576.0,
        ),
        make_subtitle_template(
            "Minimalis",
            "Bersih · Kuning Lembut",
            "Segoe UI",
            50.0,
            700,
            "#F4F4F5",
            "#FDE047",
            None,
            1.04,
            Some(StrokeSpec {
                paint: Paint::Solid("#000000B0".to_string()),
                width: 3.0,
                align: StrokeAlign::Outside,
                ..Default::default()
            }),
            576.0,
        ),
        make_subtitle_template(
            "Klasik Film",
            "SemiBold · Pill Gelap Transparan",
            "Segoe UI",
            44.0,
            600,
            "#FFFFFF",
            "#FFFFFF",
            Some("#000000B8"),
            1.0,
            None,
            690.0,
        ),
        make_subtitle_template(
            "Coral Pop",
            "Black · Sorotan Merah Koral",
            "Segoe UI",
            60.0,
            900,
            "#FFFFFF",
            "#FFFFFF",
            Some("#F43F5E"),
            1.10,
            Some(StrokeSpec {
                paint: Paint::Solid("#09090B".to_string()),
                width: 4.5,
                align: StrokeAlign::Outside,
                ..Default::default()
            }),
            576.0,
        ),
    ]
}

/// Mengekstrak `CaptionStyle` dari sebuah paket template subtitle `.rona`.
pub fn caption_style_from_template(
    pkg: &RonaPackage,
    canvas_w: u32,
    canvas_h: u32,
) -> CaptionStyle {
    let wrap = Some((canvas_w as f32 * 0.84).max(320.0));
    let default_y = (canvas_h as f32 * 0.30).clamp(120.0, 720.0);
    if let RonaBody::Text(doc) = &pkg.root.body {
        let active = doc.spans.iter().find_map(|s| s.active_style.as_ref());
        let active_fill = active
            .and_then(|a| a.fill.clone())
            .unwrap_or_else(|| Paint::Solid("#FFE600".to_string()));
        let active_highlight = active.and_then(|a| a.highlight.clone());
        let active_scale = active.and_then(|a| a.scale).unwrap_or(1.1);
        let y_off = if pkg.root.placement.y_px().abs() > 1.0 {
            pkg.root.placement.y_px()
        } else {
            default_y
        };
        CaptionStyle {
            font_family: doc.font_family.clone(),
            font_size: doc.font_size,
            font_weight: doc.font_weight,
            italic: doc.italic,
            letter_spacing: doc.letter_spacing,
            line_height: doc.line_height,
            align: doc.align,
            text_transform: doc.text_transform,
            base_fill: doc.fill.clone(),
            active_fill,
            active_highlight,
            active_scale,
            max_width: wrap,
            stroke: doc.stroke.clone(),
            background: doc.background.clone(),
            shadows: pkg.root.style.shadows.clone(),
            active_style: active.cloned(),
            y_offset: y_off,
        }
    } else {
        CaptionStyle {
            max_width: wrap,
            y_offset: default_y,
            ..Default::default()
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn make_subtitle_template(
    name: &str,
    description: &str,
    font_family: &str,
    font_size: f32,
    font_weight: u16,
    base_hex: &str,
    active_hex: &str,
    pill_hex: Option<&str>,
    active_scale: f32,
    stroke: Option<StrokeSpec>,
    y_offset: f32,
) -> RonaPackage {
    let active_style = SpanActiveStyle {
        fill: Some(Paint::Solid(active_hex.to_string())),
        highlight: pill_hex.map(|h| Paint::Solid(h.to_string())),
        scale: Some(active_scale),
        ..Default::default()
    };

    let sample_words = ["Lazy", "fox", "jumps", "over", "the", "brown", "dog"];
    let mut sample_spans = Vec::with_capacity(sample_words.len() * 2);
    for (i, w) in sample_words.iter().enumerate() {
        let start_sec = i as f64 * 0.4;
        let end_sec = (i + 1) as f64 * 0.4;
        sample_spans.push(TextSpan {
            text: Bindable::Static((*w).to_string()),
            timing: Some(SpanTiming { start_sec, end_sec }),
            active_style: Some(active_style.clone()),
            ..Default::default()
        });
        if i + 1 < sample_words.len() {
            sample_spans.push(TextSpan::plain(" "));
        }
    }

    let doc = TextDoc {
        spans: sample_spans,
        font_family: font_family.to_string(),
        font_size,
        font_weight,
        italic: false,
        fill: Paint::Solid(base_hex.to_string()),
        stroke,
        align: TextAlign::Center,
        vertical_align: rona_core::VerticalAlign::Middle,
        line_height: 1.2,
        letter_spacing: 0.0,
        overflow: rona_core::TextOverflow::Wrap,
            text_transform: rona_core::TextTransform::None,
        background: None,
    };

    let mut root = Rona::new(name, RonaBody::Text(doc)).with_placement(
        rona_core::RonaPlacement {
            width: rona_core::SizeSpec::px(900.0),
            ..Default::default()
        },
    );
    root.timing = RonaTiming {
        start: 0.0,
        duration: Some(3.0),
        ..Default::default()
    };
    root.placement = RonaPlacement {
        y: rona_core::Length::Px(y_offset),
        ..Default::default()
    };
    root.style = RonaStyle {
        shadows: vec![ShadowSpec {
            color: "#000000B0".to_string(),
            inset: false, offset: rona_core::Vec2::new(0.0, 4.0),
            blur: 8.0,
            spread: 0.0,
        }],
        ..Default::default()
    };

    root.canvas = Some(CanvasSpec::default());
    let mut manifest = RonaManifest::from_root(&root);
    manifest.description = description.to_string();
    manifest.category = "Subtitle".to_string();
    manifest.tags = vec!["subtitle".to_string(), "karaoke".to_string()];

    RonaPackage {
        manifest,
        root,
        assets: Default::default(),
        thumbnail_png: None,
    }
}
