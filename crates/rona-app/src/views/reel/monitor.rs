use crate::components::button::{icon_button, symbol_button, ButtonSize, IconButtonSize};
use crate::components::gizmo::draw_selection_gizmo;
use crate::components::icons::Icon;
use crate::state::{ReelActions, ReelUiState};
use crate::theme;
use egui::{Color32, CornerRadius, Mesh, Pos2, RichText, Stroke, Vec2};
use rona_core::{ResolvedNodeBody, RonaBody};
use rona_reel::ReelWorkspace;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, OnceLock};

fn cached_workspace_font_bytes(workspace: &ReelWorkspace) -> Vec<Arc<Vec<u8>>> {
    static FONT_DISK_CACHE: OnceLock<Mutex<HashMap<String, Arc<Vec<u8>>>>> = OnceLock::new();
    let cache = FONT_DISK_CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    workspace
        .root
        .fonts
        .iter()
        .filter_map(|f| {
            if !f.rel_path.is_empty() {
                let bundled_key = format!("__bundled:{}", f.rel_path);
                if let Some(bytes) = workspace.bundled_assets.get(&f.rel_path) {
                    if let Ok(guard) = cache.lock() {
                        if let Some(arc) = guard.get(&bundled_key) {
                            if arc.len() == bytes.len() {
                                return Some(Arc::clone(arc));
                            }
                        }
                    }
                    let arc = Arc::new(bytes.clone());
                    if let Ok(mut guard) = cache.lock() {
                        if guard.len() >= 64 {
                            guard.clear();
                        }
                        guard.insert(bundled_key, Arc::clone(&arc));
                    }
                    return Some(arc);
                }
                if let Ok(guard) = cache.lock() {
                    if let Some(arc) = guard.get(&f.rel_path) {
                        return Some(Arc::clone(arc));
                    }
                }
                if let Ok(bytes) = std::fs::read(&f.rel_path) {
                    let arc = Arc::new(bytes);
                    if let Ok(mut guard) = cache.lock() {
                        if guard.len() >= 64 {
                            guard.clear();
                        }
                        guard.insert(f.rel_path.clone(), Arc::clone(&arc));
                    }
                    return Some(arc);
                }
            }
            let fam_key = format!("__sys:{}|{}|{}", f.family, f.weight >= 600, f.italic);
            if let Ok(guard) = cache.lock() {
                if let Some(arc) = guard.get(&fam_key) {
                    return Some(Arc::clone(arc));
                }
            }
            let bytes = rona_render::load_font_family_bytes(&f.family, f.weight >= 600, f.italic)?;
            let arc = Arc::new(bytes);
            if let Ok(mut guard) = cache.lock() {
                if guard.len() >= 64 {
                    guard.clear();
                }
                guard.insert(fam_key, Arc::clone(&arc));
            }
            Some(arc)
        })
        .collect()
}

struct MonitorPreviewFrameProvider {
    asset_id: uuid::Uuid,
    rgba: Arc<Vec<u8>>,
    doc_w: u32,
    doc_h: u32,
    w: u32,
    h: u32,
    content_w: u32,
    content_h: u32,
    transition_pair: Option<(uuid::Uuid, uuid::Uuid, u32, u32, Arc<Vec<u8>>, Arc<Vec<u8>>)>,
}

impl rona_render::FrameProvider for MonitorPreviewFrameProvider {
    fn sample_video_frame(
        &mut self,
        asset_id: uuid::Uuid,
        _media_time: f64,
        _width: u32,
        _height: u32,
    ) -> Option<Vec<u8>> {
        (asset_id == self.asset_id).then(|| (*self.rgba).clone())
    }

    fn sample_video_frame_shared(
        &mut self,
        asset_id: uuid::Uuid,
        _media_time: f64,
        _width: u32,
        _height: u32,
    ) -> Option<Arc<Vec<u8>>> {
        (asset_id == self.asset_id).then(|| Arc::clone(&self.rgba))
    }

    fn sample_video_frame_fit(
        &mut self,
        asset_id: uuid::Uuid,
        _media_time: f64,
        width: u32,
        height: u32,
        fit: rona_core::MediaFit,
    ) -> Option<Arc<Vec<u8>>> {
        if asset_id != self.asset_id {
            return None;
        }
        let sw_u = self.w.max(1) as usize;
        let sh_u = self.h.max(1) as usize;
        if self.rgba.len() < sw_u * sh_u * 4 {
            return None;
        }
        if width == self.w
            && height == self.h
            && matches!(fit, rona_core::MediaFit::Contain)
        {
            return Some(Arc::clone(&self.rgba));
        }

        // Ambil sub-area aktif (tanpa letterbox padding dari decoder) agar Cover/Fill/None akurat
        let (act_x, act_y, act_w, act_h) = if self.content_w > 0 && self.content_h > 0 {
            let mw = self.content_w as f32;
            let mh = self.content_h as f32;
            let fit_s = (sw_u as f32 / mw).min(sh_u as f32 / mh);
            let aw = (mw * fit_s).round().clamp(2.0, sw_u as f32) as usize;
            let ah = (mh * fit_s).round().clamp(2.0, sh_u as f32) as usize;
            ((sw_u - aw) / 2, (sh_u - ah) / 2, aw, ah)
        } else {
            (0, 0, sw_u, sh_u)
        };

        let dw = width.max(1) as usize;
        let dh = height.max(1) as usize;
        let src_w = act_w as f32;
        let src_h = act_h as f32;
        let (scale_x, scale_y, ox, oy) = match fit {
            rona_core::MediaFit::Fill => (dw as f32 / src_w, dh as f32 / src_h, 0.0, 0.0),
            rona_core::MediaFit::Cover => {
                let s = (dw as f32 / src_w).max(dh as f32 / src_h);
                (
                    s,
                    s,
                    (dw as f32 - src_w * s) * 0.5,
                    (dh as f32 - src_h * s) * 0.5,
                )
            }
            rona_core::MediaFit::None => {
                let nat_w = if self.content_w > 0 {
                    self.content_w as f32
                } else {
                    src_w
                };
                let nat_h = if self.content_h > 0 {
                    self.content_h as f32
                } else {
                    src_h
                };
                let doc_w = self.doc_w.max(1) as f32;
                let doc_h = self.doc_h.max(1) as f32;
                let target_w = nat_w * (dw as f32 / doc_w);
                let target_h = nat_h * (dh as f32 / doc_h);
                (
                    target_w / src_w,
                    target_h / src_h,
                    (dw as f32 - target_w) * 0.5,
                    (dh as f32 - target_h) * 0.5,
                )
            }
            rona_core::MediaFit::Contain => {
                let s = (dw as f32 / src_w).min(dh as f32 / src_h);
                (
                    s,
                    s,
                    (dw as f32 - src_w * s) * 0.5,
                    (dh as f32 - src_h * s) * 0.5,
                )
            }
        };

        let mut out = vec![0u8; dw * dh * 4];
        for y in 0..dh {
            let sy = ((y as f32 - oy) / scale_y).round() as i32;
            if sy < 0 || sy >= act_h as i32 {
                continue;
            }
            let src_row = act_y + sy as usize;
            for x in 0..dw {
                let sx = ((x as f32 - ox) / scale_x).round() as i32;
                if sx < 0 || sx >= act_w as i32 {
                    continue;
                }
                let src_col = act_x + sx as usize;
                let si = (src_row * sw_u + src_col) * 4;
                let di = (y * dw + x) * 4;
                out[di..di + 4].copy_from_slice(&self.rgba[si..si + 4]);
            }
        }
        Some(Arc::new(out))
    }

    fn sample_transition_pair(
        &mut self,
        target_a: Option<uuid::Uuid>,
        target_b: Option<uuid::Uuid>,
        timeline_time: f64,
        width: u32,
        height: u32,
    ) -> Option<(Vec<u8>, Vec<u8>)> {
        self.sample_transition_pair_shared(target_a, target_b, timeline_time, width, height)
            .map(|(a, b)| ((*a).clone(), (*b).clone()))
    }

    fn sample_transition_pair_shared(
        &mut self,
        target_a: Option<uuid::Uuid>,
        target_b: Option<uuid::Uuid>,
        _timeline_time: f64,
        width: u32,
        height: u32,
    ) -> Option<(Arc<Vec<u8>>, Arc<Vec<u8>>)> {
        let (ca_id, cb_id, pw, ph, buf_a, buf_b) = self.transition_pair.as_ref()?;
        if let Some(ta) = target_a {
            if ta != *ca_id {
                return None;
            }
        }
        if let Some(tb) = target_b {
            if tb != *cb_id {
                return None;
            }
        }
        let dw = width.max(1) as usize;
        let dh = height.max(1) as usize;
        let sw = (*pw).max(1) as usize;
        let sh = (*ph).max(1) as usize;
        if dw == sw && dh == sh {
            return Some((Arc::clone(buf_a), Arc::clone(buf_b)));
        }
        let scale_nearest = |src: &[u8]| -> Arc<Vec<u8>> {
            if src.len() < sw * sh * 4 {
                return Arc::new(vec![0u8; dw * dh * 4]);
            }
            let mut out = vec![0u8; dw * dh * 4];
            for y in 0..dh {
                let sy = (y * sh / dh).min(sh - 1);
                for x in 0..dw {
                    let sx = (x * sw / dw).min(sw - 1);
                    let si = (sy * sw + sx) * 4;
                    let di = (y * dw + x) * 4;
                    out[di..di + 4].copy_from_slice(&src[si..si + 4]);
                }
            }
            Arc::new(out)
        };
        Some((scale_nearest(buf_a), scale_nearest(buf_b)))
    }
}

#[derive(Default, Clone, Copy)]
struct CanvasDragState {
    active_clip: Option<(usize, uuid::Uuid)>,
    is_resize: bool,
    resize_axis: u8, // 0 = uniform corner, 1 = left/right (scale_x), 2 = top/bottom (scale_y)
    is_rotate: bool,
    start_scale: f32,
    start_scale_x: f32,
    start_scale_y: f32,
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

    if !ui.ctx().egui_wants_keyboard_input() && ui.input(|i| i.key_pressed(egui::Key::Escape)) {
        ui_state.monitor_gizmo_active = false;
        ui_state.mask_gizmo_active = false;
    }

    // Geser area kerja saat mouse klik kiri ditahan di luar kanvas (atau drag tengah)
    let pan_resp = ui.interact(
        viewport_rect,
        ui.id().with("preview_viewport_pan"),
        egui::Sense::click_and_drag(),
    );
    if pan_resp.clicked() {
        ui_state.monitor_gizmo_active = false;
        ui_state.mask_gizmo_active = false;
        actions.deselect_clip = true;
    }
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

    let asset_paths: Arc<HashMap<uuid::Uuid, PathBuf>> = ui
        .ctx()
        .data(|d| d.get_temp::<Arc<HashMap<uuid::Uuid, PathBuf>>>(egui::Id::new("rona_asset_paths")))
        .unwrap_or_default();
    let preview_rgba_opt: Option<(u32, u32, Arc<Vec<u8>>)> = ui
        .ctx()
        .data(|d| {
            d.get_temp::<Option<(u32, u32, Arc<Vec<u8>>)>>(egui::Id::new("rona_preview_rgba"))
        })
        .flatten();
    let raw_preview_opt: Option<(uuid::Uuid, u32, u32, u32, u32, Arc<Vec<u8>>)> = ui
        .ctx()
        .data(|d| {
            d.get_temp::<Option<(uuid::Uuid, u32, u32, u32, u32, Arc<Vec<u8>>)>>(egui::Id::new(
                "rona_raw_preview_frame",
            ))
        })
        .flatten();
    let raw_transition_pair_opt: Option<(
        uuid::Uuid,
        uuid::Uuid,
        u32,
        u32,
        Arc<Vec<u8>>,
        Arc<Vec<u8>>,
    )> = ui
        .ctx()
        .data(|d| {
            d.get_temp::<Option<(
                uuid::Uuid,
                uuid::Uuid,
                u32,
                u32,
                Arc<Vec<u8>>,
                Arc<Vec<u8>>,
            )>>(egui::Id::new("rona_raw_transition_pair"))
        })
        .flatten();
    let transition_gpu_rendered: bool = ui
        .ctx()
        .data(|d| d.get_temp::<bool>(egui::Id::new("rona_transition_gpu_rendered")))
        .unwrap_or(false);
    let gpu_preview_opt: Option<Arc<Mutex<crate::gpu_preview::ZeroCopyGpuPreview>>> = ui
        .ctx()
        .data(|d| {
            d.get_temp::<Arc<Mutex<crate::gpu_preview::ZeroCopyGpuPreview>>>(egui::Id::new(
                "rona_zero_copy_gpu",
            ))
        });

    let painter = ui.painter_at(rect);
    let canvas_bg_opt = workspace
        .root
        .canvas
        .as_ref()
        .and_then(|c| c.background.as_ref());
    let bg_color = match canvas_bg_opt {
        Some(rona_core::CanvasBackground::Paint(rona_core::Paint::Solid(hex))) => {
            crate::components::color_picker::parse_hex_color32(hex)
        }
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

    // Jalur Unified Single-Pass Zero-Copy WYSIWYG: otomatis aktif saat proyek memakai fitur lintas-track
    // (Track 1 BlendMode != Normal, Track >= 4, atau ShaderEffect) sehingga preview 100% identik dengan Export.
    // Jalur Unified Single-Pass Zero-Copy WYSIWYG: aktif untuk semua klip, Track 0, background, dan transisi
    // selama GPU preview tersedia sehingga monitor 100% satu pintu dengan Export.
    let use_unified_zero_copy = gpu_preview_opt.is_some() && !transition_gpu_rendered;

    let mut interactables: Vec<(usize, usize, uuid::Uuid, egui::Rect, f32, f32, f32)> = Vec::new();
    let mut unified_rendered = false;
    if use_unified_zero_copy {
        if let Some(gpu) = gpu_preview_opt.as_ref() {
            use std::hash::{Hash, Hasher};
            let ppp = ui.ctx().pixels_per_point();
            let out_w = (full_canvas_rect.width() * ppp)
                .round()
                .clamp(64.0, (doc_w_f as u32).min(1280) as f32) as u32;
            let out_h = ((out_w as f32 * (doc_h_f / doc_w_f)).round() as u32).max(2);
            let t_bucket = (workspace.current_time * workspace.fps().max(1) as f64).round() as i64;
            let mut uh = std::collections::hash_map::DefaultHasher::new();
            0x55u8.hash(&mut uh);
            t_bucket.hash(&mut uh);
            out_w.hash(&mut uh);
            out_h.hash(&mut uh);
            workspace.root.children.len().hash(&mut uh);
            if let Some((aid, pw, ph, cw, ch, ref prgba)) = raw_preview_opt {
                aid.hash(&mut uh);
                pw.hash(&mut uh);
                ph.hash(&mut uh);
                cw.hash(&mut uh);
                ch.hash(&mut uh);
                (Arc::as_ptr(prgba) as usize).hash(&mut uh);
            }
            if let Some((ca_id, cb_id, tpw, tph, ref ba, ref bb)) = raw_transition_pair_opt {
                ca_id.hash(&mut uh);
                cb_id.hash(&mut uh);
                tpw.hash(&mut uh);
                tph.hash(&mut uh);
                (Arc::as_ptr(ba) as usize).hash(&mut uh);
                (Arc::as_ptr(bb) as usize).hash(&mut uh);
            }
            if let Ok(canvas_bytes) = serde_json::to_vec(&workspace.root.canvas) {
                canvas_bytes.hash(&mut uh);
            }
            for track in &workspace.root.children {
                track.id.hash(&mut uh);
                track.timing.visible.hash(&mut uh);
                track.timing.solo.hash(&mut uh);
                track.children.len().hash(&mut uh);
                for c in &track.children {
                    c.id.hash(&mut uh);
                    c.timing.visible.hash(&mut uh);
                    c.timing.solo.hash(&mut uh);
                    c.timing.start.to_bits().hash(&mut uh);
                    c.timing.duration.map(f64::to_bits).hash(&mut uh);
                    if let Ok(b) = serde_json::to_vec(&c.placement) {
                        b.hash(&mut uh);
                    }
                    if let Ok(b) = serde_json::to_vec(&c.style) {
                        b.hash(&mut uh);
                    }
                    if let Ok(b) = serde_json::to_vec(&c.body) {
                        b.hash(&mut uh);
                    }
                    if let Ok(b) = serde_json::to_vec(&c.anim) {
                        b.hash(&mut uh);
                    }
                    if let Ok(b) = serde_json::to_vec(&c.children) {
                        b.hash(&mut uh);
                    }
                }
            }
            let unified_key = uh.finish();
            if let Ok(mut guard) = gpu.lock() {
                let cached_tex = guard
                    .get_cached_slot("reel_unified_frame", unified_key, out_w, out_h)
                    .map(|(id, _, _)| id);
                let tex_id_opt = if let Some(tid) = cached_tex {
                    Some(tid)
                } else {
                    let plan = workspace.evaluate_at(workspace.current_time);
                    let font_bufs = cached_workspace_font_bytes(workspace);
                    let font_refs: Vec<&[u8]> = font_bufs.iter().map(|v| v.as_slice()).collect();
                    let mut frame_prov = if raw_preview_opt.is_some() || raw_transition_pair_opt.is_some() {
                        let (aid, pw, ph, cw, ch, rgba) = raw_preview_opt
                            .as_ref()
                            .map(|(a, w, h, cw, ch, buf)| (*a, *w, *h, *cw, *ch, Arc::clone(buf)))
                            .unwrap_or_else(|| (uuid::Uuid::nil(), 1, 1, 1, 1, Arc::new(Vec::new())));
                        Some(MonitorPreviewFrameProvider {
                            asset_id: aid,
                            doc_w: doc_w_f as u32,
                            doc_h: doc_h_f as u32,
                            w: pw,
                            h: ph,
                            content_w: cw,
                            content_h: ch,
                            rgba,
                            transition_pair: raw_transition_pair_opt.clone(),
                        })
                    } else {
                        None
                    };
                    let bg_override = if plan.background.is_some() {
                        None
                    } else {
                        Some("#000000")
                    };
                    guard
                        .render_plan_slot(
                            "reel_unified_frame",
                            unified_key,
                            &plan,
                            doc_w_f as u32,
                            doc_h_f as u32,
                            out_w,
                            out_h,
                            bg_override,
                            &ui_state.elements,
                            &asset_paths,
                            &workspace.bundled_assets,
                            &font_refs,
                            frame_prov
                                .as_mut()
                                .map(|p| p as &mut dyn rona_render::FrameProvider),
                        )
                        .map(|(id, _, _)| id)
                };
                if let Some(tex_id) = tex_id_opt {
                    let inner = full_canvas_rect.shrink(1.0);
                    let up = painter.with_clip_rect(inner);
                    up.image(
                        tex_id,
                        inner,
                        egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                        Color32::WHITE,
                    );
                    unified_rendered = true;
                }
            }
        }
    }

    if !unified_rendered {
    match canvas_bg_opt {
        Some(rona_core::CanvasBackground::BlurredSource { .. }) => {
            if let Some(bg_tex) = preview_bg_texture {
                let inner = full_canvas_rect.shrink(1.0);
                let bg_p = painter.with_clip_rect(inner);
                bg_p.image(
                    bg_tex.id(),
                    inner,
                    egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                    Color32::WHITE,
                );
            }
        }
        Some(
            bg @ (rona_core::CanvasBackground::Paint(
                rona_core::Paint::LinearGradient { .. } | rona_core::Paint::RadialGradient { .. },
            )
            | rona_core::CanvasBackground::Image { .. }
            | rona_core::CanvasBackground::Video { .. }),
        ) => {
            use std::hash::{Hash, Hasher};
            let bg_out_w = (full_canvas_rect.width().round() as u32).clamp(64, 512);
            let bg_out_h = ((bg_out_w as f32 * (doc_h_f / doc_w_f)).round() as u32).max(1);
            let bg_json = serde_json::to_string(bg).unwrap_or_default();
            let mut bh = std::collections::hash_map::DefaultHasher::new();
            0xB6u8.hash(&mut bh);
            bg_json.hash(&mut bh);
            bg_out_w.hash(&mut bh);
            bg_out_h.hash(&mut bh);
            asset_paths.len().hash(&mut bh);
            if matches!(bg, rona_core::CanvasBackground::Video { .. }) {
                let bg_bucket = (workspace.current_time * workspace.fps().max(1) as f64).round() as i64;
                bg_bucket.hash(&mut bh);
            }
            let bg_key = bh.finish();
            let make_bg_plan = || {
                let bg_root = rona_core::Rona::new(
                    rona_core::RonaKind::Project,
                    "__canvas_bg",
                    rona_core::RonaBody::Empty,
                )
                .with_canvas(rona_core::CanvasSpec {
                    width: doc_w_f as u32,
                    height: doc_h_f as u32,
                    fps: workspace.fps(),
                    background: Some(bg.clone()),
                });
                rona_core::evaluate_rona(&bg_root, workspace.current_time, &HashMap::new())
            };
            let bg_tex_id_opt = gpu_preview_opt
                .as_ref()
                .and_then(|gpu| {
                    let bg_plan = make_bg_plan();
                    let mut guard = gpu.lock().ok()?;
                    guard
                        .render_plan_slot(
                            "reel_canvas_bg",
                            bg_key,
                            &bg_plan,
                            doc_w_f as u32,
                            doc_h_f as u32,
                            bg_out_w,
                            bg_out_h,
                            None,
                            &ui_state.elements,
                            &asset_paths,
                            &workspace.bundled_assets,
                            &[],
                            None,
                        )
                        .map(|(id, _, _)| id)
                })
                .or_else(|| {
                    get_or_insert_monitor_texture(
                        ui.ctx(),
                        bg_key,
                        || format!("reel_canvas_bg_{bg_key}"),
                        || {
                            let bg_plan = make_bg_plan();
                            let rgba = rona_render::render_plan_rgba_scaled_with_assets(
                                &bg_plan,
                                doc_w_f as u32,
                                doc_h_f as u32,
                                bg_out_w,
                                bg_out_h,
                                None,
                                &ui_state.elements,
                                &asset_paths,
                                &workspace.bundled_assets,
                                &[],
                                None,
                            )
                            .ok()?;
                            Some((
                                egui::ColorImage::from_rgba_unmultiplied(
                                    [bg_out_w as usize, bg_out_h as usize],
                                    &rgba,
                                ),
                                doc_w_f,
                                doc_h_f,
                            ))
                        },
                    )
                    .map(|(id, _, _)| id)
                });
            if let Some(bg_tex_id) = bg_tex_id_opt {
                let inner = full_canvas_rect.shrink(1.0);
                let bg_p = painter.with_clip_rect(inner);
                bg_p.image(
                    bg_tex_id,
                    inner,
                    egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                    Color32::WHITE,
                );
            }
        }
        _ => {}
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

            if let Some((kind, p, dir_deg)) = active_tr.filter(|_| !transition_gpu_rendered) {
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

            // Gambar klip sebelumnya (A) terlebih dahulu saat berada di dalam transisi non-GPU
            if !transition_gpu_rendered {
                if let Some(prev_tex) = preview_prev_texture {
                    if active_tr.is_some() && out_alpha > 0.005 {
                        let (a_sx, a_sy, a_px, a_py, a_rot_deg, a_op) = if let Some(tf) = prev_tf {
                            (tf.scale_x, tf.scale_y, tf.x, tf.y, tf.rotation_deg, tf.opacity)
                        } else {
                            (v_sx, v_sy, v_px, v_py, v_rot_deg, v_opacity)
                        };
                        let (ac_l, ac_r, ac_t, ac_b) = active_tr_info
                            .as_ref()
                            .and_then(|tr| tr.clip_a_id)
                            .and_then(|id| workspace.track(1)?.children.iter().find(|c| c.id == id))
                            .and_then(|vc| vc.style.crop)
                            .map(|c| {
                                (
                                    c.left.clamp(0.0, 0.49),
                                    c.right.clamp(0.0, 0.49),
                                    c.top.clamp(0.0, 0.49),
                                    c.bottom.clamp(0.0, 0.49),
                                )
                            })
                            .unwrap_or((0.0, 0.0, 0.0, 0.0));
                        let aw = (inner.width() * a_sx * out_scale).abs();
                        let ah = (inner.height() * a_sy * out_scale).abs();
                        let acenter = inner.center()
                            + egui::vec2(
                                a_px * (full_canvas_rect.width() / vid_doc_w) + out_dx,
                                a_py * (full_canvas_rect.height() / vid_doc_h),
                            );
                        let full_arect = egui::Rect::from_center_size(acenter, Vec2::new(aw, ah));
                        let arect = egui::Rect::from_min_max(
                            egui::pos2(
                                full_arect.min.x + ac_l * full_arect.width(),
                                full_arect.min.y + ac_t * full_arect.height(),
                            ),
                            egui::pos2(
                                full_arect.max.x - ac_r * full_arect.width(),
                                full_arect.max.y - ac_b * full_arect.height(),
                            ),
                        );
                        let (au0, au1) = if a_sx < 0.0 {
                            (1.0 - ac_l, ac_r)
                        } else {
                            (ac_l, 1.0 - ac_r)
                        };
                        let (av0, av1) = if a_sy < 0.0 {
                            (1.0 - ac_t, ac_b)
                        } else {
                            (ac_t, 1.0 - ac_b)
                        };
                        let a_uv = egui::Rect {
                            min: egui::pos2(au0, av0),
                            max: egui::pos2(au1, av1),
                        };
                        let a_tint = Color32::from_white_alpha(
                            (a_op * out_alpha).clamp(0.0, 1.0).mul_add(255.0, 0.0).round() as u8,
                        );
                        let ap = painter.with_clip_rect(inner);
                        paint_rotated_uv_quad(
                            &ap,
                            prev_tex.id(),
                            arect,
                            a_uv,
                            a_tint,
                            a_rot_deg.to_radians(),
                            full_arect.center(),
                        );
                    }
                }
            }

            let primary_clip_for_crop = active_tr_info
                .as_ref()
                .and_then(|tr| tr.clip_b_id)
                .and_then(|id| workspace.track(1)?.children.iter().find(|c| c.id == id))
                .or_else(|| active_video_clip.map(|(_, vc)| vc));
            let (crop_l, crop_r, crop_t, crop_b) = if transition_gpu_rendered {
                (0.0, 0.0, 0.0, 0.0)
            } else {
                primary_clip_for_crop
                    .and_then(|vc| vc.style.crop)
                    .map(|c| {
                        (
                            c.left.clamp(0.0, 0.49),
                            c.right.clamp(0.0, 0.49),
                            c.top.clamp(0.0, 0.49),
                            c.bottom.clamp(0.0, 0.49),
                        )
                    })
                    .unwrap_or((0.0, 0.0, 0.0, 0.0))
            };
            let (eff_sx, eff_sy, eff_px, eff_py, eff_rot_deg, eff_op) = if transition_gpu_rendered {
                (1.0_f32, 1.0_f32, 0.0_f32, 0.0_f32, 0.0_f32, 1.0_f32)
            } else {
                (v_sx, v_sy, v_px, v_py, v_rot_deg, v_opacity)
            };
            let base_vw = (inner.width() * eff_sx * tr_scale).abs();
            let base_vh = (inner.height() * eff_sy * tr_scale).abs();
            let raw_u0 = tr_uv.min.x + crop_l * (tr_uv.max.x - tr_uv.min.x);
            let raw_u1 = tr_uv.max.x - crop_r * (tr_uv.max.x - tr_uv.min.x);
            let raw_v0 = tr_uv.min.y + crop_t * (tr_uv.max.y - tr_uv.min.y);
            let raw_v1 = tr_uv.max.y - crop_b * (tr_uv.max.y - tr_uv.min.y);
            let (u0, u1) = if eff_sx < 0.0 {
                (raw_u1, raw_u0)
            } else {
                (raw_u0, raw_u1)
            };
            let (v0, v1) = if eff_sy < 0.0 {
                (raw_v1, raw_v0)
            } else {
                (raw_v0, raw_v1)
            };
            let uv_cropped = egui::Rect {
                min: egui::pos2(u0, v0),
                max: egui::pos2(u1, v1),
            };
            let vcenter = inner.center()
                + egui::vec2(
                    eff_px * (full_canvas_rect.width() / vid_doc_w) + tr_dx,
                    eff_py * (full_canvas_rect.height() / vid_doc_h),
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
                (eff_op * tr_alpha).clamp(0.0, 1.0).mul_add(255.0, 0.0).round() as u8,
            );
            if tr_alpha > 0.005 {
                paint_rotated_uv_quad(
                    &vp,
                    tex.id(),
                    vrect,
                    uv_cropped,
                    v_tint,
                    eff_rot_deg.to_radians(),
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
                format!("{}×{}", doc_w_f.round() as u32, doc_h_f.round() as u32),
                egui::FontId::proportional(11.0),
                Color32::from_rgb(0xa1, 0xa1, 0xaa),
            );
        }

        // Kumpulkan bounding box untuk live controller
        if let Some((t_idx, vid, vrect, vs, vpx, vpy)) = video_box {
            interactables.push((t_idx, 0, vid, vrect, vs, vpx, vpy));
        }

        // Render overlay Track 0 secara Pure Rona (evaluasi `evaluate_rona` tiap frame, rasterisasi di-cache di GPU)
        let any_track_solo_ov = workspace.root.children.iter().any(|tr| tr.timing.solo);
        if let Some(overlay_track) = workspace
            .track(0)
            .filter(|tr| tr.timing.visible && (!any_track_solo_ov || tr.timing.solo))
        {
            let t = workspace.current_time;
            let has_active_overlay = overlay_track
                .children
                .iter()
                .any(|c| rona_reel::clip_contains_time(c, t));

            let canvas = workspace.root.canvas.clone().unwrap_or_default();
            let doc_w = canvas.width.max(1) as f32;
            let doc_h = canvas.height.max(1) as f32;
            let canvas_fps = canvas.fps.clamp(1, 120) as f64;
            let px_ratio = full_canvas_rect.width() / doc_w;
            let mut font_bufs_opt: Option<Vec<Arc<Vec<u8>>>> = None;

            if has_active_overlay {
                let plan = rona_core::evaluate_rona(overlay_track, t, &HashMap::new());

                let has_custom_blend = plan.items.iter().any(|i| {
                    i.opacity > 0.004
                        && (i.style.blend_mode != rona_core::BlendMode::Normal
                            || matches!(i.body, ResolvedNodeBody::Transition { .. }))
                });
                if has_custom_blend {
                    let font_bufs = font_bufs_opt.get_or_insert_with(|| {
                        cached_workspace_font_bytes(workspace)
                    });
                    let font_refs: Vec<&[u8]> = font_bufs.iter().map(|v| v.as_slice()).collect();
                    let ppp = ui.ctx().pixels_per_point().max(1.0);
                    let max_w = (doc_w as u32).min(1440).max(64);
                    let out_w = ((full_canvas_rect.width() * ppp).round() as u32).clamp(64, max_w);
                    let out_h = ((out_w as f32 * (doc_h / doc_w)).round() as u32).max(1);
                    use std::hash::{Hash, Hasher};
                    let mut h = std::collections::hash_map::DefaultHasher::new();
                    0xB1u8.hash(&mut h);
                    ((t * canvas_fps).round() as i64).hash(&mut h);
                    out_w.hash(&mut h);
                    out_h.hash(&mut h);
                    if let Some((pw, ph, ref prgba)) = preview_rgba_opt {
                        pw.hash(&mut h);
                        ph.hash(&mut h);
                        (prgba.as_ptr() as usize).hash(&mut h);
                        prgba.len().hash(&mut h);
                    }
                    plan.items.len().hash(&mut h);
                    for it in &plan.items {
                        it.node_id.hash(&mut h);
                        it.world_x.to_bits().hash(&mut h);
                        it.world_y.to_bits().hash(&mut h);
                        it.scale_x.to_bits().hash(&mut h);
                        it.scale_y.to_bits().hash(&mut h);
                        it.rotation_deg.to_bits().hash(&mut h);
                        it.opacity.to_bits().hash(&mut h);
                        (it.style.blend_mode as u8).hash(&mut h);
                        if let Ok(style_json) = serde_json::to_string(&it.style) {
                            style_json.hash(&mut h);
                        }
                        format!("{:?}", &it.body).hash(&mut h);
                    }
                    let key = h.finish();
                    let build_blend_composite = || {
                        // Komposit Track 1 (video frame aktif) di bawah Track 0 agar Multiply/Screen/Overlay menyatu akurat
                        let mut composite_plan = plan.clone();
                        let mut provider_opt: Option<MonitorPreviewFrameProvider> = None;
                        if let Some((pw, ph, ref prgba)) = preview_rgba_opt {
                            let synth_asset_id = uuid::Uuid::from_u128(0x524F_4E41_5052_4556);
                            let mut base_node = rona_core::Rona::new(
                                rona_core::RonaKind::Element,
                                "__track1_base",
                                rona_core::RonaBody::Video {
                                    asset_id: Some(synth_asset_id),
                                    src: rona_core::Bindable::Static(String::new()),
                                    width: doc_w,
                                    height: doc_h,
                                    fit: rona_core::MediaFit::Fill,
                                    in_point: 0.0,
                                    freeze_frame: None,
                                    speed: 1.0,
                                    volume: 0.0,
                                    muted: true,
                                    loop_media: false,
                                    reversed: false,
                                },
                            );
                            if let Some((_, vclip)) = active_video_clip {
                                if !transition_gpu_rendered {
                                    let vtf = rona_reel::eval_clip_anim(vclip, t);
                                    base_node.placement.x = vtf.x;
                                    base_node.placement.y = vtf.y;
                                    base_node.placement.scale_x = vtf.scale_x;
                                    base_node.placement.scale_y = vtf.scale_y;
                                    base_node.placement.rotation_deg = vtf.rotation_deg;
                                    base_node.style.opacity = vtf.opacity;
                                    base_node.style.crop = vclip.style.crop;
                                }
                            }
                            let base_plan =
                                rona_core::evaluate_rona(&base_node, 0.0, &HashMap::new());
                            if let Some(mut base_item) = base_plan.items.into_iter().next() {
                                base_item.z_index = -1000;
                                composite_plan.items.insert(0, base_item);
                                provider_opt = Some(MonitorPreviewFrameProvider {
                                    asset_id: synth_asset_id,
                                    rgba: Arc::clone(prgba),
                                    doc_w: doc_w_f as u32,
                                    doc_h: doc_h_f as u32,
                                    w: pw,
                                    h: ph,
                                    content_w: pw,
                                    content_h: ph,
                                    transition_pair: None,
                                });
                            }
                        }
                        (composite_plan, provider_opt)
                    };
                    let blend_tex_id_opt = gpu_preview_opt
                        .as_ref()
                        .and_then(|gpu| {
                            let (composite_plan, mut provider_opt) = build_blend_composite();
                            let frames_arg = provider_opt
                                .as_mut()
                                .map(|p| p as &mut dyn rona_render::FrameProvider);
                            let mut guard = gpu.lock().ok()?;
                            guard
                                .render_plan_slot(
                                    "reel_blend_ov",
                                    key,
                                    &composite_plan,
                                    doc_w as u32,
                                    doc_h as u32,
                                    out_w,
                                    out_h,
                                    None,
                                    &ui_state.elements,
                                    &asset_paths,
                                    &workspace.bundled_assets,
                                    &font_refs,
                                    frames_arg,
                                )
                                .map(|(id, _, _)| id)
                        })
                        .or_else(|| {
                            get_or_insert_monitor_texture(
                                ui.ctx(),
                                key,
                                || format!("reel_blend_ov_{key}"),
                                || {
                                    let (composite_plan, mut provider_opt) =
                                        build_blend_composite();
                                    let frames_arg = provider_opt
                                        .as_mut()
                                        .map(|p| p as &mut dyn rona_render::FrameProvider);
                                    let rgba = rona_render::render_plan_rgba_scaled_with_assets(
                                        &composite_plan,
                                        doc_w as u32,
                                        doc_h as u32,
                                        out_w,
                                        out_h,
                                        None,
                                        &ui_state.elements,
                                        &asset_paths,
                                        &workspace.bundled_assets,
                                        &font_refs,
                                        frames_arg,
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
                            )
                            .map(|(id, _, _)| id)
                        });
                    if let Some(tex_id) = blend_tex_id_opt {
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
                            ..
                        } => {
                            let Some(el) = ui_state.elements.iter().find(|e| e.manifest.id == *target_id)
                            else {
                                continue;
                            };
                            let font_bufs = font_bufs_opt.get_or_insert_with(|| {
                                cached_workspace_font_bytes(workspace)
                            });
                            let font_refs: Vec<&[u8]> =
                                font_bufs.iter().map(|v| v.as_slice()).collect();

                            // Rasterisasi ComponentRef pada bounding box lokalnya sendiri (2x supersampled
                            // mengikuti ukuran layar & zoom) agar setajam Teks Baru di level zoom berapa pun.
                            let cw_u = el.manifest.canvas.width.max(1);
                            let ch_u = el.manifest.canvas.height.max(1);
                            let cw_f = cw_u as f32;
                            let ch_f = ch_u as f32;
                            let ratio_scale = el.root.placement.resolve_scale_in(cw_f, doc_w);
                            let (rx_off, ry_off) = el.root.placement.resolve_offset_in(doc_w, doc_h);
                            let comp_doc_w = (cw_f * ratio_scale).max(1.0);
                            let comp_doc_h = (ch_f * ratio_scale).max(1.0);
                            let full_w = comp_doc_w * item.scale_x.abs() * px_ratio;
                            let full_h = comp_doc_h * item.scale_y.abs() * px_ratio;

                            let ppp = ui.ctx().pixels_per_point().max(1.0);
                            // Kuantisasi ukuran target ke kelipatan 64px agar zoom halus tidak men-thrash tekstur
                            let desired_w = (full_w * ppp * 2.0).clamp(256.0, 2048.0);
                            let out_w = (((desired_w / 64.0).ceil() as u32) * 64).clamp(256, 2048);
                            let out_h = ((out_w as f32 * (ch_f / cw_f)).round() as u32).clamp(1, 2048);

                            use std::hash::{Hash, Hasher};
                            let mut ch = std::collections::hash_map::DefaultHasher::new();
                            0xC4u8.hash(&mut ch);
                            item.node_id.hash(&mut ch);
                            target_id.hash(&mut ch);
                            ((item.local_time * canvas_fps).round() as i64).hash(&mut ch);
                            out_w.hash(&mut ch);
                            out_h.hash(&mut ch);
                            el.manifest.id.hash(&mut ch);
                            if let Ok(style_json) = serde_json::to_string(&item.style) {
                                style_json.hash(&mut ch);
                            }
                            format!("{:?}", &item.body).hash(&mut ch);
                            let ckey = ch.finish();

                            let make_local_comp = || {
                                let mut local_pkg = el.clone();
                                local_pkg.root.placement.x_ratio = None;
                                local_pkg.root.placement.y_ratio = None;
                                local_pkg.root.placement.width_ratio = None;
                                let mut local_item = item.clone();
                                local_item.world_x = 0.0;
                                local_item.world_y = 0.0;
                                local_item.scale_x = 1.0;
                                local_item.scale_y = 1.0;
                                local_item.rotation_deg = 0.0;
                                local_item.skew_x = 0.0;
                                local_item.skew_y = 0.0;
                                local_item.opacity = 1.0;
                                local_item.anchor_x = 0.5;
                                local_item.anchor_y = 0.5;
                                let plan = rona_core::RenderPlan {
                                    time: item.local_time,
                                    background: None,
                                    items: vec![local_item],
                                    audio_items: Vec::new(),
                                };
                                (vec![local_pkg], plan)
                            };

                            let comp_slot_name = format!("reel_comp_{}", item.node_id);
                            let comp_tex_id_opt = gpu_preview_opt
                                .as_ref()
                                .and_then(|gpu| {
                                    let (local_els, single_plan) = make_local_comp();
                                    let mut guard = gpu.lock().ok()?;
                                    guard
                                        .render_plan_slot(
                                            &comp_slot_name,
                                            ckey,
                                            &single_plan,
                                            cw_u,
                                            ch_u,
                                            out_w,
                                            out_h,
                                            None,
                                            &local_els,
                                            &asset_paths,
                                            &workspace.bundled_assets,
                                            &font_refs,
                                            None,
                                        )
                                        .map(|(id, _, _)| id)
                                })
                                .or_else(|| {
                                    get_or_insert_monitor_texture(
                                        ui.ctx(),
                                        ckey,
                                        || format!("reel_comp_{ckey}"),
                                        || {
                                            let (local_els, single_plan) = make_local_comp();
                                            let rgba =
                                                rona_render::render_plan_rgba_scaled_with_assets(
                                                    &single_plan,
                                                    cw_u,
                                                    ch_u,
                                                    out_w,
                                                    out_h,
                                                    None,
                                                    &local_els,
                                                    &asset_paths,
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
                                                comp_doc_w,
                                                comp_doc_h,
                                            ))
                                        },
                                    )
                                    .map(|(id, _, _)| id)
                                });
                            if let Some(tex_id) = comp_tex_id_opt {
                                let cl = item.transform.clip_left.clamp(0.0, 1.0);
                                let cr = item.transform.clip_right.clamp(cl, 1.0);
                                let ct = item.transform.clip_top.clamp(0.0, 1.0);
                                let cb = item.transform.clip_bottom.clamp(ct, 1.0);
                                if cr - cl > 0.002 && cb - ct > 0.002 {
                                    let anchor_dx = (item.anchor_x - 0.5) * full_w;
                                    let anchor_dy = (item.anchor_y - 0.5) * full_h;
                                    let pivot = egui::pos2(
                                        full_canvas_rect.center().x + (rx_off + item.world_x) * px_ratio - anchor_dx,
                                        full_canvas_rect.center().y + (ry_off + item.world_y) * px_ratio - anchor_dy,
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
                        _ => {
                            let font_bufs = font_bufs_opt.get_or_insert_with(|| {
                                cached_workspace_font_bytes(workspace)
                            });
                            let font_refs: Vec<&[u8]> =
                                font_bufs.iter().map(|v| v.as_slice()).collect();
                            if let Some((tex_id, tw_doc, th_doc)) = cached_static_item_tex(
                                ui.ctx(),
                                item,
                                &ui_state.elements,
                                &asset_paths,
                                &workspace.bundled_assets,
                                &font_refs,
                            ) { 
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
                    RonaBody::Text(doc) => {
                        let shown = doc.plain_text();
                        let fam = doc.font_family.as_str();
                        let font_bufs = font_bufs_opt.get_or_insert_with(|| {
                            cached_workspace_font_bytes(workspace)
                        });
                        let font_refs: Vec<&[u8]> =
                            font_bufs.iter().map(|v| v.as_slice()).collect();
                        let m = rona_render::measure_text_layout(
                            &rona_render::TextStyleSpec {
                                text: &shown,
                                font_family: if fam.trim().is_empty() { "Default" } else { fam },
                                font_size: doc.font_size,
                                line_height: doc.line_height,
                                font_weight: doc.font_weight,
                                italic: doc.italic,
                                align: doc.align,
                                wrap_width: doc.wrap_width,
                                color_rgba: [255, 255, 255, 255],
                            },
                            &font_refs,
                        );
                        let (bg_px, bg_py) = doc
                            .background
                            .as_ref()
                            .map(|bg| (bg.padding_x * 2.0, bg.padding_y * 2.0))
                            .unwrap_or((16.0, 12.0));
                        let st_pad = doc.stroke.as_ref().map(|s| s.width * 2.0).unwrap_or(0.0);
                        let w = (m.width.max(doc.font_size * 0.6) + bg_px + st_pad).max(64.0);
                        let h = (m.height.max(doc.font_size) + bg_py + st_pad).max(32.0);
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
                let anchor_dx = -(clip.placement.anchor_x - 0.5) * bw;
                let anchor_dy = -(clip.placement.anchor_y - 0.5) * bh;
                let center = egui::pos2(
                    full_canvas_rect.center().x + (rx_off + tf.x) * px_ratio + anchor_dx,
                    full_canvas_rect.center().y + (ry_off + tf.y) * px_ratio + anchor_dy,
                );
                let bbox = egui::Rect::from_center_size(center, Vec2::new(bw, bh));
                interactables.push((0, c_idx, clip.id, bbox, tf.scale_x, tf.x, tf.y));
            }
        }

    } else {
        collect_unified_interactables(
            workspace,
            ui_state,
            full_canvas_rect,
            doc_w_f,
            doc_h_f,
            &mut interactables,
        );
    } // end if !unified_rendered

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

#[allow(dead_code)]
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
    asset_paths: &HashMap<uuid::Uuid, PathBuf>,
    bundled_assets: &HashMap<String, Vec<u8>>,
    custom_fonts: &[&[u8]],
) -> Option<(egui::TextureId, f32, f32)> {
    use std::hash::{Hash, Hasher};

    let (tight_w, tight_h) = match &item.body {
        ResolvedNodeBody::Text(doc) => {
            let plain = doc.plain_text();
            let fam = doc.font_family.as_str();
            let m = rona_render::measure_text_layout(
                &rona_render::TextStyleSpec {
                    text: &plain,
                    font_family: if fam.trim().is_empty() { "Default" } else { fam },
                    font_size: doc.font_size,
                    line_height: doc.line_height,
                    font_weight: doc.font_weight,
                    italic: doc.italic,
                    align: doc.align,
                    wrap_width: doc.wrap_width,
                    color_rgba: [255, 255, 255, 255],
                },
                custom_fonts,
            );
            let pad_x = doc.background.as_ref().map(|bg| bg.padding_x * 2.0).unwrap_or(24.0);
            let pad_y = doc.background.as_ref().map(|bg| bg.padding_y * 2.0).unwrap_or(20.0);
            let st_pad = doc.stroke.as_ref().map(|s| s.width * 4.0).unwrap_or(0.0);
            let w = (m.width.max(doc.font_size * 0.6) + pad_x + st_pad + 24.0).max(120.0);
            let h = (m.height.max(doc.font_size) + pad_y + st_pad + 24.0).max(doc.font_size * 1.6);
            (w, h)
        }
        ResolvedNodeBody::Rect { width, height, .. } => (width + 64.0, height + 64.0),
        ResolvedNodeBody::Circle { radius, .. } => (radius * 2.0 + 64.0, radius * 2.0 + 64.0),
        ResolvedNodeBody::Ellipse { rx, ry, .. } => (rx * 2.0 + 64.0, ry * 2.0 + 64.0),
        ResolvedNodeBody::Polygon { radius, .. } => (radius * 2.0 + 64.0, radius * 2.0 + 64.0),
        ResolvedNodeBody::Image { width, height, .. }
        | ResolvedNodeBody::Video { width, height, .. } => (width + 64.0, height + 64.0),
        ResolvedNodeBody::Line { x1, y1, x2, y2, .. } => (
            (x2 - x1).abs().max(64.0) + 64.0,
            (y2 - y1).abs().max(64.0) + 64.0,
        ),
        _ => (1024.0, 1024.0),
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
    asset_paths.len().hash(&mut hasher);
    bundled_assets.len().hash(&mut hasher);
    // Sertakan seluruh style (filters, masks, shadows, strokes, crop, corner_radius, adjust) dan body JSON (termasuk gradient stops)
    if let Ok(style_json) = serde_json::to_string(&item.style) {
        style_json.hash(&mut hasher);
    }
    if let Ok(filters_json) = serde_json::to_string(&item.filters) {
        filters_json.hash(&mut hasher);
    }
    format!("{:?}", &static_item.body).hash(&mut hasher);
    match &static_item.body {
        ResolvedNodeBody::Text(doc) => {
            doc.font_family.hash(&mut hasher);
            doc.font_size.to_bits().hash(&mut hasher);
            doc.font_weight.hash(&mut hasher);
            doc.italic.hash(&mut hasher);
            doc.letter_spacing.to_bits().hash(&mut hasher);
            doc.line_height.to_bits().hash(&mut hasher);
            (doc.align as u8).hash(&mut hasher);
            doc.wrap_width.map(f32::to_bits).hash(&mut hasher);
            doc.ellipsis.hash(&mut hasher);
            doc.text_reveal.to_bits().hash(&mut hasher);
            doc.fill.primary_hex().hash(&mut hasher);
            if let Some(st) = &doc.stroke {
                st.paint.primary_hex().hash(&mut hasher);
                st.width.to_bits().hash(&mut hasher);
            }
            if let Some(bg) = &doc.background {
                bg.paint.primary_hex().hash(&mut hasher);
                bg.corner_radius.to_bits().hash(&mut hasher);
                (bg.mode as u8).hash(&mut hasher);
                bg.padding_x.to_bits().hash(&mut hasher);
                bg.padding_y.to_bits().hash(&mut hasher);
            }
            doc.spans.len().hash(&mut hasher);
            for sp in &doc.spans {
                sp.text.hash(&mut hasher);
                sp.fill.primary_hex().hash(&mut hasher);
                sp.font_family.hash(&mut hasher);
                sp.font_size.to_bits().hash(&mut hasher);
                sp.font_weight.hash(&mut hasher);
                sp.italic.hash(&mut hasher);
                sp.underline.hash(&mut hasher);
                sp.strikethrough.hash(&mut hasher);
                sp.scale.to_bits().hash(&mut hasher);
                sp.active_progress.to_bits().hash(&mut hasher);
                if let Some(hl) = &sp.highlight {
                    hl.primary_hex().hash(&mut hasher);
                }
                if let Some(st) = &sp.stroke {
                    st.paint.primary_hex().hash(&mut hasher);
                    st.width.to_bits().hash(&mut hasher);
                }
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
            let rgba = rona_render::render_plan_rgba_scaled_with_assets(
                &plan,
                doc_w,
                doc_h,
                out_w,
                out_h,
                None,
                elements,
                asset_paths,
                bundled_assets,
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
            let cur_tf = workspace
                .find_clip(cid)
                .map(|(_, c)| rona_reel::eval_clip_anim(c, workspace.current_time));
            let cur_rot = cur_tf.as_ref().map(|tf| tf.rotation_deg).unwrap_or(0.0);
            let cur_sx = cur_tf.as_ref().map(|tf| tf.scale_x).unwrap_or(scale);
            let cur_sy = cur_tf.as_ref().map(|tf| tf.scale_y).unwrap_or(scale);
            let gz = draw_selection_gizmo(ui, painter, bbox, cur_rot, ("reel_gizmo", cid));
            if gz.delete_clicked {
                actions.remove_clip = true;
            }
            if gz.duplicate_clicked {
                actions.duplicate_clip = true;
            }
            if gz.rotate_resp.drag_started() {
                if let Some(pos) = gz.rotate_resp.interact_pointer_pos() {
                    let ang = (pos.y - bbox.center().y).atan2(pos.x - bbox.center().x);
                    drag_state = CanvasDragState {
                        active_clip: Some((t_idx, cid)),
                        is_resize: false,
                        resize_axis: 0,
                        is_rotate: true,
                        start_scale: scale,
                        start_scale_x: cur_sx,
                        start_scale_y: cur_sy,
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
                    let mut raw_deg = drag_state.start_rot + delta_deg;
                    while raw_deg > 180.0 {
                        raw_deg -= 360.0;
                    }
                    while raw_deg < -180.0 {
                        raw_deg += 360.0;
                    }
                    // Snap ke sudut lurus (kelipatan 90°: 0°, ±90°, ±180°) bila dalam toleransi 3°
                    let nearest_90 = (raw_deg / 90.0).round() * 90.0;
                    if (raw_deg - nearest_90).abs() < 3.0 {
                        raw_deg = if (nearest_90 + 180.0).abs() < 0.01 { 180.0 } else { nearest_90 };
                    }
                    actions.set_clip_rotation = Some((t_idx, cid, raw_deg));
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
                        resize_axis: 0,
                        is_rotate: false,
                        start_scale: scale,
                        start_scale_x: cur_sx,
                        start_scale_y: cur_sy,
                        start_pos_x: pos_x,
                        start_pos_y: pos_y,
                        start_rot: cur_rot,
                        start_angle: 0.0,
                        anchor_center: bbox.center(),
                        start_dist: pos.distance(bbox.center()).max(8.0),
                    };
                }
            }
            if gz.resize_resp.dragged() && drag_state.is_resize && drag_state.resize_axis == 0 {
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
                drag_state.resize_axis = 0;
            }

            for (edge_resp, axis) in [
                (&gz.left_resp, 1_u8),
                (&gz.right_resp, 1_u8),
                (&gz.top_resp, 2_u8),
                (&gz.bottom_resp, 2_u8),
            ] {
                let horiz = axis == 1;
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
                            resize_axis: axis,
                            is_rotate: false,
                            start_scale: scale,
                            start_scale_x: cur_sx,
                            start_scale_y: cur_sy,
                            start_pos_x: pos_x,
                            start_pos_y: pos_y,
                            start_rot: cur_rot,
                            start_angle: 0.0,
                            anchor_center: bbox.center(),
                            start_dist: d,
                        };
                    }
                }
                if edge_resp.dragged() && drag_state.is_resize && drag_state.resize_axis == axis {
                    if let Some(pos) = edge_resp.interact_pointer_pos() {
                        let cur = crate::components::gizmo::rotated_axis_dist(
                            pos,
                            drag_state.anchor_center,
                            drag_state.start_rot,
                            horiz,
                        )
                        .max(4.0);
                        let ratio = (cur / drag_state.start_dist).clamp(0.1, 8.0);
                        if let Some((_, clip_ref)) = workspace.find_clip(cid) {
                            let mut pl = clip_ref.placement.clone();
                            pl.x = drag_state.start_pos_x;
                            pl.y = drag_state.start_pos_y;
                            if horiz {
                                let sign = if drag_state.start_scale_x < 0.0 { -1.0 } else { 1.0 };
                                pl.scale_x = (drag_state.start_scale_x.abs() * ratio).clamp(0.1, 5.0) * sign;
                                pl.scale_y = drag_state.start_scale_y;
                            } else {
                                let sign = if drag_state.start_scale_y < 0.0 { -1.0 } else { 1.0 };
                                pl.scale_x = drag_state.start_scale_x;
                                pl.scale_y = (drag_state.start_scale_y.abs() * ratio).clamp(0.1, 5.0) * sign;
                            }
                            actions.set_clip_placement = Some((t_idx, cid, pl));
                        }
                    }
                }
                if edge_resp.drag_stopped() {
                    drag_state.active_clip = None;
                    drag_state.is_resize = false;
                    drag_state.resize_axis = 0;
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
                } else if drag_state.is_rotate {
                    let cur_rot = workspace
                        .find_clip(cid)
                        .map(|(_, c)| rona_reel::eval_clip_anim(c, workspace.current_time).rotation_deg)
                        .unwrap_or(0.0);
                    let rem = cur_rot.rem_euclid(90.0);
                    if rem.min(90.0 - rem) < 0.25 {
                        let c = bbox.center();
                        let guide_stroke = Stroke::new(1.0, theme::REEL_INK.gamma_multiply(0.85));
                        painter.line_segment(
                            [Pos2::new(c.x, canvas_rect.top()), Pos2::new(c.x, canvas_rect.bottom())],
                            guide_stroke,
                        );
                        painter.line_segment(
                            [Pos2::new(canvas_rect.left(), c.y), Pos2::new(canvas_rect.right(), c.y)],
                            guide_stroke,
                        );
                    }
                }
                let hud_text = if drag_state.is_resize {
                    format!("{:.0}%", scale * 100.0)
                } else if drag_state.is_rotate {
                    let cur_rot = workspace
                        .find_clip(cid)
                        .map(|(_, c)| rona_reel::eval_clip_anim(c, workspace.current_time).rotation_deg)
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
                        .map(|(_, c)| rona_reel::eval_clip_anim(c, workspace.current_time).rotation_deg)
                        .unwrap_or(0.0);
                    crate::components::gizmo::hit_rotated_rect(*b, rot, pos)
                })
            {
                let (cur_sx, cur_sy, cur_rot) = workspace
                    .find_clip(cid)
                    .map(|(_, c)| {
                        let tf = rona_reel::eval_clip_anim(c, workspace.current_time);
                        (tf.scale_x, tf.scale_y, tf.rotation_deg)
                    })
                    .unwrap_or((s, s, 0.0));
                actions.select_clip = Some((t_idx, c_idx, cid));
                ui_state.monitor_gizmo_active = true;
                ui_state.mask_gizmo_active = false;
                drag_state = CanvasDragState {
                    active_clip: Some((t_idx, cid)),
                    is_resize: false,
                    resize_axis: 0,
                    is_rotate: false,
                    start_scale: s,
                    start_scale_x: cur_sx,
                    start_scale_y: cur_sy,
                    start_pos_x: px,
                    start_pos_y: py,
                    start_rot: cur_rot,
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
                        .map(|(_, c)| rona_reel::eval_clip_anim(c, workspace.current_time).rotation_deg)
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
    let local_t = (workspace.current_time - clip.timing.start)
        .clamp(0.0, rona_reel::clip_duration(clip));
    let min_side = doc_w.min(doc_h) * 0.72;

    let mask_screen_rect = |entry: &crate::views::reel::panels::mask::MaskEntry<'_>| {
        let mtf = rona_reel::eval_clip_anim(entry.node, local_t);
        let (bw, bh) = match entry.shape {
            crate::state::MaskShapeKind::Linear => (doc_w * 0.9, min_side * 0.5),
            crate::state::MaskShapeKind::Mirror => (doc_w * 0.9, min_side * 0.5),
            crate::state::MaskShapeKind::Capsule => (min_side, min_side * 0.65),
            _ => (min_side, min_side),
        };
        let sw = bw * mtf.scale_x * tf.scale_x.abs() * sx_to_scr;
        let sh = bh * mtf.scale_y * tf.scale_y.abs() * sy_to_scr;
        let (sin_c, cos_c) = tf.rotation_deg.to_radians().sin_cos();
        let lx = mtf.x * tf.scale_x.abs();
        let ly = mtf.y * tf.scale_y.abs();
        let rx = lx * cos_c - ly * sin_c;
        let ry = lx * sin_c + ly * cos_c;
        let c = canvas_rect.center()
            + egui::vec2((tf.x + rx) * sx_to_scr, (tf.y + ry) * sy_to_scr);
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
    let mut other_mask_hit = false;
    for entry in &entries {
        if entry.node.id == active_mask_id {
            continue;
        }
        let (r, _, _) = mask_screen_rect(entry);
        let entry_tf = rona_reel::eval_clip_anim(entry.node, local_t);
        let entry_rot = (tf.rotation_deg + entry_tf.rotation_deg).to_radians();
        draw_mask_outline(entry.shape, r, entry_rot, muted_stroke);
        let pick_resp = ui.interact(
            r,
            ui.id().with(("mask_pick", cid, entry.node.id)),
            egui::Sense::click(),
        );
        if pick_resp.hovered() || pick_resp.clicked() || pick_resp.is_pointer_button_down_on() {
            other_mask_hit = true;
        }
        if pick_resp.clicked() {
            ui_state.selected_mask_id = Some(entry.node.id);
        }
    }

    let Some(sel_entry) = entries.iter().find(|e| e.node.id == active_mask_id) else {
        return false;
    };
    let sel_tf = rona_reel::eval_clip_anim(sel_entry.node, local_t);
    let (mask_rect, base_w, base_h) = mask_screen_rect(sel_entry);
    let center = mask_rect.center();
    let total_rot_deg = tf.rotation_deg + sel_tf.rotation_deg;
    let rot_rad = total_rot_deg.to_radians();

    let accent = Color32::from_rgb(0xfb, 0xbf, 0x24);
    draw_mask_outline(sel_entry.shape, mask_rect, rot_rad, Stroke::new(1.5, accent));

    let mut mx = sel_tf.x;
    let mut my = sel_tf.y;
    let mut wp = sel_tf.scale_x * 100.0;
    let mut hp = sel_tf.scale_y * 100.0;
    let mut mrot = sel_tf.rotation_deg;
    let mut feather = if rona_reel::has_prop_keyframes(sel_entry.node, &rona_core::AnimProp::Blur) {
        sel_tf.blur.max(0.0)
    } else {
        sel_entry.feather
    };
    let mop = sel_tf.opacity * 100.0;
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
        let dx_doc = d.x * px_to_doc;
        let dy_doc = d.y * py_to_doc;
        let (sin_inv, cos_inv) = (-tf.rotation_deg).to_radians().sin_cos();
        let local_dx = dx_doc * cos_inv - dy_doc * sin_inv;
        let local_dy = dx_doc * sin_inv + dy_doc * cos_inv;
        mx += local_dx / tf.scale_x.abs().max(0.1);
        my += local_dy / tf.scale_y.abs().max(0.1);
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
            kind: sel_entry.kind,
            feather,
            x: mx,
            y: my,
            width_pct: wp,
            height_pct: hp,
            rotation_deg: mrot,
            opacity: mop / 100.0,
        });
    }

    let any_mask_interact = other_mask_hit
        || move_resp.hovered()
        || move_resp.dragged()
        || move_resp.is_pointer_button_down_on()
        || feather_resp.hovered()
        || feather_resp.dragged()
        || feather_resp.is_pointer_button_down_on()
        || rotate_resp.hovered()
        || rotate_resp.dragged()
        || rotate_resp.is_pointer_button_down_on()
        || resize_resp.as_ref().is_some_and(|r| {
            r.hovered() || r.dragged() || r.is_pointer_button_down_on()
        });

    // Jika pengguna mengklik di area monitor di luar gizmo mask, nonaktifkan gizmo mask
    // agar klik diteruskan ke gizmo seleksi klip biasa.
    if !changed && !any_mask_interact {
        let clicked_outside_mask = ui.input(|i| {
            i.pointer.primary_pressed()
                && i.pointer
                    .interact_pos()
                    .is_some_and(|pos| canvas_rect.contains(pos))
        });
        if clicked_outside_mask {
            ui_state.mask_gizmo_active = false;
            return false;
        }
    }

    true
}

/// Mengumpulkan bounding box klip aktif untuk gizmo seleksi saat jalur unified zero-copy aktif
/// (misalnya ketika klip memiliki mask, filter, bayangan, stroke, blend mode, atau track tambahan).
fn collect_unified_interactables(
    workspace: &ReelWorkspace,
    ui_state: &ReelUiState,
    full_canvas_rect: egui::Rect,
    doc_w: f32,
    doc_h: f32,
    interactables: &mut Vec<(usize, usize, uuid::Uuid, egui::Rect, f32, f32, f32)>,
) {
    let t = workspace.current_time;
    let px_ratio = full_canvas_rect.width() / doc_w.max(1.0);
    let py_ratio = full_canvas_rect.height() / doc_h.max(1.0);
    let any_track_solo = workspace.root.children.iter().any(|tr| tr.timing.solo);
    let mut font_bufs_opt: Option<Vec<Arc<Vec<u8>>>> = None;

    // Urutan dari bawah ke atas (Track 1 video/media, track tambahan >= 3, lalu Track 0 overlay)
    // agar hit-test `iter().rev()` memprioritaskan overlay di atas video.
    let mut track_order: Vec<usize> = Vec::with_capacity(workspace.root.children.len());
    if workspace.root.children.len() > 1 {
        track_order.push(1);
    }
    for idx in 3..workspace.root.children.len() {
        track_order.push(idx);
    }
    if !workspace.root.children.is_empty() {
        track_order.push(0);
    }

    for t_idx in track_order {
        let Some(track) = workspace.track(t_idx) else {
            continue;
        };
        if !track.timing.visible || (any_track_solo && !track.timing.solo) {
            continue;
        }
        let any_clip_solo = track.children.iter().any(|c| c.timing.solo);

        for (c_idx, clip) in track.children.iter().enumerate() {
            if !clip.timing.visible || (any_clip_solo && !clip.timing.solo) {
                continue;
            }
            if matches!(
                clip.body,
                RonaBody::Audio { .. } | RonaBody::Transition { .. } | RonaBody::ShaderEffect { .. }
            ) {
                continue;
            }
            let dur = rona_reel::clip_duration(clip);
            if t < clip.timing.start || t > clip.timing.start + dur {
                continue;
            }

            let tf = rona_reel::eval_clip_anim(clip, t);
            let mut rx_off = 0.0_f32;
            let mut ry_off = 0.0_f32;

            let (bw, bh) = match &clip.body {
                RonaBody::Video { .. } | RonaBody::Image { .. } => {
                    let full_w = (doc_w * tf.scale_x.abs() * px_ratio).max(24.0);
                    let full_h = (doc_h * tf.scale_y.abs() * py_ratio).max(24.0);
                    (full_w, full_h)
                }
                RonaBody::Text(doc) => {
                    let shown = doc.plain_text();
                    let fam = doc.font_family.as_str();
                    let font_bufs = font_bufs_opt
                        .get_or_insert_with(|| cached_workspace_font_bytes(workspace));
                    let font_refs: Vec<&[u8]> = font_bufs.iter().map(|v| v.as_slice()).collect();
                    let m = rona_render::measure_text_layout(
                        &rona_render::TextStyleSpec {
                            text: &shown,
                            font_family: if fam.trim().is_empty() { "Default" } else { fam },
                            font_size: doc.font_size,
                            line_height: doc.line_height,
                            font_weight: doc.font_weight,
                            italic: doc.italic,
                            align: doc.align,
                            wrap_width: doc.wrap_width,
                            color_rgba: [255, 255, 255, 255],
                        },
                        &font_refs,
                    );
                    let (bg_px, bg_py) = doc
                        .background
                        .as_ref()
                        .map(|bg| (bg.padding_x * 2.0, bg.padding_y * 2.0))
                        .unwrap_or((16.0, 12.0));
                    let st_pad = doc.stroke.as_ref().map(|s| s.width * 2.0).unwrap_or(0.0);
                    let w = (m.width.max(doc.font_size * 0.6) + bg_px + st_pad).max(64.0);
                    let h = (m.height.max(doc.font_size) + bg_py + st_pad).max(32.0);
                    (
                        w * tf.scale_x.abs() * px_ratio,
                        h * tf.scale_y.abs() * px_ratio,
                    )
                }
                RonaBody::ComponentRef { target_id, .. } => {
                    if let Some(el) = ui_state.elements.iter().find(|e| e.manifest.id == *target_id)
                    {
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

            let anchor_dx = -(clip.placement.anchor_x - 0.5) * bw;
            let anchor_dy = -(clip.placement.anchor_y - 0.5) * bh;
            let center = egui::pos2(
                full_canvas_rect.center().x + (rx_off + tf.x) * px_ratio + anchor_dx,
                full_canvas_rect.center().y + (ry_off + tf.y) * py_ratio + anchor_dy,
            );
            let mut bbox = egui::Rect::from_center_size(center, Vec2::new(bw, bh));
            if matches!(clip.body, RonaBody::Video { .. } | RonaBody::Image { .. }) {
                if let Some(crop) = clip.style.crop {
                    let cl = crop.left.clamp(0.0, 0.45);
                    let cr = crop.right.clamp(0.0, 0.45);
                    let ct = crop.top.clamp(0.0, 0.45);
                    let cb = crop.bottom.clamp(0.0, 0.45);
                    let w0 = bbox.width();
                    let h0 = bbox.height();
                    bbox = egui::Rect::from_min_max(
                        egui::pos2(bbox.min.x + w0 * cl, bbox.min.y + h0 * ct),
                        egui::pos2(bbox.max.x - w0 * cr, bbox.max.y - h0 * cb),
                    );
                }
            }
            interactables.push((t_idx, c_idx, clip.id, bbox, tf.scale_x, tf.x, tf.y));
        }
    }
}

#[cfg(test)]
mod unified_gizmo_tests {
    use super::*;

    #[test]
    fn unified_path_populates_interactables_for_masked_video_clip() {
        let mut ws = ReelWorkspace::default();
        let mut clip = rona_core::Rona::new(
            rona_core::RonaKind::Clip,
            "Masked Video.mp4",
            RonaBody::Video {
                asset_id: None,
                src: rona_core::Bindable::Static("test.mp4".to_string()),
                width: 1080.0,
                height: 1920.0,
                fit: rona_core::MediaFit::Contain,
                in_point: 0.0,
                speed: 1.0,
                volume: 1.0,
                muted: false,
                freeze_frame: None,
                loop_media: false,
                reversed: false,
            },
        );
        clip.timing.duration = Some(5.0);
        clip.style.masks.push(rona_core::MaskSpec {
            mask_node_id: Some(uuid::Uuid::new_v4()),
            kind: rona_core::MaskKind::Alpha,
            mode: rona_core::MaskCombineMode::default(),
            feather: 0.0,
        });
        let cid = clip.id;
        ws.root.children[1].children.push(clip);
        ws.current_time = 1.0;

        let ui_state = ReelUiState::default();
        let canvas_rect = egui::Rect::from_min_size(egui::pos2(100.0, 50.0), Vec2::new(270.0, 480.0));
        let mut interactables = Vec::new();
        collect_unified_interactables(&ws, &ui_state, canvas_rect, 1080.0, 1920.0, &mut interactables);

        assert_eq!(interactables.len(), 1);
        assert_eq!(interactables[0].2, cid);
        assert!(interactables[0].3.width() > 200.0);
        assert!(interactables[0].3.height() > 400.0);
    }
}
