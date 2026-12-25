use crate::components::button::subtle_button;
use crate::components::card::preview_grid_card;
use crate::components::input::segmented_group;
use crate::components::panel::{panel_section, panel_title};
use crate::components::slider::stacked_slider_row;
use crate::state::ReelActions;
use crate::theme;
use egui::{Color32, CornerRadius, Pos2, Stroke, Vec2};
use rona_core::{MotionPreset, MotionPresetKind, Rona};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum AnimFilter {
    In = 0,
    Loop = 1,
    Out = 2,
}

pub(super) fn show(
    ui: &mut egui::Ui,
    avail_w: f32,
    t_idx: usize,
    clip: &Rona,
    actions: &mut ReelActions,
) {
    let mut in_p = clip.anim.presets.enter.first().cloned();
    let mut out_p = clip.anim.presets.exit.first().cloned();
    let mut loop_p = clip.anim.presets.active.first().cloned();
    let mut motion_changed = false;

    let in_opts = [
        (MotionPresetKind::None, "Tidak Ada"),
        (MotionPresetKind::FadeIn, "Fade In"),
        (MotionPresetKind::PopIn, "Pop In"),
        (MotionPresetKind::SlideIn, "Slide In"),
        (MotionPresetKind::ZoomIn, "Zoom In"),
        (MotionPresetKind::BlurIn, "Blur In"),
        (MotionPresetKind::WipeIn, "Wipe In"),
        (MotionPresetKind::FlipIn, "Flip In"),
    ];
    let loop_opts = [
        (MotionPresetKind::None, "Tidak Ada"),
        (MotionPresetKind::Pulse, "Pulse"),
        (MotionPresetKind::Float, "Float"),
        (MotionPresetKind::Shake, "Shake"),
        (MotionPresetKind::Spin, "Spin"),
        (MotionPresetKind::Glitch, "Glitch"),
        (MotionPresetKind::Wiggle, "Wiggle"),
        (MotionPresetKind::Bounce, "Bounce"),
        (MotionPresetKind::Blink, "Blink"),
        (MotionPresetKind::Swing, "Swing"),
        (MotionPresetKind::Jello, "Jello"),
    ];
    let out_opts = [
        (MotionPresetKind::None, "Tidak Ada"),
        (MotionPresetKind::FadeOut, "Fade Out"),
        (MotionPresetKind::PopOut, "Pop Out"),
        (MotionPresetKind::SlideOut, "Slide Out"),
        (MotionPresetKind::ZoomOut, "Zoom Out"),
        (MotionPresetKind::BlurOut, "Blur Out"),
        (MotionPresetKind::WipeOut, "Wipe Out"),
        (MotionPresetKind::FlipOut, "Flip Out"),
    ];

    let filter_id = ui.scope_id().with(("anim_filter", clip.id));
    let mut active_filter = ui
        .ctx()
        .data(|d| d.get_temp::<u8>(filter_id))
        .map(|v| match v {
            1 => AnimFilter::Loop,
            2 => AnimFilter::Out,
            _ => AnimFilter::In,
        })
        .unwrap_or(AnimFilter::In);

    // Filter 3 tombol bersambung di bagian atas: In | Loop | Out
    if let Some(sel) = segmented_group(
        ui,
        (clip.id, "anim_filter_seg"),
        &[
            (None, "In", active_filter == AnimFilter::In),
            (None, "Loop", active_filter == AnimFilter::Loop),
            (None, "Out", active_filter == AnimFilter::Out),
        ],
    ) {
        active_filter = match sel {
            1 => AnimFilter::Loop,
            2 => AnimFilter::Out,
            _ => AnimFilter::In,
        };
        ui.ctx()
            .data_mut(|d| d.insert_temp(filter_id, active_filter as u8));
    }

    let cat_label = match active_filter {
        AnimFilter::In => "Masuk (In)",
        AnimFilter::Loop => "Loop",
        AnimFilter::Out => "Keluar (Out)",
    };

    // Header ringkas kategori + tombol Reset jika ada preset aktif
    let has_any = in_p.is_some() || loop_p.is_some() || out_p.is_some();
    ui.allocate_ui_with_layout(
        Vec2::new(avail_w, 20.0),
        egui::Layout::right_to_left(egui::Align::Center),
        |ui| {
            ui.set_min_width(avail_w);
            ui.set_max_width(avail_w);
            ui.add_enabled_ui(has_any, |ui| {
                if subtle_button(ui, "Reset Semua") {
                    in_p = None;
                    out_p = None;
                    loop_p = None;
                    motion_changed = true;
                }
            });
            ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                panel_title(ui, &format!("Preset {cat_label}"));
            });
        },
    );

    let (options, target_preset): (&[(MotionPresetKind, &'static str)], &mut Option<MotionPreset>) =
        match active_filter {
            AnimFilter::In => (&in_opts, &mut in_p),
            AnimFilter::Loop => (&loop_opts, &mut loop_p),
            AnimFilter::Out => (&out_opts, &mut out_p),
        };

    // Grid kartu visual 2 kolom ala panel Transisi
    let cur_kind = target_preset
        .as_ref()
        .map(|p| p.kind)
        .unwrap_or(MotionPresetKind::None);
    let gap = 8.0;
    let card_w = ((avail_w - gap) * 0.5).floor().max(80.0);
    let preview_h = 54.0;
    let now_sec = ui.ctx().input(|i| i.time);

    for pair in options.chunks(2) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            for &(kind, label) in pair {
                let is_sel = cur_kind == kind;
                let resp = preview_grid_card(
                    ui,
                    card_w,
                    preview_h,
                    label,
                    is_sel,
                    |painter, thumb_rect, animate| {
                        if animate && kind != MotionPresetKind::None {
                            painter.ctx().request_repaint();
                        }
                        let progress = if animate {
                            ((now_sec % 1.4) / 1.4) as f32
                        } else {
                            0.42
                        };
                        draw_motion_preview(painter, thumb_rect, kind, progress);
                    },
                );

                if resp.clicked() {
                    if kind == MotionPresetKind::None {
                        *target_preset = None;
                    } else {
                        let dur = target_preset.as_ref().map(|p| p.duration).unwrap_or(0.45);
                        *target_preset = Some(MotionPreset::new(kind).with_duration(dur));
                    }
                    motion_changed = true;
                }
            }
        });
    }

    // Pengaturan parameter preset (tetap tampil dalam keadaan disabled jika memilih "Tidak Ada")
    let is_active = target_preset.is_some();
    let mut reset_cur = false;
    panel_section(
        ui,
        (clip.id, "sec_anim_params", active_filter as u8),
        &format!("Pengaturan {cat_label}"),
        true,
        |ui| {
            ui.add_enabled_ui(is_active, |ui| {
                if subtle_button(ui, "Hapus") {
                    reset_cur = true;
                }
            });
        },
        |ui| {
            let mut dur = target_preset.as_ref().map(|p| p.duration as f32).unwrap_or(0.45);
            let mut delay = target_preset.as_ref().map(|p| p.delay as f32).unwrap_or(0.0);
            let mut intensity = target_preset.as_ref().map(|p| p.intensity).unwrap_or(1.0);
            let mut direction = target_preset.as_ref().map(|p| p.direction_deg).unwrap_or(0.0);
            let show_dir = target_preset.as_ref().is_some_and(|p| {
                matches!(
                    p.kind,
                    MotionPresetKind::SlideIn
                        | MotionPresetKind::SlideOut
                        | MotionPresetKind::WipeIn
                        | MotionPresetKind::WipeOut
                )
            });

            ui.add_enabled_ui(is_active, |ui| {
                if stacked_slider_row(ui, "Durasi", &mut dur, 0.1..=3.0, " dtk", 2) {
                    if let Some(p) = target_preset.as_mut() {
                        p.duration = dur as f64;
                        motion_changed = true;
                    }
                }
                if stacked_slider_row(ui, "Delay", &mut delay, 0.0..=5.0, " dtk", 2) {
                    if let Some(p) = target_preset.as_mut() {
                        p.delay = delay as f64;
                        motion_changed = true;
                    }
                }
                if stacked_slider_row(ui, "Intensitas", &mut intensity, 0.1..=2.5, "x", 2) {
                    if let Some(p) = target_preset.as_mut() {
                        p.intensity = intensity;
                        motion_changed = true;
                    }
                }
                ui.add_enabled_ui(show_dir, |ui| {
                    if stacked_slider_row(ui, "Arah", &mut direction, -180.0..=180.0, "°", 0) {
                        if let Some(p) = target_preset.as_mut() {
                            p.direction_deg = direction;
                            motion_changed = true;
                        }
                    }
                });
            });
        },
    );
    if reset_cur {
        *target_preset = None;
        motion_changed = true;
    }

    if motion_changed {
        actions.set_clip_motion = Some((t_idx, clip.id, in_p, out_p, loop_p));
    }
}

fn draw_motion_box(
    p: &egui::Painter,
    center: Pos2,
    size: Vec2,
    angle_rad: f32,
    alpha: f32,
    tint: Color32,
) {
    let a = (alpha.clamp(0.0, 1.0) * 255.0).round() as u8;
    if a == 0 {
        return;
    }
    let fill = Color32::from_rgba_unmultiplied(tint.r(), tint.g(), tint.b(), a);
    let border = Color32::from_rgba_unmultiplied(199, 210, 254, (a as f32 * 0.55) as u8);
    let accent_sun = Color32::from_rgba_unmultiplied(251, 191, 36, a);
    let horizon_col = Color32::from_rgba_unmultiplied(56, 189, 248, (a as f32 * 0.85) as u8);

    let rot_pt = |pt: Pos2| -> Pos2 {
        if angle_rad.abs() < 0.005 {
            Pos2::new(center.x + pt.x, center.y + pt.y)
        } else {
            let (s, c) = angle_rad.sin_cos();
            Pos2::new(center.x + pt.x * c - pt.y * s, center.y + pt.x * s + pt.y * c)
        }
    };

    let hx = size.x * 0.5;
    let hy = size.y * 0.5;

    if angle_rad.abs() < 0.005 {
        let r = egui::Rect::from_center_size(center, size);
        // Drop shadow halus di bawah kartu mini
        p.rect_filled(
            r.translate(Vec2::new(0.0, 1.5)),
            CornerRadius::same(5),
            Color32::from_rgba_unmultiplied(0, 0, 0, (a as f32 * 0.35) as u8),
        );
        p.rect(
            r,
            CornerRadius::same(5),
            fill,
            Stroke::new(1.0, border),
            egui::StrokeKind::Inside,
        );
        // Siluet gunung / ombak di bagian bawah kartu
        let base_y = r.max.y - 2.0;
        let hill = vec![
            Pos2::new(r.min.x + 2.0, base_y),
            Pos2::new(r.min.x + size.x * 0.36, r.center().y + size.y * 0.04),
            Pos2::new(r.min.x + size.x * 0.62, base_y - size.y * 0.14),
            Pos2::new(r.min.x + size.x * 0.80, r.center().y + size.y * 0.08),
            Pos2::new(r.max.x - 2.0, base_y),
        ];
        p.add(egui::Shape::convex_polygon(hill, horizon_col, Stroke::NONE));
    } else {
        let corners = [
            Pos2::new(-hx, -hy),
            Pos2::new(hx, -hy),
            Pos2::new(hx, hy),
            Pos2::new(-hx, hy),
        ]
        .into_iter()
        .map(rot_pt)
        .collect();
        p.add(egui::Shape::convex_polygon(
            corners,
            fill,
            Stroke::new(1.0, border),
        ));
        let base_y = hy - 2.0;
        let hill_local = [
            Pos2::new(-hx + 2.0, base_y),
            Pos2::new(-hx + size.x * 0.36, size.y * 0.04),
            Pos2::new(-hx + size.x * 0.62, base_y - size.y * 0.14),
            Pos2::new(-hx + size.x * 0.80, size.y * 0.08),
            Pos2::new(hx - 2.0, base_y),
        ];
        let hill: Vec<Pos2> = hill_local.into_iter().map(rot_pt).collect();
        p.add(egui::Shape::convex_polygon(hill, horizon_col, Stroke::NONE));
    }

    // Lingkaran matahari/aksen + kilau kecil ala scene A/B di panel Transisi
    let sun_pos = rot_pt(Pos2::new(-hx * 0.38, -hy * 0.28));
    p.circle_filled(sun_pos, (size.x.min(size.y) * 0.16).max(2.0), accent_sun);
}

fn draw_motion_preview(
    painter: &egui::Painter,
    rect: egui::Rect,
    kind: MotionPresetKind,
    t: f32,
) {
    let p = painter.with_clip_rect(rect);
    // Latar panggung gelap + grid titik halus agar gerakan/skala langsung terbaca
    p.rect_filled(rect, CornerRadius::same(4), Color32::from_rgb(18, 18, 28));
    p.line_segment(
        [
            Pos2::new(rect.min.x + 6.0, rect.center().y),
            Pos2::new(rect.max.x - 6.0, rect.center().y),
        ],
        Stroke::new(1.0, Color32::from_white_alpha(10)),
    );
    p.line_segment(
        [
            Pos2::new(rect.center().x, rect.min.y + 4.0),
            Pos2::new(rect.center().x, rect.max.y - 4.0),
        ],
        Stroke::new(1.0, Color32::from_white_alpha(10)),
    );

    let t = t.clamp(0.0, 1.0);
    let base_sz = Vec2::new(rect.width() * 0.48, rect.height() * 0.66);
    let c = rect.center();
    let indigo = Color32::from_rgb(49, 46, 129);

    match kind {
        MotionPresetKind::None => {
            p.rect(
                egui::Rect::from_center_size(c, base_sz),
                CornerRadius::same(5),
                theme::CARD,
                Stroke::new(1.0, theme::BORDER),
                egui::StrokeKind::Inside,
            );
            p.line_segment(
                [
                    Pos2::new(c.x - 10.0, c.y + 8.0),
                    Pos2::new(c.x + 10.0, c.y - 8.0),
                ],
                Stroke::new(1.5, theme::MUTED_FOREGROUND),
            );
        }
        MotionPresetKind::FadeIn => draw_motion_box(&p, c, base_sz, 0.0, t, indigo),
        MotionPresetKind::FadeOut => draw_motion_box(&p, c, base_sz, 0.0, 1.0 - t, indigo),
        MotionPresetKind::PopIn => {
            let s = (1.0 - (1.0 - t).powi(3)) * 1.12;
            let s = if t > 0.78 { 1.12 - (t - 0.78) * 0.54 } else { s };
            draw_motion_box(&p, c, base_sz * s.max(0.1), 0.0, (t * 1.4).min(1.0), indigo);
        }
        MotionPresetKind::PopOut => {
            let s = if t < 0.2 { 1.0 + t * 0.5 } else { (1.1 - (t - 0.2) * 1.35).max(0.05) };
            draw_motion_box(&p, c, base_sz * s, 0.0, 1.0 - t, indigo);
        }
        MotionPresetKind::SlideIn => {
            let dx = -rect.width() * 0.65 * (1.0 - t).powi(2);
            draw_motion_box(&p, c + Vec2::new(dx, 0.0), base_sz, 0.0, 1.0, indigo);
        }
        MotionPresetKind::SlideOut => {
            let dx = rect.width() * 0.65 * t.powi(2);
            draw_motion_box(&p, c + Vec2::new(dx, 0.0), base_sz, 0.0, 1.0 - t * 0.35, indigo);
        }
        MotionPresetKind::ZoomIn => {
            let s = 0.32 + 0.68 * t;
            draw_motion_box(&p, c, base_sz * s, 0.0, t.max(0.2), indigo);
        }
        MotionPresetKind::ZoomOut => {
            let s = 1.48 - 0.48 * t;
            draw_motion_box(&p, c, base_sz * s, 0.0, 1.0 - t * 0.45, indigo);
        }
        MotionPresetKind::BlurIn => {
            let spread = (1.0 - t) * 8.0;
            for step in [1.0, 0.6, 0.3] {
                let d = spread * step;
                draw_motion_box(
                    &p,
                    c,
                    base_sz + Vec2::splat(d * 2.0),
                    0.0,
                    (1.0 - t) * 0.22 + 0.08,
                    indigo,
                );
            }
            draw_motion_box(&p, c, base_sz, 0.0, t, indigo);
        }
        MotionPresetKind::BlurOut => {
            let spread = t * 8.0;
            for step in [1.0, 0.6, 0.3] {
                let d = spread * step;
                draw_motion_box(
                    &p,
                    c,
                    base_sz + Vec2::splat(d * 2.0),
                    0.0,
                    (1.0 - t) * 0.28,
                    indigo,
                );
            }
            draw_motion_box(&p, c, base_sz, 0.0, 1.0 - t, indigo);
        }
        MotionPresetKind::WipeIn => {
            let box_r = egui::Rect::from_center_size(c, base_sz);
            let edge_x = box_r.min.x + box_r.width() * t;
            let clip_r = egui::Rect::from_min_max(box_r.min, Pos2::new(edge_x, box_r.max.y));
            let pw = p.with_clip_rect(clip_r);
            draw_motion_box(&pw, c, base_sz, 0.0, 1.0, indigo);
            p.line_segment(
                [Pos2::new(edge_x, box_r.min.y), Pos2::new(edge_x, box_r.max.y)],
                Stroke::new(1.5, Color32::from_rgb(165, 180, 252)),
            );
        }
        MotionPresetKind::WipeOut => {
            let box_r = egui::Rect::from_center_size(c, base_sz);
            let edge_x = box_r.max.x - box_r.width() * (1.0 - t);
            let clip_r = egui::Rect::from_min_max(Pos2::new(edge_x, box_r.min.y), box_r.max);
            let pw = p.with_clip_rect(clip_r);
            draw_motion_box(&pw, c, base_sz, 0.0, 1.0, indigo);
            p.line_segment(
                [Pos2::new(edge_x, box_r.min.y), Pos2::new(edge_x, box_r.max.y)],
                Stroke::new(1.5, Color32::from_rgb(165, 180, 252)),
            );
        }
        MotionPresetKind::FlipIn => {
            let sx = (t * 1.1).clamp(0.08, 1.0);
            draw_motion_box(&p, c, Vec2::new(base_sz.x * sx, base_sz.y), 0.0, t.max(0.2), indigo);
        }
        MotionPresetKind::FlipOut => {
            let sx = (1.0 - t).clamp(0.08, 1.0);
            draw_motion_box(&p, c, Vec2::new(base_sz.x * sx, base_sz.y), 0.0, 1.0 - t, indigo);
        }
        MotionPresetKind::Pulse => {
            let s = 1.0 + 0.18 * (t * std::f32::consts::TAU).sin();
            draw_motion_box(&p, c, base_sz * s, 0.0, 1.0, indigo);
        }
        MotionPresetKind::Float => {
            let dy = -5.5 * (t * std::f32::consts::TAU).sin();
            draw_motion_box(&p, c + Vec2::new(0.0, dy), base_sz, 0.0, 1.0, indigo);
        }
        MotionPresetKind::Shake => {
            let dx = 5.0 * (t * std::f32::consts::TAU * 3.0).sin();
            draw_motion_box(&p, c + Vec2::new(dx, 0.0), base_sz, 0.0, 1.0, indigo);
        }
        MotionPresetKind::Spin => {
            let ang = t * std::f32::consts::TAU;
            draw_motion_box(&p, c, base_sz, ang, 1.0, indigo);
        }
        MotionPresetKind::Glitch => {
            let dx = 5.0 * (t * std::f32::consts::TAU * 4.0).sin();
            draw_motion_box(&p, c + Vec2::new(-dx, -1.0), base_sz, 0.0, 0.65, Color32::from_rgb(34, 211, 238));
            draw_motion_box(&p, c + Vec2::new(dx, 1.0), base_sz, 0.0, 0.65, Color32::from_rgb(244, 63, 94));
            draw_motion_box(&p, c, base_sz, 0.0, 0.9, indigo);
            let bar_y = rect.min.y + ((t * 3.7).fract() * rect.height());
            p.rect_filled(
                egui::Rect::from_min_size(Pos2::new(rect.min.x + 8.0, bar_y), Vec2::new(rect.width() - 16.0, 2.5)),
                CornerRadius::ZERO,
                Color32::from_rgba_unmultiplied(103, 232, 249, 150),
            );
        }
        MotionPresetKind::Wiggle | MotionPresetKind::Swing => {
            let ang = 0.26 * (t * std::f32::consts::TAU * 2.0).sin();
            draw_motion_box(&p, c, base_sz, ang, 1.0, indigo);
        }
        MotionPresetKind::Bounce => {
            let dy = -(t * std::f32::consts::PI * 2.0).sin().abs() * 8.5;
            draw_motion_box(&p, c + Vec2::new(0.0, dy), base_sz, 0.0, 1.0, indigo);
        }
        MotionPresetKind::Blink => {
            let a = 0.22 + 0.78 * ((t * std::f32::consts::TAU * 2.0).sin() * 0.5 + 0.5);
            draw_motion_box(&p, c, base_sz, 0.0, a, indigo);
        }
        MotionPresetKind::Jello => {
            let s = 0.18 * (t * std::f32::consts::TAU * 2.0).sin();
            let sz = Vec2::new(base_sz.x * (1.0 + s), base_sz.y * (1.0 - s));
            draw_motion_box(&p, c, sz, 0.0, 1.0, indigo);
        }
        MotionPresetKind::TrackingIn | MotionPresetKind::TrackingOut | MotionPresetKind::Typewriter => {
            let factor = match kind {
                MotionPresetKind::TrackingOut => 1.0 - t,
                _ => t,
            };
            let w = (base_sz.x * factor.clamp(0.15, 1.0)).max(8.0);
            draw_motion_box(&p, c, Vec2::new(w, base_sz.y), 0.0, factor.clamp(0.3, 1.0), indigo);
        }
    }
}
