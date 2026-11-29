use crate::components::button::{icon_text_button, ButtonSize};
use crate::components::icons::Icon;
use crate::theme;
use egui::{CornerRadius, Margin, RichText, Stroke};

/// Header commandbar standar di bagian atas editor (`Reel`, `Forma`, dll.).
/// Menampilkan tombol Beranda, judul aplikasi, badge spesifikasi kanvas,
/// serta slot opsional di kiri (setelah badge) dan di kanan (rata kanan).
pub fn editor_header(
    ctx: &egui::Context,
    id: &'static str,
    title: &str,
    badge_text: Option<&str>,
    go_home: &mut bool,
    add_left: impl FnOnce(&mut egui::Ui),
    add_right: impl FnOnce(&mut egui::Ui),
) {
    let resp = egui::TopBottomPanel::top(id)
        .exact_height(52.0)
        .show_separator_line(false)
        .frame(
            egui::Frame::NONE
                .fill(theme::SIDEBAR)
                .inner_margin(Margin::symmetric(16, 8)),
        )
        .show(ctx, |ui| {
            ui.horizontal_centered(|ui| {
                if icon_text_button(ui, Icon::ArrowLeft, "Beranda", false, ButtonSize::Medium)
                    .clicked()
                {
                    *go_home = true;
                }

                ui.add_space(8.0);
                ui.label(
                    RichText::new(title)
                        .size(14.0)
                        .strong()
                        .color(theme::FOREGROUND),
                );

                if let Some(badge) = badge_text {
                    egui::Frame::NONE
                        .fill(theme::CARD)
                        .stroke(Stroke::new(1.0, theme::BORDER))
                        .corner_radius(CornerRadius::same(theme::RADIUS_SM))
                        .inner_margin(Margin::symmetric(8, 3))
                        .show(ui, |ui| {
                            ui.label(
                                RichText::new(badge)
                                    .size(11.0)
                                    .color(theme::MUTED_FOREGROUND),
                            );
                        });
                }

                add_left(ui);

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    add_right(ui);
                });
            });
        });
    theme::draw_panel_border(ctx, &resp.response, theme::EdgeSide::Bottom);
}
