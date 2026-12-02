use crate::components::button::{full_width_button, icon_text_button, ButtonSize};
use crate::components::card::list_row_card;
use crate::components::icons::Icon;
use crate::components::panel::{empty_state, panel_content, panel_header, panel_title};
use crate::state::ReelActions;
use crate::theme;
use egui::Vec2;
use rona_core::{default_rona_dir, scan_rona_dir, RonaTarget};

pub fn show(ui: &mut egui::Ui, actions: &mut ReelActions) {
    panel_header(ui, |ui| {
        ui.spacing_mut().item_spacing.y = 8.0;

        if full_width_button(
            ui,
            Some(Icon::Folder),
            "Simpan Proyek (.rona)",
            true,
            ui.available_width(),
            34.0,
        )
        .clicked()
        {
            actions.save_project_rona = true;
        }

        ui.columns(2, |cols| {
            let col_w = cols[0].available_width();
            if cols[0]
                .add_sized(Vec2::new(col_w, 28.0), |ui: &mut egui::Ui| {
                    icon_text_button(ui, Icon::Upload, "Buka .rona", false, ButtonSize::Small)
                })
                .clicked()
            {
                if let Some(path) = rfd::FileDialog::new()
                    .set_title("Buka Proyek Rona (.rona)")
                    .add_filter("Rona Project", &["rona"])
                    .pick_file()
                {
                    actions.open_project_rona = Some(path);
                }
            }

            let col_w1 = cols[1].available_width();
            if cols[1]
                .add_sized(Vec2::new(col_w1, 28.0), |ui: &mut egui::Ui| {
                    icon_text_button(ui, Icon::Plus, "Proyek Baru", false, ButtonSize::Small)
                })
                .clicked()
            {
                actions.new_project = true;
            }
        });
    });

    panel_content(ui, "projects_panel_scroll", |ui, avail_w| {
        panel_title(ui, "Pustaka .rona (Documents/Rona/Library)");
        let lib_dir = default_rona_dir();
        let items: Vec<_> = scan_rona_dir(&lib_dir)
            .into_iter()
            .filter(|(_, m)| m.supports_target(RonaTarget::Reel))
            .collect();
        if items.is_empty() {
            empty_state(
                ui,
                avail_w,
                "Pustaka Kosong",
                Some("Belum ada proyek .rona tersimpan di Library."),
            );
            return;
        }

        ui.spacing_mut().item_spacing.y = 6.0;
        let row_w = (avail_w - 4.0).max(160.0);
        for (path, manifest) in items {
            let meta = format!(
                "{}×{} · {}fps",
                manifest.canvas.width, manifest.canvas.height, manifest.canvas.fps
            );
            if list_row_card(
                ui,
                row_w,
                50.0,
                Icon::Folder,
                theme::REEL_INK,
                theme::REEL_SURFACE,
                &manifest.name,
                &meta,
                None,
                Some("Klik untuk membuka proyek ini"),
            ) {
                actions.open_project_rona = Some(path);
            }
        }
    });
}
