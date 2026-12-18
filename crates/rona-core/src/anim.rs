use std::collections::{BTreeMap, BTreeSet, HashMap};

use serde::{Deserialize, Serialize};

use super::style::lerp_hex_color;

/// Kurva easing untuk interpolasi antar keyframe dan preset animasi.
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

/// Mode pengulangan animasi dalam rentang durasi node.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum LoopMode {
    #[default]
    Clamp,
    Repeat,
    PingPong,
}

/// Properti yang dapat dianimasikan oleh sebuah `Keyframe`.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AnimProp {
    X,
    Y,
    ScaleX,
    ScaleY,
    RotationDeg,
    SkewX,
    SkewY,
    AnchorX,
    AnchorY,
    Opacity,
    Color,
    TrimStart,
    TrimEnd,
    ClipLeft,
    ClipRight,
    ClipTop,
    ClipBottom,
    Blur,
    LetterSpacing,
    FontSize,
    StrokeWidth,
    CornerRadius,
    Volume,
    Pan,
    Speed,
    Brightness,
    Contrast,
    Saturation,
    Exposure,
    Vibrance,
    Temperature,
    Tint,
    Highlights,
    Shadows,
    Whites,
    Blacks,
    Fade,
    Clarity,
    Sharpen,
    Custom(String),
}

/// Nilai pada satu titik keyframe.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum AnimValue {
    Float(f32),
    Color(String),
}

/// Satu titik keyframe animasi yang ringkas, terstruktur, dan mudah diperluas.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Keyframe {
    /// Waktu (detik) relatif terhadap awal node, atau dari akhir bila `from_end = true`.
    pub time: f64,
    #[serde(default)]
    pub from_end: bool,
    #[serde(default)]
    pub easing: EasingKind,
    #[serde(default)]
    pub values: BTreeMap<AnimProp, AnimValue>,
}

impl Keyframe {
    pub fn at(time: f64) -> Self {
        Self {
            time,
            from_end: false,
            easing: EasingKind::Linear,
            values: BTreeMap::new(),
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

    pub fn with_f32(mut self, prop: AnimProp, val: f32) -> Self {
        self.values.insert(prop, AnimValue::Float(val));
        self
    }

    pub fn with_opt_f32(mut self, prop: AnimProp, val: Option<f32>) -> Self {
        if let Some(v) = val {
            self.values.insert(prop, AnimValue::Float(v));
        }
        self
    }

    pub fn with_color(mut self, prop: AnimProp, hex: impl Into<String>) -> Self {
        self.values.insert(prop, AnimValue::Color(hex.into()));
        self
    }

    pub fn set_f32(&mut self, prop: AnimProp, val: f32) {
        self.values.insert(prop, AnimValue::Float(val));
    }

    pub fn set_color(&mut self, prop: AnimProp, hex: impl Into<String>) {
        self.values.insert(prop, AnimValue::Color(hex.into()));
    }

    pub fn get_f32(&self, prop: &AnimProp) -> Option<f32> {
        match self.values.get(prop) {
            Some(AnimValue::Float(v)) => Some(*v),
            _ => None,
        }
    }

    pub fn get_color(&self, prop: &AnimProp) -> Option<&str> {
        match self.values.get(prop) {
            Some(AnimValue::Color(c)) => Some(c.as_str()),
            _ => None,
        }
    }

    /// Mengembalikan waktu absolut terhadap awal durasi node.
    pub fn resolved_time(&self, duration: f64) -> f64 {
        if self.from_end {
            (duration - self.time).max(0.0)
        } else {
            self.time
        }
    }
}

/// Preset animasi masuk/keluar/loop bergaya editor modern (ala CapCut).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum MotionPresetKind {
    #[default]
    None,
    FadeIn,
    FadeOut,
    PopIn,
    PopOut,
    SlideIn,
    SlideOut,
    ZoomIn,
    ZoomOut,
    BlurIn,
    BlurOut,
    WipeIn,
    WipeOut,
    FlipIn,
    FlipOut,
    TrackingIn,
    TrackingOut,
    Typewriter,
    Pulse,
    Float,
    Shake,
    Spin,
    Glitch,
    Wiggle,
    Bounce,
    Blink,
    Swing,
    Jello,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MotionPreset {
    pub kind: MotionPresetKind,
    #[serde(default = "default_preset_duration")]
    pub duration: f64,
    #[serde(default)]
    pub delay: f64,
    #[serde(default = "default_preset_easing")]
    pub easing: EasingKind,
    #[serde(default = "default_one")]
    pub intensity: f32,
    #[serde(default)]
    pub direction_deg: f32,
}

fn default_preset_duration() -> f64 {
    0.4
}

fn default_preset_easing() -> EasingKind {
    EasingKind::EaseOutCubic
}

fn default_one() -> f32 {
    1.0
}

impl Default for MotionPreset {
    fn default() -> Self {
        Self {
            kind: MotionPresetKind::None,
            duration: 0.4,
            delay: 0.0,
            easing: EasingKind::EaseOutCubic,
            intensity: 1.0,
            direction_deg: 0.0,
        }
    }
}

impl MotionPreset {
    /// Membuat `MotionPreset` baru dengan nilai default yang siap dikustomisasi.
    pub fn new(kind: MotionPresetKind) -> Self {
        Self {
            kind,
            ..Self::default()
        }
    }

    pub fn with_duration(mut self, duration: f64) -> Self {
        self.duration = duration.max(0.0);
        self
    }

    pub fn with_delay(mut self, delay: f64) -> Self {
        self.delay = delay.max(0.0);
        self
    }

    pub fn with_easing(mut self, easing: EasingKind) -> Self {
        self.easing = easing;
        self
    }

    pub fn with_intensity(mut self, intensity: f32) -> Self {
        self.intensity = intensity;
        self
    }

    pub fn with_direction(mut self, direction_deg: f32) -> Self {
        self.direction_deg = direction_deg;
        self
    }
}

/// Spesifikasi pengulangan animasi dalam rentang durasi node.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, Default)]
pub struct LoopSpec {
    #[serde(default)]
    pub mode: LoopMode,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub duration: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub count: Option<u32>,
    #[serde(default)]
    pub fit_to_duration: bool,
}

impl LoopSpec {
    pub fn is_default(&self) -> bool {
        self.mode == LoopMode::Clamp
            && self.duration.is_none()
            && self.count.is_none()
            && !self.fit_to_duration
    }
}

/// Kumpulan preset animasi terkelompok (`enter`, `exit`, `active`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct AnimationPresets {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub enter: Vec<MotionPreset>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub exit: Vec<MotionPreset>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub active: Vec<MotionPreset>,
}

impl AnimationPresets {
    pub fn is_empty(&self) -> bool {
        self.enter.is_empty() && self.exit.is_empty() && self.active.is_empty()
    }
}

/// Gabungan animasi keyframe dan preset (`enter` / `exit` / `active`) pada sebuah node `Rona` (Skema v2).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct RonaAnimation {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub keyframes: Vec<Keyframe>,
    #[serde(default, skip_serializing_if = "LoopSpec::is_default")]
    pub looping: LoopSpec,
    #[serde(default, skip_serializing_if = "AnimationPresets::is_empty")]
    pub presets: AnimationPresets,
}

impl RonaAnimation {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn with_keyframe(mut self, keyframe: Keyframe) -> Self {
        self.keyframes.push(keyframe);
        self
    }

    pub fn with_keyframes(mut self, keyframes: impl IntoIterator<Item = Keyframe>) -> Self {
        self.keyframes.extend(keyframes);
        self
    }

    pub fn with_loop_mode(mut self, loop_mode: LoopMode) -> Self {
        self.looping.mode = loop_mode;
        self
    }

    pub fn with_loop_duration(mut self, loop_duration: f64) -> Self {
        self.looping.duration = Some(loop_duration.max(0.0));
        self
    }

    pub fn with_loop_count(mut self, loop_count: u32) -> Self {
        self.looping.count = Some(loop_count);
        self
    }

    pub fn with_in_preset(mut self, preset: MotionPreset) -> Self {
        self.presets.enter.push(preset);
        self
    }

    pub fn with_out_preset(mut self, preset: MotionPreset) -> Self {
        self.presets.exit.push(preset);
        self
    }

    pub fn with_loop_preset(mut self, preset: MotionPreset) -> Self {
        self.presets.active.push(preset);
        self
    }

    pub fn with_in_presets(mut self, presets: impl IntoIterator<Item = MotionPreset>) -> Self {
        self.presets.enter.extend(presets);
        self
    }

    pub fn with_out_presets(mut self, presets: impl IntoIterator<Item = MotionPreset>) -> Self {
        self.presets.exit.extend(presets);
        self
    }

    pub fn with_loop_presets(mut self, presets: impl IntoIterator<Item = MotionPreset>) -> Self {
        self.presets.active.extend(presets);
        self
    }

    /// Mengembalikan `true` jika tidak ada keyframe maupun preset aktif.
    pub fn is_empty(&self) -> bool {
        let is_active = |p: &MotionPreset| p.kind != MotionPresetKind::None;
        let has_in = self.presets.enter.iter().any(is_active);
        let has_out = self.presets.exit.iter().any(is_active);
        let has_loop = self.presets.active.iter().any(is_active);
        self.keyframes.is_empty() && !has_in && !has_out && !has_loop
    }
}

/// Hasil evaluasi transformasi & properti animasi pada satu titik waktu.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EvalTransform {
    pub x: f32,
    pub y: f32,
    pub scale_x: f32,
    pub scale_y: f32,
    pub rotation_deg: f32,
    pub skew_x: f32,
    pub skew_y: f32,
    pub anchor_x: f32,
    pub anchor_y: f32,
    pub opacity: f32,
    pub color: Option<String>,
    pub trim_start: f32,
    pub trim_end: f32,
    pub clip_left: f32,
    pub clip_right: f32,
    pub clip_top: f32,
    pub clip_bottom: f32,
    pub blur: f32,
    pub letter_spacing: f32,
    pub font_size: Option<f32>,
    pub stroke_width: Option<f32>,
    pub corner_radius: Option<f32>,
    pub volume: Option<f32>,
    pub pan: Option<f32>,
    pub brightness: f32,
    pub contrast: f32,
    pub saturation: f32,
    pub exposure: Option<f32>,
    pub vibrance: Option<f32>,
    pub temperature: Option<f32>,
    pub tint: Option<f32>,
    pub highlights: Option<f32>,
    pub shadows: Option<f32>,
    pub whites: Option<f32>,
    pub blacks: Option<f32>,
    pub fade: Option<f32>,
    pub clarity: Option<f32>,
    pub sharpen: Option<f32>,
    pub scalars: HashMap<String, f32>,
    pub colors: HashMap<String, String>,
    /// Rasio visibilitas teks (0.0..=1.0) untuk preset seperti Typewriter.
    pub text_reveal: f32,
}

impl Default for EvalTransform {
    fn default() -> Self {
        Self {
            x: 0.0,
            y: 0.0,
            scale_x: 1.0,
            scale_y: 1.0,
            rotation_deg: 0.0,
            skew_x: 0.0,
            skew_y: 0.0,
            anchor_x: 0.5,
            anchor_y: 0.5,
            opacity: 1.0,
            color: None,
            trim_start: 0.0,
            trim_end: 1.0,
            clip_left: 0.0,
            clip_right: 1.0,
            clip_top: 0.0,
            clip_bottom: 1.0,
            blur: 0.0,
            letter_spacing: 0.0,
            font_size: None,
            stroke_width: None,
            corner_radius: None,
            volume: None,
            pan: None,
            brightness: 0.0,
            contrast: 1.0,
            saturation: 1.0,
            exposure: None,
            vibrance: None,
            temperature: None,
            tint: None,
            highlights: None,
            shadows: None,
            whites: None,
            blacks: None,
            fade: None,
            clarity: None,
            sharpen: None,
            scalars: HashMap::new(),
            colors: HashMap::new(),
            text_reveal: 1.0,
        }
    }
}

/// Menghitung nilai kurva easing untuk `t` di rentang `0.0..=1.0`.
pub fn apply_easing(kind: &EasingKind, t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    match kind {
        EasingKind::Linear => t,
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
            const C1: f32 = 1.70158;
            const C3: f32 = C1 + 1.0;
            C3 * t * t * t - C1 * t * t
        }
        EasingKind::EaseOutBack => {
            const C1: f32 = 1.70158;
            const C3: f32 = C1 + 1.0;
            1.0 + C3 * (t - 1.0).powi(3) + C1 * (t - 1.0).powi(2)
        }
        EasingKind::EaseInOutBack => {
            const C1: f32 = 1.70158;
            const C2: f32 = C1 * 1.525;
            if t < 0.5 {
                ((2.0 * t).powi(2) * ((C2 + 1.0) * 2.0 * t - C2)) / 2.0
            } else {
                ((2.0 * t - 2.0).powi(2) * ((C2 + 1.0) * (t * 2.0 - 2.0) + C2) + 2.0) / 2.0
            }
        }
        EasingKind::EaseOutBounce => ease_out_bounce(t),
        EasingKind::EaseOutElastic => {
            if t <= 0.0 {
                0.0
            } else if t >= 1.0 {
                1.0
            } else {
                const C4: f32 = (2.0 * std::f32::consts::PI) / 3.0;
                2.0_f32.powf(-10.0 * t) * ((t * 10.0 - 0.75) * C4).sin() + 1.0
            }
        }
        EasingKind::Spring => eval_spring(t, 180.0, 14.0, 1.0),
        EasingKind::SpringPhysics {
            stiffness,
            damping,
            mass,
        } => eval_spring(t, *stiffness, *damping, *mass),
        EasingKind::Hold => {
            if t >= 1.0 {
                1.0
            } else {
                0.0
            }
        }
        EasingKind::CubicBezier([x1, y1, x2, y2]) => eval_cubic_bezier(t, *x1, *y1, *x2, *y2),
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

fn ease_out_bounce(mut t: f32) -> f32 {
    const N1: f32 = 7.5625;
    const D1: f32 = 2.75;
    if t < 1.0 / D1 {
        N1 * t * t
    } else if t < 2.0 / D1 {
        t -= 1.5 / D1;
        N1 * t * t + 0.75
    } else if t < 2.5 / D1 {
        t -= 2.25 / D1;
        N1 * t * t + 0.9375
    } else {
        t -= 2.625 / D1;
        N1 * t * t + 0.984375
    }
}

fn eval_spring(t: f32, stiffness: f32, damping: f32, mass: f32) -> f32 {
    if t <= 0.0 {
        return 0.0;
    }
    if t >= 1.0 {
        return 1.0;
    }
    let m = mass.max(0.05);
    let k = stiffness.max(1.0);
    let c = damping.max(0.1);
    let omega0 = (k / m).sqrt();
    let zeta = c / (2.0 * (k * m).sqrt());
    // Skala waktu simulasi pegas agar selesai mendekati t = 1.0
    let sim_t = t * 1.2;
    let disp = if zeta < 1.0 - 1e-4 {
        let wd = omega0 * (1.0 - zeta * zeta).sqrt();
        let envelope = (-zeta * omega0 * sim_t).exp();
        1.0 - envelope * ((wd * sim_t).cos() + (zeta * omega0 / wd) * (wd * sim_t).sin())
    } else if zeta > 1.0 + 1e-4 {
        let sq = (zeta * zeta - 1.0).sqrt();
        let r1 = -omega0 * (zeta - sq);
        let r2 = -omega0 * (zeta + sq);
        let denom = r1 - r2;
        let c1 = -r2 / denom;
        let c2 = r1 / denom;
        1.0 - (c1 * (r1 * sim_t).exp() + c2 * (r2 * sim_t).exp())
    } else {
        let envelope = (-omega0 * sim_t).exp();
        1.0 - envelope * (1.0 + omega0 * sim_t)
    };
    disp.clamp(-0.5, 1.5)
}

fn eval_cubic_bezier(x: f32, x1: f32, y1: f32, x2: f32, y2: f32) -> f32 {
    if x <= 0.0 {
        return 0.0;
    }
    if x >= 1.0 {
        return 1.0;
    }
    let sample_x = |u: f32| -> f32 {
        let inv = 1.0 - u;
        3.0 * inv * inv * u * x1 + 3.0 * inv * u * u * x2 + u * u * u
    };
    let sample_y = |u: f32| -> f32 {
        let inv = 1.0 - u;
        3.0 * inv * inv * u * y1 + 3.0 * inv * u * u * y2 + u * u * u
    };

    let mut lo = 0.0_f32;
    let mut hi = 1.0_f32;
    for _ in 0..16 {
        let mid = 0.5 * (lo + hi);
        if sample_x(mid) < x {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    sample_y(0.5 * (lo + hi))
}

/// Memetakan waktu lokal ke dalam rentang `[0.0, duration]` sesuai `LoopMode`.
pub fn resolve_loop_time(local_t: f64, duration: f64, loop_mode: LoopMode) -> f64 {
    if duration <= 0.0 {
        return 0.0;
    }
    match loop_mode {
        LoopMode::Clamp => local_t.clamp(0.0, duration),
        LoopMode::Repeat => local_t.rem_euclid(duration),
        LoopMode::PingPong => {
            let period = duration * 2.0;
            let m = local_t.rem_euclid(period);
            if m <= duration {
                m
            } else {
                period - m
            }
        }
    }
}

fn lerp_f32(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

fn eval_prop_f32(
    keyframes: &[(f64, &Keyframe)],
    t: f64,
    prop: &AnimProp,
    default: f32,
) -> f32 {
    let mut prev: Option<(f64, f32, &EasingKind)> = None;
    for &(kt, kf) in keyframes {
        if let Some(val) = kf.get_f32(prop) {
            if kt <= t {
                prev = Some((kt, val, &kf.easing));
            } else {
                return match prev {
                    None => val,
                    Some((pt, pval, easing)) => {
                        let span = (kt - pt).max(1e-6);
                        let raw_u = ((t - pt) / span).clamp(0.0, 1.0) as f32;
                        let u = apply_easing(easing, raw_u);
                        lerp_f32(pval, val, u)
                    }
                };
            }
        }
    }
    prev.map(|(_, v, _)| v).unwrap_or(default)
}

fn eval_opt_prop_f32(
    keyframes: &[(f64, &Keyframe)],
    t: f64,
    prop: &AnimProp,
    default: Option<f32>,
) -> Option<f32> {
    if !keyframes.iter().any(|(_, k)| k.get_f32(prop).is_some()) {
        return default;
    }
    Some(eval_prop_f32(keyframes, t, prop, default.unwrap_or(0.0)))
}

fn eval_prop_color(
    keyframes: &[(f64, &Keyframe)],
    t: f64,
    prop: &AnimProp,
    default: Option<&str>,
) -> Option<String> {
    let mut prev: Option<(f64, &str, &EasingKind)> = None;
    for &(kt, kf) in keyframes {
        if let Some(val) = kf.get_color(prop) {
            if kt <= t {
                prev = Some((kt, val, &kf.easing));
            } else {
                return match prev {
                    None => Some(val.to_string()),
                    Some((pt, pval, easing)) => {
                        let span = (kt - pt).max(1e-6);
                        let raw_u = ((t - pt) / span).clamp(0.0, 1.0) as f32;
                        let u = apply_easing(easing, raw_u);
                        Some(lerp_hex_color(pval, val, u))
                    }
                };
            }
        }
    }
    prev.map(|(_, v, _)| v.to_string())
        .or_else(|| default.map(ToOwned::to_owned))
}

/// Mengevaluasi daftar keyframe pada waktu `local_t` dengan basis `base`.
pub fn eval_keyframes(
    keyframes: &[Keyframe],
    local_t: f64,
    duration: f64,
    base: &EvalTransform,
) -> EvalTransform {
    if keyframes.is_empty() {
        return base.clone();
    }
    let mut sorted: Vec<(f64, &Keyframe)> = keyframes
        .iter()
        .map(|k| (k.resolved_time(duration), k))
        .collect();
    sorted.sort_by(|a, b| a.0.total_cmp(&b.0));

    let (scalars, colors) = eval_custom_props(&sorted, local_t, base);

    EvalTransform {
        x: eval_prop_f32(&sorted, local_t, &AnimProp::X, base.x),
        y: eval_prop_f32(&sorted, local_t, &AnimProp::Y, base.y),
        scale_x: eval_prop_f32(&sorted, local_t, &AnimProp::ScaleX, base.scale_x),
        scale_y: eval_prop_f32(&sorted, local_t, &AnimProp::ScaleY, base.scale_y),
        rotation_deg: eval_prop_f32(&sorted, local_t, &AnimProp::RotationDeg, base.rotation_deg),
        skew_x: eval_prop_f32(&sorted, local_t, &AnimProp::SkewX, base.skew_x),
        skew_y: eval_prop_f32(&sorted, local_t, &AnimProp::SkewY, base.skew_y),
        anchor_x: eval_prop_f32(&sorted, local_t, &AnimProp::AnchorX, base.anchor_x),
        anchor_y: eval_prop_f32(&sorted, local_t, &AnimProp::AnchorY, base.anchor_y),
        opacity: eval_prop_f32(&sorted, local_t, &AnimProp::Opacity, base.opacity).clamp(0.0, 1.0),
        color: eval_prop_color(&sorted, local_t, &AnimProp::Color, base.color.as_deref()),
        trim_start: eval_prop_f32(&sorted, local_t, &AnimProp::TrimStart, base.trim_start)
            .clamp(0.0, 1.0),
        trim_end: eval_prop_f32(&sorted, local_t, &AnimProp::TrimEnd, base.trim_end)
            .clamp(0.0, 1.0),
        clip_left: eval_prop_f32(&sorted, local_t, &AnimProp::ClipLeft, base.clip_left)
            .clamp(0.0, 1.0),
        clip_right: eval_prop_f32(&sorted, local_t, &AnimProp::ClipRight, base.clip_right)
            .clamp(0.0, 1.0),
        clip_top: eval_prop_f32(&sorted, local_t, &AnimProp::ClipTop, base.clip_top)
            .clamp(0.0, 1.0),
        clip_bottom: eval_prop_f32(&sorted, local_t, &AnimProp::ClipBottom, base.clip_bottom)
            .clamp(0.0, 1.0),
        blur: eval_prop_f32(&sorted, local_t, &AnimProp::Blur, base.blur).max(0.0),
        letter_spacing: eval_prop_f32(
            &sorted,
            local_t,
            &AnimProp::LetterSpacing,
            base.letter_spacing,
        ),
        font_size: eval_opt_prop_f32(&sorted, local_t, &AnimProp::FontSize, base.font_size),
        stroke_width: eval_opt_prop_f32(
            &sorted,
            local_t,
            &AnimProp::StrokeWidth,
            base.stroke_width,
        ),
        corner_radius: eval_opt_prop_f32(
            &sorted,
            local_t,
            &AnimProp::CornerRadius,
            base.corner_radius,
        ),
        volume: eval_opt_prop_f32(&sorted, local_t, &AnimProp::Volume, base.volume),
        pan: eval_opt_prop_f32(&sorted, local_t, &AnimProp::Pan, base.pan),
        brightness: eval_prop_f32(&sorted, local_t, &AnimProp::Brightness, base.brightness),
        contrast: eval_prop_f32(&sorted, local_t, &AnimProp::Contrast, base.contrast),
        saturation: eval_prop_f32(&sorted, local_t, &AnimProp::Saturation, base.saturation),
        exposure: eval_opt_prop_f32(&sorted, local_t, &AnimProp::Exposure, base.exposure),
        vibrance: eval_opt_prop_f32(&sorted, local_t, &AnimProp::Vibrance, base.vibrance),
        temperature: eval_opt_prop_f32(&sorted, local_t, &AnimProp::Temperature, base.temperature),
        tint: eval_opt_prop_f32(&sorted, local_t, &AnimProp::Tint, base.tint),
        highlights: eval_opt_prop_f32(&sorted, local_t, &AnimProp::Highlights, base.highlights),
        shadows: eval_opt_prop_f32(&sorted, local_t, &AnimProp::Shadows, base.shadows),
        whites: eval_opt_prop_f32(&sorted, local_t, &AnimProp::Whites, base.whites),
        blacks: eval_opt_prop_f32(&sorted, local_t, &AnimProp::Blacks, base.blacks),
        fade: eval_opt_prop_f32(&sorted, local_t, &AnimProp::Fade, base.fade),
        clarity: eval_opt_prop_f32(&sorted, local_t, &AnimProp::Clarity, base.clarity),
        sharpen: eval_opt_prop_f32(&sorted, local_t, &AnimProp::Sharpen, base.sharpen),
        scalars,
        colors,
        text_reveal: base.text_reveal,
    }
}

fn eval_custom_props(
    keyframes: &[(f64, &Keyframe)],
    t: f64,
    base: &EvalTransform,
) -> (HashMap<String, f32>, HashMap<String, String>) {
    let mut scalar_keys: BTreeSet<&str> = base.scalars.keys().map(String::as_str).collect();
    let mut color_keys: BTreeSet<&str> = base.colors.keys().map(String::as_str).collect();
    for (_, kf) in keyframes {
        for (prop, val) in &kf.values {
            if let AnimProp::Custom(name) = prop {
                match val {
                    AnimValue::Float(_) => {
                        scalar_keys.insert(name.as_str());
                    }
                    AnimValue::Color(_) => {
                        color_keys.insert(name.as_str());
                    }
                }
            }
        }
    }

    let mut scalars = HashMap::with_capacity(scalar_keys.len());
    for key in scalar_keys {
        let prop = AnimProp::Custom(key.to_string());
        let def = base.scalars.get(key).copied().unwrap_or(0.0);
        scalars.insert(key.to_string(), eval_prop_f32(keyframes, t, &prop, def));
    }

    let mut colors = HashMap::with_capacity(color_keys.len());
    for key in color_keys {
        let prop = AnimProp::Custom(key.to_string());
        let def = base.colors.get(key).map(String::as_str);
        if let Some(c) = eval_prop_color(keyframes, t, &prop, def) {
            colors.insert(key.to_string(), c);
        }
    }

    (scalars, colors)
}

/// Mengevaluasi `RonaAnimation` lengkap (keyframe + loop + in/out/loop preset).
pub fn eval_animation(
    anim: &RonaAnimation,
    local_t: f64,
    duration: f64,
    base: &EvalTransform,
) -> EvalTransform {
    let loop_dur = anim.looping.duration.unwrap_or(duration);
    let clamped_t = local_t.max(0.0);
    let sample_t = if anim.looping.fit_to_duration && duration > 0.0 && loop_dur > 0.0 {
        match anim.looping.mode {
            LoopMode::Repeat => {
                let cycles = (duration / loop_dur).round().max(1.0);
                clamped_t * (cycles * loop_dur / duration)
            }
            LoopMode::PingPong => {
                let period = loop_dur * 2.0;
                let cycles = (duration / period).round().max(1.0);
                clamped_t * (cycles * period / duration)
            }
            LoopMode::Clamp => clamped_t,
        }
    } else {
        clamped_t
    };
    let is_repeat_cycle_end = anim.looping.mode == LoopMode::Repeat
        && loop_dur > 0.0
        && sample_t > 0.0
        && {
            let k = (sample_t / loop_dur).round();
            k >= 1.0 && (sample_t - k * loop_dur).abs() < 1e-5
        };
    let looped_t = if let Some(max_loops) = anim.looping.count {
        if max_loops == 0 || loop_dur <= 0.0 {
            0.0
        } else {
            let period = match anim.looping.mode {
                LoopMode::Clamp => loop_dur,
                LoopMode::Repeat => loop_dur,
                LoopMode::PingPong => loop_dur * 2.0,
            };
            let max_t = period * max_loops as f64;
            if sample_t >= max_t - 1e-6 {
                match anim.looping.mode {
                    LoopMode::PingPong => 0.0,
                    LoopMode::Clamp | LoopMode::Repeat => loop_dur,
                }
            } else if is_repeat_cycle_end {
                loop_dur
            } else {
                resolve_loop_time(sample_t, loop_dur, anim.looping.mode)
            }
        }
    } else if is_repeat_cycle_end {
        loop_dur
    } else {
        resolve_loop_time(sample_t, loop_dur, anim.looping.mode)
    };
    let mut out = eval_keyframes(&anim.keyframes, looped_t, loop_dur, base);

    for preset in &anim.presets.enter {
        apply_in_preset(preset, local_t, &mut out);
    }
    for preset in &anim.presets.exit {
        apply_out_preset(preset, local_t, duration, &mut out);
    }
    for preset in &anim.presets.active {
        apply_loop_preset(preset, local_t, anim.looping.mode, anim.looping.count, &mut out);
    }
    out
}

fn apply_wipe_clip(direction_deg: f32, hidden_fraction: f32, tr: &mut EvalTransform) {
    let f = hidden_fraction.clamp(0.0, 1.0);
    let rad = direction_deg.to_radians();
    let cos = rad.cos();
    let sin = rad.sin();
    if cos.abs() >= sin.abs() {
        if cos >= 0.0 {
            tr.clip_right = tr.clip_right.min(1.0 - f);
        } else {
            tr.clip_left = tr.clip_left.max(f);
        }
    } else if sin >= 0.0 {
        tr.clip_bottom = tr.clip_bottom.min(1.0 - f);
    } else {
        tr.clip_top = tr.clip_top.max(f);
    }
}

fn apply_flip_scale(direction_deg: f32, scale_factor: f32, tr: &mut EvalTransform) {
    let rad = direction_deg.to_radians();
    if rad.cos().abs() >= rad.sin().abs() {
        tr.scale_x *= scale_factor;
    } else {
        tr.scale_y *= scale_factor;
    }
}

fn apply_glitch_offset(raw: f32, strength: f32, amp: f32, tr: &mut EvalTransform) {
    if strength > 0.01 {
        let jitter = (raw * 36.0).sin() * 14.0 * amp * strength;
        tr.x += jitter;
        tr.skew_x += jitter * 0.6;
    }
}

fn apply_in_preset(preset: &MotionPreset, local_t: f64, tr: &mut EvalTransform) {
    if preset.kind == MotionPresetKind::None || preset.duration <= 0.0 {
        return;
    }
    let elapsed = local_t - preset.delay;
    let raw = (elapsed / preset.duration).clamp(0.0, 1.0) as f32;
    let u = apply_easing(&preset.easing, raw);
    let inv = 1.0 - u;
    let amp = preset.intensity;

    match preset.kind {
        MotionPresetKind::FadeIn => tr.opacity = (tr.opacity * u.clamp(0.0, 1.0)).clamp(0.0, 1.0),
        MotionPresetKind::PopIn => {
            tr.opacity = (tr.opacity * (u * 2.0).clamp(0.0, 1.0)).clamp(0.0, 1.0);
            let s = (0.25 + 0.75 * u).max(0.0);
            tr.scale_x *= s;
            tr.scale_y *= s;
        }
        MotionPresetKind::SlideIn => {
            let rad = preset.direction_deg.to_radians();
            let dist = 160.0 * amp * inv;
            tr.x += rad.cos() * dist;
            tr.y += rad.sin() * dist;
            tr.opacity *= (u * 1.5).clamp(0.0, 1.0);
        }
        MotionPresetKind::ZoomIn => {
            let s = 1.0 + 0.65 * amp * inv;
            tr.scale_x *= s;
            tr.scale_y *= s;
            tr.opacity *= (u * 1.6).clamp(0.0, 1.0);
        }
        MotionPresetKind::BlurIn => {
            tr.blur += 18.0 * amp * inv;
            tr.opacity *= (u * 1.5).clamp(0.0, 1.0);
        }
        MotionPresetKind::WipeIn => {
            apply_wipe_clip(preset.direction_deg, inv, tr);
        }
        MotionPresetKind::FlipIn => {
            apply_flip_scale(preset.direction_deg, u.max(0.001), tr);
            tr.opacity *= (u * 2.0).clamp(0.0, 1.0);
        }
        MotionPresetKind::TrackingIn => {
            tr.letter_spacing += 24.0 * amp * inv;
            tr.opacity *= (u * 1.5).clamp(0.0, 1.0);
        }
        MotionPresetKind::Typewriter => {
            tr.text_reveal *= u;
        }
        MotionPresetKind::Bounce => {
            let b = apply_easing(&EasingKind::EaseOutBounce, raw);
            tr.y -= (1.0 - b) * 80.0 * amp;
            tr.opacity *= (u * 2.0).clamp(0.0, 1.0);
        }
        MotionPresetKind::Spin => {
            tr.rotation_deg -= 360.0 * amp * inv;
            tr.opacity *= (u * 2.0).clamp(0.0, 1.0);
        }
        MotionPresetKind::Glitch => {
            apply_glitch_offset(raw, inv, amp, tr);
            if inv > 0.01 {
                tr.opacity *= (u * 1.8).clamp(0.0, 1.0);
            }
        }
        _ => {}
    }
}

fn apply_out_preset(preset: &MotionPreset, local_t: f64, duration: f64, tr: &mut EvalTransform) {
    if preset.kind == MotionPresetKind::None || preset.duration <= 0.0 || duration <= 0.0 {
        return;
    }
    let start = (duration - preset.duration - preset.delay).max(0.0);
    if local_t <= start {
        return;
    }
    let raw = ((local_t - start) / preset.duration).clamp(0.0, 1.0) as f32;
    let u = apply_easing(&preset.easing, raw);
    let amp = preset.intensity;
    let out_alpha = (1.0 - u).clamp(0.0, 1.0);

    match preset.kind {
        MotionPresetKind::FadeOut => tr.opacity = (tr.opacity * out_alpha).clamp(0.0, 1.0),
        MotionPresetKind::PopOut => {
            tr.opacity = (tr.opacity * out_alpha).clamp(0.0, 1.0);
            let s = (1.0 - 0.75 * u).max(0.0);
            tr.scale_x *= s;
            tr.scale_y *= s;
        }
        MotionPresetKind::SlideOut => {
            let rad = preset.direction_deg.to_radians();
            let dist = 160.0 * amp * u;
            tr.x += rad.cos() * dist;
            tr.y += rad.sin() * dist;
            tr.opacity = (tr.opacity * out_alpha).clamp(0.0, 1.0);
        }
        MotionPresetKind::ZoomOut => {
            let s = (1.0 + 0.65 * amp * u).max(0.0);
            tr.scale_x *= s;
            tr.scale_y *= s;
            tr.opacity = (tr.opacity * out_alpha).clamp(0.0, 1.0);
        }
        MotionPresetKind::BlurOut => {
            tr.blur += (18.0 * amp * u).max(0.0);
            tr.opacity = (tr.opacity * out_alpha).clamp(0.0, 1.0);
        }
        MotionPresetKind::WipeOut => {
            apply_wipe_clip(preset.direction_deg, u, tr);
        }
        MotionPresetKind::FlipOut => {
            apply_flip_scale(preset.direction_deg, out_alpha, tr);
            tr.opacity = (tr.opacity * out_alpha).clamp(0.0, 1.0);
        }
        MotionPresetKind::TrackingOut => {
            tr.letter_spacing += 24.0 * amp * u;
            tr.opacity = (tr.opacity * out_alpha).clamp(0.0, 1.0);
        }
        MotionPresetKind::Typewriter => {
            tr.text_reveal = (tr.text_reveal * out_alpha).clamp(0.0, 1.0);
        }
        MotionPresetKind::Spin => {
            tr.rotation_deg += 360.0 * amp * u;
            tr.opacity = (tr.opacity * out_alpha).clamp(0.0, 1.0);
        }
        MotionPresetKind::Bounce => {
            let b = apply_easing(&EasingKind::EaseInBack, raw);
            tr.y += 80.0 * amp * b;
            tr.opacity = (tr.opacity * out_alpha).clamp(0.0, 1.0);
        }
        MotionPresetKind::Glitch => {
            apply_glitch_offset(raw, u, amp, tr);
            if u > 0.01 {
                tr.opacity = (tr.opacity * out_alpha).clamp(0.0, 1.0);
            }
        }
        _ => {}
    }
}

fn apply_loop_preset(
    preset: &MotionPreset,
    local_t: f64,
    loop_mode: LoopMode,
    loop_count: Option<u32>,
    tr: &mut EvalTransform,
) {
    if preset.kind == MotionPresetKind::None || preset.duration <= 0.0 {
        return;
    }
    let active_t = local_t - preset.delay;
    if active_t < 0.0 {
        return;
    }
    let cycle_period = match loop_mode {
        LoopMode::PingPong => preset.duration * 2.0,
        LoopMode::Clamp | LoopMode::Repeat => preset.duration,
    };
    if let Some(max_loops) = loop_count {
        if max_loops == 0 || active_t >= max_loops as f64 * cycle_period {
            return;
        }
    }
    let cycle_t = match loop_mode {
        LoopMode::PingPong => resolve_loop_time(active_t, preset.duration, LoopMode::PingPong),
        LoopMode::Clamp | LoopMode::Repeat => active_t.rem_euclid(preset.duration),
    };
    let raw_u = (cycle_t / preset.duration).clamp(0.0, 1.0) as f32;
    let eased_u = apply_easing(&preset.easing, raw_u);
    let phase = eased_u * std::f32::consts::TAU;
    let amp = preset.intensity;
    let dir_rad = preset.direction_deg.to_radians();
    let (dir_sin, dir_cos) = dir_rad.sin_cos();

    match preset.kind {
        MotionPresetKind::Pulse => {
            let s = (1.0 + 0.08 * amp * phase.sin()).max(0.0);
            tr.scale_x *= s;
            tr.scale_y *= s;
        }
        MotionPresetKind::Float => {
            let disp = 10.0 * amp * phase.sin();
            tr.x -= dir_sin * disp;
            tr.y += dir_cos * disp;
        }
        MotionPresetKind::Bounce => {
            let disp = 18.0 * amp * phase.sin().abs();
            tr.x += dir_sin * disp;
            tr.y -= dir_cos * disp;
        }
        MotionPresetKind::Shake => {
            let sx = 6.0 * amp * (phase * 4.0).sin();
            let sy = 3.0 * amp * (phase * 5.0).cos();
            tr.x += sx * dir_cos - sy * dir_sin;
            tr.y += sx * dir_sin + sy * dir_cos;
        }
        MotionPresetKind::Spin => {
            let dir_sign = if dir_cos < 0.0 { -1.0 } else { 1.0 };
            let turns = match loop_mode {
                LoopMode::PingPong => eased_u,
                LoopMode::Clamp | LoopMode::Repeat => {
                    (active_t / preset.duration).floor() as f32 + eased_u
                }
            };
            tr.rotation_deg += turns * 360.0 * amp * dir_sign;
        }
        MotionPresetKind::Wiggle => {
            let dir_sign = if dir_cos < 0.0 { -1.0 } else { 1.0 };
            tr.rotation_deg += 5.0 * amp * phase.sin() * dir_sign;
        }
        MotionPresetKind::Glitch => {
            let step = (phase * 6.0).sin();
            if step > 0.75 {
                tr.x += 8.0 * amp * dir_cos;
                tr.y += 8.0 * amp * dir_sin;
                tr.skew_x += 6.0 * amp;
            }
        }
        MotionPresetKind::Blink => {
            let depth = (0.8 * amp).clamp(0.0, 1.0);
            let wave = 0.5 + 0.5 * phase.cos();
            tr.opacity = (tr.opacity * (1.0 - depth * (1.0 - wave))).clamp(0.0, 1.0);
        }
        MotionPresetKind::Swing => {
            let dir_sign = if dir_cos < 0.0 { -1.0 } else { 1.0 };
            tr.rotation_deg += 12.0 * amp * phase.sin() * dir_sign;
        }
        MotionPresetKind::Jello => {
            let squash = 0.12 * amp * phase.sin();
            tr.scale_x *= (1.0 + squash).max(0.2);
            tr.scale_y *= (1.0 - squash).max(0.2);
            tr.skew_x += 4.0 * amp * (phase * 2.0).cos();
        }
        _ => {}
    }
}

/// Preset kurva Speed Ramp populer (seperti CapCut / Premiere Pro).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SpeedRampPreset {
    Normal,
    Montage,
    Hero,
    Bullet,
    FlashIn,
    FlashOut,
}

impl SpeedRampPreset {
    pub fn label(self) -> &'static str {
        match self {
            Self::Normal => "Normal (1x)",
            Self::Montage => "Montage",
            Self::Hero => "Hero",
            Self::Bullet => "Bullet",
            Self::FlashIn => "Flash In",
            Self::FlashOut => "Flash Out",
        }
    }

    pub fn all() -> &'static [Self] {
        &[
            Self::Normal,
            Self::Montage,
            Self::Hero,
            Self::Bullet,
            Self::FlashIn,
            Self::FlashOut,
        ]
    }

    /// Titik kontrol `(norm_t_0_1, speed_multiplier)` untuk preset.
    pub fn control_points(self) -> &'static [(f64, f32)] {
        match self {
            Self::Normal => &[],
            Self::Montage => &[
                (0.0, 2.5),
                (0.28, 0.45),
                (0.65, 0.45),
                (1.0, 2.2),
            ],
            Self::Hero => &[
                (0.0, 1.0),
                (0.22, 3.0),
                (0.45, 0.35),
                (0.75, 0.35),
                (1.0, 1.0),
            ],
            Self::Bullet => &[
                (0.0, 2.8),
                (0.32, 0.25),
                (0.68, 0.25),
                (1.0, 2.8),
            ],
            Self::FlashIn => &[(0.0, 4.0), (0.35, 1.0), (1.0, 1.0)],
            Self::FlashOut => &[(0.0, 1.0), (0.65, 1.0), (1.0, 4.0)],
        }
    }
}

/// Mengecek apakah `anim` memiliki keyframe kecepatan (`AnimProp::Speed`).
pub fn has_speed_ramp(anim: &RonaAnimation) -> bool {
    anim.keyframes
        .iter()
        .any(|kf| kf.values.contains_key(&AnimProp::Speed))
}

/// Mengevaluasi kecepatan sesaat (multiplier `0.1..=8.0`) pada waktu lokal `local_t`.
pub fn eval_speed_at(anim: &RonaAnimation, local_t: f64, base_speed: f64) -> f64 {
    let base = base_speed.clamp(0.1, 8.0);
    if !has_speed_ramp(anim) {
        return base;
    }
    let mut pts: Vec<(f64, f64, &EasingKind)> = anim
        .keyframes
        .iter()
        .filter_map(|kf| {
            kf.values.get(&AnimProp::Speed).and_then(|v| match v {
                AnimValue::Float(f) => Some((kf.time, (*f as f64).clamp(0.1, 8.0), &kf.easing)),
                _ => None,
            })
        })
        .collect();
    if pts.is_empty() {
        return base;
    }
    pts.sort_by(|a, b| a.0.total_cmp(&b.0));
    if local_t <= pts[0].0 {
        return pts[0].1;
    }
    if local_t >= pts[pts.len() - 1].0 {
        return pts[pts.len() - 1].1;
    }
    for win in pts.windows(2) {
        let (t0, v0, ease) = win[0];
        let (t1, v1, _) = win[1];
        if local_t >= t0 && local_t <= t1 {
            let span = (t1 - t0).max(1e-9);
            let raw = ((local_t - t0) / span).clamp(0.0, 1.0) as f32;
            let k = apply_easing(ease, raw) as f64;
            return (v0 + (v1 - v0) * k).clamp(0.1, 8.0);
        }
    }
    base
}

/// Mengintegrasikan kurva kecepatan `∫_0^local_t speed(τ) dτ` untuk memetakan waktu lokal
/// timeline menjadi waktu sumber media secara akurat (trapezoidal composite).
pub fn integrate_speed_curve(anim: &RonaAnimation, local_t: f64, base_speed: f64) -> f64 {
    let t = local_t.max(0.0);
    let base = base_speed.clamp(0.1, 8.0);
    if t <= 1e-9 {
        return 0.0;
    }
    if !has_speed_ramp(anim) {
        return t * base;
    }
    // Resolusi adaptif (~15ms/step, minimal 32 step, maksimal 256 step)
    let steps = ((t * 64.0).ceil() as usize).clamp(32, 256);
    let dt = t / steps as f64;
    let mut sum = 0.5 * (eval_speed_at(anim, 0.0, base) + eval_speed_at(anim, t, base));
    for i in 1..steps {
        sum += eval_speed_at(anim, i as f64 * dt, base);
    }
    (sum * dt).max(0.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn new_in_out_presets_modify_expected_properties() {
        let base = EvalTransform::default();

        let anim_zoom = RonaAnimation::new()
            .with_in_preset(
                MotionPreset::new(MotionPresetKind::ZoomIn)
                    .with_duration(0.5)
                    .with_easing(EasingKind::Linear),
            )
            .with_out_preset(
                MotionPreset::new(MotionPresetKind::ZoomOut)
                    .with_duration(0.5)
                    .with_easing(EasingKind::Linear),
            );
        let at_start = eval_animation(&anim_zoom, 0.0, 2.0, &base);
        assert!(at_start.scale_x > 1.5);
        assert_eq!(at_start.opacity, 0.0);
        let at_mid = eval_animation(&anim_zoom, 1.0, 2.0, &base);
        assert!((at_mid.scale_x - 1.0).abs() < 1e-4);
        assert!((at_mid.opacity - 1.0).abs() < 1e-4);
        let at_end = eval_animation(&anim_zoom, 2.0, 2.0, &base);
        assert!(at_end.scale_x > 1.5);
        assert_eq!(at_end.opacity, 0.0);

        let anim_blur = RonaAnimation::new()
            .with_in_preset(MotionPreset::new(MotionPresetKind::BlurIn).with_duration(0.5))
            .with_out_preset(MotionPreset::new(MotionPresetKind::BlurOut).with_duration(0.5));
        assert!(eval_animation(&anim_blur, 0.0, 2.0, &base).blur > 10.0);
        assert!((eval_animation(&anim_blur, 1.0, 2.0, &base).blur - 0.0).abs() < 1e-4);
        assert!(eval_animation(&anim_blur, 2.0, 2.0, &base).blur > 10.0);

        let anim_wipe = RonaAnimation::new()
            .with_in_preset(MotionPreset::new(MotionPresetKind::WipeIn).with_duration(0.5))
            .with_out_preset(
                MotionPreset::new(MotionPresetKind::WipeOut)
                    .with_duration(0.5)
                    .with_direction(180.0),
            );
        assert!((eval_animation(&anim_wipe, 0.0, 2.0, &base).clip_right - 0.0).abs() < 1e-4);
        assert!((eval_animation(&anim_wipe, 1.0, 2.0, &base).clip_right - 1.0).abs() < 1e-4);
        assert!((eval_animation(&anim_wipe, 2.0, 2.0, &base).clip_left - 1.0).abs() < 1e-4);

        let anim_flip_track = RonaAnimation::new()
            .with_in_preset(MotionPreset::new(MotionPresetKind::FlipIn).with_duration(0.5))
            .with_out_preset(MotionPreset::new(MotionPresetKind::TrackingOut).with_duration(0.5));
        assert!(eval_animation(&anim_flip_track, 0.0, 2.0, &base).scale_x < 0.01);
        assert!(eval_animation(&anim_flip_track, 2.0, 2.0, &base).letter_spacing > 20.0);
    }

    #[test]
    fn loop_preset_respects_delay_and_loop_count() {
        let base = EvalTransform::default();
        let anim = RonaAnimation::new()
            .with_loop_count(2)
            .with_loop_preset(
                MotionPreset::new(MotionPresetKind::Swing)
                    .with_duration(1.0)
                    .with_delay(0.5)
                    .with_easing(EasingKind::Linear),
            );

        // Before delay (0.5s): no rotation applied
        assert_eq!(eval_animation(&anim, 0.25, 4.0, &base).rotation_deg, 0.0);
        // Active during cycle 1 (0.5 + 0.25 = 0.75s -> phase pi/2 -> sin = 1)
        assert!((eval_animation(&anim, 0.75, 4.0, &base).rotation_deg - 12.0).abs() < 1e-3);
        // After 2 cycles (0.5 + 2.0 = 2.5s): loop stops
        assert_eq!(eval_animation(&anim, 2.75, 4.0, &base).rotation_deg, 0.0);

        // Also verify Blink & Jello produce expected modulation
        let blink = RonaAnimation::new().with_loop_preset(
            MotionPreset::new(MotionPresetKind::Blink)
                .with_duration(1.0)
                .with_easing(EasingKind::Linear),
        );
        assert!(eval_animation(&blink, 0.5, 2.0, &base).opacity < 0.3);

        let jello = RonaAnimation::new().with_loop_preset(
            MotionPreset::new(MotionPresetKind::Jello)
                .with_duration(1.0)
                .with_easing(EasingKind::Linear),
        );
        let j = eval_animation(&jello, 0.25, 2.0, &base);
        assert!(j.scale_x > 1.0 && j.scale_y < 1.0);
    }

    #[test]
    fn keyframe_loop_count_clamps_after_max_cycles() {
        let base = EvalTransform::default();
        let anim = RonaAnimation::new()
            .with_loop_mode(LoopMode::Repeat)
            .with_loop_duration(1.0)
            .with_loop_count(2)
            .with_keyframes([
                Keyframe::at(0.0).with_f32(AnimProp::X, 0.0),
                Keyframe::at(1.0).with_f32(AnimProp::X, 100.0),
            ]);

        assert!((eval_animation(&anim, 0.5, 5.0, &base).x - 50.0).abs() < 1e-3);
        assert!((eval_animation(&anim, 1.5, 5.0, &base).x - 50.0).abs() < 1e-3);
        // Past 2 cycles (t >= 2.0), it stays clamped at 100.0
        assert!((eval_animation(&anim, 3.5, 5.0, &base).x - 100.0).abs() < 1e-3);
        assert!(!anim.is_empty());
        assert!(RonaAnimation::new().is_empty());
    }

    #[test]
    fn speed_ramp_eval_and_integration_match_analytic_linear_area() {
        let mut anim = RonaAnimation::default();
        // Kecepatan naik linear dari 1.0x di t=0 ke 3.0x di t=2 -> luas tepat = (1+3)/2 * 2 = 4.0s
        anim.keyframes.push(
            Keyframe::at(0.0)
                .with_f32(AnimProp::Speed, 1.0)
                .with_easing(EasingKind::Linear),
        );
        anim.keyframes.push(
            Keyframe::at(2.0)
                .with_f32(AnimProp::Speed, 3.0)
                .with_easing(EasingKind::Linear),
        );
        assert!((eval_speed_at(&anim, 1.0, 1.0) - 2.0).abs() < 1e-4);
        let integrated = integrate_speed_curve(&anim, 2.0, 1.0);
        assert!(
            (integrated - 4.0).abs() < 1e-3,
            "expected ~4.0, got {integrated}"
        );
        // Tanpa keyframe kecepatan -> tepat sama dengan t * base_speed
        let empty = RonaAnimation::default();
        assert!((integrate_speed_curve(&empty, 3.0, 1.5) - 4.5).abs() < 1e-6);
    }
}
