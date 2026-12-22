use rona_core::{base_id, ParamValue, TransitionSpec};

use crate::descriptor::{ParamSchema, TransitionDescriptor};

pub const ID: &str = base_id::TRANSITION_WIPE;
pub const WGSL: &str = include_str!("wipe.wgsl");

pub fn descriptor() -> TransitionDescriptor {
    TransitionDescriptor {
        id: ID.into(),
        label: "Directional Wipe".into(),
        category: "Wipe".into(),
        params: vec![
            ParamSchema::float("direction_deg", "Direction", 0.0, 0.0, 360.0, 1.0).with_unit("deg"),
            ParamSchema::float("softness", "Softness", 0.05, 0.0, 0.5, 0.01),
        ],
        shader: None,
        wgsl: Some(WGSL.into()),
        passes: Vec::new(),
    }
}

pub fn spec(direction_deg: f32, softness: f32) -> TransitionSpec {
    TransitionSpec::new(ID)
        .with_param("direction_deg", ParamValue::Float(direction_deg))
        .with_param("softness", ParamValue::Float(softness))
}
