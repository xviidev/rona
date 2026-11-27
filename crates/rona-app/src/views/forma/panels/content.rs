use crate::components::color_picker::color_picker_field;
use crate::components::panel::panel_title;
use crate::state::FormaActions;
use crate::theme;
use crate::views::forma::panels::section_card;
use egui::{RichText, Stroke, Vec2};
use rona_forma::{page_spec, FormaWorkspace, CANVAS_PRESETS};

pub fn show(
    ui: &mut egui::Ui,
    avail_w: f32,
    workspace: &FormaWorkspace,
    actions: &mut FormaActions,
) {
    let Some(page) = workspace.active_page() else {
        return;
    };
    let (pw, ph, bg_hex) = page_spec(page);

    section_card(ui, avail_w, |ui| {
        panel_title(ui, "Pengaturan Halaman");
        if let Some(picked_bg) = color_picker_field(ui, "forma_page_bg", "Warna Latar", bg_hex) {
            actions.set_page_spec = Some((pw, ph, picked_bg));
        }

        ui.add_space(4.0);
        ui.label(
            RichText::new("Preset Ukuran Kanvas")
                .size(11.5)
                .color(theme::MUTED_FOREGROUND),
        );
        for &(label, w, h) in CANVAS_PRESETS {
            let active = w == pw && h == ph;
            if ui
                .add(
                    egui::Button::new(RichText::new(label).size(11.5).color(if active {
                        theme::FORMA_INK
                    } else {
                        theme::FOREGROUND
                    }))
                    .fill(if active {
                        theme::FORMA_SURFACE
                    } else {
                        theme::INPUT
                    })
                    .stroke(Stroke::new(
                        1.0,
                        if active {
                            theme::FORMA_INK
                        } else {
                            theme::BORDER
                        },
                    ))
                    .min_size(Vec2::new(avail_w - 28.0, 28.0)),
                )
                .clicked()
            {
                actions.set_page_spec = Some((w, h, bg_hex.to_string()));
            }
        }
    });
}
