use crate::components::button::{full_width_button, icon_button, icon_text_button, ButtonSize, IconButtonSize};
use crate::components::card::list_row_card;
use crate::components::icons::Icon;
use crate::components::panel::{empty_state, panel_content, panel_header, panel_section};
use crate::recent_projects::{shorten_display_path, ProjectLibraryState, RecentTarget};
use crate::state::FormaActions;
use crate::theme;
use egui::{RichText, Vec2};
use rona_forma::FormaWorkspace;
use std::path::Path;

pub fn show(
    ui: &mut egui::Ui,
    workspace: &FormaWorkspace,
    current_path: Option<&Path>,
    projects: &ProjectLibraryState,
    actions: &mut FormaActions,
) {
    panel_header(ui, |ui| {
        ui.spacing_mut().item_spacing.y = 6.0;
        let w = ui.available_width();
        let save_lbl = if current_path.is_some() {
            "Simpan Proyek (.rona)"
        } else {
            "Simpan Proyek Forma (.rona)"
        };
        if full_width_button(ui, Some(Icon::Download), save_lbl, true, w, 32.0).clicked() {
            actions.save_rona = true;
        }
        ui.columns(2, |cols| {
            let cw = cols[0].available_width();
            if cols[0]
                .add_sized(Vec2::new(cw, 28.0), |ui: &mut egui::Ui| {
                    icon_text_button(ui, Icon::Folder, "Buka .rona", false, ButtonSize::Small)
                })
                .on_hover_text("Buka file proyek .rona dari komputer")
                .clicked()
            {
                actions.open_rona = true;
            }
            let cw1 = cols[1].available_width();
            if cols[1]
                .add_sized(Vec2::new(cw1, 28.0), |ui: &mut egui::Ui| {
                    icon_text_button(ui, Icon::Plus, "Proyek Baru", false, ButtonSize::Small)
                })
                .on_hover_text("Buat proyek Forma kosong baru")
                .clicked()
            {
                actions.new_project = true;
            }
        });
    });

    panel_content(ui, "forma_projects_scroll", |ui, avail_w| {
        panel_section(
            ui,
            "forma_proj_info",
            "Proyek Aktif",
            true,
            |_| {},
            |ui| {
                ui.label(
                    RichText::new("Nama Proyek")
                        .size(11.0)
                        .color(theme::MUTED_FOREGROUND),
                );
                let mut name_buf = workspace.root.name.clone();
                if ui
                    .add(
                        egui::TextEdit::singleline(&mut name_buf)
                            .id_salt("forma_proj_name_edit")
                            .desired_width(avail_w),
                    )
                    .changed()
                {
                    actions.rename_project = Some(name_buf);
                }

                ui.add_space(4.0);
                let path_lbl = current_path
                    .map(shorten_display_path)
                    .unwrap_or_else(|| "Belum disimpan ke disk".to_string());
                ui.label(
                    RichText::new(format!(
                        "{} halaman · {}",
                        workspace.pages().len(),
                        path_lbl
                    ))
                    .size(10.5)
                    .color(theme::MUTED_FOREGROUND),
                );

                ui.add_space(6.0);
                ui.columns(2, |cols| {
                    let cw = cols[0].available_width();
                    if cols[0]
                        .add_sized(Vec2::new(cw, 26.0), |ui: &mut egui::Ui| {
                            icon_text_button(
                                ui,
                                Icon::Download,
                                "Simpan sbg...",
                                false,
                                ButtonSize::Small,
                            )
                        })
                        .on_hover_text("Simpan salinan proyek Forma (.rona) ke lokasi baru")
                        .clicked()
                    {
                        actions.save_rona_as = true;
                    }
                    let cw1 = cols[1].available_width();
                    if cols[1]
                        .add_sized(Vec2::new(cw1, 26.0), |ui: &mut egui::Ui| {
                            icon_text_button(
                                ui,
                                Icon::Sparkles,
                                "Rona Universal",
                                false,
                                ButtonSize::Small,
                            )
                        })
                        .on_hover_text(
                            "Simpan sebagai proyek .rona universal (dapat dibuka di Forma & Reel)",
                        )
                        .clicked()
                    {
                        actions.save_rona_universal = true;
                    }
                });
            },
        );

        panel_section(
            ui,
            "forma_proj_library",
            "Pustaka Proyek (.rona)",
            true,
            |ui| {
                if icon_button(
                    ui,
                    Icon::RotateCw,
                    false,
                    IconButtonSize::Small,
                    "Segarkan daftar pustaka proyek",
                )
                .clicked()
                {
                    actions.refresh_projects = true;
                }
            },
            |ui| {
                let items: Vec<_> = projects
                    .library
                    .iter()
                    .filter(|e| matches!(e.target, RecentTarget::Forma | RecentTarget::Universal))
                    .collect();
                if items.is_empty() {
                    empty_state(
                        ui,
                        avail_w,
                        "Pustaka Kosong",
                        Some("Simpan proyek .rona ke Documents/Rona/Library agar tampil di sini."),
                    );
                    return;
                }
                ui.spacing_mut().item_spacing.y = 6.0;
                let row_w = (avail_w - 4.0).max(160.0);
                for item in items {
                    let (icon, ink, surf) = match item.target {
                        RecentTarget::Forma => (Icon::Layers, theme::FORMA_INK, theme::FORMA_SURFACE),
                        RecentTarget::Universal => {
                            (Icon::Folder, theme::SPARK_INK, theme::SPARK_SURFACE)
                        }
                        RecentTarget::Reel => (Icon::Clapperboard, theme::REEL_INK, theme::REEL_SURFACE),
                    };
                    let meta = format!(
                        "{} · {}×{}",
                        item.target.badge_label(),
                        item.width,
                        item.height
                    );
                    if list_row_card(
                        ui,
                        row_w,
                        50.0,
                        icon,
                        ink,
                        surf,
                        &item.name,
                        &meta,
                        None,
                        Some("Klik untuk membuka proyek ini"),
                    ) {
                        actions.open_rona_path = Some(item.path.clone());
                    }
                }
            },
        );
    });
}
