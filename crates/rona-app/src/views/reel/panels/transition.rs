use crate::components::card::preview_grid_card;
use crate::components::panel::{panel_content, panel_footer};
use crate::components::slider::stacked_slider_row;
use crate::state::ReelActions;
use crate::theme;
use egui::{Color32, CornerRadius, Pos2, RichText, Stroke, Vec2};
use rona_core::{EasingKind, RonaBody, TransitionKind};
use rona_reel::ReelWorkspace;

fn cached_transitions() -> &'static [rona_core::RonaPackage] {
    static CACHE: std::sync::OnceLock<Vec<rona_core::RonaPackage>> =
        std::sync::OnceLock::new();
    CACHE.get_or_init(rona_files::transitions::builtin_transitions)
}

fn transition_spec(pkg: &rona_core::RonaPackage) -> (TransitionKind, f32) {
    match &pkg.root.body {
        RonaBody::Transition {
            kind,
            direction_deg,
            ..
        } => (*kind, *direction_deg),
        _ => (TransitionKind::Crossfade, 0.0),
    }
}

/// Panel kanan Transisi terpadu: daftar grid transisi di atas + kontrol Durasi/Arah/WGSL sebagai `panel_footer`.
pub fn show(
    ui: &mut egui::Ui,
    has_boundary: bool,
    workspace: &ReelWorkspace,
    actions: &mut ReelActions,
) {
    let transitions = cached_transitions();
    let has_active_video = has_boundary
        || workspace
            .find_active_video_clip(workspace.current_time)
            .is_some();

    let active_clip = workspace
        .selected_clip_id
        .and_then(|id| workspace.find_clip(id))
        .filter(|(_, c)| matches!(c.body, RonaBody::Transition { .. }));

    let active_tr = active_clip.and_then(|(t_idx, c)| match &c.body {
        RonaBody::Transition {
            kind,
            direction_deg,
            ..
        } => Some((t_idx, c.id, *kind, *direction_deg)),
        _ => None,
    });

    // Kontrol Transisi disematkan sebagai panel_footer di bagian bawah Panel Kanan
    if let Some((t_idx, clip)) = active_clip {
        if let RonaBody::Transition {
            kind,
            duration,
            direction_deg,
            easing,
            custom_wgsl,
            ..
        } = &clip.body
        {
            panel_footer(ui, ("transition_controls_footer", clip.id), |ui| {
                let mut cur_dur = *duration as f32;
                let mut cur_dir = *direction_deg;
                let mut cur_wgsl = custom_wgsl.clone().unwrap_or_default();
                let mut changed = false;

                if stacked_slider_row(ui, "Durasi", &mut cur_dur, 0.15..=4.0, " dtk", 2) {
                    changed = true;
                }

                if matches!(
                    kind,
                    TransitionKind::Wipe | TransitionKind::Slide | TransitionKind::Push
                ) && stacked_slider_row(ui, "Arah", &mut cur_dir, 0.0..=360.0, "°", 0)
                {
                    changed = true;
                }

                if *kind == TransitionKind::CustomWgsl {
                    ui.label(
                        RichText::new("Shader WGSL Kustom")
                            .size(10.5)
                            .color(theme::MUTED_FOREGROUND),
                    );
                    if ui
                        .add(
                            egui::TextEdit::multiline(&mut cur_wgsl)
                                .code_editor()
                                .desired_rows(5)
                                .desired_width(ui.available_width()),
                        )
                        .changed()
                    {
                        changed = true;
                    }
                }

                if changed {
                    let wgsl_opt =
                        if *kind == TransitionKind::CustomWgsl && !cur_wgsl.trim().is_empty() {
                            Some(cur_wgsl)
                        } else {
                            None
                        };
                    actions.update_transition_clip = Some((
                        t_idx,
                        clip.id,
                        *kind,
                        cur_dur as f64,
                        cur_dir,
                        easing.clone(),
                        wgsl_opt,
                    ));
                }
            });
        }
    }

    enum GridEntry<'a> {
        None,
        Preset(&'a rona_core::RonaPackage),
    }

    let mut entries = Vec::with_capacity(transitions.len() + 1);
    entries.push(GridEntry::None);
    for pkg in transitions {
        entries.push(GridEntry::Preset(pkg));
    }

    let now_sec = ui.ctx().input(|i| i.time);
    panel_content(ui, "transition_panel_scroll", |ui, avail_w| {
        let gap = 8.0;
        let card_w = ((avail_w - gap) * 0.5).floor().max(90.0);
        let preview_h = 54.0;

        for pair in entries.chunks(2) {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = gap;
                for entry in pair {
                    match entry {
                        GridEntry::None => {
                            let is_sel = active_tr.is_none();
                            let resp = preview_grid_card(
                                ui,
                                card_w,
                                preview_h,
                                "Tidak Ada",
                                is_sel,
                                |painter, thumb_rect, _animate| {
                                    draw_none_transition_preview(painter, thumb_rect);
                                },
                            );
                            if resp.clicked() {
                                if let Some((t_idx, cid, _, _)) = active_tr {
                                    actions.select_clip = Some((t_idx, 0, cid));
                                    actions.remove_clip = true;
                                }
                            }
                        }
                        GridEntry::Preset(item) => {
                            let (item_kind, item_dir) = transition_spec(item);
                            let is_sel = active_tr.is_some_and(|(_, _, k, d)| {
                                k == item_kind && (d - item_dir).abs() < 1.0
                            });
                            let resp = preview_grid_card(
                                ui,
                                card_w,
                                preview_h,
                                &item.manifest.name,
                                is_sel,
                                |painter, thumb_rect, animate| {
                                    if animate {
                                        painter.ctx().request_repaint();
                                    }
                                    let progress = if animate {
                                        ((now_sec % 1.4) / 1.4) as f32
                                    } else {
                                        0.35
                                    };
                                    draw_transition_preview(
                                        painter,
                                        thumb_rect,
                                        item_kind,
                                        item_dir,
                                        progress,
                                    );
                                },
                            );
                            if resp.clicked() && has_active_video {
                                actions.add_transition_clip = Some((
                                    item.manifest.name.clone(),
                                    item_kind,
                                    0.5,
                                    item_dir,
                                    EasingKind::EaseInOutCubic,
                                ));
                            }
                        }
                    }
                }
            });
        }
    });
}

fn draw_none_transition_preview(painter: &egui::Painter, rect: egui::Rect) {
    let p = painter.with_clip_rect(rect);
    p.rect_filled(rect, CornerRadius::same(4), Color32::from_rgb(18, 18, 28));
    let c = rect.center();
    let box_sz = Vec2::new(rect.width() * 0.48, rect.height() * 0.64);
    p.rect(
        egui::Rect::from_center_size(c, box_sz),
        CornerRadius::same(5),
        theme::CARD,
        Stroke::new(1.0, theme::BORDER),
        egui::StrokeKind::Inside,
    );
    p.line_segment(
        [Pos2::new(c.x - 10.0, c.y + 8.0), Pos2::new(c.x + 10.0, c.y - 8.0)],
        Stroke::new(1.5, theme::MUTED_FOREGROUND),
    );
}

fn draw_landscape_scene(
    p: &egui::Painter,
    rect: egui::Rect,
    alpha: f32,
    bg_rgb: [u8; 3],
    hill_rgb: [u8; 3],
    sun_rgb: [u8; 3],
    sun_x_ratio: f32,
    badge: &str,
) {
    let a = (alpha.clamp(0.0, 1.0) * 255.0).round() as u8;
    if a == 0 {
        return;
    }
    let fill = Color32::from_rgba_unmultiplied(bg_rgb[0], bg_rgb[1], bg_rgb[2], a);
    let border = Color32::from_rgba_unmultiplied(199, 210, 254, (a as f32 * 0.45) as u8);
    let hill_col =
        Color32::from_rgba_unmultiplied(hill_rgb[0], hill_rgb[1], hill_rgb[2], (a as f32 * 0.85) as u8);
    let sun_col = Color32::from_rgba_unmultiplied(sun_rgb[0], sun_rgb[1], sun_rgb[2], a);

    p.rect(
        rect,
        CornerRadius::same(4),
        fill,
        Stroke::new(1.0, border),
        egui::StrokeKind::Inside,
    );

    let base_y = rect.max.y - 2.0;
    let hill = vec![
        egui::pos2(rect.min.x + 2.0, base_y),
        egui::pos2(rect.min.x + rect.width() * 0.34, rect.center().y + rect.height() * 0.04),
        egui::pos2(rect.min.x + rect.width() * 0.60, base_y - rect.height() * 0.16),
        egui::pos2(rect.min.x + rect.width() * 0.80, rect.center().y + rect.height() * 0.08),
        egui::pos2(rect.max.x - 2.0, base_y),
    ];
    p.add(egui::Shape::convex_polygon(hill, hill_col, Stroke::NONE));

    p.circle_filled(
        egui::pos2(rect.min.x + rect.width() * sun_x_ratio, rect.min.y + rect.height() * 0.34),
        (rect.height() * 0.13).max(2.5),
        sun_col,
    );

    let badge_rect = egui::Rect::from_min_size(
        egui::pos2(rect.max.x - 18.0, rect.min.y + 4.0),
        Vec2::new(14.0, 13.0),
    );
    p.rect_filled(
        badge_rect,
        CornerRadius::same(3),
        Color32::from_rgba_unmultiplied(15, 15, 24, (a as f32 * 0.65) as u8),
    );
    p.text(
        badge_rect.center(),
        egui::Align2::CENTER_CENTER,
        badge,
        egui::FontId::proportional(9.5),
        Color32::from_rgba_unmultiplied(255, 255, 255, a),
    );
}

fn draw_scene_a(p: &egui::Painter, rect: egui::Rect, alpha: f32) {
    draw_landscape_scene(p, rect, alpha, [49, 46, 129], [56, 189, 248], [251, 191, 36], 0.28, "A");
}

fn draw_scene_b(p: &egui::Painter, rect: egui::Rect, alpha: f32) {
    draw_landscape_scene(p, rect, alpha, [15, 118, 110], [94, 234, 212], [244, 114, 182], 0.70, "B");
}

fn draw_transition_preview(
    painter: &egui::Painter,
    rect: egui::Rect,
    kind: TransitionKind,
    dir_deg: f32,
    t: f32,
) {
    let p = painter.with_clip_rect(rect);
    p.rect_filled(rect, CornerRadius::same(4), Color32::from_rgb(18, 18, 28));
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
                egui::Rect::from_min_max(egui::pos2(rect.max.x - w, rect.min.y), rect.max)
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
            let shift = (t * 18.0).sin() * 6.0;
            draw_scene_b(&p, rect.translate(egui::vec2(shift, 0.0)), t);
        }
        TransitionKind::CustomWgsl => {
            draw_scene_a(&p, rect, 1.0);
        }
    }
}
