use egui::{Color32, CornerRadius, Stroke, Vec2};
use crate::components::input::{
    keyframe_controls, keyframed_number_row, switch_row, KeyframeRowAction, KeyframeRowState,
    UnitPlacement,
};
use crate::components::panel::panel_section;
use crate::components::slider::stacked_slider_row;
use crate::components::button::subtle_button;
use crate::reel_command::ReelCommand;
use crate::state::ReelActions;
use crate::theme;
use egui::RichText;
use rona_core::{AnimProp, Rona};
use rona_reel::ReelWorkspace;

pub(super) fn show(
    ui: &mut egui::Ui,
    _avail_w: f32,
    t_idx: usize,
    clip: &Rona,
    workspace: &ReelWorkspace,
    actions: &mut ReelActions,
) {
    let (cur_scale, cur_px, cur_py, cur_op) =
        rona_reel::eval_clip_transform(clip, workspace.current_time);
    let local_t = (workspace.current_time - clip.timing.start)
        .clamp(0.0, rona_reel::clip_duration(clip));
    let mut volume_pct = rona_reel::clip_volume(clip) * 100.0;
    let mut speed = rona_reel::clip_speed_at(clip, workspace.current_time);
    let mut is_muted = rona_reel::clip_muted(clip);
    let mut is_reversed = rona_reel::clip_reversed(clip);
    let mut changed = false;

    panel_section(
        ui,
        (clip.id, "sec_audio_main"),
        "Pengaturan Suara",
        true,
        |_| {},
        |ui| {
            if switch_row(ui, (clip.id, "audio_mute_sw"), "Bisukan (Mute)", &mut is_muted) {
                actions.toggle_clip_flags = Some((t_idx, clip.id, is_muted, is_reversed));
            }
            if workspace.is_video_track(t_idx)
                && switch_row(ui, (clip.id, "audio_rev_sw"), "Putar Mundur (Reverse)", &mut is_reversed)
            {
                actions.toggle_clip_flags = Some((t_idx, clip.id, is_muted, is_reversed));
            }

            // Volume + Keyframe controls (AnimProp::Volume)
            let (vol_prev, vol_active, vol_next) =
                rona_reel::prop_keyframe_nav(clip, local_t, &AnimProp::Volume);
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("Keyframe Volume")
                        .size(10.5)
                        .color(theme::MUTED_FOREGROUND),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    match keyframe_controls(
                        ui,
                        KeyframeRowState {
                            has_prev: vol_prev.is_some(),
                            has_active: vol_active,
                            has_next: vol_next.is_some(),
                        },
                    ) {
                        KeyframeRowAction::Prev => {
                            if let Some(pt) = vol_prev {
                                actions.seek_to = Some(clip.timing.start + pt);
                            }
                        }
                        KeyframeRowAction::Next => {
                            if let Some(nt) = vol_next {
                                actions.seek_to = Some(clip.timing.start + nt);
                            }
                        }
                        KeyframeRowAction::Toggle => {
                            actions.toggle_prop_keyframe =
                                Some((t_idx, clip.id, AnimProp::Volume, volume_pct / 100.0));
                        }
                        KeyframeRowAction::None => {}
                    }
                });
            });

            if stacked_slider_row(ui, "Volume", &mut volume_pct, 0.0..=200.0, "%", 0) {
                changed = true;
            }
            let (spd_prev, spd_active, spd_next) =
                rona_reel::prop_keyframe_nav(clip, local_t, &AnimProp::Speed);
            let mut spd_f32 = speed as f32;
            let (spd_ch, spd_act) = keyframed_number_row(
                ui,
                "Kecepatan",
                &mut spd_f32,
                0.10..=8.00,
                0.05,
                "x",
                UnitPlacement::End,
                2,
                KeyframeRowState {
                    has_prev: spd_prev.is_some(),
                    has_active: spd_active,
                    has_next: spd_next.is_some(),
                },
            );
            if spd_ch {
                speed = spd_f32 as f64;
                changed = true;
            }
            match spd_act {
                KeyframeRowAction::Prev => {
                    if let Some(pt) = spd_prev {
                        actions.seek_to = Some(clip.timing.start + pt);
                    }
                }
                KeyframeRowAction::Next => {
                    if let Some(nt) = spd_next {
                        actions.seek_to = Some(clip.timing.start + nt);
                    }
                }
                KeyframeRowAction::Toggle => {
                    actions.toggle_prop_keyframe =
                        Some((t_idx, clip.id, AnimProp::Speed, speed as f32));
                }
                KeyframeRowAction::None => {}
            }
        },
    );

    // Bagian Kurva Speed Ramp (grafik kecepatan interaktif + 6 preset populer)
    panel_section(
        ui,
        (clip.id, "sec_speed_ramp"),
        "Kurva Speed Ramp",
        true,
        |_| {},
        |ui| {
            let clip_dur = rona_reel::clip_duration(clip).max(0.2);
            let base_spd = rona_reel::clip_speed(clip);
            let graph_w = ui.available_width().max(120.0);
            let graph_h = 74.0_f32;
            let (rect, resp) =
                ui.allocate_exact_size(egui::Vec2::new(graph_w, graph_h), egui::Sense::click_and_drag());
            let p = ui.painter_at(rect);
            p.rect_filled(
                rect,
                egui::CornerRadius::same(6),
                egui::Color32::from_rgb(0x13, 0x13, 0x19),
            );
            p.rect_stroke(
                rect,
                egui::CornerRadius::same(6),
                egui::Stroke::new(1.0, theme::BORDER),
                egui::StrokeKind::Inside,
            );

            // Mapping logaritmik-halus 0.1x..4.5x ke koordinat Y agar 1.0x berada di tengah
            let speed_to_y = |spd: f64| -> f32 {
                let norm = ((spd.clamp(0.1, 5.0).ln() - 0.1_f64.ln())
                    / (5.0_f64.ln() - 0.1_f64.ln())) as f32;
                rect.max.y - 8.0 - norm * (rect.height() - 16.0)
            };

            // Garis referensi 1.0x
            let y_1x = speed_to_y(1.0);
            p.line_segment(
                [egui::pos2(rect.min.x + 4.0, y_1x), egui::pos2(rect.max.x - 4.0, y_1x)],
                egui::Stroke::new(1.0, egui::Color32::from_rgba_unmultiplied(0x94, 0xa3, 0xb8, 65)),
            );
            p.text(
                egui::pos2(rect.min.x + 6.0, y_1x - 2.0),
                egui::Align2::LEFT_BOTTOM,
                "1x",
                egui::FontId::proportional(9.0),
                theme::MUTED_FOREGROUND,
            );

            // Sampel kurva kecepatan (48 titik)
            let samples = 48usize;
            let mut curve_pts = Vec::with_capacity(samples + 1);
            for i in 0..=samples {
                let frac = i as f64 / samples as f64;
                let lt = frac * clip_dur;
                let sp = rona_core::eval_speed_at(&clip.anim, lt, base_spd);
                let x = rect.min.x + 4.0 + frac as f32 * (rect.width() - 8.0);
                curve_pts.push(egui::pos2(x, speed_to_y(sp)));
            }
            p.add(egui::Shape::line(
                curve_pts,
                egui::Stroke::new(2.0, egui::Color32::from_rgb(0x38, 0xbd, 0xf8)),
            ));

            // Titik keyframe AnimProp::Speed
            for kf in &clip.anim.keyframes {
                if let Some(rona_core::AnimValue::Float(v)) = kf.values.get(&AnimProp::Speed) {
                    let frac = (kf.time / clip_dur).clamp(0.0, 1.0) as f32;
                    let x = rect.min.x + 4.0 + frac * (rect.width() - 8.0);
                    let y = speed_to_y(*v as f64);
                    p.circle_filled(
                        egui::pos2(x, y),
                        3.5,
                        egui::Color32::from_rgb(0xf5, 0x9e, 0x0b),
                    );
                }
            }

            // Garis playhead aktif (klik/drag grafik untuk melompat ke waktu klip)
            let ph_frac = (local_t / clip_dur).clamp(0.0, 1.0) as f32;
            let ph_x = rect.min.x + 4.0 + ph_frac * (rect.width() - 8.0);
            p.line_segment(
                [egui::pos2(ph_x, rect.min.y + 3.0), egui::pos2(ph_x, rect.max.y - 3.0)],
                egui::Stroke::new(1.2, egui::Color32::WHITE),
            );
            if resp.clicked() || resp.dragged() {
                if let Some(pos) = resp.interact_pointer_pos() {
                    let f = ((pos.x - (rect.min.x + 4.0)) / (rect.width() - 8.0).max(1.0))
                        .clamp(0.0, 1.0) as f64;
                    actions.seek_to = Some(clip.timing.start + f * clip_dur);
                }
            }

            ui.add_space(6.0);
            let presets = rona_core::SpeedRampPreset::all();
            let card_gap = 6.0_f32;
            let card_w = ((ui.available_width() - card_gap) * 0.5).max(88.0);
            let card_h = 54.0_f32;
            for pair in presets.chunks(2) {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = card_gap;
                    for &preset in pair {
                        let (crect, cresp) = ui.allocate_exact_size(
                            Vec2::new(card_w, card_h),
                            egui::Sense::click(),
                        );
                        let hovered = cresp.hovered();
                        if hovered {
                            ui.ctx().request_repaint();
                        }
                        let cp = ui.painter();
                        cp.rect(
                            crect,
                            CornerRadius::same(theme::RADIUS_SM),
                            if hovered {
                                Color32::from_rgb(0x1b, 0x1b, 0x26)
                            } else {
                                Color32::from_rgb(0x13, 0x13, 0x1b)
                            },
                            Stroke::new(
                                1.0,
                                if hovered { theme::PRIMARY } else { theme::BORDER },
                            ),
                            egui::StrokeKind::Inside,
                        );
                        let plot = egui::Rect::from_min_max(
                            egui::pos2(crect.min.x + 8.0, crect.min.y + 6.0),
                            egui::pos2(crect.max.x - 8.0, crect.max.y - 18.0),
                        );
                        let map_pt = |nx: f32, spd: f32| -> egui::Pos2 {
                            let y_norm = ((spd - 0.1) / 4.2).clamp(0.0, 1.0);
                            egui::pos2(
                                plot.min.x + nx.clamp(0.0, 1.0) * plot.width(),
                                plot.max.y - y_norm * plot.height(),
                            )
                        };
                        let y1 = map_pt(0.0, 1.0).y;
                        cp.line_segment(
                            [egui::pos2(plot.min.x, y1), egui::pos2(plot.max.x, y1)],
                            Stroke::new(1.0, Color32::from_rgb(0x28, 0x28, 0x36)),
                        );
                        let ctrl = preset.control_points();
                        let path_pts: Vec<egui::Pos2> = if ctrl.is_empty() {
                            vec![map_pt(0.0, 1.0), map_pt(1.0, 1.0)]
                        } else {
                            ctrl.iter().map(|&(t, s)| map_pt(t as f32, s)).collect()
                        };
                        let stroke_col = if hovered {
                            Color32::from_rgb(0x38, 0xbd, 0xf8)
                        } else {
                            Color32::from_rgb(0x81, 0x8c, 0xf8)
                        };
                        cp.add(egui::Shape::line(path_pts.clone(), Stroke::new(1.8, stroke_col)));
                        for &pt in &path_pts {
                            cp.circle_filled(pt, 2.0, stroke_col);
                        }
                        if hovered && path_pts.len() >= 2 {
                            let phase = (ui.input(|i| i.time) as f32 * 0.75).fract();
                            let seg_f = phase * (path_pts.len() - 1) as f32;
                            let idx = (seg_f as usize).min(path_pts.len() - 2);
                            let frac = seg_f - idx as f32;
                            let dot = path_pts[idx].lerp(path_pts[idx + 1], frac);
                            cp.circle_filled(dot, 3.0, Color32::WHITE);
                        }
                        cp.text(
                            egui::pos2(crect.center().x, crect.max.y - 9.0),
                            egui::Align2::CENTER_CENTER,
                            preset.label(),
                            egui::FontId::proportional(10.0),
                            if hovered { theme::FOREGROUND } else { theme::MUTED_FOREGROUND },
                        );
                        if cresp.clicked() {
                            actions.push(ReelCommand::ApplySpeedRampPreset {
                                track_idx: t_idx,
                                clip_id: clip.id,
                                preset,
                            });
                        }
                    }
                });
                ui.add_space(card_gap);
            }
        },
    );

    // Bagian Equalizer 3-Band & Gain dB (berlaku untuk klip Audio maupun Video)
    panel_section(
        ui,
        (clip.id, "sec_audio_eq"),
        "Equalizer (3-Band EQ)",
        true,
        |_| {},
        |ui| {
            let mut eq = clip.style.audio_eq;
            let mut eq_changed = false;
            if stacked_slider_row(ui, "Gain", &mut eq.gain_db, -18.0..=18.0, " dB", 1) {
                eq_changed = true;
            }
            if stacked_slider_row(ui, "Low (Bass)", &mut eq.low_db, -12.0..=12.0, " dB", 1) {
                eq_changed = true;
            }
            if stacked_slider_row(ui, "Mid (Vokal)", &mut eq.mid_db, -12.0..=12.0, " dB", 1) {
                eq_changed = true;
            }
            if stacked_slider_row(ui, "High (Treble)", &mut eq.high_db, -12.0..=12.0, " dB", 1) {
                eq_changed = true;
            }
            ui.add_enabled_ui(!eq.is_neutral(), |ui| {
                if subtle_button(ui, "Reset EQ") {
                    eq = rona_core::AudioEq::default();
                    eq_changed = true;
                }
            });
            if eq_changed {
                actions.push(ReelCommand::SetClipAudioEq {
                    track_idx: t_idx,
                    clip_id: clip.id,
                    eq,
                });
            }
        },
    );

    if workspace.is_audio_track(t_idx) {
        panel_section(
            ui,
            (clip.id, "sec_audio_fade"),
            "Fade & Panning",
            true,
            |_| {},
            |ui| {
                let (mut fade_in, mut fade_out, mut pan) = rona_reel::clip_audio_params(clip);
                let mut fi = fade_in as f32;
                let mut fo = fade_out as f32;
                let mut changed_audio = false;
                if stacked_slider_row(ui, "Fade In", &mut fi, 0.0..=5.0, " dtk", 1) {
                    fade_in = fi as f64;
                    changed_audio = true;
                }
                if stacked_slider_row(ui, "Fade Out", &mut fo, 0.0..=5.0, " dtk", 1) {
                    fade_out = fo as f64;
                    changed_audio = true;
                }
                let (pan_prev, pan_active, pan_next) =
                    rona_reel::prop_keyframe_nav(clip, local_t, &AnimProp::Pan);
                let cur_pan = pan;
                let (pan_ch, pan_act) = keyframed_number_row(
                    ui,
                    "Pan (L/R)",
                    &mut pan,
                    -1.0..=1.0,
                    0.02,
                    "",
                    UnitPlacement::End,
                    2,
                    KeyframeRowState {
                        has_prev: pan_prev.is_some(),
                        has_active: pan_active,
                        has_next: pan_next.is_some(),
                    },
                );
                if pan_ch {
                    changed_audio = true;
                }
                match pan_act {
                    KeyframeRowAction::Prev => {
                        if let Some(pt) = pan_prev {
                            actions.seek_to = Some(clip.timing.start + pt);
                        }
                    }
                    KeyframeRowAction::Next => {
                        if let Some(nt) = pan_next {
                            actions.seek_to = Some(clip.timing.start + nt);
                        }
                    }
                    KeyframeRowAction::Toggle => {
                        actions.toggle_prop_keyframe =
                            Some((t_idx, clip.id, AnimProp::Pan, cur_pan));
                    }
                    KeyframeRowAction::None => {}
                }
                if changed_audio {
                    actions.set_audio_fade_pan = Some((t_idx, clip.id, fade_in, fade_out, pan));
                }
            },
        );
    }

    if changed {
        actions.update_clip_props = Some((
            t_idx,
            clip.id,
            cur_scale,
            cur_px,
            cur_py,
            cur_op,
            volume_pct / 100.0,
            speed,
        ));
    }
}

