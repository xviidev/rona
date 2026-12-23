//! Modular audio effect registry (`base:audio/*` & `vendor:*` / `user:*`) for `rona-audio`.
//!
//! Mirrors `rona_render::EffectRegistry` for the audio domain: built-in `base:audio/*`
//! effects and external user/third-party JSON packages share the exact same
//! `rona_base::EffectDescriptor` + `AudioDspNodeSpec` + `AudioProcessor` contract.

use crate::dsp::{AudioEqParams, StereoBiquad, ThreeBandEq};
use rona_base::{AudioDspNodeSpec, PackageCatalog, EffectDescriptor, EffectDomain};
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

enum DspStage {
    Gain(f32),
    Biquad(StereoBiquad),
    Compressor {
        threshold_lin: f32,
        ratio: f32,
        makeup_lin: f32,
        env: f32,
        attack: f32,
        release: f32,
    },
}

/// Prosesor DSP generik yang mengeksekusi rantai `AudioDspNodeSpec` deklaratif dari manifest JSON.
pub struct DeclarativeDspChain {
    stages: Vec<DspStage>,
}

fn param_f32(params: &HashMap<String, ParamValue>, key: &str, default: f32) -> f32 {
    match params.get(key) {
        Some(ParamValue::Float(v)) => *v,
        Some(ParamValue::Int(v)) => *v as f32,
        _ => default,
    }
}

fn db_to_lin(db: f32) -> f32 {
    10.0_f32.powf(db / 20.0)
}

impl DeclarativeDspChain {
    pub fn new(
        sample_rate: u32,
        specs: &[AudioDspNodeSpec],
        params: &HashMap<String, ParamValue>,
    ) -> Self {
        let sr = (sample_rate.max(1)) as f32;
        let mut stages = Vec::with_capacity(specs.len());
        for spec in specs {
            match spec {
                AudioDspNodeSpec::Gain { gain_db_param } => {
                    let db = param_f32(params, gain_db_param, 0.0).clamp(-48.0, 36.0);
                    stages.push(DspStage::Gain(db_to_lin(db)));
                }
                AudioDspNodeSpec::LowShelf { freq_hz, gain_db_param } => {
                    let db = param_f32(params, gain_db_param, 0.0).clamp(-24.0, 24.0);
                    stages.push(DspStage::Biquad(StereoBiquad::low_shelf(sr, *freq_hz, db)));
                }
                AudioDspNodeSpec::PeakingEq { freq_hz, q, gain_db_param } => {
                    let db = param_f32(params, gain_db_param, 0.0).clamp(-24.0, 24.0);
                    stages.push(DspStage::Biquad(StereoBiquad::peaking(sr, *freq_hz, *q, db)));
                }
                AudioDspNodeSpec::HighShelf { freq_hz, gain_db_param } => {
                    let db = param_f32(params, gain_db_param, 0.0).clamp(-24.0, 24.0);
                    stages.push(DspStage::Biquad(StereoBiquad::high_shelf(sr, *freq_hz, db)));
                }
                AudioDspNodeSpec::LowPass { cutoff_hz_param, q } => {
                    let freq = param_f32(params, cutoff_hz_param, 3200.0);
                    stages.push(DspStage::Biquad(StereoBiquad::low_pass(sr, freq, *q)));
                }
                AudioDspNodeSpec::HighPass { cutoff_hz_param, q } => {
                    let freq = param_f32(params, cutoff_hz_param, 120.0);
                    stages.push(DspStage::Biquad(StereoBiquad::high_pass(sr, freq, *q)));
                }
                AudioDspNodeSpec::Compressor {
                    threshold_db_param,
                    ratio_param,
                    makeup_db_param,
                } => {
                    let thresh_db = param_f32(params, threshold_db_param, -14.0).clamp(-60.0, 0.0);
                    let ratio = param_f32(params, ratio_param, 4.0).clamp(1.0, 20.0);
                    let makeup_db = param_f32(params, makeup_db_param, 0.0).clamp(-12.0, 24.0);
                    stages.push(DspStage::Compressor {
                        threshold_lin: db_to_lin(thresh_db),
                        ratio,
                        makeup_lin: db_to_lin(makeup_db),
                        env: 0.0,
                        attack: (-1.0 / (0.005 * sr)).exp(),
                        release: (-1.0 / (0.08 * sr)).exp(),
                    });
                }
            }
        }
        Self { stages }
    }
}

impl AudioProcessor for DeclarativeDspChain {
    fn process_sample(&mut self, mut l: f32, mut r: f32) -> (f32, f32) {
        for stage in &mut self.stages {
            match stage {
                DspStage::Gain(g) => {
                    l *= *g;
                    r *= *g;
                }
                DspStage::Biquad(bq) => {
                    let (ol, or) = bq.process(l, r);
                    l = ol;
                    r = or;
                }
                DspStage::Compressor {
                    threshold_lin,
                    ratio,
                    makeup_lin,
                    env,
                    attack,
                    release,
                } => {
                    let peak = l.abs().max(r.abs());
                    let coeff = if peak > *env { *attack } else { *release };
                    *env = coeff * *env + (1.0 - coeff) * peak;
                    let gain = if *env > *threshold_lin && *env > 1e-6 {
                        let over = *env / *threshold_lin;
                        let target = over.powf(1.0 / *ratio) * *threshold_lin;
                        (target / *env) * *makeup_lin
                    } else {
                        *makeup_lin
                    };
                    l *= gain;
                    r *= gain;
                }
            }
        }
        (l, r)
    }

    fn reset(&mut self) {
        for stage in &mut self.stages {
            match stage {
                DspStage::Biquad(bq) => bq.reset(),
                DspStage::Compressor { env, .. } => *env = 0.0,
                DspStage::Gain(_) => {}
            }
        }
    }
}

#[derive(Clone)]
struct RegisteredAudioEffect {
    descriptor: EffectDescriptor,
    factory: AudioProcessorFactory,
}

/// Registry mapping `base:audio/*` and `vendor:*`/`user:*` effect IDs to stereo DSP processors.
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
        reg.register_catalog(&catalog);
        reg
    }

    /// Mendaftarkan seluruh efek audio deklaratif dari `PackageCatalog` (`std` maupun eksternal user).
    pub fn register_catalog(&mut self, catalog: &PackageCatalog) {
        for desc in catalog.list_effects().into_iter().cloned() {
            if desc.domain != EffectDomain::Audio {
                continue;
            }
            if let Some(chain) = desc.dsp_chain.clone() {
                self.register_effect(
                    desc,
                    Arc::new(move |sr, params| {
                        Box::new(DeclarativeDspChain::new(sr, &chain, params))
                    }),
                );
            } else if desc.id == "base:audio/eq" {
                self.register_effect(
                    desc,
                    Arc::new(|sr, params| {
                        let eq = AudioEqParams::from_params(params);
                        Box::new(ThreeBandEq::new(sr as f32, eq))
                    }),
                );
            }
        }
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
