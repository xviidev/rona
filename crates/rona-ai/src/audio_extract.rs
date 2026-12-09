use std::fs::File;
use std::io::Write;
use std::path::Path;

use symphonia::core::codecs::audio::AudioDecoderOptions;
use symphonia::core::errors::Error as SymphoniaError;
use symphonia::core::formats::probe::Hint;
use symphonia::core::formats::{FormatOptions, TrackType};
use symphonia::core::io::MediaSourceStream;
use symphonia::core::meta::MetadataOptions;

use crate::AiError;

/// Mengekstrak trek audio dari file video/audio (MP4, MOV, MKV, MP3, WAV, AAC, OGG, FLAC)
/// menjadi file WAV 16 kHz mono 16-bit PCM secara 100% pure-Rust via `symphonia` (tanpa FFmpeg).
/// Mengembalikan durasi audio hasil ekstraksi dalam detik.
pub fn extract_audio_to_wav_16k_mono(input_path: &Path, output_wav: &Path) -> Result<f64, AiError> {
    let file = File::open(input_path)?;
    let mss = MediaSourceStream::new(Box::new(file), Default::default());

    let mut hint = Hint::new();
    if let Some(ext) = input_path.extension().and_then(|e| e.to_str()) {
        hint.with_extension(ext);
    }

    let mut format = symphonia::default::get_probe()
        .probe(&hint, mss, FormatOptions::default(), MetadataOptions::default())
        .map_err(|e| {
            AiError::ExecutionFailed(format!(
                "Gagal membaca kontainer media '{}': {e}",
                input_path.display()
            ))
        })?;

    let track = format
        .default_track(TrackType::Audio)
        .ok_or_else(|| {
            AiError::InvalidRequest(format!(
                "Tidak ditemukan trek audio pada '{}'",
                input_path.display()
            ))
        })?;
    let track_id = track.id;
    let codec_params = track
        .codec_params
        .as_ref()
        .and_then(|cp| cp.audio())
        .ok_or_else(|| {
            AiError::InvalidRequest(format!(
                "Parameter codec audio tidak ditemukan pada '{}'",
                input_path.display()
            ))
        })?;

    let mut detected_rate = codec_params.sample_rate.unwrap_or(44_100).max(8_000);
    let mut decoder = symphonia::default::get_codecs()
        .make_audio_decoder(codec_params, &AudioDecoderOptions::default())
        .map_err(|e| AiError::ExecutionFailed(format!("Codec audio tidak didukung: {e}")))?;

    let mut mono_samples: Vec<f32> = Vec::new();
    let mut raw_buf: Vec<f32> = Vec::new();

    loop {
        let packet = match format.next_packet() {
            Ok(Some(pkt)) => pkt,
            Ok(None) => break,
            Err(SymphoniaError::IoError(err))
                if err.kind() == std::io::ErrorKind::UnexpectedEof =>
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
        detected_rate = decoded.spec().rate().max(8_000);
        raw_buf.clear();
        decoded.copy_to_vec_interleaved(&mut raw_buf);

        let inv_ch = 1.0 / (channels as f32);
        mono_samples.reserve(raw_buf.len() / channels);
        for chunk in raw_buf.chunks_exact(channels) {
            let sum: f32 = chunk.iter().copied().sum();
            mono_samples.push((sum * inv_ch).clamp(-1.0, 1.0));
        }
    }

    if mono_samples.is_empty() {
        return Err(AiError::ExecutionFailed(format!(
            "Tidak ada sampel audio yang dapat didekode dari '{}'",
            input_path.display()
        )));
    }

    const TARGET_SR: u32 = 16_000;
    let resampled: Vec<i16> = if detected_rate == TARGET_SR {
        mono_samples
            .iter()
            .map(|&s| (s.clamp(-1.0, 1.0) * 32767.0) as i16)
            .collect()
    } else {
        let ratio = detected_rate as f64 / TARGET_SR as f64;
        let out_len = ((mono_samples.len() as f64) / ratio).ceil().max(1.0) as usize;
        let mut out = Vec::with_capacity(out_len);
        let last_idx = mono_samples.len() - 1;
        for i in 0..out_len {
            let pos = i as f64 * ratio;
            let idx = (pos.floor() as usize).min(last_idx);
            let next = (idx + 1).min(last_idx);
            let frac = (pos - idx as f64) as f32;
            let val = mono_samples[idx] * (1.0 - frac) + mono_samples[next] * frac;
            out.push((val.clamp(-1.0, 1.0) * 32767.0) as i16);
        }
        out
    };

    if let Some(parent) = output_wav.parent() {
        std::fs::create_dir_all(parent)?;
    }
    write_wav_16bit_mono(output_wav, TARGET_SR, &resampled)?;
    Ok(resampled.len() as f64 / TARGET_SR as f64)
}

pub fn write_wav_16bit_mono(path: &Path, sample_rate: u32, samples: &[i16]) -> Result<(), AiError> {
    let mut f = File::create(path)?;
    let data_bytes = (samples.len() * 2) as u32;
    let riff_size = 36u32.saturating_add(data_bytes);
    let byte_rate = sample_rate * 2;
    let block_align: u16 = 2;
    let bits_per_sample: u16 = 16;

    f.write_all(b"RIFF")?;
    f.write_all(&riff_size.to_le_bytes())?;
    f.write_all(b"WAVE")?;
    f.write_all(b"fmt ")?;
    f.write_all(&16u32.to_le_bytes())?;
    f.write_all(&1u16.to_le_bytes())?;
    f.write_all(&1u16.to_le_bytes())?;
    f.write_all(&sample_rate.to_le_bytes())?;
    f.write_all(&byte_rate.to_le_bytes())?;
    f.write_all(&block_align.to_le_bytes())?;
    f.write_all(&bits_per_sample.to_le_bytes())?;
    f.write_all(b"data")?;
    f.write_all(&data_bytes.to_le_bytes())?;
    for &s in samples {
        f.write_all(&s.to_le_bytes())?;
    }
    f.flush()?;
    Ok(())
}
