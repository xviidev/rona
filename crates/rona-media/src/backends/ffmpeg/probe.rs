use std::path::Path;

use ffmpeg_next as ffmpeg;
use ffmpeg_next::media::Type;

use crate::{MediaError, VideoMetadata};

pub fn probe_video(path: &Path) -> Result<VideoMetadata, MediaError> {
    super::ensure_initialized()?;
    if !path.exists() {
        return Err(MediaError::NotFound(path.to_string_lossy().to_string()));
    }

    let file_size_bytes = std::fs::metadata(path).map(|m| m.len()).unwrap_or(0);
    let ictx = ffmpeg::format::input(path)
        .map_err(|e| MediaError::DecodeFailed(format!("Gagal membuka media '{}': {e}", path.display())))?;

    let container_dur = if ictx.duration() > 0 {
        ictx.duration() as f64 / f64::from(ffmpeg::ffi::AV_TIME_BASE)
    } else {
        0.0
    };

    if let Some(stream) = ictx.streams().best(Type::Video) {
        let dec_ctx = ffmpeg::codec::context::Context::from_parameters(stream.parameters())
            .map_err(|e| MediaError::DecodeFailed(format!("Parameter stream video invalid: {e}")))?;
        let decoder = dec_ctx
            .decoder()
            .video()
            .map_err(|e| MediaError::DecodeFailed(format!("Gagal membuka dekoder video: {e}")))?;

        let raw_w = decoder.width().max(1);
        let raw_h = decoder.height().max(1);
        let rot = extract_rotation_deg(&stream);
        let norm_rot = ((rot % 360) + 360) % 360;
        let (width, height) = if norm_rot == 90 || norm_rot == 270 {
            (raw_h, raw_w)
        } else {
            (raw_w, raw_h)
        };

        let fps = rational_to_fps(stream.avg_frame_rate())
            .or_else(|| rational_to_fps(stream.rate()))
            .unwrap_or(30.0);

        let stream_dur = if stream.duration() > 0 {
            let tb = stream.time_base();
            if tb.denominator() > 0 {
                stream.duration() as f64 * (tb.numerator() as f64 / tb.denominator() as f64)
            } else {
                0.0
            }
        } else {
            0.0
        };

        let duration_seconds = if stream_dur > 0.0 {
            stream_dur
        } else if container_dur > 0.0 {
            container_dur
        } else {
            10.0
        };

        let codec = decoder.id().name().to_string();

        return Ok(VideoMetadata {
            width,
            height,
            duration_seconds,
            fps,
            codec,
            file_size_bytes,
        });
    }

    if let Some(stream) = ictx.streams().best(Type::Audio) {
        let dec_ctx = ffmpeg::codec::context::Context::from_parameters(stream.parameters())
            .map_err(|e| MediaError::DecodeFailed(format!("Parameter stream audio invalid: {e}")))?;
        let codec = dec_ctx.id().name().to_string();
        let stream_dur = if stream.duration() > 0 {
            let tb = stream.time_base();
            if tb.denominator() > 0 {
                stream.duration() as f64 * (tb.numerator() as f64 / tb.denominator() as f64)
            } else {
                0.0
            }
        } else {
            0.0
        };
        let duration_seconds = if stream_dur > 0.0 {
            stream_dur
        } else if container_dur > 0.0 {
            container_dur
        } else {
            30.0
        };

        return Ok(VideoMetadata {
            width: 0,
            height: 0,
            duration_seconds,
            fps: 0.0,
            codec,
            file_size_bytes,
        });
    }

    Err(MediaError::UnsupportedFormat(
        path.extension()
            .and_then(|e| e.to_str())
            .unwrap_or("unknown")
            .to_string(),
    ))
}

fn rational_to_fps(r: ffmpeg::Rational) -> Option<f64> {
    if r.numerator() > 0 && r.denominator() > 0 {
        let v = r.numerator() as f64 / r.denominator() as f64;
        if v.is_finite() && v > 0.0 && v <= 1000.0 {
            return Some(v);
        }
    }
    None
}

fn extract_rotation_deg(stream: &ffmpeg::Stream<'_>) -> i32 {
    if let Some(val) = stream.metadata().get("rotate") {
        if let Ok(deg) = val.trim().parse::<f64>() {
            return deg.round() as i32;
        }
    }
    0
}
