mod matrix;
mod types;
#[cfg(test)]
mod tests;

pub use types::{
    AudioMixItem, RenderItem, RenderPlan, ResolvedCanvasBackground, ResolvedMask,
    ResolvedNodeBody, ResolvedTextDoc, ResolvedTextSpan,
};
use matrix::Mat2D;

use std::collections::{HashMap, HashSet};

use serde_json::Value;
use uuid::Uuid;

use crate::anim::{eval_animation, AnimProp, EvalTransform, MotionPresetKind};
use crate::node::{
    MediaFit, RonaBody, ShaderUniform, SpanTiming, TextAlign, TextBackground, TextOverflow,
    TransitionKind, VerticalAlign,
};
use crate::style::{
    format_rgba_hex, lerp_hex_color, parse_hex_rgba, FilterEffect, Paint, StrokeSpec,
};
use crate::{
    CanvasBackground, LayoutAlign, LayoutDirection, LayoutJustify, Rona, RonaKind, RonaTiming,
};

#[derive(Debug, Clone)]
struct ParentCtx {
    matrix: Mat2D,
    opacity: f32,
    z_base: i32,
    duration: Option<f64>,
    muted: bool,
    audio_volume: f32,
    audio_pan: f32,
    audio_eq: crate::AudioEq,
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
        audio_volume: 1.0,
        audio_pan: 0.0,
        audio_eq: crate::AudioEq::default(),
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
    packages: &[crate::RonaPackage],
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
    packages: &[crate::RonaPackage],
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
                    if !item.filters.is_empty() {
                        sub.filters.extend(item.filters.iter().cloned());
                    }
                    if !item.masks.is_empty() {
                        sub.masks.extend(item.masks.iter().cloned());
                    }
                    expanded.push(sub);
                }
                let comp_audio = root
                    .find_by_id(item.node_id)
                    .map(|n| n.audio)
                    .unwrap_or_default();
                let comp_vol = item.transform.volume.unwrap_or(comp_audio.volume).max(0.0);
                let comp_pan = item.transform.pan.unwrap_or(comp_audio.pan);
                for mut aud in sub_plan.audio_items {
                    aud.volume *= comp_vol;
                    aud.pan = (aud.pan + comp_pan).clamp(-1.0, 1.0);
                    aud.eq = comp_audio.eq.combine(aud.eq);
                    aud.muted = aud.muted || comp_audio.muted;
                    extra_audio.push(aud);
                }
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
        let mut eff_pl = node.placement.clone();
        if let Some(xr) = resolve_binding_f32(&node.bindings, eff_inputs, "x_ratio") {
            eff_pl.x_ratio = Some(xr);
        }
        if let Some(yr) = resolve_binding_f32(&node.bindings, eff_inputs, "y_ratio") {
            eff_pl.y_ratio = Some(yr);
        }
        eff_pl.resolve_offset_in(cw, ch)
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
    let mut local_audio_gain = tr.volume.unwrap_or(node.audio.volume).max(0.0);
    if node.audio.fade_in > 0.0 && local_t < node.audio.fade_in {
        local_audio_gain *= (local_t / node.audio.fade_in).clamp(0.0, 1.0) as f32;
    }
    if node.audio.fade_out > 0.0 && eff_dur > 0.0 && local_t > (eff_dur - node.audio.fade_out) {
        local_audio_gain *= ((eff_dur - local_t) / node.audio.fade_out).clamp(0.0, 1.0) as f32;
    }
    let world_audio_volume = parent.audio_volume * local_audio_gain;
    let world_audio_pan = (parent.audio_pan + tr.pan.unwrap_or(node.audio.pan)).clamp(-1.0, 1.0);
    let world_audio_eq = parent.audio_eq.combine(node.audio.eq);

    if let RonaBody::Audio {
        asset_id,
        src,
        in_point,
        speed,
        loop_media,
    } = &node.body
    {
        let src_dur = resolve_binding_f32(&node.bindings, eff_inputs, "source_duration")
            .map(|d| d as f64)
            .or_else(|| eff_inputs.get("source_duration").and_then(Value::as_f64))
            .filter(|&d| d > 0.0);
        let inst_speed = crate::anim::eval_speed_at(&node.anim, local_t, *speed);
        let rel = crate::anim::integrate_speed_curve(&node.anim, local_t, *speed);
        let wrapped = if *loop_media {
            src_dur.map_or(rel, |d| rel.rem_euclid(d))
        } else {
            rel
        };
        let resolved_src = src.resolve(eff_inputs);
        let resolved_asset_id = Uuid::parse_str(resolved_src.trim()).ok().or(*asset_id);
        audio_items.push(AudioMixItem {
            node_id: node.id,
            name: node.name.clone(),
            asset_id: resolved_asset_id,
            src: resolved_src,
            media_time: (*in_point + wrapped).max(0.0),
            speed: inst_speed,
            volume: world_audio_volume,
            pan: world_audio_pan,
            eq: world_audio_eq,
            muted,
            loop_media: *loop_media,
            reversed: false,
            from_video: false,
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
            parent.canvas_size,
            world_audio_volume,
            &node.anim,
            &tr,
            local_t,
            eff_dur,
            muted,
            &node.bindings,
            eff_inputs,
            eff_rich_body,
        );
        if let (
            RonaBody::Video {
                reversed,
                loop_media,
                freeze_frame: None,
                ..
            },
            ResolvedNodeBody::Video {
                asset_id,
                ref src,
                media_time,
                speed,
                volume,
                muted: vid_muted,
                ..
            },
        ) = (&node.body, &resolved_body)
        {
            audio_items.push(AudioMixItem {
                node_id: node.id,
                name: node.name.clone(),
                asset_id: *asset_id,
                src: src.clone(),
                media_time: *media_time,
                speed: *speed,
                volume: *volume,
                pan: world_audio_pan,
                eq: world_audio_eq,
                muted: *vid_muted,
                loop_media: *loop_media,
                reversed: *reversed,
                from_video: true,
            });
        }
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
        audio_volume: world_audio_volume,
        audio_pan: world_audio_pan,
        audio_eq: world_audio_eq,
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
            let active_layout = node
                .layout
                .as_ref()
                .filter(|l| l.direction != LayoutDirection::None);
            let mut layout_memo: HashMap<Uuid, (f32, f32)> = HashMap::new();
            let mut single_iter_w = 0.0_f32;
            let mut single_iter_h = 0.0_f32;
            if active_layout.is_some() {
                for ch in &node.children {
                    if ch.visible {
                        let (cw, ch_h) = node_layout_size_memo(ch, &mut layout_memo);
                        single_iter_w = single_iter_w.max(cw);
                        single_iter_h = single_iter_h.max(ch_h);
                    }
                }
            }
            let repeat_offsets: Option<Vec<(f32, f32)>> = active_layout.map(|layout| {
                let item_sizes: Vec<(f32, f32)> = vec![(single_iter_w, single_iter_h); max_n];
                let (ew, eh) = node_local_explicit_size(node);
                let (auto_w, auto_h) = measure_flex_container(layout, &item_sizes, ew, eh);
                let cw = if ew > 0.0 { ew } else { auto_w };
                let ch = if eh > 0.0 { eh } else { auto_h };
                compute_flex_offsets(layout, &item_sizes, cw, ch)
            });

            for (idx, item_val) in arr.iter().take(max_n).enumerate() {
                let mut item_inputs = eff_inputs.clone();
                item_inputs.insert("item_index".to_string(), Value::from((idx + 1) as u64));
                item_inputs.insert("item_index0".to_string(), Value::from(idx as u64));
                item_inputs.insert("item_count".to_string(), Value::from(max_n as u64));
                item_inputs.insert("is_first".to_string(), Value::Bool(idx == 0));
                item_inputs.insert("is_last".to_string(), Value::Bool(idx + 1 == max_n));
                item_inputs.insert("item".to_string(), item_val.clone());
                if let Some(obj) = item_val.as_object() {
                    for (k, v) in obj {
                        item_inputs.insert(format!("item.{k}"), v.clone());
                    }
                }
                let (dx, dy) = if let Some(ref offs) = repeat_offsets {
                    offs.get(idx).copied().unwrap_or((0.0, 0.0))
                } else if rep.columns > 0 {
                    let col = idx % rep.columns;
                    let row = idx / rep.columns;
                    (rep.step_x * col as f32, rep.step_y * row as f32)
                } else {
                    (rep.step_x * idx as f32, rep.step_y * idx as f32)
                };
                let mut iter_ctx = child_ctx.clone();
                iter_ctx.matrix = child_ctx
                    .matrix
                    .mul(&Mat2D::from_trs(dx, dy, 0.0, 0.0, 0.0, 1.0, 1.0));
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
        let visible_children: Vec<&Rona> = node
            .children
            .iter()
            .filter(|c| {
                resolve_binding_bool(&c.bindings, eff_inputs, "visible").unwrap_or(c.visible)
            })
            .collect();
        let mut layout_memo: HashMap<Uuid, (f32, f32)> = HashMap::new();
        let child_sizes: Vec<(f32, f32)> = visible_children
            .iter()
            .map(|c| node_layout_size_memo(c, &mut layout_memo))
            .collect();
        let (ew, eh) = node_local_explicit_size(node);
        let (auto_w, auto_h) = measure_flex_container(layout, &child_sizes, ew, eh);
        let container_w = if ew > 0.0 { ew } else { auto_w };
        let container_h = if eh > 0.0 { eh } else { auto_h };
        let offsets = compute_flex_offsets(layout, &child_sizes, container_w, container_h);
        for (child, (dx, dy)) in visible_children.into_iter().zip(offsets) {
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

/// Membagi daftar ukuran anak `(cw, ch)` menjadi satu atau lebih baris/kolom flex
/// berdasarkan `layout.direction`, `layout.wrap`, dan batas ruang utama (`max_main_inner`).
fn split_flex_lines(
    layout: &crate::LayoutSpec,
    item_sizes: &[(f32, f32)],
    max_main_inner: Option<f32>,
) -> Vec<(Vec<usize>, f32, f32)> {
    if item_sizes.is_empty() {
        return Vec::new();
    }
    let wrap_limit = if layout.wrap {
        max_main_inner.filter(|&lim| lim > 0.0)
    } else {
        None
    };
    let mut lines: Vec<(Vec<usize>, f32, f32)> = Vec::new();
    let mut cur_indices = Vec::new();
    let mut cur_main = 0.0_f32;
    let mut cur_cross = 0.0_f32;

    for (i, &(cw, ch)) in item_sizes.iter().enumerate() {
        let (item_main, item_cross) = match layout.direction {
            LayoutDirection::Row => (cw, ch),
            LayoutDirection::Column => (ch, cw),
            LayoutDirection::None => (0.0, 0.0),
        };
        let next_main = if cur_indices.is_empty() {
            item_main
        } else {
            cur_main + layout.gap + item_main
        };
        if let Some(lim) = wrap_limit {
            if !cur_indices.is_empty() && next_main > lim {
                lines.push((cur_indices, cur_main, cur_cross));
                cur_indices = vec![i];
                cur_main = item_main;
                cur_cross = item_cross;
                continue;
            }
        }
        cur_indices.push(i);
        cur_main = next_main;
        cur_cross = cur_cross.max(item_cross);
    }
    if !cur_indices.is_empty() {
        lines.push((cur_indices, cur_main, cur_cross));
    }
    lines
}

fn measure_flex_container(
    layout: &crate::LayoutSpec,
    item_sizes: &[(f32, f32)],
    explicit_w: f32,
    explicit_h: f32,
) -> (f32, f32) {
    let [pad_top, pad_right, pad_bottom, pad_left] = layout.padding;
    let max_main_inner = match layout.direction {
        LayoutDirection::Row if explicit_w > 0.0 => Some((explicit_w - pad_left - pad_right).max(0.0)),
        LayoutDirection::Column if explicit_h > 0.0 => Some((explicit_h - pad_top - pad_bottom).max(0.0)),
        _ => None,
    };
    let lines = split_flex_lines(layout, item_sizes, max_main_inner);
    let max_line_main = lines.iter().map(|l| l.1).fold(0.0_f32, f32::max);
    let total_cross: f32 = lines.iter().map(|l| l.2).sum::<f32>()
        + if lines.len() > 1 {
            layout.gap * (lines.len() - 1) as f32
        } else {
            0.0
        };
    match layout.direction {
        LayoutDirection::Row => (
            pad_left + max_line_main + pad_right,
            pad_top + total_cross + pad_bottom,
        ),
        LayoutDirection::Column => (
            pad_left + total_cross + pad_right,
            pad_top + max_line_main + pad_bottom,
        ),
        LayoutDirection::None => (0.0, 0.0),
    }
}

fn compute_flex_offsets(
    layout: &crate::LayoutSpec,
    item_sizes: &[(f32, f32)],
    container_w: f32,
    container_h: f32,
) -> Vec<(f32, f32)> {
    let mut out = vec![(0.0_f32, 0.0_f32); item_sizes.len()];
    if item_sizes.is_empty() || layout.direction == LayoutDirection::None {
        return out;
    }
    let [pad_top, pad_right, pad_bottom, pad_left] = layout.padding;
    let origin_x = -container_w * 0.5;
    let origin_y = -container_h * 0.5;
    let (avail_main, avail_cross_total, pad_main_start, pad_cross_start) = match layout.direction {
        LayoutDirection::Row => (
            (container_w - pad_left - pad_right).max(0.0),
            (container_h - pad_top - pad_bottom).max(0.0),
            pad_left,
            pad_top,
        ),
        LayoutDirection::Column => (
            (container_h - pad_top - pad_bottom).max(0.0),
            (container_w - pad_left - pad_right).max(0.0),
            pad_top,
            pad_left,
        ),
        LayoutDirection::None => (0.0, 0.0, 0.0, 0.0),
    };
    let lines = split_flex_lines(layout, item_sizes, Some(avail_main));
    let multi_line = lines.len() > 1;
    let mut cross_cursor = pad_cross_start;

    for (indices, line_main_with_gaps, line_max_cross) in lines {
        let n = indices.len();
        let line_cross_band = if multi_line {
            line_max_cross
        } else {
            avail_cross_total
        };
        let sum_items_main: f32 = indices
            .iter()
            .map(|&idx| match layout.direction {
                LayoutDirection::Row => item_sizes[idx].0,
                LayoutDirection::Column => item_sizes[idx].1,
                LayoutDirection::None => 0.0,
            })
            .sum();
        let free_with_gaps = (avail_main - line_main_with_gaps).max(0.0);
        let free_no_gaps = (avail_main - sum_items_main).max(0.0);
        let (mut main_cursor, step_gap) = match layout.justify {
            LayoutJustify::Start => (pad_main_start, layout.gap),
            LayoutJustify::Center => (pad_main_start + free_with_gaps * 0.5, layout.gap),
            LayoutJustify::End => (pad_main_start + free_with_gaps, layout.gap),
            LayoutJustify::SpaceBetween => {
                if n > 1 {
                    (pad_main_start, free_no_gaps / (n - 1) as f32)
                } else {
                    (pad_main_start, 0.0)
                }
            }
            LayoutJustify::SpaceAround => {
                if n > 0 {
                    let s = free_no_gaps / n as f32;
                    (pad_main_start + s * 0.5, s)
                } else {
                    (pad_main_start, 0.0)
                }
            }
            LayoutJustify::SpaceEvenly => {
                if n > 0 {
                    let s = free_no_gaps / (n + 1) as f32;
                    (pad_main_start + s, s)
                } else {
                    (pad_main_start, 0.0)
                }
            }
        };

        for idx in indices {
            let (cw, ch) = item_sizes[idx];
            let (child_left, child_top) = match layout.direction {
                LayoutDirection::Row => {
                    let cross = match layout.align {
                        LayoutAlign::Start => cross_cursor,
                        LayoutAlign::Center => cross_cursor + (line_cross_band - ch) * 0.5,
                        LayoutAlign::End => cross_cursor + (line_cross_band - ch),
                    };
                    let pos = (main_cursor, cross);
                    main_cursor += cw + step_gap;
                    pos
                }
                LayoutDirection::Column => {
                    let cross = match layout.align {
                        LayoutAlign::Start => cross_cursor,
                        LayoutAlign::Center => cross_cursor + (line_cross_band - cw) * 0.5,
                        LayoutAlign::End => cross_cursor + (line_cross_band - cw),
                    };
                    let pos = (cross, main_cursor);
                    main_cursor += ch + step_gap;
                    pos
                }
                LayoutDirection::None => (0.0, 0.0),
            };
            out[idx] = (
                origin_x + child_left + cw * 0.5,
                origin_y + child_top + ch * 0.5,
            );
        }
        cross_cursor += line_cross_band + layout.gap;
    }
    out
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
        let mut child_sizes = Vec::new();
        for child in &node.children {
            if !child.visible {
                continue;
            }
            child_sizes.push(node_layout_size_memo(child, memo));
        }
        let (content_w, content_h) = measure_flex_container(layout, &child_sizes, ew, eh);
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

#[allow(clippy::too_many_arguments)]
fn resolve_body(
    body: &RonaBody,
    placement: &crate::RonaPlacement,
    canvas_size: Option<(f32, f32)>,
    world_audio_volume: f32,
    anim: &crate::anim::RonaAnimation,
    tr: &EvalTransform,
    local_t: f64,
    eff_dur: f64,
    eff_muted: bool,
    bindings: &HashMap<String, String>,
    inputs: &HashMap<String, Value>,
    rich_features: &HashMap<String, Option<crate::style::RichTextFeatures>>,
) -> ResolvedNodeBody {
    let ratio_w = resolve_binding_f32(bindings, inputs, "width_ratio")
        .or(placement.width_ratio)
        .and_then(|wr| canvas_size.map(|(cw, _)| (cw * wr).max(0.0)));
    let ratio_h = resolve_binding_f32(bindings, inputs, "height_ratio")
        .or(placement.height_ratio)
        .and_then(|hr| canvas_size.map(|(_, ch)| (ch * hr).max(0.0)));
    match body {
        RonaBody::Empty | RonaBody::Audio { .. } => ResolvedNodeBody::Empty,
        RonaBody::Rect {
            width,
            height,
            corner_radius,
            fill,
            stroke,
        } => ResolvedNodeBody::Rect {
            width: resolve_binding_f32(bindings, inputs, "width")
                .or(ratio_w)
                .unwrap_or(*width),
            height: resolve_binding_f32(bindings, inputs, "height")
                .or(ratio_h)
                .unwrap_or(*height),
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
                max_width: placement.width.or(ratio_w),
                max_height: placement.height.or(ratio_h),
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
                width: resolve_binding_f32(bindings, inputs, "width")
                    .or(ratio_w)
                    .unwrap_or(*width),
                height: resolve_binding_f32(bindings, inputs, "height")
                    .or(ratio_h)
                    .unwrap_or(*height),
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
                width: resolve_binding_f32(bindings, inputs, "width")
                    .or(ratio_w)
                    .unwrap_or(*width),
                height: resolve_binding_f32(bindings, inputs, "height")
                    .or(ratio_h)
                    .unwrap_or(*height),
                fit: *fit,
                media_time,
                speed: inst_speed,
                volume: world_audio_volume,
                muted: eff_muted,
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
            let progress = crate::anim::apply_easing(easing, raw);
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

