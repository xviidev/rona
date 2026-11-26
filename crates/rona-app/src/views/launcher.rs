use crate::components::card::{app_card, AppCardSpec};
use crate::components::icons::Icon;
use crate::state::ActiveTool;
use crate::theme;
use egui::{Margin, RichText};

const APPS: &[AppCardSpec<ActiveTool>] = &[
    AppCardSpec {
        id: ActiveTool::Forma,
        title: "Forma",
        description: "Banner & desain promosi",
        icon: Icon::Layers,
        surface: theme::FORMA_SURFACE,
        ink: theme::FORMA_INK,
    },
    AppCardSpec {
        id: ActiveTool::Spark,
        title: "Spark",
        description: "Prompt foto dan video AI",
        icon: Icon::Sparkles,
        surface: theme::SPARK_SURFACE,
        ink: theme::SPARK_INK,
    },
    AppCardSpec {
        id: ActiveTool::Reel,
        title: "Reel",
        description: "Video editor timeline native",
        icon: Icon::Clapperboard,
        surface: theme::REEL_SURFACE,
        ink: theme::REEL_INK,
    },
    AppCardSpec {
        id: ActiveTool::Still,
        title: "Still",
        description: "Ambil gambar presisi dari video",
        icon: Icon::Scan,
        surface: theme::STILL_SURFACE,
        ink: theme::STILL_INK,
    },
    AppCardSpec {
        id: ActiveTool::Relay,
        title: "Relay",
        description: "Kirim teks antarperangkat",
        icon: Icon::ArrowLeftRight,
        surface: theme::RELAY_SURFACE,
        ink: theme::RELAY_INK,
    },
];

pub fn show(ui: &mut egui::Ui, is_mobile: bool) -> Option<ActiveTool> {
    let mut selected = None;
    let pad_x = if is_mobile { 20 } else { 36 };

    egui::ScrollArea::vertical().show(ui, |ui| {
        egui::Frame::NONE
            .inner_margin(Margin {
                left: pad_x,
                right: pad_x,
                top: 32,
                bottom: 36,
            })
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 8.0;
                ui.label(
                    RichText::new("Evetry Rona")
                        .size(if is_mobile { 24.0 } else { 28.0 })
                        .strong()
                        .color(theme::FOREGROUND),
                );
                ui.label(
                    RichText::new(
                        "Ruang kerja aplikasi kreatif native berbasis Rust, egui, dan GPU acceleration.",
                    )
                    .size(13.0)
                    .color(theme::MUTED_FOREGROUND),
                );

                ui.add_space(24.0);

                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new("Aplikasi")
                            .size(14.0)
                            .strong()
                            .color(theme::FOREGROUND),
                    );
                    ui.label(
                        RichText::new("5")
                            .size(12.0)
                            .color(theme::SUBTLE_FOREGROUND),
                    );
                });

                ui.add_space(10.0);

                let avail_w = ui.available_width();
                let cols = if !is_mobile && avail_w >= 620.0 { 2 } else { 1 };
                let gap = 20.0;
                let card_w = ((avail_w - gap * (cols as f32 - 1.0)) / cols as f32).max(220.0);

                for row in APPS.chunks(cols) {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = gap;
                        for app in row {
                            if app_card(ui, app, card_w) {
                                selected = Some(app.id);
                            }
                        }
                    });
                    ui.add_space(12.0);
                }
            });
    });

    selected
}
