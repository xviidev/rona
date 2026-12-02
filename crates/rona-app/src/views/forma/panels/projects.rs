use crate::components::button::full_width_button;
use crate::components::icons::Icon;
use crate::components::panel::section_card;
use crate::state::FormaActions;
use crate::theme;
use egui::RichText;
use rona_forma::FormaWorkspace;

pub fn show(
    ui: &mut egui::Ui,
    avail_w: f32,
    workspace: &FormaWorkspace,
    actions: &mut FormaActions,
) {
    section_card(ui, avail_w, |ui| {
        ui.label(
            RichText::new(&workspace.root.name)
                .size(12.5)
                .strong()
                .color(theme::FOREGROUND),
        );
        ui.label(
            RichText::new(format!("{} halaman dalam proyek", workspace.pages().len()))
                .size(11.5)
                .color(theme::MUTED_FOREGROUND),
        );
        let btn_w = avail_w - 28.0;
        if full_width_button(ui, Some(Icon::Folder), "Simpan Proyek (.rona)", false, btn_w, 32.0)
            .clicked()
        {
            actions.save_rona = true;
        }
        if full_width_button(ui, Some(Icon::Upload), "Buka Proyek (.rona)", false, btn_w, 32.0)
            .clicked()
        {
            actions.open_rona = true;
        }
        if full_width_button(
            ui,
            Some(Icon::Upload),
            "Ekspor Halaman ke PNG",
            true,
            btn_w,
            32.0,
        )
        .clicked()
        {
            actions.export_png = true;
        }
        if full_width_button(ui, Some(Icon::Plus), "Buat Proyek Baru", false, btn_w, 30.0)
            .clicked()
        {
            actions.new_project = true;
        }
    });
}
