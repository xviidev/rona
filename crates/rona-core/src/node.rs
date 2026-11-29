use std::collections::HashMap;

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::anim::EasingKind;
use super::style::{Bindable, DropShadow, Paint, StrokeSpec};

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

/// Satu rentang teks dengan gaya terpisah untuk `RichText`.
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
#[serde(tag = "type", rename_all = "snake_case")]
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

    /// Node teks tunggal dengan pengaturan tipografi lengkap ala CapCut.
    Text {
        text: Bindable<String>,
        #[serde(default = "default_font_family")]
        font_family: Bindable<String>,
        #[serde(default = "default_font_size")]
        font_size: f32,
        #[serde(default = "default_font_weight")]
        font_weight: u16,
        #[serde(default)]
        italic: bool,
        #[serde(default)]
        underline: bool,
        #[serde(default)]
        strikethrough: bool,
        #[serde(default)]
        uppercase: bool,
        #[serde(default)]
        letter_spacing: f32,
        #[serde(default = "default_line_height")]
        line_height: f32,
        #[serde(default)]
        align: TextAlign,
        #[serde(default)]
        vertical_align: VerticalAlign,
        #[serde(default)]
        wrap_width: Option<f32>,
        #[serde(default)]
        ellipsis: bool,
        #[serde(default)]
        fill: Bindable<Paint>,
        #[serde(default)]
        stroke: Option<StrokeSpec>,
        #[serde(default)]
        background: Option<TextBackground>,
        #[serde(default)]
        shadow: Option<DropShadow>,
    },

    /// Teks multi-gaya (span campuran warna, ukuran, bold, highlight).
    RichText {
        spans: Vec<TextSpan>,
        #[serde(default = "default_font_family_raw")]
        font_family: String,
        #[serde(default = "default_font_size")]
        font_size: f32,
        #[serde(default)]
        letter_spacing: f32,
        #[serde(default = "default_line_height")]
        line_height: f32,
        #[serde(default)]
        align: TextAlign,
        #[serde(default)]
        vertical_align: VerticalAlign,
        #[serde(default)]
        wrap_width: Option<f32>,
    },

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
        param_overrides: HashMap<String, serde_json::Value>,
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

fn default_font_family() -> Bindable<String> {
    Bindable::Static(default_font_family_raw())
}

fn default_font_size() -> f32 {
    64.0
}

fn default_font_weight() -> u16 {
    600
}

fn default_line_height() -> f32 {
    1.2
}
