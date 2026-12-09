use crate::components::button::{icon_button, IconButtonSize};
use crate::components::icons::Icon;
use crate::components::panel::{empty_state, panel_content, panel_header};
use crate::state::FormaActions;
use crate::theme;
use egui::{Color32, CornerRadius, Margin, Pos2, Rect, RichText, Stroke, Vec2};
use rona_core::{Rona, RonaBody};
use rona_forma::FormaWorkspace;
use std::collections::{HashMap, HashSet};
use uuid::Uuid;

fn element_badge_style(layer: &Rona) -> (Icon, Color32, Color32) {
    if layer.kind == rona_core::RonaKind::Group || !layer.children.is_empty() {
        return (Icon::Group, theme::FORMA_INK, theme::FORMA_SURFACE);
    }
    match &layer.body {
        RonaBody::Text(_) => (Icon::Text, theme::FORMA_INK, theme::FORMA_SURFACE),
        RonaBody::Image { .. } => (Icon::Image, theme::STILL_INK, theme::STILL_SURFACE),
        RonaBody::ComponentRef { .. } => (Icon::Element, theme::SPARK_INK, theme::SPARK_SURFACE),
        RonaBody::Path { .. } => (Icon::Path, theme::RELAY_INK, theme::RELAY_SURFACE),
        RonaBody::Rect { .. }
        | RonaBody::Circle { .. }
        | RonaBody::Ellipse { .. }
        | RonaBody::Polygon { .. } => (Icon::Shapes, theme::REEL_INK, theme::REEL_SURFACE),
        _ => (Icon::Layers, theme::MUTED_FOREGROUND, theme::INPUT),
    }
}

struct RowDropMeta {
    id: Uuid,
    vis_idx: usize,
    rect: Rect,
    is_group: bool,
    is_mask_parent: bool,
}

enum LayerDropAction {
    Reorder(usize, usize),
    IntoGroup(Uuid),
    IntoMask(Uuid),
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
            empty_state(ui, avail_w, "Kanvas Masih Kosong", None);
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
        let mut row_rects: Vec<RowDropMeta> = Vec::with_capacity(layers.len());

        // Kelompokkan layer yang ter-clip di bawah layer induk mask-nya
        let top_ids: HashSet<Uuid> = layers.iter().map(|l| l.id).collect();
        let mut clipped_children: HashMap<Uuid, Vec<(usize, &Rona)>> = HashMap::new();
        let mut clipped_set: HashSet<Uuid> = HashSet::new();
        for (vis_idx, l) in layers.iter().enumerate() {
            if let Some(mid) = l.style.masks.iter().find_map(|m| m.mask_node_id) {
                if top_ids.contains(&mid) && mid != l.id {
                    clipped_children.entry(mid).or_default().push((vis_idx, *l));
                    clipped_set.insert(l.id);
                }
            }
        }

        let mut vis_idx_by_id: HashMap<Uuid, usize> = HashMap::with_capacity(layers.len());
        for (vis_idx, l) in layers.iter().enumerate() {
            vis_idx_by_id.insert(l.id, vis_idx);
        }

        ui.spacing_mut().item_spacing.y = 4.0;
        let multi_mod = ui.input(|i| i.modifiers.shift || i.modifiers.command || i.modifiers.ctrl);
        let alt_down = ui.input(|i| i.modifiers.alt);

        for (vis_idx, layer) in layers.iter().enumerate() {
            let lid = layer.id;
            if clipped_set.contains(&lid) {
                continue;
            }

            let selected = workspace.is_layer_selected(lid);
            let is_dragging = dragging_id == Some(lid);
            let is_renaming = renaming_id == Some(lid);
            let is_group = layer.kind == rona_core::RonaKind::Group || !layer.children.is_empty();
            let mask_kids = clipped_children
                .get(&lid)
                .map(|v| v.as_slice())
                .unwrap_or(&[]);
            let is_mask_parent = !mask_kids.is_empty();
            let has_tree_children = is_group || is_mask_parent;
            let has_below = vis_idx + 1 < layers.len();
            let (icon, icon_ink, icon_surface) = element_badge_style(layer);

            let exp_id = ui.scope_id().with(("forma_tree_exp", lid));
            let mut expanded = if has_tree_children {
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
            } else if is_mask_parent {
                theme::FORMA_INK.gamma_multiply(0.5)
            } else {
                theme::BORDER
            };

            let frame_resp = egui::Frame::NONE
                .fill(row_fill)
                .stroke(Stroke::new(1.0, row_stroke))
                .corner_radius(CornerRadius::same(theme::RADIUS_MD))
                .inner_margin(Margin::symmetric(7, 5))
                .show(ui, |ui| {
                    let inner_card_w = (avail_w - 18.0).max(120.0);
                    ui.set_min_width(inner_card_w);
                    ui.set_max_width(inner_card_w);
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 5.0;

                        // Tombol chevron buka/tutup untuk Grup maupun induk Clipping Mask
                        if has_tree_children {
                            let (chev_rect, chev_resp) = ui.allocate_exact_size(
                                Vec2::new(16.0, 22.0),
                                egui::Sense::click(),
                            );
                            let chev_col = if chev_resp.hovered() {
                                theme::FOREGROUND
                            } else {
                                theme::MUTED_FOREGROUND
                            };
                            let chev_icon = if expanded {
                                Icon::ChevronDown
                            } else {
                                Icon::ChevronRight
                            };
                            chev_icon.image(13.0, chev_col).paint_at(
                                ui,
                                Rect::from_center_size(chev_rect.center(), Vec2::splat(13.0)),
                            );
                            if chev_resp.hovered() {
                                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                            }
                            let tip = if is_group {
                                if expanded { "Lipat grup" } else { "Buka grup" }
                            } else if expanded {
                                "Lipat isi mask"
                            } else {
                                "Buka isi mask"
                            };
                            if chev_resp.on_hover_text(tip).clicked() {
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
                            if alt_down && has_below {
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

                        let controls_w = if has_below { 114.0 } else { 92.0 };
                        let chev_w = if has_tree_children { 21.0 } else { 0.0 };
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
                            let text_painter = ui.painter_at(lbl_rect);
                            let font_id = egui::FontId::proportional(11.5);
                            let galley =
                                text_painter.layout_no_wrap(layer.name.clone(), font_id, fg);
                            let text_pos = Pos2::new(
                                lbl_rect.min.x,
                                lbl_rect.center().y - galley.size().y * 0.5,
                            );
                            text_painter.galley(text_pos, galley, fg);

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
                                if alt_down && has_below {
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
                            if has_below
                                && icon_button(
                                    ui,
                                    Icon::Mask,
                                    false,
                                    IconButtonSize::Small,
                                    "Kaitkan sebagai Clipping Mask ke objek di bawahnya",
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
                });

            let row_rect = frame_resp.response.rect;
            frame_resp.response.context_menu(|ui| {
                if ui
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

            row_rects.push(RowDropMeta {
                id: lid,
                vis_idx,
                rect: row_rect,
                is_group,
                is_mask_parent,
            });

            // Daftar anak yang ditampilkan dalam pohon (baik anak Grup maupun anak Clipping Mask)
            if has_tree_children && expanded {
                let mut tree_entries: Vec<(&Rona, bool)> = Vec::new();
                if is_mask_parent {
                    for &(_, ch) in mask_kids {
                        tree_entries.push((ch, true));
                    }
                }
                if is_group {
                    for ch in layer.children.iter().rev() {
                        tree_entries.push((ch, false));
                    }
                }

                let total_kids = tree_entries.len();
                let tree_indent = 18.0;
                for (ci, (ch, is_mask_child)) in tree_entries.into_iter().enumerate() {
                    let ch_id = ch.id;
                    let ch_sel = workspace.is_layer_selected(ch_id);
                    let ch_renaming = renaming_id == Some(ch_id);
                    let is_last = ci + 1 == total_kids;
                    let (ch_ic, ch_ink, ch_surf) = element_badge_style(ch);

                    let child_frame_rect = ui
                        .horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 0.0;
                            ui.add_space(tree_indent);

                            let ch_resp = egui::Frame::NONE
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
                                        ui.spacing_mut().item_spacing.x = 6.0;
                                        let (br, br_resp) = ui.allocate_exact_size(
                                            Vec2::splat(20.0),
                                            egui::Sense::click_and_drag(),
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
                                        if br_resp.hovered() {
                                            ui.ctx().set_cursor_icon(egui::CursorIcon::Grab);
                                        }
                                        if br_resp.clicked() {
                                            if multi_mod {
                                                actions.toggle_select_layer = Some(ch_id);
                                            } else {
                                                actions.select_layer = Some(ch_id);
                                            }
                                        } else if is_mask_child && br_resp.drag_started() {
                                            dragging_id = Some(ch_id);
                                            actions.select_layer = Some(ch_id);
                                        }

                                        let right_controls_w =
                                            if is_mask_child { 72.0 } else { 48.0 };
                                        let lbl_w = (cw - right_controls_w - 30.0).max(40.0);
                                        if ch_renaming {
                                            let edit_resp = ui.add(
                                                egui::TextEdit::singleline(&mut rename_buf)
                                                    .id_salt(("forma_layer_inline_edit", ch_id))
                                                    .desired_width(lbl_w),
                                            );
                                            edit_resp.request_focus();
                                            let enter =
                                                ui.input(|i| i.key_pressed(egui::Key::Enter));
                                            let esc =
                                                ui.input(|i| i.key_pressed(egui::Key::Escape));
                                            if esc {
                                                renaming_id = None;
                                            } else if enter || edit_resp.lost_focus() {
                                                let trimmed = rename_buf.trim().to_string();
                                                if !trimmed.is_empty() && trimmed != ch.name {
                                                    actions.set_layer_meta = Some((
                                                        ch_id,
                                                        trimmed,
                                                        ch.visible,
                                                        ch.locked,
                                                    ));
                                                }
                                                renaming_id = None;
                                            }
                                        } else {
                                            let (lbl_rect, lbl_resp) = ui.allocate_exact_size(
                                                Vec2::new(lbl_w, 20.0),
                                                egui::Sense::click_and_drag(),
                                            );
                                            let fg = if !ch.visible {
                                                theme::SUBTLE_FOREGROUND
                                            } else if ch_sel {
                                                theme::FORMA_INK
                                            } else {
                                                theme::FOREGROUND
                                            };
                                            let tp = ui.painter_at(lbl_rect);
                                            let galley = tp.layout_no_wrap(
                                                ch.name.clone(),
                                                egui::FontId::proportional(11.0),
                                                fg,
                                            );
                                            tp.galley(
                                                Pos2::new(
                                                    lbl_rect.min.x,
                                                    lbl_rect.center().y - galley.size().y * 0.5,
                                                ),
                                                galley,
                                                fg,
                                            );
                                            if lbl_resp.hovered() {
                                                ui.ctx().set_cursor_icon(
                                                    egui::CursorIcon::PointingHand,
                                                );
                                            }
                                            if lbl_resp.double_clicked() {
                                                renaming_id = Some(ch_id);
                                                rename_buf = ch.name.clone();
                                            } else if lbl_resp.clicked() {
                                                if multi_mod {
                                                    actions.toggle_select_layer = Some(ch_id);
                                                } else {
                                                    actions.select_layer = Some(ch_id);
                                                }
                                            } else if is_mask_child && lbl_resp.drag_started() {
                                                dragging_id = Some(ch_id);
                                                actions.select_layer = Some(ch_id);
                                            }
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
                                                    if is_mask_child {
                                                        "Hapus objek"
                                                    } else {
                                                        "Hapus objek dari grup"
                                                    },
                                                )
                                                .clicked()
                                                {
                                                    actions.delete_layer = Some(ch_id);
                                                }
                                                if is_mask_child
                                                    && icon_button(
                                                        ui,
                                                        Icon::Mask,
                                                        true,
                                                        IconButtonSize::Small,
                                                        "Lepas dari Clipping Mask",
                                                    )
                                                    .clicked()
                                                {
                                                    actions.toggle_clipping_mask = Some(ch_id);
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

                            ch_resp.response.context_menu(|ui| {
                                if is_mask_child
                                    && ui.button("Lepas dari Clipping Mask").clicked()
                                {
                                    actions.toggle_clipping_mask = Some(ch_id);
                                    ui.close();
                                }
                                if ui
                                    .button(if ch.visible {
                                        "Sembunyikan"
                                    } else {
                                        "Tampilkan"
                                    })
                                    .clicked()
                                {
                                    actions.toggle_layer_visible = Some(ch_id);
                                    ui.close();
                                }
                                ui.separator();
                                if ui.button("Hapus Objek").clicked() {
                                    actions.delete_layer = Some(ch_id);
                                    ui.close();
                                }
                            });

                            ch_resp.response.rect
                        })
                        .inner;

                    // Garis pohon menyambung mulus tanpa putus dari induk ke setiap anak
                    let tree_stroke = Stroke::new(
                        1.2,
                        if is_mask_child {
                            theme::FORMA_INK.gamma_multiply(0.7)
                        } else {
                            theme::BORDER_HOVER
                        },
                    );
                    let tx = (child_frame_rect.min.x - tree_indent * 0.55).round() + 0.5;
                    let y_top = child_frame_rect.min.y - 4.0;
                    let y_mid = child_frame_rect.center().y.round() + 0.5;
                    let y_bot = if is_last {
                        y_mid
                    } else {
                        child_frame_rect.max.y + 4.0
                    };
                    let tp = ui.painter();
                    tp.line_segment([Pos2::new(tx, y_top), Pos2::new(tx, y_bot)], tree_stroke);
                    tp.line_segment(
                        [Pos2::new(tx, y_mid), Pos2::new(child_frame_rect.min.x, y_mid)],
                        tree_stroke,
                    );
                }
            }
        }

        // Tangani drag-and-drop: susun ulang ATAU seret masuk ke Grup / Clipping Mask induk
        let mut drop_action: Option<LayerDropAction> = None;
        if let (Some(drag_lid), Some(pos)) = (dragging_id, pointer_pos) {
            if let Some(&src_vis) = vis_idx_by_id.get(&drag_lid) {
                if let Some(dst) = row_rects
                    .iter()
                    .find(|m| pos.y >= m.rect.min.y - 4.0 && pos.y <= m.rect.max.y + 4.0)
                {
                    if dst.id != drag_lid {
                        let h = dst.rect.height();
                        let in_middle = pos.y >= dst.rect.min.y + h * 0.22
                            && pos.y <= dst.rect.max.y - h * 0.22;
                        if in_middle && (dst.is_group || dst.is_mask_parent) {
                            ui.painter().rect(
                                dst.rect,
                                CornerRadius::same(theme::RADIUS_MD),
                                theme::FORMA_INK.gamma_multiply(0.14),
                                Stroke::new(2.0, theme::FORMA_INK),
                                egui::StrokeKind::Inside,
                            );
                            drop_action = Some(if dst.is_group {
                                LayerDropAction::IntoGroup(dst.id)
                            } else {
                                LayerDropAction::IntoMask(dst.id)
                            });
                        } else if src_vis != dst.vis_idx {
                            let above = pos.y < dst.rect.center().y;
                            let y = if above {
                                dst.rect.min.y - 2.0
                            } else {
                                dst.rect.max.y + 2.0
                            };
                            ui.painter().line_segment(
                                [
                                    Pos2::new(dst.rect.min.x + 4.0, y),
                                    Pos2::new(dst.rect.max.x - 4.0, y),
                                ],
                                Stroke::new(2.0, theme::FORMA_INK),
                            );
                            drop_action = Some(LayerDropAction::Reorder(src_vis, dst.vis_idx));
                        }
                    }
                }
            }
            if pointer_released {
                if let Some(act) = drop_action {
                    match act {
                        LayerDropAction::IntoGroup(gid) => {
                            actions.add_layer_to_group = Some((drag_lid, gid));
                        }
                        LayerDropAction::IntoMask(mid) => {
                            actions.clip_layer_to_mask = Some((drag_lid, mid));
                        }
                        LayerDropAction::Reorder(src_vis, dst_vis) => {
                            let delta = src_vis as isize - dst_vis as isize;
                            if delta != 0 {
                                actions.reorder_layer = Some((drag_lid, delta));
                            }
                        }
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
