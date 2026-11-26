pub mod decoder;
pub mod encoder;
pub mod probe;
pub mod thumbnail;

use std::path::{Path, PathBuf};
use rona_core::{AssetKind, SharedAsset};
use uuid::Uuid;

pub use decoder::VideoDecoder;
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
    #[error("Gagal mendecode gambar: {0}")]
    ImageDecode(#[from] image::ImageError),
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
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
                let meta = VideoProbe::probe_video(path_ref)?;
                (AssetKind::Video, meta)
            }
            "png" | "jpg" | "jpeg" | "webp" | "bmp" => {
                let meta = VideoProbe::probe_image(path_ref)?;
                (AssetKind::Image, meta)
            }
            "mp3" | "wav" | "aac" | "flac" | "ogg" => {
                let meta = VideoProbe::probe_video(path_ref).unwrap_or(VideoMetadata {
                    width: 0,
                    height: 0,
                    duration_seconds: 30.0,
                    fps: 0.0,
                    codec: ext.clone(),
                    file_size_bytes: std::fs::metadata(path_ref).map(|m| m.len()).unwrap_or(0),
                });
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
