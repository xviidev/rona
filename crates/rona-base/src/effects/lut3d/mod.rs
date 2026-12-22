use rona_core::{base_id, EffectSpec, ParamValue};

use crate::descriptor::{EffectDescriptor, EffectDomain, ParamSchema};

pub const ID: &str = base_id::EFFECT_LUT_3D;
pub const WGSL: &str = include_str!("lut3d.wgsl");

pub fn descriptor() -> EffectDescriptor {
    EffectDescriptor {
        id: ID.into(),
        label: "3D LUT".into(),
        category: "Color".into(),
        domain: EffectDomain::Visual,
        params: vec![
            ParamSchema::string("asset_rel_path", "LUT File (.cube)", ""),
            ParamSchema::float("intensity", "Intensity", 1.0, 0.0, 1.0, 0.01),
        ],
        requires: Vec::new(),
        shader: None,
        wgsl: Some(WGSL.into()),
        passes: Vec::new(),
        dsp_chain: None,
    }
}

pub fn spec(asset_rel_path: impl Into<String>, intensity: f32) -> EffectSpec {
    EffectSpec::new(ID)
        .with_param("asset_rel_path", ParamValue::String(asset_rel_path.into()))
        .with_param("intensity", ParamValue::Float(intensity.clamp(0.0, 1.0)))
}
