use crate::components::button::subtle_button;
use crate::components::color_picker::color_picker_field;
use crate::components::input::{
    keyframed_number_row, segmented_group, switch_row, KeyframeRowAction, KeyframeRowState,
    UnitPlacement,
};
use crate::components::panel::panel_section;
use crate::components::slider::stacked_slider_row;
use crate::state::ReelActions;
use rona_core::{AnimProp, ColorAdjust, FilterEffect, Rona};
use rona_reel::ReelWorkspace;

pub(super) fn show(
    ui: &mut egui::Ui,
    _avail_w: f32,
    t_idx: usize,
    clip: &Rona,
    workspace: &ReelWorkspace,
    actions: &mut ReelActions,
) {
    let local_t = (workspace.current_time - clip.timing.start).max(0.0);
    let mut adj = clip.style.color_adjust().unwrap_or_default();
    let mut changed = false;

    let adj_active = !adj.is_neutral();
    let mut reset_adj = false;
    panel_section(
        ui,
        (clip.id, "sec_color_adjust"),
        "Penyesuaian Warna",
        true,
        |ui| {
            ui.add_enabled_ui(adj_active, |ui| {
                if subtle_button(ui, "Reset") {
                    reset_adj = true;
                }
            });
        },
        |ui| {
            let mut kf_row = |label: &str,
                              val: &mut f32,
                              range: std::ops::RangeInclusive<f32>,
                              speed: f64,
                              unit: &str,
                              prop: AnimProp| {
                let (prev_t, active, next_t) = rona_reel::prop_keyframe_nav(clip, local_t, &prop);
                let cur_v = *val;
                let (ch, act) = keyframed_number_row(
                    ui,
                    label,
                    val,
                    range,
                    speed,
                    unit,
                    UnitPlacement::End,
                    2,
                    KeyframeRowState {
                        has_prev: prev_t.is_some(),
                        has_active: active,
                        has_next: next_t.is_some(),
                    },
                );
                if ch {
                    changed = true;
                }
                match act {
                    KeyframeRowAction::Prev => {
                        if let Some(pt) = prev_t {
                            actions.seek_to = Some(clip.timing.start + pt);
                        }
                    }
                    KeyframeRowAction::Next => {
                        if let Some(nt) = next_t {
                            actions.seek_to = Some(clip.timing.start + nt);
                        }
                    }
                    KeyframeRowAction::Toggle => {
                        actions.toggle_prop_keyframe = Some((t_idx, clip.id, prop, cur_v));
                    }
                    KeyframeRowAction::None => {}
                }
            };

            kf_row("Eksposur", &mut adj.exposure, -2.0..=2.0, 0.02, "EV", AnimProp::Exposure);
            kf_row("Kecerahan", &mut adj.brightness, -1.0..=1.0, 0.01, "", AnimProp::Brightness);
            kf_row("Kontras", &mut adj.contrast, -1.0..=1.0, 0.01, "", AnimProp::Contrast);
            kf_row("Saturasi", &mut adj.saturation, -1.0..=1.0, 0.01, "", AnimProp::Saturation);
            kf_row("Vibransi", &mut adj.vibrance, -1.0..=1.0, 0.01, "", AnimProp::Vibrance);
            kf_row("Suhu Warna", &mut adj.temperature, -1.0..=1.0, 0.01, "", AnimProp::Temperature);
            if stacked_slider_row(ui, "Corak", &mut adj.tint, -1.0..=1.0, "", 2) {
                changed = true;
            }
        },
    );

    panel_section(
        ui,
        (clip.id, "sec_tone_detail"),
        "Nada & Detail",
        false,
        |_| {},
        |ui| {
            if stacked_slider_row(ui, "Sorotan", &mut adj.highlights, -1.0..=1.0, "", 2) {
                changed = true;
            }
            if stacked_slider_row(ui, "Bayangan", &mut adj.shadows, -1.0..=1.0, "", 2) {
                changed = true;
            }
            if stacked_slider_row(ui, "Putih", &mut adj.whites, -1.0..=1.0, "", 2) {
                changed = true;
            }
            if stacked_slider_row(ui, "Hitam", &mut adj.blacks, -1.0..=1.0, "", 2) {
                changed = true;
            }
            if stacked_slider_row(ui, "Pudar", &mut adj.fade, 0.0..=1.0, "", 2) {
                changed = true;
            }
            if stacked_slider_row(ui, "Kejernihan", &mut adj.clarity, -1.0..=1.0, "", 2) {
                changed = true;
            }
            if stacked_slider_row(ui, "Ketajaman", &mut adj.sharpen, 0.0..=1.0, "", 2) {
                changed = true;
            }
        },
    );

    if reset_adj {
        adj = ColorAdjust::default();
        changed = true;
    }
    if changed {
        actions.set_clip_color_adjust = Some((t_idx, clip.id, adj));
    }

    // Kunci Kroma — preset warna kunci + kemiripan, kehalusan, redam pantulan
    let existing_ck = clip.style.filters.iter().find_map(|f| match f {
        FilterEffect::ChromaKey {
            color,
            similarity,
            smoothness,
            spill,
        } => Some((color.clone(), *similarity, *smoothness, *spill)),
        _ => None,
    });
    let mut ck_enabled = existing_ck.is_some();
    let (mut ck_color, mut ck_sim, mut ck_smooth, mut ck_spill) = existing_ck
        .unwrap_or_else(|| ("#00B140".to_string(), 0.30_f32, 0.10_f32, 0.20_f32));
    let mut ck_changed = false;

    let mut reset_ck = false;
    let ck_active = ck_enabled;
    panel_section(
        ui,
        (clip.id, "sec_chroma_key"),
        "Kunci Kroma",
        ck_active,
        |ui| {
            ui.add_enabled_ui(ck_active, |ui| {
                if subtle_button(ui, "Reset") {
                    reset_ck = true;
                }
            });
        },
        |ui| {
            if switch_row(ui, (clip.id, "chroma_key_sw"), "Aktifkan Kunci Kroma", &mut ck_enabled) {
                ck_changed = true;
            }
            ui.add_enabled_ui(ck_enabled, |ui| {
                let ck_presets = ["#00B140", "#0047BB", "#000000"];
                if let Some(sel) = segmented_group(
                    ui,
                    "Preset",
                    &[
                        (None, "Hijau", ck_color.eq_ignore_ascii_case(ck_presets[0])),
                        (None, "Biru", ck_color.eq_ignore_ascii_case(ck_presets[1])),
                        (None, "Hitam", ck_color.eq_ignore_ascii_case(ck_presets[2])),
                    ],
                ) {
                    ck_color = ck_presets[sel].to_string();
                    ck_changed = true;
                }
                if let Some(new_hex) = color_picker_field(
                    ui,
                    (clip.id, "chroma_key_color"),
                    "Warna Kunci",
                    &ck_color,
                ) {
                    ck_color = new_hex;
                    ck_changed = true;
                }
                if stacked_slider_row(ui, "Kemiripan", &mut ck_sim, 0.0..=1.0, "", 2) {
                    ck_changed = true;
                }
                if stacked_slider_row(ui, "Kehalusan", &mut ck_smooth, 0.0..=1.0, "", 2) {
                    ck_changed = true;
                }
                if stacked_slider_row(ui, "Redam Pantulan", &mut ck_spill, 0.0..=1.0, "", 2) {
                    ck_changed = true;
                }
            });
        },
    );

    if reset_ck {
        ck_color = "#00B140".to_string();
        ck_sim = 0.30;
        ck_smooth = 0.10;
        ck_spill = 0.20;
        ck_changed = true;
    }
    if ck_changed {
        let payload = if ck_enabled {
            Some((ck_color, ck_sim, ck_smooth, ck_spill))
        } else {
            None
        };
        actions.set_clip_chroma_key = Some((t_idx, clip.id, payload));
    }

    // Efek GPU Kreatif (didukung penuh oleh FILTER_COMPUTE_WGSL & GAUSS_BLUR_WGSL)
    let mut vignette_int = 0.0_f32;
    let mut vignette_rad = 0.5_f32;
    let mut chroma_ab = 0.0_f32;
    let mut chroma_ab_ang = 0.0_f32;
    let mut glow_rad = 0.0_f32;
    let mut glow_int = 0.8_f32;
    let mut glow_col = "#FFFFFF".to_string();
    let mut motion_blur_dist = 0.0_f32;
    let mut motion_blur_ang = 0.0_f32;
    let mut hue_deg = 0.0_f32;
    let mut pixel_sz = 1.0_f32;
    let mut noise_amt = 0.0_f32;
    let mut noise_mono = true;
    let mut tint_amt = 0.0_f32;
    let mut tint_col = "#FF8844".to_string();

    for f in &clip.style.filters {
        match f {
            FilterEffect::Vignette { intensity, radius } => {
                vignette_int = *intensity;
                vignette_rad = *radius;
            }
            FilterEffect::ChromaticAberration { offset, angle_deg } => {
                chroma_ab = *offset;
                chroma_ab_ang = *angle_deg;
            }
            FilterEffect::Glow { radius, intensity, color } => {
                glow_rad = *radius;
                glow_int = *intensity;
                glow_col = color.clone();
            }
            FilterEffect::MotionBlur { distance, angle_deg } => {
                motion_blur_dist = *distance;
                motion_blur_ang = *angle_deg;
            }
            FilterEffect::HueRotate { deg } => hue_deg = *deg,
            FilterEffect::Pixelate { size } => pixel_sz = *size,
            FilterEffect::Noise { amount, monochrome } => {
                noise_amt = *amount;
                noise_mono = *monochrome;
            }
            FilterEffect::ColorTint { color, amount } => {
                tint_col = color.clone();
                tint_amt = *amount;
            }
            _ => {}
        }
    }

    let has_any_fx = vignette_int > 0.005
        || chroma_ab > 0.05
        || glow_rad > 0.1
        || motion_blur_dist > 0.1
        || hue_deg.abs() > 0.5
        || pixel_sz > 1.5
        || noise_amt > 0.005
        || tint_amt > 0.005;
    let mut fx_changed = false;
    let mut reset_fx = false;

    panel_section(
        ui,
        (clip.id, "sec_gpu_fx"),
        "Efek Visual",
        has_any_fx,
        |ui| {
            ui.add_enabled_ui(has_any_fx, |ui| {
                if subtle_button(ui, "Reset") {
                    reset_fx = true;
                }
            });
        },
        |ui| {
            if stacked_slider_row(ui, "Vignette", &mut vignette_int, 0.0..=1.0, "", 2) {
                fx_changed = true;
            }
            ui.add_enabled_ui(vignette_int > 0.005, |ui| {
                if stacked_slider_row(ui, "Radius Vignette", &mut vignette_rad, 0.05..=1.0, "", 2) {
                    fx_changed = true;
                }
            });
            if stacked_slider_row(ui, "Radius Cahaya", &mut glow_rad, 0.0..=48.0, "px", 1) {
                fx_changed = true;
            }
            ui.add_enabled_ui(glow_rad > 0.1, |ui| {
                if stacked_slider_row(ui, "Intensitas Cahaya", &mut glow_int, 0.0..=2.0, "", 2) {
                    fx_changed = true;
                }
                if let Some(nh) = color_picker_field(ui, (clip.id, "glow_col"), "Warna Cahaya", &glow_col) {
                    glow_col = nh;
                    fx_changed = true;
                }
            });
            if stacked_slider_row(ui, "Aberasi Kromatik", &mut chroma_ab, 0.0..=24.0, "px", 1) {
                fx_changed = true;
            }
            ui.add_enabled_ui(chroma_ab > 0.05, |ui| {
                if stacked_slider_row(ui, "Sudut Aberasi", &mut chroma_ab_ang, -180.0..=180.0, "°", 0) {
                    fx_changed = true;
                }
            });
            if stacked_slider_row(ui, "Blur Gerak", &mut motion_blur_dist, 0.0..=32.0, "px", 1) {
                fx_changed = true;
            }
            ui.add_enabled_ui(motion_blur_dist > 0.1, |ui| {
                if stacked_slider_row(ui, "Sudut Blur Gerak", &mut motion_blur_ang, -180.0..=180.0, "°", 0) {
                    fx_changed = true;
                }
            });
            if stacked_slider_row(ui, "Putar Rona", &mut hue_deg, -180.0..=180.0, "°", 0) {
                fx_changed = true;
            }
            if stacked_slider_row(ui, "Pikselasi", &mut pixel_sz, 1.0..=64.0, "px", 0) {
                fx_changed = true;
            }
            if stacked_slider_row(ui, "Butiran Film", &mut noise_amt, 0.0..=1.0, "", 2) {
                fx_changed = true;
            }
            ui.add_enabled_ui(noise_amt > 0.005, |ui| {
                if switch_row(ui, (clip.id, "noise_mono"), "Butiran Monokrom", &mut noise_mono) {
                    fx_changed = true;
                }
            });
            if stacked_slider_row(ui, "Lapisan Warna", &mut tint_amt, 0.0..=1.0, "", 2) {
                fx_changed = true;
            }
            ui.add_enabled_ui(tint_amt > 0.005, |ui| {
                if let Some(nh) = color_picker_field(ui, (clip.id, "tint_col"), "Warna Lapisan", &tint_col) {
                    tint_col = nh;
                    fx_changed = true;
                }
            });
        },
    );

    if reset_fx {
        actions.set_clip_fx_filters = Some((t_idx, clip.id, Vec::new()));
    } else if fx_changed {
        let mut out_fx = Vec::new();
        if vignette_int > 0.005 {
            out_fx.push(FilterEffect::Vignette {
                intensity: vignette_int,
                radius: vignette_rad,
            });
        }
        if glow_rad > 0.1 {
            out_fx.push(FilterEffect::Glow {
                radius: glow_rad,
                intensity: glow_int,
                color: glow_col,
            });
        }
        if chroma_ab > 0.05 {
            out_fx.push(FilterEffect::ChromaticAberration {
                offset: chroma_ab,
                angle_deg: chroma_ab_ang,
            });
        }
        if motion_blur_dist > 0.1 {
            out_fx.push(FilterEffect::MotionBlur {
                distance: motion_blur_dist,
                angle_deg: motion_blur_ang,
            });
        }
        if hue_deg.abs() > 0.5 {
            out_fx.push(FilterEffect::HueRotate { deg: hue_deg });
        }
        if pixel_sz > 1.5 {
            out_fx.push(FilterEffect::Pixelate { size: pixel_sz });
        }
        if noise_amt > 0.005 {
            out_fx.push(FilterEffect::Noise {
                amount: noise_amt,
                monochrome: noise_mono,
            });
        }
        if tint_amt > 0.005 {
            out_fx.push(FilterEffect::ColorTint {
                color: tint_col,
                amount: tint_amt,
            });
        }
        actions.set_clip_fx_filters = Some((t_idx, clip.id, out_fx));
    }
}

