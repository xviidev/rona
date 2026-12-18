//! Unified effect & transition registry for `rona-render` (`base:*` and `vendor:*`).
//!
//! `rona-render` does not hardcode closed effect enums in `rona-core`. Instead, `EffectRegistry`
//! loads descriptors and WGSL shaders from `rona-base` (and any external `vendor:*` plugins via
//! the exact same API) and lowers `ResolvedEffect` / `ResolvedTransition` into GPU execution ops.

use crate::provider::AssetStore;
use rona_base::{EffectCatalog, EffectDescriptor, EffectDomain, TransitionDescriptor};
use rona_core::{Color, ParamValue, ResolvedEffect, ResolvedTransition, ShaderSource};
use std::collections::HashMap;

/// Internal GPU effect pass lowered from `ResolvedEffect` + `EffectRegistry`.
/// Keeps `rona-core` free of closed filter enums while retaining accelerated GPU fast paths
/// for standard `base:*` effects and generic WGSL compute execution for any `base:*` / `vendor:*`.
#[derive(Debug, Clone)]
pub(crate) enum GpuEffectOp {
    Brightness { delta: f32 },
    Contrast { factor: f32 },
    Saturation { factor: f32 },
    ColorTint { color: Color, amount: f32 },
    Vignette { intensity: f32, radius: f32 },
    Pixelate { size: f32 },
    HueRotate { deg: f32 },
    Blur { radius: f32 },
    MotionBlur { angle_deg: f32, distance: f32 },
    Sharpen { amount: f32 },
    ChromaticAberration { offset: f32, angle_deg: f32 },
    Noise { amount: f32, monochrome: bool },
    Glow { color: Color, radius: f32, intensity: f32 },
    ColorAdjust {
        exposure: f32,
        contrast: f32,
        saturation: f32,
        temperature: f32,
        tint: f32,
        highlights: f32,
        shadows: f32,
        fade: f32,
    },
    ChromaKey {
        color: Color,
        similarity: f32,
        smoothness: f32,
        spill: f32,
    },
    Lut3D {
        asset_rel_path: String,
        intensity: f32,
    },
    /// Generic WGSL compute shader pass for any `base:*` or `vendor:*` effect.
    CustomShader {
        wgsl: String,
        mix: f32,
        extra: [f32; 16],
    },
}

/// Internal GPU transition pass lowered from `ResolvedTransition` + `EffectRegistry`.
#[derive(Debug, Clone)]
pub(crate) enum GpuTransitionOp {
    /// Accelerated built-in `transition.wgsl` op (`kind_id`: 0..=8).
    Native {
        kind_id: u32,
        direction_deg: f32,
    },
    /// Generic WGSL transition shader (`base:*` override or `vendor:*` plugin).
    CustomWgsl {
        wgsl: String,
        direction_deg: f32,
        extra: [f32; 16],
    },
}

/// Registry of visual effects and transitions for a `RenderContext` session.
///
/// Built-in `base:*` definitions from `rona-base` and third-party `vendor:*` plugins
/// use the exact same registration API (`register_effect`, `register_transition`, `register_catalog`).
#[derive(Debug, Clone)]
pub struct EffectRegistry {
    catalog: EffectCatalog,
    /// Tracks IDs explicitly registered or overridden by the caller so custom WGSL overrides
    /// take precedence over accelerated built-in fast paths.
    custom_overrides: std::collections::HashSet<String>,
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
            catalog: EffectCatalog::new(),
            custom_overrides: std::collections::HashSet::new(),
        }
    }

    /// Creates a registry pre-populated with all standard `base:*` effects and transitions from `rona-base`.
    pub fn with_base() -> Self {
        Self {
            catalog: rona_base::default_catalog(),
            custom_overrides: std::collections::HashSet::new(),
        }
    }

    /// Registers a single `base:*` or `vendor:*` visual/audio effect descriptor.
    /// If an existing `base:*` ID is re-registered with custom WGSL, the custom shader takes precedence.
    pub fn register_effect(&mut self, desc: EffectDescriptor) {
        self.custom_overrides.insert(desc.id.clone());
        self.catalog.register_effect(desc);
    }

    /// Registers a single `base:*` or `vendor:*` transition descriptor.
    pub fn register_transition(&mut self, desc: TransitionDescriptor) {
        self.custom_overrides.insert(desc.id.clone());
        self.catalog.register_transition(desc);
    }

    /// Registers every effect and transition from a catalog (e.g. a third-party `vendor:*` plugin pack).
    pub fn register_catalog(&mut self, catalog: &EffectCatalog) {
        for desc in catalog.list_effects() {
            self.register_effect(desc.clone());
        }
        for desc in catalog.list_transitions() {
            self.register_transition(desc.clone());
        }
    }

    /// Returns the underlying `EffectCatalog` (for Tauri / inspector UI auto-generation).
    pub fn catalog(&self) -> &EffectCatalog {
        &self.catalog
    }

    pub fn get_effect(&self, id: &str) -> Option<&EffectDescriptor> {
        self.catalog.get_effect(id)
    }

    pub fn get_transition(&self, id: &str) -> Option<&TransitionDescriptor> {
        self.catalog.get_transition(id)
    }

    /// Resolves a `ResolvedEffect` into one or more GPU execution ops.
    /// Audio-domain effects (`base:audio/*` or `EffectDomain::Audio`) return empty ops for the visual renderer.
    pub(crate) fn resolve_effect_ops(
        &self,
        effect: &ResolvedEffect,
        assets: &AssetStore<'_>,
        file_loader: impl Fn(&str) -> Option<String>,
    ) -> Vec<GpuEffectOp> {
        // Ignore audio-domain effects in the visual GPU pipeline.
        if effect.id.starts_with("base:audio/") || effect.id.starts_with("vendor:audio/") {
            return Vec::new();
        }
        if let Some(desc) = self.catalog.get_effect(&effect.id) {
            if desc.domain == EffectDomain::Audio {
                return Vec::new();
            }
        }

        // 1. Explicit per-node inline or asset WGSL shader always wins (unless it's a pure base:*
        //    carrying its own default WGSL from `default_spec()` and not overridden).
        let is_overridden = self.custom_overrides.contains(&effect.id);
        let inline_or_asset_wgsl = effect.shader.as_ref().and_then(|src| {
            resolve_shader_source(src, assets, &file_loader)
        });

        // 2. If not overridden and no custom non-default shader was attached, use accelerated
        //    multi-pass / native GPU fast paths for standard `base:*` visual effects.
        if !is_overridden {
            let descriptor_wgsl = self
                .catalog
                .get_effect(&effect.id)
                .and_then(|d| d.wgsl.as_deref());
            let has_custom_override_shader = match (&inline_or_asset_wgsl, descriptor_wgsl) {
                (Some(src), Some(default_src)) => src.trim() != default_src.trim(),
                (Some(_), None) => true,
                (None, _) => false,
            };
            if !has_custom_override_shader {
                if let Some(ops) = lower_accelerated_base_effect(effect) {
                    return ops;
                }
            }
        }

        // 3. Generic WGSL compute shader path (identical for `base:*` and `vendor:*`).
        let wgsl = inline_or_asset_wgsl.or_else(|| {
            self.catalog
                .get_effect(&effect.id)
                .and_then(|d| d.wgsl.clone())
        });
        if let Some(wgsl) = wgsl {
            let mix = param_f32(&effect.params, "mix", 1.0).clamp(0.0, 1.0);
            if mix > 0.004 {
                let extra = pack_params(self.catalog.get_effect(&effect.id), &effect.params);
                return vec![GpuEffectOp::CustomShader { wgsl, mix, extra }];
            }
        }
        Vec::new()
    }

    /// Resolves a `ResolvedTransition` into a `GpuTransitionOp`.
    pub(crate) fn resolve_transition(
        &self,
        tr: &ResolvedTransition,
        assets: &AssetStore<'_>,
        file_loader: impl Fn(&str) -> Option<String>,
    ) -> GpuTransitionOp {
        let direction_deg = param_f32(&tr.params, "direction_deg", 0.0);
        let is_overridden = self.custom_overrides.contains(&tr.id);
        let inline_or_asset_wgsl = tr
            .shader
            .as_ref()
            .and_then(|src| resolve_shader_source(src, assets, &file_loader));

        if !is_overridden {
            let descriptor_wgsl = self
                .catalog
                .get_transition(&tr.id)
                .and_then(|d| d.wgsl.as_deref());
            let has_custom_override_shader = match (&inline_or_asset_wgsl, descriptor_wgsl) {
                (Some(src), Some(default_src)) => src.trim() != default_src.trim(),
                (Some(_), None) => true,
                (None, _) => false,
            };
            if !has_custom_override_shader {
                if let Some(kind_id) = native_transition_kind_id(&tr.id) {
                    return GpuTransitionOp::Native {
                        kind_id,
                        direction_deg,
                    };
                }
            }
        }

        if let Some(wgsl) = inline_or_asset_wgsl.or_else(|| {
            self.catalog
                .get_transition(&tr.id)
                .and_then(|d| d.wgsl.clone())
        }) {
            let mut extra = pack_transition_params(self.catalog.get_transition(&tr.id), &tr.params);
            if extra[0] == 0.0 && direction_deg != 0.0 {
                extra[0] = direction_deg;
            }
            return GpuTransitionOp::CustomWgsl {
                wgsl,
                direction_deg,
                extra,
            };
        }

        // Graceful fallback: crossfade (kind_id = 0)
        GpuTransitionOp::Native {
            kind_id: 0,
            direction_deg,
        }
    }
}

fn resolve_shader_source(
    src: &ShaderSource,
    assets: &AssetStore<'_>,
    file_loader: &impl Fn(&str) -> Option<String>,
) -> Option<String> {
    match src {
        ShaderSource::Wgsl { code: wgsl } if !wgsl.trim().is_empty() => Some(wgsl.clone()),
        ShaderSource::File { path } if !path.trim().is_empty() => assets
            .bundled_asset(path)
            .and_then(|b| std::str::from_utf8(b).ok())
            .map(ToOwned::to_owned)
            .or_else(|| file_loader(path)),
        _ => None,
    }
}

fn native_transition_kind_id(id: &str) -> Option<u32> {
    match id {
        "base:crossfade" | "base:dissolve" | "base:blur" => Some(0),
        "base:dip_to_black" => Some(1),
        "base:dip_to_white" => Some(2),
        "base:wipe" => Some(3),
        "base:slide" => Some(4),
        "base:push" => Some(5),
        "base:zoom_in" => Some(6),
        "base:zoom_out" => Some(7),
        "base:glitch" => Some(8),
        _ => None,
    }
}

fn lower_accelerated_base_effect(effect: &ResolvedEffect) -> Option<Vec<GpuEffectOp>> {
    let p = &effect.params;
    match effect.id.as_str() {
        "base:blur" => {
            let radius = param_f32(p, "radius", 8.0);
            Some(vec![GpuEffectOp::Blur { radius }])
        }
        "base:color_adjust" => Some(vec![GpuEffectOp::ColorAdjust {
            exposure: param_f32(p, "exposure", 0.0),
            contrast: param_f32(p, "contrast", 1.0),
            saturation: param_f32(p, "saturation", 1.0),
            temperature: param_f32(p, "temperature", 0.0),
            tint: param_f32(p, "tint", 0.0),
            highlights: param_f32(p, "highlights", 0.0),
            shadows: param_f32(p, "shadows", 0.0),
            fade: param_f32(p, "fade", 0.0),
        }]),
        "base:chroma_key" => Some(vec![GpuEffectOp::ChromaKey {
            color: param_color(p, "color", "#00FF00"),
            similarity: param_f32(p, "similarity", 0.35),
            smoothness: param_f32(p, "smoothness", 0.1),
            spill: param_f32(p, "spill", 0.25),
        }]),
        "base:vignette" => Some(vec![GpuEffectOp::Vignette {
            intensity: param_f32(p, "intensity", 0.35),
            radius: param_f32(p, "radius", 0.7),
        }]),
        "base:lut3d" => Some(vec![GpuEffectOp::Lut3D {
            asset_rel_path: param_str(p, "asset", ""),
            intensity: param_f32(p, "intensity", 1.0),
        }]),
        "base:brightness" => Some(vec![GpuEffectOp::Brightness {
            delta: param_f32(p, "delta", 0.0),
        }]),
        "base:contrast" => Some(vec![GpuEffectOp::Contrast {
            factor: param_f32(p, "factor", 1.0),
        }]),
        "base:saturation" => Some(vec![GpuEffectOp::Saturation {
            factor: param_f32(p, "factor", 1.0),
        }]),
        "base:color_tint" => Some(vec![GpuEffectOp::ColorTint {
            color: param_color(p, "color", "#FFFFFF"),
            amount: param_f32(p, "amount", 0.5),
        }]),
        "base:pixelate" => Some(vec![GpuEffectOp::Pixelate {
            size: param_f32(p, "size", 8.0),
        }]),
        "base:hue_rotate" => Some(vec![GpuEffectOp::HueRotate {
            deg: param_f32(p, "deg", 0.0),
        }]),
        "base:motion_blur" => Some(vec![GpuEffectOp::MotionBlur {
            angle_deg: param_f32(p, "angle_deg", 0.0),
            distance: param_f32(p, "distance", 8.0),
        }]),
        "base:sharpen" => Some(vec![GpuEffectOp::Sharpen {
            amount: param_f32(p, "amount", 0.5),
        }]),
        "base:chromatic_aberration" => Some(vec![GpuEffectOp::ChromaticAberration {
            offset: param_f32(p, "offset", 2.0),
            angle_deg: param_f32(p, "angle_deg", 0.0),
        }]),
        "base:noise" => Some(vec![GpuEffectOp::Noise {
            amount: param_f32(p, "amount", 0.1),
            monochrome: param_bool(p, "monochrome", true),
        }]),
        "base:glow" => Some(vec![GpuEffectOp::Glow {
            color: param_color(p, "color", "#FFFFFF"),
            radius: param_f32(p, "radius", 12.0),
            intensity: param_f32(p, "intensity", 0.6),
        }]),
        _ => None,
    }
}

pub(crate) fn param_f32(params: &HashMap<String, ParamValue>, key: &str, default: f32) -> f32 {
    match params.get(key) {
        Some(ParamValue::Float(v)) => *v,
        Some(ParamValue::Int(v)) => *v as f32,
        _ => default,
    }
}

fn param_bool(params: &HashMap<String, ParamValue>, key: &str, default: bool) -> bool {
    match params.get(key) {
        Some(ParamValue::Bool(v)) => *v,
        _ => default,
    }
}

fn param_str(params: &HashMap<String, ParamValue>, key: &str, default: &str) -> String {
    match params.get(key) {
        Some(ParamValue::String(s)) => s.clone(),
        _ => default.to_string(),
    }
}

fn param_color(params: &HashMap<String, ParamValue>, key: &str, default_hex: &str) -> Color {
    match params.get(key) {
        Some(ParamValue::Color(c)) => c.clone(),
        Some(ParamValue::String(s)) => Color::hex(s),
        _ => Color::hex(default_hex),
    }
}

fn pack_value(val: &ParamValue, extra: &mut [f32; 16], idx: &mut usize) {
    match val {
        ParamValue::Float(v) if *idx < 16 => {
            extra[*idx] = *v;
            *idx += 1;
        }
        ParamValue::Int(v) if *idx < 16 => {
            extra[*idx] = *v as f32;
            *idx += 1;
        }
        ParamValue::Bool(b) if *idx < 16 => {
            extra[*idx] = if *b { 1.0 } else { 0.0 };
            *idx += 1;
        }
        ParamValue::Vec2(v) if *idx + 2 <= 16 => {
            extra[*idx] = v.x;
            extra[*idx + 1] = v.y;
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

fn pack_params(
    desc: Option<&EffectDescriptor>,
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
