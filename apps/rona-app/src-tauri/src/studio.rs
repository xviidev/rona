//! Pengendali sesi Rona Studio (Schema v1) di atas `rona-viewport`.
//!
//! Seluruh logika Rona v1 diisolasi di modul ini (tanpa dependensi `tauri`) agar
//! mudah diuji secara terpisah maupun disambungkan ke perintah IPC Tauri v2.

use std::sync::Arc;

use rona_base::{default_catalog, EffectCatalog, EffectDomain};
use std::path::{Path, PathBuf};

use rona_core::anim::{prop as anim_prop, EasingKind, TrackKeyframe};
use rona_core::{
    load_package, save_package, AssetKind, Bindable, BlendMode, Color, Content, CornerSpec, Frame,
    InputDef, InputKind,
    Length, MaskCombineMode, MaskKind, MaskSpec, MediaFit, Node, Package, Paint, ParamValue, Scene,
    ShapeGeometry, SizeSpec, StrokeSpec, TextAlign, TextDoc, TextSpan, TextTransform,
    Vec2, VerticalAlign,
};
use rona_audio::{AudioTrackClip, CrossfadeCurve};

use crate::media_bridge::{ImportedMedia, PreparedMedia, StudioMediaStore};
use crate::studio_extra::{self, BrandKit};

use rona_script::BoaScriptRuntime;
use rona_viewport::{GizmoConfig, InteractionConfig, ViewportConfig, ViewportEvent, ViewportInput, ViewportSession};
use serde::Deserialize;
use serde_json::{json, Map, Value};
use uuid::Uuid;

const MAX_UNDO_HISTORY: usize = 100;

/// Snapshot ringan yang dapat dipindahkan ke thread latar (`spawn_blocking`)
/// sehingga proses export tidak menahan `Mutex<StudioController>` maupun membekukan UI.
pub struct ExportSnapshot {
    pub scene: Scene,
    pub bg_hex: String,
    pub current_time: f64,
    pub media: StudioMediaStore,
    pub audio_clips: Vec<AudioTrackClip>,
}

pub struct StudioController {
    pub session: ViewportSession,
    pub catalog: EffectCatalog,
    pub media: StudioMediaStore,
    pub current_path: Option<PathBuf>,
    undo_stack: Vec<(Scene, Vec<Uuid>)>,
    redo_stack: Vec<(Scene, Vec<Uuid>)>,
    pre_drag_scene: Option<(Scene, Vec<Uuid>)>,
    bg_hex: String,
    audio_engine: crate::audio_engine::AudioPreviewEngine,
    next_item_counter: usize,
}

impl StudioController {
    pub fn new_demo() -> Self {
        Self::new_with_scene(build_demo_scene(), "#0E131F")
    }

    /// Workspace terisolasi khusus editor grafis Forma (1080x1080, tidak berbagi data dengan Reel).
    pub fn new_forma() -> Self {
        Self::new_with_scene(build_forma_scene(), "#18181C")
    }

    /// Workspace terisolasi khusus editor video Reel (1280x720 30fps, tidak berbagi data dengan Forma).
    pub fn new_reel() -> Self {
        Self::new_with_scene(build_demo_scene(), "#0E131F")
    }

    fn new_with_scene(scene: Scene, bg_hex: &str) -> Self {
        let mut session = ViewportSession::new(scene, 960, 600)
            .with_script_runtime(Arc::new(BoaScriptRuntime::new()));
        session.snap.config.safe_area_ratio = Some(0.05);
        let saved = studio_extra::load_settings();
        if let Some(th) = saved.get("snap_threshold_px").and_then(Value::as_f64) {
            session.snap.config.threshold_px = (th as f32).clamp(1.0, 32.0);
        }
        if let Some(am) = saved.get("angle_magnet_deg").and_then(Value::as_f64) {
            session.snap.config.angle_magnet_deg = (am as f32).clamp(0.5, 20.0);
        }
        if let Some(g) = saved.get("gizmo").and_then(|v| serde_json::from_value::<GizmoConfig>(v.clone()).ok()) {
            session.set_gizmo_config(g);
        }
        if let Some(ic) = saved.get("interaction").and_then(|v| serde_json::from_value::<InteractionConfig>(v.clone()).ok()) {
            session.set_interaction_config(ic);
        }
        session.set_background_hex(Some(bg_hex.to_string()));
        Self {
            session,
            catalog: default_catalog(),
            media: StudioMediaStore::new(),
            current_path: None,
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
            pre_drag_scene: None,
            bg_hex: bg_hex.to_string(),
            audio_engine: crate::audio_engine::AudioPreviewEngine::new(),
            next_item_counter: 1,
        }
    }

    pub fn reset_demo(&mut self) {
        let vw = self.session.camera.viewport_size.0.max(1);
        let vh = self.session.camera.viewport_size.1.max(1);
        let vp_config = self.session.config();

        let scene = build_demo_scene();
        let prev_renderer = self.session.take_renderer();
        let mut session = ViewportSession::new(scene, vw, vh)
            .with_script_runtime(Arc::new(BoaScriptRuntime::new()));
        session.apply_config(vp_config);
        session.set_background_hex(Some("#0E131F".to_string()));
        if let Some(r) = prev_renderer {
            session.attach_renderer(r);
        }

        self.stop_playback();
        self.session = session;
        self.media.clear();
        self.current_path = None;
        self.undo_stack.clear();
        self.redo_stack.clear();
        self.pre_drag_scene = None;
        self.bg_hex = "#0E131F".to_string();
        self.next_item_counter = 1;
    }

    pub fn set_snap_enabled(&mut self, enabled: bool) {
        self.session.snap.config.enabled = enabled;
    }

    fn push_undo_state(&mut self, state: (Scene, Vec<Uuid>)) {
        self.undo_stack.push(state);
        if self.undo_stack.len() > MAX_UNDO_HISTORY {
            let excess = self.undo_stack.len() - MAX_UNDO_HISTORY;
            self.undo_stack.drain(0..excess);
        }
        self.redo_stack.clear();
    }

    fn record_undo(&mut self) {
        let snap = (self.session.scene.clone(), self.session.gizmo.selected.clone());
        self.push_undo_state(snap);
    }

    fn prune_missing_selection(&mut self) {
        let root = &self.session.scene.root;
        let kept: Vec<Uuid> = self
            .session
            .gizmo
            .selected
            .iter()
            .copied()
            .filter(|id| find_node_exists(root, *id))
            .collect();
        self.session.gizmo.set_selection(kept);
    }

    /// Menyelaraskan durasi root scene & playback clock dengan panjang aktual klip di timeline.
    fn sync_timeline_duration(&mut self) {
        let mut max_end = 0.0_f64;
        for child in &self.session.scene.root.children {
            if let Some(end) = child.effective_duration() {
                max_end = max_end.max(end);
            }
        }
        let new_dur = if max_end > 0.0 {
            max_end.max(0.1)
        } else {
            self.session.scene.root.timing.duration.unwrap_or(5.0).max(0.5)
        };
        self.session.scene.root.timing.duration = Some(new_dur);
        self.session.clock.duration = Some(new_dur);
        if self.session.clock.time > new_dur {
            self.session.clock.seek(new_dur);
        }
    }

    pub fn undo(&mut self) -> Result<Value, String> {
        let (prev_scene, prev_sel) = self
            .undo_stack
            .pop()
            .ok_or_else(|| "Tidak ada riwayat untuk di-undo".to_string())?;
        let current_sel = self.session.gizmo.selected.clone();
        let current_scene = std::mem::replace(&mut self.session.scene, prev_scene);
        self.redo_stack.push((current_scene, current_sel));
        self.sync_timeline_duration();
        self.session.gizmo.set_selection(prev_sel);
        self.prune_missing_selection();
        self.session.mark_dirty();
        Ok(self.snapshot())
    }

    pub fn redo(&mut self) -> Result<Value, String> {
        let (next_scene, next_sel) = self
            .redo_stack
            .pop()
            .ok_or_else(|| "Tidak ada riwayat untuk di-redo".to_string())?;
        let current_sel = self.session.gizmo.selected.clone();
        let current_scene = std::mem::replace(&mut self.session.scene, next_scene);
        self.undo_stack.push((current_scene, current_sel));
        self.sync_timeline_duration();
        self.session.gizmo.set_selection(next_sel);
        self.prune_missing_selection();
        self.session.mark_dirty();
        Ok(self.snapshot())
    }

    /// Menyimpan proyek aktif sebagai paket portabel `.rona` (ZIP: manifest + scene + assets).
    pub fn save_project(&mut self, path_opt: Option<&str>) -> Result<Value, String> {
        let target: PathBuf = match path_opt.map(|p| p.trim().trim_matches('"')).filter(|p| !p.is_empty()) {
            Some(p) => {
                let mut pb = PathBuf::from(p);
                if pb.extension().is_none() {
                    pb.set_extension(rona_core::RONA_EXTENSION);
                }
                pb
            }
            None => self
                .current_path
                .clone()
                .ok_or_else(|| "Belum ada path proyek — tentukan lokasi file .rona".to_string())?,
        };

        let mut pkg = Package::from_scene(self.session.scene.clone());
        // Sematkan file media yang sudah diimpor agar paket .rona bersifat portabel.
        for info in self.media.assets.values() {
            if let Ok(bytes) = std::fs::read(&info.path) {
                let rel = format!("{}-{}", info.id, info.name);
                pkg.assets.insert(rel, bytes);
            }
        }
        save_package(&target, &pkg).map_err(|e| e.to_string())?;
        studio_extra::record_recent_project(
            &self.session.scene.root.name,
            &target.to_string_lossy(),
            self.session.scene.width,
            self.session.scene.height,
        );
        self.current_path = Some(target);
        Ok(self.snapshot())
    }

    /// Membuka paket `.rona` dari disk dan memuat ulang `ViewportSession`.
    pub fn open_project(&mut self, path_str: &str) -> Result<Value, String> {
        let trimmed = path_str.trim().trim_matches('"');
        if trimmed.is_empty() {
            return Err("Path file .rona tidak boleh kosong".to_string());
        }
        let target = PathBuf::from(trimmed);
        let pkg = load_package(&target).map_err(|e| e.to_string())?;

        let vw = self.session.camera.viewport_size.0.max(1);
        let vh = self.session.camera.viewport_size.1.max(1);
        let vp_config = self.session.config();

        let prev_renderer = self.session.take_renderer();
        let mut session = ViewportSession::new(pkg.scene, vw, vh)
            .with_script_runtime(Arc::new(BoaScriptRuntime::new()));
        session.apply_config(vp_config);
        session.set_background_hex(Some("#0E131F".to_string()));
        if let Some(r) = prev_renderer {
            session.attach_renderer(r);
        }
        session
            .camera
            .fit_scene(session.scene.width, session.scene.height, 32.0);

        studio_extra::record_recent_project(
            &session.scene.root.name,
            &target.to_string_lossy(),
            session.scene.width,
            session.scene.height,
        );
        self.stop_playback();
        self.session = session;
        self.sync_timeline_duration();
        self.current_path = Some(target);
        self.undo_stack.clear();
        self.redo_stack.clear();
        self.pre_drag_scene = None;
        self.session.mark_dirty();
        Ok(self.snapshot())
    }

    pub fn stop_playback(&mut self) {
        self.session.clock.is_playing = false;
        self.media.set_playing(false);
        self.audio_engine.stop();
    }

    pub fn sync_audio(&mut self, explicit_seek: bool) {
        let is_playing = self.session.clock.is_playing;
        let time = self.session.clock.time;
        let clips = if is_playing {
            self.build_audio_clips()
        } else {
            Vec::new()
        };
        self.audio_engine.sync(is_playing, time, explicit_seek, clips);
    }

    pub fn handle_input(&mut self, input: ViewportInput) -> Value {
        let is_pointer_down = matches!(input, ViewportInput::PointerDown { .. });
        let is_pointer_up = matches!(input, ViewportInput::PointerUp { .. });
        let is_explicit_seek = matches!(
            input,
            ViewportInput::Seek { .. } | ViewportInput::SyncAudioClock { .. }
        );
        if is_pointer_down {
            self.pre_drag_scene = Some((self.session.scene.clone(), self.session.gizmo.selected.clone()));
        }

        let events = self.session.apply_input(input);
        let committed = events
            .iter()
            .any(|e| matches!(e, ViewportEvent::TransformCommitted { .. }));
        if committed {
            if let Some(before) = self.pre_drag_scene.take() {
                self.push_undo_state(before);
            }
        } else if is_pointer_up {
            self.pre_drag_scene = None;
        }

        self.media.set_playing(self.session.clock.is_playing);
        self.sync_audio(is_explicit_seek);
        json!({
            "events": events,
            "state": self.snapshot(),
        })
    }

    /// Merender frame GPU aktif dan membungkusnya dalam paket biner mentah tanpa copy ulang buffer:
    /// `[rgba8_bytes..., width_u32_le, height_u32_le]`.
    pub fn render_rgba_packet(&mut self, scale: f32) -> Result<Vec<u8>, String> {
        self.media.set_playing(self.session.clock.is_playing);
        let assets = self.media.as_asset_store();
        let mut video_provider = self.media.clone_provider();
        let (w, h, mut rgba) = self
            .session
            .render_to_rgba_scaled(scale, Some(&mut video_provider), &assets)
            .map_err(|e| e.to_string())?;

        rgba.reserve_exact(8);
        rgba.extend_from_slice(&w.to_le_bytes());
        rgba.extend_from_slice(&h.to_le_bytes());
        Ok(rgba)
    }

    /// Menempelkan `RenderContext` bersama dari `SurfacePresenter` agar `render_to_texture_scaled`
    /// menulis langsung ke tekstur GPU milik swapchain (nol copy antar-device, nol CPU readback).
    pub fn attach_shared_renderer(&mut self, renderer: rona_render::RenderContext) {
        self.session.attach_renderer(renderer);
        self.session.set_background_hex(Some(self.bg_hex.clone()));
    }

    /// Merender frame langsung ke tekstur GPU `SurfacePresenter` (bila kotor/dipaksa) lalu melakukan
    /// blit langsung ke `wgpu::Surface` jendela Tauri tanpa readback CPU maupun transfer IPC frame.
    pub fn render_to_surface(
        &mut self,
        presenter: &mut rona_render::SurfacePresenter,
        viewport_rect: [f32; 4],
        dpr: f32,
        scale: f32,
        show_canvas: bool,
        force_rerender: bool,
    ) -> Result<(), String> {
        let stage_bg = [9.0 / 255.0, 9.0 / 255.0, 11.0 / 255.0, 1.0];
        if !show_canvas {
            return presenter
                .present(rona_render::PresentParams {
                    stage_bg_rgba: stage_bg,
                    dpr: dpr.max(1.0),
                    show_canvas: false,
                    ..Default::default()
                })
                .map_err(|e| e.to_string());
        }

        let dpr_safe = dpr.max(1.0);
        let overlay = self.session.overlay();
        let sr = overlay.scene_rect;
        let scene_rect = [
            viewport_rect[0] + sr.min_x * dpr_safe,
            viewport_rect[1] + sr.min_y * dpr_safe,
            (sr.max_x - sr.min_x).max(1.0) * dpr_safe,
            (sr.max_y - sr.min_y).max(1.0) * dpr_safe,
        ];

        if !self.session.has_renderer() {
            let dw = self.session.scene.width.max(1);
            let dh = self.session.scene.height.max(1);
            let ctx = presenter
                .create_render_context(rona_render::RenderConfig::new(dw, dh))
                .map_err(|e| e.to_string())?;
            self.attach_shared_renderer(ctx);
        }

        if force_rerender || self.session.needs_render() {
            self.media.set_playing(self.session.clock.is_playing);
            let assets = self.media.as_asset_store();
            let mut video_provider = self.media.clone_provider();
            let (out_w, out_h) = self.session.compute_scaled_dims(scale);
            let target_view = presenter.ensure_canvas_texture(out_w, out_h);
            self.session
                .render_to_texture_scaled(out_w, out_h, Some(&mut video_provider), &assets, target_view)
                .map_err(|e| e.to_string())?;
        }

        let scene_bg = parse_hex_rgba_srgb(&self.bg_hex);
        presenter
            .present(rona_render::PresentParams {
                viewport_rect,
                scene_rect,
                scene_bg_rgba: scene_bg,
                stage_bg_rgba: stage_bg,
                dpr: dpr_safe,
                show_canvas: true,
            })
            .map_err(|e| e.to_string())
    }

    /// Merapatkan klip pada track Video Utama secara magnetic (tanpa celah & tanpa tumpang tindih).
    pub fn compact_primary_video_track(&mut self) {
        let scene_dur = self.session.scene.effective_duration().unwrap_or(6.0);
        let mut videos: Vec<(usize, f64)> = self
            .session
            .scene
            .root
            .children
            .iter()
            .enumerate()
            .filter(|(_, c)| matches!(c.content, Content::Video { .. }))
            .map(|(idx, c)| (idx, c.timing.start.max(0.0)))
            .collect();
        if videos.is_empty() {
            return;
        }
        videos.sort_by(|a, b| a.1.total_cmp(&b.1).then_with(|| a.0.cmp(&b.0)));
        let mut cursor = 0.0_f64;
        for (idx, _) in videos {
            if let Some(node) = self.session.scene.root.children.get_mut(idx) {
                let d = node.timing.duration.unwrap_or(scene_dur).max(0.1);
                node.timing.start = cursor;
                node.timing.duration = Some(d);
                cursor += d;
            }
        }
    }

    fn build_node_from_media(&self, info: &ImportedMedia, _as_overlay: bool) -> Result<Node, String> {
        let scene_w = self.session.scene.width as f32;
        let scene_h = self.session.scene.height as f32;
        let scene_dur = self.session.scene.effective_duration().unwrap_or(6.0);
        let playhead = self.session.clock.time.max(0.0);

        let node = match info.kind {
            AssetKind::Image => {
                let raw_w = info.width.unwrap_or(640).max(1) as f32;
                let raw_h = info.height.unwrap_or(360).max(1) as f32;
                let fit_s = (scene_w / raw_w).min(scene_h / raw_h).min(1.0);
                let w = (raw_w * fit_s).round().max(1.0);
                let h = (raw_h * fit_s).round().max(1.0);
                let x = ((scene_w - w) * 0.5).max(0.0);
                let y = ((scene_h - h) * 0.5).max(0.0);
                Node::new(
                    &info.name,
                    Content::Image {
                        asset_id: Some(info.id),
                        src: Bindable::Static(info.path.to_string_lossy().to_string()),
                        fit: MediaFit::Cover,
                        focal: Vec2::HALF,
                    },
                )
                .with_frame(Frame::rect(x, y, w, h))
                .with_timing(playhead, Some(5.0_f64.min(scene_dur.max(5.0))))
            }
            AssetKind::Video => {
                let raw_w = info.width.unwrap_or(1280).max(1) as f32;
                let raw_h = info.height.unwrap_or(720).max(1) as f32;
                let fit_s = (scene_w / raw_w).min(scene_h / raw_h).min(1.0);
                let w = (raw_w * fit_s).round().max(1.0);
                let h = (raw_h * fit_s).round().max(1.0);
                let dur = info.duration_secs.unwrap_or(scene_dur).max(0.5);
                let x = ((scene_w - w) * 0.5).max(0.0);
                let y = ((scene_h - h) * 0.5).max(0.0);
                let video_tail = self
                    .session
                    .scene
                    .root
                    .children
                    .iter()
                    .filter(|c| matches!(c.content, Content::Video { .. }))
                    .map(|c| c.timing.start.max(0.0) + c.timing.duration.unwrap_or(scene_dur).max(0.1))
                    .fold(0.0_f64, f64::max);
                Node::new(
                    &info.name,
                    Content::Video {
                        asset_id: Some(info.id),
                        src: Bindable::Static(info.path.to_string_lossy().to_string()),
                        fit: MediaFit::Cover,
                        in_point: 0.0,
                        speed: 1.0,
                        reversed: false,
                        loop_media: false,
                        freeze_frame: None,
                    },
                )
                .with_frame(Frame::rect(x, y, w, h))
                .with_timing(video_tail, Some(dur))
            }
            AssetKind::Audio => {
                let dur = info.duration_secs.unwrap_or(scene_dur).max(0.5);
                Node::new(
                    &info.name,
                    Content::Audio {
                        asset_id: Some(info.id),
                        src: Bindable::Static(info.path.to_string_lossy().to_string()),
                        in_point: 0.0,
                        speed: 1.0,
                        loop_media: false,
                    },
                )
                .with_timing(playhead, Some(dur))
            }
            AssetKind::Font => {
                return Err("Impor font belum diaktifkan di layar ini".to_string());
            }
        };
        Ok(node)
    }

    /// Menyimpan media hasil decode background dan (opsional) langsung menambahkannya ke timeline.
    pub fn commit_prepared_media(
        &mut self,
        prepared: PreparedMedia,
        add_to_timeline: bool,
        as_overlay: bool,
    ) -> Result<Value, String> {
        let info = self.media.commit_prepared_media(prepared);
        if add_to_timeline {
            let node = self.build_node_from_media(&info, as_overlay)?;
            let is_video = matches!(node.content, Content::Video { .. });
            let new_id = node.id;
            self.record_undo();
            self.session.scene.root.children.push(node);
            if is_video {
                self.compact_primary_video_track();
            }
            self.sync_timeline_duration();
            self.session.gizmo.set_selection(vec![new_id]);
            self.session.mark_dirty();
            if self.session.clock.is_playing {
                self.sync_audio(false);
            }
        }
        Ok(self.snapshot())
    }

    /// Menambahkan aset media yang sudah ada di pustaka proyek ke timeline.
    pub fn add_media_to_timeline(&mut self, asset_id_str: &str, as_overlay: bool) -> Result<Value, String> {
        let id = Uuid::parse_str(asset_id_str).map_err(|e| format!("UUID aset tidak valid: {e}"))?;
        let info = self
            .media
            .assets
            .get(&id)
            .cloned()
            .ok_or_else(|| "Aset media tidak ditemukan".to_string())?;
        let node = self.build_node_from_media(&info, as_overlay)?;
        let is_video = matches!(node.content, Content::Video { .. });
        let new_id = node.id;
        self.record_undo();
        self.session.scene.root.children.push(node);
        if is_video {
            self.compact_primary_video_track();
        }
        self.sync_timeline_duration();
        self.session.gizmo.set_selection(vec![new_id]);
        self.session.mark_dirty();
        if self.session.clock.is_playing {
            self.sync_audio(false);
        }
        Ok(self.snapshot())
    }

    /// Menghapus aset media dari pustaka proyek.
    pub fn remove_media_asset(&mut self, asset_id_str: &str) -> Result<Value, String> {
        let id = Uuid::parse_str(asset_id_str).map_err(|e| format!("UUID aset tidak valid: {e}"))?;
        self.media.remove_media(id);
        Ok(self.snapshot())
    }

    /// Mengimpor gambar, video, atau audio dari path lokal dan langsung memasukkannya ke `Scene`.
    pub fn import_media(&mut self, path_str: &str) -> Result<Value, String> {
        let trimmed = path_str.trim().trim_matches('"');
        if trimmed.is_empty() {
            return Err("Path berkas tidak boleh kosong".to_string());
        }
        let prepared = StudioMediaStore::prepare_import_file(Path::new(trimmed), |_, _| {})?;
        self.commit_prepared_media(prepared, true, false)
    }

    /// Membuat salinan ringan state scene & media agar export bisa berjalan di luar mutex.
    pub fn export_snapshot(&self) -> ExportSnapshot {
        ExportSnapshot {
            scene: self.session.scene.clone(),
            bg_hex: self.bg_hex.clone(),
            current_time: self.session.clock.time,
            media: self.media.clone_provider(),
            audio_clips: self.build_audio_clips(),
        }
    }

    /// Merender frame aktif dengan GPU `rona-render` dan menyimpannya sebagai file PNG nyata.
    pub fn export_png(&mut self, output_path: &str) -> Result<String, String> {
        run_export_png(self.export_snapshot(), output_path)
    }

    pub fn add_node(&mut self, kind: &str, name: Option<&str>) -> Result<Value, String> {
        let idx = self.next_item_counter;
        self.next_item_counter += 1;

        let offset = ((idx % 6) as f32) * 28.0;
        let base_x = 180.0 + offset;
        let base_y = 140.0 + offset;
        let scene_dur = self.session.scene.effective_duration();

        let node = if let Some(effect_id) = kind.strip_prefix("effect:") {
            let desc = self
                .catalog
                .get_effect(effect_id)
                .ok_or_else(|| format!("Efek '{effect_id}' tidak ditemukan di katalog rona-base"))?;
            let label = name.unwrap_or(&desc.label);
            let mut n = Node::new(label, Content::Effect(desc.default_spec()))
                .with_frame(Frame::rect(
                    0.0,
                    0.0,
                    self.session.scene.width as f32,
                    self.session.scene.height as f32,
                ))
                .with_timing(0.0, scene_dur);
            n.style.opacity = 1.0;
            n
        } else {
            match kind {
                "rect" => {
                    let mut n = Node::new(
                        name.unwrap_or(&format!("Card {idx}")),
                        Content::Shape(ShapeGeometry::Rect),
                    )
                    .with_frame(Frame::rect(base_x, base_y, 260.0, 160.0))
                    .with_timing(0.0, scene_dur);
                    n.style.fills = vec![Bindable::Static(Paint::solid("#3B82F6"))];
                    n.style.corners = CornerSpec::all(20.0);
                    n
                }
                "ellipse" => {
                    let mut n = Node::new(
                        name.unwrap_or(&format!("Circle {idx}")),
                        Content::Shape(ShapeGeometry::Ellipse),
                    )
                    .with_frame(Frame::rect(base_x, base_y, 160.0, 160.0))
                    .with_timing(0.0, scene_dur);
                    n.style.fills = vec![Bindable::Static(Paint::solid("#EC4899"))];
                    n
                }
                "text" => {
                    let mut doc = TextDoc::plain(format!("Headline {idx}"));
                    doc.font_size = 52.0;
                    doc.font_weight = 700;
                    doc.align = TextAlign::Center;
                    doc.vertical_align = VerticalAlign::Middle;

                    let mut n = Node::new(
                        name.unwrap_or(&format!("Text {idx}")),
                        Content::Text(doc),
                    )
                    .with_frame(Frame::at(base_x, base_y))
                    .with_timing(0.0, scene_dur);
                    n.style.fills = vec![Bindable::Static(Paint::solid("#F8FAFC"))];
                    n
                }
                other => {
                    return Err(format!("Jenis node tidak dikenal: '{other}'"));
                }
            }
        };

        let new_id = node.id;
        self.record_undo();
        self.session.scene.root.children.push(node);
        self.sync_timeline_duration();
        self.session.gizmo.set_selection(vec![new_id]);
        self.session.mark_dirty();
        Ok(self.snapshot())
    }

    pub fn update_node(&mut self, node_id: &str, patch: &Value) -> Result<Value, String> {
        let id = Uuid::parse_str(node_id).map_err(|e| format!("UUID tidak valid: {e}"))?;
        let obj = patch
            .as_object()
            .ok_or_else(|| "Patch properti harus berupa objek JSON".to_string())?;

        if !find_node_exists(&self.session.scene.root, id) {
            return Err(format!("Node '{node_id}' tidak ditemukan"));
        }
        let shape_uid_opt = obj
            .get("text_path_from_shape_id")
            .and_then(Value::as_str)
            .and_then(|raw| Uuid::parse_str(raw.trim()).ok());
        let touches_text_metrics = obj.contains_key("text")
            || obj.contains_key("text_spans")
            || obj.contains_key("font_size")
            || obj.contains_key("font_family")
            || obj.contains_key("font_weight")
            || obj.contains_key("italic")
            || obj.contains_key("line_height")
            || obj.contains_key("letter_spacing")
            || obj.contains_key("text_transform");
        let explicit_xy = obj.contains_key("x") || obj.contains_key("y");
        let auto_text_uv: Option<(f32, f32)> = if touches_text_metrics && !explicit_xy {
            find_node_ref(&self.session.scene.root, id).and_then(|n| {
                if let Content::Text(ref doc) = n.content {
                    if n.frame.width.is_auto() || n.frame.height.is_auto() {
                        let u = match doc.align {
                            TextAlign::Left | TextAlign::Justify => 0.0_f32,
                            TextAlign::Center => 0.5_f32,
                            TextAlign::Right => 1.0_f32,
                        };
                        let v = match doc.vertical_align {
                            VerticalAlign::Top => 0.0_f32,
                            VerticalAlign::Middle => 0.5_f32,
                            VerticalAlign::Bottom => 1.0_f32,
                        };
                        return Some((u, v));
                    }
                }
                None
            })
        } else {
            None
        };

        let (eval_wh, shape_wh, old_text_anchor): ((f32, f32), (f32, f32), Option<(f32, f32, f32, f32)>) = {
            let plan = self.session.evaluate();
            let cur_item = plan.items.iter().find(|it| it.node_id == id);
            let wh = cur_item
                .map(|it| (it.local_bounds.width().max(24.0), it.local_bounds.height().max(24.0)))
                .unwrap_or((320.0, 80.0));
            let swh = shape_uid_opt
                .and_then(|suid| {
                    plan.items.iter().find(|it| it.node_id == suid).map(|it| {
                        (
                            it.local_bounds.width().max(16.0),
                            it.local_bounds.height().max(16.0),
                        )
                    })
                })
                .unwrap_or((240.0, 240.0));
            let anchor_pin = auto_text_uv.and_then(|(u, v)| {
                let it = cur_item?;
                let lx = it.local_bounds.min_x + it.local_bounds.width() * u;
                let ly = it.local_bounds.min_y + it.local_bounds.height() * v;
                let m = it.world_matrix;
                let wx = m[0] * lx + m[2] * ly + m[4];
                let wy = m[1] * lx + m[3] * ly + m[5];
                Some((u, v, wx, wy))
            });
            (wh, swh, anchor_pin)
        };
        let shape_path_from_scene: Option<String> = shape_uid_opt.and_then(|shape_uid| {
            let src_node = find_node_ref(&self.session.scene.root, shape_uid)?;
            let Content::Shape(geo) = &src_node.content else {
                return None;
            };
            let cr = src_node.style.corners.radius[0].max(0.0);
            let d = geo.to_svg_path(shape_wh.0, shape_wh.1, cr);
            if d.trim().is_empty() { None } else { Some(d) }
        });
        let abs_start = find_node_abs_start(&self.session.scene.root, id, 0.0).unwrap_or(0.0);
        let scene_dur = self.session.scene.effective_duration().unwrap_or(6.0);
        let local_t = (self.session.clock.time - abs_start).max(0.0);
        self.record_undo();
        let node = find_node_mut(&mut self.session.scene.root, id)
            .ok_or_else(|| format!("Node '{node_id}' tidak ditemukan"))?;
        let node_dur = node.timing.duration.unwrap_or(scene_dur).max(0.05);
        let clamped_t = local_t.clamp(0.0, node_dur);

        if let Some(name) = obj.get("name").and_then(Value::as_str) {
            node.name = name.to_string();
        }
        if let Some(vis) = obj.get("visible").and_then(Value::as_bool) {
            node.visible = vis;
        }
        if let Some(locked) = obj.get("locked").and_then(Value::as_bool) {
            node.locked = locked;
        }
        if let Some(x) = obj.get("x").and_then(Value::as_f64) {
            let v = x as f32;
            node.frame.x = Length::Px(v);
            upsert_if_keyframed(node, anim_prop::FRAME_X, clamped_t, node_dur, v);
        }
        if let Some(y) = obj.get("y").and_then(Value::as_f64) {
            let v = y as f32;
            node.frame.y = Length::Px(v);
            upsert_if_keyframed(node, anim_prop::FRAME_Y, clamped_t, node_dur, v);
        }
        if let Some(w) = obj.get("w").and_then(Value::as_f64) {
            let v = (w as f32).max(1.0);
            node.frame.width = SizeSpec::px(v);
            upsert_if_keyframed(node, anim_prop::FRAME_WIDTH, clamped_t, node_dur, v);
        }
        if let Some(h) = obj.get("h").and_then(Value::as_f64) {
            let v = (h as f32).max(1.0);
            node.frame.height = SizeSpec::px(v);
            upsert_if_keyframed(node, anim_prop::FRAME_HEIGHT, clamped_t, node_dur, v);
        }
        if let Some(rot) = obj.get("rotation").and_then(Value::as_f64) {
            let v = rot as f32;
            node.transform.rotation = v;
            upsert_if_keyframed(node, anim_prop::TRANSFORM_ROTATION, clamped_t, node_dur, v);
        }
        if let Some(sx) = obj.get("scale_x").and_then(Value::as_f64) {
            let v = (sx as f32).clamp(-10.0, 10.0);
            node.transform.scale.x = v;
            upsert_if_keyframed(node, anim_prop::TRANSFORM_SCALE_X, clamped_t, node_dur, v);
        }
        if let Some(sy) = obj.get("scale_y").and_then(Value::as_f64) {
            let v = (sy as f32).clamp(-10.0, 10.0);
            node.transform.scale.y = v;
            upsert_if_keyframed(node, anim_prop::TRANSFORM_SCALE_Y, clamped_t, node_dur, v);
        }
        if let Some(skx) = obj.get("skew_x").and_then(Value::as_f64) {
            let v = (skx as f32).clamp(-60.0, 60.0);
            node.transform.skew.x = v;
            upsert_if_keyframed(node, anim_prop::TRANSFORM_SKEW_X, clamped_t, node_dur, v);
        }
        if let Some(sky) = obj.get("skew_y").and_then(Value::as_f64) {
            let v = (sky as f32).clamp(-60.0, 60.0);
            node.transform.skew.y = v;
            upsert_if_keyframed(node, anim_prop::TRANSFORM_SKEW_Y, clamped_t, node_dur, v);
        }
        if let Some(ax) = obj.get("anchor_x").and_then(Value::as_f64) {
            let v = (ax as f32).clamp(0.0, 1.0);
            node.transform.anchor.x = v;
            upsert_if_keyframed(node, anim_prop::TRANSFORM_ANCHOR_X, clamped_t, node_dur, v);
        }
        if let Some(ay) = obj.get("anchor_y").and_then(Value::as_f64) {
            let v = (ay as f32).clamp(0.0, 1.0);
            node.transform.anchor.y = v;
            upsert_if_keyframed(node, anim_prop::TRANSFORM_ANCHOR_Y, clamped_t, node_dur, v);
        }
        if let Some(op) = obj.get("opacity").and_then(Value::as_f64) {
            let v = (op as f32).clamp(0.0, 1.0);
            node.style.opacity = v;
            upsert_if_keyframed(node, anim_prop::STYLE_OPACITY, clamped_t, node_dur, v);
        }
        if let Some(radius) = obj.get("corner_radius").and_then(Value::as_f64) {
            let v = (radius as f32).max(0.0);
            node.style.corners = CornerSpec::all(v);
            upsert_if_keyframed(node, anim_prop::STYLE_CORNER_RADIUS, clamped_t, node_dur, v);
        }
        if let Some(hex) = obj.get("fill_hex").and_then(Value::as_str) {
            if !hex.trim().is_empty() {
                node.style.fills = vec![Bindable::Static(Paint::solid(hex.trim()))];
            }
        }
        if let Some(bm) = obj.get("blend_mode").and_then(Value::as_str) {
            node.style.blend_mode = parse_blend_mode(bm);
        }
        if let Some(clip) = obj.get("clip_content").and_then(Value::as_bool) {
            node.style.clip_content = clip;
        }
        if obj.contains_key("stroke_width") || obj.contains_key("stroke_hex") {
            let cur_width = node.style.strokes.first().map(|s| s.width).unwrap_or(0.0);
            let cur_hex = node
                .style
                .strokes
                .first()
                .and_then(|s| match s.paint.fallback() {
                    Paint::Solid(c) => Some(c.0.clone()),
                    _ => None,
                })
                .unwrap_or_else(|| "#FFFFFF".to_string());
            let next_w = obj
                .get("stroke_width")
                .and_then(Value::as_f64)
                .map(|v| (v as f32).max(0.0))
                .unwrap_or(cur_width);
            let next_hex = obj
                .get("stroke_hex")
                .and_then(Value::as_str)
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .unwrap_or(cur_hex);
            if next_w <= 0.01 {
                node.style.strokes.clear();
            } else {
                node.style.strokes = vec![StrokeSpec {
                    paint: Bindable::Static(Paint::solid(next_hex)),
                    width: next_w,
                    ..Default::default()
                }];
            }
        }
        if obj.contains_key("shadow_enabled")
            || obj.contains_key("shadow_blur")
            || obj.contains_key("shadow_offset_x")
            || obj.contains_key("shadow_offset_y")
            || obj.contains_key("shadow_hex")
        {
            let cur = node.style.shadows.first().cloned();
            let enabled = obj
                .get("shadow_enabled")
                .and_then(Value::as_bool)
                .unwrap_or(true);
            if !enabled {
                node.style.shadows.clear();
            } else {
                let mut sh = cur.unwrap_or_default();
                if let Some(b) = obj.get("shadow_blur").and_then(Value::as_f64) {
                    sh.blur = (b as f32).clamp(0.0, 200.0);
                }
                if let Some(ox) = obj.get("shadow_offset_x").and_then(Value::as_f64) {
                    sh.offset.x = ox as f32;
                }
                if let Some(oy) = obj.get("shadow_offset_y").and_then(Value::as_f64) {
                    sh.offset.y = oy as f32;
                }
                if let Some(hx) = obj.get("shadow_hex").and_then(Value::as_str) {
                    if !hx.trim().is_empty() {
                        sh.color = Bindable::Static(Color::hex(hx.trim()));
                    }
                }
                node.style.shadows = vec![sh];
            }
        }
        if let Some(mask_val) = obj.get("mask") {
            if mask_val.is_null() {
                node.style.masks.clear();
            } else if let Some(mobj) = mask_val.as_object() {
                let mask_id_opt = mobj
                    .get("mask_node_id")
                    .and_then(Value::as_str)
                    .filter(|s| !s.trim().is_empty())
                    .and_then(|s| Uuid::parse_str(s.trim()).ok());
                if let Some(mask_uid) = mask_id_opt {
                    let kind = match mobj.get("kind").and_then(Value::as_str).unwrap_or("alpha") {
                        "luminance" => MaskKind::Luminance,
                        "inverted_alpha" => MaskKind::InvertedAlpha,
                        "inverted_luminance" => MaskKind::InvertedLuminance,
                        _ => MaskKind::Alpha,
                    };
                    let feather = mobj
                        .get("feather")
                        .and_then(Value::as_f64)
                        .unwrap_or(0.0)
                        .clamp(0.0, 200.0) as f32;
                    let keep_mask_visible = mobj
                        .get("keep_mask_visible")
                        .and_then(Value::as_bool)
                        .unwrap_or(false);
                    node.style.masks = vec![MaskSpec {
                        mask_node_id: Some(mask_uid),
                        kind,
                        mode: MaskCombineMode::Add,
                        feather,
                        keep_mask_visible,
                    }];
                } else {
                    node.style.masks.clear();
                }
            }
        }

        if let Some(fit_str) = obj.get("media_fit").and_then(Value::as_str) {
            let parsed_fit = match fit_str {
                "contain" => Some(MediaFit::Contain),
                "cover" => Some(MediaFit::Cover),
                "fill" => Some(MediaFit::Fill),
                "none" => Some(MediaFit::None),
                _ => None,
            };
            if let Some(f) = parsed_fit {
                match node.content {
                    Content::Image { ref mut fit, .. } | Content::Video { ref mut fit, .. } => {
                        *fit = f;
                    }
                    _ => {}
                }
            }
        }

        if let Content::Text(ref mut doc) = node.content {
            if let Some(arr) = obj.get("text_spans").and_then(Value::as_array) {
                let mut parsed_spans: Vec<TextSpan> = Vec::with_capacity(arr.len().max(1));
                for item in arr {
                    let Some(sp_obj) = item.as_object() else { continue };
                    let txt = sp_obj
                        .get("text")
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                        .to_string();
                    let mut sp = TextSpan::plain(txt);
                    if let Some(w) = sp_obj.get("font_weight").and_then(Value::as_u64) {
                        sp.font_weight = Some((w as u16).clamp(100, 900));
                    }
                    if let Some(it) = sp_obj.get("italic").and_then(Value::as_bool) {
                        sp.italic = it;
                    }
                    if let Some(ul) = sp_obj.get("underline").and_then(Value::as_bool) {
                        sp.underline = ul;
                    }
                    if let Some(strike) = sp_obj.get("strikethrough").and_then(Value::as_bool) {
                        sp.strikethrough = strike;
                    }
                    if let Some(hex) = sp_obj.get("fill_hex").and_then(Value::as_str) {
                        let trimmed = hex.trim();
                        if !trimmed.is_empty() {
                            sp.fill = Some(Bindable::Static(Paint::solid(trimmed)));
                        }
                    }
                    if let Some(fs) = sp_obj.get("font_size").and_then(Value::as_f64) {
                        sp.font_size = Some((fs as f32).clamp(6.0, 400.0));
                    }
                    if let Some(fam) = sp_obj.get("font_family").and_then(Value::as_str) {
                        let trimmed = fam.trim();
                        if !trimmed.is_empty() {
                            sp.font_family = Some(trimmed.to_string());
                        }
                    }
                    parsed_spans.push(sp);
                }
                if parsed_spans.is_empty() {
                    parsed_spans.push(TextSpan::plain(""));
                }
                doc.spans = parsed_spans;
            } else if let Some(text) = obj.get("text").and_then(Value::as_str) {
                if let Some(first) = doc.spans.first_mut() {
                    first.text = Bindable::Static(text.to_string());
                    doc.spans.truncate(1);
                } else {
                    doc.spans.push(TextSpan::plain(text));
                }
            }
            if let Some(size) = obj.get("font_size").and_then(Value::as_f64) {
                doc.font_size = (size as f32).clamp(8.0, 400.0);
            }
            if let Some(fam) = obj.get("font_family").and_then(Value::as_str) {
                if !fam.trim().is_empty() {
                    doc.font_family = fam.trim().to_string();
                }
            }
            if let Some(wt) = obj.get("font_weight").and_then(Value::as_u64) {
                doc.font_weight = (wt as u16).clamp(100, 900);
            }
            if let Some(it) = obj.get("italic").and_then(Value::as_bool) {
                doc.italic = it;
            }
            if let Some(lh) = obj.get("line_height").and_then(Value::as_f64) {
                doc.line_height = (lh as f32).clamp(0.6, 4.0);
            }
            if let Some(ls) = obj.get("letter_spacing").and_then(Value::as_f64) {
                doc.letter_spacing = (ls as f32).clamp(-20.0, 80.0);
            }
            if let Some(al) = obj.get("text_align").and_then(Value::as_str) {
                doc.align = match al {
                    "center" => TextAlign::Center,
                    "right" => TextAlign::Right,
                    "justify" => TextAlign::Justify,
                    _ => TextAlign::Left,
                };
            }
            if let Some(va) = obj.get("vertical_align").and_then(Value::as_str) {
                doc.vertical_align = match va {
                    "middle" => VerticalAlign::Middle,
                    "bottom" => VerticalAlign::Bottom,
                    _ => VerticalAlign::Top,
                };
            }
            if let Some(tt) = obj.get("text_transform").and_then(Value::as_str) {
                doc.text_transform = match tt {
                    "uppercase" => TextTransform::Uppercase,
                    "lowercase" => TextTransform::Lowercase,
                    "capitalize" => TextTransform::Capitalize,
                    "title_case" => TextTransform::TitleCase,
                    _ => TextTransform::None,
                };
            }
            if let Some(preset) = obj.get("text_path_preset").and_then(Value::as_str) {
                if preset == "none" || preset.trim().is_empty() {
                    doc.path = None;
                } else {
                    let radius = obj
                        .get("text_path_radius")
                        .and_then(Value::as_f64)
                        .map(|v| v as f32)
                        .unwrap_or(180.0);
                    let amp = obj
                        .get("text_path_amplitude")
                        .and_then(Value::as_f64)
                        .map(|v| v as f32)
                        .unwrap_or(44.0);
                    if let Some(d) = rona_base::presets::text_path::resolve(preset, radius, amp) {
                        let mut spec = doc.path.take().unwrap_or_default();
                        spec.d = d;
                        doc.path = Some(spec);
                        node.frame.width = SizeSpec::AUTO;
                        node.frame.height = SizeSpec::AUTO;
                    }
                }
            }
            if let Some(ref shape_d) = shape_path_from_scene {
                let mut spec = doc.path.take().unwrap_or_default();
                spec.d = shape_d.clone();
                doc.path = Some(spec);
                node.frame.width = SizeSpec::AUTO;
                node.frame.height = SizeSpec::AUTO;
            }
            if let Some(d_str) = obj.get("text_path_d").and_then(Value::as_str) {
                let trimmed = d_str.trim();
                if trimmed.is_empty() {
                    doc.path = None;
                } else {
                    let mut spec = doc.path.take().unwrap_or_default();
                    spec.d = trimmed.to_string();
                    doc.path = Some(spec);
                    node.frame.width = SizeSpec::AUTO;
                    node.frame.height = SizeSpec::AUTO;
                }
            }
            if let Some(off) = obj.get("text_path_offset").and_then(Value::as_f64) {
                if let Some(ref mut spec) = doc.path {
                    spec.start_offset = Bindable::Static((off as f32).clamp(-1.0, 2.0));
                }
            }
            if let Some(base) = obj.get("text_path_baseline").and_then(Value::as_f64) {
                if let Some(ref mut spec) = doc.path {
                    spec.baseline_offset = Bindable::Static((base as f32).clamp(-200.0, 200.0));
                }
            }
            if let Some(al) = obj.get("text_path_align").and_then(Value::as_str) {
                if let Some(ref mut spec) = doc.path {
                    spec.align = match al {
                        "center" => rona_core::TextPathAlign::Center,
                        "ascender" => rona_core::TextPathAlign::Ascender,
                        "descender" => rona_core::TextPathAlign::Descender,
                        _ => rona_core::TextPathAlign::Baseline,
                    };
                }
            }
            if let Some(sd) = obj.get("text_path_side").and_then(Value::as_str) {
                if let Some(ref mut spec) = doc.path {
                    spec.side = match sd {
                        "inside" => rona_core::TextPathSide::Inside,
                        _ => rona_core::TextPathSide::Outside,
                    };
                }
            }
            if let Some(ef) = obj.get("text_path_effect").and_then(Value::as_str) {
                if let Some(ref mut spec) = doc.path {
                    spec.effect = match ef {
                        "stair_step" => rona_core::TextPathEffect::StairStep,
                        "skew" => rona_core::TextPathEffect::Skew,
                        _ => rona_core::TextPathEffect::Rainbow,
                    };
                }
            }
            if let Some(fit) = obj.get("text_path_fit").and_then(Value::as_bool) {
                if let Some(ref mut spec) = doc.path {
                    spec.fit_to_path = fit;
                }
            }
            if let Some(fl) = obj.get("text_path_flip").and_then(Value::as_bool) {
                if let Some(ref mut spec) = doc.path {
                    spec.flip = fl;
                }
            }
        }
        if let Some(wp) = obj.get("warp_preset").and_then(Value::as_str) {
            if wp == "none" || wp.trim().is_empty() {
                node.style.warp = None;
            } else {
                let bend = obj.get("warp_bend").and_then(Value::as_f64).map(|v| v as f32).unwrap_or(0.5);
                let hd = obj.get("warp_h_distort").and_then(Value::as_f64).map(|v| v as f32).unwrap_or(0.0);
                let vd = obj.get("warp_v_distort").and_then(Value::as_f64).map(|v| v as f32).unwrap_or(0.0);
                let intensity = obj.get("warp_intensity").and_then(Value::as_f64).map(|v| v as f32).unwrap_or(1.0);
                if let Some(mut mesh) = rona_base::presets::warp::resolve(wp, bend, hd, vd) {
                    mesh.intensity = Bindable::Static(intensity.clamp(-2.0, 2.0));
                    node.style.warp = Some(mesh);
                }
            }
        }
        if let Some(wi) = obj.get("warp_intensity").and_then(Value::as_f64) {
            if obj.get("warp_preset").is_none() {
                if let Some(ref mut mesh) = node.style.warp {
                    mesh.intensity = Bindable::Static((wi as f32).clamp(-2.0, 2.0));
                }
            }
        }
        if let Some(raw_mesh) = obj.get("warp_mesh") {
            if raw_mesh.is_null() {
                node.style.warp = None;
            } else if let Ok(mesh) = serde_json::from_value::<rona_core::WarpMesh>(raw_mesh.clone()) {
                if mesh.is_valid() {
                    node.style.warp = Some(mesh);
                }
            }
        }
        if let Some(ts) = obj.get("text_sizing").and_then(Value::as_str) {
            match ts {
                "auto_width" => {
                    node.frame.width = SizeSpec::AUTO;
                    node.frame.height = SizeSpec::AUTO;
                }
                "auto_height" => {
                    if node.frame.width.is_auto() {
                        node.frame.width = SizeSpec::px(eval_wh.0);
                    }
                    node.frame.height = SizeSpec::AUTO;
                }
                "fixed" => {
                    if node.frame.width.is_auto() {
                        node.frame.width = SizeSpec::px(eval_wh.0);
                    }
                    if node.frame.height.is_auto() {
                        node.frame.height = SizeSpec::px(eval_wh.1);
                    }
                }
                _ => {}
            }
        }

        if let Content::Effect(ref mut fx) = node.content {
            if let Some(params) = obj.get("effect_params").and_then(Value::as_object) {
                for (k, v) in params {
                    if let Some(num) = v.as_f64() {
                        fx.params
                            .insert(k.clone(), Bindable::Static(ParamValue::Float(num as f32)));
                    } else if let Some(b) = v.as_bool() {
                        fx.params
                            .insert(k.clone(), Bindable::Static(ParamValue::Bool(b)));
                    } else if let Some(s) = v.as_str() {
                        if s.starts_with('#') {
                            fx.params.insert(
                                k.clone(),
                                Bindable::Static(ParamValue::Color(Color::hex(s))),
                            );
                        } else {
                            fx.params.insert(
                                k.clone(),
                                Bindable::Static(ParamValue::String(s.to_string())),
                            );
                        }
                    }
                }
            }
        }

        if let Some(script_val) = obj.get("script") {
            if let Some(s) = script_val.as_str() {
                node.script = if s.trim().is_empty() { None } else { Some(s.to_string()) };
            } else if script_val.is_null() {
                node.script = None;
            }
        }
        if let Some(vol) = obj.get("audio_volume").and_then(Value::as_f64) {
            node.audio.volume = (vol as f32).clamp(0.0, 2.0);
        }
        if let Some(muted) = obj.get("audio_muted").and_then(Value::as_bool) {
            node.audio.muted = muted;
        }
        if let Some(pan) = obj.get("audio_pan").and_then(Value::as_f64) {
            node.audio.pan = (pan as f32).clamp(-1.0, 1.0);
        }
        if let Some(fi) = obj.get("audio_fade_in").and_then(Value::as_f64) {
            node.audio.fade.in_sec = fi.max(0.0);
        }
        if let Some(fo) = obj.get("audio_fade_out").and_then(Value::as_f64) {
            node.audio.fade.out_sec = fo.max(0.0);
        }
        if let Content::Video {
            ref mut speed,
            ref mut reversed,
            ref mut loop_media,
            ..
        } = node.content
        {
            if let Some(spv) = obj.get("video_speed").and_then(Value::as_f64) {
                *speed = spv.clamp(0.1, 8.0);
            }
            if let Some(rev) = obj.get("video_reversed").and_then(Value::as_bool) {
                *reversed = rev;
            }
            if let Some(lp) = obj.get("video_loop").and_then(Value::as_bool) {
                *loop_media = lp;
            }
        }
        if let Some(preset) = obj.get("anim_preset").and_then(Value::as_str) {
            let tx = match node.frame.x { Length::Px(v) => v, _ => 0.0 };
            let ty = match node.frame.y { Length::Px(v) => v, _ => 0.0 };
            node.anim = match preset {
                "pop_in" => rona_base::presets::pop_in(0.6),
                "fade_in" => rona_base::presets::fade_in(0.6),
                "fade_out" => rona_base::presets::fade_out(0.6),
                "slide_up" => rona_base::presets::slide_in(tx, ty, 0.0, 120.0, 0.6),
                "slide_left" => rona_base::presets::slide_in(tx, ty, 160.0, 0.0, 0.6),
                "slide_right" => rona_base::presets::slide_in(tx, ty, -160.0, 0.0, 0.6),
                "slide_down" => rona_base::presets::slide_in(tx, ty, 0.0, -120.0, 0.6),
                _ => rona_core::Animation::default(),
            };
        }

        self.session.mark_dirty();
        if let Some((u, v, old_wx, old_wy)) = old_text_anchor {
            let new_pt = self
                .session
                .evaluate()
                .items
                .iter()
                .find(|it| it.node_id == id)
                .map(|it| {
                    let lx = it.local_bounds.min_x + it.local_bounds.width() * u;
                    let ly = it.local_bounds.min_y + it.local_bounds.height() * v;
                    let m = it.world_matrix;
                    (m[0] * lx + m[2] * ly + m[4], m[1] * lx + m[3] * ly + m[5])
                });
            if let Some((new_wx, new_wy)) = new_pt {
                let dx = old_wx - new_wx;
                let dy = old_wy - new_wy;
                if dx.abs() > 1e-3 || dy.abs() > 1e-3 {
                    if let Some(n) = find_node_mut(&mut self.session.scene.root, id) {
                        if let Length::Px(ref mut x) = n.frame.x {
                            *x += dx;
                        }
                        if let Length::Px(ref mut y) = n.frame.y {
                            *y += dy;
                        }
                    }
                    self.session.mark_dirty();
                }
            }
        }
        if self.session.clock.is_playing {
            self.sync_audio(false);
        }
        Ok(self.snapshot())
    }

    pub fn delete_selected(&mut self) -> Value {
        let selected = self.session.gizmo.selected.clone();
        if !selected.is_empty() {
            self.record_undo();
            remove_nodes(&mut self.session.scene.root, &selected);
            self.compact_primary_video_track();
            self.sync_timeline_duration();
            self.session.gizmo.clear_selection();
            self.session.mark_dirty();
            if self.session.clock.is_playing {
                self.sync_audio(false);
            }
        }
        self.snapshot()
    }


    /// Mengumpulkan seluruh klip audio aktif dari `Scene` untuk playback maupun export WAV.
    pub fn build_audio_clips(&self) -> Vec<AudioTrackClip> {
        let mut clips = Vec::new();
        collect_audio_clips(&self.session.scene.root, &self.media, &mut clips);
        clips
    }

    /// No-op kompatibilitas: pemompaan buffer audio real-time kini berjalan otomatis di thread `rona-audio-feeder`.
    pub fn pump_audio(&mut self) -> usize {
        0
    }

    /// Merender mixdown audio seluruh track `Content::Audio` ke file WAV 48kHz stereo.
    pub fn export_wav(&self, output_path: &str) -> Result<String, String> {
        run_export_wav(self.export_snapshot(), output_path)
    }

    /// Merender seluruh frame scene ke folder sebagai urutan PNG (`frame_00001.png`, ...).
    pub fn export_image_sequence(&mut self, dir_path: &str) -> Result<Value, String> {
        run_export_image_sequence(self.export_snapshot(), dir_path)
    }

    /// Mengubah urutan layer (z-order) di tingkat root scene.
    pub fn reorder_node(&mut self, node_id: &str, target_index: usize) -> Result<Value, String> {
        let id = Uuid::parse_str(node_id).map_err(|e| format!("UUID tidak valid: {e}"))?;
        let children = &mut self.session.scene.root.children;
        let cur = children
            .iter()
            .position(|c| c.id == id)
            .ok_or_else(|| format!("Layer '{node_id}' tidak ditemukan di root"))?;
        let dest = target_index.min(children.len().saturating_sub(1));
        if cur != dest {
            self.record_undo();
            let node = self.session.scene.root.children.remove(cur);
            self.session.scene.root.children.insert(dest, node);
            self.session.mark_dirty();
        }
        Ok(self.snapshot())
    }

    /// Menggandakan seluruh node yang sedang dipilih dengan UUID baru dan offset kecil.
    pub fn duplicate_selected(&mut self) -> Result<Value, String> {
        let selected = self.session.gizmo.selected.clone();
        if selected.is_empty() {
            return Ok(self.snapshot());
        }
        self.record_undo();
        let mut new_ids = Vec::new();
        for sid in &selected {
            if let Some(orig) = self
                .session
                .scene
                .root
                .children
                .iter()
                .find(|c| c.id == *sid)
                .cloned()
            {
                let mut dup = clone_node_with_new_ids(&orig);
                dup.name = format!("{} Copy", orig.name);
                if let Length::Px(ref mut x) = dup.frame.x {
                    *x += 24.0;
                }
                if let Length::Px(ref mut y) = dup.frame.y {
                    *y += 24.0;
                }
                new_ids.push(dup.id);
                self.session.scene.root.children.push(dup);
            }
        }
        if !new_ids.is_empty() {
            self.sync_timeline_duration();
            self.session.gizmo.set_selection(new_ids);
            self.session.mark_dirty();
        }
        Ok(self.snapshot())
    }

    /// Mengelompokkan node terpilih ke dalam satu node `Content::Group` baru.
    pub fn group_selected(&mut self) -> Result<Value, String> {
        let selected = self.session.gizmo.selected.clone();
        if selected.len() < 2 {
            return Err("Pilih minimal 2 layer untuk dijadikan Group".to_string());
        }
        let mut min_x = f32::INFINITY;
        let mut min_y = f32::INFINITY;
        let mut max_x = f32::NEG_INFINITY;
        let mut max_y = f32::NEG_INFINITY;
        let mut extracted = Vec::new();
        let mut insert_at = self.session.scene.root.children.len();

        let mut remaining = Vec::new();
        for (idx, child) in self.session.scene.root.children.drain(..).enumerate() {
            if selected.contains(&child.id) {
                insert_at = insert_at.min(idx);
                let x = match child.frame.x { Length::Px(v) => v, _ => 0.0 };
                let y = match child.frame.y { Length::Px(v) => v, _ => 0.0 };
                let w = match child.frame.width.value { Length::Px(v) => v, _ => 100.0 };
                let h = match child.frame.height.value { Length::Px(v) => v, _ => 100.0 };
                min_x = min_x.min(x);
                min_y = min_y.min(y);
                max_x = max_x.max(x + w);
                max_y = max_y.max(y + h);
                extracted.push(child);
            } else {
                remaining.push(child);
            }
        }
        if extracted.is_empty() {
            self.session.scene.root.children = remaining;
            return Err("Layer terpilih tidak ditemukan di tingkat root".to_string());
        }
        self.session.scene.root.children = remaining;
        self.record_undo();

        let scene_dur = self.session.scene.effective_duration().unwrap_or(6.0);
        let mut min_start = f64::INFINITY;
        let mut max_end = 0.0_f64;
        for c in &extracted {
            let s = c.timing.start.max(0.0);
            let d = c.timing.duration.unwrap_or_else(|| (scene_dur - s).max(0.2));
            min_start = min_start.min(s);
            max_end = max_end.max(s + d);
        }
        if !min_start.is_finite() {
            min_start = 0.0;
        }
        let group_dur = (max_end - min_start).max(0.2);

        let gw = (max_x - min_x).max(1.0);
        let gh = (max_y - min_y).max(1.0);
        for c in &mut extracted {
            if let Length::Px(ref mut x) = c.frame.x {
                *x -= min_x;
            }
            if let Length::Px(ref mut y) = c.frame.y {
                *y -= min_y;
            }
            c.timing.start = (c.timing.start - min_start).max(0.0);
        }
        let mut group = Node::new("Group", Content::Empty).with_role("group")
            .with_frame(Frame::rect(min_x, min_y, gw, gh))
            .with_timing(min_start, Some(group_dur));
        group.children = extracted;
        let gid = group.id;
        let pos = insert_at.min(self.session.scene.root.children.len());
        self.session.scene.root.children.insert(pos, group);
        self.sync_timeline_duration();
        self.session.gizmo.set_selection(vec![gid]);
        self.session.mark_dirty();
        Ok(self.snapshot())
    }

    /// Membongkar `Content::Group` terpilih kembali ke layer root.
    pub fn ungroup_selected(&mut self) -> Result<Value, String> {
        let selected = self.session.gizmo.selected.clone();
        if selected.len() != 1 {
            return Err("Pilih tepat 1 Group untuk dibongkar".to_string());
        }
        let gid = selected[0];
        let pos = self
            .session
            .scene
            .root
            .children
            .iter()
            .position(|c| c.id == gid && matches!(c.content, Content::Empty) && !c.children.is_empty())
            .ok_or_else(|| "Layer terpilih bukan Group di tingkat root".to_string())?;
        self.record_undo();
        let group = self.session.scene.root.children.remove(pos);
        let gx = match group.frame.x { Length::Px(v) => v, _ => 0.0 };
        let gy = match group.frame.y { Length::Px(v) => v, _ => 0.0 };
        let mut new_sel = Vec::new();
        let g_start = group.timing.start.max(0.0);
        for (i, mut child) in group.children.into_iter().enumerate() {
            if let Length::Px(ref mut x) = child.frame.x {
                *x += gx;
            }
            if let Length::Px(ref mut y) = child.frame.y {
                *y += gy;
            }
            child.timing.start = (child.timing.start + g_start).max(0.0);
            new_sel.push(child.id);
            self.session.scene.root.children.insert(pos + i, child);
        }
        self.sync_timeline_duration();
        self.session.gizmo.set_selection(new_sel);
        self.session.mark_dirty();
        Ok(self.snapshot())
    }

    /// Mengatur waktu mulai (`start`) dan durasi (`duration`) sebuah klip di timeline.
    /// Jika `preview == true`, perubahan langsung diterapkan ke scene untuk live preview tanpa menumpuk Undo;
    /// saat commit (`preview == false`), snapshot sebelum drag disimpan sebagai 1 langkah Undo.
    pub fn set_node_timing(
        &mut self,
        node_id: &str,
        start: f64,
        duration: Option<f64>,
        in_point: Option<f64>,
        preview: bool,
    ) -> Result<Value, String> {
        let id = Uuid::parse_str(node_id).map_err(|e| format!("UUID tidak valid: {e}"))?;
        if !find_node_exists(&self.session.scene.root, id) {
            return Err(format!("Node '{node_id}' tidak ditemukan"));
        }
        if preview {
            if self.pre_drag_scene.is_none() {
                self.pre_drag_scene = Some((
                    self.session.scene.clone(),
                    self.session.gizmo.selected.clone(),
                ));
            }
        } else if let Some(pre) = self.pre_drag_scene.take() {
            self.push_undo_state(pre);
        } else {
            self.record_undo();
        }
        let mut is_primary_video = false;
        if let Some(node) = find_node_mut(&mut self.session.scene.root, id) {
            node.timing.start = start.max(0.0);
            node.timing.duration = duration.map(|d| d.max(0.05));
            if let Some(ip) = in_point {
                match &mut node.content {
                    Content::Video { in_point: ref mut cur, .. }
                    | Content::Audio { in_point: ref mut cur, .. } => {
                        *cur = ip.max(0.0);
                    }
                    _ => {}
                }
            }
            is_primary_video = matches!(node.content, Content::Video { .. });
        }
        if is_primary_video {
            self.compact_primary_video_track();
        }
        expand_parent_groups_for_node(&mut self.session.scene.root, id, true);
        self.sync_timeline_duration();
        self.session.mark_dirty();
        if self.session.clock.is_playing {
            self.sync_audio(false);
        }
        Ok(self.snapshot())
    }

    /// Menambah atau menghapus keyframe pada posisi playhead untuk node terpilih (termasuk isi grup).
    pub fn toggle_keyframe_at_playhead(&mut self, node_id: &str) -> Result<Value, String> {
        let id = Uuid::parse_str(node_id).map_err(|e| format!("UUID tidak valid: {e}"))?;
        let abs_start = find_node_abs_start(&self.session.scene.root, id, 0.0)
            .ok_or_else(|| format!("Node '{node_id}' tidak ditemukan"))?;
        let scene_dur = self.session.scene.effective_duration().unwrap_or(6.0);
        let local_t = (self.session.clock.time - abs_start).max(0.0);

        self.record_undo();
        if let Some(node) = find_node_mut(&mut self.session.scene.root, id) {
            let node_dur = node.timing.duration.unwrap_or(scene_dur).max(0.05);
            let clamped_t = local_t.clamp(0.0, node_dur);
            let has_near = node.anim.tracks.values().any(|tr| {
                tr.keyframes
                    .iter()
                    .any(|kf| (kf.resolved_time(node_dur) - clamped_t).abs() <= 0.05)
            });

            if has_near {
                for tr in node.anim.tracks.values_mut() {
                    tr.keyframes
                        .retain(|kf| (kf.resolved_time(node_dur) - clamped_t).abs() > 0.05);
                }
                node.anim.tracks.retain(|_, tr| !tr.keyframes.is_empty());
            } else {
                let x = match node.frame.x { Length::Px(v) => v, _ => 0.0 };
                let y = match node.frame.y { Length::Px(v) => v, _ => 0.0 };
                let rot = node.transform.rotation;
                let op = node.style.opacity;
                let pairs: [(&str, f32); 4] = [
                    (anim_prop::FRAME_X, x),
                    (anim_prop::FRAME_Y, y),
                    (anim_prop::TRANSFORM_ROTATION, rot),
                    (anim_prop::STYLE_OPACITY, op),
                ];
                for (path, val) in pairs {
                    let tr = node.anim.tracks.entry(path.to_string()).or_default();
                    tr.keyframes.push(
                        TrackKeyframe::new(clamped_t, val).with_easing(rona_base::presets::easing::ease_in_out()),
                    );
                    tr.keyframes.sort_by(|a, b| {
                        a.resolved_time(node_dur)
                            .total_cmp(&b.resolved_time(node_dur))
                    });
                }
            }
        }
        self.session.mark_dirty();
        Ok(self.snapshot())
    }

    /// Menambah atau menghapus keyframe HANYA untuk satu properti spesifik (persis `TogglePropKeyframe` egui).
    pub fn toggle_prop_keyframe(
        &mut self,
        node_id: &str,
        prop: &str,
        value: Option<f32>,
    ) -> Result<Value, String> {
        let id = Uuid::parse_str(node_id).map_err(|e| format!("UUID tidak valid: {e}"))?;
        let abs_start = find_node_abs_start(&self.session.scene.root, id, 0.0)
            .ok_or_else(|| format!("Node '{node_id}' tidak ditemukan"))?;
        let scene_dur = self.session.scene.effective_duration().unwrap_or(6.0);
        let local_t = (self.session.clock.time - abs_start).max(0.0);

        self.record_undo();
        if let Some(node) = find_node_mut(&mut self.session.scene.root, id) {
            let node_dur = node.timing.duration.unwrap_or(scene_dur).max(0.05);
            let clamped_t = local_t.clamp(0.0, node_dur);
            let resolved_val = value.unwrap_or_else(|| read_node_prop_value(node, prop));
            toggle_single_prop_kf(node, prop, clamped_t, node_dur, resolved_val);
            // Persis egui (`reel_executor.rs`): ScaleX dan ScaleY berpasangan saat toggle Skala
            if prop == anim_prop::TRANSFORM_SCALE_X {
                let sy = node.transform.scale.y;
                toggle_single_prop_kf(node, anim_prop::TRANSFORM_SCALE_Y, clamped_t, node_dur, sy);
            }
        }
        self.session.mark_dirty();
        Ok(self.snapshot())
    }

    /// Menggeser seluruh keyframe yang berada dekat `from_time` ke `to_time` (waktu lokal klip).
    pub fn move_keyframe(&mut self, node_id: &str, from_time: f64, to_time: f64) -> Result<Value, String> {
        let id = Uuid::parse_str(node_id).map_err(|e| format!("UUID tidak valid: {e}"))?;
        if !find_node_exists(&self.session.scene.root, id) {
            return Err(format!("Node '{node_id}' tidak ditemukan"));
        }
        let scene_dur = self.session.scene.effective_duration().unwrap_or(6.0);
        self.record_undo();
        if let Some(node) = find_node_mut(&mut self.session.scene.root, id) {
            let node_dur = node.timing.duration.unwrap_or(scene_dur).max(0.05);
            let dest = to_time.clamp(0.0, node_dur);
            for tr in node.anim.tracks.values_mut() {
                for kf in &mut tr.keyframes {
                    if (kf.resolved_time(node_dur) - from_time).abs() <= 0.05 {
                        kf.from_end = false;
                        kf.time = dest;
                    }
                }
                tr.keyframes.sort_by(|a, b| {
                    a.resolved_time(node_dur)
                        .total_cmp(&b.resolved_time(node_dur))
                });
            }
        }
        self.session.mark_dirty();
        Ok(self.snapshot())
    }

    /// Mengatur kurva easing untuk keyframe pada `time` (atau segmen keyframe sebelum `time`).
    pub fn set_keyframe_easing(&mut self, node_id: &str, time: f64, easing: &str) -> Result<Value, String> {
        let id = Uuid::parse_str(node_id).map_err(|e| format!("UUID tidak valid: {e}"))?;
        if !find_node_exists(&self.session.scene.root, id) {
            return Err(format!("Node '{node_id}' tidak ditemukan"));
        }
        let kind = parse_easing_kind(easing);
        let scene_dur = self.session.scene.effective_duration().unwrap_or(6.0);
        self.record_undo();
        if let Some(node) = find_node_mut(&mut self.session.scene.root, id) {
            let node_dur = node.timing.duration.unwrap_or(scene_dur).max(0.05);
            for tr in node.anim.tracks.values_mut() {
                let mut matched = false;
                for kf in &mut tr.keyframes {
                    if (kf.resolved_time(node_dur) - time).abs() <= 0.05 {
                        kf.easing = kind.clone();
                        matched = true;
                    }
                }
                if !matched {
                    let prev_idx = tr
                        .keyframes
                        .iter()
                        .enumerate()
                        .filter(|(_, kf)| kf.resolved_time(node_dur) <= time + 0.05)
                        .max_by(|(_, a), (_, b)| {
                            a.resolved_time(node_dur)
                                .total_cmp(&b.resolved_time(node_dur))
                        })
                        .map(|(idx, _)| idx);
                    if let Some(idx) = prev_idx {
                        tr.keyframes[idx].easing = kind.clone();
                    }
                }
            }
        }
        self.session.mark_dirty();
        Ok(self.snapshot())
    }

    /// Menyusun ulang klip video di track video utama secara berurutan (CapCut-style reorder).
    pub fn reorder_video_clip(&mut self, node_id: &str, target_index: usize) -> Result<Value, String> {
        let id = Uuid::parse_str(node_id).map_err(|e| format!("UUID tidak valid: {e}"))?;
        let scene_dur = self.session.scene.effective_duration().unwrap_or(6.0);
        let mut videos: Vec<(Uuid, f64, usize)> = self
            .session
            .scene
            .root
            .children
            .iter()
            .enumerate()
            .filter(|(_, c)| matches!(c.content, Content::Video { .. }))
            .map(|(idx, c)| (c.id, c.timing.start.max(0.0), idx))
            .collect();
        videos.sort_by(|a, b| a.1.total_cmp(&b.1).then_with(|| a.2.cmp(&b.2)));

        let cur_pos = videos
            .iter()
            .position(|(vid, _, _)| *vid == id)
            .ok_or_else(|| "Klip video tidak ditemukan di track video utama".to_string())?;
        let dest = target_index.min(videos.len().saturating_sub(1));
        if cur_pos == dest {
            return Ok(self.snapshot());
        }

        let base_start = videos.first().map(|v| v.1).unwrap_or(0.0);
        let moved = videos.remove(cur_pos);
        videos.insert(dest, moved);

        self.record_undo();
        let mut cursor = base_start;
        for (vid, _, _) in videos {
            if let Some(node) = self
                .session
                .scene
                .root
                .children
                .iter_mut()
                .find(|c| c.id == vid)
            {
                let d = node.timing.duration.unwrap_or(scene_dur).max(0.1);
                node.timing.start = cursor;
                node.timing.duration = Some(d);
                cursor += d;
            }
        }
        self.sync_timeline_duration();
        self.session.mark_dirty();
        Ok(self.snapshot())
    }

    /// Memperbarui pengaturan canvas scene (resolusi, FPS, durasi, nama, warna latar).
    pub fn update_scene_settings(&mut self, patch: &Value) -> Result<Value, String> {
        let obj = patch
            .as_object()
            .ok_or_else(|| "Patch scene harus berupa objek JSON".to_string())?;
        self.record_undo();
        if let Some(name) = obj.get("name").and_then(Value::as_str) {
            if !name.trim().is_empty() {
                self.session.scene.root.name = name.trim().to_string();
            }
        }
        if let Some(w) = obj.get("width").and_then(Value::as_u64) {
            self.session.scene.width = (w as u32).clamp(64, 7680);
        }
        if let Some(h) = obj.get("height").and_then(Value::as_u64) {
            self.session.scene.height = (h as u32).clamp(64, 4320);
        }
        if let Some(fps) = obj.get("fps").and_then(Value::as_u64) {
            let f = (fps as u32).clamp(1, 120);
            self.session.scene.fps = f;
            self.session.clock.fps = f;
        }
        if let Some(dur) = obj.get("duration").and_then(Value::as_f64) {
            let d = dur.max(0.5);
            self.session.scene.root.timing.duration = Some(d);
            self.session.clock.duration = Some(d);
        }
        if let Some(bg) = obj.get("bg_hex").and_then(Value::as_str) {
            if !bg.trim().is_empty() {
                self.bg_hex = bg.trim().to_string();
                self.session.set_background_hex(Some(self.bg_hex.clone()));
            }
        }
        if let Some(sc) = obj.get("root_script").and_then(Value::as_str) {
            let trimmed = sc.trim();
            self.session.scene.root.script = if trimmed.is_empty() {
                None
            } else {
                Some(sc.to_string())
            };
        }
        if let Some(up) = obj.get("upsert_input").and_then(Value::as_object) {
            if let Some(key) = up.get("key").and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty()) {
                let label = up
                    .get("label")
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .unwrap_or(key)
                    .to_string();
                let kind_str = up.get("kind").and_then(Value::as_str).unwrap_or("text");
                let kind = match kind_str {
                    "number" => InputKind::Number {
                        min: up.get("min").and_then(Value::as_f64).unwrap_or(-10000.0),
                        max: up.get("max").and_then(Value::as_f64).unwrap_or(10000.0),
                        step: up.get("step").and_then(Value::as_f64).unwrap_or(1.0),
                    },
                    "color" => InputKind::Color,
                    "boolean" => InputKind::Boolean,
                    _ => InputKind::Text,
                };
                let default_value = up.get("default_value").cloned().unwrap_or_else(|| match kind_str {
                    "number" => json!(0.0),
                    "color" => json!("#6366F1"),
                    "boolean" => json!(false),
                    _ => json!(""),
                });
                let def = InputDef {
                    key: key.to_string(),
                    label,
                    kind,
                    default_value,
                    group: up.get("group").and_then(Value::as_str).map(|s| s.to_string()),
                    description: up.get("description").and_then(Value::as_str).map(|s| s.to_string()),
                };
                if let Some(existing) = self.session.scene.inputs.iter_mut().find(|i| i.key == key) {
                    *existing = def;
                } else {
                    self.session.scene.inputs.push(def);
                }
            }
        }
        if let Some(rm_key) = obj.get("remove_input_key").and_then(Value::as_str) {
            self.session.scene.inputs.retain(|i| i.key != rm_key);
        }
        self.session
            .camera
            .fit_scene(self.session.scene.width, self.session.scene.height, 32.0);
        self.session.mark_dirty();
        Ok(self.snapshot())
    }


    /// Membagi layer terpilih tepat di posisi `playhead` saat ini.
    pub fn split_node_at_playhead(&mut self, node_id: &str) -> Result<Value, String> {
        let id = Uuid::parse_str(node_id).map_err(|e| format!("UUID tidak valid: {e}"))?;
        let t = self.session.clock.time;
        let scene_dur = self.session.scene.effective_duration().unwrap_or(6.0);

        let pos = self
            .session
            .scene
            .root
            .children
            .iter()
            .position(|c| c.id == id)
            .ok_or_else(|| "Hanya layer di tingkat root yang dapat di-split".to_string())?;

        let orig = self.session.scene.root.children[pos].clone();
        let start = orig.timing.start;
        let end = orig.timing.duration.map_or(scene_dur, |d| start + d);
        if t <= start + 0.05 || t >= end - 0.05 {
            return Err("Playhead harus berada di tengah klip untuk melakukan split".to_string());
        }

        self.record_undo();
        let left_dur = t - start;
        let right_dur = end - t;

        let mut right = clone_node_with_new_ids(&orig);
        right.name = format!("{} (2)", orig.name);
        right.timing.start = t;
        right.timing.duration = Some(right_dur);
        match right.content {
            Content::Video { ref mut in_point, speed, .. } => {
                *in_point += left_dur * (speed as f64).max(0.1);
            }
            Content::Audio { ref mut in_point, speed, .. } => {
                *in_point += left_dur * (speed as f64).max(0.1);
            }
            _ => {}
        }

        self.session.scene.root.children[pos].timing.duration = Some(left_dur);
        let right_id = right.id;
        self.session.scene.root.children.insert(pos + 1, right);
        self.sync_timeline_duration();
        self.session.gizmo.set_selection(vec![right_id]);
        self.session.mark_dirty();
        Ok(self.snapshot())
    }

    /// Mengimpor gambar langsung dari byte mentah (mis. paste clipboard `Ctrl+V`).
    pub fn import_media_bytes(&mut self, name: &str, bytes: &[u8]) -> Result<Value, String> {
        if bytes.is_empty() {
            return Err("Data gambar kosong".to_string());
        }
        let safe_name = if name.trim().is_empty() { "clipboard.png" } else { name.trim() };
        let tmp = std::env::temp_dir().join(format!("rona_clip_{}_{}", Uuid::new_v4(), safe_name));
        std::fs::write(&tmp, bytes).map_err(|e| format!("Gagal menulis file sementara: {e}"))?;
        self.import_media(&tmp.to_string_lossy())
    }

    /// Menerapkan konfigurasi magnet (`threshold_px` & `angle_magnet_deg`) secara langsung.
    pub fn set_snap_config(&mut self, threshold_px: f32, angle_magnet_deg: f32) -> Value {
        self.session.snap.config.threshold_px = threshold_px.clamp(1.0, 32.0);
        self.session.snap.config.angle_magnet_deg = angle_magnet_deg.clamp(0.5, 20.0);
        self.snapshot()
    }

    /// Menerapkan konfigurasi gizmo viewport secara langsung (murni setting, tanpa coupling mode).
    pub fn set_gizmo_config(&mut self, config: GizmoConfig) -> Value {
        self.session.set_gizmo_config(config);
        self.snapshot()
    }

    /// Menerapkan aturan izin & perilaku interaksi viewport (multiselect, marquee, read-only, dll.).
    pub fn set_interaction_config(&mut self, config: InteractionConfig) -> Value {
        self.session.set_interaction_config(config);
        self.snapshot()
    }

    /// Menerapkan seluruh konfigurasi terpadu `ViewportConfig` sekaligus (termasuk preset).
    pub fn set_viewport_config(&mut self, config: ViewportConfig) -> Value {
        self.session.apply_config(config);
        self.snapshot()
    }

    /// Mengekspor scene ke file MP4 nyata menggunakan GPU PNG sequence + WAV mixdown + CLI `ffmpeg`.
    pub fn export_mp4(&mut self, output_path: &str) -> Result<String, String> {
        run_export_mp4(self.export_snapshot(), output_path)
    }

    pub fn apply_template(&mut self, template_id: &str) -> Result<Value, String> {
        let (scene, bg) = studio_extra::build_template_scene(template_id)?;
        let vw = self.session.camera.viewport_size.0.max(1);
        let vh = self.session.camera.viewport_size.1.max(1);
        let vp_config = self.session.config();

        let prev_renderer = self.session.take_renderer();
        let mut session = ViewportSession::new(scene, vw, vh)
            .with_script_runtime(Arc::new(BoaScriptRuntime::new()));
        session.apply_config(vp_config);
        session.set_background_hex(Some(bg.clone()));
        if let Some(r) = prev_renderer {
            session.attach_renderer(r);
        }
        session.camera.fit_scene(session.scene.width, session.scene.height, 32.0);

        self.record_undo();
        self.session = session;
        self.bg_hex = bg;
        self.current_path = None;
        self.session.mark_dirty();
        Ok(self.snapshot())
    }

    pub fn get_brand_kit(&self) -> BrandKit {
        studio_extra::load_brand_kit()
    }

    pub fn save_brand_kit(&self, kit: BrandKit) -> Result<BrandKit, String> {
        studio_extra::save_brand_kit(&kit)?;
        Ok(kit)
    }

    pub fn get_recent_projects(&self) -> Vec<studio_extra::RecentProjectEntry> {
        studio_extra::load_recent_projects()
    }

    pub fn get_settings(&self) -> Value {
        studio_extra::load_settings()
    }

    pub fn save_settings(&mut self, val: Value) -> Result<Value, String> {
        studio_extra::save_settings(&val)?;
        if let Some(th) = val.get("snap_threshold_px").and_then(Value::as_f64) {
            self.session.snap.config.threshold_px = (th as f32).clamp(1.0, 32.0);
        }
        if let Some(am) = val.get("angle_magnet_deg").and_then(Value::as_f64) {
            self.session.snap.config.angle_magnet_deg = (am as f32).clamp(0.5, 20.0);
        }
        if let Some(g) = val.get("gizmo").and_then(|v| serde_json::from_value::<GizmoConfig>(v.clone()).ok()) {
            self.session.set_gizmo_config(g);
        }
        if let Some(ic) = val.get("interaction").and_then(|v| serde_json::from_value::<InteractionConfig>(v.clone()).ok()) {
            self.session.set_interaction_config(ic);
        }
        Ok(val)
    }

    /// Menjalankan perintah teks AI lokal (offline, tanpa API key) untuk mengedit scene langsung.
    pub fn run_ai_command(&mut self, prompt: &str) -> Result<Value, String> {
        let p = prompt.trim().to_lowercase();
        if p.is_empty() {
            return Err("Masukkan instruksi terlebih dahulu".to_string());
        }
        let message = if p.contains("group") {
            self.group_selected()?;
            "Layer terpilih berhasil digabungkan menjadi Group."
        } else if p.contains("ungroup") {
            self.ungroup_selected()?;
            "Group berhasil dibongkar."
        } else if p.contains("duplikat") || p.contains("duplicate") || p.contains("copy") {
            self.duplicate_selected()?;
            "Layer terpilih berhasil diduplikat."
        } else if p.contains("hapus") || p.contains("delete") {
            self.delete_selected();
            "Layer terpilih dihapus."
        } else if p.contains("fit") {
            self.session.camera.fit_scene(self.session.scene.width, self.session.scene.height, 32.0);
            "Kamera disesuaikan ke seluruh scene."
        } else if p.contains("teks") || p.contains("text") || p.contains("judul") {
            let label = prompt
                .split('\'')
                .nth(1)
                .or_else(|| prompt.split('"').nth(1))
                .unwrap_or("Headline Baru");
            self.add_node("text", Some(label))?;
            "Layer teks baru ditambahkan."
        } else if p.contains("lingkaran") || p.contains("circle") || p.contains("ellipse") {
            self.add_node("ellipse", Some("AI Circle"))?;
            "Shape ellipse ditambahkan."
        } else if p.contains("kotak") || p.contains("card") || p.contains("rect") {
            self.add_node("rect", Some("AI Card"))?;
            "Shape rect ditambahkan."
        } else if p.contains("undo") || p.contains("batal") {
            self.undo()?;
            "Langkah terakhir di-undo."
        } else if p.contains("redo") {
            self.redo()?;
            "Langkah di-redo."
        } else if let Some(hex_pos) = prompt.find('#') {
            let hex: String = prompt[hex_pos..].chars().take(7).collect();
            if hex.len() == 7 {
                if p.contains("bg") || p.contains("background") || p.contains("latar") {
                    self.update_scene_settings(&json!({ "bg_hex": hex }))?;
                    "Warna latar scene diperbarui."
                } else if let Some(sel) = self.session.gizmo.selected.first().copied() {
                    self.update_node(&sel.to_string(), &json!({ "fill_hex": hex }))?;
                    "Warna layer terpilih diperbarui."
                } else {
                    self.update_scene_settings(&json!({ "bg_hex": hex }))?;
                    "Warna latar scene diperbarui."
                }
            } else {
                return Err("Format warna hex harus #RRGGBB".to_string());
            }
        } else {
            return Err("Perintah belum dikenali. Coba: \"tambah teks 'Promo'\", \"tambah rect\", \"background #111827\", \"group\", \"duplikat\", atau \"fit\".".to_string());
        };
        Ok(json!({
            "message": message,
            "state": self.snapshot(),
        }))
    }

    pub fn snapshot(&mut self) -> Value {
        let overlay = self.session.overlay();
        let scene_dur = self.session.scene.effective_duration().unwrap_or(6.0);
        let eval_sizes: std::collections::HashMap<Uuid, (f32, f32)> = self
            .session
            .evaluate()
            .items
            .iter()
            .map(|it| (it.node_id, (it.local_bounds.width(), it.local_bounds.height())))
            .collect();
        let layers: Vec<Value> = self
            .session
            .scene
            .root
            .children
            .iter()
            .map(|n| serialize_layer_summary(n, scene_dur, &eval_sizes))
            .collect();

        let visual_effects: Vec<Value> = self
            .catalog
            .list_effects()
            .into_iter()
            .filter(|e| e.domain == EffectDomain::Visual)
            .map(|e| {
                json!({
                    "id": e.id,
                    "label": e.label,
                    "category": e.category,
                    "params": e.params,
                })
            })
            .collect();

        json!({
            "scene": {
                "name": self.session.scene.root.name,
                "width": self.session.scene.width,
                "height": self.session.scene.height,
                "fps": self.session.scene.fps,
                "duration": self.session.scene.effective_duration().unwrap_or(6.0),
                "bg_hex": self.bg_hex,
                "root_script": self.session.scene.root.script,
                "inputs": self.session.scene.inputs,
            },
            "clock": {
                "time": self.session.clock.time,
                "duration": self.session.clock.duration,
                "fps": self.session.clock.fps,
                "is_playing": self.session.clock.is_playing,
            },
            "camera": {
                "pan": self.session.camera.pan,
                "zoom": self.session.camera.zoom,
                "viewport_w": self.session.camera.viewport_size.0,
                "viewport_h": self.session.camera.viewport_size.1,
            },
            "snap_enabled": self.session.snap.config.enabled,
            "snap_threshold_px": self.session.snap.config.threshold_px,
            "angle_magnet_deg": self.session.snap.config.angle_magnet_deg,
            "gizmo_config": self.session.gizmo.config,
            "templates": studio_extra::list_templates(),
            "brand_kit": studio_extra::load_brand_kit(),
            "recent_projects": studio_extra::load_recent_projects(),
            "needs_render": self.session.needs_render(),
            "selected": self.session.gizmo.selected,
            "overlay": overlay,
            "layers": layers,
            "media_count": self.media.assets.len(),
            "media": self.media.assets.values().map(|m| json!({
                "id": m.id,
                "name": m.name,
                "kind": format!("{:?}", m.kind),
                "path": m.path.to_string_lossy().to_string(),
                "width": m.width,
                "height": m.height,
                "duration_secs": m.duration_secs,
                "waveform_peaks": m.waveform_peaks,
                "thumbnail_data_url": m.thumbnail_data_url,
            })).collect::<Vec<Value>>(),
            "can_undo": !self.undo_stack.is_empty(),
            "can_redo": !self.redo_stack.is_empty(),
            "undo_count": self.undo_stack.len(),
            "redo_count": self.redo_stack.len(),
            "project_path": self.current_path.as_ref().map(|p| p.to_string_lossy().to_string()),
            "catalog": visual_effects,
        })
    }
}

fn build_forma_scene() -> Scene {
    let mut scene = Scene::new("Desain Forma #1", 1080, 1080, 30);
    scene.root.timing.duration = Some(1.0);

    let mut card = Node::new("Kartu Utama", Content::Shape(ShapeGeometry::Rect))
        .with_frame(Frame::rect(120.0, 120.0, 840.0, 840.0))
        .with_timing(0.0, Some(1.0));
    card.style.fills = vec![Bindable::Static(Paint::solid("#27272A"))];
    card.style.corners = CornerSpec::all(36.0);
    scene.root.children.push(card);

    let mut title = Node::new("Judul", Content::Text(TextDoc::plain("Rona Forma")))
        .with_frame(Frame::at(350.0, 490.0))
        .with_timing(0.0, Some(1.0));
    title.style.fills = vec![Bindable::Static(Paint::solid("#FAFAFA"))];
    if let Content::Text(ref mut doc) = title.content {
        doc.align = TextAlign::Center;
        doc.vertical_align = VerticalAlign::Middle;
        doc.font_size = 64.0;
        doc.font_weight = 700;
    }
    scene.root.children.push(title);
    scene
}

fn build_demo_scene() -> Scene {
    let mut scene = Scene::new("Rona v1 Playground", 1280, 720, 30);
    scene.root.timing.duration = Some(6.0);

    // 1. Backdrop card
    let mut backdrop = Node::new("Backdrop", Content::Shape(ShapeGeometry::Rect))
        .with_frame(Frame::rect(48.0, 48.0, 1184.0, 624.0))
        .with_timing(0.0, Some(6.0));
    backdrop.style.fills = vec![Bindable::Static(Paint::solid("#161F33"))];
    backdrop.style.corners = CornerSpec::all(28.0);
    scene.root.children.push(backdrop);

    // 2. Hero Accent Card (dengan animasi bawaan rona-base::presets)
    let mut hero = Node::new("Hero Card", Content::Shape(ShapeGeometry::Rect))
        .with_frame(Frame::rect(112.0, 136.0, 460.0, 448.0))
        .with_timing(0.0, Some(6.0));
    hero.style.fills = vec![Bindable::Static(Paint::solid("#2563EB"))];
    hero.style.corners = CornerSpec::all(24.0);
    hero.anim = rona_base::presets::pop_in(0.8);
    scene.root.children.push(hero);

    // 3. Accent Circle
    let mut badge = Node::new("Accent Orb", Content::Shape(ShapeGeometry::Ellipse))
        .with_frame(Frame::rect(620.0, 136.0, 210.0, 210.0))
        .with_timing(0.0, Some(6.0));
    badge.style.fills = vec![Bindable::Static(Paint::solid("#F43F5E"))];
    scene.root.children.push(badge);

    // 4. Secondary Pill
    let mut pill = Node::new("Status Pill", Content::Shape(ShapeGeometry::Rect))
        .with_frame(Frame::rect(870.0, 136.0, 298.0, 210.0))
        .with_timing(0.0, Some(6.0));
    pill.style.fills = vec![Bindable::Static(Paint::solid("#10B981"))];
    pill.style.corners = CornerSpec::all(24.0);
    scene.root.children.push(pill);

    // 5. Title Text
    let mut title_doc = TextDoc::plain("RONA STUDIO v1");
    title_doc.font_size = 54.0;
    title_doc.font_weight = 700;
    title_doc.align = TextAlign::Left;
    title_doc.vertical_align = VerticalAlign::Middle;

    let mut title = Node::new("Title", Content::Text(title_doc))
        .with_frame(Frame::rect(620.0, 392.0, 548.0, 88.0))
        .with_timing(0.0, Some(6.0));
    title.style.fills = vec![Bindable::Static(Paint::solid("#F8FAFC"))];
    scene.root.children.push(title);

    // 6. Subtitle Text
    let mut sub_doc = TextDoc::plain("Drag, Resize, Rotate • Smart Magnet Guides • GPU Preview");
    sub_doc.font_size = 24.0;
    sub_doc.font_weight = 400;
    sub_doc.align = TextAlign::Left;
    sub_doc.vertical_align = VerticalAlign::Middle;

    let mut subtitle = Node::new("Subtitle", Content::Text(sub_doc))
        .with_frame(Frame::rect(620.0, 488.0, 548.0, 64.0))
        .with_timing(0.0, Some(6.0));
    subtitle.style.fills = vec![Bindable::Static(Paint::solid("#94A3B8"))];
    scene.root.children.push(subtitle);

    scene
}

fn serialize_layer_summary(node: &Node, parent_dur: f64, eval_sizes: &std::collections::HashMap<Uuid, (f32, f32)>) -> Value {
    let x = match node.frame.x {
        Length::Px(v) => v,
        _ => 0.0,
    };
    let y = match node.frame.y {
        Length::Px(v) => v,
        _ => 0.0,
    };
    let (ew, eh) = eval_sizes.get(&node.id).copied().unwrap_or((0.0, 0.0));
    let w = match node.frame.width.value {
        Length::Px(v) => v,
        _ => ew,
    };
    let h = match node.frame.height.value {
        Length::Px(v) => v,
        _ => eh,
    };

    let fill_hex = node
        .style
        .fills
        .first()
        .and_then(|f| match f.fallback() {
            Paint::Solid(c) => Some(c.0.clone()),
            _ => None,
        })
        .unwrap_or_else(|| "#FFFFFF".to_string());

    let (kind, text, font_size, effect_id, effect_params) = match &node.content {
        Content::Shape(ShapeGeometry::Ellipse) => ("ellipse", None, None, None, Value::Null),
        Content::Shape(_) => ("rect", None, None, None, Value::Null),
        Content::Text(doc) => (
            "text",
            Some(doc.plain_text()),
            Some(doc.font_size),
            None,
            Value::Null,
        ),
        Content::Effect(fx) => {
            let mut map = Map::new();
            for (k, v) in &fx.params {
                let json_val = match v.fallback() {
                    ParamValue::Float(f) => json!(f),
                    ParamValue::Int(i) => json!(i),
                    ParamValue::Bool(b) => json!(b),
                    ParamValue::Color(c) => json!(c.0),
                    ParamValue::String(s) => json!(s),
                    ParamValue::Vec2(v2) => json!(v2),
                    ParamValue::Vec3(v3) => json!(v3),
                    ParamValue::Vec4(v4) => json!(v4),
                    ParamValue::Asset(u) => json!(u),
                };
                map.insert(k.clone(), json_val);
            }
            ("effect", None, None, Some(fx.id.clone()), Value::Object(map))
        }
        Content::Empty => ("group", None, None, None, Value::Null),
        Content::Image { .. } => ("image", None, None, None, Value::Null),
        Content::Video { .. } => ("video", None, None, None, Value::Null),
        Content::Audio { .. } => ("audio", None, None, None, Value::Null),
        Content::Transition(_) => ("transition", None, None, None, Value::Null),
    };

    let mut val = json!({
        "id": node.id,
        "name": node.name,
        "kind": kind,
        "visible": node.visible,
        "locked": node.locked,
        "x": x,
        "y": y,
        "w": w,
        "h": h,
        "rotation": node.transform.rotation,
        "scale_x": node.transform.scale.x,
        "scale_y": node.transform.scale.y,
        "skew_x": node.transform.skew.x,
        "skew_y": node.transform.skew.y,
        "anchor_x": node.transform.anchor.x,
        "anchor_y": node.transform.anchor.y,
        "opacity": node.style.opacity,
        "blend_mode": blend_mode_to_str(node.style.blend_mode),
        "clip_content": node.style.clip_content,
        "corner_radius": node.style.corners.radius[0],
        "fill_hex": fill_hex,
        "stroke_width": node.style.strokes.first().map(|s| s.width).unwrap_or(0.0),
        "stroke_hex": node.style.strokes.first().and_then(|s| match s.paint.fallback() {
            Paint::Solid(c) => Some(c.0.clone()),
            _ => None,
        }).unwrap_or_else(|| "#FFFFFF".to_string()),
        "shadow_enabled": !node.style.shadows.is_empty(),
        "shadow_blur": node.style.shadows.first().map(|s| s.blur).unwrap_or(12.0),
        "shadow_offset_x": node.style.shadows.first().map(|s| s.offset.x).unwrap_or(0.0),
        "shadow_offset_y": node.style.shadows.first().map(|s| s.offset.y).unwrap_or(4.0),
        "shadow_hex": node.style.shadows.first().map(|s| s.color.fallback().0.clone()).unwrap_or_else(|| "#00000080".to_string()),
        "font_family": match &node.content { Content::Text(d) => Some(d.font_family.as_str()), _ => None },
        "font_weight": match &node.content { Content::Text(d) => Some(d.font_weight), _ => None },
        "italic": match &node.content { Content::Text(d) => Some(d.italic), _ => None },
        "line_height": match &node.content { Content::Text(d) => Some(d.line_height), _ => None },
        "letter_spacing": match &node.content { Content::Text(d) => Some(d.letter_spacing), _ => None },
        "text_align": match &node.content {
            Content::Text(d) => Some(match d.align {
                TextAlign::Center => "center",
                TextAlign::Right => "right",
                TextAlign::Justify => "justify",
                TextAlign::Left => "left",
            }),
            _ => None,
        },
        "vertical_align": match &node.content {
            Content::Text(d) => Some(match d.vertical_align {
                VerticalAlign::Middle => "middle",
                VerticalAlign::Bottom => "bottom",
                VerticalAlign::Top => "top",
            }),
            _ => None,
        },
        "text_transform": match &node.content {
            Content::Text(d) => Some(match d.text_transform {
                TextTransform::Uppercase => "uppercase",
                TextTransform::Lowercase => "lowercase",
                TextTransform::Capitalize => "capitalize",
                TextTransform::TitleCase => "title_case",
                TextTransform::None => "none",
            }),
            _ => None,
        },
        "audio_pan": node.audio.pan,
        "audio_fade_in": node.audio.fade.in_sec,
        "audio_fade_out": node.audio.fade.out_sec,
        "asset_id": match &node.content {
            Content::Image { asset_id, .. }
            | Content::Video { asset_id, .. }
            | Content::Audio { asset_id, .. } => *asset_id,
            _ => None,
        },
        "in_point": match &node.content {
            Content::Video { in_point, .. } | Content::Audio { in_point, .. } => Some(*in_point),
            _ => None,
        },
        "media_speed": match &node.content {
            Content::Video { speed, .. } | Content::Audio { speed, .. } => Some(*speed),
            _ => None,
        },
        "video_speed": match &node.content { Content::Video { speed, .. } => Some(*speed), _ => None },
        "video_reversed": match &node.content { Content::Video { reversed, .. } => Some(*reversed), _ => None },
        "video_loop": match &node.content { Content::Video { loop_media, .. } => Some(*loop_media), _ => None },
        "text": text,
        "text_spans": match &node.content {
            Content::Text(d) => Some(
                d.spans
                    .iter()
                    .map(|sp| {
                        let sp_fill = sp.fill.as_ref().and_then(|b| match b.fallback() {
                            Paint::Solid(c) => Some(c.0.clone()),
                            _ => None,
                        });
                        json!({
                            "text": sp.text.fallback(),
                            "font_weight": sp.font_weight,
                            "italic": sp.italic,
                            "underline": sp.underline,
                            "strikethrough": sp.strikethrough,
                            "fill_hex": sp_fill,
                            "font_size": sp.font_size,
                            "font_family": sp.font_family,
                        })
                    })
                    .collect::<Vec<_>>(),
            ),
            _ => None,
        },
        "font_size": font_size,
        "start": node.timing.start,
        "duration": node.timing.duration,
        "child_count": node.children.len(),
        "script": node.script,
        "audio_volume": node.audio.volume,
        "audio_muted": node.audio.muted,
        "media_fit": match node.content {
            Content::Image { fit, .. } | Content::Video { fit, .. } => Some(match fit {
                MediaFit::Contain => "contain",
                MediaFit::Cover => "cover",
                MediaFit::Fill => "fill",
                MediaFit::None => "none",
            }),
            _ => None,
        },
        "effect_id": effect_id,
        "effect_params": effect_params,
        "mask": node.style.masks.first().map(|m| json!({
            "mask_node_id": m.mask_node_id,
            "kind": match m.kind {
                MaskKind::Alpha => "alpha",
                MaskKind::Luminance => "luminance",
                MaskKind::InvertedAlpha => "inverted_alpha",
                MaskKind::InvertedLuminance => "inverted_luminance",
            },
            "feather": m.feather,
            "keep_mask_visible": m.keep_mask_visible,
        })),
        "keyframes": collect_keyframe_summaries(node, parent_dur),
        "prop_keyframes": collect_prop_keyframe_times(node, parent_dur),
        "children": node
            .children
            .iter()
            .map(|c| {
                let d = node.timing.duration.unwrap_or(parent_dur).max(0.05);
                serialize_layer_summary(c, d, eval_sizes)
            })
            .collect::<Vec<Value>>(),
    });
    if let Value::Object(ref mut map) = val {
        let text_sizing = if matches!(node.content, Content::Text(_)) {
            if node.frame.width.is_auto() && node.frame.height.is_auto() {
                Some("auto_width")
            } else if node.frame.height.is_auto() {
                Some("auto_height")
            } else {
                Some("fixed")
            }
        } else {
            None
        };
        map.insert("text_sizing".to_string(), json!(text_sizing));
        if let Content::Text(ref d) = node.content {
            if let Some(ref p) = d.path {
                let off = *p.start_offset.fallback();
                let base = *p.baseline_offset.fallback();
                map.insert("text_path_d".to_string(), json!(p.d));
                map.insert("text_path_offset".to_string(), json!(off));
                map.insert("text_path_baseline".to_string(), json!(base));
                map.insert("text_path_align".to_string(), json!(p.align));
                map.insert("text_path_side".to_string(), json!(p.side));
                map.insert("text_path_effect".to_string(), json!(p.effect));
                map.insert("text_path_fit".to_string(), json!(p.fit_to_path));
                map.insert("text_path_flip".to_string(), json!(p.flip));
            }
        }
        if let Some(ref w) = node.style.warp {
            map.insert("has_warp".to_string(), json!(true));
            map.insert("warp_intensity".to_string(), json!(*w.intensity.fallback()));
            map.insert("warp_cols".to_string(), json!(w.cols));
            map.insert("warp_rows".to_string(), json!(w.rows));
        }
    }
    val
}

fn easing_to_str(e: &EasingKind) -> &'static str {
    rona_base::presets::easing::label_key(e)
}

fn parse_easing_kind(s: &str) -> EasingKind {
    let trimmed = s.trim();
    let lower = trimmed.to_ascii_lowercase();
    if let Some(inner) = lower
        .strip_prefix("cubic_bezier(")
        .or_else(|| lower.strip_prefix("cubic-bezier("))
        .and_then(|rest| rest.strip_suffix(')'))
    {
        let nums: Vec<f32> = inner
            .split(',')
            .filter_map(|part| part.trim().parse::<f32>().ok())
            .collect();
        if nums.len() == 4 {
            return EasingKind::CubicBezier([
                nums[0].clamp(0.0, 1.0),
                nums[1].clamp(-1.5, 2.5),
                nums[2].clamp(0.0, 1.0),
                nums[3].clamp(-1.5, 2.5),
            ]);
        }
    }
    rona_base::presets::easing::resolve(trimmed).unwrap_or_else(rona_base::presets::easing::ease_in_out)
}

fn easing_cubic_points(e: &EasingKind) -> Option<[f32; 4]> {
    match e {
        EasingKind::CubicBezier(pts) => Some(*pts),
        EasingKind::Linear => Some([0.0, 0.0, 1.0, 1.0]),
        _ => None,
    }
}

fn read_node_prop_value(node: &Node, prop: &str) -> f32 {
    match prop {
        anim_prop::FRAME_X => match node.frame.x { Length::Px(v) => v, _ => 0.0 },
        anim_prop::FRAME_Y => match node.frame.y { Length::Px(v) => v, _ => 0.0 },
        anim_prop::FRAME_WIDTH => match node.frame.width.value { Length::Px(v) => v, _ => 0.0 },
        anim_prop::FRAME_HEIGHT => match node.frame.height.value { Length::Px(v) => v, _ => 0.0 },
        anim_prop::TRANSFORM_SCALE_X => node.transform.scale.x,
        anim_prop::TRANSFORM_SCALE_Y => node.transform.scale.y,
        anim_prop::TRANSFORM_ROTATION => node.transform.rotation,
        anim_prop::TRANSFORM_SKEW_X => node.transform.skew.x,
        anim_prop::TRANSFORM_SKEW_Y => node.transform.skew.y,
        anim_prop::TRANSFORM_ANCHOR_X => node.transform.anchor.x,
        anim_prop::TRANSFORM_ANCHOR_Y => node.transform.anchor.y,
        anim_prop::STYLE_OPACITY => node.style.opacity,
        anim_prop::STYLE_CORNER_RADIUS => node.style.corners.radius[0],
        anim_prop::STYLE_STROKE_WIDTH => node.style.strokes.first().map(|s| s.width).unwrap_or(0.0),
        _ => 0.0,
    }
}

fn toggle_single_prop_kf(node: &mut Node, prop: &str, clamped_t: f64, node_dur: f64, val: f32) {
    let has_near = node
        .anim
        .tracks
        .get(prop)
        .map(|tr| {
            tr.keyframes
                .iter()
                .any(|kf| (kf.resolved_time(node_dur) - clamped_t).abs() <= 0.05)
        })
        .unwrap_or(false);
    if has_near {
        if let Some(tr) = node.anim.tracks.get_mut(prop) {
            tr.keyframes
                .retain(|kf| (kf.resolved_time(node_dur) - clamped_t).abs() > 0.05);
        }
        node.anim.tracks.retain(|_, tr| !tr.keyframes.is_empty());
    } else {
        let tr = node.anim.tracks.entry(prop.to_string()).or_default();
        tr.keyframes.push(
            TrackKeyframe::new(clamped_t, val)
                .with_easing(rona_base::presets::easing::ease_in_out()),
        );
        tr.keyframes.sort_by(|a, b| {
            a.resolved_time(node_dur)
                .total_cmp(&b.resolved_time(node_dur))
        });
    }
}

fn upsert_if_keyframed(node: &mut Node, prop: &str, clamped_t: f64, node_dur: f64, val: f32) {
    let Some(tr) = node.anim.tracks.get_mut(prop) else {
        return;
    };
    if tr.keyframes.is_empty() {
        return;
    }
    if let Some(existing) = tr
        .keyframes
        .iter_mut()
        .find(|kf| (kf.resolved_time(node_dur) - clamped_t).abs() <= 0.05)
    {
        existing.value = rona_core::anim::AnimValue::Float(val);
    } else {
        tr.keyframes.push(
            TrackKeyframe::new(clamped_t, val)
                .with_easing(rona_base::presets::easing::ease_in_out()),
        );
        tr.keyframes.sort_by(|a, b| {
            a.resolved_time(node_dur)
                .total_cmp(&b.resolved_time(node_dur))
        });
    }
}

fn collect_prop_keyframe_times(node: &Node, parent_dur: f64) -> Value {
    let dur = node.timing.duration.unwrap_or(parent_dur).max(0.05);
    let mut map = serde_json::Map::new();
    for (path, tr) in &node.anim.tracks {
        if tr.keyframes.is_empty() {
            continue;
        }
        let mut times: Vec<f64> = tr
            .keyframes
            .iter()
            .map(|kf| kf.resolved_time(dur).max(0.0))
            .collect();
        times.sort_by(|a, b| a.total_cmp(b));
        map.insert(path.clone(), json!(times));
    }
    Value::Object(map)
}

fn collect_keyframe_summaries(node: &Node, parent_dur: f64) -> Vec<Value> {
    let dur = node.timing.duration.unwrap_or(parent_dur).max(0.05);
    let mut raw: Vec<(f64, &'static str, Option<[f32; 4]>)> = Vec::new();
    for tr in node.anim.tracks.values() {
        for kf in &tr.keyframes {
            raw.push((
                kf.resolved_time(dur).max(0.0),
                easing_to_str(&kf.easing),
                easing_cubic_points(&kf.easing),
            ));
        }
    }
    raw.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut merged: Vec<(f64, &'static str, Option<[f32; 4]>)> = Vec::new();
    for (t, ease, pts) in raw {
        if let Some(last) = merged.last() {
            if (last.0 - t).abs() <= 0.02 {
                continue;
            }
        }
        merged.push((t, ease, pts));
    }
    merged
        .into_iter()
        .map(|(t, ease, pts)| json!({ "time": t, "easing": ease, "points": pts }))
        .collect()
}

fn find_node_abs_start(node: &Node, target: Uuid, acc_start: f64) -> Option<f64> {
    for child in &node.children {
        let child_abs = acc_start + child.timing.start.max(0.0);
        if child.id == target {
            return Some(child_abs);
        }
        if let Some(hit) = find_node_abs_start(child, target, child_abs) {
            return Some(hit);
        }
    }
    None
}

/// Jika klip anak di dalam grup diperpanjang/digeser melewati durasi grup induknya,
/// perluas durasi grup induk agar klip anak tidak terpotong saat render.
fn expand_parent_groups_for_node(node: &mut Node, target: Uuid, is_root: bool) -> bool {
    let mut contains_target = false;
    for child in &mut node.children {
        if child.id == target || expand_parent_groups_for_node(child, target, false) {
            contains_target = true;
        }
    }
    if contains_target && !is_root {
        let mut max_child_end = 0.0_f64;
        for child in &node.children {
            if let Some(end) = child.effective_duration() {
                max_child_end = max_child_end.max(end);
            }
        }
        if max_child_end > 0.0 {
            let cur_dur = node.timing.duration.unwrap_or(0.0);
            if max_child_end > cur_dur {
                node.timing.duration = Some(max_child_end.max(0.05));
            }
        }
    }
    contains_target
}

fn find_node_mut(node: &mut Node, id: Uuid) -> Option<&mut Node> {
    if node.id == id {
        return Some(node);
    }
    for child in &mut node.children {
        if let Some(hit) = find_node_mut(child, id) {
            return Some(hit);
        }
    }
    None
}

fn remove_nodes(node: &mut Node, ids: &[Uuid]) {
    node.children.retain(|c| !ids.contains(&c.id));
    for child in &mut node.children {
        remove_nodes(child, ids);
    }
}

fn find_node_ref(node: &Node, id: Uuid) -> Option<&Node> {
    if node.id == id {
        return Some(node);
    }
    for ch in &node.children {
        if let Some(found) = find_node_ref(ch, id) {
            return Some(found);
        }
    }
    None
}

fn find_node_exists(root: &Node, target: Uuid) -> bool {
    if root.id == target {
        return true;
    }
    root.children.iter().any(|c| find_node_exists(c, target))
}

fn clone_node_with_new_ids(node: &Node) -> Node {
    let mut c = node.clone();
    c.id = Uuid::new_v4();
    c.children = node.children.iter().map(clone_node_with_new_ids).collect();
    c
}

fn collect_audio_clips(node: &Node, media: &StudioMediaStore, out: &mut Vec<AudioTrackClip>) {
    if !node.visible || node.audio.muted {
        return;
    }
    let media_info = match &node.content {
        Content::Audio {
            asset_id: Some(aid),
            in_point,
            speed,
            loop_media,
            ..
        }
        | Content::Video {
            asset_id: Some(aid),
            in_point,
            speed,
            loop_media,
            ..
        } => Some((*aid, *in_point, *speed, *loop_media)),
        _ => None,
    };
    if let Some((aid, in_point, speed, loop_media)) = media_info {
        let vol = node.audio.volume.clamp(0.0, 2.0);
        if vol > 0.0001 {
            if let Some(buf) = media.audio_buffers.get(&aid) {
                let dur = node
                    .timing
                    .duration
                    .unwrap_or_else(|| buf.duration_secs())
                    .max(0.05);
                out.push(AudioTrackClip {
                    id: node.id,
                    buffer: Arc::clone(buf),
                    start_sec: node.timing.start,
                    duration_sec: dur,
                    in_point_sec: in_point,
                    speed: (speed as f64).max(0.01),
                    reversed: false,
                    volume: vol,
                    pan: node.audio.pan.clamp(-1.0, 1.0),
                    muted: false,
                    loop_media,
                    fade_in_sec: node.audio.fade.in_sec.max(0.0),
                    fade_out_sec: node.audio.fade.out_sec.max(0.0),
                    fade_curve: CrossfadeCurve::EqualPower,
                    effects: Vec::new(),
                    volume_keyframes: AudioTrackClip::volume_keyframes_from_node(node),
                });
            }
        }
    }
    for child in &node.children {
        collect_audio_clips(child, media, out);
    }
}

/// Merender frame tunggal dari `ExportSnapshot` tanpa mengunci `StudioController`.
pub fn run_export_png(snap: ExportSnapshot, output_path: &str) -> Result<String, String> {
    let trimmed = output_path.trim().trim_matches('"');
    if trimmed.is_empty() {
        return Err("Path output PNG tidak boleh kosong".to_string());
    }
    let assets = snap.media.as_asset_store();
    let mut video_provider = snap.media.clone_for_export();
    let script_rt = BoaScriptRuntime::new();
    rona_export::export_png(
        &snap.scene,
        snap.current_time,
        Some(snap.bg_hex.clone()),
        Path::new(trimmed),
        &assets,
        Some(&mut video_provider),
        Some(&script_rt),
    )
    .map_err(|e| e.to_string())
}

/// Merender mixdown audio WAV 48kHz stereo dari `ExportSnapshot` tanpa mengunci `StudioController`.
pub fn run_export_wav(snap: ExportSnapshot, output_path: &str) -> Result<String, String> {
    let trimmed = output_path.trim().trim_matches('"');
    if trimmed.is_empty() {
        return Err("Path output WAV tidak boleh kosong".to_string());
    }
    rona_export::export_wav(&snap.scene, &snap.audio_clips, Path::new(trimmed))
        .map_err(|e| e.to_string())
}

/// Merender urutan PNG seluruh scene via crate inti `rona-export`.
pub fn run_export_image_sequence(snap: ExportSnapshot, dir_path: &str) -> Result<Value, String> {
    run_export_image_sequence_with_progress(snap, dir_path, |_| {})
}

/// Varian `run_export_image_sequence` dengan progres real-time (`ExportProgress`).
pub fn run_export_image_sequence_with_progress<F>(
    snap: ExportSnapshot,
    dir_path: &str,
    on_progress: F,
) -> Result<Value, String>
where
    F: FnMut(rona_export::ExportProgress),
{
    let trimmed = dir_path.trim().trim_matches('"');
    let assets = snap.media.as_asset_store();
    let mut video_provider = snap.media.clone_for_export();
    let script_rt = BoaScriptRuntime::new();
    let stats = rona_export::export_image_sequence(
        &snap.scene,
        Some(snap.bg_hex.clone()),
        Path::new(trimmed),
        &assets,
        Some(&mut video_provider),
        Some(&script_rt),
        on_progress,
    )
    .map_err(|e| e.to_string())?;

    Ok(json!({
        "dir": stats.output_path,
        "frames": stats.total_frames,
        "fps": stats.fps,
    }))
}

/// Mengekspor scene ke MP4 via crate inti `rona-export`.
pub fn run_export_mp4(snap: ExportSnapshot, output_path: &str) -> Result<String, String> {
    run_export_mp4_with_progress(snap, output_path, |_| {})
}

/// Varian `run_export_mp4` dengan progres real-time (`ExportProgress`: `current`, `total`, `percent`, `fps`, `encoder`).
pub fn run_export_mp4_with_progress<F>(
    snap: ExportSnapshot,
    output_path: &str,
    on_progress: F,
) -> Result<String, String>
where
    F: FnMut(rona_export::ExportProgress),
{
    let trimmed = output_path.trim().trim_matches('"');
    let assets = snap.media.as_asset_store();
    let mut video_provider = snap.media.clone_for_export();
    let script_rt = BoaScriptRuntime::new();
    let opts = rona_export::VideoExportOptions {
        background_hex: Some(snap.bg_hex.clone()),
        ..Default::default()
    };
    let stats = rona_export::export_mp4(
        &snap.scene,
        &snap.audio_clips,
        Path::new(trimmed),
        opts,
        &assets,
        Some(&mut video_provider),
        Some(&script_rt),
        on_progress,
    )
    .map_err(|e| e.to_string())?;

    Ok(format!(
        "{} ({} frame • {:.1} fps • {})",
        stats.output_path, stats.total_frames, stats.fps, stats.encoder_used
    ))
}

/// Parameter ekspor video dari panel kanan Reel.
#[derive(Debug, Clone, Deserialize)]
pub struct VideoExportParams {
    #[serde(default)]
    pub format: rona_export::VideoFormat,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub fps: Option<u32>,
    #[serde(default = "default_quality_str")]
    pub quality: String,
    #[serde(default = "default_encoder_str")]
    pub encoder: String,
    #[serde(default = "default_true")]
    pub include_audio: bool,
    #[serde(default = "default_audio_bitrate_kbps")]
    pub audio_bitrate_kbps: u32,
}

fn default_quality_str() -> String {
    "high".to_string()
}
fn default_encoder_str() -> String {
    "auto".to_string()
}
fn default_true() -> bool {
    true
}
fn default_audio_bitrate_kbps() -> u32 {
    192
}

/// Parameter ekspor gambar dari panel kanan Forma.
#[derive(Debug, Clone, Deserialize)]
pub struct ImageExportParams {
    #[serde(default)]
    pub format: rona_export::ImageFormat,
    #[serde(default = "default_scale")]
    pub scale: f32,
    #[serde(default = "default_jpeg_quality")]
    pub quality: u8,
}

fn default_scale() -> f32 {
    1.0
}
fn default_jpeg_quality() -> u8 {
    92
}

/// Mengekspor gambar (PNG / JPEG / WebP / SVG) via `rona-export` untuk mode Forma.
pub fn run_export_image(
    snap: ExportSnapshot,
    output_path: &str,
    params: ImageExportParams,
) -> Result<String, String> {
    let trimmed = output_path.trim().trim_matches('"');
    let assets = snap.media.as_asset_store();
    let mut video_provider = snap.media.clone_for_export();
    let script_rt = BoaScriptRuntime::new();
    let opts = rona_export::ImageExportOptions {
        format: params.format,
        scale: params.scale,
        quality: params.quality,
        background_hex: Some(snap.bg_hex.clone()),
    };
    rona_export::export_image(
        &snap.scene,
        snap.current_time,
        opts,
        Path::new(trimmed),
        &assets,
        Some(&mut video_provider),
        Some(&script_rt),
    )
    .map_err(|e| e.to_string())
}

/// Mengekspor video (MP4 / MOV / WebM / GIF) via `rona-export` dengan progres real-time untuk mode Reel.
pub fn run_export_video_with_progress<F>(
    snap: ExportSnapshot,
    output_path: &str,
    params: VideoExportParams,
    on_progress: F,
) -> Result<String, String>
where
    F: FnMut(rona_export::ExportProgress),
{
    let trimmed = output_path.trim().trim_matches('"');
    let assets = snap.media.as_asset_store();
    let mut video_provider = snap.media.clone_for_export();
    let script_rt = BoaScriptRuntime::new();
    let quality = match params.quality.as_str() {
        "draft" => rona_media::VideoQualityPreset::Draft,
        "medium" | "standard" => rona_media::VideoQualityPreset::Medium,
        "ultra" => rona_media::VideoQualityPreset::Ultra,
        _ => rona_media::VideoQualityPreset::High,
    };
    let hardware_accel = match params.encoder.as_str() {
        "cpu" | "software" => rona_media::HardwareAccelPreference::SoftwareOnly,
        _ => rona_media::HardwareAccelPreference::Auto,
    };
    let opts = rona_export::VideoExportOptions {
        format: params.format,
        width: params.width,
        height: params.height,
        fps: params.fps,
        quality,
        hardware_accel,
        include_audio: params.include_audio,
        audio_bitrate_bps: params.audio_bitrate_kbps.clamp(64, 512) * 1000,
        background_hex: Some(snap.bg_hex.clone()),
    };
    let stats = rona_export::export_video(
        &snap.scene,
        &snap.audio_clips,
        Path::new(trimmed),
        opts,
        &assets,
        Some(&mut video_provider),
        Some(&script_rt),
        on_progress,
    )
    .map_err(|e| e.to_string())?;

    Ok(format!(
        "{} ({} frame • {:.1} fps • {})",
        stats.output_path, stats.total_frames, stats.fps, stats.encoder_used
    ))
}


fn parse_hex_rgba_srgb(hex: &str) -> [f32; 4] {
    let s = hex.trim().trim_start_matches('#');
    if s.len() >= 6 {
        let r = u8::from_str_radix(&s[0..2], 16).unwrap_or(14) as f32 / 255.0;
        let g = u8::from_str_radix(&s[2..4], 16).unwrap_or(19) as f32 / 255.0;
        let b = u8::from_str_radix(&s[4..6], 16).unwrap_or(31) as f32 / 255.0;
        return [r, g, b, 1.0];
    }
    [14.0 / 255.0, 19.0 / 255.0, 31.0 / 255.0, 1.0]
}


fn blend_mode_to_str(bm: BlendMode) -> &'static str {
    match bm {
        BlendMode::Normal => "normal",
        BlendMode::Multiply => "multiply",
        BlendMode::Screen => "screen",
        BlendMode::Overlay => "overlay",
        BlendMode::Darken => "darken",
        BlendMode::Lighten => "lighten",
        BlendMode::ColorDodge => "color_dodge",
        BlendMode::ColorBurn => "color_burn",
        BlendMode::HardLight => "hard_light",
        BlendMode::SoftLight => "soft_light",
        BlendMode::Difference => "difference",
        BlendMode::Exclusion => "exclusion",
        BlendMode::Hue => "hue",
        BlendMode::Saturation => "saturation",
        BlendMode::Color => "color",
        BlendMode::Luminosity => "luminosity",
        BlendMode::PlusLighter => "plus_lighter",
    }
}

fn parse_blend_mode(s: &str) -> BlendMode {
    match s.trim().to_ascii_lowercase().as_str() {
        "multiply" => BlendMode::Multiply,
        "screen" => BlendMode::Screen,
        "overlay" => BlendMode::Overlay,
        "darken" => BlendMode::Darken,
        "lighten" => BlendMode::Lighten,
        "color_dodge" => BlendMode::ColorDodge,
        "color_burn" => BlendMode::ColorBurn,
        "hard_light" => BlendMode::HardLight,
        "soft_light" => BlendMode::SoftLight,
        "difference" => BlendMode::Difference,
        "exclusion" => BlendMode::Exclusion,
        "hue" => BlendMode::Hue,
        "saturation" => BlendMode::Saturation,
        "color" => BlendMode::Color,
        "luminosity" => BlendMode::Luminosity,
        "plus_lighter" => BlendMode::PlusLighter,
        _ => BlendMode::Normal,
    }
}
