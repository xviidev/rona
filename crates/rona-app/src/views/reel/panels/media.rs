use crate::components::button::{icon_button, icon_button_bg, ButtonSize};
use crate::components::icons::Icon;
use crate::components::panel::{panel_content, panel_header_tabs, panel_tab};
use crate::state::{MediaFilter, ReelActions, ReelUiState};
use crate::theme;
use egui::{Color32, CornerRadius, Margin, RichText, Stroke, Vec2};

pub fn show(ui: &mut egui::Ui, ui_state: &mut ReelUiState, actions: &mut ReelActions) {
    panel_header_tabs(
        ui,
        "media_filter_tabs",
        |ui| {
            ui.spacing_mut().item_spacing.y = 8.0;

            if ui
                .add(
                    egui::Button::image_and_text(
                        Icon::Upload.image(15.0, theme::PRIMARY_FOREGROUND),
                        RichText::new("Impor Media")
                            .color(theme::PRIMARY_FOREGROUND)
                            .size(13.0)
                            .strong(),
                    )
                    .fill(theme::PRIMARY)
                    .stroke(Stroke::new(1.0, theme::PRIMARY_HOVER))
                    .min_size(Vec2::new(ui.available_width(), 34.0))
                    .corner_radius(CornerRadius::same(theme::RADIUS_MD)),
                )
                .clicked()
            {
                actions.import_media = true;
            }

            // Kotak pencarian
            egui::Frame::NONE
                .fill(theme::INPUT)
                .stroke(Stroke::new(1.0, theme::BORDER))
                .corner_radius(CornerRadius::same(theme::RADIUS_MD))
                .inner_margin(Margin::symmetric(10, 6))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.add(Icon::Folder.image(13.0, theme::SUBTLE_FOREGROUND));
                        ui.add(
                            egui::TextEdit::singleline(&mut ui_state.media_search)
                                .hint_text("Cari aset media...")
                                .frame(false)
                                .desired_width(ui.available_width()),
                        );
                    });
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
        if !ui_state.media_items.is_empty() {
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

                            let row_w = ui.available_width().max(180.0);
                            let (row_rect, row_resp) =
                                ui.allocate_exact_size(Vec2::new(row_w, 58.0), egui::Sense::click());

                            let is_selected = ui_state.selected_media_id == Some(item.id);
                            let hover_t = ui.ctx().animate_bool(row_resp.id, row_resp.hovered());

                            let row_bg = if is_selected {
                                theme::ACCENT_ACTIVE
                            } else {
                                theme::lerp_color(Color32::TRANSPARENT, theme::CARD_HOVER, hover_t)
                            };
                            let row_border = if is_selected {
                                Stroke::new(1.0, theme::PRIMARY)
                            } else {
                                Stroke::NONE
                            };

                            let p = ui.painter_at(row_rect);
                            p.rect(
                                row_rect,
                                CornerRadius::same(theme::RADIUS_MD),
                                row_bg,
                                row_border,
                                egui::StrokeKind::Inside,
                            );

                            // 1. MediaCover (persegi dengan padding tipis di kiri, atas, bawah)
                            let thumb_pad = 2.0;
                            let thumb_side = row_rect.height() - thumb_pad * 2.0;
                            let thumb_rect = egui::Rect::from_min_size(
                                egui::pos2(row_rect.min.x + thumb_pad, row_rect.min.y + thumb_pad),
                                Vec2::splat(thumb_side),
                            );
                            p.rect_filled(
                                thumb_rect,
                                CornerRadius::same(theme::RADIUS_SM),
                                Color32::from_rgb(0x1c, 0x1c, 0x22),
                            );

                            if let Some(tex) = &item.thumbnail {
                                let tex_size = tex.size_vec2();
                                let target_aspect = thumb_rect.width() / thumb_rect.height();
                                let src_aspect = (tex_size.x / tex_size.y.max(1.0)).max(0.01);
                                let uv = if src_aspect > target_aspect {
                                    let w = target_aspect / src_aspect;
                                    let x0 = (1.0 - w) * 0.5;
                                    egui::Rect::from_min_max(
                                        egui::pos2(x0, 0.0),
                                        egui::pos2(x0 + w, 1.0),
                                    )
                                } else {
                                    let h = src_aspect / target_aspect;
                                    let y0 = (1.0 - h) * 0.5;
                                    egui::Rect::from_min_max(
                                        egui::pos2(0.0, y0),
                                        egui::pos2(1.0, y0 + h),
                                    )
                                };
                                egui::Image::new((tex.id(), thumb_rect.size()))
                                    .uv(uv)
                                    .corner_radius(CornerRadius::same(theme::RADIUS_SM))
                                    .paint_at(ui, thumb_rect);
                            } else {
                                let (fallback_icon, tint) = match item.kind {
                                    rona_core::AssetKind::Video => {
                                        (Icon::Film, theme::MUTED_FOREGROUND)
                                    }
                                    rona_core::AssetKind::Image => {
                                        (Icon::Scan, theme::MUTED_FOREGROUND)
                                    }
                                    rona_core::AssetKind::Audio => {
                                        (Icon::Music, theme::MUTED_FOREGROUND)
                                    }
                                    _ => (Icon::Folder, theme::MUTED_FOREGROUND),
                                };
                                fallback_icon.image(18.0, tint).paint_at(
                                    ui,
                                    egui::Rect::from_center_size(
                                        thumb_rect.center(),
                                        Vec2::splat(18.0),
                                    ),
                                );
                            }

                            // 2. Tombol Hapus & Add
                            let add_rect = egui::Rect::from_center_size(
                                egui::pos2(row_rect.max.x - 22.0, row_rect.center().y),
                                Vec2::splat(30.0),
                            );
                            let del_rect = egui::Rect::from_center_size(
                                egui::pos2(add_rect.min.x - 19.0, row_rect.center().y),
                                Vec2::splat(30.0),
                            );

                            let (add_resp, del_resp) = ui
                                .push_id(item.id, |ui| {
                                    let mut add_ui = ui.new_child(
                                        egui::UiBuilder::new().max_rect(add_rect),
                                    );
                                    let add_resp = icon_button_bg(
                                        &mut add_ui,
                                        Icon::Plus,
                                        false,
                                        ButtonSize::Medium,
                                        theme::BG,
                                        "Tambahkan ke Timeline",
                                    );
                                    let mut del_ui = ui.new_child(
                                        egui::UiBuilder::new().max_rect(del_rect),
                                    );
                                    let del_resp = icon_button(
                                        &mut del_ui,
                                        Icon::Trash,
                                        false,
                                        ButtonSize::Medium,
                                        "Hapus media (Del)",
                                    );
                                    (add_resp, del_resp)
                                })
                                .inner;

                            // 3. Judul + Meta (dengan elipsis '...' jika kepanjangan)
                            let text_left = thumb_rect.max.x + 10.0;
                            let text_right = del_rect.min.x - 6.0;
                            let text_w = (text_right - text_left).max(10.0);
                            let text_rect = egui::Rect::from_min_max(
                                egui::pos2(text_left, row_rect.min.y + 10.0),
                                egui::pos2(text_left + text_w, row_rect.max.y - 8.0),
                            );
                            let mut text_ui =
                                ui.new_child(egui::UiBuilder::new().max_rect(text_rect));
                            text_ui.spacing_mut().item_spacing.y = 2.0;
                            text_ui.add(
                                egui::Label::new(
                                    RichText::new(&item.title)
                                        .size(12.5)
                                        .color(theme::FOREGROUND),
                                )
                                .selectable(false)
                                .truncate(),
                            );
                            text_ui.add(
                                egui::Label::new(
                                    RichText::new(&item.meta)
                                        .size(11.0)
                                        .color(theme::MUTED_FOREGROUND),
                                )
                                .selectable(false)
                                .truncate(),
                            );

                            if row_resp.hovered() || add_resp.hovered() || del_resp.hovered() {
                                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                            }

                            if add_resp.clicked() {
                                ui_state.selected_media_id = Some(item.id);
                                actions.add_clip_asset_id = Some(item.id);
                            } else if del_resp.clicked() {
                                actions.remove_media_asset_id = Some(item.id);
                            } else if row_resp.clicked() {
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
        } else {
            ui.add_space(20.0);
            ui.vertical_centered(|ui| {
                ui.label(
                    RichText::new("Belum ada media.")
                        .size(12.5)
                        .color(theme::MUTED_FOREGROUND),
                );
            });
        }
    });
}
