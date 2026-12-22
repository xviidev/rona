pub mod builtins;
pub mod crossfade;
pub mod wipe;

use crate::descriptor::EffectCatalog;

pub fn register_all(catalog: &mut EffectCatalog) {
    catalog.register_transition(crossfade::descriptor());
    catalog.register_transition(wipe::descriptor());
    catalog.register_transition(builtins::slide_descriptor());
    catalog.register_transition(builtins::push_descriptor());
    catalog.register_transition(builtins::dip_black_descriptor());
    catalog.register_transition(builtins::dip_white_descriptor());
    catalog.register_transition(builtins::zoom_in_descriptor());
    catalog.register_transition(builtins::zoom_out_descriptor());
    catalog.register_transition(builtins::glitch_descriptor());
}
