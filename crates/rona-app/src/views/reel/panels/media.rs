use crate::components::icons::Icon;
use crate::state::{MediaFilter, ReelActions, ReelUiState};
use crate::theme;
use egui::{Color32, CornerRadius, Margin, RichText, Stroke, Vec2};

pub fn show(ui: &mut egui::Ui, ui_state: &mut ReelUiState, actions: &mut ReelActions) {
    egui::Frame::NONE
        .inner_margin(Margin::symmetric(14, 12))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 12.0;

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

            // Filter pills: Semua, Video, Foto, Audio
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = egui::vec2(4.0, 4.0);
                filter_pill(ui, &mut ui_state.media_filter, MediaFilter::All, None, "Semua");
                filter_pill(
                    ui,
                    &mut ui_state.media_filter,
                    MediaFilter::Video,
                    Some(Icon::Film),
                    "Video",
                );
                filter_pill(
                    ui,
                    &mut ui_state.media_filter,
                    MediaFilter::Image,
                    Some(Icon::Scan),
                    "Foto",
                );
                filter_pill(
                    ui,
                    &mut ui_state.media_filter,
                    MediaFilter::Audio,
                    Some(Icon::Music),
                    "Audio",
                );
            });

            // Scroll khusus pada daftar media agar tombol impor, search, & filter tetap diam
            egui::ScrollArea::vertical()
                .id_salt("media_list_scroll")
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    if !ui_state.media_items.is_empty() {
                        let query = ui_state.media_search.trim().to_ascii_lowercase();
                        let mut shown = 0usize;

                        ui.spacing_mut().item_spacing.y = 4.0;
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

                            // 1. MediaCover (64x38px aspect-video)
                            let thumb_rect = egui::Rect::from_min_size(
                                egui::pos2(row_rect.min.x + 8.0, row_rect.center().y - 19.0),
                                Vec2::new(64.0, 38.0),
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
                                p.image(tex.id(), thumb_rect, uv, Color32::WHITE);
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
                                egui::pos2(row_rect.max.x - 20.0, row_rect.center().y),
                                Vec2::splat(26.0),
                            );
                            let del_rect = egui::Rect::from_center_size(
                                egui::pos2(add_rect.min.x - 17.0, row_rect.center().y),
                                Vec2::splat(26.0),
                            );

                            let add_resp = ui.interact(
                                add_rect,
                                ui.id().with(("media_add", item.id)),
                                egui::Sense::click(),
                            );
                            let del_resp = ui.interact(
                                del_rect,
                                ui.id().with(("media_del", item.id)),
                                egui::Sense::click(),
                            );

                            let add_t = ui.ctx().animate_bool(add_resp.id, add_resp.hovered());
                            let add_bg = theme::lerp_color(theme::CARD, theme::PRIMARY, add_t);
                            let add_border =
                                theme::lerp_color(theme::BORDER, theme::PRIMARY_HOVER, add_t);
                            let add_tint = theme::lerp_color(
                                theme::FOREGROUND,
                                theme::PRIMARY_FOREGROUND,
                                add_t,
                            );
                            p.rect(
                                add_rect,
                                CornerRadius::same(theme::RADIUS_MD),
                                add_bg,
                                Stroke::new(1.0, add_border),
                                egui::StrokeKind::Inside,
                            );
                            Icon::Plus.image(14.0, add_tint).paint_at(
                                ui,
                                egui::Rect::from_center_size(add_rect.center(), Vec2::splat(14.0)),
                            );

                            let del_t = ui.ctx().animate_bool(del_resp.id, del_resp.hovered());
                            let del_bg = theme::lerp_color(
                                Color32::TRANSPARENT,
                                Color32::from_rgb(0x3b, 0x18, 0x1c),
                                del_t,
                            );
                            let del_tint = theme::lerp_color(
                                theme::MUTED_FOREGROUND,
                                Color32::from_rgb(0xf8, 0x71, 0x71),
                                del_t,
                            );
                            p.rect_filled(del_rect, CornerRadius::same(theme::RADIUS_SM), del_bg);
                            Icon::Trash.image(14.0, del_tint).paint_at(
                                ui,
                                egui::Rect::from_center_size(del_rect.center(), Vec2::splat(14.0)),
                            );

                            // 3. Judul + Meta
                            let text_left = thumb_rect.max.x + 10.0;
                            let text_right = del_rect.min.x - 6.0;
                            let text_clip = egui::Rect::from_min_max(
                                egui::pos2(text_left, row_rect.min.y),
                                egui::pos2(text_right.max(text_left), row_rect.max.y),
                            );
                            let tp = ui.painter_at(text_clip);
                            tp.text(
                                egui::pos2(text_left, row_rect.center().y - 8.0),
                                egui::Align2::LEFT_CENTER,
                                &item.title,
                                egui::FontId::proportional(12.5),
                                theme::FOREGROUND,
                            );
                            tp.text(
                                egui::pos2(text_left, row_rect.center().y + 9.0),
                                egui::Align2::LEFT_CENTER,
                                &item.meta,
                                egui::FontId::proportional(11.0),
                                theme::MUTED_FOREGROUND,
                            );

                            if row_resp.hovered() || add_resp.hovered() || del_resp.hovered() {
                                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                            }

                            if add_resp.on_hover_text("Tambahkan ke Timeline").clicked() {
                                ui_state.selected_media_id = Some(item.id);
                                actions.add_clip_asset_id = Some(item.id);
                            } else if del_resp.on_hover_text("Hapus media (Del)").clicked() {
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
        });
}

fn filter_pill(
    ui: &mut egui::Ui,
    current: &mut MediaFilter,
    target: MediaFilter,
    icon: Option<Icon>,
    label: &str,
) {
    let active = *current == target;
    let fill = if active {
        theme::ACCENT_ACTIVE
    } else {
        Color32::TRANSPARENT
    };
    let text_color = if active {
        theme::FOREGROUND
    } else {
        theme::MUTED_FOREGROUND
    };

    let btn = if let Some(ic) = icon {
        egui::Button::image_and_text(
            ic.image(13.0, text_color),
            RichText::new(label).size(11.5).color(text_color),
        )
    } else {
        egui::Button::new(RichText::new(label).size(11.5).color(text_color))
    }
    .fill(fill)
    .stroke(if active {
        Stroke::new(1.0, theme::BORDER)
    } else {
        Stroke::NONE
    })
    .corner_radius(CornerRadius::same(theme::RADIUS_SM));

    if ui.add(btn).clicked() {
        *current = target;
    }
}
