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
        id: DockSection::Audio,
        label: "Audio",
        icon: Icon::Music,
    },
    SectionItem {
        id: DockSection::Document,
        label: "Dokumen",
        icon: Icon::Settings,
    },
    SectionItem {
        id: DockSection::Projects,
        label: "Proyek",
        icon: Icon::Folder,
    },
    SectionItem {
        id: DockSection::Export,
        label: "Ekspor",
        icon: Icon::Upload,
    },
];

pub fn show(ctx: &egui::Context, ui_state: &mut ReelUiState) {
    dock(ctx, "reel_dock", |ui| {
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
