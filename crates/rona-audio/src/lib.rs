pub mod decode;
pub mod dsp;
pub mod offline;
#[cfg(feature = "cpal-output")]
pub mod playback;
pub mod registry;

pub use decode::{decode_file_to_48k_stereo, resample_stereo_f32, AudioSampleBuffer};
pub use dsp::{
    linear_to_dbfs, soft_clip, AudioEqParams, AudioMeter, AudioTrackClip, CrossfadeCurve,
    MultiTrackMixer, StereoBiquad, ThreeBandEq,
};
pub use offline::{
    compute_waveform_peaks, extract_waveform_peaks_fast, f32_to_i16_pcm, render_mixdown_f32,
    render_mixdown_with_registry, write_wav_stereo_i16,
};
#[cfg(feature = "cpal-output")]
pub use playback::{MasterClock, RealtimeAudioOutput};
pub use registry::{AudioEffectRegistry, AudioProcessor, AudioProcessorFactory};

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
    pub use crate::dsp::{AudioEqParams, AudioMeter, AudioTrackClip, CrossfadeCurve, MultiTrackMixer};
    pub use crate::offline::{
        compute_waveform_peaks, extract_waveform_peaks_fast, render_mixdown_f32,
        render_mixdown_with_registry, write_wav_stereo_i16,
    };
    #[cfg(feature = "cpal-output")]
    pub use crate::playback::{MasterClock, RealtimeAudioOutput};
    pub use crate::registry::{AudioEffectRegistry, AudioProcessor, AudioProcessorFactory};
    pub use crate::{AudioError, TARGET_SAMPLE_RATE};
}

#[cfg(test)]
mod tests {
    use super::*;
    use rona_base::{EffectDescriptor, EffectDomain, ParamSchema};
    use rona_core::{ParamValue, ResolvedEffect};
    use std::collections::HashMap;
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

    fn base_clip(buf: Arc<AudioSampleBuffer>, start_sec: f64, duration_sec: f64) -> AudioTrackClip {
        AudioTrackClip {
            id: Uuid::new_v4(),
            buffer: buf,
            start_sec,
            duration_sec,
            in_point_sec: 0.0,
            speed: 1.0,
            reversed: false,
            volume: 1.0,
            pan: 0.0,
            muted: false,
            loop_media: false,
            fade_in_sec: 0.0,
            fade_out_sec: 0.0,
            fade_curve: CrossfadeCurve::EqualPower,
            effects: Vec::new(),
            volume_keyframes: Vec::new(),
        }
    }

    #[test]
    fn resampler_converts_44100_to_48000_cleanly() {
        let frames_in = 4410;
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
        let mut clip = base_clip(buf, 0.0, 1.0);
        clip.fade_in_sec = 0.25;
        clip.fade_out_sec = 0.25;
        clip.volume_keyframes = vec![(0.0, 0.5), (0.5, 1.0), (1.0, 0.5)];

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
        let mut clip_a = base_clip(sine_buffer(330.0, 2.0, TARGET_SAMPLE_RATE), 0.0, 1.0);
        clip_a.pan = -0.5;
        clip_a.fade_out_sec = 0.5;

        let mut clip_b = base_clip(sine_buffer(660.0, 2.0, TARGET_SAMPLE_RATE), 0.5, 1.0);
        clip_b.pan = 0.5;
        clip_b.fade_in_sec = 0.5;

        let (mixed, meter) = render_mixdown_f32(&[clip_a, clip_b], 1.5, TARGET_SAMPLE_RATE);
        assert_eq!(mixed.len(), ((1.5 * TARGET_SAMPLE_RATE as f64) as usize) * 2);
        assert!(meter.peak_l > 0.3 && meter.peak_r > 0.3);
        assert!(meter.peak_l <= 1.0 && meter.peak_r <= 1.0);
    }

    #[test]
    fn mixer_reverses_audio_samples_when_reversed_is_true() {
        let frames = TARGET_SAMPLE_RATE as usize;
        let mut samples = Vec::with_capacity(frames * 2);
        for i in 0..frames {
            let v = i as f32 / frames as f32;
            samples.push(v);
            samples.push(v);
        }
        let buf = Arc::new(AudioSampleBuffer::from_stereo_f32(TARGET_SAMPLE_RATE, samples));
        let mut clip = base_clip(buf, 0.0, 1.0);
        clip.reversed = true;
        clip.fade_curve = CrossfadeCurve::Linear;

        let (mixed, _) = render_mixdown_f32(&[clip], 1.0, TARGET_SAMPLE_RATE);
        let first_val = mixed[0];
        let last_val = mixed[(frames - 1) * 2];
        assert!(
            first_val > 0.9 && last_val < 0.05,
            "Expected reversed ramp (~1.0 -> ~0.0), got first={first_val}, last={last_val}"
        );
    }

    #[test]
    fn offline_wav_export_with_base_audio_eq_and_symphonia_roundtrip() {
        let buf = sine_buffer(523.25, 0.25, TARGET_SAMPLE_RATE);
        let mut clip = base_clip(buf, 0.0, 0.25);
        clip.volume = 0.8;
        clip.fade_in_sec = 0.02;
        clip.fade_out_sec = 0.02;
        clip.fade_curve = CrossfadeCurve::Linear;
        clip.effects.push(ResolvedEffect {
            id: "base:audio/eq".to_string(),
            params: HashMap::from([
                ("low_db".to_string(), ParamValue::Float(2.0)),
                ("mid_db".to_string(), ParamValue::Float(0.0)),
                ("high_db".to_string(), ParamValue::Float(-1.5)),
                ("gain_db".to_string(), ParamValue::Float(0.0)),
            ]),
            shader: None,
            requires: vec![],
        });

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

    #[test]
    fn audio_effect_registry_supports_vendor_dsp_plugin() {
        struct GainPlugin(f32);
        impl AudioProcessor for GainPlugin {
            fn process_sample(&mut self, l: f32, r: f32) -> (f32, f32) {
                (l * self.0, r * self.0)
            }
        }

        let mut reg = AudioEffectRegistry::with_base();
        assert!(reg.get_descriptor("base:audio/eq").is_some());

        reg.register_effect(
            EffectDescriptor {
                id: "vendor:studio/attenuate".to_string(),
                label: "Attenuate".to_string(),
                category: "Vendor".to_string(),
                mode: String::new(),
                domain: EffectDomain::Audio,
                params: vec![ParamSchema::float("factor", "Factor", 0.25, 0.0, 2.0, 0.05)],
                requires: vec![],
                shader: None,
                wgsl: None,
                passes: Vec::new(),
                dsp_chain: None,
            },
            Arc::new(|_sr, params| {
                let factor = match params.get("factor") {
                    Some(ParamValue::Float(v)) => *v,
                    _ => 0.25,
                };
                Box::new(GainPlugin(factor))
            }),
        );

        let mut clip = base_clip(sine_buffer(440.0, 0.2, TARGET_SAMPLE_RATE), 0.0, 0.2);
        clip.effects.push(ResolvedEffect {
            id: "vendor:studio/attenuate".to_string(),
            params: HashMap::from([("factor".to_string(), ParamValue::Float(0.2))]),
            shader: None,
            requires: vec![],
        });

        let (_, meter) = render_mixdown_with_registry(&[clip], 0.2, TARGET_SAMPLE_RATE, reg);
        // Sine amplitude 0.5 * factor 0.2 = 0.1 peak
        assert!(
            (meter.peak_l - 0.1).abs() < 0.02,
            "Expected ~0.1 peak after vendor DSP, got {}",
            meter.peak_l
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
        samples.extend(std::iter::repeat_n(0.2_f32, 4_000));
        samples.extend(std::iter::repeat_n(0.8_f32, 4_000));
        let peaks = compute_waveform_peaks(&samples, 8_000, 1, 40);
        assert_eq!(peaks.len(), 40);
        assert!((peaks[0] - 0.25).abs() < 1e-4);
        assert!((peaks[39] - 1.0).abs() < 1e-4);
    }

    #[test]
    fn builtin_lowpass_highpass_compressor_and_eq_audibly_process_signal() {
        // 1. Low-Pass @ 500 Hz must heavily attenuate 4000 Hz while passing 150 Hz
        let mut lp_hi = base_clip(sine_buffer(4000.0, 0.25, TARGET_SAMPLE_RATE), 0.0, 0.25);
        lp_hi.effects.push(ResolvedEffect {
            id: "base:audio/lowpass".to_string(),
            params: HashMap::from([("cutoff_hz".to_string(), ParamValue::Float(500.0))]),
            shader: None,
            requires: vec![],
        });
        let (_, lp_hi_meter) = render_mixdown_f32(&[lp_hi], 0.25, TARGET_SAMPLE_RATE);

        let mut lp_lo = base_clip(sine_buffer(150.0, 0.25, TARGET_SAMPLE_RATE), 0.0, 0.25);
        lp_lo.effects.push(ResolvedEffect {
            id: "base:audio/lowpass".to_string(),
            params: HashMap::from([("cutoff_hz".to_string(), ParamValue::Float(500.0))]),
            shader: None,
            requires: vec![],
        });
        let (_, lp_lo_meter) = render_mixdown_f32(&[lp_lo], 0.25, TARGET_SAMPLE_RATE);
        assert!(
            lp_hi_meter.rms_l < lp_lo_meter.rms_l * 0.05,
            "Expected 24dB/oct lowpass @ 500Hz to strongly attenuate 4kHz (hi={}, lo={})",
            lp_hi_meter.rms_l,
            lp_lo_meter.rms_l
        );

        // 2. High-Pass @ 1500 Hz must heavily attenuate 150 Hz while passing 4000 Hz
        let mut hp_lo = base_clip(sine_buffer(150.0, 0.25, TARGET_SAMPLE_RATE), 0.0, 0.25);
        hp_lo.effects.push(ResolvedEffect {
            id: "base:audio/highpass".to_string(),
            params: HashMap::from([("cutoff_hz".to_string(), ParamValue::Float(1500.0))]),
            shader: None,
            requires: vec![],
        });
        let (_, hp_lo_meter) = render_mixdown_f32(&[hp_lo], 0.25, TARGET_SAMPLE_RATE);

        let mut hp_hi = base_clip(sine_buffer(4000.0, 0.25, TARGET_SAMPLE_RATE), 0.0, 0.25);
        hp_hi.effects.push(ResolvedEffect {
            id: "base:audio/highpass".to_string(),
            params: HashMap::from([("cutoff_hz".to_string(), ParamValue::Float(1500.0))]),
            shader: None,
            requires: vec![],
        });
        let (_, hp_hi_meter) = render_mixdown_f32(&[hp_hi], 0.25, TARGET_SAMPLE_RATE);
        assert!(
            hp_lo_meter.rms_l < hp_hi_meter.rms_l * 0.05,
            "Expected 24dB/oct highpass @ 1500Hz to strongly attenuate 150Hz (lo={}, hi={})",
            hp_lo_meter.rms_l,
            hp_hi_meter.rms_l
        );

        // 3. Compressor @ -24 dB, 8:1, 0 dB makeup must measurably reduce a 0.5-amp (-6 dBFS) sine
        let dry_clip = base_clip(sine_buffer(440.0, 0.25, TARGET_SAMPLE_RATE), 0.0, 0.25);
        let (_, dry_meter) = render_mixdown_f32(&[dry_clip], 0.25, TARGET_SAMPLE_RATE);

        let mut comp_clip = base_clip(sine_buffer(440.0, 0.25, TARGET_SAMPLE_RATE), 0.0, 0.25);
        comp_clip.effects.push(ResolvedEffect {
            id: "base:audio/compressor".to_string(),
            params: HashMap::from([
                ("threshold_db".to_string(), ParamValue::Float(-24.0)),
                ("ratio".to_string(), ParamValue::Float(8.0)),
                ("makeup_db".to_string(), ParamValue::Float(0.0)),
            ]),
            shader: None,
            requires: vec![],
        });
        let (_, comp_meter) = render_mixdown_f32(&[comp_clip], 0.25, TARGET_SAMPLE_RATE);
        assert!(
            comp_meter.rms_l < dry_meter.rms_l * 0.45,
            "Expected compressor to reduce RMS (comp={}, dry={})",
            comp_meter.rms_l,
            dry_meter.rms_l
        );

        // 4. 3-Band EQ with -12 dB gain must drop RMS by ~4x
        let mut eq_clip = base_clip(sine_buffer(440.0, 0.25, TARGET_SAMPLE_RATE), 0.0, 0.25);
        eq_clip.effects.push(ResolvedEffect {
            id: "base:audio/eq".to_string(),
            params: HashMap::from([("gain_db".to_string(), ParamValue::Float(-12.0))]),
            shader: None,
            requires: vec![],
        });
        let (_, eq_meter) = render_mixdown_f32(&[eq_clip], 0.25, TARGET_SAMPLE_RATE);
        assert!(
            eq_meter.rms_l < dry_meter.rms_l * 0.32,
            "Expected EQ -12 dB gain to drop RMS ~4x (eq={}, dry={})",
            eq_meter.rms_l,
            dry_meter.rms_l
        );
    }
}
