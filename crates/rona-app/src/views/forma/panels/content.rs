use crate::components::color_picker::color_picker_field;
use crate::components::input::rich_text_input_editor;
use crate::components::panel::{panel_content, panel_section};
use crate::components::typography::font_family_picker;
use crate::state::{FormaActions, MediaItemUi};
use crate::theme;
use egui::{RichText, Stroke, Vec2};
use rona_core::{InputDef, InputKind, RonaBody};
use rona_forma::{page_spec, FormaWorkspace, CANVAS_PRESETS};

pub fn show(
    ui: &mut egui::Ui,
    workspace: &FormaWorkspace,
    media_items: &[MediaItemUi],
    actions: &mut FormaActions,
) {
    let Some(page) = workspace.active_page() else {
        return;
    };
    let (pw, ph, bg_hex) = page_spec(page);

    panel_content(ui, ("forma_content_scroll", page.id), |ui, avail_w| {
        // 1. Auto-Generated Data Form Panel from `InputDef` (active page + workspace root)
        let mut all_inputs: Vec<&InputDef> = Vec::new();
        for inp in &page.inputs {
            if !all_inputs.iter().any(|existing| existing.key == inp.key) {
                all_inputs.push(inp);
            }
        }
        for inp in &workspace.root.inputs {
            if !all_inputs.iter().any(|existing| existing.key == inp.key) {
                all_inputs.push(inp);
            }
        }

        if !all_inputs.is_empty() {
            let eff_inputs = workspace.effective_inputs();
            let mut group_order: Vec<&str> = Vec::new();
            for inp in &all_inputs {
                let g = inp
                    .group
                    .as_deref()
                    .filter(|s| !s.trim().is_empty())
                    .unwrap_or("Data Template");
                if !group_order.contains(&g) {
                    group_order.push(g);
                }
            }

            for group_name in group_order {
                panel_section(
                    ui,
                    ("forma_inp_grp", group_name),
                    group_name,
                    true,
                    |_| {},
                    |ui| {
                        for inp in all_inputs.iter().copied().filter(|i| {
                            i.group
                                .as_deref()
                                .filter(|s| !s.trim().is_empty())
                                .unwrap_or("Data Template")
                                == group_name
                        }) {
                            let cur_val = eff_inputs
                                .get(&inp.key)
                                .unwrap_or(&inp.default_value);
                            render_input_control(
                                ui,
                                avail_w + 28.0,
                                workspace,
                                media_items,
                                inp,
                                cur_val,
                                actions,
                            );
                        }
                    },
                );
            }
        }

        // 2. Quick-Edit Teks Lapisan Halaman Aktif
        let text_layers: Vec<_> = page
            .children
            .iter()
            .filter_map(|layer| match &layer.body {
                RonaBody::Text(doc) => Some((layer.id, layer.name.as_str(), doc)),
                _ => None,
            })
            .collect();

        if !text_layers.is_empty() {
            panel_section(
                ui,
                (page.id, "forma_quick_texts"),
                "Edit Cepat Teks Halaman",
                true,
                |_| {},
                |ui| {
                    for (lid, lname, doc) in text_layers {
                        ui.label(
                            RichText::new(lname)
                                .size(11.0)
                                .color(theme::MUTED_FOREGROUND),
                        );
                        let mut txt = doc.plain_text();
                        let resp = ui.add(
                            egui::TextEdit::singleline(&mut txt)
                                .id_salt(("forma_quick_text", lid))
                                .desired_width(avail_w),
                        );
                        if resp.changed() {
                            actions.update_text_layer = Some((
                                lid,
                                txt,
                                doc.font_family.clone(),
                                doc.font_size,
                                doc.font_weight,
                                doc.italic,
                                doc.align,
                            ));
                        }
                    }
                },
            );
        }

        // 3. Pengaturan Halaman (Warna Latar & Preset Ukuran Kanvas)
        panel_section(
            ui,
            (page.id, "forma_content_page_spec"),
            "Pengaturan Halaman",
            true,
            |_| {},
            |ui| {
                if let Some(picked_bg) =
                    color_picker_field(ui, "forma_page_bg", "Warna Latar", bg_hex)
                {
                    actions.set_page_spec = Some((pw, ph, picked_bg));
                }

                ui.add_space(4.0);
                ui.label(
                    RichText::new("Preset Ukuran Kanvas")
                        .size(11.5)
                        .color(theme::MUTED_FOREGROUND),
                );
                for &(label, w, h) in CANVAS_PRESETS {
                    let active = w == pw && h == ph;
                    if ui
                        .add(
                            egui::Button::new(RichText::new(label).size(11.5).color(if active {
                                theme::FORMA_INK
                            } else {
                                theme::FOREGROUND
                            }))
                            .fill(if active {
                                theme::FORMA_SURFACE
                            } else {
                                theme::INPUT
                            })
                            .stroke(Stroke::new(
                                1.0,
                                if active {
                                    theme::FORMA_INK
                                } else {
                                    theme::BORDER
                                },
                            ))
                            .min_size(Vec2::new(avail_w, 28.0)),
                        )
                        .clicked()
                    {
                        actions.set_page_spec = Some((w, h, bg_hex.to_string()));
                    }
                }
            },
        );
    });
}

pub(crate) fn render_input_control(
    ui: &mut egui::Ui,
    avail_w: f32,
    workspace: &FormaWorkspace,
    media_items: &[MediaItemUi],
    inp: &InputDef,
    cur_val: &serde_json::Value,
    actions: &mut FormaActions,
) {
    let field_w = (avail_w - 28.0).max(120.0);
    let show_label = |ui: &mut egui::Ui| {
        let lbl = ui.label(
            RichText::new(&inp.label)
                .size(11.0)
                .color(theme::MUTED_FOREGROUND),
        );
        if let Some(ref desc) = inp.description {
            if !desc.trim().is_empty() {
                lbl.on_hover_text(desc);
            }
        }
    };

    match &inp.kind {
        InputKind::RichText { features } => {
            let mut s = cur_val.as_str().unwrap_or("").to_string();
            if rich_text_input_editor(ui, ("forma_inp_rich", &inp.key), &inp.label, &mut s, features, field_w) {
                actions.set_forma_input =
                    Some((inp.key.clone(), serde_json::Value::String(s)));
            }
        }
        InputKind::Text => {
            show_label(ui);
            let mut s = cur_val.as_str().unwrap_or("").to_string();
            let resp = if s.contains('\n') {
                ui.add(
                    egui::TextEdit::multiline(&mut s)
                        .id_salt(("forma_inp_txt", &inp.key))
                        .desired_rows(2)
                        .desired_width(field_w),
                )
            } else {
                ui.add(
                    egui::TextEdit::singleline(&mut s)
                        .id_salt(("forma_inp_txt", &inp.key))
                        .desired_width(field_w),
                )
            };
            if resp.changed() {
                actions.set_forma_input =
                    Some((inp.key.clone(), serde_json::Value::String(s)));
            }
        }
        InputKind::Color => {
            let hex = cur_val.as_str().unwrap_or("#ffffff");
            if let Some(new_hex) =
                color_picker_field(ui, ("forma_inp_col", &inp.key), &inp.label, hex)
            {
                actions.set_forma_input =
                    Some((inp.key.clone(), serde_json::Value::String(new_hex)));
            }
        }
        InputKind::Number { min, max, step } => {
            let mut v = cur_val.as_f64().unwrap_or(*min);
            ui.horizontal(|ui| {
                show_label(ui);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let resp = ui.add(
                        egui::DragValue::new(&mut v)
                            .range(*min..=*max)
                            .speed((*step).max(0.01)),
                    );
                    if resp.changed() {
                        actions.set_forma_input = Some((inp.key.clone(), serde_json::json!(v)));
                    }
                });
            });
        }
        InputKind::Duration => {
            let mut v = cur_val.as_f64().unwrap_or(1.0);
            ui.horizontal(|ui| {
                show_label(ui);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let resp = ui.add(
                        egui::DragValue::new(&mut v)
                            .range(0.0..=3600.0)
                            .speed(0.1)
                            .suffix(" dtk"),
                    );
                    if resp.changed() {
                        actions.set_forma_input = Some((inp.key.clone(), serde_json::json!(v)));
                    }
                });
            });
        }
        InputKind::Boolean => {
            let mut b = cur_val.as_bool().unwrap_or(false);
            let resp = ui.checkbox(&mut b, &inp.label);
            if let Some(ref desc) = inp.description {
                if !desc.trim().is_empty() {
                    resp.clone().on_hover_text(desc);
                }
            }
            if resp.changed() {
                actions.set_forma_input = Some((inp.key.clone(), serde_json::Value::Bool(b)));
            }
        }
        InputKind::Select { options } => {
            let cur_s = cur_val
                .as_str()
                .unwrap_or_else(|| options.first().map(|s| s.as_str()).unwrap_or(""));
            ui.horizontal(|ui| {
                show_label(ui);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    egui::ComboBox::from_id_salt(("forma_inp_sel", &inp.key))
                        .width((field_w * 0.58).max(110.0))
                        .selected_text(cur_s)
                        .show_ui(ui, |ui| {
                            for opt in options {
                                if ui.selectable_label(cur_s == opt, opt).clicked() {
                                    actions.set_forma_input = Some((
                                        inp.key.clone(),
                                        serde_json::Value::String(opt.clone()),
                                    ));
                                }
                            }
                        });
                });
            });
        }
        InputKind::Asset => {
            let cur_s = cur_val.as_str().unwrap_or("");
            let selected_label = media_items
                .iter()
                .find(|m| m.id.to_string() == cur_s || m.title == cur_s)
                .map(|m| m.title.as_str())
                .unwrap_or(if cur_s.is_empty() {
                    "Pilih Aset..."
                } else {
                    cur_s
                });
            ui.horizontal(|ui| {
                show_label(ui);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    egui::ComboBox::from_id_salt(("forma_inp_asset", &inp.key))
                        .width((field_w * 0.58).max(110.0))
                        .selected_text(selected_label)
                        .show_ui(ui, |ui| {
                            if ui.selectable_label(cur_s.is_empty(), "(Kosong)").clicked() {
                                actions.set_forma_input = Some((
                                    inp.key.clone(),
                                    serde_json::Value::String(String::new()),
                                ));
                            }
                            for item in media_items {
                                let id_str = item.id.to_string();
                                if ui
                                    .selectable_label(cur_s == id_str, &item.title)
                                    .clicked()
                                {
                                    actions.set_forma_input = Some((
                                        inp.key.clone(),
                                        serde_json::Value::String(id_str),
                                    ));
                                }
                            }
                        });
                });
            });
        }
        InputKind::Font => {
            show_label(ui);
            let mut ff = cur_val.as_str().unwrap_or("Inter").to_string();
            if font_family_picker(
                ui,
                ("forma_inp_font", &inp.key),
                field_w,
                &mut ff,
                &workspace.root.fonts,
            ) {
                actions.set_forma_input =
                    Some((inp.key.clone(), serde_json::Value::String(ff)));
            }
        }
        InputKind::Vec2 => {
            let mut x = cur_val
                .as_array()
                .and_then(|a| a.first())
                .and_then(|v| v.as_f64())
                .unwrap_or(0.0);
            let mut y = cur_val
                .as_array()
                .and_then(|a| a.get(1))
                .and_then(|v| v.as_f64())
                .unwrap_or(0.0);
            ui.horizontal(|ui| {
                show_label(ui);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let ry = ui.add(egui::DragValue::new(&mut y).prefix("Y ").speed(1.0));
                    let rx = ui.add(egui::DragValue::new(&mut x).prefix("X ").speed(1.0));
                    if rx.changed() || ry.changed() {
                        actions.set_forma_input =
                            Some((inp.key.clone(), serde_json::json!([x, y])));
                    }
                });
            });
        }
    }
}
