use crate::components::panel::panel_title;
use crate::components::button::{primary_button, subtle_button, symbol_button, ButtonSize};
use crate::reel_command::ReelCommand;
use crate::state::{ReelActions, ReelUiState};
use crate::theme;
use egui::{RichText, Vec2};
use rona_core::{MediaFit, Rona, RonaBody};

fn info_row(ui: &mut egui::Ui, label: &str, value: &str) {
    let row_w = ui.available_width();
    let label_w = 92.0_f32.min(row_w * 0.40);
    let val_w = (row_w - label_w - 8.0).max(60.0);
    ui.allocate_ui_with_layout(
        Vec2::new(row_w, 20.0),
        egui::Layout::left_to_right(egui::Align::Center),
        |ui| {
            ui.set_min_width(row_w);
            ui.set_max_width(row_w);
            ui.spacing_mut().item_spacing.x = 8.0;
            ui.allocate_ui_with_layout(
                Vec2::new(label_w, 20.0),
                egui::Layout::left_to_right(egui::Align::Center),
                |ui| {
                    ui.set_min_width(label_w);
                    ui.set_max_width(label_w);
                    ui.add(
                        egui::Label::new(
                            RichText::new(label)
                                .size(11.5)
                                .color(theme::MUTED_FOREGROUND),
                        )
                        .truncate(),
                    );
                },
            );
            ui.allocate_ui_with_layout(
                Vec2::new(val_w, 20.0),
                egui::Layout::right_to_left(egui::Align::Center),
                |ui| {
                    ui.set_min_width(val_w);
                    ui.set_max_width(val_w);
                    ui.add(
                        egui::Label::new(
                            RichText::new(value)
                                .size(11.5)
                                .color(theme::FOREGROUND),
                        )
                        .truncate(),
                    )
                    .on_hover_text(value);
                },
            );
        },
    );
}

fn fit_label(fit: MediaFit) -> &'static str {
    match fit {
        MediaFit::Contain => "Contain",
        MediaFit::Cover => "Cover",
        MediaFit::Fill => "Fill",
        MediaFit::None => "None (Asli)",
    }
}

/// Tab Properti: menampilkan informasi file dan status klip secara statis dan lengkap.
pub(super) fn show(
    ui: &mut egui::Ui,
    avail_w: f32,
    t_idx: usize,
    clip: &Rona,
    ui_state: &ReelUiState,
    actions: &mut ReelActions,
) {
    let asset_id = rona_reel::clip_asset_id(clip);
    let media_item = asset_id.and_then(|aid| ui_state.media_items.iter().find(|m| m.id == aid));

    let is_compound = rona_reel::is_compound_clip(clip);
    let clip_type = if is_compound {
        "Compound Clip (Pre-Comp)"
    } else {
        match &clip.body {
        RonaBody::Video { .. } => "Video",
        RonaBody::Image { .. } => "Foto",
        RonaBody::Audio { .. } => "Audio",
        RonaBody::Text(_) => "Teks",
        RonaBody::Transition { .. } => "Transisi",
        RonaBody::ComponentRef { .. } => "Komponen / Elemen",
        RonaBody::Adjustment => "Adjustment Layer",
        RonaBody::ShaderEffect { .. } => "Efek Shader",
        _ => "Elemen",
        }
    };

    let dur = rona_reel::clip_duration(clip);
    let end_t = clip.timing.start + dur;
    let in_pt = rona_reel::clip_in_point(clip);
    let track_label = match t_idx {
        0 => "Track 1 (Elemen / Teks)",
        1 => "Track 2 (Video / Media)",
        2 => "Track 3 (Audio)",
        n => {
            let _ = n;
            "Track Tambahan"
        }
    };

    panel_title(ui, "Informasi File");
    ui.spacing_mut().item_spacing.y = 6.0;

    info_row(ui, "Nama", &clip.name);
    info_row(ui, "Tipe", clip_type);
    info_row(ui, "Track", track_label);

    if let Some(item) = media_item {
        if !item.title.is_empty() && item.title != clip.name {
            info_row(ui, "File Asal", &item.title);
        }
        if !item.meta.is_empty() {
            info_row(ui, "Detail Media", &item.meta);
        }
        if item.duration_secs > 0.0 {
            info_row(ui, "Durasi Sumber", &format!("{:.2} dtk", item.duration_secs));
        }
    }

    match &clip.body {
        RonaBody::Video {
            src,
            width,
            height,
            fit,
            speed,
            volume,
            muted,
            loop_media,
            ..
        } => {
            let src_val = match src { rona_core::Bindable::Static(s) => s.as_str(), rona_core::Bindable::Input { fallback, .. } => fallback.as_str() };
            if !src_val.is_empty() {
                info_row(ui, "Sumber", src_val);
            }
            if *width > 0.0 && *height > 0.0 {
                info_row(ui, "Ukuran Kanvas", &format!("{} × {} px", *width as u32, *height as u32));
            }
            info_row(ui, "Mode Fit", fit_label(*fit));
            info_row(ui, "Kecepatan", &format!("{:.2}x", speed));
            let audio_lbl = if *muted {
                "Dibisukan".to_string()
            } else {
                format!("{}%", (volume * 100.0).round() as i32)
            };
            info_row(ui, "Audio", &audio_lbl);
            info_row(ui, "Loop Video", if *loop_media { "Aktif" } else { "Nonaktif" });
        }
        RonaBody::Image {
            src,
            width,
            height,
            fit,
            ..
        } => {
            let src_val = match src { rona_core::Bindable::Static(s) => s.as_str(), rona_core::Bindable::Input { fallback, .. } => fallback.as_str() };
            if !src_val.is_empty() {
                info_row(ui, "Sumber", src_val);
            }
            if *width > 0.0 && *height > 0.0 {
                info_row(ui, "Ukuran Kanvas", &format!("{} × {} px", *width as u32, *height as u32));
            }
            info_row(ui, "Mode Fit", fit_label(*fit));
        }
        RonaBody::Audio {
            src,
            speed,
            volume,
            muted,
            ..
        } => {
            let src_val = match src { rona_core::Bindable::Static(s) => s.as_str(), rona_core::Bindable::Input { fallback, .. } => fallback.as_str() };
            if !src_val.is_empty() {
                info_row(ui, "Sumber", src_val);
            }
            info_row(ui, "Kecepatan", &format!("{:.2}x", speed));
            let vol_lbl = if *muted {
                "Dibisukan".to_string()
            } else {
                format!("{}%", (volume * 100.0).round() as i32)
            };
            info_row(ui, "Volume", &vol_lbl);
        }
        _ => {}
    }

    ui.add_space(6.0);
    let sep = ui.available_rect_before_wrap();
    ui.painter().line_segment(
        [sep.left_top(), sep.right_top()],
        egui::Stroke::new(1.0, theme::BORDER),
    );
    ui.add_space(4.0);

    panel_title(ui, "Waktu & Status");
    info_row(ui, "Mulai", &format!("{:.2} dtk", clip.timing.start));
    info_row(ui, "Selesai", &format!("{:.2} dtk", end_t));
    info_row(ui, "Durasi Klip", &format!("{:.2} dtk", dur));
    if in_pt > 0.0 {
        info_row(ui, "In Point", &format!("{:.2} dtk", in_pt));
    }
    info_row(
        ui,
        "Visibilitas",
        if clip.timing.visible { "Tampil" } else { "Tersembunyi" },
    );
    info_row(
        ui,
        "Kunci",
        if clip.timing.locked { "Terkunci" } else { "Terbuka" },
    );
    info_row(ui, "Solo", if clip.timing.solo { "Aktif" } else { "Tidak" });
    info_row(
        ui,
        "Keyframe",
        &format!("{}", clip.anim.keyframes.len()),
    );
    info_row(ui, "ID Klip", &clip.id.to_string()[..8]);

    if is_compound {
        ui.add_space(10.0);
        panel_title(ui, "Isi Compound Clip");
        info_row(ui, "Jumlah Klip", &format!("{} klip", clip.children.len()));
        for (idx, child) in clip.children.iter().take(6).enumerate() {
            info_row(ui, &format!("Klip {}", idx + 1), &child.name);
        }
        if clip.children.len() > 6 {
            info_row(ui, "Lainnya", &format!("+{} klip lagi", clip.children.len() - 6));
        }
        ui.add_space(6.0);
        if subtle_button(ui, "Uraikan Compound Clip (Ungroup)") {
            actions.push(ReelCommand::UngroupCompoundClip {
                track_idx: t_idx,
                clip_id: clip.id,
            });
        }
    }

    ui.add_space(12.0);
    panel_title(ui, "Pustaka Preset (.rona)");
    let save_cat = match &clip.body {
        RonaBody::Text(_) => {
            if rona_reel::is_caption_clip(clip) {
                Some(rona_files::UserTemplateCategory::Subtitle)
            } else {
                Some(rona_files::UserTemplateCategory::Text)
            }
        }
        RonaBody::Adjustment => Some(rona_files::UserTemplateCategory::Adjustment),
        RonaBody::ComponentRef { .. } => Some(rona_files::UserTemplateCategory::Element),
        _ if is_compound => Some(rona_files::UserTemplateCategory::Element),
        _ => None,
    };
    let name_id = ui.scope_id().with(("prop_save_preset_name", clip.id));
    let mut preset_name = ui
        .ctx()
        .data(|d| d.get_temp::<String>(name_id).unwrap_or_else(|| clip.name.clone()));
    ui.add_enabled_ui(save_cat.is_some(), |ui| {
        ui.horizontal(|ui| {
            let btn_w = 64.0_f32;
            let input_w = (avail_w - btn_w - 6.0).max(80.0);
            ui.add(
                egui::TextEdit::singleline(&mut preset_name)
                    .desired_width(input_w)
                    .hint_text("Nama preset .rona..."),
            );
            if primary_button(ui, "Simpan", ButtonSize::Small).clicked() {
                if let Some(cat) = save_cat {
                    actions.push(ReelCommand::SaveClipAsTemplate {
                        track_idx: t_idx,
                        clip_id: clip.id,
                        name: preset_name.clone(),
                        category: cat,
                    });
                }
            }
        });
    });
    ui.ctx().data_mut(|d| d.insert_temp(name_id, preset_name));

    if matches!(clip.body, RonaBody::Adjustment) {
        let adj_presets: Vec<&rona_files::UserTemplateEntry> = ui_state
            .user_templates
            .iter()
            .filter(|e| e.category == rona_files::UserTemplateCategory::Adjustment)
            .collect();
        ui.add_space(8.0);
        ui.label(
            RichText::new(format!("Preset Adjustment Saya ({})", adj_presets.len()))
                .size(11.0)
                .color(theme::MUTED_FOREGROUND),
        );
        ui.add_space(4.0);
        for entry in adj_presets {
            ui.horizontal(|ui| {
                if subtle_button(ui, &entry.package.manifest.name)
                {
                    actions.push(ReelCommand::ApplyAdjustmentTemplate {
                        track_idx: t_idx,
                        clip_id: clip.id,
                        pkg: entry.package.clone(),
                    });
                }
                if symbol_button(ui, "×", false, ButtonSize::Small, "Hapus Preset")
                    .clicked()
                {
                    actions.push(ReelCommand::DeleteUserTemplate(entry.path.clone()));
                }
            });
        }
    }
}
