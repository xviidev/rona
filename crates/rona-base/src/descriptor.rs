//! Metadata deskriptor seragam untuk efek (`base:*` & `vendor:*`), transisi, dan preset animasi.
//!
//! Deskriptor ini dapat langsung diserialisasi ke JSON untuk membentuk UI Inspector otomatis
//! di controller eksternal (Tauri, React, Svelte, CLI, maupun MCP) tanpa hardcode slider.

use std::collections::HashMap;

use rona_core::{EffectSpec, ParamValue, ShaderSource, TransitionSpec};
use serde::{Deserialize, Serialize};

/// Domain target eksekusi efek.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EffectDomain {
    Visual,
    Audio,
}

/// Skema satu parameter efek/transisi untuk validasi & auto-UI Inspector.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ParamSchema {
    pub key: String,
    pub label: String,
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
            default: ParamValue::Color(rona_core::Color::hex(hex)),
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

/// Deskriptor lengkap sebuah efek (`base:*` maupun `vendor:*`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EffectDescriptor {
    pub id: String,
    pub label: String,
    pub category: String,
    pub domain: EffectDomain,
    pub params: Vec<ParamSchema>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub requires: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wgsl: Option<String>,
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
    pub params: Vec<ParamSchema>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wgsl: Option<String>,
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

/// Katalog terpusat yang dapat menampung efek/transisi `base:*` sekaligus ekstensi `vendor:*`.
#[derive(Debug, Clone, Default)]
pub struct EffectCatalog {
    effects: HashMap<String, EffectDescriptor>,
    transitions: HashMap<String, TransitionDescriptor>,
}

impl EffectCatalog {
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
}
