use crate::components::button::icon_button;
use crate::components::icons::Icon;
use crate::state::{ReelActions, ReelUiState};
use crate::theme;
use egui::{Color32, CornerRadius, Margin, RichText, Stroke, Vec2};
use rona_core::element::ElementCategory;

pub fn show(ui: &mut egui::Ui, ui_state: &ReelUiState, actions: &mut ReelActions) {
    egui::Frame::NONE
        .inner_margin(Margin::symmetric(14, 12))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Wrap);
            ui.spacing_mut().item_spacing.y = 10.0;

            ui.horizontal(|ui| {
                let btn_w = (ui.available_width() - 48.0).max(100.0);
                if ui
                    .add(
                        egui::Button::image_and_text(
                            Icon::Upload.image(14.0, theme::PRIMARY_FOREGROUND),
                            RichText::new("Impor .rnef")
                                .color(theme::PRIMARY_FOREGROUND)
                                .size(12.5)
                                .strong(),
                        )
                        .fill(theme::PRIMARY)
                        .stroke(Stroke::new(1.0, theme::PRIMARY_HOVER))
                        .min_size(Vec2::new(btn_w, 32.0))
                        .corner_radius(CornerRadius::same(theme::RADIUS_MD)),
                    )
                    .clicked()
                {
                    actions.import_element_rnef = true;
                }

                if icon_button(ui, Icon::Repeat, false, "Muat ulang folder elemen").clicked() {
                    actions.refresh_elements = true;
                }
            });

            egui::ScrollArea::vertical()
                .id_salt("elements_list_scroll")
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    if ui_state.elements.is_empty() {
                        ui.add_space(20.0);
                        ui.vertical_centered(|ui| {
                            ui.label(
                                RichText::new("Belum ada file .rnef di folder elemen.")
                                    .size(12.0)
                                    .color(theme::MUTED_FOREGROUND),
                            );
                        });
                        return;
                    }

                    ui.spacing_mut().item_spacing.y = 6.0;
                    for el in &ui_state.elements {
                        let m = &el.manifest;
                        let (cat_label, tint, surface) = match &m.category {
                            ElementCategory::Logo => ("Logo", theme::REEL_INK, theme::REEL_SURFACE),
                            ElementCategory::Text => ("Teks", theme::FORMA_INK, theme::FORMA_SURFACE),
                            ElementCategory::Effect => ("Efek", theme::SPARK_INK, theme::SPARK_SURFACE),
                            ElementCategory::Audio => ("Audio", theme::STILL_INK, theme::STILL_SURFACE),
                            _ => ("Elemen", theme::RELAY_INK, theme::RELAY_SURFACE),
                        };

                        let row_w = (ui.available_width() - 4.0).max(160.0);
                        let (row_rect, row_resp) =
                            ui.allocate_exact_size(Vec2::new(row_w, 60.0), egui::Sense::click());
                        let hover_t = ui.ctx().animate_bool(row_resp.id, row_resp.hovered());
                        let bg = theme::lerp_color(theme::CARD, theme::CARD_HOVER, hover_t);
                        let border = theme::lerp_color(theme::BORDER, theme::BORDER_HOVER, hover_t);

                        let p = ui.painter_at(row_rect);
                        p.rect(
                            row_rect,
                            CornerRadius::same(theme::RADIUS_MD),
                            bg,
                            Stroke::new(1.0, border),
                            egui::StrokeKind::Inside,
                        );

                        // Pill ikon kategori
                        let pill_rect = egui::Rect::from_min_size(
                            egui::pos2(row_rect.min.x + 10.0, row_rect.center().y - 18.0),
                            Vec2::splat(36.0),
                        );
                        p.rect_filled(pill_rect, CornerRadius::same(theme::RADIUS_SM), surface);
                        Icon::Sparkles.image(16.0, tint).paint_at(
                            ui,
                            egui::Rect::from_center_size(pill_rect.center(), Vec2::splat(16.0)),
                        );

                        // Tombol Add (+) di kanan
                        let add_rect = egui::Rect::from_center_size(
                            egui::pos2(row_rect.max.x - 20.0, row_rect.center().y),
                            Vec2::splat(26.0),
                        );
                        let add_bg = theme::lerp_color(theme::INPUT, theme::PRIMARY, hover_t);
                        let add_tint =
                            theme::lerp_color(theme::FOREGROUND, Color32::WHITE, hover_t);
                        p.rect(
                            add_rect,
                            CornerRadius::same(theme::RADIUS_MD),
                            add_bg,
                            Stroke::new(1.0, theme::BORDER),
                            egui::StrokeKind::Inside,
                        );
                        Icon::Plus.image(14.0, add_tint).paint_at(
                            ui,
                            egui::Rect::from_center_size(add_rect.center(), Vec2::splat(14.0)),
                        );

                        // Judul + Meta
                        let text_left = pill_rect.max.x + 10.0;
                        let text_right = add_rect.min.x - 8.0;
                        let tp = ui.painter_at(egui::Rect::from_min_max(
                            egui::pos2(text_left, row_rect.min.y),
                            egui::pos2(text_right.max(text_left), row_rect.max.y),
                        ));
                        tp.text(
                            egui::pos2(text_left, row_rect.center().y - 8.0),
                            egui::Align2::LEFT_CENTER,
                            &m.title,
                            egui::FontId::proportional(12.5),
                            theme::FOREGROUND,
                        );
                        let dur = m.default_duration.unwrap_or(3.0);
                        tp.text(
                            egui::pos2(text_left, row_rect.center().y + 9.0),
                            egui::Align2::LEFT_CENTER,
                            format!("{} · {:.1} dtk · .rnef", cat_label, dur),
                            egui::FontId::proportional(11.0),
                            theme::MUTED_FOREGROUND,
                        );

                        if row_resp.hovered() {
                            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                        }
                        if row_resp.on_hover_text(&m.description).clicked() {
                            actions.add_element_id = Some(m.id);
                        }
                    }
                });
        });
}
