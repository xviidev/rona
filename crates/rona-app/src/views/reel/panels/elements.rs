use crate::components::button::{full_width_button, icon_button, IconButtonSize};
use crate::components::card::list_row_card;
use crate::components::icons::Icon;
use crate::components::panel::{empty_state, panel_content, panel_header};
use crate::state::{ReelActions, ReelUiState};
use crate::theme;
use rona_core::RonaTarget;

pub fn show(ui: &mut egui::Ui, ui_state: &ReelUiState, actions: &mut ReelActions) {
    panel_header(ui, |ui| {
        ui.horizontal(|ui| {
            let btn_w = (ui.available_width() - 40.0).max(100.0);
            if full_width_button(ui, Some(Icon::Upload), "Impor .rona", true, btn_w, 32.0).clicked()
            {
                actions.import_element_rnef = true;
            }

            if icon_button(
                ui,
                Icon::Repeat,
                false,
                IconButtonSize::Medium,
                "Muat ulang folder elemen",
            )
            .clicked()
            {
                actions.refresh_elements = true;
            }
        });
    });

    panel_content(ui, "elements_list_scroll", |ui, avail_w| {
        let reel_elements: Vec<_> = ui_state
            .elements
            .iter()
            .filter(|el| el.manifest.supports_target(RonaTarget::Reel))
            .collect();
        if reel_elements.is_empty() {
            empty_state(
                ui,
                avail_w,
                "Belum Ada Elemen",
                Some("Belum ada file .rona untuk Reel di folder elemen."),
            );
            return;
        }

        ui.spacing_mut().item_spacing.y = 6.0;
        let row_w = (avail_w - 4.0).max(160.0);
        for el in reel_elements {
            let m = &el.manifest;
            let (cat_label, tint, surface) = match m.category.to_ascii_lowercase().as_str() {
                "logo" => ("Logo", theme::REEL_INK, theme::REEL_SURFACE),
                "text" | "teks" => ("Teks", theme::FORMA_INK, theme::FORMA_SURFACE),
                "effect" | "efek" => ("Efek", theme::SPARK_INK, theme::SPARK_SURFACE),
                "audio" => ("Audio", theme::STILL_INK, theme::STILL_SURFACE),
                _ => ("Elemen", theme::RELAY_INK, theme::RELAY_SURFACE),
            };
            let dur = m.duration.unwrap_or(3.0);
            let meta = format!("{} · {:.1} dtk · .rona", cat_label, dur);

            if list_row_card(
                ui,
                row_w,
                60.0,
                Icon::Sparkles,
                tint,
                surface,
                &m.name,
                &meta,
                Some(Icon::Plus),
                Some(&m.description),
            ) {
                actions.add_element_id = Some(m.id);
            }
        }
    });
}
