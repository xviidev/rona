use rubato::{FftFixedIn, Resampler};
use std::path::Path;
use std::sync::Arc;
use symphonia::core::codecs::audio::AudioDecoderOptions;
use symphonia::core::errors::Error as SymphoniaError;
use symphonia::core::formats::probe::Hint;
use symphonia::core::formats::{FormatOptions, TrackType};
use symphonia::core::io::MediaSourceStream;
use symphonia::core::meta::MetadataOptions;

use crate::{AudioError, TARGET_SAMPLE_RATE};

/// Decoded interleaved stereo `f32` PCM buffer normalized to `TARGET_SAMPLE_RATE` (48 kHz).
#[derive(Debug, Clone)]
pub struct AudioSampleBuffer {
    pub sample_rate: u32,
    pub channels: u16,
    /// Interleaved stereo samples `[L0, R0, L1, R1, ...]`.
    pub samples: Arc<Vec<f32>>,
}

impl AudioSampleBuffer {
    pub fn from_stereo_f32(sample_rate: u32, samples: Vec<f32>) -> Self {
        Self {
            sample_rate: sample_rate.max(1),
            channels: 2,
            samples: Arc::new(samples),
        }
    }

    pub fn num_frames(&self) -> usize {
        self.samples.len() / 2
    }

    pub fn duration_secs(&self) -> f64 {
        self.num_frames() as f64 / self.sample_rate.max(1) as f64
    }

    /// Samples stereo `(L, R)` at fractional frame position using linear interpolation.
    #[inline]
    pub fn sample_linear(&self, frame_pos: f64, looping: bool) -> (f32, f32) {
        let total = self.num_frames();
        if total == 0 {
            return (0.0, 0.0);
        }
        let pos = if looping {
            frame_pos.rem_euclid(total as f64)
        } else if frame_pos < 0.0 || frame_pos >= total as f64 {
            return (0.0, 0.0);
        } else {
            frame_pos
        };
        let i0 = (pos.floor() as usize).min(total - 1);
        let i1 = if looping {
            (i0 + 1) % total
        } else {
            (i0 + 1).min(total - 1)
        };
        let frac = (pos - i0 as f64) as f32;
        let l0 = self.samples[i0 * 2];
        let r0 = self.samples[i0 * 2 + 1];
        let l1 = self.samples[i1 * 2];
        let r1 = self.samples[i1 * 2 + 1];
        (l0 + (l1 - l0) * frac, r0 + (r1 - r0) * frac)
    }
}

/// Resamples interleaved stereo `f32` PCM from `src_rate` to `dst_rate` using `rubato::FftFixedIn`.
pub fn resample_stereo_f32(
    interleaved: &[f32],
    src_rate: u32,
    dst_rate: u32,
) -> Result<Vec<f32>, AudioError> {
    if src_rate == 0 || dst_rate == 0 || interleaved.len() < 2 {
        return Ok(Vec::new());
    }
    if src_rate == dst_rate {
        return Ok(interleaved.to_vec());
    }

    let total_frames = interleaved.len() / 2;
    let mut left = Vec::with_capacity(total_frames);
    let mut right = Vec::with_capacity(total_frames);
    for pair in interleaved.as_chunks::<2>().0 {
        left.push(pair[0]);
        right.push(pair[1]);
    }

    let chunk_size = 1024usize;
    let mut resampler = FftFixedIn::<f32>::new(
        src_rate as usize,
        dst_rate as usize,
        chunk_size,
        2,
        2,
    )
    .map_err(|e| AudioError::Resample(e.to_string()))?;

    let expected_out_frames =
        ((total_frames as f64) * (dst_rate as f64 / src_rate as f64)).ceil() as usize;
    let mut out = Vec::with_capacity(expected_out_frames * 2 + 2048);

    let mut offset = 0usize;
    while offset < total_frames {
        let needed = resampler.input_frames_next();
        let end = (offset + needed).min(total_frames);
        let mut ch_l = left[offset..end].to_vec();
        let mut ch_r = right[offset..end].to_vec();
        if ch_l.len() < needed {
            ch_l.resize(needed, 0.0);
            ch_r.resize(needed, 0.0);
        }
        let waves_out = resampler
            .process(&[ch_l, ch_r], None)
            .map_err(|e| AudioError::Resample(e.to_string()))?;
        let out_n = waves_out[0].len().min(waves_out[1].len());
        for i in 0..out_n {
            out.push(waves_out[0][i]);
            out.push(waves_out[1][i]);
        }
        offset += needed;
    }

    let target_len = expected_out_frames * 2;
    if out.len() > target_len {
        out.truncate(target_len);
    }
    Ok(out)
}

/// Decodes an audio or video file on disk using pure-Rust `symphonia` and resamples to 48 kHz stereo.
pub fn decode_file_to_48k_stereo(path: &Path) -> Result<AudioSampleBuffer, AudioError> {
    let file = std::fs::File::open(path)
        .map_err(|e| AudioError::Decode(format!("Failed to open {}: {e}", path.display())))?;
    let mss = MediaSourceStream::new(Box::new(file), Default::default());

    let mut hint = Hint::new();
    if let Some(ext) = path.extension().and_then(|s| s.to_str()) {
        hint.with_extension(ext);
    }

    let mut format = symphonia::default::get_probe()
        .probe(&hint, mss, FormatOptions::default(), MetadataOptions::default())
        .map_err(|e| AudioError::Decode(format!("Probe failed for {}: {e}", path.display())))?;

    let track = format
        .default_track(TrackType::Audio)
        .ok_or_else(|| AudioError::Decode("No audio track found".to_string()))?;
    let track_id = track.id;
    let codec_params = track
        .codec_params
        .as_ref()
        .and_then(|cp| cp.audio())
        .ok_or_else(|| AudioError::Decode("Missing audio codec parameters".to_string()))?;

    let src_rate = codec_params.sample_rate.unwrap_or(TARGET_SAMPLE_RATE);
    let mut decoder = symphonia::default::get_codecs()
        .make_audio_decoder(codec_params, &AudioDecoderOptions::default())
        .map_err(|e| AudioError::Decode(format!("Decoder init failed: {e}")))?;

    let mut raw_stereo: Vec<f32> = Vec::new();
    let mut raw_buf: Vec<f32> = Vec::new();
    let mut detected_rate = src_rate;

    loop {
        let packet = match format.next_packet() {
            Ok(Some(pkt)) => pkt,
            Ok(None) => break,
            Err(SymphoniaError::IoError(e))
                if e.kind() == std::io::ErrorKind::UnexpectedEof =>
            {
                break;
            }
            Err(SymphoniaError::ResetRequired) => {
                decoder.reset();
                continue;
            }
            Err(_) => break,
        };
        if packet.track_id != track_id {
            continue;
        }
        let decoded = match decoder.decode(&packet) {
            Ok(d) => d,
            Err(SymphoniaError::DecodeError(_)) => continue,
            Err(_) => break,
        };

        let channels = decoded.spec().channels().count();
        if channels == 0 || decoded.is_empty() {
            continue;
        }
        detected_rate = decoded.spec().rate();
        raw_buf.clear();
        decoded.copy_to_vec_interleaved(&mut raw_buf);

        if channels == 1 {
            raw_stereo.reserve(raw_buf.len() * 2);
            for &s in &raw_buf {
                raw_stereo.push(s);
                raw_stereo.push(s);
            }
        } else if channels == 2 {
            raw_stereo.extend_from_slice(&raw_buf);
        } else {
            raw_stereo.reserve((raw_buf.len() / channels) * 2);
            for frame in raw_buf.chunks_exact(channels) {
                raw_stereo.push(frame[0]);
                raw_stereo.push(frame[1]);
            }
        }
    }
    let src_rate = detected_rate;

    let resampled = resample_stereo_f32(&raw_stereo, src_rate, TARGET_SAMPLE_RATE)?;
    Ok(AudioSampleBuffer::from_stereo_f32(
        TARGET_SAMPLE_RATE,
        resampled,
    ))
}
