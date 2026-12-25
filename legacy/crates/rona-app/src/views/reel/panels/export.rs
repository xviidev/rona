use crate::components::button::{danger_button, full_width_button, ButtonSize};
use crate::components::icons::Icon;
use crate::components::input::{segmented_group, select_row, switch_row};
use crate::components::panel::{panel_content, panel_footer, panel_section};
use crate::state::{ReelActions, ReelUiState};
use crate::theme;
use egui::{CornerRadius, RichText, Sense, Vec2};
use rona_reel::{
    ExportEncoderPreference, ExportFormat, ExportFpsPreset, ExportQuality, ExportResolutionPreset,
    ReelWorkspace,
};

const FORMAT_OPTIONS: [ExportFormat; 4] = [
    ExportFormat::Mp4,
    ExportFormat::Mov,
    ExportFormat::WebM,
    ExportFormat::Gif,
];

const RESOLUTION_OPTIONS: [ExportResolutionPreset; 5] = [
    ExportResolutionPreset::Canvas,
    ExportResolutionPreset::P720,
    ExportResolutionPreset::P1080,
    ExportResolutionPreset::P1440,
    ExportResolutionPreset::P4K,
];

const FPS_OPTIONS: [(ExportFpsPreset, &str); 4] = [
    (ExportFpsPreset::Canvas, "Asli"),
    (ExportFpsPreset::Fps24, "24"),
    (ExportFpsPreset::Fps30, "30"),
    (ExportFpsPreset::Fps60, "60"),
];

const QUALITY_OPTIONS: [ExportQuality; 4] = [
    ExportQuality::Draft,
    ExportQuality::Medium,
    ExportQuality::High,
    ExportQuality::Ultra,
];

const AUDIO_BITRATE_OPTIONS: [u32; 3] = [128, 192, 320];

fn draw_slim_loading_bar(ui: &mut egui::Ui, width: f32, progress: f32) {
    let frac = progress.clamp(0.0, 1.0);
    let height = 4.0;
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width.max(120.0), height), Sense::hover());
    let painter = ui.painter();
    let radius = CornerRadius::same(2);

    painter.rect_filled(rect, radius, theme::BORDER);

    let fill_frac = if frac > 0.0 { frac.max(0.025) } else { 0.025 };
    let fill_rect = egui::Rect::from_min_size(
        rect.min,
        Vec2::new((rect.width() * fill_frac).min(rect.width()), rect.height()),
    );
    painter.rect_filled(fill_rect, radius, theme::PRIMARY);
}

/// Panel Ekspor Video terpadu di Panel Kanan (seragam dengan Forma, tanpa popup/modal).
pub fn show_panel(
    ui: &mut egui::Ui,
    ui_state: &mut ReelUiState,
    workspace: &ReelWorkspace,
    is_exporting: bool,
    actions: &mut ReelActions,
) {
    let canvas = workspace.root.canvas.clone().unwrap_or_default();
    let canvas_w = canvas.width.max(2);
    let canvas_h = canvas.height.max(2);
    let canvas_fps = canvas.fps.max(1);
    let duration = workspace.duration().max(0.0);

    let (out_w, out_h) = ui_state.export_settings.resolution.resolve(canvas_w, canvas_h);
    let out_fps = ui_state.export_settings.fps.resolve(canvas_fps);
    let est_mb = ui_state
        .export_settings
        .estimate_size_mb(duration, canvas_w, canvas_h);

    panel_footer(ui, "reel_export_panel_footer", |ui| {
        let w = ui.available_width();
        ui.label(
            RichText::new(format!(
                "{out_w}×{out_h} · {out_fps} FPS · {duration:.1} dtk · ~{est_mb:.1} MB"
            ))
            .size(10.5)
            .color(theme::MUTED_FOREGROUND),
        );
        if is_exporting {
            ui.add_space(6.0);
            let frac = ui_state.export_progress_pct.clamp(0.0, 1.0);
            let pct = (frac * 100.0).round() as u32;
            ui.horizontal(|ui| {
                let status = if ui_state.export_status.is_empty() {
                    "Mengekspor video..."
                } else {
                    ui_state.export_status.as_str()
                };
                ui.label(RichText::new(status).size(11.0).color(theme::FOREGROUND));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(
                        RichText::new(format!("{pct}%"))
                            .size(11.0)
                            .strong()
                            .color(theme::PRIMARY),
                    );
                });
            });
            ui.add_space(4.0);
            draw_slim_loading_bar(ui, w, frac);
            ui.ctx().request_repaint();
            ui.add_space(8.0);
            if danger_button(ui, "Batal Ekspor", ButtonSize::Medium).clicked() {
                actions.cancel_export = true;
            }
        } else {
            if !ui_state.export_status.is_empty() {
                ui.add_space(4.0);
                ui.label(
                    RichText::new(ui_state.export_status.as_str())
                        .size(10.5)
                        .color(theme::MUTED_FOREGROUND),
                );
            }
            ui.add_space(6.0);
            if full_width_button(ui, Some(Icon::Export), "Ekspor Video", true, w, 34.0).clicked() {
                actions.export_video = true;
            }
        }
    });

    panel_content(ui, "reel_export_panel_scroll", |ui, _avail_w| {
        ui.add_enabled_ui(!is_exporting, |ui| {
            panel_section(
                ui,
                "exp_sec_format",
                "Format & Encoder",
                true,
                |_| {},
                |ui| {
                    if let Some(sel) = segmented_group(
                        ui,
                        "Format",
                        &[
                            (None, "MP4", ui_state.export_settings.format == ExportFormat::Mp4),
                            (None, "MOV", ui_state.export_settings.format == ExportFormat::Mov),
                            (None, "WebM", ui_state.export_settings.format == ExportFormat::WebM),
                            (None, "GIF", ui_state.export_settings.format == ExportFormat::Gif),
                        ],
                    ) {
                        ui_state.export_settings.format = FORMAT_OPTIONS[sel];
                    }

                    match ui_state.export_settings.format {
                        ExportFormat::Mp4 | ExportFormat::Mov => {
                            let prefs = [
                                ExportEncoderPreference::AutoHardware,
                                ExportEncoderPreference::CpuLibx264,
                            ];
                            if let Some(sel) = segmented_group(
                                ui,
                                "Encoder",
                                &[
                                    (None, "Auto GPU", ui_state.export_settings.encoder == ExportEncoderPreference::AutoHardware),
                                    (None, "CPU", ui_state.export_settings.encoder == ExportEncoderPreference::CpuLibx264),
                                ],
                            ) {
                                ui_state.export_settings.encoder = prefs[sel];
                            }
                        }
                        ExportFormat::WebM => {
                            ui.label(
                                RichText::new("Codec: VP9 (video) + Opus (audio)")
                                    .size(10.5)
                                    .color(theme::SUBTLE_FOREGROUND),
                            );
                        }
                        ExportFormat::Gif => {
                            ui.label(
                                RichText::new("Animasi GIF palet adaptif (tanpa audio)")
                                    .size(10.5)
                                    .color(theme::SUBTLE_FOREGROUND),
                            );
                        }
                    }
                },
            );

            panel_section(
                ui,
                "exp_sec_res",
                "Resolusi & Frame Rate",
                true,
                |_| {},
                |ui| {
                    let cur_res = ui_state.export_settings.resolution;
                    let (cur_w, cur_h) = cur_res.resolve(canvas_w, canvas_h);
                    let selected_res_text = format!("{} ({}×{})", cur_res.label(), cur_w, cur_h);
                    select_row(
                        ui,
                        "export_resolution_preset",
                        "Resolusi",
                        &selected_res_text,
                        |ui| {
                            for preset in RESOLUTION_OPTIONS {
                                let (rw, rh) = preset.resolve(canvas_w, canvas_h);
                                let opt_label = format!("{} ({}×{})", preset.label(), rw, rh);
                                if ui.selectable_label(cur_res == preset, opt_label).clicked() {
                                    ui_state.export_settings.resolution = preset;
                                }
                            }
                        },
                    );

                    if let Some(sel) = segmented_group(
                        ui,
                        "FPS",
                        &[
                            (None, "Asli", ui_state.export_settings.fps == ExportFpsPreset::Canvas),
                            (None, "24", ui_state.export_settings.fps == ExportFpsPreset::Fps24),
                            (None, "30", ui_state.export_settings.fps == ExportFpsPreset::Fps30),
                            (None, "60", ui_state.export_settings.fps == ExportFpsPreset::Fps60),
                        ],
                    ) {
                        ui_state.export_settings.fps = FPS_OPTIONS[sel].0;
                    }
                },
            );

            panel_section(
                ui,
                "exp_sec_quality",
                "Kualitas & Audio",
                true,
                |_| {},
                |ui| {
                    if let Some(sel) = segmented_group(
                        ui,
                        "Kualitas",
                        &[
                            (None, "Draf", ui_state.export_settings.quality == ExportQuality::Draft),
                            (None, "Sedang", ui_state.export_settings.quality == ExportQuality::Medium),
                            (None, "Tinggi", ui_state.export_settings.quality == ExportQuality::High),
                            (None, "Ultra", ui_state.export_settings.quality == ExportQuality::Ultra),
                        ],
                    ) {
                        ui_state.export_settings.quality = QUALITY_OPTIONS[sel];
                    }

                    if ui_state.export_settings.format != ExportFormat::Gif {
                        switch_row(
                            ui,
                            "export_include_audio_sw",
                            "Sertakan Audio",
                            &mut ui_state.export_settings.include_audio,
                        );

                        if ui_state.export_settings.include_audio {
                            if let Some(sel) = segmented_group(
                                ui,
                                "Bitrate",
                                &[
                                    (None, "128k", ui_state.export_settings.audio_bitrate_kbps == 128),
                                    (None, "192k", ui_state.export_settings.audio_bitrate_kbps == 192),
                                    (None, "320k", ui_state.export_settings.audio_bitrate_kbps == 320),
                                ],
                            ) {
                                ui_state.export_settings.audio_bitrate_kbps =
                                    AUDIO_BITRATE_OPTIONS[sel];
                            }
                        }
                    }
                },
            );
        });
    });
}
