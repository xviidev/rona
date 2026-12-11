use crate::components::typography::font_family_picker;
use crate::components::color_picker::color_picker_field;
use crate::components::input::{
    pick_asset_file_dialog, rich_text_spans_editor, select_row, spans_from_input_value,
    switch_row, vec2_row, visual_asset_picker, AssetPickerOutcome,
};
use crate::components::panel::{empty_state, panel_content, panel_section};
use crate::components::slider::stacked_slider_row;
use crate::state::{FormaActions, MediaItemUi};
use crate::theme;
use egui::{RichText, Stroke, Vec2};
use rona_core::{InputDef, InputKind};
use rona_forma::FormaWorkspace;

pub fn show(
    ui: &mut egui::Ui,
    workspace: &FormaWorkspace,
    media_items: &[MediaItemUi],
    actions: &mut FormaActions,
) {
    let Some(page) = workspace.active_page() else {
        return;
    };

    panel_content(ui, ("forma_content_scroll", page.id), |ui, avail_w| {
        let eff_inputs = workspace.effective_inputs();
        let mut script_declared = rona_core::extract_script_declared_inputs_with_values(
            page,
            workspace.root.script.as_deref(),
            &eff_inputs,
        );
        for def in &mut script_declared {
            if def.group.is_none() {
                def.group = Some("Input Skrip".to_string());
            }
        }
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
        for inp in &script_declared {
            if !all_inputs.iter().any(|existing| existing.key == inp.key) {
                all_inputs.push(inp);
            }
        }

        if all_inputs.is_empty() {
            empty_state(
                ui,
                avail_w,
                "Belum Ada Konten",
                Some("Pilih template atau deklarasikan rona.input(...) di Skrip untuk mengisi konten di sini."),
            );
            return;
        }

        let mut group_order: Vec<&str> = Vec::new();
        for inp in &all_inputs {
            let g = inp.group.as_deref().unwrap_or("Umum");
            if !group_order.contains(&g) {
                group_order.push(g);
            }
        }
        for grp_name in group_order {
            let grp_inputs: Vec<&InputDef> = all_inputs
                .iter()
                .copied()
                .filter(|inp| inp.group.as_deref().unwrap_or("Umum") == grp_name)
                .collect();
            panel_section(
                ui,
                ("forma_data_grp", page.id, grp_name),
                grp_name,
                true,
                |_| {},
                |ui| {
                    ui.spacing_mut().item_spacing.y = 8.0;
                    for inp in grp_inputs {
                        let cur_val = eff_inputs.get(&inp.key).unwrap_or(&inp.default_value);
                        render_input_control(
                            ui,
                            avail_w + 16.0,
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
            let mut spans = spans_from_input_value(cur_val);
            if rich_text_spans_editor(ui, ("forma_inp_rich", &inp.key), &inp.label, &mut spans, features, field_w) {
                if let Ok(val) = serde_json::to_value(&spans) {
                    actions.set_forma_input = Some((inp.key.clone(), val));
                }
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
            let mut v = cur_val.as_f64().unwrap_or(*min) as f32;
            let decimals = if *step >= 1.0 {
                0
            } else if *step >= 0.1 {
                1
            } else {
                2
            };
            if stacked_slider_row(
                ui,
                &inp.label,
                &mut v,
                (*min as f32)..=(*max as f32),
                "",
                decimals,
            ) {
                actions.set_forma_input = Some((inp.key.clone(), serde_json::json!(v)));
            }
        }
        InputKind::Duration => {
            let mut v = cur_val.as_f64().unwrap_or(1.0) as f32;
            if stacked_slider_row(ui, &inp.label, &mut v, 0.1..=60.0, " dtk", 2) {
                actions.set_forma_input = Some((inp.key.clone(), serde_json::json!(v)));
            }
        }
        InputKind::Boolean => {
            let mut b = cur_val.as_bool().unwrap_or(false);
            if switch_row(ui, ("forma_inp_bool", &inp.key), &inp.label, &mut b) {
                actions.set_forma_input = Some((inp.key.clone(), serde_json::Value::Bool(b)));
            }
        }
        InputKind::Select { options } => {
            let cur_s = cur_val
                .as_str()
                .unwrap_or_else(|| options.first().map(|s| s.as_str()).unwrap_or(""));
            select_row(ui, ("forma_inp_sel", &inp.key), &inp.label, cur_s, |ui| {
                for opt in options {
                    if ui.selectable_label(cur_s == opt, opt).clicked() {
                        actions.set_forma_input = Some((
                            inp.key.clone(),
                            serde_json::Value::String(opt.clone()),
                        ));
                    }
                }
            });
        }
        InputKind::Asset { kinds } => {
            show_label(ui);
            let cur_s = cur_val.as_str().unwrap_or("");
            match visual_asset_picker(
                ui,
                ("forma_inp_asset", inp.key.as_str()),
                cur_s,
                media_items,
                kinds,
            ) {
                Some(AssetPickerOutcome::Selected(new_val)) => {
                    actions.set_forma_input = Some((
                        inp.key.clone(),
                        serde_json::Value::String(new_val),
                    ));
                }
                Some(AssetPickerOutcome::PickFile) => {
                    actions.pick_input_image = Some((inp.key.clone(), kinds.clone()));
                }
                Some(AssetPickerOutcome::PasteClipboard) => {
                    actions.paste_input_image = Some(inp.key.clone());
                }
                None => {}
            }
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
            if vec2_row(ui, &inp.label, &mut x, &mut y) {
                actions.set_forma_input =
                    Some((inp.key.clone(), serde_json::json!([x, y])));
            }
        }
        InputKind::List { item_fields } => {
            show_label(ui);
            let mut items_arr: Vec<serde_json::Value> = cur_val
                .as_array()
                .cloned()
                .unwrap_or_default();
            let mut list_changed = false;
            let mut remove_idx: Option<usize> = None;

            for (idx, item_val) in items_arr.iter_mut().enumerate() {
                if !item_val.is_object() {
                    *item_val = serde_json::json!({});
                }
                let Some(obj) = item_val.as_object_mut() else {
                    continue;
                };
                egui::Frame::NONE
                    .fill(theme::CONTROL_BG)
                    .stroke(Stroke::new(1.0, theme::BORDER))
                    .corner_radius(egui::CornerRadius::same(theme::RADIUS_SM))
                    .inner_margin(egui::Margin::same(6))
                    .show(ui, |ui| {
                        ui.set_width((field_w - 4.0).max(110.0));
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new(format!("Item #{}", idx + 1))
                                    .size(10.5)
                                    .strong()
                                    .color(theme::FOREGROUND),
                            );
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                if ui
                                    .add(
                                        egui::Button::new(
                                            RichText::new("Hapus")
                                                .size(9.5)
                                                .color(theme::MUTED_FOREGROUND),
                                        )
                                        .fill(theme::INPUT)
                                        .stroke(Stroke::new(1.0, theme::BORDER))
                                        .min_size(Vec2::new(40.0, 18.0)),
                                    )
                                    .clicked()
                                {
                                    remove_idx = Some(idx);
                                }
                            });
                        });
                        for field in item_fields {
                            let entry = obj
                                .entry(field.key.clone())
                                .or_insert_with(|| field.default_value.clone());
                            match &field.kind {
                                InputKind::Color => {
                                    let hex = entry.as_str().unwrap_or("#ffffff");
                                    if let Some(new_hex) = color_picker_field(
                                        ui,
                                        ("forma_list_col", &inp.key, idx, &field.key),
                                        &field.label,
                                        hex,
                                    ) {
                                        *entry = serde_json::Value::String(new_hex);
                                        list_changed = true;
                                    }
                                }
                                InputKind::Asset { kinds } => {
                                    ui.label(
                                        RichText::new(&field.label)
                                            .size(10.0)
                                            .color(theme::MUTED_FOREGROUND),
                                    );
                                    let cur_p = entry.as_str().unwrap_or("");
                                    match visual_asset_picker(
                                        ui,
                                        ("forma_list_asset", inp.key.as_str(), idx, field.key.as_str()),
                                        cur_p,
                                        media_items,
                                        kinds,
                                    ) {
                                        Some(AssetPickerOutcome::Selected(new_val)) => {
                                            *entry = serde_json::Value::String(new_val);
                                            list_changed = true;
                                        }
                                        Some(AssetPickerOutcome::PasteClipboard) => {
                                            if let Ok(
                                                crate::components::clipboard_media::ClipboardMediaPayload::ImageFile(p),
                                            ) = crate::components::clipboard_media::read_clipboard_media()
                                            {
                                                *entry = serde_json::Value::String(
                                                    p.to_string_lossy().into_owned(),
                                                );
                                                list_changed = true;
                                            }
                                        }
                                        Some(AssetPickerOutcome::PickFile) => {
                                            if let Some(path) = pick_asset_file_dialog(kinds) {
                                                *entry = serde_json::Value::String(
                                                    path.to_string_lossy().into_owned(),
                                                );
                                                list_changed = true;
                                            }
                                        }
                                        None => {}
                                    }
                                }
                                _ => {
                                    let mut s = entry.as_str().unwrap_or("").to_string();
                                    let resp = ui.add(
                                        egui::TextEdit::singleline(&mut s)
                                            .id_salt(("forma_list_txt", &inp.key, idx, &field.key))
                                            .hint_text(&field.label)
                                            .desired_width((field_w - 18.0).max(90.0)),
                                    );
                                    if resp.changed() {
                                        *entry = serde_json::Value::String(s);
                                        list_changed = true;
                                    }
                                }
                            }
                        }
                    });
                ui.add_space(4.0);
            }

            if let Some(ri) = remove_idx {
                if ri < items_arr.len() {
                    items_arr.remove(ri);
                    list_changed = true;
                }
            }

            if ui
                .add(
                    egui::Button::new(
                        RichText::new("+ Tambah Item")
                            .size(11.0)
                            .color(theme::FORMA_INK),
                    )
                    .fill(theme::FORMA_SURFACE)
                    .stroke(Stroke::new(1.0, theme::FORMA_INK.gamma_multiply(0.5)))
                    .min_size(Vec2::new(field_w, 24.0)),
                )
                .clicked()
            {
                let mut new_obj = serde_json::Map::new();
                for field in item_fields {
                    new_obj.insert(field.key.clone(), field.default_value.clone());
                }
                items_arr.push(serde_json::Value::Object(new_obj));
                list_changed = true;
            }

            if list_changed {
                actions.set_forma_input =
                    Some((inp.key.clone(), serde_json::Value::Array(items_arr)));
            }
        }
    }
}
