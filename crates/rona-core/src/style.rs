//! Gaya visual (`Style`), sistem binding tunggal type-safe (`Bindable<T>`),
//! dan definisi input dokumen (`InputDef`) untuk Rona Schema v1.

use std::collections::HashMap;

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::primitives::{Color, CornerSpec, Edges, ParamValue, Vec2};

/// Satu-satunya sistem binding properti yang *type-safe* di Rona Schema v1.
///
/// Nilai statis diserialisasi ringkas sebagai nilai polos (`"#FFFFFF"`),
/// sedangkan nilai terikat ke `Scene.inputs` diserialisasi sebagai:
/// `{ "$input": "primary_color", "fallback": "#FFFFFF" }`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Bindable<T> {
    Input {
        #[serde(rename = "$input")]
        key: String,
        fallback: T,
    },
    Static(T),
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

    pub fn input_key(&self) -> Option<&str> {
        match self {
            Self::Input { key, .. } => Some(key.as_str()),
            Self::Static(_) => None,
        }
    }

    /// Resolver generik untuk tipe kustom apa pun dari peta `inputs`.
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

impl<T> From<T> for Bindable<T> {
    fn from(v: T) -> Self {
        Self::Static(v)
    }
}

impl Bindable<String> {
    pub fn resolve(&self, inputs: &HashMap<String, serde_json::Value>) -> String {
        self.resolve_with(inputs, |v| v.as_str().map(ToOwned::to_owned))
    }
}

impl Bindable<Color> {
    pub fn resolve_color(&self, inputs: &HashMap<String, serde_json::Value>) -> Color {
        self.resolve_with(inputs, |v| v.as_str().map(Color::hex))
    }
}

impl Bindable<f32> {
    pub fn resolve_f32(&self, inputs: &HashMap<String, serde_json::Value>) -> f32 {
        self.resolve_with(inputs, |v| v.as_f64().map(|n| n as f32))
    }
}

impl Bindable<bool> {
    pub fn resolve_bool(&self, inputs: &HashMap<String, serde_json::Value>) -> bool {
        self.resolve_with(inputs, serde_json::Value::as_bool)
    }
}

impl Bindable<Paint> {
    pub fn resolve_paint(&self, inputs: &HashMap<String, serde_json::Value>) -> Paint {
        match self {
            Self::Static(p) => p.clone(),
            Self::Input { key, fallback } => {
                if let Some(val) = inputs.get(key) {
                    if let Some(hex) = val.as_str() {
                        return Paint::Solid(Color::hex(hex));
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

impl Bindable<ParamValue> {
    pub fn resolve_param(&self, inputs: &HashMap<String, serde_json::Value>) -> ParamValue {
        match self {
            Self::Static(v) => v.clone(),
            Self::Input { key, fallback } => {
                let Some(val) = inputs.get(key) else {
                    return fallback.clone();
                };
                if let Ok(parsed) = serde_json::from_value::<ParamValue>(val.clone()) {
                    return parsed;
                }
                match fallback {
                    ParamValue::Float(_) => val
                        .as_f64()
                        .map(|n| ParamValue::Float(n as f32))
                        .unwrap_or_else(|| fallback.clone()),
                    ParamValue::Int(_) => val
                        .as_i64()
                        .map(ParamValue::Int)
                        .unwrap_or_else(|| fallback.clone()),
                    ParamValue::Bool(_) => val
                        .as_bool()
                        .map(ParamValue::Bool)
                        .unwrap_or_else(|| fallback.clone()),
                    ParamValue::Color(_) => val
                        .as_str()
                        .map(|s| ParamValue::Color(Color::hex(s)))
                        .unwrap_or_else(|| fallback.clone()),
                    ParamValue::String(_) => val
                        .as_str()
                        .map(|s| ParamValue::String(s.to_string()))
                        .unwrap_or_else(|| fallback.clone()),
                    ParamValue::Asset(_) => val
                        .as_str()
                        .and_then(|s| Uuid::parse_str(s).ok())
                        .map(ParamValue::Asset)
                        .unwrap_or_else(|| fallback.clone()),
                    ParamValue::Vec2(_) => serde_json::from_value::<Vec2>(val.clone())
                        .map(ParamValue::Vec2)
                        .unwrap_or_else(|_| fallback.clone()),
                    ParamValue::Vec3(_) => serde_json::from_value::<[f32; 3]>(val.clone())
                        .map(ParamValue::Vec3)
                        .unwrap_or_else(|_| fallback.clone()),
                    ParamValue::Vec4(_) => serde_json::from_value::<[f32; 4]>(val.clone())
                        .map(ParamValue::Vec4)
                        .unwrap_or_else(|_| fallback.clone()),
                }
            }
        }
    }
}

/// Titik henti warna pada gradien.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GradientStop {
    pub offset: f32,
    pub color: Color,
}

/// Tipe pengisian warna (solid, linear, radial, atau conic gradient).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "value", rename_all = "snake_case")]
pub enum Paint {
    Solid(Color),
    LinearGradient {
        #[serde(default)]
        start: Vec2,
        #[serde(default = "default_vec2_one")]
        end: Vec2,
        #[serde(default)]
        stops: Vec<GradientStop>,
    },
    RadialGradient {
        #[serde(default = "default_vec2_half")]
        center: Vec2,
        #[serde(default = "default_one")]
        radius: f32,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        focal: Option<Vec2>,
        #[serde(default)]
        stops: Vec<GradientStop>,
    },
    ConicGradient {
        #[serde(default = "default_vec2_half")]
        center: Vec2,
        #[serde(default)]
        start_angle_deg: f32,
        #[serde(default)]
        stops: Vec<GradientStop>,
    },
}

fn default_vec2_one() -> Vec2 {
    Vec2::ONE
}

fn default_vec2_half() -> Vec2 {
    Vec2::HALF
}

fn default_one() -> f32 {
    1.0
}

impl Default for Paint {
    fn default() -> Self {
        Self::Solid(Color::white())
    }
}

impl Paint {
    pub fn solid(hex: impl Into<Color>) -> Self {
        Self::Solid(hex.into())
    }

    pub fn primary_color(&self) -> &str {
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

/// Spesifikasi garis tepi (stroke) dengan dukungan `Bindable<Paint>`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StrokeSpec {
    #[serde(default)]
    pub paint: Bindable<Paint>,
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
            paint: Bindable::Static(Paint::Solid(Color::black())),
            width: 2.0,
            line_cap: LineCap::Butt,
            line_join: LineJoin::Miter,
            miter_limit: 4.0,
            dash: None,
            align: StrokeAlign::Center,
        }
    }
}

impl StrokeSpec {
    pub fn solid(color: impl Into<Color>, width: f32) -> Self {
        Self {
            paint: Bindable::Static(Paint::Solid(color.into())),
            width,
            ..Default::default()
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
    pub color: Bindable<Color>,
    #[serde(default = "default_shadow_offset")]
    pub offset: Vec2,
    #[serde(default = "default_shadow_blur")]
    pub blur: f32,
    #[serde(default)]
    pub spread: f32,
}

fn default_shadow_color() -> Bindable<Color> {
    Bindable::Static(Color::hex("#00000080"))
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
    pub fn drop(color: impl Into<Color>, offset: Vec2, blur: f32, spread: f32) -> Self {
        Self {
            inset: false,
            color: Bindable::Static(color.into()),
            offset,
            blur,
            spread,
        }
    }

    pub fn inner(color: impl Into<Color>, offset: Vec2, blur: f32, spread: f32) -> Self {
        Self {
            inset: true,
            color: Bindable::Static(color.into()),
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

/// Spesifikasi masking menggunakan node lain di dalam `Scene`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MaskSpec {
    pub mask_node_id: Option<Uuid>,
    #[serde(default)]
    pub kind: MaskKind,
    #[serde(default)]
    pub mode: MaskCombineMode,
    #[serde(default)]
    pub feather: f32,
    #[serde(default)]
    pub keep_mask_visible: bool,
}

/// Gaya visual terpadu pada setiap `Node` (Schema v1).
///
/// Seluruh efek visual/audio dikelola melalui `Content::Effect(EffectSpec)`, bukan di sini.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Style {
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
    #[serde(default, skip_serializing_if = "CornerSpec::is_zero")]
    pub corners: CornerSpec,
    #[serde(default, skip_serializing_if = "is_false_style")]
    pub clip_content: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub crop: Option<Edges>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub masks: Vec<MaskSpec>,
}

impl Default for Style {
    fn default() -> Self {
        Self {
            opacity: 1.0,
            blend_mode: BlendMode::Normal,
            fills: Vec::new(),
            strokes: Vec::new(),
            shadows: Vec::new(),
            corners: CornerSpec::ZERO,
            clip_content: false,
            crop: None,
            masks: Vec::new(),
        }
    }
}

impl Style {
    pub fn primary_fill(&self) -> Option<&Paint> {
        self.fills.first().map(Bindable::fallback)
    }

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

    pub fn primary_stroke(&self) -> Option<&StrokeSpec> {
        self.strokes.first()
    }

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
}

/// Definisi input parametrik yang diekspos oleh sebuah `Scene`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct InputDef {
    pub key: String,
    pub label: String,
    pub kind: InputKind,
    pub default_value: serde_json::Value,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
}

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
