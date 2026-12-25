use std::path::Path;

use crate::proxy::ProxyQuality;
use crate::types::{
    DecodedAudioPcm, MediaError, VideoDecodeRequest, VideoDecodeStream, VideoEncodeConfig,
    VideoEncodeSink, VideoMetadata,
};

/// Kapabilitas yang didukung oleh suatu implementasi [`MediaBackend`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct BackendCapabilities {
    pub hardware_decode: bool,
    pub hardware_encode: bool,
    pub seekable_stream: bool,
    pub audio_decode: bool,
    pub proxy_transcode: bool,
}

/// Metadata deskriptif suatu implementasi [`MediaBackend`] untuk inspeksi & UI.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BackendInfo {
    pub id: &'static str,
    pub display_name: &'static str,
    pub capabilities: BackendCapabilities,
}

/// Kontrak tunggal lintas-platform untuk probing, decoding, encoding, audio PCM, dan proxy media.
///
/// Seluruh kode inti Rona (`rona-media`, `rona-studio`, `evetry-studio`) hanya berinteraksi melalui trait ini
/// sehingga implementasi backend dapat diganti secara bebas antar platform (desktop, Android, Web).
pub trait MediaBackend: Send + Sync {
    /// Identitas dan kapabilitas backend.
    fn info(&self) -> BackendInfo;

    /// ID singkat backend (mis. `"ffmpeg-native"`, `"android-mediacodec"`, `"wasm-webcodecs"`).
    fn name(&self) -> &str {
        self.info().id
    }

    /// Ringkasan kapabilitas backend.
    fn capabilities(&self) -> BackendCapabilities {
        self.info().capabilities
    }

    fn supports_hardware_decode(&self) -> bool {
        self.capabilities().hardware_decode
    }

    fn supports_hardware_encode(&self) -> bool {
        self.capabilities().hardware_encode
    }

    /// Membaca metadata video/audio dari berkas.
    fn probe_video(&self, path: &Path) -> Result<VideoMetadata, MediaError>;

    /// Mendecode satu frame RGBA8 berukuran `width x height` pada `time_secs`.
    fn decode_frame_at(
        &self,
        path: &Path,
        time_secs: f64,
        width: u32,
        height: u32,
    ) -> Result<Vec<u8>, MediaError>;

    /// Menghasilkan buffer RGBA8 thumbnail berukuran `width x height`.
    fn generate_thumbnail(
        &self,
        path: &Path,
        time_secs: f64,
        width: u32,
        height: u32,
    ) -> Result<Vec<u8>, MediaError> {
        self.decode_frame_at(path, time_secs, width, height)
            .or_else(|err| {
                if time_secs > 0.0 {
                    self.decode_frame_at(path, 0.0, width, height)
                } else {
                    Err(err)
                }
            })
    }

    /// Membuka stream dekoder video berurutan (RGBA8 atau NV12).
    fn open_decode_stream(
        &self,
        request: &VideoDecodeRequest,
    ) -> Result<Box<dyn VideoDecodeStream>, MediaError> {
        let _ = request;
        Err(MediaError::BackendUnavailable(format!(
            "open_decode_stream tidak didukung oleh backend '{}'",
            self.name()
        )))
    }

    /// Membuka sink encoding video (+ audio opsional).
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

    /// Mendecode seluruh track audio dari berkas video/audio menjadi PCM f32 interleaved.
    fn decode_audio_pcm(
        &self,
        path: &Path,
        sample_rate: u32,
        channels: u16,
    ) -> Result<DecodedAudioPcm, MediaError> {
        let _ = (path, sample_rate, channels);
        Err(MediaError::BackendUnavailable(format!(
            "decode_audio_pcm tidak didukung oleh backend '{}'",
            self.name()
        )))
    }

    /// Menghasilkan berkas video proxy ringan untuk pratinjau mulus.
    fn generate_proxy(
        &self,
        source: &Path,
        output: &Path,
        quality: ProxyQuality,
    ) -> Result<(), MediaError> {
        let _ = (source, output, quality);
        Err(MediaError::BackendUnavailable(format!(
            "generate_proxy tidak didukung oleh backend '{}'",
            self.name()
        )))
    }
}
