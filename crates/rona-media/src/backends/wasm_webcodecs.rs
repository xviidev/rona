//! Bridge adapter untuk Browser WebAssembly (`WebCodecs VideoDecoder` + `VideoEncoder` + WebGPU).
//!
//! 100% bebas akses filesystem (`std::fs`) dan aman dikompilasi ke `wasm32-unknown-unknown`.

use std::collections::VecDeque;
use std::path::Path;
use std::sync::{Arc, Mutex};

use crate::{
    BackendCapabilities, BackendInfo, DecodedVideoFrame, MediaBackend, MediaError,
    VideoDecodeRequest, VideoDecodeStream, VideoEncodeConfig, VideoEncodeSink, VideoMetadata,
    VideoPixelFormat,
};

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
    fn info(&self) -> BackendInfo {
        BackendInfo {
            id: "wasm-webcodecs",
            display_name: "Browser WebCodecs (Mediabunny Zero-CPU)",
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
        let req = VideoDecodeRequest::new(path, width, height, 30).with_start_time(time_secs);
        let mut stream = self.open_decode_stream(&req)?;
        let frame = stream.next_frame().ok_or_else(|| {
            MediaError::BackendUnavailable("WebCodecs decoder tidak mengembalikan frame".to_string())
        })?;
        frame
            .into_rgba8()
            .map(|arc| (*arc).clone())
            .ok_or_else(|| {
                MediaError::UnsupportedFormat("Format frame WebCodecs bukan RGBA8".to_string())
            })
    }

    fn open_decode_stream(
        &self,
        request: &VideoDecodeRequest,
    ) -> Result<Box<dyn VideoDecodeStream>, MediaError> {
        let key = request.path.to_string_lossy();
        self.bridge
            .open_video_decoder(
                &key,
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
        let key = output.to_string_lossy();
        self.bridge
            .open_video_encoder(&key, config)
            .map_err(MediaError::BackendUnavailable)
    }
}

/// Log frame tertulis in-memory: `(frame_index, timestamp_secs, byte_len, pixel_format)`.
pub type WrittenFrameLog = Arc<Mutex<Vec<(u32, f64, usize, VideoPixelFormat)>>>;

/// Sink in-memory untuk pengujian dan jalur ekspor browser yang menampung frame mentah sebelum dimux.
pub struct InMemoryEncodeSink {
    pub frames_written: WrittenFrameLog,
    pub prefers_nv12: bool,
}

impl InMemoryEncodeSink {
    pub fn new(prefers_nv12: bool) -> (Self, WrittenFrameLog) {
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

/// Deskriptor handoff zero-CPU untuk frame video yang telah di-decode Mediabunny/WebCodecs
/// dan di-blit langsung ke `wgpu::Texture` (`GpuExternalFrameStore`) di VRAM.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WebGpuFrameTicket {
    pub asset_id: uuid::Uuid,
    pub pts_secs: f64,
    pub width: u32,
    pub height: u32,
}
