//! Bridge adapter untuk Android native (`MediaExtractor` + `MediaCodec` + `MediaMuxer` + `AHardwareBuffer`).
//!
//! Dirancang agar app Jetpack Compose / Kotlin dapat mendaftarkan implementasi [`AndroidMediaBridge`]
//! via `uniffi` atau JNI ke [`crate::set_platform_backend`] tanpa menyertakan FFmpeg sama sekali.

use crate::{
    DecodedVideoFrame, MediaBackend, MediaError, VideoDecodeStream, VideoEncodeConfig,
    VideoEncodeSink, VideoMetadata, VideoPixelFormat,
};
use rona_core::MediaFit;
use std::path::Path;
use std::sync::Arc;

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
    fn name(&self) -> &str {
        "android-mediacodec"
    }

    fn supports_hardware_decode(&self) -> bool {
        true
    }

    fn supports_hardware_encode(&self) -> bool {
        true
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

    fn generate_thumbnail(
        &self,
        path: &Path,
        time_secs: f64,
        width: u32,
        height: u32,
    ) -> Result<Vec<u8>, MediaError> {
        self.decode_frame_at(path, time_secs, width, height)
    }

    fn open_decode_stream(
        &self,
        path: &Path,
        start_time_secs: f64,
        width: u32,
        height: u32,
        fps: u32,
        _fit: MediaFit,
    ) -> Result<Box<dyn VideoDecodeStream>, MediaError> {
        let uri = path.to_string_lossy();
        self.bridge
            .open_decoder(&uri, start_time_secs, width, height, fps)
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
}

/// Helper stream berbasis antrean memori untuk menerima frame NV12/RGBA dari `MediaCodec` Kotlin/JNI.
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
