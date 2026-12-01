use crate::components::button::{full_width_button, subtle_button};
use crate::reel_command::ReelCommand;
use crate::components::card::media_list_card;
use crate::components::icons::Icon;
use crate::components::panel::{panel_content, panel_header_tabs, panel_tab, search_input};
use crate::state::{MediaFilter, ReelActions, ReelUiState};
use crate::theme;
use egui::RichText;

pub fn show(ui: &mut egui::Ui, ui_state: &mut ReelUiState, actions: &mut ReelActions) {
    panel_header_tabs(
        ui,
        "media_filter_tabs",
        |ui| {
            ui.spacing_mut().item_spacing.y = 8.0;

            if full_width_button(
                ui,
                Some(Icon::Upload),
                "Impor Media",
                true,
                ui.available_width(),
                34.0,
            )
            .clicked()
            {
                actions.import_media = true;
            }

            search_input(ui, &mut ui_state.media_search, "Cari aset media...");

            ui.horizontal(|ui| {
                let proxy_lbl = if ui_state.proxy_mode {
                    "Proxy: Aktif"
                } else {
                    "Proxy: Off"
                };
                if subtle_button(ui, proxy_lbl) {
                    actions.push(ReelCommand::ToggleProxyMode);
                }
                if subtle_button(ui, "Buat Proxy") {
                    actions.push(ReelCommand::GenerateMediaProxies);
                }
                if subtle_button(ui, "Hapus Cache") {
                    actions.push(ReelCommand::ClearProxyCache);
                }
            });
        },
        |ui| {
            for (target, icon, label) in [
                (MediaFilter::All, None, "Semua"),
                (MediaFilter::Video, Some(Icon::Film), "Video"),
                (MediaFilter::Image, Some(Icon::Scan), "Foto"),
                (MediaFilter::Audio, Some(Icon::Music), "Audio"),
            ] {
                if panel_tab(ui, icon, label, ui_state.media_filter == target) {
                    ui_state.media_filter = target;
                }
            }
        },
    );

    panel_content(ui, "media_list_scroll", |ui, _| {
        if ui_state.media_items.is_empty() {
            ui.add_space(20.0);
            ui.vertical_centered(|ui| {
                ui.label(
                    RichText::new("Belum ada media.")
                        .size(12.5)
                        .color(theme::MUTED_FOREGROUND),
                );
            });
            return;
        }

        let query = ui_state.media_search.trim().to_ascii_lowercase();
        let mut shown = 0usize;

        ui.spacing_mut().item_spacing.y = 6.0;
        for item in &ui_state.media_items {
            let matches_filter = match ui_state.media_filter {
                MediaFilter::All => true,
                MediaFilter::Video => item.kind == rona_core::AssetKind::Video,
                MediaFilter::Image => item.kind == rona_core::AssetKind::Image,
                MediaFilter::Audio => item.kind == rona_core::AssetKind::Audio,
            };
            let matches_query =
                query.is_empty() || item.title.to_ascii_lowercase().contains(&query);

            if !matches_filter || !matches_query {
                continue;
            }
            shown += 1;

            let fallback_icon = match item.kind {
                rona_core::AssetKind::Video => Icon::Film,
                rona_core::AssetKind::Image => Icon::Scan,
                rona_core::AssetKind::Audio => Icon::Music,
                _ => Icon::Folder,
            };

            let res = media_list_card(
                ui,
                item.id,
                ui.available_width(),
                ui_state.selected_media_id == Some(item.id),
                item.thumbnail.as_ref(),
                fallback_icon,
                &item.title,
                &item.meta,
                "Tambahkan ke Timeline",
                Some("Hapus media (Del)"),
                item.loading_bg,
            );

            if res.add_clicked {
                ui_state.selected_media_id = Some(item.id);
                actions.add_clip_asset_id = Some(item.id);
            } else if res.delete_clicked {
                actions.remove_media_asset_id = Some(item.id);
            } else if res.clicked {
                ui_state.selected_media_id = Some(item.id);
            }
        }

        if shown == 0 {
            ui.add_space(16.0);
            ui.vertical_centered(|ui| {
                ui.label(
                    RichText::new("Media tidak ditemukan.")
                        .size(12.5)
                        .color(theme::MUTED_FOREGROUND),
                );
            });
        }
    });
}
