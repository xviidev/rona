use crate::components::button::{icon_button, IconButtonSize};
use crate::components::icons::Icon;
use crate::components::panel::{empty_state, panel_content, panel_header};
use crate::state::FormaActions;
use crate::theme;
use egui::{Color32, CornerRadius, Margin, Pos2, Rect, RichText, Stroke, Vec2};
use rona_core::{Rona, RonaBody};
use rona_forma::FormaWorkspace;
use uuid::Uuid;

fn layer_badge_style(layer: &Rona) -> (Icon, Color32, Color32) {
    if layer.kind == rona_core::RonaKind::Group || !layer.children.is_empty() {
        return (Icon::Group, theme::FORMA_INK, theme::FORMA_SURFACE);
    }
    match &layer.body {
        RonaBody::Text(_) => (Icon::Type, theme::FORMA_INK, theme::FORMA_SURFACE),
        RonaBody::Image { .. } => (Icon::Scan, theme::STILL_INK, theme::STILL_SURFACE),
        RonaBody::ComponentRef { .. } => (Icon::Sparkles, theme::SPARK_INK, theme::SPARK_SURFACE),
        RonaBody::Path { .. } => (Icon::PenTool, theme::RELAY_INK, theme::RELAY_SURFACE),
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
                RichText::new("Urutan Lapisan")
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

        let mask_source_ids: std::collections::HashSet<Uuid> = layers
            .iter()
            .flat_map(|l| l.style.masks.iter().filter_map(|m| m.mask_node_id))
            .collect();

        ui.spacing_mut().item_spacing.y = 5.0;

        for (vis_idx, layer) in layers.iter().enumerate() {
            let lid = layer.id;
            let selected = workspace.selected_layer_id == Some(lid);
            let is_dragging = dragging_id == Some(lid);
            let is_renaming = renaming_id == Some(lid);
            let is_clipped = layer.style.masks.iter().any(|m| m.mask_node_id.is_some());
            let is_mask_source = mask_source_ids.contains(&lid);
            let has_below = vis_idx + 1 < layers.len();
            let (icon, icon_ink, icon_surface) = layer_badge_style(layer);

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
                theme::FORMA_INK.gamma_multiply(0.45)
            } else {
                theme::BORDER
            };

            let indent_px = if is_clipped { 16.0 } else { 0.0 };
            let alt_down = ui.input(|i| i.modifiers.alt);
            let frame_resp = ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 0.0;
                if is_clipped {
                    let (conn_rect, _) = ui.allocate_exact_size(Vec2::new(16.0, 26.0), egui::Sense::hover());
                    let cp = ui.painter();
                    let cx = conn_rect.min.x + 6.0;
                    let cy = conn_rect.center().y;
                    let bot = conn_rect.max.y - 2.0;
                    let c_stroke = Stroke::new(1.4, theme::FORMA_INK.gamma_multiply(0.8));
                    cp.line_segment([Pos2::new(cx, cy), Pos2::new(cx, bot)], c_stroke);
                    cp.line_segment([Pos2::new(cx, cy), Pos2::new(conn_rect.max.x - 3.0, cy)], c_stroke);
                    cp.line_segment([Pos2::new(cx, bot), Pos2::new(cx - 2.5, bot - 3.0)], c_stroke);
                    cp.line_segment([Pos2::new(cx, bot), Pos2::new(cx + 2.5, bot - 3.0)], c_stroke);
                }
                egui::Frame::NONE
                .fill(row_fill)
                .stroke(Stroke::new(1.0, row_stroke))
                .corner_radius(CornerRadius::same(theme::RADIUS_MD))
                .inner_margin(Margin::symmetric(8, 5))
                .show(ui, |ui| {
                    let inner_card_w = (avail_w - 20.0 - indent_px).max(120.0);
                    ui.set_min_width(inner_card_w);
                    ui.set_max_width(inner_card_w);
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 6.0;

                        let (badge_rect, badge_resp) =
                            ui.allocate_exact_size(Vec2::splat(22.0), egui::Sense::click_and_drag());
                        ui.painter().rect_filled(
                            badge_rect,
                            CornerRadius::same(theme::RADIUS_SM),
                            icon_surface,
                        );
                        let ic_rect = Rect::from_center_size(badge_rect.center(), Vec2::splat(13.0));
                        icon.image(13.0, icon_ink).paint_at(ui, ic_rect);
                        if badge_resp.hovered() {
                            ui.ctx().set_cursor_icon(egui::CursorIcon::Grab);
                        }
                        if badge_resp.clicked() {
                            if alt_down && (is_clipped || has_below) {
                                actions.toggle_clipping_mask = Some(lid);
                            } else {
                                actions.select_layer = Some(lid);
                            }
                        } else if badge_resp.drag_started() {
                            dragging_id = Some(lid);
                            actions.select_layer = Some(lid);
                        }

                        let name_w = (ui.available_width() - 96.0).max(60.0);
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
                            let badge_reserve = if is_mask_source && lbl_rect.width() > 68.0 {
                                36.0
                            } else {
                                0.0
                            };
                            let text_clip = Rect::from_min_max(
                                lbl_rect.min,
                                Pos2::new((lbl_rect.max.x - badge_reserve).max(lbl_rect.min.x + 8.0), lbl_rect.max.y),
                            );
                            let text_painter = ui.painter_at(text_clip);
                            let font_id = egui::FontId::proportional(12.0);
                            let galley = text_painter.layout_no_wrap(layer.name.clone(), font_id, fg);
                            let text_pos = Pos2::new(
                                text_clip.min.x,
                                text_clip.center().y - galley.size().y * 0.5,
                            );
                            let text_w = galley.size().x;
                            text_painter.galley(text_pos, galley, fg);
                            if is_mask_source {
                                let uy = (text_pos.y + 14.5).min(text_clip.max.y - 1.0);
                                text_painter.line_segment(
                                    [Pos2::new(text_pos.x, uy), Pos2::new((text_pos.x + text_w).min(text_clip.max.x), uy)],
                                    Stroke::new(1.0, theme::FORMA_INK.gamma_multiply(0.75)),
                                );
                                if badge_reserve > 0.0 {
                                    let b_rect = Rect::from_min_size(
                                        Pos2::new(lbl_rect.max.x - 32.0, lbl_rect.center().y - 7.0),
                                        Vec2::new(32.0, 14.0),
                                    );
                                    let bp = ui.painter_at(lbl_rect);
                                    bp.rect_filled(b_rect, CornerRadius::same(4), theme::FORMA_SURFACE);
                                    bp.text(
                                        b_rect.center(),
                                        egui::Align2::CENTER_CENTER,
                                        "Mask",
                                        egui::FontId::proportional(9.0),
                                        theme::FORMA_INK,
                                    );
                                }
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
                            if icon_button(ui, Icon::Trash, false, IconButtonSize::Small, "Hapus")
                                .clicked()
                            {
                                actions.delete_layer = Some(lid);
                            }
                            if !layer.children.is_empty()
                                && icon_button(
                                    ui,
                                    Icon::Ungroup,
                                    false,
                                    IconButtonSize::Small,
                                    "Pisahkan Grup",
                                )
                                .clicked()
                            {
                                actions.ungroup_layer = Some(lid);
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
                                    "Kunci lapisan"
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
                }).response
            });

            let row_rect = frame_resp.response.rect;
            // Pasang context menu pada inner response baris agar klik kiri anak-anaknya tidak terblokir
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
                ui.separator();
                if ui.button("Gandakan").clicked() {
                    actions.duplicate_layer = Some(lid);
                    ui.close();
                }
                if ui
                    .button(if layer.locked {
                        "Buka Kunci"
                    } else {
                        "Kunci Lapisan"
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
                if ui.button("Hapus Lapisan").clicked() {
                    actions.delete_layer = Some(lid);
                    ui.close();
                }
            });

            row_rects.push((lid, vis_idx, row_rect));
            if !layer.children.is_empty() {
                let exp_id = ui.scope_id().with(("forma_grp_exp", lid));
                let mut expanded = ui.ctx().data(|d| d.get_temp::<bool>(exp_id).unwrap_or(true));
                if frame_resp.response.double_clicked() {
                    expanded = !expanded;
                    ui.ctx().data_mut(|d| d.insert_temp(exp_id, expanded));
                }
                if expanded {
                    for ch in layer.children.iter().rev() {
                        let ch_id = ch.id;
                        let ch_sel = workspace.selected_layer_id == Some(ch_id);
                        let (ch_ic, ch_ink, ch_surf) = layer_badge_style(ch);
                        ui.horizontal(|ui| {
                            ui.add_space(18.0);
                            egui::Frame::NONE
                                .fill(if ch_sel {
                                    theme::FORMA_SURFACE
                                } else {
                                    theme::INPUT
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
                                    let cw = (avail_w - 38.0).max(100.0);
                                    ui.set_min_width(cw);
                                    ui.set_max_width(cw);
                                    ui.horizontal(|ui| {
                                        ui.spacing_mut().item_spacing.x = 6.0;
                                        let (br, _) = ui.allocate_exact_size(
                                            Vec2::splat(18.0),
                                            egui::Sense::hover(),
                                        );
                                        ui.painter().rect_filled(
                                            br,
                                            CornerRadius::same(3),
                                            ch_surf,
                                        );
                                        ch_ic.image(11.0, ch_ink).paint_at(
                                            ui,
                                            Rect::from_center_size(br.center(), Vec2::splat(11.0)),
                                        );
                                        let r = ui.add_sized(
                                            Vec2::new((cw - 32.0).max(40.0), 18.0),
                                            egui::Label::new(
                                                RichText::new(&ch.name)
                                                    .size(11.0)
                                                    .color(if ch_sel {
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
                                    });
                                });
                        });
                    }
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
