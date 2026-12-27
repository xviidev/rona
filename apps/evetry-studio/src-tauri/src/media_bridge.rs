//! Jembatan media nyata (Image, Video, Audio) untuk Rona Studio (Schema v1).
//!
//! - **Gambar**: terdaftar di `asset_paths` dan langsung dirender GPU oleh `rona-render` lewat `AssetStore`.
//! - **Audio**: didecode murni Rust oleh `rona-audio` (`symphonia` + `rubato`) ke 48kHz stereo.
//! - **Video**: mengimplementasikan `rona_render::FrameProvider` (decode frame nyata saat fitur `ffmpeg` aktif).

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use rona_audio::{compute_waveform_peaks, decode_file_to_48k_stereo, AudioSampleBuffer};
use rona_core::{AssetKind, MediaFit};
use rona_render::{AssetStore, FrameProvider};
use uuid::Uuid;

/// Informasi ringkas aset yang diimpor pengguna untuk ditampilkan di UI.
#[derive(Debug, Clone)]
pub struct ImportedMedia {
    pub id: Uuid,
    pub name: String,
    pub kind: AssetKind,
    pub path: PathBuf,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub duration_secs: Option<f64>,
    pub waveform_peaks: Vec<f32>,
    pub thumbnail_data_url: Option<String>,
}

/// Hasil decode media di background thread (di luar mutex `AppState`) yang siap di-commit cepat.
pub struct PreparedMedia {
    pub info: ImportedMedia,
    pub audio_buffer: Option<Arc<AudioSampleBuffer>>,
}

fn encode_base64(bytes: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = if chunk.len() > 1 { chunk[1] as u32 } else { 0 };
        let b2 = if chunk.len() > 2 { chunk[2] as u32 } else { 0 };
        let triple = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((triple >> 18) & 0x3f) as usize] as char);
        out.push(TABLE[((triple >> 12) & 0x3f) as usize] as char);
        out.push(if chunk.len() > 1 { TABLE[((triple >> 6) & 0x3f) as usize] as char } else { '=' });
        out.push(if chunk.len() > 2 { TABLE[(triple & 0x3f) as usize] as char } else { '=' });
    }
    out
}

#[cfg(not(feature = "ffmpeg"))]
fn spawn_hidden_cmd(program: &str) -> std::process::Command {
    let mut cmd = std::process::Command::new(program);
    cmd.stdin(std::process::Stdio::null());
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd
}

#[cfg(not(feature = "ffmpeg"))]
fn cli_probe_video(path: &Path) -> Option<(u32, u32, f64)> {
    let out = spawn_hidden_cmd("ffprobe")
        .args([
            "-v",
            "error",
            "-select_streams",
            "v:0",
            "-show_entries",
            "stream=width,height:format=duration",
            "-of",
            "json",
        ])
        .arg(path)
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let val: serde_json::Value = serde_json::from_slice(&out.stdout).ok()?;
    let stream = val.get("streams")?.as_array()?.first()?;
    let w = stream.get("width")?.as_u64()? as u32;
    let h = stream.get("height")?.as_u64()? as u32;
    let dur = val
        .get("format")
        .and_then(|f| f.get("duration"))
        .and_then(|d| d.as_str().and_then(|s| s.parse::<f64>().ok()).or_else(|| d.as_f64()))
        .unwrap_or(6.0);
    Some((w.max(2), h.max(2), dur.max(0.1)))
}

#[cfg(not(feature = "ffmpeg"))]
fn cli_decode_frame_rgba(path: &Path, time_secs: f64, width: u32, height: u32) -> Option<Vec<u8>> {
    let w = width.max(1);
    let h = height.max(1);
    let expected = (w as usize) * (h as usize) * 4;
    let t_str = format!("{:.3}", time_secs.max(0.0));
    let scale_arg = format!("scale={w}:{h}");
    let out = spawn_hidden_cmd("ffmpeg")
        .args(["-v", "error", "-ss", &t_str, "-i"])
        .arg(path)
        .args([
            "-frames:v",
            "1",
            "-vf",
            &scale_arg,
            "-f",
            "rawvideo",
            "-pix_fmt",
            "rgba",
            "pipe:1",
        ])
        .output()
        .ok()?;
    if out.status.success() && out.stdout.len() >= expected {
        let mut buf = out.stdout;
        buf.truncate(expected);
        return Some(buf);
    }
    None
}

#[cfg(not(feature = "ffmpeg"))]
fn cli_decode_audio_48k_stereo(path: &Path) -> Option<AudioSampleBuffer> {
    let out = spawn_hidden_cmd("ffmpeg")
        .args(["-v", "error", "-i"])
        .arg(path)
        .args(["-vn", "-ac", "2", "-ar", "48000", "-f", "f32le", "pipe:1"])
        .output()
        .ok()?;
    if !out.status.success() || out.stdout.len() < 8 {
        return None;
    }
    let samples: Vec<f32> = out
        .stdout
        .as_chunks::<4>()
        .0
        .iter()
        .map(|b| f32::from_le_bytes(*b))
        .collect();
    if samples.len() < 2 {
        return None;
    }
    Some(AudioSampleBuffer::from_stereo_f32(48_000, samples))
}

#[cfg(not(feature = "ffmpeg"))]
fn cli_decode_frame_nv12(
    path: &Path,
    time_secs: f64,
    width: u32,
    height: u32,
) -> Option<(u32, u32, Vec<u8>, bool, bool)> {
    let w = (width & !3).max(4);
    let h = (height & !1).max(2);
    let expected = (w as usize) * (h as usize) * 3 / 2;
    let t_str = format!("{:.3}", time_secs.max(0.0));
    let scale_arg = format!("scale={w}:{h}");
    let out = spawn_hidden_cmd("ffmpeg")
        .args(["-v", "error", "-ss", &t_str, "-i"])
        .arg(path)
        .args([
            "-frames:v",
            "1",
            "-vf",
            &scale_arg,
            "-f",
            "rawvideo",
            "-pix_fmt",
            "nv12",
            "pipe:1",
        ])
        .output()
        .ok()?;
    if out.status.success() && out.stdout.len() >= expected {
        let mut buf = out.stdout;
        buf.truncate(expected);
        let bt709 = w >= 1280 || h >= 720;
        return Some((w, h, buf, bt709, true));
    }
    None
}

type NativeRgbaEntry = (u32, u32, Arc<Vec<u8>>);
type NativeNv12Entry = (u32, u32, Arc<Vec<u8>>, bool, bool);

fn evict_oldest_buckets<V>(cache: &mut HashMap<(Uuid, i64), V>, max_entries: usize, trim: usize) {
    if cache.len() <= max_entries {
        return;
    }
    let mut keys: Vec<(Uuid, i64)> = cache.keys().copied().collect();
    keys.sort_by_key(|(_, bucket)| *bucket);
    for k in keys.into_iter().take(trim) {
        cache.remove(&k);
    }
}

type FrameCacheMap = HashMap<(Uuid, i64, u32, u32), Arc<Vec<u8>>>;

/// Penyedia aset gambar, audio, dan video untuk `ViewportSession`.
#[derive(Default)]
pub struct StudioMediaStore {
    pub assets: HashMap<Uuid, ImportedMedia>,
    pub asset_paths: HashMap<Uuid, PathBuf>,
    pub audio_buffers: HashMap<Uuid, Arc<AudioSampleBuffer>>,
    frame_cache: Arc<Mutex<FrameCacheMap>>,
    native_rgba_cache: Arc<Mutex<HashMap<(Uuid, i64), NativeRgbaEntry>>>,
    native_nv12_cache: Arc<Mutex<HashMap<(Uuid, i64), NativeNv12Entry>>>,
    stream_pool: Arc<Mutex<rona_media::VideoStreamPool>>,
    is_playing: Arc<AtomicBool>,
    had_pending_frame: Arc<AtomicBool>,
    last_seen_scrub_gen: Arc<AtomicU64>,
    export_mode: bool,
}

impl StudioMediaStore {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn set_playing(&self, playing: bool) {
        let was_playing = self.is_playing.swap(playing, Ordering::Relaxed);
        if was_playing && !playing {
            if let Ok(mut pool) = self.stream_pool.lock() {
                pool.pause_streams();
            }
        }
    }

    /// Mereset flag pending video frame sebelum satu pass render dijalankan.
    pub fn clear_pending_frame_flag(&self) {
        self.had_pending_frame.store(false, Ordering::Relaxed);
    }

    /// Mengembalikan `true` jika pass render terakhir menjumpai frame video yang belum selesai didekode (buffering).
    pub fn had_pending_video_frame(&self) -> bool {
        self.had_pending_frame.load(Ordering::Relaxed)
    }

    /// Mengembalikan `true` jika background scrub worker baru saja selesai mendecode frame exact.
    pub fn take_scrub_updated(&self) -> bool {
        let current = self
            .stream_pool
            .lock()
            .map(|p| p.scrub_generation())
            .unwrap_or(0);
        let prev = self.last_seen_scrub_gen.swap(current, Ordering::Relaxed);
        current != prev
    }

    pub fn clear(&mut self) {
        self.assets.clear();
        self.asset_paths.clear();
        self.audio_buffers.clear();
        if let Ok(mut cache) = self.frame_cache.lock() {
            cache.clear();
        }
        if let Ok(mut cache) = self.native_rgba_cache.lock() {
            cache.clear();
        }
        if let Ok(mut cache) = self.native_nv12_cache.lock() {
            cache.clear();
        }
        if let Ok(mut pool) = self.stream_pool.lock() {
            pool.clear();
        }
    }

    pub fn as_asset_store(&self) -> AssetStore<'_> {
        AssetStore::empty().with_asset_paths(&self.asset_paths)
    }

    /// Menentukan jenis media (`Image` / `Video` / `Audio`) dari ekstensi berkas.
    pub fn classify_path(path: &Path) -> Option<AssetKind> {
        let ext = path.extension()?.to_str()?.to_ascii_lowercase();
        match ext.as_str() {
            "png" | "jpg" | "jpeg" | "webp" | "bmp" | "gif" | "svg" => Some(AssetKind::Image),
            "mp4" | "mov" | "mkv" | "webm" | "avi" | "m4v" => Some(AssetKind::Video),
            "mp3" | "wav" | "flac" | "ogg" | "m4a" | "aac" => Some(AssetKind::Audio),
            _ => None,
        }
    }

    /// Mendekode metadata, thumbnail, PCM 48kHz stereo, & waveform 40 puncak/detik (setara egui)
    /// secara murni tanpa memegang mutex `AppState` agar UI tetap 60fps saat impor berjalan.
    pub fn prepare_import_file<F>(path: &Path, mut on_progress: F) -> Result<PreparedMedia, String>
    where
        F: FnMut(&str, u8),
    {
        if !path.exists() {
            return Err(format!("Berkas tidak ditemukan: {}", path.display()));
        }
        let kind = Self::classify_path(path)
            .ok_or_else(|| format!("Format berkas belum didukung: {}", path.display()))?;
        let name = path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("Media")
            .to_string();
        let id = Uuid::new_v4();
        let mut audio_buffer: Option<Arc<AudioSampleBuffer>> = None;

        on_progress("Membaca metadata...", 12);

        let (width, height, duration_secs, waveform_peaks, thumbnail_data_url) = match kind {
            AssetKind::Image => {
                on_progress("Membuat thumbnail...", 45);
                let (w, h) = rona_media::ThumbnailGenerator::probe_image_dimensions(path)
                    .unwrap_or((640, 360));
                let thumb = rona_media::ThumbnailGenerator::encode_image_thumbnail_png(path, 160)
                    .ok()
                    .map(|png| format!("data:image/png;base64,{}", encode_base64(&png)));
                on_progress("Menyiapkan aset...", 92);
                (Some(w), Some(h), None, Vec::new(), thumb)
            }
            AssetKind::Audio => {
                on_progress("Mendekode audio 48kHz...", 35);
                let buf = decode_file_to_48k_stereo(path)
                    .map_err(|e| format!("Gagal decode audio '{}': {e}", path.display()))?;
                let dur = buf.duration_secs();
                on_progress("Menghitung waveform...", 80);
                let peaks = compute_waveform_peaks(
                    &buf.samples,
                    buf.sample_rate,
                    buf.channels,
                    40,
                );
                audio_buffer = Some(Arc::new(buf));
                on_progress("Menyiapkan aset...", 95);
                (None, None, Some(dur), peaks, None)
            }
            AssetKind::Video => {
                #[cfg(feature = "ffmpeg")]
                {
                    let (w, h, dur) = match rona_media::backends::ffmpeg::probe::probe_video(path) {
                        Ok(meta) => (meta.width, meta.height, meta.duration_seconds),
                        Err(_) => (1280, 720, 6.0),
                    };
                    on_progress("Membuat thumbnail video...", 35);
                    let aspect = (w.max(1) as f32) / (h.max(1) as f32);
                    let (tw, th) = if aspect >= 1.0 {
                        (160u32, ((160.0 / aspect).round() as u32).clamp(32, 160))
                    } else {
                        (((160.0 * aspect).round() as u32).clamp(32, 160), 160u32)
                    };
                    let thumb = rona_media::backends::ffmpeg::decode::decode_frame_at(
                        path,
                        (dur * 0.1).min(0.5),
                        tw,
                        th,
                        2,
                    )
                    .ok()
                    .and_then(|rgba| rona_media::ThumbnailGenerator::encode_rgba_png(&rgba, tw, th).ok())
                    .map(|png| format!("data:image/png;base64,{}", encode_base64(&png)));
                    on_progress("Mengekstrak audio & waveform...", 70);
                    let mut peaks = Vec::new();
                    if let Ok(buf) = decode_file_to_48k_stereo(path) {
                        if !buf.samples.is_empty() {
                            peaks = compute_waveform_peaks(&buf.samples, buf.sample_rate, buf.channels, 40);
                            audio_buffer = Some(Arc::new(buf));
                        }
                    }
                    on_progress("Menyiapkan aset...", 95);
                    (Some(w), Some(h), Some(dur), peaks, thumb)
                }
                #[cfg(not(feature = "ffmpeg"))]
                {
                    let (w, h, dur) = cli_probe_video(path).unwrap_or((1280, 720, 6.0));
                    on_progress("Membuat thumbnail video...", 35);
                    let aspect = (w.max(1) as f32) / (h.max(1) as f32);
                    let (tw, th) = if aspect >= 1.0 {
                        (160u32, ((160.0 / aspect).round() as u32).clamp(32, 160))
                    } else {
                        (((160.0 * aspect).round() as u32).clamp(32, 160), 160u32)
                    };
                    let thumb = cli_decode_frame_rgba(path, (dur * 0.1).min(0.5), tw, th)
                        .or_else(|| cli_decode_frame_rgba(path, 0.0, tw, th))
                        .and_then(|rgba| rona_media::ThumbnailGenerator::encode_rgba_png(&rgba, tw, th).ok())
                        .map(|png| format!("data:image/png;base64,{}", encode_base64(&png)));
                    on_progress("Mengekstrak audio & waveform...", 70);
                    let mut peaks = Vec::new();
                    let audio_buf = decode_file_to_48k_stereo(path)
                        .ok()
                        .filter(|b| !b.samples.is_empty())
                        .or_else(|| cli_decode_audio_48k_stereo(path));
                    if let Some(buf) = audio_buf {
                        peaks = compute_waveform_peaks(&buf.samples, buf.sample_rate, buf.channels, 40);
                        audio_buffer = Some(Arc::new(buf));
                    }
                    on_progress("Menyiapkan aset...", 95);
                    (Some(w), Some(h), Some(dur), peaks, thumb)
                }
            }
            AssetKind::Font => (None, None, None, Vec::new(), None),
        };

        Ok(PreparedMedia {
            info: ImportedMedia {
                id,
                name,
                kind,
                path: path.to_path_buf(),
                width,
                height,
                duration_secs,
                waveform_peaks,
                thumbnail_data_url,
            },
            audio_buffer,
        })
    }

    /// Menyimpan `PreparedMedia` ke store (operasi memori cepat < 1ms).
    pub fn commit_prepared_media(&mut self, prepared: PreparedMedia) -> ImportedMedia {
        let id = prepared.info.id;
        if let Some(buf) = prepared.audio_buffer {
            self.audio_buffers.insert(id, buf);
        }
        self.asset_paths.insert(id, prepared.info.path.clone());
        self.assets.insert(id, prepared.info.clone());
        prepared.info
    }

    /// Menghapus aset media dari pustaka proyek.
    pub fn remove_media(&mut self, id: Uuid) -> bool {
        self.audio_buffers.remove(&id);
        self.asset_paths.remove(&id);
        self.assets.remove(&id).is_some()
    }

    /// Mengimpor file gambar, video, atau audio dari path lokal disk (sinkron).
    pub fn import_file(&mut self, path: &Path) -> Result<ImportedMedia, String> {
        let prepared = Self::prepare_import_file(path, |_, _| {})?;
        Ok(self.commit_prepared_media(prepared))
    }

    pub fn clone_provider(&self) -> Self {
        Self {
            assets: self.assets.clone(),
            asset_paths: self.asset_paths.clone(),
            audio_buffers: self.audio_buffers.clone(),
            frame_cache: Arc::clone(&self.frame_cache),
            native_rgba_cache: Arc::clone(&self.native_rgba_cache),
            native_nv12_cache: Arc::clone(&self.native_nv12_cache),
            stream_pool: Arc::clone(&self.stream_pool),
            is_playing: Arc::clone(&self.is_playing),
            had_pending_frame: Arc::clone(&self.had_pending_frame),
            last_seen_scrub_gen: Arc::clone(&self.last_seen_scrub_gen),
            export_mode: self.export_mode,
        }
    }

    /// Membuat salinan provider khusus ekspor (stream dekoder sinkron akurat di resolusi penuh, terisolasi dari preview).
    pub fn clone_for_export(&self) -> Self {
        Self {
            assets: self.assets.clone(),
            asset_paths: self.asset_paths.clone(),
            audio_buffers: self.audio_buffers.clone(),
            frame_cache: Arc::new(Mutex::new(HashMap::new())),
            native_rgba_cache: Arc::new(Mutex::new(HashMap::new())),
            native_nv12_cache: Arc::new(Mutex::new(HashMap::new())),
            stream_pool: Arc::new(Mutex::new(rona_media::VideoStreamPool::default())),
            is_playing: Arc::new(AtomicBool::new(false)),
            had_pending_frame: Arc::new(AtomicBool::new(false)),
            last_seen_scrub_gen: Arc::new(AtomicU64::new(0)),
            export_mode: true,
        }
    }

    pub fn invalidate_cache(&mut self) {
        if let Ok(mut cache) = self.frame_cache.lock() {
            cache.clear();
        }
        if let Ok(mut cache) = self.native_rgba_cache.lock() {
            cache.clear();
        }
        if let Ok(mut cache) = self.native_nv12_cache.lock() {
            cache.clear();
        }
        if let Ok(mut pool) = self.stream_pool.lock() {
            pool.clear();
        }
    }
}

impl FrameProvider for StudioMediaStore {
    fn sample_video_frame(
        &mut self,
        asset_id: Uuid,
        media_time: f64,
        width: u32,
        height: u32,
    ) -> Option<Arc<Vec<u8>>> {
        self.sample_video_frame_fit(asset_id, media_time, width, height, MediaFit::Contain)
    }

    fn sample_video_frame_fit(
        &mut self,
        asset_id: Uuid,
        media_time: f64,
        width: u32,
        height: u32,
        _fit: MediaFit,
    ) -> Option<Arc<Vec<u8>>> {
        let info = self.assets.get(&asset_id)?;
        if info.kind != AssetKind::Video {
            return None;
        }
        let bucket = if self.export_mode {
            (media_time.max(0.0) * 1000.0).round() as i64
        } else {
            (media_time.max(0.0) * 30.0).round() as i64
        };
        let key = (asset_id, bucket, width.max(1), height.max(1));
        if let Ok(cache) = self.frame_cache.lock() {
            if let Some(hit) = cache.get(&key) {
                return Some(Arc::clone(hit));
            }
        }

        let playing = self.is_playing.load(Ordering::Relaxed);
        if let Ok(mut pool) = self.stream_pool.lock() {
            let sampled = if self.export_mode {
                pool.sample_frame_exact(asset_id, &info.path, media_time.max(0.0), width.max(2), height.max(2), false)
                    .map(|f| (f, true))
            } else {
                pool.sample_frame_nonblocking_ex(asset_id, &info.path, media_time.max(0.0), width.max(2), height.max(2), false, playing)
            };
            if let Some((frame, is_exact)) = sampled {
                if let Some(arc) = frame.into_rgba8() {
                    if is_exact {
                        if let Ok(mut cache) = self.frame_cache.lock() {
                            if cache.len() > 96 {
                                cache.clear();
                            }
                            cache.insert(key, Arc::clone(&arc));
                        }
                    }
                    return Some(arc);
                }
            }
        }

        #[cfg(not(feature = "ffmpeg"))]
        {
            if let Some(bytes) = cli_decode_frame_rgba(&info.path, media_time.max(0.0), width.max(1), height.max(1))
                .or_else(|| cli_decode_frame_rgba(&info.path, 0.0, width.max(1), height.max(1)))
            {
                let arc = Arc::new(bytes);
                if let Ok(mut cache) = self.frame_cache.lock() {
                    if cache.len() > 64 {
                        cache.clear();
                    }
                    cache.insert(key, Arc::clone(&arc));
                }
                return Some(arc);
            }
        }

        let _ = (width, height);
        None
    }

    fn sample_video_frame_native(
        &mut self,
        asset_id: Uuid,
        media_time: f64,
    ) -> Option<(u32, u32, Arc<Vec<u8>>)> {
        let info = self.assets.get(&asset_id)?;
        if info.kind != AssetKind::Video {
            return None;
        }
        let bucket = if self.export_mode {
            (media_time.max(0.0) * 1000.0).round() as i64
        } else {
            (media_time.max(0.0) * 30.0).round() as i64
        };
        let key = (asset_id, bucket);
        if let Ok(cache) = self.native_rgba_cache.lock() {
            if let Some((w, h, arc)) = cache.get(&key) {
                return Some((*w, *h, Arc::clone(arc)));
            }
        }

        let (nat_w, nat_h) = if self.export_mode {
            (info.width.unwrap_or(1280).clamp(2, 3840), info.height.unwrap_or(720).clamp(2, 2160))
        } else {
            rona_media::preview_video_dims(
                info.width.unwrap_or(1280),
                info.height.unwrap_or(720),
            )
        };
        let playing = self.is_playing.load(Ordering::Relaxed);

        if let Ok(mut pool) = self.stream_pool.lock() {
            let sampled = if self.export_mode {
                pool.sample_frame_exact(asset_id, &info.path, media_time.max(0.0), nat_w, nat_h, false)
                    .map(|f| (f, true))
            } else {
                pool.sample_frame_nonblocking_ex(asset_id, &info.path, media_time.max(0.0), nat_w, nat_h, false, playing)
            };
            if let Some((frame, is_exact)) = sampled {
                let fw = frame.width;
                let fh = frame.height;
                if let Some(arc) = frame.into_rgba8() {
                    if is_exact {
                        if let Ok(mut cache) = self.native_rgba_cache.lock() {
                            evict_oldest_buckets(&mut cache, 96, 24);
                            cache.insert(key, (fw, fh, Arc::clone(&arc)));
                        }
                    }
                    return Some((fw, fh, arc));
                }
            } else if !self.export_mode && playing {
                self.had_pending_frame.store(true, Ordering::Relaxed);
            }
        }

        #[cfg(not(feature = "ffmpeg"))]
        {
            if let Some(bytes) = cli_decode_frame_rgba(&info.path, media_time.max(0.0), nat_w, nat_h)
                .or_else(|| cli_decode_frame_rgba(&info.path, 0.0, nat_w, nat_h))
            {
                let arc = Arc::new(bytes);
                if let Ok(mut cache) = self.native_rgba_cache.lock() {
                    if cache.len() > 64 {
                        cache.clear();
                    }
                    cache.insert(key, (nat_w, nat_h, Arc::clone(&arc)));
                }
                return Some((nat_w, nat_h, arc));
            }
        }

        let _ = (nat_w, nat_h);
        None
    }

    fn sample_video_frame_nv12_fit(
        &mut self,
        asset_id: Uuid,
        media_time: f64,
        width: u32,
        height: u32,
        fit: MediaFit,
    ) -> Option<(Arc<Vec<u8>>, bool, bool)> {
        // Pada mode preview, selalu delegasikan ke `sample_video_frame_nv12_native` (resolusi konstan
        // `preview_video_dims` + hardware bilinear scaling di GPU) agar zoom/resize tidak pernah
        // me-restart dekoder FFmpeg maupun mengosongkan cache frame.
        if !self.export_mode {
            return None;
        }
        if width < 4 || height < 2 || !width.is_multiple_of(4) || !height.is_multiple_of(2) {
            return None;
        }
        let info = self.assets.get(&asset_id)?;
        if info.kind != AssetKind::Video {
            return None;
        }
        // Only return direct NV12 when `fit == Fill` or source aspect matches target aspect within 1.5%
        // so Cover/Contain videos with mismatched aspect ratios never stretch.
        if fit != MediaFit::Fill {
            let (sw, sh) = (info.width?, info.height?);
            if sw == 0 || sh == 0 {
                return None;
            }
            let src_ar = sw as f32 / sh as f32;
            let dst_ar = width as f32 / height as f32;
            if (src_ar - dst_ar).abs() > 0.015 * src_ar.max(1.0) {
                return None;
            }
        }

        let playing = self.is_playing.load(Ordering::Relaxed);
        if let Ok(mut pool) = self.stream_pool.lock() {
            let sampled = if self.export_mode {
                pool.sample_frame_exact(asset_id, &info.path, media_time.max(0.0), width, height, true)
            } else {
                pool.sample_frame_nonblocking(asset_id, &info.path, media_time.max(0.0), width, height, true, playing)
            };
            if let Some(frame) = sampled {
                if frame.width == width && frame.height == height {
                    if let rona_media::VideoPixelFormat::Nv12 { bt709, tv_range } = frame.format {
                        return Some((frame.data, bt709, tv_range));
                    }
                }
            }
        }
        None
    }

    fn sample_video_frame_nv12_native(
        &mut self,
        asset_id: Uuid,
        media_time: f64,
    ) -> Option<(u32, u32, Arc<Vec<u8>>, bool, bool)> {
        let info = self.assets.get(&asset_id)?;
        if info.kind != AssetKind::Video {
            return None;
        }
        let bucket = if self.export_mode {
            (media_time.max(0.0) * 1000.0).round() as i64
        } else {
            (media_time.max(0.0) * 30.0).round() as i64
        };
        let key = (asset_id, bucket);
        if let Ok(cache) = self.native_nv12_cache.lock() {
            if let Some((w, h, arc, bt709, tv_range)) = cache.get(&key) {
                return Some((*w, *h, Arc::clone(arc), *bt709, *tv_range));
            }
        }

        let (nat_w, nat_h) = if self.export_mode {
            (
                (info.width.unwrap_or(1280).clamp(4, 3840)) & !3,
                (info.height.unwrap_or(720).clamp(2, 2160)) & !1,
            )
        } else {
            rona_media::preview_video_dims(
                info.width.unwrap_or(1280),
                info.height.unwrap_or(720),
            )
        };
        let playing = self.is_playing.load(Ordering::Relaxed);

        if let Ok(mut pool) = self.stream_pool.lock() {
            let sampled = if self.export_mode {
                pool.sample_frame_exact(asset_id, &info.path, media_time.max(0.0), nat_w, nat_h, true)
                    .map(|f| (f, true))
            } else {
                pool.sample_frame_nonblocking_ex(asset_id, &info.path, media_time.max(0.0), nat_w, nat_h, true, playing)
            };
            if let Some((frame, is_exact)) = sampled {
                if let rona_media::VideoPixelFormat::Nv12 { bt709, tv_range } = frame.format {
                    let w = frame.width;
                    let h = frame.height;
                    let arc = frame.data;
                    if is_exact {
                        if let Ok(mut cache) = self.native_nv12_cache.lock() {
                            evict_oldest_buckets(&mut cache, 96, 24);
                            cache.insert(key, (w, h, Arc::clone(&arc), bt709, tv_range));
                        }
                    }
                    return Some((w, h, arc, bt709, tv_range));
                }
            } else if !self.export_mode && playing {
                self.had_pending_frame.store(true, Ordering::Relaxed);
            }
        }

        #[cfg(not(feature = "ffmpeg"))]
        {
            if let Some((w, h, bytes, bt709, tv_range)) =
                cli_decode_frame_nv12(&info.path, media_time.max(0.0), nat_w.max(4), nat_h.max(2))
                    .or_else(|| cli_decode_frame_nv12(&info.path, 0.0, nat_w.max(4), nat_h.max(2)))
            {
                let arc = Arc::new(bytes);
                if let Ok(mut cache) = self.native_nv12_cache.lock() {
                    if cache.len() > 64 {
                        cache.clear();
                    }
                    cache.insert(key, (w, h, Arc::clone(&arc), bt709, tv_range));
                }
                return Some((w, h, arc, bt709, tv_range));
            }
        }

        let _ = (nat_w, nat_h);
        None
    }
}
