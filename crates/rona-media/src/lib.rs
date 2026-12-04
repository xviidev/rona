pub mod backends;
#[cfg(feature = "ffmpeg-cli")]
pub mod decoder;
#[cfg(feature = "ffmpeg-cli")]
pub mod encoder;
pub mod probe;
pub mod proxy;
pub mod thumbnail;
pub mod types;

use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock, RwLock};
use rona_core::{AssetKind, MediaFit, SharedAsset};
use uuid::Uuid;

pub use backends::{
    is_windows_mf_compiled, AndroidMediaBridge, AndroidMediaCodecBackend, MemoryVideoFrameQueue,
    WebCodecsBackend, WebCodecsBridge, WindowsMediaFoundationBackend,
};
#[cfg(feature = "ffmpeg-cli")]
pub use decoder::VideoDecoder;
pub use probe::{VideoMetadata, VideoProbe};
pub use proxy::{ProxyCache, ProxyQuality};
pub use thumbnail::ThumbnailGenerator;
pub use types::{
    DecodedVideoFrame, VideoDecodeStream, VideoEncodeConfig, VideoEncodeSink, VideoEncoderCodec,
    VideoPixelFormat, VideoQualityPreset,
};

#[derive(Debug, Clone)]
pub struct RealMediaAsset {
    pub id: Uuid,
    pub name: String,
    pub kind: AssetKind,
    pub source_path: PathBuf,
    /// Berkas proxy ringan untuk pratinjau real-time (ekspor tetap selalu memakai `source_path`).
    pub proxy_path: Option<PathBuf>,
    pub thumbnail_path: Option<PathBuf>,
    pub metadata: VideoMetadata,
}

impl RealMediaAsset {
    /// Mengembalikan path terbaik untuk pratinjau: proxy apabila `use_proxy` aktif dan berkasnya ada,
    /// selain itu kembali ke `source_path` asli.
    pub fn playback_path(&self, use_proxy: bool) -> &PathBuf {
        if use_proxy {
            if let Some(ref p) = self.proxy_path {
                if p.exists() {
                    return p;
                }
            }
        }
        &self.source_path
    }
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

    /// Menghasilkan berkas video proxy ringan (H.264 intra-friendly) untuk pratinjau mulus.
    fn generate_proxy(
        &self,
        source: &Path,
        output: &Path,
        quality: ProxyQuality,
    ) -> Result<(), MediaError> {
        let _ = (source, output, quality);
        Err(MediaError::BackendUnavailable(
            "generate_proxy tidak didukung oleh backend ini".to_string(),
        ))
    }

    /// Menandakan apakah backend ini memakai dekode hardware native (Windows MF, Android MediaCodec, WebCodecs).
    fn supports_hardware_decode(&self) -> bool {
        false
    }

    /// Menandakan apakah backend ini memakai enkoder hardware native.
    fn supports_hardware_encode(&self) -> bool {
        false
    }

    /// Membuka stream dekoder video berurutan (NV12 atau RGBA8) tanpa FFmpeg CLI.
    #[allow(clippy::too_many_arguments)]
    fn open_decode_stream(
        &self,
        path: &Path,
        start_time_secs: f64,
        width: u32,
        height: u32,
        fps: u32,
        fit: MediaFit,
    ) -> Result<Box<dyn VideoDecodeStream>, MediaError> {
        let _ = (path, start_time_secs, width, height, fps, fit);
        Err(MediaError::BackendUnavailable(format!(
            "open_decode_stream tidak didukung oleh backend '{}'",
            self.name()
        )))
    }

    /// Membuka sink encoding video native (MP4/H.264/HEVC/WebM) tanpa FFmpeg CLI.
    fn open_encode_sink(
        &self,
        output: &Path,
        config: &VideoEncodeConfig,
    ) -> Result<Box<dyn VideoEncodeSink>, MediaError> {
        let _ = (output, config);
        Err(MediaError::BackendUnavailable(format!(
            "open_encode_sink tidak didukung oleh backend '{}'",
            self.name()
        )))
    }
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

    fn generate_proxy(
        &self,
        source: &Path,
        output: &Path,
        quality: ProxyQuality,
    ) -> Result<(), MediaError> {
        if !source.exists() {
            return Err(MediaError::NotFound(source.to_string_lossy().to_string()));
        }
        if let Some(parent) = output.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let short_side = quality.max_short_side();
        let scale_filter = format!(
            "scale='if(gt(iw,ih),-2,min(iw,{s}))':'if(gt(iw,ih),min(ih,{s}),-2)'",
            s = short_side
        );
        let status = std::process::Command::new("ffmpeg")
            .args([
                "-y",
                "-v",
                "error",
                "-i",
            ])
            .arg(source)
            .args([
                "-vf",
                &scale_filter,
                "-c:v",
                "libx264",
                "-preset",
                "ultrafast",
                "-crf",
                &quality.crf().to_string(),
                "-g",
                "15",
                "-pix_fmt",
                "yuv420p",
                "-c:a",
                "aac",
                "-b:a",
                "128k",
                "-movflags",
                "+faststart",
            ])
            .arg(output)
            .status()?;
        if !status.success() {
            return Err(MediaError::BackendUnavailable(format!(
                "ffmpeg gagal membuat proxy (status {:?})",
                status.code()
            )));
        }
        Ok(())
    }
}

/// Returns the default platform [`MediaBackend`].
///
/// When the `ffmpeg-cli` feature is enabled (default), returns
/// `Some(Box::new(FfmpegCliBackend))`. Otherwise returns `None` so mobile
/// targets (e.g., Android `MediaCodec`) can plug in their own backend.
static PLATFORM_BACKEND: OnceLock<RwLock<Option<Arc<dyn MediaBackend>>>> = OnceLock::new();

fn platform_backend_slot() -> &'static RwLock<Option<Arc<dyn MediaBackend>>> {
    PLATFORM_BACKEND.get_or_init(|| RwLock::new(None))
}

/// Mendaftarkan backend media native platform aktif (misalnya Android `MediaCodec`,
/// Browser `WebCodecs`, Apple `VideoToolbox`, atau Windows `MediaFoundation`).
pub fn set_platform_backend(backend: Arc<dyn MediaBackend>) {
    if let Ok(mut guard) = platform_backend_slot().write() {
        *guard = Some(backend);
    }
}

/// Menghapus backend platform kustom yang terdaftar (kembali ke `default_backend()`).
pub fn clear_platform_backend() {
    if let Ok(mut guard) = platform_backend_slot().write() {
        *guard = None;
    }
}

/// Mengembalikan backend media aktif: prioritas backend yang didaftarkan via [`set_platform_backend`],
/// lalu fallback ke [`default_backend`].
pub fn active_backend() -> Option<Arc<dyn MediaBackend>> {
    if let Ok(guard) = platform_backend_slot().read() {
        if let Some(ref b) = *guard {
            return Some(Arc::clone(b));
        }
    }
    default_backend().map(Arc::from)
}

/// Returns the default platform [`MediaBackend`].
///
/// Prioritizes native Windows Media Foundation when compiled on Windows with `windows-mf`
/// (and without `ffmpeg-cli`), falls back to [`FfmpegCliBackend`] when `ffmpeg-cli` is enabled,
/// and returns `None` on mobile/WASM targets until [`set_platform_backend`] is called.
pub fn default_backend() -> Option<Box<dyn MediaBackend>> {
    #[cfg(all(target_os = "windows", feature = "windows-mf", not(feature = "ffmpeg-cli")))]
    {
        Some(Box::new(WindowsMediaFoundationBackend))
    }
    #[cfg(feature = "ffmpeg-cli")]
    {
        Some(Box::new(FfmpegCliBackend))
    }
    #[cfg(not(any(feature = "ffmpeg-cli", all(target_os = "windows", feature = "windows-mf"))))]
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

    /// Memastikan berkas proxy tersedia di `cache` untuk aset video melalui `default_backend()`.
    pub fn ensure_proxy(
        asset: &mut RealMediaAsset,
        cache: &ProxyCache,
        quality: ProxyQuality,
    ) -> Result<PathBuf, MediaError> {
        if asset.kind != AssetKind::Video {
            return Ok(asset.source_path.clone());
        }
        if let Some(existing) = cache.existing_proxy(&asset.source_path, quality) {
            asset.proxy_path = Some(existing.clone());
            return Ok(existing);
        }
        let backend = default_backend().ok_or_else(|| {
            MediaError::BackendUnavailable("Tidak ada MediaBackend aktif".to_string())
        })?;
        let out_path = cache.proxy_path_for(&asset.source_path, quality);
        backend.generate_proxy(&asset.source_path, &out_path, quality)?;
        asset.proxy_path = Some(out_path.clone());
        Ok(out_path)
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
            proxy_path: None,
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

#[cfg(test)]
mod stage3_backend_tests {
    use super::*;
    use crate::backends::wasm_webcodecs::InMemoryEncodeSink;
    use crate::backends::android_mediacodec::{CallbackDecodeStream, CallbackEncodeSink};
    use std::sync::atomic::{AtomicBool, Ordering};

    struct MockWebCodecsBridge {
        queue: MemoryVideoFrameQueue,
        sink_log: Arc<std::sync::Mutex<Vec<(u32, f64, usize, VideoPixelFormat)>>>,
    }

    impl WebCodecsBridge for MockWebCodecsBridge {
        fn probe_asset_key(&self, _key: &str) -> Result<VideoMetadata, String> {
            Ok(VideoMetadata {
                width: 1920,
                height: 1080,
                duration_seconds: 5.0,
                fps: 30.0,
                codec: "avc1".to_string(),
                file_size_bytes: 12345,
            })
        }

        fn open_video_decoder(
            &self,
            _key: &str,
            _start_time_secs: f64,
            _width: u32,
            _height: u32,
            _fps: u32,
        ) -> Result<Box<dyn VideoDecodeStream>, String> {
            Ok(Box::new(self.queue.clone()))
        }

        fn open_video_encoder(
            &self,
            _output_key: &str,
            config: &VideoEncodeConfig,
        ) -> Result<Box<dyn VideoEncodeSink>, String> {
            let (sink, _log) = InMemoryEncodeSink::new(config.prefers_nv12);
            // Share our test log
            Ok(Box::new(InMemoryEncodeSink {
                frames_written: Arc::clone(&self.sink_log),
                prefers_nv12: sink.prefers_nv12(),
            }))
        }
    }

    #[test]
    fn wasm_webcodecs_backend_probe_stream_and_encode_sink_work_without_fs() {
        let q = MemoryVideoFrameQueue::new();
        q.push_frame(DecodedVideoFrame {
            data: Arc::new(vec![128u8; 16 * 16 * 3 / 2]),
            width: 16,
            height: 16,
            pts_secs: 0.0,
            format: VideoPixelFormat::Nv12 {
                bt709: false,
                tv_range: true,
            },
        });
        let sink_log = Arc::new(std::sync::Mutex::new(Vec::new()));
        let backend: Arc<dyn MediaBackend> = Arc::new(WebCodecsBackend::new(Arc::new(
            MockWebCodecsBridge {
                queue: q,
                sink_log: Arc::clone(&sink_log),
            },
        )));

        assert_eq!(backend.name(), "wasm-webcodecs");
        assert!(backend.supports_hardware_decode());
        assert!(backend.supports_hardware_encode());

        let meta = backend.probe_video(Path::new("virtual://clip.mp4")).unwrap();
        assert_eq!((meta.width, meta.height), (1920, 1080));

        let mut stream = backend
            .open_decode_stream(Path::new("virtual://clip.mp4"), 0.0, 16, 16, 30, MediaFit::Contain)
            .unwrap();
        let f = stream.next_frame().unwrap();
        assert!(matches!(f.format, VideoPixelFormat::Nv12 { .. }));
        assert!(stream.next_frame().is_none());

        let cfg = VideoEncodeConfig::new(1920, 1080, 60).with_quality(VideoQualityPreset::High);
        assert!(cfg.resolved_bitrate_bps() >= 20_000_000);
        let mut sink = backend
            .open_encode_sink(Path::new("virtual://out.mp4"), &cfg)
            .unwrap();
        let nv12 = vec![16u8; 16 * 16 * 3 / 2];
        sink.write_video_frame(
            0,
            0.0,
            &nv12,
            VideoPixelFormat::Nv12 {
                bt709: true,
                tv_range: true,
            },
        )
        .unwrap();
        sink.finish().unwrap();

        let entries = sink_log.lock().unwrap();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].0, 0);
        assert_eq!(entries[0].2, 16 * 16 * 3 / 2);
    }

    #[test]
    fn android_mediacodec_callback_stream_and_sink_roundtrip() {
        let mut emitted = false;
        let mut dec = CallbackDecodeStream::new(move || {
            if emitted {
                return None;
            }
            emitted = true;
            Some(DecodedVideoFrame {
                data: Arc::new(vec![255u8; 8 * 8 * 4]),
                width: 8,
                height: 8,
                pts_secs: 0.033,
                format: VideoPixelFormat::Bgra8,
            })
        });
        let frame = dec.next_frame().unwrap();
        assert!(frame.into_rgba8().is_some());
        assert!(dec.next_frame().is_none());

        let finished = Arc::new(AtomicBool::new(false));
        let fin_clone = Arc::clone(&finished);
        let mut sink: Box<dyn VideoEncodeSink> = Box::new(CallbackEncodeSink::new(
            "Android MediaCodec",
            true,
            |_idx, _pts, data, _fmt| {
                if data.is_empty() {
                    Err("empty".into())
                } else {
                    Ok(())
                }
            },
            move || {
                fin_clone.store(true, Ordering::SeqCst);
                Ok(())
            },
        ));
        assert!(sink.prefers_nv12());
        sink.write_video_frame(0, 0.0, &[1, 2, 3], VideoPixelFormat::Rgba8)
            .unwrap();
        sink.finish().unwrap();
        assert!(finished.load(Ordering::SeqCst));
    }

    #[test]
    fn platform_backend_registry_overrides_and_clears_cleanly() {
        clear_platform_backend();
        let q = MemoryVideoFrameQueue::new();
        let log = Arc::new(std::sync::Mutex::new(Vec::new()));
        let web_backend: Arc<dyn MediaBackend> = Arc::new(WebCodecsBackend::new(Arc::new(
            MockWebCodecsBridge {
                queue: q,
                sink_log: log,
            },
        )));
        set_platform_backend(web_backend);
        assert_eq!(active_backend().unwrap().name(), "wasm-webcodecs");
        clear_platform_backend();
    }
}
