use crate::components::button::{icon_button, IconButtonSize};
use crate::components::icons::Icon;
use crate::components::panel::{empty_state, panel_content, panel_header};
use crate::state::FormaActions;
use crate::theme;
use egui::{Color32, CornerRadius, Margin, Pos2, Rect, RichText, Stroke, Vec2};
use rona_core::{Rona, RonaBody};
use rona_forma::FormaWorkspace;
use std::collections::HashMap;
use uuid::Uuid;

fn element_badge_style(layer: &Rona) -> (Icon, Color32, Color32) {
    if layer.kind == rona_core::RonaKind::Group || !layer.children.is_empty() {
        return (Icon::Group, theme::FORMA_INK, theme::FORMA_SURFACE);
    }
    match &layer.body {
        RonaBody::Text(_) => (Icon::Text, theme::FORMA_INK, theme::FORMA_SURFACE),
        RonaBody::Image { .. } => (Icon::Canvas, theme::STILL_INK, theme::STILL_SURFACE),
        RonaBody::ComponentRef { .. } => (Icon::Assets, theme::SPARK_INK, theme::SPARK_SURFACE),
        RonaBody::Path { .. } => (Icon::Path, theme::RELAY_INK, theme::RELAY_SURFACE),
        RonaBody::Rect { .. }
        | RonaBody::Circle { .. }
        | RonaBody::Ellipse { .. }
        | RonaBody::Polygon { .. } => (Icon::Shapes, theme::REEL_INK, theme::REEL_SURFACE),
        _ => (Icon::Layers, theme::MUTED_FOREGROUND, theme::INPUT),
    }
}

pub fn show(ui: &mut egui::Ui, workspace: &FormaWorkspace, actions: &mut FormaActions) {
    let layers: Vec<&Rona> = workspace
        .active_page()
        .map(|p| p.children.iter().rev().collect())
        .unwrap_or_default();

    panel_header(ui, |ui| {
        ui.horizontal(|ui| {
            ui.label(
                RichText::new("Susunan Layer")
                    .size(12.0)
                    .strong()
                    .color(theme::FOREGROUND),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(
                    RichText::new(format!("{} layer", layers.len()))
                        .size(11.0)
                        .color(theme::MUTED_FOREGROUND),
                );
            });
        });
    });

    panel_content(ui, "forma_layers_scroll", |ui, avail_w| {
        if layers.is_empty() {
            empty_state(
                ui,
                avail_w,
                "Kanvas Masih Kosong",
                Some("Tambahkan bentuk, teks, path, atau gambar dari panel kiri untuk mulai mendesain."),
            );
            return;
        }

        let drag_state_id = ui.scope_id().with("forma_layer_drag_id");
        let rename_id_key = ui.scope_id().with("forma_layer_rename_id");
        let rename_buf_key = ui.scope_id().with("forma_layer_rename_buf");

        let mut dragging_id = ui
            .ctx()
            .data(|d| d.get_temp::<Option<Uuid>>(drag_state_id))
            .flatten();
        let mut renaming_id = ui
            .ctx()
            .data(|d| d.get_temp::<Option<Uuid>>(rename_id_key))
            .flatten();
        let mut rename_buf = ui
            .ctx()
            .data(|d| d.get_temp::<String>(rename_buf_key))
            .unwrap_or_default();

        let pointer_pos = ui.ctx().pointer_latest_pos();
        let pointer_released = ui.input(|i| i.pointer.any_released());
        let mut drop_target: Option<(usize, usize)> = None;
        let mut row_rects: Vec<(Uuid, usize, Rect)> = Vec::with_capacity(layers.len());

        // Hitung jumlah elemen yang ter-clip pada masing-masing elemen dasar mask
        let mut mask_child_counts: HashMap<Uuid, usize> = HashMap::new();
        for l in &layers {
            for m in &l.style.masks {
                if let Some(mid) = m.mask_node_id {
                    *mask_child_counts.entry(mid).or_insert(0) += 1;
                }
            }
        }

        ui.spacing_mut().item_spacing.y = 4.0;

        for (vis_idx, layer) in layers.iter().enumerate() {
            let lid = layer.id;
            let selected = workspace.is_layer_selected(lid);
            let multi_mod = ui.input(|i| i.modifiers.shift || i.modifiers.command || i.modifiers.ctrl);
            let is_dragging = dragging_id == Some(lid);
            let is_renaming = renaming_id == Some(lid);
            let is_group = layer.kind == rona_core::RonaKind::Group || !layer.children.is_empty();
            let is_clipped = layer.style.masks.iter().any(|m| m.mask_node_id.is_some());
            let mask_count = mask_child_counts.get(&lid).copied().unwrap_or(0);
            let is_mask_source = mask_count > 0;
            let has_below = vis_idx + 1 < layers.len();
            let prev_is_clipped = vis_idx > 0
                && layers[vis_idx - 1]
                    .style
                    .masks
                    .iter()
                    .any(|m| m.mask_node_id.is_some());
            let (icon, icon_ink, icon_surface) = element_badge_style(layer);

            let exp_id = ui.scope_id().with(("forma_grp_exp", lid));
            let mut expanded = if is_group {
                ui.ctx().data(|d| d.get_temp::<bool>(exp_id).unwrap_or(true))
            } else {
                false
            };

            let row_fill = if selected {
                theme::FORMA_SURFACE
            } else if is_dragging {
                theme::CARD_HOVER
            } else {
                theme::CARD
            };
            let row_stroke = if selected {
                theme::FORMA_INK
            } else if is_mask_source {
                theme::FORMA_INK.gamma_multiply(0.5)
            } else {
                theme::BORDER
            };

            let indent_px = if is_clipped { 14.0 } else { 0.0 };
            let alt_down = ui.input(|i| i.modifiers.alt);
            let frame_resp = ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 0.0;
                if is_clipped {
                    // Garis rail vertikal bersih yang menyambung mulus ke elemen dasar mask di bawahnya
                    let (conn_rect, _) =
                        ui.allocate_exact_size(Vec2::new(14.0, 32.0), egui::Sense::hover());
                    let cp = ui.painter();
                    let cx = conn_rect.min.x + 5.0;
                    let cy = conn_rect.center().y;
                    let rail_top = if prev_is_clipped {
                        conn_rect.min.y - 4.0
                    } else {
                        cy
                    };
                    let rail_bot = conn_rect.max.y + 4.0;
                    let rail_stroke = Stroke::new(1.5, theme::FORMA_INK.gamma_multiply(0.75));
                    cp.line_segment([Pos2::new(cx, rail_top), Pos2::new(cx, rail_bot)], rail_stroke);
                    cp.line_segment(
                        [Pos2::new(cx, cy), Pos2::new(conn_rect.max.x - 1.0, cy)],
                        rail_stroke,
                    );
                }

                egui::Frame::NONE
                    .fill(row_fill)
                    .stroke(Stroke::new(1.0, row_stroke))
                    .corner_radius(CornerRadius::same(theme::RADIUS_MD))
                    .inner_margin(Margin::symmetric(7, 5))
                    .show(ui, |ui| {
                        let inner_card_w = (avail_w - 18.0 - indent_px).max(120.0);
                        ui.set_min_width(inner_card_w);
                        ui.set_max_width(inner_card_w);
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 5.0;

                            // Tombol chevron buka/tutup khusus Grup
                            if is_group {
                                let (chev_rect, chev_resp) = ui.allocate_exact_size(
                                    Vec2::new(14.0, 22.0),
                                    egui::Sense::click(),
                                );
                                let chev_col = if chev_resp.hovered() {
                                    theme::FOREGROUND
                                } else {
                                    theme::MUTED_FOREGROUND
                                };
                                ui.painter().text(
                                    chev_rect.center(),
                                    egui::Align2::CENTER_CENTER,
                                    if expanded { "▾" } else { "▸" },
                                    egui::FontId::proportional(11.0),
                                    chev_col,
                                );
                                if chev_resp.hovered() {
                                    ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                                }
                                if chev_resp
                                    .on_hover_text(if expanded {
                                        "Lipat isi grup"
                                    } else {
                                        "Buka isi grup"
                                    })
                                    .clicked()
                                {
                                    expanded = !expanded;
                                    ui.ctx().data_mut(|d| d.insert_temp(exp_id, expanded));
                                }
                            }

                            let (badge_rect, badge_resp) = ui.allocate_exact_size(
                                Vec2::splat(22.0),
                                egui::Sense::click_and_drag(),
                            );
                            ui.painter().rect_filled(
                                badge_rect,
                                CornerRadius::same(theme::RADIUS_SM),
                                icon_surface,
                            );
                            let ic_rect =
                                Rect::from_center_size(badge_rect.center(), Vec2::splat(13.0));
                            icon.image(13.0, icon_ink).paint_at(ui, ic_rect);
                            if badge_resp.hovered() {
                                ui.ctx().set_cursor_icon(egui::CursorIcon::Grab);
                            }
                            if badge_resp.clicked() {
                                if alt_down && (is_clipped || has_below) {
                                    actions.toggle_clipping_mask = Some(lid);
                                } else if multi_mod {
                                    actions.toggle_select_layer = Some(lid);
                                } else {
                                    actions.select_layer = Some(lid);
                                }
                            } else if badge_resp.drag_started() {
                                dragging_id = Some(lid);
                                actions.select_layer = Some(lid);
                            }

                            let controls_w = if is_clipped || has_below { 114.0 } else { 92.0 };
                            let chev_w = if is_group { 19.0 } else { 0.0 };
                            let name_w = (inner_card_w - controls_w - chev_w - 28.0).max(48.0);
                            if is_renaming {
                                let edit_resp = ui.add(
                                    egui::TextEdit::singleline(&mut rename_buf)
                                        .id_salt(("forma_layer_inline_edit", lid))
                                        .desired_width(name_w),
                                );
                                edit_resp.request_focus();
                                let enter = ui.input(|i| i.key_pressed(egui::Key::Enter));
                                let esc = ui.input(|i| i.key_pressed(egui::Key::Escape));
                                if esc {
                                    renaming_id = None;
                                } else if enter || edit_resp.lost_focus() {
                                    let trimmed = rename_buf.trim().to_string();
                                    if !trimmed.is_empty() && trimmed != layer.name {
                                        actions.set_layer_meta = Some((
                                            lid,
                                            trimmed,
                                            layer.visible,
                                            layer.locked,
                                        ));
                                    }
                                    renaming_id = None;
                                }
                            } else {
                                let (lbl_rect, lbl_resp) = ui.allocate_exact_size(
                                    Vec2::new(name_w, 22.0),
                                    egui::Sense::click_and_drag(),
                                );
                                let fg = if !layer.visible {
                                    theme::SUBTLE_FOREGROUND
                                } else if selected {
                                    theme::FOREGROUND
                                } else {
                                    theme::HOVER_TEXT
                                };

                                let pill_text: Option<String> = if is_mask_source {
                                    Some(if mask_count > 1 {
                                        format!("Mask·{mask_count}")
                                    } else {
                                        "Mask".to_string()
                                    })
                                } else if is_group {
                                    Some(format!("{}", layer.children.len()))
                                } else {
                                    None
                                };
                                let pill_w = match pill_text.as_deref() {
                                    Some(t) if lbl_rect.width() > 64.0 => {
                                        (t.len() as f32 * 5.5 + 10.0).clamp(18.0, 44.0)
                                    }
                                    _ => 0.0,
                                };
                                let text_clip = Rect::from_min_max(
                                    lbl_rect.min,
                                    Pos2::new(
                                        (lbl_rect.max.x - pill_w - if pill_w > 0.0 { 4.0 } else { 0.0 })
                                            .max(lbl_rect.min.x + 8.0),
                                        lbl_rect.max.y,
                                    ),
                                );
                                let text_painter = ui.painter_at(text_clip);
                                let font_id = egui::FontId::proportional(11.5);
                                let galley =
                                    text_painter.layout_no_wrap(layer.name.clone(), font_id, fg);
                                let text_pos = Pos2::new(
                                    text_clip.min.x,
                                    text_clip.center().y - galley.size().y * 0.5,
                                );
                                text_painter.galley(text_pos, galley, fg);

                                if let (Some(ptxt), true) = (pill_text, pill_w > 0.0) {
                                    let b_rect = Rect::from_min_size(
                                        Pos2::new(
                                            lbl_rect.max.x - pill_w,
                                            lbl_rect.center().y - 7.5,
                                        ),
                                        Vec2::new(pill_w, 15.0),
                                    );
                                    let bp = ui.painter_at(lbl_rect);
                                    bp.rect_filled(
                                        b_rect,
                                        CornerRadius::same(4),
                                        if is_mask_source {
                                            theme::FORMA_SURFACE
                                        } else {
                                            theme::INPUT
                                        },
                                    );
                                    bp.text(
                                        b_rect.center(),
                                        egui::Align2::CENTER_CENTER,
                                        ptxt,
                                        egui::FontId::proportional(9.0),
                                        if is_mask_source {
                                            theme::FORMA_INK
                                        } else {
                                            theme::MUTED_FOREGROUND
                                        },
                                    );
                                }

                                if lbl_resp.hovered() {
                                    ui.ctx().set_cursor_icon(if alt_down && has_below {
                                        egui::CursorIcon::Alias
                                    } else {
                                        egui::CursorIcon::PointingHand
                                    });
                                }
                                if lbl_resp.double_clicked() {
                                    renaming_id = Some(lid);
                                    rename_buf = layer.name.clone();
                                } else if lbl_resp.clicked() {
                                    if alt_down && (is_clipped || has_below) {
                                        actions.toggle_clipping_mask = Some(lid);
                                    } else if multi_mod {
                                        actions.toggle_select_layer = Some(lid);
                                    } else {
                                        actions.select_layer = Some(lid);
                                    }
                                } else if lbl_resp.drag_started() {
                                    dragging_id = Some(lid);
                                    actions.select_layer = Some(lid);
                                }
                            }

                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                ui.spacing_mut().item_spacing.x = 2.0;
                                if icon_button(ui, Icon::Delete, false, IconButtonSize::Small, "Hapus")
                                    .clicked()
                                {
                                    actions.delete_layer = Some(lid);
                                }
                                if (is_clipped || has_below)
                                    && icon_button(
                                        ui,
                                        Icon::Mask,
                                        is_clipped,
                                        IconButtonSize::Small,
                                        if is_clipped {
                                            "Lepas Clipping Mask"
                                        } else {
                                            "Kaitkan sebagai Clipping Mask ke objek di bawahnya"
                                        },
                                    )
                                    .clicked()
                                {
                                    actions.toggle_clipping_mask = Some(lid);
                                }
                                if icon_button(
                                    ui,
                                    Icon::Copy,
                                    false,
                                    IconButtonSize::Small,
                                    "Gandakan",
                                )
                                .clicked()
                                {
                                    actions.duplicate_layer = Some(lid);
                                }
                                if icon_button(
                                    ui,
                                    if layer.locked {
                                        Icon::Lock
                                    } else {
                                        Icon::LockOpen
                                    },
                                    layer.locked,
                                    IconButtonSize::Small,
                                    if layer.locked {
                                        "Buka kunci"
                                    } else {
                                        "Kunci objek"
                                    },
                                )
                                .clicked()
                                {
                                    actions.set_layer_meta = Some((
                                        lid,
                                        layer.name.clone(),
                                        layer.visible,
                                        !layer.locked,
                                    ));
                                }
                                if icon_button(
                                    ui,
                                    if layer.visible {
                                        Icon::Eye
                                    } else {
                                        Icon::EyeOff
                                    },
                                    !layer.visible,
                                    IconButtonSize::Small,
                                    if layer.visible {
                                        "Sembunyikan"
                                    } else {
                                        "Tampilkan"
                                    },
                                )
                                .clicked()
                                {
                                    actions.toggle_layer_visible = Some(lid);
                                }
                            });
                        });
                    })
                    .response
            });

            let row_rect = frame_resp.response.rect;
            let row_resp = frame_resp.inner;
            row_resp.context_menu(|ui| {
                if is_clipped {
                    if ui.button("Lepas Clipping Mask").clicked() {
                        actions.toggle_clipping_mask = Some(lid);
                        ui.close();
                    }
                } else if ui
                    .add_enabled(has_below, egui::Button::new("Jadikan Clipping Mask"))
                    .clicked()
                {
                    actions.toggle_clipping_mask = Some(lid);
                    ui.close();
                }
                let sel_ids_ctx = workspace.selected_ids();
                if sel_ids_ctx.len() >= 2 && sel_ids_ctx.contains(&lid) {
                    if ui.button("Jadikan Clipping Mask (Objek Bawah)").clicked() {
                        actions.mask_layers = Some(sel_ids_ctx.clone());
                        ui.close();
                    }
                    if ui.button("Grupkan Objek (Ctrl+G)").clicked() {
                        actions.group_layers = Some(sel_ids_ctx);
                        ui.close();
                    }
                }
                if is_group {
                    if ui.button("Pisahkan Grup (Ctrl+Shift+G)").clicked() {
                        actions.ungroup_layer = Some(lid);
                        ui.close();
                    }
                }
                ui.separator();
                if ui.button("Gandakan").clicked() {
                    actions.duplicate_layer = Some(lid);
                    ui.close();
                }
                if ui
                    .button(if layer.locked {
                        "Buka Kunci"
                    } else {
                        "Kunci Objek"
                    })
                    .clicked()
                {
                    actions.set_layer_meta = Some((
                        lid,
                        layer.name.clone(),
                        layer.visible,
                        !layer.locked,
                    ));
                    ui.close();
                }
                if ui
                    .button(if layer.visible {
                        "Sembunyikan"
                    } else {
                        "Tampilkan"
                    })
                    .clicked()
                {
                    actions.toggle_layer_visible = Some(lid);
                    ui.close();
                }
                ui.separator();
                if ui.button("Hapus Objek").clicked() {
                    actions.delete_layer = Some(lid);
                    ui.close();
                }
            });

            row_rects.push((lid, vis_idx, row_rect));

            // Tampilan anak-anak Grup yang bersih & konsisten dengan garis pohon vertikal
            if is_group && expanded {
                let child_len = layer.children.len();
                for (ci, ch) in layer.children.iter().rev().enumerate() {
                    let ch_id = ch.id;
                    let ch_sel = workspace.is_layer_selected(ch_id);
                    let is_last = ci + 1 == child_len;
                    let (ch_ic, ch_ink, ch_surf) = element_badge_style(ch);

                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 0.0;
                        let tree_indent = 16.0 + indent_px;
                        let (tr_rect, _) = ui.allocate_exact_size(
                            Vec2::new(tree_indent, 28.0),
                            egui::Sense::hover(),
                        );
                        let tp = ui.painter();
                        let tx = tr_rect.min.x + indent_px + 7.0;
                        let ty = tr_rect.center().y;
                        let t_bot = if is_last { ty } else { tr_rect.max.y + 4.0 };
                        let tree_stroke = Stroke::new(1.0, theme::BORDER_HOVER);
                        tp.line_segment([Pos2::new(tx, tr_rect.min.y - 4.0), Pos2::new(tx, t_bot)], tree_stroke);
                        tp.line_segment([Pos2::new(tx, ty), Pos2::new(tr_rect.max.x - 1.0, ty)], tree_stroke);

                        egui::Frame::NONE
                            .fill(if ch_sel {
                                theme::FORMA_SURFACE
                            } else {
                                theme::SIDEBAR
                            })
                            .stroke(Stroke::new(
                                1.0,
                                if ch_sel {
                                    theme::FORMA_INK
                                } else {
                                    theme::BORDER
                                },
                            ))
                            .corner_radius(CornerRadius::same(theme::RADIUS_SM))
                            .inner_margin(Margin::symmetric(6, 4))
                            .show(ui, |ui| {
                                let cw = (avail_w - 18.0 - tree_indent).max(100.0);
                                ui.set_min_width(cw);
                                ui.set_max_width(cw);
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = 5.0;
                                    let (br, _) = ui.allocate_exact_size(
                                        Vec2::splat(18.0),
                                        egui::Sense::hover(),
                                    );
                                    ui.painter().rect_filled(
                                        br,
                                        CornerRadius::same(4),
                                        ch_surf,
                                    );
                                    ch_ic.image(11.0, ch_ink).paint_at(
                                        ui,
                                        Rect::from_center_size(br.center(), Vec2::splat(11.0)),
                                    );
                                    let lbl_w = (cw - 70.0).max(40.0);
                                    let r = ui.add_sized(
                                        Vec2::new(lbl_w, 18.0),
                                        egui::Label::new(
                                            RichText::new(&ch.name)
                                                .size(11.0)
                                                .color(if !ch.visible {
                                                    theme::SUBTLE_FOREGROUND
                                                } else if ch_sel {
                                                    theme::FORMA_INK
                                                } else {
                                                    theme::FOREGROUND
                                                }),
                                        )
                                        .truncate()
                                        .sense(egui::Sense::click()),
                                    );
                                    if r.hovered() {
                                        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                                    }
                                    if r.clicked() {
                                        actions.select_layer = Some(ch_id);
                                    }

                                    ui.with_layout(
                                        egui::Layout::right_to_left(egui::Align::Center),
                                        |ui| {
                                            ui.spacing_mut().item_spacing.x = 2.0;
                                            if icon_button(
                                                ui,
                                                Icon::Delete,
                                                false,
                                                IconButtonSize::Small,
                                                "Hapus objek dari grup",
                                            )
                                            .clicked()
                                            {
                                                actions.delete_layer = Some(ch_id);
                                            }
                                            if icon_button(
                                                ui,
                                                if ch.visible {
                                                    Icon::Eye
                                                } else {
                                                    Icon::EyeOff
                                                },
                                                !ch.visible,
                                                IconButtonSize::Small,
                                                if ch.visible {
                                                    "Sembunyikan"
                                                } else {
                                                    "Tampilkan"
                                                },
                                            )
                                            .clicked()
                                            {
                                                actions.toggle_layer_visible = Some(ch_id);
                                            }
                                        },
                                    );
                                });
                            });
                    });
                }
            }
        }

        if let (Some(drag_lid), Some(pos)) = (dragging_id, pointer_pos) {
            if let Some((_, src_vis, _)) = row_rects.iter().find(|(id, _, _)| *id == drag_lid) {
                if let Some((_, dst_vis, dst_rect)) = row_rects
                    .iter()
                    .find(|(_, _, r)| pos.y >= r.min.y - 4.0 && pos.y <= r.max.y + 4.0)
                {
                    if src_vis != dst_vis {
                        let y = if dst_vis < src_vis {
                            dst_rect.min.y - 2.0
                        } else {
                            dst_rect.max.y + 2.0
                        };
                        ui.painter().line_segment(
                            [
                                Pos2::new(dst_rect.min.x + 4.0, y),
                                Pos2::new(dst_rect.max.x - 4.0, y),
                            ],
                            Stroke::new(2.0, theme::FORMA_INK),
                        );
                        drop_target = Some((*src_vis, *dst_vis));
                    }
                }
            }
            if pointer_released {
                if let Some((src_vis, dst_vis)) = drop_target {
                    let delta = src_vis as isize - dst_vis as isize;
                    if delta != 0 {
                        actions.reorder_layer = Some((drag_lid, delta));
                    }
                }
                dragging_id = None;
            }
        }

        ui.ctx().data_mut(|d| {
            d.insert_temp(drag_state_id, dragging_id);
            d.insert_temp(rename_id_key, renaming_id);
            d.insert_temp(rename_buf_key, rename_buf);
        });
    });
}
