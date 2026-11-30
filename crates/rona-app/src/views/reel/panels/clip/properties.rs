use crate::components::panel::panel_title;
use crate::state::ReelUiState;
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
    _avail_w: f32,
    t_idx: usize,
    clip: &Rona,
    ui_state: &ReelUiState,
) {
    let asset_id = rona_reel::clip_asset_id(clip);
    let media_item = asset_id.and_then(|aid| ui_state.media_items.iter().find(|m| m.id == aid));

    let clip_type = match &clip.body {
        RonaBody::Video { .. } => "Video",
        RonaBody::Image { .. } => "Foto",
        RonaBody::Audio { .. } => "Audio",
        RonaBody::Text(_) => "Teks",
        RonaBody::Transition { .. } => "Transisi",
        RonaBody::ComponentRef { .. } => "Komponen / Elemen",
        RonaBody::ShaderEffect { .. } => "Efek Shader",
        _ => "Elemen",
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
}
