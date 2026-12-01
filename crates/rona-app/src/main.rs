mod audio_player;
mod components;
mod gpu_preview;
mod state;
mod theme;
mod views;

use components::button::{icon_text_button, ButtonSize};
use components::icons::Icon;
use eframe::egui;
use rona_core::AssetKind;
use rona_forma::FormaWorkspace;
use rona_mcp::RonaMcpServer;
use rona_media::{MediaManager, RealMediaAsset, VideoDecoder};
use rona_reel::{ExportStats, ReelWorkspace, VideoExporter};
use state::{ActiveTool, FormaActions, FormaUiState, MediaItemUi, ReelActions, ReelUiState};
use std::collections::{HashMap, VecDeque};
use std::io::Read;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};
use tracing_subscriber::{layer::SubscriberExt, util::SubscriberInitExt};
use uuid::Uuid;

struct NavItem {
    id: ActiveTool,
    label: &'static str,
    icon: Icon,
}

const NAV_ITEMS: &[NavItem] = &[
    NavItem {
        id: ActiveTool::Launcher,
        label: "Beranda",
        icon: Icon::House,
    },
    NavItem {
        id: ActiveTool::Forma,
        label: "Forma",
        icon: Icon::Layers,
    },
    NavItem {
        id: ActiveTool::Reel,
        label: "Reel",
        icon: Icon::Clapperboard,
    },
    NavItem {
        id: ActiveTool::Spark,
        label: "Spark",
        icon: Icon::Sparkles,
    },
    NavItem {
        id: ActiveTool::Still,
        label: "Still",
        icon: Icon::Scan,
    },
    NavItem {
        id: ActiveTool::Relay,
        label: "Relay",
        icon: Icon::ArrowLeftRight,
    },
];

enum ExportEvent {
    Progress(String, f32),
    Finished(Result<ExportStats, String>),
}

struct ImportedMediaPayload {
    asset: RealMediaAsset,
    thumb: Option<(u32, u32, Vec<u8>)>,
    peaks: Vec<f32>,
}

enum ImportEvent {
    Finished(Vec<Result<ImportedMediaPayload, String>>),
}

const PREVIEW_CACHE_CAP: usize = 240;
const PLAYBACK_STALE_BUCKETS: i64 = 3;

/// Menghitung dimensi preview `(pw, ph, fps)` proporsional terhadap rasio aspek kanvas (sisi terpanjang <= 720px, genap).
fn preview_dims_for_canvas(canvas: Option<&rona_core::CanvasSpec>) -> (u32, u32, u32) {
    let (dw, dh, fps) = canvas
        .map(|c| (c.width.max(2), c.height.max(2), c.fps.clamp(1, 120)))
        .unwrap_or((1080, 1920, 30));
    let longest = dw.max(dh) as f32;
    let scale = (720.0 / longest).min(1.0);
    let pw = (((dw as f32 * scale).round() as u32) & !1).max(2);
    let ph = (((dh as f32 * scale).round() as u32) & !1).max(2);
    (pw, ph, fps)
}

type FrameCacheKey = (PathBuf, i64, u32, u32);
type DecodeReq = (PathBuf, i64, f64, u32, u32);
type DecodeResp = (PathBuf, i64, u32, u32, Option<Arc<Vec<u8>>>);

struct PreviewFrameCache {
    map: HashMap<FrameCacheKey, Arc<Vec<u8>>>,
    order: VecDeque<FrameCacheKey>,
}

impl PreviewFrameCache {
    fn new() -> Self {
        Self {
            map: HashMap::with_capacity(PREVIEW_CACHE_CAP),
            order: VecDeque::with_capacity(PREVIEW_CACHE_CAP),
        }
    }

    fn get(&self, path: &PathBuf, bucket: i64, pw: u32, ph: u32) -> Option<(i64, Arc<Vec<u8>>)> {
        self.map
            .get(&(path.clone(), bucket, pw, ph))
            .map(|b| (bucket, Arc::clone(b)))
    }

    fn get_nearest(
        &self,
        path: &PathBuf,
        bucket: i64,
        pw: u32,
        ph: u32,
    ) -> Option<(i64, Arc<Vec<u8>>)> {
        self.get_nearest_within(path, bucket, pw, ph, PLAYBACK_STALE_BUCKETS)
    }

    fn get_nearest_within(
        &self,
        path: &PathBuf,
        bucket: i64,
        pw: u32,
        ph: u32,
        max_delta: i64,
    ) -> Option<(i64, Arc<Vec<u8>>)> {
        if let Some(hit) = self.get(path, bucket, pw, ph) {
            return Some(hit);
        }
        for delta in 1..=max_delta {
            if let Some(hit) = self.get(path, bucket - delta, pw, ph) {
                return Some(hit);
            }
            if let Some(hit) = self.get(path, bucket + delta, pw, ph) {
                return Some(hit);
            }
        }
        None
    }

    fn insert(&mut self, path: PathBuf, bucket: i64, pw: u32, ph: u32, bytes: Arc<Vec<u8>>) {
        let key = (path, bucket, pw, ph);
        if self.map.contains_key(&key) {
            return;
        }
        if self.order.len() >= PREVIEW_CACHE_CAP {
            if let Some(old) = self.order.pop_front() {
                self.map.remove(&old);
            }
        }
        self.order.push_back(key.clone());
        self.map.insert(key, bytes);
    }

    fn clear(&mut self) {
        self.map.clear();
        self.order.clear();
    }
}

struct PreviewStreamSlot {
    path: PathBuf,
    pw: u32,
    ph: u32,
    fps: u32,
    speed: f64,
    stop: Arc<AtomicBool>,
}

struct PreviewWorker {
    req_queue: Arc<(Mutex<VecDeque<DecodeReq>>, Condvar)>,
    frame_tx: mpsc::Sender<DecodeResp>,
    frame_rx: Receiver<DecodeResp>,
    in_flight: Vec<FrameCacheKey>,
    streams: HashMap<Uuid, PreviewStreamSlot>,
    cache: PreviewFrameCache,
}

impl PreviewWorker {
    fn spawn(ctx: egui::Context) -> Self {
        let req_queue = Arc::new((Mutex::new(VecDeque::<DecodeReq>::new()), Condvar::new()));
        let worker_req = req_queue.clone();
        let (frame_tx, frame_rx) = mpsc::channel();
        let tx = frame_tx.clone();

        std::thread::spawn(move || loop {
            let req = {
                let (lock, cvar) = &*worker_req;
                let mut guard = lock.lock().unwrap();
                while guard.is_empty() {
                    guard = cvar.wait(guard).unwrap();
                }
                guard.pop_front()
            };

            if let Some((path, bucket, src_time, pw, ph)) = req {
                let decoded = VideoDecoder::decode_frame_at(&path, src_time, pw, ph)
                    .ok()
                    .map(Arc::new);
                let ok = decoded.is_some();
                // Selalu kirim sinyal selesai agar in_flight tidak pernah bocor meski decode gagal
                let _ = tx.send((path, bucket, pw, ph, decoded));
                if ok {
                    ctx.request_repaint();
                }
            }
        });

        Self {
            req_queue,
            frame_tx,
            frame_rx,
            in_flight: Vec::new(),
            streams: HashMap::new(),
            cache: PreviewFrameCache::new(),
        }
    }

    /// Mengambil frame dari cache (`exact` atau terdekat) dan menjadwalkan decode async tanpa menimpa klip lain.
    fn request_for_slot(
        &mut self,
        path: &PathBuf,
        src_time: f64,
        fps: u32,
        pw: u32,
        ph: u32,
        allow_nearest: bool,
    ) -> Option<(i64, Arc<Vec<u8>>)> {
        let bucket = (src_time * fps.max(1) as f64).round() as i64;
        if let Some(hit) = self.cache.get(path, bucket, pw, ph) {
            return Some(hit);
        }

        let key = (path.clone(), bucket, pw, ph);
        if !self.in_flight.iter().any(|k| k == &key) {
            if self.in_flight.len() >= 12 {
                self.in_flight.remove(0);
            }
            self.in_flight.push(key);
            let (lock, cvar) = &*self.req_queue;
            let mut q = lock.lock().unwrap();
            if !q
                .iter()
                .any(|(p, b, _, w, h)| p == path && *b == bucket && *w == pw && *h == ph)
            {
                while q.len() >= 6 {
                    q.pop_front();
                }
                q.push_back((path.clone(), bucket, src_time, pw, ph));
                cvar.notify_one();
            }
        }

        if allow_nearest {
            self.cache.get_nearest(path, bucket, pw, ph)
        } else {
            None
        }
    }

    fn sync_streams(
        &mut self,
        ctx: &egui::Context,
        wanted: &[(Uuid, PathBuf, f64, f64)],
        fps: u32,
        pw: u32,
        ph: u32,
    ) {
        self.streams.retain(|cid, slot| {
            let keep = slot.pw == pw
                && slot.ph == ph
                && slot.fps == fps
                && wanted
                    .iter()
                    .any(|(id, p, _, spd)| id == cid && p == &slot.path && (slot.speed - *spd).abs() < 0.005);
            if !keep {
                slot.stop.store(true, Ordering::Relaxed);
            }
            keep
        });
        for (clip_id, path, src_time, speed) in wanted {
            if !self.streams.contains_key(clip_id) {
                self.spawn_stream_slot(
                    ctx.clone(),
                    *clip_id,
                    path.clone(),
                    *src_time,
                    *speed,
                    fps,
                    pw,
                    ph,
                );
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn spawn_stream_slot(
        &mut self,
        ctx: egui::Context,
        clip_id: Uuid,
        path: PathBuf,
        src_time: f64,
        speed: f64,
        fps: u32,
        pw: u32,
        ph: u32,
    ) {
        let stop = Arc::new(AtomicBool::new(false));
        let fps = fps.clamp(1, 120);
        self.streams.insert(
            clip_id,
            PreviewStreamSlot {
                path: path.clone(),
                pw,
                ph,
                fps,
                speed: speed.clamp(0.1, 8.0),
                stop: stop.clone(),
            },
        );

        let tx = self.frame_tx.clone();
        let spd = speed.clamp(0.1, 8.0);

        std::thread::spawn(move || {
            let vf = if (spd - 1.0).abs() > 0.01 {
                format!(
                    "setpts=(PTS-STARTPTS)/{spd:.4},scale={pw}:{ph}:force_original_aspect_ratio=decrease,format=rgba,pad={pw}:{ph}:(ow-iw)/2:(oh-ih)/2:color=0x00000000,fps={fps}"
                )
            } else {
                format!(
                    "scale={pw}:{ph}:force_original_aspect_ratio=decrease,format=rgba,pad={pw}:{ph}:(ow-iw)/2:(oh-ih)/2:color=0x00000000,fps={fps}"
                )
            };
            let mut child: Child = match Command::new("ffmpeg")
                .arg("-probesize")
                .arg("32768")
                .arg("-analyzeduration")
                .arg("0")
                .arg("-fflags")
                .arg("+nobuffer")
                .arg("-ss")
                .arg(format!("{:.3}", src_time.max(0.0)))
                .arg("-i")
                .arg(&path)
                .arg("-vf")
                .arg(&vf)
                .arg("-f")
                .arg("rawvideo")
                .arg("-pix_fmt")
                .arg("rgba")
                .arg("-")
                .stdout(Stdio::piped())
                .stderr(Stdio::null())
                .spawn()
            {
                Ok(c) => c,
                Err(_) => return,
            };

            let Some(mut stdout) = child.stdout.take() else {
                let _ = child.kill();
                let _ = child.wait();
                return;
            };

            let frame_size = (pw as usize) * (ph as usize) * 4;
            let mut frame_idx: i64 = 0;
            let fps_f = fps as f64;
            let start_bucket = (src_time * fps_f).round() as i64;
            let mut stream_t0: Option<Instant> = None;
            while !stop.load(Ordering::Relaxed) {
                let mut buf = vec![0u8; frame_size];
                if stdout.read_exact(&mut buf).is_err() {
                    break;
                }
                let t0 = *stream_t0.get_or_insert_with(Instant::now);
                let target_t = Duration::from_secs_f64((frame_idx - 4).max(0) as f64 / fps_f);
                while !stop.load(Ordering::Relaxed) {
                    let elapsed = t0.elapsed();
                    if elapsed >= target_t {
                        break;
                    }
                    std::thread::sleep((target_t - elapsed).min(Duration::from_millis(8)));
                }
                if stop.load(Ordering::Relaxed) {
                    break;
                }
                let out_bucket = start_bucket + (frame_idx as f64 * spd).round() as i64;
                if tx
                    .send((path.clone(), out_bucket, pw, ph, Some(Arc::new(buf))))
                    .is_err()
                {
                    break;
                }
                frame_idx += 1;
                ctx.request_repaint();
            }

            let _ = child.kill();
            let _ = child.wait();
        });
    }

    fn stop_stream(&mut self) {
        for (_, slot) in self.streams.drain() {
            slot.stop.store(true, Ordering::Relaxed);
        }
    }

    fn clear_all(&mut self) {
        self.stop_stream();
        self.cache.clear();
        self.in_flight.clear();
        let (lock, _) = &*self.req_queue;
        if let Ok(mut q) = lock.lock() {
            q.clear();
        }
        while self.frame_rx.try_recv().is_ok() {}
    }
}

use audio_player::AudioPreviewPlayer;

struct RonaApp {
    active_tool: ActiveTool,
    workspace: ReelWorkspace,
    forma_workspace: FormaWorkspace,
    assets: HashMap<Uuid, RealMediaAsset>,
    reel_ui: ReelUiState,
    forma_ui: FormaUiState,
    preview_texture: Option<egui::TextureHandle>,
    preview_prev_texture: Option<egui::TextureHandle>,
    preview_bg_texture: Option<egui::TextureHandle>,
    preview_tex_key: Option<(PathBuf, i64)>,
    preview_prev_tex_key: Option<(PathBuf, i64)>,
    preview_bg_tex_key: Option<(PathBuf, i64)>,
    preview_rgba: Option<(u32, u32, Arc<Vec<u8>>)>,
    /// Frame video mentah (belum di-mask/filter) + dimensi konten asli untuk `MonitorPreviewFrameProvider` jalur Unified.
    raw_preview_frame: Option<(uuid::Uuid, u32, u32, u32, u32, Arc<Vec<u8>>)>,
    /// Pasangan frame mentah `(clip_a_id, clip_b_id, pw, ph, rgba_a, rgba_b)` untuk transisi jalur Unified.
    raw_transition_pair: Option<(Uuid, Uuid, u32, u32, Arc<Vec<u8>>, Arc<Vec<u8>>)>,
    gpu_preview: Option<Arc<Mutex<gpu_preview::ZeroCopyGpuPreview>>>,
    transition_gpu_rendered: bool,
    preview_worker: PreviewWorker,
    audio_player: AudioPreviewPlayer,
    status_text: String,
    export_status: String,
    is_exporting: bool,
    export_rx: Option<Receiver<ExportEvent>>,
    import_rx: Option<Receiver<ImportEvent>>,
    last_play_tick: Instant,
}

impl RonaApp {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let mut reel_ui = ReelUiState::default();
        reel_ui.elements = rona_files::load_all_elements();
        rona_render::warmup_fonts();

        let gpu_preview = cc
            .wgpu_render_state
            .clone()
            .and_then(gpu_preview::ZeroCopyGpuPreview::new)
            .map(|p| Arc::new(Mutex::new(p)));

        Self {
            active_tool: ActiveTool::Launcher,
            workspace: ReelWorkspace::default(),
            forma_workspace: FormaWorkspace::default(),
            assets: HashMap::new(),
            reel_ui,
            forma_ui: FormaUiState::default(),
            preview_texture: None,
            preview_prev_texture: None,
            preview_bg_texture: None,
            preview_tex_key: None,
            preview_prev_tex_key: None,
            preview_bg_tex_key: None,
            preview_rgba: None,
            raw_preview_frame: None,
            raw_transition_pair: None,
            gpu_preview,
            transition_gpu_rendered: false,
            preview_worker: PreviewWorker::spawn(cc.egui_ctx.clone()),
            audio_player: AudioPreviewPlayer::new(),
            status_text: "Siap".into(),
            export_status: String::new(),
            is_exporting: false,
            export_rx: None,
            import_rx: None,
            last_play_tick: Instant::now(),
        }
    }

    fn upload_preview_slot(
        ctx: &egui::Context,
        slot: &mut Option<egui::TextureHandle>,
        key_slot: &mut Option<(PathBuf, i64)>,
        tex_name: &str,
        key: Option<(PathBuf, i64)>,
        size: [usize; 2],
        raw_bytes: &[u8],
    ) {
        if key.is_some() && *key_slot == key && slot.is_some() {
            return;
        }
        if raw_bytes.len() != size[0] * size[1] * 4 {
            return;
        }
        *key_slot = key;
        let image = egui::ColorImage::from_rgba_unmultiplied(size, raw_bytes);
        match slot {
            Some(tex) => tex.set(image, egui::TextureOptions::LINEAR),
            None => *slot = Some(ctx.load_texture(tex_name, image, egui::TextureOptions::LINEAR)),
        }
    }

    /// Mengembalikan `true` jika monitor saat ini merender via jalur Unified GPU (`gpu_preview`),
    /// sehingga upload tekstur fallback `egui::TextureHandle` tidak perlu dilakukan ganda.
    fn is_unified_preview_active(&self) -> bool {
        self.gpu_preview.is_some() && !self.transition_gpu_rendered
    }

    fn set_preview_rgba(
        &mut self,
        ctx: &egui::Context,
        key: Option<(PathBuf, i64)>,
        size: [usize; 2],
        raw_bytes: &[u8],
    ) {
        Self::upload_preview_slot(
            ctx,
            &mut self.preview_texture,
            &mut self.preview_tex_key,
            "reel_preview",
            key,
            size,
            raw_bytes,
        );
    }

    fn set_preview_prev_rgba(
        &mut self,
        ctx: &egui::Context,
        key: Option<(PathBuf, i64)>,
        size: [usize; 2],
        raw_bytes: &[u8],
    ) {
        Self::upload_preview_slot(
            ctx,
            &mut self.preview_prev_texture,
            &mut self.preview_prev_tex_key,
            "reel_preview_prev",
            key,
            size,
            raw_bytes,
        );
    }

    fn set_preview_bg_rgba(
        &mut self,
        ctx: &egui::Context,
        key: Option<(PathBuf, i64)>,
        size: [usize; 2],
        raw_bytes: &[u8],
    ) {
        Self::upload_preview_slot(
            ctx,
            &mut self.preview_bg_texture,
            &mut self.preview_bg_tex_key,
            "reel_preview_bg",
            key,
            size,
            raw_bytes,
        );
    }

    fn reset_preview_and_audio(&mut self) {
        self.preview_texture = None;
        self.preview_prev_texture = None;
        self.preview_bg_texture = None;
        self.preview_tex_key = None;
        self.preview_prev_tex_key = None;
        self.preview_bg_tex_key = None;
        self.preview_rgba = None;
        self.raw_preview_frame = None;
        self.raw_transition_pair = None;
        if let Some(ref gpu) = self.gpu_preview {
            if let Ok(mut guard) = gpu.lock() {
                guard.clear_slots();
            }
        }
        self.transition_gpu_rendered = false;
        self.preview_worker.clear_all();
        self.audio_player.clear_cache();
    }

    fn repopulate_assets_from_rona(&mut self, ctx: &egui::Context, root: &rona_core::Rona) {
        fn collect_refs(node: &rona_core::Rona, out: &mut Vec<(Option<Uuid>, PathBuf)>) {
            match &node.body {
                rona_core::RonaBody::Video { asset_id, src, .. }
                | rona_core::RonaBody::Image { asset_id, src, .. }
                | rona_core::RonaBody::Audio { asset_id, src, .. } => {
                    let s = src.fallback();
                    if !s.trim().is_empty() {
                        out.push((*asset_id, PathBuf::from(s)));
                    }
                }
                _ => {}
            }
            if let Some(bg) = node.canvas.as_ref().and_then(|c| c.background.as_ref()) {
                match bg {
                    rona_core::CanvasBackground::Image { asset_id, src, .. }
                    | rona_core::CanvasBackground::Video { asset_id, src, .. } => {
                        let s = src.fallback();
                        if !s.trim().is_empty() {
                            out.push((*asset_id, PathBuf::from(s)));
                        }
                    }
                    _ => {}
                }
            }
            for child in &node.children {
                collect_refs(child, out);
            }
        }

        let mut refs = Vec::new();
        collect_refs(root, &mut refs);

        for (aid_opt, path) in refs {
            if let Some(aid) = aid_opt {
                if self.assets.contains_key(&aid) {
                    continue;
                }
            }
            if !path.exists() {
                continue;
            }
            let Ok(mut asset) = MediaManager::import_real_media(&path, None) else {
                continue;
            };
            if let Some(aid) = aid_opt {
                asset.id = aid;
            }
            let asset_id = asset.id;
            if self.assets.contains_key(&asset_id) {
                continue;
            }
            let thumb_tex = if asset.kind != AssetKind::Audio {
                let (tw, th) = fit_thumb_dims(asset.metadata.width, asset.metadata.height, 160);
                VideoDecoder::decode_frame_at(&path, 0.0, tw, th)
                    .ok()
                    .map(|raw_bytes| {
                        let img = egui::ColorImage::from_rgba_unmultiplied(
                            [tw as usize, th as usize],
                            &raw_bytes,
                        );
                        ctx.load_texture(
                            format!("media_thumb_{}", asset_id),
                            img,
                            egui::TextureOptions::LINEAR,
                        )
                    })
            } else {
                None
            };
            let peaks = if asset.kind != AssetKind::Image {
                extract_audio_peaks(&path)
            } else {
                Vec::new()
            };
            let asset_name = asset.name.clone();
            let kind = asset.kind;
            let dur = asset.metadata.duration_seconds.max(0.1);
            let meta = match kind {
                AssetKind::Audio => {
                    format!("Audio · {:.1} dtk", asset.metadata.duration_seconds)
                }
                AssetKind::Image => {
                    format!("Gambar · {}×{}", asset.metadata.width, asset.metadata.height)
                }
                _ => format!(
                    "Video · {:.1} dtk · {}×{}",
                    asset.metadata.duration_seconds, asset.metadata.width, asset.metadata.height
                ),
            };
            self.assets.insert(asset_id, asset);
            if !self.reel_ui.media_items.iter().any(|m| m.id == asset_id) {
                self.reel_ui.media_items.push(MediaItemUi {
                    id: asset_id,
                    title: asset_name,
                    meta,
                    kind,
                    thumbnail: thumb_tex,
                    peaks,
                    duration_secs: dur,
                });
            }
        }
    }

    fn poll_preview(&mut self, ctx: &egui::Context) {
        let mut received_any = false;
        while let Ok((path, bucket, pw, ph, bytes_opt)) = self.preview_worker.frame_rx.try_recv() {
            self.preview_worker
                .in_flight
                .retain(|(p, b, w, h)| !(p == &path && *b == bucket && *w == pw && *h == ph));
            if let Some(bytes) = bytes_opt {
                self.preview_worker
                    .cache
                    .insert(path, bucket, pw, ph, bytes);
                received_any = true;
            }
        }
        // Hindari render ganda per frame saat playback aktif (tick_playback akan merender frame di frame yang sama)
        if received_any && self.active_tool == ActiveTool::Reel && !self.workspace.is_playing {
            let cur_t = self.workspace.current_time;
            self.render_current_frame(ctx, cur_t);
        }
    }

    fn render_current_frame(&mut self, ctx: &egui::Context, time: f64) {
        if self.try_render_transition_pair(ctx, time) {
            return;
        }
        self.transition_gpu_rendered = false;
        self.preview_prev_texture = None;
        self.preview_prev_tex_key = None;
        let (pw, ph, fps) = preview_dims_for_canvas(self.workspace.root.canvas.as_ref());
        if let Some((clip, src_time)) = self.workspace.find_active_video_clip(time) {
            if let Some(asset_id) = rona_reel::clip_asset_id(clip) {
                if let Some(asset) = self.assets.get(&asset_id).cloned() {
                    let req_t = if asset.kind == AssetKind::Image {
                        0.0
                    } else {
                        src_time
                    };
                    let streaming = self.workspace.is_playing
                        && self.preview_worker.streams.contains_key(&clip.id);
                    let bucket = (req_t * fps as f64).round() as i64;
                    let hit = if streaming {
                        self.preview_worker
                            .cache
                            .get_nearest_within(&asset.source_path, bucket, pw, ph, PLAYBACK_STALE_BUCKETS)
                    } else {
                        self.preview_worker
                            .cache
                            .get_nearest_within(&asset.source_path, bucket, pw, ph, 1)
                            .or_else(|| {
                                self.preview_worker
                                    .request_for_slot(&asset.source_path, req_t, fps, pw, ph, true)
                            })
                    };
                    if let Some((hit_b, cached)) = hit {
                        self.apply_cached_frame_to_preview(
                            ctx,
                            &clip.clone(),
                            &asset,
                            time,
                            hit_b,
                            pw,
                            ph,
                            &cached,
                        );
                    }
                }
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn apply_cached_frame_to_preview(
        &mut self,
        ctx: &egui::Context,
        clip: &rona_core::Rona,
        asset: &RealMediaAsset,
        time: f64,
        hit_b: i64,
        src_pw: u32,
        src_ph: u32,
        cached: &Arc<Vec<u8>>,
    ) {
        self.raw_preview_frame = Some((
            asset.id,
            src_pw,
            src_ph,
            asset.metadata.width,
            asset.metadata.height,
            Arc::clone(cached),
        ));

        let (doc_w, doc_h) = self
            .workspace
            .root
            .canvas
            .as_ref()
            .map(|c| (c.width.max(1), c.height.max(1)))
            .unwrap_or((1080, 1920));
        let has_blurred_bg = matches!(
            self.workspace
                .root
                .canvas
                .as_ref()
                .and_then(|c| c.background.as_ref()),
            Some(rona_core::CanvasBackground::BlurredSource { .. })
        );
        let tf = rona_reel::eval_clip_anim(clip, time);
        let has_mask = !clip.style.masks.is_empty();
        let has_blur = tf.blur > 0.5
            || clip.style.filters.iter().any(|f| {
                matches!(f, rona_core::FilterEffect::Blur { radius } if *radius > 0.5)
            });
        let has_filters = !clip.style.filters.is_empty();
        let has_adjust = clip.style.color_adjust().as_ref().is_some_and(|a| !a.is_neutral());
        let has_corner = clip.style.corner_radius.iter().any(|&r| r > 0.01);
        let has_custom_blend = clip.style.blend_mode != rona_core::BlendMode::Normal;
        let clip_fit = match &clip.body {
            rona_core::RonaBody::Video { fit, .. } | rona_core::RonaBody::Image { fit, .. } => *fit,
            _ => rona_core::MediaFit::Contain,
        };
        let has_non_contain_fit = !matches!(clip_fit, rona_core::MediaFit::Contain);

        if self.gpu_preview.is_none()
            && (has_mask
                || has_blur
                || has_filters
                || has_adjust
                || has_corner
                || has_custom_blend
                || has_blurred_bg
                || has_non_contain_fit)
        {
            let mask_sig: Vec<(u8, u8, i32)> = clip
                .style
                .masks
                .iter()
                .map(|m| (m.kind as u8, m.mode as u8, (m.feather * 10.0) as i32))
                .collect();
            let m_children: Vec<_> = clip
                .children
                .iter()
                .filter(|c| c.name.starts_with("__mask_"))
                .map(|c| {
                    let blur_r = c
                        .style
                        .filters
                        .iter()
                        .filter_map(|f| match f {
                            rona_core::FilterEffect::Blur { radius } => Some(*radius),
                            _ => None,
                        })
                        .fold(0.0_f32, f32::max);
                    (
                        c.id,
                        c.name.clone(),
                        (c.placement.x * 10.0) as i32,
                        (c.placement.y * 10.0) as i32,
                        (c.placement.scale_x * 100.0) as i32,
                        (c.placement.scale_y * 100.0) as i32,
                        (c.placement.rotation_deg * 10.0) as i32,
                        (c.style.opacity * 100.0) as i32,
                        (blur_r * 10.0) as i32,
                        if c.anim.is_empty() { 0i64 } else { (time * 60.0).round() as i64 },
                    )
                })
                .collect();
            let blur_i = (tf.blur * 10.0) as i32;
            let filter_sig = serde_json::to_string(&clip.style.filters).unwrap_or_default();
            let adj_sig = serde_json::to_string(&clip.style.color_adjust()).unwrap_or_default();
            let cr_sig = format!("{:?}", clip.style.corner_radius);
            let cache_key = (
                PathBuf::from(format!(
                    "{}|m:{:?}|mc:{:?}|b:{}|f:{}|a:{}|cr:{}|bm:{}|fit:{:?}|{}x{}",
                    asset.source_path.display(),
                    mask_sig,
                    m_children,
                    blur_i,
                    filter_sig,
                    adj_sig,
                    cr_sig,
                    clip.style.blend_mode as u8,
                    clip_fit,
                    doc_w,
                    doc_h
                )),
                hit_b,
            );
            if self.preview_tex_key.as_ref() != Some(&cache_key) || self.preview_texture.is_none() {
                if let Some((pw, ph, rendered)) = render_masked_or_blurred_preview(
                    clip,
                    asset.id,
                    doc_w,
                    doc_h,
                    src_pw,
                    src_ph,
                    asset.metadata.width,
                    asset.metadata.height,
                    time,
                    true,
                    cached,
                ) {
                    let rendered_arc = Arc::new(rendered);
                    self.set_preview_rgba(
                        ctx,
                        Some(cache_key),
                        [pw as usize, ph as usize],
                        &rendered_arc,
                    );
                    self.preview_rgba = Some((pw, ph, rendered_arc));
                } else {
                    self.set_preview_rgba(
                        ctx,
                        Some((asset.source_path.clone(), hit_b)),
                        [src_pw as usize, src_ph as usize],
                        cached,
                    );
                    self.preview_rgba = Some((src_pw, src_ph, Arc::clone(cached)));
                }
            }
        } else if !self.is_unified_preview_active() {
            self.set_preview_rgba(
                ctx,
                Some((asset.source_path.clone(), hit_b)),
                [src_pw as usize, src_ph as usize],
                cached,
            );
            self.preview_rgba = Some((src_pw, src_ph, Arc::clone(cached)));
        }

        if self.gpu_preview.is_none() {
        if let Some(rona_core::CanvasBackground::BlurredSource {
            blur,
            opacity,
            ref tint,
        }) = self
            .workspace
            .root
            .canvas
            .as_ref()
            .and_then(|c| c.background.as_ref())
        {
            let bg_key_str = format!(
                "{}|bg:{}|o:{}|t:{:?}|{}x{}",
                asset.source_path.display(),
                (blur * 10.0) as i32,
                (opacity * 100.0) as i32,
                tint,
                doc_w,
                doc_h
            );
            let bg_key = (PathBuf::from(bg_key_str), hit_b);
            if self.preview_bg_tex_key.as_ref() != Some(&bg_key) || self.preview_bg_texture.is_none() {
                if let Some((bw, bh, bg_rgba)) = render_blurred_bg_preview(
                    asset.id,
                    doc_w,
                    doc_h,
                    src_pw,
                    src_ph,
                    asset.metadata.width,
                    asset.metadata.height,
                    *blur,
                    *opacity,
                    tint.as_deref(),
                    cached,
                ) {
                    self.set_preview_bg_rgba(
                        ctx,
                        Some(bg_key),
                        [bw as usize, bh as usize],
                        &bg_rgba,
                    );
                }
            }
        } else {
            self.preview_bg_texture = None;
            self.preview_bg_tex_key = None;
        }
        } else {
            self.preview_bg_texture = None;
            self.preview_bg_tex_key = None;
        }
    }

    fn try_render_transition_pair(&mut self, ctx: &egui::Context, time: f64) -> bool {
        let Some(tr) = rona_reel::active_transition_info_at(&self.workspace, time) else {
            self.transition_gpu_rendered = false;
            self.raw_transition_pair = None;
            return false;
        };
        let Some(track) = self.workspace.track(1) else {
            self.transition_gpu_rendered = false;
            return false;
        };
        let mut videos: Vec<rona_core::Rona> = track
            .children
            .iter()
            .filter(|c| {
                matches!(
                    c.body,
                    rona_core::RonaBody::Video { .. }
                        | rona_core::RonaBody::Image { .. }
                )
            })
            .cloned()
            .collect();
        videos.sort_by(|a, b| a.timing.start.total_cmp(&b.timing.start));

        let mid = (tr.start + tr.end) * 0.5;
        let clip_a = tr
            .clip_a_id
            .and_then(|id| videos.iter().find(|c| c.id == id))
            .or_else(|| {
                videos.iter().min_by_key(|c| {
                    ((c.timing.start + rona_reel::clip_duration(c) - mid).abs() * 1000.0) as i64
                })
            })
            .cloned();
        let clip_b = tr
            .clip_b_id
            .and_then(|id| videos.iter().find(|c| c.id == id))
            .or_else(|| {
                videos
                    .iter()
                    .min_by_key(|c| ((c.timing.start - mid).abs() * 1000.0) as i64)
            })
            .cloned();

        let (Some(ca), Some(cb)) = (clip_a, clip_b) else {
            self.transition_gpu_rendered = false;
            return false;
        };
        if ca.id == cb.id {
            self.transition_gpu_rendered = false;
            return false;
        }

        let (pw, ph, fps) = preview_dims_for_canvas(self.workspace.root.canvas.as_ref());
        let (doc_w, doc_h) = self
            .workspace
            .root
            .canvas
            .as_ref()
            .map(|c| (c.width.max(1), c.height.max(1)))
            .unwrap_or((1080, 1920));

        let resolve_slot = |clip: &rona_core::Rona| -> Option<(Uuid, RealMediaAsset, f64, bool)> {
            let aid = rona_reel::clip_asset_id(clip)?;
            let asset = self.assets.get(&aid)?.clone();
            let end = clip.timing.start + rona_reel::clip_duration(clip);
            let clamp_t = time.clamp(clip.timing.start, (end - 0.02).max(clip.timing.start));
            let src_t = if asset.kind == AssetKind::Image {
                0.0
            } else {
                rona_reel::clip_source_timestamp(clip, clamp_t)
            };
            let streamable =
                asset.kind == AssetKind::Video && !rona_reel::clip_reversed(clip);
            Some((clip.id, asset, src_t, streamable))
        };

        let slot_a = resolve_slot(&ca);
        let slot_b = resolve_slot(&cb);

        if self.workspace.is_playing {
            let mut wanted = Vec::with_capacity(2);
            if let Some((cid, ref asset, st, true)) = slot_a {
                wanted.push((cid, asset.source_path.clone(), st, rona_reel::clip_speed(&ca)));
            }
            if let Some((cid, ref asset, st, true)) = slot_b {
                wanted.push((cid, asset.source_path.clone(), st, rona_reel::clip_speed(&cb)));
            }
            self.preview_worker.sync_streams(ctx, &wanted, fps, pw, ph);
        }

        let fetch_slot = |worker: &mut PreviewWorker,
                          is_playing: bool,
                          slot: &Option<(Uuid, RealMediaAsset, f64, bool)>|
         -> Option<(i64, Arc<Vec<u8>>)> {
            let (cid, asset, src_t, _) = slot.as_ref()?;
            let bucket = (*src_t * fps as f64).round() as i64;
            let streaming = is_playing && worker.streams.contains_key(cid);
            if streaming {
                worker
                    .cache
                    .get_nearest(&asset.source_path, bucket, pw, ph)
            } else {
                worker.request_for_slot(&asset.source_path, *src_t, fps, pw, ph, true)
            }
        };

        let hit_a = fetch_slot(&mut self.preview_worker, self.workspace.is_playing, &slot_a);
        let hit_b = fetch_slot(&mut self.preview_worker, self.workspace.is_playing, &slot_b);

        let clip_needs_fx = |c: &rona_core::Rona| -> bool {
            !c.style.masks.is_empty()
                || !c.style.filters.is_empty()
                || c.style.color_adjust().as_ref().is_some_and(|a| !a.is_neutral())
                || c.style.corner_radius.iter().any(|&r| r > 0.01)
                || matches!(
                    c.body,
                    rona_core::RonaBody::Video { fit: rona_core::MediaFit::Cover | rona_core::MediaFit::Fill, .. }
                        | rona_core::RonaBody::Image { fit: rona_core::MediaFit::Cover | rona_core::MediaFit::Fill, .. }
                )
        };
        let norm_dir = tr.direction_deg.rem_euclid(360.0);
        let is_angled = (norm_dir - 0.0).abs() > 1.0
            && (norm_dir - 180.0).abs() > 1.0
            && (norm_dir - 360.0).abs() > 1.0;
        let use_gpu_transition = matches!(
            tr.kind,
            rona_core::TransitionKind::Blur
                | rona_core::TransitionKind::CustomWgsl
                | rona_core::TransitionKind::Glitch
        ) || (matches!(
            tr.kind,
            rona_core::TransitionKind::Wipe
                | rona_core::TransitionKind::Slide
                | rona_core::TransitionKind::Push
        ) && is_angled)
            || clip_needs_fx(&ca)
            || clip_needs_fx(&cb);

        if use_gpu_transition || self.gpu_preview.is_some() {
            if let (Some((ba, bytes_a)), Some((bb, bytes_b))) = (&hit_a, &hit_b) {
                let prep_buf = |clip: &rona_core::Rona,
                                slot: &Option<(Uuid, RealMediaAsset, f64, bool)>,
                                raw: &Arc<Vec<u8>>|
                 -> Vec<u8> {
                    if clip_needs_fx(clip) {
                        if let Some((_, asset, _, _)) = slot {
                            if let Some((rw, rh, rendered)) = render_masked_or_blurred_preview(
                                clip,
                                asset.id,
                                doc_w,
                                doc_h,
                                pw,
                                ph,
                                asset.metadata.width,
                                asset.metadata.height,
                                time,
                                true,
                                raw,
                            ) {
                                if rw == pw && rh == ph {
                                    return rendered;
                                }
                                return resize_rgba_nearest(&rendered, rw, rh, pw, ph);
                            }
                        }
                    }
                    (**raw).clone()
                };
                let tr_key = (
                    PathBuf::from(format!(
                        "__gpu_tr|{:?}|{:.3}|{:.1}|{}|{}|{}x{}|{}",
                        tr.kind,
                        (tr.progress * 100.0).round() / 100.0,
                        tr.direction_deg,
                        ba,
                        bb,
                        pw,
                        ph,
                        tr.custom_wgsl.as_deref().unwrap_or("")
                    )),
                    (time * fps as f64).round() as i64,
                );
                if self.gpu_preview.is_some() {
                    let buf_a = Arc::new(prep_buf(&ca, &slot_a, bytes_a));
                    let buf_b = Arc::new(prep_buf(&cb, &slot_b, bytes_b));
                    self.raw_transition_pair = Some((ca.id, cb.id, pw, ph, buf_a, buf_b));
                    self.preview_prev_texture = None;
                    self.preview_prev_tex_key = None;
                    self.transition_gpu_rendered = false;
                    return true;
                }
                if self.preview_tex_key.as_ref() != Some(&tr_key) || self.preview_texture.is_none()
                {
                    let buf_a = prep_buf(&ca, &slot_a, bytes_a);
                    let buf_b = prep_buf(&cb, &slot_b, bytes_b);
                    let blended = rona_render::apply_transition_rgba_with_custom(
                        &buf_a,
                        &buf_b,
                        pw,
                        ph,
                        tr.kind,
                        tr.progress,
                        tr.direction_deg,
                        tr.custom_wgsl.as_deref(),
                    );
                    if blended.len() == (pw as usize) * (ph as usize) * 4 {
                        let blended_arc = Arc::new(blended);
                        self.set_preview_rgba(
                            ctx,
                            Some(tr_key),
                            [pw as usize, ph as usize],
                            &blended_arc,
                        );
                        self.preview_rgba = Some((pw, ph, blended_arc));
                    }
                }
                self.preview_prev_texture = None;
                self.preview_prev_tex_key = None;
                self.transition_gpu_rendered = true;
                return true;
            }
        }

        self.transition_gpu_rendered = false;
        if let (Some((_, asset_a, _, _)), Some((b_hit, bytes))) = (&slot_a, hit_a) {
            self.set_preview_prev_rgba(
                ctx,
                Some((asset_a.source_path.clone(), b_hit)),
                [pw as usize, ph as usize],
                &bytes,
            );
        }
        if let (Some((_, asset_b, _, _)), Some((b_hit, bytes))) = (&slot_b, hit_b) {
            self.set_preview_rgba(
                ctx,
                Some((asset_b.source_path.clone(), b_hit)),
                [pw as usize, ph as usize],
                &bytes,
            );
            self.preview_rgba = Some((pw, ph, bytes));
        }
        true
    }

    fn import_media(&mut self, ctx: &egui::Context) {
        let files = rfd::FileDialog::new()
            .set_title("Pilih Berkas Media (Video, Foto, atau Audio)")
            .add_filter(
                "Semua Media",
                &[
                    "mp4", "mov", "mkv", "webm", "avi", "png", "jpg", "jpeg", "webp", "bmp", "mp3",
                    "wav", "aac", "flac", "ogg",
                ],
            )
            .add_filter("Video", &["mp4", "mov", "mkv", "webm", "avi"])
            .add_filter("Foto & Gambar", &["png", "jpg", "jpeg", "webp", "bmp"])
            .add_filter("Audio", &["mp3", "wav", "aac", "flac", "ogg"])
            .pick_files();

        if let Some(paths) = files {
            if paths.is_empty() {
                return;
            }
            tracing::info!("Mengimpor {} berkas media secara paralel", paths.len());
            self.status_text = format!("Memuat {} media...", paths.len());

            let (tx, rx) = mpsc::channel();
            self.import_rx = Some(rx);
            let ctx_clone = ctx.clone();

            std::thread::spawn(move || {
                let results = std::thread::scope(|s| {
                    let handles: Vec<_> = paths
                        .into_iter()
                        .map(|path| {
                            s.spawn(move || {
                                let asset = MediaManager::import_real_media(&path, None)
                                    .map_err(|e| e.to_string())?;
                                let thumb = if asset.kind != AssetKind::Audio {
                                    let (tw, th) = fit_thumb_dims(
                                        asset.metadata.width,
                                        asset.metadata.height,
                                        160,
                                    );
                                    VideoDecoder::decode_frame_at(&path, 0.0, tw, th)
                                        .ok()
                                        .map(|bytes| (tw, th, bytes))
                                } else {
                                    None
                                };
                                let peaks = if asset.kind != AssetKind::Image {
                                    extract_audio_peaks(&path)
                                } else {
                                    Vec::new()
                                };
                                Ok(ImportedMediaPayload {
                                    asset,
                                    thumb,
                                    peaks,
                                })
                            })
                        })
                        .collect();

                    handles
                        .into_iter()
                        .map(|h| {
                            h.join()
                                .unwrap_or_else(|_| Err("Thread impor panic".to_string()))
                        })
                        .collect::<Vec<_>>()
                });

                let _ = tx.send(ImportEvent::Finished(results));
                ctx_clone.request_repaint();
            });
        }
    }

    fn poll_import(&mut self, ctx: &egui::Context) {
        let mut done = false;
        if let Some(rx) = &self.import_rx {
            if let Ok(ImportEvent::Finished(results)) = rx.try_recv() {
                done = true;
                let mut loaded_count = 0usize;
                let mut last_err = None;

                for res in results {
                    match res {
                        Ok(payload) => {
                            loaded_count += 1;
                            let asset = payload.asset;
                            let asset_id = asset.id;
                            let asset_name = asset.name.clone();
                            let kind = asset.kind;
                            let dur = asset.metadata.duration_seconds.max(0.1);
                            let meta = match kind {
                                AssetKind::Audio => {
                                    format!("Audio · {:.1} dtk", asset.metadata.duration_seconds)
                                }
                                AssetKind::Image => format!(
                                    "Gambar · {}×{}",
                                    asset.metadata.width, asset.metadata.height
                                ),
                                _ => format!(
                                    "Video · {:.1} dtk · {}×{}",
                                    asset.metadata.duration_seconds,
                                    asset.metadata.width,
                                    asset.metadata.height
                                ),
                            };

                            self.assets.insert(asset_id, asset);

                            let thumb_tex = payload.thumb.map(|(tw, th, raw_bytes)| {
                                let img = egui::ColorImage::from_rgba_unmultiplied(
                                    [tw as usize, th as usize],
                                    &raw_bytes,
                                );
                                ctx.load_texture(
                                    format!("media_thumb_{}", asset_id),
                                    img,
                                    egui::TextureOptions::LINEAR,
                                )
                            });

                            self.reel_ui.media_items.push(MediaItemUi {
                                id: asset_id,
                                title: asset_name,
                                meta,
                                kind,
                                thumbnail: thumb_tex,
                                peaks: payload.peaks,
                                duration_secs: dur,
                            });
                            self.reel_ui.selected_media_id = Some(asset_id);
                        }
                        Err(e) => {
                            tracing::error!("Error import media: {}", e);
                            last_err = Some(e);
                        }
                    }
                }

                if loaded_count > 0 {
                    self.status_text = format!("{} media dimuat ke daftar", loaded_count);
                } else if let Some(err) = last_err {
                    self.status_text = format!("Gagal memproses media: {}", err);
                }
            }
        }
        if done {
            self.import_rx = None;
        }
    }

    fn start_export(&mut self, ctx: &egui::Context) {
        if self.is_exporting {
            return;
        }
        let settings = self.reel_ui.export_settings.clone();
        let ext = settings.format.extension();
        let fmt_label = settings.format.label();
        let default_name = {
            let clean: String = self
                .workspace
                .root
                .name
                .chars()
                .map(|c| if c.is_alphanumeric() || c == '-' || c == '_' { c } else { '_' })
                .collect();
            if clean.is_empty() {
                format!("rona_export_reel.{}", ext)
            } else {
                format!("{}.{}", clean, ext)
            }
        };
        let Some(output_path) = rfd::FileDialog::new()
            .set_title(&format!("Simpan Ekspor {}", fmt_label))
            .set_file_name(&default_name)
            .add_filter(fmt_label, &[ext])
            .save_file()
        else {
            self.status_text = "Ekspor dibatalkan".into();
            return;
        };

        self.is_exporting = true;
        self.reel_ui.export_in_progress = true;
        self.reel_ui.export_progress_pct = 0.0;
        let init_msg = format!("Memulai render {}...", fmt_label);
        self.status_text = init_msg.clone();
        self.export_status = init_msg.clone();
        self.reel_ui.export_status = init_msg;

        let ws_snapshot = self.workspace.clone();
        let elements_snapshot = self.reel_ui.elements.clone();
        let path_map: HashMap<Uuid, PathBuf> = self
            .assets
            .iter()
            .map(|(id, asset)| (*id, asset.source_path.clone()))
            .collect();

        let (tx, rx) = mpsc::channel();
        self.export_rx = Some(rx);
        let ctx_clone = ctx.clone();

        std::thread::spawn(move || {
            let tx_prog = tx.clone();
            let ctx_prog = ctx_clone.clone();

            let res = VideoExporter::export_workspace_with_settings(
                &ws_snapshot,
                &path_map,
                &elements_snapshot,
                &settings,
                &output_path,
                move |cur, tot, elapsed| {
                    let frac = (cur as f64 / tot.max(1) as f64).clamp(0.0, 1.0) as f32;
                    let pct = (frac * 100.0).round() as u32;
                    let fps = cur as f64 / elapsed.max(0.001);
                    let msg = format!("{}/{} frame ({}%) • {:.1} fps", cur, tot, pct, fps);
                    let _ = tx_prog.send(ExportEvent::Progress(msg, frac));
                    ctx_prog.request_repaint();
                },
            );

            let _ = tx.send(ExportEvent::Finished(res.map_err(|e| e.to_string())));
            ctx_clone.request_repaint();
        });
    }

    fn poll_export(&mut self) {
        let mut finished = false;
        if let Some(rx) = &self.export_rx {
            while let Ok(ev) = rx.try_recv() {
                match ev {
                    ExportEvent::Progress(msg, frac) => {
                        self.status_text = msg.clone();
                        self.export_status = msg.clone();
                        self.reel_ui.export_status = msg;
                        self.reel_ui.export_progress_pct = frac;
                    }
                    ExportEvent::Finished(res) => {
                        self.is_exporting = false;
                        self.reel_ui.export_in_progress = false;
                        finished = true;
                        match res {
                            Ok(stats) => {
                                let summary = format!(
                                    "Selesai! {} frame ({:.1} fps) via {}",
                                    stats.total_frames, stats.fps, stats.encoder_used
                                );
                                self.status_text = summary.clone();
                                self.export_status = summary.clone();
                                self.reel_ui.export_status = summary;
                                self.reel_ui.export_progress_pct = 1.0;
                            }
                            Err(e) => {
                                let err = format!("Gagal: {}", e);
                                self.status_text = err.clone();
                                self.export_status = err.clone();
                                self.reel_ui.export_status = err;
                            }
                        }
                    }
                }
            }
        }
        if finished {
            self.export_rx = None;
        }
    }

    fn tick_playback(&mut self, ctx: &egui::Context) {
        if !self.workspace.is_playing {
            self.preview_worker.stop_stream();
            self.last_play_tick = Instant::now();
            return;
        }

        let dt = self.last_play_tick.elapsed().as_secs_f64();
        self.last_play_tick = Instant::now();

        let mut cur = self.workspace.current_time + dt;
        let dur = self.workspace.duration();

        if cur >= dur {
            if self.workspace.is_looping {
                cur = 0.0;
                self.preview_worker.stop_stream();
                self.audio_player.stop_all();
            } else {
                cur = dur;
                self.workspace.is_playing = false;
                self.preview_worker.stop_stream();
                self.audio_player.stop_all();
            }
        }
        self.workspace.current_time = cur;

        self.audio_player.sync(
            self.workspace.is_playing,
            cur,
            &self.workspace,
            &self.assets,
        );

        if self.workspace.is_playing {
            if !self.try_render_transition_pair(ctx, cur) {
                self.preview_prev_texture = None;
                self.preview_prev_tex_key = None;
                if let Some((clip, src_time)) = self.workspace.find_active_video_clip(cur) {
                    if let Some(asset_id) = rona_reel::clip_asset_id(clip) {
                        if let Some(asset) = self.assets.get(&asset_id).cloned() {
                            if asset.kind == AssetKind::Video && !rona_reel::clip_reversed(clip) {
                                let spd = rona_reel::clip_speed(clip);
                                let mut wanted = vec![(clip.id, asset.source_path.clone(), src_time, spd)];
                                // Pre-warm stream klip berikutnya saat mendekati transisi/cut
                                if let Some(track) = self.workspace.track(1) {
                                    let cur_end = clip.timing.start + rona_reel::clip_duration(clip);
                                    if cur_end - cur <= 1.0 {
                                        if let Some(next_clip) = track.children.iter().find(|c| {
                                            c.id != clip.id
                                                && matches!(c.body, rona_core::RonaBody::Video { .. })
                                                && c.timing.start >= clip.timing.start
                                                && c.timing.start <= cur_end + 0.5
                                                && !rona_reel::clip_reversed(c)
                                        }) {
                                            if let Some(naid) = rona_reel::clip_asset_id(next_clip) {
                                                if let Some(nasset) = self.assets.get(&naid) {
                                                    if nasset.kind == AssetKind::Video {
                                                        wanted.push((
                                                            next_clip.id,
                                                            nasset.source_path.clone(),
                                                            rona_reel::clip_in_point(next_clip).max(0.0),
                                                            rona_reel::clip_speed(next_clip),
                                                        ));
                                                    }
                                                }
                                            }
                                        }
                                    }
                                }
                                let (pw, ph, fps) =
                                    preview_dims_for_canvas(self.workspace.root.canvas.as_ref());
                                self.preview_worker.sync_streams(ctx, &wanted, fps, pw, ph);
                                let bucket = (src_time * fps as f64).round() as i64;
                                if let Some((b_hit, cached)) = self
                                    .preview_worker
                                    .cache
                                    .get_nearest(&asset.source_path, bucket, pw, ph)
                                {
                                    let clip_owned = clip.clone();
                                    self.apply_cached_frame_to_preview(
                                        ctx,
                                        &clip_owned,
                                        &asset,
                                        cur,
                                        b_hit,
                                        pw,
                                        ph,
                                        &cached,
                                    );
                                }
                            } else {
                                self.preview_worker.stop_stream();
                                let (pw, ph, fps) =
                                    preview_dims_for_canvas(self.workspace.root.canvas.as_ref());
                                let req_t = if asset.kind == AssetKind::Image { 0.0 } else { src_time };
                                if let Some((b_hit, bytes)) = self
                                    .preview_worker
                                    .request_for_slot(&asset.source_path, req_t, fps, pw, ph, true)
                                {
                                    let clip_owned = clip.clone();
                                    self.apply_cached_frame_to_preview(
                                        ctx,
                                        &clip_owned,
                                        &asset,
                                        cur,
                                        b_hit,
                                        pw,
                                        ph,
                                        &bytes,
                                    );
                                }
                            }
                        }
                    }
                } else {
                    self.preview_worker.stop_stream();
                }
            }
        }

        ctx.request_repaint_after(Duration::from_millis(16));
    }

    fn handle_reel_actions(&mut self, ctx: &egui::Context, actions: ReelActions) {
        if actions.go_home {
            self.active_tool = ActiveTool::Launcher;
        }
        if actions.import_media {
            self.import_media(ctx);
        }
        if actions.refresh_elements {
            self.reel_ui.elements = rona_files::load_all_elements();
            self.status_text = format!("{} elemen .rona dimuat", self.reel_ui.elements.len());
        }
        if actions.import_element_rnef {
            if let Some(files) = rfd::FileDialog::new()
                .set_title("Pilih File Elemen Rona (.rona)")
                .add_filter("Rona File", &["rona"])
                .pick_files()
            {
                if let Some(dir) = rona_core::default_elements_dir() {
                    let _ = std::fs::create_dir_all(&dir);
                    for src in files {
                        if let Some(name) = src.file_name() {
                            let _ = std::fs::copy(&src, dir.join(name));
                        }
                    }
                }
                self.reel_ui.elements = rona_files::load_all_elements();
                self.status_text = format!("{} elemen .rona tersedia", self.reel_ui.elements.len());
            }
        }
        if let Some(el_id) = actions.add_element_id {
            if let Some(el) = self
                .reel_ui
                .elements
                .iter()
                .find(|e| e.manifest.id == el_id)
            {
                let dur = el.manifest.duration.unwrap_or(3.0).max(0.5);
                let mut clip =
                    rona_reel::new_element_clip(el.manifest.name.clone(), el_id, dur);
                clip.timing.start = self.workspace.current_time;
                clip.style.opacity = el.root.style.opacity.clamp(0.0, 1.0);
                let clip_id = clip.id;
                if let Some(track) = self.workspace.track_mut(0) {
                    track.children.push(clip);
                    self.workspace.recalculate_duration();
                    self.workspace.selected_track = 0;
                    self.workspace.selected_clip_id = Some(clip_id);
                    self.status_text =
                        format!("Elemen '{}' ditambahkan ke timeline", el.manifest.name);
                }
            }
        }
        if let Some(asset_id) = actions.remove_media_asset_id {
            self.reel_ui.media_items.retain(|m| m.id != asset_id);
            self.assets.remove(&asset_id);
            if self.reel_ui.selected_media_id == Some(asset_id) {
                self.reel_ui.selected_media_id = None;
            }
            self.status_text = "Media dihapus dari daftar".into();
        }
        if let Some(asset_id) = actions.add_clip_asset_id {
            if let Some(asset) = self.assets.get(&asset_id) {
                let dur = asset.metadata.duration_seconds.max(3.0);
                let (track_idx, clip) = if asset.kind == AssetKind::Audio {
                    (
                        2,
                        rona_reel::new_audio_clip(asset.name.clone(), Some(asset_id), dur),
                    )
                } else {
                    (
                        1,
                        rona_reel::new_video_clip(asset.name.clone(), Some(asset_id), dur),
                    )
                };
                let clip_id = clip.id;
                self.workspace.add_clip(track_idx, clip);
                self.workspace.selected_clip_id = Some(clip_id);
                self.status_text = format!("Klip '{}' ditambahkan ke timeline", asset.name);
                let t = self.workspace.current_time;
                self.render_current_frame(ctx, t);
            }
        }
        if actions.split_clip {
            let cur_time = self.workspace.current_time;
            let track_idx = self.workspace.selected_track;
            let target = self
                .workspace
                .track(track_idx)
                .and_then(|t| {
                    t.children
                        .iter()
                        .find(|c| rona_reel::clip_contains_time(c, cur_time))
                        .cloned()
                })
                .or_else(|| {
                    self.workspace
                        .find_active_video_clip(cur_time)
                        .map(|(c, _)| c.clone())
                });
            if let Some(clip) = target {
                let t_idx = if self
                    .workspace
                    .track(track_idx)
                    .is_some_and(|t| t.children.iter().any(|c| c.id == clip.id))
                {
                    track_idx
                } else {
                    1
                };
                match self.workspace.split_clip(t_idx, clip.id, cur_time) {
                    Ok((_l, r)) => {
                        self.workspace.selected_track = t_idx;
                        self.workspace.selected_clip_id = Some(r);
                        self.status_text =
                            format!("Klip dipisah menjadi 2 bagian pada {:.2}s", cur_time);
                    }
                    Err(e) => {
                        self.status_text = format!("Tidak dapat membagi klip: {}", e);
                    }
                }
            } else {
                self.status_text = "Arahkan scrubber ke dalam klip untuk membaginya".into();
            }
            self.render_current_frame(ctx, cur_time);
        }
        if actions.duplicate_clip {
            let cur_time = self.workspace.current_time;
            let target = self
                .workspace
                .selected_clip_id
                .and_then(|id| {
                    let ti = self
                        .workspace
                        .find_clip(id)
                        .map(|(t, _)| t)
                        .unwrap_or(self.workspace.selected_track);
                    Some((ti, id))
                })
                .or_else(|| {
                    self.workspace
                        .find_active_video_clip(cur_time)
                        .map(|(c, _)| (1usize, c.id))
                });
            if let Some((track_idx, clip_id)) = target {
                if let Some(new_id) = self.workspace.duplicate_clip(track_idx, clip_id) {
                    self.workspace.selected_track = track_idx;
                    self.workspace.selected_clip_id = Some(new_id);
                    self.status_text = "Klip berhasil digandakan".into();
                }
            } else {
                self.status_text = "Pilih klip yang ingin digandakan".into();
            }
        }
        if actions.remove_clip {
            let cur_time = self.workspace.current_time;
            let target = self
                .workspace
                .selected_clip_id
                .and_then(|id| {
                    let ti = self
                        .workspace
                        .find_clip(id)
                        .map(|(t, _)| t)
                        .unwrap_or(self.workspace.selected_track);
                    Some((ti, id))
                })
                .or_else(|| {
                    self.workspace
                        .find_active_video_clip(cur_time)
                        .map(|(c, _)| (1usize, c.id))
                });
            if let Some((track_idx, clip_id)) = target {
                let was_active_at_time = self
                    .workspace
                    .find_clip(clip_id)
                    .is_some_and(|(_, c)| rona_reel::clip_contains_time(c, cur_time));
                if self.workspace.delete_clip(track_idx, clip_id) {
                    self.workspace.selected_clip_id = None;
                    if was_active_at_time
                        || self
                            .workspace
                            .track(1)
                            .is_none_or(|t| t.children.is_empty())
                        || self.workspace.find_active_video_clip(cur_time).is_none()
                    {
                        self.preview_texture = None;
                        self.preview_prev_texture = None;
                        self.preview_bg_texture = None;
                        self.preview_tex_key = None;
                        self.preview_prev_tex_key = None;
                        self.preview_bg_tex_key = None;
                        self.preview_rgba = None;
                        self.transition_gpu_rendered = false;
                        self.preview_worker.stop_stream();
                        self.audio_player.stop_all();
                    }
                    self.render_current_frame(ctx, cur_time);
                    self.status_text = "Klip dihapus dari timeline".into();
                }
            } else {
                self.status_text = "Tidak ada klip terpilih untuk dihapus".into();
            }
        }
        if let Some((t_idx, clip_id, new_start)) = actions.move_clip {
            self.workspace.move_clip(t_idx, clip_id, new_start);
            let cur_time = self.workspace.current_time;
            self.render_current_frame(ctx, cur_time);
        }
        if let Some((clip_id, target_idx)) = actions.reorder_video_clip {
            self.workspace.reorder_video_clip(clip_id, target_idx);
            let cur_time = self.workspace.current_time;
            self.render_current_frame(ctx, cur_time);
        }
        if let Some((t_idx, clip_id, new_start, new_dur, new_in)) = actions.trim_clip {
            self.workspace
                .trim_clip(t_idx, clip_id, new_start, new_dur, new_in);
            let cur_time = self.workspace.current_time;
            self.render_current_frame(ctx, cur_time);
        }
        if actions.toggle_play {
            let next = !self.workspace.is_playing;
            self.workspace.is_playing = next;
            if next && self.workspace.current_time >= self.workspace.duration() {
                self.workspace.current_time = 0.0;
            }
            if !next {
                self.audio_player.stop_all();
                self.preview_worker.stop_stream();
            } else {
                let cur_t = self.workspace.current_time;
                self.render_current_frame(ctx, cur_t);
            }
            self.last_play_tick = Instant::now();
            self.status_text = if next {
                "Memutar timeline...".into()
            } else {
                "Pemutaran dijeda".into()
            };
        }
        if actions.skip_start {
            self.audio_player.stop_all();
            self.preview_worker.stop_stream();
            self.workspace.current_time = 0.0;
            self.render_current_frame(ctx, 0.0);
        }
        if actions.skip_end {
            self.audio_player.stop_all();
            self.preview_worker.stop_stream();
            let dur = self.workspace.duration();
            self.workspace.current_time = dur;
            self.render_current_frame(ctx, dur);
        }
        if actions.toggle_loop {
            self.workspace.is_looping = !self.workspace.is_looping;
        }
        if let Some(t) = actions.seek_to {
            self.audio_player.stop_all();
            self.preview_worker.stop_stream();
            let bounded = t.clamp(0.0, self.workspace.duration());
            self.workspace.current_time = bounded;
            self.render_current_frame(ctx, bounded);
        }
        if let Some((track_idx, _clip_idx, clip_id)) = actions.select_clip {
            self.workspace.selected_track = track_idx;
            self.workspace.selected_clip_id = Some(clip_id);
        }
        if actions.deselect_clip {
            self.workspace.selected_clip_id = None;
        }
        if let Some((track_idx, clip_id, scale, pos_x, pos_y)) = actions.transform_clip {
            let cur_t = self.workspace.current_time;
            if let Some(track) = self.workspace.track_mut(track_idx) {
                if let Some(clip) = track.children.iter_mut().find(|c| c.id == clip_id) {
                    let old_tf = rona_reel::eval_clip_anim(clip, cur_t);
                    let s = scale.clamp(0.1, 5.0);
                    let sx = if clip.placement.scale_x < 0.0 { -s } else { s };
                    let sy = if clip.placement.scale_y < 0.0 { -s } else { s };
                    let dx = (pos_x - old_tf.x).abs() > 1e-3;
                    let dy = (pos_y - old_tf.y).abs() > 1e-3;
                    let dsx = (sx - old_tf.scale_x).abs() > 1e-4;
                    let dsy = (sy - old_tf.scale_y).abs() > 1e-4;
                    if dsx {
                        clip.placement.scale_x = sx;
                    }
                    if dsy {
                        clip.placement.scale_y = sy;
                    }
                    if dx {
                        clip.placement.x = pos_x;
                    }
                    if dy {
                        clip.placement.y = pos_y;
                    }
                    let dur = rona_reel::clip_duration(clip);
                    let local_t = (cur_t - clip.timing.start).clamp(0.0, dur);
                    if dx && rona_reel::has_prop_keyframes(clip, &rona_core::AnimProp::X) {
                        rona_reel::upsert_prop_keyframe(clip, local_t, rona_core::AnimProp::X, pos_x);
                    }
                    if dy && rona_reel::has_prop_keyframes(clip, &rona_core::AnimProp::Y) {
                        rona_reel::upsert_prop_keyframe(clip, local_t, rona_core::AnimProp::Y, pos_y);
                    }
                    if dsx && rona_reel::has_prop_keyframes(clip, &rona_core::AnimProp::ScaleX) {
                        rona_reel::upsert_prop_keyframe(clip, local_t, rona_core::AnimProp::ScaleX, sx);
                    }
                    if dsy && rona_reel::has_prop_keyframes(clip, &rona_core::AnimProp::ScaleY) {
                        rona_reel::upsert_prop_keyframe(clip, local_t, rona_core::AnimProp::ScaleY, sy);
                    }
                }
            }
        }
        if let Some((track_idx, clip_id, scale, pos_x, pos_y, opacity, volume, speed)) =
            actions.update_clip_props
        {
            let cur_t = self.workspace.current_time;
            if let Some(track) = self.workspace.track_mut(track_idx) {
                if let Some(clip) = track.children.iter_mut().find(|c| c.id == clip_id) {
                    let s = scale.clamp(0.1, 5.0);
                    let sx = if clip.placement.scale_x < 0.0 { -s } else { s };
                    let sy = if clip.placement.scale_y < 0.0 { -s } else { s };
                    let op = opacity.clamp(0.0, 1.0);
                    clip.placement.scale_x = sx;
                    clip.placement.scale_y = sy;
                    clip.placement.x = pos_x;
                    clip.placement.y = pos_y;
                    clip.style.opacity = op;
                    rona_reel::set_clip_volume(clip, volume.clamp(0.0, 2.0));
                    rona_reel::set_clip_speed(clip, speed.clamp(0.25, 4.0));
                    let dur = rona_reel::clip_duration(clip);
                    let local_t = (cur_t - clip.timing.start).clamp(0.0, dur);
                    if rona_reel::has_prop_keyframes(clip, &rona_core::AnimProp::X) {
                        rona_reel::upsert_prop_keyframe(clip, local_t, rona_core::AnimProp::X, pos_x);
                    }
                    if rona_reel::has_prop_keyframes(clip, &rona_core::AnimProp::Y) {
                        rona_reel::upsert_prop_keyframe(clip, local_t, rona_core::AnimProp::Y, pos_y);
                    }
                    if rona_reel::has_prop_keyframes(clip, &rona_core::AnimProp::ScaleX) {
                        rona_reel::upsert_prop_keyframe(clip, local_t, rona_core::AnimProp::ScaleX, sx);
                    }
                    if rona_reel::has_prop_keyframes(clip, &rona_core::AnimProp::ScaleY) {
                        rona_reel::upsert_prop_keyframe(clip, local_t, rona_core::AnimProp::ScaleY, sy);
                    }
                    if rona_reel::has_prop_keyframes(clip, &rona_core::AnimProp::Opacity) {
                        rona_reel::upsert_prop_keyframe(clip, local_t, rona_core::AnimProp::Opacity, op);
                    }
                }
            }
        }
        if let Some((track_idx, clip_id, key, val)) = actions.set_clip_input {
            let cur_t = self.workspace.current_time;
            if let Some(track) = self.workspace.track_mut(track_idx) {
                if let Some(clip) = track.children.iter_mut().find(|c| c.id == clip_id) {
                    if key == "color" && !clip.anim.keyframes.is_empty() {
                        if let Some(hex) = val.as_str() {
                            let dur = rona_reel::clip_duration(clip);
                            let local_t = (cur_t - clip.timing.start).clamp(0.0, dur);
                            rona_reel::upsert_clip_color_keyframe(clip, local_t, hex);
                        }
                    }
                    rona_reel::set_clip_input_value(clip, &key, val);
                }
            }
            self.render_current_frame(ctx, cur_t);
        }
        if let Some((track_idx, clip_id, kf_idx, new_t)) = actions.move_keyframe {
            let mut seek_target = None;
            if let Some(track) = self.workspace.track_mut(track_idx) {
                if let Some(clip) = track.children.iter_mut().find(|c| c.id == clip_id) {
                    let dur = rona_reel::clip_duration(clip);
                    if let Some(kf) = clip.anim.keyframes.get_mut(kf_idx) {
                        let clamped = new_t.clamp(0.0, dur);
                        kf.time = clamped;
                        seek_target = Some(clip.timing.start + clamped);
                    }
                    clip.anim.keyframes.sort_by(|a, b| a.time.total_cmp(&b.time));
                }
            }
            if let Some(st) = seek_target {
                self.workspace.current_time = st;
                self.render_current_frame(ctx, st);
            }
        }
        if let Some((track_idx, clip_id, muted, reversed)) = actions.toggle_clip_flags {
            if let Some(track) = self.workspace.track_mut(track_idx) {
                if let Some(clip) = track.children.iter_mut().find(|c| c.id == clip_id) {
                    rona_reel::set_clip_muted(clip, muted);
                    rona_reel::set_clip_reversed(clip, reversed);
                }
            }
            let cur_t = self.workspace.current_time;
            self.render_current_frame(ctx, cur_t);
        }
        if let Some((track_idx, clip_id, rot_deg)) = actions.set_clip_rotation {
            let cur_t = self.workspace.current_time;
            if let Some(track) = self.workspace.track_mut(track_idx) {
                if let Some(clip) = track.children.iter_mut().find(|c| c.id == clip_id) {
                    clip.placement.rotation_deg = rot_deg;
                    if rona_reel::has_prop_keyframes(clip, &rona_core::AnimProp::RotationDeg) {
                        let dur = rona_reel::clip_duration(clip);
                        let local_t = (cur_t - clip.timing.start).clamp(0.0, dur);
                        rona_reel::upsert_prop_keyframe(
                            clip,
                            local_t,
                            rona_core::AnimProp::RotationDeg,
                            rot_deg,
                        );
                    }
                }
            }
        }
        if let Some((track_idx, clip_id, kf_time, easing)) = actions.set_keyframe_easing {
            if let Some(track) = self.workspace.track_mut(track_idx) {
                if let Some(clip) = track.children.iter_mut().find(|c| c.id == clip_id) {
                    rona_reel::set_keyframe_easing(clip, kf_time, easing);
                }
            }
        }
        if let Some((track_idx, clip_id, prop, val)) = actions.toggle_prop_keyframe {
            let cur_t = self.workspace.current_time;
            if let Some(track) = self.workspace.track_mut(track_idx) {
                if let Some(clip) = track.children.iter_mut().find(|c| c.id == clip_id) {
                    let local_t = (cur_t - clip.timing.start).max(0.0);
                    let is_scale_x = prop == rona_core::AnimProp::ScaleX;
                    let tf_now = rona_reel::eval_clip_anim(clip, cur_t);
                    rona_reel::toggle_clip_prop_keyframe(clip, local_t, prop, val);
                    if is_scale_x {
                        rona_reel::toggle_clip_prop_keyframe(
                            clip,
                            local_t,
                            rona_core::AnimProp::ScaleY,
                            tf_now.scale_y,
                        );
                    }
                }
            }
            self.render_current_frame(ctx, cur_t);
        }
        if let Some((track_idx, clip_id, placement)) = actions.set_clip_placement {
            let cur_t = self.workspace.current_time;
            if let Some(track) = self.workspace.track_mut(track_idx) {
                if let Some(clip) = track.children.iter_mut().find(|c| c.id == clip_id) {
                    let old_tf = rona_reel::eval_clip_anim(clip, cur_t);
                    let dx = (placement.x - old_tf.x).abs() > 1e-3;
                    let dy = (placement.y - old_tf.y).abs() > 1e-3;
                    let dsx = (placement.scale_x - old_tf.scale_x).abs() > 1e-4;
                    let dsy = (placement.scale_y - old_tf.scale_y).abs() > 1e-4;
                    let drot = (placement.rotation_deg - old_tf.rotation_deg).abs() > 1e-3;
                    let dskx = (placement.skew_x - old_tf.skew_x).abs() > 1e-3;
                    let dsky = (placement.skew_y - old_tf.skew_y).abs() > 1e-3;
                    let dax = (placement.anchor_x - old_tf.anchor_x).abs() > 1e-4;
                    let day = (placement.anchor_y - old_tf.anchor_y).abs() > 1e-4;

                    if dx { clip.placement.x = placement.x; }
                    if dy { clip.placement.y = placement.y; }
                    if dsx { clip.placement.scale_x = placement.scale_x; }
                    if dsy { clip.placement.scale_y = placement.scale_y; }
                    if drot { clip.placement.rotation_deg = placement.rotation_deg; }
                    if dskx { clip.placement.skew_x = placement.skew_x; }
                    if dsky { clip.placement.skew_y = placement.skew_y; }
                    if dax { clip.placement.anchor_x = placement.anchor_x; }
                    if day { clip.placement.anchor_y = placement.anchor_y; }

                    let dur = rona_reel::clip_duration(clip);
                    let local_t = (cur_t - clip.timing.start).clamp(0.0, dur);
                    if dx && rona_reel::has_prop_keyframes(clip, &rona_core::AnimProp::X) {
                        rona_reel::upsert_prop_keyframe(clip, local_t, rona_core::AnimProp::X, placement.x);
                    }
                    if dy && rona_reel::has_prop_keyframes(clip, &rona_core::AnimProp::Y) {
                        rona_reel::upsert_prop_keyframe(clip, local_t, rona_core::AnimProp::Y, placement.y);
                    }
                    if dsx && rona_reel::has_prop_keyframes(clip, &rona_core::AnimProp::ScaleX) {
                        rona_reel::upsert_prop_keyframe(clip, local_t, rona_core::AnimProp::ScaleX, placement.scale_x);
                    }
                    if dsy && rona_reel::has_prop_keyframes(clip, &rona_core::AnimProp::ScaleY) {
                        rona_reel::upsert_prop_keyframe(clip, local_t, rona_core::AnimProp::ScaleY, placement.scale_y);
                    }
                    if drot && rona_reel::has_prop_keyframes(clip, &rona_core::AnimProp::RotationDeg) {
                        rona_reel::upsert_prop_keyframe(clip, local_t, rona_core::AnimProp::RotationDeg, placement.rotation_deg);
                    }
                    if dskx && rona_reel::has_prop_keyframes(clip, &rona_core::AnimProp::SkewX) {
                        rona_reel::upsert_prop_keyframe(clip, local_t, rona_core::AnimProp::SkewX, placement.skew_x);
                    }
                    if dsky && rona_reel::has_prop_keyframes(clip, &rona_core::AnimProp::SkewY) {
                        rona_reel::upsert_prop_keyframe(clip, local_t, rona_core::AnimProp::SkewY, placement.skew_y);
                    }
                    if dax && rona_reel::has_prop_keyframes(clip, &rona_core::AnimProp::AnchorX) {
                        rona_reel::upsert_prop_keyframe(clip, local_t, rona_core::AnimProp::AnchorX, placement.anchor_x);
                    }
                    if day && rona_reel::has_prop_keyframes(clip, &rona_core::AnimProp::AnchorY) {
                        rona_reel::upsert_prop_keyframe(clip, local_t, rona_core::AnimProp::AnchorY, placement.anchor_y);
                    }
                }
            }
            self.render_current_frame(ctx, cur_t);
        }
        if let Some((track_idx, clip_id, opacity, blend_mode, corner_radius, crop)) =
            actions.set_clip_style_props
        {
            let cur_t = self.workspace.current_time;
            if let Some(track) = self.workspace.track_mut(track_idx) {
                if let Some(clip) = track.children.iter_mut().find(|c| c.id == clip_id) {
                    clip.style.opacity = opacity.clamp(0.0, 1.0);
                    clip.style.blend_mode = blend_mode;
                    clip.style.corner_radius = corner_radius;
                    clip.style.crop = crop;
                    if rona_reel::has_prop_keyframes(clip, &rona_core::AnimProp::Opacity) {
                        let dur = rona_reel::clip_duration(clip);
                        let local_t = (cur_t - clip.timing.start).clamp(0.0, dur);
                        rona_reel::upsert_prop_keyframe(
                            clip,
                            local_t,
                            rona_core::AnimProp::Opacity,
                            clip.style.opacity,
                        );
                    }
                }
            }
            self.render_current_frame(ctx, cur_t);
        }
        if let Some((track_idx, clip_id, blur_radius)) = actions.set_clip_blur {
            let cur_t = self.workspace.current_time;
            if let Some(track) = self.workspace.track_mut(track_idx) {
                if let Some(clip) = track.children.iter_mut().find(|c| c.id == clip_id) {
                    clip.style
                        .filters
                        .retain(|f| !matches!(f, rona_core::FilterEffect::Blur { .. }));
                    if blur_radius > 0.05 {
                        clip.style
                            .filters
                            .push(rona_core::FilterEffect::Blur { radius: blur_radius });
                    }
                    if rona_reel::has_prop_keyframes(clip, &rona_core::AnimProp::Blur) {
                        let dur = rona_reel::clip_duration(clip);
                        let local_t = (cur_t - clip.timing.start).clamp(0.0, dur);
                        rona_reel::upsert_prop_keyframe(
                            clip,
                            local_t,
                            rona_core::AnimProp::Blur,
                            blur_radius,
                        );
                    }
                }
            }
            self.render_current_frame(ctx, cur_t);
        }
        if let Some((track_idx, clip_id, shape)) = actions.add_clip_mask {
            let cur_t = self.workspace.current_time;
            let (cw, ch) = self
                .workspace
                .root
                .canvas
                .as_ref()
                .map(|c| (c.width as f32, c.height as f32))
                .unwrap_or((1080.0, 1920.0));
            if let Some(track) = self.workspace.track_mut(track_idx) {
                if let Some(clip) = track.children.iter_mut().find(|c| c.id == clip_id) {
                    if shape != crate::state::MaskShapeKind::None {
                        let (mask_name, body) = build_mask_shape_body(shape, cw, ch);
                        let mask_node = rona_core::Rona::new(
                            rona_core::RonaKind::Element,
                            mask_name,
                            body,
                        )
                        .with_timing(rona_core::RonaTiming {
                            start: 0.0,
                            duration: clip.timing.duration,
                            ..Default::default()
                        });
                        let mask_id = mask_node.id;
                        clip.children.push(mask_node);
                        clip.style.masks.push(rona_core::MaskSpec {
                            mask_node_id: Some(mask_id),
                            kind: rona_core::MaskKind::Alpha,
                            mode: rona_core::MaskCombineMode::Add,
                            feather: 0.0,
                        });
                        self.reel_ui.selected_mask_id = Some(mask_id);
                        self.reel_ui.mask_gizmo_active = true;
                        self.reel_ui.monitor_gizmo_active = false;
                    }
                }
            }
            self.render_current_frame(ctx, cur_t);
        }
        if let Some((track_idx, clip_id, mask_id)) = actions.remove_clip_mask {
            let cur_t = self.workspace.current_time;
            if let Some(track) = self.workspace.track_mut(track_idx) {
                if let Some(clip) = track.children.iter_mut().find(|c| c.id == clip_id) {
                    clip.children.retain(|c| c.id != mask_id);
                    clip.style
                        .masks
                        .retain(|m| m.mask_node_id != Some(mask_id));
                    if self.reel_ui.selected_mask_id == Some(mask_id) {
                        self.reel_ui.selected_mask_id = clip
                            .children
                            .iter()
                            .find(|c| c.name.starts_with("__mask_"))
                            .map(|c| c.id);
                    }
                }
            }
            self.render_current_frame(ctx, cur_t);
        }
        if let Some(mp) = actions.set_clip_mask {
            let cur_t = self.workspace.current_time;
            let (cw, ch) = self
                .workspace
                .root
                .canvas
                .as_ref()
                .map(|c| (c.width as f32, c.height as f32))
                .unwrap_or((1080.0, 1920.0));
            if let Some(track) = self.workspace.track_mut(mp.track_idx) {
                if let Some(clip) = track.children.iter_mut().find(|c| c.id == mp.clip_id) {
                    let target_id = mp.mask_id.or_else(|| {
                        clip.children
                            .iter()
                            .find(|c| c.name.starts_with("__mask_"))
                            .map(|c| c.id)
                    });

                    if mp.shape == crate::state::MaskShapeKind::None {
                        if let Some(tid) = target_id {
                            clip.children.retain(|c| c.id != tid);
                            clip.style.masks.retain(|m| m.mask_node_id != Some(tid));
                        } else {
                            clip.children.retain(|c| !c.name.starts_with("__mask_"));
                            clip.style.masks.clear();
                        }
                    } else {
                        let (mask_name, body) = build_mask_shape_body(mp.shape, cw, ch);
                        let sx = (mp.width_pct / 100.0).clamp(0.05, 4.0);
                        let sy = (mp.height_pct / 100.0).clamp(0.05, 4.0);
                        let kind = mp.kind;
                        let set_mask_blur = |style: &mut rona_core::RonaStyle, feather: f32| {
                            style
                                .filters
                                .retain(|f| !matches!(f, rona_core::FilterEffect::Blur { .. }));
                            let r = feather.max(0.0);
                            if r > 0.01 {
                                style
                                    .filters
                                    .push(rona_core::FilterEffect::Blur { radius: r });
                            }
                        };
                        let resolved_id = if let Some(tid) = target_id {
                            let clip_dur = rona_reel::clip_duration(clip);
                            let local_t = (cur_t - clip.timing.start).clamp(0.0, clip_dur);
                            if let Some(node) = clip.children.iter_mut().find(|c| c.id == tid) {
                                node.name = mask_name.to_string();
                                node.body = body;
                                node.placement.x = mp.x;
                                node.placement.y = mp.y;
                                node.placement.scale_x = sx;
                                node.placement.scale_y = sy;
                                node.placement.rotation_deg = mp.rotation_deg;
                                let op_clamped = mp.opacity.clamp(0.0, 1.0);
                                node.style.opacity = op_clamped;
                                set_mask_blur(&mut node.style, mp.feather);
                                let mask_kf_pairs = [
                                    (rona_core::AnimProp::X, mp.x),
                                    (rona_core::AnimProp::Y, mp.y),
                                    (rona_core::AnimProp::ScaleX, sx),
                                    (rona_core::AnimProp::ScaleY, sy),
                                    (rona_core::AnimProp::RotationDeg, mp.rotation_deg),
                                    (rona_core::AnimProp::Blur, mp.feather.max(0.0)),
                                    (rona_core::AnimProp::Opacity, op_clamped),
                                ];
                                for (prop, val) in mask_kf_pairs {
                                    if rona_reel::has_prop_keyframes(node, &prop) {
                                        rona_reel::upsert_prop_keyframe(node, local_t, prop, val);
                                    }
                                }
                                tid
                            } else {
                                let mut node = rona_core::Rona::new(
                                    rona_core::RonaKind::Element,
                                    mask_name,
                                    body,
                                );
                                node.id = tid;
                                node.placement.x = mp.x;
                                node.placement.y = mp.y;
                                node.placement.scale_x = sx;
                                node.placement.scale_y = sy;
                                node.placement.rotation_deg = mp.rotation_deg;
                                node.style.opacity = mp.opacity.clamp(0.0, 1.0);
                                set_mask_blur(&mut node.style, mp.feather);
                                node.timing.duration = clip.timing.duration;
                                clip.children.push(node);
                                tid
                            }
                        } else {
                            let mut mask_style = rona_core::RonaStyle {
                                opacity: mp.opacity.clamp(0.0, 1.0),
                                ..Default::default()
                            };
                            set_mask_blur(&mut mask_style, mp.feather);
                            let mask_node = rona_core::Rona::new(
                                rona_core::RonaKind::Element,
                                mask_name,
                                body,
                            )
                            .with_placement(rona_core::RonaPlacement {
                                x: mp.x,
                                y: mp.y,
                                scale_x: sx,
                                scale_y: sy,
                                rotation_deg: mp.rotation_deg,
                                ..Default::default()
                            })
                            .with_style(mask_style)
                            .with_timing(rona_core::RonaTiming {
                                start: 0.0,
                                duration: clip.timing.duration,
                                ..Default::default()
                            });
                            let id = mask_node.id;
                            clip.children.push(mask_node);
                            id
                        };

                        if let Some(spec) = clip
                            .style
                            .masks
                            .iter_mut()
                            .find(|m| m.mask_node_id == Some(resolved_id))
                        {
                            spec.kind = kind;
                            spec.mode = mp.mode;
                            spec.feather = 0.0;
                        } else {
                            clip.style.masks.push(rona_core::MaskSpec {
                                mask_node_id: Some(resolved_id),
                                kind,
                                mode: mp.mode,
                                feather: 0.0,
                            });
                        }
                        self.reel_ui.selected_mask_id = Some(resolved_id);
                    }
                }
            }
            self.render_current_frame(ctx, cur_t);
        }
        if let Some((track_idx, clip_id, mask_id, prop, val)) = actions.toggle_mask_prop_keyframe {
            let cur_t = self.workspace.current_time;
            if let Some(track) = self.workspace.track_mut(track_idx) {
                if let Some(clip) = track.children.iter_mut().find(|c| c.id == clip_id) {
                    let dur = rona_reel::clip_duration(clip);
                    let local_t = (cur_t - clip.timing.start).clamp(0.0, dur);
                    if let Some(mask_node) = clip.children.iter_mut().find(|c| c.id == mask_id) {
                        rona_reel::toggle_clip_prop_keyframe(mask_node, local_t, prop, val);
                    }
                }
            }
            self.render_current_frame(ctx, cur_t);
        }
        if let Some((track_idx, clip_id, adjust)) = actions.set_clip_color_adjust {
            if let Some(track) = self.workspace.track_mut(track_idx) {
                if let Some(clip) = track.children.iter_mut().find(|c| c.id == clip_id) {
                    clip.style.set_color_adjust(if adjust.is_neutral() {
                        None
                    } else {
                        Some(adjust)
                    });
                }
            }
            let cur_t = self.workspace.current_time;
            self.render_current_frame(ctx, cur_t);
        }
        if let Some((track_idx, clip_id, fx_list)) = actions.set_clip_fx_filters {
            if let Some(track) = self.workspace.track_mut(track_idx) {
                if let Some(clip) = track.children.iter_mut().find(|c| c.id == clip_id) {
                    // Pertahankan Blur (Tab Dasar) & ChromaKey, ganti filter FX GPU kreatif
                    clip.style.filters.retain(|f| {
                        matches!(
                            f,
                            rona_core::FilterEffect::Blur { .. }
                                | rona_core::FilterEffect::ChromaKey { .. }
                        )
                    });
                    clip.style.filters.extend(fx_list);
                }
            }
            let cur_t = self.workspace.current_time;
            self.render_current_frame(ctx, cur_t);
        }
        if let Some((track_idx, clip_id, ck_opt)) = actions.set_clip_chroma_key {
            if let Some(track) = self.workspace.track_mut(track_idx) {
                if let Some(clip) = track.children.iter_mut().find(|c| c.id == clip_id) {
                    clip.style
                        .filters
                        .retain(|f| !matches!(f, rona_core::FilterEffect::ChromaKey { .. }));
                    if let Some((color, similarity, smoothness, spill)) = ck_opt {
                        clip.style.filters.push(rona_core::FilterEffect::ChromaKey {
                            color,
                            similarity,
                            smoothness,
                            spill,
                        });
                    }
                }
            }
            let cur_t = self.workspace.current_time;
            self.render_current_frame(ctx, cur_t);
        }
        if let Some((track_idx, clip_id, enabled)) = actions.set_clip_drop_shadow {
            if let Some(track) = self.workspace.track_mut(track_idx) {
                if let Some(clip) = track.children.iter_mut().find(|c| c.id == clip_id) {
                    clip.style.drop_shadows.clear();
                    if enabled {
                        clip.style.drop_shadows.push(rona_core::DropShadow::default());
                    }
                }
            }
        }
        if let Some((track_idx, clip_id, drop_sh, inner_sh, stroke_sp)) =
            actions.set_clip_shadows_stroke
        {
            if let Some(track) = self.workspace.track_mut(track_idx) {
                if let Some(clip) = track.children.iter_mut().find(|c| c.id == clip_id) {
                    clip.style.drop_shadows = drop_sh.into_iter().collect();
                    clip.style.inner_shadows = inner_sh.into_iter().collect();
                    clip.style.strokes = stroke_sp.into_iter().collect();
                }
            }
            let cur_t = self.workspace.current_time;
            self.render_current_frame(ctx, cur_t);
        }
        if let Some(bg) = actions.set_canvas_background {
            let mut canvas = self.workspace.root.canvas.clone().unwrap_or_default();
            canvas.background = bg;
            self.workspace.root.canvas = Some(canvas);
            let cur_t = self.workspace.current_time;
            self.render_current_frame(ctx, cur_t);
        }
        if let Some((track_idx, clip_id, name, visible, locked, solo, fit_opt, loop_opt)) =
            actions.set_clip_meta
        {
            if let Some(track) = self.workspace.track_mut(track_idx) {
                if let Some(clip) = track.children.iter_mut().find(|c| c.id == clip_id) {
                    clip.name = name;
                    clip.timing.visible = visible;
                    clip.timing.locked = locked;
                    clip.timing.solo = solo;
                    match &mut clip.body {
                        rona_core::RonaBody::Video {
                            fit, loop_media, ..
                        } => {
                            if let Some(f) = fit_opt {
                                *fit = f;
                            }
                            if let Some(lm) = loop_opt {
                                *loop_media = lm;
                            }
                        }
                        rona_core::RonaBody::Image { fit, .. } => {
                            if let Some(f) = fit_opt {
                                *fit = f;
                            }
                        }
                        _ => {}
                    }
                }
            }
            let cur_t = self.workspace.current_time;
            self.render_current_frame(ctx, cur_t);
        }
        if let Some((track_idx, clip_id, in_preset, out_preset, loop_preset)) =
            actions.set_clip_motion
        {
            if let Some(track) = self.workspace.track_mut(track_idx) {
                if let Some(clip) = track.children.iter_mut().find(|c| c.id == clip_id) {
                    clip.anim.in_presets = in_preset.into_iter().collect();
                    clip.anim.out_presets = out_preset.into_iter().collect();
                    clip.anim.loop_presets = loop_preset.into_iter().collect();
                }
            }
            let cur_t = self.workspace.current_time;
            self.render_current_frame(ctx, cur_t);
        }
        if let Some((clip_a_id, clip_b_id, cut_time, existing_tr_id)) =
            actions.open_transition_boundary
        {
            self.workspace.current_time = cut_time;
            self.reel_ui.transition_boundary = Some((clip_a_id, clip_b_id, cut_time));
            self.reel_ui.active_section = crate::state::DockSection::Transition;
            self.reel_ui.tool_panel_open = true;
            if let Some(tid) = existing_tr_id {
                self.workspace.selected_track = 1;
                self.workspace.selected_clip_id = Some(tid);
            }
            self.render_current_frame(ctx, cut_time);
        }
        if let Some((raw_input, start_sec, dur_sec, max_words, cap_style, replace_existing)) =
            actions.generate_subtitles
        {
            let words = rona_reel::parse_input_to_words(&raw_input, start_sec, dur_sec);
            let added = rona_reel::apply_caption_clips(
                &mut self.workspace,
                &words,
                &cap_style,
                max_words,
                replace_existing,
            );
            if added > 0 {
                let cur_t = self.workspace.current_time;
                self.render_current_frame(ctx, cur_t);
            }
        }
        if let Some((max_words, cap_style, replace_existing)) = actions.import_srt_file {
            if let Some(path) = rfd::FileDialog::new()
                .add_filter("Subtitle (SRT / VTT / ASS)", &["srt", "vtt", "ass", "ssa"])
                .pick_file()
            {
                if let Ok(raw) = std::fs::read_to_string(&path) {
                    let words = rona_reel::parse_subtitle_to_words(&raw);
                    let added = rona_reel::apply_caption_clips(
                        &mut self.workspace,
                        &words,
                        &cap_style,
                        max_words,
                        replace_existing,
                    );
                    if added > 0 {
                        let cur_t = self.workspace.current_time;
                        self.render_current_frame(ctx, cur_t);
                    }
                }
            }
        }
        if actions.export_srt_file {
            let srt_text = rona_reel::export_captions_to_srt(&self.workspace);
            if !srt_text.is_empty() {
                if let Some(path) = rfd::FileDialog::new()
                    .add_filter("SubRip Subtitle", &["srt"])
                    .set_file_name("subtitle.srt")
                    .save_file()
                {
                    let _ = std::fs::write(&path, srt_text);
                }
            }
        }
        if let Some(cap_style) = actions.restyle_all_subtitles {
            let updated = rona_reel::restyle_caption_clips(&mut self.workspace, &cap_style);
            if updated > 0 {
                let cur_t = self.workspace.current_time;
                self.render_current_frame(ctx, cur_t);
            }
        }
        if let Some((track_idx, clip_id, kind, dur, dir_deg, easing, custom_wgsl)) =
            actions.update_transition_clip
        {
            let dur = dur.clamp(0.1, 5.0);
            if let Some(track) = self.workspace.track_mut(track_idx) {
                if let Some(clip) = track.children.iter_mut().find(|c| c.id == clip_id) {
                    let old_dur = clip.timing.duration.unwrap_or(dur);
                    let mid = clip.timing.start + old_dur * 0.5;
                    clip.timing.start = (mid - dur * 0.5).max(0.0);
                    clip.timing.duration = Some(dur);
                    if let rona_core::RonaBody::Transition {
                        kind: k,
                        duration: d,
                        direction_deg: dd,
                        easing: e,
                        custom_wgsl: cw,
                        ..
                    } = &mut clip.body
                    {
                        *k = kind;
                        *d = dur;
                        *dd = dir_deg;
                        *e = easing;
                        *cw = custom_wgsl;
                    }
                }
            }
            let cur_t = self.workspace.current_time;
            self.render_current_frame(ctx, cur_t);
        }
        if let Some((name, kind, dur, dir_deg, easing)) = actions.add_transition_clip {
            let cur_t = self.workspace.current_time;
            let boundary = self.reel_ui.transition_boundary.or_else(|| {
                let track = self.workspace.track(1)?;
                let mut vids: Vec<&rona_core::Rona> = track
                    .children
                    .iter()
                    .filter(|c| {
                        matches!(
                            c.body,
                            rona_core::RonaBody::Video { .. }
                                | rona_core::RonaBody::Image { .. }
                        )
                    })
                    .collect();
                vids.sort_by(|a, b| a.timing.start.total_cmp(&b.timing.start));
                vids.windows(2)
                    .map(|w| {
                        let cut = w[0].timing.start + rona_reel::clip_duration(w[0]);
                        (w[0].id, w[1].id, cut)
                    })
                    .min_by_key(|(_, _, cut)| ((*cut - cur_t).abs() * 1000.0) as i64)
            });

            if let Some((clip_a_id, clip_b_id, cut_time)) = boundary {
                if let Some(cid) = rona_reel::set_boundary_transition(
                    &mut self.workspace,
                    clip_a_id,
                    clip_b_id,
                    cut_time,
                    name.clone(),
                    kind,
                    dur,
                    dir_deg,
                    easing,
                ) {
                    self.workspace.recalculate_duration();
                    self.workspace.selected_track = 1;
                    self.workspace.selected_clip_id = Some(cid);
                    self.workspace.current_time = cut_time;
                    self.reel_ui.transition_boundary = Some((clip_a_id, clip_b_id, cut_time));
                    self.render_current_frame(ctx, cut_time);
                    self.status_text =
                        format!("Transisi '{}' dipasang di batas {:.2}s", name, cut_time);
                }
            } else {
                self.status_text =
                    "Tambahkan minimal 2 klip Video/Gambar untuk memasang transisi antar klip"
                        .into();
            }
        }
        if let Some((track_idx, clip_id, fade_in, fade_out, pan)) = actions.set_audio_fade_pan {
            if let Some(track) = self.workspace.track_mut(track_idx) {
                if let Some(clip) = track.children.iter_mut().find(|c| c.id == clip_id) {
                    rona_reel::set_audio_fade_and_pan(clip, fade_in, fade_out, pan);
                }
            }
        }
        if let Some((title, width, height, fps, bg_hex)) = actions.update_document_settings {
            self.workspace.root.name = title;
            let prev_bg = self
                .workspace
                .root
                .canvas
                .as_ref()
                .and_then(|c| c.background.clone());
            let new_bg = match (&prev_bg, bg_hex) {
                (Some(existing), Some(ref hex))
                    if !matches!(
                        existing,
                        rona_core::CanvasBackground::Paint(rona_core::Paint::Solid(_))
                    ) && existing_bg_primary_hex(existing) == Some(hex.as_str()) =>
                {
                    prev_bg
                }
                (Some(existing), None)
                    if !matches!(
                        existing,
                        rona_core::CanvasBackground::Paint(rona_core::Paint::Solid(_))
                    ) =>
                {
                    prev_bg
                }
                (_, Some(hex)) => Some(rona_core::CanvasBackground::solid(hex)),
                (_, None) => None,
            };
            self.workspace.root.canvas = Some(rona_core::CanvasSpec {
                width,
                height,
                fps,
                background: new_bg,
            });
            self.preview_tex_key = None;
            self.preview_bg_tex_key = None;
            let cur_t = self.workspace.current_time;
            self.render_current_frame(ctx, cur_t);
        }
        if actions.save_project_rnf {
            let default_dir = rona_core::default_rona_dir();
            let _ = std::fs::create_dir_all(&default_dir);
            if let Some(path) = rfd::FileDialog::new()
                .set_title("Simpan Proyek Rona (.rona)")
                .set_directory(&default_dir)
                .set_file_name(format!("{}.rona", self.workspace.root.name))
                .add_filter("Rona Project", &["rona"])
                .save_file()
            {
                match self.workspace.save_rona(&path) {
                    Ok(()) => {
                        self.status_text = format!(
                            "Proyek disimpan ke {:?}",
                            path.file_name().unwrap_or_default()
                        )
                    }
                    Err(e) => self.status_text = format!("Gagal menyimpan .rona: {e}"),
                }
            }
        }
        if let Some(path) = actions.open_project_rnf {
            match ReelWorkspace::load_rona(&path) {
                Ok(ws) => {
                    self.reset_preview_and_audio();
                    self.workspace = ws;
                    let root_clone = self.workspace.root.clone();
                    self.repopulate_assets_from_rona(ctx, &root_clone);
                    let cur_t = self.workspace.current_time;
                    self.render_current_frame(ctx, cur_t);
                    self.status_text = format!("Proyek '{}' dibuka", self.workspace.root.name);
                }
                Err(e) => self.status_text = format!("Gagal membuka .rona: {e}"),
            }
        }
        if actions.new_project {
            self.reset_preview_and_audio();
            self.workspace = ReelWorkspace::default();
            self.status_text = "Proyek Rona baru dibuat".into();
        }
        if let Some(pkg) = actions.add_text_preset {
            let (cw, ch) = self
                .workspace
                .root
                .canvas
                .as_ref()
                .map(|c| (c.width as f32, c.height as f32))
                .unwrap_or((1080.0, 1920.0));
            let dur = pkg.root.timing.duration.unwrap_or(3.0).max(0.5);
            let mut clip = rona_reel::new_text_clip(pkg.manifest.name.clone(), pkg.root.body.clone(), dur);
            clip.timing.start = self.workspace.current_time;
            let mut pl = pkg.root.placement.clone();
            if pl.x_ratio.is_some() || pl.y_ratio.is_some() {
                let (rx, ry) = pl.resolve_offset_in(cw, ch);
                if pl.x_ratio.is_some() {
                    pl.x += rx;
                    pl.x_ratio = None;
                }
                if pl.y_ratio.is_some() {
                    pl.y += ry;
                    pl.y_ratio = None;
                }
            }
            clip.placement = pl;
            clip.style = pkg.root.style.clone();
            clip.anim = pkg.root.anim.clone();
            let cid = clip.id;
            if let Some(track) = self.workspace.track_mut(0) {
                track.children.push(clip);
                self.workspace.recalculate_duration();
                self.workspace.selected_track = 0;
                self.workspace.selected_clip_id = Some(cid);
                self.status_text = format!("Template teks '{}' ditambahkan", pkg.manifest.name);
            }
            let cur_t = self.workspace.current_time;
            self.render_current_frame(ctx, cur_t);
        }
        if let Some((track_idx, clip_id, pkg)) = actions.apply_text_template {
            let (cw, ch) = self
                .workspace
                .root
                .canvas
                .as_ref()
                .map(|c| (c.width as f32, c.height as f32))
                .unwrap_or((1080.0, 1920.0));
            let cur_t = self.workspace.current_time;
            if let Some(track) = self.workspace.track_mut(track_idx) {
                if let Some(clip) = track.children.iter_mut().find(|c| c.id == clip_id) {
                    if let rona_core::RonaBody::Text(tpl_doc) = &pkg.root.body {
                        let cur_text = match &clip.body {
                            rona_core::RonaBody::Text(doc) => doc.plain_text(),
                            _ => clip.name.clone(),
                        };
                        let mut new_doc = tpl_doc.clone();
                        new_doc.spans = vec![rona_core::TextSpan::plain(&cur_text)];
                        clip.body = rona_core::RonaBody::Text(new_doc);
                    }
                    clip.style.drop_shadows = pkg.root.style.drop_shadows.clone();
                    clip.anim.in_presets = pkg.root.anim.in_presets.clone();
                    clip.anim.out_presets = pkg.root.anim.out_presets.clone();
                    clip.anim.loop_presets = pkg.root.anim.loop_presets.clone();
                    if pkg.root.placement != rona_core::RonaPlacement::default() {
                        let mut pl = pkg.root.placement.clone();
                        if pl.x_ratio.is_some() || pl.y_ratio.is_some() {
                            let (rx, ry) = pl.resolve_offset_in(cw, ch);
                            if pl.x_ratio.is_some() {
                                pl.x += rx;
                                pl.x_ratio = None;
                            }
                            if pl.y_ratio.is_some() {
                                pl.y += ry;
                                pl.y_ratio = None;
                            }
                        }
                        clip.placement = pl;
                    }
                }
            }
            self.render_current_frame(ctx, cur_t);
        }
        if let Some((track_idx, clip_id, text, body)) = actions.update_text_clip {
            let cur_t = self.workspace.current_time;
            if let Some(track) = self.workspace.track_mut(track_idx) {
                if let Some(clip) = track.children.iter_mut().find(|c| c.id == clip_id) {
                    let first_line: String = text
                        .lines()
                        .next()
                        .unwrap_or("Teks")
                        .chars()
                        .take(24)
                        .collect();
                    clip.name = if first_line.is_empty() {
                        "Teks".to_string()
                    } else {
                        first_line
                    };
                    if !clip.anim.keyframes.is_empty() {
                        if let rona_core::RonaBody::Text(ref doc) = body {
                            let target_hex = doc
                                .spans
                                .first()
                                .and_then(|s| s.fill.as_ref().map(|f| f.fallback().primary_hex()))
                                .unwrap_or_else(|| doc.fill.primary_hex());
                            let cur_hex = rona_reel::eval_clip_color(clip, cur_t)
                                .map(|[r, g, b]| format!("#{:02x}{:02x}{:02x}", r, g, b));
                            if cur_hex.as_deref() != Some(target_hex) {
                                let dur = rona_reel::clip_duration(clip);
                                let local_t = (cur_t - clip.timing.start).clamp(0.0, dur);
                                rona_reel::upsert_clip_color_keyframe(clip, local_t, target_hex);
                            }
                        }
                    }
                    clip.body = body;
                }
            }
        }
        if actions.toggle_keyframe {
            if let Some(sel_id) = self.workspace.selected_clip_id {
                let cur_t = self.workspace.current_time;
                if let Some(track) = self.workspace.track_mut(self.workspace.selected_track) {
                    if let Some(clip) = track.children.iter_mut().find(|c| c.id == sel_id) {
                        if rona_reel::clip_contains_time(clip, cur_t) {
                            let dur = rona_reel::clip_duration(clip);
                            let local_t = (cur_t - clip.timing.start).clamp(0.0, dur);
                            if !rona_reel::remove_clip_keyframe_near(clip, local_t) {
                                let (s, px, py, op) = rona_reel::eval_clip_transform(clip, cur_t);
                                rona_reel::upsert_clip_keyframe(clip, local_t, s, px, py, op);
                            }
                        }
                    }
                }
            }
        }
        if actions.export_video {
            self.start_export(ctx);
        }
    }

    fn handle_forma_actions(&mut self, ctx: &egui::Context, actions: FormaActions) {
        if actions.go_home {
            self.active_tool = ActiveTool::Launcher;
        }
        if actions.undo && self.forma_workspace.undo() {
            self.status_text = "Perubahan Forma diurungkan".into();
        }
        if actions.redo && self.forma_workspace.redo() {
            self.status_text = "Perubahan Forma diulangi".into();
        }
        if actions.new_project {
            self.forma_workspace = FormaWorkspace::default();
            self.status_text = "Proyek Forma baru dibuat".into();
        }
        if let Some(tpl_id) = actions.apply_template {
            if self.forma_workspace.apply_template(&tpl_id) {
                self.status_text = "Template Forma diterapkan".into();
            }
        }
        if let Some(pal_id) = actions.apply_palette {
            if self.forma_workspace.apply_palette(pal_id) {
                self.status_text = "Palet warna diterapkan".into();
            }
        }
        if actions.import_media {
            self.import_media(ctx);
        }
        if let Some((name, w, h, hex, rad)) = actions.add_rect {
            self.forma_workspace.push_undo();
            self.forma_workspace
                .add_layer(rona_forma::new_rect_layer(name, w, h, hex, rad));
        }
        if let Some((name, diam, hex)) = actions.add_circle {
            self.forma_workspace.push_undo();
            self.forma_workspace
                .add_layer(rona_forma::new_circle_layer(name, diam, hex));
        }
        if let Some((name, sides, diam, hex)) = actions.add_polygon {
            self.forma_workspace.push_undo();
            self.forma_workspace
                .add_layer(rona_forma::new_polygon_layer(name, sides, diam, hex));
        }
        if let Some((name, text, size, hex, weight)) = actions.add_text {
            self.forma_workspace.push_undo();
            self.forma_workspace
                .add_layer(rona_forma::new_text_layer(name, text, size, hex, weight));
        }
        if let Some(asset_id) = actions.add_image {
            if let Some(asset) = self.assets.get(&asset_id) {
                self.forma_workspace.push_undo();
                let w = (asset.metadata.width as f32).clamp(120.0, 640.0);
                let aspect =
                    asset.metadata.height.max(1) as f32 / asset.metadata.width.max(1) as f32;
                self.forma_workspace.add_layer(rona_forma::new_image_layer(
                    asset.name.clone(),
                    asset_id,
                    w,
                    w * aspect,
                ));
            }
        }
        if let Some(el_id) = actions.add_element {
            if let Some(el) = self
                .reel_ui
                .elements
                .iter()
                .find(|e| e.manifest.id == el_id)
            {
                self.forma_workspace.push_undo();
                self.forma_workspace
                    .add_layer(rona_forma::new_element_layer(
                        el.manifest.name.clone(),
                        el_id,
                        320.0,
                    ));
            }
        }
        if let Some(lid) = actions.select_layer {
            self.forma_workspace.selected_layer_id = Some(lid);
        }
        if actions.deselect_layer {
            self.forma_workspace.selected_layer_id = None;
        }
        if let Some((lid, x, y)) = actions.move_layer_pos {
            let changed = self
                .forma_workspace
                .active_page()
                .and_then(|p| p.children.iter().find(|l| l.id == lid))
                .is_some_and(|l| (l.placement.x - x).abs() > 1e-4 || (l.placement.y - y).abs() > 1e-4);
            if changed {
                self.forma_workspace.push_undo();
                if let Some(page) = self.forma_workspace.active_page_mut() {
                    if let Some(layer) = page.children.iter_mut().find(|l| l.id == lid) {
                        layer.placement.x = x;
                        layer.placement.y = y;
                    }
                }
            }
        }
        if let Some((lid, sx, sy)) = actions.resize_layer {
            let changed = self
                .forma_workspace
                .active_page()
                .and_then(|p| p.children.iter().find(|l| l.id == lid))
                .is_some_and(|l| {
                    (l.placement.scale_x - sx).abs() > 1e-4
                        || (l.placement.scale_y - sy).abs() > 1e-4
                });
            if changed {
                self.forma_workspace.push_undo();
                if let Some(page) = self.forma_workspace.active_page_mut() {
                    if let Some(layer) = page.children.iter_mut().find(|l| l.id == lid) {
                        layer.placement.scale_x = sx;
                        layer.placement.scale_y = sy;
                    }
                }
            }
        }
        if let Some(lid) = actions.duplicate_layer {
            self.forma_workspace.push_undo();
            self.forma_workspace.duplicate_layer(lid);
        }
        if let Some(lid) = actions.delete_layer {
            self.forma_workspace.push_undo();
            self.forma_workspace.delete_layer(lid);
        }
        if let Some((lid, delta)) = actions.reorder_layer {
            self.forma_workspace.push_undo();
            self.forma_workspace.move_layer_order(lid, delta);
        }
        if let Some(lid) = actions.toggle_layer_visible {
            self.forma_workspace.push_undo();
            self.forma_workspace.toggle_layer_visible(lid);
        }
        if let Some((lid, fill_hex, opacity, rot, corner_rad, stroke_opt)) =
            actions.update_layer_style
        {
            self.forma_workspace.push_undo();
            if let Some(page) = self.forma_workspace.active_page_mut() {
                if let Some(layer) = page.children.iter_mut().find(|l| l.id == lid) {
                    if let Some(hex) = fill_hex {
                        rona_forma::set_layer_fill_hex(layer, &hex);
                    }
                    if let Some(op) = opacity {
                        layer.style.opacity = op.clamp(0.0, 1.0);
                    }
                    if let Some(r) = rot {
                        layer.placement.rotation_deg = r;
                    }
                    if let Some(rad) = corner_rad {
                        if let rona_core::RonaBody::Rect {
                            ref mut corner_radius,
                            ..
                        } = layer.body
                        {
                            *corner_radius = [rad; 4];
                        }
                    }
                    if let Some(st) = stroke_opt {
                        let spec = st.map(|(hex, w)| rona_core::StrokeSpec {
                            paint: rona_core::Paint::Solid(hex),
                            width: w,
                            ..Default::default()
                        });
                        rona_forma::set_layer_stroke(layer, spec);
                    }
                }
            }
        }
        if let Some((lid, txt, ff, fsize, fw, italic, align)) = actions.update_text_layer {
            self.forma_workspace.push_undo();
            if let Some(page) = self.forma_workspace.active_page_mut() {
                if let Some(layer) = page.children.iter_mut().find(|l| l.id == lid) {
                    if let rona_core::RonaBody::Text(ref mut doc) = layer.body {
                        doc.set_plain_text(txt);
                        doc.font_family = ff.clone();
                        doc.font_size = fsize;
                        doc.font_weight = fw;
                        doc.italic = italic;
                        doc.align = align;
                    }
                }
            }
            if !self
                .forma_workspace
                .root
                .fonts
                .iter()
                .any(|f| f.family == ff)
            {
                self.forma_workspace.root.fonts.push(rona_core::FontSpec {
                    family: ff,
                    rel_path: String::new(),
                    weight: fw,
                    italic,
                });
            }
        }
        if let Some((key, val)) = actions.set_forma_input {
            self.forma_workspace.set_input_value(key, val);
        }
        if let Some((w, h, bg)) = actions.set_page_spec {
            self.forma_workspace.push_undo();
            self.forma_workspace.set_page_spec(w, h, bg);
        }
        if let Some(idx) = actions.select_page {
            if idx < self.forma_workspace.pages().len() {
                self.forma_workspace.active_page_idx = idx;
                self.forma_workspace.selected_layer_id = None;
            }
        }
        if actions.add_page {
            self.forma_workspace.push_undo();
            let n = self.forma_workspace.pages().len() + 1;
            let (w, h, bg) = self
                .forma_workspace
                .active_page()
                .map(|p| {
                    let (w, h, b) = rona_forma::page_spec(p);
                    (w, h, b.to_string())
                })
                .unwrap_or((1080, 1080, "#18181c".to_string()));
            self.forma_workspace
                .add_page(format!("Halaman #{}", n), w, h, bg);
        }
        if actions.duplicate_page {
            self.forma_workspace.push_undo();
            self.forma_workspace.duplicate_active_page();
        }
        if let Some(idx) = actions.delete_page {
            self.forma_workspace.push_undo();
            self.forma_workspace.delete_page(idx);
        }
        if actions.save_rnf {
            if let Some(path) = rfd::FileDialog::new()
                .set_file_name(format!("{}.rona", self.forma_workspace.root.name))
                .add_filter("Rona File", &["rona"])
                .save_file()
            {
                match self.forma_workspace.save_rona(&path) {
                    Ok(()) => {
                        self.status_text = format!(
                            "Forma disimpan ke {:?}",
                            path.file_name().unwrap_or_default()
                        )
                    }
                    Err(e) => self.status_text = format!("Gagal menyimpan .rona: {e}"),
                }
            }
        }
        if actions.open_rnf {
            if let Some(path) = rfd::FileDialog::new()
                .add_filter("Rona File", &["rona"])
                .pick_file()
            {
                match FormaWorkspace::load_rona(&path) {
                    Ok(ws) => {
                        self.forma_workspace = ws;
                        let root_clone = self.forma_workspace.root.clone();
                        self.repopulate_assets_from_rona(ctx, &root_clone);
                        self.status_text = "Proyek Forma dibuka".into();
                    }
                    Err(e) => self.status_text = format!("Gagal membuka .rona: {e}"),
                }
            }
        }
        if actions.export_png {
            if let Some(path) = rfd::FileDialog::new()
                .set_file_name("forma_banner.png")
                .add_filter("PNG Image", &["png"])
                .save_file()
            {
                let path_map: HashMap<Uuid, PathBuf> = self
                    .assets
                    .iter()
                    .map(|(id, asset)| (*id, asset.source_path.clone()))
                    .collect();
                match rona_forma::export_active_page_png(
                    &self.forma_workspace,
                    &path_map,
                    &self.reel_ui.elements,
                    &path,
                ) {
                    Ok((w, h)) => {
                        self.status_text = format!("PNG {}×{} berhasil diekspor", w, h);
                    }
                    Err(e) => {
                        self.status_text = format!("Gagal ekspor PNG: {e}");
                    }
                }
            }
        }
    }

    fn show_desktop_sidebar(&mut self, ui: &mut egui::Ui) {
        let resp = egui::Panel::left("main_sidebar")
            .exact_size(232.0)
            .resizable(false)
            .show_separator_line(false)
            .frame(
                egui::Frame::NONE
                    .fill(theme::SIDEBAR)
                    .inner_margin(egui::Margin::symmetric(16, 22)),
            )
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    let (badge_rect, _) =
                        ui.allocate_exact_size(egui::vec2(26.0, 26.0), egui::Sense::hover());
                    ui.painter().rect_filled(
                        badge_rect,
                        egui::CornerRadius::same(theme::RADIUS_MD),
                        theme::PRIMARY,
                    );
                    ui.painter().text(
                        badge_rect.center(),
                        egui::Align2::CENTER_CENTER,
                        "R",
                        egui::FontId::proportional(14.0),
                        theme::PRIMARY_FOREGROUND,
                    );
                    ui.add_space(4.0);
                    ui.label(
                        egui::RichText::new("Evetry Rona")
                            .size(15.0)
                            .strong()
                            .color(theme::FOREGROUND),
                    );
                });

                ui.add_space(18.0);

                for item in NAV_ITEMS {
                    if item.id == ActiveTool::Forma {
                        ui.add_space(14.0);
                        ui.label(
                            egui::RichText::new("APLIKASI")
                                .size(11.0)
                                .strong()
                                .color(theme::SUBTLE_FOREGROUND),
                        );
                        ui.add_space(4.0);
                    }

                    let active = self.active_tool == item.id;
                    let fill = if active {
                        theme::ACCENT_ACTIVE
                    } else {
                        egui::Color32::TRANSPARENT
                    };
                    let tint = if active {
                        theme::REEL_INK
                    } else {
                        theme::MUTED_FOREGROUND
                    };
                    let text_color = if active {
                        egui::Color32::WHITE
                    } else {
                        egui::Color32::from_rgb(0xa1, 0xa1, 0xaa)
                    };

                    let btn = egui::Button::image_and_text(
                        item.icon.image(18.0, tint),
                        egui::RichText::new(item.label).size(13.0).color(text_color),
                    )
                    .fill(fill)
                    .stroke(egui::Stroke::NONE)
                    .min_size(egui::vec2(ui.available_width(), 38.0))
                    .corner_radius(egui::CornerRadius::same(theme::RADIUS_MD));

                    if ui.add(btn).clicked() {
                        self.active_tool = item.id;
                    }
                }

                // Footer Versi Native v0.1.0 di bagian bawah sidebar
                ui.with_layout(egui::Layout::bottom_up(egui::Align::Min), |ui| {
                    ui.horizontal(|ui| {
                        ui.label(
                            egui::RichText::new("Versi Native")
                                .size(10.0)
                                .color(theme::SUBTLE_FOREGROUND),
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.label(
                                egui::RichText::new("v0.1.0")
                                    .size(10.0)
                                    .color(theme::SUBTLE_FOREGROUND),
                            );
                        });
                    });
                    ui.add_space(8.0);
                    ui.separator();
                });
            });
        theme::draw_panel_border(ui.ctx(), &resp.response, theme::EdgeSide::Right);
    }

    fn show_global_topbar(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        let resp = egui::Panel::top("global_topbar")
            .exact_size(56.0)
            .show_separator_line(false)
            .frame(
                egui::Frame::NONE
                    .fill(theme::SIDEBAR)
                    .inner_margin(egui::Margin::symmetric(24, 10)),
            )
            .show(ui, |ui| {
                ui.horizontal_centered(|ui| {
                    if ui
                        .add(
                            egui::Label::new(
                                egui::RichText::new("Lab")
                                    .size(13.0)
                                    .color(theme::MUTED_FOREGROUND),
                            )
                            .sense(egui::Sense::click()),
                        )
                        .clicked()
                    {
                        self.active_tool = ActiveTool::Launcher;
                    }
                    ui.label(
                        egui::RichText::new("/")
                            .size(13.0)
                            .color(theme::SUBTLE_FOREGROUND),
                    );
                    ui.label(
                        egui::RichText::new(self.active_tool.studio_title())
                            .size(13.0)
                            .strong()
                            .color(theme::FOREGROUND),
                    );

                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if icon_text_button(
                            ui,
                            Icon::Upload,
                            "Impor Proyek",
                            false,
                            ButtonSize::Medium,
                        )
                        .clicked()
                        {
                            if let Some(path) = rfd::FileDialog::new()
                                .set_title("Impor Proyek Rona (.rona)")
                                .add_filter("Rona Project", &["rona"])
                                .pick_file()
                            {
                                let is_forma = rona_core::load_rona(&path)
                                    .map(|pkg| {
                                        pkg.manifest
                                            .targets
                                            .contains(&rona_core::RonaTarget::Forma)
                                            && !pkg
                                                .manifest
                                                .targets
                                                .contains(&rona_core::RonaTarget::Reel)
                                    })
                                    .unwrap_or(false);
                                if is_forma {
                                    match FormaWorkspace::load_rona(&path) {
                                        Ok(ws) => {
                                            self.forma_workspace = ws;
                                            let root_clone = self.forma_workspace.root.clone();
                                            self.repopulate_assets_from_rona(&ctx, &root_clone);
                                            self.active_tool = ActiveTool::Forma;
                                            self.status_text = format!(
                                                "Proyek Forma '{}' dibuka",
                                                self.forma_workspace.root.name
                                            );
                                        }
                                        Err(e) => {
                                            self.status_text =
                                                format!("Gagal membuka .rona: {e}");
                                        }
                                    }
                                } else {
                                    match ReelWorkspace::load_rona(&path) {
                                        Ok(ws) => {
                                            self.reset_preview_and_audio();
                                            self.workspace = ws;
                                            let root_clone = self.workspace.root.clone();
                                            self.repopulate_assets_from_rona(&ctx, &root_clone);
                                            self.active_tool = ActiveTool::Reel;
                                            let cur_t = self.workspace.current_time;
                                            self.render_current_frame(&ctx, cur_t);
                                            self.status_text = format!(
                                                "Proyek '{}' dibuka",
                                                self.workspace.root.name
                                            );
                                        }
                                        Err(e) => {
                                            self.status_text =
                                                format!("Gagal membuka .rona: {e}");
                                        }
                                    }
                                }
                            }
                        }

                        if !self.status_text.is_empty() {
                            egui::Frame::NONE
                                .fill(theme::CARD_HOVER)
                                .corner_radius(egui::CornerRadius::same(theme::RADIUS_SM))
                                .inner_margin(egui::Margin::symmetric(8, 4))
                                .show(ui, |ui| {
                                    ui.label(
                                        egui::RichText::new(&self.status_text)
                                            .size(12.0)
                                            .color(egui::Color32::from_rgb(0xd4, 0xd4, 0xd8)),
                                    );
                                });
                        }
                    });
                });
            });
        theme::draw_panel_border(&ctx, &resp.response, theme::EdgeSide::Bottom);
    }
}

impl eframe::App for RonaApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.poll_import(&ctx);
        self.poll_preview(&ctx);
        self.poll_export();
        if self.active_tool == ActiveTool::Reel {
            self.tick_playback(&ctx);
        } else if self.workspace.is_playing {
            self.workspace.is_playing = false;
            self.preview_worker.stop_stream();
            self.audio_player.stop_all();
        }

        // Publikasikan peta path aset & buffer preview aktif ke egui::Context agar monitor & canvas Forma selalu sinkron
        let asset_paths_arc: Arc<HashMap<Uuid, PathBuf>> = Arc::new(
            self.assets
                .iter()
                .map(|(id, asset)| (*id, asset.source_path.clone()))
                .collect(),
        );
        ctx.data_mut(|d| {
            d.insert_temp(egui::Id::new("rona_asset_paths"), asset_paths_arc);
            d.insert_temp(egui::Id::new("rona_preview_rgba"), self.preview_rgba.clone());
            d.insert_temp(egui::Id::new("rona_raw_preview_frame"), self.raw_preview_frame.clone());
            d.insert_temp(egui::Id::new("rona_raw_transition_pair"), self.raw_transition_pair.clone());
            d.insert_temp(
                egui::Id::new("rona_transition_gpu_rendered"),
                self.transition_gpu_rendered,
            );
            if let Some(ref gpu) = self.gpu_preview {
                d.insert_temp(egui::Id::new("rona_zero_copy_gpu"), Arc::clone(gpu));
            }
        });

        if self.active_tool == ActiveTool::Forma {
            self.show_desktop_sidebar(ui);
            let actions = views::forma::show(
                ui,
                &self.status_text,
                &mut self.forma_ui,
                &self.forma_workspace,
                &self.reel_ui.media_items,
                &self.reel_ui.elements,
            );
            self.handle_forma_actions(&ctx, actions);
            return;
        }

        if self.active_tool == ActiveTool::Reel {
            if !self.reel_ui.preview_fullscreen {
                self.show_desktop_sidebar(ui);
            }
            let actions = views::reel::show(
                ui,
                &self.workspace.root.name,
                &self.status_text,
                &self.export_status,
                self.is_exporting,
                &mut self.reel_ui,
                &self.workspace,
                self.preview_texture.as_ref(),
                self.preview_prev_texture.as_ref(),
                self.preview_bg_texture.as_ref(),
            );
            self.handle_reel_actions(&ctx, actions);
            return;
        }

        self.show_desktop_sidebar(ui);
        self.show_global_topbar(ui);

        egui::CentralPanel::default()
            .frame(egui::Frame::NONE.fill(theme::BG))
            .show(ui, |ui| match self.active_tool {
                ActiveTool::Launcher => {
                    if let Some(tool) = views::launcher::show(ui) {
                        self.active_tool = tool;
                    }
                }
                ActiveTool::Forma => {}
                ActiveTool::Spark => views::spark::show(ui),
                ActiveTool::Still => views::still::show(ui),
                ActiveTool::Relay => views::relay::show(ui),
                ActiveTool::Reel => {}
            });
    }
}

fn fit_thumb_dims(w: u32, h: u32, max_side: u32) -> (u32, u32) {
    let w = w.max(1) as f32;
    let h = h.max(1) as f32;
    let scale = (max_side as f32 / w.max(h)).min(1.0);
    let tw = ((w * scale).round() as u32).max(2) & !1;
    let th = ((h * scale).round() as u32).max(2) & !1;
    (tw.max(2), th.max(2))
}

/// Mengekstrak peak audio ringan (40 sampel/detik) untuk waveform di klip timeline.
fn extract_audio_peaks(path: &std::path::Path) -> Vec<f32> {
    let Ok(output) = std::process::Command::new("ffmpeg")
        .arg("-v")
        .arg("error")
        .arg("-i")
        .arg(path)
        .arg("-vn")
        .arg("-ac")
        .arg("1")
        .arg("-ar")
        .arg("40")
        .arg("-f")
        .arg("s16le")
        .arg("-")
        .output()
    else {
        return Vec::new();
    };
    if !output.status.success() || output.stdout.len() < 2 {
        return Vec::new();
    }
    let raw: Vec<f32> = output
        .stdout
        .chunks_exact(2)
        .map(|b| (i16::from_le_bytes([b[0], b[1]]) as f32 / i16::MAX as f32).abs())
        .collect();
    let max_peak = raw.iter().copied().fold(0.001_f32, f32::max);
    raw.into_iter()
        .map(|v| (v / max_peak).clamp(0.0, 1.0))
        .collect()
}

fn main() -> eframe::Result {
    tracing_subscriber::registry()
        .with(
            tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into()),
        )
        .with(tracing_subscriber::fmt::layer())
        .init();

    tracing::info!("Memulai Rona (egui) — Studio Kreatif & Otomasi Konten Native");
    let mcp_tools = RonaMcpServer::list_tools();
    tracing::info!(
        "MCP Server siap dengan {} tools untuk integrasi AI",
        mcp_tools.len()
    );
    let _ = std::any::type_name::<rona_core::RonaPackage>();

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Evetry Rona")
            .with_inner_size([1240.0, 780.0])
            .with_min_inner_size([420.0, 540.0]),
        ..Default::default()
    };

    eframe::run_native(
        "Evetry Rona",
        options,
        Box::new(|cc| {
            egui_extras::install_image_loaders(&cc.egui_ctx);
            theme::apply_theme(&cc.egui_ctx);
            theme::register_text_fonts(&cc.egui_ctx);
            Ok(Box::new(RonaApp::new(cc)))
        }),
    )
}

fn existing_bg_primary_hex(bg: &rona_core::CanvasBackground) -> Option<&str> {
    match bg {
        rona_core::CanvasBackground::Paint(p) => Some(p.primary_hex()),
        _ => None,
    }
}

struct SingleFrameProvider {
    asset_id: uuid::Uuid,
    rgba: std::sync::Arc<Vec<u8>>,
    doc_w: u32,
    doc_h: u32,
    src_w: u32,
    src_h: u32,
    content_w: u32,
    content_h: u32,
}

impl rona_render::FrameProvider for SingleFrameProvider {
    fn sample_video_frame(
        &mut self,
        asset_id: uuid::Uuid,
        _media_time: f64,
        _width: u32,
        _height: u32,
    ) -> Option<Vec<u8>> {
        if asset_id == self.asset_id {
            Some((*self.rgba).clone())
        } else {
            None
        }
    }

    fn sample_video_frame_shared(
        &mut self,
        asset_id: uuid::Uuid,
        _media_time: f64,
        _width: u32,
        _height: u32,
    ) -> Option<std::sync::Arc<Vec<u8>>> {
        if asset_id == self.asset_id {
            Some(self.rgba.clone())
        } else {
            None
        }
    }

    fn sample_video_frame_fit(
        &mut self,
        asset_id: uuid::Uuid,
        _media_time: f64,
        width: u32,
        height: u32,
        fit: rona_core::MediaFit,
    ) -> Option<std::sync::Arc<Vec<u8>>> {
        if asset_id != self.asset_id {
            return None;
        }
        let sw_u = self.src_w.max(1) as usize;
        let sh_u = self.src_h.max(1) as usize;
        if self.rgba.len() < sw_u * sh_u * 4 {
            return None;
        }
        if width == self.src_w
            && height == self.src_h
            && matches!(fit, rona_core::MediaFit::Contain)
        {
            return Some(self.rgba.clone());
        }

        // Ambil sub-area aktif (tanpa letterbox padding dari decoder) agar Cover/Fill akurat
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

        let w = width.max(1) as usize;
        let h = height.max(1) as usize;
        let mut out = vec![0u8; w * h * 4];
        let src_w = act_w as f32;
        let src_h = act_h as f32;
        let (scale_x, scale_y, ox, oy) = match fit {
            rona_core::MediaFit::Fill => (w as f32 / src_w, h as f32 / src_h, 0.0, 0.0),
            rona_core::MediaFit::Cover => {
                let s = (w as f32 / src_w).max(h as f32 / src_h);
                (
                    s,
                    s,
                    (w as f32 - src_w * s) * 0.5,
                    (h as f32 - src_h * s) * 0.5,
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
                let dw = self.doc_w.max(1) as f32;
                let dh = self.doc_h.max(1) as f32;
                let target_w = nat_w * (w as f32 / dw);
                let target_h = nat_h * (h as f32 / dh);
                (
                    target_w / src_w,
                    target_h / src_h,
                    (w as f32 - target_w) * 0.5,
                    (h as f32 - target_h) * 0.5,
                )
            }
            rona_core::MediaFit::Contain => {
                let s = (w as f32 / src_w).min(h as f32 / src_h);
                (
                    s,
                    s,
                    (w as f32 - src_w * s) * 0.5,
                    (h as f32 - src_h * s) * 0.5,
                )
            }
        };
        for y in 0..h {
            let sy = ((y as f32 - oy) / scale_y).round() as i32;
            if sy < 0 || sy >= act_h as i32 {
                continue;
            }
            let src_row = act_y + sy as usize;
            for x in 0..w {
                let sx = ((x as f32 - ox) / scale_x).round() as i32;
                if sx < 0 || sx >= act_w as i32 {
                    continue;
                }
                let src_col = act_x + sx as usize;
                let si = (src_row * sw_u + src_col) * 4;
                let di = (y * w + x) * 4;
                out[di..di + 4].copy_from_slice(&self.rgba[si..si + 4]);
            }
        }
        Some(std::sync::Arc::new(out))
    }
}

#[allow(clippy::too_many_arguments)]
fn render_masked_or_blurred_preview(
    clip: &rona_core::Rona,
    asset_id: uuid::Uuid,
    doc_w: u32,
    doc_h: u32,
    src_w: u32,
    src_h: u32,
    content_w: u32,
    content_h: u32,
    timeline_time: f64,
    force_render: bool,
    cached_rgba: &[u8],
) -> Option<(u32, u32, Vec<u8>)> {
    let tf = rona_reel::eval_clip_anim(clip, timeline_time);
    let has_mask = !clip.style.masks.is_empty();
    let has_blur = tf.blur > 0.5
        || clip.style.filters.iter().any(|f| {
            matches!(f, rona_core::FilterEffect::Blur { radius } if *radius > 0.5)
        });
    let has_filters = !clip.style.filters.is_empty()
        || clip.style.color_adjust().as_ref().is_some_and(|a| !a.is_neutral());
    let has_corner = clip.style.corner_radius.iter().any(|&r| r > 0.01);
    if !has_mask && !has_blur && !has_filters && !has_corner && !force_render {
        return None;
    }

    let mut tmp = clip.clone();
    tmp.timing.start = 0.0;
    tmp.placement = rona_core::RonaPlacement::default();
    tmp.style.opacity = 1.0;
    tmp.style.blend_mode = rona_core::BlendMode::Normal;
    tmp.style.crop = None;
    tmp.anim.keyframes.clear();
    if tf.blur > 0.5 {
        tmp.style
            .filters
            .retain(|f| !matches!(f, rona_core::FilterEffect::Blur { .. }));
        tmp.style
            .filters
            .push(rona_core::FilterEffect::Blur { radius: tf.blur });
    }
    let dur = rona_reel::clip_duration(clip);
    let local_t = (timeline_time - clip.timing.start).clamp(0.0, dur);
    let plan = rona_core::evaluate_rona(&tmp, local_t, &HashMap::new());
    let mut provider = SingleFrameProvider {
        asset_id,
        rgba: std::sync::Arc::new(cached_rgba.to_vec()),
        doc_w,
        doc_h,
        src_w,
        src_h,
        content_w,
        content_h,
    };
    let prev_w = src_w.max(2);
    let prev_h = src_h.max(2);
    rona_render::render_plan_rgba_scaled_with_frames(
        &plan,
        doc_w,
        doc_h,
        prev_w,
        prev_h,
        None,
        &[],
        &HashMap::new(),
        &[],
        Some(&mut provider),
    )
    .ok()
    .map(|bytes| (prev_w, prev_h, bytes))
}

fn preview_bg_size(doc_w: u32, doc_h: u32) -> (u32, u32) {
    let dw = doc_w.max(1) as f32;
    let dh = doc_h.max(1) as f32;
    let scale = (360.0 / dw.max(dh)).min(1.0);
    (
        (dw * scale).round().max(32.0) as u32,
        (dh * scale).round().max(32.0) as u32,
    )
}

#[allow(clippy::too_many_arguments)]
fn render_blurred_bg_preview(
    asset_id: Uuid,
    doc_w: u32,
    doc_h: u32,
    src_w: u32,
    src_h: u32,
    src_meta_w: u32,
    src_meta_h: u32,
    blur: f32,
    opacity: f32,
    tint: Option<&str>,
    cached_rgba: &[u8],
) -> Option<(u32, u32, Vec<u8>)> {
    let sw_u = src_w.max(1) as usize;
    let sh_u = src_h.max(1) as usize;
    // Potong area letterbox hitam dari buffer preview agar Cover fill penuh tanpa bar hitam
    let (cropped_rgba, active_w, active_h) = if src_meta_w > 0
        && src_meta_h > 0
        && cached_rgba.len() == sw_u * sh_u * 4
    {
        let mw = src_meta_w as f32;
        let mh = src_meta_h as f32;
        let fit_s = (sw_u as f32 / mw).min(sh_u as f32 / mh);
        let aw = (mw * fit_s).round().clamp(16.0, sw_u as f32) as usize;
        let ah = (mh * fit_s).round().clamp(16.0, sh_u as f32) as usize;
        let ox = (sw_u - aw) / 2;
        let oy = (sh_u - ah) / 2;
        let mut buf = vec![0u8; aw * ah * 4];
        for y in 0..ah {
            let src_start = ((oy + y) * sw_u + ox) * 4;
            let dst_start = y * aw * 4;
            buf[dst_start..dst_start + aw * 4]
                .copy_from_slice(&cached_rgba[src_start..src_start + aw * 4]);
        }
        (buf, aw, ah)
    } else {
        (cached_rgba.to_vec(), sw_u, sh_u)
    };

    let (out_w, out_h) = preview_bg_size(doc_w, doc_h);
    let mut cover_rgba = vec![0u8; (out_w as usize) * (out_h as usize) * 4];
    let sw = active_w as f32;
    let sh = active_h as f32;
    let dw = out_w as f32;
    let dh = out_h as f32;
    let scale = (dw / sw).max(dh / sh);
    let cx = (dw - sw * scale) * 0.5;
    let cy = (dh - sh * scale) * 0.5;
    for y in 0..out_h as usize {
        let sy = ((y as f32 - cy) / scale).clamp(0.0, sh - 1.0) as usize;
        for x in 0..out_w as usize {
            let sx = ((x as f32 - cx) / scale).clamp(0.0, sw - 1.0) as usize;
            let si = (sy * active_w + sx) * 4;
            let di = (y * (out_w as usize) + x) * 4;
            cover_rgba[di..di + 4].copy_from_slice(&cropped_rgba[si..si + 4]);
        }
    }

    let mut source_node = rona_core::Rona::new(
        rona_core::RonaKind::Element,
        "__bg_ref",
        rona_core::RonaBody::Video {
            asset_id: Some(asset_id),
            src: rona_core::Bindable::Static(String::new()),
            width: doc_w as f32,
            height: doc_h as f32,
            fit: rona_core::MediaFit::Cover,
            in_point: 0.0,
            freeze_frame: None,
            speed: 1.0,
            volume: 0.0,
            muted: true,
            loop_media: false,
            reversed: false,
        },
    )
    .with_timing(rona_core::RonaTiming {
        start: 0.0,
        duration: Some(1.0),
        ..Default::default()
    });
    source_node.style.opacity = 0.0;

    let root = rona_core::Rona::new(
        rona_core::RonaKind::Project,
        "__bg_preview",
        rona_core::RonaBody::Empty,
    )
    .with_canvas(rona_core::CanvasSpec {
        width: doc_w,
        height: doc_h,
        fps: 30,
        background: Some(rona_core::CanvasBackground::BlurredSource {
            blur,
            opacity,
            tint: tint.map(str::to_string),
        }),
    })
    .with_child(source_node);

    let plan = rona_core::evaluate_rona(&root, 0.0, &HashMap::new());
    let mut provider = BgCoverFrameProvider {
        asset_id,
        rgba: std::sync::Arc::new(cover_rgba),
        w: out_w,
        h: out_h,
    };
    rona_render::render_plan_rgba_scaled_with_frames(
        &plan,
        doc_w,
        doc_h,
        out_w,
        out_h,
        None,
        &[],
        &HashMap::new(),
        &[],
        Some(&mut provider),
    )
    .ok()
    .map(|bytes| (out_w, out_h, bytes))
}

fn resize_rgba_nearest(src: &[u8], sw: u32, sh: u32, dw: u32, dh: u32) -> Vec<u8> {
    let dw = dw.max(1);
    let dh = dh.max(1);
    let mut out = vec![0u8; (dw as usize) * (dh as usize) * 4];
    if sw == 0 || sh == 0 || src.len() < (sw as usize) * (sh as usize) * 4 {
        return out;
    }
    for y in 0..dh {
        let sy = ((y as u64 * sh as u64) / dh as u64).min(sh as u64 - 1) as usize;
        for x in 0..dw {
            let sx = ((x as u64 * sw as u64) / dw as u64).min(sw as u64 - 1) as usize;
            let si = (sy * sw as usize + sx) * 4;
            let di = (y as usize * dw as usize + x as usize) * 4;
            out[di..di + 4].copy_from_slice(&src[si..si + 4]);
        }
    }
    out
}

struct BgCoverFrameProvider {
    asset_id: Uuid,
    rgba: std::sync::Arc<Vec<u8>>,
    w: u32,
    h: u32,
}

impl rona_render::FrameProvider for BgCoverFrameProvider {
    fn sample_video_frame(
        &mut self,
        asset_id: Uuid,
        _media_time: f64,
        _width: u32,
        _height: u32,
    ) -> Option<Vec<u8>> {
        (asset_id == self.asset_id).then(|| (*self.rgba).clone())
    }

    fn sample_video_frame_shared(
        &mut self,
        asset_id: Uuid,
        _media_time: f64,
        _width: u32,
        _height: u32,
    ) -> Option<std::sync::Arc<Vec<u8>>> {
        (asset_id == self.asset_id).then(|| self.rgba.clone())
    }

    fn sample_video_frame_fit(
        &mut self,
        asset_id: Uuid,
        _media_time: f64,
        width: u32,
        height: u32,
        _fit: rona_core::MediaFit,
    ) -> Option<std::sync::Arc<Vec<u8>>> {
        if asset_id != self.asset_id {
            return None;
        }
        if width == self.w && height == self.h {
            Some(self.rgba.clone())
        } else {
            Some(std::sync::Arc::new(resize_rgba_nearest(
                &self.rgba,
                self.w,
                self.h,
                width,
                height,
            )))
        }
    }
}

fn build_mask_shape_body(
    shape: crate::state::MaskShapeKind,
    cw: f32,
    ch: f32,
) -> (&'static str, rona_core::RonaBody) {
    let min_side = cw.min(ch) * 0.72;
    let span = cw.max(ch) * 2.5;
    let white = Some(rona_core::Bindable::Static(rona_core::Paint::Solid(
        "#ffffff".to_string(),
    )));
    let make_path = |d: String| rona_core::RonaBody::Path {
        d: rona_core::Bindable::Static(d),
        fill_rule: rona_core::FillRule::NonZero,
        fill: white.clone(),
        stroke: None,
        trim_start: 0.0,
        trim_end: 1.0,
        trim_offset: 0.0,
    };
    match shape {
        crate::state::MaskShapeKind::Linear => {
            let h = span * 0.5;
            let d = format!("M -{h:.1} -{h:.1} L {h:.1} -{h:.1} L {h:.1} 0 L -{h:.1} 0 Z");
            ("__mask_linear", make_path(d))
        }
        crate::state::MaskShapeKind::Mirror => (
            "__mask_mirror",
            rona_core::RonaBody::Rect {
                width: span,
                height: min_side * 0.5,
                corner_radius: [0.0; 4],
                fill: white,
                stroke: None,
            },
        ),
        crate::state::MaskShapeKind::Circle => (
            "__mask_circle",
            rona_core::RonaBody::Circle {
                radius: min_side * 0.5,
                fill: white,
                stroke: None,
            },
        ),
        crate::state::MaskShapeKind::Rect => (
            "__mask_rect",
            rona_core::RonaBody::Rect {
                width: min_side,
                height: min_side,
                corner_radius: [0.0; 4],
                fill: white,
                stroke: None,
            },
        ),
        crate::state::MaskShapeKind::Capsule => (
            "__mask_capsule",
            rona_core::RonaBody::Rect {
                width: min_side,
                height: min_side * 0.65,
                corner_radius: [min_side * 0.325; 4],
                fill: white,
                stroke: None,
            },
        ),
        crate::state::MaskShapeKind::Triangle => (
            "__mask_triangle",
            rona_core::RonaBody::Polygon {
                sides: 3,
                radius: min_side * 0.55,
                inner_radius: None,
                corner_rounding: 0.0,
                fill: white,
                stroke: None,
            },
        ),
        crate::state::MaskShapeKind::Star => {
            let outer = min_side * 0.52;
            let inner = min_side * 0.22;
            let mut d = String::new();
            for i in 0..10 {
                let angle = -std::f32::consts::FRAC_PI_2 + i as f32 * std::f32::consts::PI / 5.0;
                let r = if i % 2 == 0 { outer } else { inner };
                let x = angle.cos() * r;
                let y = angle.sin() * r;
                if i == 0 {
                    d.push_str(&format!("M {x:.2} {y:.2}"));
                } else {
                    d.push_str(&format!(" L {x:.2} {y:.2}"));
                }
            }
            d.push_str(" Z");
            ("__mask_star", make_path(d))
        }
        crate::state::MaskShapeKind::Heart => {
            let s = min_side * 0.48;
            let d = format!(
                "M 0 {b:.2} C -{c1x:.2} {c1y:.2} -{w:.2} -{t1y:.2} -{t1x:.2} -{top:.2} \
                 C -{c2x:.2} -{c2y:.2} 0 -{dip:.2} 0 -{dip:.2} \
                 C 0 -{dip:.2} {c2x:.2} -{c2y:.2} {t1x:.2} -{top:.2} \
                 C {w:.2} -{t1y:.2} {c1x:.2} {c1y:.2} 0 {b:.2} Z",
                b = s * 0.85,
                c1x = s * 0.95,
                c1y = s * 0.25,
                w = s * 1.05,
                t1y = s * 0.45,
                t1x = s * 0.55,
                top = s * 0.82,
                c2x = s * 0.2,
                c2y = s * 0.82,
                dip = s * 0.35,
            );
            ("__mask_heart", make_path(d))
        }
        crate::state::MaskShapeKind::None => ("__mask_none", rona_core::RonaBody::Empty),
    }
}
