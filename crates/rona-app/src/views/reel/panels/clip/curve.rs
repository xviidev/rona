use crate::components::button::subtle_button;
use crate::components::panel::{panel_content, panel_title};
use crate::state::{ReelActions, ReelUiState};
use crate::theme;
use egui::{Color32, CornerRadius, Margin, Pos2, RichText, Stroke, Vec2};
use rona_core::{apply_easing, EasingKind, Rona, RonaBody};
use rona_reel::ReelWorkspace;
use uuid::Uuid;

/// Menemukan keyframe aktif (di playhead atau keyframe sebelum playhead pada segmen animasi)
/// agar tombol kurva di toolbar dan panel kanan selalu sinkron.
pub fn active_keyframe_ease_target(
    workspace: &ReelWorkspace,
) -> Option<(usize, Uuid, f64, EasingKind)> {
    let sel_id = workspace.selected_clip_id?;
    let (t_idx, clip) = workspace.find_clip(sel_id)?;
    let is_visual_clip = !matches!(clip.body, RonaBody::Transition { .. } | RonaBody::Audio { .. });
    if !is_visual_clip || clip.anim.keyframes.is_empty() {
        return None;
    }

    let local_t = (workspace.current_time - clip.timing.start).max(0.0);
    if let Some(kf) = clip
        .anim
        .keyframes
        .iter()
        .find(|k| (k.time - local_t).abs() <= 0.05)
    {
        return Some((t_idx, clip.id, kf.time, kf.easing.clone()));
    }

    let prev = clip
        .anim
        .keyframes
        .iter()
        .filter(|k| k.time < local_t)
        .max_by(|a, b| a.time.total_cmp(&b.time));
    let has_next = clip.anim.keyframes.iter().any(|k| k.time > local_t);
    if let (Some(kf), true) = (prev, has_next) {
        return Some((t_idx, clip.id, kf.time, kf.easing.clone()));
    }
    None
}

fn curve_presets() -> &'static [(EasingKind, &'static str)] {
    &[
        (EasingKind::Linear, "Linear"),
        (EasingKind::EaseIn, "Ease In"),
        (EasingKind::EaseOut, "Ease Out"),
        (EasingKind::EaseInOut, "Ease In Out"),
        (EasingKind::EaseOutCubic, "Smooth Out"),
        (EasingKind::EaseOutBack, "Overshoot"),
        (EasingKind::EaseOutBounce, "Bounce"),
        (EasingKind::EaseOutElastic, "Elastic"),
        (EasingKind::Spring, "Spring"),
        (EasingKind::Hold, "Hold (Step)"),
    ]
}

/// Panel kanan khusus pemilihan kurva easing keyframe (tanpa panel_section yang bisa dilipat).
#[allow(clippy::too_many_arguments)]
pub(super) fn show(
    ui: &mut egui::Ui,
    ui_state: &mut ReelUiState,
    t_idx: usize,
    clip: &Rona,
    kf_time: f64,
    cur_easing: &EasingKind,
    actions: &mut ReelActions,
) {
    // Baris header ringkas: posisi keyframe + tombol selesai (tanpa nama file)
    egui::Frame::NONE
        .inner_margin(Margin {
            left: 14,
            right: 14,
            top: 2,
            bottom: 8,
        })
        .show(ui, |ui| {
            let row_w = ui.available_width();
            ui.allocate_ui_with_layout(
                Vec2::new(row_w, 24.0),
                egui::Layout::right_to_left(egui::Align::Center),
                |ui| {
                    ui.set_min_width(row_w);
                    ui.set_max_width(row_w);
                    if subtle_button(ui, "Selesai") {
                        ui_state.keyframe_curve_mode = false;
                    }
                    ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                        ui.add(
                            egui::Label::new(
                                RichText::new(format!("Keyframe · {:.2} dtk", kf_time))
                                    .size(11.5)
                                    .color(theme::MUTED_FOREGROUND),
                            )
                            .truncate(),
                        );
                    });
                },
            );
        });

    let sep_rect = ui.available_rect_before_wrap();
    ui.painter().line_segment(
        [sep_rect.left_top(), sep_rect.right_top()],
        Stroke::new(1.0, theme::BORDER),
    );

    panel_content(ui, ("keyframe_curve_scroll", clip.id), |ui, avail_w| {
        panel_title(ui, "Pilihan Kurva");
        let gap = 8.0;
        let card_w = ((avail_w - gap) * 0.5).floor().max(80.0);
        let card_h = 68.0;

        for pair in curve_presets().chunks(2) {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = gap;
                for (ek, label) in pair {
                    let selected = cur_easing == ek;
                    if draw_curve_card(ui, Vec2::new(card_w, card_h), ek, label, selected) {
                        actions.set_keyframe_easing =
                            Some((t_idx, clip.id, kf_time, ek.clone()));
                    }
                }
            });
        }
    });
}

fn draw_curve_card(
    ui: &mut egui::Ui,
    size: Vec2,
    easing: &EasingKind,
    label: &str,
    selected: bool,
) -> bool {
    let (rect, resp) = ui.allocate_exact_size(size, egui::Sense::click());
    let hovered = resp.hovered();

    let bg = if selected {
        theme::ACCENT_ACTIVE
    } else if hovered {
        theme::HOVER_SURFACE
    } else {
        theme::INPUT
    };
    let border = if selected {
        theme::PRIMARY
    } else if hovered {
        theme::SUBTLE_FOREGROUND
    } else {
        theme::BORDER
    };

    let p = ui.painter();
    p.rect(
        rect,
        CornerRadius::same(theme::RADIUS_SM),
        bg,
        Stroke::new(1.0, border),
        egui::StrokeKind::Inside,
    );

    let graph_rect = egui::Rect::from_min_max(
        Pos2::new(rect.min.x + 12.0, rect.min.y + 10.0),
        Pos2::new(rect.max.x - 12.0, rect.max.y - 24.0),
    );
    p.line_segment(
        [graph_rect.left_bottom(), graph_rect.right_top()],
        Stroke::new(1.0, Color32::from_white_alpha(20)),
    );

    let steps = 24usize;
    let mut pts = Vec::with_capacity(steps + 1);
    for i in 0..=steps {
        let t = i as f32 / steps as f32;
        let v = apply_easing(easing, t).clamp(-0.25, 1.25);
        let x = graph_rect.min.x + t * graph_rect.width();
        let y = graph_rect.max.y - v * graph_rect.height();
        pts.push(Pos2::new(x, y));
    }
    let curve_col = if selected {
        theme::PRIMARY
    } else if hovered {
        theme::FOREGROUND
    } else {
        theme::HOVER_TEXT
    };
    p.add(egui::Shape::line(pts, Stroke::new(1.75, curve_col)));

    let text_col = if selected {
        theme::FOREGROUND
    } else if hovered {
        Color32::WHITE
    } else {
        theme::MUTED_FOREGROUND
    };
    p.text(
        Pos2::new(rect.center().x, rect.max.y - 11.0),
        egui::Align2::CENTER_CENTER,
        label,
        egui::FontId::proportional(10.5),
        text_col,
    );

    if hovered {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    resp.clicked()
}
