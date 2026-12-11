use std::collections::{HashMap, HashSet};

use serde_json::Value;
use uuid::Uuid;

use super::anim::{eval_animation, AnimProp, EvalTransform, MotionPresetKind};
use super::node::{
    FillRule, MediaFit, RonaBody, ShaderUniform, SpanTiming, TextAlign, TextBackground,
    TextOverflow, TransitionKind, VerticalAlign,
};
use super::style::{
    format_rgba_hex, lerp_hex_color, parse_hex_rgba, FilterEffect, MaskCombineMode, MaskKind,
    Paint, RonaStyle, StrokeSpec,
};
use super::{CanvasBackground, LayoutAlign, LayoutDirection, Rona, RonaKind, RonaTiming};

/// Latar belakang kanvas yang sudah dievaluasi untuk `RenderPlan`.
#[derive(Debug, Clone, PartialEq)]
pub enum ResolvedCanvasBackground {
    Paint(Paint),
    Image {
        asset_id: Option<Uuid>,
        src: String,
        fit: MediaFit,
        blur: f32,
        opacity: f32,
    },
    Video {
        asset_id: Option<Uuid>,
        src: String,
        fit: MediaFit,
        media_time: f64,
        blur: f32,
        opacity: f32,
    },
    BlurredSource {
        blur: f32,
        opacity: f32,
        tint: Option<String>,
    },
}

/// Hasil evaluasi masking yang sudah terhubung ke item masker-nya.
#[derive(Debug, Clone, PartialEq)]
pub struct ResolvedMask {
    pub kind: MaskKind,
    pub mode: MaskCombineMode,
    pub feather: f32,
    pub item: Box<RenderItem>,
}

/// Hasil evaluasi akhir yang siap dirender oleh backend (egui canvas, resvg, wgpu, ffmpeg).
#[derive(Debug, Clone, PartialEq)]
pub struct RenderPlan {
    pub time: f64,
    pub background: Option<ResolvedCanvasBackground>,
    pub items: Vec<RenderItem>,
    pub audio_items: Vec<AudioMixItem>,
}

/// Satu item visual hasil evaluasi pada waktu tertentu.
#[derive(Debug, Clone, PartialEq)]
pub struct RenderItem {
    pub node_id: Uuid,
    pub kind: RonaKind,
    pub name: String,
    pub local_time: f64,
    pub duration: f64,
    pub z_index: i32,
    pub world_x: f32,
    pub world_y: f32,
    pub scale_x: f32,
    pub scale_y: f32,
    pub rotation_deg: f32,
    pub skew_x: f32,
    pub skew_y: f32,
    pub anchor_x: f32,
    pub anchor_y: f32,
    pub opacity: f32,
    pub filters: Vec<FilterEffect>,
    pub transform: EvalTransform,
    pub style: RonaStyle,
    pub masks: Vec<ResolvedMask>,
    pub body: ResolvedNodeBody,
}

/// Satu item audio aktif pada waktu tertentu untuk mixer/playback.
#[derive(Debug, Clone, PartialEq)]
pub struct AudioMixItem {
    pub node_id: Uuid,
    pub name: String,
    pub asset_id: Option<Uuid>,
    pub src: String,
    pub media_time: f64,
    pub speed: f64,
    pub volume: f32,
    pub pan: f32,
    pub muted: bool,
    pub loop_media: bool,
}

/// Satu span teks hasil evaluasi (termasuk template interpolation dan karaoke timing).
#[derive(Debug, Clone, PartialEq)]
pub struct ResolvedTextSpan {
    pub text: String,
    pub fill: Paint,
    pub font_family: String,
    pub font_size: f32,
    pub font_weight: u16,
    pub italic: bool,
    pub underline: bool,
    pub strikethrough: bool,
    pub highlight: Option<Paint>,
    pub background: Option<TextBackground>,
    pub stroke: Option<StrokeSpec>,
    pub drop_shadow: Option<crate::DropShadow>,
    pub scale: f32,
    pub offset_x: f32,
    pub offset_y: f32,
    pub rotation_deg: f32,
    pub opacity: f32,
    pub active_progress: f32,
}

impl Default for ResolvedTextSpan {
    fn default() -> Self {
        Self {
            text: String::new(),
            fill: Paint::Solid("#FFFFFF".to_string()),
            font_family: "sans-serif".to_string(),
            font_size: 48.0,
            font_weight: 400,
            italic: false,
            underline: false,
            strikethrough: false,
            highlight: None,
            background: None,
            stroke: None,
            drop_shadow: None,
            scale: 1.0,
            offset_x: 0.0,
            offset_y: 0.0,
            rotation_deg: 0.0,
            opacity: 1.0,
            active_progress: 0.0,
        }
    }
}

/// Dokumen teks terpadu yang sudah dievaluasi untuk rendering.
#[derive(Debug, Clone, PartialEq)]
pub struct ResolvedTextDoc {
    pub spans: Vec<ResolvedTextSpan>,
    pub font_family: String,
    pub font_size: f32,
    pub font_weight: u16,
    pub italic: bool,
    pub fill: Paint,
    pub stroke: Option<StrokeSpec>,
    pub align: TextAlign,
    pub vertical_align: VerticalAlign,
    pub line_height: f32,
    pub letter_spacing: f32,
    pub max_width: Option<f32>,
    pub max_height: Option<f32>,
    pub overflow: TextOverflow,
    pub background: Option<TextBackground>,
    pub text_reveal: f32,
}

impl ResolvedTextDoc {
    pub fn plain_text(&self) -> String {
        self.spans.iter().map(|s| s.text.as_str()).collect()
    }
}

/// Varian body yang sudah menyelesaikan seluruh `Bindable<T>` dan animasi properti.
#[derive(Debug, Clone, PartialEq)]
pub enum ResolvedNodeBody {
    Empty,
    Rect {
        width: f32,
        height: f32,
        corner_radius: [f32; 4],
        fill: Option<Paint>,
        stroke: Option<StrokeSpec>,
    },
    Circle {
        radius: f32,
        fill: Option<Paint>,
        stroke: Option<StrokeSpec>,
    },
    Ellipse {
        rx: f32,
        ry: f32,
        fill: Option<Paint>,
        stroke: Option<StrokeSpec>,
    },
    Polygon {
        sides: u32,
        radius: f32,
        inner_radius: Option<f32>,
        corner_rounding: f32,
        fill: Option<Paint>,
        stroke: Option<StrokeSpec>,
    },
    Line {
        x1: f32,
        y1: f32,
        x2: f32,
        y2: f32,
        stroke: StrokeSpec,
    },
    Path {
        d: String,
        fill: Option<Paint>,
        stroke: Option<StrokeSpec>,
        trim_start: f32,
        trim_end: f32,
        trim_offset: f32,
        fill_rule: FillRule,
    },
    Text(ResolvedTextDoc),
    Image {
        asset_id: Option<Uuid>,
        src: String,
        width: f32,
        height: f32,
        fit: MediaFit,
        focal_point: [f32; 2],
        corner_radius: [f32; 4],
    },
    Video {
        asset_id: Option<Uuid>,
        src: String,
        width: f32,
        height: f32,
        fit: MediaFit,
        media_time: f64,
        speed: f64,
        volume: f32,
        muted: bool,
    },
    Transition {
        kind: TransitionKind,
        progress: f32,
        direction_deg: f32,
        target_a: Option<Uuid>,
        target_b: Option<Uuid>,
        custom_wgsl: Option<String>,
        uniforms: HashMap<String, f32>,
    },
    Adjustment,
    ShaderEffect {
        name: String,
        source: crate::node::ShaderSource,
        uniforms: HashMap<String, ShaderUniform>,
        mix: f32,
        requires: Vec<crate::node::ShaderRequirement>,
    },
    ComponentRef {
        target_id: Uuid,
        package_rel_path: Option<String>,
        input_overrides: HashMap<String, Value>,
    },
    Custom {
        kind: String,
        data: HashMap<String, Value>,
    },
}

/// Matriks affine 2D `[a, b, c, d, tx, ty]` (`x' = a*x + c*y + tx`, `y' = b*x + d*y + ty`).
#[derive(Debug, Clone, Copy, PartialEq)]
struct Mat2D {
    a: f64,
    b: f64,
    c: f64,
    d: f64,
    tx: f64,
    ty: f64,
}

impl Mat2D {
    fn identity() -> Self {
        Self {
            a: 1.0,
            b: 0.0,
            c: 0.0,
            d: 1.0,
            tx: 0.0,
            ty: 0.0,
        }
    }

    fn from_trs(
        x: f32,
        y: f32,
        rot_deg: f32,
        skew_x_deg: f32,
        skew_y_deg: f32,
        scale_x: f32,
        scale_y: f32,
    ) -> Self {
        let r = (rot_deg as f64).to_radians();
        let (sr, cr) = r.sin_cos();
        let kx = (skew_x_deg as f64).to_radians().tan();
        let ky = (skew_y_deg as f64).to_radians().tan();
        let sx = scale_x as f64;
        let sy = scale_y as f64;
        // R * Skew * S
        let m00 = (cr - sr * ky) * sx;
        let m10 = (sr + cr * ky) * sx;
        let m01 = (cr * kx - sr) * sy;
        let m11 = (sr * kx + cr) * sy;
        Self {
            a: m00,
            b: m10,
            c: m01,
            d: m11,
            tx: x as f64,
            ty: y as f64,
        }
    }

    fn mul(&self, rhs: &Self) -> Self {
        Self {
            a: self.a * rhs.a + self.c * rhs.b,
            b: self.b * rhs.a + self.d * rhs.b,
            c: self.a * rhs.c + self.c * rhs.d,
            d: self.b * rhs.c + self.d * rhs.d,
            tx: self.a * rhs.tx + self.c * rhs.ty + self.tx,
            ty: self.b * rhs.tx + self.d * rhs.ty + self.ty,
        }
    }

    fn is_pure_translation(&self) -> bool {
        (self.a - 1.0).abs() < 1e-9
            && self.b.abs() < 1e-9
            && self.c.abs() < 1e-9
            && (self.d - 1.0).abs() < 1e-9
    }

    fn decompose(&self) -> (f32, f32, f32, f32, f32, f32, f32) {
        // Pure Y-skew (no rotation/X-skew): preserve skew_y cleanly for exact roundtrip.
        if self.c.abs() < 1e-9 && self.b.abs() > 1e-9 && self.a.abs() > 1e-9 && self.d.abs() > 1e-9 {
            let skew_y = (self.b / self.a).atan().to_degrees() as f32;
            return (
                self.tx as f32,
                self.ty as f32,
                self.a as f32,
                self.d as f32,
                0.0_f32,
                0.0_f32,
                skew_y,
            );
        }

        let mut sx = self.a.hypot(self.b);
        if sx <= 1e-9 {
            let sy = self.c.hypot(self.d);
            return (
                self.tx as f32,
                self.ty as f32,
                0.0_f32,
                sy as f32,
                0.0_f32,
                0.0_f32,
                0.0_f32,
            );
        }

        let det = self.a * self.d - self.b * self.c;
        if det < 0.0 {
            let rot_pos = self.b.atan2(self.a);
            let rot_neg = (-self.b).atan2(-self.a);
            if rot_neg.abs() < rot_pos.abs() {
                sx = -sx;
            }
        }

        let rot_rad = (self.b / sx).atan2(self.a / sx);
        let (sr, cr) = rot_rad.sin_cos();
        let u0 = cr * self.c + sr * self.d;
        let u1 = -sr * self.c + cr * self.d;
        let sy = u1;
        let skew_x = if u1.abs() > 1e-9 {
            (u0 / u1).atan().to_degrees() as f32
        } else {
            0.0_f32
        };

        (
            self.tx as f32,
            self.ty as f32,
            sx as f32,
            sy as f32,
            rot_rad.to_degrees() as f32,
            skew_x,
            0.0_f32,
        )
    }
}

#[derive(Debug, Clone)]
struct ParentCtx {
    matrix: Mat2D,
    opacity: f32,
    z_base: i32,
    duration: Option<f64>,
    muted: bool,
    canvas_size: Option<(f32, f32)>,
    clip_left: f32,
    clip_right: f32,
    clip_top: f32,
    clip_bottom: f32,
    inherited_masks: Vec<crate::MaskSpec>,
}

/// Mengecek apakah node aktif pada `parent_local_t`, dan mengembalikan `(node_local_t, effective_duration)`.
pub fn eval_node_timing(
    timing: &RonaTiming,
    parent_duration: Option<f64>,
    parent_local_t: f64,
) -> Option<(f64, f64)> {
    if parent_local_t < timing.start {
        return None;
    }
    let local_t = parent_local_t - timing.start;
    let eff_dur = timing
        .duration
        .or_else(|| parent_duration.map(|d| (d - timing.start).max(0.0)))
        .unwrap_or(10.0);
    if let Some(d) = timing.duration {
        if d <= 0.0 || local_t >= d {
            return None;
        }
    }
    Some((local_t, eff_dur))
}

fn format_input_value(val: &Value) -> String {
    match val {
        Value::String(s) => s.clone(),
        Value::Number(n) => n.to_string(),
        Value::Bool(b) => b.to_string(),
        Value::Null => String::new(),
        Value::Array(arr) => {
            if !arr.is_empty() && arr.iter().all(|v| v.as_object().is_some_and(|o| o.contains_key("text"))) {
                let mut out = String::new();
                for item in arr {
                    if let Some(obj) = item.as_object() {
                        if let Some(t) = obj.get("text") {
                            if let Some(s) = t.as_str() {
                                out.push_str(s);
                            } else if let Some(bobj) = t.as_object() {
                                if let Some(v) = bobj.get("value") {
                                    if let Some(s) = v.as_str() {
                                        out.push_str(s);
                                    } else if let Some(fb) = v.as_object().and_then(|o| o.get("fallback")) {
                                        out.push_str(&format_input_value(fb));
                                    } else {
                                        out.push_str(&format_input_value(v));
                                    }
                                } else if let Some(fb) = bobj.get("fallback") {
                                    out.push_str(&format_input_value(fb));
                                }
                            } else {
                                out.push_str(&format_input_value(t));
                            }
                        }
                    }
                }
                return out;
            }
            val.to_string()
        }
        Value::Object(obj) if obj.get("__rona_span").and_then(Value::as_bool).unwrap_or(false) => {
            obj.get("text").map(format_input_value).unwrap_or_default()
        }
        other => other.to_string(),
    }
}

/// Menginterpolasi placeholder template `{{key}}`, `{{upper(key)}}`, `{{lower(key)}}`,
/// dan `{{title(key)}}` dari peta `inputs`. Placeholder yang tidak dikenal dibiarkan utuh.

fn apply_structured_span_obj(obj: &serde_json::Map<String, Value>, base: &crate::TextSpan) -> Option<crate::TextSpan> {
    if !obj.get("__rona_span").and_then(Value::as_bool).unwrap_or(false) {
        return None;
    }
    let mut sp = base.clone();
    let txt = obj
        .get("text")
        .map(format_input_value)
        .unwrap_or_default();
    sp.text = crate::Bindable::Static(txt);
    if obj.get("bold").and_then(Value::as_bool).unwrap_or(false)
        || obj.get("strong").and_then(Value::as_bool).unwrap_or(false)
    {
        sp.font_weight = Some(700);
    }
    if let Some(w) = obj.get("weight").or_else(|| obj.get("font_weight")).and_then(Value::as_u64) {
        sp.font_weight = Some((w as u16).clamp(100, 900));
    }
    if obj.get("italic").and_then(Value::as_bool).unwrap_or(false) {
        sp.italic = true;
    }
    if obj.get("underline").and_then(Value::as_bool).unwrap_or(false) {
        sp.underline = true;
    }
    if obj.get("strike").and_then(Value::as_bool).unwrap_or(false)
        || obj.get("strikethrough").and_then(Value::as_bool).unwrap_or(false)
    {
        sp.strikethrough = true;
    }
    if let Some(h) = obj.get("highlight") {
        if let Some(hex) = h.as_str() {
            if !hex.trim().is_empty() {
                sp.highlight = Some(hex.to_string());
            }
        } else if h.as_bool() == Some(true) {
            sp.highlight = Some("#F59E0B55".to_string());
        }
    }
    if let Some(hex) = obj.get("color").or_else(|| obj.get("fill")).and_then(Value::as_str) {
        if !hex.trim().is_empty() {
            sp.fill = Some(crate::Bindable::Static(Paint::Solid(hex.to_string())));
        }
    }
    if let Some(sz) = obj.get("size").or_else(|| obj.get("font_size")).and_then(Value::as_f64) {
        sp.font_size = Some((sz as f32).max(1.0));
    }
    if let Some(ff) = obj.get("font").or_else(|| obj.get("font_family")).and_then(Value::as_str) {
        if !ff.trim().is_empty() {
            sp.font_family = Some(ff.to_string());
        }
    }
    Some(sp)
}

fn inherit_base_span_style(cs: &mut crate::TextSpan, base: &crate::TextSpan) {
    if cs.fill.is_none() {
        cs.fill = base.fill.clone();
    }
    if cs.font_family.is_none() {
        cs.font_family = base.font_family.clone();
    }
    if cs.font_size.is_none() {
        cs.font_size = base.font_size;
    }
    if cs.font_weight.is_none() {
        cs.font_weight = base.font_weight;
    }
    if !cs.italic {
        cs.italic = base.italic;
    }
    if !cs.underline {
        cs.underline = base.underline;
    }
    if !cs.strikethrough {
        cs.strikethrough = base.strikethrough;
    }
    if cs.highlight.is_none() {
        cs.highlight = base.highlight.clone();
    }
}

fn value_to_expanded_spans(val: &Value, base: &crate::TextSpan) -> Option<Vec<crate::TextSpan>> {
    if let Some(arr) = val.as_array() {
        if !arr.is_empty() {
            let mut out = Vec::with_capacity(arr.len());
            let mut all_ok = true;
            for item in arr {
                if let Some(obj) = item.as_object() {
                    if let Some(sp) = apply_structured_span_obj(obj, base) {
                        out.push(sp);
                        continue;
                    }
                }
                if let Ok(mut cs) = serde_json::from_value::<crate::TextSpan>(item.clone()) {
                    inherit_base_span_style(&mut cs, base);
                    out.push(cs);
                } else {
                    all_ok = false;
                    break;
                }
            }
            if all_ok && !out.is_empty() {
                return Some(out);
            }
        }
    }
    if let Some(obj) = val.as_object() {
        if let Some(sp) = apply_structured_span_obj(obj, base) {
            return Some(vec![sp]);
        }
    }
    None
}

/// Mengekspansi `TextSpan` tanpa parser Markdown:
/// - Mendukung `Bindable::Input` maupun `{{key}}` bernilai `Vec<TextSpan>` (dari Rich Text WYSIWYG)
/// - Mendukung ekspresi Rona Script `{{bold(...)}}`, `{{text_color(...)}}`, `{{span(...)}}` (objek `__rona_span`)
/// - Teks biasa seperti `*`, `**`, `_`, `[color=...]` selalu dirender literal apa adanya.
pub fn expand_text_span_templates(
    sp: &crate::TextSpan,
    inputs: &HashMap<String, Value>,
) -> Vec<crate::TextSpan> {
    if let crate::Bindable::Input { key, .. } = &sp.text {
        if let Some(val) = inputs.get(key) {
            if let Some(expanded) = value_to_expanded_spans(val, sp) {
                return expanded;
            }
        }
    }
    let raw = sp.text.resolve(inputs);
    if !raw.contains("{{") {
        let mut cloned = sp.clone();
        cloned.text = crate::Bindable::Static(raw);
        return vec![cloned];
    }

    let mut out: Vec<crate::TextSpan> = Vec::new();
    let mut rest = raw.as_str();
    let mut plain_buf = String::new();

    let flush_plain = |buf: &mut String, out: &mut Vec<crate::TextSpan>, base: &crate::TextSpan| {
        if !buf.is_empty() {
            let mut c = base.clone();
            c.text = crate::Bindable::Static(std::mem::take(buf));
            out.push(c);
        }
    };

    while let Some(start) = rest.find("{{") {
        plain_buf.push_str(&rest[..start]);
        let after_open = &rest[start + 2..];
        let Some(end) = after_open.find("}}") else {
            plain_buf.push_str(&rest[start..]);
            rest = "";
            break;
        };
        let expr = after_open[..end].trim();
        let resolved_val = inputs
            .get(expr)
            .cloned()
            .or_else(|| crate::script::eval_template_expr_value(expr, inputs));

        if let Some(val) = resolved_val {
            if let Some(mut styled_spans) = value_to_expanded_spans(&val, sp) {
                flush_plain(&mut plain_buf, &mut out, sp);
                out.append(&mut styled_spans);
            } else {
                plain_buf.push_str(&format_input_value(&val));
            }
        } else {
            let single = interpolate_template(&rest[start..start + 2 + end + 2], inputs);
            plain_buf.push_str(&single);
        }
        rest = &after_open[end + 2..];
    }
    plain_buf.push_str(rest);
    flush_plain(&mut plain_buf, &mut out, sp);

    if out.is_empty() {
        let mut c = sp.clone();
        c.text = crate::Bindable::Static(String::new());
        out.push(c);
    }
    out
}

pub fn interpolate_template(text: &str, inputs: &HashMap<String, Value>) -> String {
    if !text.contains("{{") {
        return text.to_string();
    }
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(start) = rest.find("{{") {
        out.push_str(&rest[..start]);
        let after_open = &rest[start + 2..];
        let Some(end) = after_open.find("}}") else {
            out.push_str(&rest[start..]);
            return out;
        };
        let expr = after_open[..end].trim();
        let replaced = inputs
            .get(expr)
            .map(format_input_value)
            .or_else(|| crate::script::eval_template_expr(expr, inputs));

        if let Some(val) = replaced {
            out.push_str(&val);
        } else {
            out.push_str(&rest[start..start + 2 + end + 2]);
        }
        rest = &after_open[end + 2..];
    }
    out.push_str(rest);
    out
}

/// Mengevaluasi seluruh pohon `Rona` pada waktu global `time` (detik) dengan input override.
pub fn evaluate_rona(root: &Rona, time: f64, inputs: &HashMap<String, Value>) -> RenderPlan {
    evaluate_rona_with_duration(root, time, None, inputs)
}

/// Mengevaluasi pohon `Rona` secara batch untuk setiap baris data input (mis. sertifikat massal).
pub fn evaluate_batch(
    root: &Rona,
    time: f64,
    rows: &[HashMap<String, Value>],
) -> Vec<RenderPlan> {
    rows.iter()
        .map(|row| evaluate_rona(root, time, row))
        .collect()
}

/// Mengevaluasi pohon `Rona` pada waktu global `time` dengan opsi override durasi root (berguna untuk `ComponentRef`).
fn collect_rich_features_into(
    node: &Rona,
    map: &mut HashMap<String, Option<crate::style::RichTextFeatures>>,
) {
    for inp in &node.inputs {
        match &inp.kind {
            crate::style::InputKind::RichText { features } => {
                map.insert(inp.key.clone(), Some(features.clone()));
            }
            _ => {
                map.insert(inp.key.clone(), None);
            }
        }
    }
}

pub fn evaluate_rona_with_input_defs(
    root: &Rona,
    time: f64,
    inputs: &HashMap<String, Value>,
    extra_input_defs: &[crate::style::InputDef],
) -> RenderPlan {
    evaluate_rona_inner(root, time, None, inputs, extra_input_defs, None)
}

/// Mengevaluasi pohon (mis. halaman aktif Forma) dengan `InputDef` dan `script` dari root proyek.
pub fn evaluate_rona_with_context(
    root: &Rona,
    time: f64,
    inputs: &HashMap<String, Value>,
    extra_input_defs: &[crate::style::InputDef],
    extra_script: Option<&str>,
) -> RenderPlan {
    evaluate_rona_inner(root, time, None, inputs, extra_input_defs, extra_script)
}

/// Status properti transform yang sedang dikontrol langsung oleh skrip (`rona.set(...)`).
/// Dipakai oleh gizmo UI agar mengunci per-properti secara presisi (bukan mengunci seluruh node).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ScriptTransformLocks {
    pub x: bool,
    pub y: bool,
    pub width: bool,
    pub height: bool,
    pub rotation: bool,
    pub any_override: bool,
}

impl ScriptTransformLocks {
    pub fn label_summary(self) -> String {
        let mut parts = Vec::new();
        if self.x {
            parts.push("X");
        }
        if self.y {
            parts.push("Y");
        }
        if self.width {
            parts.push("Lebar");
        }
        if self.height {
            parts.push("Tinggi");
        }
        if self.rotation {
            parts.push("Rotasi");
        }
        if parts.is_empty() {
            "Dikontrol skrip".to_string()
        } else {
            format!("Dikontrol skrip: {}", parts.join(", "))
        }
    }
}

fn collect_locks_from_props(props: &std::collections::BTreeMap<String, crate::script::ScriptValue>) -> ScriptTransformLocks {
    let mut locks = ScriptTransformLocks {
        any_override: !props.is_empty(),
        ..Default::default()
    };
    let mut mark_key = |k: &str| match k {
        "x" => locks.x = true,
        "y" => locks.y = true,
        "width" | "scale_x" | "rx" => locks.width = true,
        "height" | "scale_y" | "ry" => locks.height = true,
        "scale" => {
            locks.width = true;
            locks.height = true;
        }
        "rotation" | "rotation_deg" => locks.rotation = true,
        _ => {}
    };
    for (k, v) in props {
        mark_key(k.as_str());
        if matches!(k.as_str(), "placement" | "body") {
            if let crate::script::ScriptValue::Map(nested) = v {
                for nk in nested.keys() {
                    mark_key(nk.as_str());
                }
            }
        }
    }
    locks
}

fn map_script_locks_recursive(
    node: &Rona,
    overrides: &HashMap<String, std::collections::BTreeMap<String, crate::script::ScriptValue>>,
    out: &mut HashMap<uuid::Uuid, ScriptTransformLocks>,
) {
    let id_str = node.id.to_string();
    let props_opt = overrides
        .get(&id_str)
        .or_else(|| overrides.get(&node.name));
    if let Some(props) = props_opt {
        let locks = collect_locks_from_props(props);
        if locks.any_override {
            out.insert(node.id, locks);
        }
    }
    for ch in &node.children {
        map_script_locks_recursive(ch, overrides, out);
    }
}

/// Mengevaluasi skrip proyek terhadap pohon `Rona` untuk kebutuhan UI (posisi/ukuran/rotasi gizmo + kunci per-properti).
pub fn resolve_rona_script_state(
    root: &Rona,
    time: f64,
    inputs: &HashMap<String, Value>,
    extra_input_defs: &[crate::style::InputDef],
    extra_script: Option<&str>,
) -> (Option<Rona>, HashMap<String, Value>, HashMap<uuid::Uuid, ScriptTransformLocks>) {
    let mut merged_inputs = HashMap::new();
    for inp in extra_input_defs {
        merged_inputs.insert(inp.key.clone(), inp.default_value.clone());
    }
    for inp in &root.inputs {
        merged_inputs.insert(inp.key.clone(), inp.default_value.clone());
    }
    for (k, v) in inputs {
        merged_inputs.insert(k.clone(), v.clone());
    }
    let root_duration = root.timing.duration.or_else(|| root.effective_duration());
    let script_muts = crate::script::apply_root_script(
        root,
        time,
        root_duration,
        &mut merged_inputs,
        extra_script,
    );
    let mut locks = HashMap::new();
    if !script_muts.overrides.is_empty() {
        map_script_locks_recursive(root, &script_muts.overrides, &mut locks);
    }
    let overridden_root = if script_muts.is_empty() {
        None
    } else {
        let mut cloned = root.clone();
        crate::script::apply_tree_mutations(&mut cloned, &script_muts);
        Some(cloned)
    };
    (overridden_root, merged_inputs, locks)
}

/// Mengevaluasi skrip proyek terhadap pohon `Rona` (tanpa peta kunci per-properti).
pub fn resolve_rona_script_tree(
    root: &Rona,
    time: f64,
    inputs: &HashMap<String, Value>,
    extra_input_defs: &[crate::style::InputDef],
    extra_script: Option<&str>,
) -> (Option<Rona>, HashMap<String, Value>) {
    let (tree, merged, _) = resolve_rona_script_state(root, time, inputs, extra_input_defs, extra_script);
    (tree, merged)
}

pub fn evaluate_rona_with_duration(
    root: &Rona,
    time: f64,
    duration_override: Option<f64>,
    inputs: &HashMap<String, Value>,
) -> RenderPlan {
    evaluate_rona_inner(root, time, duration_override, inputs, &[], None)
}

fn evaluate_rona_inner(
    root: &Rona,
    time: f64,
    duration_override: Option<f64>,
    inputs: &HashMap<String, Value>,
    extra_input_defs: &[crate::style::InputDef],
    extra_script: Option<&str>,
) -> RenderPlan {
    let mut merged_inputs = HashMap::new();
    for inp in extra_input_defs {
        merged_inputs.insert(inp.key.clone(), inp.default_value.clone());
    }
    for inp in &root.inputs {
        merged_inputs.insert(inp.key.clone(), inp.default_value.clone());
    }
    for (k, v) in inputs {
        merged_inputs.insert(k.clone(), v.clone());
    }

    let mut items = Vec::new();
    let mut audio_items = Vec::new();
    let mut blur_animated_nodes = HashSet::new();
    let root_duration = duration_override
        .or(root.timing.duration)
        .or_else(|| root.effective_duration());
    let script_muts = crate::script::apply_root_script(
        root,
        time,
        root_duration,
        &mut merged_inputs,
        extra_script,
    );
    let overridden_root = if script_muts.is_empty() {
        None
    } else {
        let mut cloned = root.clone();
        crate::script::apply_tree_mutations(&mut cloned, &script_muts);
        Some(cloned)
    };
    let root = overridden_root.as_ref().unwrap_or(root);

    let root_ctx = ParentCtx {
        matrix: Mat2D::identity(),
        opacity: 1.0,
        z_base: 0,
        duration: root_duration,
        muted: false,
        canvas_size: None,
        clip_left: 0.0,
        clip_right: 1.0,
        clip_top: 0.0,
        clip_bottom: 1.0,
        inherited_masks: Vec::new(),
    };

    let mut root_rich_features = HashMap::new();
    for inp in extra_input_defs {
        match &inp.kind {
            crate::style::InputKind::RichText { features } => {
                root_rich_features.insert(inp.key.clone(), Some(features.clone()));
            }
            _ => {
                root_rich_features.insert(inp.key.clone(), None);
            }
        }
    }
    collect_rich_features_into(root, &mut root_rich_features);
    eval_recursive_with_dur(
        root,
        time,
        duration_override,
        &root_ctx,
        &merged_inputs,
        &root_rich_features,
        &mut items,
        &mut audio_items,
        &mut blur_animated_nodes,
    );

    items.sort_by_key(|item| item.z_index);

    // Hubungkan `style.masks` ke `RenderItem` masker-nya, lalu sembunyikan node masker dari render utama.
    // Hanya bangun peta `by_id` apabila ada minimal satu item yang memakai mask agar tidak meng-clone
    // seluruh `RenderItem` pada setiap frame.
    let has_any_mask = items.iter().any(|it| !it.style.masks.is_empty());
    if has_any_mask {
        let by_id: HashMap<Uuid, RenderItem> = items
            .iter()
            .map(|it| (it.node_id, it.clone()))
            .collect();
        let mut used_mask_ids: HashSet<Uuid> = HashSet::new();
        let mut keep_visible_mask_ids: HashSet<Uuid> = HashSet::new();
        for item in &mut items {
            if item.style.masks.is_empty() {
                continue;
            }
            let mut resolved_list = Vec::with_capacity(item.style.masks.len());
            let mut seen_mask_ids: HashSet<Uuid> = HashSet::with_capacity(item.style.masks.len());
            for mask_spec in &item.style.masks {
                if let Some(mask_id) = mask_spec.mask_node_id {
                    if mask_id != item.node_id && seen_mask_ids.insert(mask_id) {
                        if let Some(mask_item) = by_id.get(&mask_id) {
                            let node_blur = mask_item
                                .filters
                                .iter()
                                .filter_map(|f| match f {
                                    FilterEffect::Blur { radius } => Some(radius.max(0.0)),
                                    _ => None,
                                })
                                .fold(0.0_f32, f32::max);
                            let feather = if blur_animated_nodes.contains(&mask_id) {
                                node_blur.max(0.0)
                            } else {
                                mask_spec.feather.max(0.0).max(node_blur)
                            };
                            resolved_list.push(ResolvedMask {
                                kind: mask_spec.kind,
                                mode: mask_spec.mode,
                                feather,
                                item: Box::new(mask_item.clone()),
                            });
                            if mask_spec.keep_mask_visible {
                                keep_visible_mask_ids.insert(mask_id);
                            } else {
                                used_mask_ids.insert(mask_id);
                            }
                        }
                    }
                }
            }
            item.masks = resolved_list;
        }
        for keep_id in &keep_visible_mask_ids {
            used_mask_ids.remove(keep_id);
        }
        if !used_mask_ids.is_empty() {
            items.retain(|it| !used_mask_ids.contains(&it.node_id));
        }
    }

    let background = root
        .canvas
        .as_ref()
        .and_then(|c| c.background.as_ref())
        .map(|bg| resolve_canvas_background(bg, time, &merged_inputs));

    RenderPlan {
        time,
        background,
        items,
        audio_items,
    }
}

/// Mengevaluasi pohon `Rona` sekaligus me-resolve `ComponentRef` menggunakan daftar `RonaPackage`.
///
/// Menghasilkan `RenderPlan` tunggal yang siap dirender oleh backend manapun tanpa perlu
/// evaluasi ulang `ComponentRef` di setiap kompositor.
const MAX_COMPONENT_DEPTH: usize = 32;

pub fn evaluate_rona_with_packages(
    root: &Rona,
    time: f64,
    duration_override: Option<f64>,
    inputs: &HashMap<String, Value>,
    doc_w: f32,
    doc_h: f32,
    packages: &[super::RonaPackage],
) -> RenderPlan {
    let mut visited = HashSet::new();
    evaluate_rona_with_packages_inner(
        root,
        time,
        duration_override,
        inputs,
        doc_w,
        doc_h,
        packages,
        &mut visited,
        0,
    )
}

#[allow(clippy::too_many_arguments)]
fn evaluate_rona_with_packages_inner(
    root: &Rona,
    time: f64,
    duration_override: Option<f64>,
    inputs: &HashMap<String, Value>,
    doc_w: f32,
    doc_h: f32,
    packages: &[super::RonaPackage],
    visited: &mut HashSet<Uuid>,
    depth: usize,
) -> RenderPlan {
    let mut plan = evaluate_rona_with_duration(root, time, duration_override, inputs);
    if packages.is_empty() || depth >= MAX_COMPONENT_DEPTH {
        return plan;
    }
    let mut expanded = Vec::with_capacity(plan.items.len());
    let mut extra_audio = Vec::new();
    for item in plan.items {
        if let ResolvedNodeBody::ComponentRef {
            target_id,
            ref input_overrides,
            ..
        } = item.body
        {
            if let Some(pkg) = packages.iter().find(|p| p.manifest.id == target_id) {
                if !visited.insert(target_id) {
                    continue;
                }
                let cw = pkg.manifest.canvas.width.max(1) as f32;
                let ch = pkg.manifest.canvas.height.max(1) as f32;
                let dw = doc_w.max(1.0);
                let dh = doc_h.max(1.0);
                let ratio_scale = pkg.root.placement.resolve_scale_in(cw, dw);
                let (rx_off, ry_off) = if pkg.root.placement.x.abs() < 1e-4
                    && pkg.root.placement.y.abs() < 1e-4
                {
                    pkg.root.placement.resolve_offset_in(dw, dh)
                } else {
                    (0.0, 0.0)
                };
                let sub_plan = evaluate_rona_with_packages_inner(
                    &pkg.root,
                    item.local_time,
                    Some(item.duration),
                    input_overrides,
                    cw,
                    ch,
                    packages,
                    visited,
                    depth + 1,
                );
                visited.remove(&target_id);
                let parent_mat = Mat2D::from_trs(
                    rx_off + item.world_x,
                    ry_off + item.world_y,
                    item.rotation_deg,
                    item.skew_x,
                    item.skew_y,
                    item.scale_x * ratio_scale,
                    item.scale_y * ratio_scale,
                );
                for mut sub in sub_plan.items {
                    if parent_mat.is_pure_translation() {
                        sub.world_x += parent_mat.tx as f32;
                        sub.world_y += parent_mat.ty as f32;
                    } else {
                        let sub_mat = Mat2D::from_trs(
                            sub.world_x,
                            sub.world_y,
                            sub.rotation_deg,
                            sub.skew_x,
                            sub.skew_y,
                            sub.scale_x,
                            sub.scale_y,
                        );
                        let comp_mat = parent_mat.mul(&sub_mat);
                        let (wx, wy, sx, sy, rot, kx, ky) = comp_mat.decompose();
                        sub.world_x = wx;
                        sub.world_y = wy;
                        sub.scale_x = sx;
                        sub.scale_y = sy;
                        sub.rotation_deg = rot;
                        sub.skew_x = kx;
                        sub.skew_y = ky;
                    }
                    sub.opacity = (item.opacity * sub.opacity).clamp(0.0, 1.0);
                    sub.z_index = item.z_index.saturating_add(sub.z_index);
                    sub.transform.clip_left = sub.transform.clip_left.max(item.transform.clip_left);
                    sub.transform.clip_right = sub.transform.clip_right.min(item.transform.clip_right);
                    sub.transform.clip_top = sub.transform.clip_top.max(item.transform.clip_top);
                    sub.transform.clip_bottom = sub.transform.clip_bottom.min(item.transform.clip_bottom);
                    expanded.push(sub);
                }
                extra_audio.extend(sub_plan.audio_items);
                continue;
            }
        }
        expanded.push(item);
    }
    expanded.sort_by_key(|item| item.z_index);
    plan.items = expanded;
    plan.audio_items.extend(extra_audio);
    plan
}

fn resolve_canvas_background(
    bg: &CanvasBackground,
    time: f64,
    inputs: &HashMap<String, Value>,
) -> ResolvedCanvasBackground {
    match bg {
        CanvasBackground::Paint(p) => {
            let resolved_p = match p {
                Paint::Solid(hex) => {
                    if hex.contains("{{") {
                        Paint::Solid(interpolate_template(hex, inputs))
                    } else if let Some(ov) = inputs
                        .get("background")
                        .and_then(Value::as_str)
                        .map(str::trim)
                        .filter(|s| s.starts_with('#'))
                    {
                        Paint::Solid(ov.to_string())
                    } else {
                        Paint::Solid(hex.clone())
                    }
                }
                other => other.clone(),
            };
            ResolvedCanvasBackground::Paint(resolved_p)
        }
        CanvasBackground::Image {
            asset_id,
            src,
            fit,
            blur,
            opacity,
        } => ResolvedCanvasBackground::Image {
            asset_id: *asset_id,
            src: src.resolve(inputs),
            fit: *fit,
            blur: blur.max(0.0),
            opacity: opacity.clamp(0.0, 1.0),
        },
        CanvasBackground::Video {
            asset_id,
            src,
            fit,
            in_point,
            speed,
            blur,
            opacity,
            loop_media,
        } => {
            let rel = time * (*speed);
            let wrapped = if *loop_media {
                inputs
                    .get("bg_source_duration")
                    .or_else(|| inputs.get("source_duration"))
                    .and_then(Value::as_f64)
                    .filter(|&d| d > 0.0)
                    .map_or(rel, |d| rel.rem_euclid(d))
            } else {
                rel
            };
            ResolvedCanvasBackground::Video {
                asset_id: *asset_id,
                src: src.resolve(inputs),
                fit: *fit,
                media_time: (*in_point + wrapped).max(0.0),
                blur: blur.max(0.0),
                opacity: opacity.clamp(0.0, 1.0),
            }
        }
        CanvasBackground::BlurredSource {
            blur,
            opacity,
            tint,
        } => ResolvedCanvasBackground::BlurredSource {
            blur: blur.max(0.0),
            opacity: opacity.clamp(0.0, 1.0),
            tint: tint.clone(),
        },
    }
}

fn eval_recursive(
    node: &Rona,
    parent_local_t: f64,
    parent: &ParentCtx,
    inputs: &HashMap<String, Value>,
    rich_features: &HashMap<String, Option<crate::style::RichTextFeatures>>,
    items: &mut Vec<RenderItem>,
    audio_items: &mut Vec<AudioMixItem>,
    blur_animated_nodes: &mut HashSet<Uuid>,
) {
    eval_recursive_with_dur(
        node,
        parent_local_t,
        None,
        parent,
        inputs,
        rich_features,
        items,
        audio_items,
        blur_animated_nodes,
    );
}

#[allow(clippy::too_many_arguments)]
fn eval_recursive_with_dur(
    node: &Rona,
    parent_local_t: f64,
    duration_override: Option<f64>,
    parent: &ParentCtx,
    inputs: &HashMap<String, Value>,
    rich_features: &HashMap<String, Option<crate::style::RichTextFeatures>>,
    items: &mut Vec<RenderItem>,
    audio_items: &mut Vec<AudioMixItem>,
    blur_animated_nodes: &mut HashSet<Uuid>,
) {
    // Load child input defaults when not already present in inputs.
    let owned_inputs;
    let eff_inputs = if node.inputs.iter().any(|p| !inputs.contains_key(&p.key)) {
        let mut merged = inputs.clone();
        for p in &node.inputs {
            merged
                .entry(p.key.clone())
                .or_insert_with(|| p.default_value.clone());
        }
        owned_inputs = merged;
        &owned_inputs
    } else {
        inputs
    };

    let mut timing_eff = node.timing.clone();
    let mut visible_eff = node.visible;
    if let Some(d) = duration_override {
        timing_eff.duration = Some(d);
    }
    if let Some(vis) = resolve_binding_bool(&node.bindings, eff_inputs, "visible") {
        visible_eff = vis;
    }
    let Some((local_t, eff_dur)) = eval_node_timing(&timing_eff, parent.duration, parent_local_t)
    else {
        return;
    };

    let (ratio_x, ratio_y) = if let Some((cw, ch)) = parent.canvas_size {
        node.placement.resolve_offset_in(cw, ch)
    } else {
        (0.0, 0.0)
    };

    let (base_trim_start, base_trim_end) = match &node.body {
        RonaBody::Path {
            trim_start,
            trim_end,
            ..
        } => (*trim_start, *trim_end),
        _ => (0.0, 1.0),
    };

    let mut base_tr = EvalTransform {
        x: node.placement.x + ratio_x,
        y: node.placement.y + ratio_y,
        scale_x: node.placement.scale_x,
        scale_y: node.placement.scale_y,
        rotation_deg: node.placement.rotation_deg,
        skew_x: node.placement.skew_x,
        skew_y: node.placement.skew_y,
        anchor_x: node.placement.anchor_x,
        anchor_y: node.placement.anchor_y,
        opacity: node.style.opacity.clamp(0.0, 1.0),
        color: None,
        trim_start: base_trim_start,
        trim_end: base_trim_end,
        clip_left: node.style.crop.map_or(0.0, |c| c.left.clamp(0.0, 1.0)),
        clip_right: node.style.crop.map_or(1.0, |c| (1.0 - c.right).clamp(0.0, 1.0)),
        clip_top: node.style.crop.map_or(0.0, |c| c.top.clamp(0.0, 1.0)),
        clip_bottom: node.style.crop.map_or(1.0, |c| (1.0 - c.bottom).clamp(0.0, 1.0)),
        blur: 0.0,
        letter_spacing: 0.0,
        text_reveal: 1.0,
        ..Default::default()
    };
    apply_node_bindings(&node.bindings, eff_inputs, &mut base_tr, &mut visible_eff);
    if !visible_eff {
        return;
    }

    let mut tr = eval_animation(&node.anim, local_t, eff_dur, &base_tr);
    tr.clip_left = tr.clip_left.max(parent.clip_left);
    tr.clip_right = tr.clip_right.min(parent.clip_right);
    tr.clip_top = tr.clip_top.max(parent.clip_top);
    tr.clip_bottom = tr.clip_bottom.min(parent.clip_bottom);
    let (cl, cr, ct, cb) = (tr.clip_left, tr.clip_right, tr.clip_top, tr.clip_bottom);

    // Transformasi lokal ke dunia dengan komposisi matriks affine 2D parent.
    let local_mat = Mat2D::from_trs(
        tr.x,
        tr.y,
        tr.rotation_deg,
        tr.skew_x,
        tr.skew_y,
        tr.scale_x,
        tr.scale_y,
    );
    let world_mat = parent.matrix.mul(&local_mat);
    let (world_x, world_y, world_scale_x, world_scale_y, world_rot, world_skew_x, world_skew_y) =
        if parent.matrix.is_pure_translation() {
            (
                parent.matrix.tx as f32 + tr.x,
                parent.matrix.ty as f32 + tr.y,
                tr.scale_x,
                tr.scale_y,
                tr.rotation_deg,
                tr.skew_x,
                tr.skew_y,
            )
        } else {
            world_mat.decompose()
        };
    let world_opacity = (parent.opacity * tr.opacity).clamp(0.0, 1.0);
    let z_index = parent.z_base + node.placement.z_index;
    let muted = parent.muted || node.audio.muted;

    if let RonaBody::Audio {
        asset_id,
        src,
        in_point,
        speed,
        loop_media,
    } = &node.body
    {
        let mut gain = tr.volume.unwrap_or(node.audio.volume);
        if node.audio.fade_in > 0.0 && local_t < node.audio.fade_in {
            gain *= (local_t / node.audio.fade_in).clamp(0.0, 1.0) as f32;
        }
        if node.audio.fade_out > 0.0 && eff_dur > 0.0 && local_t > (eff_dur - node.audio.fade_out) {
            gain *= ((eff_dur - local_t) / node.audio.fade_out).clamp(0.0, 1.0) as f32;
        }
        audio_items.push(AudioMixItem {
            node_id: node.id,
            name: node.name.clone(),
            asset_id: *asset_id,
            src: src.resolve(eff_inputs),
            media_time: (*in_point + local_t * (*speed)).max(0.0),
            speed: *speed,
            volume: gain,
            pan: tr.pan.unwrap_or(node.audio.pan),
            muted,
            loop_media: *loop_media,
        });
    } else {
        let mut local_rich;
        let eff_rich_body: &HashMap<String, Option<crate::style::RichTextFeatures>> = if node.inputs.is_empty() {
            rich_features
        } else {
            local_rich = rich_features.clone();
            collect_rich_features_into(node, &mut local_rich);
            &local_rich
        };
        let resolved_body = resolve_body(
            &node.body,
            &node.placement,
            &node.audio,
            &node.anim,
            &tr,
            local_t,
            eff_dur,
            muted,
            &node.bindings,
            eff_inputs,
            eff_rich_body,
        );
        let mut filters = node.style.filters.clone();
        let has_kf = |prop: &AnimProp| {
            node.anim
                .keyframes
                .iter()
                .any(|k| k.get_f32(prop).is_some())
        };
        let blur_animated = has_kf(&AnimProp::Blur)
            || node.bindings.contains_key("blur")
            || node
                .anim
                .in_presets
                .iter()
                .any(|p| p.kind == MotionPresetKind::BlurIn && p.duration > 0.0)
            || node
                .anim
                .out_presets
                .iter()
                .any(|p| p.kind == MotionPresetKind::BlurOut && p.duration > 0.0);
        if blur_animated {
            blur_animated_nodes.insert(node.id);
        }
        let brightness_animated =
            has_kf(&AnimProp::Brightness) || node.bindings.contains_key("brightness");
        let contrast_animated =
            has_kf(&AnimProp::Contrast) || node.bindings.contains_key("contrast");
        let saturation_animated =
            has_kf(&AnimProp::Saturation) || node.bindings.contains_key("saturation");

        if tr.blur > 0.0 {
            if let Some(FilterEffect::Blur { radius }) =
                filters.iter_mut().find(|f| matches!(f, FilterEffect::Blur { .. }))
            {
                *radius = tr.blur;
            } else {
                filters.push(FilterEffect::Blur { radius: tr.blur });
            }
        } else if blur_animated {
            filters.retain(|f| !matches!(f, FilterEffect::Blur { .. }));
        }

        if tr.brightness.abs() > 1e-4 {
            if let Some(FilterEffect::Brightness { delta }) = filters
                .iter_mut()
                .find(|f| matches!(f, FilterEffect::Brightness { .. }))
            {
                *delta = tr.brightness;
            } else {
                filters.push(FilterEffect::Brightness { delta: tr.brightness });
            }
        } else if brightness_animated {
            filters.retain(|f| !matches!(f, FilterEffect::Brightness { .. }));
        }

        if (tr.contrast - 1.0).abs() > 1e-4 {
            if let Some(FilterEffect::Contrast { factor }) = filters
                .iter_mut()
                .find(|f| matches!(f, FilterEffect::Contrast { .. }))
            {
                *factor = tr.contrast;
            } else {
                filters.push(FilterEffect::Contrast { factor: tr.contrast });
            }
        } else if contrast_animated {
            filters.retain(|f| !matches!(f, FilterEffect::Contrast { .. }));
        }

        if (tr.saturation - 1.0).abs() > 1e-4 {
            if let Some(FilterEffect::Saturation { factor }) = filters
                .iter_mut()
                .find(|f| matches!(f, FilterEffect::Saturation { .. }))
            {
                *factor = tr.saturation;
            } else {
                filters.push(FilterEffect::Saturation { factor: tr.saturation });
            }
        } else if saturation_animated {
            filters.retain(|f| !matches!(f, FilterEffect::Saturation { .. }));
        }

        let existing_adjust = filters.iter().find_map(|f| match f {
            FilterEffect::Adjust(a) => Some(a.clone()),
            _ => None,
        });
        let has_adjust_override = tr.exposure.is_some()
            || tr.vibrance.is_some()
            || tr.temperature.is_some()
            || tr.tint.is_some()
            || tr.highlights.is_some()
            || tr.shadows.is_some()
            || tr.whites.is_some()
            || tr.blacks.is_some()
            || tr.fade.is_some()
            || tr.clarity.is_some()
            || tr.sharpen.is_some();
        let mut eff_adjust = existing_adjust.unwrap_or_default();
        if let Some(v) = tr.exposure { eff_adjust.exposure = v; }
        if let Some(v) = tr.vibrance { eff_adjust.vibrance = v; }
        if let Some(v) = tr.temperature { eff_adjust.temperature = v; }
        if let Some(v) = tr.tint { eff_adjust.tint = v; }
        if let Some(v) = tr.highlights { eff_adjust.highlights = v; }
        if let Some(v) = tr.shadows { eff_adjust.shadows = v; }
        if let Some(v) = tr.whites { eff_adjust.whites = v; }
        if let Some(v) = tr.blacks { eff_adjust.blacks = v; }
        if let Some(v) = tr.fade { eff_adjust.fade = v; }
        if let Some(v) = tr.clarity { eff_adjust.clarity = v; }
        if let Some(v) = tr.sharpen { eff_adjust.sharpen = v; }
        if !eff_adjust.is_neutral() {
            if let Some(FilterEffect::Adjust(existing)) = filters
                .iter_mut()
                .find(|f| matches!(f, FilterEffect::Adjust(_)))
            {
                *existing = eff_adjust;
            } else {
                filters.push(FilterEffect::Adjust(eff_adjust));
            }
        } else if has_adjust_override {
            filters.retain(|f| !matches!(f, FilterEffect::Adjust(_)));
        }

        let mut resolved_style = node.style.clone();
        if let Some(r) = tr.corner_radius {
            resolved_style.corner_radius = [r.max(0.0); 4];
        }
        if !parent.inherited_masks.is_empty() {
            let mut merged_masks = parent.inherited_masks.clone();
            for m in resolved_style.masks {
                if !merged_masks.iter().any(|em| em.mask_node_id == m.mask_node_id) {
                    merged_masks.push(m);
                }
            }
            resolved_style.masks = merged_masks;
        }

        items.push(RenderItem {
            node_id: node.id,
            kind: node.kind.clone(),
            name: node.name.clone(),
            local_time: local_t,
            duration: eff_dur,
            z_index,
            world_x,
            world_y,
            scale_x: world_scale_x,
            scale_y: world_scale_y,
            rotation_deg: world_rot,
            skew_x: world_skew_x,
            skew_y: world_skew_y,
            anchor_x: tr.anchor_x,
            anchor_y: tr.anchor_y,
            opacity: world_opacity,
            filters,
            transform: tr,
            style: resolved_style,
            masks: Vec::new(),
            body: resolved_body,
        });
    }

    let child_canvas = node
        .canvas
        .as_ref()
        .map(|c| (c.width.max(1) as f32, c.height.max(1) as f32))
        .or(parent.canvas_size);
    let mut child_masks = parent.inherited_masks.clone();
    for m in &node.style.masks {
        if !child_masks.iter().any(|em| em.mask_node_id == m.mask_node_id) {
            child_masks.push(m.clone());
        }
    }
    let child_ctx = ParentCtx {
        matrix: world_mat,
        opacity: world_opacity,
        z_base: z_index,
        duration: Some(eff_dur),
        muted,
        canvas_size: child_canvas,
        clip_left: cl,
        clip_right: cr,
        clip_top: ct,
        clip_bottom: cb,
        inherited_masks: child_masks,
    };

    if let Some(ref rep) = node.repeat {
        if let Some(arr) = eff_inputs.get(&rep.input_key).and_then(Value::as_array) {
            let max_n = if rep.limit == 0 { arr.len() } else { rep.limit.min(arr.len()) };
            for (idx, item_val) in arr.iter().take(max_n).enumerate() {
                let mut item_inputs = eff_inputs.clone();
                item_inputs.insert("item_index".to_string(), Value::from((idx + 1) as u64));
                if let Some(obj) = item_val.as_object() {
                    for (k, v) in obj {
                        item_inputs.insert(format!("item.{k}"), v.clone());
                    }
                }
                let mut iter_ctx = child_ctx.clone();
                iter_ctx.matrix = child_ctx.matrix.mul(&Mat2D::from_trs(
                    rep.step_x * idx as f32,
                    rep.step_y * idx as f32,
                    0.0,
                    0.0,
                    0.0,
                    1.0,
                    1.0,
                ));
                for child in &node.children {
                    eval_recursive(
                        child,
                        local_t,
                        &iter_ctx,
                        &item_inputs,
                        rich_features,
                        items,
                        audio_items,
                        blur_animated_nodes,
                    );
                }
            }
        }
    } else if let Some(ref layout) = node.layout.as_ref().filter(|l| l.direction != LayoutDirection::None) {
        let [pad_top, pad_right, pad_bottom, pad_left] = layout.padding;
        let visible_children: Vec<&Rona> = node
            .children
            .iter()
            .filter(|c| {
                let vis = resolve_binding_bool(&c.bindings, eff_inputs, "visible")
                    .unwrap_or(c.visible);
                vis
            })
            .collect();
        let mut layout_memo: HashMap<Uuid, (f32, f32)> = HashMap::new();
        let (container_w, container_h) = node_local_layout_size_memo(node, &mut layout_memo);
        let origin_x = -container_w * 0.5;
        let origin_y = -container_h * 0.5;
        let avail_cross = match layout.direction {
            LayoutDirection::Row => (container_h - pad_top - pad_bottom).max(0.0),
            LayoutDirection::Column => (container_w - pad_left - pad_right).max(0.0),
            LayoutDirection::None => 0.0,
        };
        let mut cursor = match layout.direction {
            LayoutDirection::Row => pad_left,
            LayoutDirection::Column => pad_top,
            LayoutDirection::None => 0.0,
        };
        for child in visible_children {
            let (cw, ch) = node_layout_size_memo(child, &mut layout_memo);
            let (child_left, child_top) = match layout.direction {
                LayoutDirection::Row => {
                    let cross = match layout.align {
                        LayoutAlign::Start => pad_top,
                        LayoutAlign::Center => pad_top + (avail_cross - ch) * 0.5,
                        LayoutAlign::End => pad_top + (avail_cross - ch),
                    };
                    let pos = (cursor, cross);
                    cursor += cw + layout.gap;
                    pos
                }
                LayoutDirection::Column => {
                    let cross = match layout.align {
                        LayoutAlign::Start => pad_left,
                        LayoutAlign::Center => pad_left + (avail_cross - cw) * 0.5,
                        LayoutAlign::End => pad_left + (avail_cross - cw),
                    };
                    let pos = (cross, cursor);
                    cursor += ch + layout.gap;
                    pos
                }
                LayoutDirection::None => (0.0, 0.0),
            };
            // Align child center relative to container's centered origin (-container_w/2, -container_h/2)
            let dx = origin_x + child_left + cw * 0.5;
            let dy = origin_y + child_top + ch * 0.5;
            let mut layout_ctx = child_ctx.clone();
            layout_ctx.matrix = child_ctx.matrix.mul(&Mat2D::from_trs(dx, dy, 0.0, 0.0, 0.0, 1.0, 1.0));
            eval_recursive(child, local_t, &layout_ctx, eff_inputs, rich_features, items, audio_items, blur_animated_nodes);
        }
    } else {
        let mut local_rich_children;
        let eff_rich: &HashMap<String, Option<crate::style::RichTextFeatures>> = if node.inputs.is_empty() {
            rich_features
        } else {
            local_rich_children = rich_features.clone();
            collect_rich_features_into(node, &mut local_rich_children);
            &local_rich_children
        };
        for child in &node.children {
            eval_recursive(child, local_t, &child_ctx, eff_inputs, eff_rich, items, audio_items, blur_animated_nodes);
        }
    }
}

fn estimate_text_size(
    raw: &str,
    font_size: f32,
    letter_spacing: f32,
    line_height: f32,
    max_width: Option<f32>,
    max_height: Option<f32>,
    overflow: TextOverflow,
) -> (f32, f32) {
    let fs = font_size.max(1.0);
    let lh = if line_height > 0.0 { line_height } else { 1.2 };
    let char_w = (fs * 0.58 + letter_spacing.max(0.0)).max(1.0);
    let mut total_lines = 0usize;
    let mut max_line_w = 0.0_f32;
    let limit_w = max_width.filter(|&w| w > 0.0);
    let limit_h = max_height.filter(|&h| h > 0.0);
    let wrap_lines = match overflow {
        TextOverflow::Wrap => limit_w.is_some(),
        TextOverflow::Ellipsis | TextOverflow::ShrinkToFit => {
            limit_w.is_some() && limit_h.is_some()
        }
    };

    for line in raw.split('\n') {
        let line_w = line.chars().count() as f32 * char_w;
        if wrap_lines {
            let mw = limit_w.unwrap();
            let wrapped = ((line_w / mw).ceil() as usize).max(1);
            total_lines += wrapped;
            max_line_w = max_line_w.max(line_w.min(mw));
        } else if let (Some(mw), TextOverflow::Ellipsis) = (limit_w, overflow) {
            total_lines += 1;
            max_line_w = max_line_w.max(line_w.min(mw));
        } else {
            total_lines += 1;
            max_line_w = max_line_w.max(line_w);
        }
    }

    let (eff_fs, width) = match (limit_w, limit_h, overflow) {
        (Some(mw), None, TextOverflow::ShrinkToFit) if max_line_w > mw => {
            let scale = (mw / max_line_w).clamp(1.0 / fs, 1.0);
            (fs * scale, mw)
        }
        (Some(_mw), None, TextOverflow::ShrinkToFit) => (fs, max_line_w),
        (Some(mw), Some(mh), TextOverflow::ShrinkToFit) => {
            let raw_h = total_lines.max(1) as f32 * fs * lh;
            let scale = if raw_h > mh {
                (mh / raw_h).sqrt().clamp(1.0 / fs, 1.0)
            } else {
                1.0
            };
            (fs * scale, mw)
        }
        (None, Some(mh), TextOverflow::ShrinkToFit) => {
            let raw_h = total_lines.max(1) as f32 * fs * lh;
            let scale = if raw_h > mh {
                (mh / raw_h).clamp(1.0 / fs, 1.0)
            } else {
                1.0
            };
            (fs * scale, max_line_w * scale)
        }
        (Some(mw), _, _) => (fs, mw),
        (None, _, _) => (fs, max_line_w),
    };
    let mut height = total_lines.max(1) as f32 * eff_fs * lh;
    if let Some(mh) = limit_h {
        if matches!(overflow, TextOverflow::Ellipsis | TextOverflow::ShrinkToFit) {
            height = height.min(mh);
        }
    }
    (width, height)
}

fn node_local_explicit_size(node: &Rona) -> (f32, f32) {
    let (bw, bh) = match &node.body {
        RonaBody::Rect { width, height, .. }
        | RonaBody::Image { width, height, .. }
        | RonaBody::Video { width, height, .. } => (*width, *height),
        RonaBody::Circle { radius, .. } => (radius * 2.0, radius * 2.0),
        RonaBody::Ellipse { rx, ry, .. } => (rx * 2.0, ry * 2.0),
        RonaBody::Polygon { radius, .. } => (radius * 2.0, radius * 2.0),
        RonaBody::Line { x1, y1, x2, y2, .. } => ((x2 - x1).abs(), (y2 - y1).abs()),
        RonaBody::Text(doc) => {
            let combined = doc.text_transform.apply(&doc.plain_text());
            let max_fs = doc
                .spans
                .iter()
                .filter_map(|s| s.font_size)
                .fold(doc.font_size, f32::max);
            estimate_text_size(
                &combined,
                max_fs,
                doc.letter_spacing,
                doc.line_height,
                node.placement.width,
                node.placement.height,
                doc.overflow,
            )
        }
        _ => (0.0, 0.0),
    };
    (
        node.placement.width.unwrap_or(bw).max(0.0),
        node.placement.height.unwrap_or(bh).max(0.0),
    )
}

fn node_local_layout_size_memo(
    node: &Rona,
    memo: &mut HashMap<Uuid, (f32, f32)>,
) -> (f32, f32) {
    if let Some(&cached) = memo.get(&node.id) {
        return cached;
    }
    let (ew, eh) = node_local_explicit_size(node);
    if ew > 0.0 && eh > 0.0 {
        memo.insert(node.id, (ew, eh));
        return (ew, eh);
    }
    let result = if let Some(ref layout) = node
        .layout
        .as_ref()
        .filter(|l| l.direction != LayoutDirection::None)
    {
        let [pad_top, pad_right, pad_bottom, pad_left] = layout.padding;
            let mut count = 0usize;
        let mut sum_main = 0.0_f32;
        let mut max_cross = 0.0_f32;
        for child in &node.children {
            if !child.visible {
                continue;
            }
            let (cw, ch) = node_layout_size_memo(child, memo);
            match layout.direction {
                LayoutDirection::Row => {
                    sum_main += cw;
                    max_cross = max_cross.max(ch);
                }
                LayoutDirection::Column => {
                    sum_main += ch;
                    max_cross = max_cross.max(cw);
                }
                LayoutDirection::None => {}
            }
            count += 1;
        }
        let gaps = if count > 1 {
            layout.gap * (count - 1) as f32
        } else {
            0.0
        };
        let (content_w, content_h) = match layout.direction {
            LayoutDirection::Row => (
                pad_left + sum_main + gaps + pad_right,
                pad_top + max_cross + pad_bottom,
            ),
            LayoutDirection::Column => (
                pad_left + max_cross + pad_right,
                pad_top + sum_main + gaps + pad_bottom,
            ),
            LayoutDirection::None => (0.0, 0.0),
        };
        (
            if ew > 0.0 { ew } else { content_w },
            if eh > 0.0 { eh } else { content_h },
        )
    } else {
        (ew, eh)
    };
    memo.insert(node.id, result);
    result
}

fn node_layout_size_memo(
    node: &Rona,
    memo: &mut HashMap<Uuid, (f32, f32)>,
) -> (f32, f32) {
    let (w, h) = node_local_layout_size_memo(node, memo);
    (
        w * node.placement.scale_x.abs(),
        h * node.placement.scale_y.abs(),
    )
}

#[cfg(test)]
fn node_layout_size(node: &Rona) -> (f32, f32) {
    node_layout_size_memo(node, &mut HashMap::new())
}

fn resolve_binding_f32(
    bindings: &HashMap<String, String>,
    inputs: &HashMap<String, Value>,
    prop: &str,
) -> Option<f32> {
    let input_name = bindings.get(prop)?;
    inputs
        .get(input_name)
        .and_then(Value::as_f64)
        .map(|n| n as f32)
        .or_else(|| crate::script::eval_binding_f32(input_name, inputs))
}

fn resolve_binding_bool(
    bindings: &HashMap<String, String>,
    inputs: &HashMap<String, Value>,
    prop: &str,
) -> Option<bool> {
    let input_name = bindings.get(prop)?;
    inputs
        .get(input_name)
        .and_then(Value::as_bool)
        .or_else(|| crate::script::eval_binding_bool(input_name, inputs))
}

fn apply_node_bindings(
    bindings: &HashMap<String, String>,
    inputs: &HashMap<String, Value>,
    tr: &mut EvalTransform,
    visible: &mut bool,
) {
    if bindings.is_empty() {
        return;
    }
    if let Some(v) = resolve_binding_bool(bindings, inputs, "visible") {
        *visible = v;
    }
    if let Some(v) = resolve_binding_f32(bindings, inputs, "x") {
        tr.x = v;
    }
    if let Some(v) = resolve_binding_f32(bindings, inputs, "y") {
        tr.y = v;
    }
    if let Some(v) = resolve_binding_f32(bindings, inputs, "scale_x") {
        tr.scale_x = v;
    }
    if let Some(v) = resolve_binding_f32(bindings, inputs, "scale_y") {
        tr.scale_y = v;
    }
    if let Some(v) = resolve_binding_f32(bindings, inputs, "rotation_deg") {
        tr.rotation_deg = v;
    }
    if let Some(v) = resolve_binding_f32(bindings, inputs, "skew_x") {
        tr.skew_x = v;
    }
    if let Some(v) = resolve_binding_f32(bindings, inputs, "skew_y") {
        tr.skew_y = v;
    }
    if let Some(v) = resolve_binding_f32(bindings, inputs, "anchor_x") {
        tr.anchor_x = v;
    }
    if let Some(v) = resolve_binding_f32(bindings, inputs, "anchor_y") {
        tr.anchor_y = v;
    }
    if let Some(v) = resolve_binding_f32(bindings, inputs, "opacity") {
        tr.opacity = v.clamp(0.0, 1.0);
    }
    if let Some(v) = resolve_binding_f32(bindings, inputs, "trim_start") {
        tr.trim_start = v.clamp(0.0, 1.0);
    }
    if let Some(v) = resolve_binding_f32(bindings, inputs, "trim_end") {
        tr.trim_end = v.clamp(0.0, 1.0);
    }
    if let Some(v) = resolve_binding_f32(bindings, inputs, "clip_left") {
        tr.clip_left = v.clamp(0.0, 1.0);
    }
    if let Some(v) = resolve_binding_f32(bindings, inputs, "clip_right") {
        tr.clip_right = v.clamp(0.0, 1.0);
    }
    if let Some(v) = resolve_binding_f32(bindings, inputs, "clip_top") {
        tr.clip_top = v.clamp(0.0, 1.0);
    }
    if let Some(v) = resolve_binding_f32(bindings, inputs, "clip_bottom") {
        tr.clip_bottom = v.clamp(0.0, 1.0);
    }
    if let Some(v) = resolve_binding_f32(bindings, inputs, "blur") {
        tr.blur = v.max(0.0);
    }
    if let Some(v) = resolve_binding_f32(bindings, inputs, "letter_spacing") {
        tr.letter_spacing = v;
    }
    if let Some(v) = resolve_binding_f32(bindings, inputs, "font_size") {
        tr.font_size = Some(v);
    }
    if let Some(v) = resolve_binding_f32(bindings, inputs, "stroke_width") {
        tr.stroke_width = Some(v);
    }
    if let Some(v) = resolve_binding_f32(bindings, inputs, "corner_radius") {
        tr.corner_radius = Some(v);
    }
    if let Some(v) = resolve_binding_f32(bindings, inputs, "volume") {
        tr.volume = Some(v);
    }
    if let Some(v) = resolve_binding_f32(bindings, inputs, "pan") {
        tr.pan = Some(v);
    }
    if let Some(v) = resolve_binding_f32(bindings, inputs, "brightness") {
        tr.brightness = v;
    }
    if let Some(v) = resolve_binding_f32(bindings, inputs, "contrast") {
        tr.contrast = v;
    }
    if let Some(v) = resolve_binding_f32(bindings, inputs, "saturation") {
        tr.saturation = v;
    }
    if let Some(v) = resolve_binding_f32(bindings, inputs, "exposure") {
        tr.exposure = Some(v);
    }
    if let Some(v) = resolve_binding_f32(bindings, inputs, "vibrance") {
        tr.vibrance = Some(v);
    }
    if let Some(v) = resolve_binding_f32(bindings, inputs, "temperature") {
        tr.temperature = Some(v);
    }
    if let Some(v) = resolve_binding_f32(bindings, inputs, "tint") {
        tr.tint = Some(v);
    }
    if let Some(v) = resolve_binding_f32(bindings, inputs, "highlights") {
        tr.highlights = Some(v);
    }
    if let Some(v) = resolve_binding_f32(bindings, inputs, "shadows") {
        tr.shadows = Some(v);
    }
    if let Some(v) = resolve_binding_f32(bindings, inputs, "whites") {
        tr.whites = Some(v);
    }
    if let Some(v) = resolve_binding_f32(bindings, inputs, "blacks") {
        tr.blacks = Some(v);
    }
    if let Some(v) = resolve_binding_f32(bindings, inputs, "fade") {
        tr.fade = Some(v);
    }
    if let Some(v) = resolve_binding_f32(bindings, inputs, "clarity") {
        tr.clarity = Some(v);
    }
    if let Some(v) = resolve_binding_f32(bindings, inputs, "sharpen") {
        tr.sharpen = Some(v);
    }
    if let Some(input_name) = bindings.get("color") {
        if let Some(hex) = inputs.get(input_name).and_then(Value::as_str) {
            tr.color = Some(hex.to_string());
        }
    }
}

fn override_paint_color(paint: Paint, anim_color: Option<&str>) -> Paint {
    match (paint, anim_color) {
        (Paint::Solid(_), Some(hex)) => Paint::Solid(hex.to_string()),
        (other, _) => other,
    }
}

fn apply_stroke_anim(stroke: Option<&StrokeSpec>, stroke_width: Option<f32>) -> Option<StrokeSpec> {
    let mut s = stroke?.clone();
    if let Some(w) = stroke_width {
        s.width = w.max(0.0);
    }
    Some(s)
}

fn compute_span_active_progress(
    timing: Option<SpanTiming>,
    local_t: f64,
    transition_sec: Option<f32>,
    easing: Option<&crate::EasingKind>,
) -> f32 {
    let Some(SpanTiming { start_sec, end_sec }) = timing else {
        return 0.0;
    };
    if end_sec <= start_sec || local_t < start_sec || local_t > end_sec {
        return 0.0;
    }
    let dur = end_sec - start_sec;
    let req_ramp = transition_sec.unwrap_or(0.08).max(0.0) as f64;
    let ramp = req_ramp.min(dur * 0.5);
    if ramp <= 1e-6 {
        return 1.0;
    }
    let eval_curve = |x: f64| -> f32 {
        let t = x.clamp(0.0, 1.0) as f32;
        match easing {
            Some(ek) => crate::anim::apply_easing(ek, t),
            None => t * t * (3.0 - 2.0 * t),
        }
    };
    if local_t < start_sec + ramp {
        eval_curve((local_t - start_sec) / ramp)
    } else if local_t > end_sec - ramp {
        eval_curve((end_sec - local_t) / ramp)
    } else {
        1.0
    }
}

fn blend_paint(base: &Paint, active: &Paint, t: f32) -> Paint {
    let t = t.clamp(0.0, 1.0);
    if t <= 0.0 {
        return base.clone();
    }
    if t >= 1.0 {
        return active.clone();
    }
    match (base, active) {
        (Paint::Solid(a), Paint::Solid(b)) => Paint::Solid(lerp_hex_color(a, b, t)),
        _ => {
            if t >= 0.5 {
                active.clone()
            } else {
                base.clone()
            }
        }
    }
}

fn fade_paint_alpha(paint: &Paint, alpha_scale: f32) -> Paint {
    let s = alpha_scale.clamp(0.0, 1.0);
    if s >= 1.0 {
        return paint.clone();
    }
    match paint {
        Paint::Solid(hex) => {
            if let Some([r, g, b, a]) = parse_hex_rgba(hex) {
                let new_a = ((a as f32) * s).round().clamp(0.0, 255.0) as u8;
                Paint::Solid(format_rgba_hex([r, g, b, new_a]))
            } else {
                paint.clone()
            }
        }
        other => other.clone(),
    }
}

fn resolve_body(
    body: &RonaBody,
    placement: &crate::RonaPlacement,
    audio: &crate::RonaAudio,
    anim: &crate::anim::RonaAnimation,
    tr: &EvalTransform,
    local_t: f64,
    eff_dur: f64,
    parent_muted: bool,
    bindings: &HashMap<String, String>,
    inputs: &HashMap<String, Value>,
    rich_features: &HashMap<String, Option<crate::style::RichTextFeatures>>,
) -> ResolvedNodeBody {
    match body {
        RonaBody::Empty | RonaBody::Audio { .. } => ResolvedNodeBody::Empty,
        RonaBody::Rect {
            width,
            height,
            corner_radius,
            fill,
            stroke,
        } => ResolvedNodeBody::Rect {
            width: resolve_binding_f32(bindings, inputs, "width").unwrap_or(*width),
            height: resolve_binding_f32(bindings, inputs, "height").unwrap_or(*height),
            corner_radius: tr
                .corner_radius
                .map(|r| [r.max(0.0); 4])
                .unwrap_or(*corner_radius),
            fill: fill
                .as_ref()
                .map(|p| override_paint_color(p.resolve_paint(inputs), tr.color.as_deref())),
            stroke: apply_stroke_anim(stroke.as_ref(), tr.stroke_width),
        },
        RonaBody::Circle {
            radius,
            fill,
            stroke,
        } => ResolvedNodeBody::Circle {
            radius: resolve_binding_f32(bindings, inputs, "radius").unwrap_or(*radius),
            fill: fill
                .as_ref()
                .map(|p| override_paint_color(p.resolve_paint(inputs), tr.color.as_deref())),
            stroke: apply_stroke_anim(stroke.as_ref(), tr.stroke_width),
        },
        RonaBody::Ellipse {
            rx,
            ry,
            fill,
            stroke,
        } => ResolvedNodeBody::Ellipse {
            rx: resolve_binding_f32(bindings, inputs, "rx").unwrap_or(*rx),
            ry: resolve_binding_f32(bindings, inputs, "ry").unwrap_or(*ry),
            fill: fill
                .as_ref()
                .map(|p| override_paint_color(p.resolve_paint(inputs), tr.color.as_deref())),
            stroke: apply_stroke_anim(stroke.as_ref(), tr.stroke_width),
        },
        RonaBody::Polygon {
            sides,
            radius,
            inner_radius,
            corner_rounding,
            fill,
            stroke,
        } => ResolvedNodeBody::Polygon {
            sides: *sides,
            radius: resolve_binding_f32(bindings, inputs, "radius").unwrap_or(*radius),
            inner_radius: *inner_radius,
            corner_rounding: *corner_rounding,
            fill: fill
                .as_ref()
                .map(|p| override_paint_color(p.resolve_paint(inputs), tr.color.as_deref())),
            stroke: apply_stroke_anim(stroke.as_ref(), tr.stroke_width),
        },
        RonaBody::Line {
            x1,
            y1,
            x2,
            y2,
            stroke,
        } => ResolvedNodeBody::Line {
            x1: *x1,
            y1: *y1,
            x2: *x2,
            y2: *y2,
            stroke: apply_stroke_anim(Some(stroke), tr.stroke_width).unwrap_or_else(|| stroke.clone()),
        },
        RonaBody::Path {
            d,
            fill,
            stroke,
            trim_offset,
            fill_rule,
            ..
        } => ResolvedNodeBody::Path {
            d: d.resolve(inputs),
            fill: fill
                .as_ref()
                .map(|p| override_paint_color(p.resolve_paint(inputs), tr.color.as_deref())),
            stroke: apply_stroke_anim(stroke.as_ref(), tr.stroke_width),
            trim_start: tr.trim_start.clamp(0.0, 1.0),
            trim_end: tr.trim_end.clamp(0.0, 1.0),
            trim_offset: *trim_offset,
            fill_rule: *fill_rule,
        },
        RonaBody::Text(doc) => {
            let doc_fill = override_paint_color(doc.fill.clone(), tr.color.as_deref());
            let doc_font_size = tr.font_size.unwrap_or(doc.font_size).max(1.0);
            let doc_letter_spacing = doc.letter_spacing + tr.letter_spacing;
            let doc_line_height = resolve_binding_f32(bindings, inputs, "line_height")
                .unwrap_or(doc.line_height);
            let doc_stroke = apply_stroke_anim(doc.stroke.as_ref(), tr.stroke_width);

            let _ = rich_features;
            let expanded_spans: Vec<crate::TextSpan> = doc
                .spans
                .iter()
                .flat_map(|sp| expand_text_span_templates(sp, inputs))
                .collect();

            let mut span_texts: Vec<String> = expanded_spans
                .iter()
                .map(|sp| {
                    let raw_text = sp.text.resolve(inputs);
                    interpolate_template(&raw_text, inputs)
                })
                .collect();
            doc.text_transform.apply_spans(&mut span_texts);

            let resolved_spans = expanded_spans
                .iter()
                .zip(span_texts.into_iter())
                .map(|(sp, text)| {
                    let active_progress = compute_span_active_progress(
                        sp.timing,
                        local_t,
                        sp.active_style.as_ref().and_then(|a| a.transition_sec),
                        sp.active_style.as_ref().and_then(|a| a.easing.as_ref()),
                    );
                    let clamped_p = active_progress.clamp(0.0, 1.0);

                    let base_fill = sp
                        .fill
                        .as_ref()
                        .map(|f| override_paint_color(f.resolve_paint(inputs), tr.color.as_deref()))
                        .unwrap_or_else(|| doc_fill.clone());
                    let base_highlight = sp.highlight.as_ref().map(|h| Paint::Solid(h.clone()));
                    let base_weight = sp.font_weight.unwrap_or(doc.font_weight);
                    let base_italic = sp.italic || doc.italic;

                    let mut fill = base_fill.clone();
                    let mut highlight = base_highlight.clone();
                    let mut active_bg: Option<TextBackground> = None;
                    let mut scale = 1.0_f32;
                    let mut offset_x = 0.0_f32;
                    let mut offset_y = 0.0_f32;
                    let mut rotation_deg = 0.0_f32;
                    let mut opacity = 1.0_f32;
                    let mut font_weight = base_weight;
                    let mut italic = base_italic;
                    let mut underline = sp.underline;
                    let mut strikethrough = sp.strikethrough;
                    let mut active_stroke: Option<StrokeSpec> = None;
                    let mut active_shadow: Option<crate::DropShadow> = None;

                    if active_progress.abs() > 1e-4 {
                        if let Some(ref act) = sp.active_style {
                            if let Some(af) = &act.fill {
                                fill = blend_paint(&base_fill, af, clamped_p);
                            }
                            if let Some(abg) = &act.background {
                                let mut bg_res = abg.clone();
                                bg_res.paint = fade_paint_alpha(&abg.paint, clamped_p);
                                active_bg = Some(bg_res);
                            } else if let Some(ah) = &act.highlight {
                                highlight = match &base_highlight {
                                    Some(bh) => Some(blend_paint(bh, ah, clamped_p)),
                                    None => Some(fade_paint_alpha(ah, clamped_p)),
                                };
                            }
                            scale = (1.0 + (act.scale.unwrap_or(1.0) - 1.0) * active_progress).max(0.1);
                            offset_x = act.offset_x.unwrap_or(0.0) * active_progress;
                            offset_y = act.offset_y.unwrap_or(0.0) * active_progress;
                            rotation_deg = act.rotation_deg.unwrap_or(0.0) * active_progress;
                            if let Some(ao) = act.opacity {
                                opacity = (1.0 + (ao - 1.0) * clamped_p).clamp(0.0, 1.0);
                            }
                            if clamped_p >= 0.5 {
                                if let Some(fw) = act.font_weight {
                                    font_weight = fw;
                                }
                                if let Some(it) = act.italic {
                                    italic = it;
                                }
                                if let Some(ul) = act.underline {
                                    underline = ul;
                                }
                                if let Some(st) = act.strikethrough {
                                    strikethrough = st;
                                }
                                active_stroke = act.stroke.clone();
                            }
                            if let Some(ash) = &act.drop_shadow {
                                let mut sh_res = ash.clone();
                                if let Some([sr, sg, sb, sa]) = crate::parse_hex_rgba(&ash.color) {
                                    let na = ((sa as f32) * clamped_p).round().clamp(0.0, 255.0) as u8;
                                    sh_res.color = format!("#{sr:02X}{sg:02X}{sb:02X}{na:02X}");
                                }
                                active_shadow = Some(sh_res);
                            }
                        }
                    }

                    ResolvedTextSpan {
                        text,
                        fill,
                        font_family: sp
                            .font_family
                            .clone()
                            .unwrap_or_else(|| doc.font_family.clone()),
                        font_size: sp.font_size.unwrap_or(doc_font_size).max(1.0),
                        font_weight,
                        italic,
                        underline,
                        strikethrough,
                        highlight,
                        background: active_bg,
                        stroke: apply_stroke_anim(
                            active_stroke
                                .as_ref()
                                .or(sp.stroke.as_ref())
                                .or(doc.stroke.as_ref()),
                            tr.stroke_width,
                        ),
                        drop_shadow: active_shadow,
                        scale,
                        offset_x,
                        offset_y,
                        rotation_deg,
                        opacity,
                        active_progress,
                    }
                })
                .collect();

            ResolvedNodeBody::Text(ResolvedTextDoc {
                spans: resolved_spans,
                font_family: doc.font_family.clone(),
                font_size: doc_font_size,
                font_weight: doc.font_weight,
                italic: doc.italic,
                fill: doc_fill,
                stroke: doc_stroke,
                align: doc.align,
                vertical_align: doc.vertical_align,
                line_height: doc_line_height,
                letter_spacing: doc_letter_spacing,
                max_width: placement.width,
                max_height: placement.height,
                overflow: doc.overflow,
                background: doc.background.clone(),
                text_reveal: tr.text_reveal.clamp(0.0, 1.0),
            })
        }
        RonaBody::Image {
            asset_id,
            src,
            width,
            height,
            fit,
            focal_point,
            corner_radius,
        } => {
            let resolved_src = src.resolve(inputs);
            let resolved_asset_id = Uuid::parse_str(resolved_src.trim()).ok().or(*asset_id);
            ResolvedNodeBody::Image {
                asset_id: resolved_asset_id,
                src: resolved_src,
                width: resolve_binding_f32(bindings, inputs, "width").unwrap_or(*width),
                height: resolve_binding_f32(bindings, inputs, "height").unwrap_or(*height),
                fit: *fit,
                focal_point: *focal_point,
                corner_radius: tr
                    .corner_radius
                    .map(|r| [r.max(0.0); 4])
                    .unwrap_or(*corner_radius),
            }
        }
        RonaBody::Video {
            asset_id,
            src,
            width,
            height,
            fit,
            in_point,
            speed,
            reversed,
            loop_media,
            freeze_frame,
        } => {
            let src_dur = resolve_binding_f32(bindings, inputs, "source_duration")
                .map(|d| d as f64)
                .or_else(|| inputs.get("source_duration").and_then(Value::as_f64))
                .filter(|&d| d > 0.0);
            let inst_speed = crate::anim::eval_speed_at(anim, local_t, *speed);
            let media_time = if let Some(ff) = freeze_frame {
                (*ff).max(0.0)
            } else if *reversed {
                let rel = crate::anim::integrate_speed_curve(
                    anim,
                    (eff_dur - local_t).max(0.0),
                    *speed,
                );
                let wrapped = if *loop_media {
                    src_dur.map_or(rel, |d| rel.rem_euclid(d))
                } else {
                    rel
                };
                (*in_point + wrapped).max(0.0)
            } else {
                let rel = crate::anim::integrate_speed_curve(anim, local_t, *speed);
                let wrapped = if *loop_media {
                    src_dur.map_or(rel, |d| rel.rem_euclid(d))
                } else {
                    rel
                };
                (*in_point + wrapped).max(0.0)
            };
            let resolved_src = src.resolve(inputs);
            let resolved_asset_id = Uuid::parse_str(resolved_src.trim()).ok().or(*asset_id);
            ResolvedNodeBody::Video {
                asset_id: resolved_asset_id,
                src: resolved_src,
                width: resolve_binding_f32(bindings, inputs, "width").unwrap_or(*width),
                height: resolve_binding_f32(bindings, inputs, "height").unwrap_or(*height),
                fit: *fit,
                media_time,
                speed: inst_speed,
                volume: tr.volume.unwrap_or(audio.volume),
                muted: parent_muted || audio.muted,
            }
        }
        RonaBody::Transition {
            kind,
            duration,
            direction_deg,
            easing,
            target_a,
            target_b,
            custom_wgsl,
            uniforms,
        } => {
            let span = (*duration).max(1e-6);
            let raw = (local_t / span).clamp(0.0, 1.0) as f32;
            let progress = super::anim::apply_easing(easing, raw);
            let mut merged_uniforms = uniforms.clone();
            for (k, v) in &tr.scalars {
                merged_uniforms.insert(k.clone(), *v);
            }
            ResolvedNodeBody::Transition {
                kind: *kind,
                progress,
                direction_deg: *direction_deg,
                target_a: *target_a,
                target_b: *target_b,
                custom_wgsl: custom_wgsl.clone(),
                uniforms: merged_uniforms,
            }
        }
        RonaBody::Adjustment => ResolvedNodeBody::Adjustment,
        RonaBody::ShaderEffect {
            name,
            source,
            uniforms,
            mix,
            requires,
        } => {
            let mut merged_uniforms = uniforms.clone();
            for (k, v) in &tr.scalars {
                merged_uniforms.insert(k.clone(), ShaderUniform::Float(*v));
            }
            for (k, c) in &tr.colors {
                merged_uniforms.insert(k.clone(), ShaderUniform::Color(c.clone()));
            }
            let eff_mix = tr
                .scalars
                .get("mix")
                .copied()
                .or_else(|| resolve_binding_f32(bindings, inputs, "mix"))
                .unwrap_or(*mix)
                .clamp(0.0, 1.0);
            ResolvedNodeBody::ShaderEffect {
                name: name.clone(),
                source: source.clone(),
                uniforms: merged_uniforms,
                mix: eff_mix,
                requires: requires.clone(),
            }
        }
        RonaBody::ComponentRef {
            target_id,
            package_rel_path,
            input_overrides,
        } => {
            let mut merged_overrides = inputs.clone();
            for (k, v) in input_overrides {
                merged_overrides.insert(k.clone(), v.clone());
            }
            if let Some(ref hex) = tr.color {
                merged_overrides.insert("color".to_string(), Value::String(hex.clone()));
            }
            ResolvedNodeBody::ComponentRef {
                target_id: *target_id,
                package_rel_path: package_rel_path.clone(),
                input_overrides: merged_overrides,
            }
        }
        RonaBody::Custom { kind, data } => {
            let mut resolved_data = data.clone();
            for (prop, input_name) in bindings {
                if let Some(val) = inputs.get(input_name) {
                    resolved_data.insert(prop.clone(), val.clone());
                }
            }
            for (k, v) in &tr.scalars {
                resolved_data.insert(k.clone(), serde_json::json!(v));
            }
            for (k, c) in &tr.colors {
                resolved_data.insert(k.clone(), Value::String(c.clone()));
            }
            ResolvedNodeBody::Custom {
                kind: kind.clone(),
                data: resolved_data,
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        apply_easing, eval_keyframes, lerp_hex_color, load_rona, resolve_loop_time, save_rona,
        Bindable, EasingKind, InputDef, InputKind, Keyframe, LoopMode, MotionPreset,
        MotionPresetKind, RonaAnimation, RonaPackage, RonaPlacement, RonaTarget, SpanActiveStyle,
        SpanTiming, TextDoc, TextSpan,
    };

    #[test]
    fn easing_and_color_lerp_work() {
        assert!((apply_easing(&EasingKind::Linear, 0.5) - 0.5).abs() < 1e-5);
        assert_eq!(apply_easing(&EasingKind::Hold, 0.99), 0.0);
        assert_eq!(apply_easing(&EasingKind::Hold, 1.0), 1.0);
        let bez = apply_easing(&EasingKind::CubicBezier([0.42, 0.0, 0.58, 1.0]), 0.5);
        assert!((bez - 0.5).abs() < 0.05);
        let spring = apply_easing(
            &EasingKind::SpringPhysics {
                stiffness: 200.0,
                damping: 12.0,
                mass: 1.0,
            },
            1.0,
        );
        assert_eq!(spring, 1.0);
        assert_eq!(lerp_hex_color("#000000", "#FFFFFF", 0.5), "#808080");
    }

    #[test]
    fn pingpong_and_from_end_keyframes_work() {
        assert!((resolve_loop_time(3.0, 2.0, LoopMode::PingPong) - 1.0).abs() < 1e-6);

        let k0 = Keyframe::at(0.0)
            .with_f32(crate::AnimProp::X, 0.0)
            .with_f32(crate::AnimProp::Opacity, 0.0);

        let k_end = Keyframe::at(0.5)
            .with_from_end(true)
            .with_f32(crate::AnimProp::X, 100.0)
            .with_f32(crate::AnimProp::Opacity, 1.0);

        let tr = eval_keyframes(&[k0, k_end], 1.5, 2.0, &EvalTransform::default());
        assert!((tr.x - 100.0).abs() < 1e-4);
        assert!((tr.opacity - 1.0).abs() < 1e-4);
    }

    #[test]
    fn evaluate_rona_tree_and_rona_roundtrip() {
        let text_node = Rona::new(
            RonaKind::Text,
            "Judul Utama",
            RonaBody::Text(TextDoc {
                spans: vec![TextSpan::plain("{{upper(title)}}")],
                font_family: "Inter".into(),
                font_size: 72.0,
                font_weight: 700,
                italic: false,
                fill: Paint::Solid("#FFFFFF".into()),
                stroke: None,
                align: TextAlign::Center,
                vertical_align: VerticalAlign::Middle,
                line_height: 1.2,
                letter_spacing: 2.0,
                overflow: TextOverflow::Wrap,
                text_transform: crate::TextTransform::None,
                background: None,
            }),
        )
        .with_placement(RonaPlacement {
            x: 20.0,
            y: 30.0,
            ..Default::default()
        })
        .with_anim(RonaAnimation::new().with_in_preset(MotionPreset {
            kind: MotionPresetKind::Typewriter,
            duration: 1.0,
            easing: EasingKind::Linear,
            ..Default::default()
        }));

        let mut audio_node = Rona::new(
            RonaKind::Audio,
            "BGM",
            RonaBody::Audio {
                asset_id: None,
                src: Bindable::Static("bgm.mp3".into()),
                in_point: 2.0,
                speed: 1.0,
                loop_media: true,
            },
        );
        audio_node.audio.volume = 0.8;
        audio_node.audio.fade_in = 1.0;

        let mut root = Rona::new(RonaKind::Template, "Template Teks", RonaBody::Empty)
            .with_timing(RonaTiming {
                start: 0.0,
                duration: Some(4.0),
                ..Default::default()
            })
            .with_placement(RonaPlacement {
                x: 100.0,
                y: 200.0,
                ..Default::default()
            })
            .with_child(text_node)
            .with_child(audio_node);

        root.inputs.push(InputDef {
            key: "title".into(),
            label: "Judul".into(),
            kind: InputKind::Text,
            default_value: Value::String("Halo".into()),
            group: None,
            description: None,
        });

        let mut overrides = HashMap::new();
        overrides.insert("title".into(), Value::String("rona".into()));

        let plan = evaluate_rona(&root, 0.5, &overrides);
        assert_eq!(plan.items.len(), 2);
        assert_eq!(plan.audio_items.len(), 1);
        assert!((plan.audio_items[0].volume - 0.4).abs() < 1e-4);

        let text_item = &plan.items[1];
        assert!((text_item.world_x - 120.0).abs() < 1e-4);
        assert!((text_item.world_y - 230.0).abs() < 1e-4);
        match &text_item.body {
            ResolvedNodeBody::Text(doc) => {
                assert_eq!(doc.plain_text(), "RONA");
                assert!((doc.text_reveal - 0.5).abs() < 1e-4);
            }
            other => panic!("unexpected body: {other:?}"),
        }

        let mut pkg = RonaPackage::new(root);
        pkg.manifest.targets = vec![RonaTarget::Reel];
        pkg.assets
            .insert("bgm.mp3".into(), b"fake-mp3-data".to_vec());
        let tmp_path = std::env::temp_dir().join(format!("rona_test_{}.rona", Uuid::new_v4()));
        save_rona(&tmp_path, &pkg).expect("save_rona should succeed");
        let loaded = load_rona(&tmp_path).expect("load_rona should succeed");
        let _ = std::fs::remove_file(&tmp_path);

        assert_eq!(loaded.root.name, "Template Teks");
        assert_eq!(loaded.root.node_count(), 3);
        assert!(loaded.manifest.supports_target(RonaTarget::Reel));
        assert!(!loaded.manifest.supports_target(RonaTarget::Forma));
        assert_eq!(
            loaded.assets.get("bgm.mp3").map(Vec::as_slice),
            Some(b"fake-mp3-data".as_slice())
        );
    }

    #[test]
    fn parent_clip_color_solo_and_component_overrides_work() {
        use crate::{AnimProp, FillRule};

        let path_child = Rona::new(
            RonaKind::Element,
            "Path",
            RonaBody::Path {
                d: Bindable::Static("M0 0 L10 10".into()),
                fill: Some(Bindable::input("color", Paint::Solid("#ffffff".into()))),
                stroke: Some(StrokeSpec::default()),
                trim_start: 0.0,
                trim_end: 1.0,
                trim_offset: 0.0,
                fill_rule: FillRule::NonZero,
            },
        )
        .with_anim(RonaAnimation {
            keyframes: vec![Keyframe::at(0.0).with_color(AnimProp::Color, "#ff0055")],
            ..Default::default()
        });
        let parent_layer = Rona::new(RonaKind::Layer, "Reveal", RonaBody::Empty)
            .with_anim(RonaAnimation {
                keyframes: vec![
                    Keyframe::at(0.0)
                        .with_f32(AnimProp::ClipLeft, 0.25)
                        .with_f32(AnimProp::ClipRight, 0.75)
                        .with_f32(AnimProp::StrokeWidth, 6.0),
                ],
                ..Default::default()
            })
            .with_child(path_child);

        let muted_sibling = Rona::new(
            RonaKind::Layer,
            "NonSolo",
            RonaBody::Rect {
                width: 10.0,
                height: 10.0,
                corner_radius: [0.0; 4],
                fill: None,
                stroke: None,
            },
        );

        let solo_layer = Rona::new(
            RonaKind::Layer,
            "Solo",
            RonaBody::ComponentRef {
                target_id: Uuid::new_v4(),
                package_rel_path: None,
                input_overrides: HashMap::new(),
            },
        )
        .with_timing(RonaTiming {
            duration: Some(20.0),
            ..Default::default()
        })
        .with_anim(RonaAnimation {
            keyframes: vec![Keyframe::at(0.0).with_color(AnimProp::Color, "#00ff88")],
            ..Default::default()
        });

        let parent_solo = parent_layer;

        let rich = Rona::new(
            RonaKind::Text,
            "Rich",
            RonaBody::Text(TextDoc {
                spans: vec![TextSpan {
                    text: Bindable::input("label", "Default".into()),
                    fill: Some(Bindable::input("accent", Paint::Solid("#111111".into()))),
                    ..Default::default()
                }],
                font_family: "Inter".into(),
                font_size: 24.0,
                ..Default::default()
            }),
        )
        .with_timing(RonaTiming {
            ..Default::default()
        })
        .with_anim(RonaAnimation {
            keyframes: vec![Keyframe::at(0.0).with_f32(AnimProp::FontSize, 42.0)],
            ..Default::default()
        });

        let mut hidden_sibling = muted_sibling;
        hidden_sibling.visible = false;
        let root = Rona::new(RonaKind::Project, "Root", RonaBody::Empty)
            .with_child(parent_solo)
            .with_child(hidden_sibling)
            .with_child(solo_layer)
            .with_child(rich);

        assert_eq!(root.effective_duration(), Some(20.0));
        assert_eq!(root.collect_asset_ids().len(), 1);
        let cloned = root.clone_with_new_ids();
        assert_ne!(cloned.id, root.id);

        let mut params = HashMap::new();
        params.insert("label".into(), Value::String("Rona".into()));
        params.insert("accent".into(), Value::String("#2244ff".into()));
        let plan = evaluate_rona(&root, 0.0, &params);

        // muted_sibling skipped because siblings have solo=true
        assert!(!plan.items.iter().any(|i| i.name == "NonSolo"));

        let path_item = plan.items.iter().find(|i| i.name == "Path").unwrap();
        assert!((path_item.transform.clip_left - 0.25).abs() < 1e-5);
        assert!((path_item.transform.clip_right - 0.75).abs() < 1e-5);
        if let ResolvedNodeBody::Path { fill, .. } = &path_item.body {
            assert_eq!(fill.as_ref().unwrap().primary_hex(), "#ff0055");
        } else {
            panic!("expected Path");
        }

        let comp_item = plan.items.iter().find(|i| i.name == "Solo").unwrap();
        if let ResolvedNodeBody::ComponentRef { input_overrides, .. } = &comp_item.body {
            assert_eq!(
                input_overrides.get("color").and_then(|v| v.as_str()),
                Some("#00ff88")
            );
            assert_eq!(
                input_overrides.get("label").and_then(|v| v.as_str()),
                Some("Rona")
            );
        } else {
            panic!("expected ComponentRef");
        }

        let rich_item = plan.items.iter().find(|i| i.name == "Rich").unwrap();
        if let ResolvedNodeBody::Text(doc) = &rich_item.body {
            assert_eq!(doc.font_size, 42.0);
            assert_eq!(doc.spans[0].text, "Rona");
            assert_eq!(doc.spans[0].fill.primary_hex(), "#2244ff");
        } else {
            panic!("expected Text");
        }
    }

    #[test]
    fn custom_body_bindings_shader_uniforms_stacked_presets_and_layout_work() {
        use crate::{AnimProp, LayoutSpec, ShaderUniform};

        let mut custom_data = HashMap::new();
        custom_data.insert("rows".into(), serde_json::json!(3));
        let custom_node = Rona::new(
            RonaKind::Custom("chart".into()),
            "Chart",
            RonaBody::Custom {
                kind: "bar_chart".into(),
                data: custom_data,
            },
        )
        .with_binding("title", "chart_title")
        .with_anim(
            RonaAnimation::new()
                .with_in_preset(
                    MotionPreset::new(MotionPresetKind::FadeIn)
                        .with_duration(0.5)
                        .with_easing(EasingKind::Linear),
                )
                .with_in_presets([MotionPreset::new(MotionPresetKind::SlideIn)
                    .with_duration(0.5)
                    .with_easing(EasingKind::Linear)])
                .with_keyframe(Keyframe::at(0.0).with_f32(AnimProp::Custom("progress".into()), 0.5)),
        );

        let rect_bound = Rona::new(
            RonaKind::Element,
            "BoundRect",
            RonaBody::Rect {
                width: 50.0,
                height: 20.0,
                corner_radius: [0.0; 4],
                fill: None,
                stroke: None,
            },
        )
        .with_binding("width", "box_w")
        .with_binding("height", "box_h");

        let box_b = Rona::new(
            RonaKind::Element,
            "BoxB",
            RonaBody::Rect {
                width: 80.0,
                height: 40.0,
                corner_radius: [0.0; 4],
                fill: None,
                stroke: None,
            },
        );

        let shader = Rona::new(
            RonaKind::Effect,
            "Glow",
            RonaBody::ShaderEffect {
                name: "glow".into(),
                source: crate::node::ShaderSource::default(),
                uniforms: HashMap::new(),
                mix: 0.5,
                requires: Vec::new(),
            },
        )
        .with_anim(
            RonaAnimation::new().with_keyframe(
                Keyframe::at(0.0)
                    .with_f32(AnimProp::Custom("radius".into()), 12.0)
                    .with_f32(AnimProp::Custom("mix".into()), 0.8),
            ),
        );

        let row_container = Rona::new(RonaKind::Group, "Row", RonaBody::Empty)
            .with_layout(LayoutSpec {
                direction: LayoutDirection::Row,
                align: LayoutAlign::Center,
                gap: 10.0,
                padding: [5.0, 0.0, 0.0, 10.0],
            })
            .with_child(rect_bound)
            .with_child(box_b);

        let root = Rona::new(RonaKind::Project, "Root", RonaBody::Empty)
            .with_timing(RonaTiming {
                duration: Some(2.0),
                ..Default::default()
            })
            .with_child(custom_node)
            .with_child(row_container)
            .with_child(shader);

        let mut params = HashMap::new();
        params.insert("chart_title".into(), Value::String("Sales".into()));
        params.insert("box_w".into(), serde_json::json!(100.0));
        params.insert("box_h".into(), serde_json::json!(20.0));

        // Check Bindable<i32>, Bindable<[f32; 2]>, Bindable<Value>
        assert_eq!(Bindable::input("missing", 7).resolve_i32(&params), 7);
        params.insert("pos".into(), serde_json::json!([12.5, 24.0]));
        assert_eq!(
            Bindable::input("pos", [0.0, 0.0]).resolve_vec2(&params),
            [12.5, 24.0]
        );

        let plan = evaluate_rona(&root, 0.25, &params);

        // Stacked in_presets: FadeIn (0.5) * SlideIn (0.75) = 0.375, and SlideIn shifts x > 0
        let chart = plan.items.iter().find(|i| i.name == "Chart").unwrap();
        assert!((chart.opacity - 0.375).abs() < 1e-4);
        assert!(chart.world_x > 10.0);
        if let ResolvedNodeBody::Custom { kind, data } = &chart.body {
            assert_eq!(kind, "bar_chart");
            assert_eq!(data.get("title").and_then(|v| v.as_str()), Some("Sales"));
            assert!((data.get("progress").and_then(|v| v.as_f64()).unwrap() - 0.5).abs() < 1e-4);
        } else {
            panic!("expected Custom");
        }

        // Row container width = pad_left(10) + BoundRect(50) + gap(10) + BoxB(80) + pad_right(0) = 150
        // Centered origin_x = -75.0 -> BoundRect center = -75 + 10 + 25 = -40.0
        let br = plan.items.iter().find(|i| i.name == "BoundRect").unwrap();
        assert!((br.world_x - (-40.0)).abs() < 1e-4);
        if let ResolvedNodeBody::Rect { width, height, .. } = &br.body {
            assert_eq!(*width, 100.0);
            assert_eq!(*height, 20.0);
        } else {
            panic!("expected Rect");
        }

        // BoxB center = -75 + 10 + 50 + 10 + 40 = 35.0
        let bb = plan.items.iter().find(|i| i.name == "BoxB").unwrap();
        assert!((bb.world_x - 35.0).abs() < 1e-4);

        // ShaderEffect picks up animated uniforms & mix
        let sh = plan.items.iter().find(|i| i.name == "Glow").unwrap();
        if let ResolvedNodeBody::ShaderEffect { uniforms, mix, .. } = &sh.body {
            assert_eq!(uniforms.get("radius"), Some(&ShaderUniform::Float(12.0)));
            assert!((*mix - 0.8).abs() < 1e-4);
        } else {
            panic!("expected ShaderEffect");
        }
    }

    #[test]
    #[allow(deprecated)]
    fn canvas_background_and_mask_evaluation_work() {
        use crate::{CanvasSpec, MaskKind, MaskSpec};

        let mask_circle = Rona::new(
            RonaKind::Element,
            "MaskShape",
            RonaBody::Circle {
                radius: 80.0,
                fill: Some(Bindable::Static(Paint::Solid("#ffffffff".into()))),
                stroke: None,
            },
        );
        let mask_id = mask_circle.id;

        let mut target_style = RonaStyle::default();
        target_style.masks.push(MaskSpec {
            mask_node_id: Some(mask_id),
            kind: MaskKind::Alpha,
            mode: MaskCombineMode::Add,
            feather: 8.0,
            keep_mask_visible: false,
        });
        let mask_rect2 = Rona::new(
            RonaKind::Element,
            "MaskShape2",
            RonaBody::Rect {
                width: 60.0,
                height: 60.0,
                corner_radius: [0.0; 4],
                fill: Some(Bindable::Static(Paint::Solid("#ffffffff".into()))),
                stroke: None,
            },
        );
        let mask_id2 = mask_rect2.id;
        target_style.masks.push(MaskSpec {
            mask_node_id: Some(mask_id2),
            kind: MaskKind::Alpha,
            mode: MaskCombineMode::Subtract,
            feather: 2.0,
            keep_mask_visible: false,
        });
        let target_rect = Rona::new(
            RonaKind::Element,
            "MaskedContent",
            RonaBody::Rect {
                width: 200.0,
                height: 200.0,
                corner_radius: [0.0; 4],
                fill: Some(Bindable::Static(Paint::Solid("#ff0055ff".into()))),
                stroke: None,
            },
        )
        .with_style(target_style);

        let root = Rona::new(RonaKind::Project, "MaskProject", RonaBody::Empty)
            .with_canvas(CanvasSpec {
                width: 1080,
                height: 1920,
                fps: 30,
                background: Some(CanvasBackground::BlurredSource {
                    blur: 32.0,
                    opacity: 0.85,
                    tint: Some("#00000044".into()),
                }),
            })
            .with_child(mask_circle)
            .with_child(mask_rect2)
            .with_child(target_rect);

        let plan = evaluate_rona(&root, 0.0, &HashMap::new());
        assert_eq!(
            plan.background,
            Some(ResolvedCanvasBackground::BlurredSource {
                blur: 32.0,
                opacity: 0.85,
                tint: Some("#00000044".into()),
            })
        );
        // Standalone mask node is hidden from top-level items and attached to MaskedContent.mask
        assert!(!plan.items.iter().any(|i| i.name == "MaskShape"));
        assert!(!plan.items.iter().any(|i| i.name == "MaskShape2"));
        let masked = plan
            .items
            .iter()
            .find(|i| i.name == "MaskedContent")
            .expect("MaskedContent should be present");
        assert_eq!(masked.masks.len(), 2);
        assert_eq!(masked.masks[0].kind, MaskKind::Alpha);
        assert!((masked.masks[0].feather - 8.0).abs() < 1e-4);
        assert_eq!(masked.masks[0].item.name, "MaskShape");
        assert_eq!(masked.masks[1].mode, MaskCombineMode::Subtract);
        assert_eq!(masked.masks[1].item.name, "MaskShape2");
    }

    #[test]
    fn color_adjust_static_and_keyframed_work() {
        use crate::{AnimProp, ColorAdjust};

        let mut style = RonaStyle::default();
        style.set_color_adjust(Some(ColorAdjust {
            exposure: 0.5,
            temperature: 0.25,
            fade: 0.1,
            ..Default::default()
        }));

        let node = Rona::new(RonaKind::Clip, "GradedVideo", RonaBody::Empty)
            .with_timing(RonaTiming {
                start: 0.0,
                duration: Some(2.0),
                ..Default::default()
            })
            .with_style(style)
            .with_anim(
                RonaAnimation::new().with_keyframes([
                    Keyframe::at(0.0).with_f32(AnimProp::Vibrance, 0.0),
                    Keyframe::at(2.0).with_f32(AnimProp::Vibrance, 0.8),
                ]),
            );

        let plan = evaluate_rona(&node, 1.0, &HashMap::new());
        let item = &plan.items[0];
        let adj = item
            .filters
            .iter()
            .find_map(|f| match f {
                FilterEffect::Adjust(a) => Some(a),
                _ => None,
            })
            .expect("FilterEffect::Adjust should be emitted");
        assert!((adj.exposure - 0.5).abs() < 1e-4);
        assert!((adj.temperature - 0.25).abs() < 1e-4);
        assert!((adj.fade - 0.1).abs() < 1e-4);
        assert!((adj.vibrance - 0.4).abs() < 1e-4);
    }

    #[test]
    fn matrix_2d_transform_and_component_ref_resolver_work() {
        let mut parent = Rona::new(RonaKind::Group, "RotScaledGroup", RonaBody::Empty);
        parent.placement.rotation_deg = 90.0;
        parent.placement.scale_x = 2.0;
        parent.placement.scale_y = 1.0;

        let mut child = Rona::new(
            RonaKind::Layer,
            "ChildRect",
            RonaBody::Rect {
                width: 40.0,
                height: 20.0,
                fill: None,
                stroke: None,
                corner_radius: [0.0; 4],
            },
        );
        child.placement.x = 10.0;
        child.placement.y = 0.0;
        parent.children.push(child);

        let plan = evaluate_rona(&parent, 0.0, &HashMap::new());
        let child_item = plan
            .items
            .iter()
            .find(|it| it.name == "ChildRect")
            .expect("child should exist");
        // Rotasi 90° lalu scale_x=2 pada offset lokal (10, 0) -> (0, 20)
        assert!(child_item.world_x.abs() < 1e-3, "world_x={}", child_item.world_x);
        assert!((child_item.world_y - 20.0).abs() < 1e-3, "world_y={}", child_item.world_y);

        // Uji evaluate_rona_with_packages untuk ComponentRef
        let mut pkg_root = Rona::new(RonaKind::Project, "Badge", RonaBody::Empty);
        pkg_root.children.push(Rona::new(
            RonaKind::Layer,
            "InnerText",
            RonaBody::Rect {
                width: 100.0,
                height: 50.0,
                fill: None,
                stroke: None,
                corner_radius: [0.0; 4],
            },
        ));
        let pkg = crate::RonaPackage::new(pkg_root);
        let pkg_id = pkg.manifest.id;
        let host = Rona::new(
            RonaKind::Layer,
            "HostRef",
            RonaBody::ComponentRef {
                target_id: pkg_id,
                package_rel_path: None,
                input_overrides: HashMap::new(),
            },
        );
        let resolved_plan =
            evaluate_rona_with_packages(&host, 0.0, None, &HashMap::new(), 1080.0, 1920.0, &[pkg]);
        assert!(resolved_plan.items.iter().any(|it| it.name == "InnerText"));
        assert!(!resolved_plan
            .items
            .iter()
            .any(|it| matches!(it.body, ResolvedNodeBody::ComponentRef { .. })));
    }

    #[test]
    fn test_nested_layout_row_in_column() {
        use crate::LayoutSpec;

        let row_a = Rona::new(
            RonaKind::Element,
            "RowA",
            RonaBody::Rect {
                width: 40.0,
                height: 20.0,
                corner_radius: [0.0; 4],
                fill: None,
                stroke: None,
            },
        );
        let row_b = Rona::new(
            RonaKind::Element,
            "RowB",
            RonaBody::Rect {
                width: 60.0,
                height: 30.0,
                corner_radius: [0.0; 4],
                fill: None,
                stroke: None,
            },
        );
        // Row content size: w = 10 + 40 + 10 + 60 + 15 = 135, h = 5 + 30 + 5 = 40
        let row = Rona::new(RonaKind::Group, "InnerRow", RonaBody::Empty)
            .with_layout(LayoutSpec {
                direction: LayoutDirection::Row,
                align: LayoutAlign::Center,
                gap: 10.0,
                padding: [5.0, 15.0, 5.0, 10.0],
            })
            .with_child(row_a)
            .with_child(row_b);

        let footer = Rona::new(
            RonaKind::Element,
            "ColFooter",
            RonaBody::Rect {
                width: 100.0,
                height: 50.0,
                corner_radius: [0.0; 4],
                fill: None,
                stroke: None,
            },
        );
        // Column content size: w = 8 + max(135, 100) + 12 = 155, h = 10 + 40 + 20 + 50 + 14 = 134
        let col = Rona::new(RonaKind::Group, "OuterCol", RonaBody::Empty)
            .with_layout(LayoutSpec {
                direction: LayoutDirection::Column,
                align: LayoutAlign::Center,
                gap: 20.0,
                padding: [10.0, 12.0, 14.0, 8.0],
            })
            .with_child(row)
            .with_child(footer);

        let (col_w, col_h) = node_layout_size(&col);
        assert!((col_w - 155.0).abs() < 1e-4, "col_w={col_w}");
        assert!((col_h - 134.0).abs() < 1e-4, "col_h={col_h}");

        let plan = evaluate_rona(&col, 0.0, &HashMap::new());
        let a = plan.items.iter().find(|i| i.name == "RowA").unwrap();
        let b = plan.items.iter().find(|i| i.name == "RowB").unwrap();
        let f = plan.items.iter().find(|i| i.name == "ColFooter").unwrap();

        // OuterCol origin = (-77.5, -67.0); InnerRow center = (-2.0, -37.0)
        // RowA center = (-2.0 - 37.5, -37.0) = (-39.5, -37.0)
        // RowB center = (-2.0 + 22.5, -37.0) = (20.5, -37.0)
        // ColFooter center = (-2.0, 28.0)
        assert!((a.world_x - (-39.5)).abs() < 1e-4, "a.world_x={}", a.world_x);
        assert!((a.world_y - (-37.0)).abs() < 1e-4, "a.world_y={}", a.world_y);
        assert!((b.world_x - 20.5).abs() < 1e-4, "b.world_x={}", b.world_x);
        assert!((b.world_y - (-37.0)).abs() < 1e-4, "b.world_y={}", b.world_y);
        assert!((f.world_x - (-2.0)).abs() < 1e-4, "f.world_x={}", f.world_x);
        assert!((f.world_y - 28.0).abs() < 1e-4, "f.world_y={}", f.world_y);

        // Verify non-overlapping horizontal gap (10px) and vertical gap (20px)
        let a_right = a.world_x + 20.0;
        let b_left = b.world_x - 30.0;
        assert!((b_left - a_right - 10.0).abs() < 1e-4);

        let row_bottom = (-37.0) + 20.0;
        let footer_top = f.world_y - 25.0;
        assert!((footer_top - row_bottom - 20.0).abs() < 1e-4);

        // Verify estimated bounds for Text, RichText, and Line
        let line_node = Rona::new(
            RonaKind::Element,
            "Divider",
            RonaBody::Line {
                x1: -60.0,
                y1: 5.0,
                x2: 60.0,
                y2: 15.0,
                stroke: StrokeSpec::default(),
            },
        );
        let (lw, lh) = node_layout_size(&line_node);
        assert!((lw - 120.0).abs() < 1e-4);
        assert!((lh - 10.0).abs() < 1e-4);

        let text_node = Rona::new(
            RonaKind::Text,
            "Label",
            RonaBody::Text(TextDoc {
                spans: vec![TextSpan::plain("Hello\nWorld")],
                font_size: 20.0,
                font_weight: 600,
                line_height: 1.2,
                ..Default::default()
            }),
        );
        let (tw, th) = node_layout_size(&text_node);
        assert!(tw > 0.0, "text width should be positive: {tw}");
        assert!((th - 48.0).abs() < 1e-4, "two lines at 20*1.2 = 48.0, got {th}");

        let rich_node = Rona::new(
            RonaKind::Text,
            "RichLabel",
            RonaBody::Text(TextDoc {
                spans: vec![TextSpan {
                    text: Bindable::Static("Rona Engine".into()),
                    font_size: Some(24.0),
                    ..Default::default()
                }],
                font_size: 16.0,
                line_height: 1.25,
                align: TextAlign::Left,
                ..Default::default()
            }),
        )
        .with_placement(crate::RonaPlacement {
            width: Some(120.0),
            ..Default::default()
        });
        let (rw, rh) = node_layout_size(&rich_node);
        assert!((rw - 120.0).abs() < 1e-4, "wrapped TextDoc width={rw}");
        assert!(rh >= 30.0, "wrapped TextDoc height={rh}");
    }

    #[test]
    fn test_mat2d_decompose_preserves_skew_y_and_x_flip() {
        // Pure skew_y roundtrip
        let m_skew = Mat2D::from_trs(12.0, -8.0, 0.0, 0.0, 15.0, 1.5, 2.0);
        let (tx, ty, sx, sy, rot, skx, sky) = m_skew.decompose();
        assert!((tx - 12.0).abs() < 1e-4);
        assert!((ty - (-8.0)).abs() < 1e-4);
        assert!((sx - 1.5).abs() < 1e-4);
        assert!((sy - 2.0).abs() < 1e-4);
        assert!(rot.abs() < 1e-4, "expected rot=0, got {rot}");
        assert!(skx.abs() < 1e-4, "expected skew_x=0, got {skx}");
        assert!((sky - 15.0).abs() < 1e-3, "expected skew_y=15, got {sky}");

        // Horizontal flip (scale_x = -1.0) without spurious 180-degree rotation
        let m_flip = Mat2D::from_trs(5.0, 7.0, 0.0, 0.0, 0.0, -1.0, 1.0);
        let (tx, ty, sx, sy, rot, skx, sky) = m_flip.decompose();
        assert!((tx - 5.0).abs() < 1e-4);
        assert!((ty - 7.0).abs() < 1e-4);
        assert!((sx - (-1.0)).abs() < 1e-4, "expected scale_x=-1, got {sx}");
        assert!((sy - 1.0).abs() < 1e-4, "expected scale_y=1, got {sy}");
        assert!(rot.abs() < 1e-4, "expected no 180° rotation, got {rot}");
        assert!(skx.abs() < 1e-4);
        assert!(sky.abs() < 1e-4);

        // Combined x-flip and skew_y
        let m_both = Mat2D::from_trs(0.0, 0.0, 0.0, 0.0, 20.0, -1.0, 1.0);
        let (_, _, sx, sy, rot, skx, sky) = m_both.decompose();
        assert!((sx - (-1.0)).abs() < 1e-4, "expected scale_x=-1, got {sx}");
        assert!((sy - 1.0).abs() < 1e-4);
        assert!(rot.abs() < 1e-4, "expected rot=0, got {rot}");
        assert!(skx.abs() < 1e-4);
        assert!((sky - 20.0).abs() < 1e-3, "expected skew_y=20, got {sky}");
    }

    #[test]
    fn test_mask_blur_keyframe_animates_to_zero() {
        use crate::{AnimProp, MaskKind, MaskSpec};

        let mask_node = Rona::new(
            RonaKind::Element,
            "AnimatedMask",
            RonaBody::Circle {
                radius: 50.0,
                fill: Some(Bindable::Static(Paint::Solid("#ffffffff".into()))),
                stroke: None,
            },
        )
        .with_timing(RonaTiming {
            start: 0.0,
            duration: Some(2.0),
            ..Default::default()
        })
        .with_anim(
            RonaAnimation::new().with_keyframes([
                Keyframe::at(0.0).with_f32(AnimProp::Blur, 20.0),
                Keyframe::at(1.0).with_f32(AnimProp::Blur, 0.0),
            ]),
        );
        let mask_id = mask_node.id;

        let mut target_style = RonaStyle::default();
        target_style.masks.push(MaskSpec {
            mask_node_id: Some(mask_id),
            kind: MaskKind::Alpha,
            mode: MaskCombineMode::Add,
            feather: 12.0,
            keep_mask_visible: false,
        });

        let target = Rona::new(
            RonaKind::Element,
            "MaskedTarget",
            RonaBody::Rect {
                width: 200.0,
                height: 200.0,
                corner_radius: [0.0; 4],
                fill: Some(Bindable::Static(Paint::Solid("#ff0055ff".into()))),
                stroke: None,
            },
        )
        .with_timing(RonaTiming {
            start: 0.0,
            duration: Some(2.0),
            ..Default::default()
        })
        .with_style(target_style);

        let root = Rona::new(RonaKind::Project, "MaskBlurProject", RonaBody::Empty)
            .with_timing(RonaTiming {
                start: 0.0,
                duration: Some(2.0),
                ..Default::default()
            })
            .with_child(mask_node)
            .with_child(target);

        let plan_start = evaluate_rona(&root, 0.0, &HashMap::new());
        let item_start = plan_start
            .items
            .iter()
            .find(|i| i.name == "MaskedTarget")
            .unwrap();
        assert_eq!(item_start.masks.len(), 1);
        assert!((item_start.masks[0].feather - 20.0).abs() < 1e-4);

        let plan_end = evaluate_rona(&root, 1.0, &HashMap::new());
        let item_end = plan_end
            .items
            .iter()
            .find(|i| i.name == "MaskedTarget")
            .unwrap();
        assert_eq!(item_end.masks.len(), 1);
        assert!(
            item_end.masks[0].feather.abs() < 1e-4,
            "expected animated blur feather=0.0, got {}",
            item_end.masks[0].feather
        );
    }

    #[test]
    fn test_clone_with_new_ids_remaps_masks_and_transitions() {
        use crate::{MaskKind, MaskSpec};

        let clip_a = Rona::new(
            RonaKind::Clip,
            "ClipA",
            RonaBody::Rect {
                width: 100.0,
                height: 100.0,
                corner_radius: [0.0; 4],
                fill: None,
                stroke: None,
            },
        );
        let clip_b = Rona::new(
            RonaKind::Clip,
            "ClipB",
            RonaBody::Rect {
                width: 100.0,
                height: 100.0,
                corner_radius: [0.0; 4],
                fill: None,
                stroke: None,
            },
        );
        let mask_node = Rona::new(
            RonaKind::Element,
            "MaskNode",
            RonaBody::Circle {
                radius: 40.0,
                fill: None,
                stroke: None,
            },
        );

        let orig_a_id = clip_a.id;
        let orig_b_id = clip_b.id;
        let orig_mask_id = mask_node.id;

        let mut masked_style = RonaStyle::default();
        masked_style.masks.push(MaskSpec {
            mask_node_id: Some(orig_mask_id),
            kind: MaskKind::Alpha,
            mode: MaskCombineMode::Add,
            feather: 4.0,
            keep_mask_visible: false,
        });
        let masked_layer = Rona::new(RonaKind::Layer, "MaskedLayer", RonaBody::Empty)
            .with_style(masked_style);

        let transition = Rona::new(
            RonaKind::Transition,
            "Crossfade",
            RonaBody::Transition {
                kind: TransitionKind::Crossfade,
                duration: 0.5,
                direction_deg: 0.0,
                easing: EasingKind::Linear,
                target_a: Some(orig_a_id),
                target_b: Some(orig_b_id),
                custom_wgsl: None,
                uniforms: HashMap::new(),
            },
        );

        let root = Rona::new(RonaKind::Project, "Timeline", RonaBody::Empty)
            .with_child(clip_a)
            .with_child(clip_b)
            .with_child(mask_node)
            .with_child(masked_layer)
            .with_child(transition);

        let cloned = root.clone_with_new_ids();
        assert_ne!(cloned.id, root.id);

        let cloned_a = cloned.children.iter().find(|c| c.name == "ClipA").unwrap();
        let cloned_b = cloned.children.iter().find(|c| c.name == "ClipB").unwrap();
        let cloned_mask = cloned.children.iter().find(|c| c.name == "MaskNode").unwrap();
        let cloned_masked = cloned
            .children
            .iter()
            .find(|c| c.name == "MaskedLayer")
            .unwrap();
        let cloned_tr = cloned
            .children
            .iter()
            .find(|c| c.name == "Crossfade")
            .unwrap();

        assert_ne!(cloned_a.id, orig_a_id);
        assert_ne!(cloned_b.id, orig_b_id);
        assert_ne!(cloned_mask.id, orig_mask_id);

        assert_eq!(cloned_masked.style.masks[0].mask_node_id, Some(cloned_mask.id));

        match &cloned_tr.body {
            RonaBody::Transition {
                target_a, target_b, ..
            } => {
                assert_eq!(*target_a, Some(cloned_a.id));
                assert_eq!(*target_b, Some(cloned_b.id));
            }
            other => panic!("expected Transition, got {other:?}"),
        }
    }

    #[test]
    fn test_text_doc_karaoke_span_timing_and_active_progress() {
        let doc = TextDoc {
            spans: vec![
                TextSpan {
                    text: Bindable::Static("Halo ".into()),
                    timing: Some(SpanTiming {
                        start_sec: 0.0,
                        end_sec: 1.0,
                    }),
                    active_style: Some(SpanActiveStyle {
                        fill: Some(Paint::Solid("#FFE600".into())),
                        highlight: Some(Paint::Solid("#FF0055FF".into())),
                        scale: Some(1.2),
                        ..Default::default()
                    }),
                    ..Default::default()
                },
                TextSpan {
                    text: Bindable::Static("Rona".into()),
                    timing: Some(SpanTiming {
                        start_sec: 1.0,
                        end_sec: 2.0,
                    }),
                    active_style: Some(SpanActiveStyle {
                        fill: Some(Paint::Solid("#00FFAA".into())),
                        highlight: None,
                        scale: Some(1.15),
                        ..Default::default()
                    }),
                    ..Default::default()
                },
            ],
            fill: Paint::Solid("#FFFFFF".into()),
            ..Default::default()
        };

        let node = Rona::new(RonaKind::Clip, "Karaoke", RonaBody::Text(doc)).with_timing(
            RonaTiming {
                start: 0.0,
                duration: Some(3.0),
                ..Default::default()
            },
        );

        // At t = 0.04 (halfway through 0.08s ease-in ramp): active_progress = 0.5
        let plan_ramp = evaluate_rona(&node, 0.04, &HashMap::new());
        if let ResolvedNodeBody::Text(ref resolved) = plan_ramp.items[0].body {
            assert!((resolved.spans[0].active_progress - 0.5).abs() < 1e-4);
            assert!((resolved.spans[0].scale - 1.1).abs() < 1e-4);
            assert!(resolved.spans[0].highlight.is_some());
            assert_eq!(resolved.spans[1].active_progress, 0.0);
            assert_eq!(resolved.spans[1].scale, 1.0);
        } else {
            panic!("expected Text");
        }

        // At t = 0.5 (peak of span 0): active_progress = 1.0, full active fill & scale
        let plan_peak = evaluate_rona(&node, 0.5, &HashMap::new());
        if let ResolvedNodeBody::Text(ref resolved) = plan_peak.items[0].body {
            assert!((resolved.spans[0].active_progress - 1.0).abs() < 1e-4);
            assert_eq!(resolved.spans[0].fill, Paint::Solid("#FFE600".into()));
            assert_eq!(
                resolved.spans[0].highlight,
                Some(Paint::Solid("#FF0055FF".into()))
            );
            assert!((resolved.spans[0].scale - 1.2).abs() < 1e-4);
        } else {
            panic!("expected Text");
        }

        // At t = 1.5 (peak of span 1): span 0 inactive, span 1 active
        let plan_second = evaluate_rona(&node, 1.5, &HashMap::new());
        if let ResolvedNodeBody::Text(ref resolved) = plan_second.items[0].body {
            assert_eq!(resolved.spans[0].active_progress, 0.0);
            assert_eq!(resolved.spans[0].fill, Paint::Solid("#FFFFFF".into()));
            assert_eq!(resolved.spans[0].highlight, None);
            assert!((resolved.spans[1].active_progress - 1.0).abs() < 1e-4);
            assert_eq!(resolved.spans[1].fill, Paint::Solid("#00FFAA".into()));
            assert!((resolved.spans[1].scale - 1.15).abs() < 1e-4);
        } else {
            panic!("expected Text");
        }
    }

    #[test]
    fn test_interpolate_template_expressions() {
        let mut inputs = HashMap::new();
        inputs.insert("nama".into(), Value::String("Budi Santoso".into()));
        inputs.insert("peran".into(), Value::String("pembicara utama".into()));
        inputs.insert("kode".into(), Value::String("RONA-2026".into()));
        inputs.insert("tahun".into(), serde_json::json!(2026));
        inputs.insert("aktif".into(), serde_json::json!(true));

        assert_eq!(
            interpolate_template("Halo {{nama}}, {{upper(peran)}}!", &inputs),
            "Halo Budi Santoso, PEMBICARA UTAMA!"
        );
        assert_eq!(
            interpolate_template("{{lower(kode)}} - {{title(peran)}} ({{tahun}}/{{aktif}})", &inputs),
            "rona-2026 - Pembicara Utama (2026/true)"
        );
        assert_eq!(
            interpolate_template("Tetap {{tidak_ada}} utuh", &inputs),
            "Tetap {{tidak_ada}} utuh"
        );
    }

    #[test]
    fn test_rich_text_input_markup_expansion() {
        let mut root = Rona::new(
            RonaKind::Element,
            "RichCard",
            RonaBody::Text(TextDoc {
                spans: vec![TextSpan {
                    text: crate::Bindable::input("headline", "Default".to_string()),
                    ..Default::default()
                }],
                ..Default::default()
            }),
        );
        root.inputs.push(InputDef {
            key: "headline".to_string(),
            label: "Judul".to_string(),
            kind: InputKind::RichText {
                features: crate::style::RichTextFeatures {
                    bold: true,
                    italic: true,
                    underline: false,
                    strikethrough: false,
                    highlight: true,
                    list: true,
                    color: true,
                },
            },
            default_value: serde_json::json!("Promo **Besar**"),
            group: None,
            description: None,
        });
        let mut overrides = HashMap::new();
        let spans_val = vec![
            TextSpan::plain("• Diskon "),
            TextSpan {
                text: crate::Bindable::Static("50%".to_string()),
                font_weight: Some(700),
                ..Default::default()
            },
            TextSpan {
                text: crate::Bindable::Static("hari ini".to_string()),
                highlight: Some("#F59E0B55".to_string()),
                ..Default::default()
            },
            TextSpan {
                text: crate::Bindable::Static("Gratis".to_string()),
                fill: Some(crate::Bindable::Static(Paint::Solid("#FF0000".to_string()))),
                ..Default::default()
            },
        ];
        overrides.insert(
            "headline".to_string(),
            serde_json::to_value(&spans_val).unwrap(),
        );
        let plan = evaluate_rona(&root, 0.0, &overrides);
        let ResolvedNodeBody::Text(doc) = &plan.items[0].body else {
            panic!("Expected Text body");
        };
        assert!(doc.spans.iter().any(|s| s.text.contains("• Diskon ")));
        assert!(doc.spans.iter().any(|s| s.text == "50%" && s.font_weight >= 700));
        assert!(doc.spans.iter().any(|s| s.text == "hari ini" && s.highlight.is_some()));
        assert!(doc.spans.iter().any(|s| s.text == "Gratis" && s.fill == Paint::Solid("#FF0000".to_string())));
    }

    #[test]
    fn test_visible_boolean_binding() {
        let badge = Rona::new(
            RonaKind::Element,
            "Badge",
            RonaBody::Rect {
                width: 120.0,
                height: 40.0,
                corner_radius: [8.0; 4],
                fill: Some(Bindable::Static(Paint::Solid("#FFAA00".into()))),
                stroke: None,
            },
        )
        .with_binding("visible", "show_badge");

        let root = Rona::new(RonaKind::Template, "Card", RonaBody::Empty)
            .with_input(InputDef {
                key: "show_badge".into(),
                label: "Tampilkan Badge".into(),
                kind: InputKind::Boolean,
                default_value: Value::Bool(true),
                group: None,
                description: None,
            })
            .with_child(badge);

        // Default true -> badge rendered
        let plan_shown = evaluate_rona(&root, 0.0, &HashMap::new());
        assert!(plan_shown.items.iter().any(|i| i.name == "Badge"));

        // Override false -> badge hidden
        let mut hide_inputs = HashMap::new();
        hide_inputs.insert("show_badge".into(), Value::Bool(false));
        let plan_hidden = evaluate_rona(&root, 0.0, &hide_inputs);
        assert!(!plan_hidden.items.iter().any(|i| i.name == "Badge"));
    }

    #[test]
    fn test_evaluate_batch_templates() {
        let name_node = Rona::new(
            RonaKind::Text,
            "RecipientName",
            RonaBody::Text(TextDoc::plain("{{title(nama)}} - {{upper(peran)}}")),
        );
        let root = Rona::new(RonaKind::Template, "Sertifikat", RonaBody::Empty)
            .with_child(name_node);

        let rows: Vec<HashMap<String, Value>> = vec![
            HashMap::from([
                ("nama".into(), Value::String("ani wijaya".into())),
                ("peran".into(), Value::String("peserta".into())),
            ]),
            HashMap::from([
                ("nama".into(), Value::String("budi hartono".into())),
                ("peran".into(), Value::String("narasumber".into())),
            ]),
            HashMap::from([
                ("nama".into(), Value::String("citra dewi".into())),
                ("peran".into(), Value::String("panitia".into())),
            ]),
        ];

        let plans = evaluate_batch(&root, 0.0, &rows);
        assert_eq!(plans.len(), 3);

        let expected = [
            "Ani Wijaya - PESERTA",
            "Budi Hartono - NARASUMBER",
            "Citra Dewi - PANITIA",
        ];
        for (plan, exp) in plans.iter().zip(expected.iter()) {
            let item = plan
                .items
                .iter()
                .find(|i| i.name == "RecipientName")
                .expect("RecipientName should exist");
            match &item.body {
                ResolvedNodeBody::Text(doc) => assert_eq!(doc.plain_text(), *exp),
                other => panic!("expected Text, got {other:?}"),
            }
        }
    }

    #[test]
    fn test_text_overflow_shrink_to_fit_via_placement_width() {
        let shrink_node = Rona::new(
            RonaKind::Text,
            "Title",
            RonaBody::Text(crate::TextDoc {
                spans: vec![crate::TextSpan::plain(
                    "Judul Sangat Panjang Untuk Template Forma",
                )],
                font_size: 64.0,
                line_height: 1.2,
                overflow: TextOverflow::ShrinkToFit,
                ..Default::default()
            }),
        )
        .with_placement(crate::RonaPlacement {
            width: Some(240.0),
            ..Default::default()
        });
        let (sw, sh) = node_layout_size(&shrink_node);
        assert!((sw - 240.0).abs() < 1e-4, "shrink width={sw}");
        assert!(sh < 64.0 * 1.2, "shrink height should scale down, got {sh}");
    }

    #[test]
    fn test_image_asset_input_uuid_resolution() {
        let chosen_id = Uuid::new_v4();
        let img = Rona::new(
            RonaKind::Layer,
            "PhotoSlot",
            RonaBody::Image {
                asset_id: None,
                src: crate::Bindable::input("photo", String::new()),
                width: 400.0,
                height: 300.0,
                fit: MediaFit::Cover,
                focal_point: [0.5, 0.5],
                corner_radius: [0.0; 4],
            },
        );
        let root = Rona::new(RonaKind::Page, "Page", RonaBody::Empty).with_child(img);
        let mut inputs = HashMap::new();
        inputs.insert("photo".to_string(), Value::String(chosen_id.to_string()));
        let plan = evaluate_rona(&root, 0.0, &inputs);
        let item = plan
            .items
            .iter()
            .find(|i| i.name == "PhotoSlot")
            .expect("PhotoSlot should exist");
        match &item.body {
            ResolvedNodeBody::Image { asset_id, src, .. } => {
                assert_eq!(*asset_id, Some(chosen_id));
                assert_eq!(src, &chosen_id.to_string());
            }
            other => panic!("expected Image, got {other:?}"),
        }
    }

    #[test]
    fn test_rich_text_markup_in_template_placeholder_and_static_doc() {
        let node = Rona::new(
            RonaKind::Text,
            "RichTitle",
            RonaBody::Text(crate::TextDoc {
                spans: vec![crate::TextSpan::plain(
                    r##"Halo {{bold("Dunia")}} {{text_color("Rona", "#f5b33d")}} 2 * 3 = 6"##,
                )],
                font_size: 48.0,
                font_weight: 400,
                ..Default::default()
            }),
        );
        let page = Rona::new(RonaKind::Page, "Page", RonaBody::Empty).with_child(node);
        let plan = evaluate_rona(&page, 0.0, &HashMap::new());
        let item = plan
            .items
            .iter()
            .find(|i| i.name == "RichTitle")
            .expect("RichTitle should exist");
        match &item.body {
            ResolvedNodeBody::Text(doc) => {
                assert_eq!(doc.plain_text(), "Halo Dunia Rona 2 * 3 = 6");
                assert!(doc.spans.iter().any(|s| s.text == "Dunia" && s.font_weight >= 700));
                assert!(doc
                    .spans
                    .iter()
                    .any(|s| s.text == "Rona" && s.fill.primary_hex().eq_ignore_ascii_case("#f5b33d")));
                assert!(doc.spans.iter().any(|s| s.text.contains("2 * 3 = 6") && !s.italic));
            }
            other => panic!("expected Text, got {other:?}"),
        }
    }

    #[test]
    fn test_rich_text_unclosed_delimiters_and_plain_text_input() {
        let base = crate::TextSpan::plain("");
        let all = crate::style::RichTextFeatures::default();

        // Unclosed `*` & `**` & `[color=...]` must render literally (never swallowed)
        let s1 = crate::parse_rich_text_markup("Harga *100k dan 2 * 3 = 6", &base, &all);
        let joined1: String = s1.iter().map(|sp| sp.text.fallback().as_str()).collect();
        assert_eq!(joined1, "Harga *100k dan 2 * 3 = 6");
        assert!(s1.iter().all(|sp| !sp.italic));

        let s2 = crate::parse_rich_text_markup("Promo **tanpa tutup dan [color=#FFF]teks", &base, &all);
        let joined2: String = s2.iter().map(|sp| sp.text.fallback().as_str()).collect();
        assert_eq!(joined2, "Promo **tanpa tutup dan [color=#FFF]teks");
        assert!(s2.iter().all(|sp| sp.font_weight.is_none()));

        // Paired `*italic*` and escaped `\*`
        let s3 = crate::parse_rich_text_markup("Halo *miring* dan \\*bintang\\*", &base, &all);
        assert!(s3.iter().any(|sp| sp.text.fallback() == "miring" && sp.italic));
        assert!(s3.iter().any(|sp| sp.text.fallback().contains("*bintang*") && !sp.italic));

        // InputKind::Text must NOT parse rich text markup even if value contains **bold**
        let node = Rona::new(
            RonaKind::Text,
            "PlainTitle",
            RonaBody::Text(crate::TextDoc {
                spans: vec![crate::TextSpan::plain("{{title}}")],
                font_size: 40.0,
                font_weight: 400,
                ..Default::default()
            }),
        );
        let page = Rona::new(RonaKind::Page, "Page", RonaBody::Empty).with_child(node);
        let extra_defs = vec![InputDef {
            key: "title".to_string(),
            label: "Judul".to_string(),
            kind: InputKind::Text,
            default_value: Value::String("**Tetap Mentah** *bintang*".to_string()),
            group: None,
            description: None,
        }];
        let mut inputs = HashMap::new();
        inputs.insert("title".to_string(), Value::String("**Tetap Mentah** *bintang*".to_string()));
        let plan = evaluate_rona_with_input_defs(&page, 0.0, &inputs, &extra_defs);
        let plain_item = plan.items.iter().find(|i| i.name == "PlainTitle").unwrap();
        let ResolvedNodeBody::Text(doc) = &plain_item.body else {
            panic!("Expected Text body");
        };
        assert_eq!(doc.plain_text(), "**Tetap Mentah** *bintang*");
        assert!(doc.spans.iter().all(|s| !s.italic && s.font_weight < 700));
    }

    #[test]
    fn test_repeat_spec_and_bindable_background() {
        let rep_group = Rona::new(RonaKind::Group, "Rows", RonaBody::Empty)
            .with_repeat(crate::RepeatSpec {
                input_key: "items".into(),
                limit: 3,
                step_x: 0.0,
                step_y: 100.0,
            })
            .with_child(Rona::new(
                RonaKind::Text,
                "RowLabel",
                RonaBody::Text(crate::TextDoc {
                    spans: vec![crate::TextSpan::plain("{{item.name}}")],
                    ..Default::default()
                }),
            ));

        let page = Rona::new(RonaKind::Page, "Page", RonaBody::Empty)
            .with_canvas(crate::CanvasSpec {
                width: 1080,
                height: 1350,
                fps: 30,
                background: Some(CanvasBackground::solid("#161616")),
            })
            .with_child(rep_group);

        let mut inputs = HashMap::new();
        inputs.insert("background".into(), Value::String("#222328".into()));
        inputs.insert(
            "items".into(),
            serde_json::json!([
                { "name": "Produk A" },
                { "name": "Produk B" }
            ]),
        );

        let plan = evaluate_rona(&page, 0.0, &inputs);
        match plan.background {
            Some(ResolvedCanvasBackground::Paint(Paint::Solid(ref hex))) => {
                assert_eq!(hex, "#222328");
            }
            other => panic!("expected solid #222328 background, got {other:?}"),
        }
        let rows: Vec<_> = plan.items.iter().filter(|i| i.name == "RowLabel").collect();
        assert_eq!(rows.len(), 2);
        assert!((rows[1].world_y - rows[0].world_y - 100.0).abs() < 1e-4);
    }
    #[test]
    fn expand_text_span_templates_upper_and_concat_preserve_rich_input_spans() {
        let mut inputs = HashMap::new();
        let mut s1 = crate::TextSpan::plain("halo ");
        s1.fill = Some(crate::Bindable::Static(crate::Paint::Solid("#EF4444".into())));
        let mut s2 = crate::TextSpan::plain("dunia");
        s2.font_weight = Some(700);
        inputs.insert("title".to_string(), serde_json::to_value(vec![s1, s2]).unwrap());

        let base = crate::TextSpan::plain("{{upper(title)}}");
        let expanded = expand_text_span_templates(&base, &inputs);
        assert_eq!(expanded.len(), 2);
        assert_eq!(expanded[0].text.resolve(&inputs), "HALO ");
        assert_eq!(
            expanded[0].fill,
            Some(crate::Bindable::Static(crate::Paint::Solid("#EF4444".into())))
        );
        assert_eq!(expanded[1].text.resolve(&inputs), "DUNIA");
        assert_eq!(expanded[1].font_weight, Some(700));

        // Plain-string interpolation must never leak raw JSON
        let plain = interpolate_template("Judul: {{upper(title)}}", &inputs);
        assert_eq!(plain, "Judul: HALO DUNIA");

        // Concatenation with rich spans preserves both sides
        let concat_base = crate::TextSpan::plain("{{bold(\"Hi \") + upper(title) + \"!\"}}");
        let concat_exp = expand_text_span_templates(&concat_base, &inputs);
        let full: String = concat_exp.iter().map(|s| s.text.resolve(&inputs)).collect();
        assert_eq!(full, "Hi HALO DUNIA!");
        assert_eq!(concat_exp[0].font_weight, Some(700));
        assert_eq!(
            concat_exp[1].fill,
            Some(crate::Bindable::Static(crate::Paint::Solid("#EF4444".into())))
        );
    }


    #[test]
    fn text_transform_title_case_respects_id_en_minor_words_and_spans() {
        use crate::TextTransform;
        assert_eq!(
            TextTransform::TitleCase.apply("cara belajar rust dan gpu di rumah"),
            "Cara Belajar Rust dan Gpu di Rumah"
        );
        assert_eq!(
            TextTransform::TitleCase.apply("di balik layar: rahasia dari editor"),
            "Di Balik Layar: Rahasia dari Editor"
        );
        assert_eq!(
            TextTransform::TitleCase.apply("the lord of the rings"),
            "The Lord of the Rings"
        );
        assert_eq!(
            TextTransform::Capitalize.apply("belajar rust dan gpu"),
            "Belajar Rust Dan Gpu"
        );
        assert_eq!(
            TextTransform::SentenceCase.apply("halo dunia. ini RONA! keren?"),
            "Halo dunia. Ini rona! Keren?"
        );
        assert_eq!(
            TextTransform::ToggleCase.apply("Rona AI"),
            "rONA ai"
        );

        // Multi-span karaoke subtitle context preservation
        let mut spans = vec![
            "belajar".to_string(),
            " ".to_string(),
            "rust".to_string(),
            " ".to_string(),
            "dan".to_string(),
            " ".to_string(),
            "gpu".to_string(),
        ];
        TextTransform::TitleCase.apply_spans(&mut spans);
        assert_eq!(spans.concat(), "Belajar Rust dan Gpu");
    }
}
