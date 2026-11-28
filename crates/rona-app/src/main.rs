mod audio_player;
mod components;
mod ronafiles;
mod state;
mod theme;
mod views;

use components::button::{icon_text_button, ButtonSize};
use components::dock::{dock, dock_button, DockOrientation};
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
    Progress(String),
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

const PREVIEW_CACHE_CAP: usize = 240; // ~220 MB untuk 240 frame 360x640 RGBA

struct PreviewFrameCache {
    map: HashMap<(PathBuf, i64), Arc<Vec<u8>>>,
    order: VecDeque<(PathBuf, i64)>,
}

impl PreviewFrameCache {
    fn new() -> Self {
        Self {
            map: HashMap::with_capacity(PREVIEW_CACHE_CAP),
            order: VecDeque::with_capacity(PREVIEW_CACHE_CAP),
        }
    }

    fn get(&self, path: &PathBuf, bucket: i64) -> Option<(i64, Arc<Vec<u8>>)> {
        self.map
            .get(&(path.clone(), bucket))
            .map(|b| (bucket, Arc::clone(b)))
    }

    fn get_nearest(&self, path: &PathBuf, bucket: i64) -> Option<(i64, Arc<Vec<u8>>)> {
        for delta in [0i64, -1, 1, -2, 2, -3, 3] {
            let b = bucket + delta;
            if let Some(hit) = self.get(path, b) {
                return Some(hit);
            }
        }
        None
    }

    fn insert(&mut self, path: PathBuf, bucket: i64, bytes: Arc<Vec<u8>>) {
        let key = (path, bucket);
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
}

struct PreviewStreamSlot {
    path: PathBuf,
    stop: Arc<AtomicBool>,
}

struct PreviewWorker {
    req_queue: Arc<(Mutex<VecDeque<(PathBuf, i64, f64)>>, Condvar)>,
    frame_tx: mpsc::Sender<(PathBuf, i64, Arc<Vec<u8>>)>,
    frame_rx: Receiver<(PathBuf, i64, Arc<Vec<u8>>)>,
    in_flight: Vec<(PathBuf, i64)>,
    streams: HashMap<Uuid, PreviewStreamSlot>,
    cache: PreviewFrameCache,
}

impl PreviewWorker {
    fn spawn(ctx: egui::Context) -> Self {
        let req_queue = Arc::new((Mutex::new(VecDeque::<(PathBuf, i64, f64)>::new()), Condvar::new()));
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

            if let Some((path, bucket, src_time)) = req {
                if let Ok(raw_bytes) = VideoDecoder::decode_frame_at(&path, src_time, 360, 640) {
                    let _ = tx.send((path, bucket, Arc::new(raw_bytes)));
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
    fn request_for_slot(&mut self, path: &PathBuf, src_time: f64, allow_nearest: bool) -> Option<(i64, Arc<Vec<u8>>)> {
        let bucket = (src_time * 30.0).round() as i64;
        if let Some(hit) = self.cache.get(path, bucket) {
            return Some(hit);
        }

        if !self.in_flight.iter().any(|(p, b)| p == path && *b == bucket) {
            if self.in_flight.len() >= 12 {
                self.in_flight.remove(0);
            }
            self.in_flight.push((path.clone(), bucket));
            let (lock, cvar) = &*self.req_queue;
            let mut q = lock.lock().unwrap();
            if !q.iter().any(|(p, b, _)| p == path && *b == bucket) {
                while q.len() >= 6 {
                    q.pop_front();
                }
                q.push_back((path.clone(), bucket, src_time));
                cvar.notify_one();
            }
        }

        if allow_nearest {
            self.cache.get_nearest(path, bucket)
        } else {
            None
        }
    }

    fn sync_streams(&mut self, ctx: &egui::Context, wanted: &[(Uuid, PathBuf, f64)]) {
        self.streams.retain(|cid, slot| {
            let keep = wanted.iter().any(|(id, p, _)| id == cid && p == &slot.path);
            if !keep {
                slot.stop.store(true, Ordering::Relaxed);
            }
            keep
        });
        for (clip_id, path, src_time) in wanted {
            if !self.streams.contains_key(clip_id) {
                self.spawn_stream_slot(ctx.clone(), *clip_id, path.clone(), *src_time);
            }
        }
    }

    fn spawn_stream_slot(&mut self, ctx: egui::Context, clip_id: Uuid, path: PathBuf, src_time: f64) {
        let stop = Arc::new(AtomicBool::new(false));
        self.streams.insert(
            clip_id,
            PreviewStreamSlot {
                path: path.clone(),
                stop: stop.clone(),
            },
        );

        let tx = self.frame_tx.clone();

        std::thread::spawn(move || {
            let vf = "scale=360:640:force_original_aspect_ratio=decrease,pad=360:640:(ow-iw)/2:(oh-ih)/2:color=#000000,fps=30";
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
                .arg(vf)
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

            let frame_size = 360 * 640 * 4;
            let mut frame_idx: i64 = 0;
            let start_bucket = (src_time * 30.0).round() as i64;
            let mut stream_t0: Option<Instant> = None;
            while !stop.load(Ordering::Relaxed) {
                let mut buf = vec![0u8; frame_size];
                if stdout.read_exact(&mut buf).is_err() {
                    break;
                }
                let t0 = *stream_t0.get_or_insert_with(Instant::now);
                let target_t = Duration::from_secs_f64(frame_idx as f64 / 30.0);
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
                if tx
                    .send((path.clone(), start_bucket + frame_idx, Arc::new(buf)))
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
    preview_tex_key: Option<(PathBuf, i64)>,
    preview_prev_tex_key: Option<(PathBuf, i64)>,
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
    fn new(ctx: egui::Context) -> Self {
        let mut reel_ui = ReelUiState::default();
        reel_ui.elements = ronafiles::load_all_elements();
        rona_render::warmup_fonts();

        Self {
            active_tool: ActiveTool::Launcher,
            workspace: ReelWorkspace::default(),
            forma_workspace: FormaWorkspace::default(),
            assets: HashMap::new(),
            reel_ui,
            forma_ui: FormaUiState::default(),
            preview_texture: None,
            preview_prev_texture: None,
            preview_tex_key: None,
            preview_prev_tex_key: None,
            preview_worker: PreviewWorker::spawn(ctx),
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
        raw_bytes: &[u8],
    ) {
        if key.is_some() && *key_slot == key && slot.is_some() {
            return;
        }
        *key_slot = key;
        let image = egui::ColorImage::from_rgba_unmultiplied([360, 640], raw_bytes);
        match slot {
            Some(tex) => tex.set(image, egui::TextureOptions::LINEAR),
            None => *slot = Some(ctx.load_texture(tex_name, image, egui::TextureOptions::LINEAR)),
        }
    }

    fn set_preview_rgba(&mut self, ctx: &egui::Context, key: Option<(PathBuf, i64)>, raw_bytes: &[u8]) {
        Self::upload_preview_slot(
            ctx,
            &mut self.preview_texture,
            &mut self.preview_tex_key,
            "reel_preview",
            key,
            raw_bytes,
        );
    }

    fn set_preview_prev_rgba(&mut self, ctx: &egui::Context, key: Option<(PathBuf, i64)>, raw_bytes: &[u8]) {
        Self::upload_preview_slot(
            ctx,
            &mut self.preview_prev_texture,
            &mut self.preview_prev_tex_key,
            "reel_preview_prev",
            key,
            raw_bytes,
        );
    }

    fn poll_preview(&mut self, ctx: &egui::Context) {
        let mut received_any = false;
        while let Ok((path, bucket, bytes)) = self.preview_worker.frame_rx.try_recv() {
            self.preview_worker
                .in_flight
                .retain(|(p, b)| !(p == &path && *b == bucket));
            self.preview_worker
                .cache
                .insert(path, bucket, bytes);
            received_any = true;
        }
        if received_any && self.active_tool == ActiveTool::Reel {
            let cur_t = self.workspace.current_time;
            self.render_current_frame(ctx, cur_t);
        }
    }

    fn render_current_frame(&mut self, ctx: &egui::Context, time: f64) {
        if self.try_render_transition_pair(ctx, time) {
            return;
        }
        self.preview_prev_texture = None;
        self.preview_prev_tex_key = None;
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
                    let bucket = (req_t * 30.0).round() as i64;
                    let hit = if streaming {
                        self.preview_worker.cache.get_nearest(&asset.source_path, bucket)
                    } else {
                        self.preview_worker
                            .request_for_slot(&asset.source_path, req_t, true)
                    };
                    if let Some((hit_b, cached)) = hit {
                        self.set_preview_rgba(ctx, Some((asset.source_path, hit_b)), &cached);
                    }
                }
            }
        }
    }

    fn try_render_transition_pair(&mut self, ctx: &egui::Context, time: f64) -> bool {
        let Some(tr) = rona_reel::active_transition_info_at(&self.workspace, time) else {
            return false;
        };
        let Some(track) = self.workspace.track(1) else {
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
            return false;
        };
        if ca.id == cb.id {
            return false;
        }

        let resolve_slot = |clip: &rona_core::Rona| -> Option<(Uuid, PathBuf, f64, bool)> {
            let aid = rona_reel::clip_asset_id(clip)?;
            let asset = self.assets.get(&aid)?;
            let end = clip.timing.start + rona_reel::clip_duration(clip);
            let clamp_t = time.clamp(clip.timing.start, (end - 0.02).max(clip.timing.start));
            let src_t = if asset.kind == AssetKind::Image {
                0.0
            } else {
                rona_reel::clip_source_timestamp(clip, clamp_t)
            };
            let streamable =
                asset.kind == AssetKind::Video && !rona_reel::clip_reversed(clip);
            Some((clip.id, asset.source_path.clone(), src_t, streamable))
        };

        let slot_a = resolve_slot(&ca);
        let slot_b = resolve_slot(&cb);

        if self.workspace.is_playing {
            let mut wanted = Vec::with_capacity(2);
            if let Some((cid, ref p, st, true)) = slot_a {
                wanted.push((cid, p.clone(), st));
            }
            if let Some((cid, ref p, st, true)) = slot_b {
                wanted.push((cid, p.clone(), st));
            }
            self.preview_worker.sync_streams(ctx, &wanted);
        }

        if let Some((cid_a, path_a, src_a, _)) = slot_a {
            let bucket_a = (src_a * 30.0).round() as i64;
            let streaming_a =
                self.workspace.is_playing && self.preview_worker.streams.contains_key(&cid_a);
            let hit_a = if streaming_a {
                self.preview_worker
                    .cache
                    .get_nearest(&path_a, bucket_a)
            } else {
                self.preview_worker
                    .request_for_slot(&path_a, src_a, true)
            };
            if let Some((b_hit, bytes)) = hit_a {
                self.set_preview_prev_rgba(ctx, Some((path_a, b_hit)), &bytes);
            }
        }
        if let Some((cid_b, path_b, src_b, _)) = slot_b {
            let bucket_b = (src_b * 30.0).round() as i64;
            let streaming_b =
                self.workspace.is_playing && self.preview_worker.streams.contains_key(&cid_b);
            let hit_b = if streaming_b {
                self.preview_worker
                    .cache
                    .get_nearest(&path_b, bucket_b)
            } else {
                self.preview_worker
                    .request_for_slot(&path_b, src_b, true)
            };
            if let Some((b_hit, bytes)) = hit_b {
                self.set_preview_rgba(ctx, Some((path_b, b_hit)), &bytes);
            }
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
        self.is_exporting = true;
        self.status_text = "Menyiapkan render video hardware...".into();
        self.export_status = "Memulai render MP4...".into();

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
            let output_path = "rona_export_reel.mp4";
            let tx_prog = tx.clone();
            let ctx_prog = ctx_clone.clone();

            let res = VideoExporter::export_workspace_mp4(
                &ws_snapshot,
                &path_map,
                &elements_snapshot,
                1080,
                1920,
                30,
                output_path,
                move |cur, tot, elapsed| {
                    let pct = (cur as f64 / tot as f64 * 100.0) as u32;
                    let fps = cur as f64 / elapsed.max(0.001);
                    let msg = format!("{}/{} frame ({}%) • {:.1} fps", cur, tot, pct, fps);
                    let _ = tx_prog.send(ExportEvent::Progress(msg));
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
                    ExportEvent::Progress(msg) => {
                        self.status_text = msg.clone();
                        self.export_status = msg;
                    }
                    ExportEvent::Finished(res) => {
                        self.is_exporting = false;
                        finished = true;
                        match res {
                            Ok(stats) => {
                                let summary = format!(
                                    "Selesai! {} frame ({:.1} fps) ke {}",
                                    stats.total_frames, stats.fps, stats.encoder_used
                                );
                                self.status_text = summary.clone();
                                self.export_status = summary;
                            }
                            Err(e) => {
                                let err = format!("Gagal: {}", e);
                                self.status_text = err.clone();
                                self.export_status = err;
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
                                let mut wanted = vec![(clip.id, asset.source_path.clone(), src_time)];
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
                                                        ));
                                                    }
                                                }
                                            }
                                        }
                                    }
                                }
                                self.preview_worker.sync_streams(ctx, &wanted);
                                let bucket = (src_time * 30.0).round() as i64;
                                if let Some((b_hit, cached)) =
                                    self.preview_worker.cache.get_nearest(&asset.source_path, bucket)
                                {
                                    self.set_preview_rgba(ctx, Some((asset.source_path, b_hit)), &cached);
                                }
                            } else {
                                self.preview_worker.stop_stream();
                                let req_t = if asset.kind == AssetKind::Image { 0.0 } else { src_time };
                                if let Some((b_hit, bytes)) =
                                    self.preview_worker.request_for_slot(&asset.source_path, req_t, true)
                                {
                                    self.set_preview_rgba(ctx, Some((asset.source_path, b_hit)), &bytes);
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
            self.reel_ui.elements = ronafiles::load_all_elements();
            self.status_text = format!("{} elemen .rnef dimuat", self.reel_ui.elements.len());
        }
        if actions.import_element_rnef {
            if let Some(files) = rfd::FileDialog::new()
                .set_title("Pilih File Elemen Rona (.rnf)")
                .add_filter("Rona File", &["rnf"])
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
                self.reel_ui.elements = ronafiles::load_all_elements();
                self.status_text = format!("{} elemen .rnf tersedia", self.reel_ui.elements.len());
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
            let track_idx = self.workspace.selected_track;
            let target_id = self.workspace.selected_clip_id.or_else(|| {
                self.workspace
                    .find_active_video_clip(cur_time)
                    .map(|(c, _)| c.id)
            });
            if let Some(clip_id) = target_id {
                if let Some(new_id) = self.workspace.duplicate_clip(track_idx, clip_id) {
                    self.workspace.selected_clip_id = Some(new_id);
                    self.status_text = "Klip berhasil digandakan".into();
                }
            } else {
                self.status_text = "Pilih klip yang ingin digandakan".into();
            }
        }
        if actions.remove_clip {
            let cur_time = self.workspace.current_time;
            let track_idx = self.workspace.selected_track;
            let target_id = self.workspace.selected_clip_id.or_else(|| {
                self.workspace
                    .find_active_video_clip(cur_time)
                    .map(|(c, _)| c.id)
            });
            if let Some(clip_id) = target_id {
                if self.workspace.delete_clip(track_idx, clip_id) {
                    self.workspace.selected_clip_id = None;
                    if self
                        .workspace
                        .track(1)
                        .is_none_or(|t| t.children.is_empty())
                    {
                        self.preview_texture = None;
                    }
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
                    let s = scale.clamp(0.1, 5.0);
                    clip.placement.scale_x = s;
                    clip.placement.scale_y = s;
                    clip.placement.x = pos_x;
                    clip.placement.y = pos_y;
                    if !clip.anim.keyframes.is_empty() {
                        let dur = rona_reel::clip_duration(clip);
                        let local_t = (cur_t - clip.timing.start).clamp(0.0, dur);
                        let (_, _, _, op) = rona_reel::eval_clip_transform(clip, cur_t);
                        rona_reel::upsert_clip_keyframe(clip, local_t, s, pos_x, pos_y, op);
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
                    let op = opacity.clamp(0.0, 1.0);
                    clip.placement.scale_x = s;
                    clip.placement.scale_y = s;
                    clip.placement.x = pos_x;
                    clip.placement.y = pos_y;
                    clip.style.opacity = op;
                    rona_reel::set_clip_volume(clip, volume.clamp(0.0, 2.0));
                    rona_reel::set_clip_speed(clip, speed.clamp(0.25, 4.0));
                    if !clip.anim.keyframes.is_empty() {
                        let dur = rona_reel::clip_duration(clip);
                        let local_t = (cur_t - clip.timing.start).clamp(0.0, dur);
                        rona_reel::upsert_clip_keyframe(clip, local_t, s, pos_x, pos_y, op);
                    }
                }
            }
        }
        if let Some((track_idx, clip_id, key, val)) = actions.set_clip_param {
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
                    rona_reel::set_clip_param_value(clip, &key, val);
                }
            }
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
                    if !clip.anim.keyframes.is_empty() {
                        let dur = rona_reel::clip_duration(clip);
                        let local_t = (cur_t - clip.timing.start).clamp(0.0, dur);
                        let tf = rona_reel::eval_clip_anim(clip, cur_t);
                        rona_reel::upsert_clip_keyframe(
                            clip, local_t, tf.scale_x, tf.x, tf.y, tf.opacity,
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
        if let Some((track_idx, clip_id, in_preset, loop_preset)) = actions.set_clip_motion {
            if let Some(track) = self.workspace.track_mut(track_idx) {
                if let Some(clip) = track.children.iter_mut().find(|c| c.id == clip_id) {
                    clip.anim.in_preset = in_preset;
                    clip.anim.loop_preset = loop_preset;
                }
            }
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
            self.workspace.root.canvas = Some(rona_core::CanvasSpec {
                width,
                height,
                fps,
                background: bg_hex.map(rona_core::Paint::Solid),
            });
        }
        if actions.save_project_rnf {
            let default_dir = rona_core::default_rona_dir();
            let _ = std::fs::create_dir_all(&default_dir);
            if let Some(path) = rfd::FileDialog::new()
                .set_title("Simpan Proyek Rona (.rnf)")
                .set_directory(&default_dir)
                .set_file_name(format!("{}.rnf", self.workspace.root.name))
                .add_filter("Rona Project", &["rnf"])
                .save_file()
            {
                match self.workspace.save_rnf(&path) {
                    Ok(()) => {
                        self.status_text = format!(
                            "Proyek disimpan ke {:?}",
                            path.file_name().unwrap_or_default()
                        )
                    }
                    Err(e) => self.status_text = format!("Gagal menyimpan .rnf: {e}"),
                }
            }
        }
        if let Some(path) = actions.open_project_rnf {
            match ReelWorkspace::load_rnf(&path) {
                Ok(ws) => {
                    self.workspace = ws;
                    self.preview_texture = None;
                    let cur_t = self.workspace.current_time;
                    self.render_current_frame(ctx, cur_t);
                    self.status_text = format!("Proyek '{}' dibuka", self.workspace.root.name);
                }
                Err(e) => self.status_text = format!("Gagal membuka .rnf: {e}"),
            }
        }
        if actions.new_project {
            self.workspace = ReelWorkspace::default();
            self.preview_texture = None;
            self.status_text = "Proyek Rona baru dibuat".into();
        }
        if let Some((text, body)) = actions.add_text_preset {
            let mut clip = rona_reel::new_text_clip(text, body, 3.0);
            clip.timing.start = self.workspace.current_time;
            let cid = clip.id;
            if let Some(track) = self.workspace.track_mut(0) {
                track.children.push(clip);
                self.workspace.recalculate_duration();
                self.workspace.selected_track = 0;
                self.workspace.selected_clip_id = Some(cid);
                self.status_text = "Teks ditambahkan ke timeline".into();
            }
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
                        if let rona_core::RonaBody::Text { ref fill, .. } = body {
                            let target_hex = fill.fallback().primary_hex();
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
            if let Some(page) = self.forma_workspace.active_page_mut() {
                if let Some(layer) = page.children.iter_mut().find(|l| l.id == lid) {
                    layer.placement.x = x;
                    layer.placement.y = y;
                }
            }
        }
        if let Some((lid, sx, sy)) = actions.resize_layer {
            if let Some(page) = self.forma_workspace.active_page_mut() {
                if let Some(layer) = page.children.iter_mut().find(|l| l.id == lid) {
                    layer.placement.scale_x = sx;
                    layer.placement.scale_y = sy;
                }
            }
        }
        if let Some(lid) = actions.duplicate_layer {
            self.forma_workspace.duplicate_layer(lid);
        }
        if let Some(lid) = actions.delete_layer {
            self.forma_workspace.delete_layer(lid);
        }
        if let Some((lid, delta)) = actions.reorder_layer {
            self.forma_workspace.move_layer_order(lid, delta);
        }
        if let Some(lid) = actions.toggle_layer_visible {
            self.forma_workspace.toggle_layer_visible(lid);
        }
        if let Some((lid, fill_hex, opacity, rot, corner_rad, stroke_opt)) =
            actions.update_layer_style
        {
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
            if let Some(page) = self.forma_workspace.active_page_mut() {
                if let Some(layer) = page.children.iter_mut().find(|l| l.id == lid) {
                    if let rona_core::RonaBody::Text {
                        ref mut text,
                        ref mut font_family,
                        ref mut font_size,
                        ref mut font_weight,
                        italic: ref mut it,
                        align: ref mut al,
                        ..
                    } = layer.body
                    {
                        *text = rona_core::Bindable::Static(txt);
                        *font_family = rona_core::Bindable::Static(ff.clone());
                        *font_size = fsize;
                        *font_weight = fw;
                        *it = italic;
                        *al = align;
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
        if let Some((w, h, bg)) = actions.set_page_spec {
            self.forma_workspace.set_page_spec(w, h, bg);
        }
        if let Some(idx) = actions.select_page {
            if idx < self.forma_workspace.pages().len() {
                self.forma_workspace.active_page_idx = idx;
                self.forma_workspace.selected_layer_id = None;
            }
        }
        if actions.add_page {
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
            self.forma_workspace.duplicate_active_page();
        }
        if let Some(idx) = actions.delete_page {
            self.forma_workspace.delete_page(idx);
        }
        if actions.save_rnf {
            if let Some(path) = rfd::FileDialog::new()
                .set_file_name(format!("{}.rnf", self.forma_workspace.root.name))
                .add_filter("Rona File", &["rnf"])
                .save_file()
            {
                match self.forma_workspace.save_rnf(&path) {
                    Ok(()) => {
                        self.status_text = format!(
                            "Forma disimpan ke {:?}",
                            path.file_name().unwrap_or_default()
                        )
                    }
                    Err(e) => self.status_text = format!("Gagal menyimpan .rnf: {e}"),
                }
            }
        }
        if actions.open_rnf {
            if let Some(path) = rfd::FileDialog::new()
                .add_filter("Rona File", &["rnf"])
                .pick_file()
            {
                match FormaWorkspace::load_rnf(&path) {
                    Ok(ws) => {
                        self.forma_workspace = ws;
                        self.status_text = "Proyek Forma dibuka".into();
                    }
                    Err(e) => self.status_text = format!("Gagal membuka .rnf: {e}"),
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

    fn show_desktop_sidebar(&mut self, ctx: &egui::Context) {
        let resp = egui::SidePanel::left("main_sidebar")
            .exact_width(232.0)
            .resizable(false)
            .show_separator_line(false)
            .frame(
                egui::Frame::NONE
                    .fill(theme::SIDEBAR)
                    .inner_margin(egui::Margin::symmetric(16, 22)),
            )
            .show(ctx, |ui| {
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
        theme::draw_panel_border(ctx, &resp.response, theme::EdgeSide::Right);
    }

    fn show_global_topbar(&mut self, ctx: &egui::Context) {
        let resp = egui::TopBottomPanel::top("global_topbar")
            .exact_height(56.0)
            .show_separator_line(false)
            .frame(
                egui::Frame::NONE
                    .fill(theme::SIDEBAR)
                    .inner_margin(egui::Margin::symmetric(24, 10)),
            )
            .show(ctx, |ui| {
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
                            self.status_text = "Pilih berkas .rona untuk dibuka...".into();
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
        theme::draw_panel_border(ctx, &resp.response, theme::EdgeSide::Bottom);
    }
}

impl eframe::App for RonaApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.poll_import(ctx);
        self.poll_preview(ctx);
        self.poll_export();
        self.tick_playback(ctx);

        let is_mobile = ctx.screen_rect().width() < 760.0;

        if self.active_tool == ActiveTool::Forma {
            if !is_mobile {
                self.show_desktop_sidebar(ctx);
            }
            let actions = views::forma::show(
                ctx,
                is_mobile,
                &self.status_text,
                &mut self.forma_ui,
                &self.forma_workspace,
                &self.reel_ui.media_items,
                &self.reel_ui.elements,
            );
            self.handle_forma_actions(ctx, actions);
            return;
        }

        if self.active_tool == ActiveTool::Reel {
            if !is_mobile && !self.reel_ui.preview_fullscreen {
                self.show_desktop_sidebar(ctx);
            }
            let actions = views::reel::show(
                ctx,
                is_mobile,
                &self.workspace.root.name,
                &self.status_text,
                &self.export_status,
                self.is_exporting,
                &mut self.reel_ui,
                &self.workspace,
                self.preview_texture.as_ref(),
                self.preview_prev_texture.as_ref(),
            );
            self.handle_reel_actions(ctx, actions);
            return;
        }

        if !is_mobile {
            self.show_desktop_sidebar(ctx);
        } else {
            dock(
                ctx,
                "main_mobile_dock",
                DockOrientation::Horizontal,
                NAV_ITEMS.len(),
                |ui| {
                    for item in NAV_ITEMS {
                        if dock_button(
                            ui,
                            item.icon,
                            item.label,
                            self.active_tool == item.id,
                            DockOrientation::Horizontal,
                        ) {
                            self.active_tool = item.id;
                        }
                    }
                },
            );
        }

        self.show_global_topbar(ctx);

        egui::CentralPanel::default()
            .frame(egui::Frame::NONE.fill(theme::BG))
            .show(ctx, |ui| match self.active_tool {
                ActiveTool::Launcher => {
                    if let Some(tool) = views::launcher::show(ui, is_mobile) {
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
            Ok(Box::new(RonaApp::new(cc.egui_ctx.clone())))
        }),
    )
}
