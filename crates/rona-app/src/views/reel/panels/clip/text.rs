use crate::components::color_picker::{color_picker_field_rgba, paint_picker_field};
use crate::components::icons::Icon;
use crate::components::input::{
    compact_number_row, labeled_row, segmented_group, select_row, switch_row, UnitPlacement,
};
use crate::components::panel::panel_section;
use crate::components::slider::stacked_slider_row;
use crate::components::typography::{available_font_weights, font_family_picker, snap_weight_for_family, weight_label};
use crate::state::ReelActions;
use crate::theme;
use egui::RichText;
use rona_core::{
    Bindable, CaptionStyle, DropShadow, EasingKind, Paint, Rona, RonaBody, SpanActiveStyle,
    StrokeAlign, StrokeSpec, TextAlign, TextBackground, TextBackgroundMode, TextSpan,
};
use rona_reel::ReelWorkspace;

const WEIGHT_CHOICES: &[(u16, &str)] = &[
    (400, "Regular (400)"),
    (500, "Medium (500)"),
    (600, "SemiBold (600)"),
    (700, "Bold (700)"),
    (800, "ExtraBold (800)"),
    (900, "Black (900)"),
];

const ACTIVE_EASING_CHOICES: &[(EasingKind, &str)] = &[
    (EasingKind::EaseOutCubic, "Ease Out (Halus)"),
    (EasingKind::EaseOutBack, "Pop Memantul (Back)"),
    (EasingKind::EaseOutBounce, "Memantul (Bounce)"),
    (EasingKind::EaseInOutCubic, "Ease In-Out"),
    (EasingKind::Linear, "Linear"),
    (EasingKind::Steps { count: 1, jump_start: true }, "Instan (Step)"),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum SubtitleStyleTarget {
    #[default]
    Passive,
    Active,
}

/// Bangun `CaptionStyle` penuh dari klip Subtitle aktif (Pasif + Aktif + BG + Bayangan)
/// untuk diterapkan ke semua klip subtitle di proyek.
pub(super) fn caption_style_from_clip(clip: &Rona, workspace: &ReelWorkspace) -> Option<CaptionStyle> {
    let RonaBody::Text(doc) = &clip.body else {
        return None;
    };
    let active_style = doc.spans.iter().find_map(|s| s.active_style.clone());
    let active_hex = active_style
        .as_ref()
        .and_then(|a| a.fill.as_ref())
        .map(|p| p.primary_hex().to_string())
        .unwrap_or_else(|| "#FFE600".to_string());
    let pill_paint = active_style
        .as_ref()
        .and_then(|a| a.highlight.clone());
    let active_scale = active_style
        .as_ref()
        .and_then(|a| a.scale)
        .unwrap_or(1.1);
    let (cw, _) = workspace
        .root
        .canvas
        .as_ref()
        .map(|c| (c.width, c.height))
        .unwrap_or((1080, 1920));
    Some(CaptionStyle {
        font_family: doc.font_family.clone(),
        font_size: doc.font_size,
        font_weight: doc.font_weight,
        italic: doc.italic,
        letter_spacing: doc.letter_spacing,
        line_height: doc.line_height,
        align: doc.align,
        text_transform: doc.text_transform,
        base_fill: doc.fill.clone(),
        active_fill: Paint::Solid(active_hex),
        active_highlight: pill_paint,
        active_scale,
        max_width: clip.placement.width.or(Some((cw as f32 * 0.84).max(320.0))),
        stroke: doc.stroke.clone(),
        background: doc.background.clone(),
        drop_shadows: clip.style.drop_shadows.clone(),
        active_style,
        y_offset: clip.placement.y,
    })
}

/// Tab Teks di panel kanan: khusus mengedit isi teks, Tipografi, Warna, Latar Belakang, dan Bayangan.
/// Untuk klip Subtitle, tersedia pemilih **Teks Pasif** dan **Teks Aktif** dengan state override penuh
/// (Transformasi + Kurva, Tipografi, Warna & Border, Latar Belakang custom, dan Bayangan khusus kata aktif).
pub(super) fn show(
    ui: &mut egui::Ui,
    _avail_w: f32,
    t_idx: usize,
    clip: &Rona,
    workspace: &ReelWorkspace,
    actions: &mut ReelActions,
) {
    let RonaBody::Text(orig_doc) = &clip.body else {
        return;
    };

    let is_subtitle = rona_reel::is_caption_clip(clip);
    let mut doc = orig_doc.clone();
    let mut text_val = doc.plain_text();
    let mut changed = false;

    // 1. Input Teks
    ui.label(
        RichText::new(if is_subtitle { "Isi Subtitle" } else { "Isi Teks" })
            .size(11.0)
            .color(theme::MUTED_FOREGROUND),
    );
    if ui
        .add(
            egui::TextEdit::multiline(&mut text_val)
                .hint_text("Ketik teks di sini...")
                .desired_rows(3)
                .desired_width(ui.available_width()),
        )
        .changed()
    {
        if is_subtitle && doc.spans.iter().any(|s| s.timing.is_some()) {
            // Perbarui kata per kata dengan span spasi terpisah agar sorotan kata aktif tidak membawa spasi
            let new_words: Vec<&str> = text_val.split_whitespace().collect();
            let template_active = doc.spans.iter().find_map(|s| s.active_style.clone());
            let old_timings: Vec<rona_core::SpanTiming> =
                doc.spans.iter().filter_map(|s| s.timing).collect();
            let dur = rona_reel::clip_duration(clip).max(0.1);
            if new_words.is_empty() {
                doc.spans = vec![TextSpan::plain("")];
            } else {
                let step = dur / new_words.len() as f64;
                let mut rebuilt = Vec::with_capacity(new_words.len() * 2);
                for (i, w) in new_words.iter().enumerate() {
                    let old_timing = old_timings.get(i).copied();
                    rebuilt.push(TextSpan {
                        text: Bindable::Static((*w).to_string()),
                        timing: old_timing.or(Some(rona_core::SpanTiming {
                            start_sec: i as f64 * step,
                            end_sec: (i + 1) as f64 * step,
                        })),
                        active_style: template_active.clone(),
                        ..Default::default()
                    });
                    if i + 1 < new_words.len() {
                        rebuilt.push(TextSpan::plain(" "));
                    }
                }
                doc.spans = rebuilt;
            }
        } else {
            let old_first = doc.spans.first().cloned().unwrap_or_default();
            let mut sp = old_first;
            sp.text = Bindable::Static(text_val.clone());
            doc.spans = vec![sp];
        }
        changed = true;
    }

    // Pemilih mode Teks Pasif / Teks Aktif khusus Subtitle
    let mut sub_target = SubtitleStyleTarget::Passive;
    if is_subtitle {
        ui.add_space(4.0);
        let mode_id = ui.scope_id().with(("sub_style_target", clip.id));
        sub_target = ui
            .ctx()
            .data(|d| d.get_temp::<SubtitleStyleTarget>(mode_id))
            .unwrap_or(SubtitleStyleTarget::Passive);
        if let Some(sel) = segmented_group(
            ui,
            (clip.id, "sub_target_seg"),
            &[
                (None, "Teks Pasif", sub_target == SubtitleStyleTarget::Passive),
                (None, "Teks Aktif", sub_target == SubtitleStyleTarget::Active),
            ],
        ) {
            sub_target = if sel == 0 {
                SubtitleStyleTarget::Passive
            } else {
                SubtitleStyleTarget::Active
            };
            ui.ctx().data_mut(|d| d.insert_temp(mode_id, sub_target));
        }
    }

    let mut drop_shadow = clip.style.drop_shadows.first().cloned();
    let mut inner_shadow = clip.style.inner_shadows.first().cloned();
    let mut shadow_changed = false;

    if is_subtitle && sub_target == SubtitleStyleTarget::Active {
        // === MODE TEKS AKTIF (STATE OVERRIDE FLEKSIBEL + KURVA EASING) ===
        let cur_active = doc
            .spans
            .iter()
            .find_map(|s| s.active_style.clone())
            .unwrap_or_default();

        let mut active_scale = cur_active.scale.unwrap_or(1.1);
        let mut offset_x = cur_active.offset_x.unwrap_or(0.0);
        let mut offset_y = cur_active.offset_y.unwrap_or(0.0);
        let mut rotation_deg = cur_active.rotation_deg.unwrap_or(0.0);
        let mut opacity_pct = cur_active.opacity.unwrap_or(1.0) * 100.0;
        let mut active_easing = cur_active.easing.clone().unwrap_or(EasingKind::EaseOutCubic);
        let mut transition_sec = cur_active.transition_sec.unwrap_or(0.08);

        let mut use_active_weight = cur_active.font_weight.is_some();
        let mut active_weight = cur_active.font_weight.unwrap_or(doc.font_weight);
        let mut active_italic = cur_active.italic.unwrap_or(doc.italic);
        let mut active_underline = cur_active.underline.unwrap_or(false);
        let mut active_strike = cur_active.strikethrough.unwrap_or(false);

        let mut use_active_fill = cur_active.fill.is_some();
        let mut active_paint = cur_active
            .fill
            .clone()
            .unwrap_or_else(|| Paint::Solid("#FFE600".to_string()));

        let mut use_active_stroke = cur_active.stroke.is_some();
        let mut active_stroke = cur_active.stroke.clone().unwrap_or(StrokeSpec {
            paint: Paint::Solid("#000000".to_string()),
            width: 5.0,
            align: StrokeAlign::Outside,
            ..Default::default()
        });

        let mut use_active_bg = cur_active.background.is_some() || cur_active.highlight.is_some();
        let mut active_bg = cur_active.background.clone().unwrap_or_else(|| {
            let paint = cur_active
                .highlight
                .clone()
                .unwrap_or_else(|| Paint::Solid("#6366F1".to_string()));
            TextBackground {
                paint,
                padding_x: 10.0,
                padding_y: 4.0,
                corner_radius: 10.0,
                mode: TextBackgroundMode::Box,
            }
        });

        let mut use_active_shadow = cur_active.drop_shadow.is_some();
        let mut active_shadow = cur_active.drop_shadow.clone().unwrap_or(DropShadow {
            color: "#FFE600B0".to_string(),
            offset_x: 0.0,
            offset_y: 0.0,
            blur: 14.0,
            spread: 0.0,
        });

        let mut karaoke_changed = false;

        // 1. Transformasi & Kurva Transisi Kata Aktif
        panel_section(
            ui,
            (clip.id, "sec_sub_active_tf"),
            "Transformasi & Kurva",
            true,
            |_| {},
            |ui| {
                if stacked_slider_row(ui, "Skala Pop", &mut active_scale, 1.0..=1.6, "x", 2) {
                    karaoke_changed = true;
                }
                if compact_number_row(
                    ui,
                    "Offset X",
                    &mut offset_x,
                    -60.0..=60.0,
                    1.0,
                    "px",
                    UnitPlacement::End,
                    0,
                ) {
                    karaoke_changed = true;
                }
                if compact_number_row(
                    ui,
                    "Offset Y",
                    &mut offset_y,
                    -60.0..=60.0,
                    1.0,
                    "px",
                    UnitPlacement::End,
                    0,
                ) {
                    karaoke_changed = true;
                }
                if compact_number_row(
                    ui,
                    "Rotasi",
                    &mut rotation_deg,
                    -30.0..=30.0,
                    0.5,
                    "°",
                    UnitPlacement::End,
                    1,
                ) {
                    karaoke_changed = true;
                }
                if stacked_slider_row(ui, "Opasitas", &mut opacity_pct, 0.0..=100.0, "%", 0) {
                    karaoke_changed = true;
                }

                let cur_ease_lbl = ACTIVE_EASING_CHOICES
                    .iter()
                    .find(|(e, _)| *e == active_easing)
                    .map(|(_, l)| *l)
                    .unwrap_or("Ease Out (Halus)");
                select_row(
                    ui,
                    (clip.id, "sub_act_easing"),
                    "Kurva Transisi",
                    cur_ease_lbl,
                    |ui| {
                        for (ek, lbl) in ACTIVE_EASING_CHOICES {
                            if ui.selectable_label(active_easing == *ek, *lbl).clicked() {
                                active_easing = ek.clone();
                                karaoke_changed = true;
                            }
                        }
                    },
                );
                if compact_number_row(
                    ui,
                    "Durasi Transisi",
                    &mut transition_sec,
                    0.0..=0.35,
                    0.01,
                    "dtk",
                    UnitPlacement::End,
                    2,
                ) {
                    karaoke_changed = true;
                }
            },
        );

        // 2. Tipografi Kata Aktif
        panel_section(
            ui,
            (clip.id, "sec_sub_active_typo"),
            "Tipografi Aktif",
            use_active_weight || cur_active.italic.is_some() || active_underline || active_strike,
            |_| {},
            |ui| {
                if switch_row(
                    ui,
                    (clip.id, "sub_act_weight_sw"),
                    "Ketebalan Khusus",
                    &mut use_active_weight,
                ) {
                    karaoke_changed = true;
                }
                ui.add_enabled_ui(use_active_weight, |ui| {
                    let cur_w_lbl = WEIGHT_CHOICES
                        .iter()
                        .min_by_key(|(w, _)| (*w as i32 - active_weight as i32).abs())
                        .map(|(_, l)| *l)
                        .unwrap_or("ExtraBold (800)");
                    select_row(
                        ui,
                        (clip.id, "sub_act_weight_sel"),
                        "Ketebalan",
                        cur_w_lbl,
                        |ui| {
                            for &(w, lbl) in WEIGHT_CHOICES {
                                if ui.selectable_label(active_weight == w, lbl).clicked() {
                                    active_weight = w;
                                    karaoke_changed = true;
                                }
                            }
                        },
                    );
                });

                if let Some(sel) = segmented_group(
                    ui,
                    (clip.id, "sub_act_deco"),
                    &[
                        (Some(Icon::Italic), "Miring", active_italic),
                        (Some(Icon::Underline), "Garis", active_underline),
                        (Some(Icon::Strikethrough), "Coret", active_strike),
                    ],
                ) {
                    match sel {
                        0 => active_italic = !active_italic,
                        1 => active_underline = !active_underline,
                        _ => active_strike = !active_strike,
                    }
                    karaoke_changed = true;
                }
            },
        );

        // 3. Warna & Garis Tepi Kata Aktif
        panel_section(
            ui,
            (clip.id, "sec_sub_active_color"),
            "Warna & Garis Tepi",
            true,
            |_| {},
            |ui| {
                if switch_row(
                    ui,
                    (clip.id, "sub_act_fill_sw"),
                    "Ubah Warna Kata",
                    &mut use_active_fill,
                ) {
                    karaoke_changed = true;
                }
                ui.add_enabled_ui(use_active_fill, |ui| {
                    if let Some(np) = paint_picker_field(
                        ui,
                        (clip.id, "sub_right_act_col"),
                        "Warna Kata Aktif",
                        &active_paint,
                    ) {
                        active_paint = np;
                        karaoke_changed = true;
                    }
                });

                ui.add_space(4.0);
                if switch_row(
                    ui,
                    (clip.id, "sub_act_stroke_sw"),
                    "Border Khusus Aktif",
                    &mut use_active_stroke,
                ) {
                    karaoke_changed = true;
                }
                ui.add_enabled_ui(use_active_stroke, |ui| {
                    if let Some(np) = paint_picker_field(
                        ui,
                        (clip.id, "sub_act_stroke_col"),
                        "Warna Border",
                        &active_stroke.paint,
                    ) {
                        active_stroke.paint = np;
                        karaoke_changed = true;
                    }
                    if stacked_slider_row(
                        ui,
                        "Ketebalan",
                        &mut active_stroke.width,
                        0.5..=24.0,
                        " px",
                        1,
                    ) {
                        karaoke_changed = true;
                    }
                    if let Some(sel) = segmented_group(
                        ui,
                        (clip.id, "sub_act_stroke_align"),
                        &[
                            (None, "Tengah", active_stroke.align == StrokeAlign::Center),
                            (None, "Dalam", active_stroke.align == StrokeAlign::Inside),
                            (None, "Luar", active_stroke.align == StrokeAlign::Outside),
                        ],
                    ) {
                        active_stroke.align = match sel {
                            0 => StrokeAlign::Center,
                            1 => StrokeAlign::Inside,
                            _ => StrokeAlign::Outside,
                        };
                        karaoke_changed = true;
                    }
                });
            },
        );

        // 4. Latar Belakang Kata Aktif (padding, radius, warna sendiri)
        panel_section(
            ui,
            (clip.id, "sec_sub_active_bg"),
            "Latar Belakang Aktif",
            use_active_bg,
            |_| {},
            |ui| {
                if switch_row(
                    ui,
                    (clip.id, "sub_right_pill_sw"),
                    "Aktifkan Latar Kata",
                    &mut use_active_bg,
                ) {
                    karaoke_changed = true;
                }
                ui.add_enabled_ui(use_active_bg, |ui| {
                    if let Some(np) = paint_picker_field(
                        ui,
                        (clip.id, "sub_right_pill_col"),
                        "Warna Latar",
                        &active_bg.paint,
                    ) {
                        active_bg.paint = np;
                        karaoke_changed = true;
                    }
                    if stacked_slider_row(
                        ui,
                        "Radius Sudut",
                        &mut active_bg.corner_radius,
                        0.0..=40.0,
                        " px",
                        0,
                    ) {
                        karaoke_changed = true;
                    }
                    if compact_number_row(
                        ui,
                        "Padding X",
                        &mut active_bg.padding_x,
                        0.0..=48.0,
                        1.0,
                        "px",
                        UnitPlacement::End,
                        0,
                    ) {
                        karaoke_changed = true;
                    }
                    if compact_number_row(
                        ui,
                        "Padding Y",
                        &mut active_bg.padding_y,
                        0.0..=32.0,
                        1.0,
                        "px",
                        UnitPlacement::End,
                        0,
                    ) {
                        karaoke_changed = true;
                    }
                });
            },
        );

        // 5. Bayangan / Glow Khusus Kata Aktif
        panel_section(
            ui,
            (clip.id, "sec_sub_active_shadow"),
            "Bayangan Aktif",
            use_active_shadow,
            |_| {},
            |ui| {
                if switch_row(
                    ui,
                    (clip.id, "sub_act_sh_sw"),
                    "Bayangan Khusus Aktif",
                    &mut use_active_shadow,
                ) {
                    karaoke_changed = true;
                }
                ui.add_enabled_ui(use_active_shadow, |ui| {
                    if let Some(nh) = color_picker_field_rgba(
                        ui,
                        (clip.id, "sub_act_sh_col"),
                        "Warna Bayangan",
                        &active_shadow.color,
                    ) {
                        active_shadow.color = nh;
                        karaoke_changed = true;
                    }
                    if compact_number_row(
                        ui,
                        "Offset X",
                        &mut active_shadow.offset_x,
                        -120.0..=120.0,
                        1.0,
                        "px",
                        UnitPlacement::End,
                        0,
                    ) {
                        karaoke_changed = true;
                    }
                    if compact_number_row(
                        ui,
                        "Offset Y",
                        &mut active_shadow.offset_y,
                        -120.0..=120.0,
                        1.0,
                        "px",
                        UnitPlacement::End,
                        0,
                    ) {
                        karaoke_changed = true;
                    }
                    if stacked_slider_row(
                        ui,
                        "Blur",
                        &mut active_shadow.blur,
                        0.0..=64.0,
                        " px",
                        0,
                    ) {
                        karaoke_changed = true;
                    }
                    if compact_number_row(
                        ui,
                        "Sebaran",
                        &mut active_shadow.spread,
                        -24.0..=48.0,
                        0.5,
                        "px",
                        UnitPlacement::End,
                        1,
                    ) {
                        karaoke_changed = true;
                    }
                });
            },
        );

        if karaoke_changed {
            let act = SpanActiveStyle {
                fill: if use_active_fill {
                    Some(active_paint)
                } else {
                    None
                },
                highlight: if use_active_bg {
                    Some(active_bg.paint.clone())
                } else {
                    None
                },
                background: if use_active_bg {
                    Some(active_bg)
                } else {
                    None
                },
                scale: Some(active_scale),
                offset_x: (offset_x.abs() > 0.01).then_some(offset_x),
                offset_y: (offset_y.abs() > 0.01).then_some(offset_y),
                rotation_deg: (rotation_deg.abs() > 0.01).then_some(rotation_deg),
                opacity: ((opacity_pct - 100.0).abs() > 0.5).then_some((opacity_pct / 100.0).clamp(0.0, 1.0)),
                font_weight: use_active_weight.then_some(active_weight),
                italic: (active_italic != doc.italic).then_some(active_italic),
                underline: active_underline.then_some(true),
                strikethrough: active_strike.then_some(true),
                stroke: if use_active_stroke {
                    Some(active_stroke)
                } else {
                    None
                },
                drop_shadow: if use_active_shadow {
                    Some(active_shadow)
                } else {
                    None
                },
                easing: Some(active_easing),
                transition_sec: Some(transition_sec),
            };
            for sp in &mut doc.spans {
                if sp.timing.is_some() {
                    sp.active_style = Some(act.clone());
                } else {
                    sp.active_style = None;
                }
            }
            changed = true;
        }
    } else {
        // === MODE TEKS PASIF (ATAU TEKS BIASA) ===
        // 2. Section Tipografi
        panel_section(
            ui,
            (clip.id, "sec_text_typo"),
            "Tipografi",
            true,
            |_| {},
            |ui| {
                labeled_row(ui, "Font", |ui| {
                    if font_family_picker(
                        ui,
                        (clip.id, "right_text_font"),
                        theme::INSPECTOR_CONTROL_W,
                        &mut doc.font_family,
                        &workspace.root.fonts,
                    ) {
                        doc.font_weight = snap_weight_for_family(&doc.font_family, doc.font_weight);
                        for sp in &mut doc.spans {
                            sp.font_family = None;
                        }
                        changed = true;
                    }
                });

                if stacked_slider_row(ui, "Ukuran Font", &mut doc.font_size, 12.0..=180.0, " px", 0)
                {
                    changed = true;
                }

                let avail_weights = available_font_weights(&doc.font_family);
                let snapped_w = snap_weight_for_family(&doc.font_family, doc.font_weight);
                select_row(
                    ui,
                    (clip.id, "right_text_weight"),
                    "Ketebalan",
                    weight_label(snapped_w),
                    |ui| {
                        for w in &avail_weights {
                            if ui
                                .selectable_label(snapped_w == *w, weight_label(*w))
                                .clicked()
                            {
                                doc.font_weight = *w;
                                for sp in &mut doc.spans {
                                    sp.font_weight = None;
                                }
                                changed = true;
                            }
                        }
                    },
                );

                select_row(
                    ui,
                    (clip.id, "right_text_transform"),
                    "Kapitalisasi",
                    doc.text_transform.label(),
                    |ui| {
                        for &tf in rona_core::TextTransform::ALL {
                            if ui
                                .selectable_label(doc.text_transform == tf, tf.label())
                                .clicked()
                            {
                                doc.text_transform = tf;
                                changed = true;
                            }
                        }
                    },
                );

                // Gaya Miring / Garis Bawah / Coret
                let mut underline = doc.spans.first().is_some_and(|s| s.underline);
                let mut strike = doc.spans.first().is_some_and(|s| s.strikethrough);
                if let Some(sel) = segmented_group(
                    ui,
                    (clip.id, "right_text_deco"),
                    &[
                        (Some(Icon::Italic), "Miring", doc.italic),
                        (Some(Icon::Underline), "Garis", underline),
                        (Some(Icon::Strikethrough), "Coret", strike),
                    ],
                ) {
                    match sel {
                        0 => doc.italic = !doc.italic,
                        1 => {
                            underline = !underline;
                            for sp in &mut doc.spans {
                                sp.underline = underline;
                            }
                        }
                        _ => {
                            strike = !strike;
                            for sp in &mut doc.spans {
                                sp.strikethrough = strike;
                            }
                        }
                    }
                    changed = true;
                }

                // Perataan Teks
                if let Some(sel) = segmented_group(
                    ui,
                    (clip.id, "right_text_align"),
                    &[
                        (Some(Icon::AlignLeft), "Kiri", doc.align == TextAlign::Left),
                        (Some(Icon::AlignCenter), "Tengah", doc.align == TextAlign::Center),
                        (Some(Icon::AlignRight), "Kanan", doc.align == TextAlign::Right),
                    ],
                ) {
                    doc.align = match sel {
                        0 => TextAlign::Left,
                        1 => TextAlign::Center,
                        _ => TextAlign::Right,
                    };
                    changed = true;
                }

                if compact_number_row(
                    ui,
                    "Jarak Huruf",
                    &mut doc.letter_spacing,
                    -10.0..=40.0,
                    0.2,
                    "px",
                    UnitPlacement::End,
                    1,
                ) {
                    changed = true;
                }
                if compact_number_row(
                    ui,
                    "Tinggi Baris",
                    &mut doc.line_height,
                    0.7..=2.5,
                    0.02,
                    "x",
                    UnitPlacement::End,
                    2,
                ) {
                    changed = true;
                }
            },
        );

        // 3. Section Warna (Warna Teks Pasif & Garis Tepi Tengah/Dalam/Luar)
        panel_section(
            ui,
            (clip.id, "sec_text_color"),
            "Warna",
            true,
            |_| {},
            |ui| {
                if let Some(np) = paint_picker_field(
                    ui,
                    (clip.id, "right_text_fill"),
                    "Warna Teks",
                    &doc.fill,
                ) {
                    doc.fill = np.clone();
                    for sp in &mut doc.spans {
                        if sp.fill.is_some() {
                            sp.fill = Some(Bindable::Static(np.clone()));
                        }
                    }
                    changed = true;
                }


            },
        );

        // 4. Section Latar Belakang
        panel_section(
            ui,
            (clip.id, "sec_text_bg"),
            "Latar Belakang",
            doc.background.is_some(),
            |_| {},
            |ui| {
                let mut has_bg = doc.background.is_some();
                let mut bg_edit = doc.background.clone().unwrap_or(TextBackground {
                    paint: Paint::Solid("#000000B0".to_string()),
                    padding_x: 10.0,
                    padding_y: 5.0,
                    corner_radius: 10.0,
                    mode: TextBackgroundMode::Box,
                });
                let mut bg_changed = false;
                if switch_row(
                    ui,
                    (clip.id, "right_text_bg_sw"),
                    "Aktifkan Latar",
                    &mut has_bg,
                ) {
                    bg_changed = true;
                }
                ui.add_enabled_ui(has_bg, |ui| {
                    if let Some(np) = paint_picker_field(
                        ui,
                        (clip.id, "right_text_bg_col"),
                        "Warna Latar",
                        &bg_edit.paint,
                    ) {
                        bg_edit.paint = np;
                        bg_changed = true;
                    }
                    if let Some(sel) = segmented_group(
                        ui,
                        (clip.id, "right_text_bg_mode"),
                        &[
                            (None, "Kotak", bg_edit.mode == TextBackgroundMode::Box),
                            (None, "Per Baris", bg_edit.mode == TextBackgroundMode::PerLine),
                        ],
                    ) {
                        bg_edit.mode = if sel == 0 {
                            TextBackgroundMode::Box
                        } else {
                            TextBackgroundMode::PerLine
                        };
                        bg_changed = true;
                    }
                    if stacked_slider_row(
                        ui,
                        "Radius Sudut",
                        &mut bg_edit.corner_radius,
                        0.0..=40.0,
                        " px",
                        0,
                    ) {
                        bg_changed = true;
                    }
                    if compact_number_row(
                        ui,
                        "Padding X",
                        &mut bg_edit.padding_x,
                        0.0..=64.0,
                        1.0,
                        "px",
                        UnitPlacement::End,
                        0,
                    ) {
                        bg_changed = true;
                    }
                    if compact_number_row(
                        ui,
                        "Padding Y",
                        &mut bg_edit.padding_y,
                        0.0..=48.0,
                        1.0,
                        "px",
                        UnitPlacement::End,
                        0,
                    ) {
                        bg_changed = true;
                    }
                });
                if bg_changed {
                    doc.background = if has_bg { Some(bg_edit) } else { None };
                    changed = true;
                }
            },
        );

        // 5. Section Bayangan & Garis Tepi (digabung lengkap sama seperti tab Dasar elemen lain)
        let mut ds_enabled = drop_shadow.is_some();
        let mut ds = drop_shadow.clone().unwrap_or(DropShadow {
            color: "#000000B0".to_string(),
            offset_x: 0.0,
            offset_y: 6.0,
            blur: 12.0,
            spread: 0.0,
        });
        let mut is_enabled = inner_shadow.is_some();
        let mut inner_sh = inner_shadow.clone().unwrap_or(rona_core::InnerShadow {
            color: "#00000080".to_string(),
            offset_x: 0.0,
            offset_y: 4.0,
            blur: 10.0,
            choke: 0.0,
        });
        let mut st_enabled = doc.stroke.is_some();
        let mut st = doc.stroke.clone().unwrap_or(StrokeSpec {
            paint: Paint::Solid("#000000".to_string()),
            width: 4.0,
            align: StrokeAlign::Outside,
            ..Default::default()
        });
        let mut stroke_changed = false;
        let mut reset_ss = false;
        let has_ss = ds_enabled || is_enabled || st_enabled;

        panel_section(
            ui,
            (clip.id, "sec_text_shadow_stroke"),
            "Bayangan & Garis Tepi",
            has_ss,
            |ui| {
                ui.add_enabled_ui(has_ss, |ui| {
                    if crate::components::button::subtle_button(ui, "Reset") {
                        reset_ss = true;
                    }
                });
            },
            |ui| {
                if switch_row(ui, (clip.id, "right_text_ds_sw"), "Bayangan Luar (Drop Shadow)", &mut ds_enabled) {
                    shadow_changed = true;
                }
                ui.add_enabled_ui(ds_enabled, |ui| {
                    if let Some(nh) = color_picker_field_rgba(ui, (clip.id, "right_text_ds_col"), "Warna Bayangan", &ds.color) {
                        ds.color = nh;
                        shadow_changed = true;
                    }
                    if compact_number_row(ui, "Offset X", &mut ds.offset_x, -200.0..=200.0, 1.0, "px", UnitPlacement::End, 0) {
                        shadow_changed = true;
                    }
                    if compact_number_row(ui, "Offset Y", &mut ds.offset_y, -200.0..=200.0, 1.0, "px", UnitPlacement::End, 0) {
                        shadow_changed = true;
                    }
                    if compact_number_row(ui, "Blur", &mut ds.blur, 0.0..=120.0, 1.0, "px", UnitPlacement::End, 0) {
                        shadow_changed = true;
                    }
                    if compact_number_row(ui, "Spread", &mut ds.spread, -40.0..=80.0, 0.5, "px", UnitPlacement::End, 1) {
                        shadow_changed = true;
                    }
                });

                ui.add_space(4.0);
                if switch_row(ui, (clip.id, "right_text_is_sw"), "Bayangan Dalam (Inner Shadow)", &mut is_enabled) {
                    shadow_changed = true;
                }
                ui.add_enabled_ui(is_enabled, |ui| {
                    if let Some(nh) = color_picker_field_rgba(ui, (clip.id, "right_text_is_col"), "Warna Inner", &inner_sh.color) {
                        inner_sh.color = nh;
                        shadow_changed = true;
                    }
                    if compact_number_row(ui, "Inner X", &mut inner_sh.offset_x, -120.0..=120.0, 1.0, "px", UnitPlacement::End, 0) {
                        shadow_changed = true;
                    }
                    if compact_number_row(ui, "Inner Y", &mut inner_sh.offset_y, -120.0..=120.0, 1.0, "px", UnitPlacement::End, 0) {
                        shadow_changed = true;
                    }
                    if compact_number_row(ui, "Inner Blur", &mut inner_sh.blur, 0.0..=80.0, 1.0, "px", UnitPlacement::End, 0) {
                        shadow_changed = true;
                    }
                    if compact_number_row(ui, "Choke", &mut inner_sh.choke, 0.0..=40.0, 0.5, "px", UnitPlacement::End, 1) {
                        shadow_changed = true;
                    }
                });

                ui.add_space(4.0);
                if switch_row(ui, (clip.id, "right_text_st_sw"), "Garis Tepi (Border)", &mut st_enabled) {
                    stroke_changed = true;
                }
                ui.add_enabled_ui(st_enabled, |ui| {
                    if let Some(np) = paint_picker_field(ui, (clip.id, "right_text_st_col"), "Warna Border", &st.paint) {
                        st.paint = np;
                        stroke_changed = true;
                    }
                    if compact_number_row(ui, "Tebal", &mut st.width, 0.5..=64.0, 0.5, "px", UnitPlacement::End, 1) {
                        stroke_changed = true;
                    }
                    if let Some(sel) = segmented_group(
                        ui,
                        (clip.id, "right_text_st_align"),
                        &[
                            (None, "Tengah", st.align == StrokeAlign::Center),
                            (None, "Dalam", st.align == StrokeAlign::Inside),
                            (None, "Luar", st.align == StrokeAlign::Outside),
                        ],
                    ) {
                        st.align = match sel {
                            0 => StrokeAlign::Center,
                            1 => StrokeAlign::Inside,
                            _ => StrokeAlign::Outside,
                        };
                        stroke_changed = true;
                    }
                });
            },
        );
        if reset_ss {
            ds_enabled = false;
            is_enabled = false;
            st_enabled = false;
            shadow_changed = true;
            stroke_changed = true;
        }
        if shadow_changed {
            drop_shadow = if ds_enabled { Some(ds) } else { None };
            inner_shadow = if is_enabled { Some(inner_sh) } else { None };
        }
        if stroke_changed {
            doc.stroke = if st_enabled { Some(st) } else { None };
            changed = true;
        }
    }

    if changed {
        actions.update_text_clip = Some((t_idx, clip.id, text_val, RonaBody::Text(doc)));
    }
    if shadow_changed {
        actions.set_clip_shadows_stroke = Some((
            t_idx,
            clip.id,
            drop_shadow,
            inner_shadow,
            clip.style.strokes.first().cloned(),
        ));
    }
}
