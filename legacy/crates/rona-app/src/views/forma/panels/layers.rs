use crate::components::button::{icon_button, IconButtonSize};
use crate::components::icons::Icon;
use crate::components::panel::{empty_state, panel_header};
use crate::state::FormaActions;
use crate::theme;
use egui::{Color32, CornerRadius, Margin, Pos2, Rect, RichText, Stroke, Vec2};
use rona_core::{Rona, RonaBody};
use rona_forma::FormaWorkspace;
use std::collections::{HashMap, HashSet};
use uuid::Uuid;

fn element_badge_style(layer: &Rona) -> (Icon, Color32, Color32) {
    if !layer.children.is_empty() {
        return (Icon::Group, theme::FORMA_INK, theme::FORMA_SURFACE);
    }
    match &layer.body {
        RonaBody::Text(_) => (Icon::Text, theme::FORMA_INK, theme::FORMA_SURFACE),
        RonaBody::Image { .. } => (Icon::Image, theme::STILL_INK, theme::STILL_SURFACE),
        RonaBody::ComponentRef { .. } => (Icon::Element, theme::SPARK_INK, theme::SPARK_SURFACE),
        RonaBody::Shape(rona_core::ShapeGeometry::Path { .. }) => {
            (Icon::Path, theme::RELAY_INK, theme::RELAY_SURFACE)
        }
        RonaBody::Shape(
            rona_core::ShapeGeometry::Rect { .. }
            | rona_core::ShapeGeometry::Circle { .. }
            | rona_core::ShapeGeometry::Ellipse { .. }
            | rona_core::ShapeGeometry::Polygon { .. },
        ) => (Icon::Shapes, theme::REEL_INK, theme::REEL_SURFACE),
        _ => (Icon::Layers, theme::MUTED_FOREGROUND, theme::INPUT),
    }
}

struct RowDropMeta {
    id: Uuid,
    vis_idx: Option<usize>,
    rect: Rect,
    is_group: bool,
    is_mask_parent: bool,
}

enum LayerDropAction {
    Reorder(usize, usize),
    IntoGroup(Uuid),
    IntoMask(Uuid),
}

struct LayerTreeCtx<'a> {
    workspace: &'a FormaWorkspace,
    actions: &'a mut FormaActions,
    clipped_children: &'a HashMap<Uuid, Vec<(usize, &'a Rona)>>,
    dragging_id: &'a mut Option<Uuid>,
    renaming_id: &'a mut Option<Uuid>,
    rename_buf: &'a mut String,
    row_rects: &'a mut Vec<RowDropMeta>,
    base_content_w: f32,
    multi_mod: bool,
    alt_down: bool,
}

const TREE_STEP_PX: f32 = 16.0;
const MIN_CARD_W: f32 = 216.0;

#[allow(clippy::too_many_arguments)]
fn render_layer_node(
    ui: &mut egui::Ui,
    ctx: &mut LayerTreeCtx<'_>,
    layer: &Rona,
    vis_idx: Option<usize>,
    has_below: bool,
    is_mask_child: bool,
    depth: usize,
    is_last_sibling: bool,
    ancestors_have_more: &[bool],
) {
    let lid = layer.id;
    let selected = ctx.workspace.is_layer_selected(lid);
    let is_dragging = *ctx.dragging_id == Some(lid);
    let is_renaming = *ctx.renaming_id == Some(lid);
    let is_group = !layer.children.is_empty();
    let mask_kids = ctx
        .clipped_children
        .get(&lid)
        .map(|v| v.as_slice())
        .unwrap_or(&[]);
    let is_mask_parent = !mask_kids.is_empty();
    let has_tree_children = is_group || is_mask_parent;
    let (icon, icon_ink, icon_surface) = element_badge_style(layer);

    let exp_id = ui.scope_id().with(("forma_tree_exp", lid));
    let mut expanded = if has_tree_children {
        ui.ctx().data(|d| d.get_temp::<bool>(exp_id).unwrap_or(true))
    } else {
        false
    };

    let is_top_level = depth == 0;
    let row_fill = if selected {
        theme::FORMA_SURFACE
    } else if is_dragging {
        theme::CARD_HOVER
    } else if is_top_level {
        theme::CARD
    } else {
        theme::SIDEBAR
    };
    let row_stroke = if selected {
        theme::FORMA_INK
    } else if is_mask_parent {
        theme::FORMA_INK.gamma_multiply(0.55)
    } else {
        theme::BORDER
    };

    let indent_px = depth as f32 * TREE_STEP_PX;
    let frame_margin_x = if is_top_level { 7 } else { 6 };
    let frame_margin_y = if is_top_level { 5 } else { 4 };
    let inner_card_w =
        (ctx.base_content_w - (frame_margin_x as f32 * 2.0) - indent_px - 2.0).max(MIN_CARD_W);

    let can_drag = is_top_level || is_mask_child;
    let show_mask_btn = if is_mask_child {
        true
    } else if is_top_level {
        is_mask_parent || (!is_group && has_below)
    } else {
        false
    };

    let card_rect = ui
        .horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            if indent_px > 0.0 {
                ui.add_space(indent_px);
            }

            let frame_resp = egui::Frame::NONE
                .fill(row_fill)
                .stroke(Stroke::new(1.0, row_stroke))
                .corner_radius(CornerRadius::same(if is_top_level {
                    theme::RADIUS_MD
                } else {
                    theme::RADIUS_SM
                }))
                .inner_margin(Margin::symmetric(frame_margin_x, frame_margin_y))
                .show(ui, |ui| {
                    ui.set_min_width(inner_card_w);
                    ui.set_max_width(inner_card_w);
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 5.0;

                        // Tombol chevron buka/tutup (rekursif untuk setiap Grup & Induk Mask di kedalaman mana pun)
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

                        let badge_side = if is_top_level { 22.0 } else { 20.0 };
                        let ic_side = if is_top_level { 13.0 } else { 11.0 };
                        let (badge_rect, badge_resp) = ui.allocate_exact_size(
                            Vec2::splat(badge_side),
                            egui::Sense::click_and_drag(),
                        );
                        ui.painter().rect_filled(
                            badge_rect,
                            CornerRadius::same(theme::RADIUS_SM),
                            icon_surface,
                        );
                        icon.image(ic_side, icon_ink).paint_at(
                            ui,
                            Rect::from_center_size(badge_rect.center(), Vec2::splat(ic_side)),
                        );
                        if badge_resp.hovered() {
                            ui.ctx().set_cursor_icon(if can_drag {
                                egui::CursorIcon::Grab
                            } else {
                                egui::CursorIcon::PointingHand
                            });
                        }
                        if badge_resp.clicked() {
                            if ctx.alt_down && show_mask_btn {
                                ctx.actions.toggle_clipping_mask = Some(lid);
                            } else if ctx.multi_mod {
                                ctx.actions.toggle_select_layer = Some(lid);
                            } else {
                                ctx.actions.select_layer = Some(lid);
                            }
                        } else if can_drag && badge_resp.drag_started() {
                            *ctx.dragging_id = Some(lid);
                            ctx.actions.select_layer = Some(lid);
                        }

                        let controls_w = if is_top_level { 92.0 } else { 48.0 };
                        let chev_w = if has_tree_children { 21.0 } else { 0.0 };
                        let name_w = (inner_card_w - controls_w - chev_w - badge_side - 8.0)
                            .max(48.0);
                        if is_renaming {
                            let edit_resp = ui.add(
                                egui::TextEdit::singleline(ctx.rename_buf)
                                    .id_salt(("forma_layer_inline_edit", lid))
                                    .desired_width(name_w),
                            );
                            edit_resp.request_focus();
                            let enter = ui.input(|i| i.key_pressed(egui::Key::Enter));
                            let esc = ui.input(|i| i.key_pressed(egui::Key::Escape));
                            if esc {
                                *ctx.renaming_id = None;
                            } else if enter || edit_resp.lost_focus() {
                                let trimmed = ctx.rename_buf.trim().to_string();
                                if !trimmed.is_empty() && trimmed != layer.name {
                                    ctx.actions.set_layer_meta = Some((
                                        lid,
                                        trimmed,
                                        layer.visible,
                                        layer.locked,
                                    ));
                                }
                                *ctx.renaming_id = None;
                            }
                        } else {
                            let (lbl_rect, lbl_resp) = ui.allocate_exact_size(
                                Vec2::new(name_w, badge_side),
                                egui::Sense::click_and_drag(),
                            );
                            let fg = if !layer.visible {
                                theme::SUBTLE_FOREGROUND
                            } else if selected {
                                if is_top_level {
                                    theme::FOREGROUND
                                } else {
                                    theme::FORMA_INK
                                }
                            } else if is_top_level {
                                theme::HOVER_TEXT
                            } else {
                                theme::FOREGROUND
                            };
                            let text_painter = ui.painter_at(lbl_rect);
                            let font_id =
                                egui::FontId::proportional(if is_top_level { 11.5 } else { 11.0 });
                            let galley =
                                text_painter.layout_no_wrap(layer.name.clone(), font_id, fg);
                            text_painter.galley(
                                Pos2::new(
                                    lbl_rect.min.x,
                                    lbl_rect.center().y - galley.size().y * 0.5,
                                ),
                                galley,
                                fg,
                            );

                            if lbl_resp.hovered() {
                                ui.ctx().set_cursor_icon(if ctx.alt_down && show_mask_btn {
                                    egui::CursorIcon::Alias
                                } else {
                                    egui::CursorIcon::PointingHand
                                });
                            }
                            if lbl_resp.double_clicked() {
                                *ctx.renaming_id = Some(lid);
                                *ctx.rename_buf = layer.name.clone();
                            } else if lbl_resp.clicked() {
                                if ctx.alt_down && show_mask_btn {
                                    ctx.actions.toggle_clipping_mask = Some(lid);
                                } else if ctx.multi_mod {
                                    ctx.actions.toggle_select_layer = Some(lid);
                                } else {
                                    ctx.actions.select_layer = Some(lid);
                                }
                            } else if can_drag && lbl_resp.drag_started() {
                                *ctx.dragging_id = Some(lid);
                                ctx.actions.select_layer = Some(lid);
                            }
                        }

                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.spacing_mut().item_spacing.x = 2.0;
                            if icon_button(
                                ui,
                                Icon::Delete,
                                false,
                                IconButtonSize::Small,
                                "Hapus",
                            )
                            .clicked()
                            {
                                ctx.actions.delete_layer = Some(lid);
                            }
                            if is_top_level {
                                if icon_button(
                                    ui,
                                    Icon::Copy,
                                    false,
                                    IconButtonSize::Small,
                                    "Gandakan",
                                )
                                .clicked()
                                {
                                    ctx.actions.duplicate_layer = Some(lid);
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
                                    ctx.actions.set_layer_meta = Some((
                                        lid,
                                        layer.name.clone(),
                                        layer.visible,
                                        !layer.locked,
                                    ));
                                }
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
                                ctx.actions.toggle_layer_visible = Some(lid);
                            }
                        });
                    });
                });

            frame_resp.response.context_menu(|ui| {
                if show_mask_btn {
                    let lbl = if is_mask_child {
                        "Lepas dari Clipping Mask"
                    } else if is_mask_parent {
                        "Lepas Clipping Mask"
                    } else {
                        "Jadikan Clipping Mask"
                    };
                    if ui.button(lbl).clicked() {
                        ctx.actions.toggle_clipping_mask = Some(lid);
                        ui.close();
                    }
                }
                let sel_ids_ctx = ctx.workspace.selected_ids();
                if is_top_level && sel_ids_ctx.len() >= 2 && sel_ids_ctx.contains(&lid) {
                    if ui.button("Jadikan Clipping Mask (Objek Bawah)").clicked() {
                        ctx.actions.mask_layers = Some(sel_ids_ctx.clone());
                        ui.close();
                    }
                    if ui.button("Grupkan Objek (Ctrl+G)").clicked() {
                        ctx.actions.group_layers = Some(sel_ids_ctx);
                        ui.close();
                    }
                }
                if is_group && is_top_level {
                    if ui.button("Pisahkan Grup (Ctrl+Shift+G)").clicked() {
                        ctx.actions.ungroup_layer = Some(lid);
                        ui.close();
                    }
                }
                if is_top_level {
                    ui.separator();
                    if ui.button("Gandakan").clicked() {
                        ctx.actions.duplicate_layer = Some(lid);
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
                        ctx.actions.set_layer_meta = Some((
                            lid,
                            layer.name.clone(),
                            layer.visible,
                            !layer.locked,
                        ));
                        ui.close();
                    }
                }
                if ui
                    .button(if layer.visible {
                        "Sembunyikan"
                    } else {
                        "Tampilkan"
                    })
                    .clicked()
                {
                    ctx.actions.toggle_layer_visible = Some(lid);
                    ui.close();
                }
                ui.separator();
                if ui.button("Hapus Objek").clicked() {
                    ctx.actions.delete_layer = Some(lid);
                    ui.close();
                }
            });

            frame_resp.response.rect
        })
        .inner;

    // Garis pohon menyambung mulus untuk setiap tingkat kedalaman
    if depth > 0 {
        let base_left = card_rect.min.x - indent_px;
        let tp = ui.painter();
        let y_top = card_rect.min.y - 4.0;
        let y_bot_full = card_rect.max.y + 4.0;
        let y_mid = card_rect.center().y.round() + 0.5;

        // Garis vertikal lanjutan dari induk leluhur yang masih punya saudara di bawah
        let guide_stroke = Stroke::new(1.0, theme::BORDER_HOVER.gamma_multiply(0.6));
        for (lvl, &has_more) in ancestors_have_more.iter().enumerate() {
            if has_more {
                let gx = (base_left + lvl as f32 * TREE_STEP_PX + TREE_STEP_PX * 0.45).round() + 0.5;
                tp.line_segment([Pos2::new(gx, y_top), Pos2::new(gx, y_bot_full)], guide_stroke);
            }
        }

        // Konektor L untuk tingkat saat ini
        let tree_stroke = Stroke::new(
            1.2,
            if is_mask_child {
                theme::FORMA_INK.gamma_multiply(0.75)
            } else {
                theme::BORDER_HOVER
            },
        );
        let tx =
            (base_left + (depth - 1) as f32 * TREE_STEP_PX + TREE_STEP_PX * 0.45).round() + 0.5;
        let y_bot = if is_last_sibling { y_mid } else { y_bot_full };
        tp.line_segment([Pos2::new(tx, y_top), Pos2::new(tx, y_bot)], tree_stroke);
        tp.line_segment([Pos2::new(tx, y_mid), Pos2::new(card_rect.min.x, y_mid)], tree_stroke);
    }

    if is_top_level || is_group {
        ctx.row_rects.push(RowDropMeta {
            id: lid,
            vis_idx,
            rect: card_rect,
            is_group,
            is_mask_parent,
        });
    }

    // Rekursif: tampilkan anak Clipping Mask dan/atau anak Grup di bawahnya (infinity expand)
    if has_tree_children && expanded {
        let mut child_entries: Vec<(&Rona, Option<usize>, bool)> = Vec::new();
        if is_mask_parent {
            for &(c_vis, ch) in mask_kids {
                child_entries.push((ch, Some(c_vis), true));
            }
        }
        if is_group {
            for ch in layer.children.iter().rev() {
                child_entries.push((ch, None, false));
            }
        }

        let mut next_ancestors = ancestors_have_more.to_vec();
        if depth > 0 {
            next_ancestors.push(!is_last_sibling);
        }

        let total = child_entries.len();
        for (ci, (ch, ch_vis, ch_is_mask)) in child_entries.into_iter().enumerate() {
            let is_last = ci + 1 == total;
            render_layer_node(
                ui,
                ctx,
                ch,
                ch_vis,
                false,
                ch_is_mask,
                depth + 1,
                is_last,
                &next_ancestors,
            );
        }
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

    let viewport_w = ui.available_width();
    let content_w = (viewport_w - 28.0).max(180.0);
    ui.spacing_mut().scroll = egui::style::ScrollStyle::floating();

    egui::ScrollArea::both()
        .id_salt("forma_layers_scroll")
        .max_width(viewport_w)
        .auto_shrink([false, false])
        .show(ui, |ui| {
            egui::Frame::NONE
                .inner_margin(Margin::symmetric(14, 10))
                .show(ui, |ui| {
                    ui.set_min_width(content_w);
                    if layers.is_empty() {
                        empty_state(ui, content_w, "Kanvas Masih Kosong", None);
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
                    let mut row_rects: Vec<RowDropMeta> = Vec::with_capacity(layers.len() * 2);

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

                    let mut vis_idx_by_id: HashMap<Uuid, usize> =
                        HashMap::with_capacity(layers.len());
                    for (vis_idx, l) in layers.iter().enumerate() {
                        vis_idx_by_id.insert(l.id, vis_idx);
                    }

                    ui.spacing_mut().item_spacing.y = 4.0;
                    let multi_mod =
                        ui.input(|i| i.modifiers.shift || i.modifiers.command || i.modifiers.ctrl);
                    let alt_down = ui.input(|i| i.modifiers.alt);

                    let mut tree_ctx = LayerTreeCtx {
                        workspace,
                        actions,
                        clipped_children: &clipped_children,
                        dragging_id: &mut dragging_id,
                        renaming_id: &mut renaming_id,
                        rename_buf: &mut rename_buf,
                        row_rects: &mut row_rects,
                        base_content_w: content_w,
                        multi_mod,
                        alt_down,
                    };

                    for (vis_idx, layer) in layers.iter().enumerate() {
                        if clipped_set.contains(&layer.id) {
                            continue;
                        }
                        let has_below = vis_idx + 1 < layers.len();
                        render_layer_node(
                            ui,
                            &mut tree_ctx,
                            layer,
                            Some(vis_idx),
                            has_below,
                            false,
                            0,
                            true,
                            &[],
                        );
                    }

                    // Tangani drag-and-drop: susun ulang ATAU seret masuk ke Grup / Clipping Mask (termasuk bersarang)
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
                                    } else if let Some(dst_vis) = dst.vis_idx {
                                        if src_vis != dst_vis {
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
                                            drop_action =
                                                Some(LayerDropAction::Reorder(src_vis, dst_vis));
                                        }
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
        });
}
