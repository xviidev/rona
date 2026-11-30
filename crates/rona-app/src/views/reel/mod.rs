mod dock;
mod header;
mod monitor;
mod panels;
mod timeline;
mod tool_panel;

use crate::components::panel::panel_right;
use crate::state::{ReelActions, ReelUiState};
use crate::theme;
use egui::Margin;
use rona_reel::ReelWorkspace;

pub fn show(
    ui: &mut egui::Ui,
    _project_title: &str,
    status_text: &str,
    export_status: &str,
    is_exporting: bool,
    ui_state: &mut ReelUiState,
    workspace: &ReelWorkspace,
    preview_texture: Option<&egui::TextureHandle>,
    preview_prev_texture: Option<&egui::TextureHandle>,
    preview_bg_texture: Option<&egui::TextureHandle>,
) -> ReelActions {
    let mut actions = ReelActions::default();

    if ui_state.preview_fullscreen {
        if ui.ctx().input(|i| i.key_pressed(egui::Key::Escape)) {
            ui_state.preview_fullscreen = false;
        }
        egui::CentralPanel::default()
            .frame(
                egui::Frame::NONE
                    .fill(theme::CANVAS)
                    .inner_margin(Margin::same(0)),
            )
            .show(ui, |ui| {
                monitor::show(
                    ui,
                    ui_state,
                    workspace,
                    preview_texture,
                    preview_prev_texture,
                    preview_bg_texture,
                    &mut actions,
                );
            });
        return actions;
    }

    // 1. Header Commandbar
    header::show(ui, status_text, export_status, is_exporting, &mut actions);

    // 2. Dock Rail & Left Tool Panel mentok sampai bawah
    dock::show(ui, ui_state);
    if ui_state.tool_panel_open {
        tool_panel::show(ui, ui_state, workspace, &mut actions);
    }

    // 3. Timeline penuh di bagian bawah (sebelum Right Panel agar Right Panel berhenti di atas Timeline)
    let max_tl_h = timeline::content_height(ui.ctx(), ui_state, workspace).max(160.0);
    let default_tl_h = max_tl_h.min(220.0);
    let tl_resp = egui::Panel::bottom("reel_timeline")
        .default_size(default_tl_h)
        .size_range(130.0..=max_tl_h)
        .resizable(true)
        .show_separator_line(false)
        .frame(egui::Frame::NONE.fill(theme::SIDEBAR).inner_margin(Margin::same(0)))
        .show(ui, |ui| {
            timeline::show(ui, ui_state, workspace, &mut actions);
        });
    theme::draw_panel_border(ui.ctx(), &tl_resp.response, theme::EdgeSide::Top);

    // 4. Right Inspector Panel (berhenti tepat di atas bar timeline, judul sesuai tipe bar aktif)
    let inspector_title = panels::clip::panel_title_for_selection(workspace, ui_state);
    panel_right(ui, "reel_inspector_panel", inspector_title, 300.0, |ui| {
        panels::clip::show(ui, ui_state, workspace, &mut actions);
    });

    // 5. Center Monitor
    egui::CentralPanel::default()
        .frame(
            egui::Frame::NONE
                .fill(theme::CANVAS)
                .inner_margin(Margin::same(0)),
        )
        .show(ui, |ui| {
            monitor::show(
                ui,
                ui_state,
                workspace,
                preview_texture,
                preview_prev_texture,
                preview_bg_texture,
                &mut actions,
            );
        });

    actions
}
