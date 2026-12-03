use crate::components::button::subtle_button;
use crate::components::color_picker::{color_picker_field_rgba, paint_picker_field};
use crate::components::icons::Icon;
use crate::components::input::{
    compact_number_row, labeled_row, rich_text_input_editor_with_params, segmented_group,
    select_row, switch_row, UnitPlacement,
};
use crate::components::panel::panel_section;
use crate::components::slider::stacked_slider_row;
use crate::components::typography::{
    available_font_weights, font_family_picker, snap_weight_for_family, weight_label,
};
use crate::state::FormaActions;
use crate::theme;
use rona_core::{
    Bindable, DropShadow, InnerShadow, Paint, Rona, RonaBody, StrokeAlign, StrokeSpec, TextAlign,
    TextBackground, TextBackgroundMode, TextOverflow, VerticalAlign,
};
use rona_forma::FormaWorkspace;

pub(super) fn show(
    ui: &mut egui::Ui,
    _avail_w: f32,
    layer: &Rona,
    workspace: &FormaWorkspace,
    actions: &mut FormaActions,
) {
    let RonaBody::Text(orig_doc) = &layer.body else {
        return;
    };

    let lid = layer.id;
    let mut doc = orig_doc.clone();
    let mut text_val = rona_core::text_doc_to_markup(&doc);
    let mut changed = false;

    // Kumpulkan hanya parameter teks/angka/pilihan (bukan Asset/Color/Boolean/List)
    let is_text_param = |kind: &rona_core::InputKind| {
        matches!(
            kind,
            rona_core::InputKind::Text
                | rona_core::InputKind::RichText { .. }
                | rona_core::InputKind::Number { .. }
                | rona_core::InputKind::Select { .. }
        )
    };
    let mut param_chips: Vec<(String, String)> = Vec::new();
    if let Some(page) = workspace.active_page() {
        for inp in &page.inputs {
            if is_text_param(&inp.kind) && !param_chips.iter().any(|(k, _)| k == &inp.key) {
                param_chips.push((inp.key.clone(), inp.label.clone()));
            }
        }
    }
    for inp in &workspace.root.inputs {
        if is_text_param(&inp.kind) && !param_chips.iter().any(|(k, _)| k == &inp.key) {
            param_chips.push((inp.key.clone(), inp.label.clone()));
        }
    }
    let param_refs: Vec<(&str, &str)> = param_chips
        .iter()
        .map(|(k, l)| (k.as_str(), l.as_str()))
        .collect();

    // 1. Isi Teks: ikuti definisi InputKind bila terikat ke `{{key}}` (RichText -> toolbar aktif; Text biasa -> tanpa toolbar)
    let bound_key = text_val
        .trim()
        .strip_prefix("{{")
        .and_then(|s| s.strip_suffix("}}"))
        .map(str::trim);
    let rich_feats = if let Some(bk) = bound_key {
        let found_inp = workspace
            .active_page()
            .and_then(|p| p.inputs.iter().find(|i| i.key == bk))
            .or_else(|| workspace.root.inputs.iter().find(|i| i.key == bk));
        match found_inp.map(|i| &i.kind) {
            Some(rona_core::InputKind::RichText { features }) => features.clone(),
            Some(_) => rona_core::RichTextFeatures {
                bold: false,
                italic: false,
                underline: false,
                strikethrough: false,
                highlight: false,
                list: false,
                color: false,
            },
            None => rona_core::RichTextFeatures::default(),
        }
    } else {
        rona_core::RichTextFeatures::default()
    };
    if rich_text_input_editor_with_params(
        ui,
        ("forma_insp_text_body", lid),
        "Isi Teks",
        &mut text_val,
        &rich_feats,
        ui.available_width(),
        &param_refs,
    ) {
        let mut sp = doc.spans.first().cloned().unwrap_or_default();
        sp.fill = None;
        sp.font_weight = None;
        sp.italic = false;
        sp.underline = false;
        sp.strikethrough = false;
        sp.highlight = None;
        sp.text = Bindable::Static(text_val);
        doc.spans = vec![sp];
        changed = true;
    }

    // 2. Section Tipografi
    panel_section(
        ui,
        (lid, "forma_sec_text_typo"),
        "Tipografi",
        true,
        |_| {},
        |ui| {
            labeled_row(ui, "Font", |ui| {
                if font_family_picker(
                    ui,
                    (lid, "forma_insp_font"),
                    theme::INSPECTOR_CONTROL_W,
                    &mut doc.font_family,
                    &workspace.root.fonts,
                ) {
                    doc.font_weight = snap_weight_for_family(&doc.font_family, doc.font_weight);
                    changed = true;
                }
            });

            if stacked_slider_row(ui, "Ukuran Font", &mut doc.font_size, 12.0..=240.0, " px", 0) {
                changed = true;
            }

            let avail_weights = available_font_weights(&doc.font_family);
            let snapped_w = snap_weight_for_family(&doc.font_family, doc.font_weight);
            select_row(
                ui,
                (lid, "forma_insp_weight"),
                "Ketebalan",
                weight_label(snapped_w),
                |ui| {
                    for w in &avail_weights {
                        if ui
                            .selectable_label(snapped_w == *w, weight_label(*w))
                            .clicked()
                        {
                            doc.font_weight = *w;
                            changed = true;
                        }
                    }
                },
            );

            let mut underline = doc.spans.first().is_some_and(|s| s.underline);
            let mut strike = doc.spans.first().is_some_and(|s| s.strikethrough);
            if let Some(sel) = segmented_group(
                ui,
                (lid, "forma_insp_text_deco"),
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

            if let Some(sel) = segmented_group(
                ui,
                (lid, "forma_insp_text_align"),
                &[
                    (Some(Icon::AlignLeft), "Kiri", doc.align == TextAlign::Left),
                    (
                        Some(Icon::AlignCenter),
                        "Tengah",
                        doc.align == TextAlign::Center,
                    ),
                    (
                        Some(Icon::AlignRight),
                        "Kanan",
                        doc.align == TextAlign::Right,
                    ),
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

            let has_box_w = layer.placement.width.is_some();
            let has_box_h = layer.placement.height.is_some();
            if !has_box_w && !has_box_h {
                ui.label(
                    egui::RichText::new("Atur Lebar/Tinggi di Transformasi untuk mengaktifkan kotak teks.")
                        .size(10.0)
                        .color(crate::theme::MUTED_FOREGROUND),
                );
            }

            ui.add_enabled_ui(has_box_h, |ui| {
                if let Some(sel) = segmented_group(
                    ui,
                    (lid, "forma_insp_text_valign"),
                    &[
                        (None, "Atas", doc.vertical_align == VerticalAlign::Top),
                        (None, "Tengah", doc.vertical_align == VerticalAlign::Middle),
                        (None, "Bawah", doc.vertical_align == VerticalAlign::Bottom),
                    ],
                ) {
                    doc.vertical_align = match sel {
                        0 => VerticalAlign::Top,
                        1 => VerticalAlign::Middle,
                        _ => VerticalAlign::Bottom,
                    };
                    changed = true;
                }
            });

            ui.add_enabled_ui(has_box_w || has_box_h, |ui| {
                if let Some(sel) = segmented_group(
                    ui,
                    (lid, "forma_insp_text_overflow"),
                    &[
                        (None, "Lipat", doc.overflow == TextOverflow::Wrap),
                        (None, "Potong", doc.overflow == TextOverflow::Ellipsis),
                        (None, "Perkecil", doc.overflow == TextOverflow::ShrinkToFit),
                    ],
                ) {
                    doc.overflow = match sel {
                        0 => TextOverflow::Wrap,
                        1 => TextOverflow::Ellipsis,
                        _ => TextOverflow::ShrinkToFit,
                    };
                    changed = true;
                }
            });
        },
    );

    // 3. Section Warna Teks (mendukung solid & gradien lewat paint_picker_field)
    panel_section(
        ui,
        (lid, "forma_sec_text_color"),
        "Warna",
        true,
        |_| {},
        |ui| {
            if let Some(np) =
                paint_picker_field(ui, (lid, "forma_insp_text_fill"), "Warna Teks", &doc.fill)
            {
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

    // 4. Section Latar Belakang Teks
    panel_section(
        ui,
        (lid, "forma_sec_text_bg"),
        "Latar Belakang",
        doc.background.is_some(),
        |_| {},
        |ui| {
            let mut has_bg = doc.background.is_some();
            let mut bg_edit = doc.background.clone().unwrap_or(TextBackground {
                paint: Paint::Solid("#000000B0".to_string()),
                padding_x: 12.0,
                padding_y: 6.0,
                corner_radius: 10.0,
                mode: TextBackgroundMode::Box,
            });
            let mut bg_changed = false;
            if switch_row(ui, (lid, "forma_text_bg_sw"), "Aktifkan Latar", &mut has_bg) {
                bg_changed = true;
            }
            ui.add_enabled_ui(has_bg, |ui| {
                if let Some(np) = paint_picker_field(
                    ui,
                    (lid, "forma_text_bg_col"),
                    "Warna Latar",
                    &bg_edit.paint,
                ) {
                    bg_edit.paint = np;
                    bg_changed = true;
                }
                if let Some(sel) = segmented_group(
                    ui,
                    (lid, "forma_text_bg_mode"),
                    &[
                        (None, "Kotak", bg_edit.mode == TextBackgroundMode::Box),
                        (
                            None,
                            "Per Baris",
                            bg_edit.mode == TextBackgroundMode::PerLine,
                        ),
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

    // 5. Section Bayangan & Garis Tepi Teks
    let mut ds_enabled = !layer.style.drop_shadows.is_empty();
    let mut ds = layer
        .style
        .drop_shadows
        .first()
        .cloned()
        .unwrap_or(DropShadow {
            color: "#000000B0".to_string(),
            offset_x: 0.0,
            offset_y: 6.0,
            blur: 12.0,
            spread: 0.0,
        });
    let mut is_enabled = !layer.style.inner_shadows.is_empty();
    let mut inner_sh = layer
        .style
        .inner_shadows
        .first()
        .cloned()
        .unwrap_or(InnerShadow {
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
    let mut shadow_changed = false;
    let mut stroke_changed = false;
    let mut reset_ss = false;
    let has_ss = ds_enabled || is_enabled || st_enabled;

    panel_section(
        ui,
        (lid, "forma_sec_text_shadow_stroke"),
        "Bayangan & Garis Tepi",
        has_ss,
        |ui| {
            ui.add_enabled_ui(has_ss, |ui| {
                if subtle_button(ui, "Reset") {
                    reset_ss = true;
                }
            });
        },
        |ui| {
            if switch_row(
                ui,
                (lid, "forma_text_ds_sw"),
                "Bayangan Luar (Drop Shadow)",
                &mut ds_enabled,
            ) {
                shadow_changed = true;
            }
            ui.add_enabled_ui(ds_enabled, |ui| {
                if let Some(nh) = color_picker_field_rgba(
                    ui,
                    (lid, "forma_text_ds_col"),
                    "Warna Bayangan",
                    &ds.color,
                ) {
                    ds.color = nh;
                    shadow_changed = true;
                }
                if compact_number_row(
                    ui,
                    "Offset X",
                    &mut ds.offset_x,
                    -200.0..=200.0,
                    1.0,
                    "px",
                    UnitPlacement::End,
                    0,
                ) {
                    shadow_changed = true;
                }
                if compact_number_row(
                    ui,
                    "Offset Y",
                    &mut ds.offset_y,
                    -200.0..=200.0,
                    1.0,
                    "px",
                    UnitPlacement::End,
                    0,
                ) {
                    shadow_changed = true;
                }
                if compact_number_row(
                    ui,
                    "Blur",
                    &mut ds.blur,
                    0.0..=120.0,
                    1.0,
                    "px",
                    UnitPlacement::End,
                    0,
                ) {
                    shadow_changed = true;
                }
                if compact_number_row(
                    ui,
                    "Spread",
                    &mut ds.spread,
                    -40.0..=80.0,
                    0.5,
                    "px",
                    UnitPlacement::End,
                    1,
                ) {
                    shadow_changed = true;
                }
            });

            ui.add_space(4.0);
            if switch_row(
                ui,
                (lid, "forma_text_is_sw"),
                "Bayangan Dalam (Inner Shadow)",
                &mut is_enabled,
            ) {
                shadow_changed = true;
            }
            ui.add_enabled_ui(is_enabled, |ui| {
                if let Some(nh) = color_picker_field_rgba(
                    ui,
                    (lid, "forma_text_is_col"),
                    "Warna Inner",
                    &inner_sh.color,
                ) {
                    inner_sh.color = nh;
                    shadow_changed = true;
                }
                if compact_number_row(
                    ui,
                    "Inner X",
                    &mut inner_sh.offset_x,
                    -120.0..=120.0,
                    1.0,
                    "px",
                    UnitPlacement::End,
                    0,
                ) {
                    shadow_changed = true;
                }
                if compact_number_row(
                    ui,
                    "Inner Y",
                    &mut inner_sh.offset_y,
                    -120.0..=120.0,
                    1.0,
                    "px",
                    UnitPlacement::End,
                    0,
                ) {
                    shadow_changed = true;
                }
                if compact_number_row(
                    ui,
                    "Inner Blur",
                    &mut inner_sh.blur,
                    0.0..=120.0,
                    1.0,
                    "px",
                    UnitPlacement::End,
                    0,
                ) {
                    shadow_changed = true;
                }
                if compact_number_row(
                    ui,
                    "Choke",
                    &mut inner_sh.choke,
                    0.0..=1.0,
                    0.02,
                    "",
                    UnitPlacement::End,
                    2,
                ) {
                    shadow_changed = true;
                }
            });

            ui.add_space(4.0);
            if switch_row(
                ui,
                (lid, "forma_text_st_sw"),
                "Garis Tepi (Stroke)",
                &mut st_enabled,
            ) {
                stroke_changed = true;
            }
            ui.add_enabled_ui(st_enabled, |ui| {
                if let Some(np) =
                    paint_picker_field(ui, (lid, "forma_text_st_col"), "Warna Garis", &st.paint)
                {
                    st.paint = np;
                    stroke_changed = true;
                }
                if compact_number_row(
                    ui,
                    "Tebal Garis",
                    &mut st.width,
                    0.5..=40.0,
                    0.5,
                    "px",
                    UnitPlacement::End,
                    1,
                ) {
                    stroke_changed = true;
                }
                if let Some(sel) = segmented_group(
                    ui,
                    (lid, "forma_text_st_align"),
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

    if stroke_changed {
        doc.stroke = st_enabled.then_some(st.clone());
        changed = true;
    }
    if shadow_changed {
        actions.set_layer_shadows_stroke = Some((
            lid,
            ds_enabled.then_some(ds),
            is_enabled.then_some(inner_sh),
            doc.stroke.clone(),
        ));
    }
    if changed {
        actions.update_text_doc = Some((lid, doc));
    }
}
