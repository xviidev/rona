pub mod audio_eq;
pub mod blur;
pub mod builtins;
pub mod chroma_key;
pub mod color_adjust;
pub mod lut3d;
pub mod vignette;

use crate::descriptor::EffectCatalog;

pub fn register_all(catalog: &mut EffectCatalog) {
    catalog.register_effect(blur::descriptor());
    catalog.register_effect(builtins::motion_blur_descriptor());
    catalog.register_effect(builtins::sharpen_descriptor());
    catalog.register_effect(color_adjust::descriptor());
    catalog.register_effect(builtins::brightness_descriptor());
    catalog.register_effect(builtins::contrast_descriptor());
    catalog.register_effect(builtins::saturation_descriptor());
    catalog.register_effect(builtins::hue_rotate_descriptor());
    catalog.register_effect(builtins::color_tint_descriptor());
    catalog.register_effect(chroma_key::descriptor());
    catalog.register_effect(vignette::descriptor());
    catalog.register_effect(builtins::glow_descriptor());
    catalog.register_effect(builtins::pixelate_descriptor());
    catalog.register_effect(builtins::chromatic_aberration_descriptor());
    catalog.register_effect(builtins::noise_descriptor());
    catalog.register_effect(lut3d::descriptor());
    catalog.register_effect(audio_eq::descriptor());
}
