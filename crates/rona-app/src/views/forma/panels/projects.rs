use crate::components::button::full_width_button;
use crate::components::icons::Icon;
use crate::components::input::labeled_row;
use crate::components::panel::{panel_content, panel_footer, panel_section};
use crate::state::FormaActions;
use crate::theme;
use egui::RichText;
use rona_forma::FormaWorkspace;

pub fn show(ui: &mut egui::Ui, workspace: &FormaWorkspace, actions: &mut FormaActions) {
    panel_footer(ui, "forma_projects_footer", |ui| {
        let w = ui.available_width();
        if full_width_button(ui, Some(Icon::Plus), "Buat Proyek Baru", true, w, 32.0).clicked() {
            actions.new_project = true;
        }
    });

    panel_content(ui, "forma_projects_scroll", |ui, avail_w| {
        panel_section(
            ui,
            "forma_proj_info",
            "Proyek Aktif",
            true,
            |_| {},
            |ui| {
                labeled_row(ui, "Nama", |ui| {
                    ui.label(
                        RichText::new(&workspace.root.name)
                            .size(12.0)
                            .strong()
                            .color(theme::FOREGROUND),
                    );
                });
                labeled_row(ui, "Jumlah Halaman", |ui| {
                    ui.label(
                        RichText::new(format!("{} halaman", workspace.pages().len()))
                            .size(11.5)
                            .color(theme::MUTED_FOREGROUND),
                    );
                });
            },
        );

        panel_section(
            ui,
            "forma_proj_files",
            "Berkas Proyek (.rona)",
            true,
            |_| {},
            |ui| {
                if full_width_button(
                    ui,
                    Some(Icon::Download),
                    "Simpan Proyek (.rona)",
                    false,
                    avail_w,
                    32.0,
                )
                .clicked()
                {
                    actions.save_rona = true;
                }
                if full_width_button(
                    ui,
                    Some(Icon::Folder),
                    "Buka Proyek (.rona)",
                    false,
                    avail_w,
                    32.0,
                )
                .clicked()
                {
                    actions.open_rona = true;
                }
            },
        );
    });
}
