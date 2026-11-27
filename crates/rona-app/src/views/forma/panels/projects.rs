use crate::state::FormaActions;
use crate::theme;
use crate::views::forma::panels::section_card;
use egui::{CornerRadius, RichText, Stroke, Vec2};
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
        if ui
            .add(
                egui::Button::new(
                    RichText::new("Simpan Proyek (.rnf)")
                        .size(12.0)
                        .color(theme::FOREGROUND),
                )
                .fill(theme::INPUT)
                .stroke(Stroke::new(1.0, theme::BORDER))
                .corner_radius(CornerRadius::same(theme::RADIUS_SM))
                .min_size(Vec2::new(avail_w - 28.0, 32.0)),
            )
            .clicked()
        {
            actions.save_rnf = true;
        }
        if ui
            .add(
                egui::Button::new(
                    RichText::new("Buka Proyek (.rnf)")
                        .size(12.0)
                        .color(theme::FOREGROUND),
                )
                .fill(theme::INPUT)
                .stroke(Stroke::new(1.0, theme::BORDER))
                .corner_radius(CornerRadius::same(theme::RADIUS_SM))
                .min_size(Vec2::new(avail_w - 28.0, 32.0)),
            )
            .clicked()
        {
            actions.open_rnf = true;
        }
        if ui
            .add(
                egui::Button::new(
                    RichText::new("Ekspor Halaman ke PNG")
                        .size(12.0)
                        .strong()
                        .color(theme::PRIMARY_FOREGROUND),
                )
                .fill(theme::PRIMARY)
                .corner_radius(CornerRadius::same(theme::RADIUS_SM))
                .min_size(Vec2::new(avail_w - 28.0, 32.0)),
            )
            .clicked()
        {
            actions.export_png = true;
        }
        if ui
            .add(
                egui::Button::new(
                    RichText::new("Buat Proyek Baru")
                        .size(12.0)
                        .color(theme::MUTED_FOREGROUND),
                )
                .fill(theme::INPUT)
                .stroke(Stroke::new(1.0, theme::BORDER))
                .corner_radius(CornerRadius::same(theme::RADIUS_SM))
                .min_size(Vec2::new(avail_w - 28.0, 30.0)),
            )
            .clicked()
        {
            actions.new_project = true;
        }
    });
}
