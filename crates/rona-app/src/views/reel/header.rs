use crate::components::button::{icon_text_button, symbol_button, ButtonSize};
use crate::components::header::editor_header;
use crate::components::icons::Icon;
use crate::state::{ReelActions, ReelUiState};
use crate::theme;
use egui::RichText;
use rona_reel::ReelWorkspace;

pub fn show(
    ui: &mut egui::Ui,
    workspace: &ReelWorkspace,
    status_text: &str,
    export_status: &str,
    is_exporting: bool,
    ui_state: &mut ReelUiState,
    actions: &mut ReelActions,
) {
    let canvas_badge = workspace
        .root
        .canvas
        .as_ref()
        .map(|c| format!("{}×{} {} fps", c.width, c.height, c.fps))
        .unwrap_or_else(|| "1080×1920 30 fps".to_string());

    let undo_tooltip = workspace
        .undo_label()
        .map(|lbl| format!("Urungkan: {lbl} (Ctrl+Z)"))
        .unwrap_or_else(|| "Urungkan (Ctrl+Z)".to_string());
    let redo_tooltip = workspace
        .redo_label()
        .map(|lbl| format!("Ulangi: {lbl} (Ctrl+Y)"))
        .unwrap_or_else(|| "Ulangi (Ctrl+Y)".to_string());

    editor_header(
        ui,
        "reel_header",
        "Reel",
        Some(canvas_badge.as_str()),
        &mut actions.go_home,
        |ui| {
            ui.add_space(4.0);
            ui.add_enabled_ui(workspace.can_undo(), |ui| {
                if symbol_button(ui, "↶", false, ButtonSize::Small, &undo_tooltip).clicked() {
                    actions.undo = true;
                }
            });
            ui.add_enabled_ui(workspace.can_redo(), |ui| {
                if symbol_button(ui, "↷", false, ButtonSize::Small, &redo_tooltip).clicked() {
                    actions.redo = true;
                }
            });
        },
        |ui| {
            let label = if is_exporting {
                let pct = (ui_state.export_progress_pct.clamp(0.0, 1.0) * 100.0).round() as u32;
                format!("Mengekspor {pct}%")
            } else {
                "Ekspor".to_string()
            };
            if icon_text_button(ui, Icon::Export, &label, true, ButtonSize::Medium).clicked() {
                ui_state.export_modal_open = !ui_state.export_modal_open;
            }

            let info = if !export_status.is_empty() && !is_exporting {
                export_status
            } else if !is_exporting {
                status_text
            } else {
                ""
            };
            if !info.is_empty() {
                ui.add_space(8.0);
                ui.label(
                    RichText::new(info)
                        .size(12.0)
                        .color(theme::MUTED_FOREGROUND),
                );
            }
        },
    );
}

