use std::path::{Path, PathBuf};

use rona_core::{AssetKind, SharedAsset};
use uuid::Uuid;

use crate::backend::MediaBackend;
use crate::proxy::{ProxyCache, ProxyQuality};
use crate::registry::active_backend;
use crate::thumbnail::ThumbnailGenerator;
use crate::types::{MediaError, RealMediaAsset, VideoMetadata};

/// Pengelola impor aset media, metadata gambar, thumbnail, dan cache proxy.
/// Seluruh operasi video/audio selalu didelegasikan ke [`MediaBackend`].
pub struct MediaManager;

impl MediaManager {
    /// Mengekstrak metadata gambar diam secara pure-Rust melalui crate `image`.
    pub fn probe_image<P: AsRef<Path>>(path: P) -> Result<VideoMetadata, MediaError> {
        let path_ref = path.as_ref();
        if !path_ref.exists() {
            return Err(MediaError::NotFound(path_ref.to_string_lossy().to_string()));
        }
        let file_size_bytes = std::fs::metadata(path_ref).map(|m| m.len()).unwrap_or(0);
        let (width, height) = image::image_dimensions(path_ref)?;
        let ext = path_ref
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("png")
            .to_lowercase();

        Ok(VideoMetadata {
            width,
            height,
            duration_seconds: 5.0,
            fps: 30.0,
            codec: ext,
            file_size_bytes,
        })
    }

    /// Mengimpor berkas media (Video, Foto, atau Audio) menggunakan [`active_backend`].
    pub fn import_media<P: AsRef<Path>>(
        path: P,
        cache_dir: Option<P>,
    ) -> Result<RealMediaAsset, MediaError> {
        let path_ref = path.as_ref();
        let cache_ref = cache_dir.as_ref().map(|p| p.as_ref());
        let backend = active_backend();
        Self::import_media_internal(path_ref, cache_ref, backend.as_deref())
    }

    /// Mengimpor berkas media menggunakan implementasi [`MediaBackend`] eksplisit.
    pub fn import_media_with_backend<P: AsRef<Path>>(
        path: P,
        cache_dir: Option<P>,
        backend: &dyn MediaBackend,
    ) -> Result<RealMediaAsset, MediaError> {
        let path_ref = path.as_ref();
        let cache_ref = cache_dir.as_ref().map(|p| p.as_ref());
        Self::import_media_internal(path_ref, cache_ref, Some(backend))
    }

    fn import_media_internal(
        path_ref: &Path,
        cache_dir: Option<&Path>,
        backend: Option<&dyn MediaBackend>,
    ) -> Result<RealMediaAsset, MediaError> {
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
                let b = backend.ok_or_else(|| {
                    MediaError::BackendUnavailable(
                        "Tidak ada MediaBackend aktif untuk membaca metadata video".to_string(),
                    )
                })?;
                let meta = b.probe_video(path_ref)?;
                (AssetKind::Video, meta)
            }
            "png" | "jpg" | "jpeg" | "webp" | "bmp" | "gif" => {
                let meta = Self::probe_image(path_ref)?;
                (AssetKind::Image, meta)
            }
            "mp3" | "wav" | "aac" | "flac" | "ogg" | "m4a" => {
                let fallback = VideoMetadata {
                    width: 0,
                    height: 0,
                    duration_seconds: 30.0,
                    fps: 0.0,
                    codec: ext.clone(),
                    file_size_bytes: std::fs::metadata(path_ref).map(|m| m.len()).unwrap_or(0),
                };
                let meta = backend
                    .and_then(|b| b.probe_video(path_ref).ok())
                    .unwrap_or(fallback);
                (AssetKind::Audio, meta)
            }
            _ => return Err(MediaError::UnsupportedFormat(ext)),
        };

        let thumbnail_path = if let Some(dir_ref) = cache_dir {
            match kind {
                AssetKind::Video => backend.and_then(|b| {
                    let thumb_w = 160u32;
                    let thumb_h = 90u32;
                    match b.generate_thumbnail(path_ref, 0.5, thumb_w, thumb_h) {
                        Ok(rgba) if rgba.len() == (thumb_w * thumb_h * 4) as usize => {
                            let _ = std::fs::create_dir_all(dir_ref);
                            let out = dir_ref.join(format!("thumb_{}.png", id));
                            image::RgbaImage::from_raw(thumb_w, thumb_h, rgba)
                                .and_then(|img| img.save(&out).ok())
                                .map(|_| out)
                        }
                        _ => None,
                    }
                }),
                AssetKind::Image => {
                    ThumbnailGenerator::generate_image_thumbnail(path_ref, dir_ref, &id.to_string())
                        .ok()
                }
                AssetKind::Audio | AssetKind::Font => None,
            }
        } else {
            None
        };

        let proxy_path = if kind == AssetKind::Video {
            ProxyCache::default_cache().existing_proxy(path_ref, ProxyQuality::default())
        } else {
            None
        };

        Ok(RealMediaAsset {
            id,
            name: filename,
            kind,
            source_path: path_ref.to_path_buf(),
            proxy_path,
            thumbnail_path,
            metadata,
        })
    }

    /// Memastikan berkas proxy tersedia di `cache` untuk aset video melalui [`active_backend`].
    pub fn ensure_proxy(
        asset: &mut RealMediaAsset,
        cache: &ProxyCache,
        quality: ProxyQuality,
    ) -> Result<PathBuf, MediaError> {
        let backend = active_backend().ok_or_else(|| {
            MediaError::BackendUnavailable("Tidak ada MediaBackend aktif".to_string())
        })?;
        Self::ensure_proxy_with_backend(asset, cache, quality, backend.as_ref())
    }

    /// Memastikan berkas proxy tersedia di `cache` menggunakan [`MediaBackend`] eksplisit.
    pub fn ensure_proxy_with_backend(
        asset: &mut RealMediaAsset,
        cache: &ProxyCache,
        quality: ProxyQuality,
        backend: &dyn MediaBackend,
    ) -> Result<PathBuf, MediaError> {
        if asset.kind != AssetKind::Video {
            return Ok(asset.source_path.clone());
        }
        if let Some(existing) = cache.existing_proxy(&asset.source_path, quality) {
            asset.proxy_path = Some(existing.clone());
            return Ok(existing);
        }
        let out_path = cache.proxy_path_for(&asset.source_path, quality);
        backend.generate_proxy(&asset.source_path, &out_path, quality)?;
        asset.proxy_path = Some(out_path.clone());
        Ok(out_path)
    }

    /// Mengonversi [`RealMediaAsset`] menjadi [`SharedAsset`] untuk `rona-core`.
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
