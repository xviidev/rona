pub mod backend;
pub mod backends;
pub mod manager;
pub mod proxy;
pub mod registry;
pub mod stream_pool;
pub mod thumbnail;
pub mod types;

pub use backend::{BackendCapabilities, BackendInfo, MediaBackend};
#[cfg(feature = "ffmpeg")]
pub use backends::{FfmpegBackend, FfmpegConfig};
pub use backends::{
    AndroidMediaBridge, AndroidMediaCodecBackend, CallbackDecodeStream, CallbackEncodeSink,
    InMemoryEncodeSink, MemoryVideoFrameQueue, WebCodecsBackend, WebCodecsBridge,
};
pub use manager::MediaManager;
pub use proxy::{ProxyCache, ProxyQuality};
pub use registry::{
    active_backend, clear_active_backend, default_backend, hardware_accel_preference,
    set_active_backend, set_hardware_accel_preference,
};
pub use stream_pool::{preview_video_dims, VideoStreamPool};
pub use thumbnail::ThumbnailGenerator;
pub use types::{
    DecodedAudioPcm, DecodedVideoFrame, HardwareAccelPreference, MediaError, RealMediaAsset,
    VideoCodecKind, VideoDecodeRequest, VideoDecodeStream, VideoEncodeConfig, VideoEncodeSink,
    VideoMetadata, VideoPixelFormat, VideoQualityPreset,
};

#[cfg(test)]
mod backend_contract_tests {
    use super::*;
    use std::path::Path;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::Arc;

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

        let req = VideoDecodeRequest::new("virtual://clip.mp4", 16, 16, 30);
        let mut stream = backend.open_decode_stream(&req).unwrap();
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
    fn active_backend_registry_overrides_and_clears_cleanly() {
        clear_active_backend();
        let q = MemoryVideoFrameQueue::new();
        let log = Arc::new(std::sync::Mutex::new(Vec::new()));
        let web_backend: Arc<dyn MediaBackend> = Arc::new(WebCodecsBackend::new(Arc::new(
            MockWebCodecsBridge {
                queue: q,
                sink_log: log,
            },
        )));
        set_active_backend(web_backend);
        assert_eq!(active_backend().unwrap().name(), "wasm-webcodecs");
        clear_active_backend();
    }

    #[cfg(feature = "ffmpeg")]
    #[test]
    fn ffmpeg_native_encode_probe_decode_seek_and_audio_roundtrip() {
        let tmp = std::env::temp_dir().join(format!("rona_ffmpeg_test_{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&tmp).unwrap();
        let mp4_path = tmp.join("roundtrip.mp4");

        let backend = FfmpegBackend::new();
        assert_eq!(backend.info().id, "ffmpeg-native");
        assert!(backend.capabilities().seekable_stream);
        assert!(backend.capabilities().audio_decode);

        // Encode 15 frame (0.5s @ 30fps) video + audio sinus 440Hz
        let cfg = VideoEncodeConfig::new(160, 120, 30)
            .with_quality(VideoQualityPreset::Draft)
            .with_hardware_accel(HardwareAccelPreference::SoftwareOnly)
            .with_audio(48_000, 2);
        let mut sink = backend.open_encode_sink(&mp4_path, &cfg).unwrap();
        let mut frame_rgba = vec![0u8; 160 * 120 * 4];
        for i in 0..15u32 {
            for px in frame_rgba.as_chunks_mut::<4>().0 {
                px[0] = (i * 15) as u8;
                px[1] = 120;
                px[2] = 220;
                px[3] = 255;
            }
            sink.write_video_frame(i, i as f64 / 30.0, &frame_rgba, VideoPixelFormat::Rgba8)
                .unwrap();
        }
        let mut audio_pcm = Vec::with_capacity(24_000 * 2);
        for n in 0..24_000 {
            let s = (2.0 * std::f32::consts::PI * 440.0 * (n as f32) / 48_000.0).sin() * 0.25;
            audio_pcm.push(s);
            audio_pcm.push(s);
        }
        sink.write_audio_pcm(0.0, &audio_pcm).unwrap();
        sink.finish().unwrap();

        // Probe
        let meta = backend.probe_video(&mp4_path).unwrap();
        assert_eq!((meta.width, meta.height), (160, 120));
        assert!(meta.duration_seconds > 0.2);

        // Decode single frame
        let single = backend.decode_frame_at(&mp4_path, 0.1, 80, 60).unwrap();
        assert_eq!(single.len(), 80 * 60 * 4);

        // Decode stream + seek
        let req = VideoDecodeRequest::new(&mp4_path, 80, 60, 30);
        let mut stream = backend.open_decode_stream(&req).unwrap();
        let f1 = stream.next_frame().unwrap();
        assert_eq!((f1.width, f1.height), (80, 60));
        stream.seek(0.0).unwrap();
        let f2 = stream.next_frame().unwrap();
        assert_eq!((f2.width, f2.height), (80, 60));

        // Decode audio PCM
        let decoded_audio = backend.decode_audio_pcm(&mp4_path, 48_000, 2).unwrap();
        assert_eq!(decoded_audio.sample_rate, 48_000);
        assert_eq!(decoded_audio.channels, 2);
        assert!(!decoded_audio.samples.is_empty());

        let _ = std::fs::remove_dir_all(&tmp);
    }
}
