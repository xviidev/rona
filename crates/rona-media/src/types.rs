use std::sync::Arc;
use crate::MediaError;

/// Profil kualitas encoding video lintas-platform (dipakai oleh Windows MF, Android MediaCodec,
/// WASM WebCodecs, VideoToolbox, dan FFmpeg CLI).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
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

/// Identitas encoder video yang didukung pada seluruh target platform Rona.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VideoEncoderCodec {
    AmdAmf,
    NvidiaNvenc,
    IntelQsv,
    MediaFoundation,
    VideoToolbox,
    AndroidMediaCodec,
    WebCodecs,
    CpuLibx264,
}

impl VideoEncoderCodec {
    pub fn display_name(&self) -> &'static str {
        match self {
            Self::AmdAmf => "AMD AMF GPU Acceleration",
            Self::NvidiaNvenc => "NVIDIA NVENC GPU Acceleration",
            Self::IntelQsv => "Intel QuickSync GPU Acceleration",
            Self::MediaFoundation => "Windows MediaFoundation Acceleration",
            Self::VideoToolbox => "Apple VideoToolbox GPU Acceleration",
            Self::AndroidMediaCodec => "Android MediaCodec Hardware Acceleration",
            Self::WebCodecs => "Browser WebCodecs Hardware Acceleration",
            Self::CpuLibx264 => "CPU Multi-threaded x264",
        }
    }
}

/// Format piksel frame video yang mengalir antara dekoder/enkoder native dan `rona-render`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VideoPixelFormat {
    /// Straight RGBA8 (`width * height * 4` byte).
    Rgba8,
    /// Semi-planar NV12 (`width * height * 3 / 2` byte — Y plane `w*h` + interleaved UV plane `w*h/2`).
    Nv12 { bt709: bool, tv_range: bool },
    /// Straight BGRA8 (`width * height * 4` byte — mis. Windows Media Foundation RGB32).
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
                for px in out.chunks_exact_mut(4) {
                    px.swap(0, 2);
                }
                Some(Arc::new(out))
            }
            VideoPixelFormat::Nv12 { .. } => None,
        }
    }
}

/// Stream dekoder video lintas-platform (Windows MF `IMFSourceReader`, Android `MediaCodec`,
/// WASM `WebCodecs VideoDecoder`, atau FFmpeg CLI).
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

/// Konfigurasi sesi encoding video lintas-platform.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VideoEncodeConfig {
    pub width: u32,
    pub height: u32,
    pub fps: u32,
    pub quality: VideoQualityPreset,
    pub bitrate_bps: Option<u32>,
    pub bt709: bool,
    pub prefers_nv12: bool,
    pub audio_sample_rate: Option<u32>,
    pub audio_channels: Option<u16>,
}

impl VideoEncodeConfig {
    pub fn new(width: u32, height: u32, fps: u32) -> Self {
        let w = (width & !1).max(2);
        let h = (height & !1).max(2);
        Self {
            width: w,
            height: h,
            fps: fps.max(1),
            quality: VideoQualityPreset::High,
            bitrate_bps: None,
            bt709: w >= 1280 || h >= 720,
            prefers_nv12: true,
            audio_sample_rate: None,
            audio_channels: None,
        }
    }

    pub fn with_quality(mut self, quality: VideoQualityPreset) -> Self {
        self.quality = quality;
        self
    }

    pub fn with_audio(mut self, sample_rate: u32, channels: u16) -> Self {
        self.audio_sample_rate = Some(sample_rate);
        self.audio_channels = Some(channels);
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

/// Sink encoding video (+ audio opsional) lintas-platform tanpa ketergantungan FFmpeg CLI.
/// Diimplementasikan oleh Windows MF `IMFSinkWriter`, Android `MediaCodec` + `MediaMuxer`,
/// dan WASM `WebCodecs VideoEncoder` + `mp4-muxer`.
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
