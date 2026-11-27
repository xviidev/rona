use crate::components::button::{icon_button, IconButtonSize};
use crate::components::color_picker::color_picker_field;
use crate::components::icons::Icon;
use crate::components::panel::panel_title;
use crate::state::FormaActions;
use crate::theme;
use crate::views::forma::panels::{labeled_slider, section_card};
use egui::{RichText, Stroke, Vec2};
use rona_core::rona::RonaBody;
use rona_forma::{layer_fill_hex, layer_stroke, FormaWorkspace};

pub fn show(
    ui: &mut egui::Ui,
    avail_w: f32,
    workspace: &FormaWorkspace,
    actions: &mut FormaActions,
) {
    section_card(ui, avail_w, |ui| {
        panel_title(ui, "Bentuk Dasar");
        let shapes = [
            ("Kotak", "rect", "#6366f1", 0.0_f32),
            ("Kartu Bulat", "rect", "#ec4899", 28.0_f32),
            ("Lingkaran", "circle", "#10b981", 0.0_f32),
            ("Segitiga", "poly3", "#f59e0b", 0.0_f32),
            ("Segi Enam", "poly6", "#06b6d4", 0.0_f32),
        ];
        for (label, kind, hex, rad) in shapes {
            if ui
                .add(
                    egui::Button::new(RichText::new(label).size(12.0).color(theme::FOREGROUND))
                        .fill(theme::INPUT)
                        .stroke(Stroke::new(1.0, theme::BORDER))
                        .min_size(Vec2::new(avail_w - 28.0, 32.0)),
                )
                .clicked()
            {
                match kind {
                    "rect" => {
                        actions.add_rect = Some((label.to_string(), 320.0, 220.0, hex, rad))
                    }
                    "circle" => actions.add_circle = Some((label.to_string(), 240.0, hex)),
                    "poly3" => actions.add_polygon = Some((label.to_string(), 3, 240.0, hex)),
                    _ => actions.add_polygon = Some((label.to_string(), 6, 240.0, hex)),
                }
            }
        }
    });

    if let Some(layer) = workspace.selected_layer() {
        let lid = layer.id;
        section_card(ui, avail_w, |ui| {
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(&layer.name)
                        .size(12.5)
                        .strong()
                        .color(theme::FOREGROUND),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if icon_button(ui, Icon::Trash, false, IconButtonSize::Small, "Hapus").clicked()
                    {
                        actions.delete_layer = Some(lid);
                    }
                    if icon_button(ui, Icon::Copy, false, IconButtonSize::Small, "Gandakan")
                        .clicked()
                    {
                        actions.duplicate_layer = Some(lid);
                    }
                });
            });

            let mut px = layer.placement.x;
            let mut py = layer.placement.y;
            let mut rot = layer.placement.rotation_deg;
            let mut op = layer.style.opacity * 100.0;

            let c1 = labeled_slider(ui, "Posisi X", &mut px, -1200.0..=1200.0, "px");
            let c2 = labeled_slider(ui, "Posisi Y", &mut py, -1200.0..=1200.0, "px");
            if c1 || c2 {
                actions.move_layer_pos = Some((lid, px, py));
            }

            let c_rot = labeled_slider(ui, "Rotasi", &mut rot, -180.0..=180.0, "°");
            let c_op = labeled_slider(ui, "Opasitas", &mut op, 0.0..=100.0, "%");

            let mut new_fill: Option<String> = None;
            if let Some(cur_hex) = layer_fill_hex(layer) {
                if let Some(picked) =
                    color_picker_field(ui, ("forma_fill", lid), "Warna Isi", cur_hex)
                {
                    new_fill = Some(picked);
                }
            }

            let mut new_rad: Option<f32> = None;
            if let RonaBody::Rect { corner_radius, .. } = &layer.body {
                let mut r = corner_radius[0];
                if labeled_slider(ui, "Radius Sudut", &mut r, 0.0..=200.0, "px") {
                    new_rad = Some(r);
                }
            }

            let mut new_stroke: Option<Option<(String, f32)>> = None;
            if !matches!(
                layer.body,
                RonaBody::Image { .. } | RonaBody::ComponentRef { .. }
            ) {
                let existing = layer_stroke(layer);
                let mut sw = existing.map(|s| s.width).unwrap_or(0.0);
                let cur_stroke_hex = existing
                    .map(|s| s.paint.primary_hex())
                    .unwrap_or("#ffffff");
                let picked_stroke =
                    color_picker_field(ui, ("forma_stroke", lid), "Garis Tepi", cur_stroke_hex);
                let sw_changed = labeled_slider(ui, "Tebal Garis", &mut sw, 0.0..=32.0, "px");
                if picked_stroke.is_some() || sw_changed {
                    if sw <= 0.05 && picked_stroke.is_none() {
                        new_stroke = Some(None);
                    } else {
                        let hex = picked_stroke.unwrap_or_else(|| cur_stroke_hex.to_string());
                        new_stroke = Some(Some((hex, sw.max(1.0))));
                    }
                }
            }

            if c_rot || c_op || new_fill.is_some() || new_rad.is_some() || new_stroke.is_some() {
                actions.update_layer_style = Some((
                    lid,
                    new_fill,
                    if c_op { Some(op / 100.0) } else { None },
                    if c_rot { Some(rot) } else { None },
                    new_rad,
                    new_stroke,
                ));
            }
        });
    }
}
