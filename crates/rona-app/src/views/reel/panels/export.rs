use crate::components::button::{pill_toggle, primary_button, ButtonSize};
use crate::components::panel::{panel_content, panel_title, section_card};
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
    (ExportFpsPreset::Canvas, "Kanvas"),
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

    panel_content(ui, "export_panel_scroll", |ui, avail_w| {
        ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Wrap);

        // Card 1: Format & Encoder
        section_card(ui, avail_w, |ui| {
            panel_title(ui, "Format & Encoder");
            ui.label(
                RichText::new("Format Berkas")
                    .size(11.0)
                    .color(theme::MUTED_FOREGROUND),
            );
            ui.columns(4, |cols| {
                for (i, fmt) in FORMAT_OPTIONS.iter().enumerate() {
                    if pill_toggle(
                        &mut cols[i],
                        fmt.label(),
                        ui_state.export_settings.format == *fmt,
                    ) {
                        ui_state.export_settings.format = *fmt;
                    }
                }
            });

            match ui_state.export_settings.format {
                ExportFormat::Mp4 | ExportFormat::Mov => {
                    ui.label(
                        RichText::new("Encoder")
                            .size(11.0)
                            .color(theme::MUTED_FOREGROUND),
                    );
                    ui.columns(2, |cols| {
                        let prefs = [
                            ExportEncoderPreference::AutoHardware,
                            ExportEncoderPreference::CpuLibx264,
                        ];
                        for (i, pref) in prefs.iter().enumerate() {
                            if pill_toggle(
                                &mut cols[i],
                                pref.label(),
                                ui_state.export_settings.encoder == *pref,
                            ) {
                                ui_state.export_settings.encoder = *pref;
                            }
                        }
                    });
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

        // Card 2: Resolusi & Frame Rate
        section_card(ui, avail_w, |ui| {
            panel_title(ui, "Resolusi & Frame Rate");
            ui.label(
                RichText::new("Resolusi Output")
                    .size(11.0)
                    .color(theme::MUTED_FOREGROUND),
            );
            let cur_res = ui_state.export_settings.resolution;
            let (cur_w, cur_h) = cur_res.resolve(canvas_w, canvas_h);
            let selected_res_text = format!("{} ({}×{})", cur_res.label(), cur_w, cur_h);
            egui::ComboBox::from_id_salt("export_resolution_preset")
                .width((avail_w - 28.0).max(120.0))
                .selected_text(selected_res_text)
                .show_ui(ui, |ui| {
                    for preset in RESOLUTION_OPTIONS {
                        let (rw, rh) = preset.resolve(canvas_w, canvas_h);
                        let opt_label = format!("{} ({}×{})", preset.label(), rw, rh);
                        if ui.selectable_label(cur_res == preset, opt_label).clicked() {
                            ui_state.export_settings.resolution = preset;
                        }
                    }
                });

            ui.label(
                RichText::new("Frame Rate (FPS)")
                    .size(11.0)
                    .color(theme::MUTED_FOREGROUND),
            );
            ui.columns(4, |cols| {
                for (i, (preset, short_label)) in FPS_OPTIONS.iter().enumerate() {
                    if pill_toggle(
                        &mut cols[i],
                        short_label,
                        ui_state.export_settings.fps == *preset,
                    ) {
                        ui_state.export_settings.fps = *preset;
                    }
                }
            });
        });

        // Card 3: Kualitas & Audio
        section_card(ui, avail_w, |ui| {
            panel_title(ui, "Kualitas & Audio");
            ui.label(
                RichText::new("Kualitas Video")
                    .size(11.0)
                    .color(theme::MUTED_FOREGROUND),
            );
            ui.columns(4, |cols| {
                for (i, quality) in QUALITY_OPTIONS.iter().enumerate() {
                    if pill_toggle(
                        &mut cols[i],
                        quality.label(),
                        ui_state.export_settings.quality == *quality,
                    ) {
                        ui_state.export_settings.quality = *quality;
                    }
                }
            });

            if ui_state.export_settings.format != ExportFormat::Gif {
                ui.checkbox(&mut ui_state.export_settings.include_audio, "Sertakan Audio");

                if ui_state.export_settings.include_audio {
                    ui.label(
                        RichText::new("Bitrate Audio")
                            .size(11.0)
                            .color(theme::MUTED_FOREGROUND),
                    );
                    ui.columns(3, |cols| {
                        for (i, bitrate) in AUDIO_BITRATE_OPTIONS.iter().enumerate() {
                            if pill_toggle(
                                &mut cols[i],
                                &format!("{bitrate}k"),
                                ui_state.export_settings.audio_bitrate_kbps == *bitrate,
                            ) {
                                ui_state.export_settings.audio_bitrate_kbps = *bitrate;
                            }
                        }
                    });
                }
            }
        });

        // Card 4: Ringkasan & Ekspor
        section_card(ui, avail_w, |ui| {
            panel_title(ui, "Ringkasan & Ekspor");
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
