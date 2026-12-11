pub mod android_mediacodec;
#[cfg(feature = "ffmpeg")]
pub mod ffmpeg;
pub mod wasm_webcodecs;

pub use android_mediacodec::{
    AndroidMediaBridge, AndroidMediaCodecBackend, CallbackDecodeStream, CallbackEncodeSink,
};
#[cfg(feature = "ffmpeg")]
pub use ffmpeg::{FfmpegBackend, FfmpegConfig};
pub use wasm_webcodecs::{
    InMemoryEncodeSink, MemoryVideoFrameQueue, WebCodecsBackend, WebCodecsBridge,
};
