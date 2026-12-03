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
    pub background: Option<TextBackground>,
    #[serde(default)]
    pub scale: Option<f32>,
    #[serde(default)]
    pub offset_x: Option<f32>,
    #[serde(default)]
    pub offset_y: Option<f32>,
    #[serde(default)]
    pub rotation_deg: Option<f32>,
    #[serde(default)]
    pub opacity: Option<f32>,
    #[serde(default)]
    pub font_weight: Option<u16>,
    #[serde(default)]
    pub italic: Option<bool>,
    #[serde(default)]
    pub underline: Option<bool>,
    #[serde(default)]
    pub strikethrough: Option<bool>,
    #[serde(default)]
    pub stroke: Option<StrokeSpec>,
    #[serde(default)]
    pub drop_shadow: Option<crate::DropShadow>,
    #[serde(default)]
    pub easing: Option<crate::EasingKind>,
    #[serde(default)]
    pub transition_sec: Option<f32>,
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

/// Perilaku teks ketika ukurannya melebihi kotak `placement.width` / `placement.height`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TextOverflow {
    /// Melipat teks ke baris baru (word-wrap).
    #[default]
    Wrap,
    /// Memotong teks yang meluber dengan `...`.
    Ellipsis,
    /// Memperkecil ukuran font & spasi huruf secara proporsional agar muat dalam kotak teks.
    ShrinkToFit,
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
    #[serde(default)]
    pub vertical_align: VerticalAlign,
    #[serde(default = "default_line_height")]
    pub line_height: f32,
    #[serde(default)]
    pub letter_spacing: f32,
    #[serde(default)]
    pub overflow: TextOverflow,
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
            vertical_align: VerticalAlign::default(),
            line_height: default_line_height(),
            letter_spacing: 0.0,
            overflow: TextOverflow::default(),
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

/// Sumber kode shader untuk `ShaderEffect` atau `FilterEffect::Shader`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ShaderSource {
    /// Kode WGSL tertanam langsung di dalam file `.rona`.
    Wgsl { code: String },
    /// Path relatif menuju file `.wgsl` di dalam paket proyek / Rona Hub.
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

    pub fn inline_code(&self) -> Option<&str> {
        match self {
            Self::Wgsl { code } if !code.trim().is_empty() => Some(code.as_str()),
            _ => None,
        }
    }

    pub fn file_path(&self) -> Option<&str> {
        match self {
            Self::File { path } if !path.trim().is_empty() => Some(path.as_str()),
            _ => None,
        }
    }
}

/// Kebutuhan input/kapabilitas engine yang diminta sebuah shader sebelum frame dirender.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ShaderRequirement {
    PrevFrame,
    PersonMask,
    BodyPose,
    DepthMap,
    AudioSpectrum,
    Custom(String),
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

    /// Adjustment Layer non-destruktif: menerapkan seluruh `style.filters` (ColorAdjust,
    /// Blur, Vignette, Glow, FX GPU) ke seluruh lapisan di bawahnya dengan dukungan
    /// `opacity` (kekuatan efek) dan `blend_mode`.
    Adjustment,

    /// Efek shader WGSL kustom (sebagai adjustment layer atau efek child).
    ShaderEffect {
        name: String,
        #[serde(default)]
        source: ShaderSource,
        #[serde(default)]
        uniforms: HashMap<String, ShaderUniform>,
        #[serde(default = "default_one")]
        mix: f32,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        requires: Vec<ShaderRequirement>,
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


/// Mengecek cepat apakah string mengandung markup rich text yang didukung `parse_rich_text_markup`.
pub fn has_rich_text_markup(s: &str) -> bool {
    if s.contains("**")
        || s.contains("__")
        || s.contains("~~")
        || s.contains("==")
        || s.contains("[color=")
        || s.contains("[bg=")
    {
        return true;
    }
    if let Some(first) = s.find('*') {
        let rest = &s[first + 1..];
        if let Some(second) = rest.find('*') {
            if second > 0 && !rest.starts_with(' ') && !rest[..second].ends_with(' ') {
                return true;
            }
        }
    }
    s.lines().any(|l| {
        let t = l.trim_start();
        t.starts_with("- ") || t.starts_with("* ")
    })
}

/// Mengonversi `TextDoc` (termasuk multi-span berwarna/bergaya) menjadi string markup rich text
/// untuk diedit pada rich text editor tanpa kehilangan gaya per-span.
pub fn text_doc_to_markup(doc: &TextDoc) -> String {
    if doc.spans.is_empty() {
        return String::new();
    }
    let doc_color = doc.fill.primary_hex().to_ascii_lowercase();
    let doc_bold = doc.font_weight >= 600;
    let mut out = String::new();
    for sp in &doc.spans {
        let raw = match &sp.text {
            Bindable::Static(s) => s.clone(),
            Bindable::Input { key, .. } => format!("{{{{{key}}}}}"),
        };
        if raw.is_empty() {
            continue;
        }
        let mut piece = raw;
        let sp_bold = sp.font_weight.is_some_and(|w| w >= 600);
        if sp_bold && !doc_bold && !piece.contains("**") {
            piece = format!("**{piece}**");
        }
        if sp.italic && !doc.italic && !piece.contains('*') {
            piece = format!("*{piece}*");
        }
        if sp.underline && !piece.contains("__") {
            piece = format!("__{piece}__");
        }
        if sp.strikethrough && !piece.contains("~~") {
            piece = format!("~~{piece}~~");
        }
        if let Some(ref bg) = sp.highlight {
            if bg.eq_ignore_ascii_case("#FFE60055") && !piece.contains("==") {
                piece = format!("=={piece}==");
            } else if !piece.contains("[bg=") {
                piece = format!("[bg={bg}]{piece}[/bg]");
            }
        }
        if let Some(ref fill_b) = sp.fill {
            let hex = fill_b.fallback().primary_hex();
            if hex.to_ascii_lowercase() != doc_color && !piece.contains("[color=") {
                piece = format!("[color={hex}]{piece}[/color]");
            }
        }
        out.push_str(&piece);
    }
    out
}

/// Mengurai markup rich text standar (`**bold**`, `*italic*`, `__underline__`, `~~strike~~`,
/// `==highlight==`, list `- ` / `* ` / `1. `, serta warna `[color=#HEX]...[/color]` & `[bg=#HEX]...[/bg]`)
/// menjadi `Vec<TextSpan>` dengan hanya mengaktifkan fitur yang diizinkan di `features`.
pub fn parse_rich_text_markup(
    markup: &str,
    base: &TextSpan,
    features: &crate::style::RichTextFeatures,
) -> Vec<TextSpan> {
    #[derive(Clone)]
    struct StyleCtx {
        bold: bool,
        italic: bool,
        underline: bool,
        strike: bool,
        color: Option<String>,
        bg: Option<String>,
    }

    // Normalisasi baris list (`- item`, `* item`, `1. item`) bila fitur `list` aktif
    let normalized: String = if features.list {
        markup
            .lines()
            .map(|line| {
                let trimmed = line.trim_start();
                let indent_len = line.len() - trimmed.len();
                let indent = &line[..indent_len];
                if let Some(rest) = trimmed.strip_prefix("- ") {
                    format!("{indent}• {rest}")
                } else if let Some(rest) = trimmed.strip_prefix("* ") {
                    format!("{indent}• {rest}")
                } else {
                    line.to_string()
                }
            })
            .collect::<Vec<_>>()
            .join("\n")
    } else {
        markup.to_string()
    };

    let mut ctx = StyleCtx {
        bold: base.font_weight.is_some_and(|w| w >= 600),
        italic: base.italic,
        underline: base.underline,
        strike: base.strikethrough,
        color: None,
        bg: base.highlight.clone(),
    };
    let mut color_stack: Vec<Option<String>> = Vec::new();
    let mut bg_stack: Vec<Option<String>> = Vec::new();
    let mut spans: Vec<TextSpan> = Vec::new();
    let mut buf = String::new();

    let flush = |buf: &mut String, ctx: &StyleCtx, spans: &mut Vec<TextSpan>| {
        if buf.is_empty() {
            return;
        }
        let mut sp = base.clone();
        sp.text = Bindable::Static(std::mem::take(buf));
        sp.font_weight = if ctx.bold {
            Some(base.font_weight.unwrap_or(700).max(700))
        } else {
            base.font_weight
        };
        sp.italic = ctx.italic;
        sp.underline = ctx.underline;
        sp.strikethrough = ctx.strike;
        if let Some(ref hex) = ctx.color {
            sp.fill = Some(Bindable::Static(Paint::Solid(hex.clone())));
        }
        sp.highlight = ctx.bg.clone();
        spans.push(sp);
    };

    let bytes = normalized.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        let rest = &normalized[i..];
        if features.bold && rest.starts_with("**") {
            flush(&mut buf, &ctx, &mut spans);
            ctx.bold = !ctx.bold;
            i += 2;
        } else if features.underline && rest.starts_with("__") {
            flush(&mut buf, &ctx, &mut spans);
            ctx.underline = !ctx.underline;
            i += 2;
        } else if features.strikethrough && rest.starts_with("~~") {
            flush(&mut buf, &ctx, &mut spans);
            ctx.strike = !ctx.strike;
            i += 2;
        } else if features.highlight && rest.starts_with("==") {
            flush(&mut buf, &ctx, &mut spans);
            if ctx.bg.is_some() && bg_stack.last().is_some() {
                ctx.bg = bg_stack.pop().flatten();
            } else {
                bg_stack.push(ctx.bg.clone());
                ctx.bg = Some("#FFE60055".to_string());
            }
            i += 2;
        } else if features.italic && rest.starts_with('*') {
            flush(&mut buf, &ctx, &mut spans);
            ctx.italic = !ctx.italic;
            i += 1;
        } else if features.color && rest.starts_with("[color=") {
            if let Some(end) = rest.find(']') {
                let hex = rest[7..end].trim().to_string();
                flush(&mut buf, &ctx, &mut spans);
                color_stack.push(ctx.color.clone());
                ctx.color = Some(hex);
                i += end + 1;
                continue;
            }
            buf.push('[');
            i += 1;
        } else if features.color && rest.starts_with("[/color]") {
            flush(&mut buf, &ctx, &mut spans);
            ctx.color = color_stack.pop().flatten();
            i += 8;
        } else if features.color && rest.starts_with("[bg=") {
            if let Some(end) = rest.find(']') {
                let hex = rest[4..end].trim().to_string();
                flush(&mut buf, &ctx, &mut spans);
                bg_stack.push(ctx.bg.clone());
                ctx.bg = Some(hex);
                i += end + 1;
                continue;
            }
            buf.push('[');
            i += 1;
        } else if features.color && rest.starts_with("[/bg]") {
            flush(&mut buf, &ctx, &mut spans);
            ctx.bg = bg_stack.pop().flatten();
            i += 5;
        } else if let Some(ch) = rest.chars().next() {
            buf.push(ch);
            i += ch.len_utf8();
        } else {
            break;
        }
    }
    flush(&mut buf, &ctx, &mut spans);
    if spans.is_empty() {
        let mut empty_sp = base.clone();
        empty_sp.text = Bindable::Static(String::new());
        spans.push(empty_sp);
    }
    spans
}
