//! Implementasi [`MediaBackend`] berbasis library C FFmpeg in-process (`ffmpeg-next`).
//!
//! Seluruh detail FFmpeg (`libavformat`, `libavcodec`, `libswscale`, `libswresample`)
//! terisolasi penuh di dalam modul ini dan tidak pernah bocor ke kode inti Rona.

mod audio;
pub mod decode;
mod encode;
pub mod probe;
mod proxy;

use std::path::Path;
use std::sync::Once;

use crate::{
    BackendCapabilities, BackendInfo, DecodedAudioPcm, HardwareAccelPreference, MediaBackend,
    MediaError, ProxyQuality, VideoDecodeRequest, VideoDecodeStream, VideoEncodeConfig,
    VideoEncodeSink, VideoMetadata,
};

static FFMPEG_INIT: Once = Once::new();

pub(crate) fn ensure_initialized() -> Result<(), MediaError> {
    let mut init_err: Option<String> = None;
    FFMPEG_INIT.call_once(|| {
        if let Err(e) = ffmpeg_next::init() {
            init_err = Some(format!("Gagal inisialisasi FFmpeg: {e}"));
        } else {
            ffmpeg_next::log::set_level(ffmpeg_next::log::Level::Error);
        }
    });
    if let Some(err) = init_err {
        return Err(MediaError::BackendUnavailable(err));
    }
    Ok(())
}

/// Konfigurasi runtime untuk [`FfmpegBackend`].
#[derive(Debug, Clone)]
pub struct FfmpegConfig {
    pub hardware_accel: HardwareAccelPreference,
    pub decode_threads: usize,
}

impl Default for FfmpegConfig {
    fn default() -> Self {
        Self {
            hardware_accel: HardwareAccelPreference::Auto,
            decode_threads: 0, // 0 = auto sesuai core CPU
        }
    }
}

/// Backend media desktop berbasis `ffmpeg-next` (in-process, tanpa spawn proses eksternal).
#[derive(Debug, Clone, Default)]
pub struct FfmpegBackend {
    config: FfmpegConfig,
}

impl FfmpegBackend {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn with_config(config: FfmpegConfig) -> Self {
        Self { config }
    }

    pub fn config(&self) -> &FfmpegConfig {
        &self.config
    }
}

impl MediaBackend for FfmpegBackend {
    fn info(&self) -> BackendInfo {
        let hw_encode = self.config.hardware_accel != HardwareAccelPreference::SoftwareOnly
            && encode::has_hardware_h264_encoder();
        BackendInfo {
            id: "ffmpeg-native",
            display_name: "FFmpeg Native (In-Process)",
            capabilities: BackendCapabilities {
                hardware_decode: false,
                hardware_encode: hw_encode,
                seekable_stream: true,
                audio_decode: true,
                proxy_transcode: true,
            },
        }
    }

    fn probe_video(&self, path: &Path) -> Result<VideoMetadata, MediaError> {
        ensure_initialized()?;
        probe::probe_video(path)
    }

    fn decode_frame_at(
        &self,
        path: &Path,
        time_secs: f64,
        width: u32,
        height: u32,
    ) -> Result<Vec<u8>, MediaError> {
        ensure_initialized()?;
        decode::decode_frame_at(path, time_secs, width, height, self.config.decode_threads)
    }

    fn open_decode_stream(
        &self,
        request: &VideoDecodeRequest,
    ) -> Result<Box<dyn VideoDecodeStream>, MediaError> {
        ensure_initialized()?;
        let stream = decode::FfmpegDecodeStream::open(request, self.config.decode_threads)?;
        Ok(Box::new(stream))
    }

    fn open_encode_sink(
        &self,
        output: &Path,
        config: &VideoEncodeConfig,
    ) -> Result<Box<dyn VideoEncodeSink>, MediaError> {
        ensure_initialized()?;
        let mut resolved = config.clone();
        if resolved.hardware_accel == HardwareAccelPreference::Auto
            && self.config.hardware_accel != HardwareAccelPreference::Auto
        {
            resolved.hardware_accel = self.config.hardware_accel;
        }
        encode::open_sink(output, &resolved)
    }

    fn decode_audio_pcm(
        &self,
        path: &Path,
        sample_rate: u32,
        channels: u16,
    ) -> Result<DecodedAudioPcm, MediaError> {
        ensure_initialized()?;
        audio::decode_audio_pcm(path, sample_rate, channels)
    }

    fn generate_proxy(
        &self,
        source: &Path,
        output: &Path,
        quality: ProxyQuality,
    ) -> Result<(), MediaError> {
        ensure_initialized()?;
        proxy::generate_proxy(self, source, output, quality)
    }
}
