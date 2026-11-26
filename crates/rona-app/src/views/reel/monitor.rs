use crate::components::button::icon_button;
use crate::components::icons::Icon;
use crate::state::{ReelActions, ReelUiState};
use crate::theme;
use egui::{Color32, CornerRadius, Mesh, Pos2, RichText, Stroke, Vec2};
use rona_core::element::LoadedElement;
use rona_core::scene::{eval_keyframes, eval_layer_keyframes, SceneNode};
use rona_reel::export::rasterize_svg_path_rgba;
use rona_reel::ReelWorkspace;
use std::collections::HashMap;

#[derive(Default, Clone)]
struct SvgTexCache {
    textures: HashMap<String, egui::TextureHandle>,
}

#[derive(Default, Clone, Copy)]
struct CanvasDragState {
    active_clip: Option<(usize, uuid::Uuid)>,
    is_resize: bool,
    start_scale: f32,
    start_pos_x: f32,
    start_pos_y: f32,
    anchor_center: Pos2,
    start_dist: f32,
}

pub fn show(
    ui: &mut egui::Ui,
    is_mobile: bool,
    ui_state: &mut ReelUiState,
    workspace: &ReelWorkspace,
    preview_texture: Option<&egui::TextureHandle>,
    actions: &mut ReelActions,
) {
    let avail = ui.available_size();
    let (viewport_rect, _) = ui.allocate_exact_size(avail, egui::Sense::hover());

    // Fit 9:16 terhadap seluruh workspace monitor tanpa padding paksa
    let fit_h = (viewport_rect.height() - 24.0).max(160.0);
    let fit_w = (fit_h * (9.0 / 16.0)).min((viewport_rect.width() - 16.0).max(90.0));
    let fit_h = fit_w * (16.0 / 9.0);
    let zoom = ui_state.preview_zoom.clamp(0.25, 2.5);
    let frame_w = (fit_w * zoom).max(90.0);
    let frame_h = (fit_h * zoom).max(160.0);

    // Canvas rect mengisi penuh hingga tepi viewport saat di-zoom
    let full_canvas_rect =
        egui::Rect::from_center_size(viewport_rect.center(), Vec2::new(frame_w, frame_h));
    let rect = full_canvas_rect.intersect(viewport_rect);

    // Scroll wheel di atas viewport untuk zoom preview
    if ui.rect_contains_pointer(viewport_rect) {
        let scroll_y = ui.input(|i| i.raw_scroll_delta.y);
        if scroll_y.abs() > 0.5 && ui.input(|i| i.modifiers.ctrl || i.modifiers.command || zoom != 1.0) {
            let factor = if scroll_y > 0.0 { 1.08 } else { 0.92 };
            ui_state.preview_zoom = (ui_state.preview_zoom * factor).clamp(0.25, 2.5);
        }
    }

    let painter = ui.painter_at(rect);
    painter.rect(
        full_canvas_rect,
        CornerRadius::same(4),
        Color32::BLACK,
        Stroke::new(1.0, Color32::from_rgb(0x27, 0x27, 0x33)),
        egui::StrokeKind::Inside,
    );

        let active_video_clip = workspace
            .timeline
            .tracks
            .get(1)
            .and_then(|t| {
                t.clips
                    .iter()
                    .enumerate()
                    .find(|(_, c)| c.contains_time(workspace.current_time))
            });

        let has_elements = workspace
            .timeline
            .tracks
            .first()
            .is_some_and(|t| t.clips.iter().any(|c| c.contains_time(workspace.current_time)));

        let mut video_box: Option<(usize, uuid::Uuid, egui::Rect, f32, f32, f32)> = None;
        if let Some(tex) = preview_texture {
            let inner = full_canvas_rect.shrink(1.0);
            let (v_scale, v_px, v_py, v_opacity, v_info) =
                if let Some((c_idx, vclip)) = active_video_clip {
                    let (s, px, py, op) = vclip.eval_transform(workspace.current_time);
                    (s, px, py, op, Some((c_idx, vclip.id)))
                } else {
                    (1.0, 0.0, 0.0, 1.0, None)
                };
            let vw = inner.width() * v_scale;
            let vh = inner.height() * v_scale;
            let vcenter = inner.center()
                + egui::vec2(
                    v_px * (full_canvas_rect.width() / 1080.0),
                    v_py * (full_canvas_rect.height() / 1920.0),
                );
            let vrect = egui::Rect::from_center_size(vcenter, Vec2::new(vw, vh));
            painter.image(
                tex.id(),
                vrect,
                egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                Color32::from_white_alpha((v_opacity.clamp(0.0, 1.0) * 255.0).round() as u8),
            );
            if let Some((_, vid)) = v_info {
                video_box = Some((1, vid, vrect, v_scale, v_px, v_py));
            }
        } else if !has_elements {
            let icon_rect = egui::Rect::from_center_size(
                rect.center() - egui::vec2(0.0, 12.0),
                Vec2::splat(28.0),
            );
            Icon::Film
                .image(28.0, theme::REEL_INK)
                .paint_at(ui, icon_rect);
            painter.text(
                rect.center() + egui::vec2(0.0, 16.0),
                egui::Align2::CENTER_CENTER,
                "1080×1920 (9:16)",
                egui::FontId::proportional(11.0),
                Color32::from_rgb(0xa1, 0xa1, 0xaa),
            );
        }

        // Render overlay elemen `.rnef` aktif pada track 0 + kumpulkan bounding box untuk live controller
        let mut interactables: Vec<(usize, usize, uuid::Uuid, egui::Rect, f32, f32, f32)> =
            Vec::new();
        if let Some((t_idx, vid, vrect, vs, vpx, vpy)) = video_box {
            interactables.push((t_idx, 0, vid, vrect, vs, vpx, vpy));
        }

        if let Some(el_track) = workspace.timeline.tracks.first() {
            let t = workspace.current_time;
            for (c_idx, clip) in el_track.clips.iter().enumerate() {
                if !clip.contains_time(t) {
                    continue;
                }
                if let Some(el_id) = clip.asset_id {
                    if let Some(el) = ui_state.elements.iter().find(|e| e.manifest.id == el_id) {
                        let local_t = (t - clip.start_time).max(0.0);
                        let (k_scale, k_px, k_py, k_op) = clip.eval_transform(t);
                        let color_rgb = resolve_clip_color_rgb(el, &clip.param_values);
                        let bbox = draw_element_overlay(
                            ui,
                            &painter,
                            full_canvas_rect,
                            el,
                            local_t,
                            clip.duration,
                            k_scale,
                            k_px,
                            k_py,
                            k_op,
                            color_rgb,
                        );
                        interactables.push((
                            0,
                            c_idx,
                            clip.id,
                            bbox,
                            k_scale,
                            k_px,
                            k_py,
                        ));
                    }
                }
            }
        }

        // Live controller: seleksi + geser + resize dari sudut langsung di canvas
        handle_live_canvas_controller(ui, &painter, full_canvas_rect, workspace, &interactables, actions);

        // Floating Controller Bar melayang tepat di tengah bawah viewport
        let bar_w = if is_mobile {
            (viewport_rect.width() - 16.0).min(340.0)
        } else {
            (viewport_rect.width() - 24.0).min(520.0)
        };
        let bar_rect = egui::Rect::from_center_size(
            egui::pos2(viewport_rect.center().x, viewport_rect.max.y - 28.0),
            Vec2::new(bar_w, 42.0),
        );
        ui.scope_builder(egui::UiBuilder::new().max_rect(bar_rect), |ui| {
            ui.vertical_centered(|ui| {
                egui::Frame::NONE
                    .fill(Color32::from_rgba_unmultiplied(18, 18, 25, 232))
                    .stroke(Stroke::new(1.0, theme::BORDER))
                    .corner_radius(CornerRadius::same(14))
                    .inner_margin(egui::Margin::symmetric(14, 6))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 6.0;

                            ui.label(
                                RichText::new(format!(
                                    "{} / {}",
                                    format_timecode(workspace.current_time),
                                    format_timecode(workspace.timeline.duration)
                                ))
                                .monospace()
                                .size(11.5)
                                .color(theme::MUTED_FOREGROUND),
                            );

                            ui.separator();

                            if icon_button(ui, Icon::SkipBack, false, "Ke awal").clicked() {
                                actions.skip_start = true;
                            }

                            let play_icon = if workspace.is_playing {
                                Icon::Pause
                            } else {
                                Icon::Play
                            };
                            let (play_rect, play_resp) =
                                ui.allocate_exact_size(Vec2::splat(30.0), egui::Sense::click());
                            let play_bg = if play_resp.hovered() {
                                theme::PRIMARY.gamma_multiply(1.12)
                            } else {
                                theme::PRIMARY
                            };
                            ui.painter()
                                .circle_filled(play_rect.center(), 15.0, play_bg);
                            let icon_rect =
                                egui::Rect::from_center_size(play_rect.center(), Vec2::splat(15.0));
                            play_icon
                                .image(15.0, theme::PRIMARY_FOREGROUND)
                                .paint_at(ui, icon_rect);
                            if play_resp
                                .on_hover_text(if workspace.is_playing {
                                    "Jeda (Space)"
                                } else {
                                    "Putar (Space)"
                                })
                                .clicked()
                            {
                                actions.toggle_play = true;
                            }

                            if icon_button(ui, Icon::SkipForward, false, "Ke akhir").clicked() {
                                actions.skip_end = true;
                            }
                            if icon_button(ui, Icon::Repeat, workspace.is_looping, "Ulangi (Loop)")
                                .clicked()
                            {
                                actions.toggle_loop = true;
                            }

                            if !is_mobile {
                                ui.separator();

                                let zoom_btn = |ui: &mut egui::Ui, lbl: &str, tip: &str| -> bool {
                                    ui.add(
                                        egui::Button::new(
                                            RichText::new(lbl).size(11.0).color(theme::FOREGROUND),
                                        )
                                        .fill(theme::CARD)
                                        .stroke(Stroke::new(1.0, theme::BORDER))
                                        .corner_radius(CornerRadius::same(6))
                                        .min_size(Vec2::new(22.0, 22.0)),
                                    )
                                    .on_hover_text(tip)
                                    .clicked()
                                };

                                if zoom_btn(ui, "−", "Perkecil canvas") {
                                    ui_state.preview_zoom =
                                        (ui_state.preview_zoom - 0.15).max(0.25);
                                }
                                let zoom_pct = (ui_state.preview_zoom * 100.0).round() as u32;
                                if zoom_btn(
                                    ui,
                                    &format!("{}%", zoom_pct),
                                    "Klik untuk reset Fit (100%)",
                                ) {
                                    ui_state.preview_zoom = 1.0;
                                }
                                if zoom_btn(ui, "+", "Perbesar canvas") {
                                    ui_state.preview_zoom = (ui_state.preview_zoom + 0.15).min(2.5);
                                }
                            }

                            ui.separator();

                            let fs_icon = if ui_state.preview_fullscreen {
                                Icon::Minimize
                            } else {
                                Icon::Scan
                            };
                            if icon_button(
                                ui,
                                fs_icon,
                                ui_state.preview_fullscreen,
                                if ui_state.preview_fullscreen {
                                    "Kecilkan layar (Esc)"
                                } else {
                                    "Layar penuh preview"
                                },
                            )
                            .clicked()
                            {
                                ui_state.preview_fullscreen = !ui_state.preview_fullscreen;
                            }
                        });
                    });
            });
        });
}

fn format_timecode(secs: f64) -> String {
    let s = secs.max(0.0);
    let mins = (s / 60.0).floor() as u32;
    let rem = s - (mins as f64 * 60.0);
    format!("{:02}:{:05.2}", mins, rem)
}

fn resolve_clip_color_rgb(
    el: &LoadedElement,
    param_values: &HashMap<String, serde_json::Value>,
) -> [u8; 3] {
    let hex = param_values
        .get("color")
        .and_then(|v| v.as_str())
        .or_else(|| {
            el.manifest.params.iter().find_map(|p| {
                if p.key == "color" {
                    if let rona_core::element::ElementParamKind::Color { default_hex } = &p.kind {
                        Some(default_hex.as_str())
                    } else {
                        None
                    }
                } else {
                    None
                }
            })
        })
        .unwrap_or("#ffffff");
    let s = hex.trim().trim_start_matches('#');
    if s.len() >= 6 {
        let r = u8::from_str_radix(&s[0..2], 16).unwrap_or(255);
        let g = u8::from_str_radix(&s[2..4], 16).unwrap_or(255);
        let b = u8::from_str_radix(&s[4..6], 16).unwrap_or(255);
        [r, g, b]
    } else {
        [255, 255, 255]
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_element_overlay(
    ui: &egui::Ui,
    painter: &egui::Painter,
    canvas_rect: egui::Rect,
    el: &LoadedElement,
    local_t: f64,
    clip_duration: f64,
    clip_scale: f32,
    clip_pos_x: f32,
    clip_pos_y: f32,
    clip_opacity: f32,
    color_rgb: [u8; 3],
) -> egui::Rect {
    let cw = el.definition.canvas.width.max(1) as f32;
    let ch = el.definition.canvas.height.max(1) as f32;

    let root_tf = eval_keyframes(&el.definition.keyframes, local_t, clip_duration);
    let placement = &el.definition.placement;
    let width_ratio = placement.width_ratio.unwrap_or(0.4);

    let target_w = (canvas_rect.width() * width_ratio * root_tf.scale_x * clip_scale).max(4.0);
    let target_h = target_w * (ch / cw) * (root_tf.scale_y / root_tf.scale_x.max(0.001));
    let px_per_unit = target_w / cw;

    let center = egui::pos2(
        canvas_rect.left()
            + canvas_rect.width() * placement.x_ratio
            + clip_pos_x * (canvas_rect.width() / 1080.0)
            + root_tf.x * px_per_unit,
        canvas_rect.top()
            + canvas_rect.height() * placement.y_ratio
            + clip_pos_y * (canvas_rect.height() / 1920.0)
            + root_tf.y * px_per_unit,
    );
    let base_rect = egui::Rect::from_center_size(center, Vec2::new(target_w, target_h));

    for layer in &el.definition.layers {
        if !layer.visible {
            continue;
        }
        let layer_tf = eval_layer_keyframes(layer, local_t, clip_duration);
        let alpha = (root_tf.opacity * layer_tf.opacity * placement.opacity * clip_opacity)
            .clamp(0.0, 1.0);
        if alpha <= 0.01 {
            continue;
        }

        let u0 = layer_tf.clip_left.clamp(0.0, 1.0);
        let u1 = layer_tf.clip_right.clamp(u0, 1.0);
        let v0 = layer_tf.clip_top.clamp(0.0, 1.0);
        let v1 = layer_tf.clip_bottom.clamp(v0, 1.0);
        if u1 - u0 <= 0.002 || v1 - v0 <= 0.002 {
            continue;
        }

        let draw_rect = egui::Rect::from_min_size(
            egui::pos2(
                base_rect.min.x + u0 * target_w + layer_tf.x * px_per_unit,
                base_rect.min.y + v0 * target_h + layer_tf.y * px_per_unit,
            ),
            Vec2::new(
                (u1 - u0) * target_w * layer_tf.scale_x,
                (v1 - v0) * target_h * layer_tf.scale_y,
            ),
        );
        let uv = egui::Rect::from_min_max(egui::pos2(u0, v0), egui::pos2(u1, v1));
        let tint = Color32::from_rgba_unmultiplied(
            color_rgb[0],
            color_rgb[1],
            color_rgb[2],
            (alpha * 255.0).round() as u8,
        );
        let rot_rad = (root_tf.rotation_deg + layer_tf.rotation_deg).to_radians();

        for (idx, node) in layer.nodes.iter().enumerate() {
            if let SceneNode::Path { d, scale, .. } = node {
                let key = format!("elem_tex_{}_{}_{}", el.manifest.id, layer.id, idx);
                let tex_id = get_or_rasterize_svg_tex(ui.ctx(), &key, d, cw, ch, *scale);
                if let Some(tid) = tex_id {
                    paint_rotated_uv_quad(painter, tid, draw_rect, uv, tint, rot_rad);
                }
            }
        }
    }

    base_rect
}

fn get_or_rasterize_svg_tex(
    ctx: &egui::Context,
    key: &str,
    d: &str,
    cw: f32,
    ch: f32,
    node_scale: f32,
) -> Option<egui::TextureId> {
    let existing = ctx.data(|data| {
        data.get_temp::<SvgTexCache>(egui::Id::new("reel_svg_tex_cache"))
            .and_then(|c| c.textures.get(key).map(|t| t.id()))
    });
    if existing.is_some() {
        return existing;
    }

    let vb_w = cw / node_scale.max(0.01);
    let vb_h = ch / node_scale.max(0.01);
    let px_w = 1024_u32;
    let px_h = ((px_w as f32 * (vb_h / vb_w.max(0.01))).round() as u32).max(1);
    let rgba = rasterize_svg_path_rgba(d, vb_w, vb_h, px_w, px_h)?;
    let img = egui::ColorImage::from_rgba_unmultiplied([px_w as usize, px_h as usize], &rgba);
    let handle = ctx.load_texture(key, img, egui::TextureOptions::LINEAR);
    let tid = handle.id();
    ctx.data_mut(|data| {
        let cache = data.get_temp_mut_or_default::<SvgTexCache>(egui::Id::new("reel_svg_tex_cache"));
        cache.textures.insert(key.to_string(), handle);
    });
    Some(tid)
}

fn paint_rotated_uv_quad(
    painter: &egui::Painter,
    tex_id: egui::TextureId,
    rect: egui::Rect,
    uv: egui::Rect,
    tint: Color32,
    rot_rad: f32,
) {
    if rot_rad.abs() <= 1e-4 {
        painter.image(tex_id, rect, uv, tint);
        return;
    }
    let c = rect.center();
    let (sin_r, cos_r) = rot_rad.sin_cos();
    let rot_pt = |p: Pos2| -> Pos2 {
        let dx = p.x - c.x;
        let dy = p.y - c.y;
        Pos2::new(c.x + dx * cos_r - dy * sin_r, c.y + dx * sin_r + dy * cos_r)
    };
    let mut mesh = Mesh::with_texture(tex_id);
    let push_v = |m: &mut Mesh, pos: Pos2, uv_pos: Pos2| {
        m.vertices.push(egui::epaint::Vertex {
            pos,
            uv: uv_pos,
            color: tint,
        });
    };
    push_v(&mut mesh, rot_pt(rect.left_top()), uv.left_top());
    push_v(&mut mesh, rot_pt(rect.right_top()), uv.right_top());
    push_v(&mut mesh, rot_pt(rect.right_bottom()), uv.right_bottom());
    push_v(&mut mesh, rot_pt(rect.left_bottom()), uv.left_bottom());
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(0, 2, 3);
    painter.add(egui::Shape::mesh(mesh));
}

fn handle_live_canvas_controller(
    ui: &mut egui::Ui,
    painter: &egui::Painter,
    canvas_rect: egui::Rect,
    workspace: &ReelWorkspace,
    interactables: &[(usize, usize, uuid::Uuid, egui::Rect, f32, f32, f32)],
    actions: &mut ReelActions,
) {
    let drag_id = egui::Id::new("reel_canvas_live_ctrl");
    let mut drag_state = ui
        .ctx()
        .data(|d| d.get_temp::<CanvasDragState>(drag_id))
        .unwrap_or_default();

    let selected = workspace.selected_clip_id.and_then(|sid| {
        interactables
            .iter()
            .find(|(_, _, id, _, _, _, _)| *id == sid)
            .copied()
    });

    let resp = ui.interact(canvas_rect, drag_id, egui::Sense::click_and_drag());
    let hover_pos = resp.hover_pos();
    let px_to_1080 = 1080.0 / canvas_rect.width().max(1.0);
    let py_to_1920 = 1920.0 / canvas_rect.height().max(1.0);

    // Gambar seleksi modern (hairline kontras + circular pill handles + hover feedback)
    if let Some((_t_idx, _c_idx, _cid, bbox, scale, pos_x, pos_y)) = selected {
        let vis_box = bbox.intersect(canvas_rect.shrink(1.0));
        if vis_box.width() > 2.0 && vis_box.height() > 2.0 {
            painter.rect_stroke(
                vis_box.expand(0.5),
                CornerRadius::same(2),
                Stroke::new(1.5, Color32::from_black_alpha(140)),
                egui::StrokeKind::Outside,
            );
            painter.rect_stroke(
                vis_box,
                CornerRadius::same(2),
                Stroke::new(1.0, theme::REEL_INK.gamma_multiply(0.95)),
                egui::StrokeKind::Outside,
            );

            let corners = [
                (vis_box.left_top(), egui::CursorIcon::ResizeNwSe),
                (vis_box.right_top(), egui::CursorIcon::ResizeNeSw),
                (vis_box.right_bottom(), egui::CursorIcon::ResizeNwSe),
                (vis_box.left_bottom(), egui::CursorIcon::ResizeNeSw),
            ];
            let mut hovered_corner_cursor = None;
            for (corner, cursor) in corners {
                let is_hot = hover_pos.is_some_and(|p| p.distance(corner) <= 9.0);
                if is_hot {
                    hovered_corner_cursor = Some(cursor);
                }
                let r = if is_hot || (drag_state.active_clip.is_some() && drag_state.is_resize) {
                    5.0
                } else {
                    4.0
                };
                painter.circle(
                    corner,
                    r + 1.0,
                    Color32::from_black_alpha(110),
                    Stroke::NONE,
                );
                painter.circle(
                    corner,
                    r,
                    if is_hot { theme::REEL_INK } else { Color32::WHITE },
                    Stroke::new(1.2, theme::REEL_INK),
                );
            }

            if let Some(cursor) = hovered_corner_cursor {
                ui.ctx().set_cursor_icon(cursor);
            } else if drag_state.active_clip.is_some() {
                ui.ctx().set_cursor_icon(if drag_state.is_resize {
                    egui::CursorIcon::ResizeNwSe
                } else {
                    egui::CursorIcon::Grabbing
                });
            } else if hover_pos.is_some_and(|p| vis_box.contains(p)) {
                ui.ctx().set_cursor_icon(egui::CursorIcon::Grab);
            }

            if drag_state.active_clip.is_some() {
                if !drag_state.is_resize && pos_x.abs() < 12.0 {
                    painter.line_segment(
                        [
                            Pos2::new(canvas_rect.center().x, canvas_rect.top()),
                            Pos2::new(canvas_rect.center().x, canvas_rect.bottom()),
                        ],
                        Stroke::new(1.0, theme::REEL_INK.gamma_multiply(0.75)),
                    );
                }
                let hud_text = if drag_state.is_resize {
                    format!("{:.0}%", scale * 100.0)
                } else {
                    format!("X {:.0}  Y {:.0}", pos_x, pos_y)
                };
                let hud_pos = Pos2::new(
                    vis_box.center().x,
                    (vis_box.bottom() + 14.0).min(canvas_rect.bottom() - 12.0),
                );
                let hud_rect = egui::Rect::from_center_size(hud_pos, Vec2::new(82.0, 18.0));
                painter.rect_filled(
                    hud_rect,
                    CornerRadius::same(9),
                    Color32::from_rgba_unmultiplied(15, 15, 22, 215),
                );
                painter.text(
                    hud_pos,
                    egui::Align2::CENTER_CENTER,
                    hud_text,
                    egui::FontId::monospace(10.0),
                    Color32::WHITE,
                );
            }
        }
    }

    if resp.drag_started() {
        if let Some(pos) = resp.interact_pointer_pos() {
            let mut hit_resize = false;
            if let Some((t_idx, _c_idx, cid, bbox, s, px, py)) = selected {
                let vis_box = bbox.intersect(canvas_rect.shrink(1.0));
                let near_corner = [
                    vis_box.left_top(),
                    vis_box.right_top(),
                    vis_box.right_bottom(),
                    vis_box.left_bottom(),
                ]
                .iter()
                .any(|c| c.distance(pos) <= 10.0);
                if near_corner {
                    drag_state = CanvasDragState {
                        active_clip: Some((t_idx, cid)),
                        is_resize: true,
                        start_scale: s,
                        start_pos_x: px,
                        start_pos_y: py,
                        anchor_center: bbox.center(),
                        start_dist: pos.distance(bbox.center()).max(8.0),
                    };
                    hit_resize = true;
                }
            }
            if !hit_resize {
                if let Some(&(t_idx, c_idx, cid, bbox, s, px, py)) = interactables
                    .iter()
                    .rev()
                    .find(|(_, _, _, b, _, _, _)| b.expand(6.0).contains(pos))
                {
                    actions.select_clip = Some((t_idx, c_idx, cid));
                    drag_state = CanvasDragState {
                        active_clip: Some((t_idx, cid)),
                        is_resize: false,
                        start_scale: s,
                        start_pos_x: px,
                        start_pos_y: py,
                        anchor_center: bbox.center(),
                        start_dist: 1.0,
                    };
                }
            }
        }
    } else if resp.clicked() {
        if let Some(pos) = resp.interact_pointer_pos() {
            if let Some(&(t_idx, c_idx, cid, _, _, _, _)) = interactables
                .iter()
                .rev()
                .find(|(_, _, _, b, _, _, _)| b.expand(6.0).contains(pos))
            {
                actions.select_clip = Some((t_idx, c_idx, cid));
            } else {
                actions.deselect_clip = true;
            }
        }
    }

    if resp.dragged() {
        if let Some((t_idx, cid)) = drag_state.active_clip {
            if drag_state.is_resize {
                if let Some(pos) = resp.interact_pointer_pos() {
                    let cur_dist = pos.distance(drag_state.anchor_center).max(4.0);
                    let new_scale =
                        (drag_state.start_scale * (cur_dist / drag_state.start_dist)).clamp(0.1, 5.0);
                    actions.transform_clip = Some((
                        t_idx,
                        cid,
                        new_scale,
                        drag_state.start_pos_x,
                        drag_state.start_pos_y,
                    ));
                }
            } else if let (Some(origin), Some(cur)) = (
                ui.input(|i| i.pointer.press_origin()),
                resp.interact_pointer_pos(),
            ) {
                let delta = cur - origin;
                let mut nx = drag_state.start_pos_x + delta.x * px_to_1080;
                let ny = drag_state.start_pos_y + delta.y * py_to_1920;
                if nx.abs() < 12.0 {
                    nx = 0.0;
                }
                actions.transform_clip = Some((t_idx, cid, drag_state.start_scale, nx, ny));
            }
        }
    }

    if resp.drag_stopped() {
        drag_state.active_clip = None;
    }

    ui.ctx()
        .data_mut(|d| d.insert_temp(drag_id, drag_state));
}
