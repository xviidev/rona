use rona_core::{base_id, Color, EffectSpec, ParamValue};

use crate::descriptor::{EffectDescriptor, EffectDomain, ParamSchema};

pub const ID: &str = base_id::EFFECT_CHROMA_KEY;
pub const WGSL: &str = include_str!("chroma_key.wgsl");

pub fn descriptor() -> EffectDescriptor {
    EffectDescriptor {
        id: ID.into(),
        label: "Chroma Key".into(),
        category: "Keying".into(),
        domain: EffectDomain::Visual,
        params: vec![
            ParamSchema::color("color", "Key Color", "#00FF00"),
            ParamSchema::float("similarity", "Similarity", 0.35, 0.0, 1.0, 0.01),
            ParamSchema::float("smoothness", "Smoothness", 0.1, 0.0, 1.0, 0.01),
            ParamSchema::float("spill", "Spill Suppression", 0.2, 0.0, 1.0, 0.01),
        ],
        requires: Vec::new(),
        shader: None,
        wgsl: Some(WGSL.into()),
        passes: Vec::new(),
        dsp_chain: None,
    }
}

pub fn spec(color: impl Into<Color>, similarity: f32, smoothness: f32, spill: f32) -> EffectSpec {
    EffectSpec::new(ID)
        .with_param("color", ParamValue::Color(color.into()))
        .with_param("similarity", ParamValue::Float(similarity))
        .with_param("smoothness", ParamValue::Float(smoothness))
        .with_param("spill", ParamValue::Float(spill))
}
