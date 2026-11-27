use crate::components::panel::{panel_content, panel_footer, panel_title};
use crate::state::ReelActions;
use crate::theme;
use egui::{Color32, CornerRadius, Margin, RichText, Stroke, Vec2};
use rona_core::rona::{EasingKind, RonaBody, TransitionKind};
use rona_reel::ReelWorkspace;

fn cached_transitions() -> &'static [rona_core::rona::RonaPackage] {
    static CACHE: std::sync::OnceLock<Vec<rona_core::rona::RonaPackage>> =
        std::sync::OnceLock::new();
    CACHE.get_or_init(crate::ronafiles::transitions::builtin_transitions)
}

fn transition_spec(pkg: &rona_core::rona::RonaPackage) -> (TransitionKind, f32) {
    match &pkg.root.body {
        RonaBody::Transition {
            kind,
            direction_deg,
            ..
        } => (*kind, *direction_deg),
        _ => (TransitionKind::Crossfade, 0.0),
    }
}

pub fn show(ui: &mut egui::Ui, workspace: &ReelWorkspace, actions: &mut ReelActions) {
    let dur_id = ui.id().with("transition_default_dur");
    let easing_idx_id = ui.id().with("transition_default_easing");
    let sel_idx_id = ui.id().with("transition_selected_idx");

    let mut dur = ui
        .ctx()
        .data(|d| d.get_temp::<f64>(dur_id).unwrap_or(0.5));
    let mut easing_idx = ui
        .ctx()
        .data(|d| d.get_temp::<usize>(easing_idx_id).unwrap_or(0));
    let mut sel_idx = ui
        .ctx()
        .data(|d| d.get_temp::<usize>(sel_idx_id).unwrap_or(0));

    let easing_opts = [
        (EasingKind::EaseInOutCubic, "Smooth (EaseInOutCubic)"),
        (EasingKind::Linear, "Linear"),
        (EasingKind::EaseOutCubic, "Ease Out"),
        (EasingKind::EaseInCubic, "Ease In"),
    ];
    let transitions = cached_transitions();
    if easing_idx >= easing_opts.len() {
        easing_idx = 0;
    }
    if sel_idx >= transitions.len() {
        sel_idx = 0;
    }

    let has_active_video = workspace
        .find_active_video_clip(workspace.current_time)
        .is_some();

    let selected_trans = workspace
        .selected_clip_id
        .and_then(|id| workspace.find_clip(id))
        .and_then(|(_, c)| {
            if let RonaBody::Transition { kind, duration, .. } = &c.body {
                Some((c.name.clone(), *kind, *duration))
            } else {
                None
            }
        });

    panel_footer(ui, "transition_panel_footer", |ui| {
        ui.add_enabled_ui(has_active_video, |ui| {
            let chosen = &transitions[sel_idx];
            let (chosen_kind, chosen_dir) = transition_spec(chosen);
            if ui
                .add(
                    egui::Button::new(
                        RichText::new(format!("Terapkan {}", chosen.manifest.name))
                            .size(12.0)
                            .strong()
                            .color(theme::PRIMARY_FOREGROUND),
                    )
                    .fill(theme::PRIMARY)
                    .stroke(Stroke::new(1.0, theme::PRIMARY_HOVER))
                    .min_size(Vec2::new(ui.available_width(), 32.0))
                    .corner_radius(CornerRadius::same(theme::RADIUS_MD)),
                )
                .clicked()
            {
                actions.add_transition_clip = Some((
                    chosen.manifest.name.clone(),
                    chosen_kind,
                    dur,
                    chosen_dir,
                    easing_opts[easing_idx].0.clone(),
                ));
            }
        });
        if !has_active_video {
            ui.add_space(4.0);
            ui.label(
                RichText::new(
                    "Arahkan playhead ke klip Video di Track Video untuk menerapkan transisi.",
                )
                .size(10.5)
                .color(theme::SUBTLE_FOREGROUND),
            );
        }
    });

    panel_content(ui, "transition_panel_scroll", |ui, avail_w| {
        ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Wrap);

        if let Some((name, kind, cur_dur)) = selected_trans {
            section_card(ui, avail_w, |ui| {
                ui.label(
                    RichText::new(format!("Transisi Terpilih: {name}"))
                        .size(11.5)
                        .strong()
                        .color(theme::SPARK_INK),
                );
                ui.label(
                    RichText::new(format!("Tipe: {:?} · Durasi: {:.2}s", kind, cur_dur))
                        .size(10.5)
                        .color(theme::MUTED_FOREGROUND),
                );
            });
        }

        // Grid 2 kolom card transisi ala ../lab dengan pratinjau animasi 16:9
        panel_title(ui, "Jenis Transisi");

                    let gap = 8.0;
                    let card_w = ((avail_w - 6.0 - gap) * 0.5).max(80.0);
                    let preview_h = (card_w - 10.0) * 9.0 / 16.0;
                    let card_h = preview_h + 30.0;
                    let now_sec = ui.input(|i| i.time);

                    for pair in transitions.chunks(2) {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = gap;
                            for (offset, item) in pair.iter().enumerate() {
                                let (item_kind, item_dir) = transition_spec(item);
                                let idx = transitions
                                    .iter()
                                    .position(|t| t.manifest.id == item.manifest.id)
                                    .unwrap_or(offset);
                                let is_sel = sel_idx == idx;
                                let (card_rect, resp) = ui.allocate_exact_size(
                                    Vec2::new(card_w, card_h),
                                    egui::Sense::click(),
                                );
                                let hovered = resp.hovered();
                                if hovered || is_sel {
                                    ui.ctx().request_repaint();
                                }
                                if hovered {
                                    ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                                }

                                let bg = if is_sel {
                                    theme::ACCENT_ACTIVE
                                } else if hovered {
                                    theme::CARD_HOVER
                                } else {
                                    theme::CARD
                                };
                                let border = if is_sel {
                                    theme::PRIMARY
                                } else if hovered {
                                    theme::BORDER_HOVER
                                } else {
                                    theme::BORDER
                                };
                                ui.painter().rect(
                                    card_rect,
                                    CornerRadius::same(theme::RADIUS_MD),
                                    bg,
                                    Stroke::new(if is_sel { 1.5 } else { 1.0 }, border),
                                    egui::StrokeKind::Inside,
                                );

                                let thumb_rect = egui::Rect::from_min_size(
                                    egui::pos2(card_rect.min.x + 5.0, card_rect.min.y + 5.0),
                                    Vec2::new(card_w - 10.0, preview_h),
                                );
                                let progress = if hovered || is_sel {
                                    ((now_sec % 1.4) / 1.4) as f32
                                } else {
                                    0.35
                                };
                                draw_transition_preview(
                                    ui.painter(),
                                    thumb_rect,
                                    item_kind,
                                    item_dir,
                                    progress,
                                );

                                ui.painter().text(
                                    egui::pos2(card_rect.min.x + 8.0, thumb_rect.max.y + 12.0),
                                    egui::Align2::LEFT_CENTER,
                                    &item.manifest.name,
                                    egui::FontId::proportional(11.0),
                                    if is_sel {
                                        theme::FOREGROUND
                                    } else {
                                        theme::MUTED_FOREGROUND
                                    },
                                );

                                if resp.clicked() {
                                    sel_idx = idx;
                                    if has_active_video {
                                        actions.add_transition_clip = Some((
                                            item.manifest.name.clone(),
                                            item_kind,
                                            dur,
                                            item_dir,
                                            easing_opts[easing_idx].0.clone(),
                                        ));
                                    }
                                }
                            }
                        });
                    }

                    section_card(ui, avail_w, |ui| {
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new("Durasi Transisi")
                                    .size(11.0)
                                    .color(theme::MUTED_FOREGROUND),
                            );
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    ui.add(
                                        egui::DragValue::new(&mut dur)
                                            .range(0.15..=3.0)
                                            .speed(0.05)
                                            .suffix(" dtk")
                                            .max_decimals(2),
                                    );
                                },
                            );
                        });
                        let mut dur_f32 = dur as f32;
                        ui.spacing_mut().slider_width = (avail_w - 28.0).max(80.0);
                        if ui
                            .add(
                                egui::Slider::new(&mut dur_f32, 0.15..=3.0)
                                    .show_value(false)
                                    .trailing_fill(true),
                            )
                            .changed()
                        {
                            dur = dur_f32 as f64;
                        }

                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new("Kurva")
                                    .size(11.0)
                                    .color(theme::MUTED_FOREGROUND),
                            );
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    egui::ComboBox::from_id_salt("trans_easing_cb")
                                        .width(148.0)
                                        .selected_text(easing_opts[easing_idx].1)
                                        .show_ui(ui, |ui| {
                                            for (idx, (_, lbl)) in easing_opts.iter().enumerate() {
                                                ui.selectable_value(&mut easing_idx, idx, *lbl);
                                            }
                                        });
                                },
                            );
                        });
                    });
    });

    ui.ctx().data_mut(|d| {
        d.insert_temp(dur_id, dur);
        d.insert_temp(easing_idx_id, easing_idx);
        d.insert_temp(sel_idx_id, sel_idx);
    });
}

fn draw_scene_a(p: &egui::Painter, rect: egui::Rect, alpha: f32) {
    let a = (alpha.clamp(0.0, 1.0) * 255.0).round() as u8;
    p.rect_filled(
        rect,
        CornerRadius::same(4),
        Color32::from_rgba_unmultiplied(49, 46, 129, a),
    );
    p.circle_filled(
        egui::pos2(rect.min.x + rect.width() * 0.3, rect.min.y + rect.height() * 0.38),
        rect.height() * 0.14,
        Color32::from_rgba_unmultiplied(251, 191, 36, a),
    );
    p.text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        "A",
        egui::FontId::proportional(13.0),
        Color32::from_rgba_unmultiplied(255, 255, 255, a),
    );
}

fn draw_scene_b(p: &egui::Painter, rect: egui::Rect, alpha: f32) {
    let a = (alpha.clamp(0.0, 1.0) * 255.0).round() as u8;
    p.rect_filled(
        rect,
        CornerRadius::same(4),
        Color32::from_rgba_unmultiplied(15, 118, 110, a),
    );
    p.circle_filled(
        egui::pos2(rect.min.x + rect.width() * 0.72, rect.min.y + rect.height() * 0.38),
        rect.height() * 0.14,
        Color32::from_rgba_unmultiplied(56, 189, 248, a),
    );
    p.text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        "B",
        egui::FontId::proportional(13.0),
        Color32::from_rgba_unmultiplied(255, 255, 255, a),
    );
}

fn draw_transition_preview(
    painter: &egui::Painter,
    rect: egui::Rect,
    kind: TransitionKind,
    dir_deg: f32,
    t: f32,
) {
    let p = painter.with_clip_rect(rect);
    let t = t.clamp(0.0, 1.0);
    match kind {
        TransitionKind::Crossfade | TransitionKind::Blur => {
            draw_scene_a(&p, rect, 1.0);
            draw_scene_b(&p, rect, t);
        }
        TransitionKind::DipToBlack => {
            if t < 0.5 {
                draw_scene_a(&p, rect, 1.0);
                p.rect_filled(
                    rect,
                    CornerRadius::same(4),
                    Color32::from_black_alpha(((t * 2.0) * 255.0).round() as u8),
                );
            } else {
                draw_scene_b(&p, rect, 1.0);
                p.rect_filled(
                    rect,
                    CornerRadius::same(4),
                    Color32::from_black_alpha((((1.0 - t) * 2.0) * 255.0).round() as u8),
                );
            }
        }
        TransitionKind::DipToWhite => {
            if t < 0.5 {
                draw_scene_a(&p, rect, 1.0);
                p.rect_filled(
                    rect,
                    CornerRadius::same(4),
                    Color32::from_white_alpha(((t * 2.0) * 255.0).round() as u8),
                );
            } else {
                draw_scene_b(&p, rect, 1.0);
                p.rect_filled(
                    rect,
                    CornerRadius::same(4),
                    Color32::from_white_alpha((((1.0 - t) * 2.0) * 255.0).round() as u8),
                );
            }
        }
        TransitionKind::Wipe => {
            draw_scene_a(&p, rect, 1.0);
            let w = rect.width() * t;
            let clip_b = if dir_deg > 90.0 && dir_deg < 270.0 {
                egui::Rect::from_min_max(
                    egui::pos2(rect.max.x - w, rect.min.y),
                    rect.max,
                )
            } else {
                egui::Rect::from_min_size(rect.min, Vec2::new(w, rect.height()))
            };
            let pb = p.with_clip_rect(clip_b);
            draw_scene_b(&pb, rect, 1.0);
        }
        TransitionKind::Slide | TransitionKind::Push => {
            draw_scene_a(&p, rect, 1.0);
            let offset_x = rect.width() * (1.0 - t);
            let b_rect = rect.translate(egui::vec2(offset_x, 0.0));
            draw_scene_b(&p, b_rect, 1.0);
        }
        TransitionKind::ZoomIn => {
            draw_scene_a(&p, rect, 1.0 - t * 0.5);
            let s = 0.35 + 0.65 * t;
            let b_rect = egui::Rect::from_center_size(rect.center(), rect.size() * s);
            draw_scene_b(&p, b_rect, t);
        }
        TransitionKind::ZoomOut => {
            draw_scene_b(&p, rect, 1.0);
            let s = (1.0 - t).max(0.05);
            let a_rect = egui::Rect::from_center_size(rect.center(), rect.size() * s);
            draw_scene_a(&p, a_rect, s);
        }
        TransitionKind::Glitch => {
            draw_scene_a(&p, rect, 1.0 - t);
            let shift = ((t * 18.0).sin() * 6.0) as f32;
            draw_scene_b(&p, rect.translate(egui::vec2(shift, 0.0)), t);
        }
        TransitionKind::CustomWgsl => {
            draw_scene_a(&p, rect, 1.0);
        }
    }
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
