use rona_core::base_id;

use crate::descriptor::{EffectDescriptor, EffectDomain, ParamSchema};

pub fn motion_blur_descriptor() -> EffectDescriptor {
    EffectDescriptor {
        id: base_id::EFFECT_MOTION_BLUR.into(),
        label: "Motion Blur".into(),
        category: "Blur".into(),
        domain: EffectDomain::Visual,
        params: vec![
            ParamSchema::float("distance", "Distance", 8.0, 0.0, 64.0, 0.5).with_unit("px"),
            ParamSchema::float("angle_deg", "Angle", 0.0, 0.0, 360.0, 1.0).with_unit("deg"),
        ],
        requires: Vec::new(),
        shader: None,
        wgsl: None,
        passes: Vec::new(),
        dsp_chain: None,
    }
}

pub fn glow_descriptor() -> EffectDescriptor {
    EffectDescriptor {
        id: base_id::EFFECT_GLOW.into(),
        label: "Glow".into(),
        category: "Stylize".into(),
        domain: EffectDomain::Visual,
        params: vec![
            ParamSchema::color("color", "Glow Color", "#FFFFFF"),
            ParamSchema::float("radius", "Radius", 12.0, 0.0, 64.0, 0.5).with_unit("px"),
            ParamSchema::float("intensity", "Intensity", 0.6, 0.0, 2.0, 0.02),
        ],
        requires: Vec::new(),
        shader: None,
        wgsl: None,
        passes: Vec::new(),
        dsp_chain: None,
    }
}

pub fn pixelate_descriptor() -> EffectDescriptor {
    EffectDescriptor {
        id: base_id::EFFECT_PIXELATE.into(),
        label: "Pixelate".into(),
        category: "Stylize".into(),
        domain: EffectDomain::Visual,
        params: vec![
            ParamSchema::float("size", "Block Size", 8.0, 1.0, 64.0, 1.0).with_unit("px"),
        ],
        requires: Vec::new(),
        shader: None,
        wgsl: None,
        passes: Vec::new(),
        dsp_chain: None,
    }
}

pub fn chromatic_aberration_descriptor() -> EffectDescriptor {
    EffectDescriptor {
        id: base_id::EFFECT_CHROMATIC_ABERRATION.into(),
        label: "Chromatic Aberration".into(),
        category: "Stylize".into(),
        domain: EffectDomain::Visual,
        params: vec![
            ParamSchema::float("offset", "Offset", 2.0, 0.0, 24.0, 0.25).with_unit("px"),
            ParamSchema::float("angle_deg", "Angle", 0.0, 0.0, 360.0, 1.0).with_unit("deg"),
        ],
        requires: Vec::new(),
        shader: None,
        wgsl: None,
        passes: Vec::new(),
        dsp_chain: None,
    }
}

pub fn noise_descriptor() -> EffectDescriptor {
    EffectDescriptor {
        id: base_id::EFFECT_NOISE.into(),
        label: "Film Grain / Noise".into(),
        category: "Stylize".into(),
        domain: EffectDomain::Visual,
        params: vec![
            ParamSchema::float("amount", "Amount", 0.1, 0.0, 1.0, 0.01),
            ParamSchema::bool("monochrome", "Monochrome", true),
        ],
        requires: Vec::new(),
        shader: None,
        wgsl: None,
        passes: Vec::new(),
        dsp_chain: None,
    }
}

pub fn sharpen_descriptor() -> EffectDescriptor {
    EffectDescriptor {
        id: "base:sharpen".into(),
        label: "Sharpen".into(),
        category: "Blur".into(),
        domain: EffectDomain::Visual,
        params: vec![
            ParamSchema::float("amount", "Amount", 0.5, 0.0, 2.0, 0.05),
        ],
        requires: Vec::new(),
        shader: None,
        wgsl: None,
        passes: Vec::new(),
        dsp_chain: None,
    }
}

pub fn hue_rotate_descriptor() -> EffectDescriptor {
    EffectDescriptor {
        id: "base:hue_rotate".into(),
        label: "Hue Rotate".into(),
        category: "Color".into(),
        domain: EffectDomain::Visual,
        params: vec![
            ParamSchema::float("deg", "Hue", 0.0, -180.0, 180.0, 1.0).with_unit("deg"),
        ],
        requires: Vec::new(),
        shader: None,
        wgsl: None,
        passes: Vec::new(),
        dsp_chain: None,
    }
}

pub fn color_tint_descriptor() -> EffectDescriptor {
    EffectDescriptor {
        id: "base:color_tint".into(),
        label: "Color Tint".into(),
        category: "Color".into(),
        domain: EffectDomain::Visual,
        params: vec![
            ParamSchema::color("color", "Tint Color", "#FFFFFF"),
            ParamSchema::float("amount", "Amount", 0.5, 0.0, 1.0, 0.02),
        ],
        requires: Vec::new(),
        shader: None,
        wgsl: None,
        passes: Vec::new(),
        dsp_chain: None,
    }
}

pub fn brightness_descriptor() -> EffectDescriptor {
    EffectDescriptor {
        id: "base:brightness".into(),
        label: "Brightness".into(),
        category: "Color".into(),
        domain: EffectDomain::Visual,
        params: vec![
            ParamSchema::float("delta", "Brightness", 0.0, -1.0, 1.0, 0.02),
        ],
        requires: Vec::new(),
        shader: None,
        wgsl: None,
        passes: Vec::new(),
        dsp_chain: None,
    }
}

pub fn contrast_descriptor() -> EffectDescriptor {
    EffectDescriptor {
        id: "base:contrast".into(),
        label: "Contrast".into(),
        category: "Color".into(),
        domain: EffectDomain::Visual,
        params: vec![
            ParamSchema::float("factor", "Contrast", 1.0, 0.0, 3.0, 0.05),
        ],
        requires: Vec::new(),
        shader: None,
        wgsl: None,
        passes: Vec::new(),
        dsp_chain: None,
    }
}

pub fn saturation_descriptor() -> EffectDescriptor {
    EffectDescriptor {
        id: "base:saturation".into(),
        label: "Saturation".into(),
        category: "Color".into(),
        domain: EffectDomain::Visual,
        params: vec![
            ParamSchema::float("factor", "Saturation", 1.0, 0.0, 3.0, 0.05),
        ],
        requires: Vec::new(),
        shader: None,
        wgsl: None,
        passes: Vec::new(),
        dsp_chain: None,
    }
}
