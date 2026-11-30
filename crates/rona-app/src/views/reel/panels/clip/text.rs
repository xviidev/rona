use crate::components::button::subtle_button;
use crate::components::color_picker::color_picker_field_rgba;
use crate::components::icons::Icon;
use crate::components::input::{
    compact_number_row, labeled_row, segmented_group, select_row, switch_row, UnitPlacement,
};
use crate::components::panel::panel_section;
use crate::components::slider::stacked_slider_row;
use crate::components::typography::font_family_picker;
use crate::state::ReelActions;
use crate::theme;
use egui::RichText;
use rona_core::{
    Bindable, CaptionStyle, Paint, Rona, RonaBody, SpanActiveStyle, StrokeAlign, StrokeSpec,
    TextAlign, TextBackground, TextBackgroundMode, TextSpan,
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

/// Tab Teks di panel kanan: khusus mengedit isi teks, Tipografi, Warna (termasuk karaoke & border Tengah/Dalam/Luar),
/// dan Latar Belakang untuk klip Teks maupun Subtitle.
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

    // 1. Input Teks (dipindahkan dari header panel kiri ke panel kanan)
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
            // Perbarui teks kata per kata sambil mempertahankan timing & active_style span karaoke
            let new_words: Vec<&str> = text_val.split_whitespace().collect();
            let template_active = doc.spans.iter().find_map(|s| s.active_style.clone());
            let dur = rona_reel::clip_duration(clip).max(0.1);
            if new_words.is_empty() {
                doc.spans = vec![TextSpan::plain("")];
            } else {
                let step = dur / new_words.len() as f64;
                doc.spans = new_words
                    .iter()
                    .enumerate()
                    .map(|(i, w)| {
                        let suffix = if i + 1 < new_words.len() { " " } else { "" };
                        let old_timing = doc.spans.get(i).and_then(|s| s.timing);
                        TextSpan {
                            text: Bindable::Static(format!("{w}{suffix}")),
                            timing: old_timing.or(Some(rona_core::SpanTiming {
                                start_sec: i as f64 * step,
                                end_sec: (i + 1) as f64 * step,
                            })),
                            active_style: template_active.clone(),
                            ..Default::default()
                        }
                    })
                    .collect();
            }
        } else {
            let old_first = doc.spans.first().cloned().unwrap_or_default();
            let mut sp = old_first;
            sp.text = Bindable::Static(text_val.clone());
            doc.spans = vec![sp];
        }
        changed = true;
    }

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
                    changed = true;
                }
            });

            if stacked_slider_row(ui, "Ukuran Font", &mut doc.font_size, 12.0..=180.0, " px", 0) {
                changed = true;
            }

            let cur_w_lbl = WEIGHT_CHOICES
                .iter()
                .min_by_key(|(w, _)| (*w as i32 - doc.font_weight as i32).abs())
                .map(|(_, l)| *l)
                .unwrap_or("Bold (700)");
            select_row(ui, (clip.id, "right_text_weight"), "Ketebalan", cur_w_lbl, |ui| {
                for &(w, lbl) in WEIGHT_CHOICES {
                    if ui.selectable_label(doc.font_weight == w, lbl).clicked() {
                        doc.font_weight = w;
                        changed = true;
                    }
                }
            });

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

    // 3. Section Warna (Warna Teks, Sorotan Karaoke untuk Subtitle, & Garis Tepi Tengah/Dalam/Luar)
    let mut active_hex = doc
        .spans
        .iter()
        .find_map(|s| s.active_style.as_ref()?.fill.as_ref())
        .map(|p| p.primary_hex().to_string())
        .unwrap_or_else(|| "#FFE600".to_string());
    let mut use_active_pill = doc
        .spans
        .iter()
        .any(|s| s.active_style.as_ref().and_then(|a| a.highlight.as_ref()).is_some());
    let mut pill_hex = doc
        .spans
        .iter()
        .find_map(|s| s.active_style.as_ref()?.highlight.as_ref())
        .map(|p| p.primary_hex().to_string())
        .unwrap_or_else(|| "#6366F1".to_string());
    let mut active_scale = doc
        .spans
        .iter()
        .find_map(|s| s.active_style.as_ref()?.scale)
        .unwrap_or(1.1);
    let mut apply_all_subtitles = false;

    panel_section(
        ui,
        (clip.id, "sec_text_color"),
        "Warna",
        true,
        |_| {},
        |ui| {
            let cur_fill_hex = doc.fill.primary_hex().to_string();
            if let Some(nh) =
                color_picker_field_rgba(ui, (clip.id, "right_text_fill"), "Warna Teks", &cur_fill_hex)
            {
                doc.fill = Paint::Solid(nh.clone());
                for sp in &mut doc.spans {
                    if sp.fill.is_some() {
                        sp.fill = Some(Bindable::Static(Paint::Solid(nh.clone())));
                    }
                }
                changed = true;
            }

            // Kontrol warna karaoke khusus klip Subtitle
            if is_subtitle {
                let mut karaoke_changed = false;
                if let Some(nh) = color_picker_field_rgba(
                    ui,
                    (clip.id, "sub_right_act_col"),
                    "Warna Kata Aktif",
                    &active_hex,
                ) {
                    active_hex = nh;
                    karaoke_changed = true;
                }
                if switch_row(ui, (clip.id, "sub_right_pill_sw"), "Pill Kata Aktif", &mut use_active_pill) {
                    karaoke_changed = true;
                }
                if use_active_pill {
                    if let Some(nh) = color_picker_field_rgba(
                        ui,
                        (clip.id, "sub_right_pill_col"),
                        "Warna Pill",
                        &pill_hex,
                    ) {
                        pill_hex = nh;
                        karaoke_changed = true;
                    }
                }
                if stacked_slider_row(ui, "Pop Kata Aktif", &mut active_scale, 1.0..=1.35, "x", 2) {
                    karaoke_changed = true;
                }
                if karaoke_changed {
                    let act = SpanActiveStyle {
                        fill: Some(Paint::Solid(active_hex.clone())),
                        highlight: if use_active_pill {
                            Some(Paint::Solid(pill_hex.clone()))
                        } else {
                            None
                        },
                        scale: Some(active_scale),
                        ..Default::default()
                    };
                    for sp in &mut doc.spans {
                        sp.active_style = Some(act.clone());
                    }
                    changed = true;
                }
            }

            // Garis Tepi (Border) Teks dengan posisi Tengah / Dalam / Luar
            ui.add_space(4.0);
            let mut has_stroke = doc.stroke.is_some();
            if switch_row(ui, (clip.id, "right_text_stroke_sw"), "Garis Tepi (Border)", &mut has_stroke) {
                if has_stroke {
                    doc.stroke = Some(StrokeSpec {
                        paint: Paint::Solid("#000000".to_string()),
                        width: 4.0,
                        align: StrokeAlign::Outside,
                        ..Default::default()
                    });
                } else {
                    doc.stroke = None;
                }
                changed = true;
            }
            if let Some(st) = doc.stroke.as_mut() {
                let st_hex = st.paint.primary_hex().to_string();
                if let Some(nh) =
                    color_picker_field_rgba(ui, (clip.id, "right_text_stroke_col"), "Warna Border", &st_hex)
                {
                    st.paint = Paint::Solid(nh);
                    changed = true;
                }
                if stacked_slider_row(ui, "Ketebalan", &mut st.width, 0.5..=24.0, " px", 1) {
                    changed = true;
                }
                if let Some(sel) = segmented_group(
                    ui,
                    (clip.id, "right_text_stroke_align"),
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
                    changed = true;
                }
            }

            if is_subtitle && subtle_button(ui, "Terapkan Gaya ke Semua Subtitle") {
                apply_all_subtitles = true;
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
            if switch_row(ui, (clip.id, "right_text_bg_sw"), "Aktifkan Latar", &mut has_bg) {
                if has_bg {
                    doc.background = Some(TextBackground {
                        paint: Paint::Solid("#000000B0".to_string()),
                        padding_x: 16.0,
                        padding_y: 8.0,
                        corner_radius: 10.0,
                        mode: TextBackgroundMode::Box,
                    });
                } else {
                    doc.background = None;
                }
                changed = true;
            }

            if let Some(bg) = doc.background.as_mut() {
                let bg_hex = bg.paint.primary_hex().to_string();
                if let Some(nh) =
                    color_picker_field_rgba(ui, (clip.id, "right_text_bg_col"), "Warna Latar", &bg_hex)
                {
                    bg.paint = Paint::Solid(nh);
                    changed = true;
                }
                if let Some(sel) = segmented_group(
                    ui,
                    (clip.id, "right_text_bg_mode"),
                    &[
                        (None, "Kotak", bg.mode == TextBackgroundMode::Box),
                        (None, "Per Baris", bg.mode == TextBackgroundMode::PerLine),
                    ],
                ) {
                    bg.mode = if sel == 0 {
                        TextBackgroundMode::Box
                    } else {
                        TextBackgroundMode::PerLine
                    };
                    changed = true;
                }
                if stacked_slider_row(ui, "Radius Sudut", &mut bg.corner_radius, 0.0..=40.0, " px", 0) {
                    changed = true;
                }
                if compact_number_row(
                    ui,
                    "Padding X",
                    &mut bg.padding_x,
                    0.0..=64.0,
                    1.0,
                    "px",
                    UnitPlacement::End,
                    0,
                ) {
                    changed = true;
                }
                if compact_number_row(
                    ui,
                    "Padding Y",
                    &mut bg.padding_y,
                    0.0..=48.0,
                    1.0,
                    "px",
                    UnitPlacement::End,
                    0,
                ) {
                    changed = true;
                }
            }
        },
    );

    if changed {
        actions.update_text_clip = Some((t_idx, clip.id, text_val, RonaBody::Text(doc.clone())));
    }

    if apply_all_subtitles {
        let (cw, _) = workspace
            .root
            .canvas
            .as_ref()
            .map(|c| (c.width, c.height))
            .unwrap_or((1080, 1920));
        let cap_style = CaptionStyle {
            font_family: doc.font_family.clone(),
            font_size: doc.font_size,
            font_weight: doc.font_weight,
            base_fill: doc.fill.clone(),
            active_fill: Paint::Solid(active_hex),
            active_highlight: if use_active_pill {
                Some(Paint::Solid(pill_hex))
            } else {
                None
            },
            active_scale,
            wrap_width: doc.wrap_width.or(Some((cw as f32 * 0.84).max(320.0))),
            stroke: doc.stroke.clone(),
            y_offset: clip.placement.y,
        };
        actions.restyle_all_subtitles = Some(cap_style);
    }
}
