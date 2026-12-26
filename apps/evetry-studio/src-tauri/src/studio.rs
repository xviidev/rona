//! Pengendali sesi Rona Studio (Desktop Tauri v2) di atas `rona_studio::StudioCore`.
//!
//! Seluruh logika editing scene, node patching, keyframe, timeline, serialisasi, dan template
//! dibagi 100% bersama dengan Web WASM melalui crate `rona-studio`. Modul ini hanya menambahkan
//! lapisan native Desktop (media FFmpeg, audio `cpal`, simpan/buka `.rona` ke disk, Boa script,
//! dan export offline).

use std::ops::{Deref, DerefMut};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use rona_audio::{AudioTrackClip, CrossfadeCurve};
use rona_core::{
    load_package, save_package, AssetKind, Bindable, Content, Frame, MediaFit, Node, Package,
    Scene, Vec2,
};
use rona_script::BoaScriptRuntime;
use rona_studio::{
    build_demo_scene, build_forma_scene, parse_hex_rgba_srgb, StudioCore, StudioSnapshotMeta,
};
use rona_viewport::{GizmoConfig, InteractionConfig, ViewportConfig, ViewportInput, ViewportSession};
use serde::Deserialize;
use serde_json::{json, Value};
use uuid::Uuid;

use crate::media_bridge::{ImportedMedia, PreparedMedia, StudioMediaStore};
use crate::studio_extra::{self, BrandKit};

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
    pub core: StudioCore,
    pub media: StudioMediaStore,
    pub current_path: Option<PathBuf>,
    audio_engine: crate::audio_engine::AudioPreviewEngine,
}

impl Deref for StudioController {
    type Target = StudioCore;
    fn deref(&self) -> &Self::Target {
        &self.core
    }
}

impl DerefMut for StudioController {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.core
    }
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
        let mut core = StudioCore::new_with_scene(scene, bg_hex);
        if let Some(pkg_dir) = Self::default_external_packages_dir() {
            let _ = core.load_packages_from_dir(&pkg_dir);
        }
        core.session = core
            .session
            .with_script_runtime(Arc::new(BoaScriptRuntime::new()));
        let saved = studio_extra::load_settings();
        core.apply_settings_value(&saved);
        Self {
            core,
            media: StudioMediaStore::new(),
            current_path: None,
            audio_engine: crate::audio_engine::AudioPreviewEngine::new(),
        }
    }

    pub fn reset_demo(&mut self) {
        self.stop_playback();
        self.core.reset_demo();
        self.core.session.script_runtime = Some(Arc::new(BoaScriptRuntime::new()));
        self.media.clear();
        self.current_path = None;
    }

    pub fn set_snap_enabled(&mut self, enabled: bool) {
        self.core.set_snap_enabled(enabled);
    }

    pub fn undo(&mut self) -> Result<Value, String> {
        self.core.undo()?;
        if self.core.session.clock.is_playing {
            self.sync_audio(false);
        }
        Ok(self.snapshot())
    }

    pub fn redo(&mut self) -> Result<Value, String> {
        self.core.redo()?;
        if self.core.session.clock.is_playing {
            self.sync_audio(false);
        }
        Ok(self.snapshot())
    }

    pub fn handle_input(&mut self, input: ViewportInput) -> Value {
        let is_tick = matches!(input, ViewportInput::Tick { .. });
        let is_non_audio_ui = matches!(
            input,
            ViewportInput::PointerMove { .. }
                | ViewportInput::ZoomAt { .. }
                | ViewportInput::SetZoom { .. }
                | ViewportInput::Pan { .. }
                | ViewportInput::Resize { .. }
                | ViewportInput::FitScene { .. }
                | ViewportInput::ZoomToSelection { .. }
                | ViewportInput::SetPreviewQuality { .. }
        );
        let was_playing = self.core.session.clock.is_playing;
        let (events, is_explicit_seek) = self.core.handle_input(input);
        let now_playing = self.core.session.clock.is_playing;
        self.media.set_playing(now_playing);
        if is_tick && was_playing == now_playing {
            self.sync_audio_time(false);
        } else if !is_non_audio_ui || was_playing != now_playing {
            self.sync_audio(is_explicit_seek);
        }
        json!({
            "events": events,
            "state": self.snapshot(),
        })
    }

    /// Memajukan playback satu tick tanpa menserialisasi seluruh `StudioState` (menghindari beban JSON 60Hz).
    pub fn tick_playback(&mut self, dt_secs: f64) -> Value {
        let was_playing = self.core.session.clock.is_playing;
        let _ = self.core.handle_input(ViewportInput::Tick { dt_secs });
        let now_playing = self.core.session.clock.is_playing;
        self.media.set_playing(now_playing);
        if was_playing == now_playing {
            self.sync_audio_time(false);
        } else {
            self.sync_audio(false);
        }
        json!({
            "time": self.core.session.clock.time,
            "is_playing": now_playing,
            "duration": self.core.session.scene.effective_duration().unwrap_or(6.0),
            "needs_render": self.core.session.needs_render(),
        })
    }

    pub fn add_node(
        &mut self,
        kind: &str,
        name: Option<&str>,
        parent_id: Option<&str>,
        role: Option<&str>,
        select: bool,
    ) -> Result<Value, String> {
        self.core
            .add_node_with_options(kind, name, parent_id, role, select)?;
        Ok(self.snapshot())
    }

    pub fn default_external_packages_dir() -> Option<std::path::PathBuf> {
        std::env::var_os("USERPROFILE")
            .or_else(|| std::env::var_os("HOME"))
            .map(|h| std::path::PathBuf::from(h).join(".evetry").join("packages"))
    }

    pub fn load_external_packages(&mut self, dir: Option<&str>) -> Result<Value, String> {
        let path = match dir {
            Some(d) if !d.trim().is_empty() => studio_extra::validate_dir_path(d, true)?,
            _ => Self::default_external_packages_dir()
                .ok_or_else(|| "Direktori home tidak ditemukan".to_string())?,
        };
        let _ = self.core.load_packages_from_dir(&path);
        Ok(self.snapshot())
    }

    pub fn register_package_files(&mut self, files: Vec<(String, String)>) -> Result<Value, String> {
        const MAX_PACKAGE_FILES: usize = 2_048;
        const MAX_PACKAGE_BYTES: usize = 32 * 1024 * 1024;
        if files.len() > MAX_PACKAGE_FILES {
            return Err(format!("Terlalu banyak berkas paket ({} > {MAX_PACKAGE_FILES})", files.len()));
        }
        let mut total = 0usize;
        let mut sanitized = Vec::with_capacity(files.len());
        for (rel, content) in files {
            let norm = rel.replace('\\', "/");
            if norm.is_empty()
                || norm.starts_with('/')
                || norm.contains([':', '\0'])
                || norm.split('/').any(|p| p.is_empty() || p == "." || p == "..")
            {
                return Err(format!("Path berkas paket tidak aman: '{rel}'"));
            }
            total = total.saturating_add(norm.len()).saturating_add(content.len());
            if total > MAX_PACKAGE_BYTES {
                return Err("Ukuran total berkas paket melebihi batas 32 MiB".to_string());
            }
            sanitized.push((norm, content));
        }
        let _ = self.core.register_package_files(sanitized);
        Ok(self.snapshot())
    }

    pub fn apply_animation_preset(
        &mut self,
        node_id: &str,
        preset_id: Option<&str>,
        phase: Option<&str>,
    ) -> Result<Value, String> {
        self.core.apply_animation_preset(node_id, preset_id, phase)?;
        Ok(self.snapshot())
    }

    pub fn render_package_preview(
        &mut self,
        kind: &str,
        id: &str,
        progress: f32,
        width: u32,
        height: u32,
    ) -> Result<Vec<u8>, String> {
        self.core.render_package_preview(kind, id, progress, width, height)
    }

    pub fn compact_children(&mut self, parent_id: Option<&str>) -> Result<Value, String> {
        self.core.compact_children(parent_id);
        self.sync_timeline_duration();
        self.core.session.mark_dirty();
        Ok(self.snapshot())
    }

    pub fn update_node(&mut self, node_id: &str, patch: &Value) -> Result<Value, String> {
        self.core.update_node(node_id, patch)?;
        if self.core.session.clock.is_playing {
            self.sync_audio(false);
        }
        Ok(self.snapshot())
    }

    pub fn delete_selected(&mut self) -> Value {
        self.core.delete_selected();
        if self.core.session.clock.is_playing {
            self.sync_audio(false);
        }
        self.snapshot()
    }

    pub fn attach_layer_effect(
        &mut self,
        parent_id: &str,
        effect_id: &str,
        name: Option<&str>,
    ) -> Result<Value, String> {
        self.core.attach_layer_effect(parent_id, effect_id, name)?;
        if self.core.session.clock.is_playing {
            self.sync_audio(false);
        }
        Ok(self.snapshot())
    }

    pub fn remove_node_by_id(&mut self, node_id: &str) -> Result<Value, String> {
        self.core.remove_node_by_id(node_id)?;
        if self.core.session.clock.is_playing {
            self.sync_audio(false);
        }
        Ok(self.snapshot())
    }

    pub fn reorder_node(&mut self, node_id: &str, target_index: usize) -> Result<Value, String> {
        self.core.reorder_node(node_id, target_index)?;
        if self.core.session.clock.is_playing {
            self.sync_audio(false);
        }
        Ok(self.snapshot())
    }

    pub fn duplicate_selected(&mut self) -> Result<Value, String> {
        self.core.duplicate_selected()?;
        Ok(self.snapshot())
    }

    pub fn group_selected(&mut self) -> Result<Value, String> {
        self.core.group_selected()?;
        Ok(self.snapshot())
    }

    pub fn ungroup_selected(&mut self) -> Result<Value, String> {
        self.core.ungroup_selected()?;
        Ok(self.snapshot())
    }

    pub fn boolean_op(&mut self, op: &str) -> Result<Value, String> {
        let parsed = match op {
            "unite" => rona_viewport::boolean::BooleanOp::Unite,
            "subtract" | "minus_front" => rona_viewport::boolean::BooleanOp::Subtract,
            "intersect" => rona_viewport::boolean::BooleanOp::Intersect,
            "exclude" => rona_viewport::boolean::BooleanOp::Exclude,
            "divide" => rona_viewport::boolean::BooleanOp::Divide,
            other => return Err(format!("Operasi boolean tidak dikenal: {other}")),
        };
        self.core.boolean_op(parsed)?;
        Ok(self.snapshot())
    }

    pub fn set_node_timing(
        &mut self,
        node_id: &str,
        start: f64,
        duration: Option<f64>,
        in_point: Option<f64>,
        preview: bool,
    ) -> Result<Value, String> {
        self.core
            .set_node_timing(node_id, start, duration, in_point, preview)?;
        if self.core.session.clock.is_playing {
            self.sync_audio(false);
        }
        Ok(self.snapshot())
    }

    pub fn toggle_keyframe_at_playhead(&mut self, node_id: &str) -> Result<Value, String> {
        self.core.toggle_keyframe_at_playhead(node_id)?;
        Ok(self.snapshot())
    }

    pub fn toggle_prop_keyframe(
        &mut self,
        node_id: &str,
        prop: &str,
        value: Option<f32>,
    ) -> Result<Value, String> {
        self.core.toggle_prop_keyframe(node_id, prop, value)?;
        Ok(self.snapshot())
    }

    pub fn move_keyframe(
        &mut self,
        node_id: &str,
        from_time: f64,
        to_time: f64,
    ) -> Result<Value, String> {
        self.core.move_keyframe(node_id, from_time, to_time)?;
        Ok(self.snapshot())
    }

    pub fn set_keyframe_easing(
        &mut self,
        node_id: &str,
        time: f64,
        easing: &str,
    ) -> Result<Value, String> {
        self.core.set_keyframe_easing(node_id, time, easing)?;
        Ok(self.snapshot())
    }

    pub fn reorder_video_clip(
        &mut self,
        node_id: &str,
        target_index: usize,
    ) -> Result<Value, String> {
        self.core.reorder_video_clip(node_id, target_index)?;
        Ok(self.snapshot())
    }

    pub fn move_node(
        &mut self,
        node_id: &str,
        target_parent_id: Option<&str>,
        target_index: Option<usize>,
    ) -> Result<Value, String> {
        self.core.move_node(node_id, target_parent_id, target_index)?;
        if self.core.session.clock.is_playing {
            self.sync_audio(false);
        }
        Ok(self.snapshot())
    }

    pub fn upsert_transition(
        &mut self,
        clip_a_id: &str,
        clip_b_id: &str,
        transition_id: &str,
        duration: Option<f64>,
    ) -> Result<Value, String> {
        self.core.upsert_transition(clip_a_id, clip_b_id, transition_id, duration)?;
        Ok(self.snapshot())
    }

    pub fn update_scene_settings(&mut self, patch: &Value) -> Result<Value, String> {
        self.core.update_scene_settings(patch)?;
        Ok(self.snapshot())
    }

    pub fn split_node_at_playhead(&mut self, node_id: &str) -> Result<Value, String> {
        self.core.split_node_at_playhead(node_id)?;
        Ok(self.snapshot())
    }

    pub fn set_snap_config(&mut self, threshold_px: f32, angle_magnet_deg: f32) -> Value {
        self.core.set_snap_config(threshold_px, angle_magnet_deg);
        self.snapshot()
    }

    pub fn set_gizmo_config(&mut self, config: GizmoConfig) -> Value {
        self.core.set_gizmo_config(config);
        self.snapshot()
    }

    pub fn set_interaction_config(&mut self, config: InteractionConfig) -> Value {
        self.core.set_interaction_config(config);
        self.snapshot()
    }

    pub fn set_viewport_config(&mut self, config: ViewportConfig) -> Value {
        self.core.set_viewport_config(config);
        self.snapshot()
    }

    pub fn apply_template(&mut self, template_id: &str) -> Result<Value, String> {
        self.core.apply_template(template_id)?;
        self.core.session.script_runtime = Some(Arc::new(BoaScriptRuntime::new()));
        self.current_path = None;
        Ok(self.snapshot())
    }

    pub fn run_ai_command(&mut self, prompt: &str) -> Result<Value, String> {
        let message = self.core.run_ai_command(prompt)?;
        Ok(json!({
            "message": message,
            "state": self.snapshot(),
        }))
    }

    pub fn snapshot(&mut self) -> Value {
        let media = self
            .media
            .assets
            .values()
            .map(|m| {
                json!({
                    "id": m.id,
                    "name": m.name,
                    "kind": format!("{:?}", m.kind),
                    "path": m.path.to_string_lossy().to_string(),
                    "width": m.width,
                    "height": m.height,
                    "duration_secs": m.duration_secs,
                    "waveform_peaks": m.waveform_peaks,
                    "thumbnail_data_url": m.thumbnail_data_url,
                })
            })
            .collect();
        let meta = StudioSnapshotMeta {
            media,
            brand_kit: serde_json::to_value(studio_extra::load_brand_kit()).unwrap_or(Value::Null),
            recent_projects: serde_json::to_value(studio_extra::load_recent_projects())
                .unwrap_or_else(|_| json!([])),
            project_path: self
                .current_path
                .as_ref()
                .map(|p| p.to_string_lossy().to_string()),
        };
        self.core.snapshot_with_meta(meta)
    }

    /// Menyimpan proyek aktif sebagai paket portabel `.rona` (ZIP: manifest + scene + assets).
    pub fn save_project(&mut self, path_opt: Option<&str>) -> Result<Value, String> {
        let target: PathBuf = match path_opt.map(|p| p.trim().trim_matches('"')).filter(|p| !p.is_empty()) {
            Some(p) => studio_extra::validate_output_file_path(
                p,
                &[rona_core::RONA_EXTENSION],
                Some(rona_core::RONA_EXTENSION),
            )?,
            None => self
                .current_path
                .clone()
                .ok_or_else(|| "Belum ada path proyek — tentukan lokasi file .rona".to_string())?,
        };

        let mut pkg = Package::from_scene(self.core.session.scene.clone());
        // Sematkan file media yang sudah diimpor agar paket .rona bersifat portabel.
        for info in self.media.assets.values() {
            if let Ok(bytes) = std::fs::read(&info.path) {
                let safe_name = studio_extra::sanitize_single_filename(&info.name, "asset.bin");
                let rel = format!("{}-{safe_name}", info.id);
                pkg.assets.insert(rel, bytes);
            }
        }
        save_package(&target, &pkg).map_err(|e| e.to_string())?;
        studio_extra::record_recent_project(
            &self.core.session.scene.root.name,
            &target.to_string_lossy(),
            self.core.session.scene.width,
            self.core.session.scene.height,
        );
        self.current_path = Some(target);
        Ok(self.snapshot())
    }

    /// Membuka paket `.rona` dari disk dan memuat ulang `ViewportSession` beserta aset terbundel.
    pub fn open_project(&mut self, path_str: &str) -> Result<Value, String> {
        let target = studio_extra::validate_input_file_path(
            path_str,
            Some(&[rona_core::RONA_EXTENSION]),
        )?;
        let pkg = load_package(&target).map_err(|e| e.to_string())?;

        // Pulihkan aset media terbundel dari paket `.rona` dengan mempertahankan UUID aslinya.
        let mut restored_media = StudioMediaStore::new();
        if !pkg.assets.is_empty() {
            let cache_dir = std::env::temp_dir()
                .join("evetry-studio-pkg")
                .join(pkg.manifest.id.to_string());
            if std::fs::create_dir_all(&cache_dir).is_ok() {
                let mut sorted_keys: Vec<&String> = pkg.assets.keys().collect();
                sorted_keys.sort();
                for key in sorted_keys {
                    let bytes = &pkg.assets[key];
                    let rel = key.strip_prefix("assets/").unwrap_or(key.as_str());
                    let (parsed_id, raw_name) = if rel.len() > 37 && rel.as_bytes()[36] == b'-' {
                        match Uuid::parse_str(&rel[..36]) {
                            Ok(uid) => (Some(uid), &rel[37..]),
                            Err(_) => (None, rel),
                        }
                    } else {
                        (None, rel)
                    };
                    let safe_name = studio_extra::sanitize_single_filename(raw_name, "asset.bin");
                    let disk_name = match parsed_id {
                        Some(uid) => format!("{uid}_{safe_name}"),
                        None => safe_name.clone(),
                    };
                    let extracted_path = cache_dir.join(disk_name);
                    if std::fs::write(&extracted_path, bytes).is_ok() {
                        if let Ok(mut prepared) =
                            StudioMediaStore::prepare_import_file(&extracted_path, |_, _| {})
                        {
                            if let Some(uid) = parsed_id {
                                prepared.info.id = uid;
                            }
                            prepared.info.name = safe_name;
                            restored_media.commit_prepared_media(prepared);
                        }
                    }
                }
            }
        }

        let vw = self.core.session.camera.viewport_size.0.max(1);
        let vh = self.core.session.camera.viewport_size.1.max(1);
        let vp_config = self.core.session.config();

        let prev_renderer = self.core.session.take_renderer();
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
        self.media.clear();
        self.media = restored_media;
        self.core.session = session;
        self.sync_timeline_duration();
        self.current_path = Some(target);
        self.core.undo_stack.clear();
        self.core.redo_stack.clear();
        self.core.pre_drag_scene = None;
        self.core.session.mark_dirty();
        Ok(self.snapshot())
    }

    pub fn stop_playback(&mut self) {
        self.core.session.clock.is_playing = false;
        self.media.set_playing(false);
        self.audio_engine.stop();
    }

    pub fn sync_audio(&mut self, explicit_seek: bool) {
        let is_playing = self.core.session.clock.is_playing;
        let time = self.core.session.clock.time;
        let clips = if is_playing {
            self.build_audio_clips()
        } else {
            Vec::new()
        };
        self.audio_engine.sync(is_playing, time, explicit_seek, clips);
    }

    pub fn sync_audio_time(&mut self, explicit_seek: bool) {
        let is_playing = self.core.session.clock.is_playing;
        let time = self.core.session.clock.time;
        self.audio_engine.sync_time(is_playing, time, explicit_seek);
    }


    /// Merender frame GPU aktif dan membungkusnya dalam paket biner mentah tanpa copy ulang buffer:
    /// `[rgba8_bytes..., width_u32_le, height_u32_le]`.
    pub fn render_rgba_packet(&mut self, scale: f32) -> Result<Vec<u8>, String> {
        self.media.set_playing(self.core.session.clock.is_playing);
        let assets = self.media.as_asset_store();
        let mut video_provider = self.media.clone_provider();
        let (w, h, mut rgba) = self
            .core.session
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
        self.core.session.attach_renderer(renderer);
        let bg = self.core.bg_hex.clone();
        self.core.session.set_background_hex(Some(bg));
    }

    /// Merender frame langsung ke tekstur GPU `SurfacePresenter` (bila kotor/dipaksa) lalu melakukan
    /// blit langsung ke `wgpu::Surface` jendela Tauri tanpa readback CPU maupun transfer IPC frame.
    #[allow(clippy::too_many_arguments)]
    pub fn render_to_surface(
        &mut self,
        presenter: &mut rona_render::SurfacePresenter,
        viewport_rect: [f32; 4],
        dpr: f32,
        scale: f32,
        show_canvas: bool,
        force_rerender: bool,
        defer_rerender: bool,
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
        let overlay = self.core.session.overlay();
        let sr = overlay.scene_rect;
        let scene_rect = [
            viewport_rect[0] + sr.min_x * dpr_safe,
            viewport_rect[1] + sr.min_y * dpr_safe,
            (sr.max_x - sr.min_x).max(1.0) * dpr_safe,
            (sr.max_y - sr.min_y).max(1.0) * dpr_safe,
        ];

        if !self.core.session.has_renderer() {
            let dw = self.core.session.scene.width.max(1);
            let dh = self.core.session.scene.height.max(1);
            let ctx = presenter
                .create_render_context(rona_render::RenderConfig::new(dw, dh))
                .map_err(|e| e.to_string())?;
            self.attach_shared_renderer(ctx);
        }

        let crop = self
            .core
            .session
            .compute_viewport_crop(viewport_rect, scene_rect, scale);
        let scrub_updated = !self.core.session.clock.is_playing && self.media.take_scrub_updated();
        let can_defer_blit = defer_rerender
            && !force_rerender
            && !scrub_updated
            && !self.core.session.needs_render()
            && presenter.has_rendered_frame();
        let present_canvas_rect = if crop.visible
            && !can_defer_blit
            && (force_rerender
                || scrub_updated
                || self.core.session.needs_render()
                || !presenter.canvas_matches_key(crop.cache_key))
        {
            self.media.set_playing(self.core.session.clock.is_playing);
            let assets = self.media.as_asset_store();
            let mut video_provider = self.media.clone_provider();
            let target_view = presenter.ensure_canvas_texture(crop.out_w, crop.out_h);
            self.core
                .session
                .render_to_texture_view(
                    crop.out_w,
                    crop.out_h,
                    crop.view_rect,
                    Some(&mut video_provider),
                    &assets,
                    target_view,
                )
                .map_err(|e| e.to_string())?;
            presenter.set_canvas_key(crop.cache_key);
            presenter.set_canvas_view_rect(crop.view_rect);
            crop.canvas_rect
        } else if can_defer_blit {
            presenter.project_cached_canvas_rect(
                scene_rect,
                self.core.session.scene.width.max(1) as f32,
                self.core.session.scene.height.max(1) as f32,
            )
        } else {
            crop.canvas_rect
        };

        let show_overlay = !self.core.session.clock.is_playing;
        let (handles, handle_count) = if show_overlay {
            let ov_w = viewport_rect[2].round().max(1.0) as u32;
            let ov_h = viewport_rect[3].round().max(1.0) as u32;
            let _ = presenter.ensure_overlay_texture(ov_w, ov_h);
            presenter.clear_overlay_texture();
            let ov_view = presenter.ensure_overlay_texture(ov_w, ov_h);
            self.core
                .session
                .render_overlay_to_texture_ex(ov_w, ov_h, dpr_safe, ov_view, false)
                .map_err(|e| e.to_string())?;
            self.core
                .session
                .extract_sdf_handles([viewport_rect[0], viewport_rect[1]], dpr_safe)
        } else {
            ([rona_render::GizmoHandleGpu::default(); rona_render::MAX_SDF_GIZMO_HANDLES], 0)
        };

        let scene_bg = parse_hex_rgba_srgb(&self.core.bg_hex);
        presenter
            .present(rona_render::PresentParams {
                viewport_rect,
                scene_rect,
                canvas_rect: present_canvas_rect,
                scene_bg_rgba: scene_bg,
                stage_bg_rgba: stage_bg,
                dpr: dpr_safe,
                show_canvas: true,
                show_overlay,
                handles,
                handle_count,
            })
            .map_err(|e| e.to_string())
    }

    fn build_node_from_media(&self, info: &ImportedMedia, _as_overlay: bool) -> Result<Node, String> {
        let scene_w = self.core.session.scene.width as f32;
        let scene_h = self.core.session.scene.height as f32;
        let scene_dur = self.core.session.scene.effective_duration().unwrap_or(6.0);
        let playhead = self.core.session.clock.time.max(0.0);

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
                .with_timing(playhead, Some(5.0))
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
                    .core.session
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
        parent_id: Option<&str>,
        start_time: Option<f64>,
    ) -> Result<Value, String> {
        let info = self.media.commit_prepared_media(prepared);
        if add_to_timeline {
            let mut node = self.build_node_from_media(&info, as_overlay)?;
            if let Some(st) = start_time {
                node.timing.start = st.max(0.0);
            }
            let new_id = node.id;
            self.record_undo();
            self.core.insert_node_into(node, parent_id);
            self.sync_timeline_duration();
            self.core.session.gizmo.set_selection(vec![new_id]);
            self.core.session.mark_dirty();
            if self.core.session.clock.is_playing {
                self.sync_audio(false);
            }
        }
        Ok(self.snapshot())
    }

    /// Menambahkan aset media yang sudah ada di pustaka proyek ke timeline/parent tertentu.
    pub fn add_media_to_timeline(
        &mut self,
        asset_id_str: &str,
        as_overlay: bool,
        parent_id: Option<&str>,
        start_time: Option<f64>,
    ) -> Result<Value, String> {
        let id = Uuid::parse_str(asset_id_str).map_err(|e| format!("UUID aset tidak valid: {e}"))?;
        let info = self
            .media
            .assets
            .get(&id)
            .cloned()
            .ok_or_else(|| "Aset media tidak ditemukan".to_string())?;
        let mut node = self.build_node_from_media(&info, as_overlay)?;
        if let Some(st) = start_time {
            node.timing.start = st.max(0.0);
        }
        let new_id = node.id;
        self.record_undo();
        self.core.insert_node_into(node, parent_id);
        self.sync_timeline_duration();
        self.core.session.gizmo.set_selection(vec![new_id]);
        self.core.session.mark_dirty();
        if self.core.session.clock.is_playing {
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

    /// Mengimpor gambar, video, atau audio dari path lokal ke pustaka media proyek.
    pub fn import_media(&mut self, path_str: &str) -> Result<Value, String> {
        let trimmed = path_str.trim().trim_matches('"');
        if trimmed.is_empty() {
            return Err("Path berkas tidak boleh kosong".to_string());
        }
        let prepared = StudioMediaStore::prepare_import_file(Path::new(trimmed), |_, _| {})?;
        self.commit_prepared_media(prepared, false, false, None, None)
    }

    /// Membuat salinan ringan state scene & media agar export bisa berjalan di luar mutex.
    pub fn export_snapshot(&self) -> ExportSnapshot {
        ExportSnapshot {
            scene: self.core.session.scene.clone(),
            bg_hex: self.core.bg_hex.clone(),
            current_time: self.core.session.clock.time,
            media: self.media.clone_provider(),
            audio_clips: self.build_audio_clips(),
        }
    }

    /// Merender frame aktif dengan GPU `rona-render` dan menyimpannya sebagai file PNG nyata.
    pub fn export_png(&mut self, output_path: &str) -> Result<String, String> {
        run_export_png(self.export_snapshot(), output_path)
    }


    /// Mengumpulkan seluruh klip audio aktif dari `Scene` untuk playback maupun export WAV.
    pub fn build_audio_clips(&self) -> Vec<AudioTrackClip> {
        let mut clips = Vec::new();
        collect_audio_clips(&self.core.session.scene.root, 0.0, &self.media, &mut clips);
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


    pub fn import_media_bytes(&mut self, name: &str, bytes: &[u8]) -> Result<Value, String> {
        if bytes.is_empty() {
            return Err("Data gambar kosong".to_string());
        }
        let safe_name = if name.trim().is_empty() { "clipboard.png" } else { name.trim() };
        let tmp = std::env::temp_dir().join(format!("rona_clip_{}_{}", Uuid::new_v4(), safe_name));
        std::fs::write(&tmp, bytes).map_err(|e| format!("Gagal menulis file sementara: {e}"))?;
        self.import_media(&tmp.to_string_lossy())
    }

    pub fn export_mp4(&mut self, output_path: &str) -> Result<String, String> {
        run_export_mp4(self.export_snapshot(), output_path)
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
            self.core.session.snap.config.threshold_px = (th as f32).clamp(1.0, 32.0);
        }
        if let Some(am) = val.get("angle_magnet_deg").and_then(Value::as_f64) {
            self.core.session.snap.config.angle_magnet_deg = (am as f32).clamp(0.5, 20.0);
        }
        if let Some(g) = val.get("gizmo").and_then(|v| serde_json::from_value::<GizmoConfig>(v.clone()).ok()) {
            self.core.session.set_gizmo_config(g);
        }
        if let Some(ic) = val.get("interaction").and_then(|v| serde_json::from_value::<InteractionConfig>(v.clone()).ok()) {
            self.core.session.set_interaction_config(ic);
        }
        Ok(val)
    }

}

fn collect_audio_clips(
    node: &Node,
    parent_start_sec: f64,
    media: &StudioMediaStore,
    out: &mut Vec<AudioTrackClip>,
) {
    if !node.visible || node.audio.muted {
        return;
    }
    let abs_start = parent_start_sec + node.timing.start;
    let media_info = match &node.content {
        Content::Audio {
            asset_id: Some(aid),
            in_point,
            speed,
            loop_media,
            ..
        } => Some((*aid, *in_point, *speed, false, *loop_media)),
        Content::Video {
            asset_id: Some(aid),
            in_point,
            speed,
            reversed,
            loop_media,
            ..
        } => Some((*aid, *in_point, *speed, *reversed, *loop_media)),
        _ => None,
    };
    if let Some((aid, in_point, speed, reversed, loop_media)) = media_info {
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
                    start_sec: abs_start,
                    duration_sec: dur,
                    in_point_sec: in_point,
                    speed: speed.max(0.01),
                    reversed,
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
        collect_audio_clips(child, abs_start, media, out);
    }
}

/// Merender frame tunggal dari `ExportSnapshot` tanpa mengunci `StudioController`.
pub fn run_export_png(snap: ExportSnapshot, output_path: &str) -> Result<String, String> {
    let target = studio_extra::validate_output_file_path(output_path, &["png"], Some("png"))?;
    let assets = snap.media.as_asset_store();
    let mut video_provider = snap.media.clone_for_export();
    let script_rt = BoaScriptRuntime::new();
    rona_export::export_png(
        &snap.scene,
        snap.current_time,
        Some(snap.bg_hex.clone()),
        &target,
        &assets,
        Some(&mut video_provider),
        Some(&script_rt),
    )
    .map_err(|e| e.to_string())
}

/// Merender mixdown audio WAV 48kHz stereo dari `ExportSnapshot` tanpa mengunci `StudioController`.
pub fn run_export_wav(snap: ExportSnapshot, output_path: &str) -> Result<String, String> {
    let target = studio_extra::validate_output_file_path(output_path, &["wav"], Some("wav"))?;
    rona_export::export_wav(&snap.scene, &snap.audio_clips, &target)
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
    let target_dir = studio_extra::validate_dir_path(dir_path, false)?;
    let assets = snap.media.as_asset_store();
    let mut video_provider = snap.media.clone_for_export();
    let script_rt = BoaScriptRuntime::new();
    let stats = rona_export::export_image_sequence(
        &snap.scene,
        Some(snap.bg_hex.clone()),
        &target_dir,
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
    let target = studio_extra::validate_output_file_path(output_path, &["mp4"], Some("mp4"))?;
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
        &target,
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
    let target = studio_extra::validate_output_file_path(
        output_path,
        &["png", "jpg", "jpeg", "webp", "svg"],
        None,
    )?;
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
        &target,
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
    let target = studio_extra::validate_output_file_path(
        output_path,
        &["mp4", "mov", "webm", "gif"],
        None,
    )?;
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
        &target,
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


