use crate::components::dock::{dock, dock_button, toggle_dock_section};
use crate::components::icons::Icon;
use crate::state::{EditorMode, FormaSection, FormaUiState};

struct SectionItem {
    id: FormaSection,
    label: &'static str,
    icon: Icon,
}

const SECTIONS: &[SectionItem] = &[
    SectionItem {
        id: FormaSection::Templates,
        label: "Templat",
        icon: Icon::Clapperboard,
    },
    SectionItem {
        id: FormaSection::Content,
        label: "Konten",
        icon: Icon::Settings,
    },
    SectionItem {
        id: FormaSection::Assets,
        label: "Aset",
        icon: Icon::Film,
    },
    SectionItem {
        id: FormaSection::Text,
        label: "Teks",
        icon: Icon::Type,
    },
    SectionItem {
        id: FormaSection::Shapes,
        label: "Bentuk",
        icon: Icon::Shapes,
    },
    SectionItem {
        id: FormaSection::Layers,
        label: "Lapisan",
        icon: Icon::Layers,
    },
    SectionItem {
        id: FormaSection::Projects,
        label: "Proyek",
        icon: Icon::Folder,
    },
    SectionItem {
        id: FormaSection::Script,
        label: "Skrip",
        icon: Icon::Code,
    },
    SectionItem {
        id: FormaSection::Export,
        label: "Ekspor",
        icon: Icon::Upload,
    },
];

pub fn show(ui: &mut egui::Ui, ui_state: &mut FormaUiState) {
    let is_normal = ui_state.editor_mode == EditorMode::Normal;
    dock(ui, "forma_dock", |ui| {
        for sec in SECTIONS {
            if is_normal
                && !matches!(
                    sec.id,
                    FormaSection::Templates
                        | FormaSection::Content
                        | FormaSection::Export
                        | FormaSection::Projects
                )
            {
                continue;
            }
            let active = ui_state.panel_open && ui_state.active_section == sec.id;
            if dock_button(ui, sec.icon, sec.label, active) {
                toggle_dock_section(&mut ui_state.panel_open, &mut ui_state.active_section, sec.id);
            }
        }
    });
}
