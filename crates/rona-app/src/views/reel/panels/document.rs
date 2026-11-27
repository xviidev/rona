use crate::components::color_picker::color_picker_field;
use crate::components::panel::{panel_content, panel_title};
use crate::state::ReelActions;
use crate::theme;
use egui::{CornerRadius, Margin, RichText, Stroke};
use rona_core::rona::CANVAS_PRESETS;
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
            panel_title(ui, "Identitas Dokumen (.rnf)");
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
                        ui.label(
                            RichText::new("Ukuran Kanvas & Rasio")
                                .size(11.5)
                                .strong()
                                .color(theme::FOREGROUND),
                        );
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
                        ui.label(
                            RichText::new("Frame Rate & Latar")
                                .size(11.5)
                                .strong()
                                .color(theme::FOREGROUND),
                        );
                        ui.columns(3, |cols| {
                            for (i, target_fps) in [24u32, 30, 60].iter().enumerate() {
                                let active = fps == *target_fps;
                                let btn = egui::Button::new(
                                    RichText::new(format!("{target_fps} FPS"))
                                        .size(11.0)
                                        .color(if active {
                                            theme::PRIMARY_FOREGROUND
                                        } else {
                                            theme::FOREGROUND
                                        }),
                                )
                                .fill(if active { theme::PRIMARY } else { theme::INPUT })
                                .stroke(Stroke::new(
                                    1.0,
                                    if active {
                                        theme::PRIMARY_HOVER
                                    } else {
                                        theme::BORDER
                                    },
                                ))
                                .corner_radius(CornerRadius::same(theme::RADIUS_SM));
                                if cols[i]
                                    .add_sized(egui::vec2(cols[i].available_width(), 26.0), btn)
                                    .clicked()
                                {
                                    fps = *target_fps;
                                    changed = true;
                                }
                            }
                        });

                        if let Some(new_bg) =
                            color_picker_field(ui, "doc_canvas_bg", "Warna Latar", &bg_hex)
                        {
                            bg_hex = new_bg;
                            changed = true;
                        }
        });
    });

    if changed {
        actions.update_document_settings = Some((title, width, height, fps, Some(bg_hex)));
    }
}

fn section_card(ui: &mut egui::Ui, width: f32, add_contents: impl FnOnce(&mut egui::Ui)) {
    egui::Frame::NONE
        .fill(theme::CARD)
        .stroke(Stroke::new(1.0, theme::BORDER))
        .corner_radius(CornerRadius::same(theme::RADIUS_MD))
        .inner_margin(Margin::symmetric(10, 10))
        .show(ui, |ui| {
            ui.set_width((width - 22.0).max(150.0));
            ui.spacing_mut().item_spacing.y = 7.0;
            add_contents(ui);
        });
}
