use std::path::{Path, PathBuf};
use std::sync::Arc;

use rona_core::{AssetKind, MediaFit};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Debug, thiserror::Error)]
pub enum MediaError {
    #[error("Berkas tidak ditemukan: {0}")]
    NotFound(String),
    #[error("Format berkas '{0}' tidak didukung")]
    UnsupportedFormat(String),
    #[error("Backend media tidak tersedia: {0}")]
    BackendUnavailable(String),
    #[error("Gagal mendecode media: {0}")]
    DecodeFailed(String),
    #[error("Gagal mengencode media: {0}")]
    EncodeFailed(String),
    #[error("Gagal mendecode gambar: {0}")]
    ImageDecode(#[from] image::ImageError),
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct VideoMetadata {
    pub width: u32,
    pub height: u32,
    pub duration_seconds: f64,
    pub fps: f64,
    pub codec: String,
    pub file_size_bytes: u64,
}

impl VideoMetadata {
    pub fn formatted_meta(&self) -> String {
        format!("{}×{} • {:.0} fps", self.width, self.height, self.fps)
    }

    pub fn formatted_duration(&self) -> String {
        let total_secs = self.duration_seconds.round() as u64;
        let mins = total_secs / 60;
        let secs = total_secs % 60;
        format!("{}:{:02}", mins, secs)
    }

    pub fn formatted_filesize(&self) -> String {
        let bytes = self.file_size_bytes as f64;
        if bytes >= 1024.0 * 1024.0 * 1024.0 {
            format!("{:.1} GB", bytes / (1024.0 * 1024.0 * 1024.0))
        } else if bytes >= 1024.0 * 1024.0 {
            format!("{:.1} MB", bytes / (1024.0 * 1024.0))
        } else if bytes >= 1024.0 {
            format!("{:.0} KB", bytes / 1024.0)
        } else {
            format!("{} B", bytes)
        }
    }
}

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

/// Profil kualitas encoding video lintas-platform.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum VideoQualityPreset {
    Draft,
    Medium,
    #[default]
    High,
    Ultra,
}

impl VideoQualityPreset {
    pub fn label(self) -> &'static str {
        match self {
            Self::Draft => "Draft",
            Self::Medium => "Sedang",
            Self::High => "Tinggi",
            Self::Ultra => "Ultra",
        }
    }

    pub fn bitrate_multiplier(self) -> f64 {
        match self {
            Self::Draft => 0.45,
            Self::Medium => 0.70,
            Self::High => 1.0,
            Self::Ultra => 1.50,
        }
    }
}

/// Codec video target yang agnostik terhadap implementasi backend.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum VideoCodecKind {
    #[default]
    H264,
    Hevc,
    Vp9,
    Av1,
    Gif,
}

impl VideoCodecKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::H264 => "H.264",
            Self::Hevc => "HEVC (H.265)",
            Self::Vp9 => "VP9",
            Self::Av1 => "AV1",
            Self::Gif => "GIF",
        }
    }
}

/// Preferensi akselerasi hardware lintas-platform (agnostik backend).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum HardwareAccelPreference {
    /// Pilih akselerasi hardware bila tersedia, otomatis jatuh ke software bila tidak.
    #[default]
    Auto,
    /// Prioritaskan akselerasi hardware.
    PreferHardware,
    /// Paksa jalur software (CPU) untuk kompatibilitas atau konsistensi maksimal.
    SoftwareOnly,
}

impl HardwareAccelPreference {
    pub fn label(self) -> &'static str {
        match self {
            Self::Auto => "Otomatis",
            Self::PreferHardware => "Prioritas GPU",
            Self::SoftwareOnly => "CPU (Software)",
        }
    }
}

/// Format piksel frame video yang mengalir antara dekoder/enkoder dan `rona-render`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VideoPixelFormat {
    /// Straight RGBA8 (`width * height * 4` byte).
    Rgba8,
    /// Semi-planar NV12 (`width * height * 3 / 2` byte — Y plane `w*h` + interleaved UV plane `w*h/2`).
    Nv12 { bt709: bool, tv_range: bool },
    /// Straight BGRA8 (`width * height * 4` byte).
    Bgra8,
}

impl VideoPixelFormat {
    pub fn expected_byte_len(self, width: u32, height: u32) -> usize {
        let w = width as usize;
        let h = height as usize;
        match self {
            Self::Rgba8 | Self::Bgra8 => w.saturating_mul(h).saturating_mul(4),
            Self::Nv12 { .. } => w.saturating_mul(h).saturating_mul(3) / 2,
        }
    }
}

/// Satu frame video hasil dekode yang siap dikirim ke `rona-render` (RGBA8 atau 2-plane NV12).
#[derive(Debug, Clone)]
pub struct DecodedVideoFrame {
    pub data: Arc<Vec<u8>>,
    pub width: u32,
    pub height: u32,
    pub pts_secs: f64,
    pub format: VideoPixelFormat,
}

impl DecodedVideoFrame {
    /// Mengonversi frame ini ke RGBA8 bila format asalnya BGRA8 (zero-copy clone bila sudah RGBA8).
    pub fn into_rgba8(self) -> Option<Arc<Vec<u8>>> {
        match self.format {
            VideoPixelFormat::Rgba8 => Some(self.data),
            VideoPixelFormat::Bgra8 => {
                let mut out = (*self.data).clone();
                for px in out.as_chunks_mut::<4>().0 {
                    px.swap(0, 2);
                }
                Some(Arc::new(out))
            }
            VideoPixelFormat::Nv12 { .. } => None,
        }
    }
}

/// Permintaan pembukaan stream dekoder video.
#[derive(Debug, Clone)]
pub struct VideoDecodeRequest {
    pub path: PathBuf,
    pub start_time_secs: f64,
    pub width: u32,
    pub height: u32,
    pub fps: u32,
    pub fit: MediaFit,
    pub speed: f64,
    pub prefer_nv12: bool,
}

impl VideoDecodeRequest {
    pub fn new<P: AsRef<Path>>(path: P, width: u32, height: u32, fps: u32) -> Self {
        Self {
            path: path.as_ref().to_path_buf(),
            start_time_secs: 0.0,
            width: width.max(2),
            height: height.max(2),
            fps: fps.max(1),
            fit: MediaFit::Contain,
            speed: 1.0,
            prefer_nv12: false,
        }
    }

    pub fn with_start_time(mut self, start_time_secs: f64) -> Self {
        self.start_time_secs = start_time_secs.max(0.0);
        self
    }

    pub fn with_fit(mut self, fit: MediaFit) -> Self {
        self.fit = fit;
        self
    }

    pub fn with_speed(mut self, speed: f64) -> Self {
        self.speed = if speed.is_finite() && speed > 0.0 {
            speed.clamp(0.1, 16.0)
        } else {
            1.0
        };
        self
    }

    pub fn with_prefer_nv12(mut self, prefer_nv12: bool) -> Self {
        self.prefer_nv12 = prefer_nv12;
        self
    }
}

/// Stream dekoder video lintas-platform.
pub trait VideoDecodeStream: Send {
    /// Mengembalikan frame berikutnya (RGBA8 atau NV12), atau `None` saat EOF.
    fn next_frame(&mut self) -> Option<DecodedVideoFrame>;

    /// Mencari posisi waktu (detik) bila backend mendukung seek in-place.
    fn seek(&mut self, _time_secs: f64) -> Result<(), MediaError> {
        Err(MediaError::BackendUnavailable(
            "seek tidak didukung oleh stream dekoder ini".to_string(),
        ))
    }
}

/// Hasil dekode audio dalam format PCM float32 interleaved (`[-1.0, 1.0]`).
#[derive(Debug, Clone)]
pub struct DecodedAudioPcm {
    pub sample_rate: u32,
    pub channels: u16,
    pub samples: Vec<f32>,
}

impl DecodedAudioPcm {
    pub fn frame_count(&self) -> usize {
        let ch = self.channels.max(1) as usize;
        self.samples.len() / ch
    }

    pub fn duration_seconds(&self) -> f64 {
        if self.sample_rate == 0 {
            return 0.0;
        }
        self.frame_count() as f64 / self.sample_rate as f64
    }
}

/// Konfigurasi sesi encoding video lintas-platform.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VideoEncodeConfig {
    pub width: u32,
    pub height: u32,
    pub fps: u32,
    pub codec: VideoCodecKind,
    pub quality: VideoQualityPreset,
    pub hardware_accel: HardwareAccelPreference,
    pub bitrate_bps: Option<u32>,
    pub bt709: bool,
    pub prefers_nv12: bool,
    pub audio_sample_rate: Option<u32>,
    pub audio_channels: Option<u16>,
    pub audio_bitrate_bps: Option<u32>,
}

impl VideoEncodeConfig {
    pub fn new(width: u32, height: u32, fps: u32) -> Self {
        let w = (width & !1).max(2);
        let h = (height & !1).max(2);
        Self {
            width: w,
            height: h,
            fps: fps.max(1),
            codec: VideoCodecKind::H264,
            quality: VideoQualityPreset::High,
            hardware_accel: HardwareAccelPreference::Auto,
            bitrate_bps: None,
            bt709: w >= 1280 || h >= 720,
            prefers_nv12: true,
            audio_sample_rate: None,
            audio_channels: None,
            audio_bitrate_bps: None,
        }
    }

    pub fn with_codec(mut self, codec: VideoCodecKind) -> Self {
        self.codec = codec;
        if codec == VideoCodecKind::Gif {
            self.prefers_nv12 = false;
        }
        self
    }

    pub fn with_quality(mut self, quality: VideoQualityPreset) -> Self {
        self.quality = quality;
        self
    }

    pub fn with_hardware_accel(mut self, pref: HardwareAccelPreference) -> Self {
        self.hardware_accel = pref;
        self
    }

    pub fn with_audio(mut self, sample_rate: u32, channels: u16) -> Self {
        self.audio_sample_rate = Some(sample_rate);
        self.audio_channels = Some(channels);
        self
    }

    pub fn with_audio_bitrate(mut self, bitrate_bps: u32) -> Self {
        self.audio_bitrate_bps = Some(bitrate_bps.max(32_000));
        self
    }

    /// Menghitung target bitrate video (bps) proporsional resolusi × preset kualitas.
    pub fn resolved_bitrate_bps(&self) -> u32 {
        if let Some(bps) = self.bitrate_bps {
            return bps.max(500_000);
        }
        let pixels = (self.width as u64) * (self.height as u64);
        let base_mbps = if pixels >= 3840 * 2160 {
            38.0
        } else if pixels >= 2560 * 1440 {
            26.0
        } else if pixels >= 1920 * 1080 {
            18.0
        } else {
            10.0
        };
        let fps_scale = if self.fps >= 50 { 1.35 } else { 1.0 };
        ((base_mbps * self.quality.bitrate_multiplier() * fps_scale) * 1_000_000.0)
            .round()
            .clamp(1_000_000.0, 120_000_000.0) as u32
    }
}

/// Sink encoding video (+ audio opsional) lintas-platform.
pub trait VideoEncodeSink: Send {
    fn encoder_name(&self) -> &'static str;

    fn prefers_nv12(&self) -> bool {
        true
    }

    fn write_video_frame(
        &mut self,
        frame_index: u32,
        pts_secs: f64,
        data: &[u8],
        format: VideoPixelFormat,
    ) -> Result<(), MediaError>;

    fn write_audio_pcm(
        &mut self,
        _pts_secs: f64,
        _interleaved_f32: &[f32],
    ) -> Result<(), MediaError> {
        Ok(())
    }

    fn finish(self: Box<Self>) -> Result<(), MediaError>;
}
