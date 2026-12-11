use std::path::Path;

use ffmpeg_next as ffmpeg;
use ffmpeg_next::format::Sample;
use ffmpeg_next::media::Type;
use ffmpeg_next::software::resampling::Context as ResampleContext;
use ffmpeg_next::util::frame::audio::Audio as AudioFrame;
use ffmpeg_next::ChannelLayout;

use crate::{DecodedAudioPcm, MediaError};

pub fn decode_audio_pcm(
    path: &Path,
    target_sample_rate: u32,
    target_channels: u16,
) -> Result<DecodedAudioPcm, MediaError> {
    if !path.exists() {
        return Err(MediaError::NotFound(path.to_string_lossy().to_string()));
    }

    let sample_rate = target_sample_rate.max(8_000);
    let channels = target_channels.clamp(1, 2);
    let target_layout = if channels == 1 {
        ChannelLayout::MONO
    } else {
        ChannelLayout::STEREO
    };

    let mut ictx = ffmpeg::format::input(path)
        .map_err(|e| MediaError::DecodeFailed(format!("Gagal membuka audio '{}': {e}", path.display())))?;

    let stream = ictx
        .streams()
        .best(Type::Audio)
        .ok_or_else(|| MediaError::DecodeFailed("Berkas tidak memiliki stream audio".to_string()))?;
    let stream_index = stream.index();

    let dec_ctx = ffmpeg::codec::context::Context::from_parameters(stream.parameters())
        .map_err(|e| MediaError::DecodeFailed(format!("Parameter audio invalid: {e}")))?;
    let mut decoder = dec_ctx
        .decoder()
        .audio()
        .map_err(|e| MediaError::DecodeFailed(format!("Gagal membuka dekoder audio: {e}")))?;

    let mut resampler: Option<ResampleContext> = None;
    let mut active_src_sig: Option<(Sample, ChannelLayout, u32)> = None;

    let mut decoded = AudioFrame::empty();
    let mut out_samples: Vec<f32> = Vec::new();

    for (s, packet) in ictx.packets() {
        if s.index() != stream_index {
            continue;
        }
        if decoder.send_packet(&packet).is_err() {
            continue;
        }
        while decoder.receive_frame(&mut decoded).is_ok() {
            process_decoded_frame(
                &decoded,
                &decoder,
                sample_rate,
                channels,
                target_layout,
                &mut resampler,
                &mut active_src_sig,
                &mut out_samples,
            )?;
        }
    }

    let _ = decoder.send_eof();
    while decoder.receive_frame(&mut decoded).is_ok() {
        process_decoded_frame(
            &decoded,
            &decoder,
            sample_rate,
            channels,
            target_layout,
            &mut resampler,
            &mut active_src_sig,
            &mut out_samples,
        )?;
    }

    // Flush sisa sampel di dalam buffer resampler
    if let Some(ref mut rs) = resampler {
        let mut flushed = AudioFrame::empty();
        while let Ok(delay) = rs.flush(&mut flushed) {
            append_packed_f32(&flushed, channels, &mut out_samples);
            if delay.is_none() || flushed.samples() == 0 {
                break;
            }
        }
    }

    Ok(DecodedAudioPcm {
        sample_rate,
        channels,
        samples: out_samples,
    })
}

#[allow(clippy::too_many_arguments)]
fn process_decoded_frame(
    decoded: &AudioFrame,
    decoder: &ffmpeg::decoder::Audio,
    target_rate: u32,
    target_channels: u16,
    target_layout: ChannelLayout,
    resampler: &mut Option<ResampleContext>,
    active_src_sig: &mut Option<(Sample, ChannelLayout, u32)>,
    out_samples: &mut Vec<f32>,
) -> Result<(), MediaError> {
    if decoded.samples() == 0 {
        return Ok(());
    }

    let src_fmt = decoded.format();
    let src_rate = if decoded.rate() > 0 {
        decoded.rate()
    } else {
        decoder.rate().max(8_000)
    };
    let raw_layout = decoded.channel_layout();
    let src_layout = if !raw_layout.is_empty() {
        raw_layout
    } else if !decoder.channel_layout().is_empty() {
        decoder.channel_layout()
    } else {
        ChannelLayout::default(decoder.channels().max(1) as i32)
    };

    let sig = (src_fmt, src_layout, src_rate);
    if active_src_sig.as_ref() != Some(&sig) || resampler.is_none() {
        if let Some(ref mut old_rs) = resampler {
            let mut flushed = AudioFrame::empty();
            while let Ok(delay) = old_rs.flush(&mut flushed) {
                append_packed_f32(&flushed, target_channels, out_samples);
                if delay.is_none() || flushed.samples() == 0 {
                    break;
                }
            }
        }
        let new_rs = ResampleContext::get(
            src_fmt,
            src_layout,
            src_rate,
            Sample::F32(ffmpeg::format::sample::Type::Packed),
            target_layout,
            target_rate,
        )
        .map_err(|e| MediaError::DecodeFailed(format!("Gagal inisialisasi resampler audio: {e}")))?;
        *resampler = Some(new_rs);
        *active_src_sig = Some(sig);
    }

    if let Some(ref mut rs) = resampler {
        let mut frame_for_swr = decoded.clone();
        if frame_for_swr.channel_layout().is_empty() {
            frame_for_swr.set_channel_layout(src_layout);
        }
        let mut resampled = AudioFrame::empty();
        if rs.run(&frame_for_swr, &mut resampled).is_ok() {
            append_packed_f32(&resampled, target_channels, out_samples);
        }
    }
    Ok(())
}

fn append_packed_f32(frame: &AudioFrame, channels: u16, out: &mut Vec<f32>) {
    let count = frame.samples();
    if count == 0 {
        return;
    }
    let total_floats = count * (channels as usize);
    let raw = frame.data(0);
    let byte_len = (total_floats * 4).min(raw.len());
    out.reserve(byte_len / 4);
    for chunk in raw[..byte_len].chunks_exact(4) {
        out.push(f32::from_le_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]));
    }
}
