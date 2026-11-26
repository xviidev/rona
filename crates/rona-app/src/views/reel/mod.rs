mod dock;
mod header;
mod monitor;
mod panels;
mod timeline;
mod tool_panel;

use crate::components::sheet::sheet;
use crate::state::{ReelActions, ReelUiState};
use crate::theme;
use egui::Margin;
use rona_reel::ReelWorkspace;

pub fn show(
    ctx: &egui::Context,
    is_mobile: bool,
    _project_title: &str,
    status_text: &str,
    export_status: &str,
    is_exporting: bool,
    ui_state: &mut ReelUiState,
    workspace: &ReelWorkspace,
    preview_texture: Option<&egui::TextureHandle>,
) -> ReelActions {
    let mut actions = ReelActions::default();

    if ui_state.preview_fullscreen {
        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            ui_state.preview_fullscreen = false;
        }
        egui::CentralPanel::default()
            .frame(
                egui::Frame::NONE
                    .fill(theme::CANVAS)
                    .inner_margin(Margin::same(0)),
            )
            .show(ctx, |ui| {
                monitor::show(
                    ui,
                    is_mobile,
                    ui_state,
                    workspace,
                    preview_texture,
                    &mut actions,
                );
            });
        return actions;
    }

    // 1. Header Commandbar
    header::show(ctx, status_text, export_status, is_exporting, &mut actions);

    // 2. Mobile Dock Bar di paling bawah
    if is_mobile {
        dock::show(ctx, true, ui_state);
    }

    // 3. Bottom Timeline Panel (resizable, mentok di tinggi konten sebenarnya)
    let max_tl_h = timeline::content_height(workspace).max(160.0);
    let default_tl_h = max_tl_h.min(if is_mobile { 180.0 } else { 200.0 });
    let tl_resp = egui::TopBottomPanel::bottom("reel_timeline")
        .default_height(default_tl_h)
        .height_range(130.0..=max_tl_h)
        .resizable(true)
        .show_separator_line(false)
        .frame(egui::Frame::NONE.fill(theme::SIDEBAR).inner_margin(Margin::same(0)))
        .show(ctx, |ui| {
            timeline::show(ui, is_mobile, ui_state, workspace, &mut actions);
        });
    theme::draw_panel_border(ctx, &tl_resp.response, theme::EdgeSide::Top);

    // 4. Desktop Dock Rail (68px) + Panel (310px) / Mobile Sheet Overlay
    if !is_mobile {
        dock::show(ctx, false, ui_state);
        if ui_state.tool_panel_open {
            tool_panel::show_desktop(ctx, ui_state, workspace, &mut actions);
        }
    } else {
        let mut close = false;
        sheet(
            ctx,
            "reel_mobile_sheet",
            ui_state.tool_panel_open,
            60.0,
            380.0,
            &mut close,
            |ui| {
                tool_panel::show_mobile_body(ui, ui_state, workspace, &mut actions);
            },
        );
        if close {
            ui_state.tool_panel_open = false;
        }
    }

    // 5. Center Monitor (`Theme.canvas` #0c0c0f, tanpa padding agar canvas penuh)
    egui::CentralPanel::default()
        .frame(
            egui::Frame::NONE
                .fill(theme::CANVAS)
                .inner_margin(Margin::same(0)),
        )
        .show(ctx, |ui| {
            monitor::show(
                ui,
                is_mobile,
                ui_state,
                workspace,
                preview_texture,
                &mut actions,
            );
        });

    actions
}
