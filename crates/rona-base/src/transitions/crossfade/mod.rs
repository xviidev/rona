use rona_core::{base_id, TransitionSpec};

use crate::descriptor::TransitionDescriptor;

pub const ID: &str = base_id::TRANSITION_CROSSFADE;
pub const WGSL: &str = include_str!("crossfade.wgsl");

pub fn descriptor() -> TransitionDescriptor {
    TransitionDescriptor {
        id: ID.into(),
        label: "Crossfade".into(),
        category: "Dissolve".into(),
        params: Vec::new(),
        shader: None,
        wgsl: Some(WGSL.into()),
        passes: Vec::new(),
    }
}

pub fn spec() -> TransitionSpec {
    TransitionSpec::new(ID)
}
