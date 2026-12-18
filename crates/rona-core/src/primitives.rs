//! Primitif geometri, ukuran, dan tata letak ortogonal untuk skema Rona v2.
//!
//! Seluruh modul (`tree`, `style`, `node`, `anim`, `render`) memakai tipe yang sama
//! agar struktur Rust maupun JSON bersih, konsisten, dan siap digunakan lintas renderer
//! (GPU `wgpu`/Vello, server CPU `tiny-skia`, WASM, maupun FFI).

use serde::{Deserialize, Serialize};

/// Vektor 2D (`x`, `y`) seragam untuk posisi, skala, skew, anchor, gap, offset, dan radius.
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

    pub const fn from_array(a: [f32; 4]) -> Self {
        Self { top: a[0], right: a[1], bottom: a[2], left: a[3] }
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

/// Sudut membulat + kehalusan squircle (`0.0` = standar, `1.0` = iOS/Figma squircle).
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

/// Mode penempatan node di dalam parent (selaras dengan CSS/Taffy).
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
