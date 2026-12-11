use crate::components::color_picker::color_picker_field;
use crate::components::input::{
    compact_number_row, rich_text_spans_editor, segmented_group, select_row,
    spans_from_input_value, switch_row, UnitPlacement,
};
use crate::components::panel::{empty_state, panel_content, panel_section};
use crate::components::slider::stacked_slider_row;
use crate::components::typography::font_family_picker;
use crate::state::{ReelActions, ReelUiState};
use crate::theme;
use egui::{CornerRadius, Margin, RichText, Stroke, Vec2};
use rona_core::CANVAS_PRESETS;
use rona_reel::ReelWorkspace;

fn show_template_inputs_body(
    ui: &mut egui::Ui,
    ui_state: &ReelUiState,
    workspace: &ReelWorkspace,
    virtual_inputs: &[&rona_core::InputDef],
    actions: &mut ReelActions,
) {
    let field_w = ui.available_width().max(120.0);
    for param in virtual_inputs {
        let cur_val = workspace
            .input_values
            .get(&param.key)
            .unwrap_or(&param.default_value);
        let show_label = |ui: &mut egui::Ui| {
            let lbl = ui.label(
                RichText::new(&param.label)
                    .size(11.0)
                    .color(theme::MUTED_FOREGROUND),
            );
            if let Some(ref desc) = param.description {
                if !desc.trim().is_empty() {
                    lbl.on_hover_text(desc);
                }
            }
        };

        match &param.kind {
            rona_core::InputKind::RichText { features } => {
                let mut spans = spans_from_input_value(cur_val);
                if rich_text_spans_editor(
                    ui,
                    ("reel_proj_inp_rich", &param.key),
                    &param.label,
                    &mut spans,
                    features,
                    field_w,
                ) {
                    if let Ok(val) = serde_json::to_value(&spans) {
                        actions.set_project_input = Some((param.key.clone(), val));
                    }
                }
            }
            rona_core::InputKind::Color => {
                let hex = cur_val.as_str().unwrap_or("#FFFFFF");
                if let Some(new_hex) = color_picker_field(
                    ui,
                    ("reel_proj_inp_col", &param.key),
                    &param.label,
                    hex,
                ) {
                    actions.set_project_input =
                        Some((param.key.clone(), serde_json::Value::String(new_hex)));
                }
            }
            rona_core::InputKind::Number { min, max, step } => {
                let mut v = cur_val.as_f64().unwrap_or(*min) as f32;
                let decimals = if *step >= 1.0 {
                    0
                } else if *step >= 0.1 {
                    1
                } else {
                    2
                };
                if stacked_slider_row(
                    ui,
                    &param.label,
                    &mut v,
                    (*min as f32)..=(*max as f32),
                    "",
                    decimals,
                ) {
                    actions.set_project_input = Some((param.key.clone(), serde_json::json!(v)));
                }
            }
            rona_core::InputKind::Duration => {
                let mut v = cur_val.as_f64().unwrap_or(1.0) as f32;
                if stacked_slider_row(ui, &param.label, &mut v, 0.1..=60.0, " dtk", 2) {
                    actions.set_project_input = Some((param.key.clone(), serde_json::json!(v)));
                }
            }
            rona_core::InputKind::Boolean => {
                let mut b = cur_val.as_bool().unwrap_or(false);
                if switch_row(ui, ("reel_proj_inp_bool", &param.key), &param.label, &mut b) {
                    actions.set_project_input = Some((param.key.clone(), serde_json::Value::Bool(b)));
                }
            }
            rona_core::InputKind::Select { options } => {
                let cur = cur_val
                    .as_str()
                    .unwrap_or_else(|| options.first().map(|s| s.as_str()).unwrap_or(""));
                select_row(
                    ui,
                    ("reel_proj_inp_sel", &param.key),
                    &param.label,
                    cur,
                    |ui| {
                        for opt in options {
                            if ui.selectable_label(cur == opt, opt).clicked() {
                                actions.set_project_input = Some((
                                    param.key.clone(),
                                    serde_json::Value::String(opt.clone()),
                                ));
                            }
                        }
                    },
                );
            }
            rona_core::InputKind::Asset => {
                let cur = cur_val.as_str().unwrap_or("");
                let cur_label = ui_state
                    .media_items
                    .iter()
                    .find(|m| m.id.to_string() == cur || m.title == cur)
                    .map(|m| m.title.as_str())
                    .unwrap_or(if cur.is_empty() { "Belum dipilih" } else { cur });
                select_row(
                    ui,
                    ("reel_proj_inp_asset", &param.key),
                    &param.label,
                    cur_label,
                    |ui| {
                        if ui.selectable_label(cur.is_empty(), "Kosong").clicked() {
                            actions.set_project_input =
                                Some((param.key.clone(), serde_json::Value::String(String::new())));
                        }
                        for item in &ui_state.media_items {
                            let id_s = item.id.to_string();
                            if ui
                                .selectable_label(cur == id_s, &item.title)
                                .clicked()
                            {
                                actions.set_project_input =
                                    Some((param.key.clone(), serde_json::Value::String(id_s)));
                            }
                        }
                    },
                );
            }
            rona_core::InputKind::Font => {
                show_label(ui);
                let mut ff = cur_val.as_str().unwrap_or("Inter").to_string();
                if font_family_picker(
                    ui,
                    ("reel_proj_inp_font", &param.key),
                    field_w,
                    &mut ff,
                    &workspace.root.fonts,
                ) {
                    actions.set_project_input =
                        Some((param.key.clone(), serde_json::Value::String(ff)));
                }
            }
            rona_core::InputKind::Vec2 => {
                let mut x = cur_val
                    .as_array()
                    .and_then(|a| a.first())
                    .and_then(|v| v.as_f64())
                    .unwrap_or(0.0);
                let mut y = cur_val
                    .as_array()
                    .and_then(|a| a.get(1))
                    .and_then(|v| v.as_f64())
                    .unwrap_or(0.0);
                ui.horizontal(|ui| {
                    show_label(ui);
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let ry = ui.add(egui::DragValue::new(&mut y).prefix("Y ").speed(1.0));
                        let rx = ui.add(egui::DragValue::new(&mut x).prefix("X ").speed(1.0));
                        if rx.changed() || ry.changed() {
                            actions.set_project_input =
                                Some((param.key.clone(), serde_json::json!([x, y])));
                        }
                    });
                });
            }
            rona_core::InputKind::List { item_fields } => {
                show_label(ui);
                let mut items_arr: Vec<serde_json::Value> = cur_val
                    .as_array()
                    .cloned()
                    .unwrap_or_default();
                let mut list_changed = false;
                let mut remove_idx: Option<usize> = None;

                for (idx, item_val) in items_arr.iter_mut().enumerate() {
                    if !item_val.is_object() {
                        *item_val = serde_json::json!({});
                    }
                    let Some(obj) = item_val.as_object_mut() else {
                        continue;
                    };
                    egui::Frame::NONE
                        .fill(theme::CONTROL_BG)
                        .stroke(Stroke::new(1.0, theme::BORDER))
                        .corner_radius(CornerRadius::same(theme::RADIUS_SM))
                        .inner_margin(Margin::same(6))
                        .show(ui, |ui| {
                            ui.set_width((field_w - 4.0).max(110.0));
                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new(format!("Item #{}", idx + 1))
                                        .size(10.5)
                                        .strong()
                                        .color(theme::FOREGROUND),
                                );
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        if ui
                                            .add(
                                                egui::Button::new(
                                                    RichText::new("Hapus")
                                                        .size(9.5)
                                                        .color(theme::MUTED_FOREGROUND),
                                                )
                                                .fill(theme::INPUT)
                                                .stroke(Stroke::new(1.0, theme::BORDER))
                                                .min_size(Vec2::new(40.0, 18.0)),
                                            )
                                            .clicked()
                                        {
                                            remove_idx = Some(idx);
                                        }
                                    },
                                );
                            });
                            for field in item_fields {
                                let entry = obj
                                    .entry(field.key.clone())
                                    .or_insert_with(|| field.default_value.clone());
                                match &field.kind {
                                    rona_core::InputKind::Color => {
                                        let hex = entry.as_str().unwrap_or("#ffffff");
                                        if let Some(new_hex) = color_picker_field(
                                            ui,
                                            ("reel_list_col", &param.key, idx, &field.key),
                                            &field.label,
                                            hex,
                                        ) {
                                            *entry = serde_json::Value::String(new_hex);
                                            list_changed = true;
                                        }
                                    }
                                    _ => {
                                        let mut s = entry.as_str().unwrap_or("").to_string();
                                        let resp = ui.add(
                                            egui::TextEdit::singleline(&mut s)
                                                .id_salt(("reel_list_txt", &param.key, idx, &field.key))
                                                .hint_text(&field.label)
                                                .desired_width((field_w - 18.0).max(90.0)),
                                        );
                                        if resp.changed() {
                                            *entry = serde_json::Value::String(s);
                                            list_changed = true;
                                        }
                                    }
                                }
                            }
                        });
                    ui.add_space(4.0);
                }

                if let Some(ri) = remove_idx {
                    if ri < items_arr.len() {
                        items_arr.remove(ri);
                        list_changed = true;
                    }
                }

                if ui
                    .add(
                        egui::Button::new(
                            RichText::new("+ Tambah Item")
                                .size(11.0)
                                .color(theme::PRIMARY),
                        )
                        .fill(theme::INPUT)
                        .stroke(Stroke::new(1.0, theme::BORDER))
                        .min_size(Vec2::new(field_w, 24.0)),
                    )
                    .clicked()
                {
                    let mut new_obj = serde_json::Map::new();
                    for field in item_fields {
                        new_obj.insert(field.key.clone(), field.default_value.clone());
                    }
                    items_arr.push(serde_json::Value::Object(new_obj));
                    list_changed = true;
                }

                if list_changed {
                    actions.set_project_input =
                        Some((param.key.clone(), serde_json::Value::Array(items_arr)));
                }
            }
            rona_core::InputKind::Text => {
                show_label(ui);
                let mut s = cur_val.as_str().unwrap_or("").to_string();
                let resp = if s.contains('\n') {
                    ui.add(
                        egui::TextEdit::multiline(&mut s)
                            .id_salt(("reel_proj_inp_txt", &param.key))
                            .desired_rows(2)
                            .desired_width(field_w),
                    )
                } else {
                    ui.add_sized(
                        egui::vec2(field_w, 26.0),
                        egui::TextEdit::singleline(&mut s)
                            .id_salt(("reel_proj_inp_txt", &param.key)),
                    )
                };
                if resp.changed() {
                    actions.set_project_input =
                        Some((param.key.clone(), serde_json::Value::String(s)));
                }
            }
        }
    }
}

/// Panel Data di dock kiri Reel: menampilkan semua input data template & skrip (dikelompokkan per group).
pub fn show_data(
    ui: &mut egui::Ui,
    ui_state: &ReelUiState,
    workspace: &ReelWorkspace,
    actions: &mut ReelActions,
) {
    let mut virtual_inputs = workspace.root.inputs.clone();
    for mut def in rona_core::extract_script_declared_inputs_with_values(&workspace.root, None, &workspace.input_values) {
        if def.group.is_none() {
            def.group = Some("Input Skrip".to_string());
        }
        if !virtual_inputs.iter().any(|existing| existing.key == def.key) {
            virtual_inputs.push(def);
        }
    }
    panel_content(ui, "reel_data_panel_scroll", |ui, avail_w| {
        ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Wrap);
        if virtual_inputs.is_empty() {
            empty_state(
                ui,
                avail_w,
                "Belum Ada Data",
                Some("Pilih template atau deklarasikan rona.input(...) di fn init() untuk mengisi data di sini."),
            );
            return;
        }
        let mut group_order: Vec<&str> = Vec::new();
        for inp in &virtual_inputs {
            let g = inp.group.as_deref().unwrap_or("Umum");
            if !group_order.contains(&g) {
                group_order.push(g);
            }
        }
        for grp_name in group_order {
            let grp_inputs: Vec<&rona_core::InputDef> = virtual_inputs
                .iter()
                .filter(|inp| inp.group.as_deref().unwrap_or("Umum") == grp_name)
                .collect();
            panel_section(
                ui,
                ("reel_data_grp", grp_name),
                grp_name,
                true,
                |_| {},
                |ui| {
                    show_template_inputs_body(ui, ui_state, workspace, &grp_inputs, actions);
                },
            );
        }
    });
}

/// Pengaturan Dokumen di Panel Kanan Reel saat tidak ada klip terpilih.
pub fn show_settings(
    ui: &mut egui::Ui,
    workspace: &ReelWorkspace,
    actions: &mut ReelActions,
) {
    let canvas = workspace.root.canvas.clone().unwrap_or_default();
    let mut title = workspace.root.name.clone();
    let mut width = canvas.width;
    let mut height = canvas.height;
    let mut fps = canvas.fps;
    let mut bg_hex = canvas
        .background
        .as_ref()
        .map(|p| p.primary_hex().to_string())
        .unwrap_or_else(|| "#000000".to_string());
    let mut changed = false;

    panel_content(ui, "document_panel_scroll", |ui, _avail_w| {
        ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Wrap);

        panel_section(ui, "doc_sec_identity", "Identitas Dokumen", true, |_| {}, |ui| {
            ui.label(
                RichText::new("Nama Proyek")
                    .size(11.0)
                    .color(theme::MUTED_FOREGROUND),
            );
            if ui
                .add_sized(
                    egui::vec2(ui.available_width(), 28.0),
                    egui::TextEdit::singleline(&mut title),
                )
                .changed()
            {
                changed = true;
            }
            ui.label(
                RichText::new(format!(
                    "Node: {} · Durasi: {:.2} dtk",
                    workspace.root.node_count(),
                    workspace.duration()
                ))
                .size(10.5)
                .color(theme::SUBTLE_FOREGROUND),
            );
        });

        panel_section(ui, "doc_sec_canvas", "Ukuran Kanvas & Rasio", true, |_| {}, |ui| {
            let cur_preset = CANVAS_PRESETS
                .iter()
                .find(|(_, w, h)| *w == width && *h == height)
                .map(|(l, _, _)| *l)
                .unwrap_or("Kustom");
            select_row(ui, "doc_aspect_preset", "Preset Rasio", cur_preset, |ui| {
                for &(lbl, pw, ph) in CANVAS_PRESETS {
                    if ui
                        .selectable_label(width == pw && height == ph, lbl)
                        .clicked()
                    {
                        width = pw;
                        height = ph;
                        changed = true;
                    }
                }
            });

            let mut w_f = width as f32;
            if compact_number_row(
                ui,
                "Lebar",
                &mut w_f,
                360.0..=3840.0,
                2.0,
                "px",
                UnitPlacement::End,
                0,
            ) {
                width = (w_f.round() as u32).clamp(360, 3840);
                changed = true;
            }
            let mut h_f = height as f32;
            if compact_number_row(
                ui,
                "Tinggi",
                &mut h_f,
                360.0..=3840.0,
                2.0,
                "px",
                UnitPlacement::End,
                0,
            ) {
                height = (h_f.round() as u32).clamp(360, 3840);
                changed = true;
            }
        });

        panel_section(ui, "doc_sec_fps", "Frame Rate & Latar", true, |_| {}, |ui| {
            let fps_vals = [24u32, 30, 60];
            if let Some(sel) = segmented_group(
                ui,
                "Frame Rate",
                &[
                    (None, "24", fps == 24),
                    (None, "30", fps == 30),
                    (None, "60", fps == 60),
                ],
            ) {
                fps = fps_vals[sel];
                changed = true;
            }

            if let Some(new_bg) = color_picker_field(ui, "doc_canvas_bg", "Warna Latar", &bg_hex) {
                bg_hex = new_bg;
                changed = true;
            }
        });
    });

    if changed {
        actions.update_document_settings = Some((title, width, height, fps, Some(bg_hex)));
    }
}
