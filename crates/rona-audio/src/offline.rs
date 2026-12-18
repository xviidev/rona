use crate::dsp::{AudioMeter, AudioTrackClip, MultiTrackMixer};
use crate::registry::AudioEffectRegistry;
use crate::{AudioError, TARGET_SAMPLE_RATE};
use std::io::Write;
use std::path::Path;

/// Renders a complete multi-track timeline mixdown offline to interleaved stereo `f32` PCM
/// using the exact same `MultiTrackMixer` DSP engine as real-time preview.
pub fn render_mixdown_f32(
    clips: &[AudioTrackClip],
    duration_secs: f64,
    sample_rate: u32,
) -> (Vec<f32>, AudioMeter) {
    render_mixdown_with_registry(
        clips,
        duration_secs,
        sample_rate,
        AudioEffectRegistry::with_base(),
    )
}

/// Renders an offline mixdown using a custom `AudioEffectRegistry` (`vendor:*` or `base:audio/*` overrides).
pub fn render_mixdown_with_registry(
    clips: &[AudioTrackClip],
    duration_secs: f64,
    sample_rate: u32,
    registry: AudioEffectRegistry,
) -> (Vec<f32>, AudioMeter) {
    let sr = sample_rate.max(1);
    let total_frames = ((duration_secs.max(0.0) * sr as f64).ceil() as usize).max(1);
    let mut out = vec![0.0_f32; total_frames * 2];
    let mut mixer = MultiTrackMixer::with_registry(sr, registry);

    let chunk_frames = 4096usize;
    let mut overall_peak_l = 0.0_f32;
    let mut overall_peak_r = 0.0_f32;
    let mut sum_sq_l = 0.0_f64;
    let mut sum_sq_r = 0.0_f64;

    let mut frame_offset = 0usize;
    while frame_offset < total_frames {
        let count = (total_frames - frame_offset).min(chunk_frames);
        let t_start = frame_offset as f64 / sr as f64;
        let slice = &mut out[frame_offset * 2..(frame_offset + count) * 2];
        let m = mixer.mix_block(clips, t_start, slice);
        overall_peak_l = overall_peak_l.max(m.peak_l);
        overall_peak_r = overall_peak_r.max(m.peak_r);
        sum_sq_l += (m.rms_l as f64).powi(2) * count as f64;
        sum_sq_r += (m.rms_r as f64).powi(2) * count as f64;
        frame_offset += count;
    }

    let total_meter = AudioMeter {
        peak_l: overall_peak_l,
        peak_r: overall_peak_r,
        rms_l: (sum_sq_l / total_frames as f64).sqrt() as f32,
        rms_r: (sum_sq_r / total_frames as f64).sqrt() as f32,
    };
    (out, total_meter)
}

/// Converts interleaved stereo `f32` samples (`-1.0..=1.0`) to 16-bit signed PCM (`i16`).
pub fn f32_to_i16_pcm(samples: &[f32]) -> Vec<i16> {
    samples
        .iter()
        .map(|&s| (s.clamp(-1.0, 1.0) * 32767.0).round() as i16)
        .collect()
}

/// Writes interleaved stereo `f32` PCM to a standard 16-bit stereo WAV file (48 kHz default).
pub fn write_wav_stereo_i16(
    path: &Path,
    samples_f32: &[f32],
    sample_rate: u32,
) -> Result<(), AudioError> {
    let sr = if sample_rate == 0 {
        TARGET_SAMPLE_RATE
    } else {
        sample_rate
    };
    let pcm = f32_to_i16_pcm(samples_f32);
    let data_bytes = (pcm.len() * 2) as u32;
    let riff_size = 36u32.saturating_add(data_bytes);

    let mut file = std::fs::File::create(path)
        .map_err(|e| AudioError::Io(format!("Failed to create WAV {}: {e}", path.display())))?;
    let mut header = Vec::with_capacity(44);
    header.extend_from_slice(b"RIFF");
    header.extend_from_slice(&riff_size.to_le_bytes());
    header.extend_from_slice(b"WAVE");
    header.extend_from_slice(b"fmt ");
    header.extend_from_slice(&16u32.to_le_bytes()); // PCM chunk size
    header.extend_from_slice(&1u16.to_le_bytes()); // PCM format
    header.extend_from_slice(&2u16.to_le_bytes()); // stereo
    header.extend_from_slice(&sr.to_le_bytes());
    header.extend_from_slice(&(sr * 4).to_le_bytes()); // byte rate
    header.extend_from_slice(&4u16.to_le_bytes()); // block align
    header.extend_from_slice(&16u16.to_le_bytes()); // bits per sample
    header.extend_from_slice(b"data");
    header.extend_from_slice(&data_bytes.to_le_bytes());
    file.write_all(&header)
        .map_err(|e| AudioError::Io(format!("WAV header write failed: {e}")))?;

    let mut raw = Vec::with_capacity(pcm.len() * 2);
    for s in pcm {
        raw.extend_from_slice(&s.to_le_bytes());
    }
    file.write_all(&raw)
        .map_err(|e| AudioError::Io(format!("WAV data write failed: {e}")))?;
    Ok(())
}

/// Menghitung & menormalisasi peak waveform (0.0..=1.0) dari sampel PCM mono/interleaved.
pub fn compute_waveform_peaks(
    samples: &[f32],
    sample_rate: u32,
    channels: u16,
    peaks_per_sec: u32,
) -> Vec<f32> {
    if samples.is_empty() {
        return Vec::new();
    }
    let ch = channels.max(1) as usize;
    let frames_per_chunk = (sample_rate.max(1) / peaks_per_sec.max(1)).max(1) as usize;
    let chunk_len = frames_per_chunk * ch;

    let raw: Vec<f32> = samples
        .chunks(chunk_len)
        .map(|chunk| chunk.iter().fold(0.0_f32, |acc, &v| acc.max(v.abs())))
        .collect();
    let max_peak = raw.iter().copied().fold(0.001_f32, f32::max);
    raw.into_iter()
        .map(|v| (v / max_peak).clamp(0.0, 1.0))
        .collect()
}

/// Fast-path pure-Rust untuk mengekstrak peak waveform lewat `symphonia` (`rona-audio`).
/// Mengembalikan `None` bila kontainer/codec belum didukung `symphonia` agar pemanggil bisa fallback ke `rona-media`.
pub fn extract_waveform_peaks_fast(path: &Path, peaks_per_sec: u32) -> Option<Vec<f32>> {
    let buf = crate::decode::decode_file_to_48k_stereo(path).ok()?;
    let peaks = compute_waveform_peaks(&buf.samples, buf.sample_rate, 2, peaks_per_sec);
    if peaks.is_empty() {
        None
    } else {
        Some(peaks)
    }
}
