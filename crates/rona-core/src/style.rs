use std::collections::HashMap;

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::primitives::{CornerSpec, Edges, Vec2};

/// Nilai yang dapat diikat (bind) ke input eksternal agar satu `.rona` dapat
/// berfungsi sebagai template, elemen parametrik, maupun teks dinamis.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", content = "value", rename_all = "snake_case")]
pub enum Bindable<T> {
    Static(T),
    Input { key: String, fallback: T },
}

impl<T: Default> Default for Bindable<T> {
    fn default() -> Self {
        Self::Static(T::default())
    }
}

impl<T> Bindable<T> {
    pub fn static_val(v: T) -> Self {
        Self::Static(v)
    }

    pub fn input(key: impl Into<String>, fallback: T) -> Self {
        Self::Input {
            key: key.into(),
            fallback,
        }
    }

    pub fn fallback(&self) -> &T {
        match self {
            Self::Static(v) | Self::Input { fallback: v, .. } => v,
        }
    }

    /// Resolver generik untuk tipe kustom apa pun menggunakan fungsi konversi dari `serde_json::Value`.
    pub fn resolve_with<F>(&self, inputs: &HashMap<String, serde_json::Value>, convert: F) -> T
    where
        T: Clone,
        F: FnOnce(&serde_json::Value) -> Option<T>,
    {
        match self {
            Self::Static(v) => v.clone(),
            Self::Input { key, fallback } => inputs
                .get(key)
                .and_then(convert)
                .unwrap_or_else(|| fallback.clone()),
        }
    }
}

impl Bindable<String> {
    pub fn resolve(&self, inputs: &HashMap<String, serde_json::Value>) -> String {
        match self {
            Self::Static(v) => v.clone(),
            Self::Input { key, fallback } => inputs
                .get(key)
                .and_then(|v| v.as_str())
                .map(ToOwned::to_owned)
                .unwrap_or_else(|| fallback.clone()),
        }
    }
}

impl Bindable<f32> {
    pub fn resolve_f32(&self, inputs: &HashMap<String, serde_json::Value>) -> f32 {
        match self {
            Self::Static(v) => *v,
            Self::Input { key, fallback } => inputs
                .get(key)
                .and_then(|v| v.as_f64())
                .map(|n| n as f32)
                .unwrap_or(*fallback),
        }
    }
}

impl Bindable<bool> {
    pub fn resolve_bool(&self, inputs: &HashMap<String, serde_json::Value>) -> bool {
        match self {
            Self::Static(v) => *v,
            Self::Input { key, fallback } => inputs
                .get(key)
                .and_then(|v| v.as_bool())
                .unwrap_or(*fallback),
        }
    }
}

impl Bindable<Paint> {
    pub fn resolve_paint(&self, inputs: &HashMap<String, serde_json::Value>) -> Paint {
        match self {
            Self::Static(p) => p.clone(),
            Self::Input { key, fallback } => {
                if let Some(val) = inputs.get(key) {
                    if let Some(hex) = val.as_str() {
                        return Paint::Solid(hex.to_string());
                    }
                    if let Ok(paint) = serde_json::from_value::<Paint>(val.clone()) {
                        return paint;
                    }
                }
                fallback.clone()
            }
        }
    }
}

impl Bindable<i32> {
    pub fn resolve_i32(&self, inputs: &HashMap<String, serde_json::Value>) -> i32 {
        self.resolve_with(inputs, |v| v.as_i64().map(|n| n as i32))
    }
}

impl Bindable<[f32; 2]> {
    pub fn resolve_vec2(&self, inputs: &HashMap<String, serde_json::Value>) -> [f32; 2] {
        self.resolve_with(inputs, |v| {
            let arr = v.as_array()?;
            if arr.len() >= 2 {
                Some([arr[0].as_f64()? as f32, arr[1].as_f64()? as f32])
            } else {
                None
            }
        })
    }
}

impl Bindable<serde_json::Value> {
    pub fn resolve_json(&self, inputs: &HashMap<String, serde_json::Value>) -> serde_json::Value {
        self.resolve_with(inputs, |v| Some(v.clone()))
    }
}

/// Titik henti warna pada gradien.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GradientStop {
    pub offset: f32,
    pub color: String,
}

/// Tipe pengisian warna (solid, linear, radial, atau conic gradient).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "value", rename_all = "snake_case")]
pub enum Paint {
    Solid(String),
    LinearGradient {
        #[serde(default)]
        start: [f32; 2],
        #[serde(default = "default_grad_end")]
        end: [f32; 2],
        #[serde(default)]
        stops: Vec<GradientStop>,
    },
    RadialGradient {
        #[serde(default = "default_half_pt")]
        center: [f32; 2],
        #[serde(default = "default_one")]
        radius: f32,
        #[serde(default)]
        focal: Option<[f32; 2]>,
        #[serde(default)]
        stops: Vec<GradientStop>,
    },
    ConicGradient {
        #[serde(default = "default_half_pt")]
        center: [f32; 2],
        #[serde(default)]
        start_angle_deg: f32,
        #[serde(default)]
        stops: Vec<GradientStop>,
    },
}

fn default_grad_end() -> [f32; 2] {
    [1.0, 1.0]
}

fn default_half_pt() -> [f32; 2] {
    [0.5, 0.5]
}

fn default_one() -> f32 {
    1.0
}

impl Default for Paint {
    fn default() -> Self {
        Self::Solid("#FFFFFF".to_string())
    }
}

impl Paint {
    /// Mengambil representasi warna hex utama dari sebuah `Paint`.
    pub fn primary_hex(&self) -> &str {
        match self {
            Self::Solid(c) => c.as_str(),
            Self::LinearGradient { stops, .. }
            | Self::RadialGradient { stops, .. }
            | Self::ConicGradient { stops, .. } => stops
                .first()
                .map(|s| s.color.as_str())
                .unwrap_or("#FFFFFF"),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum LineCap {
    #[default]
    Butt,
    Round,
    Square,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum LineJoin {
    #[default]
    Miter,
    Round,
    Bevel,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum StrokeAlign {
    #[default]
    Center,
    Inside,
    Outside,
}

/// Pola garis putus-putus untuk stroke.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct DashSpec {
    #[serde(default)]
    pub pattern: Vec<f32>,
    #[serde(default)]
    pub offset: f32,
}

/// Spesifikasi garis tepi (stroke) yang lengkap.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StrokeSpec {
    #[serde(default)]
    pub paint: Paint,
    #[serde(default = "default_stroke_width")]
    pub width: f32,
    #[serde(default)]
    pub line_cap: LineCap,
    #[serde(default)]
    pub line_join: LineJoin,
    #[serde(default = "default_miter_limit")]
    pub miter_limit: f32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dash: Option<DashSpec>,
    #[serde(default)]
    pub align: StrokeAlign,
}

fn default_stroke_width() -> f32 {
    2.0
}

fn default_miter_limit() -> f32 {
    4.0
}

impl Default for StrokeSpec {
    fn default() -> Self {
        Self {
            paint: Paint::Solid("#000000".to_string()),
            width: 2.0,
            line_cap: LineCap::Butt,
            line_join: LineJoin::Miter,
            miter_limit: 4.0,
            dash: None,
            align: StrokeAlign::Center,
        }
    }
}

fn is_false_style(v: &bool) -> bool {
    !*v
}

/// Spesifikasi bayangan tunggal (luar / drop shadow maupun dalam / `inset: true`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ShadowSpec {
    #[serde(default, skip_serializing_if = "is_false_style")]
    pub inset: bool,
    #[serde(default = "default_shadow_color")]
    pub color: String,
    #[serde(default = "default_shadow_offset")]
    pub offset: Vec2,
    #[serde(default = "default_shadow_blur")]
    pub blur: f32,
    #[serde(default)]
    pub spread: f32,
}

fn default_shadow_color() -> String {
    "#00000080".to_string()
}

fn default_shadow_offset() -> Vec2 {
    Vec2::new(0.0, 4.0)
}

fn default_shadow_blur() -> f32 {
    12.0
}

impl Default for ShadowSpec {
    fn default() -> Self {
        Self {
            inset: false,
            color: default_shadow_color(),
            offset: default_shadow_offset(),
            blur: 12.0,
            spread: 0.0,
        }
    }
}

impl ShadowSpec {
    pub fn drop(color: impl Into<String>, offset: Vec2, blur: f32, spread: f32) -> Self {
        Self {
            inset: false,
            color: color.into(),
            offset,
            blur,
            spread,
        }
    }

    pub fn inner(color: impl Into<String>, offset: Vec2, blur: f32, spread: f32) -> Self {
        Self {
            inset: true,
            color: color.into(),
            offset,
            blur,
            spread,
        }
    }
}

/// Mode pencampuran (blend mode) antar node/layer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum BlendMode {
    #[default]
    Normal,
    Multiply,
    Screen,
    Overlay,
    Darken,
    Lighten,
    ColorDodge,
    ColorBurn,
    HardLight,
    SoftLight,
    Difference,
    Exclusion,
    Hue,
    Saturation,
    Color,
    Luminosity,
    PlusLighter,
}

/// Efek visual & color grading yang dapat ditumpuk pada node `Rona`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum FilterEffect {
    Blur { radius: f32 },
    MotionBlur { angle_deg: f32, distance: f32 },
    Brightness { delta: f32 },
    Contrast { factor: f32 },
    Saturation { factor: f32 },
    HueRotate { deg: f32 },
    ColorTint { color: String, amount: f32 },
    Vignette { intensity: f32, radius: f32 },
    Sharpen { amount: f32 },
    Pixelate { size: f32 },
    ChromaticAberration { offset: f32, angle_deg: f32 },
    Glow { color: String, radius: f32, intensity: f32 },
    Noise { amount: f32, monochrome: bool },
    Lut3D { asset_rel_path: String, intensity: f32 },
    Adjust(ColorAdjust),
    ChromaKey {
        color: String,
        similarity: f32,
        smoothness: f32,
        spill: f32,
    },
    Shader {
        name: String,
        #[serde(default)]
        source: crate::node::ShaderSource,
        #[serde(default)]
        uniforms: std::collections::HashMap<String, crate::node::ShaderUniform>,
        #[serde(default = "default_one_f32")]
        mix: f32,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        requires: Vec<crate::node::ShaderRequirement>,
    },
}

fn default_one_f32() -> f32 {
    1.0
}

/// Penyesuaian warna dan pencahayaan dasar (Color Adjust) untuk video, gambar, teks, maupun elemen.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct ColorAdjust {
    /// Exposure dalam EV (-2.0 .. 2.0, default 0.0).
    #[serde(default)]
    pub exposure: f32,
    /// Brightness (-1.0 .. 1.0, default 0.0).
    #[serde(default)]
    pub brightness: f32,
    /// Contrast (-1.0 .. 1.0, default 0.0).
    #[serde(default)]
    pub contrast: f32,
    /// Saturation (-1.0 .. 1.0, default 0.0).
    #[serde(default)]
    pub saturation: f32,
    /// Vibrance (-1.0 .. 1.0, default 0.0).
    #[serde(default)]
    pub vibrance: f32,
    /// Temperature hangat/dingin (-1.0 .. 1.0, default 0.0).
    #[serde(default)]
    pub temperature: f32,
    /// Tint hijau/magenta (-1.0 .. 1.0, default 0.0).
    #[serde(default)]
    pub tint: f32,
    /// Highlights (-1.0 .. 1.0, default 0.0).
    #[serde(default)]
    pub highlights: f32,
    /// Shadows (-1.0 .. 1.0, default 0.0).
    #[serde(default)]
    pub shadows: f32,
    /// Whites (-1.0 .. 1.0, default 0.0).
    #[serde(default)]
    pub whites: f32,
    /// Blacks (-1.0 .. 1.0, default 0.0).
    #[serde(default)]
    pub blacks: f32,
    /// Fade / angkat titik hitam (0.0 .. 1.0, default 0.0).
    #[serde(default)]
    pub fade: f32,
    /// Clarity / kontras lokal (-1.0 .. 1.0, default 0.0).
    #[serde(default)]
    pub clarity: f32,
    /// Sharpen (0.0 .. 1.0, default 0.0).
    #[serde(default)]
    pub sharpen: f32,
}

impl ColorAdjust {
    pub fn is_neutral(&self) -> bool {
        self.exposure.abs() < 1e-4
            && self.brightness.abs() < 1e-4
            && self.contrast.abs() < 1e-4
            && self.saturation.abs() < 1e-4
            && self.vibrance.abs() < 1e-4
            && self.temperature.abs() < 1e-4
            && self.tint.abs() < 1e-4
            && self.highlights.abs() < 1e-4
            && self.shadows.abs() < 1e-4
            && self.whites.abs() < 1e-4
            && self.blacks.abs() < 1e-4
            && self.fade.abs() < 1e-4
            && self.clarity.abs() < 1e-4
            && self.sharpen.abs() < 1e-4
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum MaskKind {
    #[default]
    Alpha,
    Luminance,
    InvertedAlpha,
    InvertedLuminance,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum MaskCombineMode {
    #[default]
    Add,
    Subtract,
    Intersect,
    Exclude,
}

/// Spesifikasi masking menggunakan node lain.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MaskSpec {
    pub mask_node_id: Option<Uuid>,
    #[serde(default)]
    pub kind: MaskKind,
    #[serde(default)]
    pub mode: MaskCombineMode,
    #[serde(default)]
    pub feather: f32,
    /// Jika `true`, node sumber mask tetap dirender sebagai layer dasar di bawahnya (clipping mask non-destruktif).
    #[serde(default)]
    pub keep_mask_visible: bool,
}



/// Parameter Equalizer 3-Band & Gain audio (dalam desibel) pada node atau kontainer bus.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, Default)]
pub struct AudioEq {
    #[serde(default)]
    pub gain_db: f32,
    #[serde(default)]
    pub low_db: f32,
    #[serde(default)]
    pub mid_db: f32,
    #[serde(default)]
    pub high_db: f32,
}

impl AudioEq {
    /// Mengembalikan `true` jika seluruh band EQ & gain berada pada 0 dB (bypass).
    pub fn is_neutral(&self) -> bool {
        self.gain_db.abs() < 0.05
            && self.low_db.abs() < 0.05
            && self.mid_db.abs() < 0.05
            && self.high_db.abs() < 0.05
    }

    /// Konversi `gain_db` menjadi faktor pengali linear (`10^(dB/20)`).
    pub fn gain_linear(&self) -> f32 {
        10.0_f32.powf(self.gain_db.clamp(-24.0, 24.0) / 20.0)
    }

    /// Menggabungkan EQ tingkat kontainer induk dengan EQ tingkat node anak.
    pub fn combine(self, other: Self) -> Self {
        Self {
            gain_db: (self.gain_db + other.gain_db).clamp(-24.0, 24.0),
            low_db: (self.low_db + other.low_db).clamp(-18.0, 18.0),
            mid_db: (self.mid_db + other.mid_db).clamp(-18.0, 18.0),
            high_db: (self.high_db + other.high_db).clamp(-18.0, 18.0),
        }
    }
}

/// Paket style visual terpadu yang dapat ditempelkan ke node `Rona` apa pun (Skema v2).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RonaStyle {
    #[serde(default = "default_one")]
    pub opacity: f32,
    #[serde(default)]
    pub blend_mode: BlendMode,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub fills: Vec<Bindable<Paint>>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub strokes: Vec<StrokeSpec>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub shadows: Vec<ShadowSpec>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub filters: Vec<FilterEffect>,
    /// Filter yang bekerja pada latar belakang di balik node (mis. backdrop blur / glassmorphism).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub backdrop_filters: Vec<FilterEffect>,
    #[serde(default, skip_serializing_if = "CornerSpec::is_zero")]
    pub corners: CornerSpec,
    #[serde(default, skip_serializing_if = "is_false_style")]
    pub clip_content: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub crop: Option<Edges>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub masks: Vec<MaskSpec>,
}

impl Default for RonaStyle {
    fn default() -> Self {
        Self {
            opacity: 1.0,
            blend_mode: BlendMode::Normal,
            fills: Vec::new(),
            strokes: Vec::new(),
            shadows: Vec::new(),
            filters: Vec::new(),
            backdrop_filters: Vec::new(),
            corners: CornerSpec::ZERO,
            clip_content: false,
            crop: None,
            masks: Vec::new(),
        }
    }
}

impl RonaStyle {
    /// Mengambil fill utama (indeks 0) dari `style.fills`.
    pub fn primary_fill(&self) -> Option<&Paint> {
        self.fills.first().map(|f| f.fallback())
    }

    /// Mengatur atau menghapus fill utama (indeks 0) pada `style.fills`.
    pub fn set_primary_fill(&mut self, fill: Option<Bindable<Paint>>) {
        match fill {
            Some(f) => {
                if self.fills.is_empty() {
                    self.fills.push(f);
                } else {
                    self.fills[0] = f;
                }
            }
            None => {
                if !self.fills.is_empty() {
                    self.fills.remove(0);
                }
            }
        }
    }

    /// Mengambil stroke utama (indeks 0) dari `style.strokes`.
    pub fn primary_stroke(&self) -> Option<&StrokeSpec> {
        self.strokes.first()
    }

    /// Mengatur atau menghapus stroke utama (indeks 0) pada `style.strokes`.
    pub fn set_primary_stroke(&mut self, stroke: Option<StrokeSpec>) {
        match stroke {
            Some(st) => {
                if self.strokes.is_empty() {
                    self.strokes.push(st);
                } else {
                    self.strokes[0] = st;
                }
            }
            None => {
                if !self.strokes.is_empty() {
                    self.strokes.remove(0);
                }
            }
        }
    }

    /// Mengambil `ColorAdjust` dari `FilterEffect::Adjust` di dalam `self.filters`.
    pub fn color_adjust(&self) -> Option<ColorAdjust> {
        self.filters.iter().find_map(|f| match f {
            FilterEffect::Adjust(a) => Some(a.clone()),
            _ => None,
        })
    }

    /// Mengatur atau menghapus `FilterEffect::Adjust` di dalam `self.filters`.
    pub fn set_color_adjust(&mut self, adj: Option<ColorAdjust>) {
        match adj {
            Some(a) => {
                if let Some(FilterEffect::Adjust(existing)) = self
                    .filters
                    .iter_mut()
                    .find(|f| matches!(f, FilterEffect::Adjust(_)))
                {
                    *existing = a;
                } else {
                    self.filters.push(FilterEffect::Adjust(a));
                }
            }
            None => {
                self.filters
                    .retain(|f| !matches!(f, FilterEffect::Adjust(_)));
            }
        }
    }
}

/// Definisi input yang diekspos oleh dokumen `.rona` (template / elemen / efek).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct InputDef {
    pub key: String,
    pub label: String,
    pub kind: InputKind,
    pub default_value: serde_json::Value,
    #[serde(default)]
    pub group: Option<String>,
    #[serde(default)]
    pub description: Option<String>,
}

/// Fitur pemformatan yang diaktifkan untuk `InputKind::RichText`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RichTextFeatures {
    #[serde(default = "default_true")]
    pub bold: bool,
    #[serde(default = "default_true")]
    pub italic: bool,
    #[serde(default = "default_true")]
    pub underline: bool,
    #[serde(default = "default_true")]
    pub strikethrough: bool,
    #[serde(default = "default_true")]
    pub highlight: bool,
    #[serde(default = "default_true")]
    pub list: bool,
    #[serde(default = "default_true")]
    pub color: bool,
}

fn default_true() -> bool {
    true
}

impl Default for RichTextFeatures {
    fn default() -> Self {
        Self {
            bold: true,
            italic: true,
            underline: true,
            strikethrough: true,
            highlight: true,
            list: true,
            color: true,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum InputKind {
    Text,
    RichText {
        #[serde(default)]
        features: RichTextFeatures,
    },
    Color,
    Number {
        min: f64,
        max: f64,
        #[serde(default = "default_step")]
        step: f64,
    },
    Boolean,
    Select {
        options: Vec<String>,
    },
    Asset {
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        kinds: Vec<String>,
    },
    Font,
    Vec2,
    Duration,
    /// Daftar array objek dinamis untuk pengulangan berbasis data (`RepeatSpec`).
    List {
        #[serde(default)]
        item_fields: Vec<InputDef>,
    },
}


impl InputKind {
    pub fn asset_matches(&self, asset_kind: crate::AssetKind) -> bool {
        match self {
            Self::Asset { kinds } => {
                if kinds.is_empty() {
                    return true;
                }
                let tag = match asset_kind {
                    crate::AssetKind::Image => "image",
                    crate::AssetKind::Video => "video",
                    crate::AssetKind::Audio => "audio",
                    crate::AssetKind::Font => "font",
                };
                kinds.iter().any(|k| k.eq_ignore_ascii_case(tag))
            }
            _ => false,
        }
    }
}

fn default_step() -> f64 {
    0.01
}

/// Mengurai string hex `#RRGGBB`, `#RRGGBBAA`, atau `#RGB` menjadi `[r, g, b, a]`.
pub fn parse_hex_rgba(hex: &str) -> Option<[u8; 4]> {
    let trimmed = hex.trim();
    let s = trimmed.strip_prefix('#').unwrap_or(trimmed);
    if !s.is_ascii() {
        return None;
    }
    match s.len() {
        3 => {
            let r = u8::from_str_radix(&s[0..1], 16).ok()? * 17;
            let g = u8::from_str_radix(&s[1..2], 16).ok()? * 17;
            let b = u8::from_str_radix(&s[2..3], 16).ok()? * 17;
            Some([r, g, b, 255])
        }
        6 => {
            let r = u8::from_str_radix(&s[0..2], 16).ok()?;
            let g = u8::from_str_radix(&s[2..4], 16).ok()?;
            let b = u8::from_str_radix(&s[4..6], 16).ok()?;
            Some([r, g, b, 255])
        }
        8 => {
            let r = u8::from_str_radix(&s[0..2], 16).ok()?;
            let g = u8::from_str_radix(&s[2..4], 16).ok()?;
            let b = u8::from_str_radix(&s[4..6], 16).ok()?;
            let a = u8::from_str_radix(&s[6..8], 16).ok()?;
            Some([r, g, b, a])
        }
        _ => None,
    }
}

pub fn format_rgba_hex([r, g, b, a]: [u8; 4]) -> String {
    if a == 255 {
        format!("#{r:02X}{g:02X}{b:02X}")
    } else {
        format!("#{r:02X}{g:02X}{b:02X}{a:02X}")
    }
}

/// Interpolasi linear dua warna hex dengan rasio `t` (`0.0..=1.0`).
pub fn lerp_hex_color(a: &str, b: &str, t: f32) -> String {
    let t = t.clamp(0.0, 1.0);
    let Some(ca) = parse_hex_rgba(a) else {
        return b.to_string();
    };
    let Some(cb) = parse_hex_rgba(b) else {
        return a.to_string();
    };
    let lerp_ch = |x: u8, y: u8| -> u8 {
        ((x as f32) + ((y as f32) - (x as f32)) * t)
            .round()
            .clamp(0.0, 255.0) as u8
    };
    format_rgba_hex([
        lerp_ch(ca[0], cb[0]),
        lerp_ch(ca[1], cb[1]),
        lerp_ch(ca[2], cb[2]),
        lerp_ch(ca[3], cb[3]),
    ])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_chroma_key_filter_serialization() {
        let effect = FilterEffect::ChromaKey {
            color: "#00FF00".to_string(),
            similarity: 0.35,
            smoothness: 0.12,
            spill: 0.25,
        };
        let json = serde_json::to_string(&effect).expect("serialize ChromaKey");
        assert!(json.contains("\"kind\":\"chroma_key\""));
        let decoded: FilterEffect = serde_json::from_str(&json).expect("deserialize ChromaKey");
        assert_eq!(decoded, effect);
    }

    #[test]
    fn test_style_color_adjust_helpers() {
        let mut style = RonaStyle::default();
        assert!(style.color_adjust().is_none());

        let adj = ColorAdjust {
            exposure: 0.4,
            contrast: 0.2,
            ..Default::default()
        };
        style.set_color_adjust(Some(adj.clone()));
        assert_eq!(style.color_adjust(), Some(adj));
        assert_eq!(style.filters.len(), 1);

        let updated = ColorAdjust {
            exposure: -0.3,
            ..Default::default()
        };
        style.set_color_adjust(Some(updated.clone()));
        assert_eq!(style.color_adjust(), Some(updated));
        assert_eq!(style.filters.len(), 1);

        style.set_color_adjust(None);
        assert!(style.color_adjust().is_none());
        assert!(style.filters.is_empty());
    }
}
