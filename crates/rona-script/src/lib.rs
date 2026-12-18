//! Runtime skrip ECMAScript (`boa_engine`) untuk ekosistem Rona.
//!
//! Mengimplementasikan [`rona_core::ScriptRuntime`] menggunakan Boa 0.20 tanpa
//! menambah dependensi engine JS ke `rona-core`.

mod helpers;
mod host;

#[cfg(test)]
mod tests;

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use boa_engine::property::Attribute;
use boa_engine::{js_string, Context, JsValue, Source};
use rona_core::{Rona, ScriptEvalContext, ScriptRuntime, ScriptRuntimeOutput};
use serde_json::Value;

use helpers::{js_to_json, json_to_js, register_helpers};
use host::{register_rona_api, BridgeHolder, BridgeState};

/// Batasan sandbox eksekusi ECMAScript untuk mencegah infinite loop / stack overflow.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ScriptLimits {
    pub max_loop_iters: u64,
    pub max_recursion: usize,
    pub max_stack_size: usize,
}

impl Default for ScriptLimits {
    fn default() -> Self {
        Self {
            max_loop_iters: 50_000,
            max_recursion: 64,
            max_stack_size: 10 * 1024,
        }
    }
}

/// Implementasi `rona_core::ScriptRuntime` berbasis Boa ECMAScript Engine.
#[derive(Debug, Clone)]
pub struct BoaScriptRuntime {
    limits: ScriptLimits,
}

impl Default for BoaScriptRuntime {
    fn default() -> Self {
        Self::new()
    }
}

impl BoaScriptRuntime {
    pub fn new() -> Self {
        Self {
            limits: ScriptLimits::default(),
        }
    }

    pub fn with_limits(limits: ScriptLimits) -> Self {
        Self { limits }
    }

    fn execute_phase(
        &self,
        source: &str,
        root: &mut Rona,
        eval_ctx: &ScriptEvalContext,
        is_init: bool,
        allow_top_level_mutations: bool,
    ) -> Result<(ScriptRuntimeOutput, Value), String> {
        let mut boa_ctx = Context::default();
        let limits = boa_ctx.runtime_limits_mut();
        limits.set_loop_iteration_limit(self.limits.max_loop_iters);
        limits.set_recursion_limit(self.limits.max_recursion);
        limits.set_stack_size_limit(self.limits.max_stack_size);

        let duration = if eval_ctx.duration > 0.0 {
            eval_ctx.duration
        } else {
            root.timing
                .duration
                .or_else(|| root.effective_duration())
                .unwrap_or(0.0)
        };
        let progress = if duration > 0.0 {
            (eval_ctx.time / duration).clamp(0.0, 1.0)
        } else {
            0.0
        };

        let bridge = Rc::new(RefCell::new(BridgeState {
            root: root.clone(),
            eval_ctx: eval_ctx.clone(),
            _is_init: is_init,
            mutations_enabled: allow_top_level_mutations,
            overrides: HashMap::new(),
            logs: Vec::new(),
            inputs_registered: 0,
            mutations_applied: 0,
        }));

        boa_ctx.insert_data(BridgeHolder {
            inner: bridge.clone(),
        });

        register_helpers(&mut boa_ctx).map_err(|e| format!("Init helpers error: {e}"))?;
        register_rona_api(&mut boa_ctx, &bridge).map_err(|e| format!("Init rona API error: {e}"))?;

        boa_ctx
            .register_global_property(js_string!("t"), eval_ctx.time, Attribute::all())
            .map_err(|e| e.to_string())?;
        boa_ctx
            .register_global_property(js_string!("duration"), duration, Attribute::all())
            .map_err(|e| e.to_string())?;
        boa_ctx
            .register_global_property(js_string!("progress"), progress, Attribute::all())
            .map_err(|e| e.to_string())?;
        boa_ctx
            .register_global_property(
                js_string!("fps"),
                f64::from(eval_ctx.fps.max(1)),
                Attribute::all(),
            )
            .map_err(|e| e.to_string())?;
        boa_ctx
            .register_global_property(
                js_string!("width"),
                f64::from(eval_ctx.canvas_width),
                Attribute::all(),
            )
            .map_err(|e| e.to_string())?;
        boa_ctx
            .register_global_property(
                js_string!("height"),
                f64::from(eval_ctx.canvas_height),
                Attribute::all(),
            )
            .map_err(|e| e.to_string())?;

        for inp in &root.inputs {
            let v = eval_ctx
                .inputs
                .get(&inp.key)
                .unwrap_or(&inp.default_value);
            if let Ok(jv) = json_to_js(v, &mut boa_ctx) {
                let _ = boa_ctx.register_global_property(
                    js_string!(inp.key.clone()),
                    jv,
                    Attribute::all(),
                );
            }
        }
        for (k, v) in &eval_ctx.inputs {
            if let Ok(jv) = json_to_js(v, &mut boa_ctx) {
                let _ = boa_ctx.register_global_property(js_string!(k.clone()), jv, Attribute::all());
            }
        }

        let baseline_keys: HashSet<String> = boa_ctx
            .global_object()
            .own_property_keys(&mut boa_ctx)
            .unwrap_or_default()
            .into_iter()
            .map(|k| k.to_string())
            .collect();

        let last_val = boa_ctx
            .eval(Source::from_bytes(source.as_bytes()))
            .map_err(|e| format!("ECMAScript error: {e}"))?;

        let global = boa_ctx.global_object();
        let entry_name = if is_init { "init" } else { "render" };
        let entry_val = global
            .get(js_string!(entry_name), &mut boa_ctx)
            .map_err(|e| format!("Lookup {entry_name} error: {e}"))?;

        let mut ret_val = last_val;
        if let Some(entry_fn) = entry_val.as_callable() {
            bridge.borrow_mut().mutations_enabled = true;
            ret_val = entry_fn
                .call(&JsValue::undefined(), &[], &mut boa_ctx)
                .map_err(|e| format!("{entry_name}() error: {e}"))?;
        }

        let json_ret = js_to_json(&ret_val, &mut boa_ctx).unwrap_or(Value::Null);

        // Tangkap variabel global baru yang dideklarasikan skrip (mis. top-level `var total = ...`)
        let after_keys = global
            .own_property_keys(&mut boa_ctx)
            .unwrap_or_default();
        for key in after_keys {
            let k_str = key.to_string();
            if baseline_keys.contains(&k_str) {
                continue;
            }
            if let Ok(v) = global.get(key, &mut boa_ctx) {
                if v.is_callable() || v.is_undefined() {
                    continue;
                }
                if let Ok(jv) = js_to_json(&v, &mut boa_ctx) {
                    bridge.borrow_mut().overrides.entry(k_str).or_insert(jv);
                }
            }
        }

        // Jika `render()` mengembalikan objek, gabungkan propertinya sebagai overrides
        if let Value::Object(map) = &json_ret {
            let mut b = bridge.borrow_mut();
            for (k, v) in map {
                b.overrides.insert(k.clone(), v.clone());
            }
        }

        let state = bridge.borrow();
        *root = state.root.clone();
        let out = ScriptRuntimeOutput {
            overrides: state.overrides.clone(),
            inputs_registered: state.inputs_registered,
            mutations_applied: state.mutations_applied,
            logs: state.logs.clone(),
        };
        Ok((out, json_ret))
    }
}

impl ScriptRuntime for BoaScriptRuntime {
    fn engine_name(&self) -> &'static str {
        "boa-ecmascript"
    }

    fn run_init(
        &self,
        source: &str,
        root: &mut Rona,
        ctx: &ScriptEvalContext,
    ) -> Result<ScriptRuntimeOutput, String> {
        let (out, _) = self.execute_phase(source, root, ctx, true, false)?;
        Ok(out)
    }

    fn run_eval(
        &self,
        source: &str,
        root: &mut Rona,
        ctx: &ScriptEvalContext,
    ) -> Result<ScriptRuntimeOutput, String> {
        let (out, _) = self.execute_phase(source, root, ctx, false, false)?;
        Ok(out)
    }
}

/// Evaluasi skrip ECMAScript standalone terhadap `inputs` dan kembalikan output + override global.
pub fn eval_script(
    source: &str,
    inputs: &HashMap<String, Value>,
) -> Result<ScriptRuntimeOutput, String> {
    let mut root = Rona::new("ScriptScratch", rona_core::RonaBody::Empty);
    let ctx = ScriptEvalContext {
        time: 0.0,
        duration: 0.0,
        canvas_width: 1080,
        canvas_height: 1920,
        fps: 30,
        inputs: inputs.clone(),
        assets: Vec::new(),
    };
    let rt = BoaScriptRuntime::new();
    let (out, _) = rt.execute_phase(source, &mut root, &ctx, false, true)?;
    Ok(out)
}

/// Evaluasi ekspresi tunggal ECMAScript dan kembalikan nilainya sebagai `serde_json::Value`.
pub fn eval_expr(expr: &str, inputs: &HashMap<String, Value>) -> Result<Value, String> {
    let mut root = Rona::new("ExprScratch", rona_core::RonaBody::Empty);
    let ctx = ScriptEvalContext {
        time: 0.0,
        duration: 0.0,
        canvas_width: 1080,
        canvas_height: 1920,
        fps: 30,
        inputs: inputs.clone(),
        assets: Vec::new(),
    };
    let rt = BoaScriptRuntime::new();
    let (_, val) = rt.execute_phase(expr, &mut root, &ctx, false, true)?;
    Ok(val)
}
