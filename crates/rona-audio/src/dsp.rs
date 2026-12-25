use crate::decode::AudioSampleBuffer;
use crate::registry::{AudioEffectRegistry, AudioProcessor};
use rona_core::{prop, AnimValue, Node, ParamValue, ResolvedEffect};
use std::collections::hash_map::DefaultHasher;
use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::sync::Arc;
use uuid::Uuid;

/// Real-time stereo peak and RMS level meter (linear + dBFS).
#[derive(Debug, Clone, Copy, Default)]
pub struct AudioMeter {
    pub peak_l: f32,
    pub peak_r: f32,
    pub rms_l: f32,
    pub rms_r: f32,
}

impl AudioMeter {
    pub fn from_stereo_block(interleaved: &[f32]) -> Self {
        let frames = interleaved.len() / 2;
        if frames == 0 {
            return Self::default();
        }
        let mut peak_l = 0.0_f32;
        let mut peak_r = 0.0_f32;
        let mut sum_sq_l = 0.0_f64;
        let mut sum_sq_r = 0.0_f64;
        for pair in interleaved.as_chunks::<2>().0 {
            let al = pair[0].abs();
            let ar = pair[1].abs();
            peak_l = peak_l.max(al);
            peak_r = peak_r.max(ar);
            sum_sq_l += (al as f64) * (al as f64);
            sum_sq_r += (ar as f64) * (ar as f64);
        }
        Self {
            peak_l,
            peak_r,
            rms_l: (sum_sq_l / frames as f64).sqrt() as f32,
            rms_r: (sum_sq_r / frames as f64).sqrt() as f32,
        }
    }

    pub fn peak_dbfs(&self) -> (f32, f32) {
        (linear_to_dbfs(self.peak_l), linear_to_dbfs(self.peak_r))
    }

    pub fn rms_dbfs(&self) -> (f32, f32) {
        (linear_to_dbfs(self.rms_l), linear_to_dbfs(self.rms_r))
    }
}

#[inline]
pub fn linear_to_dbfs(v: f32) -> f32 {
    if v <= 1e-6 {
        -120.0
    } else {
        20.0 * v.log10()
    }
}

/// Fade & transition crossfade curve shape.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CrossfadeCurve {
    Linear,
    #[default]
    EqualPower,
}

impl CrossfadeCurve {
    #[inline]
    pub fn gain(self, t: f32) -> f32 {
        let t = t.clamp(0.0, 1.0);
        match self {
            Self::Linear => t,
            Self::EqualPower => (t * std::f32::consts::FRAC_PI_2).sin(),
        }
    }
}

/// 3-band EQ parameters unpacked from `base:audio/eq`.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct AudioEqParams {
    pub low_db: f32,
    pub mid_db: f32,
    pub high_db: f32,
    pub gain_db: f32,
}

impl AudioEqParams {
    pub fn is_neutral(&self) -> bool {
        self.low_db.abs() < 0.05
            && self.mid_db.abs() < 0.05
            && self.high_db.abs() < 0.05
            && self.gain_db.abs() < 0.05
    }

    pub fn from_params(params: &HashMap<String, ParamValue>) -> Self {
        let f = |k: &str| -> f32 {
            match params.get(k) {
                Some(ParamValue::Float(v)) => *v,
                Some(ParamValue::Int(v)) => *v as f32,
                _ => 0.0,
            }
        };
        Self {
            low_db: f("low_db"),
            mid_db: f("mid_db"),
            high_db: f("high_db"),
            gain_db: f("gain_db"),
        }
    }
}

/// Direct Form II Transposed stereo Biquad filter (zero-allocation).
#[derive(Debug, Clone, Copy)]
pub struct StereoBiquad {
    b0: f32,
    b1: f32,
    b2: f32,
    a1: f32,
    a2: f32,
    z1_l: f32,
    z2_l: f32,
    z1_r: f32,
    z2_r: f32,
}

impl StereoBiquad {
    pub fn bypass() -> Self {
        Self {
            b0: 1.0,
            b1: 0.0,
            b2: 0.0,
            a1: 0.0,
            a2: 0.0,
            z1_l: 0.0,
            z2_l: 0.0,
            z1_r: 0.0,
            z2_r: 0.0,
        }
    }

    pub fn low_shelf(sample_rate: f32, freq: f32, gain_db: f32) -> Self {
        if gain_db.abs() < 0.05 {
            return Self::bypass();
        }
        let a = 10.0_f32.powf(gain_db / 40.0);
        let w0 = 2.0 * std::f32::consts::PI * (freq / sample_rate);
        let cos_w0 = w0.cos();
        let sin_w0 = w0.sin();
        let alpha = sin_w0 / 2.0 * 2.0_f32.sqrt();
        let two_sqrt_a_alpha = 2.0 * a.sqrt() * alpha;

        let b0 = a * ((a + 1.0) - (a - 1.0) * cos_w0 + two_sqrt_a_alpha);
        let b1 = 2.0 * a * ((a - 1.0) - (a + 1.0) * cos_w0);
        let b2 = a * ((a + 1.0) - (a - 1.0) * cos_w0 - two_sqrt_a_alpha);
        let a0 = (a + 1.0) + (a - 1.0) * cos_w0 + two_sqrt_a_alpha;
        let a1 = -2.0 * ((a - 1.0) + (a + 1.0) * cos_w0);
        let a2 = (a + 1.0) + (a - 1.0) * cos_w0 - two_sqrt_a_alpha;
        Self::normalized(b0, b1, b2, a0, a1, a2)
    }

    pub fn peaking(sample_rate: f32, freq: f32, q: f32, gain_db: f32) -> Self {
        if gain_db.abs() < 0.05 {
            return Self::bypass();
        }
        let a = 10.0_f32.powf(gain_db / 40.0);
        let w0 = 2.0 * std::f32::consts::PI * (freq / sample_rate);
        let cos_w0 = w0.cos();
        let sin_w0 = w0.sin();
        let alpha = sin_w0 / (2.0 * q.max(0.1));

        let b0 = 1.0 + alpha * a;
        let b1 = -2.0 * cos_w0;
        let b2 = 1.0 - alpha * a;
        let a0 = 1.0 + alpha / a;
        let a1 = -2.0 * cos_w0;
        let a2 = 1.0 - alpha / a;
        Self::normalized(b0, b1, b2, a0, a1, a2)
    }

    pub fn high_shelf(sample_rate: f32, freq: f32, gain_db: f32) -> Self {
        if gain_db.abs() < 0.05 {
            return Self::bypass();
        }
        let a = 10.0_f32.powf(gain_db / 40.0);
        let w0 = 2.0 * std::f32::consts::PI * (freq / sample_rate);
        let cos_w0 = w0.cos();
        let sin_w0 = w0.sin();
        let alpha = sin_w0 / 2.0 * 2.0_f32.sqrt();
        let two_sqrt_a_alpha = 2.0 * a.sqrt() * alpha;

        let b0 = a * ((a + 1.0) + (a - 1.0) * cos_w0 + two_sqrt_a_alpha);
        let b1 = -2.0 * a * ((a - 1.0) + (a + 1.0) * cos_w0);
        let b2 = a * ((a + 1.0) + (a - 1.0) * cos_w0 - two_sqrt_a_alpha);
        let a0 = (a + 1.0) - (a - 1.0) * cos_w0 + two_sqrt_a_alpha;
        let a1 = 2.0 * ((a - 1.0) - (a + 1.0) * cos_w0);
        let a2 = (a + 1.0) - (a - 1.0) * cos_w0 - two_sqrt_a_alpha;
        Self::normalized(b0, b1, b2, a0, a1, a2)
    }

    fn normalized(b0: f32, b1: f32, b2: f32, a0: f32, a1: f32, a2: f32) -> Self {
        let inv = 1.0 / a0.max(1e-6);
        Self {
            b0: b0 * inv,
            b1: b1 * inv,
            b2: b2 * inv,
            a1: a1 * inv,
            a2: a2 * inv,
            z1_l: 0.0,
            z2_l: 0.0,
            z1_r: 0.0,
            z2_r: 0.0,
        }
    }

    pub fn low_pass(sample_rate: f32, freq: f32, q: f32) -> Self {
        let f = freq.clamp(20.0, (sample_rate * 0.45).max(40.0));
        let w0 = 2.0 * std::f32::consts::PI * f / sample_rate.max(1.0);
        let cos_w0 = w0.cos();
        let sin_w0 = w0.sin();
        let alpha = sin_w0 / (2.0 * q.max(0.1));
        let b0 = (1.0 - cos_w0) * 0.5;
        let b1 = 1.0 - cos_w0;
        let b2 = (1.0 - cos_w0) * 0.5;
        let a0 = 1.0 + alpha;
        let a1 = -2.0 * cos_w0;
        let a2 = 1.0 - alpha;
        Self::normalized(b0, b1, b2, a0, a1, a2)
    }

    pub fn high_pass(sample_rate: f32, freq: f32, q: f32) -> Self {
        let f = freq.clamp(20.0, (sample_rate * 0.45).max(40.0));
        let w0 = 2.0 * std::f32::consts::PI * f / sample_rate.max(1.0);
        let cos_w0 = w0.cos();
        let sin_w0 = w0.sin();
        let alpha = sin_w0 / (2.0 * q.max(0.1));
        let b0 = (1.0 + cos_w0) * 0.5;
        let b1 = -(1.0 + cos_w0);
        let b2 = (1.0 + cos_w0) * 0.5;
        let a0 = 1.0 + alpha;
        let a1 = -2.0 * cos_w0;
        let a2 = 1.0 - alpha;
        Self::normalized(b0, b1, b2, a0, a1, a2)
    }

    pub fn reset(&mut self) {
        self.z1_l = 0.0;
        self.z2_l = 0.0;
        self.z1_r = 0.0;
        self.z2_r = 0.0;
    }

    #[inline]
    pub fn process(&mut self, l: f32, r: f32) -> (f32, f32) {
        let out_l = self.b0 * l + self.z1_l;
        self.z1_l = self.b1 * l - self.a1 * out_l + self.z2_l;
        self.z2_l = self.b2 * l - self.a2 * out_l;

        let out_r = self.b0 * r + self.z1_r;
        self.z1_r = self.b1 * r - self.a1 * out_r + self.z2_r;
        self.z2_r = self.b2 * r - self.a2 * out_r;
        (out_l, out_r)
    }
}

/// 3-band EQ processor implementing `base:audio/eq`.
#[derive(Debug, Clone, Copy)]
pub struct ThreeBandEq {
    low: StereoBiquad,
    mid: StereoBiquad,
    high: StereoBiquad,
    makeup_gain: f32,
    bypassed: bool,
}

impl ThreeBandEq {
    pub fn new(sample_rate: f32, eq: AudioEqParams) -> Self {
        if eq.is_neutral() {
            return Self {
                low: StereoBiquad::bypass(),
                mid: StereoBiquad::bypass(),
                high: StereoBiquad::bypass(),
                makeup_gain: 1.0,
                bypassed: true,
            };
        }
        Self {
            low: StereoBiquad::low_shelf(sample_rate, 160.0, eq.low_db.clamp(-18.0, 18.0)),
            mid: StereoBiquad::peaking(sample_rate, 1000.0, 1.0, eq.mid_db.clamp(-18.0, 18.0)),
            high: StereoBiquad::high_shelf(sample_rate, 6000.0, eq.high_db.clamp(-18.0, 18.0)),
            makeup_gain: 10.0_f32.powf(eq.gain_db.clamp(-24.0, 24.0) / 20.0),
            bypassed: false,
        }
    }

    #[inline]
    pub fn process(&mut self, l: f32, r: f32) -> (f32, f32) {
        if self.bypassed {
            return (l, r);
        }
        let (l, r) = self.low.process(l, r);
        let (l, r) = self.mid.process(l, r);
        let (l, r) = self.high.process(l, r);
        (l * self.makeup_gain, r * self.makeup_gain)
    }
}

impl AudioProcessor for ThreeBandEq {
    #[inline]
    fn process_sample(&mut self, l: f32, r: f32) -> (f32, f32) {
        self.process(l, r)
    }

    fn reset(&mut self) {
        self.low.reset();
        self.mid.reset();
        self.high.reset();
    }
}

/// A scheduled audio track clip for both real-time preview and offline export mixdown.
#[derive(Debug, Clone)]
pub struct AudioTrackClip {
    pub id: Uuid,
    pub buffer: Arc<AudioSampleBuffer>,
    /// Start position on timeline (seconds).
    pub start_sec: f64,
    /// Duration on timeline (seconds).
    pub duration_sec: f64,
    /// In-point offset into source buffer (seconds).
    pub in_point_sec: f64,
    /// Playback speed multiplier (> 0.0).
    pub speed: f64,
    /// Play audio clip backwards from end of trimmed range to `in_point_sec`.
    pub reversed: bool,
    /// Base linear gain (`0.0..=4.0`).
    pub volume: f32,
    /// Stereo pan (`-1.0` = hard left, `0.0` = center, `1.0` = hard right).
    pub pan: f32,
    pub muted: bool,
    pub loop_media: bool,
    pub fade_in_sec: f64,
    pub fade_out_sec: f64,
    pub fade_curve: CrossfadeCurve,
    /// Ordered audio effect chain (`base:audio/*` & `vendor:*` from `rona_core::AudioMixItem`).
    pub effects: Vec<ResolvedEffect>,
    /// Optional keyframed volume automation (`(local_time_sec, volume)` sorted by time).
    pub volume_keyframes: Vec<(f64, f32)>,
}

impl AudioTrackClip {
    /// Extracts keyframed volume automation from a Schema v1 `rona_core::Node`.
    pub fn volume_keyframes_from_node(node: &Node) -> Vec<(f64, f32)> {
        let Some(track) = node.anim.tracks.get(prop::AUDIO_VOLUME) else {
            return Vec::new();
        };
        let mut pts: Vec<(f64, f32)> = track
            .keyframes
            .iter()
            .filter_map(|kf| match kf.value {
                AnimValue::Float(v) => Some((kf.time, v)),
                _ => None,
            })
            .collect();
        pts.sort_by(|a, b| a.0.total_cmp(&b.0));
        pts
    }

    /// Evaluates effective linear gain at `local_time` (volume/keyframe * fade-in * fade-out).
    #[inline]
    pub fn gain_at(&self, local_time: f64) -> f32 {
        if self.muted || local_time < 0.0 || local_time >= self.duration_sec {
            return 0.0;
        }
        let base_vol = if self.volume_keyframes.is_empty() {
            self.volume
        } else {
            eval_linear_keyframes(&self.volume_keyframes, local_time, self.volume)
        };
        let mut gain = base_vol.max(0.0);

        if self.fade_in_sec > 1e-4 && local_time < self.fade_in_sec {
            let t = (local_time / self.fade_in_sec) as f32;
            gain *= self.fade_curve.gain(t);
        }
        let rem = (self.duration_sec - local_time).max(0.0);
        if self.fade_out_sec > 1e-4 && rem < self.fade_out_sec {
            let t = (rem / self.fade_out_sec) as f32;
            gain *= self.fade_curve.gain(t);
        }
        gain
    }
}

#[inline]
fn eval_linear_keyframes(kfs: &[(f64, f32)], t: f64, fallback: f32) -> f32 {
    if kfs.is_empty() {
        return fallback;
    }
    if t <= kfs[0].0 {
        return kfs[0].1;
    }
    if t >= kfs[kfs.len() - 1].0 {
        return kfs[kfs.len() - 1].1;
    }
    for w in kfs.windows(2) {
        let (t0, v0) = w[0];
        let (t1, v1) = w[1];
        if t >= t0 && t <= t1 {
            let span = (t1 - t0).max(1e-9);
            let frac = ((t - t0) / span) as f32;
            return v0 + (v1 - v0) * frac;
        }
    }
    fallback
}

fn effects_fingerprint(effects: &[ResolvedEffect]) -> u64 {
    let mut h = DefaultHasher::new();
    effects.len().hash(&mut h);
    for fx in effects {
        fx.id.hash(&mut h);
        let mut keys: Vec<&String> = fx.params.keys().collect();
        keys.sort();
        for k in keys {
            k.hash(&mut h);
            match &fx.params[k] {
                ParamValue::Float(v) => v.to_bits().hash(&mut h),
                ParamValue::Int(v) => v.hash(&mut h),
                ParamValue::Bool(v) => v.hash(&mut h),
                ParamValue::String(s) => s.hash(&mut h),
                ParamValue::Color(c) => c.0.hash(&mut h),
                ParamValue::Vec2(v) => {
                    v.x.to_bits().hash(&mut h);
                    v.y.to_bits().hash(&mut h);
                }
                ParamValue::Vec3(v) => {
                    for c in v {
                        c.to_bits().hash(&mut h);
                    }
                }
                ParamValue::Vec4(v) => {
                    for c in v {
                        c.to_bits().hash(&mut h);
                    }
                }
                ParamValue::Asset(id) => id.hash(&mut h),
            }
        }
    }
    h.finish()
}

/// Soft-clipping limiter (`tanh`-like smooth saturation above 0.95) preventing harsh digital clipping.
#[inline]
pub fn soft_clip(x: f32) -> f32 {
    if x.abs() <= 0.95 {
        x
    } else {
        x.signum() * (0.95 + 0.05 * ((x.abs() - 0.95) * 20.0).tanh())
    }
}

/// Unified pure-Rust multi-track DSP mixer shared 1:1 by real-time preview and offline export.
pub struct MultiTrackMixer {
    sample_rate: u32,
    registry: AudioEffectRegistry,
    effect_chains: HashMap<Uuid, (u64, Vec<Box<dyn AudioProcessor>>)>,
    last_meter: AudioMeter,
}

impl MultiTrackMixer {
    pub fn new(sample_rate: u32) -> Self {
        Self::with_registry(sample_rate, AudioEffectRegistry::with_base())
    }

    pub fn with_registry(sample_rate: u32, registry: AudioEffectRegistry) -> Self {
        Self {
            sample_rate: sample_rate.max(1),
            registry,
            effect_chains: HashMap::new(),
            last_meter: AudioMeter::default(),
        }
    }

    pub fn registry(&self) -> &AudioEffectRegistry {
        &self.registry
    }

    pub fn registry_mut(&mut self) -> &mut AudioEffectRegistry {
        self.effect_chains.clear();
        &mut self.registry
    }

    pub fn sample_rate(&self) -> u32 {
        self.sample_rate
    }

    pub fn last_meter(&self) -> AudioMeter {
        self.last_meter
    }

    pub fn reset_dsp_states(&mut self) {
        self.effect_chains.clear();
        self.last_meter = AudioMeter::default();
    }

    /// Mixes `num_frames` stereo frames starting at `timeline_start_sec` into `out_interleaved`
    /// (which must have length `num_frames * 2`), updating `self.last_meter`.
    pub fn mix_block(
        &mut self,
        clips: &[AudioTrackClip],
        timeline_start_sec: f64,
        out_interleaved: &mut [f32],
    ) -> AudioMeter {
        out_interleaved.fill(0.0);
        let num_frames = out_interleaved.len() / 2;
        if num_frames == 0 {
            self.last_meter = AudioMeter::default();
            return self.last_meter;
        }
        let sr = self.sample_rate as f64;
        let block_end = timeline_start_sec + (num_frames as f64 / sr);

        for clip in clips {
            if clip.muted || clip.duration_sec <= 0.0 {
                continue;
            }
            let clip_end = clip.start_sec + clip.duration_sec;
            if clip_end <= timeline_start_sec || clip.start_sec >= block_end {
                continue;
            }

            let fp = effects_fingerprint(&clip.effects);
            let chain_entry = self.effect_chains.entry(clip.id).or_insert_with(|| {
                (fp, self.registry.build_chain(self.sample_rate, &clip.effects))
            });
            if chain_entry.0 != fp {
                *chain_entry = (fp, self.registry.build_chain(self.sample_rate, &clip.effects));
            }
            let chain = &mut chain_entry.1;

            // Equal-power stereo pan law
            let pan_norm = (clip.pan.clamp(-1.0, 1.0) + 1.0) * 0.5;
            let pan_angle = pan_norm * std::f32::consts::FRAC_PI_2;
            let pan_l = pan_angle.cos() * std::f32::consts::SQRT_2;
            let pan_r = pan_angle.sin() * std::f32::consts::SQRT_2;

            let buf_sr = clip.buffer.sample_rate as f64;
            let speed = clip.speed.max(0.01);

            for i in 0..num_frames {
                let t = timeline_start_sec + (i as f64 / sr);
                let local_t = t - clip.start_sec;
                if local_t < 0.0 || local_t >= clip.duration_sec {
                    continue;
                }
                let gain = clip.gain_at(local_t);
                if gain <= 1e-6 {
                    continue;
                }
                let effective_local = if clip.reversed {
                    (clip.duration_sec - local_t - (1.0 / sr)).max(0.0)
                } else {
                    local_t
                };
                let media_t = clip.in_point_sec + effective_local * speed;
                let frame_pos = media_t * buf_sr;
                let (mut el, mut er) = clip.buffer.sample_linear(frame_pos, clip.loop_media);
                for proc in chain.iter_mut() {
                    (el, er) = proc.process_sample(el, er);
                }
                out_interleaved[i * 2] += el * gain * pan_l;
                out_interleaved[i * 2 + 1] += er * gain * pan_r;
            }
        }

        for s in out_interleaved.iter_mut() {
            *s = soft_clip(*s);
        }

        let meter = AudioMeter::from_stereo_block(out_interleaved);
        self.last_meter = meter;
        meter
    }
}
