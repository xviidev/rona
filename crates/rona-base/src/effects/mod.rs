pub mod audio_eq;
pub mod blur;
pub mod chroma_key;
pub mod color_adjust;
pub mod lut3d;
pub mod vignette;

use crate::descriptor::EffectCatalog;

pub fn register_all(catalog: &mut EffectCatalog) {
    catalog.register_effect(blur::descriptor());
    catalog.register_effect(color_adjust::descriptor());
    catalog.register_effect(chroma_key::descriptor());
    catalog.register_effect(vignette::descriptor());
    catalog.register_effect(lut3d::descriptor());
    catalog.register_effect(audio_eq::descriptor());
}
