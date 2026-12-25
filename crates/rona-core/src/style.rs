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

fn default_one_bindable() -> Bindable<f32> {
    Bindable::Static(1.0)
}

/// Primitif distorsi permukaan 2D (`Envelope Warp / Mesh`) untuk `Style.warp`.
///
/// Mendukung ukuran grid bebas (`cols >= 2`, `rows >= 2`, `points.len() == cols * rows`):
/// - `2×2`: Quad / Perspective (4 sudut)
/// - `4×4`, `7×4`, `7×7`, dst. (`(n - 1) % 3 == 0`): Piecewise Bicubic Bezier Patch
/// - `N×M` lainnya (`3×3`, `5×4`, dst.): Permukaan Bicubic Catmull-Rom halus
///
/// Seluruh preset bentuk populer (*Arc, Flag, Bulge, Fish, Rise, Wave, Perspective*)
/// dihasilkan oleh `rona-base::presets::warp` tanpa mengunci enum di `rona-core`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WarpMesh {
    pub cols: u8,
    pub rows: u8,
    /// Titik kontrol dalam koordinat ternormalisasi `[0..1] × [0..1]` (urutan row-major: `row * cols + col`).
    pub points: Vec<Vec2>,
    /// Kekuatan distorsi (`0.0` = datar tanpa distorsi, `1.0` = distorsi penuh; dapat dianimasikan).
    #[serde(default = "default_one_bindable")]
    pub intensity: Bindable<f32>,
}

impl WarpMesh {
    /// Membuat grid identitas (tanpa distorsi) berukuran `cols × rows`.
    pub fn identity(cols: u8, rows: u8) -> Self {
        let c = cols.max(2);
        let r = rows.max(2);
        let mut points = Vec::with_capacity((c as usize) * (r as usize));
        for j in 0..r {
            let v = j as f32 / (r - 1) as f32;
            for i in 0..c {
                let u = i as f32 / (c - 1) as f32;
                points.push(Vec2::new(u, v));
            }
        }
        Self {
            cols: c,
            rows: r,
            points,
            intensity: Bindable::Static(1.0),
        }
    }

    #[inline]
    pub fn is_valid(&self) -> bool {
        self.cols >= 2
            && self.rows >= 2
            && self.points.len() == (self.cols as usize) * (self.rows as usize)
    }

    /// Mengevaluasi pemetaan `(u, v) ∈ [0..1]^2` ke koordinat ternormalisasi hasil warp.
    pub fn eval(&self, u: f32, v: f32, intensity: f32) -> Vec2 {
        eval_warp_surface(self.cols, self.rows, &self.points, u, v, intensity)
    }
}

/// Evaluasi permukaan warp universal (dipakai bersama oleh `WarpMesh` & `ResolvedWarpMesh`).
pub fn eval_warp_surface(
    cols: u8,
    rows: u8,
    points: &[Vec2],
    u_raw: f32,
    v_raw: f32,
    intensity: f32,
) -> Vec2 {
    let c = cols as usize;
    let r = rows as usize;
    if c < 2 || r < 2 || points.len() != c * r || intensity.abs() <= 1e-6 {
        return Vec2::new(u_raw, v_raw);
    }
    let u = u_raw.clamp(0.0, 1.0);
    let v = v_raw.clamp(0.0, 1.0);
    let at = |col: usize, row: usize| -> Vec2 { points[row * c + col] };

    let warped = if c == 2 && r == 2 {
        let p00 = at(0, 0);
        let p10 = at(1, 0);
        let p01 = at(0, 1);
        let p11 = at(1, 1);
        let top = Vec2::new(p00.x + (p10.x - p00.x) * u, p00.y + (p10.y - p00.y) * u);
        let bot = Vec2::new(p01.x + (p11.x - p01.x) * u, p01.y + (p11.y - p01.y) * u);
        Vec2::new(top.x + (bot.x - top.x) * v, top.y + (bot.y - top.y) * v)
    } else if (c - 1).is_multiple_of(3) && (r - 1).is_multiple_of(3) {
        let patches_x = (c - 1) / 3;
        let patches_y = (r - 1) / 3;
        let fx = u * patches_x as f32;
        let fy = v * patches_y as f32;
        let px = (fx.floor() as usize).min(patches_x - 1);
        let py = (fy.floor() as usize).min(patches_y - 1);
        let lu = (fx - px as f32).clamp(0.0, 1.0);
        let lv = (fy - py as f32).clamp(0.0, 1.0);
        let bu = bernstein3(lu);
        let bv = bernstein3(lv);
        let mut out = Vec2::ZERO;
        for (j, bvj) in bv.iter().enumerate() {
            let mut row_pt = Vec2::ZERO;
            for (i, bui) in bu.iter().enumerate() {
                let p = at(px * 3 + i, py * 3 + j);
                row_pt.x += p.x * bui;
                row_pt.y += p.y * bui;
            }
            out.x += row_pt.x * bvj;
            out.y += row_pt.y * bvj;
        }
        out
    } else {
        let cells_x = c - 1;
        let cells_y = r - 1;
        let fx = u * cells_x as f32;
        let fy = v * cells_y as f32;
        let ix = (fx.floor() as usize).min(cells_x - 1);
        let iy = (fy.floor() as usize).min(cells_y - 1);
        let lu = (fx - ix as f32).clamp(0.0, 1.0);
        let lv = (fy - iy as f32).clamp(0.0, 1.0);

        let sample_extrapolated = |col: isize, row: isize| -> Vec2 {
            let sample_row = |col_i: isize, rr: usize| -> Vec2 {
                if col_i < 0 {
                    let a = at(0, rr);
                    let b = at(1, rr);
                    Vec2::new(2.0 * a.x - b.x, 2.0 * a.y - b.y)
                } else if col_i >= c as isize {
                    let a = at(c - 1, rr);
                    let b = at(c - 2, rr);
                    Vec2::new(2.0 * a.x - b.x, 2.0 * a.y - b.y)
                } else {
                    at(col_i as usize, rr)
                }
            };
            if row < 0 {
                let a = sample_row(col, 0);
                let b = sample_row(col, 1);
                Vec2::new(2.0 * a.x - b.x, 2.0 * a.y - b.y)
            } else if row >= r as isize {
                let a = sample_row(col, r - 1);
                let b = sample_row(col, r - 2);
                Vec2::new(2.0 * a.x - b.x, 2.0 * a.y - b.y)
            } else {
                sample_row(col, row as usize)
            }
        };
        let mut col_pts = [Vec2::ZERO; 4];
        for (kj, dr) in (-1isize..=2).enumerate() {
            let p0 = sample_extrapolated(ix as isize - 1, iy as isize + dr);
            let p1 = sample_extrapolated(ix as isize, iy as isize + dr);
            let p2 = sample_extrapolated(ix as isize + 1, iy as isize + dr);
            let p3 = sample_extrapolated(ix as isize + 2, iy as isize + dr);
            col_pts[kj] = catmull_rom_vec2(p0, p1, p2, p3, lu);
        }
        catmull_rom_vec2(col_pts[0], col_pts[1], col_pts[2], col_pts[3], lv)
    };

    let t = intensity.clamp(-2.0, 2.0);
    Vec2::new(
        u_raw + (warped.x - u) * t,
        v_raw + (warped.y - v) * t,
    )
}

#[inline]
fn bernstein3(t: f32) -> [f32; 4] {
    let it = 1.0 - t;
    [it * it * it, 3.0 * it * it * t, 3.0 * it * t * t, t * t * t]
}

#[inline]
fn catmull_rom_f32(p0: f32, p1: f32, p2: f32, p3: f32, t: f32) -> f32 {
    let t2 = t * t;
    let t3 = t2 * t;
    0.5 * ((2.0 * p1)
        + (-p0 + p2) * t
        + (2.0 * p0 - 5.0 * p1 + 4.0 * p2 - p3) * t2
        + (-p0 + 3.0 * p1 - 3.0 * p2 + p3) * t3)
}

#[inline]
fn catmull_rom_vec2(p0: Vec2, p1: Vec2, p2: Vec2, p3: Vec2, t: f32) -> Vec2 {
    Vec2::new(
        catmull_rom_f32(p0.x, p1.x, p2.x, p3.x, t),
        catmull_rom_f32(p0.y, p1.y, p2.y, p3.y, t),
    )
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
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub warp: Option<WarpMesh>,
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
            warp: None,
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

#[cfg(test)]
mod warp_and_path_tests {
    use super::*;
    use crate::content::{TextDoc, TextPathAlign, TextPathEffect, TextPathSide, TextPathSpec};
    use crate::render::evaluate_scene_simple;
    use crate::scene::{Node, Scene};

    #[test]
    fn warp_mesh_identity_is_exact_across_all_grid_sizes() {
        for (cols, rows) in [(2u8, 2u8), (4, 4), (5, 4), (7, 4)] {
            let mesh = WarpMesh::identity(cols, rows);
            assert!(mesh.is_valid(), "grid {cols}x{rows} should be valid");
            for iu in 0..=4 {
                for iv in 0..=4 {
                    let u = iu as f32 / 4.0;
                    let v = iv as f32 / 4.0;
                    let pt = eval_warp_surface(mesh.cols, mesh.rows, &mesh.points, u, v, 1.0);
                    assert!(
                        (pt.x - u).abs() < 1e-4 && (pt.y - v).abs() < 1e-4,
                        "grid {cols}x{rows} at ({u},{v}) got ({},{})",
                        pt.x,
                        pt.y
                    );
                }
            }
        }
    }

    #[test]
    fn warp_mesh_deforms_with_intensity_and_interpolates_to_identity_at_zero() {
        let mut mesh = WarpMesh::identity(4, 4);
        // Dorong titik tengah ke atas (efek arch)
        for r in 0..4usize {
            for c in 1..=2usize {
                mesh.points[r * 4 + c].y -= 0.25;
            }
        }
        let zero = eval_warp_surface(4, 4, &mesh.points, 0.5, 0.5, 0.0);
        assert!((zero.x - 0.5).abs() < 1e-5 && (zero.y - 0.5).abs() < 1e-5);

        let full = eval_warp_surface(4, 4, &mesh.points, 0.5, 0.5, 1.0);
        assert!(full.y < 0.4, "expected upward arch warp, got y={}", full.y);

        let half = eval_warp_surface(4, 4, &mesh.points, 0.5, 0.5, 0.5);
        assert!((half.y - (0.5 + (full.y - 0.5) * 0.5)).abs() < 1e-4);
    }

    #[test]
    fn text_path_spec_serde_roundtrip_and_legacy_backward_compat() {
        // Legacy Patch 60 JSON tanpa field baru tetap ter-deserialize bersih
        let legacy_json = r#"{"d":"M 0 100 Q 200 0 400 100","start_offset":0.25,"flip":true}"#;
        let legacy: TextPathSpec = serde_json::from_str(legacy_json).expect("legacy parse");
        assert_eq!(legacy.d, "M 0 100 Q 200 0 400 100");
        assert_eq!(legacy.start_offset, Bindable::Static(0.25));
        assert_eq!(legacy.baseline_offset, Bindable::Static(0.0));
        assert_eq!(legacy.align, TextPathAlign::Baseline);
        assert_eq!(legacy.side, TextPathSide::Outside);
        assert_eq!(legacy.effect, TextPathEffect::Rainbow);
        assert!(!legacy.fit_to_path);
        assert!(legacy.flip);

        // Full Patch 64 spec roundtrip + evaluasi ke RenderPlan
        let mut doc = TextDoc::plain("RONA STUDIO");
        doc.path = Some(TextPathSpec {
            d: "M 0 120 Q 200 20 400 120".into(),
            start_offset: Bindable::Static(0.1),
            baseline_offset: Bindable::Static(-12.0),
            align: TextPathAlign::Center,
            side: TextPathSide::Inside,
            effect: TextPathEffect::Skew,
            fit_to_path: true,
            flip: false,
        });
        let mut node = Node::new("PathText", crate::content::Content::Text(doc));
        let mut warp = WarpMesh::identity(5, 4);
        warp.intensity = Bindable::Static(0.75);
        node.style.warp = Some(warp);

        let mut scene = Scene::new("WarpPathTest", 1080, 1080, 30);
        scene.root.children.push(node);

        let plan = evaluate_scene_simple(&scene, 0.0);
        let item = plan
            .items
            .iter()
            .find(|i| i.name == "PathText")
            .expect("evaluated item");
        let resolved_warp = item.style.warp.as_ref().expect("resolved warp");
        assert_eq!(resolved_warp.cols, 5);
        assert_eq!(resolved_warp.rows, 4);
        assert!((resolved_warp.intensity - 0.75).abs() < 1e-5);

        if let crate::render::ResolvedContent::Text(td) = &item.content {
            let rp = td.path.as_ref().expect("resolved text path");
            assert_eq!(rp.align, TextPathAlign::Center);
            assert_eq!(rp.side, TextPathSide::Inside);
            assert_eq!(rp.effect, TextPathEffect::Skew);
            assert!(rp.fit_to_path);
            assert!((rp.start_offset - 0.1).abs() < 1e-5);
            assert!((rp.baseline_offset - (-12.0)).abs() < 1e-5);
        } else {
            panic!("expected ResolvedContent::Text");
        }
    }

    #[test]
    fn shape_geometry_converts_cleanly_to_svg_path() {
        use crate::content::ShapeGeometry;

        let rect_d = ShapeGeometry::Rect.to_svg_path(200.0, 100.0, 16.0);
        assert!(rect_d.starts_with("M ") && rect_d.contains("A 16.00 16.00") && rect_d.ends_with("Z"));

        let ellipse_d = ShapeGeometry::Ellipse.to_svg_path(240.0, 240.0, 0.0);
        assert!(ellipse_d.contains("A 120.00 120.00") && ellipse_d.ends_with("Z"));

        let star_d = ShapeGeometry::Polygon {
            sides: 5,
            inner_radius: Some(0.45),
            corner_rounding: 0.0,
        }
        .to_svg_path(200.0, 200.0, 0.0);
        assert!(star_d.starts_with("M ") && star_d.ends_with("Z"));
        assert_eq!(star_d.matches(" L ").count(), 9);

        let line_d = ShapeGeometry::Line {
            from: Vec2::new(10.0, 20.0),
            to: Vec2::new(310.0, 20.0),
        }
        .to_svg_path(320.0, 40.0, 0.0);
        assert_eq!(line_d, "M 10.00 20.00 L 310.00 20.00");
    }

    #[test]
    fn evaluate_scene_expands_local_bounds_to_match_style_warp() {
        let mut node = Node::new("WarpedBox", crate::content::Content::Shape(crate::content::ShapeGeometry::Rect))
            .with_frame(crate::scene::Frame::rect(100.0, 200.0, 400.0, 100.0))
            .with_timing(0.0, Some(5.0));
        let mut mesh = WarpMesh::identity(4, 4);
        for pt in mesh.points.iter_mut().take(4) {
            pt.y -= 0.4; // dorong sisi atas ke y = -0.4
        }
        node.style.warp = Some(mesh);

        let mut scene = Scene::new("WarpBoundsTest", 1080, 1080, 30);
        scene.root.children.push(node);

        let plan = evaluate_scene_simple(&scene, 0.0);
        let item = plan.items.iter().find(|i| i.name == "WarpedBox").expect("item");
        assert!(item.local_bounds.min_y < -30.0, "expected min_y ~ -40, got {}", item.local_bounds.min_y);
        assert!((item.local_bounds.max_y - 100.0).abs() < 1.0);
        assert!((item.local_bounds.width() - 400.0).abs() < 1.0);
    }
}
