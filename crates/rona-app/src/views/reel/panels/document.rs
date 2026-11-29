use crate::components::button::pill_toggle;
use crate::components::color_picker::color_picker_field;
use crate::components::panel::{panel_content, panel_title, section_card};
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

    panel_content(ui, "document_panel_scroll", |ui, avail_w| {
        ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Wrap);

        section_card(ui, avail_w, |ui| {
            panel_title(ui, "Identitas Dokumen (.rona)");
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

        section_card(ui, avail_w, |ui| {
            panel_title(ui, "Ukuran Kanvas & Rasio");
            let cur_preset = CANVAS_PRESETS
                .iter()
                .find(|(_, w, h)| *w == width && *h == height)
                .map(|(l, _, _)| *l)
                .unwrap_or("Kustom");
            egui::ComboBox::from_id_salt("doc_aspect_preset")
                .width((avail_w - 28.0).max(120.0))
                .selected_text(cur_preset)
                .show_ui(ui, |ui| {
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

            ui.columns(2, |cols| {
                cols[0].horizontal(|ui| {
                    ui.label(RichText::new("W").size(11.0).color(theme::MUTED_FOREGROUND));
                    if ui
                        .add(
                            egui::DragValue::new(&mut width)
                                .range(360..=3840)
                                .suffix(" px"),
                        )
                        .changed()
                    {
                        changed = true;
                    }
                });
                cols[1].horizontal(|ui| {
                    ui.label(RichText::new("H").size(11.0).color(theme::MUTED_FOREGROUND));
                    if ui
                        .add(
                            egui::DragValue::new(&mut height)
                                .range(360..=3840)
                                .suffix(" px"),
                        )
                        .changed()
                    {
                        changed = true;
                    }
                });
            });
        });

        section_card(ui, avail_w, |ui| {
            panel_title(ui, "Frame Rate & Latar");
            ui.columns(3, |cols| {
                for (i, target_fps) in [24u32, 30, 60].iter().enumerate() {
                    if pill_toggle(&mut cols[i], &format!("{target_fps} FPS"), fps == *target_fps) {
                        fps = *target_fps;
                        changed = true;
                    }
                }
            });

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
