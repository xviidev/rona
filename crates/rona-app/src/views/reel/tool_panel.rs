use crate::components::panel::{panel, panel_body};
use crate::state::{DockSection, ReelActions, ReelUiState};
use crate::views::reel::panels;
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
        DockSection::Clip => panels::clip::show(ui, workspace, &ui_state.elements, actions),
        DockSection::Transition => panels::transition::show(ui, workspace, actions),
        DockSection::Elements => panels::elements::show(ui, ui_state, actions),
        DockSection::Text => panels::text::show(ui, workspace, actions),
        DockSection::Audio => panels::audio::show(ui, ui_state, workspace, actions),
        DockSection::Document => panels::document::show(ui, workspace, actions),
        DockSection::Projects => panels::projects::show(ui, actions),
    }
}
