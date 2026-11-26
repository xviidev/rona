use crate::components::panel::{panel, panel_body};
use crate::state::{DockSection, ReelActions, ReelUiState};
use crate::theme;
use crate::views::reel::panels;
use egui::{Margin, RichText};
use rona_reel::ReelWorkspace;

pub fn show_desktop(
    ctx: &egui::Context,
    ui_state: &mut ReelUiState,
    workspace: &ReelWorkspace,
    actions: &mut ReelActions,
) {
    let mut close = false;
    let title = ui_state.active_section.label();
    panel(ctx, "reel_tool_panel", title, false, &mut close, |ui| {
        show_section_contents(ui, ui_state, workspace, actions);
    });
    if close {
        ui_state.tool_panel_open = false;
    }
}

pub fn show_mobile_body(
    ui: &mut egui::Ui,
    ui_state: &mut ReelUiState,
    workspace: &ReelWorkspace,
    actions: &mut ReelActions,
) {
    let mut close = false;
    let title = ui_state.active_section.label();
    panel_body(ui, title, true, &mut close, |ui| {
        show_section_contents(ui, ui_state, workspace, actions);
    });
}

fn show_section_contents(
    ui: &mut egui::Ui,
    ui_state: &mut ReelUiState,
    workspace: &ReelWorkspace,
    actions: &mut ReelActions,
) {
    match ui_state.active_section {
        DockSection::Media => panels::media::show(ui, ui_state, actions),
        DockSection::Elements => panels::elements::show(ui, ui_state, actions),
        DockSection::Clip => panels::clip::show(ui, workspace, &ui_state.elements, actions),
        sec => {
            egui::Frame::NONE
                .inner_margin(Margin::same(24))
                .show(ui, |ui| {
                    ui.vertical_centered(|ui| {
                        ui.label(
                            RichText::new(format!("Panel {}", sec.label()))
                                .size(13.0)
                                .color(theme::MUTED_FOREGROUND),
                        );
                    });
                });
        }
    }
}
