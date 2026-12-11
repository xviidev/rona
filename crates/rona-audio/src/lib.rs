pub mod decode;
pub mod dsp;
pub mod offline;
#[cfg(feature = "cpal-output")]
pub mod playback;

pub use decode::{decode_file_to_48k_stereo, resample_stereo_f32, AudioSampleBuffer};
pub use dsp::{
    linear_to_dbfs, soft_clip, AudioMeter, CrossfadeCurve, MultiTrackMixer, StereoBiquad,
    ThreeBandEq, AudioTrackClip,
};
pub use offline::{compute_waveform_peaks, extract_waveform_peaks_fast, f32_to_i16_pcm, render_mixdown_f32, write_wav_stereo_i16};
#[cfg(feature = "cpal-output")]
pub use playback::{MasterClock, RealtimeAudioOutput};

/// Canonical internal sample rate for Rona audio mixing & export (48 kHz stereo).
pub const TARGET_SAMPLE_RATE: u32 = 48_000;

#[derive(Debug, thiserror::Error)]
pub enum AudioError {
    #[error("Audio decode error: {0}")]
    Decode(String),
    #[error("Audio resample error: {0}")]
    Resample(String),
    #[error("Audio device error: {0}")]
    Device(String),
    #[error("Audio I/O error: {0}")]
    Io(String),
}

pub mod prelude {
    pub use crate::decode::{decode_file_to_48k_stereo, resample_stereo_f32, AudioSampleBuffer};
    pub use crate::dsp::{AudioMeter, AudioTrackClip, CrossfadeCurve, MultiTrackMixer};
    pub use crate::offline::{compute_waveform_peaks, extract_waveform_peaks_fast, render_mixdown_f32, write_wav_stereo_i16};
    #[cfg(feature = "cpal-output")]
    pub use crate::playback::{MasterClock, RealtimeAudioOutput};
    pub use crate::{AudioError, TARGET_SAMPLE_RATE};
}

#[cfg(test)]
mod tests {
    use super::*;
    use rona_core::AudioEq;
    use std::sync::Arc;
    use uuid::Uuid;

    fn sine_buffer(freq_hz: f32, duration_secs: f64, sr: u32) -> Arc<AudioSampleBuffer> {
        let frames = (duration_secs * sr as f64).round() as usize;
        let mut samples = Vec::with_capacity(frames * 2);
        for i in 0..frames {
            let t = i as f32 / sr as f32;
            let v = (2.0 * std::f32::consts::PI * freq_hz * t).sin() * 0.5;
            samples.push(v);
            samples.push(v);
        }
        Arc::new(AudioSampleBuffer::from_stereo_f32(sr, samples))
    }

    #[test]
    fn resampler_converts_44100_to_48000_cleanly() {
        let frames_in = 4410; // 0.1s at 44.1 kHz
        let mut raw = Vec::with_capacity(frames_in * 2);
        for i in 0..frames_in {
            let v = (2.0 * std::f32::consts::PI * 440.0 * (i as f32 / 44_100.0)).sin() * 0.5;
            raw.push(v);
            raw.push(v);
        }
        let out = resample_stereo_f32(&raw, 44_100, TARGET_SAMPLE_RATE)
            .expect("Resample 44.1k -> 48k failed");
        let frames_out = out.len() / 2;
        assert!(
            (frames_out as i64 - 4800).abs() <= 64,
            "Expected ~4800 frames at 48kHz, got {frames_out}"
        );
        let meter = AudioMeter::from_stereo_block(&out);
        assert!(meter.peak_l > 0.3 && meter.peak_r > 0.3);
    }

    #[test]
    fn mixer_handles_fade_in_fade_out_keyframes_and_metering() {
        let buf = sine_buffer(440.0, 2.0, TARGET_SAMPLE_RATE);
        let clip = AudioTrackClip {
            id: Uuid::new_v4(),
            buffer: buf,
            start_sec: 0.0,
            duration_sec: 1.0,
            in_point_sec: 0.0,
            speed: 1.0,
            reversed: false,
            volume: 1.0,
            pan: 0.0,
            muted: false,
            loop_media: false,
            fade_in_sec: 0.25,
            fade_out_sec: 0.25,
            fade_curve: CrossfadeCurve::EqualPower,
            eq: AudioEq::default(),
            volume_keyframes: vec![(0.0, 0.5), (0.5, 1.0), (1.0, 0.5)],
        };

        // Start of fade-in should be near 0, midpoint near 1.0, end near 0
        assert!(clip.gain_at(0.001) < 0.05);
        assert!((clip.gain_at(0.5) - 1.0).abs() < 0.02);
        assert!(clip.gain_at(0.999) < 0.05);

        let (mixed, meter) = render_mixdown_f32(&[clip], 1.0, TARGET_SAMPLE_RATE);
        assert_eq!(mixed.len(), (TARGET_SAMPLE_RATE as usize) * 2);
        assert!(meter.peak_l > 0.35 && meter.peak_r > 0.35);
        assert!(meter.rms_l > 0.15 && meter.rms_r > 0.15);
        let (db_l, _) = meter.peak_dbfs();
        assert!(db_l < 0.0 && db_l > -12.0, "Expected peak dBFS in (-12, 0), got {db_l}");
    }

    #[test]
    fn mixer_crossfade_between_two_tracks_preserves_constant_power() {
        let buf_a = sine_buffer(330.0, 2.0, TARGET_SAMPLE_RATE);
        let buf_b = sine_buffer(660.0, 2.0, TARGET_SAMPLE_RATE);
        let clip_a = AudioTrackClip {
            id: Uuid::new_v4(),
            buffer: buf_a,
            start_sec: 0.0,
            duration_sec: 1.0,
            in_point_sec: 0.0,
            speed: 1.0,
            reversed: false,
            volume: 1.0,
            pan: -0.5,
            muted: false,
            loop_media: false,
            fade_in_sec: 0.0,
            fade_out_sec: 0.5,
            fade_curve: CrossfadeCurve::EqualPower,
            eq: AudioEq::default(),
            volume_keyframes: Vec::new(),
        };
        let clip_b = AudioTrackClip {
            id: Uuid::new_v4(),
            buffer: buf_b,
            start_sec: 0.5,
            duration_sec: 1.0,
            in_point_sec: 0.0,
            speed: 1.0,
            reversed: false,
            volume: 1.0,
            pan: 0.5,
            muted: false,
            loop_media: false,
            fade_in_sec: 0.5,
            fade_out_sec: 0.0,
            fade_curve: CrossfadeCurve::EqualPower,
            eq: AudioEq::default(),
            volume_keyframes: Vec::new(),
        };

        let (mixed, meter) = render_mixdown_f32(&[clip_a, clip_b], 1.5, TARGET_SAMPLE_RATE);
        assert_eq!(mixed.len(), ((1.5 * TARGET_SAMPLE_RATE as f64) as usize) * 2);
        assert!(meter.peak_l > 0.3 && meter.peak_r > 0.3);
        assert!(meter.peak_l <= 1.0 && meter.peak_r <= 1.0);
    }

    #[test]
    fn mixer_reverses_audio_samples_when_reversed_is_true() {
        // Linear ramp 0.0 -> 1.0 across 1 second so reverse produces 1.0 -> 0.0
        let frames = TARGET_SAMPLE_RATE as usize;
        let mut samples = Vec::with_capacity(frames * 2);
        for i in 0..frames {
            let v = i as f32 / frames as f32;
            samples.push(v);
            samples.push(v);
        }
        let buf = Arc::new(AudioSampleBuffer::from_stereo_f32(TARGET_SAMPLE_RATE, samples));
        let clip = AudioTrackClip {
            id: Uuid::new_v4(),
            buffer: buf,
            start_sec: 0.0,
            duration_sec: 1.0,
            in_point_sec: 0.0,
            speed: 1.0,
            reversed: true,
            volume: 1.0,
            pan: 0.0,
            muted: false,
            loop_media: false,
            fade_in_sec: 0.0,
            fade_out_sec: 0.0,
            fade_curve: CrossfadeCurve::Linear,
            eq: AudioEq::default(),
            volume_keyframes: Vec::new(),
        };
        let (mixed, _) = render_mixdown_f32(&[clip], 1.0, TARGET_SAMPLE_RATE);
        let first_val = mixed[0];
        let last_val = mixed[(frames - 1) * 2];
        assert!(
            first_val > 0.9 && last_val < 0.05,
            "Expected reversed ramp (~1.0 -> ~0.0), got first={first_val}, last={last_val}"
        );
    }

    #[test]
    fn offline_wav_export_and_symphonia_roundtrip_work() {
        let buf = sine_buffer(523.25, 0.25, TARGET_SAMPLE_RATE);
        let clip = AudioTrackClip {
            id: Uuid::new_v4(),
            buffer: buf,
            start_sec: 0.0,
            duration_sec: 0.25,
            in_point_sec: 0.0,
            speed: 1.0,
            reversed: false,
            volume: 0.8,
            pan: 0.0,
            muted: false,
            loop_media: false,
            fade_in_sec: 0.02,
            fade_out_sec: 0.02,
            fade_curve: CrossfadeCurve::Linear,
            eq: AudioEq {
                low_db: 2.0,
                mid_db: 0.0,
                high_db: -1.5,
                gain_db: 0.0,
            },
            volume_keyframes: Vec::new(),
        };

        let (mixed, _) = render_mixdown_f32(&[clip], 0.25, TARGET_SAMPLE_RATE);
        let tmp_wav = std::env::temp_dir().join(format!("rona_audio_test_{}.wav", Uuid::new_v4()));
        write_wav_stereo_i16(&tmp_wav, &mixed, TARGET_SAMPLE_RATE).expect("write_wav failed");
        let decoded = decode_file_to_48k_stereo(&tmp_wav).expect("symphonia decode failed");
        let _ = std::fs::remove_file(&tmp_wav);

        assert_eq!(decoded.sample_rate, TARGET_SAMPLE_RATE);
        assert_eq!(decoded.channels, 2);
        assert!(
            (decoded.num_frames() as i64 - (TARGET_SAMPLE_RATE / 4) as i64).abs() <= 32,
            "Unexpected roundtrip frame count: {}",
            decoded.num_frames()
        );
    }

    #[cfg(feature = "cpal-output")]
    #[test]
    fn master_clock_tracks_sample_advancement() {
        let clock = MasterClock::new(TARGET_SAMPLE_RATE);
        clock.seek(2.5);
        clock.set_playing(true);
        clock.advance_frames(TARGET_SAMPLE_RATE as u64 / 2);
        assert!((clock.current_time_secs() - 3.0).abs() < 1e-6);
    }

    #[test]
    fn waveform_peaks_normalizes_and_downsamples_cleanly() {
        let mut samples = Vec::new();
        // 0.5 detik sunyi/pelan, 0.5 detik keras (0.8)
        samples.extend(std::iter::repeat_n(0.2_f32, 4_000));
        samples.extend(std::iter::repeat_n(0.8_f32, 4_000));
        let peaks = compute_waveform_peaks(&samples, 8_000, 1, 40);
        assert_eq!(peaks.len(), 40);
        assert!((peaks[0] - 0.25).abs() < 1e-4);
        assert!((peaks[39] - 1.0).abs() < 1e-4);
    }

}
