pub mod canvas;
pub mod dock;
pub mod inspector;
pub mod panels;

use crate::components::button::{icon_button, icon_text_button, symbol_button, ButtonSize, IconButtonSize};
use crate::components::header::editor_header;
use crate::components::icons::Icon;
use crate::components::panel::{panel, panel_right};
use crate::state::{FormaActions, FormaCanvasTool, FormaUiState, MediaItemUi};
use crate::theme;
use egui::{Color32, CornerRadius, Margin, RichText, Stroke};
use rona_core::RonaPackage;
use rona_forma::{page_spec, FormaWorkspace};

/// Tangani shortcut keyboard editor grafis untuk ruang kerja Forma.
/// Dipanggil hanya saat tidak ada field teks `egui` yang sedang aktif.
fn handle_forma_shortcuts(
    ui: &egui::Ui,
    ui_state: &mut FormaUiState,
    workspace: &FormaWorkspace,
    actions: &mut FormaActions,
) {
    if ui.ctx().egui_wants_keyboard_input() {
        return;
    }

    let (
        undo,
        redo,
        save,
        fit_canvas,
        zoom_in,
        zoom_out,
        tool_select,
        tool_pen,
        deselect,
        delete_sel,
        duplicate_sel,
        toggle_lock,
        nudge_l,
        nudge_r,
        nudge_u,
        nudge_d,
        order_down,
        order_up,
        shift_held,
    ) = ui.ctx().input(|i| {
        let cmd = i.modifiers.command;
        let alt = i.modifiers.alt;
        let shift = i.modifiers.shift;
        let no_cmd_alt = !cmd && !alt;
        let bare = !cmd && !alt && !shift;

        (
            cmd && !shift && !alt && i.key_pressed(egui::Key::Z),
            cmd && !alt
                && (i.key_pressed(egui::Key::Y) || (shift && i.key_pressed(egui::Key::Z))),
            cmd && !shift && !alt && i.key_pressed(egui::Key::S),
            cmd && !alt && i.key_pressed(egui::Key::Num0),
            cmd && !alt && (i.key_pressed(egui::Key::Plus) || i.key_pressed(egui::Key::Equals)),
            cmd && !alt && i.key_pressed(egui::Key::Minus),
            bare && i.key_pressed(egui::Key::V),
            bare && i.key_pressed(egui::Key::P),
            no_cmd_alt && i.key_pressed(egui::Key::Escape),
            no_cmd_alt && (i.key_pressed(egui::Key::Delete) || i.key_pressed(egui::Key::Backspace)),
            cmd && !shift && !alt && i.key_pressed(egui::Key::D),
            cmd && !shift && !alt && i.key_pressed(egui::Key::L),
            no_cmd_alt && i.key_pressed(egui::Key::ArrowLeft),
            no_cmd_alt && i.key_pressed(egui::Key::ArrowRight),
            no_cmd_alt && i.key_pressed(egui::Key::ArrowUp),
            no_cmd_alt && i.key_pressed(egui::Key::ArrowDown),
            no_cmd_alt && i.key_pressed(egui::Key::OpenBracket),
            no_cmd_alt && i.key_pressed(egui::Key::CloseBracket),
            shift,
        )
    });

    let pen_active = ui_state.active_tool == FormaCanvasTool::Pen;
    let pen_has_history = !ui_state.pen_nodes.is_empty() || !ui_state.pen_redo_nodes.is_empty();

    if undo {
        if pen_active && pen_has_history {
            if let Some(node) = ui_state.pen_nodes.pop() {
                ui_state.pen_redo_nodes.push(node);
            }
        } else {
            actions.undo = true;
        }
    }
    if redo {
        if pen_active && pen_has_history {
            if let Some(node) = ui_state.pen_redo_nodes.pop() {
                ui_state.pen_nodes.push(node);
            }
        } else {
            actions.redo = true;
        }
    }
    if save {
        actions.save_rona = true;
    }
    if fit_canvas {
        ui_state.canvas_zoom = 1.0;
        ui_state.canvas_pan = egui::Vec2::ZERO;
    }
    if zoom_in {
        ui_state.canvas_zoom = (ui_state.canvas_zoom + 0.15).min(5.0);
    }
    if zoom_out {
        ui_state.canvas_zoom = (ui_state.canvas_zoom - 0.15).max(0.25);
    }
    let tool_node_edit = !ui.ctx().egui_wants_keyboard_input()
        && ui.input(|i| !i.modifiers.ctrl && !i.modifiers.command && i.key_pressed(egui::Key::A));
    if tool_select {
        ui_state.active_tool = FormaCanvasTool::Select;
        ui_state.pen_nodes.clear();
        ui_state.pen_redo_nodes.clear();
        ui_state.pen_closing_drag = false;
        ui_state.node_edit_layer_id = None;
        ui_state.node_edit_nodes.clear();
        ui_state.node_edit_selected.clear();
    }
    if tool_pen {
        ui_state.active_tool = FormaCanvasTool::Pen;
        ui_state.pen_closing_drag = false;
        ui_state.node_edit_layer_id = None;
        ui_state.node_edit_nodes.clear();
        actions.deselect_layer = true;
    }
    if tool_node_edit && workspace.selected_layer_id.is_some() {
        ui_state.active_tool = FormaCanvasTool::NodeEdit;
        ui_state.pen_nodes.clear();
        ui_state.pen_redo_nodes.clear();
    }
    if ui_state.active_tool == FormaCanvasTool::Pen
        || ui_state.active_tool == FormaCanvasTool::NodeEdit
    {
        return;
    }
    if deselect {
        actions.deselect_layer = true;
    }

    if let Some(layer) = workspace.selected_layer() {
        let lid = layer.id;
        if toggle_lock {
            actions.set_layer_meta = Some((
                lid,
                layer.name.clone(),
                layer.visible,
                !layer.locked,
            ));
        }
        if !layer.locked {
            if delete_sel {
                actions.delete_layer = Some(lid);
            }
            if duplicate_sel {
                actions.duplicate_layer = Some(lid);
            }
            if order_down {
                actions.reorder_layer = Some((lid, -1));
            }
            if order_up {
                actions.reorder_layer = Some((lid, 1));
            }
            let step = if shift_held { 10.0 } else { 1.0 };
            let mut dx = 0.0_f32;
            let mut dy = 0.0_f32;
            if nudge_l {
                dx -= step;
            }
            if nudge_r {
                dx += step;
            }
            if nudge_u {
                dy -= step;
            }
            if nudge_d {
                dy += step;
            }
            if dx.abs() > 0.0 || dy.abs() > 0.0 {
                actions.move_layer_pos = Some((lid, layer.placement.x + dx, layer.placement.y + dy));
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn editor_mode_switch(ui: &mut egui::Ui, mode: &mut crate::state::EditorMode) -> bool {
    let mut changed = false;
    egui::Frame::NONE
        .fill(theme::INPUT)
        .stroke(egui::Stroke::new(1.0, theme::BORDER))
        .corner_radius(egui::CornerRadius::same(theme::RADIUS_SM))
        .inner_margin(egui::Margin::same(2))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                for (target, lbl) in [
                    (crate::state::EditorMode::Normal, "Normal"),
                    (crate::state::EditorMode::Advanced, "Advanced"),
                ] {
                    let active = *mode == target;
                    let resp = ui.add(
                        egui::Button::new(
                            RichText::new(lbl).size(11.0).color(if active {
                                theme::FOREGROUND
                            } else {
                                theme::MUTED_FOREGROUND
                            }),
                        )
                        .fill(if active {
                            theme::CARD_HOVER
                        } else {
                            egui::Color32::TRANSPARENT
                        })
                        .stroke(egui::Stroke::NONE)
                        .corner_radius(egui::CornerRadius::same(4))
                        .min_size(egui::Vec2::new(58.0, 22.0)),
                    );
                    if resp.clicked() && !active {
                        *mode = target;
                        changed = true;
                    }
                }
            });
        });
    changed
}

pub fn show(
    ui: &mut egui::Ui,
    status_text: &str,
    ui_state: &mut FormaUiState,
    workspace: &FormaWorkspace,
    media_items: &[MediaItemUi],
    elements: &[RonaPackage],
    current_path: Option<&std::path::Path>,
    projects: &crate::recent_projects::ProjectLibraryState,
) -> FormaActions {
    let mut actions = FormaActions::default();

    handle_forma_shortcuts(ui, ui_state, workspace, &mut actions);

    // 1. Header Commandbar (seragam dengan Reel lewat components::header::editor_header)
    let size_badge = workspace.active_page().map(|page| {
        let (pw, ph, _) = page_spec(page);
        format!("{}×{}", pw, ph)
    });
    let pen_undo_scope = ui_state.active_tool == FormaCanvasTool::Pen
        && (!ui_state.pen_nodes.is_empty() || !ui_state.pen_redo_nodes.is_empty());
    let can_undo = if pen_undo_scope {
        !ui_state.pen_nodes.is_empty()
    } else {
        workspace.can_undo()
    };
    let can_redo = if pen_undo_scope {
        !ui_state.pen_redo_nodes.is_empty()
    } else {
        workspace.can_redo()
    };
    let undo_tooltip = if pen_undo_scope {
        "Urungkan titik Pen (Ctrl+Z)".to_string()
    } else {
        workspace
            .undo_label()
            .map(|lbl| format!("Urungkan: {lbl} (Ctrl+Z)"))
            .unwrap_or_else(|| "Urungkan (Ctrl+Z)".to_string())
    };
    let redo_tooltip = if pen_undo_scope {
        "Ulangi titik Pen (Ctrl+Y)".to_string()
    } else {
        workspace
            .redo_label()
            .map(|lbl| format!("Ulangi: {lbl} (Ctrl+Y)"))
            .unwrap_or_else(|| "Ulangi (Ctrl+Y)".to_string())
    };
    let export_btn_lbl = format!("Ekspor {}", ui_state.export_settings.format.label());
    editor_header(
        ui,
        "forma_header",
        "Forma",
        size_badge.as_deref(),
        &mut actions.go_home,
        |ui| {
            ui.add_space(4.0);
            ui.add_enabled_ui(can_undo, |ui| {
                if symbol_button(ui, "↶", false, ButtonSize::Small, &undo_tooltip).clicked() {
                    if pen_undo_scope {
                        if let Some(node) = ui_state.pen_nodes.pop() {
                            ui_state.pen_redo_nodes.push(node);
                        }
                    } else {
                        actions.undo = true;
                    }
                }
            });
            ui.add_enabled_ui(can_redo, |ui| {
                if symbol_button(ui, "↷", false, ButtonSize::Small, &redo_tooltip).clicked() {
                    if pen_undo_scope {
                        if let Some(node) = ui_state.pen_redo_nodes.pop() {
                            ui_state.pen_nodes.push(node);
                        }
                    } else {
                        actions.redo = true;
                    }
                }
            });
            ui.add_space(10.0);
            if editor_mode_switch(ui, &mut ui_state.editor_mode)
                && ui_state.editor_mode == crate::state::EditorMode::Normal
                && !matches!(
                    ui_state.active_section,
                    crate::state::FormaSection::Templates
                        | crate::state::FormaSection::Content
                        | crate::state::FormaSection::Export
                        | crate::state::FormaSection::Projects
                )
            {
                ui_state.active_section = crate::state::FormaSection::Content;
                ui_state.panel_open = true;
            }
        },
        |ui| {
            if icon_text_button(ui, Icon::Upload, &export_btn_lbl, true, ButtonSize::Medium)
                .clicked()
            {
                actions.run_export = true;
            }
            if icon_button(
                ui,
                Icon::Download,
                false,
                IconButtonSize::Medium,
                "Simpan proyek (.rona)",
            )
            .clicked()
            {
                actions.save_rona = true;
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

    // 2. Left Dock Rail + Tool Panel mentok sampai bawah (seragam dengan Reel)
    dock::show(ui, ui_state);

    let title = ui_state.active_section.label();
    if ui_state.panel_open {
        let mut close = false;
        panel(ui, "forma_tool_panel", title, &mut close, |ui| {
            panels::show(ui, ui_state, workspace, media_items, elements, current_path, projects, &mut actions);
        });
        if close {
            ui_state.panel_open = false;
        }
    }

    // 3. Bottom Page Strip (sebelum Right Inspector agar Right Panel berhenti tepat di atasnya)
    canvas::show_page_strip(ui, ui_state, workspace, elements, &mut actions);

    // 4. Right Inspector Panel kontekstual (hanya tampil di Mode Advanced)
    if ui_state.editor_mode == crate::state::EditorMode::Advanced {
        let inspector_title = inspector::panel_title_for_selection(workspace);
        panel_right(ui, "forma_inspector_panel", inspector_title, 300.0, |ui| {
            inspector::show(ui, workspace, media_items, &mut actions);
        });
    }

    // 5. Center Interactive Canvas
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
