//! Bridge adapter untuk Android native (`MediaExtractor` + `MediaCodec` + `MediaMuxer` + `AHardwareBuffer`).
//!
//! Dirancang agar aplikasi Jetpack Compose / Kotlin dapat mendaftarkan implementasi [`AndroidMediaBridge`]
//! via `uniffi` atau JNI ke [`crate::set_active_backend`].

use std::path::Path;
use std::sync::Arc;

use crate::{
    BackendCapabilities, BackendInfo, DecodedAudioPcm, DecodedVideoFrame, MediaBackend, MediaError,
    VideoDecodeRequest, VideoDecodeStream, VideoEncodeConfig, VideoEncodeSink, VideoMetadata,
    VideoPixelFormat,
};

/// Callback bridge lintas-bahasa (Kotlin/JNI/UniFFI) untuk Android `MediaCodec`.
pub trait AndroidMediaBridge: Send + Sync {
    fn probe_uri(&self, uri_or_path: &str) -> Result<VideoMetadata, String>;

    fn decode_frame_rgba(
        &self,
        uri_or_path: &str,
        time_secs: f64,
        width: u32,
        height: u32,
    ) -> Result<Vec<u8>, String>;

    fn open_decoder(
        &self,
        uri_or_path: &str,
        start_time_secs: f64,
        width: u32,
        height: u32,
        fps: u32,
    ) -> Result<Box<dyn VideoDecodeStream>, String>;

    fn open_encoder(
        &self,
        output_uri_or_path: &str,
        config: &VideoEncodeConfig,
    ) -> Result<Box<dyn VideoEncodeSink>, String>;

    fn decode_audio_pcm(
        &self,
        _uri_or_path: &str,
        _sample_rate: u32,
        _channels: u16,
    ) -> Result<DecodedAudioPcm, String> {
        Err("decode_audio_pcm belum diimplementasikan di AndroidMediaBridge".to_string())
    }
}

/// Implementasi [`MediaBackend`] untuk Android yang mendelegasikan seluruh decode/encode
/// ke hardware `MediaCodec` melalui [`AndroidMediaBridge`].
pub struct AndroidMediaCodecBackend {
    bridge: Arc<dyn AndroidMediaBridge>,
}

impl AndroidMediaCodecBackend {
    pub fn new(bridge: Arc<dyn AndroidMediaBridge>) -> Self {
        Self { bridge }
    }
}

impl MediaBackend for AndroidMediaCodecBackend {
    fn info(&self) -> BackendInfo {
        BackendInfo {
            id: "android-mediacodec",
            display_name: "Android MediaCodec",
            capabilities: BackendCapabilities {
                hardware_decode: true,
                hardware_encode: true,
                seekable_stream: true,
                audio_decode: true,
                proxy_transcode: false,
            },
        }
    }

    fn probe_video(&self, path: &Path) -> Result<VideoMetadata, MediaError> {
        let uri = path.to_string_lossy();
        self.bridge
            .probe_uri(&uri)
            .map_err(MediaError::BackendUnavailable)
    }

    fn decode_frame_at(
        &self,
        path: &Path,
        time_secs: f64,
        width: u32,
        height: u32,
    ) -> Result<Vec<u8>, MediaError> {
        let uri = path.to_string_lossy();
        self.bridge
            .decode_frame_rgba(&uri, time_secs, width, height)
            .map_err(MediaError::BackendUnavailable)
    }

    fn open_decode_stream(
        &self,
        request: &VideoDecodeRequest,
    ) -> Result<Box<dyn VideoDecodeStream>, MediaError> {
        let uri = request.path.to_string_lossy();
        self.bridge
            .open_decoder(
                &uri,
                request.start_time_secs,
                request.width,
                request.height,
                request.fps,
            )
            .map_err(MediaError::BackendUnavailable)
    }

    fn open_encode_sink(
        &self,
        output: &Path,
        config: &VideoEncodeConfig,
    ) -> Result<Box<dyn VideoEncodeSink>, MediaError> {
        let uri = output.to_string_lossy();
        self.bridge
            .open_encoder(&uri, config)
            .map_err(MediaError::BackendUnavailable)
    }

    fn decode_audio_pcm(
        &self,
        path: &Path,
        sample_rate: u32,
        channels: u16,
    ) -> Result<DecodedAudioPcm, MediaError> {
        let uri = path.to_string_lossy();
        self.bridge
            .decode_audio_pcm(&uri, sample_rate, channels)
            .map_err(MediaError::BackendUnavailable)
    }
}

/// Helper stream berbasis callback untuk menerima frame NV12/RGBA dari `MediaCodec` Kotlin/JNI.
pub struct CallbackDecodeStream<F>
where
    F: FnMut() -> Option<DecodedVideoFrame> + Send,
{
    pull: F,
}

impl<F> CallbackDecodeStream<F>
where
    F: FnMut() -> Option<DecodedVideoFrame> + Send,
{
    pub fn new(pull: F) -> Self {
        Self { pull }
    }
}

impl<F> VideoDecodeStream for CallbackDecodeStream<F>
where
    F: FnMut() -> Option<DecodedVideoFrame> + Send,
{
    fn next_frame(&mut self) -> Option<DecodedVideoFrame> {
        (self.pull)()
    }
}

/// Helper sink berbasis callback untuk mengirim frame NV12/RGBA ke `MediaCodec` + `MediaMuxer`.
pub struct CallbackEncodeSink<W, Fin>
where
    W: FnMut(u32, f64, &[u8], VideoPixelFormat) -> Result<(), String> + Send,
    Fin: FnOnce() -> Result<(), String> + Send,
{
    name: &'static str,
    prefers_nv12: bool,
    on_frame: W,
    on_finish: Fin,
}

impl<W, Fin> CallbackEncodeSink<W, Fin>
where
    W: FnMut(u32, f64, &[u8], VideoPixelFormat) -> Result<(), String> + Send,
    Fin: FnOnce() -> Result<(), String> + Send,
{
    pub fn new(name: &'static str, prefers_nv12: bool, on_frame: W, on_finish: Fin) -> Self {
        Self {
            name,
            prefers_nv12,
            on_frame,
            on_finish,
        }
    }
}

impl<W, Fin> VideoEncodeSink for CallbackEncodeSink<W, Fin>
where
    W: FnMut(u32, f64, &[u8], VideoPixelFormat) -> Result<(), String> + Send,
    Fin: FnOnce() -> Result<(), String> + Send,
{
    fn encoder_name(&self) -> &'static str {
        self.name
    }

    fn prefers_nv12(&self) -> bool {
        self.prefers_nv12
    }

    fn write_video_frame(
        &mut self,
        frame_index: u32,
        pts_secs: f64,
        data: &[u8],
        format: VideoPixelFormat,
    ) -> Result<(), MediaError> {
        (self.on_frame)(frame_index, pts_secs, data, format)
            .map_err(MediaError::BackendUnavailable)
    }

    fn finish(self: Box<Self>) -> Result<(), MediaError> {
        (self.on_finish)().map_err(MediaError::BackendUnavailable)
    }
}
