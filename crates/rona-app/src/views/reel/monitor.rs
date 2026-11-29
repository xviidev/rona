use crate::components::button::{icon_button, symbol_button, ButtonSize, IconButtonSize};
use crate::components::gizmo::draw_selection_gizmo;
use crate::components::icons::Icon;
use crate::state::{ReelActions, ReelUiState};
use crate::theme;
use egui::{Color32, CornerRadius, Mesh, Pos2, RichText, Stroke, Vec2};
use rona_core::{ResolvedNodeBody, RonaBody};
use rona_reel::ReelWorkspace;
use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

fn cached_workspace_font_bytes(workspace: &ReelWorkspace) -> Vec<Vec<u8>> {
    static FONT_DISK_CACHE: OnceLock<Mutex<HashMap<String, Vec<u8>>>> = OnceLock::new();
    let cache = FONT_DISK_CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    workspace
        .root
        .fonts
        .iter()
        .filter_map(|f| {
            if !f.rel_path.is_empty() {
                if let Some(bytes) = workspace.bundled_assets.get(&f.rel_path) {
                    return Some(bytes.clone());
                }
                if let Ok(guard) = cache.lock() {
                    if let Some(bytes) = guard.get(&f.rel_path) {
                        return Some(bytes.clone());
                    }
                }
                if let Ok(bytes) = std::fs::read(&f.rel_path) {
                    if let Ok(mut guard) = cache.lock() {
                        if guard.len() >= 64 {
                            guard.clear();
                        }
                        guard.insert(f.rel_path.clone(), bytes.clone());
                    }
                    return Some(bytes);
                }
            }
            let fam_key = format!("__sys:{}|{}|{}", f.family, f.weight >= 600, f.italic);
            if let Ok(guard) = cache.lock() {
                if let Some(bytes) = guard.get(&fam_key) {
                    return Some(bytes.clone());
                }
            }
            let bytes = rona_render::load_font_family_bytes(&f.family, f.weight >= 600, f.italic)?;
            if let Ok(mut guard) = cache.lock() {
                if guard.len() >= 64 {
                    guard.clear();
                }
                guard.insert(fam_key, bytes.clone());
            }
            Some(bytes)
        })
        .collect()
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
    ui_state: &mut ReelUiState,
    workspace: &ReelWorkspace,
    preview_texture: Option<&egui::TextureHandle>,
    preview_prev_texture: Option<&egui::TextureHandle>,
    preview_bg_texture: Option<&egui::TextureHandle>,
    actions: &mut ReelActions,
) {
    let avail = ui.available_size();
    let (viewport_rect, _) = ui.allocate_exact_size(avail, egui::Sense::hover());

    let (doc_w_f, doc_h_f) = workspace
        .root
        .canvas
        .as_ref()
        .map(|c| (c.width.max(1) as f32, c.height.max(1) as f32))
        .unwrap_or((1080.0, 1920.0));
    let aspect = (doc_w_f / doc_h_f).max(0.1);
    let fit_h = (viewport_rect.height() - 24.0).max(160.0);
    let fit_w = (fit_h * aspect).min((viewport_rect.width() - 16.0).max(90.0));
    let fit_h = fit_w / aspect;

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
    let bg_color = match workspace
        .root
        .canvas
        .as_ref()
        .and_then(|c| c.background.as_ref())
    {
        Some(rona_core::CanvasBackground::Paint(p)) => {
            crate::components::color_picker::parse_hex_color32(p.primary_hex())
        }
        _ => Color32::BLACK,
    };
    painter.rect(
        full_canvas_rect,
        CornerRadius::same(4),
        bg_color,
        Stroke::new(1.0, Color32::from_rgb(0x27, 0x27, 0x33)),
        egui::StrokeKind::Inside,
    );

    if let (
        Some(bg_tex),
        Some(rona_core::CanvasBackground::BlurredSource { .. }),
    ) = (
        preview_bg_texture,
        workspace
            .root
            .canvas
            .as_ref()
            .and_then(|c| c.background.as_ref()),
    ) {
        let inner = full_canvas_rect.shrink(1.0);
        let bg_p = painter.with_clip_rect(inner);
        bg_p.image(
            bg_tex.id(),
            inner,
            egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
            Color32::WHITE,
        );
    }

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

        let active_tr_info = rona_reel::active_transition_info_at(workspace, workspace.current_time);
        let active_tr = active_tr_info
            .as_ref()
            .map(|t| (t.kind, t.progress, t.direction_deg));
        let mut video_box: Option<(usize, uuid::Uuid, egui::Rect, f32, f32, f32)> = None;
        if let Some(tex) = preview_texture {
            let inner = full_canvas_rect.shrink(1.0);
            let eval_track1_clip = |cid: Option<uuid::Uuid>| -> Option<rona_core::EvalTransform> {
                let id = cid?;
                let vclip = workspace.track(1)?.children.iter().find(|c| c.id == id)?;
                Some(rona_reel::eval_clip_anim(vclip, workspace.current_time))
            };
            let (v_sx, v_sy, v_px, v_py, v_rot_deg, v_opacity, v_info) =
                if let Some((c_idx, vclip)) = active_video_clip {
                    let tf = if let Some(ref tr) = active_tr_info {
                        eval_track1_clip(tr.clip_b_id)
                            .unwrap_or_else(|| rona_reel::eval_clip_anim(vclip, workspace.current_time))
                    } else {
                        rona_reel::eval_clip_anim(vclip, workspace.current_time)
                    };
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
            let prev_tf = active_tr_info
                .as_ref()
                .and_then(|tr| eval_track1_clip(tr.clip_a_id));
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

            let vid_canvas = workspace.root.canvas.as_ref();
            let vid_doc_w = vid_canvas.map(|c| c.width.max(1) as f32).unwrap_or(1080.0);
            let vid_doc_h = vid_canvas.map(|c| c.height.max(1) as f32).unwrap_or(1920.0);

            // Gambar klip sebelumnya (A) terlebih dahulu saat berada di dalam transisi
            if let Some(prev_tex) = preview_prev_texture {
                if active_tr.is_some() && out_alpha > 0.005 {
                    let (a_sx, a_sy, a_px, a_py, a_rot_deg, a_op) = if let Some(tf) = prev_tf {
                        (tf.scale_x, tf.scale_y, tf.x, tf.y, tf.rotation_deg, tf.opacity)
                    } else {
                        (v_sx, v_sy, v_px, v_py, v_rot_deg, v_opacity)
                    };
                    let aw = inner.width() * a_sx * out_scale;
                    let ah = inner.height() * a_sy * out_scale;
                    let acenter = inner.center()
                        + egui::vec2(
                            a_px * (full_canvas_rect.width() / vid_doc_w) + out_dx,
                            a_py * (full_canvas_rect.height() / vid_doc_h),
                        );
                    let arect = egui::Rect::from_center_size(acenter, Vec2::new(aw, ah));
                    let a_uv = egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0));
                    let a_tint = Color32::from_white_alpha(
                        (a_op * out_alpha).clamp(0.0, 1.0).mul_add(255.0, 0.0).round() as u8,
                    );
                    let ap = painter.with_clip_rect(inner);
                    paint_rotated_uv_quad(&ap, prev_tex.id(), arect, a_uv, a_tint, a_rot_deg.to_radians(), arect.center());
                }
            }

            let (crop_l, crop_r, crop_t, crop_b) = active_video_clip
                .and_then(|(_, vc)| vc.style.crop)
                .map(|c| {
                    (
                        c.left.clamp(0.0, 0.49),
                        c.right.clamp(0.0, 0.49),
                        c.top.clamp(0.0, 0.49),
                        c.bottom.clamp(0.0, 0.49),
                    )
                })
                .unwrap_or((0.0, 0.0, 0.0, 0.0));
            let base_vw = inner.width() * v_sx * tr_scale;
            let base_vh = inner.height() * v_sy * tr_scale;
            let uv_cropped = egui::Rect::from_min_max(
                egui::pos2(
                    tr_uv.min.x + crop_l * (tr_uv.max.x - tr_uv.min.x),
                    tr_uv.min.y + crop_t * (tr_uv.max.y - tr_uv.min.y),
                ),
                egui::pos2(
                    tr_uv.max.x - crop_r * (tr_uv.max.x - tr_uv.min.x),
                    tr_uv.max.y - crop_b * (tr_uv.max.y - tr_uv.min.y),
                ),
            );
            let vcenter = inner.center()
                + egui::vec2(
                    v_px * (full_canvas_rect.width() / vid_doc_w) + tr_dx,
                    v_py * (full_canvas_rect.height() / vid_doc_h),
                );
            let full_vrect = egui::Rect::from_center_size(vcenter, Vec2::new(base_vw, base_vh));
            let vrect = egui::Rect::from_min_max(
                egui::pos2(
                    full_vrect.min.x + crop_l * full_vrect.width(),
                    full_vrect.min.y + crop_t * full_vrect.height(),
                ),
                egui::pos2(
                    full_vrect.max.x - crop_r * full_vrect.width(),
                    full_vrect.max.y - crop_b * full_vrect.height(),
                ),
            );
            let vp = painter.with_clip_rect(inner.intersect(tr_clip_rect));
            let v_tint = Color32::from_white_alpha(
                (v_opacity * tr_alpha).clamp(0.0, 1.0).mul_add(255.0, 0.0).round() as u8,
            );
            if tr_alpha > 0.005 {
                paint_rotated_uv_quad(
                    &vp,
                    tex.id(),
                    vrect,
                    uv_cropped,
                    v_tint,
                    v_rot_deg.to_radians(),
                    full_vrect.center(),
                );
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

        // Render overlay Track 0 secara Pure Rona (evaluasi `evaluate_rona` tiap frame, rasterisasi di-cache di GPU -> 60fps)
        if let Some(overlay_track) = workspace.track(0) {
            let t = workspace.current_time;
            let has_active_overlay = overlay_track
                .children
                .iter()
                .any(|c| rona_reel::clip_contains_time(c, t));

            let canvas = workspace.root.canvas.clone().unwrap_or_default();
            let doc_w = canvas.width.max(1) as f32;
            let doc_h = canvas.height.max(1) as f32;
            let px_ratio = full_canvas_rect.width() / doc_w;

            if has_active_overlay {
                let plan = rona_core::evaluate_rona(overlay_track, t, &HashMap::new());
                let mut font_bufs_opt: Option<Vec<Vec<u8>>> = None;

                let has_custom_blend = plan.items.iter().any(|i| {
                    i.opacity > 0.004 && i.blend_mode != rona_core::BlendMode::Normal
                });
                if has_custom_blend {
                    let font_bufs = font_bufs_opt.get_or_insert_with(|| {
                        cached_workspace_font_bytes(workspace)
                    });
                    let font_refs: Vec<&[u8]> = font_bufs.iter().map(|v| v.as_slice()).collect();
                    let out_w = (full_canvas_rect.width().round() as u32).clamp(64, 720);
                    let out_h = ((out_w as f32 * (doc_h / doc_w)).round() as u32).max(1);
                    use std::hash::{Hash, Hasher};
                    let mut h = std::collections::hash_map::DefaultHasher::new();
                    0xB1u8.hash(&mut h);
                    ((t * 60.0).round() as i64).hash(&mut h);
                    out_w.hash(&mut h);
                    out_h.hash(&mut h);
                    plan.items.len().hash(&mut h);
                    for it in &plan.items {
                        it.node_id.hash(&mut h);
                        it.world_x.to_bits().hash(&mut h);
                        it.world_y.to_bits().hash(&mut h);
                        it.scale_x.to_bits().hash(&mut h);
                        it.scale_y.to_bits().hash(&mut h);
                        it.rotation_deg.to_bits().hash(&mut h);
                        it.opacity.to_bits().hash(&mut h);
                        (it.blend_mode as u8).hash(&mut h);
                        it.filters.len().hash(&mut h);
                        for cr in it.style.corner_radius {
                            cr.to_bits().hash(&mut h);
                        }
                        it.style.strokes.len().hash(&mut h);
                        it.style.drop_shadows.len().hash(&mut h);
                        if let Some(crop) = it.style.crop {
                            crop.left.to_bits().hash(&mut h);
                            crop.right.to_bits().hash(&mut h);
                            crop.top.to_bits().hash(&mut h);
                            crop.bottom.to_bits().hash(&mut h);
                        }
                        if let Some(adj) = &it.style.adjust {
                            adj.exposure.to_bits().hash(&mut h);
                            adj.vibrance.to_bits().hash(&mut h);
                            adj.temperature.to_bits().hash(&mut h);
                            adj.tint.to_bits().hash(&mut h);
                            adj.highlights.to_bits().hash(&mut h);
                            adj.shadows.to_bits().hash(&mut h);
                            adj.whites.to_bits().hash(&mut h);
                            adj.blacks.to_bits().hash(&mut h);
                            adj.fade.to_bits().hash(&mut h);
                            adj.clarity.to_bits().hash(&mut h);
                            adj.sharpen.to_bits().hash(&mut h);
                        }
                    }
                    let key = h.finish();
                    if let Some((tex_id, _, _)) = get_or_insert_monitor_texture(
                        ui.ctx(),
                        key,
                        || format!("reel_blend_ov_{key}"),
                        || {
                            let rgba = rona_render::render_plan_rgba_scaled_with_assets(
                                &plan,
                                doc_w as u32,
                                doc_h as u32,
                                out_w,
                                out_h,
                                None,
                                &ui_state.elements,
                                &HashMap::new(),
                                &workspace.bundled_assets,
                                &font_refs,
                                None,
                            )
                            .ok()?;
                            Some((
                                egui::ColorImage::from_rgba_unmultiplied(
                                    [out_w as usize, out_h as usize],
                                    &rgba,
                                ),
                                doc_w,
                                doc_h,
                            ))
                        },
                    ) {
                        painter.image(
                            tex_id,
                            full_canvas_rect,
                            egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                            Color32::WHITE,
                        );
                    }
                } else {
                    for item in &plan.items {
                    if item.opacity <= 0.004 || matches!(item.body, ResolvedNodeBody::Empty) {
                        continue;
                    }
                    match &item.body {
                        ResolvedNodeBody::ComponentRef {
                            target_id,
                            param_overrides,
                            ..
                        } => {
                            let Some(el) = ui_state.elements.iter().find(|e| e.manifest.id == *target_id)
                            else {
                                continue;
                            };
                            let cw = el.manifest.canvas.width.max(1) as f32;
                            let ch = el.manifest.canvas.height.max(1) as f32;
                            let ratio_scale = el.root.placement.resolve_scale_in(cw, doc_w);
                            let (rx_off, ry_off) = el.root.placement.resolve_offset_in(doc_w, doc_h);

                            let target_w = (cw * ratio_scale * item.scale_x * px_ratio).max(4.0);
                            let target_h = (ch * ratio_scale * item.scale_y * px_ratio).max(4.0);
                            let px_per_unit_x = target_w / cw;
                            let px_per_unit_y = target_h / ch;
                            let base_center = egui::pos2(
                                full_canvas_rect.center().x + (rx_off + item.world_x) * px_ratio,
                                full_canvas_rect.center().y + (ry_off + item.world_y) * px_ratio,
                            );
                            let base_rect =
                                egui::Rect::from_center_size(base_center, Vec2::new(target_w, target_h));

                            let sub_plan = rona_core::evaluate_rona_with_duration(
                                &el.root,
                                item.local_time,
                                Some(item.duration),
                                param_overrides,
                            );

                            for sub_item in &sub_plan.items {
                                let alpha = (item.opacity * sub_item.opacity).clamp(0.0, 1.0);
                                if alpha <= 0.005 {
                                    continue;
                                }
                                let ResolvedNodeBody::Path { d, fill, .. } = &sub_item.body else {
                                    continue;
                                };
                                let u0 = sub_item.transform.clip_left.clamp(0.0, 1.0);
                                let u1 = sub_item.transform.clip_right.clamp(u0, 1.0);
                                let v0 = sub_item.transform.clip_top.clamp(0.0, 1.0);
                                let v1 = sub_item.transform.clip_bottom.clamp(v0, 1.0);
                                if u1 - u0 <= 0.002 || v1 - v0 <= 0.002 {
                                    continue;
                                }

                                let hex = fill
                                    .as_ref()
                                    .map(|p| p.primary_hex())
                                    .unwrap_or("#ffffff");
                                let [cr, cg, cb, ca] =
                                    rona_core::parse_hex_rgba(hex).unwrap_or([255, 255, 255, 255]);
                                let tint = Color32::from_rgba_unmultiplied(
                                    cr,
                                    cg,
                                    cb,
                                    ((ca as f32) * alpha).round().clamp(0.0, 255.0) as u8,
                                );

                                let Some(tex_id) = cached_svg_path_tex(
                                    ui.ctx(),
                                    d,
                                    cw,
                                    ch,
                                    target_w * sub_item.scale_x.abs(),
                                ) else {
                                    continue;
                                };

                                let seg_cx = base_center.x
                                    + (((u0 + u1) * 0.5 - 0.5) * target_w * sub_item.scale_x)
                                    + sub_item.world_x * px_per_unit_x;
                                let seg_cy = base_center.y
                                    + (((v0 + v1) * 0.5 - 0.5) * target_h * sub_item.scale_y)
                                    + sub_item.world_y * px_per_unit_y;
                                let seg_w = ((u1 - u0) * target_w * sub_item.scale_x).abs();
                                let seg_h = ((v1 - v0) * target_h * sub_item.scale_y).abs();
                                let draw_rect = egui::Rect::from_center_size(
                                    egui::pos2(seg_cx, seg_cy),
                                    Vec2::new(seg_w, seg_h),
                                );
                                let uv = egui::Rect::from_min_max(
                                    egui::pos2(u0, v0),
                                    egui::pos2(u1, v1),
                                );
                                let rot_rad =
                                    (item.rotation_deg + sub_item.rotation_deg).to_radians();
                                paint_rotated_uv_quad(
                                    &painter,
                                    tex_id,
                                    draw_rect,
                                    uv,
                                    tint,
                                    rot_rad,
                                    base_rect.center(),
                                );
                            }
                        }
                        _ => {
                            let font_bufs = font_bufs_opt.get_or_insert_with(|| {
                                cached_workspace_font_bytes(workspace)
                            });
                            let font_refs: Vec<&[u8]> =
                                font_bufs.iter().map(|v| v.as_slice()).collect();
                            if let Some((tex_id, tw_doc, th_doc)) =
                                cached_static_item_tex(ui.ctx(), item, &ui_state.elements, &font_refs)
                            {
                                let cl = item.transform.clip_left.clamp(0.0, 1.0);
                                let cr = item.transform.clip_right.clamp(cl, 1.0);
                                let ct = item.transform.clip_top.clamp(0.0, 1.0);
                                let cb = item.transform.clip_bottom.clamp(ct, 1.0);
                                if cr - cl > 0.002 && cb - ct > 0.002 {
                                    let full_w = tw_doc * item.scale_x.abs() * px_ratio;
                                    let full_h = th_doc * item.scale_y.abs() * px_ratio;
                                    let anchor_dx = (item.anchor_x - 0.5) * full_w;
                                    let anchor_dy = (item.anchor_y - 0.5) * full_h;
                                    let pivot = egui::pos2(
                                        full_canvas_rect.center().x + item.world_x * px_ratio - anchor_dx,
                                        full_canvas_rect.center().y + item.world_y * px_ratio - anchor_dy,
                                    );
                                    let draw_cx = pivot.x + ((cl + cr) * 0.5 - 0.5) * full_w;
                                    let draw_cy = pivot.y + ((ct + cb) * 0.5 - 0.5) * full_h;
                                    let draw_rect = egui::Rect::from_center_size(
                                        egui::pos2(draw_cx, draw_cy),
                                        Vec2::new((cr - cl) * full_w, (cb - ct) * full_h),
                                    );
                                    let tint = Color32::from_white_alpha(
                                        (item.opacity * 255.0).round().clamp(0.0, 255.0) as u8,
                                    );
                                    let (u0, u1) = if item.scale_x < 0.0 { (1.0 - cl, 1.0 - cr) } else { (cl, cr) };
                                    let (v0, v1) = if item.scale_y < 0.0 { (1.0 - ct, 1.0 - cb) } else { (ct, cb) };
                                    let uv = egui::Rect::from_min_max(
                                        egui::pos2(u0, v0),
                                        egui::pos2(u1, v1),
                                    );
                                    paint_transformed_uv_quad(
                                        &painter,
                                        tex_id,
                                        draw_rect,
                                        uv,
                                        tint,
                                        item.rotation_deg.to_radians(),
                                        item.skew_x.to_radians(),
                                        item.skew_y.to_radians(),
                                        pivot,
                                    );
                                }
                            }
                        }
                    }
                }
            }
            }

            // Kumpulkan bounding box untuk live controller (seleksi, geser, resize)
            for (c_idx, clip) in overlay_track.children.iter().enumerate() {
                if !rona_reel::clip_contains_time(clip, t) {
                    continue;
                }
                let tf = rona_reel::eval_clip_anim(clip, t);
                let mut rx_off = 0.0_f32;
                let mut ry_off = 0.0_f32;
                let (bw, bh) = match &clip.body {
                    RonaBody::Text {
                        font_family,
                        font_size,
                        font_weight,
                        italic,
                        line_height,
                        align,
                        wrap_width,
                        text,
                        background,
                        stroke,
                        ..
                    } => {
                        let shown = text.fallback();
                        let fam = font_family.fallback();
                        let m = rona_render::measure_text_layout(
                            &rona_render::TextStyleSpec {
                                text: shown,
                                font_family: if fam.trim().is_empty() { "Default" } else { fam },
                                font_size: *font_size,
                                line_height: *line_height,
                                font_weight: *font_weight,
                                italic: *italic,
                                align: *align,
                                wrap_width: *wrap_width,
                                color_rgba: [255, 255, 255, 255],
                            },
                            &[],
                        );
                        let (bg_px, bg_py) = background
                            .as_ref()
                            .map(|bg| (bg.padding_x * 2.0, bg.padding_y * 2.0))
                            .unwrap_or((16.0, 12.0));
                        let st_pad = stroke.as_ref().map(|s| s.width * 2.0).unwrap_or(0.0);
                        let w = (m.width.max(font_size * 0.6) + bg_px + st_pad).max(64.0);
                        let h = (m.height.max(*font_size) + bg_py + st_pad).max(32.0);
                        (
                            w * tf.scale_x.abs() * px_ratio,
                            h * tf.scale_y.abs() * px_ratio,
                        )
                    }
                    RonaBody::ComponentRef { target_id, .. } => {
                        if let Some(el) = ui_state.elements.iter().find(|e| e.manifest.id == *target_id) {
                            let cw = el.manifest.canvas.width.max(1) as f32;
                            let ch = el.manifest.canvas.height.max(1) as f32;
                            let (ox, oy) = el.root.placement.resolve_offset_in(doc_w, doc_h);
                            rx_off = ox;
                            ry_off = oy;
                            let target_w = cw * el.root.placement.resolve_scale_in(cw, doc_w);
                            let target_h = target_w * (ch / cw);
                            (
                                (target_w * tf.scale_x.abs() * px_ratio).max(24.0),
                                (target_h * tf.scale_y.abs() * px_ratio).max(24.0),
                            )
                        } else {
                            (
                                (432.0 * tf.scale_x.abs() * px_ratio).max(24.0),
                                (432.0 * tf.scale_y.abs() * px_ratio).max(24.0),
                            )
                        }
                    }
                    _ => {
                        let (w, h) = rona_core::node_bounds(clip);
                        let (w, h) = if w <= 1.0 || h <= 1.0 {
                            (432.0, 432.0)
                        } else {
                            (w, h)
                        };
                        (
                            (w * tf.scale_x.abs() * px_ratio).max(24.0),
                            (h * tf.scale_y.abs() * px_ratio).max(24.0),
                        )
                    }
                };
                let center = egui::pos2(
                    full_canvas_rect.center().x + (rx_off + tf.x) * px_ratio,
                    full_canvas_rect.center().y + (ry_off + tf.y) * px_ratio,
                );
                let bbox = egui::Rect::from_center_size(center, Vec2::new(bw, bh));
                interactables.push((0, c_idx, clip.id, bbox, tf.scale_x, tf.x, tf.y));
            }
        }

        // Live controller: seleksi + geser + resize dari sudut langsung di canvas (sembunyikan saat play)
        if !workspace.is_playing {
            let gizmo_painter = ui.painter_at(viewport_rect);
            handle_live_canvas_controller(
                ui,
                &gizmo_painter,
                full_canvas_rect,
                workspace,
                ui_state,
                &interactables,
                actions,
            );
        }

        // Floating Controller Bar melayang tepat di tengah bawah viewport
        let bar_w = (viewport_rect.width() - 24.0).min(520.0);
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

                            ui.separator();

                            if symbol_button(ui, "−", false, ButtonSize::Small, "Perkecil canvas")
                                .clicked()
                            {
                                ui_state.preview_zoom = (ui_state.preview_zoom - 0.15).max(0.25);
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

#[derive(Clone)]
struct CachedMonitorTexture {
    handle: egui::TextureHandle,
    logical_w: f32,
    logical_h: f32,
    last_used: u64,
}

fn next_texture_use_seq() -> u64 {
    static SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
}

fn get_or_insert_monitor_texture<F>(
    ctx: &egui::Context,
    cache_key: u64,
    tex_name: impl FnOnce() -> String,
    build: F,
) -> Option<(egui::TextureId, f32, f32)>
where
    F: FnOnce() -> Option<(egui::ColorImage, f32, f32)>,
{
    const MAX_GPU_TEXTURES: usize = 96;
    let cache_id = egui::Id::new("reel_texture_cache");
    let seq = next_texture_use_seq();

    let hit = ctx.data_mut(|mem| {
        let map = mem.get_temp_mut_or_default::<HashMap<u64, CachedMonitorTexture>>(cache_id);
        map.get_mut(&cache_key).map(|entry| {
            entry.last_used = seq;
            (entry.handle.id(), entry.logical_w, entry.logical_h)
        })
    });
    if let Some(res) = hit {
        return Some(res);
    }

    let (img, logical_w, logical_h) = build()?;
    let handle = ctx.load_texture(tex_name(), img, egui::TextureOptions::LINEAR);
    let id = handle.id();
    let seq_ins = next_texture_use_seq();

    ctx.data_mut(|mem| {
        let map = mem.get_temp_mut_or_default::<HashMap<u64, CachedMonitorTexture>>(cache_id);
        while map.len() >= MAX_GPU_TEXTURES {
            if let Some(oldest_key) = map
                .iter()
                .min_by_key(|(_, v)| v.last_used)
                .map(|(k, _)| *k)
            {
                map.remove(&oldest_key);
            } else {
                break;
            }
        }
        map.insert(
            cache_key,
            CachedMonitorTexture {
                handle,
                logical_w,
                logical_h,
                last_used: seq_ins,
            },
        );
    });
    Some((id, logical_w, logical_h))
}

fn cached_svg_path_tex(
    ctx: &egui::Context,
    d: &str,
    vb_w: f32,
    vb_h: f32,
    target_w: f32,
) -> Option<egui::TextureId> {
    use std::hash::{Hash, Hasher};
    let px_w = (((target_w * 2.0) / 256.0).ceil() as u32 * 256).clamp(512, 2048);
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    0u8.hash(&mut hasher);
    d.hash(&mut hasher);
    vb_w.to_bits().hash(&mut hasher);
    vb_h.to_bits().hash(&mut hasher);
    px_w.hash(&mut hasher);
    let key = hasher.finish();

    get_or_insert_monitor_texture(
        ctx,
        key,
        || format!("reel_elem_path_{key}"),
        || {
            let px_h = ((px_w as f32 * (vb_h / vb_w.max(1.0))).round() as u32).max(1);
            let rgba = rona_render::rasterize_svg_path_rgba(d, vb_w, vb_h, px_w, px_h)?;
            let img =
                egui::ColorImage::from_rgba_unmultiplied([px_w as usize, px_h as usize], &rgba);
            Some((img, vb_w, vb_h))
        },
    )
    .map(|(id, _, _)| id)
}

fn cached_static_item_tex(
    ctx: &egui::Context,
    item: &rona_core::RenderItem,
    elements: &[rona_core::RonaPackage],
    custom_fonts: &[&[u8]],
) -> Option<(egui::TextureId, f32, f32)> {
    use std::hash::{Hash, Hasher};

    let (tight_w, tight_h) = match &item.body {
        ResolvedNodeBody::Text {
            text,
            font_family,
            font_size,
            font_weight,
            italic,
            align,
            wrap_width,
            line_height,
            background,
            stroke,
            ..
        } => {
            let m = rona_render::measure_text_layout(
                &rona_render::TextStyleSpec {
                    text,
                    font_family: if font_family.trim().is_empty() { "Default" } else { font_family },
                    font_size: *font_size,
                    line_height: *line_height,
                    font_weight: *font_weight,
                    italic: *italic,
                    align: *align,
                    wrap_width: *wrap_width,
                    color_rgba: [255, 255, 255, 255],
                },
                custom_fonts,
            );
            let pad_x = background.as_ref().map(|bg| bg.padding_x * 2.0).unwrap_or(24.0);
            let pad_y = background.as_ref().map(|bg| bg.padding_y * 2.0).unwrap_or(20.0);
            let st_pad = stroke.as_ref().map(|s| s.width * 4.0).unwrap_or(0.0);
            let w = (m.width.max(*font_size * 0.6) + pad_x + st_pad + 24.0).max(120.0);
            let h = (m.height.max(*font_size) + pad_y + st_pad + 24.0).max(*font_size * 1.6);
            (w, h)
        }
        ResolvedNodeBody::Rect { width, height, .. } => (width + 64.0, height + 64.0),
        ResolvedNodeBody::Circle { radius, .. } => (radius * 2.0 + 64.0, radius * 2.0 + 64.0),
        ResolvedNodeBody::Ellipse { rx, ry, .. } => (rx * 2.0 + 64.0, ry * 2.0 + 64.0),
        ResolvedNodeBody::Polygon { radius, .. } => (radius * 2.0 + 64.0, radius * 2.0 + 64.0),
        _ => (480.0, 240.0),
    };

    let mut static_item = item.clone();
    static_item.world_x = 0.0;
    static_item.world_y = 0.0;
    static_item.scale_x = 1.0;
    static_item.scale_y = 1.0;
    static_item.rotation_deg = 0.0;
    static_item.skew_x = 0.0;
    static_item.skew_y = 0.0;
    static_item.opacity = 1.0;

    let scale_q = (item.scale_x.abs().max(item.scale_y.abs()).max(1.0) * 4.0)
        .round()
        .clamp(4.0, 24.0) as u32;
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    1u8.hash(&mut hasher);
    item.node_id.hash(&mut hasher);
    tight_w.to_bits().hash(&mut hasher);
    tight_h.to_bits().hash(&mut hasher);
    scale_q.hash(&mut hasher);
    custom_fonts.len().hash(&mut hasher);
    match &static_item.body {
        ResolvedNodeBody::Text {
            text,
            visible_chars,
            font_family,
            font_size,
            font_weight,
            italic,
            underline,
            strikethrough,
            letter_spacing,
            line_height,
            align,
            vertical_align,
            wrap_width,
            ellipsis,
            fill,
            stroke,
            background,
            shadow,
        } => {
            text.hash(&mut hasher);
            visible_chars.hash(&mut hasher);
            font_family.hash(&mut hasher);
            font_size.to_bits().hash(&mut hasher);
            font_weight.hash(&mut hasher);
            italic.hash(&mut hasher);
            underline.hash(&mut hasher);
            strikethrough.hash(&mut hasher);
            letter_spacing.to_bits().hash(&mut hasher);
            line_height.to_bits().hash(&mut hasher);
            (*align as u8).hash(&mut hasher);
            (*vertical_align as u8).hash(&mut hasher);
            wrap_width.map(f32::to_bits).hash(&mut hasher);
            ellipsis.hash(&mut hasher);
            fill.primary_hex().hash(&mut hasher);
            if let Some(st) = stroke {
                st.paint.primary_hex().hash(&mut hasher);
                st.width.to_bits().hash(&mut hasher);
            }
            if let Some(bg) = background {
                bg.paint.primary_hex().hash(&mut hasher);
                bg.corner_radius.to_bits().hash(&mut hasher);
                (bg.mode as u8).hash(&mut hasher);
                bg.padding_x.to_bits().hash(&mut hasher);
                bg.padding_y.to_bits().hash(&mut hasher);
            }
            if let Some(sh) = shadow {
                sh.color.hash(&mut hasher);
                sh.blur.to_bits().hash(&mut hasher);
                sh.offset_x.to_bits().hash(&mut hasher);
                sh.offset_y.to_bits().hash(&mut hasher);
            }
        }
        ResolvedNodeBody::Rect {
            width,
            height,
            corner_radius,
            fill,
            stroke,
        } => {
            width.to_bits().hash(&mut hasher);
            height.to_bits().hash(&mut hasher);
            for r in corner_radius {
                r.to_bits().hash(&mut hasher);
            }
            if let Some(f) = fill {
                f.primary_hex().hash(&mut hasher);
            }
            if let Some(st) = stroke {
                st.paint.primary_hex().hash(&mut hasher);
                st.width.to_bits().hash(&mut hasher);
            }
        }
        ResolvedNodeBody::Circle {
            radius,
            fill,
            stroke,
        } => {
            radius.to_bits().hash(&mut hasher);
            if let Some(f) = fill {
                f.primary_hex().hash(&mut hasher);
            }
            if let Some(st) = stroke {
                st.paint.primary_hex().hash(&mut hasher);
                st.width.to_bits().hash(&mut hasher);
            }
        }
        ResolvedNodeBody::Ellipse {
            rx,
            ry,
            fill,
            stroke,
        } => {
            rx.to_bits().hash(&mut hasher);
            ry.to_bits().hash(&mut hasher);
            if let Some(f) = fill {
                f.primary_hex().hash(&mut hasher);
            }
            if let Some(st) = stroke {
                st.paint.primary_hex().hash(&mut hasher);
                st.width.to_bits().hash(&mut hasher);
            }
        }
        ResolvedNodeBody::Polygon {
            sides,
            radius,
            inner_radius,
            corner_rounding,
            fill,
            stroke,
        } => {
            sides.hash(&mut hasher);
            radius.to_bits().hash(&mut hasher);
            inner_radius.map(f32::to_bits).hash(&mut hasher);
            corner_rounding.to_bits().hash(&mut hasher);
            if let Some(f) = fill {
                f.primary_hex().hash(&mut hasher);
            }
            if let Some(st) = stroke {
                st.paint.primary_hex().hash(&mut hasher);
                st.width.to_bits().hash(&mut hasher);
            }
        }
        ResolvedNodeBody::Line {
            x1,
            y1,
            x2,
            y2,
            stroke,
        } => {
            x1.to_bits().hash(&mut hasher);
            y1.to_bits().hash(&mut hasher);
            x2.to_bits().hash(&mut hasher);
            y2.to_bits().hash(&mut hasher);
            stroke.paint.primary_hex().hash(&mut hasher);
            stroke.width.to_bits().hash(&mut hasher);
        }
        ResolvedNodeBody::Path {
            d,
            fill,
            stroke,
            trim_start,
            trim_end,
            trim_offset,
            fill_rule,
        } => {
            d.hash(&mut hasher);
            trim_start.to_bits().hash(&mut hasher);
            trim_end.to_bits().hash(&mut hasher);
            trim_offset.to_bits().hash(&mut hasher);
            (*fill_rule as u8).hash(&mut hasher);
            if let Some(f) = fill {
                f.primary_hex().hash(&mut hasher);
            }
            if let Some(st) = stroke {
                st.paint.primary_hex().hash(&mut hasher);
                st.width.to_bits().hash(&mut hasher);
            }
        }
        ResolvedNodeBody::RichText {
            spans,
            font_family,
            font_size,
            letter_spacing,
            line_height,
            align,
            vertical_align,
            wrap_width,
        } => {
            font_family.hash(&mut hasher);
            font_size.to_bits().hash(&mut hasher);
            letter_spacing.to_bits().hash(&mut hasher);
            line_height.to_bits().hash(&mut hasher);
            (*align as u8).hash(&mut hasher);
            (*vertical_align as u8).hash(&mut hasher);
            wrap_width.map(f32::to_bits).hash(&mut hasher);
            for sp in spans {
                sp.text.fallback().hash(&mut hasher);
                sp.font_family.hash(&mut hasher);
                sp.font_size.map(f32::to_bits).hash(&mut hasher);
                sp.font_weight.hash(&mut hasher);
                sp.italic.hash(&mut hasher);
                if let Some(f) = &sp.fill {
                    f.fallback().primary_hex().hash(&mut hasher);
                }
            }
        }
        _ => {
            let svg = rona_render::render_items_to_svg(
                tight_w.ceil() as u32,
                tight_h.ceil() as u32,
                None,
                &[static_item.clone()],
                elements,
            );
            svg.hash(&mut hasher);
        }
    }
    let key = hasher.finish();

    get_or_insert_monitor_texture(
        ctx,
        key,
        || format!("reel_item_tex_{key}"),
        || {
            let doc_w = tight_w.ceil().max(1.0) as u32;
            let doc_h = tight_h.ceil().max(1.0) as u32;
            let scale_mul = (scale_q as f32 / 4.0).max(1.0);
            let out_w = ((doc_w as f32 * 2.0 * scale_mul).round() as u32).clamp(256, 2048);
            let out_h = ((out_w as f32 * (doc_h as f32 / doc_w as f32)).round() as u32).max(1);
            let plan = rona_core::RenderPlan {
                time: 0.0,
                background: None,
                items: vec![static_item],
                audio_items: Vec::new(),
            };
            let rgba = rona_render::render_plan_rgba_scaled_with_frames(
                &plan,
                doc_w,
                doc_h,
                out_w,
                out_h,
                None,
                elements,
                &HashMap::new(),
                custom_fonts,
                None,
            )
            .ok()?;
            let img =
                egui::ColorImage::from_rgba_unmultiplied([out_w as usize, out_h as usize], &rgba);
            Some((img, doc_w as f32, doc_h as f32))
        },
    )
}

fn format_timecode(secs: f64) -> String {
    let s = secs.max(0.0);
    let mins = (s / 60.0).floor() as u32;
    let rem = s - (mins as f64 * 60.0);
    format!("{:02}:{:05.2}", mins, rem)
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
    paint_transformed_uv_quad(painter, tex_id, rect, uv, tint, rot_rad, 0.0, 0.0, pivot);
}

#[allow(clippy::too_many_arguments)]
fn paint_transformed_uv_quad(
    painter: &egui::Painter,
    tex_id: egui::TextureId,
    rect: egui::Rect,
    uv: egui::Rect,
    tint: Color32,
    rot_rad: f32,
    skew_x_rad: f32,
    skew_y_rad: f32,
    pivot: Pos2,
) {
    if rot_rad.abs() <= 1e-4 && skew_x_rad.abs() <= 1e-4 && skew_y_rad.abs() <= 1e-4 {
        painter.image(tex_id, rect, uv, tint);
        return;
    }
    let (sin_r, cos_r) = rot_rad.sin_cos();
    let tan_sx = skew_x_rad.tan();
    let tan_sy = skew_y_rad.tan();
    let rot_pt = |p: Pos2| -> Pos2 {
        let sx = p.x - pivot.x + (p.y - pivot.y) * tan_sx;
        let sy = p.y - pivot.y + (p.x - pivot.x) * tan_sy;
        Pos2::new(
            pivot.x + sx * cos_r - sy * sin_r,
            pivot.y + sx * sin_r + sy * cos_r,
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
    ui_state: &mut ReelUiState,
    interactables: &[(usize, usize, uuid::Uuid, egui::Rect, f32, f32, f32)],
    actions: &mut ReelActions,
) {
    if ui_state.mask_gizmo_active
        && handle_mask_gizmo(ui, painter, canvas_rect, ui_state, workspace, actions)
    {
        return;
    }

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
    let doc_canvas = workspace.root.canvas.as_ref();
    let doc_w = doc_canvas.map(|c| c.width.max(1) as f32).unwrap_or(1080.0);
    let doc_h = doc_canvas.map(|c| c.height.max(1) as f32).unwrap_or(1920.0);
    let px_to_doc = doc_w / canvas_rect.width().max(1.0);
    let py_to_doc = doc_h / canvas_rect.height().max(1.0);

    // Gambar seleksi modern hanya jika gizmo diaktifkan dari area monitor
    if ui_state.monitor_gizmo_active {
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
                        let d = crate::components::gizmo::rotated_axis_dist(
                            pos,
                            bbox.center(),
                            cur_rot,
                            horiz,
                        )
                        .max(8.0);
                        drag_state = CanvasDragState {
                            active_clip: Some((t_idx, cid)),
                            is_resize: true,
                            is_rotate: false,
                            start_scale: scale,
                            start_pos_x: pos_x,
                            start_pos_y: pos_y,
                            start_rot: cur_rot,
                            start_angle: 0.0,
                            anchor_center: bbox.center(),
                            start_dist: d,
                        };
                    }
                }
                if edge_resp.dragged() && drag_state.is_resize {
                    if let Some(pos) = edge_resp.interact_pointer_pos() {
                        let cur = crate::components::gizmo::rotated_axis_dist(
                            pos,
                            drag_state.anchor_center,
                            drag_state.start_rot,
                            horiz,
                        )
                        .max(4.0);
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
    }

    if resp.drag_started() {
        if let Some(pos) = resp.interact_pointer_pos() {
            if let Some(&(t_idx, c_idx, cid, bbox, s, px, py)) =
                interactables.iter().rev().find(|(_, _, cid, b, _, _, _)| {
                    let rot = workspace
                        .find_clip(*cid)
                        .map(|(_, c)| c.placement.rotation_deg)
                        .unwrap_or(0.0);
                    crate::components::gizmo::hit_rotated_rect(*b, rot, pos)
                })
            {
                actions.select_clip = Some((t_idx, c_idx, cid));
                ui_state.monitor_gizmo_active = true;
                ui_state.mask_gizmo_active = false;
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
            if let Some(&(t_idx, c_idx, cid, _, _, _, _)) =
                interactables.iter().rev().find(|(_, _, cid, b, _, _, _)| {
                    let rot = workspace
                        .find_clip(*cid)
                        .map(|(_, c)| c.placement.rotation_deg)
                        .unwrap_or(0.0);
                    crate::components::gizmo::hit_rotated_rect(*b, rot, pos)
                })
            {
                actions.select_clip = Some((t_idx, c_idx, cid));
                ui_state.monitor_gizmo_active = true;
                ui_state.mask_gizmo_active = false;
            } else {
                ui_state.monitor_gizmo_active = false;
                ui_state.mask_gizmo_active = false;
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
                    let mut nx = drag_state.start_pos_x + delta.x * px_to_doc;
                    let mut ny = drag_state.start_pos_y + delta.y * py_to_doc;
                    if nx.abs() < 12.0 {
                        nx = 0.0;
                    }
                    // Snap ke tengah vertikal kanvas
                    let cur_center_y_doc =
                        (drag_state.anchor_center.y - canvas_rect.center().y) * py_to_doc + delta.y * py_to_doc;
                    if cur_center_y_doc.abs() < 12.0 {
                        ny -= cur_center_y_doc;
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

/// Gizmo sederhana khusus untuk mengontrol posisi & ukuran Mask langsung di monitor (mendukung multi-mask).
fn handle_mask_gizmo(
    ui: &mut egui::Ui,
    painter: &egui::Painter,
    canvas_rect: egui::Rect,
    ui_state: &mut ReelUiState,
    workspace: &ReelWorkspace,
    actions: &mut ReelActions,
) -> bool {
    let Some(cid) = workspace.selected_clip_id else {
        return false;
    };
    let Some((t_idx, clip)) = workspace.find_clip(cid) else {
        return false;
    };
    let entries = crate::views::reel::panels::mask::collect_clip_masks(clip);
    if entries.is_empty() {
        return false;
    }
    let active_mask_id = ui_state
        .selected_mask_id
        .filter(|id| entries.iter().any(|e| e.node.id == *id))
        .unwrap_or_else(|| entries[0].node.id);
    ui_state.selected_mask_id = Some(active_mask_id);

    let doc_canvas = workspace.root.canvas.as_ref();
    let doc_w = doc_canvas.map(|c| c.width.max(1) as f32).unwrap_or(1080.0);
    let doc_h = doc_canvas.map(|c| c.height.max(1) as f32).unwrap_or(1920.0);
    let sx_to_scr = canvas_rect.width() / doc_w;
    let sy_to_scr = canvas_rect.height() / doc_h;
    let px_to_doc = doc_w / canvas_rect.width().max(1.0);
    let py_to_doc = doc_h / canvas_rect.height().max(1.0);
    let tf = rona_reel::eval_clip_anim(clip, workspace.current_time);
    let min_side = doc_w.min(doc_h) * 0.72;

    let mask_screen_rect = |entry: &crate::views::reel::panels::mask::MaskEntry<'_>| {
        let (bw, bh) = match entry.shape {
            crate::state::MaskShapeKind::Linear => (doc_w * 0.9, min_side * 0.5),
            crate::state::MaskShapeKind::Mirror => (doc_w * 0.9, min_side * 0.5),
            crate::state::MaskShapeKind::Capsule => (min_side, min_side * 0.65),
            _ => (min_side, min_side),
        };
        let sw = bw * entry.node.placement.scale_x * tf.scale_x.abs() * sx_to_scr;
        let sh = bh * entry.node.placement.scale_y * tf.scale_y.abs() * sy_to_scr;
        let c = canvas_rect.center()
            + egui::vec2(
                (tf.x + entry.node.placement.x * tf.scale_x.abs()) * sx_to_scr,
                (tf.y + entry.node.placement.y * tf.scale_y.abs()) * sy_to_scr,
            );
        (
            egui::Rect::from_center_size(c, Vec2::new(sw.max(20.0), sh.max(20.0))),
            bw,
            bh,
        )
    };

    let rot_point = |center: Pos2, local: Vec2, rot_rad: f32| -> Pos2 {
        let (s, c) = rot_rad.sin_cos();
        center + Vec2::new(local.x * c - local.y * s, local.x * s + local.y * c)
    };
    let rot_dir = |local: Vec2, rot_rad: f32| -> Vec2 {
        let (s, c) = rot_rad.sin_cos();
        Vec2::new(local.x * c - local.y * s, local.x * s + local.y * c)
    };

    let draw_mask_outline = |shape: crate::state::MaskShapeKind,
                             rect: egui::Rect,
                             rot_rad: f32,
                             stroke: Stroke| {
        let c = rect.center();
        let hw = rect.width() * 0.5;
        let hh = rect.height() * 0.5;
        let tp = |lx: f32, ly: f32| rot_point(c, Vec2::new(lx, ly), rot_rad);

        match shape {
            crate::state::MaskShapeKind::Linear => {
                painter.line_segment([tp(-hw, 0.0), tp(hw, 0.0)], stroke);
            }
            crate::state::MaskShapeKind::Mirror => {
                painter.line_segment([tp(-hw, -hh), tp(hw, -hh)], stroke);
                painter.line_segment([tp(-hw, hh), tp(hw, hh)], stroke);
            }
            crate::state::MaskShapeKind::Circle => {
                let r = hw.min(hh).max(10.0);
                let mut pts = Vec::with_capacity(32);
                for i in 0..32 {
                    let a = (i as f32 / 32.0) * std::f32::consts::TAU;
                    pts.push(tp(a.cos() * r, a.sin() * r));
                }
                painter.add(egui::Shape::closed_line(pts, stroke));
            }
            crate::state::MaskShapeKind::Capsule => {
                let r = hh.min(hw).max(4.0);
                let mut pts = Vec::with_capacity(28);
                // Right cap
                for i in 0..=8 {
                    let a = -std::f32::consts::FRAC_PI_2
                        + (i as f32 / 8.0) * std::f32::consts::PI;
                    pts.push(tp((hw - r) + a.cos() * r, a.sin() * r));
                }
                // Left cap
                for i in 0..=8 {
                    let a = std::f32::consts::FRAC_PI_2
                        + (i as f32 / 8.0) * std::f32::consts::PI;
                    pts.push(tp(-(hw - r) + a.cos() * r, a.sin() * r));
                }
                painter.add(egui::Shape::closed_line(pts, stroke));
            }
            crate::state::MaskShapeKind::Triangle => {
                let pts = vec![
                    tp(0.0, -hh),
                    tp(hw * 0.866, hh * 0.5),
                    tp(-hw * 0.866, hh * 0.5),
                ];
                painter.add(egui::Shape::closed_line(pts, stroke));
            }
            crate::state::MaskShapeKind::Star => {
                let mut pts = Vec::with_capacity(10);
                for i in 0..10 {
                    let angle =
                        -std::f32::consts::FRAC_PI_2 + i as f32 * std::f32::consts::PI / 5.0;
                    let f = if i % 2 == 0 { 1.0 } else { 0.42 };
                    pts.push(tp(angle.cos() * hw * f, angle.sin() * hh * f));
                }
                painter.add(egui::Shape::closed_line(pts, stroke));
            }
            crate::state::MaskShapeKind::Heart => {
                let pts = vec![
                    tp(0.0, hh * 0.85),
                    tp(-hw * 0.95, hh * 0.05),
                    tp(-hw * 0.95, -hh * 0.5),
                    tp(-hw * 0.5, -hh * 0.82),
                    tp(0.0, -hh * 0.35),
                    tp(hw * 0.5, -hh * 0.82),
                    tp(hw * 0.95, -hh * 0.5),
                    tp(hw * 0.95, hh * 0.05),
                ];
                painter.add(egui::Shape::closed_line(pts, stroke));
            }
            _ => {
                let pts = vec![tp(-hw, -hh), tp(hw, -hh), tp(hw, hh), tp(-hw, hh)];
                painter.add(egui::Shape::closed_line(pts, stroke));
            }
        }
    };

    // Gambar outline samar untuk mask lain & izinkan klik untuk pindah seleksi mask
    let muted_stroke = Stroke::new(1.0, Color32::from_rgba_unmultiplied(251, 191, 36, 95));
    for entry in &entries {
        if entry.node.id == active_mask_id {
            continue;
        }
        let (r, _, _) = mask_screen_rect(entry);
        let entry_rot = (tf.rotation_deg + entry.node.placement.rotation_deg).to_radians();
        draw_mask_outline(entry.shape, r, entry_rot, muted_stroke);
        let pick_resp = ui.interact(
            r,
            ui.id().with(("mask_pick", cid, entry.node.id)),
            egui::Sense::click(),
        );
        if pick_resp.clicked() {
            ui_state.selected_mask_id = Some(entry.node.id);
        }
    }

    let Some(sel_entry) = entries.iter().find(|e| e.node.id == active_mask_id) else {
        return false;
    };
    let (mask_rect, base_w, base_h) = mask_screen_rect(sel_entry);
    let center = mask_rect.center();
    let total_rot_deg = tf.rotation_deg + sel_entry.node.placement.rotation_deg;
    let rot_rad = total_rot_deg.to_radians();

    let accent = Color32::from_rgb(0xfb, 0xbf, 0x24);
    draw_mask_outline(sel_entry.shape, mask_rect, rot_rad, Stroke::new(1.5, accent));

    let mut mx = sel_entry.node.placement.x;
    let mut my = sel_entry.node.placement.y;
    let mut wp = sel_entry.node.placement.scale_x * 100.0;
    let mut hp = sel_entry.node.placement.scale_y * 100.0;
    let mut mrot = sel_entry.node.placement.rotation_deg;
    let mut feather = sel_entry.feather;
    let mop = sel_entry.node.style.opacity * 100.0;
    let mut changed = false;
    let mut hud_label: Option<(Pos2, String)> = None;

    let half_w = mask_rect.width() * 0.5;
    let half_h = if sel_entry.shape == crate::state::MaskShapeKind::Linear {
        0.0
    } else {
        mask_rect.height() * 0.5
    };

    // 1. Handle Geser Tengah (didaftarkan PERTAMA agar handle kecil di atasnya selalu menang hit-test)
    let move_rect = if sel_entry.shape == crate::state::MaskShapeKind::Linear {
        egui::Rect::from_center_size(center, Vec2::new(mask_rect.width(), 28.0))
    } else {
        mask_rect
    };
    let move_resp = ui.interact(
        move_rect,
        ui.id().with(("mask_move", cid, active_mask_id)),
        egui::Sense::drag(),
    );
    painter.circle_filled(center, 3.5, accent);

    // 2. Handle Feather di atas (lingkaran stroke saja tanpa fill & tanpa garis penghubung)
    let feather_pos = rot_point(center, Vec2::new(0.0, -(half_h + 20.0)), rot_rad);
    let feather_resp = ui.interact(
        egui::Rect::from_center_size(feather_pos, Vec2::splat(20.0)),
        ui.id().with(("mask_feather", cid, active_mask_id)),
        egui::Sense::drag(),
    );
    painter.circle_stroke(
        feather_pos,
        5.5,
        Stroke::new(
            if feather_resp.hovered() || feather_resp.dragged() {
                2.0
            } else {
                1.5
            },
            accent,
        ),
    );

    // 3. Handle Rotate di bawah (titik lingkaran fill saja tanpa garis penghubung)
    let rotate_pos = rot_point(center, Vec2::new(0.0, half_h + 20.0), rot_rad);
    let rotate_resp = ui.interact(
        egui::Rect::from_center_size(rotate_pos, Vec2::splat(20.0)),
        ui.id().with(("mask_rotate", cid, active_mask_id)),
        egui::Sense::drag(),
    );
    painter.circle_filled(
        rotate_pos,
        if rotate_resp.hovered() || rotate_resp.dragged() {
            6.0
        } else {
            5.0
        },
        accent,
    );

    // 4. Handle Resize di sudut/tepi (selain Linear)
    let resize_pos = if sel_entry.shape == crate::state::MaskShapeKind::Mirror {
        rot_point(center, Vec2::new(half_w * 0.85, half_h), rot_rad)
    } else {
        rot_point(center, Vec2::new(half_w, half_h), rot_rad)
    };
    let resize_resp = if sel_entry.shape != crate::state::MaskShapeKind::Linear {
        let r = ui.interact(
            egui::Rect::from_center_size(resize_pos, Vec2::splat(20.0)),
            ui.id().with(("mask_resize", cid, active_mask_id)),
            egui::Sense::drag(),
        );
        painter.circle(resize_pos, 5.0, accent, Stroke::new(1.5, Color32::BLACK));
        Some(r)
    } else {
        None
    };

    if feather_resp.hovered() || feather_resp.dragged() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeVertical);
    }
    if feather_resp.dragged() {
        let d = feather_resp.drag_delta();
        let up_dir = rot_dir(Vec2::new(0.0, -1.0), rot_rad);
        feather = (feather + d.dot(up_dir) * 0.5).clamp(0.0, 64.0);
        changed = true;
        hud_label = Some((feather_pos + Vec2::new(0.0, -16.0), format!("Feather {:.0}px", feather)));
    }

    if rotate_resp.hovered() || rotate_resp.dragged() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::Alias);
    }
    if rotate_resp.dragged() {
        if let Some(pos) = rotate_resp.interact_pointer_pos() {
            let cur_angle = (pos - center).y.atan2((pos - center).x);
            let mut new_deg = (cur_angle - std::f32::consts::FRAC_PI_2).to_degrees() - tf.rotation_deg;
            while new_deg > 180.0 {
                new_deg -= 360.0;
            }
            while new_deg < -180.0 {
                new_deg += 360.0;
            }
            mrot = new_deg;
            changed = true;
            hud_label = Some((rotate_pos + Vec2::new(0.0, 18.0), format!("{:.0}°", mrot)));
        }
    }

    if let Some(ref r_resp) = resize_resp {
        if r_resp.hovered() || r_resp.dragged() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeNwSe);
        }
        if r_resp.dragged() {
            let d = r_resp.drag_delta();
            let right_dir = rot_dir(Vec2::new(1.0, 0.0), rot_rad);
            let down_dir = rot_dir(Vec2::new(0.0, 1.0), rot_rad);
            let dx = d.dot(right_dir);
            let dy = d.dot(down_dir);
            if sel_entry.shape != crate::state::MaskShapeKind::Mirror {
                wp = (wp + (dx * px_to_doc / base_w) * 200.0).clamp(10.0, 300.0);
            }
            hp = (hp + (dy * py_to_doc / base_h) * 200.0).clamp(10.0, 300.0);
            changed = true;
            hud_label = Some((resize_pos + Vec2::new(0.0, 16.0), format!("{:.0}% × {:.0}%", wp, hp)));
        }
    }

    if move_resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::Grab);
    }
    if move_resp.dragged() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
        let d = move_resp.drag_delta();
        mx += (d.x * px_to_doc) / tf.scale_x.abs().max(0.1);
        my += (d.y * py_to_doc) / tf.scale_y.abs().max(0.1);
        changed = true;
    }

    if let Some((pos, text)) = hud_label {
        let hud_rect = egui::Rect::from_center_size(pos, Vec2::new(86.0, 18.0));
        painter.rect_filled(
            hud_rect,
            CornerRadius::same(9),
            Color32::from_rgba_unmultiplied(15, 15, 22, 220),
        );
        painter.text(
            pos,
            egui::Align2::CENTER_CENTER,
            text,
            egui::FontId::monospace(10.0),
            Color32::WHITE,
        );
    }

    if changed {
        actions.set_clip_mask = Some(crate::state::ClipMaskParams {
            track_idx: t_idx,
            clip_id: cid,
            mask_id: Some(active_mask_id),
            shape: sel_entry.shape,
            mode: sel_entry.mode,
            inverted: sel_entry.inverted,
            feather,
            x: mx,
            y: my,
            width_pct: wp,
            height_pct: hp,
            rotation_deg: mrot,
            opacity: mop / 100.0,
        });
    }

    true
}
