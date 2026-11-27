use crate::components::icons::Icon;
use crate::components::panel::{panel_content, panel_header};
use crate::state::{ReelActions, ReelUiState};
use crate::theme;
use egui::{Color32, CornerRadius, Margin, RichText, Stroke, Vec2};
use rona_core::AssetKind;
use rona_reel::ReelWorkspace;

pub fn show(
    ui: &mut egui::Ui,
    ui_state: &ReelUiState,
    workspace: &ReelWorkspace,
    actions: &mut ReelActions,
) {
    let selected_audio = workspace
        .selected_clip_id
        .and_then(|id| workspace.find_clip(id))
        .filter(|(t_idx, _)| *t_idx == 2 || *t_idx == 1);

    panel_header(ui, |ui| {
        if ui
            .add(
                egui::Button::image_and_text(
                    Icon::Upload.image(15.0, theme::PRIMARY_FOREGROUND),
                    RichText::new("Impor Audio / Musik")
                        .color(theme::PRIMARY_FOREGROUND)
                        .size(12.5)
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
    });

    panel_content(ui, "audio_panel_scroll", |ui, avail_w| {
        ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Wrap);

                    if let Some((t_idx, clip)) = selected_audio {
                        let (mut fade_in, mut fade_out, mut pan) = rona_reel::clip_audio_params(clip);
                        let mut vol_pct = rona_reel::clip_volume(clip) * 100.0;
                        let is_muted = rona_reel::clip_muted(clip);
                        let speed = rona_reel::clip_speed(clip);
                        let (scale, px, py, op) = rona_reel::eval_clip_transform(clip, workspace.current_time);

                        section_card(ui, avail_w, |ui| {
                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new(format!("Mixer: {}", clip.name))
                                        .size(11.5)
                                        .strong()
                                        .color(theme::FOREGROUND),
                                );
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        if ui
                                            .button(if is_muted { "🔇 Unmute" } else { "🔊 Mute" })
                                            .clicked()
                                        {
                                            actions.toggle_clip_flags = Some((
                                                t_idx,
                                                clip.id,
                                                !is_muted,
                                                rona_reel::clip_reversed(clip),
                                            ));
                                        }
                                    },
                                );
                            });

                            if slider_row(ui, avail_w, "Volume", &mut vol_pct, 0.0..=200.0, "%", 0)
                            {
                                actions.update_clip_props = Some((
                                    t_idx,
                                    clip.id,
                                    scale,
                                    px,
                                    py,
                                    op,
                                    vol_pct / 100.0,
                                    speed,
                                ));
                            }

                            if t_idx == 2 {
                                let mut fi = fade_in as f32;
                                let mut fo = fade_out as f32;
                                let mut changed_audio = false;
                                if slider_row(ui, avail_w, "Fade In", &mut fi, 0.0..=5.0, " dtk", 1)
                                {
                                    fade_in = fi as f64;
                                    changed_audio = true;
                                }
                                if slider_row(
                                    ui,
                                    avail_w,
                                    "Fade Out",
                                    &mut fo,
                                    0.0..=5.0,
                                    " dtk",
                                    1,
                                ) {
                                    fade_out = fo as f64;
                                    changed_audio = true;
                                }
                                if slider_row(ui, avail_w, "Pan (L/R)", &mut pan, -1.0..=1.0, "", 2)
                                {
                                    changed_audio = true;
                                }
                                if changed_audio {
                                    actions.set_audio_fade_pan =
                                        Some((t_idx, clip.id, fade_in, fade_out, pan));
                                }
                            }
                        });
                    }

                    ui.label(
                        RichText::new("Pustaka Audio Proyek")
                            .size(11.0)
                            .strong()
                            .color(theme::MUTED_FOREGROUND),
                    );

                    let audio_items: Vec<_> = ui_state
                        .media_items
                        .iter()
                        .filter(|m| m.kind == AssetKind::Audio)
                        .collect();

                    if audio_items.is_empty() {
                        section_card(ui, avail_w, |ui| {
                            ui.label(
                                RichText::new("Belum ada file audio (MP3/WAV/M4A/OGG). Klik 'Impor Audio / Musik' di atas.")
                                    .size(11.0)
                                    .color(theme::SUBTLE_FOREGROUND),
                            );
                        });
                    } else {
                        ui.spacing_mut().item_spacing.y = 6.0;
                        for item in audio_items {
                            let row_w = (avail_w - 4.0).max(160.0);
                            let (row_rect, row_resp) =
                                ui.allocate_exact_size(Vec2::new(row_w, 50.0), egui::Sense::click());
                            let hover_t = ui.ctx().animate_bool(row_resp.id, row_resp.hovered());
                            let p = ui.painter_at(row_rect);
                            p.rect(
                                row_rect,
                                CornerRadius::same(theme::RADIUS_MD),
                                theme::lerp_color(theme::CARD, theme::CARD_HOVER, hover_t),
                                Stroke::new(
                                    1.0,
                                    theme::lerp_color(theme::BORDER, theme::BORDER_HOVER, hover_t),
                                ),
                                egui::StrokeKind::Inside,
                            );

                            let pill_rect = egui::Rect::from_min_size(
                                egui::pos2(row_rect.min.x + 10.0, row_rect.center().y - 16.0),
                                Vec2::splat(32.0),
                            );
                            p.rect_filled(
                                pill_rect,
                                CornerRadius::same(theme::RADIUS_SM),
                                theme::STILL_SURFACE,
                            );
                            Icon::Music.image(15.0, theme::STILL_INK).paint_at(
                                ui,
                                egui::Rect::from_center_size(pill_rect.center(), Vec2::splat(15.0)),
                            );

                            let add_rect = egui::Rect::from_center_size(
                                egui::pos2(row_rect.max.x - 18.0, row_rect.center().y),
                                Vec2::splat(24.0),
                            );
                            p.rect(
                                add_rect,
                                CornerRadius::same(theme::RADIUS_SM),
                                theme::lerp_color(theme::INPUT, theme::PRIMARY, hover_t),
                                Stroke::new(1.0, theme::BORDER),
                                egui::StrokeKind::Inside,
                            );
                            Icon::Plus
                                .image(
                                    13.0,
                                    theme::lerp_color(theme::FOREGROUND, Color32::WHITE, hover_t),
                                )
                                .paint_at(
                                    ui,
                                    egui::Rect::from_center_size(
                                        add_rect.center(),
                                        Vec2::splat(13.0),
                                    ),
                                );

                            let text_left = pill_rect.max.x + 10.0;
                            let tp = ui.painter_at(egui::Rect::from_min_max(
                                egui::pos2(text_left, row_rect.min.y),
                                egui::pos2((add_rect.min.x - 6.0).max(text_left), row_rect.max.y),
                            ));
                            tp.text(
                                egui::pos2(text_left, row_rect.center().y - 7.0),
                                egui::Align2::LEFT_CENTER,
                                &item.title,
                                egui::FontId::proportional(12.0),
                                theme::FOREGROUND,
                            );
                            tp.text(
                                egui::pos2(text_left, row_rect.center().y + 8.0),
                                egui::Align2::LEFT_CENTER,
                                format!("{:.1} dtk · Klik untuk tambah ke Track Audio", item.duration_secs),
                                egui::FontId::proportional(10.5),
                                theme::MUTED_FOREGROUND,
                            );

                            if row_resp.hovered() {
                                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                            }
                            if row_resp.clicked() {
                                actions.add_clip_asset_id = Some(item.id);
                            }
                        }
                    }
    });
}

fn section_card(ui: &mut egui::Ui, width: f32, add_contents: impl FnOnce(&mut egui::Ui)) {
    egui::Frame::NONE
        .fill(theme::CARD)
        .stroke(Stroke::new(1.0, theme::BORDER))
        .corner_radius(CornerRadius::same(theme::RADIUS_MD))
        .inner_margin(Margin::symmetric(10, 10))
        .show(ui, |ui| {
            ui.set_width((width - 22.0).max(150.0));
            ui.spacing_mut().item_spacing.y = 7.0;
            add_contents(ui);
        });
}

fn slider_row(
    ui: &mut egui::Ui,
    avail_w: f32,
    label: &str,
    value: &mut f32,
    range: std::ops::RangeInclusive<f32>,
    suffix: &str,
    max_decimals: usize,
) -> bool {
    let mut changed = false;
    let w = (avail_w - 28.0).max(120.0);
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 3.0;
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(label)
                    .size(11.0)
                    .color(theme::MUTED_FOREGROUND),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let mut v = *value;
                if ui
                    .add(
                        egui::DragValue::new(&mut v)
                            .range(range.clone())
                            .suffix(suffix)
                            .max_decimals(max_decimals),
                    )
                    .changed()
                {
                    *value = v;
                    changed = true;
                }
            });
        });
        ui.spacing_mut().slider_width = (w - 4.0).max(80.0);
        if ui
            .add(
                egui::Slider::new(value, range)
                    .show_value(false)
                    .trailing_fill(true),
            )
            .changed()
        {
            changed = true;
        }
    });
    changed
}
