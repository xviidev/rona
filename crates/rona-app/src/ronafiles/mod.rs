pub mod elements;
pub mod text_presets;
pub mod transitions;

use std::path::Path;

use rona_core::rona::{default_elements_dir, load_rnf, save_rnf, scan_rnf_dir, RonaPackage};

pub const BUILTIN_RNF_VERSION: u32 = 9;

/// Memastikan seluruh elemen `.rnf` bawaan tersedia di `%APPDATA%/Evetry/Rona/elements/`
/// lalu memindai seluruh `.rnf` dari direktori tersebut.
pub fn load_all_elements() -> Vec<RonaPackage> {
    let Some(dir) = default_elements_dir() else {
        return Vec::new();
    };
    if !dir.exists() {
        let _ = std::fs::create_dir_all(&dir);
    }

    for (filename, builder) in elements::all_builtin() {
        ensure_builtin_rnf(&dir.join(filename), builder);
    }

    let mut list = Vec::new();
    for (path, _) in scan_rnf_dir(&dir) {
        if let Ok(pkg) = load_rnf(&path) {
            list.push(pkg);
        }
    }
    list.sort_by(|a, b| a.manifest.name.cmp(&b.manifest.name));
    list
}

fn ensure_builtin_rnf(path: &Path, builder: fn() -> RonaPackage) {
    let needs_write = if path.exists() {
        load_rnf(path)
            .map(|el| el.manifest.version < BUILTIN_RNF_VERSION)
            .unwrap_or(true)
    } else {
        true
    };
    if needs_write {
        let pkg = builder();
        let _ = save_rnf(path, &pkg);
    }
}
