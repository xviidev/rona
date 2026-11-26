use crate::theme;
use egui::{Color32, CornerRadius, Margin, RichText, Stroke};

pub fn show_canvas_placeholder(
    ui: &mut egui::Ui,
    title: &str,
    headline: &str,
    subtitle: &str,
    accent: Color32,
) {
    egui::Frame::NONE
        .inner_margin(Margin::same(24))
        .show(ui, |ui| {
            ui.label(
                RichText::new(title)
                    .size(20.0)
                    .strong()
                    .color(theme::FOREGROUND),
            );
            ui.add_space(14.0);

            let avail = ui.available_size();
            let box_h = (avail.y - 24.0).clamp(240.0, 480.0);

            egui::Frame::NONE
                .fill(theme::SIDEBAR)
                .stroke(Stroke::new(1.0, theme::BORDER))
                .corner_radius(CornerRadius::same(theme::RADIUS_LG))
                .inner_margin(Margin::same(24))
                .show(ui, |ui| {
                    ui.set_min_size(egui::vec2(ui.available_width(), box_h - 48.0));
                    ui.centered_and_justified(|ui| {
                        ui.vertical_centered(|ui| {
                            ui.add_space((box_h - 120.0).max(20.0) * 0.4);
                            ui.label(RichText::new(headline).size(15.0).strong().color(accent));
                            ui.add_space(6.0);
                            ui.label(
                                RichText::new(subtitle)
                                    .size(12.5)
                                    .color(theme::SUBTLE_FOREGROUND),
                            );
                        });
                    });
                });
        });
}
