pub mod canvas;
pub mod dock;
pub mod panels;

use crate::components::button::{icon_button, icon_text_button, symbol_button, ButtonSize, IconButtonSize};
use crate::components::header::editor_header;
use crate::components::icons::Icon;
use crate::components::panel::panel;
use crate::state::{FormaActions, FormaUiState, MediaItemUi};
use crate::theme;
use egui::{Color32, CornerRadius, Margin, RichText, Stroke};
use rona_core::RonaPackage;
use rona_forma::{page_spec, FormaWorkspace};

#[allow(clippy::too_many_arguments)]
pub fn show(
    ui: &mut egui::Ui,
    status_text: &str,
    ui_state: &mut FormaUiState,
    workspace: &FormaWorkspace,
    media_items: &[MediaItemUi],
    elements: &[RonaPackage],
) -> FormaActions {
    let mut actions = FormaActions::default();

    if !ui.ctx().egui_wants_keyboard_input() {
        if ui.ctx().input(|i| i.modifiers.command && i.key_pressed(egui::Key::Z) && !i.modifiers.shift) {
            actions.undo = true;
        }
        if ui.ctx().input(|i| {
            i.modifiers.command
                && (i.key_pressed(egui::Key::Y) || (i.modifiers.shift && i.key_pressed(egui::Key::Z)))
        }) {
            actions.redo = true;
        }
    }

    // 1. Header Commandbar (seragam dengan Reel lewat components::header::editor_header)
    let size_badge = workspace.active_page().map(|page| {
        let (pw, ph, _) = page_spec(page);
        format!("{}×{}", pw, ph)
    });
    editor_header(
        ui,
        "forma_header",
        "Forma",
        size_badge.as_deref(),
        &mut actions.go_home,
        |ui| {
            ui.add_space(4.0);
            ui.add_enabled_ui(workspace.can_undo(), |ui| {
                if symbol_button(ui, "↶", false, ButtonSize::Small, "Urungkan (Ctrl+Z)").clicked()
                {
                    actions.undo = true;
                }
            });
            ui.add_enabled_ui(workspace.can_redo(), |ui| {
                if symbol_button(ui, "↷", false, ButtonSize::Small, "Ulangi (Ctrl+Y)").clicked() {
                    actions.redo = true;
                }
            });
        },
        |ui| {
            if icon_text_button(ui, Icon::Upload, "Ekspor PNG", true, ButtonSize::Medium).clicked()
            {
                actions.export_png = true;
            }
            if icon_button(
                ui,
                Icon::Folder,
                false,
                IconButtonSize::Medium,
                "Buka proyek (.rona)",
            )
            .clicked()
            {
                actions.open_rona = true;
            }
            if !status_text.is_empty() {
                ui.add_space(8.0);
                ui.label(
                    RichText::new(status_text)
                        .size(11.5)
                        .color(theme::MUTED_FOREGROUND),
                );
            }
        },
    );

    // 2. Dock + Panel (memakai components::dock & components::panel seperti Reel)
    dock::show(ui, ui_state);

    let title = ui_state.active_section.label();
    if ui_state.panel_open {
        let mut close = false;
        panel(ui, "forma_tool_panel", title, &mut close, |ui| {
            panels::show(ui, ui_state, workspace, media_items, elements, &mut actions);
        });
        if close {
            ui_state.panel_open = false;
        }
    }

    canvas::show_page_strip(ui, workspace, &mut actions);

    // 3. Center Interactive Canvas
    egui::CentralPanel::default()
        .frame(
            egui::Frame::NONE
                .fill(theme::CANVAS)
                .inner_margin(Margin::same(0)),
        )
        .show(ui, |ui| {
            canvas::show(ui, ui_state, workspace, media_items, elements, &mut actions);
        });

    actions
}

pub fn show_canvas_placeholder(
    ui: &mut egui::Ui,
    title: &str,
    headline: &str,
    subtitle: &str,
    accent: Color32,
) {
    egui::Frame::NONE
        .inner_margin(Margin::same(24))
        .show(ui, |ui| {
            ui.label(
                RichText::new(title)
                    .size(20.0)
                    .strong()
                    .color(theme::FOREGROUND),
            );
            ui.add_space(14.0);

            let avail = ui.available_size();
            let box_h = (avail.y - 24.0).clamp(240.0, 480.0);

            egui::Frame::NONE
                .fill(theme::SIDEBAR)
                .stroke(Stroke::new(1.0, theme::BORDER))
                .corner_radius(CornerRadius::same(theme::RADIUS_LG))
                .inner_margin(Margin::same(24))
                .show(ui, |ui| {
                    ui.set_min_size(egui::vec2(ui.available_width(), box_h - 48.0));
                    ui.centered_and_justified(|ui| {
                        ui.vertical_centered(|ui| {
                            ui.add_space((box_h - 120.0).max(20.0) * 0.4);
                            ui.label(RichText::new(headline).size(15.0).strong().color(accent));
                            ui.add_space(6.0);
                            ui.label(
                                RichText::new(subtitle)
                                    .size(12.5)
                                    .color(theme::SUBTLE_FOREGROUND),
                            );
                        });
                    });
                });
        });
}
