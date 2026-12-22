//! Pemuat paket bawaan (`base:*`) dari folder `crates/rona-base/packages/`
//! menggunakan kontrak & parser terpadu dari `rona-core` (100% identik dengan paket eksternal user).

pub use rona_core::{load_packages_from_dir, load_packages_from_files, PackageLoadReport};

use rona_core::EffectCatalog;

/// Memuat seluruh paket bawaan (`base:*`) — visual effects, audio DSP, transitions, & animations —
/// dari folder `crates/rona-base/packages/` menggunakan parser JSON+WGSL milik `rona-core`.
pub fn load_builtin_packages(catalog: &mut EffectCatalog) {
    let builtin_files: &[(&str, &str)] = &[
        ("animations/blur_in.json", include_str!("../packages/animations/blur_in.json")),
        ("animations/fade_in.json", include_str!("../packages/animations/fade_in.json")),
        ("animations/fade_out.json", include_str!("../packages/animations/fade_out.json")),
        ("animations/flip_in.json", include_str!("../packages/animations/flip_in.json")),
        ("animations/float.json", include_str!("../packages/animations/float.json")),
        ("animations/pop_in.json", include_str!("../packages/animations/pop_in.json")),
        ("animations/pop_out.json", include_str!("../packages/animations/pop_out.json")),
        ("animations/pulse.json", include_str!("../packages/animations/pulse.json")),
        ("animations/slide_in.json", include_str!("../packages/animations/slide_in.json")),
        ("animations/slide_out.json", include_str!("../packages/animations/slide_out.json")),
        ("animations/spin.json", include_str!("../packages/animations/spin.json")),
        ("animations/wiggle.json", include_str!("../packages/animations/wiggle.json")),
        ("animations/wipe_in.json", include_str!("../packages/animations/wipe_in.json")),
        ("animations/zoom_in.json", include_str!("../packages/animations/zoom_in.json")),
        ("animations/zoom_out.json", include_str!("../packages/animations/zoom_out.json")),
        ("effects/audio/compressor.json", include_str!("../packages/effects/audio/compressor.json")),
        ("effects/audio/eq.json", include_str!("../packages/effects/audio/eq.json")),
        ("effects/audio/highpass.json", include_str!("../packages/effects/audio/highpass.json")),
        ("effects/audio/lowpass.json", include_str!("../packages/effects/audio/lowpass.json")),
        ("effects/visual/blur/blur_h.wgsl", include_str!("../packages/effects/visual/blur/blur_h.wgsl")),
        ("effects/visual/blur/blur_v.wgsl", include_str!("../packages/effects/visual/blur/blur_v.wgsl")),
        ("effects/visual/blur/manifest.json", include_str!("../packages/effects/visual/blur/manifest.json")),
        ("effects/visual/blur/shader.wgsl", include_str!("../packages/effects/visual/blur/shader.wgsl")),
        ("effects/visual/brightness/manifest.json", include_str!("../packages/effects/visual/brightness/manifest.json")),
        ("effects/visual/brightness/shader.wgsl", include_str!("../packages/effects/visual/brightness/shader.wgsl")),
        ("effects/visual/chroma_key/manifest.json", include_str!("../packages/effects/visual/chroma_key/manifest.json")),
        ("effects/visual/chroma_key/shader.wgsl", include_str!("../packages/effects/visual/chroma_key/shader.wgsl")),
        ("effects/visual/chromatic_aberration/manifest.json", include_str!("../packages/effects/visual/chromatic_aberration/manifest.json")),
        ("effects/visual/chromatic_aberration/shader.wgsl", include_str!("../packages/effects/visual/chromatic_aberration/shader.wgsl")),
        ("effects/visual/color_adjust/manifest.json", include_str!("../packages/effects/visual/color_adjust/manifest.json")),
        ("effects/visual/color_adjust/shader.wgsl", include_str!("../packages/effects/visual/color_adjust/shader.wgsl")),
        ("effects/visual/color_tint/manifest.json", include_str!("../packages/effects/visual/color_tint/manifest.json")),
        ("effects/visual/color_tint/shader.wgsl", include_str!("../packages/effects/visual/color_tint/shader.wgsl")),
        ("effects/visual/contrast/manifest.json", include_str!("../packages/effects/visual/contrast/manifest.json")),
        ("effects/visual/contrast/shader.wgsl", include_str!("../packages/effects/visual/contrast/shader.wgsl")),
        ("effects/visual/glow/blur_h.wgsl", include_str!("../packages/effects/visual/glow/blur_h.wgsl")),
        ("effects/visual/glow/blur_v.wgsl", include_str!("../packages/effects/visual/glow/blur_v.wgsl")),
        ("effects/visual/glow/composite.wgsl", include_str!("../packages/effects/visual/glow/composite.wgsl")),
        ("effects/visual/glow/extract.wgsl", include_str!("../packages/effects/visual/glow/extract.wgsl")),
        ("effects/visual/glow/manifest.json", include_str!("../packages/effects/visual/glow/manifest.json")),
        ("effects/visual/hue_rotate/manifest.json", include_str!("../packages/effects/visual/hue_rotate/manifest.json")),
        ("effects/visual/hue_rotate/shader.wgsl", include_str!("../packages/effects/visual/hue_rotate/shader.wgsl")),
        ("effects/visual/lut_3d/manifest.json", include_str!("../packages/effects/visual/lut_3d/manifest.json")),
        ("effects/visual/lut_3d/shader.wgsl", include_str!("../packages/effects/visual/lut_3d/shader.wgsl")),
        ("effects/visual/motion_blur/manifest.json", include_str!("../packages/effects/visual/motion_blur/manifest.json")),
        ("effects/visual/motion_blur/shader.wgsl", include_str!("../packages/effects/visual/motion_blur/shader.wgsl")),
        ("effects/visual/noise/manifest.json", include_str!("../packages/effects/visual/noise/manifest.json")),
        ("effects/visual/noise/shader.wgsl", include_str!("../packages/effects/visual/noise/shader.wgsl")),
        ("effects/visual/pixelate/manifest.json", include_str!("../packages/effects/visual/pixelate/manifest.json")),
        ("effects/visual/pixelate/shader.wgsl", include_str!("../packages/effects/visual/pixelate/shader.wgsl")),
        ("effects/visual/saturation/manifest.json", include_str!("../packages/effects/visual/saturation/manifest.json")),
        ("effects/visual/saturation/shader.wgsl", include_str!("../packages/effects/visual/saturation/shader.wgsl")),
        ("effects/visual/sharpen/manifest.json", include_str!("../packages/effects/visual/sharpen/manifest.json")),
        ("effects/visual/sharpen/shader.wgsl", include_str!("../packages/effects/visual/sharpen/shader.wgsl")),
        ("effects/visual/vignette/manifest.json", include_str!("../packages/effects/visual/vignette/manifest.json")),
        ("effects/visual/vignette/shader.wgsl", include_str!("../packages/effects/visual/vignette/shader.wgsl")),
        ("transitions/crossfade/manifest.json", include_str!("../packages/transitions/crossfade/manifest.json")),
        ("transitions/crossfade/shader.wgsl", include_str!("../packages/transitions/crossfade/shader.wgsl")),
        ("transitions/dip_black/manifest.json", include_str!("../packages/transitions/dip_black/manifest.json")),
        ("transitions/dip_black/shader.wgsl", include_str!("../packages/transitions/dip_black/shader.wgsl")),
        ("transitions/dip_white/manifest.json", include_str!("../packages/transitions/dip_white/manifest.json")),
        ("transitions/dip_white/shader.wgsl", include_str!("../packages/transitions/dip_white/shader.wgsl")),
        ("transitions/glitch/manifest.json", include_str!("../packages/transitions/glitch/manifest.json")),
        ("transitions/glitch/shader.wgsl", include_str!("../packages/transitions/glitch/shader.wgsl")),
        ("transitions/push/manifest.json", include_str!("../packages/transitions/push/manifest.json")),
        ("transitions/push/shader.wgsl", include_str!("../packages/transitions/push/shader.wgsl")),
        ("transitions/slide/manifest.json", include_str!("../packages/transitions/slide/manifest.json")),
        ("transitions/slide/shader.wgsl", include_str!("../packages/transitions/slide/shader.wgsl")),
        ("transitions/wipe/manifest.json", include_str!("../packages/transitions/wipe/manifest.json")),
        ("transitions/wipe/shader.wgsl", include_str!("../packages/transitions/wipe/shader.wgsl")),
        ("transitions/zoom_in/manifest.json", include_str!("../packages/transitions/zoom_in/manifest.json")),
        ("transitions/zoom_in/shader.wgsl", include_str!("../packages/transitions/zoom_in/shader.wgsl")),
        ("transitions/zoom_out/manifest.json", include_str!("../packages/transitions/zoom_out/manifest.json")),
        ("transitions/zoom_out/shader.wgsl", include_str!("../packages/transitions/zoom_out/shader.wgsl")),
    ];
    let owned: Vec<(String, String)> = builtin_files
        .iter()
        .map(|(p, c)| ((*p).to_string(), (*c).to_string()))
        .collect();
    let report = load_packages_from_files(&owned, catalog);
    debug_assert!(report.errors.is_empty(), "Builtin package load errors: {:?}", report.errors);
}
