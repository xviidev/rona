use rona_core::{
    evaluate_rona, AnimProp, Bindable, BlendMode, CanvasSpec, ColorAdjust, DropShadow, EasingKind,
    FillRule, FilterEffect, GradientStop, InnerShadow, InputDef, InputKind, Keyframe, LayoutAlign,
    LayoutDirection, LayoutSpec, LineCap, LineJoin, MaskCombineMode, MaskKind, MaskSpec,
    MotionPreset, MotionPresetKind, Paint, Rona, RonaAnimation, RonaBody, RonaKind, RonaPackage,
    RonaPlacement, RonaStyle, RonaTiming, SpanActiveStyle, SpanTiming, StrokeAlign, StrokeSpec,
    TextAlign, TextBackground, TextBackgroundMode, TextDoc, TextSpan, TransitionKind,
    CURRENT_SCHEMA_VERSION,
};
use rona_render::{save_rgba_png, AssetStore, FrameProvider, RenderConfig, RenderContext, TransitionSource};
use std::sync::Arc;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};
use uuid::Uuid;

static GOLDEN_CTX: OnceLock<Mutex<RenderContext>> = OnceLock::new();

fn with_render_ctx<R>(f: impl FnOnce(&mut RenderContext) -> R) -> R {
    let mtx = GOLDEN_CTX.get_or_init(|| {
        Mutex::new(
            RenderContext::new_headless(RenderConfig::new(GOLDEN_W, GOLDEN_H))
                .expect("Failed to create headless RenderContext for golden test"),
        )
    });
    let mut guard = mtx.lock().unwrap_or_else(|e| e.into_inner());
    f(&mut guard)
}

const GOLDEN_W: u32 = 256;
const GOLDEN_H: u32 = 256;
const MAX_CHANNEL_RMSE: f64 = 2.0;

fn expected_png_path(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("golden_expected")
        .join(format!("{name}.png"))
}

fn channel_variance_max(rgba: &[u8]) -> f64 {
    let px_count = (rgba.len() / 4) as f64;
    if px_count == 0.0 {
        return 0.0;
    }
    let mut sum = [0.0_f64; 4];
    let mut sum_sq = [0.0_f64; 4];
    for px in rgba.chunks_exact(4) {
        for c in 0..4 {
            let v = px[c] as f64;
            sum[c] += v;
            sum_sq[c] += v * v;
        }
    }
    (0..4)
        .map(|c| {
            let mean = sum[c] / px_count;
            (sum_sq[c] / px_count - mean * mean).max(0.0)
        })
        .fold(0.0_f64, f64::max)
}

fn per_channel_rmse(actual: &[u8], expected: &[u8]) -> [f64; 4] {
    assert_eq!(actual.len(), expected.len());
    let px_count = (actual.len() / 4).max(1) as f64;
    let mut sq = [0.0_f64; 4];
    for (a, e) in actual.chunks_exact(4).zip(expected.chunks_exact(4)) {
        for c in 0..4 {
            let diff = a[c] as f64 - e[c] as f64;
            sq[c] += diff * diff;
        }
    }
    [
        (sq[0] / px_count).sqrt(),
        (sq[1] / px_count).sqrt(),
        (sq[2] / px_count).sqrt(),
        (sq[3] / px_count).sqrt(),
    ]
}

fn verify_golden(
    name: &str,
    root: &Rona,
    time: f64,
    bg_hex: Option<&str>,
    elements: &[RonaPackage],
    frames: Option<&mut dyn FrameProvider>,
) {
    let plan = evaluate_rona(root, time, &HashMap::new());
    let rgba = with_render_ctx(|ctx| {
        ctx.set_config(
            RenderConfig::new(GOLDEN_W, GOLDEN_H)
                .with_background_opt(bg_hex.map(ToOwned::to_owned)),
        );
        let assets = AssetStore::empty().with_elements(elements);
        ctx.render_to_rgba(&plan, frames, &assets)
    })
    .unwrap_or_else(|e| panic!("Golden scenario '{name}' failed to render: {e}"));

    let expected_len = (GOLDEN_W as usize) * (GOLDEN_H as usize) * 4;
    assert_eq!(
        rgba.len(),
        expected_len,
        "Golden scenario '{name}' returned unexpected RGBA length"
    );

    let max_var = channel_variance_max(&rgba);
    assert!(
        max_var > 1.0,
        "Golden scenario '{name}' rendered blank/uniform output (max channel variance = {max_var:.4})"
    );

    let path = expected_png_path(name);
    let update_golden = std::env::var("UPDATE_GOLDEN")
        .ok()
        .map(|v| v == "1" || v.eq_ignore_ascii_case("true"))
        .unwrap_or(false);

    if update_golden {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).expect("Failed to create golden_expected directory");
        }
        save_rgba_png(&path, &rgba, GOLDEN_W, GOLDEN_H)
            .unwrap_or_else(|e| panic!("Failed to write golden PNG for '{name}': {e}"));
        return;
    }

    if path.exists() {
        let img = image::open(&path)
            .unwrap_or_else(|e| panic!("Failed to open golden PNG {}: {e}", path.display()))
            .to_rgba8();
        assert_eq!(
            img.dimensions(),
            (GOLDEN_W, GOLDEN_H),
            "Golden PNG dimensions mismatch for '{name}'"
        );
        let rmse = per_channel_rmse(&rgba, img.as_raw());
        for (ch, &val) in rmse.iter().enumerate() {
            assert!(
                val <= MAX_CHANNEL_RMSE,
                "Golden scenario '{name}' channel {ch} RMSE {val:.3} exceeded threshold {MAX_CHANNEL_RMSE:.1} (all channels: {rmse:?})"
            );
        }
    } else {
        eprintln!(
            "[golden] Baseline missing for '{name}' ({}); non-blank invariants passed (max_var={max_var:.2}). Run with UPDATE_GOLDEN=1 to freeze baselines.",
            path.display()
        );
    }
}

fn base_project(name: &str) -> Rona {
    Rona::new(RonaKind::Project, name, RonaBody::Empty).with_canvas(CanvasSpec {
        width: GOLDEN_W,
        height: GOLDEN_H,
        fps: 30,
        background: None,
    })
}

#[test]
fn golden_01_gradients_linear_radial_conic() {
    let linear_rect = Rona::new(
        RonaKind::Element,
        "LinearGrad",
        RonaBody::Rect {
            width: 216.0,
            height: 64.0,
            corner_radius: [10.0; 4],
            fill: Some(Bindable::Static(Paint::LinearGradient {
                start: [0.0, 0.5],
                end: [1.0, 0.5],
                stops: vec![
                    GradientStop {
                        offset: 0.0,
                        color: "#FF3B30FF".to_string(),
                    },
                    GradientStop {
                        offset: 0.5,
                        color: "#FFCC00FF".to_string(),
                    },
                    GradientStop {
                        offset: 1.0,
                        color: "#007AFFFF".to_string(),
                    },
                ],
            })),
            stroke: None,
        },
    )
    .with_placement(RonaPlacement {
        x: 0.0,
        y: -76.0,
        ..Default::default()
    });

    let radial_circle = Rona::new(
        RonaKind::Element,
        "RadialGrad",
        RonaBody::Circle {
            radius: 44.0,
            fill: Some(Bindable::Static(Paint::RadialGradient {
                center: [0.4, 0.4],
                radius: 0.9,
                focal: None,
                stops: vec![
                    GradientStop {
                        offset: 0.0,
                        color: "#FFFFFFFF".to_string(),
                    },
                    GradientStop {
                        offset: 0.55,
                        color: "#34C759FF".to_string(),
                    },
                    GradientStop {
                        offset: 1.0,
                        color: "#0A2E1DFF".to_string(),
                    },
                ],
            })),
            stroke: None,
        },
    )
    .with_placement(RonaPlacement {
        x: -54.0,
        y: 36.0,
        ..Default::default()
    });

    let conic_circle = Rona::new(
        RonaKind::Element,
        "ConicGrad",
        RonaBody::Circle {
            radius: 44.0,
            fill: Some(Bindable::Static(Paint::ConicGradient {
                center: [0.5, 0.5],
                start_angle_deg: 25.0,
                stops: vec![
                    GradientStop {
                        offset: 0.0,
                        color: "#AF52DEFF".to_string(),
                    },
                    GradientStop {
                        offset: 0.33,
                        color: "#FF2D55FF".to_string(),
                    },
                    GradientStop {
                        offset: 0.66,
                        color: "#5AC8FAFF".to_string(),
                    },
                    GradientStop {
                        offset: 1.0,
                        color: "#AF52DEFF".to_string(),
                    },
                ],
            })),
            stroke: None,
        },
    )
    .with_placement(RonaPlacement {
        x: 54.0,
        y: 36.0,
        ..Default::default()
    });

    let root = base_project("Gradients")
        .with_child(linear_rect)
        .with_child(radial_circle)
        .with_child(conic_circle);

    verify_golden(
        "gradients_linear_radial_conic",
        &root,
        0.0,
        Some("#101218FF"),
        &[],
        None,
    );
}

#[test]
fn golden_02_shapes_rounded_rect_polygon_path_trim() {
    let rounded = Rona::new(
        RonaKind::Element,
        "RoundedRect",
        RonaBody::Rect {
            width: 96.0,
            height: 76.0,
            corner_radius: [22.0, 6.0, 22.0, 6.0],
            fill: Some(Bindable::Static(Paint::Solid("#2D7FF9FF".to_string()))),
            stroke: Some(StrokeSpec {
                paint: Paint::Solid("#FFFFFFFF".to_string()),
                width: 3.0,
                line_cap: LineCap::Round,
                line_join: LineJoin::Round,
                miter_limit: 4.0,
                dash_array: Vec::new(),
                dash_offset: 0.0,
                align: StrokeAlign::Center,
            }),
        },
    )
    .with_placement(RonaPlacement {
        x: -56.0,
        y: -48.0,
        ..Default::default()
    });

    let star = Rona::new(
        RonaKind::Element,
        "StarPoly",
        RonaBody::Polygon {
            sides: 5,
            radius: 44.0,
            inner_radius: Some(20.0),
            corner_rounding: 4.0,
            fill: Some(Bindable::Static(Paint::Solid("#FFB020FF".to_string()))),
            stroke: Some(StrokeSpec {
                paint: Paint::Solid("#7A3E00FF".to_string()),
                width: 2.5,
                line_cap: LineCap::Round,
                line_join: LineJoin::Round,
                ..Default::default()
            }),
        },
    )
    .with_placement(RonaPlacement {
        x: 56.0,
        y: -44.0,
        ..Default::default()
    });

    let trimmed_path = Rona::new(
        RonaKind::Element,
        "TrimmedPath",
        RonaBody::Path {
            d: Bindable::Static("M -90 0 C -40 -60, 40 60, 90 0".to_string()),
            fill: None,
            stroke: Some(StrokeSpec {
                paint: Paint::Solid("#00E5A0FF".to_string()),
                width: 8.0,
                line_cap: LineCap::Round,
                line_join: LineJoin::Round,
                ..Default::default()
            }),
            trim_start: 0.12,
            trim_end: 0.84,
            trim_offset: 0.0,
            fill_rule: FillRule::NonZero,
        },
    )
    .with_placement(RonaPlacement {
        x: 0.0,
        y: 58.0,
        ..Default::default()
    });

    let root = base_project("Shapes")
        .with_child(rounded)
        .with_child(star)
        .with_child(trimmed_path);

    verify_golden(
        "shapes_rounded_rect_polygon_path_trim",
        &root,
        0.0,
        Some("#161822FF"),
        &[],
        None,
    );
}

#[test]
fn golden_03_shadows_drop_and_inner() {
    let mut drop_style = RonaStyle::default();
    drop_style.drop_shadows.push(DropShadow {
        color: "#000000AA".to_string(),
        offset_x: 8.0,
        offset_y: 10.0,
        blur: 14.0,
        spread: 2.0,
    });

    let drop_card = Rona::new(
        RonaKind::Element,
        "DropShadowCard",
        RonaBody::Rect {
            width: 88.0,
            height: 112.0,
            corner_radius: [16.0; 4],
            fill: Some(Bindable::Static(Paint::Solid("#FFFFFFFF".to_string()))),
            stroke: None,
        },
    )
    .with_style(drop_style)
    .with_placement(RonaPlacement {
        x: -54.0,
        y: 0.0,
        ..Default::default()
    });

    let mut inner_style = RonaStyle::default();
    inner_style.inner_shadows.push(InnerShadow {
        color: "#1B2A4ACC".to_string(),
        offset_x: 6.0,
        offset_y: 8.0,
        blur: 10.0,
        choke: 0.0,
    });

    let inner_card = Rona::new(
        RonaKind::Element,
        "InnerShadowCard",
        RonaBody::Rect {
            width: 88.0,
            height: 112.0,
            corner_radius: [16.0; 4],
            fill: Some(Bindable::Static(Paint::Solid("#62B6FFFF".to_string()))),
            stroke: None,
        },
    )
    .with_style(inner_style)
    .with_placement(RonaPlacement {
        x: 54.0,
        y: 0.0,
        ..Default::default()
    });

    let root = base_project("Shadows")
        .with_child(drop_card)
        .with_child(inner_card);

    verify_golden(
        "shadows_drop_and_inner",
        &root,
        0.0,
        Some("#E8ECF4FF"),
        &[],
        None,
    );
}

#[test]
fn golden_04_text_alignment_and_spacing() {
    let make_text = |name: &str, text: &str, align: TextAlign, spacing: f32, y: f32, color: &str| {
        Rona::new(
            RonaKind::Text,
            name,
            RonaBody::Text(TextDoc {
                spans: vec![TextSpan::plain(text)],
                font_family: "Default".to_string(),
                font_size: 22.0,
                font_weight: 700,
                italic: false,
                fill: Paint::Solid(color.to_string()),
                stroke: None,
                align,
                vertical_align: rona_core::VerticalAlign::Middle,
                line_height: 1.35,
                letter_spacing: spacing,
                overflow: rona_core::TextOverflow::Wrap,
                text_transform: rona_core::TextTransform::default(),
                background: None,
            }),
        )
        .with_placement(RonaPlacement {
            x: 0.0,
            y,
            width: Some(210.0),
            ..Default::default()
        })
    };

    let root = base_project("TextAlign")
        .with_child(make_text(
            "LeftText",
            "LEFT SPACED",
            TextAlign::Left,
            3.0,
            -68.0,
            "#FFFFFFFF",
        ))
        .with_child(make_text(
            "CenterText",
            "CENTERED\nTWO LINES",
            TextAlign::Center,
            1.5,
            0.0,
            "#FFD166FF",
        ))
        .with_child(make_text(
            "RightText",
            "RIGHT ALIGN",
            TextAlign::Right,
            2.5,
            72.0,
            "#4CC9F0FF",
        ));

    verify_golden(
        "text_alignment_and_spacing",
        &root,
        0.0,
        Some("#141720FF"),
        &[],
        None,
    );
}

#[test]
fn golden_05_richtext_multiline_wrap() {
    let rich = Rona::new(
        RonaKind::Text,
        "RichBlock",
        RonaBody::Text(TextDoc {
            spans: vec![
                TextSpan {
                    text: Bindable::Static("Rona ".to_string()),
                    fill: Some(Bindable::Static(Paint::Solid("#FF6B6BFF".to_string()))),
                    font_family: Some("Default".to_string()),
                    font_size: Some(26.0),
                    font_weight: Some(700),
                    ..Default::default()
                },
                TextSpan {
                    text: Bindable::Static("multiline\nwrapping ".to_string()),
                    fill: Some(Bindable::Static(Paint::Solid("#FFFFFFFF".to_string()))),
                    font_family: Some("Default".to_string()),
                    font_size: Some(20.0),
                    font_weight: Some(400),
                    italic: true,
                    ..Default::default()
                },
                TextSpan {
                    text: Bindable::Static("across styled spans cleanly.".to_string()),
                    fill: Some(Bindable::Static(Paint::Solid("#4ECDC4FF".to_string()))),
                    font_family: Some("Default".to_string()),
                    font_size: Some(20.0),
                    font_weight: Some(600),
                    underline: true,
                    ..Default::default()
                },
            ],
            font_family: "Default".to_string(),
            font_size: 20.0,
            letter_spacing: 0.5,
            line_height: 1.35,
            align: TextAlign::Center,
            ..Default::default()
        }),
    )
    .with_placement(RonaPlacement {
        width: Some(196.0),
        ..Default::default()
    });

    let root = base_project("RichText").with_child(rich);
    verify_golden(
        "richtext_multiline_wrap",
        &root,
        0.0,
        Some("#1A1C24FF"),
        &[],
        None,
    );
}

#[test]
fn golden_06_masks_alpha_inverted_luminance_feathered() {
    // 1. Alpha mask (top-left)
    let alpha_mask = Rona::new(
        RonaKind::Element,
        "AlphaMaskCircle",
        RonaBody::Circle {
            radius: 30.0,
            fill: Some(Bindable::Static(Paint::Solid("#FFFFFFFF".to_string()))),
            stroke: None,
        },
    );
    let alpha_mask_id = alpha_mask.id;
    let mut alpha_style = RonaStyle::default();
    alpha_style.masks.push(MaskSpec {
        mask_node_id: Some(alpha_mask_id),
        kind: MaskKind::Alpha,
        mode: MaskCombineMode::Add,
        feather: 0.0,
        keep_mask_visible: false,
    });
    let alpha_target = Rona::new(
        RonaKind::Element,
        "AlphaTarget",
        RonaBody::Rect {
            width: 84.0,
            height: 84.0,
            corner_radius: [0.0; 4],
            fill: Some(Bindable::Static(Paint::Solid("#FF4D6DFF".to_string()))),
            stroke: None,
        },
    )
    .with_style(alpha_style)
    .with_placement(RonaPlacement {
        x: -56.0,
        y: -52.0,
        ..Default::default()
    })
    .with_child(alpha_mask);

    // 2. InvertedAlpha mask (top-right)
    let inv_mask = Rona::new(
        RonaKind::Element,
        "InvMaskCircle",
        RonaBody::Circle {
            radius: 24.0,
            fill: Some(Bindable::Static(Paint::Solid("#FFFFFFFF".to_string()))),
            stroke: None,
        },
    );
    let inv_mask_id = inv_mask.id;
    let mut inv_style = RonaStyle::default();
    inv_style.masks.push(MaskSpec {
        mask_node_id: Some(inv_mask_id),
        kind: MaskKind::InvertedAlpha,
        mode: MaskCombineMode::Add,
        feather: 0.0,
        keep_mask_visible: false,
    });
    let inv_target = Rona::new(
        RonaKind::Element,
        "InvTarget",
        RonaBody::Rect {
            width: 84.0,
            height: 84.0,
            corner_radius: [8.0; 4],
            fill: Some(Bindable::Static(Paint::Solid("#4CC9F0FF".to_string()))),
            stroke: None,
        },
    )
    .with_style(inv_style)
    .with_placement(RonaPlacement {
        x: 56.0,
        y: -52.0,
        ..Default::default()
    })
    .with_child(inv_mask);

    // 3. Luminance + feathered mask (bottom center)
    let lum_mask = Rona::new(
        RonaKind::Element,
        "LumMaskGrad",
        RonaBody::Rect {
            width: 150.0,
            height: 60.0,
            corner_radius: [10.0; 4],
            fill: Some(Bindable::Static(Paint::LinearGradient {
                start: [0.0, 0.5],
                end: [1.0, 0.5],
                stops: vec![
                    GradientStop {
                        offset: 0.0,
                        color: "#000000FF".to_string(),
                    },
                    GradientStop {
                        offset: 1.0,
                        color: "#FFFFFFFF".to_string(),
                    },
                ],
            })),
            stroke: None,
        },
    );
    let lum_mask_id = lum_mask.id;
    let mut lum_style = RonaStyle::default();
    lum_style.masks.push(MaskSpec {
        mask_node_id: Some(lum_mask_id),
        kind: MaskKind::Luminance,
        mode: MaskCombineMode::Add,
        feather: 6.0,
        keep_mask_visible: false,
    });
    let lum_target = Rona::new(
        RonaKind::Element,
        "LumTarget",
        RonaBody::Rect {
            width: 180.0,
            height: 76.0,
            corner_radius: [0.0; 4],
            fill: Some(Bindable::Static(Paint::Solid("#FFD166FF".to_string()))),
            stroke: None,
        },
    )
    .with_style(lum_style)
    .with_placement(RonaPlacement {
        x: 0.0,
        y: 56.0,
        ..Default::default()
    })
    .with_child(lum_mask);

    let root = base_project("Masks")
        .with_child(alpha_target)
        .with_child(inv_target)
        .with_child(lum_target);

    verify_golden(
        "masks_alpha_inverted_luminance_feathered",
        &root,
        0.0,
        Some("#12151EFF"),
        &[],
        None,
    );
}

#[test]
fn golden_07_blend_modes_multiply_screen() {
    let base_circle = Rona::new(
        RonaKind::Element,
        "BaseCircle",
        RonaBody::Circle {
            radius: 68.0,
            fill: Some(Bindable::Static(Paint::Solid("#FF595EFF".to_string()))),
            stroke: None,
        },
    )
    .with_placement(RonaPlacement {
        x: 0.0,
        y: -26.0,
        ..Default::default()
    });

    let mut mul_style = RonaStyle::default();
    mul_style.blend_mode = BlendMode::Multiply;
    let mul_circle = Rona::new(
        RonaKind::Element,
        "MultiplyCircle",
        RonaBody::Circle {
            radius: 64.0,
            fill: Some(Bindable::Static(Paint::Solid("#1982C4FF".to_string()))),
            stroke: None,
        },
    )
    .with_style(mul_style)
    .with_placement(RonaPlacement {
        x: -44.0,
        y: 34.0,
        ..Default::default()
    });

    let mut scr_style = RonaStyle::default();
    scr_style.blend_mode = BlendMode::Screen;
    let scr_circle = Rona::new(
        RonaKind::Element,
        "ScreenCircle",
        RonaBody::Circle {
            radius: 64.0,
            fill: Some(Bindable::Static(Paint::Solid("#8AC926FF".to_string()))),
            stroke: None,
        },
    )
    .with_style(scr_style)
    .with_placement(RonaPlacement {
        x: 44.0,
        y: 34.0,
        ..Default::default()
    });

    let root = base_project("BlendModes")
        .with_child(base_circle)
        .with_child(mul_circle)
        .with_child(scr_circle);

    verify_golden(
        "blend_modes_multiply_screen",
        &root,
        0.0,
        Some("#888E9CFF"),
        &[],
        None,
    );
}

#[test]
fn golden_08_filters_blur_glow_adjust() {
    let mut blur_style = RonaStyle::default();
    blur_style.filters.push(FilterEffect::Blur { radius: 8.0 });
    let blurred = Rona::new(
        RonaKind::Element,
        "BlurredBox",
        RonaBody::Rect {
            width: 72.0,
            height: 72.0,
            corner_radius: [12.0; 4],
            fill: Some(Bindable::Static(Paint::Solid("#3A86FFFF".to_string()))),
            stroke: None,
        },
    )
    .with_style(blur_style)
    .with_placement(RonaPlacement {
        x: -60.0,
        y: -48.0,
        ..Default::default()
    });

    let mut glow_style = RonaStyle::default();
    glow_style.filters.push(FilterEffect::Glow {
        color: "#FFBE0BFF".to_string(),
        radius: 14.0,
        intensity: 1.2,
    });
    let glowing = Rona::new(
        RonaKind::Element,
        "GlowingCircle",
        RonaBody::Circle {
            radius: 34.0,
            fill: Some(Bindable::Static(Paint::Solid("#FB5607FF".to_string()))),
            stroke: None,
        },
    )
    .with_style(glow_style)
    .with_placement(RonaPlacement {
        x: 58.0,
        y: -48.0,
        ..Default::default()
    });

    let mut adj_style = RonaStyle::default();
    adj_style.set_color_adjust(Some(ColorAdjust {
        exposure: 0.25,
        contrast: 0.35,
        saturation: 0.4,
        temperature: 0.3,
        ..Default::default()
    }));
    let adjusted = Rona::new(
        RonaKind::Element,
        "AdjustedBar",
        RonaBody::Rect {
            width: 190.0,
            height: 58.0,
            corner_radius: [12.0; 4],
            fill: Some(Bindable::Static(Paint::LinearGradient {
                start: [0.0, 0.5],
                end: [1.0, 0.5],
                stops: vec![
                    GradientStop {
                        offset: 0.0,
                        color: "#336699FF".to_string(),
                    },
                    GradientStop {
                        offset: 1.0,
                        color: "#996633FF".to_string(),
                    },
                ],
            })),
            stroke: None,
        },
    )
    .with_style(adj_style)
    .with_placement(RonaPlacement {
        x: 0.0,
        y: 58.0,
        ..Default::default()
    });

    let root = base_project("Filters")
        .with_child(blurred)
        .with_child(glowing)
        .with_child(adjusted);

    verify_golden(
        "filters_blur_glow_adjust",
        &root,
        0.0,
        Some("#101218FF"),
        &[],
        None,
    );
}

#[test]
fn golden_09_transition_angled_slide_alpha() {
    struct SyntheticTransitionProvider;

    impl FrameProvider for SyntheticTransitionProvider {
        fn sample_video_frame(
            &mut self,
            _asset_id: Uuid,
            _media_time: f64,
            _width: u32,
            _height: u32,
        ) -> Option<Arc<Vec<u8>>> {
            None
        }

        fn sample_transition_sources(
            &mut self,
            _target_a: Option<Uuid>,
            _target_b: Option<Uuid>,
            _timeline_time: f64,
            width: u32,
            height: u32,
        ) -> Option<(TransitionSource, TransitionSource)> {
            let w = width as usize;
            let h = height as usize;
            let mut a = vec![0u8; w * h * 4];
            let mut b = vec![0u8; w * h * 4];
            for y in 0..h {
                for x in 0..w {
                    let i = (y * w + x) * 4;
                    // Frame A: warm coral gradient with partial alpha vignette
                    a[i] = 235;
                    a[i + 1] = ((x * 160) / w.max(1)) as u8 + 40;
                    a[i + 2] = 75;
                    a[i + 3] = if x < 16 || y < 16 { 140 } else { 255 };
                    // Frame B: cool cyan/indigo checkerboard with alpha margin
                    let checker = ((x / 16) + (y / 16)) % 2 == 0;
                    b[i] = if checker { 35 } else { 80 };
                    b[i + 1] = if checker { 200 } else { 130 };
                    b[i + 2] = 245;
                    b[i + 3] = if x >= w.saturating_sub(16) || y >= h.saturating_sub(16) {
                        160
                    } else {
                        255
                    };
                }
            }
            Some((TransitionSource::RawRgba(Arc::new(a)), TransitionSource::RawRgba(Arc::new(b))))
        }
    }

    let tr_node = Rona::new(
        RonaKind::Transition,
        "AngledSlide",
        RonaBody::Transition {
            kind: TransitionKind::Slide,
            duration: 1.0,
            direction_deg: 35.0,
            easing: EasingKind::Linear,
            target_a: None,
            target_b: None,
            custom_wgsl: None,
            uniforms: HashMap::new(),
        },
    )
    .with_timing(RonaTiming {
        start: 0.0,
        duration: Some(1.0),
        ..Default::default()
    });

    let root = base_project("TransitionAngledSlide").with_child(tr_node);
    let mut provider = SyntheticTransitionProvider;
    verify_golden(
        "transition_angled_slide_alpha",
        &root,
        0.5,
        Some("#181A24FF"),
        &[],
        Some(&mut provider),
    );
}

#[test]
fn golden_10_component_ref_reveal_wipe() {
    let comp_card = Rona::new(
        RonaKind::Element,
        "BadgeBg",
        RonaBody::Rect {
            width: 184.0,
            height: 88.0,
            corner_radius: [18.0; 4],
            fill: Some(Bindable::Static(Paint::LinearGradient {
                start: [0.0, 0.0],
                end: [1.0, 1.0],
                stops: vec![
                    GradientStop {
                        offset: 0.0,
                        color: "#7209B7FF".to_string(),
                    },
                    GradientStop {
                        offset: 1.0,
                        color: "#F72585FF".to_string(),
                    },
                ],
            })),
            stroke: Some(StrokeSpec {
                paint: Paint::Solid("#FFFFFFFF".to_string()),
                width: 2.0,
                ..Default::default()
            }),
        },
    );

    let comp_label = Rona::new(
        RonaKind::Text,
        "BadgeLabel",
        RonaBody::Text(TextDoc {
            spans: vec![TextSpan {
                text: Bindable::input("title", "RONA".to_string()),
                ..Default::default()
            }],
            font_family: "Default".to_string(),
            font_size: 28.0,
            font_weight: 700,
            fill: Paint::Solid("#FFFFFFFF".to_string()),
            align: TextAlign::Center,
            line_height: 1.2,
            letter_spacing: 2.0,
            ..Default::default()
        }),
    );

    let comp_root = Rona::new(RonaKind::Template, "ReusableBadge", RonaBody::Empty)
        .with_canvas(CanvasSpec {
            width: 200,
            height: 100,
            fps: 30,
            background: None,
        })
        .with_input(InputDef {
            key: "title".to_string(),
            label: "Badge Title".to_string(),
            kind: InputKind::Text,
            default_value: rona_core::serde_json::Value::String("RONA".to_string()),
            group: Some("Content".to_string()),
            description: Some("Label displayed inside the badge".to_string()),
        })
        .with_child(comp_card)
        .with_child(comp_label);
    let comp_pkg = RonaPackage::new(comp_root);
    assert_eq!(comp_pkg.manifest.schema_version, CURRENT_SCHEMA_VERSION);
    let comp_id = comp_pkg.manifest.id;

    let mut overrides = HashMap::new();
    overrides.insert(
        "title".to_string(),
        rona_core::serde_json::Value::String("WIPE IN".to_string()),
    );

    let comp_ref = Rona::new(
        RonaKind::Element,
        "BadgeInstance",
        RonaBody::ComponentRef {
            target_id: comp_id,
            package_rel_path: None,
            input_overrides: overrides,
        },
    )
    .with_timing(RonaTiming {
        start: 0.0,
        duration: Some(2.0),
        ..Default::default()
    })
    .with_in_preset(MotionPreset {
        kind: MotionPresetKind::WipeIn,
        duration: 1.0,
        delay: 0.0,
        easing: EasingKind::Linear,
        intensity: 1.0,
        direction_deg: 0.0,
    });

    let root = base_project("ComponentRefWipe").with_child(comp_ref);
    verify_golden(
        "component_ref_reveal_wipe",
        &root,
        0.55,
        Some("#10131CFF"),
        &[comp_pkg],
        None,
    );
}

#[test]
fn golden_11_nested_layout_row_in_column() {
    let chip = |name: &str, color: &str, w: f32, h: f32| {
        Rona::new(
            RonaKind::Element,
            name,
            RonaBody::Rect {
                width: w,
                height: h,
                corner_radius: [8.0; 4],
                fill: Some(Bindable::Static(Paint::Solid(color.to_string()))),
                stroke: None,
            },
        )
    };

    let row_top = Rona::new(RonaKind::Group, "RowTop", RonaBody::Empty)
        .with_layout(LayoutSpec {
            direction: LayoutDirection::Row,
            align: LayoutAlign::Center,
            gap: 10.0,
            padding: [6.0; 4],
            ..Default::default()
        })
        .with_child(chip("A1", "#EF476FFF", 52.0, 44.0))
        .with_child(chip("A2", "#FFD166FF", 52.0, 44.0))
        .with_child(chip("A3", "#06D6A0FF", 52.0, 44.0));

    let row_bottom = Rona::new(RonaKind::Group, "RowBottom", RonaBody::Empty)
        .with_layout(LayoutSpec {
            direction: LayoutDirection::Row,
            align: LayoutAlign::Center,
            gap: 12.0,
            padding: [6.0; 4],
            ..Default::default()
        })
        .with_child(chip("B1", "#118AB2FF", 82.0, 52.0))
        .with_child(chip("B2", "#9B5DE5FF", 82.0, 52.0));

    let col = Rona::new(RonaKind::Group, "OuterColumn", RonaBody::Empty)
        .with_layout(LayoutSpec {
            direction: LayoutDirection::Column,
            align: LayoutAlign::Center,
            gap: 16.0,
            padding: [12.0; 4],
            ..Default::default()
        })
        .with_child(row_top)
        .with_child(row_bottom);

    let root = base_project("NestedLayout").with_child(col);
    verify_golden(
        "nested_layout_row_in_column",
        &root,
        0.0,
        Some("#151924FF"),
        &[],
        None,
    );
}

#[test]
fn golden_12_mask_feather_keyframe_animation() {
    let anim = RonaAnimation::new()
        .with_keyframe(
            Keyframe::at(0.0)
                .with_easing(EasingKind::Linear)
                .with_f32(AnimProp::Blur, 0.0),
        )
        .with_keyframe(
            Keyframe::at(1.0)
                .with_easing(EasingKind::Linear)
                .with_f32(AnimProp::Blur, 20.0),
        );

    let mask_rect = Rona::new(
        RonaKind::Element,
        "AnimatedFeatherMask",
        RonaBody::Rect {
            width: 132.0,
            height: 132.0,
            corner_radius: [20.0; 4],
            fill: Some(Bindable::Static(Paint::Solid("#FFFFFFFF".to_string()))),
            stroke: None,
        },
    )
    .with_timing(RonaTiming {
        start: 0.0,
        duration: Some(1.0),
        ..Default::default()
    })
    .with_anim(anim);
    let mask_id = mask_rect.id;

    let mut target_style = RonaStyle::default();
    target_style.masks.push(MaskSpec {
        mask_node_id: Some(mask_id),
        kind: MaskKind::Alpha,
        mode: MaskCombineMode::Add,
        feather: 0.0,
        keep_mask_visible: false,
    });

    let target = Rona::new(
        RonaKind::Element,
        "MaskedTarget",
        RonaBody::Rect {
            width: 220.0,
            height: 220.0,
            corner_radius: [0.0; 4],
            fill: Some(Bindable::Static(Paint::LinearGradient {
                start: [0.0, 0.0],
                end: [1.0, 1.0],
                stops: vec![
                    GradientStop {
                        offset: 0.0,
                        color: "#00F5D4FF".to_string(),
                    },
                    GradientStop {
                        offset: 1.0,
                        color: "#00BBF9FF".to_string(),
                    },
                ],
            })),
            stroke: None,
        },
    )
    .with_style(target_style)
    .with_timing(RonaTiming {
        start: 0.0,
        duration: Some(1.0),
        ..Default::default()
    })
    .with_child(mask_rect);

    let root = base_project("MaskFeatherKeyframe").with_child(target);
    verify_golden(
        "mask_feather_keyframe_animation",
        &root,
        0.5,
        Some("#0D1017FF"),
        &[],
        None,
    );
}

#[test]
fn golden_13_chroma_key_and_karaoke_captions() {
    // Validate WGSL shader helper sanity check
    assert!(rona_render::validate_wgsl("").is_err());
    assert!(rona_render::validate_wgsl("fn foo() {}").is_err());

    // Green-screen foreground card keyed out over a dark studio canvas + Lut3D graded accent
    let mut chroma_style = RonaStyle::default();
    chroma_style.filters.push(FilterEffect::ChromaKey {
        color: "#00FF00FF".to_string(),
        similarity: 0.35,
        smoothness: 0.12,
        spill: 0.35,
    });
    let chroma_plate = Rona::new(
        RonaKind::Element,
        "GreenScreenPlate",
        RonaBody::Rect {
            width: 180.0,
            height: 76.0,
            corner_radius: [12.0; 4],
            fill: Some(Bindable::Static(Paint::LinearGradient {
                start: [0.0, 0.5],
                end: [1.0, 0.5],
                stops: vec![
                    GradientStop {
                        offset: 0.0,
                        color: "#00FF00FF".to_string(),
                    },
                    GradientStop {
                        offset: 0.5,
                        color: "#00FF00FF".to_string(),
                    },
                    GradientStop {
                        offset: 1.0,
                        color: "#FF3B30FF".to_string(),
                    },
                ],
            })),
            stroke: None,
        },
    )
    .with_style(chroma_style)
    .with_placement(RonaPlacement {
        x: 0.0,
        y: -52.0,
        ..Default::default()
    });

    let mut lut_style = RonaStyle::default();
    lut_style.filters.push(FilterEffect::Lut3D {
        asset_rel_path: "luts/cinematic_warm.cube".to_string(),
        intensity: 0.75,
    });
    let lut_badge = Rona::new(
        RonaKind::Element,
        "LutGradedAccent",
        RonaBody::Circle {
            radius: 22.0,
            fill: Some(Bindable::Static(Paint::Solid("#4CC9F0FF".to_string()))),
            stroke: None,
        },
    )
    .with_style(lut_style)
    .with_placement(RonaPlacement {
        x: 72.0,
        y: -52.0,
        ..Default::default()
    });

    // Narrator karaoke caption with SpanTiming & SpanActiveStyle (active at t = 0.75s)
    let karaoke = Rona::new(
        RonaKind::Text,
        "NarratorKaraoke",
        RonaBody::Text(TextDoc {
            spans: vec![
                TextSpan {
                    text: Bindable::Static("Build ".to_string()),
                    timing: Some(SpanTiming {
                        start_sec: 0.0,
                        end_sec: 0.5,
                    }),
                    active_style: Some(SpanActiveStyle {
                        fill: Some(Paint::Solid("#FFD166FF".to_string())),
                        highlight: Some(Paint::Solid("#2B2D42DD".to_string())),
                        scale: Some(1.16),
                        ..Default::default()
                    }),
                    ..Default::default()
                },
                TextSpan {
                    text: Bindable::Static("faster ".to_string()),
                    timing: Some(SpanTiming {
                        start_sec: 0.5,
                        end_sec: 1.0,
                    }),
                    active_style: Some(SpanActiveStyle {
                        fill: Some(Paint::Solid("#0B0D14FF".to_string())),
                        highlight: Some(Paint::Solid("#FFD166FF".to_string())),
                        scale: Some(1.20),
                        ..Default::default()
                    }),
                    ..Default::default()
                },
                TextSpan {
                    text: Bindable::Static("with Rona".to_string()),
                    timing: Some(SpanTiming {
                        start_sec: 1.0,
                        end_sec: 1.5,
                    }),
                    active_style: Some(SpanActiveStyle {
                        fill: Some(Paint::Solid("#06D6A0FF".to_string())),
                        highlight: Some(Paint::Solid("#1B263BDD".to_string())),
                        scale: Some(1.16),
                        ..Default::default()
                    }),
                    ..Default::default()
                },
            ],
            font_family: "Default".to_string(),
            font_size: 22.0,
            font_weight: 700,
            fill: Paint::Solid("#FFFFFFFF".to_string()),
            align: TextAlign::Center,
            line_height: 1.3,
            background: Some(TextBackground {
                paint: Paint::Solid("#00000088".to_string()),
                padding_x: 10.0,
                padding_y: 6.0,
                corner_radius: 10.0,
                mode: TextBackgroundMode::Box,
            }),
            ..Default::default()
        }),
    )
    .with_placement(RonaPlacement {
        width: Some(220.0),
        ..Default::default()
    })
    .with_timing(RonaTiming {
        start: 0.0,
        duration: Some(2.0),
        ..Default::default()
    })
    .with_placement(RonaPlacement {
        x: 0.0,
        y: 54.0,
        ..Default::default()
    });

    let root = base_project("ChromaKeyAndKaraoke")
        .with_child(chroma_plate)
        .with_child(lut_badge)
        .with_child(karaoke);

    verify_golden(
        "chroma_key_and_karaoke_captions",
        &root,
        0.75,
        Some("#141824FF"),
        &[],
        None,
    );
}
