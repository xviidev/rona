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
    Brightness,
    Contrast,
    Saturation,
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
    Typewriter,
    Pulse,
    Float,
    Shake,
    Spin,
    Glitch,
    Wiggle,
    Bounce,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MotionPreset {
    pub kind: MotionPresetKind,
    #[serde(default = "default_preset_duration")]
    pub duration: f64,
    #[serde(default)]
    pub delay: f64,
    #[serde(default)]
    pub easing: EasingKind,
    #[serde(default = "default_one")]
    pub intensity: f32,
    #[serde(default)]
    pub direction_deg: f32,
}

fn default_preset_duration() -> f64 {
    0.4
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

/// Gabungan animasi keyframe dan preset (In / Out / Loop) pada sebuah node `Rona`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct RonaAnimation {
    #[serde(default)]
    pub keyframes: Vec<Keyframe>,
    #[serde(default)]
    pub loop_mode: LoopMode,
    #[serde(default)]
    pub loop_duration: Option<f64>,
    #[serde(default)]
    pub fit_loop_to_duration: bool,
    #[serde(default)]
    pub in_preset: Option<MotionPreset>,
    #[serde(default)]
    pub out_preset: Option<MotionPreset>,
    #[serde(default)]
    pub loop_preset: Option<MotionPreset>,
}

/// Hasil evaluasi transformasi & properti animasi pada satu titik waktu.
#[derive(Debug, Clone, PartialEq)]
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
    let disp = if zeta < 1.0 {
        let wd = omega0 * (1.0 - zeta * zeta).sqrt();
        let envelope = (-zeta * omega0 * sim_t).exp();
        1.0 - envelope * ((wd * sim_t).cos() + (zeta * omega0 / wd) * (wd * sim_t).sin())
    } else {
        let envelope = (-omega0 * sim_t).exp();
        1.0 - envelope * (1.0 + omega0 * sim_t)
    };
    disp.clamp(-0.5, 1.5)
}

fn eval_cubic_bezier(x: f32, x1: f32, y1: f32, x2: f32, y2: f32) -> f32 {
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
    let loop_dur = anim.loop_duration.unwrap_or(duration);
    let sample_t = if anim.fit_loop_to_duration
        && anim.loop_mode == LoopMode::Repeat
        && duration > 0.0
        && loop_dur > 0.0
    {
        let cycles = (duration / loop_dur).round().max(1.0);
        let scaled = local_t * (cycles * loop_dur / duration);
        if scaled >= cycles * loop_dur - 1e-6 {
            loop_dur - 1e-7
        } else {
            scaled
        }
    } else {
        local_t
    };
    let looped_t = if anim.loop_mode == LoopMode::Repeat
        && loop_dur > 0.0
        && sample_t >= loop_dur - 1e-7
        && (sample_t - loop_dur).abs() < 1e-5
    {
        loop_dur
    } else {
        resolve_loop_time(sample_t, loop_dur, anim.loop_mode)
    };
    let mut out = eval_keyframes(&anim.keyframes, looped_t, loop_dur, base);

    if let Some(ref preset) = anim.in_preset {
        apply_in_preset(preset, local_t, &mut out);
    }
    if let Some(ref preset) = anim.out_preset {
        apply_out_preset(preset, local_t, duration, &mut out);
    }
    if let Some(ref preset) = anim.loop_preset {
        apply_loop_preset(preset, local_t, &mut out);
    }
    out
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
        MotionPresetKind::FadeIn => tr.opacity *= u,
        MotionPresetKind::PopIn => {
            tr.opacity *= (u * 2.0).clamp(0.0, 1.0);
            let s = 0.25 + 0.75 * u;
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
            if inv > 0.01 {
                let jitter = (raw * 36.0).sin() * 14.0 * amp * inv;
                tr.x += jitter;
                tr.skew_x += jitter * 0.6;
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

    match preset.kind {
        MotionPresetKind::FadeOut => tr.opacity *= 1.0 - u,
        MotionPresetKind::PopOut => {
            tr.opacity *= 1.0 - u;
            let s = 1.0 - 0.75 * u;
            tr.scale_x *= s;
            tr.scale_y *= s;
        }
        MotionPresetKind::SlideOut => {
            let rad = preset.direction_deg.to_radians();
            let dist = 160.0 * amp * u;
            tr.x += rad.cos() * dist;
            tr.y += rad.sin() * dist;
            tr.opacity *= 1.0 - u;
        }
        MotionPresetKind::Typewriter => {
            tr.text_reveal *= 1.0 - u;
        }
        MotionPresetKind::Spin => {
            tr.rotation_deg += 360.0 * amp * u;
            tr.opacity *= 1.0 - u;
        }
        MotionPresetKind::Bounce => {
            let b = apply_easing(&EasingKind::EaseInBack, raw);
            tr.y += 80.0 * amp * b;
            tr.opacity *= 1.0 - u;
        }
        MotionPresetKind::Glitch => {
            if u > 0.01 {
                let jitter = (raw * 36.0).sin() * 14.0 * amp * u;
                tr.x += jitter;
                tr.skew_x += jitter * 0.6;
                tr.opacity *= 1.0 - u;
            }
        }
        _ => {}
    }
}

fn apply_loop_preset(preset: &MotionPreset, local_t: f64, tr: &mut EvalTransform) {
    if preset.kind == MotionPresetKind::None || preset.duration <= 0.0 {
        return;
    }
    let phase = ((local_t / preset.duration) * std::f64::consts::TAU) as f32;
    let amp = preset.intensity;

    match preset.kind {
        MotionPresetKind::Pulse => {
            let s = 1.0 + 0.08 * amp * phase.sin();
            tr.scale_x *= s;
            tr.scale_y *= s;
        }
        MotionPresetKind::Float => {
            tr.y += 10.0 * amp * phase.sin();
        }
        MotionPresetKind::Bounce => {
            tr.y -= 18.0 * amp * phase.sin().abs();
        }
        MotionPresetKind::Shake => {
            tr.x += 6.0 * amp * (phase * 4.0).sin();
            tr.y += 3.0 * amp * (phase * 5.0).cos();
        }
        MotionPresetKind::Spin => {
            tr.rotation_deg += ((local_t / preset.duration) * 360.0) as f32 * amp;
        }
        MotionPresetKind::Wiggle => {
            tr.rotation_deg += 5.0 * amp * phase.sin();
        }
        MotionPresetKind::Glitch => {
            let step = (phase * 6.0).sin();
            if step > 0.75 {
                tr.x += 8.0 * amp;
                tr.skew_x += 6.0 * amp;
            }
        }
        _ => {}
    }
}
