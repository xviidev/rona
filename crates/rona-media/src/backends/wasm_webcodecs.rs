//! Bridge adapter untuk Browser WebAssembly (`WebCodecs VideoDecoder` + `VideoEncoder` + WebGPU).
//!
//! 100% bebas akses filesystem (`std::fs`) dan aman dikompilasi ke `wasm32-unknown-unknown`.

use crate::{
    DecodedVideoFrame, MediaBackend, MediaError, VideoDecodeStream, VideoEncodeConfig,
    VideoEncodeSink, VideoMetadata, VideoPixelFormat,
};
use rona_core::MediaFit;
use std::collections::VecDeque;
use std::path::Path;
use std::sync::{Arc, Mutex};

/// Antrean frame in-memory untuk pertukaran frame antara JS `WebCodecs VideoDecoder`
/// dan pipeline render `rona-render` di WebAssembly.
#[derive(Clone, Default)]
pub struct MemoryVideoFrameQueue {
    inner: Arc<Mutex<VecDeque<DecodedVideoFrame>>>,
}

impl MemoryVideoFrameQueue {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn push_frame(&self, frame: DecodedVideoFrame) {
        if let Ok(mut q) = self.inner.lock() {
            q.push_back(frame);
        }
    }

    pub fn len(&self) -> usize {
        self.inner.lock().map(|q| q.len()).unwrap_or(0)
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

impl VideoDecodeStream for MemoryVideoFrameQueue {
    fn next_frame(&mut self) -> Option<DecodedVideoFrame> {
        self.inner.lock().ok()?.pop_front()
    }
}

/// Bridge lintas-bahasa (JS / `wasm-bindgen`) untuk WebCodecs API di browser.
pub trait WebCodecsBridge: Send + Sync {
    fn probe_asset_key(&self, key: &str) -> Result<VideoMetadata, String>;

    fn open_video_decoder(
        &self,
        key: &str,
        start_time_secs: f64,
        width: u32,
        height: u32,
        fps: u32,
    ) -> Result<Box<dyn VideoDecodeStream>, String>;

    fn open_video_encoder(
        &self,
        output_key: &str,
        config: &VideoEncodeConfig,
    ) -> Result<Box<dyn VideoEncodeSink>, String>;
}

/// Implementasi [`MediaBackend`] untuk WebAssembly berbasis Browser WebCodecs API.
pub struct WebCodecsBackend {
    bridge: Arc<dyn WebCodecsBridge>,
}

impl WebCodecsBackend {
    pub fn new(bridge: Arc<dyn WebCodecsBridge>) -> Self {
        Self { bridge }
    }
}

impl MediaBackend for WebCodecsBackend {
    fn name(&self) -> &str {
        "wasm-webcodecs"
    }

    fn supports_hardware_decode(&self) -> bool {
        true
    }

    fn supports_hardware_encode(&self) -> bool {
        true
    }

    fn probe_video(&self, path: &Path) -> Result<VideoMetadata, MediaError> {
        let key = path.to_string_lossy();
        self.bridge
            .probe_asset_key(&key)
            .map_err(MediaError::BackendUnavailable)
    }

    fn decode_frame_at(
        &self,
        path: &Path,
        time_secs: f64,
        width: u32,
        height: u32,
    ) -> Result<Vec<u8>, MediaError> {
        let mut stream = self.open_decode_stream(path, time_secs, width, height, 30, MediaFit::Contain)?;
        let frame = stream.next_frame().ok_or_else(|| {
            MediaError::BackendUnavailable("WebCodecs decoder tidak mengembalikan frame".to_string())
        })?;
        frame
            .into_rgba8()
            .map(|arc| (*arc).clone())
            .ok_or_else(|| MediaError::UnsupportedFormat("Format frame WebCodecs bukan RGBA8".to_string()))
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
        let key = path.to_string_lossy();
        self.bridge
            .open_video_decoder(&key, start_time_secs, width, height, fps)
            .map_err(MediaError::BackendUnavailable)
    }

    fn open_encode_sink(
        &self,
        output: &Path,
        config: &VideoEncodeConfig,
    ) -> Result<Box<dyn VideoEncodeSink>, MediaError> {
        let key = output.to_string_lossy();
        self.bridge
            .open_video_encoder(&key, config)
            .map_err(MediaError::BackendUnavailable)
    }
}

/// Sink in-memory untuk pengujian dan jalur ekspor browser yang menampung frame mentah sebelum dimux.
pub struct InMemoryEncodeSink {
    pub frames_written: Arc<Mutex<Vec<(u32, f64, usize, VideoPixelFormat)>>>,
    pub prefers_nv12: bool,
}

impl InMemoryEncodeSink {
    pub fn new(prefers_nv12: bool) -> (Self, Arc<Mutex<Vec<(u32, f64, usize, VideoPixelFormat)>>>) {
        let log = Arc::new(Mutex::new(Vec::new()));
        (
            Self {
                frames_written: Arc::clone(&log),
                prefers_nv12,
            },
            log,
        )
    }
}

impl VideoEncodeSink for InMemoryEncodeSink {
    fn encoder_name(&self) -> &'static str {
        "WebCodecs / InMemory Sink"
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
        if let Ok(mut guard) = self.frames_written.lock() {
            guard.push((frame_index, pts_secs, data.len(), format));
        }
        Ok(())
    }

    fn finish(self: Box<Self>) -> Result<(), MediaError> {
        Ok(())
    }
}
