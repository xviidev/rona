use crate::components::button::{icon_text_button, ButtonSize};
use crate::components::header::editor_header;
use crate::components::icons::Icon;
use crate::state::ReelActions;
use crate::theme;
use egui::RichText;

pub fn show(
    ctx: &egui::Context,
    status_text: &str,
    export_status: &str,
    is_exporting: bool,
    actions: &mut ReelActions,
) {
    editor_header(
        ctx,
        "reel_header",
        "Reel",
        Some("1080×1920 30 fps"),
        &mut actions.go_home,
        |_| {},
        |ui| {
            ui.add_enabled_ui(!is_exporting, |ui| {
                let label = if is_exporting {
                    "Mengekspor..."
                } else {
                    "Ekspor"
                };
                if icon_text_button(ui, Icon::Video, label, true, ButtonSize::Medium).clicked() {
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
        },
    );
}
