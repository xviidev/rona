use crate::components::slider::stacked_slider_row;
use crate::state::ReelActions;
use crate::theme;
use egui::RichText;
use rona_core::{Rona, RonaBody, TransitionKind};

/// Panel kanan Transisi: tampilan datar tanpa panel_section, hanya slider Durasi & Arah
/// (Jenis diatur di panel kiri Transisi, Kurva diatur lewat tombol Kurva di toolbar).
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
                        .desired_rows(6)
                        .desired_width(ui.available_width()),
                )
                .changed()
            {
                changed = true;
            }
        }

        if changed {
            let wgsl_opt = if *kind == TransitionKind::CustomWgsl && !cur_wgsl.trim().is_empty() {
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
    }
}
