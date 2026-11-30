pub mod assets;
pub mod content;
pub mod layers;
pub mod projects;
pub mod shapes;
pub mod templates;
pub mod text;

pub use crate::components::color_picker::parse_hex_color32 as parse_hex;
use crate::components::panel::panel_content;
pub use crate::components::panel::section_card;
use crate::state::{FormaActions, FormaSection, FormaUiState, MediaItemUi};
use rona_core::RonaPackage;
use rona_forma::FormaWorkspace;

pub fn show(
    ui: &mut egui::Ui,
    ui_state: &mut FormaUiState,
    workspace: &FormaWorkspace,
    media_items: &[MediaItemUi],
    elements: &[RonaPackage],
    actions: &mut FormaActions,
) {
    panel_content(ui, ("forma_panel_scroll", ui_state.active_section as u8), |ui, avail_w| {
        match ui_state.active_section {
            FormaSection::Templates => templates::show(ui, avail_w, workspace, actions),
            FormaSection::Content => content::show(ui, avail_w, workspace, media_items, actions),
            FormaSection::Assets => assets::show(ui, avail_w, media_items, elements, actions),
            FormaSection::Text => text::show(ui, avail_w, workspace, actions),
            FormaSection::Shapes => shapes::show(ui, avail_w, workspace, actions),
            FormaSection::Layers => layers::show(ui, avail_w, workspace, actions),
            FormaSection::Projects => projects::show(ui, avail_w, workspace, actions),
        }
    });
}
