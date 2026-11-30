use crate::components::button::{icon_button, subtle_button, IconButtonSize};
use crate::components::icons::Icon;
use crate::components::input::select_row;
use crate::components::panel::panel_section;
use crate::components::slider::stacked_slider_row;
use crate::state::ReelActions;
use crate::theme;
use egui::{CornerRadius, Margin, RichText, Stroke};
use rona_core::{EasingKind, MotionPreset, MotionPresetKind, Rona};
use rona_reel::ReelWorkspace;

pub(super) fn easing_choices() -> &'static [(EasingKind, &'static str)] {
    &[
        (EasingKind::Linear, "Linear"),
        (EasingKind::EaseInCubic, "Ease In"),
        (EasingKind::EaseOutCubic, "Ease Out"),
        (EasingKind::EaseInOutCubic, "Ease In-Out"),
        (EasingKind::EaseOutBack, "Overshoot (Back)"),
        (EasingKind::EaseOutBounce, "Bounce"),
        (EasingKind::EaseOutElastic, "Elastic"),
    ]
}

pub(super) fn easing_label(e: &EasingKind) -> &'static str {
    easing_choices()
        .iter()
        .find(|(k, _)| k == e)
        .map(|(_, l)| *l)
        .unwrap_or("Kustom")
}

pub(super) fn show(
    ui: &mut egui::Ui,
    _avail_w: f32,
    t_idx: usize,
    clip: &Rona,
    workspace: &ReelWorkspace,
    actions: &mut ReelActions,
) {
    let mut in_p = clip.anim.in_presets.first().cloned();
    let mut out_p = clip.anim.out_presets.first().cloned();
    let mut loop_p = clip.anim.loop_presets.first().cloned();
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

    let has_motion = in_p.is_some() || out_p.is_some() || loop_p.is_some();
    let mut reset_motion = false;
    panel_section(
        ui,
        (clip.id, "sec_motion_presets"),
        "Animasi Masuk / Keluar / Loop",
        true,
        |ui| {
            if has_motion && subtle_button(ui, "Reset") {
                reset_motion = true;
            }
        },
        |ui| {
            if motion_preset_row(ui, (clip.id, "in_anim"), "Masuk (In)", &mut in_p, &in_opts) {
                motion_changed = true;
            }
            if motion_preset_row(ui, (clip.id, "out_anim"), "Keluar (Out)", &mut out_p, &out_opts) {
                motion_changed = true;
            }
            if motion_preset_row(ui, (clip.id, "loop_anim"), "Loop", &mut loop_p, &loop_opts) {
                motion_changed = true;
            }
        },
    );

    if reset_motion {
        in_p = None;
        out_p = None;
        loop_p = None;
        motion_changed = true;
    }
    if motion_changed {
        actions.set_clip_motion = Some((t_idx, clip.id, in_p, out_p, loop_p));
    }

    // Daftar Keyframe klip dengan kontrol Easing per-keyframe
    panel_section(
        ui,
        (clip.id, "sec_keyframes"),
        &format!("Keyframe ({})", clip.anim.keyframes.len()),
        true,
        |_| {},
        |ui| {
            if clip.anim.keyframes.is_empty() {
                ui.label(
                    RichText::new("Gunakan ikon diamond di properti atau toolbar untuk menambah keyframe.")
                        .size(10.5)
                        .color(theme::SUBTLE_FOREGROUND),
                );
            } else {
                let local_t = (workspace.current_time - clip.timing.start).max(0.0);
                for (idx, kf) in clip.anim.keyframes.iter().enumerate() {
                    let is_here = (kf.time - local_t).abs() <= 0.05;
                    let frame = egui::Frame::NONE
                        .fill(if is_here {
                            theme::ACCENT_ACTIVE
                        } else {
                            theme::INPUT
                        })
                        .stroke(Stroke::new(
                            1.0,
                            if is_here { theme::PRIMARY } else { theme::BORDER },
                        ))
                        .corner_radius(CornerRadius::same(6))
                        .inner_margin(Margin::symmetric(8, 6));
                    let row_resp = frame
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new(format!("#{} · {:.2} dtk", idx + 1, kf.time))
                                        .size(11.0)
                                        .strong()
                                        .color(theme::FOREGROUND),
                                );
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        if icon_button(
                                            ui,
                                            Icon::Trash,
                                            false,
                                            IconButtonSize::Small,
                                            "Hapus keyframe ini",
                                        )
                                        .clicked()
                                        {
                                            actions.seek_to = Some(clip.timing.start + kf.time);
                                            actions.toggle_keyframe = true;
                                        }
                                    },
                                );
                            });
                            select_row(
                                ui,
                                (clip.id, "kf_ease", idx),
                                "Kurva",
                                easing_label(&kf.easing),
                                |ui| {
                                    for (ek, lbl) in easing_choices() {
                                        if ui.selectable_label(kf.easing == *ek, *lbl).clicked() {
                                            actions.set_keyframe_easing =
                                                Some((t_idx, clip.id, kf.time, ek.clone()));
                                        }
                                    }
                                },
                            );
                        })
                        .response
                        .interact(egui::Sense::click());
                    if row_resp.clicked() {
                        actions.seek_to = Some(clip.timing.start + kf.time);
                    }
                }
            }
        },
    );
}

fn motion_preset_row(
    ui: &mut egui::Ui,
    id_salt: impl std::hash::Hash + Copy + std::fmt::Debug,
    label: &str,
    preset: &mut Option<MotionPreset>,
    options: &[(MotionPresetKind, &'static str)],
) -> bool {
    let mut changed = false;
    let cur_kind = preset
        .as_ref()
        .map(|p| p.kind)
        .unwrap_or(MotionPresetKind::None);
    let cur_lbl = options
        .iter()
        .find(|(k, _)| *k == cur_kind)
        .map(|(_, l)| *l)
        .unwrap_or("Tidak Ada");

    select_row(ui, (id_salt, "kind"), label, cur_lbl, |ui| {
        for &(kind, lbl) in options {
            if ui.selectable_label(cur_kind == kind, lbl).clicked() {
                if kind == MotionPresetKind::None {
                    *preset = None;
                } else {
                    let dur = preset.as_ref().map(|p| p.duration).unwrap_or(0.4);
                    *preset = Some(MotionPreset::new(kind).with_duration(dur));
                }
                changed = true;
            }
        }
    });

    if let Some(p) = preset {
        let mut dur = p.duration as f32;
        if stacked_slider_row(ui, &format!("Durasi {label}"), &mut dur, 0.1..=3.0, " dtk", 2) {
            p.duration = dur as f64;
            changed = true;
        }
        let mut delay = p.delay as f32;
        if stacked_slider_row(ui, &format!("Delay {label}"), &mut delay, 0.0..=5.0, " dtk", 2) {
            p.delay = delay as f64;
            changed = true;
        }
        if stacked_slider_row(ui, "Intensitas", &mut p.intensity, 0.1..=2.5, "x", 2) {
            changed = true;
        }
        if matches!(
            p.kind,
            MotionPresetKind::SlideIn
                | MotionPresetKind::SlideOut
                | MotionPresetKind::WipeIn
                | MotionPresetKind::WipeOut
        ) && stacked_slider_row(ui, "Arah", &mut p.direction_deg, -180.0..=180.0, "°", 0)
        {
            changed = true;
        }
        select_row(ui, (id_salt, "easing"), "Kurva", easing_label(&p.easing), |ui| {
            for (ek, lbl) in easing_choices() {
                if ui.selectable_label(p.easing == *ek, *lbl).clicked() {
                    p.easing = ek.clone();
                    changed = true;
                }
            }
        });
    }

    changed
}

