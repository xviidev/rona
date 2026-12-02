use crate::components::button::subtle_button;
use crate::components::panel::panel_section;
use crate::components::slider::stacked_slider_row;
use crate::state::FormaActions;
use rona_core::{ColorAdjust, Rona};

pub(super) fn show(
    ui: &mut egui::Ui,
    _avail_w: f32,
    layer: &Rona,
    actions: &mut FormaActions,
) {
    let lid = layer.id;
    let mut adj = layer.style.color_adjust().unwrap_or_default();
    let mut changed = false;

    let adj_active = !adj.is_neutral();
    let mut reset_adj = false;

    panel_section(
        ui,
        (lid, "forma_sec_color_adjust"),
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
            if stacked_slider_row(ui, "Eksposur", &mut adj.exposure, -2.0..=2.0, " EV", 2) {
                changed = true;
            }
            if stacked_slider_row(ui, "Kecerahan", &mut adj.brightness, -1.0..=1.0, "", 2) {
                changed = true;
            }
            if stacked_slider_row(ui, "Kontras", &mut adj.contrast, -1.0..=1.0, "", 2) {
                changed = true;
            }
            if stacked_slider_row(ui, "Saturasi", &mut adj.saturation, -1.0..=1.0, "", 2) {
                changed = true;
            }
            if stacked_slider_row(ui, "Vibransi", &mut adj.vibrance, -1.0..=1.0, "", 2) {
                changed = true;
            }
            if stacked_slider_row(ui, "Suhu Warna", &mut adj.temperature, -1.0..=1.0, "", 2) {
                changed = true;
            }
            if stacked_slider_row(ui, "Corak", &mut adj.tint, -1.0..=1.0, "", 2) {
                changed = true;
            }
        },
    );

    panel_section(
        ui,
        (lid, "forma_sec_tone_detail"),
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
        actions.set_layer_color_adjust = Some((lid, adj));
    }
}
