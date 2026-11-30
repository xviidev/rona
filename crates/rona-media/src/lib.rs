#[cfg(feature = "ffmpeg-cli")]
pub mod decoder;
#[cfg(feature = "ffmpeg-cli")]
pub mod encoder;
pub mod probe;
pub mod thumbnail;

use std::path::{Path, PathBuf};
use rona_core::{AssetKind, SharedAsset};
use uuid::Uuid;

#[cfg(feature = "ffmpeg-cli")]
pub use decoder::VideoDecoder;
#[cfg(feature = "ffmpeg-cli")]
pub use encoder::VideoEncoderCodec;
pub use probe::{VideoMetadata, VideoProbe};
pub use thumbnail::ThumbnailGenerator;

#[derive(Debug, Clone)]
pub struct RealMediaAsset {
    pub id: Uuid,
    pub name: String,
    pub kind: AssetKind,
    pub source_path: PathBuf,
    pub thumbnail_path: Option<PathBuf>,
    pub metadata: VideoMetadata,
}

#[derive(Debug, thiserror::Error)]
pub enum MediaError {
    #[error("Berkas tidak ditemukan: {0}")]
    NotFound(String),
    #[error("Format berkas '{0}' tidak didukung")]
    UnsupportedFormat(String),
    #[error("Backend media tidak tersedia: {0}")]
    BackendUnavailable(String),
    #[error("Gagal mendecode gambar: {0}")]
    ImageDecode(#[from] image::ImageError),
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
}

/// Platform-agnostic media probing, frame decoding, and thumbnail backend.
///
/// Desktop builds default to [`FfmpegCliBackend`] via the `ffmpeg-cli` feature;
/// mobile builds (such as Android `MediaCodec`) can disable `ffmpeg-cli` and
/// supply a native implementation of this trait.
pub trait MediaBackend: Send + Sync {
    fn name(&self) -> &str;
    fn probe_video(&self, path: &Path) -> Result<VideoMetadata, MediaError>;
    fn decode_frame_at(
        &self,
        path: &Path,
        time_secs: f64,
        width: u32,
        height: u32,
    ) -> Result<Vec<u8>, MediaError>;
    fn generate_thumbnail(
        &self,
        path: &Path,
        time_secs: f64,
        width: u32,
        height: u32,
    ) -> Result<Vec<u8>, MediaError>;
}

/// Desktop media backend powered by external `ffmpeg` / `ffprobe` CLI binaries.
#[cfg(feature = "ffmpeg-cli")]
#[derive(Debug, Default, Clone, Copy)]
pub struct FfmpegCliBackend;

#[cfg(feature = "ffmpeg-cli")]
impl MediaBackend for FfmpegCliBackend {
    fn name(&self) -> &str {
        "ffmpeg-cli"
    }

    fn probe_video(&self, path: &Path) -> Result<VideoMetadata, MediaError> {
        if !path.exists() {
            return Err(MediaError::NotFound(path.to_string_lossy().to_string()));
        }
        Ok(VideoProbe::probe_video(path)?)
    }

    fn decode_frame_at(
        &self,
        path: &Path,
        time_secs: f64,
        width: u32,
        height: u32,
    ) -> Result<Vec<u8>, MediaError> {
        if !path.exists() {
            return Err(MediaError::NotFound(path.to_string_lossy().to_string()));
        }
        Ok(VideoDecoder::decode_frame_at(path, time_secs, width, height)?)
    }

    fn generate_thumbnail(
        &self,
        path: &Path,
        time_secs: f64,
        width: u32,
        height: u32,
    ) -> Result<Vec<u8>, MediaError> {
        if !path.exists() {
            return Err(MediaError::NotFound(path.to_string_lossy().to_string()));
        }
        Ok(ThumbnailGenerator::generate_thumbnail_rgba(
            path, time_secs, width, height,
        )?)
    }
}

/// Returns the default platform [`MediaBackend`].
///
/// When the `ffmpeg-cli` feature is enabled (default), returns
/// `Some(Box::new(FfmpegCliBackend))`. Otherwise returns `None` so mobile
/// targets (e.g., Android `MediaCodec`) can plug in their own backend.
pub fn default_backend() -> Option<Box<dyn MediaBackend>> {
    #[cfg(feature = "ffmpeg-cli")]
    {
        Some(Box::new(FfmpegCliBackend))
    }
    #[cfg(not(feature = "ffmpeg-cli"))]
    {
        None
    }
}

pub struct MediaManager;

impl MediaManager {
    /// Mengimpor berkas media nyata (Video MP4/MOV atau Foto PNG/JPG/WebP)
    pub fn import_real_media<P: AsRef<Path>>(
        path: P,
        cache_dir: Option<P>,
    ) -> Result<RealMediaAsset, MediaError> {
        let path_ref = path.as_ref();
        if !path_ref.exists() {
            return Err(MediaError::NotFound(path_ref.to_string_lossy().to_string()));
        }

        let ext = path_ref
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .to_lowercase();

        let filename = path_ref
            .file_name()
            .map(|f| f.to_string_lossy().to_string())
            .unwrap_or_else(|| "Media".to_string());

        let id = Uuid::new_v4();

        let (kind, metadata) = match ext.as_str() {
            "mp4" | "mov" | "mkv" | "webm" | "avi" => {
                #[cfg(feature = "ffmpeg-cli")]
                let meta = VideoProbe::probe_video(path_ref)?;
                #[cfg(not(feature = "ffmpeg-cli"))]
                let meta: VideoMetadata = return Err(MediaError::BackendUnavailable(
                    "ffmpeg-cli feature is disabled; use MediaBackend for video probing".to_string(),
                ));
                (AssetKind::Video, meta)
            }
            "png" | "jpg" | "jpeg" | "webp" | "bmp" => {
                let meta = VideoProbe::probe_image(path_ref)?;
                (AssetKind::Image, meta)
            }
            "mp3" | "wav" | "aac" | "flac" | "ogg" => {
                let fallback = VideoMetadata {
                    width: 0,
                    height: 0,
                    duration_seconds: 30.0,
                    fps: 0.0,
                    codec: ext.clone(),
                    file_size_bytes: std::fs::metadata(path_ref).map(|m| m.len()).unwrap_or(0),
                };
                #[cfg(feature = "ffmpeg-cli")]
                let meta = VideoProbe::probe_video(path_ref).unwrap_or(fallback);
                #[cfg(not(feature = "ffmpeg-cli"))]
                let meta = fallback;
                (AssetKind::Audio, meta)
            }
            _ => return Err(MediaError::UnsupportedFormat(ext)),
        };

        let thumbnail_path = if let Some(dir) = cache_dir {
            let is_video = kind == AssetKind::Video;
            ThumbnailGenerator::generate_thumbnail(path_ref, is_video, dir.as_ref(), &id.to_string()).ok()
        } else {
            None
        };

        Ok(RealMediaAsset {
            id,
            name: filename,
            kind,
            source_path: path_ref.to_path_buf(),
            thumbnail_path,
            metadata,
        })
    }

    /// Mengimpor berkas media nyata menggunakan implementasi [`MediaBackend`] khusus (misalnya Android MediaCodec)
    pub fn import_real_media_with_backend<P: AsRef<Path>>(
        path: P,
        cache_dir: Option<P>,
        backend: &dyn MediaBackend,
    ) -> Result<RealMediaAsset, MediaError> {
        let path_ref = path.as_ref();
        if !path_ref.exists() {
            return Err(MediaError::NotFound(path_ref.to_string_lossy().to_string()));
        }

        let ext = path_ref
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .to_lowercase();

        let filename = path_ref
            .file_name()
            .map(|f| f.to_string_lossy().to_string())
            .unwrap_or_else(|| "Media".to_string());

        let id = Uuid::new_v4();

        let (kind, metadata) = match ext.as_str() {
            "mp4" | "mov" | "mkv" | "webm" | "avi" => {
                let meta = backend.probe_video(path_ref)?;
                (AssetKind::Video, meta)
            }
            "png" | "jpg" | "jpeg" | "webp" | "bmp" => {
                let meta = VideoProbe::probe_image(path_ref)?;
                (AssetKind::Image, meta)
            }
            "mp3" | "wav" | "aac" | "flac" | "ogg" => {
                let fallback = VideoMetadata {
                    width: 0,
                    height: 0,
                    duration_seconds: 30.0,
                    fps: 0.0,
                    codec: ext.clone(),
                    file_size_bytes: std::fs::metadata(path_ref).map(|m| m.len()).unwrap_or(0),
                };
                let meta = backend.probe_video(path_ref).unwrap_or(fallback);
                (AssetKind::Audio, meta)
            }
            _ => return Err(MediaError::UnsupportedFormat(ext)),
        };

        let thumbnail_path = if let Some(dir) = cache_dir {
            let dir_ref = dir.as_ref();
            if kind == AssetKind::Video {
                let thumb_w = 160u32;
                let thumb_h = 90u32;
                match backend.generate_thumbnail(path_ref, 0.5, thumb_w, thumb_h) {
                    Ok(rgba) if rgba.len() == (thumb_w * thumb_h * 4) as usize => {
                        let _ = std::fs::create_dir_all(dir_ref);
                        let out = dir_ref.join(format!("thumb_{}.png", id));
                        image::RgbaImage::from_raw(thumb_w, thumb_h, rgba)
                            .and_then(|img| img.save(&out).ok())
                            .map(|_| out)
                    }
                    _ => None,
                }
            } else {
                ThumbnailGenerator::generate_thumbnail(path_ref, false, dir_ref, &id.to_string()).ok()
            }
        } else {
            None
        };

        Ok(RealMediaAsset {
            id,
            name: filename,
            kind,
            source_path: path_ref.to_path_buf(),
            thumbnail_path,
            metadata,
        })
    }

    /// Mengonversi RealMediaAsset menjadi SharedAsset untuk rona-core
    pub fn to_shared_asset(real: &RealMediaAsset) -> SharedAsset {
        SharedAsset {
            id: real.id,
            name: real.name.clone(),
            kind: real.kind,
            rel_path: real.source_path.to_string_lossy().to_string(),
            width: Some(real.metadata.width),
            height: Some(real.metadata.height),
            duration_seconds: Some(real.metadata.duration_seconds),
            tags: vec![real.metadata.codec.clone()],
        }
    }
}
