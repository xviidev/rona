use crate::components::panel::panel;
use crate::state::{DockSection, ReelActions, ReelUiState};
use crate::views::reel::panels;
use rona_reel::ReelWorkspace;

pub fn show(
    ui: &mut egui::Ui,
    ui_state: &mut ReelUiState,
    workspace: &ReelWorkspace,
    actions: &mut ReelActions,
) {
    let mut close = false;
    let title = ui_state.active_section.label();
    panel(ui, "reel_tool_panel", title, &mut close, |ui| {
        show_section_contents(ui, ui_state, workspace, actions);
    });
    if close {
        ui_state.tool_panel_open = false;
    }
}

fn show_section_contents(
    ui: &mut egui::Ui,
    ui_state: &mut ReelUiState,
    workspace: &ReelWorkspace,
    actions: &mut ReelActions,
) {
    match ui_state.active_section {
        DockSection::Media => panels::media::show(ui, ui_state, actions),
        DockSection::Transition => panels::transition::show(ui, workspace, actions),
        DockSection::Elements => panels::elements::show(ui, ui_state, actions),
        DockSection::Text => panels::text::show(ui, ui_state, workspace, actions),
        DockSection::Document => panels::document::show(ui, workspace, actions),
        DockSection::Effects => panels::clip::show_effects_dock(ui, actions),
        DockSection::Script => {
            let input_keys: Vec<String> = workspace
                .root
                .inputs
                .iter()
                .map(|i| i.key.clone())
                .collect();
            let mut live_inputs = std::collections::HashMap::new();
            for inp in &workspace.root.inputs {
                live_inputs.insert(inp.key.clone(), inp.default_value.clone());
            }
            for (k, v) in &workspace.input_values {
                live_inputs.insert(k.clone(), v.clone());
            }
            if let Some(updated) = crate::components::script_editor::show_script_panel(
                ui,
                "reel_project_script",
                workspace.root.script.as_deref(),
                &workspace.root,
                &live_inputs,
                &input_keys,
                workspace.current_time,
                workspace.duration(),
                &mut ui_state.script_docs_open,
            ) {
                actions.set_project_script = Some(updated);
            }
        }
    }
}
