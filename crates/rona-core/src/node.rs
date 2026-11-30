use std::collections::HashMap;

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::anim::EasingKind;
use super::style::{Bindable, Paint, StrokeSpec};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum FillRule {
    #[default]
    NonZero,
    EvenOdd,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum TextAlign {
    Left,
    #[default]
    Center,
    Right,
    Justify,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum VerticalAlign {
    Top,
    #[default]
    Middle,
    Bottom,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum MediaFit {
    #[default]
    Contain,
    Cover,
    Fill,
    None,
}

/// Mode bentuk latar belakang teks.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TextBackgroundMode {
    /// Satu kotak pembungkus utuh di belakang seluruh blok teks.
    #[default]
    Box,
    /// Pill per baris yang mengikuti lebar masing-masing baris (ala CapCut).
    PerLine,
}

/// Latar belakang pill/kotak di belakang teks (ala CapCut text background).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TextBackground {
    #[serde(default = "default_bg_paint")]
    pub paint: Paint,
    #[serde(default = "default_pad_x")]
    pub padding_x: f32,
    #[serde(default = "default_pad_y")]
    pub padding_y: f32,
    #[serde(default = "default_bg_radius")]
    pub corner_radius: f32,
    #[serde(default)]
    pub mode: TextBackgroundMode,
}

fn default_bg_paint() -> Paint {
    Paint::Solid("#000000AA".to_string())
}

fn default_pad_x() -> f32 {
    16.0
}

fn default_pad_y() -> f32 {
    8.0
}

fn default_bg_radius() -> f32 {
    12.0
}

/// Rentang waktu aktif sebuah `TextSpan` relatif terhadap `local_t` node teks (untuk karaoke/caption).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct SpanTiming {
    pub start_sec: f64,
    pub end_sec: f64,
}

/// Gaya visual saat sebuah `TextSpan` sedang aktif berdasarkan `SpanTiming`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct SpanActiveStyle {
    #[serde(default)]
    pub fill: Option<Paint>,
    #[serde(default)]
    pub highlight: Option<Paint>,
    #[serde(default)]
    pub scale: Option<f32>,
}

/// Satu rentang teks di dalam `TextDoc` (mendukung gaya per-span dan timing karaoke).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TextSpan {
    pub text: Bindable<String>,
    #[serde(default)]
    pub fill: Option<Bindable<Paint>>,
    #[serde(default)]
    pub font_family: Option<String>,
    #[serde(default)]
    pub font_size: Option<f32>,
    #[serde(default)]
    pub font_weight: Option<u16>,
    #[serde(default)]
    pub italic: bool,
    #[serde(default)]
    pub underline: bool,
    #[serde(default)]
    pub strikethrough: bool,
    #[serde(default)]
    pub highlight: Option<String>,
    #[serde(default)]
    pub stroke: Option<StrokeSpec>,
    #[serde(default)]
    pub timing: Option<SpanTiming>,
    #[serde(default)]
    pub active_style: Option<SpanActiveStyle>,
}

impl Default for TextSpan {
    fn default() -> Self {
        Self {
            text: Bindable::Static(String::new()),
            fill: None,
            font_family: None,
            font_size: None,
            font_weight: None,
            italic: false,
            underline: false,
            strikethrough: false,
            highlight: None,
            stroke: None,
            timing: None,
            active_style: None,
        }
    }
}

impl TextSpan {
    pub fn plain(text: impl Into<String>) -> Self {
        Self {
            text: Bindable::Static(text.into()),
            ..Default::default()
        }
    }
}

/// Dokumen teks terpadu (menggantikan `Text` dan `RichText`) dengan dukungan multi-span & karaoke.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TextDoc {
    pub spans: Vec<TextSpan>,
    #[serde(default = "default_font_family_raw")]
    pub font_family: String,
    #[serde(default = "default_font_size")]
    pub font_size: f32,
    #[serde(default = "default_font_weight")]
    pub font_weight: u16,
    #[serde(default)]
    pub italic: bool,
    #[serde(default)]
    pub fill: Paint,
    #[serde(default)]
    pub stroke: Option<StrokeSpec>,
    #[serde(default)]
    pub align: TextAlign,
    #[serde(default = "default_line_height")]
    pub line_height: f32,
    #[serde(default)]
    pub letter_spacing: f32,
    #[serde(default)]
    pub wrap_width: Option<f32>,
    #[serde(default)]
    pub ellipsis: bool,
    #[serde(default)]
    pub background: Option<TextBackground>,
}

impl Default for TextDoc {
    fn default() -> Self {
        Self {
            spans: Vec::new(),
            font_family: default_font_family_raw(),
            font_size: default_font_size(),
            font_weight: default_font_weight(),
            italic: false,
            fill: Paint::default(),
            stroke: None,
            align: TextAlign::default(),
            line_height: default_line_height(),
            letter_spacing: 0.0,
            wrap_width: None,
            ellipsis: false,
            background: None,
        }
    }
}

impl TextDoc {
    pub fn plain(text: impl Into<String>) -> Self {
        Self {
            spans: vec![TextSpan::plain(text)],
            ..Default::default()
        }
    }

    pub fn from_spans(spans: Vec<TextSpan>) -> Self {
        Self {
            spans,
            ..Default::default()
        }
    }

    pub fn plain_text(&self) -> String {
        self.spans
            .iter()
            .map(|s| s.text.fallback().as_str())
            .collect()
    }

    pub fn set_plain_text(&mut self, text: impl Into<String>) {
        self.spans = vec![TextSpan::plain(text)];
    }
}

/// Tipe transisi antar klip/halaman.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum TransitionKind {
    #[default]
    Crossfade,
    DipToBlack,
    DipToWhite,
    Wipe,
    Slide,
    Push,
    ZoomIn,
    ZoomOut,
    Blur,
    Glitch,
    CustomWgsl,
}

/// Nilai uniform untuk node `ShaderEffect`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", content = "value", rename_all = "snake_case")]
pub enum ShaderUniform {
    Float(f32),
    Vec2([f32; 2]),
    Vec3([f32; 3]),
    Vec4([f32; 4]),
    Color(String),
}

/// Isi/muatan spesifik dari sebuah node `Rona`.
/// Karena "Everything is Rona", layer, page, klip, teks, elemen, transisi,
/// efek shader, dan referensi komponen semuanya diekspresikan di sini.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum RonaBody {
    /// Kontainer murni / group / page / project root / layer folder.
    Empty,

    /// Persegi / kotak dengan sudut membulat independen per sudut.
    Rect {
        width: f32,
        height: f32,
        #[serde(default)]
        corner_radius: [f32; 4],
        #[serde(default)]
        fill: Option<Bindable<Paint>>,
        #[serde(default)]
        stroke: Option<StrokeSpec>,
    },

    /// Lingkaran sempurna.
    Circle {
        radius: f32,
        #[serde(default)]
        fill: Option<Bindable<Paint>>,
        #[serde(default)]
        stroke: Option<StrokeSpec>,
    },

    /// Elips dengan radius X dan Y terpisah.
    Ellipse {
        rx: f32,
        ry: f32,
        #[serde(default)]
        fill: Option<Bindable<Paint>>,
        #[serde(default)]
        stroke: Option<StrokeSpec>,
    },

    /// Poligon beraturan atau bintang (jika `inner_radius` diisi).
    Polygon {
        sides: u32,
        radius: f32,
        #[serde(default)]
        inner_radius: Option<f32>,
        #[serde(default)]
        corner_rounding: f32,
        #[serde(default)]
        fill: Option<Bindable<Paint>>,
        #[serde(default)]
        stroke: Option<StrokeSpec>,
    },

    /// Garis vektor dari `(x1, y1)` ke `(x2, y2)`.
    Line {
        x1: f32,
        y1: f32,
        x2: f32,
        y2: f32,
        #[serde(default)]
        stroke: StrokeSpec,
    },

    /// Path SVG bebas dengan dukungan trim-path untuk animasi gambar garis / logo.
    Path {
        d: Bindable<String>,
        #[serde(default)]
        fill: Option<Bindable<Paint>>,
        #[serde(default)]
        stroke: Option<StrokeSpec>,
        #[serde(default)]
        trim_start: f32,
        #[serde(default = "default_one")]
        trim_end: f32,
        #[serde(default)]
        trim_offset: f32,
        #[serde(default)]
        fill_rule: FillRule,
    },

    /// Dokumen teks terpadu (polos, multi-gaya, template `{{key}}`, maupun karaoke caption).
    Text(TextDoc),

    /// Gambar raster atau SVG eksternal yang dibundel di `.rona` atau proyek.
    Image {
        #[serde(default)]
        asset_id: Option<Uuid>,
        src: Bindable<String>,
        width: f32,
        height: f32,
        #[serde(default)]
        fit: MediaFit,
        #[serde(default = "default_focal")]
        focal_point: [f32; 2],
        #[serde(default)]
        corner_radius: [f32; 4],
    },

    /// Klip video dengan trim in-point, kecepatan, volume, dan reverse.
    Video {
        #[serde(default)]
        asset_id: Option<Uuid>,
        src: Bindable<String>,
        width: f32,
        height: f32,
        #[serde(default)]
        fit: MediaFit,
        #[serde(default)]
        in_point: f64,
        #[serde(default = "default_speed")]
        speed: f64,
        #[serde(default = "default_one")]
        volume: f32,
        #[serde(default)]
        muted: bool,
        #[serde(default)]
        reversed: bool,
        #[serde(default)]
        loop_media: bool,
        #[serde(default)]
        freeze_frame: Option<f64>,
    },

    /// Klip audio murni (musik latar, SFX, voiceover).
    Audio {
        #[serde(default)]
        asset_id: Option<Uuid>,
        src: Bindable<String>,
        #[serde(default)]
        in_point: f64,
        #[serde(default = "default_speed")]
        speed: f64,
        #[serde(default = "default_one")]
        volume: f32,
        #[serde(default)]
        muted: bool,
        #[serde(default)]
        fade_in: f64,
        #[serde(default)]
        fade_out: f64,
        #[serde(default)]
        pan: f32,
        #[serde(default)]
        loop_media: bool,
    },

    /// Transisi antara dua node atau antar-halaman/klip.
    Transition {
        #[serde(default)]
        kind: TransitionKind,
        #[serde(default = "default_transition_dur")]
        duration: f64,
        #[serde(default)]
        direction_deg: f32,
        #[serde(default)]
        easing: EasingKind,
        #[serde(default)]
        target_a: Option<Uuid>,
        #[serde(default)]
        target_b: Option<Uuid>,
        #[serde(default)]
        custom_wgsl: Option<String>,
        #[serde(default)]
        uniforms: HashMap<String, f32>,
    },

    /// Efek shader WGSL kustom (sebagai adjustment layer atau efek child).
    ShaderEffect {
        name: String,
        #[serde(default)]
        wgsl_rel_path: Option<String>,
        #[serde(default)]
        wgsl_inline: Option<String>,
        #[serde(default)]
        uniforms: HashMap<String, ShaderUniform>,
        #[serde(default = "default_one")]
        mix: f32,
    },

    /// Referensi ke node atau file `.rona` lain untuk komposisi ulang (reusable component).
    ComponentRef {
        target_id: Uuid,
        #[serde(default)]
        package_rel_path: Option<String>,
        #[serde(default)]
        input_overrides: HashMap<String, serde_json::Value>,
    },

    /// Muatan kustom yang dapat diperluas oleh aplikasi mana pun (chart, widget, tabel, 3D, dll.).
    Custom {
        kind: String,
        #[serde(default)]
        data: HashMap<String, serde_json::Value>,
    },
}

impl Default for RonaBody {
    fn default() -> Self {
        Self::Empty
    }
}

fn default_one() -> f32 {
    1.0
}

fn default_speed() -> f64 {
    1.0
}

fn default_transition_dur() -> f64 {
    0.5
}

fn default_focal() -> [f32; 2] {
    [0.5, 0.5]
}

fn default_font_family_raw() -> String {
    "Inter".to_string()
}

fn default_font_size() -> f32 {
    48.0
}

fn default_font_weight() -> u16 {
    400
}

fn default_line_height() -> f32 {
    1.2
}
