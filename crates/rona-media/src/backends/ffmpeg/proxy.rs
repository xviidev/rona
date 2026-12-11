use std::path::Path;

use crate::{
    MediaBackend, MediaError, ProxyQuality, VideoCodecKind, VideoDecodeRequest, VideoEncodeConfig,
    VideoQualityPreset,
};

pub fn generate_proxy(
    backend: &dyn MediaBackend,
    source: &Path,
    output: &Path,
    quality: ProxyQuality,
) -> Result<(), MediaError> {
    if !source.exists() {
        return Err(MediaError::NotFound(source.to_string_lossy().to_string()));
    }
    if let Some(parent) = output.parent() {
        std::fs::create_dir_all(parent)?;
    }

    let meta = backend.probe_video(source)?;
    let short_side = quality.max_short_side();
    let (dst_w, dst_h) = compute_proxy_dims(meta.width.max(2), meta.height.max(2), short_side);
    let fps = meta.fps.round().clamp(15.0, 60.0) as u32;

    let audio_pcm = backend.decode_audio_pcm(source, 48_000, 2).ok();

    let mut enc_cfg = VideoEncodeConfig::new(dst_w, dst_h, fps)
        .with_codec(VideoCodecKind::H264)
        .with_quality(VideoQualityPreset::Draft);
    if audio_pcm.as_ref().is_some_and(|a| !a.samples.is_empty()) {
        enc_cfg = enc_cfg.with_audio(48_000, 2).with_audio_bitrate(128_000);
    }

    let mut sink = backend.open_encode_sink(output, &enc_cfg)?;
    let req = VideoDecodeRequest::new(source, dst_w, dst_h, fps)
        .with_fit(rona_core::MediaFit::Fill)
        .with_prefer_nv12(sink.prefers_nv12());
    let mut stream = backend.open_decode_stream(&req)?;

    let mut idx = 0u32;
    while let Some(frame) = stream.next_frame() {
        let pts = idx as f64 / fps as f64;
        sink.write_video_frame(idx, pts, &frame.data, frame.format)?;
        idx += 1;
    }

    if let Some(pcm) = audio_pcm {
        if !pcm.samples.is_empty() {
            sink.write_audio_pcm(0.0, &pcm.samples)?;
        }
    }

    sink.finish()
}

fn compute_proxy_dims(src_w: u32, src_h: u32, max_short_side: u32) -> (u32, u32) {
    let (w, h) = if src_w <= src_h {
        let target_w = src_w.min(max_short_side);
        let scaled_h = ((src_h as f64) * (target_w as f64) / (src_w as f64)).round() as u32;
        (target_w, scaled_h)
    } else {
        let target_h = src_h.min(max_short_side);
        let scaled_w = ((src_w as f64) * (target_h as f64) / (src_h as f64)).round() as u32;
        (scaled_w, target_h)
    };
    (((w & !1).max(2)), ((h & !1).max(2)))
}
