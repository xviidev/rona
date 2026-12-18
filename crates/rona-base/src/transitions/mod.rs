pub mod crossfade;
pub mod wipe;

use crate::descriptor::EffectCatalog;

pub fn register_all(catalog: &mut EffectCatalog) {
    catalog.register_transition(crossfade::descriptor());
    catalog.register_transition(wipe::descriptor());
}
