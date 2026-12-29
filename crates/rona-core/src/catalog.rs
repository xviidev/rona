//! Kontrak standar & loader terpadu untuk paket efek visual/audio, transisi, dan animasi.
//!
//! Format paket 100% identik antara pustaka bawaan (`rona-base`, prefix `base:*`)
//! dan folder eksternal pengguna / pihak ketiga (`user:*`, `vendor:*`) tanpa perlakuan spesial:
//! ```text
//! <root>/
//!   effects/<slug>/manifest.json (+ shader.wgsl / multi-file .wgsl opsional)
//!   transitions/<slug>/manifest.json (+ shader.wgsl / multi-file .wgsl opsional)
//!   animations/<slug>.json (atau animations/<slug>/manifest.json)
//! ```

use std::collections::HashMap;
use std::path::Path;

use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::{Animation, Color, EffectSpec, ParamValue, Scene, ShaderSource, ShapeGeometry, TransitionSpec, Vec2};

/// Domain target eksekusi efek.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EffectDomain {
    Visual,
    Audio,
}

/// Returns `true` when `pkg_mode` supports `active_mode`.
/// Empty `pkg_mode` or `"all"` (case-insensitive) matches any mode.
/// Comma-separated tokens (e.g. `"alpha,beta"`) match if any token matches `active_mode` case-insensitively.
pub fn package_supports_mode(pkg_mode: &str, active_mode: &str) -> bool {
    let pkg = pkg_mode.trim();
    if pkg.is_empty() || pkg.eq_ignore_ascii_case("all") {
        return true;
    }
    let active = active_mode.trim();
    if active.is_empty() {
        return true;
    }
    pkg.split(',').any(|tok| {
        let t = tok.trim();
        t.eq_ignore_ascii_case("all") || t.eq_ignore_ascii_case(active)
    })
}

/// Format tekstur target untuk satu pass shader compute.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum PassTargetFormat {
    #[default]
    #[serde(rename = "rgba8unorm", alias = "rgba8_unorm")]
    Rgba8Unorm,
    #[serde(rename = "rgba16float", alias = "rgba16_float")]
    Rgba16Float,
}

/// Jenis sampler opsional yang di-bind ke pass shader.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PassSampler {
    #[default]
    None,
    Linear,
    Nearest,
}

/// Sumber tekstur input generik untuk satu pass shader compute.
///
/// Serialisasi string JSON yang ringkas:
/// - `"source"` → output pass sebelumnya (atau frame masuk untuk pass pertama)
/// - `"original"` → frame asli sebelum pass pertama (untuk Glow/Bloom/Unsharp Mask)
/// - `"tex_a"` / `"tex_b"` → dua klip input pada transisi
/// - `"asset:<param_key>"` → tekstur aset eksternal (mis. 3D LUT, displacement map, overlay)
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum PassInput {
    Source,
    Original,
    TexA,
    TexB,
    Asset(String),
}

impl Serialize for PassInput {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            Self::Source => serializer.serialize_str("source"),
            Self::Original => serializer.serialize_str("original"),
            Self::TexA => serializer.serialize_str("tex_a"),
            Self::TexB => serializer.serialize_str("tex_b"),
            Self::Asset(key) => serializer.serialize_str(&format!("asset:{key}")),
        }
    }
}

impl<'de> Deserialize<'de> for PassInput {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let s = String::deserialize(deserializer)?;
        match s.trim() {
            "source" => Ok(Self::Source),
            "original" => Ok(Self::Original),
            "tex_a" => Ok(Self::TexA),
            "tex_b" => Ok(Self::TexB),
            other => {
                if let Some(key) = other.strip_prefix("asset:") {
                    Ok(Self::Asset(key.trim().to_string()))
                } else {
                    Err(serde::de::Error::custom(format!(
                        "Unknown pass input '{other}' (expected source, original, tex_a, tex_b, or asset:<key>)"
                    )))
                }
            }
        }
    }
}

/// Spesifikasi satu pass GPU compute deklaratif dalam `manifest.json`.
///
/// Urutan resolusi shader per pass:
/// `pass.shader` -> `manifest.shader` -> `shader.wgsl` di folder paket.
///
/// Kontrak binding WGSL deterministik untuk pass multi-pass:
/// - `@binding(0)` `dst_tex`: `texture_storage_2d<rgba8unorm | rgba16float, write>`
/// - `@binding(1)` `sys`: `var<uniform> vec4<f32>` (`width, height, time_or_progress, pass_index`)
/// - `@binding(2)` `extra`: `var<uniform> array<vec4<f32>, 4>` (16 float parameter auto-packed)
/// - `@binding(3..)` sesuai urutan `inputs` (`texture_2d<f32>`)
/// - `@binding(3 + inputs.len())` opsional `sampler` bila `sampler != None`
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ShaderPassSpec {
    /// Nama/path relatif file `.wgsl` opsional untuk pass ini (jika beda dari default paket).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shader: Option<String>,
    /// Sumber WGSL teresolusi (diisi otomatis oleh package loader dari file atau inline).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wgsl: Option<String>,
    /// Nama fungsi `@compute` entry point (default: `"main"`).
    #[serde(default = "default_pass_entry")]
    pub entry: String,
    /// Format tekstur output pass ini (default: `rgba8unorm`, bisa `rgba16float` untuk HDR blur/glow).
    #[serde(default)]
    pub format: PassTargetFormat,
    /// Faktor skala resolusi dispatch relatif terhadap ukuran frame (default: `1.0`, mis. `0.5` / `0.25`).
    #[serde(default = "default_pass_scale")]
    pub scale: f32,
    /// Daftar input tekstur untuk pass ini. Jika kosong: `[Source]` untuk efek, `[TexA, TexB]` untuk transisi.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub inputs: Vec<PassInput>,
    /// Sampler opsional yang di-bind setelah seluruh input tekstur.
    #[serde(default)]
    pub sampler: PassSampler,
}

fn default_pass_entry() -> String {
    "main".to_string()
}

fn default_pass_scale() -> f32 {
    1.0
}

impl Default for ShaderPassSpec {
    fn default() -> Self {
        Self {
            shader: None,
            wgsl: None,
            entry: default_pass_entry(),
            format: PassTargetFormat::Rgba8Unorm,
            scale: 1.0,
            inputs: Vec::new(),
            sampler: PassSampler::None,
        }
    }
}

fn deserialize_param_value_flexible<'de, D>(deserializer: D) -> Result<ParamValue, D::Error>
where
    D: Deserializer<'de>,
{
    let val = serde_json::Value::deserialize(deserializer)?;
    // 1. Standard adjacently-tagged format: {"type": "float", "value": 0.5}
    if let Ok(pv) = serde_json::from_value::<ParamValue>(val.clone()) {
        return Ok(pv);
    }
    // 2. Externally-tagged shorthand: {"Float": 0.5}, {"Color": "#FFFFFF"}, {"Bool": true}, {"String": ""}
    if let Some(obj) = val.as_object() {
        if obj.len() == 1 {
            if let Some(v) = obj.get("Float").and_then(|x| x.as_f64()) {
                return Ok(ParamValue::Float(v as f32));
            }
            if let Some(v) = obj.get("Int").and_then(|x| x.as_i64()) {
                return Ok(ParamValue::Int(v));
            }
            if let Some(v) = obj.get("Bool").and_then(|x| x.as_bool()) {
                return Ok(ParamValue::Bool(v));
            }
            if let Some(v) = obj.get("String").and_then(|x| x.as_str()) {
                return Ok(ParamValue::String(v.to_string()));
            }
            if let Some(v) = obj.get("Color").and_then(|x| x.as_str()) {
                return Ok(ParamValue::Color(Color::hex(v)));
            }
        }
    }
    // 3. Natural human-friendly JSON literals: 0.5, true, "#00FF00", "text", [x, y], [r, g, b, a]
    match val {
        serde_json::Value::Bool(b) => Ok(ParamValue::Bool(b)),
        serde_json::Value::Number(n) => Ok(ParamValue::Float(n.as_f64().unwrap_or(0.0) as f32)),
        serde_json::Value::String(s) => {
            if s.starts_with('#') && (s.len() == 7 || s.len() == 9 || s.len() == 4) {
                Ok(ParamValue::Color(Color::hex(s)))
            } else {
                Ok(ParamValue::String(s))
            }
        }
        serde_json::Value::Array(arr) if arr.len() == 2 => {
            let x = arr[0].as_f64().unwrap_or(0.0) as f32;
            let y = arr[1].as_f64().unwrap_or(0.0) as f32;
            Ok(ParamValue::Vec2(Vec2::new(x, y)))
        }
        serde_json::Value::Array(arr) if arr.len() == 4 => {
            Ok(ParamValue::Vec4([
                arr[0].as_f64().unwrap_or(0.0) as f32,
                arr[1].as_f64().unwrap_or(0.0) as f32,
                arr[2].as_f64().unwrap_or(0.0) as f32,
                arr[3].as_f64().unwrap_or(1.0) as f32,
            ]))
        }
        other => Err(serde::de::Error::custom(format!(
            "Unsupported ParamValue literal in manifest: {other}"
        ))),
    }
}

/// Skema satu parameter efek/transisi untuk validasi & auto-UI Inspector.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ParamSchema {
    pub key: String,
    pub label: String,
    #[serde(deserialize_with = "deserialize_param_value_flexible")]
    pub default: ParamValue,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub step: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unit: Option<String>,
}

impl ParamSchema {
    pub fn float(
        key: impl Into<String>,
        label: impl Into<String>,
        default: f32,
        min: f32,
        max: f32,
        step: f32,
    ) -> Self {
        Self {
            key: key.into(),
            label: label.into(),
            default: ParamValue::Float(default),
            min: Some(min),
            max: Some(max),
            step: Some(step),
            unit: None,
        }
    }

    pub fn color(key: impl Into<String>, label: impl Into<String>, hex: impl Into<String>) -> Self {
        Self {
            key: key.into(),
            label: label.into(),
            default: ParamValue::Color(Color::hex(hex)),
            min: None,
            max: None,
            step: None,
            unit: None,
        }
    }

    pub fn bool(key: impl Into<String>, label: impl Into<String>, default: bool) -> Self {
        Self {
            key: key.into(),
            label: label.into(),
            default: ParamValue::Bool(default),
            min: None,
            max: None,
            step: None,
            unit: None,
        }
    }

    pub fn string(
        key: impl Into<String>,
        label: impl Into<String>,
        default: impl Into<String>,
    ) -> Self {
        Self {
            key: key.into(),
            label: label.into(),
            default: ParamValue::String(default.into()),
            min: None,
            max: None,
            step: None,
            unit: None,
        }
    }

    pub fn with_unit(mut self, unit: impl Into<String>) -> Self {
        self.unit = Some(unit.into());
        self
    }
}

/// Tahap preset animasi (`in` = masuk, `loop` = berulang, `out` = keluar).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AnimationPhase {
    In,
    Loop,
    Out,
}

/// Satu node DSP audio deklaratif yang bisa didefinisikan di `manifest.json`
/// baik untuk paket bawaan (`base:audio/*`) maupun paket eksternal user (`user:*`/`vendor:*`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum AudioDspNodeSpec {
    Gain {
        #[serde(default = "default_gain_param")]
        gain_db_param: String,
    },
    LowShelf {
        #[serde(default = "default_low_freq")]
        freq_hz: f32,
        #[serde(default = "default_low_param")]
        gain_db_param: String,
    },
    PeakingEq {
        #[serde(default = "default_mid_freq")]
        freq_hz: f32,
        #[serde(default = "default_q")]
        q: f32,
        #[serde(default = "default_mid_param")]
        gain_db_param: String,
    },
    HighShelf {
        #[serde(default = "default_high_freq")]
        freq_hz: f32,
        #[serde(default = "default_high_param")]
        gain_db_param: String,
    },
    LowPass {
        #[serde(default = "default_lp_param")]
        cutoff_hz_param: String,
        #[serde(default = "default_q")]
        q: f32,
    },
    HighPass {
        #[serde(default = "default_hp_param")]
        cutoff_hz_param: String,
        #[serde(default = "default_q")]
        q: f32,
    },
    Compressor {
        #[serde(default = "default_comp_thresh")]
        threshold_db_param: String,
        #[serde(default = "default_comp_ratio")]
        ratio_param: String,
        #[serde(default = "default_comp_makeup")]
        makeup_db_param: String,
    },
}

fn default_gain_param() -> String { "gain_db".into() }
fn default_low_freq() -> f32 { 250.0 }
fn default_low_param() -> String { "low_db".into() }
fn default_mid_freq() -> f32 { 1000.0 }
fn default_q() -> f32 { 0.707 }
fn default_mid_param() -> String { "mid_db".into() }
fn default_high_freq() -> f32 { 4000.0 }
fn default_high_param() -> String { "high_db".into() }
fn default_lp_param() -> String { "cutoff_hz".into() }
fn default_hp_param() -> String { "cutoff_hz".into() }
fn default_comp_thresh() -> String { "threshold_db".into() }
fn default_comp_ratio() -> String { "ratio".into() }
fn default_comp_makeup() -> String { "makeup_db".into() }

/// Deskriptor paket preset animasi deklaratif (berbasis `rona_core::Animation` standar).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AnimationPresetDescriptor {
    pub id: String,
    pub label: String,
    #[serde(default = "default_anim_category")]
    pub category: String,
    /// Optional app-defined mode tag (empty = all modes; core never hardcodes mode names).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub mode: String,
    pub phase: AnimationPhase,
    #[serde(default = "default_anim_duration")]
    pub default_duration: f64,
    #[serde(default)]
    pub params: Vec<ParamSchema>,
    pub animation: Animation,
}

fn default_anim_category() -> String { "Basic".into() }
fn default_anim_duration() -> f64 { 0.5 }

/// Deskriptor lengkap sebuah efek (`base:*` maupun `vendor:*`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EffectDescriptor {
    pub id: String,
    pub label: String,
    pub category: String,
    /// Optional app-defined mode tag (empty = all modes; core never hardcodes mode names).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub mode: String,
    pub domain: EffectDomain,
    pub params: Vec<ParamSchema>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub requires: Vec<String>,
    /// Opsional nama file shader utama (mis. `"vignette.wgsl"`). Jika kosong, loader otomatis memakai `shader.wgsl`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shader: Option<String>,
    /// Sumber WGSL teresolusi (1-pass atau default untuk `passes`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wgsl: Option<String>,
    /// Daftar pass GPU deklaratif untuk efek multi-pass / HDR / downsample / multi-input.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub passes: Vec<ShaderPassSpec>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dsp_chain: Option<Vec<AudioDspNodeSpec>>,
}

impl EffectDescriptor {
    /// Membangun `EffectSpec` dengan seluruh nilai default dari deskriptor ini.
    pub fn default_spec(&self) -> EffectSpec {
        let mut spec = EffectSpec::new(&self.id);
        for p in &self.params {
            spec = spec.with_param(&p.key, p.default.clone());
        }
        if let Some(ref code) = self.wgsl {
            spec = spec.with_shader(ShaderSource::wgsl(code.clone()));
        }
        spec.requires = self.requires.clone();
        spec
    }
}

/// Deskriptor lengkap sebuah transisi (`base:*` maupun `vendor:*`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TransitionDescriptor {
    pub id: String,
    pub label: String,
    pub category: String,
    /// Optional app-defined mode tag (empty = all modes; core never hardcodes mode names).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub mode: String,
    pub params: Vec<ParamSchema>,
    /// Opsional nama file shader utama (mis. `"wipe.wgsl"`). Jika kosong, loader otomatis memakai `shader.wgsl`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shader: Option<String>,
    /// Sumber WGSL teresolusi (1-pass atau default untuk `passes`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wgsl: Option<String>,
    /// Daftar pass GPU deklaratif untuk transisi multi-pass / HDR.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub passes: Vec<ShaderPassSpec>,
}

impl TransitionDescriptor {
    pub fn default_spec(&self) -> TransitionSpec {
        let mut spec = TransitionSpec::new(&self.id);
        for p in &self.params {
            spec = spec.with_param(&p.key, p.default.clone());
        }
        if let Some(ref code) = self.wgsl {
            spec.shader = Some(ShaderSource::wgsl(code.clone()));
        }
        spec
    }
}

/// Deskriptor paket template scene deklaratif (`templates/<slug>/manifest.json` + `scene.json` opsional).
/// Dapat dimuat dari `rona-base/packages/`, bundle offline aplikasi frontend, API online, maupun folder user.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TemplateDescriptor {
    pub id: String,
    pub label: String,
    #[serde(default = "default_tpl_category")]
    pub category: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub description: String,
    /// Tag opsional dari aplikasi (mis. `"forma"` / `"reel"` / bebas; tidak dihardcode oleh core).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub mode: String,
    #[serde(default = "default_tpl_bg")]
    pub bg_hex: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub width: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub height: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub duration: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thumbnail: Option<String>,
    /// File scene relatif opsional (default: `scene.json` di folder yang sama).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scene_file: Option<String>,
    /// Scene teresolusi (bisa inline di `manifest.json` atau dimuat dari `scene.json`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scene: Option<Scene>,
}

fn default_tpl_category() -> String { "General".into() }
fn default_tpl_bg() -> String { "#0E131F".into() }

fn default_shape_width() -> f32 {
    180.0
}

fn default_shape_height() -> f32 {
    180.0
}

fn default_shape_fill() -> String {
    "#E4E4E7".to_string()
}

fn default_shape_stroke() -> String {
    "#F4F4F5".to_string()
}

/// Kontrak paket shape vektor (data-driven) — dapat berasal dari paket bawaan (`base:*`),
/// bundle frontend, maupun sumber online / paket eksternal user (`vendor:*`/`user:*`).
/// Koordinat `geometry` (`Path`) memakai standar SVG `[0..width, 0..height]` (pojok kiri-atas); renderer otomatis memusatkannya 1:1 dengan gizmo.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ShapeDescriptor {
    pub id: String,
    pub label: String,
    #[serde(default)]
    pub category: String,
    /// Optional app-defined mode tag (empty = all modes; core never hardcodes mode names).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub mode: String,
    #[serde(default)]
    pub meta: String,
    #[serde(default = "default_shape_width")]
    pub width: f32,
    #[serde(default = "default_shape_height")]
    pub height: f32,
    #[serde(default = "default_shape_fill")]
    pub fill_hex: String,
    #[serde(default)]
    pub corners: f32,
    #[serde(default)]
    pub stroke_width: f32,
    #[serde(default = "default_shape_stroke")]
    pub stroke_hex: String,
    pub geometry: ShapeGeometry,
    /// Markup SVG opsional (viewBox `0 0 32 28`) untuk pratinjau kartu di UI.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preview_svg: Option<String>,
}

fn default_element_width() -> u32 {
    240
}

fn default_element_height() -> u32 {
    240
}

/// Kontrak paket element (mini-scene / logo / badge / lower-third multi-layer, opsional animasi).
/// Seragam untuk paket bawaan (`base:*`), frontend, maupun sumber online / user (`vendor:*`/`user:*`).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ElementDescriptor {
    pub id: String,
    pub label: String,
    #[serde(default)]
    pub category: String,
    /// Optional app-defined mode tag (empty = all modes; core never hardcodes mode names).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub mode: String,
    #[serde(default)]
    pub description: String,
    #[serde(default = "default_element_width")]
    pub width: u32,
    #[serde(default = "default_element_height")]
    pub height: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub duration: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scene_file: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scene: Option<Scene>,
}


fn default_text_sample() -> String {
    "Teks Baru".to_string()
}

fn default_font_family() -> String {
    "Inter".to_string()
}

fn default_font_size() -> f32 {
    56.0
}

fn default_font_weight() -> u16 {
    700
}

fn default_font_weight_regular() -> u16 {
    400
}

fn default_line_height() -> f32 {
    1.18
}

fn default_text_fill() -> String {
    "#FFFFFF".to_string()
}

fn default_bg_pad_x() -> f32 {
    20.0
}

fn default_bg_pad_y() -> f32 {
    10.0
}

fn default_bg_radius_preset() -> f32 {
    12.0
}

fn default_subtitle_font_size() -> f32 {
    54.0
}

fn default_subtitle_font_weight() -> u16 {
    800
}

fn default_subtitle_active_hex() -> String {
    "#FACC15".to_string()
}

fn default_subtitle_y_ratio() -> f32 {
    0.80
}

fn default_subtitle_max_words() -> usize {
    3
}

fn default_subtitle_active_scale() -> f32 {
    1.08
}

/// Kontrak paket preset teks (gaya tipografi siap pakai untuk panel Teks).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TextPresetDescriptor {
    pub id: String,
    pub label: String,
    #[serde(default)]
    pub category: String,
    /// Optional app-defined mode tag (empty = all modes; core never hardcodes mode names).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub mode: String,
    #[serde(default)]
    pub description: String,
    #[serde(default = "default_text_sample")]
    pub sample_text: String,
    #[serde(default = "default_font_family")]
    pub font_family: String,
    #[serde(default = "default_font_size")]
    pub font_size: f32,
    #[serde(default = "default_font_weight")]
    pub font_weight: u16,
    #[serde(default)]
    pub italic: bool,
    #[serde(default)]
    pub letter_spacing: f32,
    #[serde(default = "default_line_height")]
    pub line_height: f32,
    #[serde(default)]
    pub uppercase: bool,
    #[serde(default = "default_text_fill")]
    pub fill_hex: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stroke_hex: Option<String>,
    #[serde(default)]
    pub stroke_width: f32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shadow_hex: Option<String>,
    #[serde(default)]
    pub shadow_blur: f32,
    #[serde(default)]
    pub shadow_offset_x: f32,
    #[serde(default)]
    pub shadow_offset_y: f32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bg_hex: Option<String>,
    #[serde(default = "default_bg_pad_x")]
    pub bg_padding_x: f32,
    #[serde(default = "default_bg_pad_y")]
    pub bg_padding_y: f32,
    #[serde(default = "default_bg_radius_preset")]
    pub bg_radius: f32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub anim_in: Option<String>,
}

/// Kontrak paket preset teks berwaktu (subtitle / highlight per-kata) generik.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SubtitlePresetDescriptor {
    pub id: String,
    pub label: String,
    #[serde(default)]
    pub category: String,
    /// Optional app-defined mode tag (empty = all modes; core never hardcodes mode names).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub mode: String,
    #[serde(default)]
    pub description: String,
    #[serde(default = "default_font_family")]
    pub font_family: String,
    #[serde(default = "default_subtitle_font_size")]
    pub font_size: f32,
    #[serde(default = "default_subtitle_font_weight")]
    pub font_weight: u16,
    #[serde(default)]
    pub uppercase: bool,
    #[serde(default = "default_text_fill")]
    pub text_hex: String,
    #[serde(default = "default_subtitle_active_hex")]
    pub active_hex: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stroke_hex: Option<String>,
    #[serde(default)]
    pub stroke_width: f32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shadow_hex: Option<String>,
    #[serde(default)]
    pub shadow_blur: f32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bg_hex: Option<String>,
    #[serde(default)]
    pub bg_radius: f32,
    #[serde(default = "default_subtitle_y_ratio")]
    pub y_ratio: f32,
    #[serde(default = "default_subtitle_max_words")]
    pub max_words_per_line: usize,
    #[serde(default = "default_subtitle_active_scale")]
    pub active_scale: f32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub anim_in: Option<String>,
}

/// Kontrak paket palet warna / swatch.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PaletteDescriptor {
    pub id: String,
    pub label: String,
    #[serde(default)]
    pub category: String,
    /// Optional app-defined mode tag (empty = all modes; core never hardcodes mode names).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub mode: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub colors: Vec<String>,
}

/// Berkas font individual dalam paket font (path relatif di dalam package atau URL jarak jauh).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FontPackageFile {
    #[serde(default = "default_font_weight_regular")]
    pub weight: u16,
    #[serde(default)]
    pub italic: bool,
    pub src: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub format: Option<String>,
}

/// Kontrak paket keluarga font (dapat memuat font sistem maupun berkas `.woff2`/`.ttf` lokal/online).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FontPackageDescriptor {
    pub id: String,
    pub family: String,
    pub label: String,
    #[serde(default)]
    pub category: String,
    /// Optional app-defined mode tag (empty = all modes; core never hardcodes mode names).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub mode: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub weights: Vec<u16>,
    #[serde(default)]
    pub italic: bool,
    #[serde(default)]
    pub files: Vec<FontPackageFile>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fallback: Option<String>,
}

/// Kontrak paket Brand Kit (mengelompokkan palet, font, logo/element, preset teks/subtitle, & template).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BrandDescriptor {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub tagline: String,
    /// Optional app-defined mode tag (empty = all modes; core never hardcodes mode names).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub mode: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub namespace: String,
    #[serde(default)]
    pub palette_ids: Vec<String>,
    #[serde(default)]
    pub font_ids: Vec<String>,
    #[serde(default)]
    pub logo_ids: Vec<String>,
    #[serde(default)]
    pub text_preset_ids: Vec<String>,
    #[serde(default)]
    pub subtitle_preset_ids: Vec<String>,
    #[serde(default)]
    pub template_ids: Vec<String>,
}

/// Katalog terpusat yang dapat menampung efek, transisi, animasi, shape, dan template
/// baik bawaan (`base:*`), frontend (offline/online), maupun ekstensi user (`vendor:*`).
#[derive(Debug, Clone, Default)]
pub struct PackageCatalog {
    effects: HashMap<String, EffectDescriptor>,
    transitions: HashMap<String, TransitionDescriptor>,
    animations: HashMap<String, AnimationPresetDescriptor>,
    templates: HashMap<String, TemplateDescriptor>,
    shapes: HashMap<String, ShapeDescriptor>,
    elements: HashMap<String, ElementDescriptor>,
    text_presets: HashMap<String, TextPresetDescriptor>,
    subtitle_presets: HashMap<String, SubtitlePresetDescriptor>,
    palettes: HashMap<String, PaletteDescriptor>,
    fonts: HashMap<String, FontPackageDescriptor>,
    brands: HashMap<String, BrandDescriptor>,
}

/// Alias kompatibilitas untuk `PackageCatalog`.
pub type EffectCatalog = PackageCatalog;

impl PackageCatalog {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn register_effect(&mut self, desc: EffectDescriptor) {
        self.effects.insert(desc.id.clone(), desc);
    }

    pub fn register_transition(&mut self, desc: TransitionDescriptor) {
        self.transitions.insert(desc.id.clone(), desc);
    }

    pub fn get_effect(&self, id: &str) -> Option<&EffectDescriptor> {
        self.effects.get(id)
    }

    pub fn get_transition(&self, id: &str) -> Option<&TransitionDescriptor> {
        self.transitions.get(id)
    }

    pub fn list_effects(&self) -> Vec<&EffectDescriptor> {
        let mut out: Vec<&EffectDescriptor> = self.effects.values().collect();
        out.sort_by(|a, b| a.id.cmp(&b.id));
        out
    }

    pub fn list_transitions(&self) -> Vec<&TransitionDescriptor> {
        let mut out: Vec<&TransitionDescriptor> = self.transitions.values().collect();
        out.sort_by(|a, b| a.id.cmp(&b.id));
        out
    }

    pub fn register_animation(&mut self, desc: AnimationPresetDescriptor) {
        self.animations.insert(desc.id.clone(), desc);
    }

    pub fn get_animation(&self, id: &str) -> Option<&AnimationPresetDescriptor> {
        self.animations.get(id)
    }

    pub fn list_animations(&self) -> Vec<&AnimationPresetDescriptor> {
        let mut out: Vec<&AnimationPresetDescriptor> = self.animations.values().collect();
        out.sort_by(|a, b| a.id.cmp(&b.id));
        out
    }

    pub fn list_animations_by_phase(&self, phase: AnimationPhase) -> Vec<&AnimationPresetDescriptor> {
        let mut out: Vec<&AnimationPresetDescriptor> = self
            .animations
            .values()
            .filter(|a| a.phase == phase)
            .collect();
        out.sort_by(|a, b| a.id.cmp(&b.id));
        out
    }

    /// Menggabungkan paket katalog lain (mis. paket eksternal user) ke katalog ini.
    /// Paket dengan ID sama akan menimpa bawaan (`base:*`) secara bersih.
    pub fn register_template(&mut self, desc: TemplateDescriptor) {
        self.templates.insert(desc.id.clone(), desc);
    }

    pub fn get_template(&self, id: &str) -> Option<&TemplateDescriptor> {
        self.templates.get(id)
    }

    pub fn list_templates(&self) -> Vec<&TemplateDescriptor> {
        let mut out: Vec<&TemplateDescriptor> = self.templates.values().collect();
        out.sort_by(|a, b| a.id.cmp(&b.id));
        out
    }

    pub fn register_shape(&mut self, desc: ShapeDescriptor) {
        self.shapes.insert(desc.id.clone(), desc);
    }

    pub fn get_shape(&self, id: &str) -> Option<&ShapeDescriptor> {
        if let Some(found) = self.shapes.get(id) {
            return Some(found);
        }
        let slug = id.strip_prefix("shape:").unwrap_or(id);
        self.shapes.get(slug).or_else(|| {
            let prefixed = format!("base:shape/{slug}");
            self.shapes.get(&prefixed)
        })
    }

    pub fn list_shapes(&self) -> Vec<&ShapeDescriptor> {
        let mut out: Vec<&ShapeDescriptor> = self.shapes.values().collect();
        out.sort_by(|a, b| a.id.cmp(&b.id));
        out
    }

    pub fn register_element(&mut self, desc: ElementDescriptor) {
        self.elements.insert(desc.id.clone(), desc);
    }

    pub fn get_element(&self, id: &str) -> Option<&ElementDescriptor> {
        if let Some(found) = self.elements.get(id) {
            return Some(found);
        }
        let slug = id.strip_prefix("element:").unwrap_or(id);
        self.elements.get(slug).or_else(|| {
            let prefixed = format!("base:element/{slug}");
            self.elements.get(&prefixed)
        })
    }

    pub fn list_elements(&self) -> Vec<&ElementDescriptor> {
        let mut out: Vec<&ElementDescriptor> = self.elements.values().collect();
        out.sort_by(|a, b| a.id.cmp(&b.id));
        out
    }

    pub fn register_text_preset(&mut self, desc: TextPresetDescriptor) {
        self.text_presets.insert(desc.id.clone(), desc);
    }

    pub fn get_text_preset(&self, id: &str) -> Option<&TextPresetDescriptor> {
        if let Some(found) = self.text_presets.get(id) {
            return Some(found);
        }
        let slug = id.strip_prefix("text_preset:").unwrap_or(id);
        self.text_presets.get(slug).or_else(|| {
            let prefixed = format!("base:text/{slug}");
            self.text_presets.get(&prefixed)
        })
    }

    pub fn list_text_presets(&self) -> Vec<&TextPresetDescriptor> {
        let mut out: Vec<&TextPresetDescriptor> = self.text_presets.values().collect();
        out.sort_by(|a, b| a.id.cmp(&b.id));
        out
    }

    pub fn register_subtitle_preset(&mut self, desc: SubtitlePresetDescriptor) {
        self.subtitle_presets.insert(desc.id.clone(), desc);
    }

    pub fn get_subtitle_preset(&self, id: &str) -> Option<&SubtitlePresetDescriptor> {
        if let Some(found) = self.subtitle_presets.get(id) {
            return Some(found);
        }
        let slug = id.strip_prefix("subtitle_preset:").unwrap_or(id);
        self.subtitle_presets.get(slug).or_else(|| {
            let prefixed = format!("base:subtitle/{slug}");
            self.subtitle_presets.get(&prefixed)
        })
    }

    pub fn list_subtitle_presets(&self) -> Vec<&SubtitlePresetDescriptor> {
        let mut out: Vec<&SubtitlePresetDescriptor> = self.subtitle_presets.values().collect();
        out.sort_by(|a, b| a.id.cmp(&b.id));
        out
    }

    pub fn register_palette(&mut self, desc: PaletteDescriptor) {
        self.palettes.insert(desc.id.clone(), desc);
    }

    pub fn get_palette(&self, id: &str) -> Option<&PaletteDescriptor> {
        self.palettes.get(id)
    }

    pub fn list_palettes(&self) -> Vec<&PaletteDescriptor> {
        let mut out: Vec<&PaletteDescriptor> = self.palettes.values().collect();
        out.sort_by(|a, b| a.id.cmp(&b.id));
        out
    }

    pub fn register_font(&mut self, desc: FontPackageDescriptor) {
        self.fonts.insert(desc.id.clone(), desc);
    }

    pub fn get_font(&self, id: &str) -> Option<&FontPackageDescriptor> {
        self.fonts.get(id)
    }

    pub fn list_fonts(&self) -> Vec<&FontPackageDescriptor> {
        let mut out: Vec<&FontPackageDescriptor> = self.fonts.values().collect();
        out.sort_by(|a, b| a.id.cmp(&b.id));
        out
    }

    pub fn register_brand(&mut self, desc: BrandDescriptor) {
        self.brands.insert(desc.id.clone(), desc);
    }

    pub fn get_brand(&self, id: &str) -> Option<&BrandDescriptor> {
        self.brands.get(id)
    }

    pub fn list_brands(&self) -> Vec<&BrandDescriptor> {
        let mut out: Vec<&BrandDescriptor> = self.brands.values().collect();
        out.sort_by(|a, b| a.id.cmp(&b.id));
        out
    }

    pub fn merge(&mut self, other: PackageCatalog) {
        for (_, d) in other.effects {
            self.register_effect(d);
        }
        for (_, d) in other.transitions {
            self.register_transition(d);
        }
        for (_, d) in other.animations {
            self.register_animation(d);
        }
        for (_, d) in other.templates {
            self.register_template(d);
        }
        for (_, d) in other.shapes {
            self.register_shape(d);
        }
        for (_, d) in other.elements {
            self.register_element(d);
        }
        for (_, d) in other.text_presets {
            self.register_text_preset(d);
        }
        for (_, d) in other.subtitle_presets {
            self.register_subtitle_preset(d);
        }
        for (_, d) in other.palettes {
            self.register_palette(d);
        }
        for (_, d) in other.fonts {
            self.register_font(d);
        }
        for (_, d) in other.brands {
            self.register_brand(d);
        }
    }
}

/// Ringkasan hasil pemuatan paket dari memori atau direktori.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct PackageLoadReport {
    pub effects_loaded: usize,
    pub transitions_loaded: usize,
    pub animations_loaded: usize,
    pub templates_loaded: usize,
    pub shapes_loaded: usize,
    pub elements_loaded: usize,
    pub text_presets_loaded: usize,
    pub subtitle_presets_loaded: usize,
    pub palettes_loaded: usize,
    pub fonts_loaded: usize,
    pub brands_loaded: usize,
    pub errors: Vec<String>,
}

fn lookup_relative_file<'a>(
    by_path: &HashMap<String, &'a str>,
    parent_dir: &str,
    rel_file: &str,
) -> Option<&'a str> {
    let clean = rel_file.replace('\\', "/");
    let clean = clean.trim_start_matches("./").trim_start_matches('/');
    let full = if parent_dir.is_empty() {
        clean.to_string()
    } else {
        format!("{parent_dir}/{clean}")
    };
    by_path.get(&full).copied().or_else(|| by_path.get(clean).copied())
}

fn resolve_shader_and_passes(
    by_path: &HashMap<String, &str>,
    parent_dir: &str,
    stem_path: &str,
    manifest_shader: Option<&str>,
    wgsl_slot: &mut Option<String>,
    passes: &mut [ShaderPassSpec],
) {
    let default_wgsl = manifest_shader
        .and_then(|rel| lookup_relative_file(by_path, parent_dir, rel))
        .or_else(|| lookup_relative_file(by_path, parent_dir, "shader.wgsl"))
        .or_else(|| by_path.get(&format!("{stem_path}.wgsl")).copied());

    if wgsl_slot.is_none() {
        *wgsl_slot = default_wgsl.map(ToString::to_string);
    }

    let fallback_code = wgsl_slot.as_deref().or(default_wgsl);
    for pass in passes.iter_mut() {
        if pass.wgsl.is_none() {
            let resolved = pass
                .shader
                .as_deref()
                .and_then(|rel| lookup_relative_file(by_path, parent_dir, rel))
                .or(fallback_code);
            pass.wgsl = resolved.map(ToString::to_string);
        }
    }
}

/// Memuat paket efek, transisi, dan animasi dari kumpulan file `(relative_path, content)`.
/// Dipakai identik oleh paket bawaan (`rona-base`), Desktop folder loader, dan Web/WASM upload.
pub fn load_packages_from_files(
    files: &[(String, String)],
    catalog: &mut PackageCatalog,
) -> PackageLoadReport {
    let mut report = PackageLoadReport::default();
    let mut by_path: HashMap<String, &str> = HashMap::new();
    for (raw_path, content) in files {
        let norm = raw_path.replace('\\', "/").trim_start_matches('/').to_string();
        by_path.insert(norm, content.as_str());
    }

    let mut paths: Vec<&String> = by_path.keys().collect();
    paths.sort();

    for path in paths {
        if !path.ends_with(".json") {
            continue;
        }
        let Some(&content) = by_path.get(path) else {
            continue;
        };
        let parent_dir = path.rsplit_once('/').map(|(d, _)| d).unwrap_or("");
        let stem_path = path.strip_suffix(".json").unwrap_or(path);

        if path.starts_with("transitions/") || path.contains("/transitions/") {
            match serde_json::from_str::<TransitionDescriptor>(content) {
                Ok(mut desc) => {
                    let shader_ref = desc.shader.clone();
                    resolve_shader_and_passes(
                        &by_path,
                        parent_dir,
                        stem_path,
                        shader_ref.as_deref(),
                        &mut desc.wgsl,
                        &mut desc.passes,
                    );
                    catalog.register_transition(desc);
                    report.transitions_loaded += 1;
                }
                Err(e) => report.errors.push(format!("{path}: {e}")),
            }
        } else if path.starts_with("animations/") || path.contains("/animations/") {
            match serde_json::from_str::<AnimationPresetDescriptor>(content) {
                Ok(desc) => {
                    catalog.register_animation(desc);
                    report.animations_loaded += 1;
                }
                Err(e) => report.errors.push(format!("{path}: {e}")),
            }
        } else if path.starts_with("shapes/") || path.contains("/shapes/") {
            match serde_json::from_str::<ShapeDescriptor>(content) {
                Ok(desc) => {
                    catalog.register_shape(desc);
                    report.shapes_loaded += 1;
                }
                Err(e) => report.errors.push(format!("{path}: {e}")),
            }
        } else if (path.starts_with("elements/") || path.contains("/elements/"))
            && !path.ends_with("/scene.json")
            && path != "scene.json"
        {
            match serde_json::from_str::<ElementDescriptor>(content) {
                Ok(mut desc) => {
                    if desc.scene.is_none() {
                        let scene_rel = desc.scene_file.as_deref().unwrap_or("scene.json");
                        if let Some(scene_raw) = lookup_relative_file(&by_path, parent_dir, scene_rel) {
                            match serde_json::from_str::<Scene>(scene_raw) {
                                Ok(sc) => desc.scene = Some(sc),
                                Err(e) => report.errors.push(format!("{path} ({scene_rel}): {e}")),
                            }
                        }
                    }
                    catalog.register_element(desc);
                    report.elements_loaded += 1;
                }
                Err(e) => report.errors.push(format!("{path}: {e}")),
            }
        } else if (path.starts_with("templates/") || path.contains("/templates/"))
            && !path.ends_with("/scene.json")
            && path != "scene.json"
        {
            match serde_json::from_str::<TemplateDescriptor>(content) {
                Ok(mut desc) => {
                    if desc.scene.is_none() {
                        let scene_rel = desc.scene_file.as_deref().unwrap_or("scene.json");
                        if let Some(scene_raw) = lookup_relative_file(&by_path, parent_dir, scene_rel) {
                            match serde_json::from_str::<Scene>(scene_raw) {
                                Ok(sc) => desc.scene = Some(sc),
                                Err(e) => report.errors.push(format!("{path} ({scene_rel}): {e}")),
                            }
                        }
                    }
                    catalog.register_template(desc);
                    report.templates_loaded += 1;
                }
                Err(e) => report.errors.push(format!("{path}: {e}")),
            }
        } else if path.starts_with("effects/") || path.contains("/effects/") {
            match serde_json::from_str::<EffectDescriptor>(content) {
                Ok(mut desc) => {
                    let shader_ref = desc.shader.clone();
                    resolve_shader_and_passes(
                        &by_path,
                        parent_dir,
                        stem_path,
                        shader_ref.as_deref(),
                        &mut desc.wgsl,
                        &mut desc.passes,
                    );
                    catalog.register_effect(desc);
                    report.effects_loaded += 1;
                }
                Err(e) => report.errors.push(format!("{path}: {e}")),
            }
        } else if path.starts_with("text_presets/") || path.contains("/text_presets/") {
            match serde_json::from_str::<TextPresetDescriptor>(content) {
                Ok(desc) => {
                    catalog.register_text_preset(desc);
                    report.text_presets_loaded += 1;
                }
                Err(e) => report.errors.push(format!("{path}: {e}")),
            }
        } else if path.starts_with("subtitle_presets/") || path.contains("/subtitle_presets/") {
            match serde_json::from_str::<SubtitlePresetDescriptor>(content) {
                Ok(desc) => {
                    catalog.register_subtitle_preset(desc);
                    report.subtitle_presets_loaded += 1;
                }
                Err(e) => report.errors.push(format!("{path}: {e}")),
            }
        } else if path.starts_with("palettes/") || path.contains("/palettes/") {
            match serde_json::from_str::<PaletteDescriptor>(content) {
                Ok(desc) => {
                    catalog.register_palette(desc);
                    report.palettes_loaded += 1;
                }
                Err(e) => report.errors.push(format!("{path}: {e}")),
            }
        } else if path.starts_with("fonts/") || path.contains("/fonts/") {
            match serde_json::from_str::<FontPackageDescriptor>(content) {
                Ok(desc) => {
                    catalog.register_font(desc);
                    report.fonts_loaded += 1;
                }
                Err(e) => report.errors.push(format!("{path}: {e}")),
            }
        } else if path.starts_with("brands/")
            || path.contains("/brands/")
            || path == "brand.json"
            || path.ends_with("/brand.json")
        {
            match serde_json::from_str::<BrandDescriptor>(content) {
                Ok(desc) => {
                    catalog.register_brand(desc);
                    report.brands_loaded += 1;
                }
                Err(e) => report.errors.push(format!("{path}: {e}")),
            }
        }
    }

    report
}

/// Memuat seluruh paket eksternal user dari direktori lokal (Desktop/Tauri).
/// Direktori tidak harus ada — jika belum ada, mengembalikan laporan kosong tanpa error.
pub fn load_packages_from_dir(dir: &Path, catalog: &mut PackageCatalog) -> PackageLoadReport {
    if !dir.exists() || !dir.is_dir() {
        return PackageLoadReport::default();
    }
    let mut files = Vec::new();
    collect_dir_files(dir, dir, &mut files);
    load_packages_from_files(&files, catalog)
}

fn collect_dir_files(root: &Path, current: &Path, out: &mut Vec<(String, String)>) {
    let Ok(entries) = std::fs::read_dir(current) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_dir_files(root, &path, out);
        } else if path.is_file() {
            let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("");
            if ext.eq_ignore_ascii_case("json") || ext.eq_ignore_ascii_case("wgsl") {
                if let (Ok(rel), Ok(text)) =
                    (path.strip_prefix(root), std::fs::read_to_string(&path))
                {
                    out.push((rel.to_string_lossy().replace('\\', "/"), text));
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loads_text_subtitle_palette_font_and_brand_packages() {
        let files = vec![
            (
                "package.json".to_string(),
                r#"{ "id": "acme.kit", "name": "Acme Kit", "version": "1.0.0", "namespace": "acme" }"#.to_string(),
            ),
            (
                "text_presets/hero.json".to_string(),
                r##"{ "id": "acme:text/hero", "label": "Hero", "font_family": "Montserrat", "font_size": 72, "font_weight": 900, "fill_hex": "#FFFFFF" }"##.to_string(),
            ),
            (
                "subtitle_presets/pop.json".to_string(),
                r##"{ "id": "acme:subtitle/pop", "label": "Pop", "text_hex": "#FFFFFF", "active_hex": "#FACC15", "max_words_per_line": 3 }"##.to_string(),
            ),
            (
                "palettes/main.json".to_string(),
                r##"{ "id": "acme:palette/main", "label": "Acme Main", "colors": ["#09090B", "#FFFFFF", "#FACC15"] }"##.to_string(),
            ),
            (
                "fonts/montserrat.json".to_string(),
                r#"{ "id": "acme:font/montserrat", "family": "Montserrat", "label": "Montserrat", "category": "Sans", "weights": [400, 700, 900], "files": [{ "weight": 700, "src": "fonts/montserrat-700.woff2", "format": "woff2" }] }"#.to_string(),
            ),
            (
                "brands/acme.json".to_string(),
                r#"{ "id": "acme:brand", "name": "Acme", "namespace": "acme", "palette_ids": ["acme:palette/main"], "font_ids": ["acme:font/montserrat"], "text_preset_ids": ["acme:text/hero"], "subtitle_preset_ids": ["acme:subtitle/pop"] }"#.to_string(),
            ),
        ];
        let mut cat = PackageCatalog::new();
        let report = load_packages_from_files(&files, &mut cat);
        assert!(report.errors.is_empty(), "errors: {:?}", report.errors);
        assert_eq!(report.text_presets_loaded, 1);
        assert_eq!(report.subtitle_presets_loaded, 1);
        assert_eq!(report.palettes_loaded, 1);
        assert_eq!(report.fonts_loaded, 1);
        assert_eq!(report.brands_loaded, 1);
        assert_eq!(cat.get_text_preset("acme:text/hero").unwrap().font_size, 72.0);
        assert_eq!(cat.get_subtitle_preset("acme:subtitle/pop").unwrap().max_words_per_line, 3);
        assert_eq!(cat.get_palette("acme:palette/main").unwrap().colors.len(), 3);
        assert_eq!(cat.get_font("acme:font/montserrat").unwrap().files.len(), 1);
        assert_eq!(cat.get_brand("acme:brand").unwrap().name, "Acme");
    }

    #[test]
    fn loads_single_pass_by_default_shader_convention() {
        let files = vec![
            (
                "effects/crt/manifest.json".to_string(),
                r#"{
                    "id": "vendor:crt",
                    "label": "Retro CRT",
                    "category": "Stylize",
                    "domain": "visual",
                    "params": []
                }"#
                .to_string(),
            ),
            (
                "effects/crt/shader.wgsl".to_string(),
                "@compute @workgroup_size(8, 8, 1) fn main() {}".to_string(),
            ),
        ];
        let mut cat = PackageCatalog::new();
        let report = load_packages_from_files(&files, &mut cat);
        assert_eq!(report.effects_loaded, 1);
        assert!(report.errors.is_empty());
        let desc = cat.get_effect("vendor:crt").unwrap();
        assert!(desc.wgsl.as_deref().unwrap().contains("fn main"));
    }

    #[test]
    fn loads_multipass_single_and_multi_file_shaders() {
        let files = vec![
            (
                "effects/bloom/manifest.json".to_string(),
                r#"{
                    "id": "vendor:bloom",
                    "label": "Bloom",
                    "category": "Blur & Glow",
                    "domain": "visual",
                    "params": [],
                    "passes": [
                        { "entry": "extract", "format": "rgba16_float", "scale": 0.5, "inputs": ["source"] },
                        { "shader": "blur.wgsl", "entry": "blur_h", "format": "rgba16_float", "scale": 0.5, "inputs": ["source"], "sampler": "linear" },
                        { "entry": "composite", "format": "rgba8_unorm", "scale": 1.0, "inputs": ["source", "original"], "sampler": "linear" }
                    ]
                }"#
                .to_string(),
            ),
            (
                "effects/bloom/shader.wgsl".to_string(),
                "// default bloom file".to_string(),
            ),
            (
                "effects/bloom/blur.wgsl".to_string(),
                "// dedicated blur file".to_string(),
            ),
        ];
        let mut cat = PackageCatalog::new();
        let report = load_packages_from_files(&files, &mut cat);
        assert_eq!(report.effects_loaded, 1);
        assert!(report.errors.is_empty());
        let desc = cat.get_effect("vendor:bloom").unwrap();
        assert_eq!(desc.passes.len(), 3);
        assert_eq!(desc.passes[0].format, PassTargetFormat::Rgba16Float);
        assert_eq!(desc.passes[0].wgsl.as_deref(), Some("// default bloom file"));
        assert_eq!(desc.passes[1].wgsl.as_deref(), Some("// dedicated blur file"));
        assert_eq!(desc.passes[1].sampler, PassSampler::Linear);
        assert_eq!(
            desc.passes[2].inputs,
            vec![PassInput::Source, PassInput::Original]
        );
    }

    #[test]
    fn package_supports_mode_matches_expected_tokens() {
        assert!(package_supports_mode("", "alpha"));
        assert!(package_supports_mode("   ", "alpha"));
        assert!(package_supports_mode("all", "alpha"));
        assert!(package_supports_mode("ALL", "beta"));
        assert!(package_supports_mode("alpha", "alpha"));
        assert!(package_supports_mode("ALPHA", "alpha"));
        assert!(package_supports_mode("alpha, beta", "beta"));
        assert!(package_supports_mode("alpha,all", "gamma"));
        assert!(package_supports_mode("alpha", ""));
        assert!(!package_supports_mode("alpha", "beta"));
        assert!(!package_supports_mode("alpha, gamma", "beta"));
    }

    #[test]
    fn descriptor_mode_defaults_empty_and_roundtrips() {
        let json_without_mode = r##"{
            "id": "vendor:palette/test",
            "label": "Test",
            "colors": ["#000000"]
        }"##;
        let pal: PaletteDescriptor = serde_json::from_str(json_without_mode).unwrap();
        assert!(pal.mode.is_empty());
        assert!(package_supports_mode(&pal.mode, "any"));
        let reserialized = serde_json::to_string(&pal).unwrap();
        assert!(!reserialized.contains("\"mode\""));

        let json_with_mode = r##"{
            "id": "vendor:palette/scoped",
            "label": "Scoped",
            "mode": "design, motion",
            "colors": ["#FFFFFF"]
        }"##;
        let pal2: PaletteDescriptor = serde_json::from_str(json_with_mode).unwrap();
        assert_eq!(pal2.mode, "design, motion");
        assert!(package_supports_mode(&pal2.mode, "design"));
        assert!(package_supports_mode(&pal2.mode, "MOTION"));
        assert!(!package_supports_mode(&pal2.mode, "audio"));
    }
}
