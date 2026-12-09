use crate::components::typography::font_family_picker;
use crate::components::color_picker::color_picker_field;
use crate::components::icons::Icon;
use crate::components::input::{rich_text_spans_editor, spans_from_input_value};
use crate::components::panel::{empty_state, panel_content};
use crate::state::{FormaActions, MediaItemUi};
use crate::theme;
use egui::{CornerRadius, Margin, RichText, Stroke, Vec2};
use rona_core::{AssetKind, InputDef, InputKind};
use rona_forma::FormaWorkspace;

enum PickerOutcome {
    Selected(String),
    PickFile,
    PasteClipboard,
}

fn picker_icon_btn(
    ui: &mut egui::Ui,
    icon: Icon,
    active: bool,
    tip: &str,
) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(24.0, 22.0), egui::Sense::click());
    let hov = resp.hovered();
    let fill = if active {
        theme::FORMA_SURFACE
    } else if hov {
        theme::HOVER_SURFACE
    } else {
        theme::INPUT
    };
    let stroke = if active {
        Stroke::new(1.0, theme::FORMA_INK)
    } else if hov {
        Stroke::new(1.0, theme::BORDER_HOVER)
    } else {
        Stroke::new(1.0, theme::BORDER)
    };
    ui.painter().rect(
        rect,
        CornerRadius::same(theme::RADIUS_SM),
        fill,
        stroke,
        egui::StrokeKind::Inside,
    );
    let fg = if active {
        theme::FORMA_INK
    } else if hov {
        egui::Color32::WHITE
    } else {
        theme::MUTED_FOREGROUND
    };
    icon.image(13.0, fg).paint_at(
        ui,
        egui::Rect::from_center_size(rect.center(), Vec2::splat(13.0)),
    );
    if hov {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    resp.on_hover_text(tip)
}

/// Pemilih aset media visual: kartu ringkas dengan tombol ikon-only (Galeri, File, Tempel, Hapus)
/// dan daftar aset bergaya list (identik dengan panel Aset).
fn show_visual_asset_picker(
    ui: &mut egui::Ui,
    id_salt: impl std::hash::Hash + Copy + std::fmt::Debug,
    field_w: f32,
    cur_val: &str,
    media_items: &[MediaItemUi],
) -> Option<PickerOutcome> {
    let mut outcome: Option<PickerOutcome> = None;
    let open_id = ui.scope_id().with(("forma_asset_picker_open", id_salt));
    let mut is_open = ui.ctx().data(|d| d.get_temp::<bool>(open_id).unwrap_or(false));

    let matched_item = media_items
        .iter()
        .find(|m| m.id.to_string() == cur_val || m.title == cur_val);
    let display_title: String = matched_item
        .map(|m| m.title.clone())
        .unwrap_or_else(|| {
            if cur_val.is_empty() {
                "Belum dipilih".to_string()
            } else {
                std::path::Path::new(cur_val)
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or(cur_val)
                    .to_string()
            }
        });

    egui::Frame::NONE
        .fill(theme::CARD)
        .stroke(Stroke::new(
            1.0,
            if is_open { theme::FORMA_INK } else { theme::BORDER },
        ))
        .corner_radius(CornerRadius::same(theme::RADIUS_MD))
        .inner_margin(Margin::symmetric(6, 5))
        .show(ui, |ui| {
            ui.set_width((field_w - 14.0).max(120.0));
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;

                // Thumbnail 32x32
                let (thumb_rect, thumb_resp) =
                    ui.allocate_exact_size(Vec2::splat(32.0), egui::Sense::click());
                ui.painter().rect_filled(
                    thumb_rect,
                    CornerRadius::same(theme::RADIUS_SM),
                    theme::INPUT,
                );
                if let Some(tex) = matched_item.and_then(|m| m.thumbnail.as_ref()) {
                    egui::Image::new((tex.id(), thumb_rect.size()))
                        .corner_radius(CornerRadius::same(theme::RADIUS_SM))
                        .paint_at(ui, thumb_rect);
                } else {
                    let ic = match matched_item.map(|m| m.kind) {
                        Some(AssetKind::Video) => Icon::Video,
                        Some(AssetKind::Audio) => Icon::Music,
                        _ => Icon::Image,
                    };
                    let ic_rect =
                        egui::Rect::from_center_size(thumb_rect.center(), Vec2::splat(15.0));
                    ic.image(15.0, theme::MUTED_FOREGROUND).paint_at(ui, ic_rect);
                }
                if thumb_resp.on_hover_text("Buka daftar aset").clicked() {
                    is_open = !is_open;
                }

                // Nama media
                let btn_count = if cur_val.is_empty() { 3.0 } else { 4.0 };
                let right_reserved = btn_count * 27.0 + 4.0;
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 1.0;
                    let max_lbl_w = (ui.available_width() - right_reserved).max(36.0);
                    let lbl_resp = ui.add_sized(
                        Vec2::new(max_lbl_w, 16.0),
                        egui::Label::new(
                            RichText::new(&display_title)
                                .size(11.0)
                                .color(if cur_val.is_empty() {
                                    theme::MUTED_FOREGROUND
                                } else {
                                    theme::FOREGROUND
                                }),
                        )
                        .truncate()
                        .sense(egui::Sense::click()),
                    );
                    if lbl_resp.clicked() {
                        is_open = !is_open;
                    }
                    let sub_lbl = matched_item
                        .map(|m| m.meta.as_str())
                        .unwrap_or(if cur_val.is_empty() {
                            "Pilih, unggah, atau tempel"
                        } else {
                            "File lokal"
                        });
                    ui.add_sized(
                        Vec2::new(max_lbl_w, 13.0),
                        egui::Label::new(
                            RichText::new(sub_lbl)
                                .size(9.5)
                                .color(theme::MUTED_FOREGROUND),
                        )
                        .truncate(),
                    );
                });

                // Tombol aksi ikon-only (kanan ke kiri)
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 3.0;
                    if !cur_val.is_empty()
                        && picker_icon_btn(ui, Icon::Close, false, "Kosongkan media").clicked()
                    {
                        outcome = Some(PickerOutcome::Selected(String::new()));
                    }
                    if picker_icon_btn(ui, Icon::Paste, false, "Tempel gambar dari clipboard")
                        .clicked()
                    {
                        outcome = Some(PickerOutcome::PasteClipboard);
                        is_open = false;
                    }
                    if picker_icon_btn(ui, Icon::Open, false, "Pilih file dari komputer")
                        .clicked()
                    {
                        outcome = Some(PickerOutcome::PickFile);
                        is_open = false;
                    }
                    if picker_icon_btn(
                        ui,
                        Icon::Assets,
                        is_open,
                        if is_open {
                            "Tutup daftar aset"
                        } else {
                            "Pilih dari daftar aset proyek"
                        },
                    )
                    .clicked()
                    {
                        is_open = !is_open;
                    }
                });
            });

            if is_open {
                ui.add_space(6.0);
                let filtered: Vec<&MediaItemUi> = media_items
                    .iter()
                    .filter(|m| m.kind == AssetKind::Image)
                    .collect();

                if filtered.is_empty() {
                    ui.label(
                        RichText::new("Belum ada gambar di proyek. Klik ikon Folder atau Tempel.")
                            .size(10.0)
                            .color(theme::MUTED_FOREGROUND),
                    );
                } else {
                    egui::ScrollArea::vertical()
                        .id_salt(("forma_asset_list", id_salt))
                        .max_height(176.0)
                        .show(ui, |ui| {
                            ui.spacing_mut().item_spacing.y = 4.0;
                            let row_w = (field_w - 22.0).max(116.0);
                            for item in filtered {
                                let id_str = item.id.to_string();
                                let is_sel = cur_val == id_str || cur_val == item.title;
                                let (rect, resp) = ui.allocate_exact_size(
                                    Vec2::new(row_w, 44.0),
                                    egui::Sense::click(),
                                );
                                let hov = resp.hovered();
                                ui.painter().rect(
                                    rect,
                                    CornerRadius::same(theme::RADIUS_SM),
                                    if is_sel {
                                        theme::FORMA_SURFACE
                                    } else if hov {
                                        theme::CARD_HOVER
                                    } else {
                                        theme::INPUT
                                    },
                                    Stroke::new(
                                        if is_sel { 1.4 } else { 1.0 },
                                        if is_sel {
                                            theme::FORMA_INK
                                        } else if hov {
                                            theme::BORDER_HOVER
                                        } else {
                                            theme::BORDER
                                        },
                                    ),
                                    egui::StrokeKind::Inside,
                                );

                                // Thumbnail 34x34 di kiri baris
                                let th_rect = egui::Rect::from_min_size(
                                    rect.min + Vec2::new(5.0, 5.0),
                                    Vec2::splat(34.0),
                                );
                                ui.painter().rect_filled(
                                    th_rect,
                                    CornerRadius::same(4),
                                    theme::CARD,
                                );
                                if let Some(tex) = item.thumbnail.as_ref() {
                                    let tex_size = tex.size_vec2();
                                    let src_aspect = (tex_size.x / tex_size.y.max(1.0)).max(0.01);
                                    let uv = if src_aspect > 1.0 {
                                        let w = 1.0 / src_aspect;
                                        let x0 = (1.0 - w) * 0.5;
                                        egui::Rect::from_min_max(
                                            egui::pos2(x0, 0.0),
                                            egui::pos2(x0 + w, 1.0),
                                        )
                                    } else {
                                        let h = src_aspect;
                                        let y0 = (1.0 - h) * 0.5;
                                        egui::Rect::from_min_max(
                                            egui::pos2(0.0, y0),
                                            egui::pos2(1.0, y0 + h),
                                        )
                                    };
                                    egui::Image::new((tex.id(), th_rect.size()))
                                        .uv(uv)
                                        .corner_radius(CornerRadius::same(4))
                                        .paint_at(ui, th_rect);
                                } else {
                                    let ic_r = egui::Rect::from_center_size(
                                        th_rect.center(),
                                        Vec2::splat(15.0),
                                    );
                                    Icon::Image
                                        .image(15.0, theme::MUTED_FOREGROUND)
                                        .paint_at(ui, ic_r);
                                }

                                // Judul + metadata
                                let txt_rect = egui::Rect::from_min_max(
                                    egui::Pos2::new(th_rect.max.x + 8.0, rect.min.y + 4.0),
                                    egui::Pos2::new(rect.max.x - 8.0, rect.max.y - 4.0),
                                );
                                let p_txt = ui.painter_at(txt_rect);
                                p_txt.text(
                                    egui::Pos2::new(txt_rect.min.x, txt_rect.min.y + 10.0),
                                    egui::Align2::LEFT_CENTER,
                                    &item.title,
                                    egui::FontId::proportional(11.0),
                                    if is_sel {
                                        theme::FORMA_INK
                                    } else {
                                        theme::FOREGROUND
                                    },
                                );
                                p_txt.text(
                                    egui::Pos2::new(txt_rect.min.x, txt_rect.min.y + 26.0),
                                    egui::Align2::LEFT_CENTER,
                                    &item.meta,
                                    egui::FontId::proportional(9.5),
                                    theme::MUTED_FOREGROUND,
                                );

                                if hov {
                                    ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                                }
                                if resp.on_hover_text(&item.title).clicked() {
                                    outcome = Some(PickerOutcome::Selected(id_str));
                                    is_open = false;
                                }
                            }
                        });
                }
            }
        });

    ui.ctx().data_mut(|d| {
        d.insert_temp(open_id, is_open);
    });
    outcome
}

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
        let mut script_declared =
            rona_core::extract_script_declared_inputs(page, workspace.root.script.as_deref());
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

        let eff_inputs = workspace.effective_inputs();
        ui.spacing_mut().item_spacing.y = 10.0;
        for inp in all_inputs {
            let cur_val = eff_inputs.get(&inp.key).unwrap_or(&inp.default_value);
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
            show_label(ui);
            let cur_s = cur_val.as_str().unwrap_or("");
            match show_visual_asset_picker(
                ui,
                ("forma_inp_asset", inp.key.as_str()),
                field_w,
                cur_s,
                media_items,
            ) {
                Some(PickerOutcome::Selected(new_val)) => {
                    actions.set_forma_input = Some((
                        inp.key.clone(),
                        serde_json::Value::String(new_val),
                    ));
                }
                Some(PickerOutcome::PickFile) => {
                    actions.pick_input_image = Some(inp.key.clone());
                }
                Some(PickerOutcome::PasteClipboard) => {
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
                                InputKind::Asset => {
                                    ui.label(
                                        RichText::new(&field.label)
                                            .size(10.0)
                                            .color(theme::MUTED_FOREGROUND),
                                    );
                                    let cur_p = entry.as_str().unwrap_or("");
                                    match show_visual_asset_picker(
                                        ui,
                                        ("forma_list_asset", inp.key.as_str(), idx, field.key.as_str()),
                                        (field_w - 14.0).max(120.0),
                                        cur_p,
                                        media_items,
                                    ) {
                                        Some(PickerOutcome::Selected(new_val)) => {
                                            *entry = serde_json::Value::String(new_val);
                                            list_changed = true;
                                        }
                                        Some(PickerOutcome::PasteClipboard) => {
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
                                        Some(PickerOutcome::PickFile) => {
                                            if let Some(path) = rfd::FileDialog::new()
                                                .set_title("Pilih Gambar")
                                                .add_filter(
                                                    "Gambar",
                                                    &["png", "jpg", "jpeg", "webp", "bmp"],
                                                )
                                                .pick_file()
                                            {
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
