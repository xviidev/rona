use crate::components::dock::{dock, dock_button, DockOrientation};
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
        label: "Desain",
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
];

pub fn show(ctx: &egui::Context, is_mobile: bool, ui_state: &mut FormaUiState) {
    let orientation = if is_mobile {
        DockOrientation::Horizontal
    } else {
        DockOrientation::Vertical
    };

    dock(ctx, "forma_dock", orientation, SECTIONS.len(), |ui| {
        for sec in SECTIONS {
            let active = ui_state.panel_open && ui_state.active_section == sec.id;
            if dock_button(ui, sec.icon, sec.label, active, orientation) {
                if ui_state.panel_open && ui_state.active_section == sec.id {
                    ui_state.panel_open = false;
                } else {
                    ui_state.active_section = sec.id;
                    ui_state.panel_open = true;
                }
            }
        }
    });
}
