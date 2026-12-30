//! Muatan spesifik sebuah `Node` (`Content`), geometri vektor (`ShapeGeometry`),
//! dokumen teks (`TextDoc`), serta kontrak terbuka `EffectSpec` & `TransitionSpec` (`base:*` & `vendor:*`).

use std::collections::HashMap;

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::anim::EasingKind;
use crate::primitives::{Color, ParamValue, Vec2};
use crate::style::{Bindable, Paint, ShadowSpec, StrokeSpec};

/// Konstanta ID bawaan (`base:*`) sebagai petunjuk standar.
///
/// Implementasi `base:*` dan `vendor:*` memakai kontrak `EffectSpec` / `TransitionSpec` yang 100% identik.
pub mod base_id {
    pub const EFFECT_BLUR: &str = "base:blur";
    pub const EFFECT_MOTION_BLUR: &str = "base:motion_blur";
    pub const EFFECT_COLOR_ADJUST: &str = "base:color_adjust";
    pub const EFFECT_VIGNETTE: &str = "base:vignette";
    pub const EFFECT_GLOW: &str = "base:glow";
    pub const EFFECT_PIXELATE: &str = "base:pixelate";
    pub const EFFECT_CHROMATIC_ABERRATION: &str = "base:chromatic_aberration";
    pub const EFFECT_NOISE: &str = "base:noise";
    pub const EFFECT_LUT_3D: &str = "base:lut_3d";
    pub const EFFECT_CHROMA_KEY: &str = "base:chroma_key";

    pub const EFFECT_AUDIO_EQ: &str = "base:audio/eq";
    pub const EFFECT_AUDIO_REVERB: &str = "base:audio/reverb";
    pub const EFFECT_AUDIO_COMPRESSOR: &str = "base:audio/compressor";

    pub const TRANSITION_CROSSFADE: &str = "base:crossfade";
    pub const TRANSITION_DIP_BLACK: &str = "base:dip_black";
    pub const TRANSITION_DIP_WHITE: &str = "base:dip_white";
    pub const TRANSITION_WIPE: &str = "base:wipe";
    pub const TRANSITION_SLIDE: &str = "base:slide";
    pub const TRANSITION_PUSH: &str = "base:push";
    pub const TRANSITION_ZOOM_IN: &str = "base:zoom_in";
    pub const TRANSITION_ZOOM_OUT: &str = "base:zoom_out";
    pub const TRANSITION_GLITCH: &str = "base:glitch";
}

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

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TextBackgroundMode {
    #[default]
    Box,
    PerLine,
}

/// Latar belakang pill/kotak di belakang teks.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TextBackground {
    #[serde(default = "default_bg_paint")]
    pub paint: Bindable<Paint>,
    #[serde(default = "default_bg_padding")]
    pub padding: Vec2,
    #[serde(default = "default_bg_radius")]
    pub corner_radius: f32,
    #[serde(default)]
    pub mode: TextBackgroundMode,
}

fn default_bg_paint() -> Bindable<Paint> {
    Bindable::Static(Paint::Solid(Color::hex("#000000AA")))
}

fn default_bg_padding() -> Vec2 {
    Vec2::new(16.0, 8.0)
}

fn default_bg_radius() -> f32 {
    12.0
}

/// Rentang waktu aktif sebuah `TextSpan` relatif terhadap `local_t` node teks.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct SpanTiming {
    pub start_sec: f64,
    pub end_sec: f64,
}

/// Gaya visual saat sebuah `TextSpan` sedang aktif berdasarkan `SpanTiming`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct SpanActiveStyle {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fill: Option<Paint>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub highlight: Option<Paint>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub background: Option<TextBackground>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scale: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub offset: Option<Vec2>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rotation: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub opacity: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub font_family: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub font_weight: Option<u16>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub italic: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub underline: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub strikethrough: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stroke: Option<StrokeSpec>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shadow: Option<ShadowSpec>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub easing: Option<EasingKind>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub transition_sec: Option<f32>,
}

/// Satu rentang teks di dalam `TextDoc` (hanya menyimpan *override* terhadap `Node.style` & `TextDoc`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TextSpan {
    pub text: Bindable<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fill: Option<Bindable<Paint>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub font_family: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub font_size: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub font_weight: Option<u16>,
    #[serde(default, skip_serializing_if = "is_false")]
    pub italic: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub underline: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub strikethrough: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub highlight: Option<Color>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stroke: Option<StrokeSpec>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timing: Option<SpanTiming>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub active_style: Option<SpanActiveStyle>,
}

fn is_false(v: &bool) -> bool {
    !*v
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

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TextOverflow {
    #[default]
    Wrap,
    Ellipsis,
    ShrinkToFit,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TextTransform {
    #[default]
    None,
    Uppercase,
    Lowercase,
    TitleCase,
    Capitalize,
}

impl TextTransform {
    pub fn apply(self, text: &str) -> String {
        match self {
            Self::None => text.to_string(),
            Self::Uppercase => text.to_uppercase(),
            Self::Lowercase => text.to_lowercase(),
            Self::Capitalize | Self::TitleCase => {
                let mut out = String::with_capacity(text.len());
                let mut new_word = true;
                for ch in text.chars() {
                    if ch.is_whitespace() {
                        new_word = true;
                        out.push(ch);
                    } else if new_word {
                        for up in ch.to_uppercase() {
                            out.push(up);
                        }
                        new_word = false;
                    } else {
                        for lo in ch.to_lowercase() {
                            out.push(lo);
                        }
                    }
                }
                out
            }

        }
    }
}

/// Perataan vertikal huruf terhadap garis kurva pada `Text on Path`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TextPathAlign {
    /// Garis dasar huruf menempel tepat di kurva (default).
    #[default]
    Baseline,
    /// Bagian tengah vertikal huruf (cap-height/2) berada tepat di kurva.
    Center,
    /// Puncak huruf (*ascender*) menempel di kurva (teks menggantung di sisi dalam).
    Ascender,
    /// Ujung bawah huruf (*descender*) menempel di kurva (teks bertumpu di sisi luar).
    Descender,
}

/// Sisi kurva tempat huruf ditempatkan pada `Text on Path`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TextPathSide {
    /// Sisi luar / atas kurva searah normal standar.
    #[default]
    Outside,
    /// Sisi dalam / bawah kurva (membalik sisi normal tanpa mengubah arah lintasan kecuali `flip`).
    Inside,
}

/// Mode orientasi huruf sepanjang kurva (`Type on a Path Effect`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TextPathEffect {
    /// Huruf berputar mengikuti tangen kurva (default).
    #[default]
    Rainbow,
    /// Huruf tetap tegak `0°`, hanya posisinya naik-turun mengikuti kurva.
    StairStep,
    /// Huruf miring (*skew*) mengikuti kemiringan kurva sambil mempertahankan sumbu vertikal.
    Skew,
}

/// Primitif penempatan teks di atas kurva SVG (`Text on Path`).
///
/// Seluruh bentuk populer (lingkaran, busur, gelombang, spiral) dihasilkan sebagai
/// path SVG `d` oleh preset `rona-base` tanpa mengunci enum di `rona-core`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TextPathSpec {
    /// Kurva path SVG (`M ... C ...` / `A ...`) dalam koordinat lokal node.
    pub d: String,
    /// Offset awal sepanjang kurva dalam fraksi `0.0..=1.0` (dapat diikat / dianimasikan).
    #[serde(default)]
    pub start_offset: Bindable<f32>,
    /// Pergeseran halus tegak lurus kurva dalam piksel (dapat diikat / dianimasikan).
    #[serde(default)]
    pub baseline_offset: Bindable<f32>,
    /// Perataan vertikal huruf terhadap garis kurva (`baseline`, `center`, `ascender`, `descender`).
    #[serde(default)]
    pub align: TextPathAlign,
    /// Sisi kurva (`outside` vs `inside`).
    #[serde(default)]
    pub side: TextPathSide,
    /// Mode orientasi huruf (`rainbow`, `stair_step`, `skew`).
    #[serde(default)]
    pub effect: TextPathEffect,
    /// Jika `true`, jarak antar-huruf direntangkan merata untuk memenuhi panjang kurva.
    #[serde(default, skip_serializing_if = "is_false")]
    pub fit_to_path: bool,
    /// Membalik arah lintasan pembacaan sepanjang kurva.
    #[serde(default, skip_serializing_if = "is_false")]
    pub flip: bool,
}

impl Default for TextPathSpec {
    fn default() -> Self {
        Self {
            d: String::new(),
            start_offset: Bindable::Static(0.0),
            baseline_offset: Bindable::Static(0.0),
            align: TextPathAlign::Baseline,
            side: TextPathSide::Outside,
            effect: TextPathEffect::Rainbow,
            fit_to_path: false,
            flip: false,
        }
    }
}

/// Dokumen teks terpadu (Schema v1).
///
/// Warna pengisi & garis tepi default mengikuti `Node.style.fills` dan `Node.style.strokes`;
/// `TextSpan` hanya menyimpan override per-span.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TextDoc {
    pub spans: Vec<TextSpan>,
    #[serde(default = "default_font_family")]
    pub font_family: String,
    #[serde(default = "default_font_size")]
    pub font_size: f32,
    #[serde(default = "default_font_weight")]
    pub font_weight: u16,
    #[serde(default, skip_serializing_if = "is_false")]
    pub italic: bool,
    #[serde(default)]
    pub align: TextAlign,
    #[serde(default)]
    pub vertical_align: VerticalAlign,
    #[serde(default = "default_line_height")]
    pub line_height: f32,
    #[serde(default)]
    pub letter_spacing: f32,
    #[serde(default)]
    pub overflow: TextOverflow,
    #[serde(default)]
    pub text_transform: TextTransform,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub background: Option<TextBackground>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<TextPathSpec>,
}

fn default_font_family() -> String {
    "sans-serif".to_string()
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

impl Default for TextDoc {
    fn default() -> Self {
        Self {
            spans: Vec::new(),
            font_family: default_font_family(),
            font_size: default_font_size(),
            font_weight: default_font_weight(),
            italic: false,
            align: TextAlign::default(),
            vertical_align: VerticalAlign::default(),
            line_height: default_line_height(),
            letter_spacing: 0.0,
            overflow: TextOverflow::default(),
            text_transform: TextTransform::default(),
            background: None,
            path: None,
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
}

/// Sumber kode shader WGSL opsional untuk `EffectSpec` maupun `TransitionSpec`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ShaderSource {
    Wgsl { code: String },
    File { path: String },
}

impl Default for ShaderSource {
    fn default() -> Self {
        Self::Wgsl {
            code: String::new(),
        }
    }
}

impl ShaderSource {
    pub fn wgsl(code: impl Into<String>) -> Self {
        Self::Wgsl { code: code.into() }
    }

    pub fn file(path: impl Into<String>) -> Self {
        Self::File { path: path.into() }
    }
}

/// Kontrak terbuka untuk seluruh efek visual maupun audio (`base:*` & `vendor:*`).
///
/// Kekuatan efek mengikuti `Node.style.opacity` dan pencampuran mengikuti `Node.style.blend_mode`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EffectSpec {
    /// ID terbuka: mis. `"base:blur"`, `"base:color_adjust"`, `"base:audio/eq"`, `"vendor:crt"`.
    pub id: String,
    #[serde(default, skip_serializing_if = "HashMap::is_empty")]
    pub params: HashMap<String, Bindable<ParamValue>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shader: Option<ShaderSource>,
    /// Kebutuhan kapabilitas terbuka: mis. `"prev_frame"`, `"depth_map"`, `"audio_spectrum"`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub requires: Vec<String>,
}

impl EffectSpec {
    pub fn new(id: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            params: HashMap::new(),
            shader: None,
            requires: Vec::new(),
        }
    }

    pub fn with_param(
        mut self,
        key: impl Into<String>,
        val: impl Into<Bindable<ParamValue>>,
    ) -> Self {
        self.params.insert(key.into(), val.into());
        self
    }

    pub fn with_shader(mut self, shader: ShaderSource) -> Self {
        self.shader = Some(shader);
        self
    }

    pub fn with_requirement(mut self, req: impl Into<String>) -> Self {
        self.requires.push(req.into());
        self
    }

    /// Menandakan apakah efek ini menargetkan jalur audio berdasarkan konvensi ID `"*:audio/*"`.
    pub fn is_audio(&self) -> bool {
        self.id.contains(":audio/") || self.id.starts_with("audio/")
    }
}

/// Kontrak terbuka untuk transisi dua-target (`base:*` & `vendor:*`).
///
/// Durasi transisi mengikuti `Node.timing.duration` (tidak diduplikasi di sini).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TransitionSpec {
    /// ID terbuka: mis. `"base:crossfade"`, `"base:wipe"`, `"vendor:film_burn"`.
    pub id: String,
    #[serde(default)]
    pub easing: EasingKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_a: Option<Uuid>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_b: Option<Uuid>,
    #[serde(default, skip_serializing_if = "HashMap::is_empty")]
    pub params: HashMap<String, Bindable<ParamValue>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shader: Option<ShaderSource>,
}

impl TransitionSpec {
    pub fn new(id: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            easing: EasingKind::Linear,
            target_a: None,
            target_b: None,
            params: HashMap::new(),
            shader: None,
        }
    }

    pub fn with_targets(mut self, a: Option<Uuid>, b: Option<Uuid>) -> Self {
        self.target_a = a;
        self.target_b = b;
        self
    }

    pub fn with_param(
        mut self,
        key: impl Into<String>,
        val: impl Into<Bindable<ParamValue>>,
    ) -> Self {
        self.params.insert(key.into(), val.into());
        self
    }
}

/// Geometri vektor murni untuk `Content::Shape` (Schema v1).
///
/// Ukuran kotak (`width`, `height`) hanya berada di `Node.frame`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "shape", rename_all = "snake_case")]
pub enum ShapeGeometry {
    /// Persegi / kotak mengikuti `Node.frame` (`width × height`) dan `style.corners`.
    Rect,
    /// Elips mengikuti `Node.frame` (`width × height`; lingkaran = rasio 1:1).
    Ellipse,
    /// Poligon beraturan atau bintang mengikuti kotak `Node.frame`.
    Polygon {
        sides: u32,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        inner_radius: Option<f32>,
        #[serde(default)]
        corner_rounding: f32,
    },
    /// Garis vektor dari `from` ke `to` di ruang lokal node.
    Line { from: Vec2, to: Vec2 },
    /// Path SVG bebas dengan dukungan trim-path.
    Path {
        d: Bindable<String>,
        /// Opsional `[min_x, min_y, width, height]` ala atribut `viewBox` SVG.
        /// Jika diisi, renderer menskalakan kurva 1:1 mengikuti `Node.frame` tanpa trade-off.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        view_box: Option<[f32; 4]>,
        #[serde(default)]
        trim_start: f32,
        #[serde(default = "default_one")]
        trim_end: f32,
        #[serde(default)]
        trim_offset: f32,
        #[serde(default)]
        fill_rule: FillRule,
        /// Graf vektor non-destruktif ala Figma (vertex dengan radius individual + segmen Bezier).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        network: Option<crate::vector_network::VectorNetwork>,
    },
}

impl ShapeGeometry {
    /// Konversi geometri `ShapeGeometry` menjadi string path SVG (`d`) di ruang lokal
    /// `0..width × 0..height` sehingga bentuk apa pun di scene dapat langsung dipakai
    /// sebagai kurva `TextPathSpec` atau ekspor vektor.
    pub fn to_svg_path(&self, width: f32, height: f32, corner_radius: f32) -> String {
        let w = width.max(2.0);
        let h = height.max(2.0);
        match self {
            Self::Rect => {
                let r = corner_radius.clamp(0.0, (w * 0.5).min(h * 0.5));
                if r > 0.5 {
                    format!(
                        "M {r:.2} 0 L {wr:.2} 0 A {r:.2} {r:.2} 0 0 1 {w:.2} {r:.2} L {w:.2} {hr:.2} A {r:.2} {r:.2} 0 0 1 {wr:.2} {h:.2} L {r:.2} {h:.2} A {r:.2} {r:.2} 0 0 1 0 {hr:.2} L 0 {r:.2} A {r:.2} {r:.2} 0 0 1 {r:.2} 0 Z",
                        r = r,
                        w = w,
                        h = h,
                        wr = w - r,
                        hr = h - r,
                    )
                } else {
                    format!("M 0 0 L {w:.2} 0 L {w:.2} {h:.2} L 0 {h:.2} Z")
                }
            }
            Self::Ellipse => {
                let rx = (w * 0.5).max(1.0);
                let ry = (h * 0.5).max(1.0);
                format!(
                    "M {rx:.2} 0 A {rx:.2} {ry:.2} 0 1 1 {rx:.2} {h:.2} A {rx:.2} {ry:.2} 0 1 1 {rx:.2} 0 Z"
                )
            }
            Self::Polygon {
                sides,
                inner_radius,
                ..
            } => {
                let n = (*sides).max(3) as usize;
                let cx = w * 0.5;
                let cy = h * 0.5;
                let rx = cx.max(1.0);
                let ry = cy.max(1.0);
                let mut out = String::new();
                if let Some(ir) = inner_radius {
                    let ir = ir.clamp(0.05, 0.99);
                    let total = n * 2;
                    for i in 0..total {
                        let angle = -std::f32::consts::FRAC_PI_2
                            + (i as f32) * std::f32::consts::TAU / (total as f32);
                        let scale = if i % 2 == 0 { 1.0 } else { ir };
                        let px = cx + rx * scale * angle.cos();
                        let py = cy + ry * scale * angle.sin();
                        if i == 0 {
                            out.push_str(&format!("M {px:.2} {py:.2}"));
                        } else {
                            out.push_str(&format!(" L {px:.2} {py:.2}"));
                        }
                    }
                } else {
                    for i in 0..n {
                        let angle = -std::f32::consts::FRAC_PI_2
                            + (i as f32) * std::f32::consts::TAU / (n as f32);
                        let px = cx + rx * angle.cos();
                        let py = cy + ry * angle.sin();
                        if i == 0 {
                            out.push_str(&format!("M {px:.2} {py:.2}"));
                        } else {
                            out.push_str(&format!(" L {px:.2} {py:.2}"));
                        }
                    }
                }
                out.push_str(" Z");
                out
            }
            Self::Line { from, to } => {
                format!("M {:.2} {:.2} L {:.2} {:.2}", from.x, from.y, to.x, to.y)
            }
            Self::Path { d, .. } => d.fallback().trim().to_string(),
        }
    }
}

fn default_one() -> f32 {
    1.0
}

fn default_speed() -> f64 {
    1.0
}

fn default_focal() -> Vec2 {
    Vec2::HALF
}

/// Muatan spesifik sebuah `Node` (Schema v1).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Content {
    /// Kontainer murni / group / node kustom (ekstensi via `role` + `extras`).
    #[default]
    Empty,

    /// Bentuk vektor (ukuran mengikuti `Node.frame`), termasuk opsional Shape Morph.
    Shape {
        #[serde(flatten)]
        geometry: ShapeGeometry,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        morph: Option<crate::morph::ShapeMorph>,
    },

    /// Dokumen teks terpadu (fill & stroke default mengikuti `Node.style`).
    Text(TextDoc),

    /// Gambar raster atau SVG (ukuran mengikuti `Node.frame`).
    Image {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        asset_id: Option<Uuid>,
        src: Bindable<String>,
        #[serde(default)]
        fit: MediaFit,
        #[serde(default = "default_focal")]
        focal: Vec2,
    },

    /// Klip video (ukuran mengikuti `Node.frame`; suara mengikuti `Node.audio`).
    Video {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        asset_id: Option<Uuid>,
        src: Bindable<String>,
        #[serde(default)]
        fit: MediaFit,
        #[serde(default)]
        in_point: f64,
        #[serde(default = "default_speed")]
        speed: f64,
        #[serde(default, skip_serializing_if = "is_false")]
        reversed: bool,
        #[serde(default, skip_serializing_if = "is_false")]
        loop_media: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        freeze_frame: Option<f64>,
    },

    /// Klip audio murni (volume/pan/fade mengikuti `Node.audio`).
    Audio {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        asset_id: Option<Uuid>,
        src: Bindable<String>,
        #[serde(default)]
        in_point: f64,
        #[serde(default = "default_speed")]
        speed: f64,
        #[serde(default, skip_serializing_if = "is_false")]
        loop_media: bool,
    },

    /// Efek visual maupun audio berbasis kontrak terbuka (`base:*` & `vendor:*`).
    Effect(EffectSpec),

    /// Transisi dua-target berbasis kontrak terbuka (durasi mengikuti `Node.timing.duration`).
    Transition(TransitionSpec),

    /// Pre-Comp / nested scene terisolasi (ala After Effects) untuk elemen beranimasi maupun komponen multi-layer.
    Composition {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        element_id: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        scene: Option<Box<crate::Scene>>,
        #[serde(default)]
        in_point: f64,
        #[serde(default = "default_speed")]
        speed: f64,
        #[serde(default, skip_serializing_if = "is_false")]
        loop_media: bool,
        #[serde(default, skip_serializing_if = "HashMap::is_empty")]
        inputs: HashMap<String, serde_json::Value>,
    },
}

impl Content {
    /// Konstruktor ringkas untuk `Content::Shape` tanpa morph.
    pub fn shape(geometry: ShapeGeometry) -> Self {
        Self::Shape {
            geometry,
            morph: None,
        }
    }

    pub fn shape_geometry(&self) -> Option<&ShapeGeometry> {
        match self {
            Self::Shape { geometry, .. } => Some(geometry),
            _ => None,
        }
    }

    pub fn shape_geometry_mut(&mut self) -> Option<&mut ShapeGeometry> {
        match self {
            Self::Shape { geometry, .. } => Some(geometry),
            _ => None,
        }
    }

    pub fn shape_morph(&self) -> Option<&crate::morph::ShapeMorph> {
        match self {
            Self::Shape { morph, .. } => morph.as_ref(),
            _ => None,
        }
    }

    pub fn shape_morph_mut(&mut self) -> Option<&mut Option<crate::morph::ShapeMorph>> {
        match self {
            Self::Shape { morph, .. } => Some(morph),
            _ => None,
        }
    }

    pub fn is_visual(&self) -> bool {
        match self {
            Self::Empty | Self::Audio { .. } => false,
            Self::Effect(spec) => !spec.is_audio(),
            _ => true,
        }
    }

    pub fn is_temporal_media(&self) -> bool {
        matches!(
            self,
            Self::Video { .. } | Self::Audio { .. } | Self::Transition(_)
        )
    }
}
