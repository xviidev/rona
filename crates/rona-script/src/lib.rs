//! Runtime skrip ECMAScript v1 (`boa_engine`) berbasis **`scene` DOM Tree** (Evetry / Rona Studio).
//!
//! Fitur performa:
//! - `ScriptSession` persisten per-thread (`thread_local!`) sehingga `boa_engine::Context`
//!   dan seluruh helper hanya diinisialisasi **sekali per thread** (bukan per frame).
//! - Kompilasi skrip & ekspresi `${...}` di-cache langsung di dalam objek JS ter-root GC
//!   (`__evetry_fn_cache`) berdasarkan hash sumber, sehingga 100% aman dari koleksi GC Boa.
//! - Zero `Scene::clone()` pada hot-path `run_eval` menggunakan `std::mem::swap`.
//! - Evaluasi ekspresi teks `${...}` berjalan dalam mode **read-only** (`mutations_enabled = false`).

mod helpers;
mod host;
mod host_ext;
pub mod manifest;
mod selector;

#[cfg(test)]
mod tests;

use std::cell::RefCell;
use std::collections::hash_map::DefaultHasher;
use std::collections::{HashMap, HashSet};
use std::hash::{Hash, Hasher};
use std::mem::ManuallyDrop;
use std::rc::Rc;

use boa_engine::object::builtins::JsFunction;
use boa_engine::object::ObjectInitializer;
use boa_engine::property::PropertyKey;
use boa_engine::{js_string, Context, JsObject, JsString, JsValue, Source};
use rona_core::{Scene, ScriptEvalContext, ScriptRuntime, ScriptRuntimeOutput};
use serde_json::Value;
use uuid::Uuid;

use helpers::{js_to_json, json_to_js, register_helpers, seed_from_eval};
pub use manifest::{
    build_script_catalog, validate_script_syntax, ScriptCatalog, ScriptEffectDoc, ScriptParamDoc,
    ScriptSymbolDoc, ScriptTransitionDoc, ScriptValidationResult,
};
use host::{
    build_inputs_object, build_node_proxy, build_scene_root_object, BridgeHolder, BridgeState,
};

const MAX_FN_CACHE_ENTRIES: usize = 512;
/// Batas maksimum ukuran teks sumber skrip (512 KiB) untuk mencegah kelelahan memori parser.
const MAX_SCRIPT_SOURCE_BYTES: usize = 512 * 1024;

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

/// Sesi VM persisten per-thread (1 Boa Context + cache fungsi ter-compile di dalam heap JS ter-root).
struct ScriptSession {
    ctx: Context,
    bridge: Rc<RefCell<BridgeState>>,
    fn_cache: JsObject,
    cache_len: usize,
    initial_globals: HashSet<JsString>,
}

impl ScriptSession {
    fn new() -> Result<Self, String> {
        let mut ctx = Context::default();
        let bridge = Rc::new(RefCell::new(BridgeState::default()));
        ctx.insert_data(BridgeHolder {
            inner: bridge.clone(),
        });
        register_helpers(&mut ctx).map_err(|e| format!("Init helpers error: {e}"))?;
        // Bekukan objek global bersama agar skrip tidak dapat meracuni sesi berikutnya di thread yang sama.
        ctx.eval(Source::from_bytes(
            b"Object.freeze(Math); Object.freeze(JSON); Object.freeze(ease); Object.freeze(console);",
        ))
        .map_err(|e| format!("Freeze intrinsics error: {e}"))?;

        let mut initial_globals = HashSet::new();
        if let Ok(keys) = ctx.global_object().own_property_keys(&mut ctx) {
            for k in keys {
                if let PropertyKey::String(s) = k {
                    initial_globals.insert(s);
                }
            }
        }
        let fn_cache = ObjectInitializer::new(&mut ctx).build();
        Ok(Self {
            ctx,
            bridge,
            fn_cache,
            cache_len: 0,
            initial_globals,
        })
    }

    fn scrub_global_leaks(&mut self) {
        let global = self.ctx.global_object();
        if let Ok(keys) = global.own_property_keys(&mut self.ctx) {
            for k in keys {
                if let PropertyKey::String(ref s) = k {
                    if !self.initial_globals.contains(s) {
                        let _ = global.delete_property_or_throw(k, &mut self.ctx);
                    }
                }
            }
        }
    }

    fn apply_limits(&mut self, limits: ScriptLimits) {
        let rl = self.ctx.runtime_limits_mut();
        rl.set_loop_iteration_limit(limits.max_loop_iters);
        rl.set_recursion_limit(limits.max_recursion);
        rl.set_stack_size_limit(limits.max_stack_size);
    }

    fn hash_key(tag: u8, source: &str) -> String {
        let mut h = DefaultHasher::new();
        tag.hash(&mut h);
        source.hash(&mut h);
        format!("k_{tag}_{:016x}", h.finish())
    }

    fn get_cached_fn(&mut self, key: &str) -> Option<JsFunction> {
        let entry = self.fn_cache.get(js_string!(key), &mut self.ctx).ok()?;
        let obj = entry.as_object()?;
        JsFunction::from_object(obj.clone())
    }

    fn put_cached_fn(&mut self, key: &str, func: &JsFunction) {
        if self.cache_len >= MAX_FN_CACHE_ENTRIES {
            self.fn_cache = ObjectInitializer::new(&mut self.ctx).build();
            self.cache_len = 0;
        }
        let _ = self
            .fn_cache
            .set(js_string!(key), func.clone(), false, &mut self.ctx);
        self.cache_len += 1;
    }

    fn get_or_compile_script(&mut self, source: &str) -> Result<JsFunction, String> {
        if source.len() > MAX_SCRIPT_SOURCE_BYTES {
            return Err(format!(
                "Ukuran skrip melebihi batas maksimum ({MAX_SCRIPT_SOURCE_BYTES} byte)"
            ));
        }
        let key = Self::hash_key(1, source);
        if let Some(f) = self.get_cached_fn(&key) {
            return Ok(f);
        }
        let wrapped = format!(
            "(function(scene, node, inputs, t, localTime, duration, progress, fps) {{\n\
             \"use strict\";\n\
             {source}\n\
             if (typeof onSetup === \"function\") {{ onSetup(scene); }}\n\
             if (typeof onFrame === \"function\") {{ return onFrame(scene, t); }}\n\
             return undefined;\n\
             }})"
        );
        let val = self
            .ctx
            .eval(Source::from_bytes(wrapped.as_bytes()))
            .map_err(|e| format!("Compile script error: {e}"))?;
        let obj = val
            .as_object()
            .ok_or_else(|| "Compiled script bukan fungsi".to_string())?;
        let func = JsFunction::from_object(obj.clone())
            .ok_or_else(|| "Compiled script gagal dikonversi ke JsFunction".to_string())?;

        self.put_cached_fn(&key, &func);
        Ok(func)
    }

    fn get_or_compile_expr(&mut self, expr: &str) -> Result<JsFunction, String> {
        if expr.len() > MAX_SCRIPT_SOURCE_BYTES {
            return Err(format!(
                "Ukuran ekspresi melebihi batas maksimum ({MAX_SCRIPT_SOURCE_BYTES} byte)"
            ));
        }
        let key = Self::hash_key(2, expr);
        if let Some(f) = self.get_cached_fn(&key) {
            return Ok(f);
        }
        let wrapped = format!(
            "(function(scene, node, inputs, t, localTime, duration, progress, fps) {{\n\
             return ({expr});\n\
             }})"
        );
        let val = self
            .ctx
            .eval(Source::from_bytes(wrapped.as_bytes()))
            .map_err(|e| format!("Compile expr error: {e}"))?;
        let obj = val
            .as_object()
            .ok_or_else(|| "Compiled expr bukan fungsi".to_string())?;
        let func = JsFunction::from_object(obj.clone())
            .ok_or_else(|| "Compiled expr gagal dikonversi ke JsFunction".to_string())?;

        self.put_cached_fn(&key, &func);
        Ok(func)
    }
}

// `ManuallyDrop` mencegah race urutan destruktor TLS antara `boa_gc` internal dan `ScriptSession`
// saat worker thread keluar.
thread_local! {
    static THREAD_SESSION: RefCell<Option<ManuallyDrop<ScriptSession>>> = const { RefCell::new(None) };
}

fn with_session<R>(
    limits: ScriptLimits,
    f: impl FnOnce(&mut ScriptSession) -> Result<R, String>,
) -> Result<R, String> {
    THREAD_SESSION.with(|cell| {
        let mut slot = cell.borrow_mut();
        if slot.is_none() {
            *slot = Some(ManuallyDrop::new(ScriptSession::new()?));
        }
        let session = slot.as_mut().expect("ScriptSession initialized");
        session.apply_limits(limits);
        f(session)
    })
}

/// Implementasi `rona_core::ScriptRuntime` v1 berbasis Boa ECMAScript Engine (`scene` DOM Tree).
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
}

impl ScriptRuntime for BoaScriptRuntime {
    fn engine_name(&self) -> &'static str {
        "boa-ecmascript-scene-dom-v1"
    }

    fn run_eval(
        &self,
        source: &str,
        scene: &mut Scene,
        eval_ctx: &ScriptEvalContext,
    ) -> Result<ScriptRuntimeOutput, String> {
        if source.trim().is_empty() {
            return Ok(ScriptRuntimeOutput::default());
        }

        with_session(self.limits, |session| {
            let func = session.get_or_compile_script(source)?;

            let duration = if eval_ctx.duration > 0.0 {
                eval_ctx.duration
            } else {
                scene.effective_duration().unwrap_or(0.0)
            };
            let progress = if duration > 0.0 {
                (eval_ctx.time / duration).clamp(0.0, 1.0)
            } else {
                0.0
            };
            let local_time = if eval_ctx.current_node_id.is_some() {
                eval_ctx.local_time
            } else {
                eval_ctx.time
            };

            // Zero Scene::clone(): tukar `scene` masuk ke BridgeState untuk durasi pemanggilan ini.
            {
                let mut b = session.bridge.borrow_mut();
                std::mem::swap(&mut b.scene, scene);
                b.detached_nodes.clear();
                b.eval_ctx = eval_ctx.clone();
                b.rng_state = seed_from_eval(eval_ctx);
                b.read_masks.clear();
                b.controlled_nodes.clear();
                b.mutations_enabled = true;
                b.overrides.clear();
                b.logs.clear();
                b.mutations_applied = 0;
                b.created_nodes_count = 0;
            }

            // Siapkan argumen skrip. Jika gagal, `scene` WAJIB ditukar kembali ke pemanggil;
            // tanpa ini dokumen pemanggil akan tergantikan scene kosong.
            let prepared = (|| -> Result<[JsValue; 8], String> {
                let scene_obj = build_scene_root_object(&mut session.ctx)
                    .map_err(|e| format!("Build scene object error: {e}"))?;
                let inputs_obj = build_inputs_object(&mut session.ctx)
                    .map_err(|e| format!("Build inputs object error: {e}"))?;
                let node_val = if let Some(ref nid) = eval_ctx.current_node_id {
                    if let Ok(uuid) = Uuid::parse_str(nid) {
                        JsValue::from(build_node_proxy(uuid, &mut session.ctx))
                    } else {
                        JsValue::null()
                    }
                } else {
                    let root_id = session.bridge.borrow().scene.root.id;
                    JsValue::from(build_node_proxy(root_id, &mut session.ctx))
                };
                Ok([
                    JsValue::from(scene_obj),
                    node_val,
                    JsValue::from(inputs_obj),
                    JsValue::from(eval_ctx.time),
                    JsValue::from(local_time),
                    JsValue::from(duration),
                    JsValue::from(progress),
                    JsValue::from(f64::from(eval_ctx.fps.max(1))),
                ])
            })();
            let args = match prepared {
                Ok(args) => args,
                Err(e) => {
                    let mut b = session.bridge.borrow_mut();
                    std::mem::swap(&mut b.scene, scene);
                    b.detached_nodes.clear();
                    return Err(e);
                }
            };

            let call_res = func.call(&JsValue::undefined(), &args, &mut session.ctx);
            session.scrub_global_leaks();

            // Selalu tukar `scene` kembali ke pemanggil sebelum mengembalikan Result.
            let (mut overrides, mutations_applied, logs, controlled_nodes) = {
                let mut b = session.bridge.borrow_mut();
                std::mem::swap(&mut b.scene, scene);
                b.detached_nodes.clear();
                (
                    std::mem::take(&mut b.overrides),
                    b.mutations_applied,
                    std::mem::take(&mut b.logs),
                    std::mem::take(&mut b.controlled_nodes),
                )
            };

            let ret_val = call_res.map_err(|e| format!("Runtime script error: {e}"))?;
            if let Ok(Value::Object(map)) = js_to_json(&ret_val, &mut session.ctx) {
                for (k, v) in map {
                    overrides.insert(k, v);
                }
            }

            Ok(ScriptRuntimeOutput {
                overrides,
                mutations_applied,
                logs,
                controlled_nodes,
            })
        })
    }

    fn eval_text_expr(
        &self,
        expr: &str,
        scene: &Scene,
        eval_ctx: &ScriptEvalContext,
    ) -> Result<Option<Value>, String> {
        let trimmed = expr.trim();
        if trimmed.is_empty() {
            return Ok(None);
        }

        with_session(self.limits, |session| {
            let func = session.get_or_compile_expr(trimmed)?;

            let duration = if eval_ctx.duration > 0.0 {
                eval_ctx.duration
            } else {
                scene.effective_duration().unwrap_or(0.0)
            };
            let progress = if duration > 0.0 {
                (eval_ctx.time / duration).clamp(0.0, 1.0)
            } else {
                0.0
            };
            let local_time = if eval_ctx.current_node_id.is_some() {
                eval_ctx.local_time
            } else {
                eval_ctx.time
            };

            {
                let mut b = session.bridge.borrow_mut();
                b.scene = scene.clone();
                b.detached_nodes.clear();
                b.eval_ctx = eval_ctx.clone();
                b.rng_state = seed_from_eval(eval_ctx);
                b.read_masks.clear();
                b.controlled_nodes.clear();
                b.mutations_enabled = false; // Read-only untuk ekspresi inline ${...}
                b.overrides.clear();
                b.logs.clear();
                b.mutations_applied = 0;
                b.created_nodes_count = 0;
            }

            let scene_obj = build_scene_root_object(&mut session.ctx)
                .map_err(|e| format!("Build scene object error: {e}"))?;
            let inputs_obj = build_inputs_object(&mut session.ctx)
                .map_err(|e| format!("Build inputs object error: {e}"))?;
            let node_val = if let Some(ref nid) = eval_ctx.current_node_id {
                if let Ok(uuid) = Uuid::parse_str(nid) {
                    JsValue::from(build_node_proxy(uuid, &mut session.ctx))
                } else {
                    JsValue::null()
                }
            } else {
                JsValue::from(build_node_proxy(scene.root.id, &mut session.ctx))
            };

            let args = [
                JsValue::from(scene_obj),
                node_val,
                JsValue::from(inputs_obj),
                JsValue::from(eval_ctx.time),
                JsValue::from(local_time),
                JsValue::from(duration),
                JsValue::from(progress),
                JsValue::from(f64::from(eval_ctx.fps.max(1))),
            ];

            let ret = func
                .call(&JsValue::undefined(), &args, &mut session.ctx);
            session.scrub_global_leaks();
            let ret = ret.map_err(|e| format!("Eval expr error: {e}"))?;
            if ret.is_undefined() {
                return Ok(None);
            }
            let json_val = js_to_json(&ret, &mut session.ctx)
                .map_err(|e| format!("Convert expr result error: {e}"))?;
            Ok(Some(json_val))
        })
    }
}

/// Evaluasi satu ekspresi ECMAScript ringan dengan peta `inputs` (juga diekspos sebagai variabel langsung).
pub fn eval_expr(expr: &str, inputs: &HashMap<String, Value>) -> Result<Value, String> {
    with_session(ScriptLimits::default(), |session| {
        let mut keys: Vec<&String> = inputs.keys().collect();
        keys.sort();
        let params: Vec<String> = keys
            .iter()
            .filter(|k| {
                !k.is_empty()
                    && k.chars()
                        .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '$')
            })
            .map(|k| (*k).clone())
            .collect();

        let wrapped = if params.is_empty() {
            format!("(function(inputs) {{ return ({expr}); }})")
        } else {
            format!(
                "(function(inputs, {}) {{ return ({expr}); }})",
                params.join(", ")
            )
        };

        let val = session
            .ctx
            .eval(Source::from_bytes(wrapped.as_bytes()))
            .map_err(|e| format!("Compile expr error: {e}"))?;
        let obj = val
            .as_object()
            .ok_or_else(|| "Compiled expr bukan fungsi".to_string())?;
        let func = JsFunction::from_object(obj.clone())
            .ok_or_else(|| "Compiled expr gagal dikonversi ke JsFunction".to_string())?;

        let inputs_map: serde_json::Map<String, Value> = inputs
            .iter()
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect();
        let mut args = Vec::with_capacity(1 + params.len());
        args.push(
            json_to_js(&Value::Object(inputs_map), &mut session.ctx)
                .map_err(|e| e.to_string())?,
        );
        for p in &params {
            let v = inputs.get(p).unwrap_or(&Value::Null);
            args.push(json_to_js(v, &mut session.ctx).map_err(|e| e.to_string())?);
        }

        let res = func.call(&JsValue::undefined(), &args, &mut session.ctx);
        session.scrub_global_leaks();
        let res = res.map_err(|e| format!("Eval expr error: {e}"))?;
        js_to_json(&res, &mut session.ctx).map_err(|e| format!("Convert expr error: {e}"))
    })
}

/// Evaluasi skrip mandiri dengan `Scene` kosong dan peta `inputs`.
pub fn eval_script(
    source: &str,
    inputs: &HashMap<String, Value>,
) -> Result<ScriptRuntimeOutput, String> {
    let rt = BoaScriptRuntime::new();
    let mut scene = Scene::new("ScriptSandbox", 1920, 1080, 30);
    let ctx = ScriptEvalContext {
        time: 0.0,
        duration: 10.0,
        scene_width: 1920,
        scene_height: 1080,
        fps: 30,
        inputs: inputs.clone(),
        assets: Vec::new(),
        current_node_id: None,
        local_time: 0.0,
    };
    rt.run_eval(source, &mut scene, &ctx)
}

/// Menghapus cache kompilasi pada thread saat ini (opsional untuk pengujian).
pub fn clear_thread_script_cache() {
    THREAD_SESSION.with(|cell| {
        if let Some(session) = cell.borrow_mut().as_mut() {
            session.fn_cache = ObjectInitializer::new(&mut session.ctx).build();
            session.cache_len = 0;
        }
    });
}
