use rona_core::{base_id, EffectSpec, ParamValue};

use crate::descriptor::{EffectDescriptor, EffectDomain, ParamSchema};

pub const ID: &str = base_id::EFFECT_BLUR;
pub const WGSL: &str = include_str!("blur.wgsl");

pub fn descriptor() -> EffectDescriptor {
    EffectDescriptor {
        id: ID.into(),
        label: "Gaussian Blur".into(),
        category: "Blur".into(),
        domain: EffectDomain::Visual,
        params: vec![ParamSchema::float("radius", "Radius", 12.0, 0.0, 128.0, 0.5).with_unit("px")],
        requires: Vec::new(),
        shader: None,
        wgsl: Some(WGSL.into()),
        passes: Vec::new(),
        dsp_chain: None,
    }
}

pub fn spec(radius: f32) -> EffectSpec {
    EffectSpec::new(ID).with_param("radius", ParamValue::Float(radius.max(0.0)))
}
