use rona_core::{base_id, EffectSpec, ParamValue};

use crate::descriptor::{EffectDescriptor, EffectDomain, ParamSchema};

pub const ID: &str = base_id::EFFECT_VIGNETTE;
pub const WGSL: &str = include_str!("vignette.wgsl");

pub fn descriptor() -> EffectDescriptor {
    EffectDescriptor {
        id: ID.into(),
        label: "Vignette".into(),
        category: "Stylize".into(),
        domain: EffectDomain::Visual,
        params: vec![
            ParamSchema::float("intensity", "Intensity", 0.5, 0.0, 1.0, 0.01),
            ParamSchema::float("radius", "Radius", 0.65, 0.1, 1.4, 0.01),
        ],
        requires: Vec::new(),
        shader: None,
        wgsl: Some(WGSL.into()),
        passes: Vec::new(),
        dsp_chain: None,
    }
}

pub fn spec(intensity: f32, radius: f32) -> EffectSpec {
    EffectSpec::new(ID)
        .with_param("intensity", ParamValue::Float(intensity))
        .with_param("radius", ParamValue::Float(radius))
}
