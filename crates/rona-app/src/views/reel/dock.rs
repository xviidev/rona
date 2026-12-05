use crate::components::dock::{dock, dock_button, toggle_dock_section};
use crate::components::icons::Icon;
use crate::state::{DockSection, EditorMode, ReelUiState};

struct SectionItem {
    id: DockSection,
    label: &'static str,
    icon: Icon,
}

const SECTIONS: &[SectionItem] = &[
    SectionItem {
        id: DockSection::Templates,
        label: "Templat",
        icon: Icon::LayoutTemplate,
    },
    SectionItem {
        id: DockSection::Media,
        label: "Media",
        icon: Icon::Film,
    },
    SectionItem {
        id: DockSection::Transition,
        label: "Transisi",
        icon: Icon::Blend,
    },
    SectionItem {
        id: DockSection::Effects,
        label: "Efek",
        icon: Icon::Sparkles,
    },
    SectionItem {
        id: DockSection::Elements,
        label: "Elemen",
        icon: Icon::Shapes,
    },
    SectionItem {
        id: DockSection::Text,
        label: "Teks",
        icon: Icon::Type,
    },
    SectionItem {
        id: DockSection::Document,
        label: "Dokumen",
        icon: Icon::FileText,
    },
    SectionItem {
        id: DockSection::Script,
        label: "Skrip",
        icon: Icon::Code,
    },
    SectionItem {
        id: DockSection::Projects,
        label: "Proyek",
        icon: Icon::Folder,
    },
];

pub fn show(ui: &mut egui::Ui, ui_state: &mut ReelUiState) {
    let is_normal = ui_state.editor_mode == EditorMode::Normal;
    dock(ui, "reel_dock", |ui| {
        for sec in SECTIONS {
            if is_normal
                && !matches!(
                    sec.id,
                    DockSection::Templates
                        | DockSection::Document
                        | DockSection::Media
                        | DockSection::Projects
                )
            {
                continue;
            }
            let lbl = if is_normal && sec.id == DockSection::Document {
                "Konten"
            } else {
                sec.label
            };
            let active = ui_state.tool_panel_open && ui_state.active_section == sec.id;
            if dock_button(ui, sec.icon, lbl, active) {
                toggle_dock_section(
                    &mut ui_state.tool_panel_open,
                    &mut ui_state.active_section,
                    sec.id,
                );
            }
        }
    });
}
