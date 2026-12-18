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

/// Transformasi kapitalisasi non-destruktif yang diterapkan saat evaluasi `TextDoc`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TextTransform {
    /// Tidak mengubah huruf (teks asli dipertahankan).
    #[default]
    None,
    /// SEMUA HURUF KAPITAL (UPPERCASE).
    Uppercase,
    /// semua huruf kecil (lowercase).
    Lowercase,
    /// Judul / Title Case cerdas (kata hubung & preposisi ID/EN tetap huruf kecil kecuali di awal/akhir atau setelah tanda baca).
    TitleCase,
    /// Kapital Di Awal Setiap Kata (Start Case).
    Capitalize,
    /// Huruf kapital hanya di awal kalimat (Sentence case).
    SentenceCase,
    /// Membalik kapitalisasi setiap huruf (tOGGLE cASE).
    ToggleCase,
}

impl TextTransform {
    pub const ALL: &'static [Self] = &[
        Self::None,
        Self::Uppercase,
        Self::Lowercase,
        Self::TitleCase,
        Self::Capitalize,
        Self::SentenceCase,
        Self::ToggleCase,
    ];

    pub fn parse_str(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "none" | "normal" | "" => Some(Self::None),
            "upper" | "uppercase" | "caps" | "all_caps" => Some(Self::Uppercase),
            "lower" | "lowercase" => Some(Self::Lowercase),
            "title" | "title_case" | "titlecase" => Some(Self::TitleCase),
            "capitalize" | "start_case" | "each_word" => Some(Self::Capitalize),
            "sentence" | "sentence_case" | "sentencecase" => Some(Self::SentenceCase),
            "toggle" | "toggle_case" | "togglecase" => Some(Self::ToggleCase),
            _ => None,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::None => "Normal",
            Self::Uppercase => "SEMUA KAPITAL (AA)",
            Self::Lowercase => "huruf kecil (aa)",
            Self::TitleCase => "Judul / Title Case (Aa)",
            Self::Capitalize => "Kapital Tiap Kata (Ab)",
            Self::SentenceCase => "Awal Kalimat (A.)",
            Self::ToggleCase => "Balik Huruf (aA)",
        }
    }

    pub fn apply(self, s: &str) -> String {
        if self == Self::None || s.is_empty() {
            return s.to_string();
        }
        let mut arr = [s.to_string()];
        self.apply_spans(&mut arr);
        arr.into_iter().next().unwrap_or_default()
    }

    /// Menerapkan transformasi huruf secara lintas-span (menjaga konteks posisi kata & kalimat
    /// untuk subtitle karaoke yang memecah tiap kata ke `TextSpan` terpisah).
    pub fn apply_spans(self, texts: &mut [String]) {
        match self {
            Self::None => {}
            Self::Uppercase => {
                for t in texts.iter_mut() {
                    *t = t.to_uppercase();
                }
            }
            Self::Lowercase => {
                for t in texts.iter_mut() {
                    *t = t.to_lowercase();
                }
            }
            Self::ToggleCase => {
                for t in texts.iter_mut() {
                    let mut out = String::with_capacity(t.len());
                    for ch in t.chars() {
                        if ch.is_uppercase() {
                            for lo in ch.to_lowercase() {
                                out.push(lo);
                            }
                        } else if ch.is_lowercase() {
                            for up in ch.to_uppercase() {
                                out.push(up);
                            }
                        } else {
                            out.push(ch);
                        }
                    }
                    *t = out;
                }
            }
            Self::Capitalize => {
                let mut at_word_start = true;
                for t in texts.iter_mut() {
                    let mut out = String::with_capacity(t.len());
                    for ch in t.chars() {
                        if ch.is_whitespace() || matches!(ch, '-' | '–' | '—' | '/') {
                            at_word_start = true;
                            out.push(ch);
                        } else if at_word_start && ch.is_alphabetic() {
                            for up in ch.to_uppercase() {
                                out.push(up);
                            }
                            at_word_start = false;
                        } else {
                            for lo in ch.to_lowercase() {
                                out.push(lo);
                            }
                            if ch.is_alphanumeric() {
                                at_word_start = false;
                            }
                        }
                    }
                    *t = out;
                }
            }
            Self::SentenceCase => {
                let mut cap_next = true;
                for t in texts.iter_mut() {
                    let mut out = String::with_capacity(t.len());
                    for ch in t.chars() {
                        if ch == '\n' {
                            cap_next = true;
                            out.push(ch);
                        } else if matches!(ch, '.' | '!' | '?') {
                            cap_next = true;
                            out.push(ch);
                        } else if cap_next && ch.is_alphabetic() {
                            for up in ch.to_uppercase() {
                                out.push(up);
                            }
                            cap_next = false;
                        } else {
                            for lo in ch.to_lowercase() {
                                out.push(lo);
                            }
                            if ch.is_numeric() {
                                cap_next = false;
                            }
                        }
                    }
                    *t = out;
                }
            }
            Self::TitleCase => {
                // Hitung total kata non-whitespace lintas seluruh span agar kata pertama & terakhir selalu kapital.
                let total_words: usize = texts
                    .iter()
                    .map(|t| t.split_whitespace().count())
                    .sum();
                let mut word_idx = 0usize;
                let mut force_cap = true;
                for t in texts.iter_mut() {
                    *t = apply_title_case_segment(t, &mut word_idx, total_words, &mut force_cap);
                }
            }
        }
    }
}

/// Daftar kata tugas (konjungsi, preposisi, artikel) Bahasa Indonesia (EYD/PUEBI) & Bahasa Inggris (AP/Chicago)
/// yang tetap huruf kecil pada `TitleCase` bila berada di tengah judul.
fn is_title_minor_word(word_lower: &str) -> bool {
    matches!(
        word_lower,
        // Bahasa Indonesia (EYD / PUEBI)
        "di" | "ke" | "dari" | "dan" | "atau" | "yang" | "untuk" | "pada" | "dengan" | "dalam"
            | "sebagai" | "oleh" | "karena" | "tetapi" | "tapi" | "namun" | "serta" | "agar"
            | "supaya" | "jika" | "bila" | "saat" | "ketika" | "tentang" | "antara" | "tanpa"
            | "seperti" | "hingga" | "sampai" | "maupun" | "bahwa" | "atas" | "bagi" | "demi"
            | "guna" | "melalui" | "menuju" | "selama" | "sejak" | "terhadap" | "yakni" | "yaitu"
            | "pun" | "per"
            // Bahasa Inggris (AP / Chicago)
            | "a" | "an" | "the" | "and" | "but" | "or" | "nor" | "for" | "so" | "yet" | "in"
            | "on" | "at" | "to" | "by" | "of" | "up" | "as" | "from" | "with" | "into" | "onto"
            | "over" | "via" | "vs" | "off" | "out"
    )
}

fn capitalize_first_alpha(word: &str) -> String {
    let mut out = String::with_capacity(word.len());
    let mut done = false;
    for ch in word.chars() {
        if !done && ch.is_alphabetic() {
            for up in ch.to_uppercase() {
                out.push(up);
            }
            done = true;
        } else {
            for lo in ch.to_lowercase() {
                out.push(lo);
            }
        }
    }
    out
}

fn apply_title_case_segment(
    seg: &str,
    word_idx: &mut usize,
    total_words: usize,
    force_cap: &mut bool,
) -> String {
    let mut out = String::with_capacity(seg.len());
    let mut chars = seg.char_indices().peekable();
    while let Some(&(start, ch)) = chars.peek() {
        if ch.is_whitespace() {
            if ch == '\n' {
                *force_cap = true;
            }
            out.push(ch);
            chars.next();
            continue;
        }
        let mut end = start;
        while let Some(&(idx, c)) = chars.peek() {
            if c.is_whitespace() {
                break;
            }
            end = idx + c.len_utf8();
            chars.next();
        }
        let token = &seg[start..end];
        let is_first = *word_idx == 0;
        let is_last = total_words > 0 && *word_idx + 1 >= total_words;
        let core = token
            .trim_matches(|c: char| !c.is_alphanumeric())
            .to_lowercase();

        if !*force_cap && !is_first && !is_last && !core.is_empty() && is_title_minor_word(&core) {
            out.push_str(&token.to_lowercase());
        } else {
            // Tangani kata ber-tanda hubung (mis. "hati-hati", "real-time")
            let mut parts_out = String::with_capacity(token.len());
            for (pi, part) in token.split('-').enumerate() {
                if pi > 0 {
                    parts_out.push('-');
                }
                let p_core = part
                    .trim_matches(|c: char| !c.is_alphanumeric())
                    .to_lowercase();
                if pi > 0 && !p_core.is_empty() && is_title_minor_word(&p_core) {
                    parts_out.push_str(&part.to_lowercase());
                } else {
                    parts_out.push_str(&capitalize_first_alpha(part));
                }
            }
            out.push_str(&parts_out);
        }

        *word_idx += 1;
        *force_cap = token
            .trim_end_matches(|c: char| matches!(c, '"' | '\'' | ')' | ']' | '»' | '”'))
            .ends_with(['.', '!', '?', ':', '—', '–']);
    }
    out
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
    pub text_transform: TextTransform,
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
            text_transform: TextTransform::default(),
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

    /// Klip video murni sumber & playback (properti suara ada di `node.audio`).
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
        #[serde(default)]
        reversed: bool,
        #[serde(default)]
        loop_media: bool,
        #[serde(default)]
        freeze_frame: Option<f64>,
    },

    /// Klip audio murni sumber & playback (properti suara ada di `node.audio`).
    Audio {
        #[serde(default)]
        asset_id: Option<Uuid>,
        src: Bindable<String>,
        #[serde(default)]
        in_point: f64,
        #[serde(default = "default_speed")]
        speed: f64,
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

impl RonaBody {
    /// Menurunkan peran semantik (`RonaKind`) kanonis dari jenis muatan `RonaBody` ini,
    /// sehingga pemanggil tidak perlu menebak antara `Group`, `Layer`, `Element`, `Clip`, atau `Effect`.
    pub fn inferred_kind(&self) -> crate::RonaKind {
        match self {
            Self::Empty => crate::RonaKind::Group,
            Self::Text(_) => crate::RonaKind::Text,
            Self::Audio { .. } => crate::RonaKind::Audio,
            Self::Video { .. } => crate::RonaKind::Clip,
            Self::Transition { .. } => crate::RonaKind::Transition,
            Self::Adjustment | Self::ShaderEffect { .. } => crate::RonaKind::Effect,
            Self::Rect { .. }
            | Self::Circle { .. }
            | Self::Ellipse { .. }
            | Self::Polygon { .. }
            | Self::Line { .. }
            | Self::Path { .. }
            | Self::Image { .. }
            | Self::ComponentRef { .. }
            | Self::Custom { .. } => crate::RonaKind::Element,
        }
    }

    /// Mengembalikan `true` jika body ini merupakan muatan visual yang menghasilkan gambar/piksel.
    pub fn is_visual(&self) -> bool {
        !matches!(self, Self::Empty | Self::Audio { .. })
    }

    /// Mengembalikan `true` jika body ini membawa aliran waktu media (video, audio, atau transisi).
    pub fn is_temporal_media(&self) -> bool {
        matches!(
            self,
            Self::Video { .. } | Self::Audio { .. } | Self::Transition { .. }
        )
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


/// Helper: cari posisi byte penutup delimiter ganda (`**`, `__`, `~~`, `==`) yang valid
/// (tidak di-escape `\` dan tidak didahului whitespace) mulai dari `after_open`.
fn find_closing_double(s: &str, delim: &str) -> Option<usize> {
    let bytes = s.as_bytes();
    let dlen = delim.len();
    let mut j = 0;
    while j + dlen <= bytes.len() {
        if bytes[j] == b'\\' && j + 1 < bytes.len() {
            let next_ch = s[j + 1..].chars().next().unwrap();
            j += 1 + next_ch.len_utf8();
            continue;
        }
        if s[j..].starts_with(delim) && j > 0 {
            let prev_ch = s[..j].chars().next_back().unwrap();
            if !prev_ch.is_whitespace() {
                return Some(j);
            }
        }
        let ch = s[j..].chars().next().unwrap();
        j += ch.len_utf8();
    }
    None
}

/// Helper: cari posisi byte penutup bintang tunggal `*` (italic) yang valid mulai dari `after_open`.
/// Melewati `\*`, pasangan `**` (kecuali `***` di mana salah satu `*` menutup italic),
/// dan menolak penutup yang didahului whitespace.
fn find_closing_single_star(s: &str) -> Option<usize> {
    let bytes = s.as_bytes();
    let mut j = 0;
    while j < bytes.len() {
        if bytes[j] == b'\\' && j + 1 < bytes.len() {
            let next_ch = s[j + 1..].chars().next().unwrap();
            j += 1 + next_ch.len_utf8();
            continue;
        }
        if bytes[j] == b'*' {
            let mut run = 1;
            while j + run < bytes.len() && bytes[j + run] == b'*' {
                run += 1;
            }
            // Run ganjil (1, 3, ...) mengandung satu `*` penutup italic bila tidak didahului spasi
            if run % 2 == 1 && j > 0 {
                let prev_ch = s[..j].chars().next_back().unwrap();
                if !prev_ch.is_whitespace() {
                    return Some(j);
                }
            }
            j += run;
            continue;
        }
        let ch = s[j..].chars().next().unwrap();
        j += ch.len_utf8();
    }
    None
}

/// Helper: cek apakah pasangan tag `[color=...]` / `[/color]` atau `[bg=...]` / `[/bg]` valid dan tertutup.
fn has_paired_tag(s: &str, open_prefix: &str, close_tag: &str) -> bool {
    let mut cur = s;
    while let Some(pos) = cur.find(open_prefix) {
        let after = &cur[pos + open_prefix.len()..];
        if let Some(br) = after.find(']') {
            if after[br + 1..].contains(close_tag) {
                return true;
            }
        }
        cur = after;
    }
    false
}

/// Mengecek cepat apakah string mengandung markup rich text berpasangan yang didukung `parse_rich_text_markup`.
pub fn has_rich_text_markup(s: &str) -> bool {
    for delim in ["**", "__", "~~", "=="] {
        let mut cur = s;
        while let Some(pos) = cur.find(delim) {
            let after = &cur[pos + delim.len()..];
            if let Some(first_ch) = after.chars().next() {
                if !first_ch.is_whitespace() && find_closing_double(after, delim).is_some() {
                    return true;
                }
            }
            cur = after;
        }
    }
    // Cek *italic* berpasangan (bukan * tunggal tanpa penutup atau **bold**)
    {
        let bytes = s.as_bytes();
        let mut i = 0;
        while i < bytes.len() {
            if bytes[i] == b'\\' && i + 1 < bytes.len() {
                let next_ch = s[i + 1..].chars().next().unwrap();
                i += 1 + next_ch.len_utf8();
                continue;
            }
            if bytes[i] == b'*' {
                let is_double = i + 1 < bytes.len() && bytes[i + 1] == b'*';
                if !is_double {
                    let after = &s[i + 1..];
                    if let Some(first_ch) = after.chars().next() {
                        if !first_ch.is_whitespace() && find_closing_single_star(after).is_some() {
                            return true;
                        }
                    }
                }
            }
            let ch = s[i..].chars().next().unwrap();
            i += ch.len_utf8();
        }
    }
    if has_paired_tag(s, "[color=", "[/color]") || has_paired_tag(s, "[bg=", "[/bg]") {
        return true;
    }
    if s.contains("\\*") || s.contains("\\_") || s.contains("\\~") || s.contains("\\=") || s.contains("\\[") {
        return true;
    }
    s.split('\n').any(|l| {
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
/// Delimiter tanpa penutup (mis. `*`, `2 * 3`, `**tanpa tutup`) dirender apa adanya sebagai teks literal.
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

    // Normalisasi baris list (`- item`, `* item`) bila fitur `list` aktif (pertahankan trailing newline)
    let normalized: String = if features.list {
        markup
            .split('\n')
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
    let mut bold_open = false;
    let mut italic_open = false;
    let mut underline_open = false;
    let mut strike_open = false;
    let mut highlight_open = false;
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

        // Escape backslash: \*, \_, \~, \=, \[
        if bytes[i] == b'\\' && i + 1 < bytes.len() {
            let next_b = bytes[i + 1];
            if matches!(next_b, b'*' | b'_' | b'~' | b'=' | b'[' | b']' | b'\\') {
                buf.push(next_b as char);
                i += 2;
                continue;
            }
        }

        // ***bold+italic*** pembuka / penutup: tangani ** terlebih dahulu bila valid
        if features.bold && rest.starts_with("**") {
            let can_close = bold_open
                && i > 0
                && !normalized[..i].chars().next_back().unwrap().is_whitespace();
            let after = &rest[2..];
            let can_open = !bold_open
                && after.chars().next().is_some_and(|c| !c.is_whitespace())
                && find_closing_double(after, "**").is_some();
            if can_close {
                flush(&mut buf, &ctx, &mut spans);
                bold_open = false;
                ctx.bold = base.font_weight.is_some_and(|w| w >= 600);
                i += 2;
                continue;
            } else if can_open {
                flush(&mut buf, &ctx, &mut spans);
                bold_open = true;
                ctx.bold = true;
                i += 2;
                continue;
            }
            // Tidak punya penutup yang valid -> render literal "**" (jangan jatuh ke single `*`)
            buf.push_str("**");
            i += 2;
            continue;
        }

        if features.underline && rest.starts_with("__") {
            let can_close = underline_open
                && i > 0
                && !normalized[..i].chars().next_back().unwrap().is_whitespace();
            let after = &rest[2..];
            let can_open = !underline_open
                && after.chars().next().is_some_and(|c| !c.is_whitespace())
                && find_closing_double(after, "__").is_some();
            if can_close {
                flush(&mut buf, &ctx, &mut spans);
                underline_open = false;
                ctx.underline = base.underline;
                i += 2;
                continue;
            } else if can_open {
                flush(&mut buf, &ctx, &mut spans);
                underline_open = true;
                ctx.underline = true;
                i += 2;
                continue;
            }
            buf.push_str("__");
            i += 2;
            continue;
        }

        if features.strikethrough && rest.starts_with("~~") {
            let can_close = strike_open
                && i > 0
                && !normalized[..i].chars().next_back().unwrap().is_whitespace();
            let after = &rest[2..];
            let can_open = !strike_open
                && after.chars().next().is_some_and(|c| !c.is_whitespace())
                && find_closing_double(after, "~~").is_some();
            if can_close {
                flush(&mut buf, &ctx, &mut spans);
                strike_open = false;
                ctx.strike = base.strikethrough;
                i += 2;
                continue;
            } else if can_open {
                flush(&mut buf, &ctx, &mut spans);
                strike_open = true;
                ctx.strike = true;
                i += 2;
                continue;
            }
            buf.push_str("~~");
            i += 2;
            continue;
        }

        if features.highlight && rest.starts_with("==") {
            let can_close = highlight_open
                && i > 0
                && !normalized[..i].chars().next_back().unwrap().is_whitespace();
            let after = &rest[2..];
            let can_open = !highlight_open
                && after.chars().next().is_some_and(|c| !c.is_whitespace())
                && find_closing_double(after, "==").is_some();
            if can_close {
                flush(&mut buf, &ctx, &mut spans);
                highlight_open = false;
                ctx.bg = bg_stack.pop().flatten();
                i += 2;
                continue;
            } else if can_open {
                flush(&mut buf, &ctx, &mut spans);
                highlight_open = true;
                bg_stack.push(ctx.bg.clone());
                ctx.bg = Some("#FFE60055".to_string());
                i += 2;
                continue;
            }
            buf.push_str("==");
            i += 2;
            continue;
        }

        if features.italic && rest.starts_with('*') {
            let can_close = italic_open
                && i > 0
                && !normalized[..i].chars().next_back().unwrap().is_whitespace();
            let after = &rest[1..];
            let can_open = !italic_open
                && !after.starts_with('*')
                && after.chars().next().is_some_and(|c| !c.is_whitespace())
                && find_closing_single_star(after).is_some();
            if can_close {
                flush(&mut buf, &ctx, &mut spans);
                italic_open = false;
                ctx.italic = base.italic;
                i += 1;
                continue;
            } else if can_open {
                flush(&mut buf, &ctx, &mut spans);
                italic_open = true;
                ctx.italic = true;
                i += 1;
                continue;
            }
            // Tidak punya penutup yang valid -> render literal '*'
            buf.push('*');
            i += 1;
            continue;
        }

        if features.color && rest.starts_with("[color=") {
            if let Some(end) = rest.find(']') {
                if rest[end + 1..].contains("[/color]") {
                    let hex = rest[7..end].trim().to_string();
                    flush(&mut buf, &ctx, &mut spans);
                    color_stack.push(ctx.color.clone());
                    ctx.color = Some(hex);
                    i += end + 1;
                    continue;
                }
            }
            buf.push('[');
            i += 1;
            continue;
        }

        if features.color && rest.starts_with("[/color]") && !color_stack.is_empty() {
            flush(&mut buf, &ctx, &mut spans);
            ctx.color = color_stack.pop().flatten();
            i += 8;
            continue;
        }

        if features.color && rest.starts_with("[bg=") {
            if let Some(end) = rest.find(']') {
                if rest[end + 1..].contains("[/bg]") {
                    let hex = rest[4..end].trim().to_string();
                    flush(&mut buf, &ctx, &mut spans);
                    bg_stack.push(ctx.bg.clone());
                    ctx.bg = Some(hex);
                    i += end + 1;
                    continue;
                }
            }
            buf.push('[');
            i += 1;
            continue;
        }

        if features.color && rest.starts_with("[/bg]") && !bg_stack.is_empty() {
            flush(&mut buf, &ctx, &mut spans);
            ctx.bg = bg_stack.pop().flatten();
            i += 5;
            continue;
        }

        if let Some(ch) = rest.chars().next() {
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
