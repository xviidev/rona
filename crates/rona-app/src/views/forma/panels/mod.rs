pub mod assets;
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

/// Dispatcher panel kiri Forma — seragam dengan `views/reel/tool_panel.rs`:
/// tiap panel mengelola `panel_tabs`, `panel_header`, `panel_footer`, dan `panel_content` secara mandiri.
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
        FormaSection::Content => content::show(ui, workspace, media_items, actions),
        FormaSection::Assets => assets::show(ui, media_items, elements, actions),
        FormaSection::Text => text::show(ui, actions),
        FormaSection::Shapes => shapes::show(ui, ui_state, actions),
        FormaSection::Layers => layers::show(ui, workspace, actions),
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
            if let Some(updated) = crate::components::script_editor::show_script_panel(
                ui,
                "forma_project_script",
                workspace.root.script.as_deref(),
                eval_root,
                &live_inputs,
                &input_keys,
                0.0,
                0.0,
                &mut ui_state.script_docs_open,
            ) {
                actions.set_project_script = Some(updated);
            }
        }
        FormaSection::Export => export::show(ui, ui_state, workspace, actions),
    }
}
