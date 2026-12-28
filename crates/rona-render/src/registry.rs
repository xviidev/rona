//! Unified effect & transition registry for `rona-render` (`base:*`, `user:*`, and `vendor:*`).
//!
//! Zero special cases for `base:*`: built-in packages from `rona-base` and external user/3rd-party
//! packages share the exact same `rona-core` descriptor contract (`ShaderPassSpec` + `.wgsl`)
//! and execute through the exact same generic GPU pipeline.

use crate::provider::AssetStore;
use rona_core::{
    PackageCatalog, EffectDescriptor, EffectDomain, ParamValue, PassInput, ResolvedEffect,
    ResolvedTransition, ShaderPassSpec, ShaderSource, TransitionDescriptor,
};
use std::collections::HashMap;
use std::sync::Arc;

/// Decoded RGBA8 image asset bound to a `PassInput::Asset(key)` slot on the GPU.
#[derive(Debug, Clone)]
pub(crate) struct ResolvedAssetTexture {
    pub(crate) cache_key: u64,
    pub(crate) width: u32,
    pub(crate) height: u32,
    pub(crate) rgba: Arc<[u8]>,
}

/// Generic GPU effect pass lowered from `ResolvedEffect` + `EffectRegistry`.
#[derive(Debug, Clone)]
pub(crate) enum GpuEffectOp {
    /// Generic single-pass WGSL compute shader (legacy 1-pass or inline node shader).
    CustomShader {
        wgsl: String,
        mix: f32,
        extra: [f32; 16],
    },
    /// Generic 1..N pass declarative WGSL render graph (`ShaderPassSpec`) with HDR / scale / asset inputs.
    MultiPassShader {
        passes: Vec<ShaderPassSpec>,
        mix: f32,
        extra: [f32; 16],
        asset_textures: HashMap<String, ResolvedAssetTexture>,
    },
}


impl GpuEffectOp {
    /// Builds a generic multi-pass GPU blur op directly from the `base:blur` package in `rona-base`.
    /// Used internally by text drop-shadows, vector shadows, and mask feathering without hardcoding WGSL.
    pub(crate) fn blur_op(radius: f32) -> Self {
        static BLUR_PASSES: std::sync::OnceLock<Vec<ShaderPassSpec>> = std::sync::OnceLock::new();
        let passes = BLUR_PASSES
            .get_or_init(|| {
                rona_base::default_catalog()
                    .get_effect("base:blur")
                    .map(|d| d.passes.clone())
                    .unwrap_or_default()
            })
            .clone();
        let mut extra = [0.0f32; 16];
        extra[0] = radius;
        Self::MultiPassShader {
            passes,
            mix: 1.0,
            extra,
            asset_textures: HashMap::new(),
        }
    }
}

/// Generic GPU transition pass lowered from `ResolvedTransition` + `EffectRegistry`.
#[derive(Debug, Clone)]
pub(crate) enum GpuTransitionOp {
    /// Generic single-pass WGSL transition shader (legacy 1-pass or inline transition shader).
    CustomWgsl {
        wgsl: String,
        direction_deg: f32,
        extra: [f32; 16],
    },
    /// Generic 1..N pass declarative WGSL transition graph (`ShaderPassSpec`).
    MultiPassWgsl {
        passes: Vec<ShaderPassSpec>,
        direction_deg: f32,
        extra: [f32; 16],
        asset_textures: HashMap<String, ResolvedAssetTexture>,
    },
}

/// Registry of visual effects and transitions for a `RenderContext` session.
///
/// Built-in `base:*` definitions from `rona-base` and third-party `vendor:*` plugins
/// use the exact same registration API and execution path with zero special treatment.
#[derive(Debug, Clone)]
pub struct EffectRegistry {
    catalog: PackageCatalog,
}

impl Default for EffectRegistry {
    fn default() -> Self {
        Self::with_base()
    }
}

impl EffectRegistry {
    /// Creates an empty microkernel registry with zero pre-registered effects.
    pub fn empty() -> Self {
        Self {
            catalog: PackageCatalog::new(),
        }
    }

    /// Creates a registry pre-populated with all standard `base:*` packages from `rona-base`.
    pub fn with_base() -> Self {
        Self {
            catalog: rona_base::default_catalog(),
        }
    }

    /// Registers a single `base:*` or `vendor:*` visual/audio effect descriptor.
    pub fn register_effect(&mut self, desc: EffectDescriptor) {
        self.catalog.register_effect(desc);
    }

    /// Registers a single `base:*` or `vendor:*` transition descriptor.
    pub fn register_transition(&mut self, desc: TransitionDescriptor) {
        self.catalog.register_transition(desc);
    }

    /// Registers every effect, transition, and animation from a catalog.
    pub fn register_catalog(&mut self, catalog: &PackageCatalog) {
        for desc in catalog.list_effects() {
            self.register_effect(desc.clone());
        }
        for desc in catalog.list_transitions() {
            self.register_transition(desc.clone());
        }
        for desc in catalog.list_animations() {
            self.catalog.register_animation(desc.clone());
        }
    }

    /// Returns the underlying `PackageCatalog` (for Tauri / inspector UI auto-generation).
    pub fn catalog(&self) -> &PackageCatalog {
        &self.catalog
    }

    pub fn get_effect(&self, id: &str) -> Option<&EffectDescriptor> {
        self.catalog.get_effect(id)
    }

    pub fn get_transition(&self, id: &str) -> Option<&TransitionDescriptor> {
        self.catalog.get_transition(id)
    }

    /// Resolves a `ResolvedEffect` into generic GPU execution ops.
    /// Audio-domain effects (`EffectDomain::Audio`) return empty ops for the visual renderer.
    pub(crate) fn resolve_effect_ops(
        &self,
        effect: &ResolvedEffect,
        assets: &AssetStore<'_>,
        px_scale: f32,
        file_loader: impl Fn(&str) -> Option<String>,
    ) -> Vec<GpuEffectOp> {
        if effect.id.starts_with("base:audio/") || effect.id.starts_with("vendor:audio/") {
            return Vec::new();
        }
        let desc = self.catalog.get_effect(&effect.id);
        if desc.is_some_and(|d| d.domain == EffectDomain::Audio) {
            return Vec::new();
        }

        let mix = param_f32(&effect.params, "mix", 1.0).clamp(0.0, 1.0);
        if mix <= 0.004 {
            return Vec::new();
        }

        let inline_or_asset_wgsl = effect
            .shader
            .as_ref()
            .and_then(|src| resolve_shader_source(src, assets, &file_loader));

        // 1. Prefer declarative `passes` from catalog unless the node attached a distinct inline shader.
        if let Some(d) = desc {
            if !d.passes.is_empty() {
                let has_distinct_inline = match (&inline_or_asset_wgsl, d.wgsl.as_deref()) {
                    (Some(src), Some(default_src)) => src.trim() != default_src.trim(),
                    (Some(_), None) => true,
                    (None, _) => false,
                };
                if !has_distinct_inline {
                    let extra = pack_params(Some(d), &effect.params, px_scale);
                    let asset_textures =
                        resolve_pass_asset_textures(&d.passes, &effect.params, assets);
                    return vec![GpuEffectOp::MultiPassShader {
                        passes: d.passes.clone(),
                        mix,
                        extra,
                        asset_textures,
                    }];
                }
            }
        }

        // 2. Fallback to single-pass WGSL (inline node shader or single-pass package `wgsl`).
        if let Some(wgsl) = inline_or_asset_wgsl.or_else(|| desc.and_then(|d| d.wgsl.clone())) {
            let extra = pack_params(desc, &effect.params, px_scale);
            return vec![GpuEffectOp::CustomShader { wgsl, mix, extra }];
        }

        Vec::new()
    }

    /// Resolves a `ResolvedTransition` into a generic `GpuTransitionOp`.
    pub(crate) fn resolve_transition(
        &self,
        tr: &ResolvedTransition,
        assets: &AssetStore<'_>,
        file_loader: impl Fn(&str) -> Option<String>,
    ) -> GpuTransitionOp {
        let direction_deg = param_f32(&tr.params, "direction_deg", 0.0);
        let desc = self.catalog.get_transition(&tr.id);
        let inline_or_asset_wgsl = tr
            .shader
            .as_ref()
            .and_then(|src| resolve_shader_source(src, assets, &file_loader));

        if let Some(d) = desc {
            if !d.passes.is_empty() {
                let has_distinct_inline = match (&inline_or_asset_wgsl, d.wgsl.as_deref()) {
                    (Some(src), Some(default_src)) => src.trim() != default_src.trim(),
                    (Some(_), None) => true,
                    (None, _) => false,
                };
                if !has_distinct_inline {
                    let mut extra = pack_transition_params(Some(d), &tr.params);
                    if extra[0] == 0.0 && direction_deg != 0.0 {
                        extra[0] = direction_deg;
                    }
                    let asset_textures =
                        resolve_pass_asset_textures(&d.passes, &tr.params, assets);
                    return GpuTransitionOp::MultiPassWgsl {
                        passes: d.passes.clone(),
                        direction_deg,
                        extra,
                        asset_textures,
                    };
                }
            }
        }

        if let Some(wgsl) = inline_or_asset_wgsl.or_else(|| desc.and_then(|d| d.wgsl.clone())) {
            let mut extra = pack_transition_params(desc, &tr.params);
            if extra[0] == 0.0 && direction_deg != 0.0 {
                extra[0] = direction_deg;
            }
            return GpuTransitionOp::CustomWgsl {
                wgsl,
                direction_deg,
                extra,
            };
        }

        // Graceful fallback: crossfade package from catalog if available, otherwise minimal inline crossfade.
        if let Some(cf) = self.catalog.get_transition("base:crossfade") {
            if !cf.passes.is_empty() {
                return GpuTransitionOp::MultiPassWgsl {
                    passes: cf.passes.clone(),
                    direction_deg,
                    extra: [0.0; 16],
                    asset_textures: HashMap::new(),
                };
            }
        }
        GpuTransitionOp::CustomWgsl {
            wgsl: FALLBACK_CROSSFADE_WGSL.to_string(),
            direction_deg,
            extra: [0.0; 16],
        }
    }
}

const FALLBACK_CROSSFADE_WGSL: &str = r#"
@group(0) @binding(0) var tex_a: texture_2d<f32>;
@group(0) @binding(1) var tex_b: texture_2d<f32>;
@group(0) @binding(2) var dst_tex: texture_storage_2d<rgba8unorm, write>;
@group(0) @binding(3) var<uniform> params: vec4<f32>;
@compute @workgroup_size(8, 8, 1)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    let dims = textureDimensions(tex_a);
    if (gid.x >= dims.x || gid.y >= dims.y) { return; }
    let c = vec2<i32>(i32(gid.x), i32(gid.y));
    textureStore(dst_tex, c, mix(textureLoad(tex_a, c, 0), textureLoad(tex_b, c, 0), clamp(params.x, 0.0, 1.0)));
}
"#;

fn resolve_shader_source(
    src: &ShaderSource,
    assets: &AssetStore<'_>,
    file_loader: &impl Fn(&str) -> Option<String>,
) -> Option<String> {
    match src {
        ShaderSource::Wgsl { code } if !code.trim().is_empty() => Some(code.clone()),
        ShaderSource::File { path } if !path.trim().is_empty() => assets
            .bundled_asset(path)
            .and_then(|b| std::str::from_utf8(b).ok())
            .map(ToOwned::to_owned)
            .or_else(|| {
                assets
                    .resolve_local_path(path)
                    .and_then(|p| p.to_str().and_then(file_loader))
            }),
        _ => None,
    }
}

fn resolve_pass_asset_textures(
    passes: &[ShaderPassSpec],
    params: &HashMap<String, ParamValue>,
    assets: &AssetStore<'_>,
) -> HashMap<String, ResolvedAssetTexture> {
    use std::hash::{Hash, Hasher};

    let mut out = HashMap::new();
    for pass in passes {
        for inp in &pass.inputs {
            let PassInput::Asset(param_key) = inp else {
                continue;
            };
            if out.contains_key(param_key) {
                continue;
            }
            let Some(ParamValue::String(rel_path)) = params.get(param_key) else {
                continue;
            };
            let trimmed = rel_path.trim();
            if trimmed.is_empty() {
                continue;
            }
            let bytes_owned: Option<Vec<u8>> = assets
                .bundled_asset(trimmed)
                .map(|b| b.to_vec())
                .or_else(|| {
                    assets
                        .resolve_local_path(trimmed)
                        .and_then(|p| std::fs::read(p).ok())
                });
            let Some(bytes) = bytes_owned else {
                continue;
            };
            if let Ok(img) = image::load_from_memory(&bytes) {
                let rgba = img.to_rgba8();
                let (w, h) = rgba.dimensions();
                if w > 0 && h > 0 {
                    let mut hasher = std::collections::hash_map::DefaultHasher::new();
                    trimmed.hash(&mut hasher);
                    w.hash(&mut hasher);
                    h.hash(&mut hasher);
                    bytes.len().hash(&mut hasher);
                    out.insert(
                        param_key.clone(),
                        ResolvedAssetTexture {
                            cache_key: hasher.finish(),
                            width: w,
                            height: h,
                            rgba: Arc::from(rgba.into_raw()),
                        },
                    );
                }
            }
        }
    }
    out
}

fn param_f32(params: &HashMap<String, ParamValue>, key: &str, default: f32) -> f32 {
    match params.get(key) {
        Some(ParamValue::Float(v)) => *v,
        Some(ParamValue::Int(v)) => *v as f32,
        _ => default,
    }
}

fn pack_value_scaled(val: &ParamValue, extra: &mut [f32; 16], idx: &mut usize, scale: f32) {
    match val {
        ParamValue::Float(v) if *idx < 16 => {
            extra[*idx] = *v * scale;
            *idx += 1;
        }
        ParamValue::Int(v) if *idx < 16 => {
            extra[*idx] = (*v as f32) * scale;
            *idx += 1;
        }
        ParamValue::Bool(b) if *idx < 16 => {
            extra[*idx] = if *b { 1.0 } else { 0.0 };
            *idx += 1;
        }
        ParamValue::Vec2(v) if *idx + 2 <= 16 => {
            extra[*idx] = v.x * scale;
            extra[*idx + 1] = v.y * scale;
            *idx += 2;
        }
        ParamValue::Vec4(v) if *idx + 4 <= 16 => {
            extra[*idx..*idx + 4].copy_from_slice(v);
            *idx += 4;
        }
        ParamValue::Color(c) if *idx + 4 <= 16 => {
            if let Some([r, g, b, a]) = c.to_rgba8() {
                extra[*idx] = r as f32 / 255.0;
                extra[*idx + 1] = g as f32 / 255.0;
                extra[*idx + 2] = b as f32 / 255.0;
                extra[*idx + 3] = a as f32 / 255.0;
                *idx += 4;
            }
        }
        _ => {}
    }
}

fn pack_value(val: &ParamValue, extra: &mut [f32; 16], idx: &mut usize) {
    pack_value_scaled(val, extra, idx, 1.0);
}

fn pack_params(
    desc: Option<&EffectDescriptor>,
    params: &HashMap<String, ParamValue>,
    px_scale: f32,
) -> [f32; 16] {
    let mut extra = [0.0_f32; 16];
    let mut idx = 0usize;
    let safe_scale = if px_scale.is_finite() && px_scale > 0.0 {
        px_scale
    } else {
        1.0
    };
    if let Some(d) = desc {
        for schema in &d.params {
            let val = params.get(&schema.key).unwrap_or(&schema.default);
            let s = if schema.unit.as_deref() == Some("px") {
                safe_scale
            } else {
                1.0
            };
            pack_value_scaled(val, &mut extra, &mut idx, s);
        }
        return extra;
    }
    let mut keys: Vec<&String> = params.keys().collect();
    keys.sort();
    for k in keys {
        if let Some(v) = params.get(k) {
            pack_value(v, &mut extra, &mut idx);
        }
    }
    extra
}

fn pack_transition_params(
    desc: Option<&TransitionDescriptor>,
    params: &HashMap<String, ParamValue>,
) -> [f32; 16] {
    let mut extra = [0.0_f32; 16];
    let mut idx = 0usize;
    if let Some(d) = desc {
        for schema in &d.params {
            let val = params.get(&schema.key).unwrap_or(&schema.default);
            pack_value(val, &mut extra, &mut idx);
        }
        return extra;
    }
    let mut keys: Vec<&String> = params.keys().collect();
    keys.sort();
    for k in keys {
        if let Some(v) = params.get(k) {
            pack_value(v, &mut extra, &mut idx);
        }
    }
    extra
}
