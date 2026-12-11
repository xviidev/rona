use crate::components::button::{icon_button, symbol_button, ButtonSize, IconButtonSize};
use crate::components::gizmo::draw_selection_gizmo_with_locks;
use crate::components::icons::Icon;
use crate::state::{ReelActions, ReelUiState};
use crate::theme;
use egui::{Color32, CornerRadius, Pos2, RichText, Stroke, Vec2};
use rona_core::RonaBody;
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
            let bytes = crate::theme::with_shared_font_registry(|reg| reg.load_font_family_bytes(&f.family, f.weight >= 600, f.italic))?;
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

type RawOverlayFramesMap = HashMap<uuid::Uuid, (u32, u32, u32, u32, Arc<Vec<u8>>)>;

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
    overlay_frames: Arc<RawOverlayFramesMap>,
}

impl MonitorPreviewFrameProvider {
    fn resolve_source(
        &self,
        asset_id: uuid::Uuid,
    ) -> Option<(u32, u32, u32, u32, &Arc<Vec<u8>>)> {
        if asset_id == self.asset_id && !self.rgba.is_empty() {
            return Some((self.w, self.h, self.content_w, self.content_h, &self.rgba));
        }
        self.overlay_frames
            .get(&asset_id)
            .filter(|(_, _, _, _, buf)| !buf.is_empty())
            .map(|(w, h, cw, ch, buf)| (*w, *h, *cw, *ch, buf))
    }
}

impl rona_render::FrameProvider for MonitorPreviewFrameProvider {
    fn sample_video_frame(
        &mut self,
        asset_id: uuid::Uuid,
        _media_time: f64,
        _width: u32,
        _height: u32,
    ) -> Option<Arc<Vec<u8>>> {
        self.resolve_source(asset_id).map(|(_, _, _, _, buf)| Arc::clone(buf))
    }

    fn sample_video_frame_fit(
        &mut self,
        asset_id: uuid::Uuid,
        _media_time: f64,
        width: u32,
        height: u32,
        fit: rona_core::MediaFit,
    ) -> Option<Arc<Vec<u8>>> {
        let (src_w_u32, src_h_u32, content_w, content_h, src_rgba) = self.resolve_source(asset_id)?;
        let sw_u = src_w_u32.max(1) as usize;
        let sh_u = src_h_u32.max(1) as usize;
        if src_rgba.len() < sw_u * sh_u * 4 {
            return None;
        }
        if width == src_w_u32
            && height == src_h_u32
            && matches!(fit, rona_core::MediaFit::Contain)
        {
            return Some(Arc::clone(src_rgba));
        }

        // Ambil sub-area aktif (tanpa letterbox padding dari decoder) agar Cover/Fill/None akurat
        let (act_x, act_y, act_w, act_h) = if content_w > 0 && content_h > 0 {
            let mw = content_w as f32;
            let mh = content_h as f32;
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
                let nat_w = if content_w > 0 {
                    content_w as f32
                } else {
                    src_w
                };
                let nat_h = if content_h > 0 {
                    content_h as f32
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

        if act_x == 0
            && act_y == 0
            && act_w == sw_u
            && act_h == sh_u
            && dw == sw_u
            && dh == sh_u
            && !matches!(fit, rona_core::MediaFit::None)
        {
            return Some(Arc::clone(src_rgba));
        }
        let inv_sx = 1.0 / scale_x;
        let inv_sy = 1.0 / scale_y;
        let sx_lut: Vec<i32> = (0..dw)
            .map(|x| {
                let sx = ((x as f32 - ox) * inv_sx).round() as i32;
                if sx >= 0 && sx < act_w as i32 {
                    (act_x + sx as usize) as i32
                } else {
                    -1
                }
            })
            .collect();
        let mut out = vec![0u8; dw * dh * 4];
        for y in 0..dh {
            let sy = ((y as f32 - oy) * inv_sy).round() as i32;
            if sy < 0 || sy >= act_h as i32 {
                continue;
            }
            let row_off = (act_y + sy as usize) * sw_u;
            let dst_row = y * dw;
            for (x, &src_col) in sx_lut.iter().enumerate() {
                if src_col < 0 {
                    continue;
                }
                let si = (row_off + src_col as usize) * 4;
                let di = (dst_row + x) * 4;
                out[di..di + 4].copy_from_slice(&src_rgba[si..si + 4]);
            }
        }
        Some(Arc::new(out))
    }

    fn sample_transition_sources(
        &mut self,
        target_a: Option<uuid::Uuid>,
        target_b: Option<uuid::Uuid>,
        _timeline_time: f64,
        width: u32,
        height: u32,
    ) -> Option<(rona_render::TransitionSource, rona_render::TransitionSource)> {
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
            return Some((
                rona_render::TransitionSource::RawRgba(Arc::clone(buf_a)),
                rona_render::TransitionSource::RawRgba(Arc::clone(buf_b)),
            ));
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
        Some((
            rona_render::TransitionSource::RawRgba(scale_nearest(buf_a)),
            rona_render::TransitionSource::RawRgba(scale_nearest(buf_b)),
        ))
    }
}

#[derive(Default, Clone, Copy)]
struct CanvasDragState {
    active_clip: Option<(usize, uuid::Uuid)>,
    is_panning: bool,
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

    // Geser area kerja saat drag tengah atau saat pemutaran berlangsung
    if ui.rect_contains_pointer(viewport_rect)
        && ui.input(|i| i.pointer.middle_down())
        && ui_state.preview_zoom > 1.0
    {
        ui_state.preview_pan += ui.input(|i| i.pointer.delta());
        ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
    }
    if workspace.is_playing {
        let pan_resp = ui.interact(
            viewport_rect,
            ui.scope_id().with("preview_viewport_pan"),
            egui::Sense::click_and_drag(),
        );
        if pan_resp.dragged() {
            ui_state.preview_pan += pan_resp.drag_delta();
            ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
        } else if pan_resp.hovered() && ui_state.preview_zoom > 1.0 {
            ui.ctx().set_cursor_icon(egui::CursorIcon::Grab);
        }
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
        .data(|d| d.get_temp::<Arc<HashMap<uuid::Uuid, PathBuf>>>(egui::Id::unique("rona_asset_paths")))
        .unwrap_or_default();
    let _preview_rgba_opt: Option<(u32, u32, Arc<Vec<u8>>)> = ui
        .ctx()
        .data(|d| {
            d.get_temp::<Option<(u32, u32, Arc<Vec<u8>>)>>(egui::Id::unique("rona_preview_rgba"))
        })
        .flatten();
    let raw_preview_opt: Option<(uuid::Uuid, u32, u32, u32, u32, Arc<Vec<u8>>)> = ui
        .ctx()
        .data(|d| {
            d.get_temp::<Option<(uuid::Uuid, u32, u32, u32, u32, Arc<Vec<u8>>)>>(egui::Id::unique(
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
            )>>(egui::Id::unique("rona_raw_transition_pair"))
        })
        .flatten();
    let raw_overlay_frames: Arc<RawOverlayFramesMap> = ui
        .ctx()
        .data(|d| {
            d.get_temp::<Arc<RawOverlayFramesMap>>(egui::Id::unique("rona_raw_overlay_frames"))
        })
        .unwrap_or_else(|| Arc::new(HashMap::new()));
    let transition_gpu_rendered: bool = ui
        .ctx()
        .data(|d| d.get_temp::<bool>(egui::Id::unique("rona_transition_gpu_rendered")))
        .unwrap_or(false);
    let gpu_preview_opt: Option<Arc<Mutex<crate::gpu_preview::ZeroCopyGpuPreview>>> = ui
        .ctx()
        .data(|d| {
            d.get_temp::<Arc<Mutex<crate::gpu_preview::ZeroCopyGpuPreview>>>(egui::Id::unique(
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
    let _ = (preview_texture, preview_prev_texture, preview_bg_texture, transition_gpu_rendered);
    let use_unified_zero_copy = gpu_preview_opt.is_some();

    let mut interactables: Vec<(usize, usize, uuid::Uuid, egui::Rect, f32, f32, f32)> = Vec::new();
    let mut unified_rendered = false;
    if use_unified_zero_copy {
        if let Some(gpu) = gpu_preview_opt.as_ref() {
            use std::hash::{Hash, Hasher};
            let ppp = ui.ctx().pixels_per_point();
            let (out_w, out_h) = if workspace.is_playing {
                if let Some((_, pw, ph, _, _, _)) = raw_preview_opt {
                    (pw.max(64), ph.max(64))
                } else {
                    let max_long = (doc_w_f.max(doc_h_f)).min(960.0);
                    let target_w = (full_canvas_rect.width() * ppp).clamp(64.0, max_long);
                    let target_h = target_w * (doc_h_f / doc_w_f);
                    let scale = if target_h > max_long { max_long / target_h } else { 1.0 };
                    (
                        (target_w * scale).round().max(2.0) as u32,
                        (target_h * scale).round().max(2.0) as u32,
                    )
                }
            } else {
                let max_long = (doc_w_f.max(doc_h_f)).min(1280.0);
                let target_w = (full_canvas_rect.width() * ppp).clamp(64.0, max_long);
                let target_h = target_w * (doc_h_f / doc_w_f);
                let scale = if target_h > max_long { max_long / target_h } else { 1.0 };
                (
                    (target_w * scale).round().max(2.0) as u32,
                    (target_h * scale).round().max(2.0) as u32,
                )
            };
            let t_bucket = (workspace.current_time * workspace.fps().max(1) as f64).round() as i64;
            let mut uh = std::collections::hash_map::DefaultHasher::new();
            0x55u8.hash(&mut uh);
            t_bucket.hash(&mut uh);
            out_w.hash(&mut uh);
            out_h.hash(&mut uh);
            workspace.root.children.len().hash(&mut uh);
            workspace.root.script.hash(&mut uh);
            if !workspace.input_values.is_empty() {
                let mut keys: Vec<&String> = workspace.input_values.keys().collect();
                keys.sort();
                for k in keys {
                    k.hash(&mut uh);
                    if let Some(v) = workspace.input_values.get(k) {
                        v.to_string().hash(&mut uh);
                    }
                }
            }
            if let Some((aid, pw, ph, cw, ch, ref prgba)) = raw_preview_opt {
                aid.hash(&mut uh);
                pw.hash(&mut uh);
                ph.hash(&mut uh);
                cw.hash(&mut uh);
                ch.hash(&mut uh);
                (Arc::as_ptr(prgba) as usize).hash(&mut uh);
            }
            for (oaid, (opw, oph, ocw, och, ref orgba)) in raw_overlay_frames.iter() {
                oaid.hash(&mut uh);
                opw.hash(&mut uh);
                oph.hash(&mut uh);
                ocw.hash(&mut uh);
                och.hash(&mut uh);
                (Arc::as_ptr(orgba) as usize).hash(&mut uh);
            }
            if let Some((ca_id, cb_id, tpw, tph, ref ba, ref bb)) = raw_transition_pair_opt {
                ca_id.hash(&mut uh);
                cb_id.hash(&mut uh);
                tpw.hash(&mut uh);
                tph.hash(&mut uh);
                (Arc::as_ptr(ba) as usize).hash(&mut uh);
                (Arc::as_ptr(bb) as usize).hash(&mut uh);
            }
            struct HashWriter<'a, H: Hasher>(&'a mut H);
            impl<H: Hasher> std::io::Write for HashWriter<'_, H> {
                #[inline]
                fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
                    self.0.write(buf);
                    Ok(buf.len())
                }
                #[inline]
                fn flush(&mut self) -> std::io::Result<()> {
                    Ok(())
                }
            }
            let _ = serde_json::to_writer(HashWriter(&mut uh), &workspace.root.canvas);
            let cur_t = workspace.current_time;
            for track in &workspace.root.children {
                track.id.hash(&mut uh);
                track.visible.hash(&mut uh);
                if !track.visible {
                    continue;
                }
                for c in &track.children {
                    if !c.visible {
                        continue;
                    }
                    let dur = rona_reel::clip_duration(c);
                    if cur_t < c.timing.start - 0.05 || cur_t > c.timing.start + dur + 0.05 {
                        continue;
                    }
                    c.id.hash(&mut uh);
                    c.timing.start.to_bits().hash(&mut uh);
                    c.timing.duration.map(f64::to_bits).hash(&mut uh);
                    let _ = serde_json::to_writer(HashWriter(&mut uh), &c.placement);
                    let _ = serde_json::to_writer(HashWriter(&mut uh), &c.style);
                    let _ = serde_json::to_writer(HashWriter(&mut uh), &c.body);
                    let _ = serde_json::to_writer(HashWriter(&mut uh), &c.anim);
                    let _ = serde_json::to_writer(HashWriter(&mut uh), &c.children);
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
                    let (aid, pw, ph, cw, ch, rgba) = raw_preview_opt
                        .as_ref()
                        .map(|(a, w, h, cw, ch, buf)| (*a, *w, *h, *cw, *ch, Arc::clone(buf)))
                        .unwrap_or_else(|| (uuid::Uuid::nil(), 1, 1, 1, 1, Arc::new(Vec::new())));
                    let mut frame_prov = Some(MonitorPreviewFrameProvider {
                        asset_id: aid,
                        doc_w: doc_w_f as u32,
                        doc_h: doc_h_f as u32,
                        w: pw,
                        h: ph,
                        content_w: cw,
                        content_h: ch,
                        rgba,
                        transition_pair: raw_transition_pair_opt.clone(),
                        overlay_frames: Arc::clone(&raw_overlay_frames),
                    });
                    let bg_override = if plan.background.is_some() {
                        None
                    } else {
                        Some("#000000")
                    };
                    let store = rona_render::AssetStore::empty()
                        .with_elements(&ui_state.elements)
                        .with_asset_paths(&asset_paths)
                        .with_bundled_assets(&workspace.bundled_assets)
                        .with_custom_fonts(&font_refs);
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
                            &store,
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

    let _ = unified_rendered;

        // Live controller: seleksi + geser + resize dari sudut langsung di canvas (sembunyikan saat play)
        if !workspace.is_playing {
            collect_unified_interactables(
                workspace,
                ui_state,
                full_canvas_rect,
                doc_w_f,
                doc_h_f,
                &mut interactables,
            );
            let gizmo_painter = ui.painter_at(viewport_rect);
            handle_live_canvas_controller(
                ui,
                &gizmo_painter,
                viewport_rect,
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
                        let prev_interact_y = ui.spacing().interact_size.y;
                        ui.spacing_mut().interact_size.y = 30.0;
                        ui.horizontal(|ui| {
                            ui.spacing_mut().interact_size.y = prev_interact_y;
                            ui.spacing_mut().item_spacing.x = 6.0;

                            ui.add(
                                egui::Label::new(
                                    RichText::new(format!(
                                        "{} / {}",
                                        format_timecode(workspace.current_time),
                                        format_timecode(workspace.duration())
                                    ))
                                    .monospace()
                                    .size(11.5)
                                    .color(theme::MUTED_FOREGROUND),
                                )
                                .selectable(false),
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
                                Icon::Maximize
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

fn handle_live_canvas_controller(
    ui: &mut egui::Ui,
    painter: &egui::Painter,
    viewport_rect: egui::Rect,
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

    let drag_id = egui::Id::unique("reel_canvas_live_ctrl");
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

    let resp = ui.interact(viewport_rect, drag_id, egui::Sense::click_and_drag());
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
            let (script_root_for_tf, _, script_locks_sel) = if workspace.root.script.is_some() {
                rona_core::resolve_rona_script_state(
                    &workspace.root,
                    workspace.current_time,
                    &workspace.input_values,
                    &[],
                    None,
                )
            } else {
                (None, std::collections::HashMap::new(), std::collections::HashMap::new())
            };
            let sel_locks = script_locks_sel.get(&cid).copied().unwrap_or_default();
            let cur_tf = script_root_for_tf
                .as_ref()
                .and_then(|sr| {
                    sr.children
                        .iter()
                        .find_map(|tr| tr.children.iter().find(|c| c.id == cid))
                })
                .or_else(|| workspace.find_clip(cid).map(|(_, c)| c))
                .map(|c| rona_reel::eval_clip_anim(c, workspace.current_time));
            let cur_rot = cur_tf.as_ref().map(|tf| tf.rotation_deg).unwrap_or(0.0);
            let cur_sx = cur_tf.as_ref().map(|tf| tf.scale_x).unwrap_or(scale);
            let cur_sy = cur_tf.as_ref().map(|tf| tf.scale_y).unwrap_or(scale);
            let gz = draw_selection_gizmo_with_locks(
                ui,
                painter,
                bbox,
                cur_rot,
                sel_locks,
                ("reel_gizmo", cid),
            );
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
                        is_panning: false,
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
                        is_panning: false,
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
                            is_panning: false,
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
            let selected_hit = if ui_state.monitor_gizmo_active {
                selected.filter(|&(_, _, cid, b, _, _, _)| {
                    let rot = workspace
                        .find_clip(cid)
                        .map(|(_, c)| rona_reel::eval_clip_anim(c, workspace.current_time).rotation_deg)
                        .unwrap_or(0.0);
                    crate::components::gizmo::hit_rotated_rect(b, rot, pos)
                })
            } else {
                None
            };
            let hit = selected_hit.or_else(|| {
                interactables
                    .iter()
                    .rev()
                    .find(|(_, _, cid, b, _, _, _)| {
                        let rot = workspace
                            .find_clip(*cid)
                            .map(|(_, c)| {
                                rona_reel::eval_clip_anim(c, workspace.current_time).rotation_deg
                            })
                            .unwrap_or(0.0);
                        crate::components::gizmo::hit_rotated_rect(*b, rot, pos)
                    })
                    .copied()
            });
            if let Some((t_idx, c_idx, cid, bbox, s, px, py)) = hit {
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
                    is_panning: false,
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
            } else {
                drag_state = CanvasDragState {
                    is_panning: true,
                    ..Default::default()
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
        if drag_state.is_panning {
            if ui_state.preview_zoom > 1.0 {
                ui_state.preview_pan += resp.drag_delta();
                ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
            }
        } else if let Some((t_idx, cid)) = drag_state.active_clip {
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
                    let drag_locks = if workspace.root.script.is_some() {
                        rona_core::resolve_rona_script_state(
                            &workspace.root,
                            workspace.current_time,
                            &std::collections::HashMap::new(),
                            &[],
                            None,
                        )
                        .2
                        .get(&cid)
                        .copied()
                        .unwrap_or_default()
                    } else {
                        rona_core::ScriptTransformLocks::default()
                    };
                    if drag_locks.x {
                        nx = drag_state.start_pos_x;
                    }
                    if drag_locks.y {
                        ny = drag_state.start_pos_y;
                    }
                    if !(drag_locks.x && drag_locks.y) {
                        actions.transform_clip = Some((t_idx, cid, drag_state.start_scale, nx, ny));
                    }
                }
            }
        }
    }

    if resp.drag_stopped() {
        drag_state.active_clip = None;
        drag_state.is_panning = false;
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
            ui.scope_id().with(("mask_pick", cid, entry.node.id)),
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
        ui.scope_id().with(("mask_move", cid, active_mask_id)),
        egui::Sense::drag(),
    );
    painter.circle_filled(center, 3.5, accent);

    // 2. Handle Feather di atas (lingkaran stroke saja tanpa fill & tanpa garis penghubung)
    let feather_pos = rot_point(center, Vec2::new(0.0, -(half_h + 20.0)), rot_rad);
    let feather_resp = ui.interact(
        egui::Rect::from_center_size(feather_pos, Vec2::splat(20.0)),
        ui.scope_id().with(("mask_feather", cid, active_mask_id)),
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
        ui.scope_id().with(("mask_rotate", cid, active_mask_id)),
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
            ui.scope_id().with(("mask_resize", cid, active_mask_id)),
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
    let (script_root_opt, _) = if workspace.root.script.is_some() {
        rona_core::resolve_rona_script_tree(
            &workspace.root,
            t,
            &std::collections::HashMap::new(),
            &[],
            None,
        )
    } else {
        (None, std::collections::HashMap::new())
    };
    let eval_root = script_root_opt.as_ref().unwrap_or(&workspace.root);
    let px_ratio = full_canvas_rect.width() / doc_w.max(1.0);
    let py_ratio = full_canvas_rect.height() / doc_h.max(1.0);
    let mut font_bufs_opt: Option<Vec<Arc<Vec<u8>>>> = None;

    // Urutan dari bawah ke atas (Track 1 video/media, track tambahan >= 3, lalu Track 0 overlay)
    // agar hit-test `iter().rev()` memprioritaskan overlay di atas video.
    let mut track_order: Vec<usize> = Vec::with_capacity(eval_root.children.len());
    if eval_root.children.len() > 1 {
        track_order.push(1);
    }
    for idx in 3..eval_root.children.len() {
        track_order.push(idx);
    }
    if !eval_root.children.is_empty() {
        track_order.push(0);
    }

    for t_idx in track_order {
        let Some(track) = eval_root.children.get(t_idx) else {
            continue;
        };
        if !track.visible {
            continue;
        }

        for (c_idx, clip) in track.children.iter().enumerate() {
            if !clip.visible {
                continue;
            }
            if rona_reel::is_compound_clip(clip)
                || matches!(
                    clip.body,
                    RonaBody::Audio { .. } | RonaBody::Transition { .. } | RonaBody::ShaderEffect { .. } | RonaBody::Adjustment
                )
            {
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
                    let font_bufs = font_bufs_opt
                        .get_or_insert_with(|| cached_workspace_font_bytes(workspace));
                    let font_refs: Vec<&[u8]> = font_bufs.iter().map(|v| v.as_slice()).collect();
                    let (w, h) = crate::theme::with_shared_font_registry(|reg| {
                        for &b in &font_refs {
                            reg.load_font_bytes(b);
                        }
                        rona_render::text::layout::measure_text_doc_bounds(
                            doc,
                            clip.placement.width,
                            clip.placement.height,
                            reg,
                        )
                    });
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
            keep_mask_visible: false,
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

    #[test]
    fn script_init_added_rect_in_reel_renders_in_overlay_track_and_is_gizmo_controllable() {
        let mut ws = ReelWorkspace::default();
        ws.root.script = Some(
            r##"
            fn init() {
                rona.node.add("rect", { name: "kotak_script", x: 0, y: 0, width: 320, height: 180, fill: "#3B82F6" })
            }
            "##
            .to_string(),
        );
        let init_res = rona_core::run_script_init_force(&mut ws.root).expect("init should pass");
        assert!(init_res.ran);
        assert_eq!(ws.root.children[0].children.len(), 1);
        let rect_id = ws.root.children[0].children[0].id;

        let ui_state = ReelUiState::default();
        let canvas_rect = egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(540.0, 960.0));
        let mut interactables = Vec::new();
        collect_unified_interactables(&ws, &ui_state, canvas_rect, 1080.0, 1920.0, &mut interactables);

        assert_eq!(interactables.len(), 1);
        assert_eq!(interactables[0].0, 0, "rect harus berada di Track 0 (Overlay)");
        assert_eq!(interactables[0].2, rect_id);
        assert!(interactables[0].3.width() > 100.0);
        assert!(interactables[0].3.height() > 60.0);
    }
}
