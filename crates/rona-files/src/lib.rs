pub mod app;
pub mod elements;
pub mod forma_presets;
pub mod reel_presets;
pub mod presets;
pub mod subtitle_presets;
pub mod targets;
pub mod text_presets;
pub mod transitions;
pub mod user_templates;
pub use app::{
    resolve_app_asset, validate_app_package, validate_app_request, AppDisplayMode, AppIpcError,
    AppIpcRequest, AppIpcResponse, AppPermission, AppSpec, AppWindowSpec, APP_MANIFEST_KEY,
    DEFAULT_APP_ENTRY, RONA_BRIDGE_SHIM_JS,
};
pub use presets::{ColorPaletteSpec, CANVAS_PRESETS, COLOR_PALETTES, DEFAULT_FONT_FAMILIES};
pub use user_templates::{
    build_clip_template_package, delete_user_template, load_user_templates,
    load_user_templates_in, save_reel_project_template, save_user_template, save_user_template_in,
    UserTemplateCategory,
    UserTemplateEntry,
};

use std::path::Path;

use rona_core::{default_elements_dir, load_rona, save_rona, scan_rona_dir, RonaPackage};

pub const BUILTIN_RONA_VERSION: u32 = 3;

/// Memastikan seluruh elemen `.rona` bawaan tersedia di `%APPDATA%/Evetry/Rona/elements/`
/// lalu memindai seluruh `.rona` dari direktori tersebut.
pub fn load_all_elements() -> Vec<RonaPackage> {
    let mut list = Vec::new();
    if let Some(dir) = default_elements_dir() {
        if !dir.exists() {
            let _ = std::fs::create_dir_all(&dir);
        }

        for (filename, builder) in elements::all_builtin() {
            ensure_builtin_rona(&dir.join(filename), builder);
        }

        for (path, _) in scan_rona_dir(&dir) {
            if let Ok(pkg) = load_rona(&path) {
                list.push(pkg);
            }
        }
    }

    // Pastikan seluruh elemen bawaan tetap tersedia meski direktori lokal belum terbaca
    for (_, builder) in elements::all_builtin() {
        let pkg = builder();
        if !list.iter().any(|existing| existing.manifest.id == pkg.manifest.id) {
            list.push(pkg);
        }
    }

    list.sort_by(|a, b| a.manifest.name.cmp(&b.manifest.name));
    list
}

fn ensure_builtin_rona(path: &Path, builder: fn() -> RonaPackage) {
    let needs_write = if path.exists() {
        load_rona(path)
            .map(|el| {
                el.manifest.schema_version < rona_core::CURRENT_SCHEMA_VERSION
                    || el
                        .manifest
                        .extension::<u32>("builtin_version")
                        .unwrap_or(0)
                        < BUILTIN_RONA_VERSION
            })
            .unwrap_or(true)
    } else {
        true
    };
    if needs_write {
        let pkg = builder();
        let _ = save_rona(path, &pkg);
    }
}

#[cfg(test)]
mod builtin_logo_tests {
    use super::*;
    use rona_core::RonaTarget;

    #[test]
    fn builtin_brand_logos_exist_for_both_reel_and_forma() {
        let pkgs: Vec<RonaPackage> = elements::all_builtin()
            .into_iter()
            .map(|(_, b)| b())
            .collect();

        let reel_logos: Vec<&RonaPackage> = pkgs
            .iter()
            .filter(|p| {
                p.manifest.supports_target(&RonaTarget::from_static("reel"))
                    && p.manifest.tags.iter().any(|t| t == "brand")
            })
            .collect();
        assert_eq!(reel_logos.len(), 2);
        assert!(reel_logos.iter().any(|p| p.manifest.name == "Logo Evetry"));
        assert!(reel_logos.iter().any(|p| p.manifest.name == "Logo Caseflip"));

        let forma_logos: Vec<&RonaPackage> = pkgs
            .iter()
            .filter(|p| {
                p.manifest.supports_target(&RonaTarget::from_static("forma"))
                    && p.manifest.tags.iter().any(|t| t == "brand")
            })
            .collect();
        assert_eq!(forma_logos.len(), 2);
        for logo in &forma_logos {
            assert!(logo.root.anim.keyframes.is_empty(), "Logo Forma harus statis");
            for child in &logo.root.children {
                assert!(child.anim.keyframes.is_empty(), "Child logo Forma harus statis");
            }
        }
    }
}
