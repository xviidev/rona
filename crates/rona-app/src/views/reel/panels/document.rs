use crate::components::color_picker::color_picker_field;
use crate::components::input::{
    compact_number_row, segmented_group, select_row, switch_row, UnitPlacement,
};
use crate::components::panel::{empty_state, panel_content, panel_section};
use crate::components::slider::stacked_slider_row;
use crate::state::{ReelActions, ReelUiState};
use crate::theme;
use egui::RichText;
use rona_core::CANVAS_PRESETS;
use rona_reel::ReelWorkspace;

fn show_template_inputs_body(
    ui: &mut egui::Ui,
    ui_state: &ReelUiState,
    workspace: &ReelWorkspace,
    virtual_inputs: &[rona_core::InputDef],
    actions: &mut ReelActions,
) {
    for param in virtual_inputs {
        let cur_val = workspace
            .input_values
            .get(&param.key)
            .unwrap_or(&param.default_value);
        match &param.kind {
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
            rona_core::InputKind::Number { min, max, .. } => {
                let mut v = cur_val.as_f64().unwrap_or(*min) as f32;
                if stacked_slider_row(
                    ui,
                    &param.label,
                    &mut v,
                    (*min as f32)..=(*max as f32),
                    "",
                    2,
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
                let cur = cur_val.as_str().unwrap_or("");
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
            _ => {
                ui.label(
                    RichText::new(&param.label)
                        .size(11.0)
                        .color(theme::MUTED_FOREGROUND),
                );
                let mut s = cur_val.as_str().unwrap_or("").to_string();
                if ui
                    .add_sized(
                        egui::vec2(ui.available_width(), 26.0),
                        egui::TextEdit::singleline(&mut s)
                            .id_salt(("reel_proj_inp_txt", &param.key)),
                    )
                    .changed()
                {
                    actions.set_project_input =
                        Some((param.key.clone(), serde_json::Value::String(s)));
                }
            }
        }
    }
}

/// Panel Data di dock kiri Reel: menampilkan semua input data template & skrip.
pub fn show_data(
    ui: &mut egui::Ui,
    ui_state: &ReelUiState,
    workspace: &ReelWorkspace,
    actions: &mut ReelActions,
) {
    let mut virtual_inputs = workspace.root.inputs.clone();
    for def in rona_core::extract_script_declared_inputs(&workspace.root, None) {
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
                Some("Pilih template atau deklarasikan rona.input(...) di Script untuk mengisi data di sini."),
            );
            return;
        }
        panel_section(
            ui,
            "reel_data_sec_inputs",
            "Data Template & Skrip",
            true,
            |_| {},
            |ui| {
                show_template_inputs_body(ui, ui_state, workspace, &virtual_inputs, actions);
            },
        );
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

        panel_section(ui, "doc_sec_identity", "Identitas Dokumen (.rona)", true, |_| {}, |ui| {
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
