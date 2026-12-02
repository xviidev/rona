use crate::components::button::full_width_button;
use crate::components::icons::Icon;
use crate::components::input::{labeled_row, switch_row};
use crate::components::panel::panel_section;
use crate::state::FormaActions;
use crate::theme;
use egui::RichText;
use rona_core::{Rona, RonaBody};
use rona_forma::layer_bounds;

fn layer_kind_label(layer: &Rona) -> &'static str {
    match &layer.body {
        RonaBody::Text(_) => "Teks",
        RonaBody::Image { .. } => "Gambar",
        RonaBody::Rect { .. } => "Persegi",
        RonaBody::Circle { .. } => "Lingkaran",
        RonaBody::Ellipse { .. } => "Elips",
        RonaBody::Polygon { .. } => "Poligon",
        RonaBody::Path { .. } => "Path Vektor",
        RonaBody::ComponentRef { .. } => "Elemen .rona",
        _ => "Lapisan",
    }
}

pub(super) fn show(
    ui: &mut egui::Ui,
    avail_w: f32,
    layer: &Rona,
    actions: &mut FormaActions,
) {
    let lid = layer.id;
    let mut name = layer.name.clone();
    let mut visible = layer.timing.visible;
    let mut locked = layer.timing.locked;
    let mut meta_changed = false;

    panel_section(
        ui,
        (lid, "forma_sec_prop_identity"),
        "Identitas",
        true,
        |_| {},
        |ui| {
            ui.label(
                RichText::new("Nama Lapisan")
                    .size(11.0)
                    .color(theme::MUTED_FOREGROUND),
            );
            if ui
                .add(
                    egui::TextEdit::singleline(&mut name)
                        .id_salt(("forma_layer_name", lid))
                        .desired_width(avail_w),
                )
                .changed()
            {
                meta_changed = true;
            }

            if switch_row(ui, (lid, "forma_layer_vis_sw"), "Tampilkan", &mut visible) {
                meta_changed = true;
            }
            if switch_row(ui, (lid, "forma_layer_lock_sw"), "Kunci Lapisan", &mut locked) {
                meta_changed = true;
            }
        },
    );

    if meta_changed {
        actions.set_layer_meta = Some((lid, name, visible, locked));
    }

    panel_section(
        ui,
        (lid, "forma_sec_prop_actions"),
        "Urutan & Aksi",
        true,
        |_| {},
        |ui| {
            let half_w = ((avail_w - 6.0) * 0.5).max(80.0);
            ui.horizontal(|ui| {
                if full_width_button(ui, None, "Naikkan", false, half_w, 28.0).clicked() {
                    actions.reorder_layer = Some((lid, 1));
                }
                if full_width_button(ui, None, "Turunkan", false, half_w, 28.0).clicked() {
                    actions.reorder_layer = Some((lid, -1));
                }
            });
            if full_width_button(ui, Some(Icon::Copy), "Gandakan Lapisan", false, avail_w, 30.0)
                .clicked()
            {
                actions.duplicate_layer = Some(lid);
            }
            if full_width_button(ui, Some(Icon::Trash), "Hapus Lapisan", false, avail_w, 30.0)
                .clicked()
            {
                actions.delete_layer = Some(lid);
            }
        },
    );

    panel_section(
        ui,
        (lid, "forma_sec_prop_info"),
        "Info Lapisan",
        true,
        |_| {},
        |ui| {
            let (bw, bh) = layer_bounds(layer);
            let eff_w = (bw * layer.placement.scale_x.abs()).round() as i32;
            let eff_h = (bh * layer.placement.scale_y.abs()).round() as i32;

            labeled_row(ui, "Tipe", |ui| {
                ui.label(
                    RichText::new(layer_kind_label(layer))
                        .size(11.5)
                        .color(theme::FOREGROUND),
                );
            });
            labeled_row(ui, "Ukuran Efektif", |ui| {
                ui.label(
                    RichText::new(format!("{} × {} px", eff_w, eff_h))
                        .monospace()
                        .size(11.5)
                        .color(theme::FOREGROUND),
                );
            });
            labeled_row(ui, "Posisi", |ui| {
                ui.label(
                    RichText::new(format!(
                        "{:.0}, {:.0} px",
                        layer.placement.x, layer.placement.y
                    ))
                    .monospace()
                    .size(11.5)
                    .color(theme::FOREGROUND),
                );
            });
        },
    );
}
