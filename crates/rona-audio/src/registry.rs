//! Modular audio effect registry (`base:audio/*` & `vendor:*`) for `rona-audio`.
//!
//! Mirrors `rona_render::EffectRegistry` for the audio domain: built-in `base:audio/*`
//! effects and third-party `vendor:*` DSP processors share the exact same
//! `rona_base::EffectDescriptor` + `AudioProcessor` contract.

use crate::dsp::{AudioEqParams, ThreeBandEq};
use rona_base::{EffectDescriptor, EffectDomain};
use rona_core::{ParamValue, ResolvedEffect};
use std::collections::HashMap;
use std::sync::Arc;

/// Stateful, zero-allocation-per-sample stereo DSP processor.
pub trait AudioProcessor: Send {
    fn process_sample(&mut self, l: f32, r: f32) -> (f32, f32);
    fn reset(&mut self) {}
}

/// Factory function instantiating an `AudioProcessor` for a given `sample_rate` and resolved params.
pub type AudioProcessorFactory =
    Arc<dyn Fn(u32, &HashMap<String, ParamValue>) -> Box<dyn AudioProcessor> + Send + Sync>;

#[derive(Clone)]
struct RegisteredAudioEffect {
    descriptor: EffectDescriptor,
    factory: AudioProcessorFactory,
}

/// Registry mapping `base:audio/*` and `vendor:*` effect IDs to stereo DSP processors.
#[derive(Clone, Default)]
pub struct AudioEffectRegistry {
    effects: HashMap<String, RegisteredAudioEffect>,
}

impl AudioEffectRegistry {
    /// Creates an empty registry with no built-in audio effects.
    pub fn empty() -> Self {
        Self::default()
    }

    /// Creates a registry pre-populated with all standard `base:audio/*` effects from `rona-base`.
    pub fn with_base() -> Self {
        let mut reg = Self::empty();
        let catalog = rona_base::default_catalog();
        for desc in catalog.list_effects().into_iter().cloned() {
            if desc.domain != EffectDomain::Audio {
                continue;
            }
            if desc.id == "base:audio/eq" {
                reg.register_effect(
                    desc,
                    Arc::new(|sr, params| {
                        let eq = AudioEqParams::from_params(params);
                        Box::new(ThreeBandEq::new(sr as f32, eq))
                    }),
                );
            }
        }
        reg
    }

    /// Registers a new `vendor:*` audio effect or overrides an existing `base:audio/*` effect.
    pub fn register_effect(&mut self, descriptor: EffectDescriptor, factory: AudioProcessorFactory) {
        self.effects.insert(
            descriptor.id.clone(),
            RegisteredAudioEffect {
                descriptor,
                factory,
            },
        );
    }

    /// Looks up the descriptor metadata for an audio effect ID.
    pub fn get_descriptor(&self, id: &str) -> Option<&EffectDescriptor> {
        self.effects.get(id).map(|e| &e.descriptor)
    }

    /// Lists all registered audio effect descriptors.
    pub fn descriptors(&self) -> impl Iterator<Item = &EffectDescriptor> {
        self.effects.values().map(|e| &e.descriptor)
    }

    /// Instantiates the active DSP processor chain for a clip's resolved audio effects.
    pub fn build_chain(
        &self,
        sample_rate: u32,
        effects: &[ResolvedEffect],
    ) -> Vec<Box<dyn AudioProcessor>> {
        let mut chain = Vec::new();
        for fx in effects {
            if let Some(reg) = self.effects.get(&fx.id) {
                chain.push((reg.factory)(sample_rate.max(1), &fx.params));
            }
        }
        chain
    }
}
