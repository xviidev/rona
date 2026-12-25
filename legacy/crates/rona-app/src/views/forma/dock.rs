use crate::components::dock::{dock, dock_button, toggle_dock_section};
use crate::components::icons::Icon;
use crate::state::{FormaSection, FormaUiState};

struct SectionItem {
    id: FormaSection,
    label: &'static str,
    icon: Icon,
}

const SECTIONS: &[SectionItem] = &[
    SectionItem {
        id: FormaSection::Templates,
        label: "Template",
        icon: Icon::Template,
    },
    SectionItem {
        id: FormaSection::Layers,
        label: "Layer",
        icon: Icon::Layers,
    },
    SectionItem {
        id: FormaSection::Assets,
        label: "Assets",
        icon: Icon::Assets,
    },
    SectionItem {
        id: FormaSection::Text,
        label: "Teks",
        icon: Icon::Text,
    },
    SectionItem {
        id: FormaSection::Brand,
        label: "Brand",
        icon: Icon::Brand,
    },
    SectionItem {
        id: FormaSection::Data,
        label: "Data",
        icon: Icon::Data,
    },
    SectionItem {
        id: FormaSection::Script,
        label: "Script",
        icon: Icon::Script,
    },
    SectionItem {
        id: FormaSection::Projects,
        label: "Proyek",
        icon: Icon::Projects,
    },
];

pub fn show(ui: &mut egui::Ui, ui_state: &mut FormaUiState) {
    dock(ui, "forma_dock", |ui| {
        for sec in SECTIONS {
            let active = ui_state.panel_open && ui_state.active_section == sec.id;
            if dock_button(ui, sec.icon, sec.label, active) {
                toggle_dock_section(&mut ui_state.panel_open, &mut ui_state.active_section, sec.id);
            }
        }
    });
}
