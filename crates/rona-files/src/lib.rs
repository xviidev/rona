pub mod elements;
pub mod forma_presets;
pub mod reel_presets;
pub mod subtitle_presets;
pub mod text_presets;
pub mod transitions;
pub mod user_templates;
pub use user_templates::{
    build_clip_template_package, delete_user_template, load_user_templates,
    load_user_templates_in, save_reel_project_template, save_user_template, save_user_template_in,
    UserTemplateCategory,
    UserTemplateEntry,
};

use std::path::Path;

use rona_core::{default_elements_dir, load_rona, save_rona, scan_rona_dir, RonaPackage};

pub const BUILTIN_RONA_VERSION: u32 = 2;

/// Memastikan seluruh elemen `.rona` bawaan tersedia di `%APPDATA%/Evetry/Rona/elements/`
/// lalu memindai seluruh `.rona` dari direktori tersebut.
pub fn load_all_elements() -> Vec<RonaPackage> {
    let Some(dir) = default_elements_dir() else {
        return Vec::new();
    };
    if !dir.exists() {
        let _ = std::fs::create_dir_all(&dir);
    }

    for (filename, builder) in elements::all_builtin() {
        ensure_builtin_rona(&dir.join(filename), builder);
    }

    let mut list = Vec::new();
    for (path, _) in scan_rona_dir(&dir) {
        if let Ok(pkg) = load_rona(&path) {
            list.push(pkg);
        }
    }
    list.sort_by(|a, b| a.manifest.name.cmp(&b.manifest.name));
    list
}

fn ensure_builtin_rona(path: &Path, builder: fn() -> RonaPackage) {
    let needs_write = if path.exists() {
        load_rona(path)
            .map(|el| el.manifest.schema_version < BUILTIN_RONA_VERSION)
            .unwrap_or(true)
    } else {
        true
    };
    if needs_write {
        let pkg = builder();
        let _ = save_rona(path, &pkg);
    }
}
