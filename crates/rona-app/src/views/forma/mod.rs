pub mod canvas;
pub mod dock;
pub mod panels;

use crate::components::button::{icon_button, icon_text_button, symbol_button, ButtonSize, IconButtonSize};
use crate::components::icons::Icon;
use crate::components::panel::{panel, panel_body};
use crate::components::sheet::sheet;
use crate::state::{FormaActions, FormaUiState, MediaItemUi};
use crate::theme;
use egui::{Color32, CornerRadius, Margin, RichText, Stroke};
use rona_core::rona::RonaPackage;
use rona_forma::{page_spec, FormaWorkspace};

#[allow(clippy::too_many_arguments)]
pub fn show(
    ctx: &egui::Context,
    is_mobile: bool,
    status_text: &str,
    ui_state: &mut FormaUiState,
    workspace: &FormaWorkspace,
    media_items: &[MediaItemUi],
    elements: &[RonaPackage],
) -> FormaActions {
    let mut actions = FormaActions::default();

    if !ctx.wants_keyboard_input() {
        if ctx.input(|i| i.modifiers.command && i.key_pressed(egui::Key::Z) && !i.modifiers.shift) {
            actions.undo = true;
        }
        if ctx.input(|i| {
            i.modifiers.command
                && (i.key_pressed(egui::Key::Y) || (i.modifiers.shift && i.key_pressed(egui::Key::Z)))
        }) {
            actions.redo = true;
        }
    }

    // 1. Header Commandbar (konsisten dengan views/reel/header.rs)
    let hdr_resp = egui::TopBottomPanel::top("forma_header")
        .exact_height(52.0)
        .show_separator_line(false)
        .frame(
            egui::Frame::NONE
                .fill(theme::SIDEBAR)
                .inner_margin(Margin::symmetric(16, 8)),
        )
        .show(ctx, |ui| {
            ui.horizontal_centered(|ui| {
                if icon_text_button(ui, Icon::ArrowLeft, "Beranda", false, ButtonSize::Medium)
                    .clicked()
                {
                    actions.go_home = true;
                }

                ui.add_space(8.0);
                ui.label(
                    RichText::new("Forma")
                        .size(14.0)
                        .strong()
                        .color(theme::FOREGROUND),
                );
                if let Some(page) = workspace.active_page() {
                    let (pw, ph, _) = page_spec(page);
                    egui::Frame::NONE
                        .fill(theme::CARD)
                        .stroke(Stroke::new(1.0, theme::BORDER))
                        .corner_radius(CornerRadius::same(theme::RADIUS_SM))
                        .inner_margin(Margin::symmetric(8, 3))
                        .show(ui, |ui| {
                            ui.label(
                                RichText::new(format!("{}×{}", pw, ph))
                                    .size(11.0)
                                    .color(theme::MUTED_FOREGROUND),
                            );
                        });
                }

                ui.add_space(4.0);
                ui.add_enabled_ui(workspace.can_undo(), |ui| {
                    if symbol_button(ui, "↶", false, ButtonSize::Small, "Urungkan (Ctrl+Z)")
                        .clicked()
                    {
                        actions.undo = true;
                    }
                });
                ui.add_enabled_ui(workspace.can_redo(), |ui| {
                    if symbol_button(ui, "↷", false, ButtonSize::Small, "Ulangi (Ctrl+Y)")
                        .clicked()
                    {
                        actions.redo = true;
                    }
                });

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if icon_text_button(ui, Icon::Upload, "Ekspor PNG", true, ButtonSize::Medium)
                        .clicked()
                    {
                        actions.export_png = true;
                    }
                    if icon_button(
                        ui,
                        Icon::Folder,
                        false,
                        IconButtonSize::Medium,
                        "Buka proyek (.rnf)",
                    )
                    .clicked()
                    {
                        actions.open_rnf = true;
                    }
                    if !is_mobile && !status_text.is_empty() {
                        ui.add_space(8.0);
                        ui.label(
                            RichText::new(status_text)
                                .size(11.5)
                                .color(theme::MUTED_FOREGROUND),
                        );
                    }
                });
            });
        });
    theme::draw_panel_border(ctx, &hdr_resp.response, theme::EdgeSide::Bottom);

    // 2. Dock + Panel (memakai components::dock & components::panel seperti Reel)
    dock::show(ctx, is_mobile, ui_state);

    let title = ui_state.active_section.label();
    if !is_mobile {
        if ui_state.panel_open {
            let mut close = false;
            panel(ctx, "forma_tool_panel", title, false, &mut close, |ui| {
                panels::show(ui, ui_state, workspace, media_items, elements, &mut actions);
            });
            if close {
                ui_state.panel_open = false;
            }
        }
    } else {
        let mut close = false;
        sheet(
            ctx,
            "forma_mobile_sheet",
            ui_state.panel_open,
            60.0,
            360.0,
            &mut close,
            |ui| {
                let mut p_close = false;
                panel_body(ui, title, true, &mut p_close, |ui| {
                    panels::show(ui, ui_state, workspace, media_items, elements, &mut actions);
                });
            },
        );
        if close {
            ui_state.panel_open = false;
        }
    }

    canvas::show_page_strip(ctx, workspace, &mut actions);

    // 3. Center Interactive Canvas
    egui::CentralPanel::default()
        .frame(
            egui::Frame::NONE
                .fill(theme::CANVAS)
                .inner_margin(Margin::same(0)),
        )
        .show(ctx, |ui| {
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
