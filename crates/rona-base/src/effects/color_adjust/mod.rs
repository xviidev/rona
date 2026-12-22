use rona_core::{base_id, EffectSpec, ParamValue};

use crate::descriptor::{EffectDescriptor, EffectDomain, ParamSchema};

pub const ID: &str = base_id::EFFECT_COLOR_ADJUST;
pub const WGSL: &str = include_str!("color_adjust.wgsl");

pub fn descriptor() -> EffectDescriptor {
    EffectDescriptor {
        id: ID.into(),
        label: "Color Adjust".into(),
        category: "Color".into(),
        domain: EffectDomain::Visual,
        params: vec![
            ParamSchema::float("exposure", "Exposure", 0.0, -2.0, 2.0, 0.05).with_unit("EV"),
            ParamSchema::float("brightness", "Brightness", 0.0, -1.0, 1.0, 0.01),
            ParamSchema::float("contrast", "Contrast", 0.0, -1.0, 1.0, 0.01),
            ParamSchema::float("saturation", "Saturation", 0.0, -1.0, 1.0, 0.01),
            ParamSchema::float("vibrance", "Vibrance", 0.0, -1.0, 1.0, 0.01),
            ParamSchema::float("temperature", "Temperature", 0.0, -1.0, 1.0, 0.01),
            ParamSchema::float("tint", "Tint", 0.0, -1.0, 1.0, 0.01),
            ParamSchema::float("highlights", "Highlights", 0.0, -1.0, 1.0, 0.01),
            ParamSchema::float("shadows", "Shadows", 0.0, -1.0, 1.0, 0.01),
            ParamSchema::float("whites", "Whites", 0.0, -1.0, 1.0, 0.01),
            ParamSchema::float("blacks", "Blacks", 0.0, -1.0, 1.0, 0.01),
            ParamSchema::float("fade", "Fade", 0.0, 0.0, 1.0, 0.01),
            ParamSchema::float("clarity", "Clarity", 0.0, -1.0, 1.0, 0.01),
            ParamSchema::float("sharpen", "Sharpen", 0.0, 0.0, 1.0, 0.01),
        ],
        requires: Vec::new(),
        shader: None,
        wgsl: Some(WGSL.into()),
        passes: Vec::new(),
        dsp_chain: None,
    }
}

pub fn spec(exposure: f32, contrast: f32, saturation: f32) -> EffectSpec {
    EffectSpec::new(ID)
        .with_param("exposure", ParamValue::Float(exposure))
        .with_param("contrast", ParamValue::Float(contrast))
        .with_param("saturation", ParamValue::Float(saturation))
}
