use crate::components::button::{full_width_button, icon_button_bg, ButtonSize};
use crate::components::card::media_list_card;
use crate::components::icons::Icon;
use crate::components::input::switch_row;
use crate::components::panel::{panel_content, panel_header_tabs, panel_tab, search_input};
use crate::state::{MediaFilter, ReelActions, ReelUiState};
use crate::theme;
use egui::RichText;

pub fn show(ui: &mut egui::Ui, ui_state: &mut ReelUiState, actions: &mut ReelActions) {
    let mut overlay_mode = ui_state.add_media_as_overlay;
    let overlay_for_tabs = overlay_mode;
    let mut next_filter = ui_state.media_filter;

    panel_header_tabs(
        ui,
        "media_filter_tabs",
        |ui| {
            ui.spacing_mut().item_spacing.y = 8.0;

            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                let (btn_h, _) = ButtonSize::Medium.square_dimensions();
                let main_w = (ui.available_width() - btn_h - 6.0).max(100.0);
                if full_width_button(ui, Some(Icon::Import), "Impor Media", true, main_w, btn_h)
                    .clicked()
                {
                    actions.import_media = true;
                }
                if icon_button_bg(
                    ui,
                    Icon::Paste,
                    false,
                    ButtonSize::Medium,
                    theme::CONTROL_BG,
                    "Tempel gambar atau path media dari clipboard",
                )
                .clicked()
                {
                    actions.paste_media = true;
                }
            });

            search_input(ui, &mut ui_state.media_search, "Cari aset media...");

            switch_row(
                ui,
                "media_add_as_overlay_sw",
                "Tambah sebagai Overlay",
                &mut overlay_mode,
            );
        },
        |ui| {
            for (target, icon, label) in [
                (MediaFilter::All, None, "Semua"),
                (MediaFilter::Video, Some(Icon::Video), "Video"),
                (MediaFilter::Image, Some(Icon::Image), "Foto"),
                (MediaFilter::Audio, Some(Icon::Music), "Audio"),
            ] {
                let enabled = !(overlay_for_tabs && target == MediaFilter::Audio);
                ui.add_enabled_ui(enabled, |ui| {
                    if panel_tab(ui, icon, label, next_filter == target) {
                        next_filter = target;
                    }
                });
            }
        },
    );

    ui_state.add_media_as_overlay = overlay_mode;
    if ui_state.add_media_as_overlay && next_filter == MediaFilter::Audio {
        next_filter = MediaFilter::All;
    }
    ui_state.media_filter = next_filter;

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
                rona_core::AssetKind::Video => Icon::Video,
                rona_core::AssetKind::Image => Icon::Image,
                rona_core::AssetKind::Audio => Icon::Music,
                _ => Icon::Open,
            };

            let card_enabled =
                !(ui_state.add_media_as_overlay && item.kind == rona_core::AssetKind::Audio);
            let add_tooltip = if ui_state.add_media_as_overlay {
                "Tambahkan sebagai Overlay"
            } else {
                "Tambahkan ke Timeline"
            };

            let res = ui
                .add_enabled_ui(card_enabled, |ui| {
                    media_list_card(
                        ui,
                        item.id,
                        ui.available_width(),
                        ui_state.selected_media_id == Some(item.id),
                        item.thumbnail.as_ref(),
                        fallback_icon,
                        &item.title,
                        &item.meta,
                        add_tooltip,
                        Some("Hapus media (Del)"),
                        item.loading_bg,
                    )
                })
                .inner;

            if card_enabled {
                if res.add_clicked {
                    ui_state.selected_media_id = Some(item.id);
                    actions.add_clip_asset_id = Some(item.id);
                } else if res.delete_clicked {
                    actions.remove_media_asset_id = Some(item.id);
                } else if res.clicked {
                    ui_state.selected_media_id = Some(item.id);
                }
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
