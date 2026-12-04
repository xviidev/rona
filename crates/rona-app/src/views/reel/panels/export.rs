use crate::components::button::{
    danger_button, icon_button, primary_button, secondary_button, ButtonSize,
};
use crate::components::icons::Icon;
use crate::components::input::{segmented_group, select_row, switch_row};
use crate::components::panel::panel_section;
use crate::state::{ReelActions, ReelUiState};
use crate::theme;
use egui::{Align2, Color32, CornerRadius, Margin, Order, RichText, Sense, Stroke, Vec2};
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

fn draw_modal_divider(ui: &mut egui::Ui, width: f32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, 1.0), Sense::hover());
    ui.painter().rect_filled(rect, 0.0, theme::BORDER);
}

/// Menggambar bar loading tipis (4px) tanpa efek berputar / spinner.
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

/// Menampilkan dialog / modal Ekspor Video di tengah layar dengan tinggi maksimal terjaga,
/// body yang dapat digulir rapi, bar loading tipis tanpa spinner, serta tombol footer berukuran besar.
pub fn show_modal(
    ctx: &egui::Context,
    ui_state: &mut ReelUiState,
    workspace: &ReelWorkspace,
    is_exporting: bool,
    actions: &mut ReelActions,
) {
    if !ui_state.export_modal_open {
        return;
    }

    if !is_exporting && ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        ui_state.export_modal_open = false;
        return;
    }

    let screen = ctx.content_rect();

    // Backdrop semi-transparan yang memblokir klik di belakang modal
    egui::Area::new(egui::Id::unique("reel_export_modal_backdrop"))
        .order(Order::Foreground)
        .fixed_pos(screen.min)
        .show(ctx, |ui| {
            let (rect, resp) = ui.allocate_exact_size(screen.size(), Sense::click());
            ui.painter()
                .rect_filled(rect, 0.0, Color32::from_black_alpha(155));
            if resp.clicked() && !is_exporting {
                ui_state.export_modal_open = false;
            }
        });

    let canvas = workspace.root.canvas.clone().unwrap_or_default();
    let canvas_w = canvas.width.max(2);
    let canvas_h = canvas.height.max(2);
    let canvas_fps = canvas.fps.max(1);
    let duration = workspace.duration().max(0.0);

    let modal_w = (screen.width() - 48.0).clamp(380.0, 460.0);
    let modal_max_h = (screen.height() - 80.0).clamp(320.0, 560.0);
    let chrome_h = if is_exporting { 210.0 } else { 172.0 };
    let scroll_max_h = (modal_max_h - chrome_h).max(140.0);
    let mut should_close = false;

    egui::Area::new(egui::Id::unique("reel_export_modal_card"))
        .order(Order::Foreground)
        .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
        .show(ctx, |ui| {
            egui::Frame::NONE
                .fill(theme::SIDEBAR)
                .stroke(Stroke::new(1.0, theme::BORDER))
                .corner_radius(CornerRadius::same(12))
                .shadow(egui::Shadow {
                    offset: [0, 12],
                    blur: 32,
                    spread: 2,
                    color: Color32::from_black_alpha(140),
                })
                .inner_margin(Margin::same(18))
                .show(ui, |ui| {
                    ui.set_min_width(modal_w);
                    ui.set_max_width(modal_w);
                    ui.set_max_height(modal_max_h);
                    ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Wrap);

                    // Header modal
                    ui.allocate_ui_with_layout(
                        Vec2::new(modal_w, 28.0),
                        egui::Layout::left_to_right(egui::Align::Center),
                        |ui| {
                            ui.label(
                                RichText::new("Ekspor Video")
                                    .size(15.0)
                                    .strong()
                                    .color(theme::FOREGROUND),
                            );
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                ui.add_enabled_ui(!is_exporting, |ui| {
                                    if icon_button(
                                        ui,
                                        Icon::Close,
                                        false,
                                        ButtonSize::Small,
                                        "Tutup",
                                    )
                                    .clicked()
                                    {
                                        should_close = true;
                                    }
                                });
                            });
                        },
                    );

                    ui.add_space(10.0);
                    draw_modal_divider(ui, modal_w);
                    ui.add_space(8.0);

                    // Body opsi ekspor (dibatasi tinggi maksimal agar dialog tidak meluber)
                    egui::ScrollArea::vertical()
                        .id_salt("export_modal_scroll")
                        .max_height(scroll_max_h)
                        .auto_shrink([false, true])
                        .show(ui, |ui| {
                            ui.set_min_width(modal_w - 6.0);
                            ui.set_max_width(modal_w - 6.0);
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
                                        let selected_res_text =
                                            format!("{} ({}×{})", cur_res.label(), cur_w, cur_h);
                                        select_row(
                                            ui,
                                            "export_resolution_preset",
                                            "Resolusi",
                                            &selected_res_text,
                                            |ui| {
                                                for preset in RESOLUTION_OPTIONS {
                                                    let (rw, rh) = preset.resolve(canvas_w, canvas_h);
                                                    let opt_label =
                                                        format!("{} ({}×{})", preset.label(), rw, rh);
                                                    if ui
                                                        .selectable_label(cur_res == preset, opt_label)
                                                        .clicked()
                                                    {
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

                    ui.add_space(8.0);
                    draw_modal_divider(ui, modal_w);
                    ui.add_space(10.0);

                    // Ringkasan keluaran
                    let (out_w, out_h) = ui_state.export_settings.resolution.resolve(canvas_w, canvas_h);
                    let out_fps = ui_state.export_settings.fps.resolve(canvas_fps);
                    let est_mb = ui_state
                        .export_settings
                        .estimate_size_mb(duration, canvas_w, canvas_h);
                    ui.label(
                        RichText::new(format!(
                            "{out_w}×{out_h} · {out_fps} FPS · {duration:.1} dtk · ~{est_mb:.1} MB · {} ({})",
                            ui_state.export_settings.format.label(),
                            ui_state.export_settings.quality.label(),
                        ))
                        .size(11.0)
                        .color(theme::MUTED_FOREGROUND),
                    );

                    // Efek loading tipis (tanpa efek berputar) saat ekspor berjalan
                    if is_exporting {
                        ui.add_space(10.0);
                        let frac = ui_state.export_progress_pct.clamp(0.0, 1.0);
                        let pct = (frac * 100.0).round() as u32;
                        ui.allocate_ui_with_layout(
                            Vec2::new(modal_w, 18.0),
                            egui::Layout::left_to_right(egui::Align::Center),
                            |ui| {
                                let status = if ui_state.export_status.is_empty() {
                                    "Mengekspor video..."
                                } else {
                                    ui_state.export_status.as_str()
                                };
                                ui.label(
                                    RichText::new(status)
                                        .size(11.5)
                                        .color(theme::FOREGROUND),
                                );
                                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                    ui.label(
                                        RichText::new(format!("{pct}%"))
                                            .size(11.5)
                                            .strong()
                                            .color(theme::PRIMARY),
                                    );
                                });
                            },
                        );
                        ui.add_space(4.0);
                        draw_slim_loading_bar(ui, modal_w, frac);
                        ctx.request_repaint();
                    } else if !ui_state.export_status.is_empty() {
                        ui.add_space(6.0);
                        ui.label(
                            RichText::new(ui_state.export_status.as_str())
                                .size(11.0)
                                .color(theme::MUTED_FOREGROUND),
                        );
                    }

                    ui.add_space(14.0);

                    // Footer aksi: tombol komponen ukuran Large (36px) sejajar rapi di kanan
                    ui.allocate_ui_with_layout(
                        Vec2::new(modal_w, 38.0),
                        egui::Layout::right_to_left(egui::Align::Center),
                        |ui| {
                            if is_exporting {
                                if danger_button(ui, "Batal", ButtonSize::Large).clicked() {
                                    actions.cancel_export = true;
                                }
                            } else {
                                if primary_button(ui, "Ekspor Video", ButtonSize::Large).clicked() {
                                    actions.export_video = true;
                                }
                                ui.add_space(10.0);
                                if secondary_button(ui, "Tutup", ButtonSize::Large).clicked() {
                                    should_close = true;
                                }
                            }
                        },
                    );
                });
        });

    if should_close {
        ui_state.export_modal_open = false;
    }
}
