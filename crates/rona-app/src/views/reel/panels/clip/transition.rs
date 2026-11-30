use super::animate::{easing_choices, easing_label};
use crate::components::input::select_row;
use crate::components::panel::panel_section;
use crate::components::slider::stacked_slider_row;
use crate::state::ReelActions;
use crate::theme;
use egui::RichText;
use rona_core::{Rona, RonaBody, TransitionKind};

pub(super) fn show(
    ui: &mut egui::Ui,
    t_idx: usize,
    clip: &Rona,
    actions: &mut ReelActions,
) {
    if let RonaBody::Transition {
        kind,
        duration,
        direction_deg,
        easing,
        custom_wgsl,
        ..
    } = &clip.body
    {
        let mut cur_kind = *kind;
        let mut cur_dur = *duration as f32;
        let mut cur_dir = *direction_deg;
        let mut cur_easing = easing.clone();
        let mut cur_wgsl = custom_wgsl.clone().unwrap_or_default();
        let mut changed = false;

        let kind_opts = [
            (TransitionKind::Crossfade, "Crossfade"),
            (TransitionKind::DipToBlack, "Dip to Black"),
            (TransitionKind::DipToWhite, "Dip to White"),
            (TransitionKind::Wipe, "Wipe"),
            (TransitionKind::Slide, "Slide"),
            (TransitionKind::Push, "Push"),
            (TransitionKind::ZoomIn, "Zoom In"),
            (TransitionKind::ZoomOut, "Zoom Out"),
            (TransitionKind::Blur, "Blur"),
            (TransitionKind::Glitch, "Glitch"),
            (TransitionKind::CustomWgsl, "Custom WGSL"),
        ];
        let cur_kind_lbl = kind_opts
            .iter()
            .find(|(k, _)| *k == cur_kind)
            .map(|(_, l)| *l)
            .unwrap_or("Crossfade");

        panel_section(
            ui,
            (clip.id, "sec_transition_edit"),
            "Pengaturan Transisi",
            true,
            |_| {},
            |ui| {
                select_row(ui, (clip.id, "tr_kind"), "Jenis", cur_kind_lbl, |ui| {
                    for (tk, lbl) in kind_opts {
                        if ui.selectable_label(cur_kind == tk, lbl).clicked() {
                            cur_kind = tk;
                            changed = true;
                        }
                    }
                });

                if stacked_slider_row(ui, "Durasi", &mut cur_dur, 0.15..=4.0, " dtk", 2) {
                    changed = true;
                }

                if matches!(
                    cur_kind,
                    TransitionKind::Wipe | TransitionKind::Slide | TransitionKind::Push
                ) && stacked_slider_row(ui, "Arah", &mut cur_dir, 0.0..=360.0, "°", 0)
                {
                    changed = true;
                }

                select_row(
                    ui,
                    (clip.id, "tr_easing"),
                    "Kurva",
                    easing_label(&cur_easing),
                    |ui| {
                        for (ek, lbl) in easing_choices() {
                            if ui.selectable_label(cur_easing == *ek, *lbl).clicked() {
                                cur_easing = ek.clone();
                                changed = true;
                            }
                        }
                    },
                );

                if cur_kind == TransitionKind::CustomWgsl {
                    ui.label(
                        RichText::new("Shader WGSL Kustom")
                            .size(10.5)
                            .color(theme::MUTED_FOREGROUND),
                    );
                    if ui
                        .add(
                            egui::TextEdit::multiline(&mut cur_wgsl)
                                .code_editor()
                                .desired_rows(6)
                                .desired_width(ui.available_width()),
                        )
                        .changed()
                    {
                        changed = true;
                    }
                }
            },
        );

        if changed {
            let wgsl_opt = if cur_kind == TransitionKind::CustomWgsl && !cur_wgsl.trim().is_empty() {
                Some(cur_wgsl)
            } else {
                None
            };
            actions.update_transition_clip = Some((
                t_idx,
                clip.id,
                cur_kind,
                cur_dur as f64,
                cur_dir,
                cur_easing,
                wgsl_opt,
            ));
        }
    }
}
