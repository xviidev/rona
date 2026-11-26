use serde::{Deserialize, Serialize};
use std::collections::HashMap;

/// Spesifikasi ukuran kanvas dasar untuk Element atau Template.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CanvasSpec {
    pub width: u32,
    pub height: u32,
    #[serde(default)]
    pub aspect_ratio: Option<String>,
}

impl Default for CanvasSpec {
    fn default() -> Self {
        Self {
            width: 1080,
            height: 1920,
            aspect_ratio: Some("9:16".to_string()),
        }
    }
}

/// Spesifikasi font yang dibutuhkan oleh Element atau Template.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FontSpec {
    pub family: String,
    #[serde(default)]
    pub weights: Vec<u16>,
    #[serde(default)]
    pub asset_rel_path: Option<String>,
}

/// Nilai dinamis yang bisa diikat ke node/properti (mis. `{ "bind": "page.title" }` atau nilai statis).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Bindable<T> {
    Bound { bind: String },
    Value(T),
}

/// Jenis pewarnaan (solid atau gradient).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Paint {
    Solid {
        color: String, // hex / rgba string
    },
    LinearGradient {
        start: [f32; 2],
        end: [f32; 2],
        stops: Vec<GradientStop>,
    },
    RadialGradient {
        center: [f32; 2],
        radius: f32,
        stops: Vec<GradientStop>,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GradientStop {
    pub offset: f32, // 0.0 .. 1.0
    pub color: String,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, Default, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum BlendMode {
    #[default]
    Normal,
    Multiply,
    Screen,
    Overlay,
    Darken,
    Lighten,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum EasingKind {
    Linear,
    #[default]
    EaseOut,
    EaseIn,
    EaseInOut,
    Spring,
    /// Step keyframe: mempertahankan nilai awal hingga waktu keyframe berikutnya.
    Hold,
    /// Kurva Cubic Bezier kustom `[x1, y1, x2, y2]` (mis. `[0.22, 1.0, 0.36, 1.0]`).
    CubicBezier([f32; 4]),
}

/// Mode pengulangan animasi layer/group ketika `loop_period` disetel.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, Default, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum LoopMode {
    /// Mengulang dari awal setiap `loop_period` (`t % period`).
    #[default]
    Repeat,
    /// Maju lalu mundur bolak-balik (`0 -> period -> 0`).
    PingPong,
    /// Tidak mengulang (berhenti di keyframe terakhir).
    Clamp,
}

/// Keyframe animasi generik (dipakai di Reel maupun animasi elemen/template lain).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Keyframe {
    pub time: f64,
    /// Jika true, `time` dihitung mundur dari akhir durasi clip (`clip_duration - time`).
    #[serde(default)]
    pub from_end: bool,
    #[serde(default)]
    pub x: Option<f32>,
    #[serde(default)]
    pub y: Option<f32>,
    #[serde(default)]
    pub scale_x: Option<f32>,
    #[serde(default)]
    pub scale_y: Option<f32>,
    #[serde(default)]
    pub rotation_deg: Option<f32>,
    #[serde(default)]
    pub skew_x: Option<f32>,
    #[serde(default)]
    pub skew_y: Option<f32>,
    #[serde(default)]
    pub opacity: Option<f32>,
    /// Animasi stroke path (`0.0 .. 1.0`) untuk efek draw-on / signature reveal.
    #[serde(default)]
    pub trim_start: Option<f32>,
    #[serde(default)]
    pub trim_end: Option<f32>,
    /// Batas crop/reveal ternormalisasi (0.0 .. 1.0) untuk animasi wipe/masking.
    #[serde(default)]
    pub clip_left: Option<f32>,
    #[serde(default)]
    pub clip_right: Option<f32>,
    #[serde(default)]
    pub clip_top: Option<f32>,
    #[serde(default)]
    pub clip_bottom: Option<f32>,
    #[serde(default)]
    pub easing: EasingKind,
}

/// Hasil evaluasi transform & clip dari sekumpulan `Keyframe` pada waktu `t`.
#[derive(Debug, Clone, Copy)]
pub struct EvalTransform {
    pub x: f32,
    pub y: f32,
    pub scale_x: f32,
    pub scale_y: f32,
    pub rotation_deg: f32,
    pub skew_x: f32,
    pub skew_y: f32,
    pub opacity: f32,
    pub trim_start: f32,
    pub trim_end: f32,
    pub clip_left: f32,
    pub clip_right: f32,
    pub clip_top: f32,
    pub clip_bottom: f32,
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
            opacity: 1.0,
            trim_start: 0.0,
            trim_end: 1.0,
            clip_left: 0.0,
            clip_right: 1.0,
            clip_top: 0.0,
            clip_bottom: 1.0,
        }
    }
}

fn eval_cubic_bezier(x1: f32, y1: f32, x2: f32, y2: f32, x: f32) -> f32 {
    let sample_x = |t: f32| -> f32 {
        let inv = 1.0 - t;
        3.0 * inv * inv * t * x1 + 3.0 * inv * t * t * x2 + t * t * t
    };
    let sample_y = |t: f32| -> f32 {
        let inv = 1.0 - t;
        3.0 * inv * inv * t * y1 + 3.0 * inv * t * t * y2 + t * t * t
    };
    let mut lo = 0.0_f32;
    let mut hi = 1.0_f32;
    let mut t = x;
    for _ in 0..14 {
        t = 0.5 * (lo + hi);
        let sx = sample_x(t);
        if (sx - x).abs() < 1e-4 {
            break;
        }
        if sx < x {
            lo = t;
        } else {
            hi = t;
        }
    }
    sample_y(t)
}

/// Mengevaluasi kurva easing `0.0 .. 1.0`.
pub fn apply_easing(easing: EasingKind, raw: f32) -> f32 {
    let raw = raw.clamp(0.0, 1.0);
    match easing {
        EasingKind::Linear => raw,
        EasingKind::EaseIn => raw * raw,
        EasingKind::EaseOut => 1.0 - (1.0 - raw).powi(3),
        EasingKind::EaseInOut => {
            if raw < 0.5 {
                2.0 * raw * raw
            } else {
                1.0 - (-2.0 * raw + 2.0).powi(2) / 2.0
            }
        }
        EasingKind::Spring => {
            let s = 1.0 - (1.0 - raw).powi(3);
            s + (raw * std::f32::consts::PI).sin() * 0.08 * (1.0 - raw)
        }
        EasingKind::Hold => {
            if raw >= 1.0 {
                1.0
            } else {
                0.0
            }
        }
        EasingKind::CubicBezier([x1, y1, x2, y2]) => eval_cubic_bezier(x1, y1, x2, y2, raw),
    }
}

/// Mengevaluasi daftar `Keyframe` pada waktu `t` dengan dukungan `from_end`, `trim`, `skew`, dan *clip bounds*.
pub fn eval_keyframes(keyframes: &[Keyframe], t: f64, clip_duration: f64) -> EvalTransform {
    if keyframes.is_empty() {
        return EvalTransform::default();
    }

    let resolve_time = |k: &Keyframe| -> f64 {
        if k.from_end {
            (clip_duration - k.time).max(0.0)
        } else {
            k.time
        }
    };

    let mut resolved: Vec<(f64, &Keyframe)> = keyframes
        .iter()
        .map(|k| (resolve_time(k), k))
        .collect();
    resolved.sort_by(|a, b| a.0.total_cmp(&b.0));

    let from_kf = |k: &Keyframe| EvalTransform {
        x: k.x.unwrap_or(0.0),
        y: k.y.unwrap_or(0.0),
        scale_x: k.scale_x.unwrap_or(1.0),
        scale_y: k.scale_y.unwrap_or(1.0),
        rotation_deg: k.rotation_deg.unwrap_or(0.0),
        skew_x: k.skew_x.unwrap_or(0.0),
        skew_y: k.skew_y.unwrap_or(0.0),
        opacity: k.opacity.unwrap_or(1.0),
        trim_start: k.trim_start.unwrap_or(0.0),
        trim_end: k.trim_end.unwrap_or(1.0),
        clip_left: k.clip_left.unwrap_or(0.0),
        clip_right: k.clip_right.unwrap_or(1.0),
        clip_top: k.clip_top.unwrap_or(0.0),
        clip_bottom: k.clip_bottom.unwrap_or(1.0),
    };

    if t <= resolved[0].0 {
        return from_kf(resolved[0].1);
    }

    for pair in resolved.windows(2) {
        let (ta, a) = pair[0];
        let (tb, b) = pair[1];
        if t <= tb && tb > ta {
            let raw = ((t - ta) / (tb - ta)).clamp(0.0, 1.0) as f32;
            let p = apply_easing(b.easing, raw);
            let lerp = |va: Option<f32>, vb: Option<f32>, def: f32| {
                let x0 = va.unwrap_or(def);
                let x1 = vb.unwrap_or(def);
                x0 + (x1 - x0) * p
            };
            return EvalTransform {
                x: lerp(a.x, b.x, 0.0),
                y: lerp(a.y, b.y, 0.0),
                scale_x: lerp(a.scale_x, b.scale_x, 1.0),
                scale_y: lerp(a.scale_y, b.scale_y, 1.0),
                rotation_deg: lerp(a.rotation_deg, b.rotation_deg, 0.0),
                skew_x: lerp(a.skew_x, b.skew_x, 0.0),
                skew_y: lerp(a.skew_y, b.skew_y, 0.0),
                opacity: lerp(a.opacity, b.opacity, 1.0),
                trim_start: lerp(a.trim_start, b.trim_start, 0.0),
                trim_end: lerp(a.trim_end, b.trim_end, 1.0),
                clip_left: lerp(a.clip_left, b.clip_left, 0.0),
                clip_right: lerp(a.clip_right, b.clip_right, 1.0),
                clip_top: lerp(a.clip_top, b.clip_top, 0.0),
                clip_bottom: lerp(a.clip_bottom, b.clip_bottom, 1.0),
            };
        }
    }

    from_kf(resolved.last().unwrap().1)
}

/// Menghitung waktu efektif dengan mempertimbangkan `time_offset`, `time_scale`, `loop_period`, dan `loop_mode`.
pub fn resolve_loop_time(
    local_t: f64,
    time_offset: f64,
    time_scale: f64,
    loop_period: Option<f64>,
    loop_mode: LoopMode,
) -> f64 {
    let scaled = ((local_t - time_offset).max(0.0)) * if time_scale > 0.0 { time_scale } else { 1.0 };
    match (loop_period, loop_mode) {
        (Some(p), LoopMode::Repeat) if p > 0.0 => scaled % p,
        (Some(p), LoopMode::PingPong) if p > 0.0 => {
            let cycle = scaled % (2.0 * p);
            if cycle <= p {
                cycle
            } else {
                2.0 * p - cycle
            }
        }
        _ => scaled,
    }
}

/// Mengevaluasi animasi `SceneLayer` lengkap (offset, speed, loop mode, dan keyframes).
pub fn eval_layer_keyframes(layer: &SceneLayer, local_t: f64, clip_duration: f64) -> EvalTransform {
    let t = resolve_loop_time(
        local_t,
        layer.time_offset,
        layer.time_scale,
        layer.loop_period,
        layer.loop_mode,
    );
    eval_keyframes(&layer.keyframes, t, clip_duration)
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum TextAlign {
    #[default]
    Left,
    Center,
    Right,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum TextWrap {
    #[default]
    Word,
    Char,
    None,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum ImageFit {
    #[default]
    Cover,
    Contain,
    Fill,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, Default, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum LineCap {
    #[default]
    Butt,
    Round,
    Square,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, Default, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum LineJoin {
    #[default]
    Miter,
    Round,
    Bevel,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DropShadow {
    pub offset_x: f32,
    pub offset_y: f32,
    pub blur: f32,
    pub color: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CropRect {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

/// Efek/filter visual non-destruktif yang dapat dipasang pada layer.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum FilterEffect {
    Blur { radius: f32 },
    Brightness { amount: f32 },
    Contrast { amount: f32 },
    Saturation { amount: f32 },
    HueRotate { degrees: f32 },
    ColorTint { color: String, intensity: f32 },
    Lut3D { asset_rel_path: String, intensity: f32 },
}

/// Span teks kaya untuk mendukung bold, italic, highlight (`==teks==`), dan list.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TextSpan {
    pub text: String,
    #[serde(default)]
    pub font_family: Option<String>,
    #[serde(default)]
    pub font_weight: Option<u16>,
    #[serde(default)]
    pub italic: bool,
    #[serde(default)]
    pub underline: bool,
    #[serde(default)]
    pub fill: Option<String>,
    #[serde(default)]
    pub highlight_bg: Option<String>,
    #[serde(default)]
    pub highlight_color: Option<String>,
    #[serde(default)]
    pub is_list_item: bool,
    #[serde(default)]
    pub list_bullet: Option<String>,
}

/// Node visual/audio yang bersifat *tool-agnostic* (dipakai oleh Element `.rnef` & Template `.rntf`).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum SceneNode {
    Rect {
        #[serde(default)]
        id: Option<String>,
        x: f32,
        y: f32,
        width: f32,
        height: f32,
        #[serde(default)]
        fill: Option<Bindable<Paint>>,
        #[serde(default)]
        stroke: Option<Bindable<String>>,
        #[serde(default)]
        stroke_width: f32,
        #[serde(default)]
        corner_radius: f32,
        #[serde(default)]
        rotation_deg: f32,
        #[serde(default = "default_anchor")]
        anchor: [f32; 2],
        #[serde(default)]
        shadow: Option<DropShadow>,
        #[serde(default = "default_one")]
        opacity: f32,
    },
    Circle {
        #[serde(default)]
        id: Option<String>,
        cx: f32,
        cy: f32,
        radius: f32,
        #[serde(default)]
        fill: Option<Bindable<Paint>>,
        #[serde(default)]
        stroke: Option<Bindable<String>>,
        #[serde(default)]
        stroke_width: f32,
        #[serde(default)]
        shadow: Option<DropShadow>,
        #[serde(default = "default_one")]
        opacity: f32,
    },
    Line {
        #[serde(default)]
        id: Option<String>,
        x: f32,
        y: f32,
        points: Vec<f32>, // [x0, y0, x1, y1, ...]
        stroke: Bindable<String>,
        stroke_width: f32,
        #[serde(default)]
        line_cap: LineCap,
        #[serde(default)]
        line_join: LineJoin,
        #[serde(default)]
        dash: Vec<f32>,
        #[serde(default = "default_one")]
        opacity: f32,
    },
    /// Path vektor SVG lengkap (`d="M... L... C... Z"`), mendukung kurva bebas & animasi stroke.
    Path {
        #[serde(default)]
        id: Option<String>,
        x: f32,
        y: f32,
        #[serde(default = "default_one")]
        scale: f32,
        #[serde(default)]
        rotation_deg: f32,
        #[serde(default = "default_anchor")]
        anchor: [f32; 2],
        d: String,
        #[serde(default)]
        fill: Option<Bindable<Paint>>,
        #[serde(default)]
        stroke: Option<Bindable<String>>,
        #[serde(default)]
        stroke_width: f32,
        #[serde(default)]
        line_cap: LineCap,
        #[serde(default)]
        line_join: LineJoin,
        #[serde(default)]
        trim_start: f32,
        #[serde(default = "default_one")]
        trim_end: f32,
        #[serde(default)]
        shadow: Option<DropShadow>,
        #[serde(default = "default_one")]
        opacity: f32,
    },
    Text {
        #[serde(default)]
        id: Option<String>,
        x: f32,
        y: f32,
        #[serde(default)]
        width: Option<f32>,
        #[serde(default)]
        height: Option<f32>,
        text: Bindable<String>,
        font_family: String,
        #[serde(default = "default_weight")]
        font_weight: u16,
        #[serde(default)]
        italic: bool,
        font_size: f32,
        #[serde(default = "default_line_height")]
        line_height: f32,
        fill: Bindable<String>,
        #[serde(default)]
        align: TextAlign,
        #[serde(default)]
        wrap: TextWrap,
        #[serde(default)]
        ellipsis: bool,
        #[serde(default)]
        rotation_deg: f32,
        #[serde(default = "default_anchor")]
        anchor: [f32; 2],
        #[serde(default)]
        shadow: Option<DropShadow>,
        #[serde(default = "default_one")]
        opacity: f32,
    },
    /// Teks kaya untuk Forma/Reel: mendukung bold, italic, highlight (`==teks==`), dan list.
    RichText {
        #[serde(default)]
        id: Option<String>,
        x: f32,
        y: f32,
        #[serde(default)]
        width: Option<f32>,
        #[serde(default)]
        height: Option<f32>,
        spans: Vec<TextSpan>,
        font_family: String,
        #[serde(default = "default_weight")]
        font_weight: u16,
        font_size: f32,
        #[serde(default = "default_line_height")]
        line_height: f32,
        fill: Bindable<String>,
        #[serde(default)]
        align: TextAlign,
        #[serde(default)]
        wrap: TextWrap,
        #[serde(default)]
        rotation_deg: f32,
        #[serde(default = "default_anchor")]
        anchor: [f32; 2],
        #[serde(default)]
        shadow: Option<DropShadow>,
        #[serde(default = "default_one")]
        opacity: f32,
    },
    Image {
        #[serde(default)]
        id: Option<String>,
        x: f32,
        y: f32,
        width: f32,
        height: f32,
        src: Bindable<String>, // path relatif di dalam paket atau ID aset
        #[serde(default)]
        fit: ImageFit,
        #[serde(default)]
        crop: Option<CropRect>,
        #[serde(default)]
        corner_radius: f32,
        #[serde(default)]
        flip_x: bool,
        #[serde(default)]
        flip_y: bool,
        #[serde(default)]
        rotation_deg: f32,
        #[serde(default = "default_anchor")]
        anchor: [f32; 2],
        #[serde(default)]
        shadow: Option<DropShadow>,
        #[serde(default = "default_one")]
        opacity: f32,
    },
    Video {
        #[serde(default)]
        id: Option<String>,
        x: f32,
        y: f32,
        width: f32,
        height: f32,
        src: Bindable<String>,
        #[serde(default)]
        in_point: f64,
        #[serde(default = "default_one_f64")]
        speed: f64,
        #[serde(default)]
        reversed: bool,
        #[serde(default)]
        flip_x: bool,
        #[serde(default)]
        flip_y: bool,
        #[serde(default = "default_one")]
        volume: f32,
        #[serde(default)]
        fade_in_sec: f64,
        #[serde(default)]
        fade_out_sec: f64,
        #[serde(default)]
        loop_playback: bool,
        #[serde(default)]
        fit: ImageFit,
        #[serde(default)]
        rotation_deg: f32,
        #[serde(default = "default_anchor")]
        anchor: [f32; 2],
        #[serde(default = "default_one")]
        opacity: f32,
    },
    Audio {
        #[serde(default)]
        id: Option<String>,
        src: Bindable<String>,
        #[serde(default)]
        in_point: f64,
        #[serde(default = "default_one_f64")]
        speed: f64,
        #[serde(default)]
        reversed: bool,
        #[serde(default = "default_one")]
        volume: f32,
        #[serde(default)]
        fade_in_sec: f64,
        #[serde(default)]
        fade_out_sec: f64,
        #[serde(default)]
        loop_playback: bool,
    },
    /// Shader GPU WGSL custom untuk efek, filter, atau animasi prosedural.
    Shader {
        #[serde(default)]
        id: Option<String>,
        x: f32,
        y: f32,
        width: f32,
        height: f32,
        wgsl_rel_path: String,
        #[serde(default)]
        uniforms: HashMap<String, serde_json::Value>,
        #[serde(default = "default_one")]
        opacity: f32,
    },
    /// Pengelompokan hierarkis node (mendukung transform, anchor, clipping, dan animasi per-group).
    Group {
        #[serde(default)]
        id: Option<String>,
        #[serde(default)]
        x: f32,
        #[serde(default)]
        y: f32,
        #[serde(default)]
        width: Option<f32>,
        #[serde(default)]
        height: Option<f32>,
        #[serde(default = "default_one")]
        scale: f32,
        #[serde(default)]
        rotation_deg: f32,
        #[serde(default = "default_anchor")]
        anchor: [f32; 2],
        #[serde(default)]
        clip: bool,
        #[serde(default)]
        clip_corner_radius: f32,
        #[serde(default = "default_one")]
        opacity: f32,
        #[serde(default)]
        keyframes: Vec<Keyframe>,
        #[serde(default)]
        loop_period: Option<f64>,
        #[serde(default)]
        loop_mode: LoopMode,
        children: Vec<SceneNode>,
    },
    /// Referensi ke komponen/slot eksternal (seperti `type: "Component"` di Forma `../lab`).
    Component {
        #[serde(default)]
        id: Option<String>,
        component: String,
        #[serde(default)]
        props: HashMap<String, serde_json::Value>,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SceneLayer {
    pub id: String,
    #[serde(default = "default_true")]
    pub visible: bool,
    #[serde(default)]
    pub blend_mode: BlendMode,
    #[serde(default)]
    pub filters: Vec<FilterEffect>,
    #[serde(default)]
    pub nodes: Vec<SceneNode>,
    #[serde(default)]
    pub keyframes: Vec<Keyframe>,
    /// Jika disetel, animasi `keyframes` layer ini berulang setiap `loop_period` detik.
    #[serde(default)]
    pub loop_period: Option<f64>,
    #[serde(default)]
    pub loop_mode: LoopMode,
    /// Jeda/stagger awal layer (detik) sebelum animasi dimulai.
    #[serde(default)]
    pub time_offset: f64,
    /// Pengali kecepatan animasi layer (`1.0` = normal).
    #[serde(default = "default_one_f64")]
    pub time_scale: f64,
}

fn default_one() -> f32 {
    1.0
}

fn default_one_f64() -> f64 {
    1.0
}

fn default_true() -> bool {
    true
}

fn default_weight() -> u16 {
    400
}

fn default_line_height() -> f32 {
    1.2
}

fn default_anchor() -> [f32; 2] {
    [0.0, 0.0]
}
