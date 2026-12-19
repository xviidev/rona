//! Jembatan media nyata (Image, Video, Audio) untuk Rona Studio (Schema v1).
//!
//! - **Gambar**: terdaftar di `asset_paths` dan langsung dirender GPU oleh `rona-render` lewat `AssetStore`.
//! - **Audio**: didecode murni Rust oleh `rona-audio` (`symphonia` + `rubato`) ke 48kHz stereo.
//! - **Video**: mengimplementasikan `rona_render::FrameProvider` (decode frame nyata saat fitur `ffmpeg` aktif).

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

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
}

/// Penyedia aset gambar, audio, dan video untuk `ViewportSession`.
#[derive(Default)]
pub struct StudioMediaStore {
    pub assets: HashMap<Uuid, ImportedMedia>,
    pub asset_paths: HashMap<Uuid, PathBuf>,
    pub audio_buffers: HashMap<Uuid, Arc<AudioSampleBuffer>>,
    frame_cache: HashMap<(Uuid, i64, u32, u32), Arc<Vec<u8>>>,
}

impl StudioMediaStore {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn clear(&mut self) {
        self.assets.clear();
        self.asset_paths.clear();
        self.audio_buffers.clear();
        self.frame_cache.clear();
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

    /// Mengimpor file gambar, video, atau audio dari path lokal disk.
    pub fn import_file(&mut self, path: &Path) -> Result<ImportedMedia, String> {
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

        let (width, height, duration_secs, waveform_peaks) = match kind {
            AssetKind::Image => {
                // Dimensi default aman bila metadata belum dibaca; `rona-render` membaca piksel asli.
                (Some(640), Some(360), None, Vec::new())
            }
            AssetKind::Audio => {
                let buf = decode_file_to_48k_stereo(path)
                    .map_err(|e| format!("Gagal decode audio '{}': {e}", path.display()))?;
                let dur = buf.duration_secs();
                let peaks = compute_waveform_peaks(
                    &buf.samples,
                    buf.sample_rate,
                    buf.channels,
                    32,
                );
                self.audio_buffers.insert(id, Arc::new(buf));
                (None, None, Some(dur), peaks)
            }
            AssetKind::Video => {
                #[cfg(feature = "ffmpeg")]
                {
                    match rona_media::backends::ffmpeg::probe::probe_video(path) {
                        Ok(meta) => (Some(meta.width), Some(meta.height), Some(meta.duration_seconds), Vec::new()),
                        Err(_) => (Some(1280), Some(720), Some(6.0), Vec::new()),
                    }
                }
                #[cfg(not(feature = "ffmpeg"))]
                {
                    (Some(1280), Some(720), Some(6.0), Vec::new())
                }
            }
            AssetKind::Font => (None, None, None, Vec::new()),
        };

        self.asset_paths.insert(id, path.to_path_buf());
        let info = ImportedMedia {
            id,
            name,
            kind,
            path: path.to_path_buf(),
            width,
            height,
            duration_secs,
            waveform_peaks,
        };
        self.assets.insert(id, info.clone());
        Ok(info)
    }

    pub fn clone_provider(&self) -> Self {
        Self {
            assets: self.assets.clone(),
            asset_paths: self.asset_paths.clone(),
            audio_buffers: self.audio_buffers.clone(),
            frame_cache: HashMap::new(),
        }
    }

    pub fn invalidate_cache(&mut self) {
        self.frame_cache.clear();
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
        let bucket = (media_time.max(0.0) * 30.0).round() as i64;
        let key = (asset_id, bucket, width.max(1), height.max(1));
        if let Some(hit) = self.frame_cache.get(&key) {
            return Some(Arc::clone(hit));
        }

        #[cfg(feature = "ffmpeg")]
        {
            if let Ok(bytes) = rona_media::backends::ffmpeg::decode::decode_frame_at(
                &info.path,
                media_time.max(0.0),
                width.max(1),
                height.max(1),
                2,
            ) {
                let arc = Arc::new(bytes);
                if self.frame_cache.len() > 64 {
                    self.frame_cache.clear();
                }
                self.frame_cache.insert(key, Arc::clone(&arc));
                return Some(arc);
            }
        }

        // Placeholder elegan bila binary dibangun tanpa fitur `ffmpeg` atau decode gagal.
        let _ = (width, height);
        None
    }
}
