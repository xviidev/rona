use crate::components::dock::{dock, dock_button, DockOrientation};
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
        id: DockSection::Clip,
        label: "Klip",
        icon: Icon::Clapperboard,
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
];

pub fn show(ctx: &egui::Context, is_mobile: bool, ui_state: &mut ReelUiState) {
    let orientation = if is_mobile {
        DockOrientation::Horizontal
    } else {
        DockOrientation::Vertical
    };

    dock(ctx, "reel_dock", orientation, SECTIONS.len(), |ui| {
        for sec in SECTIONS {
            let active = ui_state.tool_panel_open && ui_state.active_section == sec.id;
            if dock_button(ui, sec.icon, sec.label, active, orientation) {
                toggle_section(ui_state, sec.id);
            }
        }
    });
}

fn toggle_section(ui_state: &mut ReelUiState, sec: DockSection) {
    if ui_state.tool_panel_open && ui_state.active_section == sec {
        ui_state.tool_panel_open = false;
    } else {
        ui_state.active_section = sec;
        ui_state.tool_panel_open = true;
    }
}
