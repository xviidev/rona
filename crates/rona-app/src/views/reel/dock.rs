use crate::components::dock::{dock, dock_button, toggle_dock_section};
use crate::components::icons::Icon;
use crate::state::{DockSection, ReelUiState};

struct SectionItem {
    id: DockSection,
    label: &'static str,
    icon: Icon,
}

const SECTIONS: &[SectionItem] = &[
    SectionItem {
        id: DockSection::Templates,
        label: "Template",
        icon: Icon::Template,
    },
    SectionItem {
        id: DockSection::Assets,
        label: "Assets",
        icon: Icon::Assets,
    },
    SectionItem {
        id: DockSection::Text,
        label: "Teks",
        icon: Icon::Text,
    },
    SectionItem {
        id: DockSection::Brand,
        label: "Brand",
        icon: Icon::Brand,
    },
    SectionItem {
        id: DockSection::Data,
        label: "Data",
        icon: Icon::Data,
    },
    SectionItem {
        id: DockSection::Script,
        label: "Script",
        icon: Icon::Script,
    },
    SectionItem {
        id: DockSection::Projects,
        label: "Proyek",
        icon: Icon::Projects,
    },
];

pub fn show(ui: &mut egui::Ui, ui_state: &mut ReelUiState) {
    dock(ui, "reel_dock", |ui| {
        for sec in SECTIONS {
            let active = ui_state.tool_panel_open && ui_state.active_section == sec.id;
            if dock_button(ui, sec.icon, sec.label, active) {
                toggle_dock_section(
                    &mut ui_state.tool_panel_open,
                    &mut ui_state.active_section,
                    sec.id,
                );
            }
        }
    });
}
