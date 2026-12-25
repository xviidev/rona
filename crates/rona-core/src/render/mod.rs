//! Evaluator deterministik & *stateless* (`evaluate_scene` -> `RenderPlan`) untuk Rona Schema v1.

mod eval;
pub mod geometry;
mod layout;
mod matrix;
mod resolve;
mod template;
mod types;
#[cfg(test)]
mod tests;

pub use geometry::Rect2D;
pub use types::{
    AudioMixItem, RenderItem, RenderPlan, ResolvedContent, ResolvedEffect, ResolvedMask,
    ResolvedShadow, ResolvedShapeGeometry, ResolvedStroke, ResolvedStyle, ResolvedTextBackground,
    ResolvedTextDoc, ResolvedTextPath, ResolvedTextSpan, ResolvedTransition, ResolvedWarpMesh,
};

use std::collections::{HashMap, HashSet};

use serde_json::Value;
use uuid::Uuid;

use crate::primitives::Vec2;
use crate::scene::{Scene, Timing};
use crate::script_runtime::{ScriptAssetInfo, ScriptControlMask, ScriptEvalContext, ScriptRuntime};

use eval::{collect_hidden_mask_ids, eval_node, has_any_script, run_scripts_recursive, ParentCtx};
use matrix::Mat2D;

/// Hook opsional untuk mengukur ukuran visual aktual `TextDoc` (mis. lewat `parley` di `rona-render`).
///
/// Jika tidak disuntikkan, evaluator fallback ke estimasi geometris ringan di `rona-core`.
pub trait TextMeasurer {
    fn measure_text(&self, doc: &crate::content::TextDoc, max_width: Option<f32>) -> Vec2;
}

/// Konteks evaluasi eksplisit (*zero global state*).
#[derive(Default)]
pub struct EvalContext<'a> {
    pub inputs: HashMap<String, Value>,
    pub assets: &'a [ScriptAssetInfo],
    pub script_runtime: Option<&'a dyn ScriptRuntime>,
    pub text_measurer: Option<&'a dyn TextMeasurer>,
}

impl<'a> EvalContext<'a> {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn with_inputs(mut self, inputs: HashMap<String, Value>) -> Self {
        self.inputs = inputs;
        self
    }

    pub fn with_assets(mut self, assets: &'a [ScriptAssetInfo]) -> Self {
        self.assets = assets;
        self
    }

    pub fn with_script_runtime(mut self, runtime: &'a dyn ScriptRuntime) -> Self {
        self.script_runtime = Some(runtime);
        self
    }

    pub fn with_text_measurer(mut self, measurer: &'a dyn TextMeasurer) -> Self {
        self.text_measurer = Some(measurer);
        self
    }
}

/// Mengecek apakah node aktif pada `parent_local_t`, dan mengembalikan `(node_local_t, effective_duration)`.
pub fn eval_node_timing(
    timing: &Timing,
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

pub(super) fn format_input_value(val: &Value) -> String {
    match val {
        Value::String(s) => s.clone(),
        Value::Number(n) => n.to_string(),
        Value::Bool(b) => b.to_string(),
        Value::Null => String::new(),
        other => other.to_string(),
    }
}

/// Mencari indeks penutup `}` yang seimbang untuk ekspresi `${...}` (melewati string literal & `{}` bersarang).
fn find_balanced_brace_end(s: &str) -> Option<usize> {
    let bytes = s.as_bytes();
    let mut depth = 1usize;
    let mut quote: Option<u8> = None;
    let mut escaped = false;
    let mut i = 0usize;
    while i < bytes.len() {
        let b = bytes[i];
        if let Some(q) = quote {
            if escaped {
                escaped = false;
            } else if b == b'\\' {
                escaped = true;
            } else if b == q {
                quote = None;
            }
            i += 1;
            continue;
        }
        match b {
            b'"' | b'\'' | b'`' => quote = Some(b),
            b'{' => depth += 1,
            b'}' => {
                depth -= 1;
                if depth == 0 {
                    return Some(i);
                }
            }
            _ => {}
        }
        i += 1;
    }
    None
}

/// Menginterpolasi placeholder template murni JS `${key}`, `${inputs.key}`, `${upper(key)}`,
/// `${lower(key)}`, `${title(key)}`, `${trim(key)}` dari peta `inputs` (mendukung escape `\${`).
pub fn interpolate_template(text: &str, inputs: &HashMap<String, Value>) -> String {
    interpolate_template_with_runtime(text, inputs, None, None, None)
}

/// Menginterpolasi `${...}` dengan fast-path Rust di `template.rs`, lalu fallback read-only ke
/// `ScriptRuntime::eval_text_expr` jika berisi ekspresi JS kompleks (mis. `${Math.round(inputs.harga * 0.8)}`).
pub fn interpolate_template_with_runtime(
    text: &str,
    inputs: &HashMap<String, Value>,
    scene: Option<&Scene>,
    script_runtime: Option<&dyn ScriptRuntime>,
    eval_ctx: Option<&ScriptEvalContext>,
) -> String {
    if !text.contains("${") {
        return text.to_string();
    }
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(start) = rest.find("${") {
        // Cek escape `\${`
        if start > 0 && rest.as_bytes()[start - 1] == b'\\' {
            out.push_str(&rest[..start - 1]);
            out.push_str("${");
            rest = &rest[start + 2..];
            continue;
        }
        out.push_str(&rest[..start]);
        let after = &rest[start + 2..];
        if let Some(end) = find_balanced_brace_end(after) {
            let expr = &after[..end];
            // 1. Fast-path murni Rust (nol overhead JS VM)
            if let Some(val) = template::eval_template_expr(expr, inputs) {
                out.push_str(&val);
            } else if let (Some(rt), Some(sc), Some(ectx)) = (script_runtime, scene, eval_ctx) {
                // 2. Fallback ekspresi JS read-only via ScriptRuntime
                match rt.eval_text_expr(expr, sc, ectx) {
                    Ok(Some(v)) => out.push_str(&format_input_value(&v)),
                    _ => {
                        out.push_str("${");
                        out.push_str(expr);
                        out.push('}');
                    }
                }
            } else {
                out.push_str("${");
                out.push_str(expr);
                out.push('}');
            }
            rest = &after[end + 1..];
        } else {
            out.push_str(&rest[start..]);
            rest = "";
            break;
        }
    }
    out.push_str(rest);
    out
}

/// Evaluasi cepat sebuah `Scene` pada waktu `time` dengan `EvalContext` kosong.
pub fn evaluate_scene_simple(scene: &Scene, time: f64) -> RenderPlan {
    evaluate_scene(scene, time, &EvalContext::default())
}

/// Evaluasi deterministik & *stateless* sebuah `Scene` pada `time` (detik).
pub fn evaluate_scene(scene: &Scene, time: f64, ctx: &EvalContext<'_>) -> RenderPlan {
    evaluate_scene_with_depth(scene, time, ctx, 0)
}

pub(super) fn evaluate_scene_with_depth(
    scene: &Scene,
    time: f64,
    ctx: &EvalContext<'_>,
    base_depth: usize,
) -> RenderPlan {
    if base_depth > crate::validate::MAX_SCENE_DEPTH {
        return RenderPlan {
            time,
            width: scene.width,
            height: scene.height,
            items: Vec::new(),
            audio_items: Vec::new(),
            script_controlled_nodes: HashMap::new(),
        };
    }
    let mut merged_inputs = HashMap::new();
    for def in &scene.inputs {
        merged_inputs.insert(def.key.clone(), def.default_value.clone());
    }
    for (k, v) in &ctx.inputs {
        merged_inputs.insert(k.clone(), v.clone());
    }

    // Jika ada skrip aktif & ScriptRuntime disuntikkan, jalankan pada salinan kerja Scene.
    let mut script_controlled_nodes: HashMap<Uuid, ScriptControlMask> = HashMap::new();
    let owned_scene;
    let active_scene = if let Some(runtime) = ctx.script_runtime {
        if has_any_script(&scene.root) {
            let mut working = scene.clone();
            let sctx = ScriptEvalContext {
                time,
                duration: working.effective_duration().unwrap_or(10.0),
                scene_width: working.width,
                scene_height: working.height,
                fps: working.fps,
                inputs: merged_inputs.clone(),
                assets: ctx.assets.to_vec(),
                current_node_id: None,
                local_time: time,
            };
            run_scripts_recursive(
                &mut working,
                runtime,
                &sctx,
                &mut merged_inputs,
                &mut script_controlled_nodes,
            );
            owned_scene = working;
            &owned_scene
        } else {
            scene
        }
    } else {
        scene
    };

    let scene_size = Vec2::new(active_scene.width as f32, active_scene.height as f32);
    let root_ctx = ParentCtx {
        parent_id: None,
        matrix: Mat2D::identity(),
        opacity: 1.0,
        z_base: 0,
        duration: active_scene.effective_duration(),
        parent_size: scene_size,
        muted: false,
        audio_volume: 1.0,
        audio_pan: 0.0,
        audio_effects: Vec::new(),
        clip_masks: Vec::new(),
    };

    let mut items = Vec::new();
    let mut audio_items = Vec::new();
    let mut mask_hidden: HashSet<Uuid> = HashSet::new();
    collect_hidden_mask_ids(&active_scene.root, base_depth, &mut mask_hidden);

    let text_script_ctx = ctx.script_runtime.map(|_| ScriptEvalContext {
        time,
        duration: active_scene.effective_duration().unwrap_or(10.0),
        scene_width: active_scene.width,
        scene_height: active_scene.height,
        fps: active_scene.fps,
        inputs: merged_inputs.clone(),
        assets: ctx.assets.to_vec(),
        current_node_id: None,
        local_time: time,
    });

    let mut active_masks: HashSet<Uuid> = HashSet::new();
    eval_node(
        active_scene,
        &active_scene.root,
        &active_scene.root,
        &root_ctx,
        time,
        &merged_inputs,
        ctx.text_measurer,
        ctx.script_runtime,
        text_script_ctx.as_ref(),
        &mut items,
        &mut audio_items,
        None,
        base_depth,
        &mut active_masks,
    );

    // Sembunyikan node masker yang tidak menandai `keep_mask_visible`.
    items.retain(|it| !mask_hidden.contains(&it.node_id));

    // Stabilkan urutan berdasarkan z_index (mempertahankan urutan pohon untuk z sama).
    items.sort_by_key(|it| it.z_index);

    RenderPlan {
        time,
        width: active_scene.width,
        height: active_scene.height,
        items,
        audio_items,
        script_controlled_nodes,
    }
}

/// Evaluasi batch untuk data-driven rendering (satu `Scene`, banyak set `inputs`).
pub fn evaluate_batch(
    scene: &Scene,
    time: f64,
    input_sets: &[HashMap<String, Value>],
    assets: &[ScriptAssetInfo],
    script_runtime: Option<&dyn ScriptRuntime>,
) -> Vec<RenderPlan> {
    input_sets
        .iter()
        .map(|inputs| {
            let ctx = EvalContext {
                inputs: inputs.clone(),
                assets,
                script_runtime,
                text_measurer: None,
            };
            evaluate_scene(scene, time, &ctx)
        })
        .collect()
}

