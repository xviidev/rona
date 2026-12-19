//! Pengendali sesi Rona Studio (Schema v1) di atas `rona-viewport`.
//!
//! Seluruh logika Rona v1 diisolasi di modul ini (tanpa dependensi `tauri`) agar
//! mudah diuji secara terpisah maupun disambungkan ke perintah IPC Tauri v2.

use std::sync::Arc;

use rona_base::{default_catalog, EffectCatalog, EffectDomain};
use std::path::{Path, PathBuf};

use rona_core::anim::{prop as anim_prop, EasingKind, TrackKeyframe};
use rona_core::{
    load_package, save_package, AssetKind, Bindable, Color, Content, CornerSpec, Frame, Length,
    MediaFit, Node, Package, Paint, ParamValue, Scene, ShapeGeometry, SizeSpec, TextAlign, TextDoc,
    TextSpan, Vec2, VerticalAlign,
};
use rona_audio::{render_mixdown_f32, write_wav_stereo_i16, AudioTrackClip, CrossfadeCurve, TARGET_SAMPLE_RATE};
use rona_render::save_rgba_png;

use crate::media_bridge::StudioMediaStore;
use crate::studio_extra::{self, BrandKit};

use rona_script::BoaScriptRuntime;
use rona_viewport::{ViewportEvent, ViewportInput, ViewportSession};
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
    #[cfg(feature = "audio-output")]
    audio_out: Option<rona_audio::RealtimeAudioOutput>,
    next_item_counter: usize,
}

impl StudioController {
    pub fn new_demo() -> Self {
        let scene = build_demo_scene();
        let mut session = ViewportSession::new(scene, 960, 600)
            .with_script_runtime(Arc::new(BoaScriptRuntime::new()));
        session.snap.config.safe_area_ratio = Some(0.05);
        session.set_background_hex(Some("#0E131F".to_string()));
        Self {
            session,
            catalog: default_catalog(),
            media: StudioMediaStore::new(),
            current_path: None,
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
            pre_drag_scene: None,
            bg_hex: "#0E131F".to_string(),
            #[cfg(feature = "audio-output")]
            audio_out: rona_audio::RealtimeAudioOutput::open().ok(),
            next_item_counter: 1,
        }
    }

    pub fn reset_demo(&mut self) {
        let vw = self.session.camera.viewport_size.0.max(1);
        let vh = self.session.camera.viewport_size.1.max(1);
        let snap_enabled = self.session.snap.config.enabled;

        let scene = build_demo_scene();
        let mut session = ViewportSession::new(scene, vw, vh)
            .with_script_runtime(Arc::new(BoaScriptRuntime::new()));
        session.snap.config.enabled = snap_enabled;
        session.snap.config.safe_area_ratio = Some(0.05);
        session.set_background_hex(Some("#0E131F".to_string()));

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
        let snap_enabled = self.session.snap.config.enabled;

        let mut session = ViewportSession::new(pkg.scene, vw, vh)
            .with_script_runtime(Arc::new(BoaScriptRuntime::new()));
        session.snap.config.enabled = snap_enabled;
        session.snap.config.safe_area_ratio = Some(0.05);
        session.set_background_hex(Some("#0E131F".to_string()));
        session
            .camera
            .fit_scene(session.scene.width, session.scene.height, 32.0);

        studio_extra::record_recent_project(
            &session.scene.root.name,
            &target.to_string_lossy(),
            session.scene.width,
            session.scene.height,
        );
        self.session = session;
        self.sync_timeline_duration();
        self.current_path = Some(target);
        self.undo_stack.clear();
        self.redo_stack.clear();
        self.pre_drag_scene = None;
        self.session.mark_dirty();
        Ok(self.snapshot())
    }

    pub fn handle_input(&mut self, input: ViewportInput) -> Value {
        let is_pointer_down = matches!(input, ViewportInput::PointerDown { .. });
        let is_pointer_up = matches!(input, ViewportInput::PointerUp { .. });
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

        #[cfg(feature = "audio-output")]
        if let Some(ref mut ao) = self.audio_out {
            ao.clock().set_playing(self.session.clock.is_playing);
            for ev in &events {
                if let ViewportEvent::TimeChanged { time } = ev {
                    ao.clock().seek(*time);
                    ao.request_flush();
                }
            }
        }
        json!({
            "events": events,
            "state": self.snapshot(),
        })
    }

    /// Merender frame GPU aktif dan membungkusnya dalam paket biner mentah:
    /// `[width_u32_le, height_u32_le, rgba8_bytes...]`.
    pub fn render_rgba_packet(&mut self, scale: f32) -> Result<Vec<u8>, String> {
        let assets = self.media.as_asset_store();
        let mut video_provider = self.media.clone_provider();
        let (w, h, rgba) = self
            .session
            .render_to_rgba_scaled(scale, Some(&mut video_provider), &assets)
            .map_err(|e| e.to_string())?;

        let mut packet = Vec::with_capacity(8 + rgba.len());
        packet.extend_from_slice(&w.to_le_bytes());
        packet.extend_from_slice(&h.to_le_bytes());
        packet.extend_from_slice(&rgba);
        Ok(packet)
    }

    /// Mengimpor gambar, video, atau audio dari path lokal dan langsung memasukkannya ke `Scene`.
    pub fn import_media(&mut self, path_str: &str) -> Result<Value, String> {
        let trimmed = path_str.trim().trim_matches('"');
        if trimmed.is_empty() {
            return Err("Path berkas tidak boleh kosong".to_string());
        }
        let info = self.media.import_file(Path::new(trimmed))?;
        let scene_w = self.session.scene.width as f32;
        let scene_h = self.session.scene.height as f32;
        let scene_dur = self.session.scene.effective_duration().unwrap_or(6.0);

        let node = match info.kind {
            AssetKind::Image => {
                let w = info.width.unwrap_or(640) as f32;
                let h = info.height.unwrap_or(360) as f32;
                let x = ((scene_w - w) * 0.5).max(0.0);
                let y = ((scene_h - h) * 0.5).max(0.0);
                Node::new(
                    &info.name,
                    Content::Image {
                        asset_id: Some(info.id),
                        src: Bindable::Static(info.path.to_string_lossy().to_string()),
                        fit: MediaFit::Contain,
                        focal: Vec2::HALF,
                    },
                )
                .with_frame(Frame::rect(x, y, w, h))
                .with_timing(0.0, Some(scene_dur))
            }
            AssetKind::Video => {
                let w = (info.width.unwrap_or(640) as f32).min(scene_w);
                let h = (info.height.unwrap_or(360) as f32).min(scene_h);
                let dur = info.duration_secs.unwrap_or(scene_dur).max(0.5);
                let x = ((scene_w - w) * 0.5).max(0.0);
                let y = ((scene_h - h) * 0.5).max(0.0);
                Node::new(
                    &info.name,
                    Content::Video {
                        asset_id: Some(info.id),
                        src: Bindable::Static(info.path.to_string_lossy().to_string()),
                        fit: MediaFit::Contain,
                        in_point: 0.0,
                        speed: 1.0,
                        reversed: false,
                        loop_media: false,
                        freeze_frame: None,
                    },
                )
                .with_frame(Frame::rect(x, y, w, h))
                .with_timing(0.0, Some(dur))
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
                .with_timing(0.0, Some(dur))
            }
            AssetKind::Font => {
                return Err("Impor font belum diaktifkan di layar ini".to_string());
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
                    .with_frame(Frame::rect(base_x, base_y, 420.0, 96.0))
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
        self.record_undo();
        let node = find_node_mut(&mut self.session.scene.root, id)
            .ok_or_else(|| format!("Node '{node_id}' tidak ditemukan"))?;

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
            node.frame.x = Length::Px(x as f32);
        }
        if let Some(y) = obj.get("y").and_then(Value::as_f64) {
            node.frame.y = Length::Px(y as f32);
        }
        if let Some(w) = obj.get("w").and_then(Value::as_f64) {
            node.frame.width = SizeSpec::px((w as f32).max(1.0));
        }
        if let Some(h) = obj.get("h").and_then(Value::as_f64) {
            node.frame.height = SizeSpec::px((h as f32).max(1.0));
        }
        if let Some(rot) = obj.get("rotation").and_then(Value::as_f64) {
            node.transform.rotation = rot as f32;
        }
        if let Some(ax) = obj.get("anchor_x").and_then(Value::as_f64) {
            node.transform.anchor.x = (ax as f32).clamp(0.0, 1.0);
        }
        if let Some(ay) = obj.get("anchor_y").and_then(Value::as_f64) {
            node.transform.anchor.y = (ay as f32).clamp(0.0, 1.0);
        }
        if let Some(op) = obj.get("opacity").and_then(Value::as_f64) {
            node.style.opacity = (op as f32).clamp(0.0, 1.0);
        }
        if let Some(radius) = obj.get("corner_radius").and_then(Value::as_f64) {
            node.style.corners = CornerSpec::all((radius as f32).max(0.0));
        }
        if let Some(hex) = obj.get("fill_hex").and_then(Value::as_str) {
            if !hex.trim().is_empty() {
                node.style.fills = vec![Bindable::Static(Paint::solid(hex.trim()))];
            }
        }

        if let Content::Text(ref mut doc) = node.content {
            if let Some(text) = obj.get("text").and_then(Value::as_str) {
                if let Some(first) = doc.spans.first_mut() {
                    first.text = Bindable::Static(text.to_string());
                } else {
                    doc.spans.push(TextSpan::plain(text));
                }
            }
            if let Some(size) = obj.get("font_size").and_then(Value::as_f64) {
                doc.font_size = (size as f32).clamp(8.0, 300.0);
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
        if let Some(preset) = obj.get("anim_preset").and_then(Value::as_str) {
            let tx = match node.frame.x { Length::Px(v) => v, _ => 0.0 };
            let ty = match node.frame.y { Length::Px(v) => v, _ => 0.0 };
            node.anim = match preset {
                "pop_in" => rona_base::presets::pop_in(0.6),
                "fade_in" => rona_base::presets::fade_in(0.6),
                "fade_out" => rona_base::presets::fade_out(0.6),
                "slide_up" => rona_base::presets::slide_in(tx, ty, 0.0, 120.0, 0.6),
                "slide_left" => rona_base::presets::slide_in(tx, ty, 160.0, 0.0, 0.6),
                _ => rona_core::Animation::default(),
            };
        }

        self.session.mark_dirty();
        Ok(self.snapshot())
    }

    pub fn delete_selected(&mut self) -> Value {
        let selected = self.session.gizmo.selected.clone();
        if !selected.is_empty() {
            self.record_undo();
            remove_nodes(&mut self.session.scene.root, &selected);
            self.sync_timeline_duration();
            self.session.gizmo.clear_selection();
            self.session.mark_dirty();
        }
        self.snapshot()
    }


    /// Mengumpulkan seluruh klip audio aktif dari `Scene` untuk playback maupun export WAV.
    pub fn build_audio_clips(&self) -> Vec<AudioTrackClip> {
        let mut clips = Vec::new();
        collect_audio_clips(&self.session.scene.root, &self.media, &mut clips);
        clips
    }

    /// Memompa buffer audio real-time ke `cpal` (aktif bila dibangun dengan `--features audio-output`).
    pub fn pump_audio(&mut self) -> usize {
        #[cfg(feature = "audio-output")]
        {
            if !self.session.clock.is_playing {
                return 0;
            }
            let clips = self.build_audio_clips();
            if let Some(ref mut ao) = self.audio_out {
                return ao.pump_from_clips(&clips, self.session.clock.time);
            }
        }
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
    pub fn set_node_timing(&mut self, node_id: &str, start: f64, duration: Option<f64>) -> Result<Value, String> {
        let id = Uuid::parse_str(node_id).map_err(|e| format!("UUID tidak valid: {e}"))?;
        if !find_node_exists(&self.session.scene.root, id) {
            return Err(format!("Node '{node_id}' tidak ditemukan"));
        }
        self.record_undo();
        if let Some(node) = find_node_mut(&mut self.session.scene.root, id) {
            node.timing.start = start.max(0.0);
            node.timing.duration = duration.map(|d| d.max(0.05));
        }
        expand_parent_groups_for_node(&mut self.session.scene.root, id, true);
        self.sync_timeline_duration();
        self.session.mark_dirty();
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
                        TrackKeyframe::new(clamped_t, val).with_easing(EasingKind::EaseInOut),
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

    /// Mengekspor scene ke file MP4 nyata menggunakan GPU PNG sequence + WAV mixdown + CLI `ffmpeg`.
    pub fn export_mp4(&mut self, output_path: &str) -> Result<String, String> {
        run_export_mp4(self.export_snapshot(), output_path)
    }

    pub fn apply_template(&mut self, template_id: &str) -> Result<Value, String> {
        let (scene, bg) = studio_extra::build_template_scene(template_id)?;
        let vw = self.session.camera.viewport_size.0.max(1);
        let vh = self.session.camera.viewport_size.1.max(1);
        let snap_enabled = self.session.snap.config.enabled;

        let mut session = ViewportSession::new(scene, vw, vh)
            .with_script_runtime(Arc::new(BoaScriptRuntime::new()));
        session.snap.config.enabled = snap_enabled;
        session.snap.config.safe_area_ratio = Some(0.05);
        session.set_background_hex(Some(bg.clone()));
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
        let layers: Vec<Value> = self
            .session
            .scene
            .root
            .children
            .iter()
            .map(|n| serialize_layer_summary(n, scene_dur))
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

fn serialize_layer_summary(node: &Node, parent_dur: f64) -> Value {
    let x = match node.frame.x {
        Length::Px(v) => v,
        _ => 0.0,
    };
    let y = match node.frame.y {
        Length::Px(v) => v,
        _ => 0.0,
    };
    let w = match node.frame.width.value {
        Length::Px(v) => v,
        _ => 0.0,
    };
    let h = match node.frame.height.value {
        Length::Px(v) => v,
        _ => 0.0,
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

    json!({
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
        "anchor_x": node.transform.anchor.x,
        "anchor_y": node.transform.anchor.y,
        "opacity": node.style.opacity,
        "corner_radius": node.style.corners.radius[0],
        "fill_hex": fill_hex,
        "text": text,
        "font_size": font_size,
        "start": node.timing.start,
        "duration": node.timing.duration,
        "child_count": node.children.len(),
        "script": node.script,
        "audio_volume": node.audio.volume,
        "audio_muted": node.audio.muted,
        "effect_id": effect_id,
        "effect_params": effect_params,
        "keyframes": collect_keyframe_summaries(node, parent_dur),
        "children": node
            .children
            .iter()
            .map(|c| {
                let d = node.timing.duration.unwrap_or(parent_dur).max(0.05);
                serialize_layer_summary(c, d)
            })
            .collect::<Vec<Value>>(),
    })
}

fn easing_to_str(e: &EasingKind) -> &'static str {
    match e {
        EasingKind::Linear => "linear",
        EasingKind::EaseIn => "ease_in",
        EasingKind::EaseOut => "ease_out",
        EasingKind::EaseInOut => "ease_in_out",
        EasingKind::EaseInCubic => "ease_in_cubic",
        EasingKind::EaseOutCubic => "ease_out_cubic",
        EasingKind::EaseInOutCubic => "ease_in_out_cubic",
        EasingKind::EaseInBack => "ease_in_back",
        EasingKind::EaseOutBack => "ease_out_back",
        EasingKind::EaseInOutBack => "ease_in_out_back",
        EasingKind::EaseOutBounce => "ease_out_bounce",
        EasingKind::EaseOutElastic => "ease_out_elastic",
        EasingKind::Spring | EasingKind::SpringPhysics { .. } => "spring",
        EasingKind::Hold => "hold",
        EasingKind::CubicBezier(_) => "ease_in_out",
        EasingKind::Steps { .. } => "hold",
    }
}

fn parse_easing_kind(s: &str) -> EasingKind {
    match s.trim().to_lowercase().as_str() {
        "linear" => EasingKind::Linear,
        "ease_in" => EasingKind::EaseIn,
        "ease_out" => EasingKind::EaseOut,
        "ease_in_out" => EasingKind::EaseInOut,
        "ease_in_cubic" => EasingKind::EaseInCubic,
        "ease_out_cubic" => EasingKind::EaseOutCubic,
        "ease_in_out_cubic" => EasingKind::EaseInOutCubic,
        "ease_in_back" => EasingKind::EaseInBack,
        "ease_out_back" => EasingKind::EaseOutBack,
        "ease_in_out_back" => EasingKind::EaseInOutBack,
        "ease_out_bounce" => EasingKind::EaseOutBounce,
        "ease_out_elastic" => EasingKind::EaseOutElastic,
        "spring" => EasingKind::Spring,
        "hold" => EasingKind::Hold,
        _ => EasingKind::EaseInOut,
    }
}

fn collect_keyframe_summaries(node: &Node, parent_dur: f64) -> Vec<Value> {
    let dur = node.timing.duration.unwrap_or(parent_dur).max(0.05);
    let mut raw: Vec<(f64, &'static str)> = Vec::new();
    for tr in node.anim.tracks.values() {
        for kf in &tr.keyframes {
            raw.push((kf.resolved_time(dur).max(0.0), easing_to_str(&kf.easing)));
        }
    }
    raw.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut merged: Vec<(f64, &'static str)> = Vec::new();
    for (t, ease) in raw {
        if let Some(last) = merged.last() {
            if (last.0 - t).abs() <= 0.02 {
                continue;
            }
        }
        merged.push((t, ease));
    }
    merged
        .into_iter()
        .map(|(t, ease)| json!({ "time": t, "easing": ease }))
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
    if node.visible {
        if let Content::Audio {
            asset_id: Some(aid),
            in_point,
            speed,
            loop_media,
            ..
        } = &node.content
        {
            if let Some(buf) = media.audio_buffers.get(aid) {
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
                    in_point_sec: *in_point,
                    speed: (*speed as f64).max(0.1),
                    reversed: false,
                    volume: node.style.opacity.clamp(0.0, 2.0),
                    pan: 0.0,
                    muted: false,
                    loop_media: *loop_media,
                    fade_in_sec: 0.0,
                    fade_out_sec: 0.0,
                    fade_curve: CrossfadeCurve::EqualPower,
                    effects: Vec::new(),
                    volume_keyframes: Vec::new(),
                });
            }
        }
        for child in &node.children {
            collect_audio_clips(child, media, out);
        }
    }
}

fn build_export_session(snap: &ExportSnapshot) -> ViewportSession {
    let w = snap.scene.width.max(1);
    let h = snap.scene.height.max(1);
    let mut session = ViewportSession::new(snap.scene.clone(), w, h)
        .with_script_runtime(Arc::new(BoaScriptRuntime::new()));
    session.set_background_hex(Some(snap.bg_hex.clone()));
    session.clock.seek(snap.current_time);
    session.mark_dirty();
    session
}

/// Merender frame tunggal dari `ExportSnapshot` tanpa mengunci `StudioController`.
pub fn run_export_png(snap: ExportSnapshot, output_path: &str) -> Result<String, String> {
    let trimmed = output_path.trim().trim_matches('"');
    if trimmed.is_empty() {
        return Err("Path output PNG tidak boleh kosong".to_string());
    }
    let w = snap.scene.width.max(1);
    let h = snap.scene.height.max(1);
    let mut session = build_export_session(&snap);
    let assets = snap.media.as_asset_store();
    let mut video_provider = snap.media.clone_provider();
    let rgba = session
        .render_to_rgba(Some(&mut video_provider), &assets)
        .map_err(|e| e.to_string())?;
    save_rgba_png(Path::new(trimmed), &rgba, w, h).map_err(|e| e.to_string())?;
    Ok(trimmed.to_string())
}

/// Merender mixdown audio WAV 48kHz stereo dari `ExportSnapshot` tanpa mengunci `StudioController`.
pub fn run_export_wav(snap: ExportSnapshot, output_path: &str) -> Result<String, String> {
    let trimmed = output_path.trim().trim_matches('"');
    if trimmed.is_empty() {
        return Err("Path output WAV tidak boleh kosong".to_string());
    }
    if snap.audio_clips.is_empty() {
        return Err("Tidak ada layer audio di dalam scene untuk diekspor".to_string());
    }
    let dur = snap.scene.effective_duration().unwrap_or(6.0).max(0.1);
    let (mixed, _meter) = render_mixdown_f32(&snap.audio_clips, dur, TARGET_SAMPLE_RATE);
    write_wav_stereo_i16(Path::new(trimmed), &mixed, TARGET_SAMPLE_RATE)
        .map_err(|e| e.to_string())?;
    Ok(trimmed.to_string())
}

/// Merender urutan PNG seluruh scene dari `ExportSnapshot` tanpa mengunci `StudioController`.
pub fn run_export_image_sequence(snap: ExportSnapshot, dir_path: &str) -> Result<Value, String> {
    let trimmed = dir_path.trim().trim_matches('"');
    if trimmed.is_empty() {
        return Err("Path folder output tidak boleh kosong".to_string());
    }
    let dir = PathBuf::from(trimmed);
    std::fs::create_dir_all(&dir)
        .map_err(|e| format!("Gagal membuat folder output: {e}"))?;

    let fps = snap.scene.fps.max(1);
    let dur = snap.scene.effective_duration().unwrap_or(1.0).max(1.0 / fps as f64);
    let total_frames = ((dur * fps as f64).ceil() as usize).max(1);
    let w = snap.scene.width.max(1);
    let h = snap.scene.height.max(1);

    let mut session = build_export_session(&snap);
    let assets = snap.media.as_asset_store();
    let mut video_provider = snap.media.clone_provider();
    for idx in 0..total_frames {
        let t = (idx as f64) / (fps as f64);
        session.clock.seek(t);
        session.mark_dirty();
        let rgba = session
            .render_to_rgba(Some(&mut video_provider), &assets)
            .map_err(|e| e.to_string())?;
        let frame_path = dir.join(format!("frame_{:05}.png", idx + 1));
        save_rgba_png(&frame_path, &rgba, w, h).map_err(|e| e.to_string())?;
    }

    Ok(json!({
        "dir": dir.to_string_lossy().to_string(),
        "frames": total_frames,
        "fps": fps,
    }))
}

/// Mengekspor scene ke MP4 dari `ExportSnapshot` di thread latar tanpa membekukan UI.
pub fn run_export_mp4(snap: ExportSnapshot, output_path: &str) -> Result<String, String> {
    let trimmed = output_path.trim().trim_matches('"');
    if trimmed.is_empty() {
        return Err("Path output MP4 tidak boleh kosong".to_string());
    }
    let tmp_dir = std::env::temp_dir().join(format!("rona_mp4_{}", Uuid::new_v4()));
    let seq_dir = tmp_dir.join("frames");

    let seq_snap = ExportSnapshot {
        scene: snap.scene.clone(),
        bg_hex: snap.bg_hex.clone(),
        current_time: snap.current_time,
        media: snap.media.clone_provider(),
        audio_clips: Vec::new(),
    };
    let seq_res = run_export_image_sequence(seq_snap, &seq_dir.to_string_lossy())?;
    let fps = seq_res["fps"].as_u64().unwrap_or(30);

    let mut cmd = std::process::Command::new("ffmpeg");
    cmd.stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::piped())
        .arg("-y")
        .arg("-framerate")
        .arg(fps.to_string())
        .arg("-i")
        .arg(seq_dir.join("frame_%05d.png"));

    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }

    if !snap.audio_clips.is_empty() {
        let wav_path = tmp_dir.join("audio.wav");
        if run_export_wav(snap, &wav_path.to_string_lossy()).is_ok() {
            cmd.arg("-i").arg(&wav_path).arg("-shortest");
        }
    }

    cmd.arg("-c:v")
        .arg("libx264")
        .arg("-pix_fmt")
        .arg("yuv420p")
        .arg(trimmed);

    let out = cmd.output().map_err(|_| {
        let _ = std::fs::remove_dir_all(&tmp_dir);
        "Perintah 'ffmpeg' tidak ditemukan di PATH. Pastikan FFmpeg sudah terpasang untuk export MP4 (atau gunakan Export PNG Sequence + Export WAV).".to_string()
    })?;
    let _ = std::fs::remove_dir_all(&tmp_dir);
    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr);
        let tail = stderr.lines().last().unwrap_or("").trim();
        return Err(if tail.is_empty() {
            format!("ffmpeg gagal dengan kode keluar {:?}", out.status.code())
        } else {
            format!("ffmpeg gagal: {tail}")
        });
    }
    Ok(trimmed.to_string())
}
