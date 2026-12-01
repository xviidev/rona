use crate::components::button::full_width_button;
use crate::components::card::list_row_card;
use crate::components::icons::Icon;
use crate::components::panel::{empty_state, panel_content, panel_header, section_card};
use crate::components::slider::stacked_slider_row;
use crate::state::{ReelActions, ReelUiState};
use crate::theme;
use egui::RichText;
use rona_core::AssetKind;
use rona_reel::ReelWorkspace;

pub fn show(
    ui: &mut egui::Ui,
    ui_state: &ReelUiState,
    workspace: &ReelWorkspace,
    actions: &mut ReelActions,
) {
    let selected_audio = workspace
        .selected_clip_id
        .and_then(|id| workspace.find_clip(id))
        .filter(|(_, t)| matches!(rona_reel::track_kind(t), rona_reel::TrackKind::Audio | rona_reel::TrackKind::Video));

    panel_header(ui, |ui| {
        if full_width_button(
            ui,
            Some(Icon::Upload),
            "Impor Audio / Musik",
            true,
            ui.available_width(),
            34.0,
        )
        .clicked()
        {
            actions.import_media = true;
        }
    });

    panel_content(ui, "audio_panel_scroll", |ui, avail_w| {
        ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Wrap);

        if let Some((t_idx, clip)) = selected_audio {
            let (mut fade_in, mut fade_out, mut pan) = rona_reel::clip_audio_params(clip);
            let mut vol_pct = rona_reel::clip_volume(clip) * 100.0;
            let is_muted = rona_reel::clip_muted(clip);
            let speed = rona_reel::clip_speed(clip);
            let (scale, px, py, op) = rona_reel::eval_clip_transform(clip, workspace.current_time);

            section_card(ui, avail_w, |ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(format!("Mixer: {}", clip.name))
                            .size(11.5)
                            .strong()
                            .color(theme::FOREGROUND),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui
                            .button(if is_muted { "🔇 Unmute" } else { "🔊 Mute" })
                            .clicked()
                        {
                            actions.toggle_clip_flags = Some((
                                t_idx,
                                clip.id,
                                !is_muted,
                                rona_reel::clip_reversed(clip),
                            ));
                        }
                    });
                });

                if stacked_slider_row(ui, "Volume", &mut vol_pct, 0.0..=200.0, "%", 0) {
                    actions.update_clip_props = Some((
                        t_idx,
                        clip.id,
                        scale,
                        px,
                        py,
                        op,
                        vol_pct / 100.0,
                        speed,
                    ));
                }

                if workspace.is_audio_track(t_idx) {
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
                }
            });
        }

        ui.label(
            RichText::new("Pustaka Audio Proyek")
                .size(11.0)
                .strong()
                .color(theme::MUTED_FOREGROUND),
        );

        let audio_items: Vec<_> = ui_state
            .media_items
            .iter()
            .filter(|m| m.kind == AssetKind::Audio)
            .collect();

        if audio_items.is_empty() {
            empty_state(
                ui,
                avail_w,
                "Belum Ada Audio",
                Some("Belum ada file audio (MP3/WAV/M4A/OGG). Klik 'Impor Audio / Musik' di atas."),
            );
        } else {
            ui.spacing_mut().item_spacing.y = 6.0;
            let row_w = (avail_w - 4.0).max(160.0);
            for item in audio_items {
                let meta = format!("{:.1} dtk · Klik untuk tambah ke Track Audio", item.duration_secs);
                if list_row_card(
                    ui,
                    row_w,
                    50.0,
                    Icon::Music,
                    theme::STILL_INK,
                    theme::STILL_SURFACE,
                    &item.title,
                    &meta,
                    Some(Icon::Plus),
                    None,
                ) {
                    actions.add_clip_asset_id = Some(item.id);
                }
            }
        }
    });
}
