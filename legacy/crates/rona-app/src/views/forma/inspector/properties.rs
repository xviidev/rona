use crate::components::button::{icon_button, ButtonSize};
use crate::components::icons::Icon;
use crate::components::input::switch_row;
use crate::components::panel::panel_title;
use crate::state::FormaActions;
use crate::theme;
use egui::{RichText, Vec2};
use rona_core::{Rona, RonaBody, ShapeGeometry};
use rona_forma::layer_bounds;

fn layer_kind_label(layer: &Rona) -> &'static str {
    match &layer.body {
        RonaBody::Text(_) => "Teks",
        RonaBody::Image { .. } => "Gambar",
        RonaBody::Shape(s) => match s {
            ShapeGeometry::Rect { .. } => "Persegi",
            ShapeGeometry::Circle { .. } => "Lingkaran",
            ShapeGeometry::Ellipse { .. } => "Elips",
            ShapeGeometry::Polygon { .. } => "Poligon",
            ShapeGeometry::Line { .. } => "Garis",
            ShapeGeometry::Path { .. } => "Path Vektor",
        },
        RonaBody::ComponentRef { .. } => "Elemen",
        _ => "Lapisan",
    }
}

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

fn copyable_id_row(ui: &mut egui::Ui, label: &str, full_id: &str) {
    let row_w = ui.available_width();
    let label_w = 92.0_f32.min(row_w * 0.40);
    let val_w = (row_w - label_w - 8.0).max(60.0);
    let copied_id = egui::Id::unique(("forma_prop_id_copied_ts", full_id));
    let now = ui.ctx().input(|i| i.time);
    let copied_recently = ui
        .ctx()
        .data(|d| d.get_temp::<f64>(copied_id))
        .is_some_and(|ts| now - ts < 1.5);

    ui.allocate_ui_with_layout(
        Vec2::new(row_w, 24.0),
        egui::Layout::left_to_right(egui::Align::Center),
        |ui| {
            ui.set_min_width(row_w);
            ui.set_max_width(row_w);
            ui.spacing_mut().item_spacing.x = 8.0;
            ui.allocate_ui_with_layout(
                Vec2::new(label_w, 24.0),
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
                Vec2::new(val_w, 24.0),
                egui::Layout::right_to_left(egui::Align::Center),
                |ui| {
                    ui.set_min_width(val_w);
                    ui.set_max_width(val_w);
                    ui.spacing_mut().item_spacing.x = 4.0;
                    let tip = if copied_recently {
                        "ID disalin!"
                    } else {
                        "Salin ID lengkap untuk skrip"
                    };
                    if icon_button(ui, Icon::Copy, copied_recently, ButtonSize::Small, tip)
                        .clicked()
                    {
                        ui.ctx().copy_text(full_id.to_string());
                        ui.ctx().data_mut(|d| d.insert_temp(copied_id, now));
                    }
                    let short_id = if full_id.len() > 13 {
                        format!("{}…", &full_id[..13])
                    } else {
                        full_id.to_string()
                    };
                    ui.add(
                        egui::Label::new(
                            RichText::new(short_id)
                                .monospace()
                                .size(11.0)
                                .color(theme::FOREGROUND),
                        )
                        .truncate(),
                    )
                    .on_hover_text(full_id);
                },
            );
        },
    );
}

/// Tab Properti Forma: seragam dan rapi seperti Reel, menampilkan identitas, ID Node + tombol salin, serta info geometri.
pub(super) fn show(
    ui: &mut egui::Ui,
    avail_w: f32,
    layer: &Rona,
    actions: &mut FormaActions,
) {
    let lid = layer.id;
    let mut name = layer.name.clone();
    let mut visible = layer.visible;
    let mut locked = layer.locked;
    let mut meta_changed = false;

    panel_title(ui, "Identitas Node");
    ui.spacing_mut().item_spacing.y = 6.0;

    let label_w = 92.0_f32.min(avail_w * 0.40);
    let field_w = (avail_w - label_w - 8.0).max(80.0);
    ui.allocate_ui_with_layout(
        Vec2::new(avail_w, 26.0),
        egui::Layout::left_to_right(egui::Align::Center),
        |ui| {
            ui.set_min_width(avail_w);
            ui.set_max_width(avail_w);
            ui.spacing_mut().item_spacing.x = 8.0;
            ui.allocate_ui_with_layout(
                Vec2::new(label_w, 26.0),
                egui::Layout::left_to_right(egui::Align::Center),
                |ui| {
                    ui.set_min_width(label_w);
                    ui.set_max_width(label_w);
                    ui.label(
                        RichText::new("Nama")
                            .size(11.5)
                            .color(theme::MUTED_FOREGROUND),
                    );
                },
            );
            if ui
                .add(
                    egui::TextEdit::singleline(&mut name)
                        .id_salt(("forma_layer_name", lid))
                        .desired_width(field_w),
                )
                .changed()
            {
                meta_changed = true;
            }
        },
    );

    copyable_id_row(ui, "ID Node", &lid.to_string());
    info_row(ui, "Tipe", layer_kind_label(layer));

    ui.add_space(6.0);
    let sep = ui.available_rect_before_wrap();
    ui.painter().line_segment(
        [sep.left_top(), sep.right_top()],
        egui::Stroke::new(1.0, theme::BORDER),
    );
    ui.add_space(4.0);

    let (bw, bh) = layer_bounds(layer);
    let eff_w = (bw * layer.placement.scale.x.abs()).round() as i32;
    let eff_h = (bh * layer.placement.scale.y.abs()).round() as i32;

    panel_title(ui, "Geometri & Status");
    info_row(ui, "Ukuran", &format!("{} × {} px", eff_w, eff_h));
    info_row(
        ui,
        "Posisi",
        &format!("{:.0}, {:.0} px", layer.placement.x_px(), layer.placement.y_px()),
    );
    info_row(
        ui,
        "Skala",
        &format!(
            "{:.0}% × {:.0}%",
            layer.placement.scale.x * 100.0,
            layer.placement.scale.y * 100.0
        ),
    );
    info_row(ui, "Rotasi", &format!("{:.1}°", layer.placement.rotation));
    if switch_row(ui, (lid, "forma_layer_vis_sw"), "Tampilkan", &mut visible) {
        meta_changed = true;
    }
    if switch_row(ui, (lid, "forma_layer_lock_sw"), "Kunci Lapisan", &mut locked) {
        meta_changed = true;
    }

    if meta_changed {
        actions.set_layer_meta = Some((lid, name, visible, locked));
    }
}
