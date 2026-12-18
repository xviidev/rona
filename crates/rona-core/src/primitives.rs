//! Primitif geometri, warna, ukuran, nilai parameter, dan tata letak ortogonal untuk Rona Schema v1.

use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// Vektor 2D (`x`, `y`) seragam untuk posisi, skala, skew, anchor, gap, offset, dan titik.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, Default)]
pub struct Vec2 {
    #[serde(default)]
    pub x: f32,
    #[serde(default)]
    pub y: f32,
}

impl Vec2 {
    pub const ZERO: Self = Self { x: 0.0, y: 0.0 };
    pub const ONE: Self = Self { x: 1.0, y: 1.0 };
    pub const HALF: Self = Self { x: 0.5, y: 0.5 };

    pub const fn new(x: f32, y: f32) -> Self {
        Self { x, y }
    }

    pub const fn splat(v: f32) -> Self {
        Self { x: v, y: v }
    }

    pub fn is_zero(&self) -> bool {
        self.x == 0.0 && self.y == 0.0
    }

    pub fn is_one(&self) -> bool {
        (self.x - 1.0).abs() <= f32::EPSILON && (self.y - 1.0).abs() <= f32::EPSILON
    }

    pub fn is_half(&self) -> bool {
        (self.x - 0.5).abs() <= f32::EPSILON && (self.y - 0.5).abs() <= f32::EPSILON
    }

    pub fn is_finite(&self) -> bool {
        self.x.is_finite() && self.y.is_finite()
    }

    pub fn lerp(self, other: Self, t: f32) -> Self {
        Self {
            x: self.x + (other.x - self.x) * t,
            y: self.y + (other.y - self.y) * t,
        }
    }
}

/// Tipe warna terpadu (diserialisasi sebagai string hex `#RRGGBB` / `#RRGGBBAA`).
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Color(pub String);

impl Default for Color {
    fn default() -> Self {
        Self("#FFFFFF".to_string())
    }
}

impl Color {
    pub fn hex(s: impl Into<String>) -> Self {
        Self(s.into())
    }

    pub fn white() -> Self {
        Self("#FFFFFF".to_string())
    }

    pub fn black() -> Self {
        Self("#000000".to_string())
    }

    pub fn transparent() -> Self {
        Self("#00000000".to_string())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// Mengurai warna hex `#RGB`, `#RRGGBB`, atau `#RRGGBBAA` ke `[r, g, b, a]`.
    pub fn to_rgba8(&self) -> Option<[u8; 4]> {
        parse_hex_rgba(&self.0)
    }

    /// Membuat `Color` dari `[r, g, b, a]`.
    pub fn from_rgba8(rgba: [u8; 4]) -> Self {
        Self(format_rgba_hex(rgba))
    }

    /// Interpolasi linear antara dua warna pada `t` (0.0..=1.0).
    pub fn lerp(&self, other: &Self, t: f32) -> Self {
        Self(lerp_hex_color(&self.0, &other.0, t))
    }
}

impl From<&str> for Color {
    fn from(s: &str) -> Self {
        Self(s.to_string())
    }
}

impl From<String> for Color {
    fn from(s: String) -> Self {
        Self(s)
    }
}

impl std::fmt::Display for Color {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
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

/// Memformat `[r, g, b, a]` menjadi `#RRGGBB` (jika `a == 255`) atau `#RRGGBBAA`.
pub fn format_rgba_hex([r, g, b, a]: [u8; 4]) -> String {
    if a == 255 {
        format!("#{r:02X}{g:02X}{b:02X}")
    } else {
        format!("#{r:02X}{g:02X}{b:02X}{a:02X}")
    }
}

/// Interpolasi linear dua warna hex pada `t` (0.0..=1.0).
pub fn lerp_hex_color(a: &str, b: &str, t: f32) -> String {
    let t = t.clamp(0.0, 1.0);
    let Some(ca) = parse_hex_rgba(a) else {
        return b.to_string();
    };
    let Some(cb) = parse_hex_rgba(b) else {
        return a.to_string();
    };
    let lerp_u8 = |x: u8, y: u8| -> u8 {
        ((x as f32) + ((y as f32) - (x as f32)) * t)
            .round()
            .clamp(0.0, 255.0) as u8
    };
    format_rgba_hex([
        lerp_u8(ca[0], cb[0]),
        lerp_u8(ca[1], cb[1]),
        lerp_u8(ca[2], cb[2]),
        lerp_u8(ca[3], cb[3]),
    ])
}

/// Nilai parameter bertipe untuk kontrak terbuka `EffectSpec` dan `TransitionSpec` (`base:*` & `vendor:*`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", content = "value", rename_all = "snake_case")]
pub enum ParamValue {
    Float(f32),
    Int(i64),
    Bool(bool),
    Vec2(Vec2),
    Vec3([f32; 3]),
    Vec4([f32; 4]),
    Color(Color),
    String(String),
    Asset(Uuid),
}

impl ParamValue {
    pub fn as_f32(&self) -> Option<f32> {
        match self {
            Self::Float(v) => Some(*v),
            Self::Int(v) => Some(*v as f32),
            _ => None,
        }
    }

    pub fn as_bool(&self) -> Option<bool> {
        match self {
            Self::Bool(v) => Some(*v),
            _ => None,
        }
    }

    pub fn as_color(&self) -> Option<&Color> {
        match self {
            Self::Color(c) => Some(c),
            _ => None,
        }
    }

    pub fn as_str(&self) -> Option<&str> {
        match self {
            Self::String(s) => Some(s.as_str()),
            _ => None,
        }
    }

    pub fn is_finite(&self) -> bool {
        match self {
            Self::Float(v) => v.is_finite(),
            Self::Vec2(v) => v.is_finite(),
            Self::Vec3(a) => a.iter().all(|v| v.is_finite()),
            Self::Vec4(a) => a.iter().all(|v| v.is_finite()),
            _ => true,
        }
    }
}

impl From<f32> for ParamValue {
    fn from(v: f32) -> Self {
        Self::Float(v)
    }
}

impl From<i64> for ParamValue {
    fn from(v: i64) -> Self {
        Self::Int(v)
    }
}

impl From<bool> for ParamValue {
    fn from(v: bool) -> Self {
        Self::Bool(v)
    }
}

impl From<Vec2> for ParamValue {
    fn from(v: Vec2) -> Self {
        Self::Vec2(v)
    }
}

impl From<Color> for ParamValue {
    fn from(v: Color) -> Self {
        Self::Color(v)
    }
}

impl From<String> for ParamValue {
    fn from(v: String) -> Self {
        Self::String(v)
    }
}

impl From<&str> for ParamValue {
    fn from(v: &str) -> Self {
        Self::String(v.to_string())
    }
}

/// Nilai 4 sisi (`top`, `right`, `bottom`, `left`) untuk padding, margin, maupun crop.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, Default)]
pub struct Edges {
    #[serde(default)]
    pub top: f32,
    #[serde(default)]
    pub right: f32,
    #[serde(default)]
    pub bottom: f32,
    #[serde(default)]
    pub left: f32,
}

impl Edges {
    pub const ZERO: Self = Self {
        top: 0.0,
        right: 0.0,
        bottom: 0.0,
        left: 0.0,
    };

    pub const fn all(v: f32) -> Self {
        Self {
            top: v,
            right: v,
            bottom: v,
            left: v,
        }
    }

    pub const fn symmetric(vertical: f32, horizontal: f32) -> Self {
        Self {
            top: vertical,
            right: horizontal,
            bottom: vertical,
            left: horizontal,
        }
    }

    pub const fn new(top: f32, right: f32, bottom: f32, left: f32) -> Self {
        Self {
            top,
            right,
            bottom,
            left,
        }
    }

    pub fn is_zero(&self) -> bool {
        self.top == 0.0 && self.right == 0.0 && self.bottom == 0.0 && self.left == 0.0
    }

    pub fn is_finite(&self) -> bool {
        self.top.is_finite()
            && self.right.is_finite()
            && self.bottom.is_finite()
            && self.left.is_finite()
    }

    pub const fn from_array(a: [f32; 4]) -> Self {
        Self {
            top: a[0],
            right: a[1],
            bottom: a[2],
            left: a[3],
        }
    }

    pub const fn to_array(self) -> [f32; 4] {
        [self.top, self.right, self.bottom, self.left]
    }
}

/// Satuan dimensi tunggal (selaras 1-to-1 dengan Taffy Flex/Grid dan penempatan absolut).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum Length {
    #[default]
    Auto,
    Px(f32),
    Percent(f32),
}

impl Length {
    pub fn is_auto(&self) -> bool {
        matches!(self, Self::Auto)
    }

    pub fn resolve(self, parent_size: f32) -> Option<f32> {
        match self {
            Self::Auto => None,
            Self::Px(v) => Some(v),
            Self::Percent(p) => Some(parent_size * (p / 100.0)),
        }
    }

    pub fn resolve_or(self, parent_size: f32, fallback: f32) -> f32 {
        self.resolve(parent_size).unwrap_or(fallback)
    }

    pub fn as_px(self) -> Option<f32> {
        match self {
            Self::Px(v) => Some(v),
            _ => None,
        }
    }

    pub fn as_percent(self) -> Option<f32> {
        match self {
            Self::Percent(p) => Some(p),
            _ => None,
        }
    }

    pub fn px_or_zero(self) -> f32 {
        self.as_px().unwrap_or(0.0)
    }

    pub fn is_zero_px(&self) -> bool {
        matches!(self, Self::Px(v) if *v == 0.0)
    }
}

/// Spesifikasi ukuran satu sumbu lengkap dengan batas `min` dan `max`.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, Default)]
pub struct SizeSpec {
    #[serde(default)]
    pub value: Length,
    #[serde(default, skip_serializing_if = "Length::is_auto")]
    pub min: Length,
    #[serde(default, skip_serializing_if = "Length::is_auto")]
    pub max: Length,
}

impl SizeSpec {
    pub const AUTO: Self = Self {
        value: Length::Auto,
        min: Length::Auto,
        max: Length::Auto,
    };

    pub const fn px(v: f32) -> Self {
        Self {
            value: Length::Px(v),
            min: Length::Auto,
            max: Length::Auto,
        }
    }

    pub const fn percent(p: f32) -> Self {
        Self {
            value: Length::Percent(p),
            min: Length::Auto,
            max: Length::Auto,
        }
    }

    pub const fn with_min(mut self, min: Length) -> Self {
        self.min = min;
        self
    }

    pub const fn with_max(mut self, max: Length) -> Self {
        self.max = max;
        self
    }

    pub fn is_auto(&self) -> bool {
        self.value.is_auto() && self.min.is_auto() && self.max.is_auto()
    }

    pub fn as_px(&self) -> Option<f32> {
        self.value.as_px()
    }

    pub fn as_percent(&self) -> Option<f32> {
        self.value.as_percent()
    }

    pub fn resolve(&self, parent_size: f32, fallback: f32) -> f32 {
        let mut out = self.value.resolve_or(parent_size, fallback);
        if let Some(min_v) = self.min.resolve(parent_size) {
            out = out.max(min_v);
        }
        if let Some(max_v) = self.max.resolve(parent_size) {
            out = out.min(max_v);
        }
        out
    }
}

/// Sudut membulat + kehalusan squircle (`0.0` = standar, `1.0` = squircle).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, Default)]
pub struct CornerSpec {
    #[serde(default)]
    pub radius: [f32; 4],
    #[serde(default, skip_serializing_if = "is_zero_f32")]
    pub smoothing: f32,
}

impl CornerSpec {
    pub const ZERO: Self = Self {
        radius: [0.0; 4],
        smoothing: 0.0,
    };

    pub const fn all(r: f32) -> Self {
        Self {
            radius: [r; 4],
            smoothing: 0.0,
        }
    }

    pub const fn with_smoothing(mut self, smoothing: f32) -> Self {
        self.smoothing = smoothing;
        self
    }

    pub fn is_zero(&self) -> bool {
        self.radius.iter().all(|&r| r == 0.0) && self.smoothing == 0.0
    }
}

/// Mode penempatan node di dalam parent (selaras dengan layout hybrid: Free / Flex / Grid).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum PositionMode {
    #[default]
    Absolute,
    Flow,
}

/// Properti anak untuk kontainer Flex/Grid (Taffy-ready).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct FlexItem {
    #[serde(default, skip_serializing_if = "is_zero_f32")]
    pub grow: f32,
    #[serde(default = "default_one_f32", skip_serializing_if = "is_one_f32")]
    pub shrink: f32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub align_self: Option<FlexAlign>,
}

impl Default for FlexItem {
    fn default() -> Self {
        Self {
            grow: 0.0,
            shrink: 1.0,
            align_self: None,
        }
    }
}

impl FlexItem {
    pub fn is_default(&self) -> bool {
        self.grow == 0.0 && is_one_f32(&self.shrink) && self.align_self.is_none()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum FlexAlign {
    #[default]
    Start,
    Center,
    End,
    Stretch,
}

fn default_one_f32() -> f32 {
    1.0
}

fn is_zero_f32(v: &f32) -> bool {
    *v == 0.0
}

fn is_one_f32(v: &f32) -> bool {
    (*v - 1.0).abs() <= f32::EPSILON
}
