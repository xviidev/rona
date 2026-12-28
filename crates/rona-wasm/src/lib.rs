//! `rona-wasm` — Zero-CPU WebGPU runtime for **Evetry Studio Web**.
//!
//! Menggunakan `rona_studio::StudioCore` yang persis sama dengan Desktop (Tauri v2)
//! di atas `rona-core` + `rona-viewport::ViewportSession` + `rona-render::SurfacePresenter`,
//! terikat langsung ke HTML `<canvas>` WebGPU `wgpu::Surface` tanpa Canvas 2D dan tanpa CPU readback.

use rona_core::{Bindable, Content, Frame, Length, MediaFit, Node, SizeSpec};
use rona_render::{GpuExternalFrameStore, RenderConfig, SurfacePresenter};
use rona_studio::{parse_hex_rgba_srgb, StudioCore, StudioSnapshotMeta};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use uuid::Uuid;

#[cfg(target_arch = "wasm32")]
use rona_render::{AssetStore, PresentParams};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen::prelude::*;

#[derive(Debug, Clone, Serialize, Deserialize)]
struct WebMediaEntry {
    id: String,
    name: String,
    kind: String,
    path: String,
    width: Option<u32>,
    height: Option<u32>,
    duration_secs: Option<f64>,
    #[serde(default)]
    waveform_peaks: Vec<f32>,
    thumbnail_data_url: Option<String>,
}

#[allow(dead_code)]
struct WorkspaceSlot {
    core: StudioCore,
    media: Vec<WebMediaEntry>,
}

#[allow(dead_code)]
impl WorkspaceSlot {
    fn new(mode: &str, presenter: &SurfacePresenter) -> Result<Self, String> {
        let mut core = if mode == "reel" {
            StudioCore::new_reel()
        } else {
            StudioCore::new_forma()
        };
        let cfg = RenderConfig::new(core.session.scene.width, core.session.scene.height);
        let ctx = presenter
            .create_render_context(cfg)
            .map_err(|e| format!("create_render_context failed: {e}"))?;
        core.session.attach_renderer(ctx);
        Ok(Self {
            core,
            media: Vec::new(),
        })
    }

    fn snapshot_meta(&self, brand_kit: &Value) -> StudioSnapshotMeta {
        let media = self
            .media
            .iter()
            .map(|m| serde_json::to_value(m).unwrap_or(Value::Null))
            .collect();
        StudioSnapshotMeta {
            media,
            brand_kit: brand_kit.clone(),
            recent_projects: json!([]),
            project_path: None,
        }
    }

    fn add_media_layer(
        &mut self,
        entry: &WebMediaEntry,
        as_overlay: bool,
        parent_id: Option<&str>,
        start_time: Option<f64>,
    ) -> Uuid {
        let asset_uuid = Uuid::parse_str(&entry.id).unwrap_or_else(|_| Uuid::new_v4());
        let scene_w = self.core.session.scene.width.max(1) as f32;
        let scene_h = self.core.session.scene.height.max(1) as f32;
        let dur = entry
            .duration_secs
            .filter(|d| d.is_finite() && *d > 0.05)
            .unwrap_or_else(|| self.core.session.scene.root.timing.duration.unwrap_or(5.0));

        let (w, h) = match (entry.width, entry.height) {
            (Some(mw), Some(mh)) if mw > 0 && mh > 0 => {
                let scale = (scene_w / mw as f32).min(scene_h / mh as f32).min(1.0);
                ((mw as f32 * scale).max(64.0), (mh as f32 * scale).max(64.0))
            }
            _ => (scene_w, scene_h),
        };
        let x = ((scene_w - w) * 0.5).max(0.0);
        let y = ((scene_h - h) * 0.5).max(0.0);

        let content = if entry.kind == "audio" {
            Content::Audio {
                asset_id: Some(asset_uuid),
                src: Bindable::Static(entry.path.clone()),
                in_point: 0.0,
                speed: 1.0,
                loop_media: false,
            }
        } else {
            // Video maupun gambar statis menggunakan `Content::Video` yang didukung
            // `GpuExternalFrameStore` sehingga dirender 100% zero-CPU langsung dari VRAM.
            Content::Video {
                asset_id: Some(asset_uuid),
                src: Bindable::Static(entry.path.clone()),
                fit: MediaFit::Contain,
                in_point: 0.0,
                speed: 1.0,
                reversed: false,
                loop_media: false,
                freeze_frame: if entry.kind == "image" { Some(0.0) } else { None },
            }
        };

        let mut node = Node::new(entry.name.clone(), content);
        node.frame = Frame {
            x: Length::Px(x),
            y: Length::Px(y),
            width: SizeSpec::px(w),
            height: SizeSpec::px(h),
            ..Default::default()
        };
        let start = start_time
            .map(|t| t.max(0.0))
            .unwrap_or_else(|| {
                if as_overlay {
                    self.core.session.clock.time.max(0.0)
                } else {
                    0.0
                }
            });
        node.timing.start = start;
        node.timing.duration = Some(dur);
        let id = node.id;

        self.core.insert_node_into(node, parent_id);
        self.core.sync_timeline_duration();
        self.core.session.gizmo.set_selection(vec![id]);
        self.core.session.mark_dirty();
        id
    }
}

/// Pure Rona WebGPU engine exposed to Evetry Studio Web via `wasm-bindgen`.
#[cfg_attr(target_arch = "wasm32", wasm_bindgen)]
#[allow(dead_code)]
pub struct RonaWasmEngine {
    presenter: SurfacePresenter,
    gpu_frames: GpuExternalFrameStore,
    forma: WorkspaceSlot,
    reel: Option<WorkspaceSlot>,
    active_mode: String,
    brand_kit: Value,
}

#[allow(dead_code)]
impl RonaWasmEngine {
    fn ensure_reel_slot(&mut self) -> Result<(), String> {
        if self.reel.is_none() {
            self.reel = Some(WorkspaceSlot::new("reel", &self.presenter)?);
        }
        Ok(())
    }

    fn active_slot_mut(&mut self) -> &mut WorkspaceSlot {
        if self.active_mode == "reel" {
            if let Some(ref mut r) = self.reel {
                return r;
            }
        }
        &mut self.forma
    }

    fn serialize_active_state(&mut self) -> Value {
        let bk = self.brand_kit.clone();
        let slot = self.active_slot_mut();
        let meta = slot.snapshot_meta(&bk);
        slot.core.snapshot_with_meta(meta)
    }
}

#[cfg(target_arch = "wasm32")]
#[wasm_bindgen]
impl RonaWasmEngine {
    /// Initializes a zero-CPU `SurfacePresenter` bound directly to an HTML `<canvas>` WebGPU target.
    #[wasm_bindgen]
    pub async fn create(
        canvas: web_sys::HtmlCanvasElement,
        width: u32,
        height: u32,
    ) -> Result<RonaWasmEngine, JsValue> {
        std::panic::set_hook(Box::new(|info| {
            let msg = format!("[Evetry Studio WASM panic] {info}");
            web_sys::console::error_1(&JsValue::from_str(&msg));
        }));

        let presenter = SurfacePresenter::new_for_target_async(
            wgpu::SurfaceTarget::Canvas(canvas),
            width.max(1),
            height.max(1),
        )
        .await
        .map_err(|e| JsValue::from_str(&format!("WebGPU SurfacePresenter init failed: {e}")))?;

        let forma = WorkspaceSlot::new("forma", &presenter).map_err(|e| JsValue::from_str(&e))?;

        Ok(Self {
            presenter,
            gpu_frames: GpuExternalFrameStore::new(),
            forma,
            reel: None,
            active_mode: "forma".to_string(),
            brand_kit: json!({
                "brand_name": "Evetry",
                "colors": ["#FAFAFA", "#141418", "#3B82F6", "#10B981"],
                "font_family": "Inter"
            }),
        })
    }

    pub fn adapter_name(&self) -> String {
        self.presenter.adapter_name().to_string()
    }

    pub fn backend_name(&self) -> String {
        self.presenter.backend_name().to_string()
    }

    pub fn resize_surface(&mut self, width: u32, height: u32) {
        self.presenter.resize(width.max(1), height.max(1));
    }

    /// Zero-CPU GPU-to-GPU upload of a Mediabunny/WebCodecs `VideoFrame` into VRAM.
    pub fn push_video_frame(
        &mut self,
        asset_id: &str,
        frame: web_sys::VideoFrame,
        pts_secs: f64,
    ) -> Result<(), JsValue> {
        let uuid = Uuid::parse_str(asset_id)
            .map_err(|e| JsValue::from_str(&format!("Invalid asset UUID: {e}")))?;
        let w = frame.display_width().max(1);
        let h = frame.display_height().max(1);
        self.gpu_frames.upload_external_image(
            self.presenter.device(),
            self.presenter.queue(),
            uuid,
            wgpu::ExternalImageSource::VideoFrame(std::clone::Clone::clone(&frame)),
            w,
            h,
            pts_secs,
        );
        frame.close();
        self.active_slot_mut().core.session.mark_dirty();
        Ok(())
    }

    /// Zero-CPU GPU-to-GPU upload of an `ImageBitmap` into VRAM.
    pub fn push_image_bitmap(
        &mut self,
        asset_id: &str,
        bitmap: web_sys::ImageBitmap,
    ) -> Result<(), JsValue> {
        let uuid = Uuid::parse_str(asset_id)
            .map_err(|e| JsValue::from_str(&format!("Invalid asset UUID: {e}")))?;
        let w = bitmap.width().max(1);
        let h = bitmap.height().max(1);
        self.gpu_frames.upload_external_image(
            self.presenter.device(),
            self.presenter.queue(),
            uuid,
            wgpu::ExternalImageSource::ImageBitmap(bitmap),
            w,
            h,
            0.0,
        );
        self.active_slot_mut().core.session.mark_dirty();
        Ok(())
    }

    /// Zero-readback live viewport render + blit directly to the WebGPU `<canvas>`.
    #[allow(clippy::too_many_arguments)]
    pub fn present_frame(
        &mut self,
        scale: f32,
        dpr: f32,
        vx: f32,
        vy: f32,
        vw: f32,
        vh: f32,
        show_canvas: bool,
        force: bool,
        defer_rerender: Option<bool>,
    ) -> Result<bool, JsValue> {
        let is_reel = self.active_mode == "reel";
        let slot = if is_reel {
            self.reel.as_mut().unwrap_or(&mut self.forma)
        } else {
            &mut self.forma
        };
        let dpr_safe = dpr.max(1.0);
        let overlay = slot.core.session.overlay();
        let sr = overlay.scene_rect;
        let viewport_rect = [
            vx.max(0.0) * dpr_safe,
            vy.max(0.0) * dpr_safe,
            vw.max(0.0) * dpr_safe,
            vh.max(0.0) * dpr_safe,
        ];
        let scene_rect = [
            viewport_rect[0] + sr.min_x * dpr_safe,
            viewport_rect[1] + sr.min_y * dpr_safe,
            (sr.max_x - sr.min_x).max(1.0) * dpr_safe,
            (sr.max_y - sr.min_y).max(1.0) * dpr_safe,
        ];
        let defer = defer_rerender.unwrap_or(false);
        let crop = slot
            .core
            .session
            .compute_viewport_crop(viewport_rect, scene_rect, scale, defer);

        let is_heavy_scene = slot.core.session.has_heavy_media_or_effects();
        let can_defer_blit = defer
            && is_heavy_scene
            && !force
            && !slot.core.session.needs_render()
            && self.presenter.cached_covers_view(crop.view_rect);
        let frame_idx = slot.core.session.clock.current_frame_index();
        let content_rev = slot.core.session.content_revision();
        let present_canvas_rect = if show_canvas
            && crop.visible
            && !can_defer_blit
            && (force
                || slot.core.session.needs_render()
                || !self.presenter.canvas_matches_key(crop.cache_key))
        {
            let cache_hit = !force
                && !defer
                && self.presenter.try_blit_ram_cache(
                    frame_idx,
                    content_rev,
                    crop.out_w,
                    crop.out_h,
                    crop.view_rect,
                );
            if !cache_hit {
                let target_view = self.presenter.ensure_canvas_texture(crop.out_w, crop.out_h);
                slot.core
                    .session
                    .render_to_texture_view(
                        crop.out_w,
                        crop.out_h,
                        crop.view_rect,
                        Some(&mut self.gpu_frames),
                        &AssetStore::empty(),
                        target_view,
                    )
                    .map_err(|e| {
                        JsValue::from_str(&format!("render_to_texture_view failed: {e}"))
                    })?;
                if slot.core.session.clock.is_playing && !defer {
                    self.presenter.store_canvas_in_ram_cache(
                        frame_idx,
                        content_rev,
                        crop.out_w,
                        crop.out_h,
                        crop.view_rect,
                    );
                }
            }
            self.presenter.set_canvas_key(crop.cache_key);
            self.presenter.set_canvas_view_rect(crop.view_rect);
            crop.canvas_rect
        } else if can_defer_blit {
            self.presenter.project_cached_canvas_rect(
                scene_rect,
                slot.core.session.scene.width.max(1) as f32,
                slot.core.session.scene.height.max(1) as f32,
            )
        } else {
            crop.canvas_rect
        };

        let show_overlay = show_canvas && !slot.core.session.clock.is_playing;
        let (handles, handle_count) = if show_overlay {
            let ov_w = viewport_rect[2].round().max(1.0) as u32;
            let ov_h = viewport_rect[3].round().max(1.0) as u32;
            let _ = self.presenter.ensure_overlay_texture(ov_w, ov_h);
            self.presenter.clear_overlay_texture();
            let ov_view = self.presenter.ensure_overlay_texture(ov_w, ov_h);
            slot.core
                .session
                .render_overlay_from_frame(&overlay, ov_w, ov_h, dpr_safe, ov_view, false)
                .map_err(|e| JsValue::from_str(&format!("render_overlay_to_texture failed: {e}")))?;
            slot.core
                .session
                .extract_sdf_handles_from_frame(&overlay, [viewport_rect[0], viewport_rect[1]], dpr_safe)
        } else {
            ([rona_render::GizmoHandleGpu::default(); rona_render::MAX_SDF_GIZMO_HANDLES], 0)
        };

        let params = PresentParams {
            viewport_rect,
            scene_rect,
            canvas_rect: present_canvas_rect,
            scene_bg_rgba: parse_hex_rgba_srgb(&slot.core.bg_hex),
            stage_bg_rgba: [9.0 / 255.0, 9.0 / 255.0, 11.0 / 255.0, 1.0],
            dpr: dpr_safe,
            show_canvas,
            show_overlay,
            handles,
            handle_count,
        };
        self.presenter
            .present(params)
            .map_err(|e| JsValue::from_str(&format!("SurfacePresenter::present failed: {e}")))?;
        Ok(true)
    }

    /// Returns JSON array of coalesced `[start_sec, end_sec]` cached RAM Preview intervals
    /// for the active editor slot.
    pub fn ram_cache_ranges_json(&self) -> String {
        let slot = if self.active_mode == "reel" {
            self.reel.as_ref().unwrap_or(&self.forma)
        } else {
            &self.forma
        };
        let fps = slot.core.session.clock.fps.max(1);
        let rev = slot.core.session.content_revision();
        let ranges = self.presenter.ram_cache_ranges(fps, rev);
        serde_json::to_string(&ranges).unwrap_or_else(|_| "[]".to_string())
    }

    /// Computes the stable composition playback cache dimensions for the active slot.
    fn active_playback_cache_dims(&self) -> (u64, u64, u32, u32, u32) {
        let slot = if self.active_mode == "reel" {
            self.reel.as_ref().unwrap_or(&self.forma)
        } else {
            &self.forma
        };
        let frame_idx = slot.core.session.clock.current_frame_index();
        let rev = slot.core.session.content_revision();
        let fps = slot.core.session.clock.fps.max(1);
        let doc_w = slot.core.session.scene.width.max(1) as f32;
        let doc_h = slot.core.session.scene.height.max(1) as f32;
        let q = slot.core.session.preview_quality.factor().clamp(0.25, 1.0);
        let max_edge = 1280.0_f32;
        let scaled_max = doc_w.max(doc_h) * q;
        let fit = if scaled_max > max_edge {
            max_edge / scaled_max
        } else {
            1.0
        };
        let out_w = (doc_w * q * fit).round().clamp(1.0, 1920.0) as u32;
        let out_h = (doc_h * q * fit).round().clamp(1.0, 1920.0) as u32;
        (frame_idx, rev, fps, out_w, out_h)
    }

    /// Returns `true` if the current playback frame is already resident in WebGPU VRAM cache
    /// so JS can skip Mediabunny video decoding completely on cache hits.
    pub fn is_frame_cached(&self) -> bool {
        let (frame_idx, rev, _fps, out_w, out_h) = self.active_playback_cache_dims();
        self.presenter
            .has_ram_cache_frame(frame_idx, rev, out_w, out_h, None)
    }

    /// Returns playback cache metadata JSON (`frame_idx`, `revision`, `fps`, `width`, `height`, `ram_ranges`)
    /// so the Web Tier-2/Tier-3 (Compressed RAM + OPFS) cache stays strictly keyed to scene content.
    pub fn playback_cache_meta_json(&self) -> String {
        let (frame_idx, rev, fps, out_w, out_h) = self.active_playback_cache_dims();
        let ram_ranges = self.presenter.ram_cache_ranges(fps, rev);
        serde_json::json!({
            "frame_idx": frame_idx,
            "revision": rev,
            "fps": fps,
            "width": out_w,
            "height": out_h,
            "ram_ranges": ram_ranges,
        })
        .to_string()
    }

    /// Uploads a decompressed RGBA8 frame from Web Tier-2 RAM or Tier-3 OPFS directly into WebGPU VRAM.
    pub fn upload_cached_frame_rgba(
        &mut self,
        frame_idx: u32,
        revision: u32,
        width: u32,
        height: u32,
        rgba: &[u8],
    ) -> bool {
        self.presenter.upload_rgba_to_canvas_and_ram_cache(
            frame_idx as u64,
            revision as u64,
            width,
            height,
            rgba,
        )
    }

    /// Renders a single export frame at `time_secs` directly onto the WebGPU `<canvas>`
    /// at `(out_w, out_h)` so Mediabunny `CanvasSource(webgpuCanvas)` encodes zero-CPU from VRAM.
    /// Attaches a detached offscreen `<canvas>` as a dedicated zero-CPU WebGPU export surface
    /// so video/image export runs silently without touching or resizing the visible viewport.
    pub fn attach_export_canvas(
        &mut self,
        canvas: web_sys::HtmlCanvasElement,
        width: u32,
        height: u32,
    ) -> Result<(), JsValue> {
        // Bebaskan VRAM RAM-preview cache sebelum export WebGPU + WebCodecs berjalan.
        self.presenter.clear_ram_cache();
        self.presenter
            .set_export_target(
                wgpu::SurfaceTarget::Canvas(canvas),
                width.max(2),
                height.max(2),
            )
            .map_err(|e| JsValue::from_str(&format!("attach_export_canvas failed: {e}")))
    }

    /// Detaches the offscreen export `<canvas>` surface after export completes.
    pub fn detach_export_canvas(&mut self) {
        self.presenter.clear_export_target();
    }

    /// Attaches a tiny dedicated offscreen `<canvas>` for zero-CPU WebGPU package previews.
    pub fn attach_preview_canvas(
        &mut self,
        canvas: web_sys::HtmlCanvasElement,
        width: u32,
        height: u32,
    ) -> Result<(), JsValue> {
        self.presenter
            .set_preview_target(
                wgpu::SurfaceTarget::Canvas(canvas),
                width.clamp(32, 320),
                height.clamp(24, 240),
            )
            .map_err(|e| JsValue::from_str(&format!("attach_preview_canvas failed: {e}")))
    }

    /// Zero-CPU WebGPU package preview: renders any package (`transition`, `effect`, `animation`,
    /// `shape`, `element`, `text`, `subtitle`) directly onto the attached preview `<canvas>`.
    pub fn render_package_preview_to_canvas(
        &mut self,
        kind: &str,
        id: &str,
        progress: f32,
        width: u32,
        height: u32,
    ) -> Result<(), JsValue> {
        let w = width.clamp(32, 320);
        let h = height.clamp(24, 240);
        let is_reel = self.active_mode == "reel";
        let slot = if is_reel {
            self.reel.as_mut().unwrap_or(&mut self.forma)
        } else {
            &mut self.forma
        };
        let target_view = self.presenter.ensure_preview_texture(w, h);
        slot.core
            .session
            .render_package_preview_to_texture(
                &slot.core.catalog,
                kind,
                id,
                progress,
                w,
                h,
                target_view,
            )
            .map_err(|e| JsValue::from_str(&e.to_string()))?;
        self.presenter
            .present_preview(w, h)
            .map_err(|e| JsValue::from_str(&format!("present_preview failed: {e}")))?;
        Ok(())
    }

    /// Legacy synchronous RGBA8 preview is unsafe on WebGPU `wasm32` main thread (uses `PollType::Wait`).
    /// Use `attach_preview_canvas` + `render_package_preview_to_canvas` instead.
    pub fn render_package_preview(
        &mut self,
        _kind: &str,
        _id: &str,
        _progress: f32,
        _width: u32,
        _height: u32,
    ) -> Result<Vec<u8>, JsValue> {
        Err(JsValue::from_str(
            "render_package_preview (sync RGBA readback) is unsupported on WebGPU; use render_package_preview_to_canvas.",
        ))
    }

    pub fn render_export_frame(
        &mut self,
        time_secs: f64,
        out_w: u32,
        out_h: u32,
    ) -> Result<(), JsValue> {
        let w = out_w.max(2);
        let h = out_h.max(2);
        let is_reel = self.active_mode == "reel";
        let slot = if is_reel {
            self.reel.as_mut().unwrap_or(&mut self.forma)
        } else {
            &mut self.forma
        };
        let prev_time = slot.core.session.clock.time;
        slot.core.session.clock.time = time_secs;
        slot.core.session.mark_dirty();

        let target_view = self.presenter.ensure_canvas_texture(w, h);
        let render_res = slot.core.session.render_to_texture_scaled(
            w,
            h,
            Some(&mut self.gpu_frames),
            &AssetStore::empty(),
            target_view,
        );
        let bg_rgba = parse_hex_rgba_srgb(&slot.core.bg_hex);
        slot.core.session.clock.time = prev_time;
        slot.core.session.mark_dirty();
        render_res
            .map_err(|e| JsValue::from_str(&format!("export render_to_texture failed: {e}")))?;

        let params = PresentParams {
            viewport_rect: [0.0, 0.0, w as f32, h as f32],
            scene_rect: [0.0, 0.0, w as f32, h as f32],
            canvas_rect: [0.0, 0.0, w as f32, h as f32],
            scene_bg_rgba: bg_rgba,
            stage_bg_rgba: bg_rgba,
            dpr: 1.0,
            show_canvas: true,
            show_overlay: false,
            handles: [rona_render::GizmoHandleGpu::default(); rona_render::MAX_SDF_GIZMO_HANDLES],
            handle_count: 0,
        };
        let used_export = self
            .presenter
            .present_export(w, h, params)
            .map_err(|e| JsValue::from_str(&format!("export present failed: {e}")))?;
        if !used_export {
            self.presenter.resize(w, h);
            self.presenter
                .present(params)
                .map_err(|e| JsValue::from_str(&format!("export present failed: {e}")))?;
        }
        Ok(())
    }

    /// Unified JSON command bridge delegating all shared studio logic to `rona_studio::StudioCore`.
    pub fn invoke_json(&mut self, cmd: &str, args_json: &str) -> Result<String, JsValue> {
        let args: Value = serde_json::from_str(args_json).unwrap_or(Value::Null);
        match cmd {
            "set_active_editor" => {
                if let Some(m) = args.get("mode").and_then(Value::as_str) {
                    if m == "reel" {
                        self.ensure_reel_slot().map_err(|e| JsValue::from_str(&e))?;
                        self.active_mode = "reel".to_string();
                    } else {
                        self.active_mode = "forma".to_string();
                    }
                    self.presenter.invalidate_canvas();
                }
                Ok(self.serialize_active_state().to_string())
            }
            "register_media" => {
                let item_val = args.get("item").cloned().unwrap_or(Value::Null);
                let entry: WebMediaEntry = serde_json::from_value(item_val)
                    .map_err(|e| JsValue::from_str(&format!("Invalid WebMediaEntry: {e}")))?;
                let add_to_timeline = args
                    .get("addToTimeline")
                    .and_then(Value::as_bool)
                    .unwrap_or(false);
                let as_overlay = args
                    .get("asOverlay")
                    .and_then(Value::as_bool)
                    .unwrap_or(false);
                let parent_id = args
                    .get("parentId")
                    .or_else(|| args.get("parent_id"))
                    .and_then(Value::as_str)
                    .map(str::to_string);
                let start_time = args
                    .get("startTime")
                    .or_else(|| args.get("start_time"))
                    .and_then(Value::as_f64);
                let slot = self.active_slot_mut();
                slot.core.record_undo();
                if !slot.media.iter().any(|m| m.id == entry.id) {
                    slot.media.push(entry.clone());
                }
                if add_to_timeline {
                    slot.add_media_layer(&entry, as_overlay, parent_id.as_deref(), start_time);
                }
                Ok(self.serialize_active_state().to_string())
            }
            "add_media_to_timeline" => {
                if let Some(aid) = args.get("assetId").and_then(Value::as_str) {
                    let as_overlay = args
                        .get("asOverlay")
                        .and_then(Value::as_bool)
                        .unwrap_or(false);
                    let parent_id = args
                        .get("parentId")
                        .or_else(|| args.get("parent_id"))
                        .and_then(Value::as_str)
                        .map(str::to_string);
                    let start_time = args
                        .get("startTime")
                        .or_else(|| args.get("start_time"))
                        .and_then(Value::as_f64);
                    let slot = self.active_slot_mut();
                    if let Some(entry) = slot.media.iter().find(|m| m.id == aid).cloned() {
                        slot.core.record_undo();
                        slot.add_media_layer(&entry, as_overlay, parent_id.as_deref(), start_time);
                    }
                }
                Ok(self.serialize_active_state().to_string())
            }
            "remove_media_asset" => {
                if let Some(aid) = args.get("assetId").and_then(Value::as_str) {
                    if let Ok(uuid) = Uuid::parse_str(aid) {
                        self.gpu_frames.remove(uuid);
                    }
                    let slot = self.active_slot_mut();
                    slot.media.retain(|m| m.id != aid);
                }
                Ok(self.serialize_active_state().to_string())
            }
            "save_brand_kit" => {
                if let Some(kit) = args.get("kit") {
                    self.brand_kit = kit.clone();
                }
                Ok(self.brand_kit.to_string())
            }
            "save_settings" => {
                if let Some(settings) = args.get("settings") {
                    self.forma.core.apply_settings_value(settings);
                    if let Some(ref mut r) = self.reel {
                        r.core.apply_settings_value(settings);
                    }
                    return Ok(settings.to_string());
                }
                Ok(Value::Null.to_string())
            }
            "register_font_bytes" => {
                if let Some(arr) = args.get("bytes").and_then(Value::as_array) {
                    let bytes: Vec<u8> = arr
                        .iter()
                        .filter_map(|v| v.as_u64().map(|n| n as u8))
                        .collect();
                    if !bytes.is_empty() {
                        self.forma.core.session.register_font_bytes(bytes.clone());
                        self.forma.core.session.mark_dirty();
                        if let Some(ref mut r) = self.reel {
                            r.core.session.register_font_bytes(bytes);
                            r.core.session.mark_dirty();
                        }
                    }
                }
                Ok(Value::Null.to_string())
            }
            _ => {
                let bk = self.brand_kit.clone();
                let slot = self.active_slot_mut();
                let meta = slot.snapshot_meta(&bk);
                match slot.core.dispatch_json(cmd, &args, meta) {
                    Some(Ok(val)) => Ok(val.to_string()),
                    Some(Err(err)) => Err(JsValue::from_str(&err)),
                    None => Err(JsValue::from_str(&format!(
                        "Perintah studio tidak dikenal di WASM: {cmd}"
                    ))),
                }
            }
        }
    }
}
