mod audio_player;
mod components;
mod elements;
mod state;
mod theme;
mod views;

use components::button::icon_text_button;
use components::dock::{dock, dock_button, DockOrientation};
use components::icons::Icon;
use eframe::egui;
use rona_core::package::RonaPackage;
use rona_core::{AssetKind, RonaProject};
use rona_mcp::RonaMcpServer;
use rona_media::{MediaManager, RealMediaAsset, VideoDecoder};
use rona_reel::{ExportStats, ReelWorkspace, TimelineClip, VideoExporter};
use rona_render::RenderEngine;
use state::{ActiveTool, MediaItemUi, ReelActions, ReelUiState};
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
        id: ActiveTool::Spark,
        label: "Spark",
        icon: Icon::Sparkles,
    },
    NavItem {
        id: ActiveTool::Reel,
        label: "Reel",
        icon: Icon::Clapperboard,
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

const PREVIEW_CACHE_CAP: usize = 180; // ~165 MB untuk 180 frame 360x640 RGBA

struct PreviewFrameCache {
    map: HashMap<(PathBuf, i64), Vec<u8>>,
    order: VecDeque<(PathBuf, i64)>,
}

impl PreviewFrameCache {
    fn new() -> Self {
        Self {
            map: HashMap::with_capacity(PREVIEW_CACHE_CAP),
            order: VecDeque::with_capacity(PREVIEW_CACHE_CAP),
        }
    }

    fn get(&self, path: &PathBuf, bucket: i64) -> Option<&Vec<u8>> {
        self.map.get(&(path.clone(), bucket))
    }

    fn insert(&mut self, path: PathBuf, bucket: i64, bytes: Vec<u8>) {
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

struct PreviewWorker {
    latest_req: Arc<(Mutex<Option<(PathBuf, f64)>>, Condvar)>,
    frame_rx: Receiver<(PathBuf, i64, Vec<u8>)>,
    last_requested: Option<(PathBuf, i64)>,
    stream_stop: Option<Arc<AtomicBool>>,
    stream_clip: Option<(Uuid, f64)>,
    cache: PreviewFrameCache,
}

impl PreviewWorker {
    fn spawn(ctx: egui::Context) -> Self {
        let latest_req = Arc::new((Mutex::new(None::<(PathBuf, f64)>), Condvar::new()));
        let worker_req = latest_req.clone();
        let (tx, frame_rx) = mpsc::channel();

        std::thread::spawn(move || loop {
            let req = {
                let (lock, cvar) = &*worker_req;
                let mut guard = lock.lock().unwrap();
                while guard.is_none() {
                    guard = cvar.wait(guard).unwrap();
                }
                guard.take()
            };

            if let Some((path, src_time)) = req {
                if let Ok(raw_bytes) = VideoDecoder::decode_frame_at(&path, src_time, 360, 640) {
                    let bucket = (src_time * 30.0).round() as i64;
                    let _ = tx.send((path, bucket, raw_bytes));
                    ctx.request_repaint();
                }
            }
        });

        Self {
            latest_req,
            frame_rx,
            last_requested: None,
            stream_stop: None,
            stream_clip: None,
            cache: PreviewFrameCache::new(),
        }
    }

    /// Mengembalikan `Some(bytes)` langsung jika sudah ada di RAM cache, atau menjadwalkan decode.
    fn request(&mut self, path: &PathBuf, src_time: f64) -> Option<Vec<u8>> {
        let bucket = (src_time * 30.0).round() as i64;
        if let Some(cached) = self.cache.get(path, bucket) {
            self.last_requested = Some((path.clone(), bucket));
            return Some(cached.clone());
        }

        if let Some((prev_path, prev_bucket)) = &self.last_requested {
            if prev_path == path && *prev_bucket == bucket {
                return None;
            }
        }
        self.last_requested = Some((path.clone(), bucket));

        let (lock, cvar) = &*self.latest_req;
        *lock.lock().unwrap() = Some((path.clone(), src_time));
        cvar.notify_one();
        None
    }

    fn start_stream(&mut self, ctx: egui::Context, clip_id: Uuid, path: PathBuf, src_time: f64) {
        if let Some((cur_id, _)) = self.stream_clip {
            if cur_id == clip_id {
                return;
            }
        }
        self.stop_stream();

        let stop = Arc::new(AtomicBool::new(false));
        self.stream_stop = Some(stop.clone());
        self.stream_clip = Some((clip_id, src_time));

        let (tx, rx) = mpsc::channel();
        self.frame_rx = rx;

        std::thread::spawn(move || {
            let vf = "scale=360:640:force_original_aspect_ratio=decrease,pad=360:640:(ow-iw)/2:(oh-ih)/2:color=#000000,fps=30";
            let mut child: Child = match Command::new("ffmpeg")
                .arg("-re")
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
            while !stop.load(Ordering::Relaxed) {
                let mut buf = vec![0u8; frame_size];
                if stdout.read_exact(&mut buf).is_err() {
                    break;
                }
                if tx.send((path.clone(), start_bucket + frame_idx, buf)).is_err() {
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
        if let Some(stop) = self.stream_stop.take() {
            stop.store(true, Ordering::Relaxed);
        }
        self.stream_clip = None;
    }
}

use audio_player::AudioPreviewPlayer;

struct RonaApp {
    active_tool: ActiveTool,
    project: RonaProject,
    workspace: ReelWorkspace,
    assets: HashMap<Uuid, RealMediaAsset>,
    reel_ui: ReelUiState,
    preview_texture: Option<egui::TextureHandle>,
    preview_worker: PreviewWorker,
    audio_player: AudioPreviewPlayer,
    status_text: String,
    export_status: String,
    is_exporting: bool,
    export_rx: Option<Receiver<ExportEvent>>,
    import_rx: Option<Receiver<ImportEvent>>,
    last_play_tick: Instant,
    last_decode_tick: Instant,
}

impl RonaApp {
    fn new(ctx: egui::Context) -> Self {
        let project = RonaProject::default();
        let render_engine = RenderEngine::new(project.settings.width, project.settings.height);
        let _sample_frame = render_engine.render_frame(&project, 0.0);

        let mut reel_ui = ReelUiState::default();
        reel_ui.elements = elements::load_all_elements();

        Self {
            active_tool: ActiveTool::Launcher,
            project,
            workspace: ReelWorkspace::default(),
            assets: HashMap::new(),
            reel_ui,
            preview_texture: None,
            preview_worker: PreviewWorker::spawn(ctx),
            audio_player: AudioPreviewPlayer::new(),
            status_text: "Siap".into(),
            export_status: String::new(),
            is_exporting: false,
            export_rx: None,
            import_rx: None,
            last_play_tick: Instant::now(),
            last_decode_tick: Instant::now(),
        }
    }

    fn set_preview_rgba(&mut self, ctx: &egui::Context, pw: u32, ph: u32, raw_bytes: &[u8]) {
        let image = egui::ColorImage::from_rgba_unmultiplied([pw as usize, ph as usize], raw_bytes);
        match &mut self.preview_texture {
            Some(tex) => tex.set(image, egui::TextureOptions::LINEAR),
            None => {
                self.preview_texture =
                    Some(ctx.load_texture("reel_preview", image, egui::TextureOptions::LINEAR));
            }
        }
    }

    fn poll_preview(&mut self, ctx: &egui::Context) {
        let mut latest = None;
        while let Ok((path, bucket, bytes)) = self.preview_worker.frame_rx.try_recv() {
            self.preview_worker.cache.insert(path, bucket, bytes.clone());
            latest = Some(bytes);
        }
        if let Some(raw_bytes) = latest {
            self.set_preview_rgba(ctx, 360, 640, &raw_bytes);
        }
    }

    fn render_current_frame(&mut self, ctx: &egui::Context, time: f64) {
        if let Some((clip, src_time)) = self.workspace.timeline.find_active_video_clip(time) {
            if let Some(asset_id) = clip.asset_id {
                if let Some(asset) = self.assets.get(&asset_id) {
                    if let Some(cached) = self.preview_worker.request(&asset.source_path, src_time)
                    {
                        self.set_preview_rgba(ctx, 360, 640, &cached);
                    }
                }
            }
        }
    }

    fn import_media(&mut self, ctx: &egui::Context) {
        let files = rfd::FileDialog::new()
            .set_title("Pilih Berkas Media (Video, Foto, atau Audio)")
            .add_filter(
                "Semua Media",
                &[
                    "mp4", "mov", "mkv", "webm", "avi", "png", "jpg", "jpeg", "webp", "bmp",
                    "mp3", "wav", "aac", "flac", "ogg",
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
                                AssetKind::Audio => format!(
                                    "Audio · {:.1} dtk",
                                    asset.metadata.duration_seconds
                                ),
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
        let dur = self.workspace.timeline.duration;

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

        self.audio_player
            .sync(self.workspace.is_playing, cur, &self.workspace, &self.assets);

        if self.workspace.is_playing {
            if let Some((clip, src_time)) = self.workspace.timeline.find_active_video_clip(cur) {
                if let Some(asset_id) = clip.asset_id {
                    if let Some(asset) = self.assets.get(&asset_id) {
                        if asset.kind == AssetKind::Video && !clip.reversed {
                            self.preview_worker.start_stream(
                                ctx.clone(),
                                clip.id,
                                asset.source_path.clone(),
                                src_time,
                            );
                        } else if asset.kind == AssetKind::Video {
                            self.preview_worker.stop_stream();
                            if let Some(bytes) =
                                self.preview_worker.request(&asset.source_path, src_time)
                            {
                                self.set_preview_rgba(ctx, 360, 640, &bytes);
                            }
                        } else {
                            self.preview_worker.stop_stream();
                            self.preview_worker.request(&asset.source_path, 0.0);
                        }
                    }
                }
            } else {
                self.preview_worker.stop_stream();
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
            self.reel_ui.elements = elements::load_all_elements();
            self.status_text = format!("{} elemen .rnef dimuat", self.reel_ui.elements.len());
        }
        if actions.import_element_rnef {
            if let Some(files) = rfd::FileDialog::new()
                .set_title("Pilih File Elemen Rona (.rnef)")
                .add_filter("Rona Element", &["rnef"])
                .pick_files()
            {
                if let Some(dir) = rona_core::element::ElementPackage::default_elements_dir() {
                    let _ = std::fs::create_dir_all(&dir);
                    for src in files {
                        if let Some(name) = src.file_name() {
                            let _ = std::fs::copy(&src, dir.join(name));
                        }
                    }
                }
                self.reel_ui.elements = elements::load_all_elements();
                self.status_text = format!("{} elemen .rnef tersedia", self.reel_ui.elements.len());
            }
        }
        if let Some(el_id) = actions.add_element_id {
            if let Some(el) = self
                .reel_ui
                .elements
                .iter()
                .find(|e| e.manifest.id == el_id)
            {
                let dur = el.manifest.default_duration.unwrap_or(3.0).max(0.5);
                let mut clip =
                    TimelineClip::new_video(el.manifest.title.clone(), Some(el_id), dur);
                clip.start_time = self.workspace.current_time;
                let clip_id = clip.id;
                if let Some(track) = self.workspace.timeline.tracks.get_mut(0) {
                    track.clips.push(clip);
                    self.workspace.timeline.recalculate_duration();
                    self.workspace.selected_track = 0;
                    self.workspace.selected_clip_id = Some(clip_id);
                    self.status_text =
                        format!("Elemen '{}' ditambahkan ke timeline", el.manifest.title);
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
                let track_idx = if asset.kind == AssetKind::Audio { 2 } else { 1 };
                let clip = TimelineClip::new_video(asset.name.clone(), Some(asset_id), dur);
                let clip_id = clip.id;
                self.workspace.timeline.add_clip(track_idx, clip);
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
                .timeline
                .tracks
                .get(track_idx)
                .and_then(|t| t.clips.iter().find(|c| c.contains_time(cur_time)).cloned())
                .or_else(|| {
                    self.workspace
                        .timeline
                        .find_active_video_clip(cur_time)
                        .map(|(c, _)| c.clone())
                });
            if let Some(clip) = target {
                let t_idx = if self.workspace.timeline.tracks[track_idx]
                    .clips
                    .iter()
                    .any(|c| c.id == clip.id)
                {
                    track_idx
                } else {
                    1
                };
                match self.workspace.timeline.split_clip(t_idx, clip.id, cur_time) {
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
                    .timeline
                    .find_active_video_clip(cur_time)
                    .map(|(c, _)| c.id)
            });
            if let Some(clip_id) = target_id {
                if let Some(new_id) = self.workspace.timeline.duplicate_clip(track_idx, clip_id) {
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
                    .timeline
                    .find_active_video_clip(cur_time)
                    .map(|(c, _)| c.id)
            });
            if let Some(clip_id) = target_id {
                if self.workspace.timeline.delete_clip(track_idx, clip_id) {
                    self.workspace.selected_clip_id = None;
                    if self.workspace.timeline.tracks[1].clips.is_empty() {
                        self.preview_texture = None;
                    }
                    self.status_text = "Klip dihapus dari timeline".into();
                }
            } else {
                self.status_text = "Tidak ada klip terpilih untuk dihapus".into();
            }
        }
        if let Some((t_idx, clip_id, new_start)) = actions.move_clip {
            self.workspace.timeline.move_clip(t_idx, clip_id, new_start);
            let cur_time = self.workspace.current_time;
            self.render_current_frame(ctx, cur_time);
        }
        if let Some((t_idx, clip_id, new_start, new_dur, new_in)) = actions.trim_clip {
            self.workspace
                .timeline
                .trim_clip(t_idx, clip_id, new_start, new_dur, new_in);
            let cur_time = self.workspace.current_time;
            self.render_current_frame(ctx, cur_time);
        }
        if actions.toggle_play {
            let next = !self.workspace.is_playing;
            self.workspace.is_playing = next;
            if next && self.workspace.current_time >= self.workspace.timeline.duration {
                self.workspace.current_time = 0.0;
            }
            if !next {
                self.audio_player.stop_all();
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
            self.workspace.current_time = 0.0;
            self.render_current_frame(ctx, 0.0);
        }
        if actions.skip_end {
            self.audio_player.stop_all();
            let dur = self.workspace.timeline.duration;
            self.workspace.current_time = dur;
            self.render_current_frame(ctx, dur);
        }
        if actions.toggle_loop {
            self.workspace.is_looping = !self.workspace.is_looping;
        }
        if let Some(t) = actions.seek_to {
            self.audio_player.stop_all();
            let bounded = t.clamp(0.0, self.workspace.timeline.duration);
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
            if let Some(track) = self.workspace.timeline.tracks.get_mut(track_idx) {
                if let Some(clip) = track.clips.iter_mut().find(|c| c.id == clip_id) {
                    let s = scale.clamp(0.1, 5.0);
                    clip.scale = s;
                    clip.position_x = pos_x;
                    clip.position_y = pos_y;
                    if !clip.keyframes.is_empty() {
                        let local_t = (cur_t - clip.start_time).clamp(0.0, clip.duration);
                        let (_, _, _, op) = clip.eval_transform(cur_t);
                        clip.upsert_keyframe_at(local_t, s, pos_x, pos_y, op);
                    }
                }
            }
        }
        if let Some((track_idx, clip_id, scale, pos_x, pos_y, opacity, volume, speed)) =
            actions.update_clip_props
        {
            let cur_t = self.workspace.current_time;
            if let Some(track) = self.workspace.timeline.tracks.get_mut(track_idx) {
                if let Some(clip) = track.clips.iter_mut().find(|c| c.id == clip_id) {
                    let s = scale.clamp(0.1, 5.0);
                    let op = opacity.clamp(0.0, 1.0);
                    clip.scale = s;
                    clip.position_x = pos_x;
                    clip.position_y = pos_y;
                    clip.opacity = op;
                    clip.volume = volume.clamp(0.0, 2.0);
                    clip.speed = speed.clamp(0.25, 4.0);
                    if !clip.keyframes.is_empty() {
                        let local_t = (cur_t - clip.start_time).clamp(0.0, clip.duration);
                        clip.upsert_keyframe_at(local_t, s, pos_x, pos_y, op);
                    }
                }
            }
        }
        if let Some((track_idx, clip_id, key, val)) = actions.set_clip_param {
            if let Some(track) = self.workspace.timeline.tracks.get_mut(track_idx) {
                if let Some(clip) = track.clips.iter_mut().find(|c| c.id == clip_id) {
                    clip.param_values.insert(key, val);
                }
            }
        }
        if let Some((track_idx, clip_id, kf_idx, new_t)) = actions.move_keyframe {
            let mut seek_target = None;
            if let Some(track) = self.workspace.timeline.tracks.get_mut(track_idx) {
                if let Some(clip) = track.clips.iter_mut().find(|c| c.id == clip_id) {
                    if let Some(kf) = clip.keyframes.get_mut(kf_idx) {
                        let clamped = new_t.clamp(0.0, clip.duration);
                        kf.time = clamped;
                        seek_target = Some(clip.start_time + clamped);
                    }
                }
            }
            if let Some(st) = seek_target {
                self.workspace.current_time = st;
                self.render_current_frame(ctx, st);
            }
        }
        if let Some((track_idx, clip_id, muted, reversed)) = actions.toggle_clip_flags {
            if let Some(track) = self.workspace.timeline.tracks.get_mut(track_idx) {
                if let Some(clip) = track.clips.iter_mut().find(|c| c.id == clip_id) {
                    clip.muted = muted;
                    clip.reversed = reversed;
                }
            }
            let cur_t = self.workspace.current_time;
            self.render_current_frame(ctx, cur_t);
        }
        if actions.toggle_keyframe {
            if let Some(sel_id) = self.workspace.selected_clip_id {
                let cur_t = self.workspace.current_time;
                if let Some(track) = self.workspace.timeline.tracks.get_mut(self.workspace.selected_track) {
                    if let Some(clip) = track.clips.iter_mut().find(|c| c.id == sel_id) {
                        if clip.contains_time(cur_t) {
                            let local_t = (cur_t - clip.start_time).clamp(0.0, clip.duration);
                            if !clip.remove_keyframe_near(local_t) {
                                let (s, px, py, op) = clip.eval_transform(cur_t);
                                clip.upsert_keyframe_at(local_t, s, px, py, op);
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
                        if icon_text_button(ui, Icon::Upload, "Impor Proyek", false).clicked() {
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

        if self.active_tool == ActiveTool::Reel {
            let actions = views::reel::show(
                ctx,
                is_mobile,
                &self.project.title,
                &self.status_text,
                &self.export_status,
                self.is_exporting,
                &mut self.reel_ui,
                &self.workspace,
                self.preview_texture.as_ref(),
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
                ActiveTool::Forma => views::forma::show_canvas_placeholder(
                    ui,
                    "Forma — Studio Banner Grafis",
                    "Kanvas Banner Forma (GPU Vector & Bitmap)",
                    "Komposisi tata letak, produk katalog, dan penyesuaian teks.",
                    theme::FORMA_INK,
                ),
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
    raw.into_iter().map(|v| (v / max_peak).clamp(0.0, 1.0)).collect()
}

fn main() -> eframe::Result {
    tracing_subscriber::registry()
        .with(tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into()))
        .with(tracing_subscriber::fmt::layer())
        .init();

    tracing::info!("Memulai Rona (egui) — Studio Kreatif & Otomasi Konten Native");
    let mcp_tools = RonaMcpServer::list_tools();
    tracing::info!(
        "MCP Server siap dengan {} tools untuk integrasi AI",
        mcp_tools.len()
    );
    let _ = std::any::type_name::<RonaPackage>();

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
            Ok(Box::new(RonaApp::new(cc.egui_ctx.clone())))
        }),
    )
}
