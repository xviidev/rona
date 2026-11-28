use crate::components::button::{icon_button, symbol_button, ButtonSize, IconButtonSize};
use crate::components::gizmo::draw_selection_gizmo;
use crate::components::icons::Icon;
use crate::state::{ReelActions, ReelUiState};
use crate::theme;
use egui::{Color32, CornerRadius, Mesh, Pos2, RichText, Stroke, Vec2};
use rona_core::{eval_animation, EvalTransform, ParamKind, RonaBody, RonaPackage};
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
    is_rotate: bool,
    start_scale: f32,
    start_pos_x: f32,
    start_pos_y: f32,
    start_rot: f32,
    start_angle: f32,
    anchor_center: Pos2,
    start_dist: f32,
}

pub fn show(
    ui: &mut egui::Ui,
    is_mobile: bool,
    ui_state: &mut ReelUiState,
    workspace: &ReelWorkspace,
    preview_texture: Option<&egui::TextureHandle>,
    preview_prev_texture: Option<&egui::TextureHandle>,
    actions: &mut ReelActions,
) {
    let avail = ui.available_size();
    let (viewport_rect, _) = ui.allocate_exact_size(avail, egui::Sense::hover());

    // Fit 9:16 terhadap seluruh workspace monitor tanpa padding paksa
    let fit_h = (viewport_rect.height() - 24.0).max(160.0);
    let fit_w = (fit_h * (9.0 / 16.0)).min((viewport_rect.width() - 16.0).max(90.0));
    let fit_h = fit_w * (16.0 / 9.0);

    // Zoom cubitan layar (Android/touch) atau scroll mouse langsung di area kerja kanvas,
    // serta geser dua jari di touchscreen.
    let mut zoom_req: Option<(f32, Pos2)> = None;
    if let Some(mt) = ui.input(|i| i.multi_touch()) {
        if viewport_rect.contains(mt.center_pos) {
            if mt.translation_delta.length_sq() > 0.01 && ui_state.preview_zoom > 1.0 {
                ui_state.preview_pan += mt.translation_delta;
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
        let old_zoom = ui_state.preview_zoom.clamp(0.25, 5.0);
        let new_zoom = (old_zoom * factor).clamp(0.25, 5.0);
        if (new_zoom - old_zoom).abs() > 0.001 {
            let ratio = new_zoom / old_zoom;
            let offset = anchor - viewport_rect.center();
            ui_state.preview_pan = offset - (offset - ui_state.preview_pan) * ratio;
            ui_state.preview_zoom = new_zoom;
        }
    }

    // Geser area kerja saat mouse klik kiri ditahan di luar kanvas (atau drag tengah)
    let pan_resp = ui.interact(
        viewport_rect,
        ui.id().with("preview_viewport_pan"),
        egui::Sense::drag(),
    );
    if pan_resp.dragged() {
        ui_state.preview_pan += pan_resp.drag_delta();
        ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
    } else if ui.rect_contains_pointer(viewport_rect)
        && ui.input(|i| i.pointer.middle_down())
        && ui_state.preview_zoom > 1.0
    {
        ui_state.preview_pan += ui.input(|i| i.pointer.delta());
        ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
    } else if pan_resp.hovered() && ui_state.preview_zoom > 1.0 {
        ui.ctx().set_cursor_icon(egui::CursorIcon::Grab);
    }

    let zoom = ui_state.preview_zoom.clamp(0.25, 5.0);
    let frame_w = (fit_w * zoom).max(90.0);
    let frame_h = (fit_h * zoom).max(160.0);

    if zoom <= 1.0 {
        ui_state.preview_pan = Vec2::ZERO;
    } else {
        let max_x = (frame_w - viewport_rect.width()).max(0.0) * 0.5 + viewport_rect.width() * 0.25;
        let max_y =
            (frame_h - viewport_rect.height()).max(0.0) * 0.5 + viewport_rect.height() * 0.25;
        ui_state.preview_pan.x = ui_state.preview_pan.x.clamp(-max_x, max_x);
        ui_state.preview_pan.y = ui_state.preview_pan.y.clamp(-max_y, max_y);
    }

    // Canvas rect mengisi penuh hingga tepi viewport saat di-zoom
    let full_canvas_rect = egui::Rect::from_center_size(
        viewport_rect.center() + ui_state.preview_pan,
        Vec2::new(frame_w, frame_h),
    );
    let rect = full_canvas_rect.intersect(viewport_rect);

    let painter = ui.painter_at(rect);
    painter.rect(
        full_canvas_rect,
        CornerRadius::same(4),
        Color32::BLACK,
        Stroke::new(1.0, Color32::from_rgb(0x27, 0x27, 0x33)),
        egui::StrokeKind::Inside,
    );

        let active_video_clip = workspace
            .track(1)
            .and_then(|t| {
                t.children
                    .iter()
                    .enumerate()
                    .find(|(_, c)| rona_reel::clip_contains_time(c, workspace.current_time))
            });

        let has_overlays = workspace.track(0).is_some_and(|t| {
            t.children
                .iter()
                .any(|c| rona_reel::clip_contains_time(c, workspace.current_time))
        });

        let active_tr = rona_reel::active_transition_at(workspace, workspace.current_time);
        let mut video_box: Option<(usize, uuid::Uuid, egui::Rect, f32, f32, f32)> = None;
        if let Some(tex) = preview_texture {
            let inner = full_canvas_rect.shrink(1.0);
            let (v_sx, v_sy, v_px, v_py, v_rot_deg, v_opacity, v_info) =
                if let Some((c_idx, vclip)) = active_video_clip {
                    let tf = rona_reel::eval_clip_anim(vclip, workspace.current_time);
                    (
                        tf.scale_x,
                        tf.scale_y,
                        tf.x,
                        tf.y,
                        tf.rotation_deg,
                        tf.opacity,
                        Some((c_idx, vclip.id)),
                    )
                } else {
                    (1.0, 1.0, 0.0, 0.0, 0.0, 1.0, None)
                };
            let mut tr_scale = 1.0_f32;
            let mut tr_dx = 0.0_f32;
            let mut tr_alpha = 1.0_f32;
            let mut tr_uv = egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0));
            let mut tr_clip_rect = inner;
            let mut dip_white_alpha = 0.0_f32;

            let mut out_scale = 1.0_f32;
            let mut out_dx = 0.0_f32;
            let mut out_alpha = 1.0_f32;
            let has_prev = preview_prev_texture.is_some();

            if let Some((kind, p, dir_deg)) = active_tr {
                use rona_core::TransitionKind;
                let tri = 1.0 - (p * 2.0 - 1.0).abs();
                match kind {
                    TransitionKind::Crossfade | TransitionKind::Blur => {
                        tr_alpha = p;
                        out_alpha = 1.0;
                    }
                    TransitionKind::DipToBlack => {
                        if has_prev {
                            if p < 0.5 {
                                out_alpha = 1.0 - p * 2.0;
                                tr_alpha = 0.0;
                            } else {
                                out_alpha = 0.0;
                                tr_alpha = (p - 0.5) * 2.0;
                            }
                        } else {
                            tr_alpha = 1.0 - tri;
                        }
                    }
                    TransitionKind::DipToWhite => {
                        if has_prev {
                            if p < 0.5 {
                                out_alpha = 1.0 - p * 2.0;
                                tr_alpha = 0.0;
                            } else {
                                out_alpha = 0.0;
                                tr_alpha = (p - 0.5) * 2.0;
                            }
                        } else {
                            tr_alpha = 1.0 - tri;
                        }
                        dip_white_alpha = tri;
                    }
                    TransitionKind::Wipe => {
                        let frac = p.clamp(0.01, 1.0);
                        if dir_deg > 90.0 && dir_deg < 270.0 {
                            tr_uv.min.x = 1.0 - frac;
                            tr_clip_rect.min.x = inner.max.x - inner.width() * frac;
                        } else {
                            tr_uv.max.x = frac;
                            tr_clip_rect.max.x = inner.min.x + inner.width() * frac;
                        }
                    }
                    TransitionKind::Slide => {
                        let sign = if dir_deg > 90.0 && dir_deg < 270.0 { 1.0 } else { -1.0 };
                        tr_dx = inner.width() * (1.0 - p) * sign;
                    }
                    TransitionKind::Push => {
                        let sign = if dir_deg > 90.0 && dir_deg < 270.0 { 1.0 } else { -1.0 };
                        tr_dx = inner.width() * (1.0 - p) * sign;
                        out_dx = -inner.width() * p * sign;
                    }
                    TransitionKind::ZoomIn => {
                        tr_scale = 0.65 + 0.35 * p;
                        tr_alpha = p;
                        out_scale = 1.0 + 0.35 * p;
                        out_alpha = 1.0 - p;
                    }
                    TransitionKind::ZoomOut => {
                        tr_scale = 1.35 - 0.35 * p;
                        tr_alpha = p;
                        out_scale = 1.0 - 0.35 * p;
                        out_alpha = 1.0 - p;
                    }
                    TransitionKind::Glitch => {
                        tr_dx = ((p * 28.0).sin() * 18.0) * (1.0 - p);
                        out_alpha = 1.0 - p;
                        tr_alpha = p;
                    }
                    TransitionKind::CustomWgsl => {}
                }
            }

            // Gambar klip sebelumnya (A) terlebih dahulu saat berada di dalam transisi
            if let Some(prev_tex) = preview_prev_texture {
                if active_tr.is_some() && out_alpha > 0.005 {
                    let aw = inner.width() * v_sx * out_scale;
                    let ah = inner.height() * v_sy * out_scale;
                    let acenter = inner.center()
                        + egui::vec2(
                            v_px * (full_canvas_rect.width() / 1080.0) + out_dx,
                            v_py * (full_canvas_rect.height() / 1920.0),
                        );
                    let arect = egui::Rect::from_center_size(acenter, Vec2::new(aw, ah));
                    let a_uv = egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0));
                    let a_tint = Color32::from_white_alpha(
                        (v_opacity * out_alpha).clamp(0.0, 1.0).mul_add(255.0, 0.0).round() as u8,
                    );
                    let ap = painter.with_clip_rect(inner);
                    paint_rotated_uv_quad(&ap, prev_tex.id(), arect, a_uv, a_tint, v_rot_deg.to_radians(), arect.center());
                }
            }

            let vw = inner.width() * v_sx * tr_scale;
            let vh = inner.height() * v_sy * tr_scale;
            let vcenter = inner.center()
                + egui::vec2(
                    v_px * (full_canvas_rect.width() / 1080.0) + tr_dx,
                    v_py * (full_canvas_rect.height() / 1920.0),
                );
            let vrect = egui::Rect::from_center_size(vcenter, Vec2::new(vw, vh));
            let vp = painter.with_clip_rect(inner.intersect(tr_clip_rect));
            let v_tint = Color32::from_white_alpha(
                (v_opacity * tr_alpha).clamp(0.0, 1.0).mul_add(255.0, 0.0).round() as u8,
            );
            if tr_alpha > 0.005 {
                paint_rotated_uv_quad(&vp, tex.id(), vrect, tr_uv, v_tint, v_rot_deg.to_radians(), vrect.center());
            }
            if dip_white_alpha > 0.01 {
                painter.rect_filled(
                    inner,
                    CornerRadius::ZERO,
                    Color32::from_white_alpha((dip_white_alpha * 255.0).round() as u8),
                );
            }
            if let Some((_, vid)) = v_info {
                video_box = Some((1, vid, vrect, v_sx, v_px, v_py));
            }
        } else if !has_overlays {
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

        // Render overlay elemen `.rnf` dan klip Teks aktif pada Track 0 + kumpulkan bounding box untuk live controller
        if let Some(overlay_track) = workspace.track(0) {
            let t = workspace.current_time;
            for (c_idx, clip) in overlay_track.children.iter().enumerate() {
                if !rona_reel::clip_contains_time(clip, t) {
                    continue;
                }
                if matches!(clip.body, RonaBody::Text { .. }) {
                    let mut body = clip.body.clone();
                    if let Some([r, g, b]) = rona_reel::eval_clip_color(clip, t) {
                        if let RonaBody::Text { ref mut fill, .. } = body {
                            *fill = rona_core::Bindable::Static(
                                rona_core::Paint::Solid(format!(
                                    "#{:02x}{:02x}{:02x}",
                                    r, g, b
                                )),
                            );
                        }
                    }
                    let tf = rona_reel::eval_clip_anim(clip, t);
                    let bbox = draw_text_overlay(
                        &painter,
                        full_canvas_rect,
                        &body,
                        &tf,
                    );
                    if bbox != egui::Rect::NOTHING {
                        interactables.push((0, c_idx, clip.id, bbox, tf.scale_x, tf.x, tf.y));
                    }
                } else if let Some(el_id) = rona_reel::clip_asset_id(clip) {
                    if let Some(el) = ui_state.elements.iter().find(|e| e.manifest.id == el_id) {
                        let dur = rona_reel::clip_duration(clip);
                        let local_t = (t - clip.timing.start).max(0.0);
                        let c_tf = rona_reel::eval_clip_anim(clip, t);
                        let pv = rona_reel::clip_param_values(clip);
                        let color_rgb = rona_reel::eval_clip_color(clip, t)
                            .unwrap_or_else(|| resolve_clip_color_rgb(el, &pv));
                        let bbox = draw_element_overlay(
                            ui,
                            &painter,
                            full_canvas_rect,
                            el,
                            local_t,
                            dur,
                            c_tf.scale_x,
                            c_tf.x,
                            c_tf.y,
                            c_tf.rotation_deg,
                            c_tf.opacity,
                            color_rgb,
                        );
                        interactables.push((
                            0,
                            c_idx,
                            clip.id,
                            bbox,
                            c_tf.scale_x,
                            c_tf.x,
                            c_tf.y,
                        ));
                    }
                }
            }
        }

        // Live controller: seleksi + geser + resize dari sudut langsung di canvas (pakai painter viewport agar tetap tampil di luar kanvas)
        let gizmo_painter = ui.painter_at(viewport_rect);
        handle_live_canvas_controller(ui, &gizmo_painter, full_canvas_rect, workspace, &interactables, actions);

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
                                    format_timecode(workspace.duration())
                                ))
                                .monospace()
                                .size(11.5)
                                .color(theme::MUTED_FOREGROUND),
                            );

                            ui.separator();

                            if icon_button(ui, Icon::SkipBack, false, IconButtonSize::Medium, "Ke awal").clicked() {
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

                            if icon_button(ui, Icon::SkipForward, false, IconButtonSize::Medium, "Ke akhir").clicked() {
                                actions.skip_end = true;
                            }
                            if icon_button(ui, Icon::Repeat, workspace.is_looping, IconButtonSize::Medium, "Ulangi (Loop)")
                                .clicked()
                            {
                                actions.toggle_loop = true;
                            }

                            if !is_mobile {
                                ui.separator();

                                if symbol_button(ui, "−", false, ButtonSize::Small, "Perkecil canvas")
                                    .clicked()
                                {
                                    ui_state.preview_zoom =
                                        (ui_state.preview_zoom - 0.15).max(0.25);
                                }
                                let zoom_pct = (ui_state.preview_zoom * 100.0).round() as u32;
                                if ui
                                    .add(
                                        egui::Button::new(
                                            RichText::new(format!("{}%", zoom_pct))
                                                .size(11.0)
                                                .color(theme::FOREGROUND),
                                        )
                                        .fill(theme::CARD)
                                        .stroke(Stroke::NONE)
                                        .corner_radius(CornerRadius::same(theme::RADIUS_MD))
                                        .min_size(Vec2::new(38.0, 24.0)),
                                    )
                                    .on_hover_text("Klik untuk reset Fit (100%)")
                                    .clicked()
                                {
                                    ui_state.preview_zoom = 1.0;
                                    ui_state.preview_pan = Vec2::ZERO;
                                }
                                if symbol_button(ui, "+", false, ButtonSize::Small, "Perbesar canvas")
                                    .clicked()
                                {
                                    ui_state.preview_zoom = (ui_state.preview_zoom + 0.15).min(5.0);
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
                                IconButtonSize::Medium,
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

fn parse_hex_color_with_alpha(hex: &str, alpha: f32) -> Color32 {
    let s = hex.trim().trim_start_matches('#');
    let a = (alpha.clamp(0.0, 1.0) * 255.0).round() as u8;
    if s.len() >= 6 {
        let r = u8::from_str_radix(&s[0..2], 16).unwrap_or(255);
        let g = u8::from_str_radix(&s[2..4], 16).unwrap_or(255);
        let b = u8::from_str_radix(&s[4..6], 16).unwrap_or(255);
        Color32::from_rgba_unmultiplied(r, g, b, a)
    } else {
        Color32::from_white_alpha(a)
    }
}

#[allow(clippy::too_many_arguments)]
fn make_text_galley(
    painter: &egui::Painter,
    text: &str,
    font_family: &str,
    font_weight: u16,
    italic: bool,
    align: rona_core::TextAlign,
    font_px: f32,
    max_width: f32,
    extra_spacing: f32,
    line_h: Option<f32>,
    color: Color32,
) -> std::sync::Arc<egui::Galley> {
    let is_bold = font_weight >= 600;
    let font_id = egui::FontId::new(
        font_px,
        theme::resolve_text_font_family(painter.ctx(), font_family, is_bold),
    );
    let mut job = egui::text::LayoutJob::default();
    job.wrap.max_width = max_width;
    job.halign = match align {
        rona_core::TextAlign::Left | rona_core::TextAlign::Justify => egui::Align::LEFT,
        rona_core::TextAlign::Center => egui::Align::Center,
        rona_core::TextAlign::Right => egui::Align::RIGHT,
    };
    let format = egui::text::TextFormat {
        font_id,
        extra_letter_spacing: extra_spacing,
        line_height: line_h,
        color,
        italics: italic,
        ..Default::default()
    };
    job.append(text, 0.0, format);
    painter.layout_job(job)
}

#[allow(clippy::too_many_arguments)]
fn draw_text_overlay(
    painter: &egui::Painter,
    canvas_rect: egui::Rect,
    body: &rona_core::RonaBody,
    tf: &EvalTransform,
) -> egui::Rect {
    let clip_scale = tf.scale_x;
    let clip_pos_x = tf.x;
    let clip_pos_y = tf.y;
    let clip_opacity = tf.opacity;
    let rot_rad = tf.rotation_deg.to_radians();

    let rona_core::RonaBody::Text {
        text,
        font_family,
        font_size,
        font_weight,
        italic,
        letter_spacing,
        line_height,
        align,
        fill,
        stroke,
        background,
        shadow,
        ..
    } = body
    else {
        return egui::Rect::NOTHING;
    };
    let full_text = text.fallback();
    if full_text.is_empty() {
        return egui::Rect::NOTHING;
    }
    let sliced: String = if tf.text_reveal < 0.999 {
        let count = full_text.chars().count();
        let visible = ((count as f32) * tf.text_reveal.clamp(0.0, 1.0)).round() as usize;
        full_text.chars().take(visible).collect()
    } else {
        full_text.clone()
    };
    let raw_text = sliced.as_str();
    if raw_text.is_empty() {
        return egui::Rect::NOTHING;
    }

    let px_ratio = canvas_rect.width() / 1080.0;
    let font_px = (tf.font_size.unwrap_or(*font_size) * clip_scale * px_ratio).max(8.0);
    let fg = parse_hex_color_with_alpha(fill.fallback().primary_hex(), clip_opacity);
    let max_width = (canvas_rect.width() * 0.88).max(40.0);
    let extra_spacing = (*letter_spacing + tf.letter_spacing) * px_ratio * clip_scale;
    let line_h = Some(font_px * line_height.clamp(0.7, 2.5));
    let family = font_family.fallback();

    let galley = make_text_galley(
        painter,
        raw_text,
        family,
        *font_weight,
        *italic,
        *align,
        font_px,
        max_width,
        extra_spacing,
        line_h,
        fg,
    );

    let center = egui::pos2(
        canvas_rect.center().x + clip_pos_x * px_ratio,
        canvas_rect.center().y + clip_pos_y * (canvas_rect.height() / 1920.0),
    );
    let (pad_x, pad_y) = if let Some(bg_spec) = background {
        (
            bg_spec.padding_x.max(4.0) * px_ratio * clip_scale,
            bg_spec.padding_y.max(2.0) * px_ratio * clip_scale,
        )
    } else {
        (4.0, 4.0)
    };

    // Posisikan galley sehingga pusat visual galley.rect tepat berada di `center`
    let g_rect = galley.rect;
    let text_pos = egui::pos2(
        match align {
            rona_core::TextAlign::Left | rona_core::TextAlign::Justify => {
                center.x - g_rect.width() * 0.5 - g_rect.min.x
            }
            rona_core::TextAlign::Center => center.x - g_rect.center().x,
            rona_core::TextAlign::Right => {
                center.x + g_rect.width() * 0.5 - g_rect.max.x
            }
        },
        center.y - g_rect.center().y,
    );
    let galley_world_rect = g_rect.translate(text_pos.to_vec2());
    let bbox = galley_world_rect.expand2(Vec2::new(pad_x, pad_y));

    let (sin_r, cos_r) = rot_rad.sin_cos();
    let rot_pt = |p: Pos2| -> Pos2 {
        if rot_rad.abs() <= 1e-4 {
            return p;
        }
        let dx = p.x - center.x;
        let dy = p.y - center.y;
        Pos2::new(center.x + dx * cos_r - dy * sin_r, center.y + dx * sin_r + dy * cos_r)
    };

    if let Some(bg_spec) = background {
        let bg = parse_hex_color_with_alpha(bg_spec.paint.primary_hex(), clip_opacity);
        let r = (bg_spec.corner_radius * px_ratio * clip_scale).max(0.0) as u8;
        let draw_bg_rect = |rect: egui::Rect| {
            if rot_rad.abs() <= 1e-4 {
                painter.rect_filled(rect, CornerRadius::same(r), bg);
            } else {
                let pts = vec![
                    rot_pt(rect.left_top()),
                    rot_pt(rect.right_top()),
                    rot_pt(rect.right_bottom()),
                    rot_pt(rect.left_bottom()),
                ];
                painter.add(egui::Shape::convex_polygon(pts, bg, Stroke::NONE));
            }
        };
        match bg_spec.mode {
            rona_core::TextBackgroundMode::Box => draw_bg_rect(bbox),
            rona_core::TextBackgroundMode::PerLine => {
                for row in &galley.rows {
                    let row_w = row.rect.width().max(font_px * 0.4);
                    let row_cx = text_pos.x + row.rect.center().x;
                    let row_cy = text_pos.y + row.rect.center().y;
                    let line_rect = egui::Rect::from_center_size(
                        Pos2::new(row_cx, row_cy),
                        Vec2::new(row_w + pad_x * 2.0, row.rect.height() + pad_y * 1.4),
                    );
                    draw_bg_rect(line_rect);
                }
            }
        }
    }

    let paint_galley = |pos: Pos2, g: std::sync::Arc<egui::Galley>, col: Color32| {
        let rpos = rot_pt(pos);
        if rot_rad.abs() <= 1e-4 {
            painter.galley(pos, g, col);
        } else {
            painter.add(egui::epaint::TextShape::new(rpos, g, col).with_angle(rot_rad));
        }
    };

    if shadow.is_some() {
        let sh_c = Color32::from_black_alpha((160.0 * clip_opacity.clamp(0.0, 1.0)).round() as u8);
        let sh_off = egui::vec2(2.0 * px_ratio * clip_scale, 2.0 * px_ratio * clip_scale);
        let sh_galley = make_text_galley(
            painter,
            raw_text,
            family,
            *font_weight,
            *italic,
            *align,
            font_px,
            max_width,
            extra_spacing,
            line_h,
            sh_c,
        );
        paint_galley(text_pos + sh_off, sh_galley, sh_c);
    }

    if let Some(sc_spec) = stroke {
        let sc = parse_hex_color_with_alpha(sc_spec.paint.primary_hex(), clip_opacity);
        let sw = (sc_spec.width * px_ratio * clip_scale * 0.45).clamp(0.8, 6.0);
        let sc_galley = make_text_galley(
            painter,
            raw_text,
            family,
            *font_weight,
            *italic,
            *align,
            font_px,
            max_width,
            extra_spacing,
            line_h,
            sc,
        );
        for (ox, oy) in [
            (-sw, 0.0),
            (sw, 0.0),
            (0.0, -sw),
            (0.0, sw),
            (-sw * 0.7, -sw * 0.7),
            (sw * 0.7, -sw * 0.7),
            (-sw * 0.7, sw * 0.7),
            (sw * 0.7, sw * 0.7),
        ] {
            paint_galley(text_pos + egui::vec2(ox, oy), sc_galley.clone(), sc);
        }
    }

    // Simulasi bold ringan di egui bila font_weight >= 600
    if *font_weight >= 600 {
        paint_galley(
            text_pos + egui::vec2((0.6 * px_ratio).max(0.4), 0.0),
            galley.clone(),
            fg,
        );
    }
    paint_galley(text_pos, galley, fg);
    bbox
}

fn resolve_clip_color_rgb(
    el: &RonaPackage,
    param_values: &HashMap<String, serde_json::Value>,
) -> [u8; 3] {
    let hex = param_values
        .get("color")
        .and_then(|v| v.as_str())
        .or_else(|| {
            el.root.params.iter().find_map(|p| {
                if p.key == "color" && p.kind == ParamKind::Color {
                    p.default_value.as_str()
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
    el: &RonaPackage,
    local_t: f64,
    clip_duration: f64,
    clip_scale: f32,
    clip_pos_x: f32,
    clip_pos_y: f32,
    clip_rot_deg: f32,
    clip_opacity: f32,
    color_rgb: [u8; 3],
) -> egui::Rect {
    let cw = el.manifest.canvas.width.max(1) as f32;
    let ch = el.manifest.canvas.height.max(1) as f32;

    let root_tf = eval_animation(&el.root.anim, local_t, clip_duration, &EvalTransform::default());
    let placement = &el.root.placement;
    let width_ratio = placement.width_ratio.unwrap_or(0.4);
    let x_ratio = placement.x_ratio.unwrap_or(0.5);
    let y_ratio = placement.y_ratio.unwrap_or(0.5);

    let target_w = (canvas_rect.width() * width_ratio * root_tf.scale_x * clip_scale).max(4.0);
    let target_h = target_w * (ch / cw) * (root_tf.scale_y / root_tf.scale_x.max(0.001));
    let px_per_unit = target_w / cw;

    let center = egui::pos2(
        canvas_rect.left()
            + canvas_rect.width() * x_ratio
            + clip_pos_x * (canvas_rect.width() / 1080.0)
            + root_tf.x * px_per_unit,
        canvas_rect.top()
            + canvas_rect.height() * y_ratio
            + clip_pos_y * (canvas_rect.height() / 1920.0)
            + root_tf.y * px_per_unit,
    );
    let base_rect = egui::Rect::from_center_size(center, Vec2::new(target_w, target_h));

    for layer in &el.root.children {
        if !layer.timing.visible {
            continue;
        }
        let layer_tf =
            eval_animation(&layer.anim, local_t, clip_duration, &EvalTransform::default());
        let alpha = (root_tf.opacity * layer_tf.opacity * clip_opacity).clamp(0.0, 1.0);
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

        let seg_cx = base_rect.min.x + ((u0 + u1) * 0.5) * target_w + layer_tf.x * px_per_unit;
        let seg_cy = base_rect.min.y + ((v0 + v1) * 0.5) * target_h + layer_tf.y * px_per_unit;
        let seg_w = (u1 - u0) * target_w * layer_tf.scale_x;
        let seg_h = (v1 - v0) * target_h * layer_tf.scale_y;
        let draw_rect = egui::Rect::from_center_size(
            egui::pos2(seg_cx, seg_cy),
            Vec2::new(seg_w, seg_h),
        );
        let uv = egui::Rect::from_min_max(egui::pos2(u0, v0), egui::pos2(u1, v1));
        let tint = Color32::from_rgba_unmultiplied(
            color_rgb[0],
            color_rgb[1],
            color_rgb[2],
            (alpha * 255.0).round() as u8,
        );
        let rot_rad = (clip_rot_deg + root_tf.rotation_deg + layer_tf.rotation_deg).to_radians();

        for (idx, node) in layer.children.iter().enumerate() {
            if let RonaBody::Path { d, .. } = &node.body {
                let key = format!("elem_tex_{}_{}_{}", el.manifest.id, layer.id, idx);
                let tex_id = get_or_rasterize_svg_tex(
                    ui.ctx(),
                    &key,
                    d.fallback(),
                    cw,
                    ch,
                    node.placement.scale_x,
                );
                if let Some(tid) = tex_id {
                    paint_rotated_uv_quad(
                        painter,
                        tid,
                        draw_rect,
                        uv,
                        tint,
                        rot_rad,
                        base_rect.center(),
                    );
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
    pivot: Pos2,
) {
    if rot_rad.abs() <= 1e-4 {
        painter.image(tex_id, rect, uv, tint);
        return;
    }
    let (sin_r, cos_r) = rot_rad.sin_cos();
    let rot_pt = |p: Pos2| -> Pos2 {
        let dx = p.x - pivot.x;
        let dy = p.y - pivot.y;
        Pos2::new(
            pivot.x + dx * cos_r - dy * sin_r,
            pivot.y + dx * sin_r + dy * cos_r,
        )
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

    // Gambar seleksi modern (kotak putih + 4 tombol sudut ala CapCut, tetap tampil di luar kanvas)
    if let Some((t_idx, _c_idx, cid, bbox, scale, pos_x, pos_y)) = selected {
        if bbox.width() > 2.0 && bbox.height() > 2.0 {
            let cur_rot = workspace
                .find_clip(cid)
                .map(|(_, c)| c.placement.rotation_deg)
                .unwrap_or(0.0);
            let gz = draw_selection_gizmo(ui, painter, bbox, cur_rot, ("reel_gizmo", cid));
            if gz.delete_clicked {
                actions.remove_clip = true;
            }
            if gz.duplicate_clicked {
                actions.duplicate_clip = true;
            }
            if gz.rotate_resp.drag_started() {
                if let Some(pos) = gz.rotate_resp.interact_pointer_pos() {
                    let cur_rot = workspace
                        .find_clip(cid)
                        .map(|(_, c)| c.placement.rotation_deg)
                        .unwrap_or(0.0);
                    let ang = (pos.y - bbox.center().y).atan2(pos.x - bbox.center().x);
                    drag_state = CanvasDragState {
                        active_clip: Some((t_idx, cid)),
                        is_resize: false,
                        is_rotate: true,
                        start_scale: scale,
                        start_pos_x: pos_x,
                        start_pos_y: pos_y,
                        start_rot: cur_rot,
                        start_angle: ang,
                        anchor_center: bbox.center(),
                        start_dist: 1.0,
                    };
                }
            }
            if gz.rotate_resp.dragged() && drag_state.is_rotate {
                if let Some(pos) = gz.rotate_resp.interact_pointer_pos() {
                    let ang =
                        (pos.y - drag_state.anchor_center.y).atan2(pos.x - drag_state.anchor_center.x);
                    let delta_deg = (ang - drag_state.start_angle).to_degrees();
                    actions.set_clip_rotation =
                        Some((t_idx, cid, drag_state.start_rot + delta_deg));
                }
            }
            if gz.rotate_resp.drag_stopped() {
                drag_state.active_clip = None;
                drag_state.is_rotate = false;
            }
            if gz.resize_resp.drag_started() {
                if let Some(pos) = gz.resize_resp.interact_pointer_pos() {
                    drag_state = CanvasDragState {
                        active_clip: Some((t_idx, cid)),
                        is_resize: true,
                        is_rotate: false,
                        start_scale: scale,
                        start_pos_x: pos_x,
                        start_pos_y: pos_y,
                        start_rot: 0.0,
                        start_angle: 0.0,
                        anchor_center: bbox.center(),
                        start_dist: pos.distance(bbox.center()).max(8.0),
                    };
                }
            }
            if gz.resize_resp.dragged() && drag_state.is_resize {
                if let Some(pos) = gz.resize_resp.interact_pointer_pos() {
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
            }
            if gz.resize_resp.drag_stopped() {
                drag_state.active_clip = None;
                drag_state.is_resize = false;
            }

            for (edge_resp, horiz) in [
                (&gz.left_resp, true),
                (&gz.right_resp, true),
                (&gz.top_resp, false),
                (&gz.bottom_resp, false),
            ] {
                if edge_resp.drag_started() {
                    if let Some(pos) = edge_resp.interact_pointer_pos() {
                        let d = if horiz {
                            (pos.x - bbox.center().x).abs().max(8.0)
                        } else {
                            (pos.y - bbox.center().y).abs().max(8.0)
                        };
                        drag_state = CanvasDragState {
                            active_clip: Some((t_idx, cid)),
                            is_resize: true,
                            is_rotate: false,
                            start_scale: scale,
                            start_pos_x: pos_x,
                            start_pos_y: pos_y,
                            start_rot: 0.0,
                            start_angle: 0.0,
                            anchor_center: bbox.center(),
                            start_dist: d,
                        };
                    }
                }
                if edge_resp.dragged() && drag_state.is_resize {
                    if let Some(pos) = edge_resp.interact_pointer_pos() {
                        let cur = if horiz {
                            (pos.x - drag_state.anchor_center.x).abs().max(4.0)
                        } else {
                            (pos.y - drag_state.anchor_center.y).abs().max(4.0)
                        };
                        let new_scale =
                            (drag_state.start_scale * (cur / drag_state.start_dist)).clamp(0.1, 5.0);
                        actions.transform_clip = Some((
                            t_idx,
                            cid,
                            new_scale,
                            drag_state.start_pos_x,
                            drag_state.start_pos_y,
                        ));
                    }
                }
                if edge_resp.drag_stopped() {
                    drag_state.active_clip = None;
                    drag_state.is_resize = false;
                }
            }

            if drag_state.active_clip.is_some() {
                ui.ctx().set_cursor_icon(if drag_state.is_resize {
                    egui::CursorIcon::ResizeNwSe
                } else {
                    egui::CursorIcon::Grabbing
                });
            } else if hover_pos.is_some_and(|p| bbox.contains(p)) {
                ui.ctx().set_cursor_icon(egui::CursorIcon::Grab);
            }

            if drag_state.active_clip.is_some() {
                if !drag_state.is_resize && !drag_state.is_rotate {
                    if (bbox.center().x - canvas_rect.center().x).abs() < 2.5 {
                        painter.line_segment(
                            [
                                Pos2::new(canvas_rect.center().x, canvas_rect.top()),
                                Pos2::new(canvas_rect.center().x, canvas_rect.bottom()),
                            ],
                            Stroke::new(1.0, theme::REEL_INK.gamma_multiply(0.8)),
                        );
                    }
                    if (bbox.center().y - canvas_rect.center().y).abs() < 2.5 {
                        painter.line_segment(
                            [
                                Pos2::new(canvas_rect.left(), canvas_rect.center().y),
                                Pos2::new(canvas_rect.right(), canvas_rect.center().y),
                            ],
                            Stroke::new(1.0, theme::REEL_INK.gamma_multiply(0.8)),
                        );
                    }
                }
                let hud_text = if drag_state.is_resize {
                    format!("{:.0}%", scale * 100.0)
                } else if drag_state.is_rotate {
                    let cur_rot = workspace
                        .find_clip(cid)
                        .map(|(_, c)| c.placement.rotation_deg)
                        .unwrap_or(0.0);
                    format!("{:.0}°", cur_rot)
                } else {
                    format!("X {:.0}  Y {:.0}", pos_x, pos_y)
                };
                let hud_pos = Pos2::new(
                    bbox.center().x,
                    (bbox.bottom() + 18.0).min(canvas_rect.bottom() - 12.0),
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
            if let Some(&(t_idx, c_idx, cid, bbox, s, px, py)) = interactables
                .iter()
                .rev()
                .find(|(_, _, _, b, _, _, _)| b.expand(6.0).contains(pos))
            {
                actions.select_clip = Some((t_idx, c_idx, cid));
                drag_state = CanvasDragState {
                    active_clip: Some((t_idx, cid)),
                    is_resize: false,
                    is_rotate: false,
                    start_scale: s,
                    start_pos_x: px,
                    start_pos_y: py,
                    start_rot: 0.0,
                    start_angle: 0.0,
                    anchor_center: bbox.center(),
                    start_dist: 1.0,
                };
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
            if !drag_state.is_resize && !drag_state.is_rotate {
                if let (Some(origin), Some(cur)) = (
                    ui.input(|i| i.pointer.press_origin()),
                    resp.interact_pointer_pos(),
                ) {
                    let delta = cur - origin;
                    let mut nx = drag_state.start_pos_x + delta.x * px_to_1080;
                    let mut ny = drag_state.start_pos_y + delta.y * py_to_1920;
                    if nx.abs() < 12.0 {
                        nx = 0.0;
                    }
                    // Snap ke tengah vertikal kanvas (1920/2)
                    let cur_center_y_1920 =
                        (drag_state.anchor_center.y - canvas_rect.center().y) * py_to_1920 + delta.y * py_to_1920;
                    if cur_center_y_1920.abs() < 12.0 {
                        ny -= cur_center_y_1920;
                    }
                    actions.transform_clip = Some((t_idx, cid, drag_state.start_scale, nx, ny));
                }
            }
        }
    }

    if resp.drag_stopped() {
        drag_state.active_clip = None;
        drag_state.is_resize = false;
        drag_state.is_rotate = false;
    }

    ui.ctx()
        .data_mut(|d| d.insert_temp(drag_id, drag_state));
}
