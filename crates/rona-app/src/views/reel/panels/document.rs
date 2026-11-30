use crate::components::color_picker::color_picker_field;
use crate::components::input::{
    compact_number_row, segmented_group, select_row, UnitPlacement,
};
use crate::components::panel::{panel_content, panel_section};
use crate::state::ReelActions;
use crate::theme;
use egui::RichText;
use rona_core::CANVAS_PRESETS;
use rona_reel::ReelWorkspace;

pub fn show(ui: &mut egui::Ui, workspace: &ReelWorkspace, actions: &mut ReelActions) {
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
