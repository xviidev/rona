pub mod assets;
pub mod brand;
pub mod content;
pub mod export;
pub mod layers;
pub mod projects;
pub mod shapes;
pub mod templates;
pub mod text;

pub use crate::components::color_picker::parse_hex_color32 as parse_hex;
use crate::state::{FormaActions, FormaSection, FormaUiState, MediaItemUi};
use rona_core::RonaPackage;
use rona_forma::FormaWorkspace;

/// Dispatcher panel kiri Forma — 7 panel standar (Template, File, Assets, Brand, Script, Data, Proyek).
pub fn show(
    ui: &mut egui::Ui,
    ui_state: &mut FormaUiState,
    workspace: &FormaWorkspace,
    media_items: &[MediaItemUi],
    elements: &[RonaPackage],
    current_path: Option<&std::path::Path>,
    projects: &crate::recent_projects::ProjectLibraryState,
    actions: &mut FormaActions,
) {
    match ui_state.active_section {
        FormaSection::Templates => templates::show(ui, workspace, actions),
        FormaSection::Layers => layers::show(ui, workspace, actions),
        FormaSection::Assets => assets::show(ui, media_items, elements, actions),
        FormaSection::Text => text::show(ui, actions),
        FormaSection::Brand => brand::show(ui, workspace, elements, actions),
        FormaSection::Data => content::show(ui, workspace, media_items, actions),
        FormaSection::Projects => projects::show(ui, workspace, current_path, projects, actions),
        FormaSection::Script => {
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
            let eval_root = workspace.active_page().unwrap_or(&workspace.root);
            let res = crate::components::script_editor::show_script_panel(
                ui,
                "forma_project_script",
                workspace.root.script.as_deref(),
                eval_root,
                &live_inputs,
                &input_keys,
                0.0,
                0.0,
                &mut ui_state.script_docs_open,
            );
            if let Some(updated) = res.updated_script {
                actions.set_project_script = Some(updated);
            }
            if res.run_init_requested {
                actions.run_script_init = true;
            }
        }
    }
}
