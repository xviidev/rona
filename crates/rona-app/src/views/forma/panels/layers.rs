use crate::components::button::{icon_button, symbol_button, ButtonSize, IconButtonSize};
use crate::components::icons::Icon;
use crate::components::panel::panel_title;
use crate::state::FormaActions;
use crate::theme;
use crate::views::forma::panels::section_card;
use egui::{CornerRadius, Margin, RichText, Stroke};
use rona_core::rona::Rona;
use rona_forma::FormaWorkspace;

pub fn show(
    ui: &mut egui::Ui,
    avail_w: f32,
    workspace: &FormaWorkspace,
    actions: &mut FormaActions,
) {
    section_card(ui, avail_w, |ui| {
        panel_title(ui, "Urutan Lapisan");
        let layers: Vec<&Rona> = workspace
            .active_page()
            .map(|p| p.children.iter().rev().collect())
            .unwrap_or_default();
        if layers.is_empty() {
            ui.label(
                RichText::new("Kanvas masih kosong")
                    .size(11.5)
                    .color(theme::MUTED_FOREGROUND),
            );
        }
        for layer in layers {
            let selected = workspace.selected_layer_id == Some(layer.id);
            let row_fill = if selected {
                theme::FORMA_SURFACE
            } else {
                theme::INPUT
            };
            egui::Frame::NONE
                .fill(row_fill)
                .stroke(Stroke::new(
                    1.0,
                    if selected {
                        theme::FORMA_INK
                    } else {
                        theme::BORDER
                    },
                ))
                .corner_radius(CornerRadius::same(theme::RADIUS_SM))
                .inner_margin(Margin::symmetric(8, 5))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        if ui.selectable_label(selected, &layer.name).clicked() {
                            actions.select_layer = Some(layer.id);
                        }
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if icon_button(
                                ui,
                                Icon::Trash,
                                false,
                                IconButtonSize::Small,
                                "Hapus layer",
                            )
                            .clicked()
                            {
                                actions.delete_layer = Some(layer.id);
                            }
                            if symbol_button(ui, "↓", false, ButtonSize::Small, "Turunkan layer")
                                .clicked()
                            {
                                actions.reorder_layer = Some((layer.id, -1));
                            }
                            if symbol_button(ui, "↑", false, ButtonSize::Small, "Naikkan layer")
                                .clicked()
                            {
                                actions.reorder_layer = Some((layer.id, 1));
                            }
                            if symbol_button(
                                ui,
                                if layer.timing.visible { "◉" } else { "○" },
                                layer.timing.visible,
                                ButtonSize::Small,
                                "Tampil/Sembunyi",
                            )
                            .clicked()
                            {
                                actions.toggle_layer_visible = Some(layer.id);
                            }
                        });
                    });
                });
        }
    });
}
