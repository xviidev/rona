use crate::components::input::{
    keyframe_controls, switch_row, KeyframeRowAction, KeyframeRowState,
};
use crate::components::panel::panel_section;
use crate::components::slider::stacked_slider_row;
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
    let mut speed = rona_reel::clip_speed(clip);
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
            if t_idx == 1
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
            if stacked_slider_row(ui, "Kecepatan", &mut speed, 0.25..=4.0, "x", 2) {
                changed = true;
            }
        },
    );

    if t_idx == 2 {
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
                if stacked_slider_row(ui, "Pan (L/R)", &mut pan, -1.0..=1.0, "", 2) {
                    changed_audio = true;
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

