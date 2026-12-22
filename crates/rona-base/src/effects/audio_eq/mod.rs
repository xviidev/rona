use rona_core::{base_id, EffectSpec, ParamValue};

use crate::descriptor::{EffectDescriptor, EffectDomain, ParamSchema};

pub const ID: &str = base_id::EFFECT_AUDIO_EQ;

pub fn descriptor() -> EffectDescriptor {
    EffectDescriptor {
        id: ID.into(),
        label: "3-Band Equalizer".into(),
        category: "Audio".into(),
        domain: EffectDomain::Audio,
        params: vec![
            ParamSchema::float("gain_db", "Gain", 0.0, -24.0, 24.0, 0.5).with_unit("dB"),
            ParamSchema::float("low_db", "Low", 0.0, -18.0, 18.0, 0.5).with_unit("dB"),
            ParamSchema::float("mid_db", "Mid", 0.0, -18.0, 18.0, 0.5).with_unit("dB"),
            ParamSchema::float("high_db", "High", 0.0, -18.0, 18.0, 0.5).with_unit("dB"),
        ],
        requires: Vec::new(),
        shader: None,
        wgsl: None,
        passes: Vec::new(),
        dsp_chain: None,
    }
}

pub fn spec(gain_db: f32, low_db: f32, mid_db: f32, high_db: f32) -> EffectSpec {
    EffectSpec::new(ID)
        .with_param("gain_db", ParamValue::Float(gain_db))
        .with_param("low_db", ParamValue::Float(low_db))
        .with_param("mid_db", ParamValue::Float(mid_db))
        .with_param("high_db", ParamValue::Float(high_db))
}
