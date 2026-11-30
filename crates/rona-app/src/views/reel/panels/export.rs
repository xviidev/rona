use crate::components::button::{primary_button, ButtonSize};
use crate::components::input::{segmented_group, select_row, switch_row};
use crate::components::panel::{panel_content, panel_section};
use crate::state::{ReelActions, ReelUiState};
use crate::theme;
use egui::RichText;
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

pub fn show(
    ui: &mut egui::Ui,
    ui_state: &mut ReelUiState,
    workspace: &ReelWorkspace,
    actions: &mut ReelActions,
) {
    let canvas = workspace.root.canvas.clone().unwrap_or_default();
    let canvas_w = canvas.width.max(2);
    let canvas_h = canvas.height.max(2);
    let canvas_fps = canvas.fps.max(1);
    let duration = workspace.duration().max(0.0);

    panel_content(ui, "export_panel_scroll", |ui, _avail_w| {
        ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Wrap);

        // 1. Format & Encoder
        panel_section(ui, "exp_sec_format", "Format & Encoder", true, |_| {}, |ui| {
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
        });

        // 2. Resolusi & Frame Rate
        panel_section(ui, "exp_sec_res", "Resolusi & Frame Rate", true, |_| {}, |ui| {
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
        });

        // 3. Kualitas & Audio
        panel_section(ui, "exp_sec_quality", "Kualitas & Audio", true, |_| {}, |ui| {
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
                        ui_state.export_settings.audio_bitrate_kbps = AUDIO_BITRATE_OPTIONS[sel];
                    }
                }
            }
        });

        // 4. Ringkasan & Ekspor
        panel_section(ui, "exp_sec_summary", "Ringkasan & Ekspor", true, |_| {}, |ui| {
            let (out_w, out_h) = ui_state.export_settings.resolution.resolve(canvas_w, canvas_h);
            let out_fps = ui_state.export_settings.fps.resolve(canvas_fps);
            let est_mb = ui_state
                .export_settings
                .estimate_size_mb(duration, canvas_w, canvas_h);

            ui.label(
                RichText::new(format!(
                    "{out_w}×{out_h} · {out_fps} FPS · {duration:.1} dtk · ~{est_mb:.1} MB"
                ))
                .size(11.0)
                .color(theme::FOREGROUND),
            );
            ui.label(
                RichText::new(format!(
                    "Format: {} (.{}) · Kualitas: {}",
                    ui_state.export_settings.format.label(),
                    ui_state.export_settings.format.extension(),
                    ui_state.export_settings.quality.label(),
                ))
                .size(10.5)
                .color(theme::SUBTLE_FOREGROUND),
            );

            if ui_state.export_in_progress {
                let frac = (ui_state.export_progress_pct / 100.0).clamp(0.0, 1.0);
                ui.add(
                    egui::ProgressBar::new(frac)
                        .show_percentage()
                        .animate(true),
                );
            }

            if !ui_state.export_status.is_empty() {
                ui.label(
                    RichText::new(ui_state.export_status.as_str())
                        .size(10.5)
                        .color(theme::MUTED_FOREGROUND),
                );
            }

            ui.add_enabled_ui(!ui_state.export_in_progress, |ui| {
                let btn_label = if ui_state.export_in_progress {
                    "Mengekspor..."
                } else {
                    "Ekspor Video"
                };
                if primary_button(ui, btn_label, ButtonSize::Medium).clicked() {
                    actions.export_video = true;
                }
            });
        });
    });
}
