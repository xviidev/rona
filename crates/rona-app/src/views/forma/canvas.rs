use crate::components::button::{icon_button, symbol_button, ButtonSize, IconButtonSize};
use crate::components::icons::Icon;
use crate::state::{FormaActions, FormaUiState, MediaItemUi};
use crate::theme;
use crate::views::forma::panels::parse_hex;
use egui::{Color32, CornerRadius, Margin, Pos2, RichText, Stroke, Vec2};
use rona_core::rona::{RonaBody, RonaPackage, TextAlign};
use rona_forma::{layer_bounds, page_spec, FormaWorkspace};
use uuid::Uuid;

#[derive(Default, Clone, Copy)]
struct FormaDragState {
    layer_id: Option<Uuid>,
    is_resize: bool,
    start_x: f32,
    start_y: f32,
    start_sx: f32,
    start_sy: f32,
    anchor_center: Pos2,
    start_dist: f32,
}

pub fn show_page_strip(
    ctx: &egui::Context,
    workspace: &FormaWorkspace,
    actions: &mut FormaActions,
) {
    let page_bar = egui::TopBottomPanel::bottom("forma_pages_bar")
        .exact_height(44.0)
        .show_separator_line(false)
        .frame(
            egui::Frame::NONE
                .fill(theme::SIDEBAR)
                .inner_margin(Margin::symmetric(12, 6)),
        )
        .show(ctx, |ui| {
            ui.horizontal(|ui| {
                for (idx, p) in workspace.pages().iter().enumerate() {
                    let active = idx == workspace.active_page_idx;
                    let fill = if active {
                        theme::FORMA_SURFACE
                    } else {
                        theme::CARD
                    };
                    let fg = if active {
                        theme::FORMA_INK
                    } else {
                        theme::MUTED_FOREGROUND
                    };
                    if ui
                        .add(
                            egui::Button::new(RichText::new(&p.name).size(11.5).color(fg))
                                .fill(fill)
                                .stroke(Stroke::new(
                                    1.0,
                                    if active {
                                        theme::FORMA_INK
                                    } else {
                                        theme::BORDER
                                    },
                                ))
                                .corner_radius(CornerRadius::same(theme::RADIUS_SM))
                                .min_size(Vec2::new(72.0, 28.0)),
                        )
                        .clicked()
                    {
                        actions.select_page = Some(idx);
                    }
                }
                if symbol_button(ui, "+", false, ButtonSize::Small, "Tambah halaman baru").clicked()
                {
                    actions.add_page = true;
                }
                if icon_button(
                    ui,
                    Icon::Copy,
                    false,
                    IconButtonSize::Small,
                    "Gandakan halaman aktif",
                )
                .clicked()
                {
                    actions.duplicate_page = true;
                }
                if workspace.pages().len() > 1
                    && icon_button(
                        ui,
                        Icon::Trash,
                        false,
                        IconButtonSize::Small,
                        "Hapus halaman aktif",
                    )
                    .clicked()
                {
                    actions.delete_page = Some(workspace.active_page_idx);
                }
            });
        });
    theme::draw_panel_border(ctx, &page_bar.response, theme::EdgeSide::Top);
}

pub fn show(
    ui: &mut egui::Ui,
    ui_state: &mut FormaUiState,
    workspace: &FormaWorkspace,
    media_items: &[MediaItemUi],
    elements: &[RonaPackage],
    actions: &mut FormaActions,
) {
    let avail = ui.available_size();
    let (viewport_rect, _) = ui.allocate_exact_size(avail, egui::Sense::hover());

    let Some(page) = workspace.active_page() else {
        return;
    };
    let (pw, ph, bg_hex) = page_spec(page);

    // Zoom & Pan (mouse wheel, pinch, drag latar)
    let mut zoom_req: Option<(f32, Pos2)> = None;
    if let Some(mt) = ui.input(|i| i.multi_touch()) {
        if viewport_rect.contains(mt.center_pos) {
            if mt.translation_delta.length_sq() > 0.01 && ui_state.canvas_zoom > 1.0 {
                ui_state.canvas_pan += mt.translation_delta;
            }
            if (mt.zoom_delta - 1.0).abs() > 0.001 {
                zoom_req = Some((mt.zoom_delta, mt.center_pos));
            }
        }
    }
    if zoom_req.is_none() && ui.rect_contains_pointer(viewport_rect) {
        let z_delta = ui.input(|i| i.zoom_delta());
        if (z_delta - 1.0).abs() > 0.001 {
            let anchor = ui
                .ctx()
                .pointer_latest_pos()
                .unwrap_or_else(|| viewport_rect.center());
            zoom_req = Some((z_delta, anchor));
        } else {
            let wheel_y = ui.input(|i| i.smooth_scroll_delta.y);
            if wheel_y.abs() > 0.01 {
                let factor = (1.0 + wheel_y * 0.003).clamp(0.75, 1.35);
                let anchor = ui
                    .ctx()
                    .pointer_latest_pos()
                    .unwrap_or_else(|| viewport_rect.center());
                zoom_req = Some((factor, anchor));
                ui.input_mut(|i| {
                    i.smooth_scroll_delta.y = 0.0;
                    i.raw_scroll_delta.y = 0.0;
                });
            }
        }
    }
    if let Some((factor, anchor)) = zoom_req {
        let old_zoom = ui_state.canvas_zoom.clamp(0.25, 4.0);
        let new_zoom = (old_zoom * factor).clamp(0.25, 4.0);
        if (new_zoom - old_zoom).abs() > 0.001 {
            let ratio = new_zoom / old_zoom;
            let offset = anchor - viewport_rect.center();
            ui_state.canvas_pan = offset - (offset - ui_state.canvas_pan) * ratio;
            ui_state.canvas_zoom = new_zoom;
        }
    }

    let pan_resp = ui.interact(
        viewport_rect,
        ui.id().with("forma_canvas_pan"),
        egui::Sense::drag(),
    );
    if pan_resp.dragged() {
        ui_state.canvas_pan += pan_resp.drag_delta();
        ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
    } else if ui.rect_contains_pointer(viewport_rect)
        && ui.input(|i| i.pointer.middle_down())
        && ui_state.canvas_zoom > 1.0
    {
        ui_state.canvas_pan += ui.input(|i| i.pointer.delta());
        ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
    }

    let zoom = ui_state.canvas_zoom.clamp(0.25, 4.0);
    if zoom <= 1.0 {
        ui_state.canvas_pan = Vec2::ZERO;
    }

    let aspect = pw as f32 / ph.max(1) as f32;
    let max_w = (viewport_rect.width() - 48.0).max(120.0);
    let max_h = (viewport_rect.height() - 64.0).max(120.0);
    let (fit_w, fit_h) = if max_w / max_h > aspect {
        (max_h * aspect, max_h)
    } else {
        (max_w, max_w / aspect)
    };
    let canvas_w = fit_w * zoom;
    let canvas_h = fit_h * zoom;
    let scale_px = canvas_w / pw as f32;

    let canvas_rect = egui::Rect::from_center_size(
        viewport_rect.center() + ui_state.canvas_pan,
        Vec2::new(canvas_w, canvas_h),
    );
    let painter = ui.painter_at(viewport_rect);

    painter.rect_filled(
        canvas_rect.translate(Vec2::new(0.0, 6.0)),
        CornerRadius::same(4),
        Color32::from_black_alpha(120),
    );
    painter.rect(
        canvas_rect,
        CornerRadius::same(2),
        parse_hex(bg_hex),
        Stroke::new(1.0, theme::BORDER),
        egui::StrokeKind::Inside,
    );

    let cp = painter.with_clip_rect(canvas_rect);
    let mut bboxes: Vec<(Uuid, egui::Rect, f32, f32, f32, f32)> = Vec::new();

    for layer in &page.children {
        if !layer.timing.visible {
            continue;
        }
        let op = layer.style.opacity.clamp(0.0, 1.0);
        if op <= 0.005 {
            continue;
        }
        let (bw, bh) = layer_bounds(layer);
        let lw = bw * layer.placement.scale_x.abs() * scale_px;
        let lh = bh * layer.placement.scale_y.abs() * scale_px;
        let lcenter = Pos2::new(
            canvas_rect.center().x + layer.placement.x * scale_px,
            canvas_rect.center().y + layer.placement.y * scale_px,
        );
        let lrect = egui::Rect::from_center_size(lcenter, Vec2::new(lw, lh));

        match &layer.body {
            RonaBody::Rect {
                corner_radius,
                fill,
                stroke,
                ..
            } => {
                let fc = fill
                    .as_ref()
                    .map(|f| with_alpha(parse_hex(f.fallback().primary_hex()), op))
                    .unwrap_or(Color32::TRANSPARENT);
                let sc = stroke
                    .as_ref()
                    .filter(|s| s.width > 0.05)
                    .map(|s| {
                        Stroke::new(
                            (s.width * scale_px).max(1.0),
                            with_alpha(parse_hex(s.paint.primary_hex()), op),
                        )
                    })
                    .unwrap_or(Stroke::NONE);
                let r = (corner_radius[0] * scale_px).clamp(0.0, 255.0) as u8;
                cp.rect(lrect, CornerRadius::same(r), fc, sc, egui::StrokeKind::Inside);
            }
            RonaBody::Circle { fill, stroke, .. } => {
                let fc = fill
                    .as_ref()
                    .map(|f| with_alpha(parse_hex(f.fallback().primary_hex()), op))
                    .unwrap_or(Color32::TRANSPARENT);
                let sc = stroke
                    .as_ref()
                    .filter(|s| s.width > 0.05)
                    .map(|s| {
                        Stroke::new(
                            (s.width * scale_px).max(1.0),
                            with_alpha(parse_hex(s.paint.primary_hex()), op),
                        )
                    })
                    .unwrap_or(Stroke::NONE);
                cp.circle(lcenter, lw.min(lh) * 0.5, fc, sc);
            }
            RonaBody::Polygon {
                sides,
                fill,
                stroke,
                ..
            } => {
                let fc = fill
                    .as_ref()
                    .map(|f| with_alpha(parse_hex(f.fallback().primary_hex()), op))
                    .unwrap_or(Color32::TRANSPARENT);
                let sc = stroke
                    .as_ref()
                    .filter(|s| s.width > 0.05)
                    .map(|s| {
                        Stroke::new(
                            (s.width * scale_px).max(1.0),
                            with_alpha(parse_hex(s.paint.primary_hex()), op),
                        )
                    })
                    .unwrap_or(Stroke::NONE);
                let rot = layer.placement.rotation_deg.to_radians();
                let count = (*sides).max(3);
                let rx = lw * 0.5;
                let ry = lh * 0.5;
                let pts: Vec<Pos2> = (0..count)
                    .map(|i| {
                        let a = -std::f32::consts::FRAC_PI_2
                            + (i as f32 / count as f32) * std::f32::consts::TAU
                            + rot;
                        Pos2::new(lcenter.x + rx * a.cos(), lcenter.y + ry * a.sin())
                    })
                    .collect();
                cp.add(egui::Shape::convex_polygon(pts, fc, sc));
            }
            RonaBody::Text {
                text,
                font_family,
                font_size,
                font_weight,
                fill,
                align,
                ..
            } => {
                let fc = with_alpha(parse_hex(fill.fallback().primary_hex()), op);
                let fpx = (font_size * layer.placement.scale_y.abs() * scale_px).max(8.0);
                let egui_align = match align {
                    TextAlign::Left | TextAlign::Justify => egui::Align2::LEFT_CENTER,
                    TextAlign::Center => egui::Align2::CENTER_CENTER,
                    TextAlign::Right => egui::Align2::RIGHT_CENTER,
                };
                let anchor_pos = match align {
                    TextAlign::Left | TextAlign::Justify => Pos2::new(lrect.min.x, lcenter.y),
                    TextAlign::Center => lcenter,
                    TextAlign::Right => Pos2::new(lrect.max.x, lcenter.y),
                };
                let fam = theme::resolve_text_font_family(font_family.fallback(), *font_weight >= 600);
                cp.text(
                    anchor_pos,
                    egui_align,
                    text.fallback(),
                    egui::FontId::new(fpx, fam),
                    fc,
                );
            }
            RonaBody::Image {
                asset_id: Some(aid),
                ..
            } => {
                if let Some(tex) = media_items
                    .iter()
                    .find(|m| m.id == *aid)
                    .and_then(|m| m.thumbnail.as_ref())
                {
                    cp.image(
                        tex.id(),
                        lrect,
                        egui::Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                        Color32::from_white_alpha((op * 255.0).round() as u8),
                    );
                } else {
                    cp.rect_filled(lrect, CornerRadius::same(4), theme::CARD);
                }
            }
            RonaBody::ComponentRef { target_id, .. } => {
                let title = elements
                    .iter()
                    .find(|e| e.manifest.id == *target_id)
                    .map(|e| e.manifest.name.as_str())
                    .unwrap_or("Elemen .rnf");
                cp.rect(
                    lrect,
                    CornerRadius::same(6),
                    Color32::from_rgba_unmultiplied(129, 140, 248, 35),
                    Stroke::new(1.0, theme::SPARK_INK),
                    egui::StrokeKind::Inside,
                );
                cp.text(
                    lcenter,
                    egui::Align2::CENTER_CENTER,
                    title,
                    egui::FontId::proportional(11.0),
                    theme::SPARK_INK,
                );
            }
            _ => {}
        }

        bboxes.push((
            layer.id,
            lrect,
            layer.placement.x,
            layer.placement.y,
            layer.placement.scale_x,
            layer.placement.scale_y,
        ));
    }

    let drag_id = ui.id().with("forma_canvas_drag");
    let mut drag = ui
        .ctx()
        .data(|d| d.get_temp::<FormaDragState>(drag_id))
        .unwrap_or_default();
    let resp = ui.interact(canvas_rect, drag_id, egui::Sense::click_and_drag());

    if let Some(sid) = workspace.selected_layer_id {
        if let Some((_, srect, _, _, _, _)) = bboxes.iter().find(|(id, _, _, _, _, _)| *id == sid) {
            painter.rect_stroke(
                *srect,
                CornerRadius::same(2),
                Stroke::new(1.5, theme::PRIMARY),
                egui::StrokeKind::Outside,
            );
            for corner in [
                srect.left_top(),
                srect.right_top(),
                srect.right_bottom(),
                srect.left_bottom(),
            ] {
                painter.circle(
                    corner,
                    4.5,
                    Color32::WHITE,
                    Stroke::new(1.5, theme::PRIMARY),
                );
            }
        }
    }

    if resp.drag_started() {
        if let Some(pos) = resp.interact_pointer_pos() {
            let mut hit_resize = false;
            if let Some(sid) = workspace.selected_layer_id {
                if let Some(&(_, srect, px, py, sx, sy)) =
                    bboxes.iter().find(|(id, _, _, _, _, _)| *id == sid)
                {
                    let near_corner = [
                        srect.left_top(),
                        srect.right_top(),
                        srect.right_bottom(),
                        srect.left_bottom(),
                    ]
                    .iter()
                    .any(|c| c.distance(pos) <= 10.0);
                    if near_corner {
                        drag = FormaDragState {
                            layer_id: Some(sid),
                            is_resize: true,
                            start_x: px,
                            start_y: py,
                            start_sx: sx,
                            start_sy: sy,
                            anchor_center: srect.center(),
                            start_dist: pos.distance(srect.center()).max(8.0),
                        };
                        hit_resize = true;
                    }
                }
            }
            if !hit_resize {
                if let Some(&(lid, lrect, px, py, sx, sy)) =
                    bboxes.iter().rev().find(|(_, r, _, _, _, _)| r.expand(6.0).contains(pos))
                {
                    actions.select_layer = Some(lid);
                    drag = FormaDragState {
                        layer_id: Some(lid),
                        is_resize: false,
                        start_x: px,
                        start_y: py,
                        start_sx: sx,
                        start_sy: sy,
                        anchor_center: lrect.center(),
                        start_dist: 1.0,
                    };
                }
            }
        }
    } else if resp.clicked() {
        if let Some(pos) = resp.interact_pointer_pos() {
            if let Some(&(lid, _, _, _, _, _)) =
                bboxes.iter().rev().find(|(_, r, _, _, _, _)| r.expand(6.0).contains(pos))
            {
                actions.select_layer = Some(lid);
            } else {
                actions.deselect_layer = true;
            }
        }
    }

    if resp.dragged() {
        if let Some(lid) = drag.layer_id {
            if drag.is_resize {
                if let Some(pos) = resp.interact_pointer_pos() {
                    let ratio = (pos.distance(drag.anchor_center).max(4.0) / drag.start_dist)
                        .clamp(0.1, 8.0);
                    actions.resize_layer = Some((lid, drag.start_sx * ratio, drag.start_sy * ratio));
                }
            } else if let (Some(origin), Some(cur)) = (
                ui.input(|i| i.pointer.press_origin()),
                resp.interact_pointer_pos(),
            ) {
                let d = (cur - origin) / scale_px.max(0.01);
                let mut nx = drag.start_x + d.x;
                let mut ny = drag.start_y + d.y;
                if workspace.snap_enabled {
                    if nx.abs() < 12.0 {
                        nx = 0.0;
                    }
                    if ny.abs() < 12.0 {
                        ny = 0.0;
                    }
                }
                actions.move_layer_pos = Some((lid, nx, ny));
            }
        }
    }
    if resp.drag_stopped() {
        drag.layer_id = None;
    }
    ui.ctx().data_mut(|d| d.insert_temp(drag_id, drag));

    let zoom_bar = egui::Rect::from_center_size(
        Pos2::new(viewport_rect.max.x - 84.0, viewport_rect.max.y - 24.0),
        Vec2::new(136.0, 30.0),
    );
    ui.scope_builder(egui::UiBuilder::new().max_rect(zoom_bar), |ui| {
        egui::Frame::NONE
            .fill(Color32::from_rgba_unmultiplied(18, 18, 25, 225))
            .stroke(Stroke::new(1.0, theme::BORDER))
            .corner_radius(CornerRadius::same(10))
            .inner_margin(Margin::symmetric(8, 3))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    if symbol_button(ui, "−", false, ButtonSize::Small, "Perkecil kanvas")
                        .clicked()
                    {
                        ui_state.canvas_zoom = (ui_state.canvas_zoom - 0.15).max(0.25);
                    }
                    let pct = (ui_state.canvas_zoom * 100.0).round() as u32;
                    if ui
                        .add(
                            egui::Button::new(
                                RichText::new(format!("{}%", pct))
                                    .monospace()
                                    .size(11.0)
                                    .color(theme::FOREGROUND),
                            )
                            .fill(Color32::TRANSPARENT)
                            .stroke(Stroke::NONE)
                            .min_size(Vec2::new(40.0, 22.0)),
                        )
                        .clicked()
                    {
                        ui_state.canvas_zoom = 1.0;
                        ui_state.canvas_pan = Vec2::ZERO;
                    }
                    if symbol_button(ui, "+", false, ButtonSize::Small, "Perbesar kanvas")
                        .clicked()
                    {
                        ui_state.canvas_zoom = (ui_state.canvas_zoom + 0.15).min(4.0);
                    }
                });
            });
    });
}

fn with_alpha(c: Color32, alpha: f32) -> Color32 {
    Color32::from_rgba_unmultiplied(
        c.r(),
        c.g(),
        c.b(),
        (alpha.clamp(0.0, 1.0) * 255.0).round() as u8,
    )
}
