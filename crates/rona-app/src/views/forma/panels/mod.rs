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
    actions: &mut FormaActions,
) {
    match ui_state.active_section {
        FormaSection::Templates => templates::show(ui, workspace, actions),
        FormaSection::Content => content::show(ui, workspace, media_items, actions),
        FormaSection::Assets => assets::show(ui, media_items, elements, actions),
        FormaSection::Text => text::show(ui, actions),
        FormaSection::Shapes => shapes::show(ui, ui_state, actions),
        FormaSection::Layers => layers::show(ui, workspace, actions),
        FormaSection::Projects => projects::show(ui, workspace, actions),
        FormaSection::Script => {
            let input_keys: Vec<String> = workspace
                .root
                .inputs
                .iter()
                .map(|i| i.key.clone())
                .collect();
            if let Some(updated) = crate::components::script_editor::show_script_panel(
                ui,
                "forma_project_script",
                workspace.root.script.as_deref(),
                &input_keys,
                &mut ui_state.script_docs_open,
            ) {
                actions.set_project_script = Some(updated);
            }
        }
        FormaSection::Export => export::show(ui, ui_state, workspace, actions),
    }
}
