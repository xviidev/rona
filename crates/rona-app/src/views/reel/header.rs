use crate::components::button::{icon_text_button, ButtonSize};
use crate::components::icons::Icon;
use crate::state::ReelActions;
use crate::theme;
use egui::{CornerRadius, Margin, RichText, Stroke};

pub fn show(
    ctx: &egui::Context,
    status_text: &str,
    export_status: &str,
    is_exporting: bool,
    actions: &mut ReelActions,
) {
    let resp = egui::TopBottomPanel::top("reel_header")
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
                    actions.go_home = true;
                }

                ui.add_space(8.0);
                ui.label(
                    RichText::new("Reel")
                        .size(14.0)
                        .strong()
                        .color(theme::FOREGROUND),
                );
                egui::Frame::NONE
                    .fill(theme::CARD)
                    .stroke(Stroke::new(1.0, theme::BORDER))
                    .corner_radius(CornerRadius::same(theme::RADIUS_SM))
                    .inner_margin(Margin::symmetric(8, 3))
                    .show(ui, |ui| {
                        ui.label(
                            RichText::new("1080×1920 30 fps")
                                .size(11.0)
                                .color(theme::MUTED_FOREGROUND),
                        );
                    });

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.add_enabled_ui(!is_exporting, |ui| {
                        let label = if is_exporting {
                            "Mengekspor..."
                        } else {
                            "Ekspor"
                        };
                        if icon_text_button(ui, Icon::Video, label, true, ButtonSize::Medium)
                            .clicked()
                        {
                            actions.export_video = true;
                        }
                    });

                    let info = if !export_status.is_empty() {
                        export_status
                    } else {
                        status_text
                    };
                    if !info.is_empty() {
                        ui.add_space(8.0);
                        ui.label(
                            RichText::new(info)
                                .size(12.0)
                                .color(theme::MUTED_FOREGROUND),
                        );
                    }
                });
            });
        });
    theme::draw_panel_border(ctx, &resp.response, theme::EdgeSide::Bottom);
}
