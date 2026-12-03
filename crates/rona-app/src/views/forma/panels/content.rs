use crate::components::color_picker::color_picker_field;
use crate::components::input::rich_text_input_editor;
use crate::components::panel::{panel_content, panel_section};
use crate::components::typography::font_family_picker;
use crate::state::{FormaActions, MediaItemUi};
use crate::theme;
use crate::components::icons::Icon;
use egui::{CornerRadius, Margin, RichText, Stroke, Vec2};
use rona_core::{AssetKind, InputDef, InputKind};

/// Pemilih aset media visual (kartu pratinjau + popover/grid thumbnail + filter jenis media + unggah file).
fn show_visual_asset_picker(
    ui: &mut egui::Ui,
    id_salt: impl std::hash::Hash + Copy + std::fmt::Debug,
    field_w: f32,
    cur_val: &str,
    media_items: &[MediaItemUi],
) -> Option<String> {
    let mut picked: Option<String> = None;
    let open_id = ui.scope_id().with(("forma_asset_picker_open", id_salt));
    let filter_id = ui.scope_id().with(("forma_asset_picker_filter", id_salt));
    let mut is_open = ui.ctx().data(|d| d.get_temp::<bool>(open_id).unwrap_or(false));
    let mut filter_idx = ui.ctx().data(|d| d.get_temp::<u8>(filter_id).unwrap_or(0));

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

    // Kartu ringkas pratinjau media aktif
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
                        Some(AssetKind::Video) => Icon::Film,
                        Some(AssetKind::Audio) => Icon::Music,
                        _ => Icon::Scan,
                    };
                    let ic_rect =
                        egui::Rect::from_center_size(thumb_rect.center(), Vec2::splat(15.0));
                    ic.image(15.0, theme::MUTED_FOREGROUND).paint_at(ui, ic_rect);
                }
                if thumb_resp.on_hover_text("Buka galeri media").clicked() {
                    is_open = !is_open;
                }

                // Nama media
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 1.0;
                    let max_lbl_w = (ui.available_width() - 92.0).max(40.0);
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
                            "Klik Galeri atau Unggah"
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

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 3.0;
                    if !cur_val.is_empty()
                        && ui
                            .add(
                                egui::Button::new(
                                    RichText::new("×").size(11.0).color(theme::MUTED_FOREGROUND),
                                )
                                .fill(theme::INPUT)
                                .min_size(Vec2::new(20.0, 22.0)),
                            )
                            .on_hover_text("Kosongkan media")
                            .clicked()
                    {
                        picked = Some(String::new());
                    }

                    if ui
                        .add(
                            egui::Button::new(
                                RichText::new("File").size(10.0).color(theme::FOREGROUND),
                            )
                            .fill(theme::INPUT)
                            .min_size(Vec2::new(32.0, 22.0)),
                        )
                        .on_hover_text("Pilih file langsung dari komputer")
                        .clicked()
                    {
                        if let Some(path) = rfd::FileDialog::new()
                            .add_filter(
                                "Media",
                                &["png", "jpg", "jpeg", "webp", "svg", "mp4", "mov", "webm"],
                            )
                            .pick_file()
                        {
                            picked = Some(path.to_string_lossy().into_owned());
                            is_open = false;
                        }
                    }

                    let gal_resp = ui.add(
                        egui::Button::new(
                            RichText::new(if is_open { "Tutup" } else { "Galeri" })
                                .size(10.0)
                                .color(theme::FORMA_INK),
                        )
                        .fill(theme::FORMA_SURFACE)
                        .stroke(Stroke::new(1.0, theme::FORMA_INK.gamma_multiply(0.45)))
                        .min_size(Vec2::new(40.0, 22.0)),
                    );
                    if gal_resp.clicked() {
                        is_open = !is_open;
                    }
                });
            });

            if is_open {
                ui.add_space(6.0);
                // Chip filter jenis media (Semua / Gambar / Video / Audio)
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = Vec2::new(4.0, 4.0);
                    for (idx, lbl) in [
                        (0_u8, "Semua"),
                        (1_u8, "Gambar"),
                        (2_u8, "Video"),
                        (3_u8, "Audio"),
                    ] {
                        let active = filter_idx == idx;
                        if ui
                            .add(
                                egui::Button::new(
                                    RichText::new(lbl).size(9.5).color(if active {
                                        theme::FORMA_INK
                                    } else {
                                        theme::MUTED_FOREGROUND
                                    }),
                                )
                                .fill(if active {
                                    theme::FORMA_SURFACE
                                } else {
                                    theme::INPUT
                                })
                                .stroke(Stroke::new(
                                    1.0,
                                    if active {
                                        theme::FORMA_INK.gamma_multiply(0.6)
                                    } else {
                                        theme::BORDER
                                    },
                                ))
                                .corner_radius(CornerRadius::same(theme::RADIUS_SM))
                                .min_size(Vec2::new(0.0, 18.0)),
                            )
                            .clicked()
                        {
                            filter_idx = idx;
                        }
                    }
                });

                ui.add_space(5.0);
                let filtered: Vec<&MediaItemUi> = media_items
                    .iter()
                    .filter(|m| match filter_idx {
                        1 => m.kind == AssetKind::Image,
                        2 => m.kind == AssetKind::Video,
                        3 => m.kind == AssetKind::Audio,
                        _ => m.kind != AssetKind::Font,
                    })
                    .collect();

                if filtered.is_empty() {
                    ui.label(
                        RichText::new("Tidak ada media sesuai filter. Klik File untuk memilih dari disk.")
                            .size(10.0)
                            .color(theme::MUTED_FOREGROUND),
                    );
                } else {
                    egui::ScrollArea::vertical()
                        .id_salt(("forma_asset_grid", id_salt))
                        .max_height(156.0)
                        .show(ui, |ui| {
                            let grid_w = (field_w - 22.0).max(116.0);
                            let card_w = ((grid_w - 6.0) * 0.5).max(54.0);
                            for row in filtered.chunks(2) {
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = 6.0;
                                    for item in row {
                                        let id_str = item.id.to_string();
                                        let is_sel = cur_val == id_str || cur_val == item.title;
                                        let (rect, resp) = ui.allocate_exact_size(
                                            Vec2::new(card_w, 64.0),
                                            egui::Sense::click(),
                                        );
                                        ui.painter().rect(
                                            rect,
                                            CornerRadius::same(theme::RADIUS_SM),
                                            if is_sel {
                                                theme::FORMA_SURFACE
                                            } else {
                                                theme::INPUT
                                            },
                                            Stroke::new(
                                                if is_sel { 1.5 } else { 1.0 },
                                                if is_sel {
                                                    theme::FORMA_INK
                                                } else if resp.hovered() {
                                                    theme::MUTED_FOREGROUND
                                                } else {
                                                    theme::BORDER
                                                },
                                            ),
                                            egui::StrokeKind::Inside,
                                        );
                                        let img_rect = egui::Rect::from_min_max(
                                            rect.min + Vec2::new(3.0, 3.0),
                                            egui::Pos2::new(rect.max.x - 3.0, rect.max.y - 18.0),
                                        );
                                        if let Some(tex) = item.thumbnail.as_ref() {
                                            let tex_size = tex.size_vec2();
                                            let target_aspect = img_rect.width() / img_rect.height().max(1.0);
                                            let src_aspect = (tex_size.x / tex_size.y.max(1.0)).max(0.01);
                                            let uv = if src_aspect > target_aspect {
                                                let w = target_aspect / src_aspect;
                                                let x0 = (1.0 - w) * 0.5;
                                                egui::Rect::from_min_max(egui::pos2(x0, 0.0), egui::pos2(x0 + w, 1.0))
                                            } else {
                                                let h = src_aspect / target_aspect;
                                                let y0 = (1.0 - h) * 0.5;
                                                egui::Rect::from_min_max(egui::pos2(0.0, y0), egui::pos2(1.0, y0 + h))
                                            };
                                            egui::Image::new((tex.id(), img_rect.size()))
                                                .uv(uv)
                                                .corner_radius(CornerRadius::same(3))
                                                .paint_at(ui, img_rect);
                                        } else {
                                            let ic = match item.kind {
                                                AssetKind::Video => Icon::Film,
                                                AssetKind::Audio => Icon::Music,
                                                _ => Icon::Scan,
                                            };
                                            let ic_r = egui::Rect::from_center_size(
                                                img_rect.center(),
                                                Vec2::splat(16.0),
                                            );
                                            ic.image(16.0, theme::MUTED_FOREGROUND)
                                                .paint_at(ui, ic_r);
                                        }
                                        let lbl_rect = egui::Rect::from_min_max(
                                            egui::Pos2::new(rect.min.x + 4.0, rect.max.y - 16.0),
                                            egui::Pos2::new(rect.max.x - 4.0, rect.max.y - 2.0),
                                        );
                                        ui.painter_at(lbl_rect).text(
                                            lbl_rect.left_center(),
                                            egui::Align2::LEFT_CENTER,
                                            &item.title,
                                            egui::FontId::proportional(9.5),
                                            theme::FOREGROUND,
                                        );
                                        if resp.on_hover_text(&item.title).clicked() {
                                            picked = Some(id_str);
                                            is_open = false;
                                        }
                                    }
                                });
                                ui.add_space(5.0);
                            }
                        });
                }
            }
        });

    ui.ctx().data_mut(|d| {
        d.insert_temp(open_id, is_open);
        d.insert_temp(filter_id, filter_idx);
    });
    picked
}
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

        // 2. Pengaturan Halaman (Warna Latar & Preset Ukuran Kanvas)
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
            show_label(ui);
            let cur_s = cur_val.as_str().unwrap_or("");
            if let Some(new_val) = show_visual_asset_picker(
                ui,
                ("forma_inp_asset", inp.key.as_str()),
                field_w,
                cur_s,
                media_items,
            ) {
                actions.set_forma_input = Some((
                    inp.key.clone(),
                    serde_json::Value::String(new_val),
                ));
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
                                    if let Some(new_val) = show_visual_asset_picker(
                                        ui,
                                        ("forma_list_asset", inp.key.as_str(), idx, field.key.as_str()),
                                        (field_w - 14.0).max(120.0),
                                        cur_p,
                                        media_items,
                                    ) {
                                        *entry = serde_json::Value::String(new_val);
                                        list_changed = true;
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
