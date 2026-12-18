//! Sistem animasi berbasis *per-property track* (`BTreeMap<String, Track>`) untuk Rona Schema v1.
//!
//! Setiap properti (baik bawaan seperti `"frame.x"`, `"frame.width"`, `"transform.rotation"`,
//! `"style.opacity"`, maupun parameter efek eksternal seperti `"effect.radius"`) memiliki
//! daftar keyframe, kurva easing, dan aturan pengulangan (`LoopSpec`) yang independen.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::primitives::{Color, Vec2};

/// Konstanta property path standar sebagai petunjuk (tetap menerima path terbuka apa pun).
pub mod prop {
    pub const FRAME_X: &str = "frame.x";
    pub const FRAME_Y: &str = "frame.y";
    pub const FRAME_WIDTH: &str = "frame.width";
    pub const FRAME_HEIGHT: &str = "frame.height";

    pub const TRANSFORM_SCALE_X: &str = "transform.scale.x";
    pub const TRANSFORM_SCALE_Y: &str = "transform.scale.y";
    pub const TRANSFORM_ROTATION: &str = "transform.rotation";
    pub const TRANSFORM_SKEW_X: &str = "transform.skew.x";
    pub const TRANSFORM_SKEW_Y: &str = "transform.skew.y";
    pub const TRANSFORM_ANCHOR_X: &str = "transform.anchor.x";
    pub const TRANSFORM_ANCHOR_Y: &str = "transform.anchor.y";

    pub const STYLE_OPACITY: &str = "style.opacity";
    pub const STYLE_FILL: &str = "style.fill";
    pub const STYLE_STROKE_WIDTH: &str = "style.stroke_width";
    pub const STYLE_CORNER_RADIUS: &str = "style.corner_radius";

    pub const AUDIO_VOLUME: &str = "audio.volume";
    pub const AUDIO_PAN: &str = "audio.pan";

    pub const MEDIA_SPEED: &str = "content.speed";
    pub const PATH_TRIM_START: &str = "content.trim_start";
    pub const PATH_TRIM_END: &str = "content.trim_end";
    pub const TEXT_FONT_SIZE: &str = "content.font_size";
    pub const TEXT_LETTER_SPACING: &str = "content.letter_spacing";
    pub const TEXT_REVEAL: &str = "content.text_reveal";

    /// Helper membentuk path parameter efek, mis. `effect_param("radius")` -> `"effect.radius"`.
    pub fn effect_param(name: &str) -> String {
        format!("effect.{name}")
    }
}

/// Kurva easing untuk interpolasi antar keyframe dan transisi.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum EasingKind {
    #[default]
    Linear,
    EaseIn,
    EaseOut,
    EaseInOut,
    EaseInCubic,
    EaseOutCubic,
    EaseInOutCubic,
    EaseInBack,
    EaseOutBack,
    EaseInOutBack,
    EaseOutBounce,
    EaseOutElastic,
    Spring,
    SpringPhysics {
        stiffness: f32,
        damping: f32,
        mass: f32,
    },
    Hold,
    CubicBezier([f32; 4]),
    Steps {
        count: u32,
        #[serde(default)]
        jump_start: bool,
    },
}

/// Mode pengulangan satu track animasi.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum LoopMode {
    #[default]
    Clamp,
    Repeat,
    PingPong,
}

/// Spesifikasi pengulangan per-track.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, Default)]
pub struct LoopSpec {
    #[serde(default)]
    pub mode: LoopMode,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub duration: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub count: Option<u32>,
    #[serde(default, skip_serializing_if = "is_false")]
    pub fit_to_duration: bool,
}

fn is_false(v: &bool) -> bool {
    !*v
}

impl LoopSpec {
    pub fn is_default(&self) -> bool {
        self.mode == LoopMode::Clamp
            && self.duration.is_none()
            && self.count.is_none()
            && !self.fit_to_duration
    }
}

/// Nilai pada satu titik keyframe.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum AnimValue {
    Float(f32),
    Vec2(Vec2),
    Color(Color),
}

impl AnimValue {
    pub fn as_f32(&self) -> Option<f32> {
        match self {
            Self::Float(v) => Some(*v),
            _ => None,
        }
    }

    pub fn as_vec2(&self) -> Option<Vec2> {
        match self {
            Self::Vec2(v) => Some(*v),
            _ => None,
        }
    }

    pub fn as_color(&self) -> Option<&Color> {
        match self {
            Self::Color(c) => Some(c),
            _ => None,
        }
    }

    pub fn is_finite(&self) -> bool {
        match self {
            Self::Float(v) => v.is_finite(),
            Self::Vec2(v) => v.is_finite(),
            Self::Color(_) => true,
        }
    }

    pub fn lerp(&self, other: &Self, t: f32) -> Self {
        match (self, other) {
            (Self::Float(a), Self::Float(b)) => Self::Float(a + (b - a) * t),
            (Self::Vec2(a), Self::Vec2(b)) => Self::Vec2(a.lerp(*b, t)),
            (Self::Color(a), Self::Color(b)) => Self::Color(a.lerp(b, t)),
            (a, b) => {
                if t < 0.5 {
                    a.clone()
                } else {
                    b.clone()
                }
            }
        }
    }
}

impl From<f32> for AnimValue {
    fn from(v: f32) -> Self {
        Self::Float(v)
    }
}

impl From<Vec2> for AnimValue {
    fn from(v: Vec2) -> Self {
        Self::Vec2(v)
    }
}

impl From<Color> for AnimValue {
    fn from(v: Color) -> Self {
        Self::Color(v)
    }
}

/// Satu titik keyframe milik sebuah `Track` properti tunggal.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TrackKeyframe {
    /// Waktu (detik) relatif terhadap awal node, atau dari akhir bila `from_end = true`.
    pub time: f64,
    #[serde(default, skip_serializing_if = "is_false")]
    pub from_end: bool,
    pub value: AnimValue,
    #[serde(default)]
    pub easing: EasingKind,
}

impl TrackKeyframe {
    pub fn new(time: f64, value: impl Into<AnimValue>) -> Self {
        Self {
            time,
            from_end: false,
            value: value.into(),
            easing: EasingKind::Linear,
        }
    }

    pub fn with_from_end(mut self, from_end: bool) -> Self {
        self.from_end = from_end;
        self
    }

    pub fn with_easing(mut self, easing: EasingKind) -> Self {
        self.easing = easing;
        self
    }

    pub fn resolved_time(&self, duration: f64) -> f64 {
        if self.from_end {
            (duration - self.time).max(0.0)
        } else {
            self.time
        }
    }
}

/// Jalur animasi untuk satu properti tunggal (easing & looping independen).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct Track {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub keyframes: Vec<TrackKeyframe>,
    #[serde(default, skip_serializing_if = "LoopSpec::is_default")]
    pub looping: LoopSpec,
}

impl Track {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn from_keyframes(keyframes: impl IntoIterator<Item = TrackKeyframe>) -> Self {
        Self {
            keyframes: keyframes.into_iter().collect(),
            looping: LoopSpec::default(),
        }
    }

    pub fn with_keyframe(mut self, kf: TrackKeyframe) -> Self {
        self.keyframes.push(kf);
        self
    }

    pub fn with_loop(mut self, looping: LoopSpec) -> Self {
        self.looping = looping;
        self
    }

    pub fn is_empty(&self) -> bool {
        self.keyframes.is_empty()
    }

    /// Mengevaluasi nilai track ini pada `local_t` dengan durasi total `duration`.
    pub fn evaluate(&self, local_t: f64, duration: f64) -> Option<AnimValue> {
        if self.keyframes.is_empty() {
            return None;
        }
        let mut pts: Vec<(f64, &TrackKeyframe)> = self
            .keyframes
            .iter()
            .map(|kf| (kf.resolved_time(duration), kf))
            .collect();
        pts.sort_by(|a, b| a.0.total_cmp(&b.0));

        let max_t = pts.last().map(|(t, _)| *t).unwrap_or(0.0);
        let t = resolve_loop_time(local_t, duration, max_t, &self.looping);

        if t <= pts[0].0 {
            return Some(pts[0].1.value.clone());
        }
        if t >= pts[pts.len() - 1].0 {
            return Some(pts[pts.len() - 1].1.value.clone());
        }

        for pair in pts.windows(2) {
            let (t0, kf0) = pair[0];
            let (t1, kf1) = pair[1];
            if t >= t0 && t <= t1 {
                let span = t1 - t0;
                if span <= 1e-9 {
                    return Some(kf1.value.clone());
                }
                let u = ((t - t0) / span) as f32;
                let eased = apply_easing(u, &kf0.easing);
                return Some(kf0.value.lerp(&kf1.value, eased));
            }
        }
        Some(pts[pts.len() - 1].1.value.clone())
    }
}

/// Kumpulan track animasi per-properti pada sebuah `Node` (Schema v1).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct Animation {
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub tracks: BTreeMap<String, Track>,
}

impl Animation {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn is_empty(&self) -> bool {
        self.tracks.values().all(Track::is_empty)
    }

    pub fn with_track(mut self, path: impl Into<String>, track: Track) -> Self {
        self.tracks.insert(path.into(), track);
        self
    }

    pub fn add_keyframe(&mut self, path: impl Into<String>, kf: TrackKeyframe) {
        self.tracks
            .entry(path.into())
            .or_default()
            .keyframes
            .push(kf);
    }

    /// Mengevaluasi seluruh track pada `local_t` dan mengembalikan peta `property_path -> AnimValue`.
    pub fn evaluate(&self, local_t: f64, duration: f64) -> EvalAnimation {
        let mut values = BTreeMap::new();
        for (path, track) in &self.tracks {
            if let Some(v) = track.evaluate(local_t, duration) {
                values.insert(path.clone(), v);
            }
        }
        EvalAnimation { values }
    }
}

/// Hasil evaluasi seluruh track animasi pada satu titik waktu.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct EvalAnimation {
    pub values: BTreeMap<String, AnimValue>,
}

impl EvalAnimation {
    pub fn get_f32(&self, path: &str) -> Option<f32> {
        self.values.get(path).and_then(AnimValue::as_f32)
    }

    pub fn get_vec2(&self, path: &str) -> Option<Vec2> {
        self.values.get(path).and_then(AnimValue::as_vec2)
    }

    pub fn get_color(&self, path: &str) -> Option<&Color> {
        self.values.get(path).and_then(AnimValue::as_color)
    }

    /// Mengembalikan seluruh parameter efek (`"effect.<name>"`) yang teranimasi.
    pub fn effect_overrides(&self) -> BTreeMap<&str, &AnimValue> {
        self.values
            .iter()
            .filter_map(|(k, v)| k.strip_prefix("effect.").map(|name| (name, v)))
            .collect()
    }
}

/// Memetakan waktu lokal sesuai konfigurasi `LoopSpec`.
pub fn resolve_loop_time(local_t: f64, duration: f64, max_kf_t: f64, looping: &LoopSpec) -> f64 {
    let mut t = local_t.max(0.0);
    if looping.fit_to_duration && duration > 1e-6 && max_kf_t > 1e-6 {
        t = (t / duration).clamp(0.0, 1.0) * max_kf_t;
        return t;
    }

    let cycle = looping.duration.unwrap_or(max_kf_t);
    if cycle <= 1e-6 || looping.mode == LoopMode::Clamp {
        return t;
    }

    let cycle_idx = (t / cycle).floor() as u64;
    if let Some(max_count) = looping.count {
        if max_count > 0 && cycle_idx >= max_count as u64 {
            return match looping.mode {
                LoopMode::PingPong if max_count % 2 == 0 => 0.0,
                _ => cycle,
            };
        }
    }

    let rem = t % cycle;
    match looping.mode {
        LoopMode::Clamp => t,
        LoopMode::Repeat => rem,
        LoopMode::PingPong => {
            if cycle_idx % 2 == 1 {
                cycle - rem
            } else {
                rem
            }
        }
    }
}

/// Menghitung nilai easing untuk `t` dalam rentang `0.0..=1.0`.
pub fn apply_easing(t: f32, easing: &EasingKind) -> f32 {
    let t = t.clamp(0.0, 1.0);
    match easing {
        EasingKind::Linear => t,
        EasingKind::Hold => {
            if t >= 1.0 {
                1.0
            } else {
                0.0
            }
        }
        EasingKind::EaseIn => t * t,
        EasingKind::EaseOut => 1.0 - (1.0 - t) * (1.0 - t),
        EasingKind::EaseInOut => {
            if t < 0.5 {
                2.0 * t * t
            } else {
                1.0 - (-2.0 * t + 2.0).powi(2) / 2.0
            }
        }
        EasingKind::EaseInCubic => t * t * t,
        EasingKind::EaseOutCubic => 1.0 - (1.0 - t).powi(3),
        EasingKind::EaseInOutCubic => {
            if t < 0.5 {
                4.0 * t * t * t
            } else {
                1.0 - (-2.0 * t + 2.0).powi(3) / 2.0
            }
        }
        EasingKind::EaseInBack => {
            let c1 = 1.70158_f32;
            let c3 = c1 + 1.0;
            c3 * t * t * t - c1 * t * t
        }
        EasingKind::EaseOutBack => {
            let c1 = 1.70158_f32;
            let c3 = c1 + 1.0;
            1.0 + c3 * (t - 1.0).powi(3) + c1 * (t - 1.0).powi(2)
        }
        EasingKind::EaseInOutBack => {
            let c1 = 1.70158_f32;
            let c2 = c1 * 1.525;
            if t < 0.5 {
                ((2.0 * t).powi(2) * ((c2 + 1.0) * 2.0 * t - c2)) / 2.0
            } else {
                ((2.0 * t - 2.0).powi(2) * ((c2 + 1.0) * (t * 2.0 - 2.0) + c2) + 2.0) / 2.0
            }
        }
        EasingKind::EaseOutBounce => ease_out_bounce(t),
        EasingKind::EaseOutElastic => {
            if t <= 0.0 {
                0.0
            } else if t >= 1.0 {
                1.0
            } else {
                let c4 = (2.0 * std::f32::consts::PI) / 3.0;
                2.0_f32.powf(-10.0 * t) * ((t * 10.0 - 0.75) * c4).sin() + 1.0
            }
        }
        EasingKind::Spring => spring_eval(t, 180.0, 14.0, 1.0),
        EasingKind::SpringPhysics {
            stiffness,
            damping,
            mass,
        } => spring_eval(t, *stiffness, *damping, *mass),
        EasingKind::CubicBezier([x1, y1, x2, y2]) => cubic_bezier_eval(t, *x1, *y1, *x2, *y2),
        EasingKind::Steps { count, jump_start } => {
            let n = (*count).max(1) as f32;
            if *jump_start {
                ((t * n).ceil() / n).clamp(0.0, 1.0)
            } else {
                ((t * n).floor() / n).clamp(0.0, 1.0)
            }
        }
    }
}

fn ease_out_bounce(mut x: f32) -> f32 {
    let n1 = 7.5625_f32;
    let d1 = 2.75_f32;
    if x < 1.0 / d1 {
        n1 * x * x
    } else if x < 2.0 / d1 {
        x -= 1.5 / d1;
        n1 * x * x + 0.75
    } else if x < 2.5 / d1 {
        x -= 2.25 / d1;
        n1 * x * x + 0.9375
    } else {
        x -= 2.625 / d1;
        n1 * x * x + 0.984375
    }
}

fn spring_eval(t: f32, stiffness: f32, damping: f32, mass: f32) -> f32 {
    if t <= 0.0 {
        return 0.0;
    }
    if t >= 1.0 {
        return 1.0;
    }
    let m = mass.max(0.01);
    let k = stiffness.max(1.0);
    let c = damping.max(0.01);
    let omega0 = (k / m).sqrt();
    let zeta = c / (2.0 * (k * m).sqrt());
    let val = if zeta < 1.0 {
        let wd = omega0 * (1.0 - zeta * zeta).sqrt();
        1.0 - (-zeta * omega0 * t).exp() * ((wd * t).cos() + (zeta * omega0 / wd) * (wd * t).sin())
    } else {
        1.0 - (-omega0 * t).exp() * (1.0 + omega0 * t)
    };
    val
}

fn cubic_bezier_eval(x: f32, x1: f32, y1: f32, x2: f32, y2: f32) -> f32 {
    let mut u = x;
    for _ in 0..8 {
        let bx = sample_bezier(u, x1, x2) - x;
        let dx = sample_bezier_deriv(u, x1, x2);
        if dx.abs() < 1e-6 {
            break;
        }
        u = (u - bx / dx).clamp(0.0, 1.0);
    }
    sample_bezier(u, y1, y2)
}

fn sample_bezier(u: f32, p1: f32, p2: f32) -> f32 {
    let inv = 1.0 - u;
    3.0 * inv * inv * u * p1 + 3.0 * inv * u * u * p2 + u * u * u
}

fn sample_bezier_deriv(u: f32, p1: f32, p2: f32) -> f32 {
    let inv = 1.0 - u;
    3.0 * inv * inv * p1 + 6.0 * inv * u * (p2 - p1) + 3.0 * u * u * (1.0 - p2)
}

/// Mengecek apakah `Animation` memiliki track kecepatan (`content.speed`).
pub fn has_speed_ramp(anim: &Animation) -> bool {
    anim.tracks
        .get(prop::MEDIA_SPEED)
        .is_some_and(|t| !t.keyframes.is_empty())
}

/// Mengevaluasi kecepatan efektif pada `local_t` berdasarkan track `content.speed` atau `base_speed`.
pub fn eval_speed_at(anim: &Animation, base_speed: f64, local_t: f64, duration: f64) -> f64 {
    if let Some(track) = anim.tracks.get(prop::MEDIA_SPEED) {
        if let Some(AnimValue::Float(v)) = track.evaluate(local_t, duration) {
            return (v as f64).clamp(0.05, 16.0);
        }
    }
    base_speed.clamp(0.05, 16.0)
}

/// Mengintegrasikan kurva kecepatan dari `0.0..=local_t` menggunakan aturan trapesium (deterministik).
pub fn integrate_speed_curve(anim: &Animation, base_speed: f64, local_t: f64, duration: f64) -> f64 {
    if local_t <= 0.0 {
        return 0.0;
    }
    if !has_speed_ramp(anim) {
        return local_t * base_speed.clamp(0.05, 16.0);
    }
    let steps = ((local_t * 60.0).ceil() as usize).clamp(4, 2048);
    let dt = local_t / steps as f64;
    let mut sum = 0.0;
    let mut prev = eval_speed_at(anim, base_speed, 0.0, duration);
    for i in 1..=steps {
        let t = i as f64 * dt;
        let cur = eval_speed_at(anim, base_speed, t, duration);
        sum += 0.5 * (prev + cur) * dt;
        prev = cur;
    }
    sum
}
