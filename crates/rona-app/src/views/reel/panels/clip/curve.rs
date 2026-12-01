use crate::components::button::subtle_button;
use crate::components::card::preview_grid_card;
use crate::components::panel::{panel_content, panel_title};
use crate::state::{ReelActions, ReelUiState};
use crate::theme;
use egui::{Color32, CornerRadius, Margin, Pos2, RichText, Stroke, Vec2};
use rona_core::{apply_easing, EasingKind, RonaBody, TransitionKind};
use rona_reel::ReelWorkspace;
use uuid::Uuid;

/// Target aktif yang bisa diatur kurva easing-nya lewat tombol kurva di toolbar & panel kanan.
#[derive(Debug, Clone)]
pub enum CurveTarget {
    Keyframe {
        track_idx: usize,
        clip_id: Uuid,
        kf_time: f64,
        easing: EasingKind,
    },
    Transition {
        track_idx: usize,
        clip_id: Uuid,
        kind: TransitionKind,
        duration: f64,
        direction_deg: f32,
        easing: EasingKind,
        custom_wgsl: Option<String>,
    },
}

impl CurveTarget {
    pub fn panel_title(&self) -> &'static str {
        match self {
            Self::Keyframe { .. } => "Kurva Keyframe",
            Self::Transition { .. } => "Kurva Transisi",
        }
    }

    pub fn current_easing(&self) -> &EasingKind {
        match self {
            Self::Keyframe { easing, .. } | Self::Transition { easing, .. } => easing,
        }
    }

    fn clip_id(&self) -> Uuid {
        match self {
            Self::Keyframe { clip_id, .. } | Self::Transition { clip_id, .. } => *clip_id,
        }
    }
}

/// Menemukan target kurva aktif untuk toolbar & panel kanan:
/// 1. Jika klip terpilih adalah `Transition` -> aktifkan kurva transisi.
/// 2. Jika klip visual terpilih punya keyframe di playhead atau segmen animasi -> aktifkan kurva keyframe.
/// 3. Jika playhead sedang berada di atas klip `Transition` aktif di Track 1 -> aktifkan kurva transisi tersebut.
pub fn active_curve_target(workspace: &ReelWorkspace) -> Option<CurveTarget> {
    if let Some(sel_id) = workspace.selected_clip_id {
        if let Some((t_idx, clip)) = workspace.find_clip(sel_id) {
            if let RonaBody::Transition {
                kind,
                duration,
                direction_deg,
                easing,
                custom_wgsl,
                ..
            } = &clip.body
            {
                let dur = clip.timing.duration.unwrap_or(*duration).max(0.1);
                return Some(CurveTarget::Transition {
                    track_idx: t_idx,
                    clip_id: clip.id,
                    kind: *kind,
                    duration: dur,
                    direction_deg: *direction_deg,
                    easing: easing.clone(),
                    custom_wgsl: custom_wgsl.clone(),
                });
            }

            let is_visual_clip =
                !matches!(clip.body, RonaBody::Transition { .. } | RonaBody::Audio { .. });
            if is_visual_clip && !clip.anim.keyframes.is_empty() {
                let local_t = (workspace.current_time - clip.timing.start).max(0.0);
                if let Some(kf) = clip
                    .anim
                    .keyframes
                    .iter()
                    .find(|k| (k.time - local_t).abs() <= 0.05)
                {
                    return Some(CurveTarget::Keyframe {
                        track_idx: t_idx,
                        clip_id: clip.id,
                        kf_time: kf.time,
                        easing: kf.easing.clone(),
                    });
                }

                let prev = clip
                    .anim
                    .keyframes
                    .iter()
                    .filter(|k| k.time < local_t)
                    .max_by(|a, b| a.time.total_cmp(&b.time));
                let has_next = clip.anim.keyframes.iter().any(|k| k.time > local_t);
                if let (Some(kf), true) = (prev, has_next) {
                    return Some(CurveTarget::Keyframe {
                        track_idx: t_idx,
                        clip_id: clip.id,
                        kf_time: kf.time,
                        easing: kf.easing.clone(),
                    });
                }
            }
        }
    }

    // Fallback: cek apakah playhead saat ini berada di dalam segmen transisi aktif pada Track 1
    let time = workspace.current_time;
    if let Some(video_track) = workspace.primary_video_track_idx().and_then(|i| workspace.track(i)) {
        if video_track.timing.visible {
            for clip in &video_track.children {
                if !clip.timing.visible {
                    continue;
                }
                if let RonaBody::Transition {
                    kind,
                    duration,
                    direction_deg,
                    easing,
                    custom_wgsl,
                    ..
                } = &clip.body
                {
                    let dur = clip.timing.duration.unwrap_or(*duration).max(0.01);
                    if time >= clip.timing.start && time <= clip.timing.start + dur {
                        return Some(CurveTarget::Transition {
                            track_idx: 1,
                            clip_id: clip.id,
                            kind: *kind,
                            duration: dur,
                            direction_deg: *direction_deg,
                            easing: easing.clone(),
                            custom_wgsl: custom_wgsl.clone(),
                        });
                    }
                }
            }
        }
    }

    None
}

fn curve_presets() -> Vec<(EasingKind, &'static str)> {
    vec![
        (EasingKind::Linear, "Linear"),
        (EasingKind::EaseIn, "Ease In"),
        (EasingKind::EaseOut, "Ease Out"),
        (EasingKind::EaseInOut, "Ease In Out"),
        (EasingKind::EaseInCubic, "Cubic In"),
        (EasingKind::EaseOutCubic, "Smooth Out"),
        (EasingKind::EaseInOutCubic, "Cubic In Out"),
        (EasingKind::CubicBezier([0.22, 1.0, 0.36, 1.0]), "Expo Out"),
        (EasingKind::CubicBezier([0.65, 0.0, 0.35, 1.0]), "Smooth S"),
        (EasingKind::EaseInBack, "Anticipate"),
        (EasingKind::EaseOutBack, "Overshoot"),
        (EasingKind::EaseInOutBack, "Back In Out"),
        (EasingKind::EaseOutBounce, "Bounce"),
        (EasingKind::EaseOutElastic, "Elastic"),
        (EasingKind::Spring, "Spring"),
        (
            EasingKind::Steps {
                count: 4,
                jump_start: false,
            },
            "Steps (4)",
        ),
        (EasingKind::Hold, "Hold (Step)"),
    ]
}

/// Panel kanan khusus pemilihan kurva easing untuk Keyframe maupun Transisi (tanpa panel_section yang bisa terlipat).
pub(super) fn show(
    ui: &mut egui::Ui,
    ui_state: &mut ReelUiState,
    target: &CurveTarget,
    actions: &mut ReelActions,
) {
    let subtitle = match target {
        CurveTarget::Keyframe { kf_time, .. } => format!("Keyframe · {:.2} dtk", kf_time),
        CurveTarget::Transition { duration, .. } => format!("Transisi · {:.2} dtk", duration),
    };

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
                                RichText::new(&subtitle)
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

    let cur_easing = target.current_easing();
    let presets = curve_presets();
    let now_sec = ui.ctx().input(|i| i.time);

    panel_content(ui, ("keyframe_curve_scroll", target.clip_id()), |ui, avail_w| {
        panel_title(ui, "Pilihan Kurva");
        let gap = 8.0;
        let card_w = ((avail_w - gap) * 0.5).floor().max(80.0);
        let preview_h = 54.0;

        for pair in presets.chunks(2) {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = gap;
                for (ek, label) in pair {
                    let selected = cur_easing == ek;
                    let resp = preview_grid_card(
                        ui,
                        card_w,
                        preview_h,
                        label,
                        selected,
                        |painter, thumb_rect, animate| {
                            if animate {
                                painter.ctx().request_repaint();
                            }
                            let play_t = if animate {
                                Some(((now_sec % 1.4) / 1.4) as f32)
                            } else {
                                None
                            };
                            draw_curve_preview(painter, thumb_rect, ek, selected, play_t);
                        },
                    );
                    if resp.clicked() {
                        match target {
                            CurveTarget::Keyframe {
                                track_idx,
                                clip_id,
                                kf_time,
                                ..
                            } => {
                                actions.set_keyframe_easing =
                                    Some((*track_idx, *clip_id, *kf_time, ek.clone()));
                            }
                            CurveTarget::Transition {
                                track_idx,
                                clip_id,
                                kind,
                                duration,
                                direction_deg,
                                custom_wgsl,
                                ..
                            } => {
                                actions.update_transition_clip = Some((
                                    *track_idx,
                                    *clip_id,
                                    *kind,
                                    *duration,
                                    *direction_deg,
                                    ek.clone(),
                                    custom_wgsl.clone(),
                                ));
                            }
                        }
                    }
                }
            });
        }
    });
}

fn draw_curve_preview(
    painter: &egui::Painter,
    rect: egui::Rect,
    easing: &EasingKind,
    selected: bool,
    play_t: Option<f32>,
) {
    let p = painter.with_clip_rect(rect);
    // Panggung gelap seragam dengan kartu Animasi & Transisi
    p.rect_filled(rect, CornerRadius::same(4), Color32::from_rgb(18, 18, 28));

    let graph = egui::Rect::from_min_max(
        Pos2::new(rect.min.x + 12.0, rect.min.y + 10.0),
        Pos2::new(rect.max.x - 12.0, rect.max.y - 10.0),
    );

    // Grid koordinat halus 4x4 + garis batas y=0 & y=1
    let grid_col = Color32::from_white_alpha(12);
    for step in 1..4 {
        let f = step as f32 / 4.0;
        let gx = graph.min.x + graph.width() * f;
        let gy = graph.min.y + graph.height() * f;
        p.line_segment([Pos2::new(gx, graph.min.y), Pos2::new(gx, graph.max.y)], Stroke::new(1.0, grid_col));
        p.line_segment([Pos2::new(graph.min.x, gy), Pos2::new(graph.max.x, gy)], Stroke::new(1.0, grid_col));
    }
    p.rect_stroke(
        graph,
        CornerRadius::ZERO,
        Stroke::new(1.0, Color32::from_white_alpha(18)),
        egui::StrokeKind::Inside,
    );
    // Garis diagonal referensi Linear tipis
    p.line_segment(
        [graph.left_bottom(), graph.right_top()],
        Stroke::new(1.0, Color32::from_white_alpha(20)),
    );

    // Sample kurva halus 36 segmen memakai rona_core::apply_easing
    let steps = 36usize;
    let mut pts = Vec::with_capacity(steps + 1);
    for i in 0..=steps {
        let t = i as f32 / steps as f32;
        let v = apply_easing(easing, t).clamp(-0.22, 1.22);
        let x = graph.min.x + t * graph.width();
        let y = graph.max.y - v * graph.height();
        pts.push(Pos2::new(x, y));
    }

    // Dual-pass glow + garis kurva tajam
    let glow_col = if selected {
        Color32::from_rgba_unmultiplied(129, 140, 248, 70)
    } else {
        Color32::from_rgba_unmultiplied(99, 102, 241, 45)
    };
    let line_col = if selected {
        Color32::from_rgb(165, 180, 252)
    } else {
        Color32::from_rgb(129, 140, 248)
    };
    p.add(egui::Shape::line(pts.clone(), Stroke::new(4.5, glow_col)));
    p.add(egui::Shape::line(pts, Stroke::new(2.0, line_col)));

    // Titik jangkar awal (0,0) & akhir (1,1)
    let anchor_col = Color32::from_rgb(224, 231, 255);
    p.circle_filled(graph.left_bottom(), 2.3, anchor_col);
    p.circle_filled(graph.right_top(), 2.3, anchor_col);

    // Saat hover: titik amber bercahaya meluncur mengikuti akselerasi kurva asli
    if let Some(t) = play_t {
        let v = apply_easing(easing, t).clamp(-0.22, 1.22);
        let px = graph.min.x + t * graph.width();
        let py = graph.max.y - v * graph.height();
        let dot = Pos2::new(px, py);
        p.line_segment(
            [Pos2::new(px, graph.min.y), Pos2::new(px, graph.max.y)],
            Stroke::new(1.0, Color32::from_rgba_unmultiplied(251, 191, 36, 55)),
        );
        p.circle_filled(dot, 5.5, Color32::from_rgba_unmultiplied(251, 191, 36, 75));
        p.circle_filled(dot, 2.8, Color32::from_rgb(251, 191, 36));
    }
}
