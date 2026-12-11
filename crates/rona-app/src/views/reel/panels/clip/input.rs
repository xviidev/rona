use crate::components::color_picker::color_picker_field;
use crate::components::input::{rich_text_spans_editor, select_row, spans_from_input_value, switch_row};
use crate::components::panel::{empty_state, panel_section};
use crate::components::slider::stacked_slider_row;
use crate::state::ReelActions;
use crate::theme;
use egui::RichText;
use rona_core::{InputKind, Rona, RonaBody, RonaPackage};

pub(super) fn show(
    ui: &mut egui::Ui,
    avail_w: f32,
    t_idx: usize,
    clip: &Rona,
    elements: &[RonaPackage],
    actions: &mut ReelActions,
) {
    let RonaBody::ComponentRef {
        target_id,
        input_overrides,
        ..
    } = &clip.body
    else {
        return;
    };

    let Some(pkg) = elements.iter().find(|e| e.manifest.id == *target_id) else {
        empty_state(
            ui,
            avail_w,
            "Elemen Tidak Ditemukan",
            Some("Paket untuk elemen ini tidak tersedia di folder elemen."),
        );
        return;
    };

    let mut elem_inputs = pkg.root.inputs.clone();
    for def in rona_core::extract_script_declared_inputs_with_values(&pkg.root, None, input_overrides) {
        if !elem_inputs.iter().any(|existing| existing.key == def.key) {
            elem_inputs.push(def);
        }
    }
    if elem_inputs.is_empty() {
        empty_state(
            ui,
            avail_w,
            "Tidak Ada Input",
            Some("Elemen ini tidak mendefinisikan input kustom."),
        );
        return;
    }

    panel_section(ui, (clip.id, "sec_elem_params"), "Input Elemen", true, |_| {}, |ui| {
        for param in &elem_inputs {
            let cur_val = input_overrides
                .get(&param.key)
                .unwrap_or(&param.default_value);
            match &param.kind {
                InputKind::Color => {
                    let hex = cur_val.as_str().unwrap_or("#ffffff");
                    if let Some(new_hex) =
                        color_picker_field(ui, (clip.id, &param.key), &param.label, hex)
                    {
                        actions.set_clip_input = Some((
                            t_idx,
                            clip.id,
                            param.key.clone(),
                            serde_json::Value::String(new_hex),
                        ));
                    }
                }
                InputKind::Number { min, max, .. } => {
                    let mut v = cur_val.as_f64().unwrap_or(1.0) as f32;
                    if stacked_slider_row(
                        ui,
                        &param.label,
                        &mut v,
                        (*min as f32)..=(*max as f32),
                        "",
                        2,
                    ) {
                        actions.set_clip_input = Some((
                            t_idx,
                            clip.id,
                            param.key.clone(),
                            serde_json::json!(v),
                        ));
                    }
                }
                InputKind::Duration => {
                    let mut v = cur_val.as_f64().unwrap_or(1.0) as f32;
                    if stacked_slider_row(ui, &param.label, &mut v, 0.1..=30.0, " dtk", 2) {
                        actions.set_clip_input = Some((
                            t_idx,
                            clip.id,
                            param.key.clone(),
                            serde_json::json!(v),
                        ));
                    }
                }
                InputKind::RichText { features } => {
                    let mut spans = spans_from_input_value(cur_val);
                    let w = ui.available_width().max(120.0);
                    if rich_text_spans_editor(
                        ui,
                        (clip.id, "input_rich", &param.key),
                        &param.label,
                        &mut spans,
                        features,
                        w,
                    ) {
                        if let Ok(val) = serde_json::to_value(&spans) {
                            actions.set_clip_input = Some((
                                t_idx,
                                clip.id,
                                param.key.clone(),
                                val,
                            ));
                        }
                    }
                }
                InputKind::Text => {
                    let mut s = cur_val.as_str().unwrap_or("").to_string();
                    ui.label(
                        RichText::new(&param.label)
                            .size(10.5)
                            .color(theme::MUTED_FOREGROUND),
                    );
                    if ui.text_edit_singleline(&mut s).changed() {
                        actions.set_clip_input = Some((
                            t_idx,
                            clip.id,
                            param.key.clone(),
                            serde_json::Value::String(s),
                        ));
                    }
                }
                InputKind::Boolean => {
                    let mut b = cur_val.as_bool().unwrap_or(false);
                    if switch_row(ui, (clip.id, "input_bool", &param.key), &param.label, &mut b) {
                        actions.set_clip_input = Some((
                            t_idx,
                            clip.id,
                            param.key.clone(),
                            serde_json::Value::Bool(b),
                        ));
                    }
                }
                InputKind::Select { options } => {
                    let cur_s = cur_val
                        .as_str()
                        .unwrap_or_else(|| options.first().map(|s| s.as_str()).unwrap_or(""));
                    select_row(ui, (clip.id, "input_sel", &param.key), &param.label, cur_s, |ui| {
                        for opt in options {
                            if ui.selectable_label(cur_s == opt, opt).clicked() {
                                actions.set_clip_input = Some((
                                    t_idx,
                                    clip.id,
                                    param.key.clone(),
                                    serde_json::Value::String(opt.clone()),
                                ));
                            }
                        }
                    });
                }
                _ => {}
            }
        }
    });
}

