use crate::components::button::full_width_button;
use crate::components::icons::Icon;
use crate::components::input::{labeled_row, segmented_group};
use crate::components::panel::{panel_content, panel_footer, panel_section};
use crate::components::slider::stacked_slider_row;
use crate::state::{FormaActions, FormaUiState};
use crate::theme;
use egui::RichText;
use rona_forma::{page_spec, FormaExportFormat, FormaExportScope, FormaWorkspace};

pub fn show(
    ui: &mut egui::Ui,
    ui_state: &mut FormaUiState,
    workspace: &FormaWorkspace,
    actions: &mut FormaActions,
) {
    let pages_count = workspace.pages().len().max(1);
    let btn_label = match ui_state.export_settings.scope {
        FormaExportScope::ActivePage => {
            format!("Ekspor {}", ui_state.export_settings.format.label())
        }
        FormaExportScope::AllPages => format!(
            "Ekspor {} Halaman ({})",
            pages_count,
            ui_state.export_settings.format.label()
        ),
    };

    // Footer sticky di bawah (identik dengan panel Ekspor Reel)
    panel_footer(ui, "forma_export_footer", |ui| {
        let w = ui.available_width();
        if full_width_button(ui, Some(Icon::Export), &btn_label, true, w, 34.0).clicked() {
            actions.run_export = true;
        }
    });

    panel_content(ui, "forma_export_scroll", |ui, _avail_w| {
        let settings = &mut ui_state.export_settings;
        let (pw, ph, _) = workspace
            .active_page()
            .map(page_spec)
            .unwrap_or((1080, 1080, "#18181c"));

        panel_section(
            ui,
            "forma_export_format",
            "Format Berkas",
            true,
            |_| {},
            |ui| {
                if let Some(sel) = segmented_group(
                    ui,
                    "forma_export_fmt_seg",
                    &[
                        (None, "PNG", settings.format == FormaExportFormat::Png),
                        (None, "JPEG", settings.format == FormaExportFormat::Jpeg),
                        (None, "SVG", settings.format == FormaExportFormat::Svg),
                    ],
                ) {
                    settings.format = match sel {
                        0 => FormaExportFormat::Png,
                        1 => FormaExportFormat::Jpeg,
                        _ => FormaExportFormat::Svg,
                    };
                }
            },
        );

        panel_section(
            ui,
            "forma_export_quality",
            "Resolusi & Kualitas",
            true,
            |_| {},
            |ui| {
                let is_svg = settings.format == FormaExportFormat::Svg;
                ui.add_enabled_ui(!is_svg, |ui| {
                    let s1 = (settings.scale - 1.0).abs() < 0.05;
                    let s2 = (settings.scale - 2.0).abs() < 0.05;
                    let s3 = (settings.scale - 3.0).abs() < 0.05;
                    if let Some(sel) = segmented_group(
                        ui,
                        "forma_export_scale_seg",
                        &[(None, "1×", s1), (None, "2×", s2), (None, "3×", s3)],
                    ) {
                        settings.scale = match sel {
                            0 => 1.0,
                            1 => 2.0,
                            _ => 3.0,
                        };
                    }
                });

                let dim_text = if is_svg {
                    format!("{} × {} (Vektor)", pw, ph)
                } else {
                    let ow = ((pw as f32 * settings.scale).round() as u32).max(1);
                    let oh = ((ph as f32 * settings.scale).round() as u32).max(1);
                    format!("{} × {} px", ow, oh)
                };
                labeled_row(ui, "Dimensi Output", |ui| {
                    ui.label(
                        RichText::new(dim_text)
                            .monospace()
                            .size(11.5)
                            .color(theme::FOREGROUND),
                    );
                });

                if settings.format == FormaExportFormat::Jpeg {
                    let mut q = settings.jpeg_quality as f32;
                    if stacked_slider_row(ui, "Kualitas JPEG", &mut q, 60.0..=100.0, "%", 0) {
                        settings.jpeg_quality = q.round().clamp(60.0, 100.0) as u8;
                    }
                }
            },
        );

        panel_section(
            ui,
            "forma_export_scope",
            "Cakupan Halaman",
            true,
            |_| {},
            |ui| {
                let all_lbl = format!("Semua ({})", pages_count);
                if let Some(sel) = segmented_group(
                    ui,
                    "forma_export_scope_seg",
                    &[
                        (
                            None,
                            "Halaman Aktif",
                            settings.scope == FormaExportScope::ActivePage,
                        ),
                        (
                            None,
                            all_lbl.as_str(),
                            settings.scope == FormaExportScope::AllPages,
                        ),
                    ],
                ) {
                    settings.scope = if sel == 0 {
                        FormaExportScope::ActivePage
                    } else {
                        FormaExportScope::AllPages
                    };
                }
            },
        );
    });
}
