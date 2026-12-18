use std::path::{Path, PathBuf};

use rona_core::{
    default_templates_dir, load_rona, save_rona, scan_rona_dir, Rona, RonaError, RonaPackage,
    RonaTarget,
};
use uuid::Uuid;

/// Kategori template `.rona` buatan pengguna pada pustaka lokal.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum UserTemplateCategory {
    Text,
    Subtitle,
    Adjustment,
    Element,
    Reel,
}

impl UserTemplateCategory {
    pub fn folder_name(self) -> &'static str {
        match self {
            Self::Text => "text",
            Self::Subtitle => "subtitle",
            Self::Adjustment => "adjustment",
            Self::Element => "element",
            Self::Reel => "reel",
        }
    }

    pub fn tag(self) -> &'static str {
        self.folder_name()
    }

    pub fn all() -> &'static [Self] {
        &[
            Self::Text,
            Self::Subtitle,
            Self::Adjustment,
            Self::Element,
            Self::Reel,
        ]
    }
}

/// Satu entri template `.rona` pengguna yang dimuat dari direktori pustaka lokal.
#[derive(Debug, Clone)]
pub struct UserTemplateEntry {
    pub category: UserTemplateCategory,
    pub path: PathBuf,
    pub package: RonaPackage,
}

/// Membuat nama berkas aman (ASCII slug) dari nama template pengguna.
fn sanitize_slug(name: &str) -> String {
    let mut out = String::with_capacity(name.len());
    let mut prev_sep = false;
    for ch in name.trim().chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
            prev_sep = false;
        } else if !prev_sep && !out.is_empty() {
            out.push('_');
            prev_sep = true;
        }
        if out.len() >= 40 {
            break;
        }
    }
    let trimmed = out.trim_matches('_').to_string();
    if trimmed.is_empty() {
        "template".to_string()
    } else {
        trimmed
    }
}

/// Membungkus node klip `Rona` menjadi `RonaPackage` template siap simpan `.rona`.
pub fn build_clip_template_package(
    name: impl Into<String>,
    category: UserTemplateCategory,
    clip: &Rona,
) -> RonaPackage {
    let name_str = name.into();
    let mut root = clip.clone();
    root.id = Uuid::new_v4();
    root.name = name_str.clone();
    root.timing.start = 0.0;

    let mut pkg = RonaPackage::new(root);
    pkg.manifest.name = name_str;
    pkg.manifest.targets = vec![RonaTarget::from_static("reel")];
    pkg.manifest.duration = clip.timing.duration;
    pkg.manifest.tags = vec!["user-template".to_string(), category.tag().to_string()];
    pkg
}

/// Menyimpan klip sebagai template `.rona` ke dalam `base_dir/<category>/`.
pub fn save_user_template_in(
    base_dir: &Path,
    name: &str,
    category: UserTemplateCategory,
    clip: &Rona,
) -> Result<UserTemplateEntry, RonaError> {
    let clean_name = name.trim();
    let final_name = if clean_name.is_empty() {
        "Template Saya"
    } else {
        clean_name
    };
    let cat_dir = base_dir.join(category.folder_name());
    std::fs::create_dir_all(&cat_dir)?;

    let pkg = build_clip_template_package(final_name, category, clip);
    let slug = sanitize_slug(final_name);
    let short_id = &pkg.manifest.id.to_string()[..8];
    let path = cat_dir.join(format!("{slug}_{short_id}.rona"));
    save_rona(&path, &pkg)?;

    Ok(UserTemplateEntry {
        category,
        path,
        package: pkg,
    })
}

/// Menyimpan klip sebagai template `.rona` di direktori pustaka pengguna default.
pub fn save_user_template(
    name: &str,
    category: UserTemplateCategory,
    clip: &Rona,
) -> Result<UserTemplateEntry, RonaError> {
    let base_dir = default_templates_dir().ok_or_else(|| {
        RonaError::Io(std::io::Error::new(
            std::io::ErrorKind::NotFound,
            "Direktori template pengguna tidak tersedia",
        ))
    })?;
    save_user_template_in(&base_dir, name, category, clip)
}

/// Memuat seluruh template pengguna dari `base_dir` (opsional difilter berdasarkan `category`).
pub fn load_user_templates_in(
    base_dir: &Path,
    category: Option<UserTemplateCategory>,
) -> Vec<UserTemplateEntry> {
    let categories: &[UserTemplateCategory] = match category {
        Some(c) => std::slice::from_ref(match c {
            UserTemplateCategory::Text => &UserTemplateCategory::Text,
            UserTemplateCategory::Subtitle => &UserTemplateCategory::Subtitle,
            UserTemplateCategory::Adjustment => &UserTemplateCategory::Adjustment,
            UserTemplateCategory::Element => &UserTemplateCategory::Element,
            UserTemplateCategory::Reel => &UserTemplateCategory::Reel,
        }),
        None => UserTemplateCategory::all(),
    };

    let mut entries = Vec::new();
    for &cat in categories {
        let dir = base_dir.join(cat.folder_name());
        if !dir.exists() {
            continue;
        }
        for (path, _) in scan_rona_dir(&dir) {
            if let Ok(package) = load_rona(&path) {
                entries.push(UserTemplateEntry {
                    category: cat,
                    path,
                    package,
                });
            }
        }
    }
    entries.sort_by(|a, b| {
        a.package
            .manifest
            .name
            .to_lowercase()
            .cmp(&b.package.manifest.name.to_lowercase())
    });
    entries
}

/// Memuat seluruh template pengguna dari direktori pustaka default.
pub fn load_user_templates(category: Option<UserTemplateCategory>) -> Vec<UserTemplateEntry> {
    let Some(base_dir) = default_templates_dir() else {
        return Vec::new();
    };
    load_user_templates_in(&base_dir, category)
}

/// Menyimpan seluruh proyek Reel (`root: &Rona`) sebagai template `.rona` siap pakai ulang di `templates/reel/`.
pub fn save_reel_project_template(
    name: &str,
    root: &Rona,
    input_values: &std::collections::HashMap<String, serde_json::Value>,
    bundled_assets: &std::collections::HashMap<String, Vec<u8>>,
) -> Result<UserTemplateEntry, RonaError> {
    let base_dir = default_templates_dir().ok_or_else(|| {
        RonaError::Io(std::io::Error::new(
            std::io::ErrorKind::NotFound,
            "Direktori template pengguna tidak tersedia",
        ))
    })?;
    let clean_name = name.trim();
    let final_name = if clean_name.is_empty() {
        if root.name.trim().is_empty() {
            "Template Reel"
        } else {
            root.name.trim()
        }
    } else {
        clean_name
    };
    let cat_dir = base_dir.join(UserTemplateCategory::Reel.folder_name());
    std::fs::create_dir_all(&cat_dir)?;

    let mut save_root = root.clone();
    save_root.name = final_name.to_string();
    for inp in &mut save_root.inputs {
        if let Some(v) = input_values.get(&inp.key) {
            inp.default_value = v.clone();
        }
    }
    let mut pkg = RonaPackage::new(save_root);
    pkg.manifest.name = final_name.to_string();
    pkg.manifest.targets = vec![RonaTarget::from_static("reel")];
    pkg.manifest.duration = root.timing.duration;
    if let Some(ref c) = root.canvas {
        pkg.manifest.canvas = c.clone();
    }
    pkg.manifest.tags = vec!["user-template".to_string(), "reel".to_string()];
    pkg.assets = bundled_assets.clone();

    let slug = sanitize_slug(final_name);
    let short_id = &pkg.manifest.id.to_string()[..8];
    let path = cat_dir.join(format!("{slug}_{short_id}.rona"));
    save_rona(&path, &pkg)?;

    Ok(UserTemplateEntry {
        category: UserTemplateCategory::Reel,
        path,
        package: pkg,
    })
}

/// Menghapus berkas template `.rona` pengguna dari disk.
pub fn delete_user_template(path: &Path) -> Result<(), std::io::Error> {
    if path.exists() {
        std::fs::remove_file(path)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use rona_core::{
        ColorAdjust, Paint, RonaBody, RonaKind, SpanActiveStyle, TextDoc, TextSpan,
    };

    #[test]
    fn user_template_save_load_filter_and_delete_roundtrip() {
        let tmp = std::env::temp_dir().join(format!("rona_user_tpls_{}", Uuid::new_v4()));

        // 1. Subtitle template dengan SpanActiveStyle kustom
        let mut sub_span = TextSpan::plain("Lazy");
        sub_span.active_style = Some(SpanActiveStyle {
            fill: Some(Paint::Solid("#ffe600".to_string())),
            scale: Some(1.18),
            ..Default::default()
        });
        let sub_clip = Rona::new(
            RonaKind::Clip,
            "Karaoke Neon",
            RonaBody::Text(TextDoc {
                spans: vec![sub_span],
                ..Default::default()
            }),
        );
        let saved_sub =
            save_user_template_in(&tmp, "Karaoke Neon!", UserTemplateCategory::Subtitle, &sub_clip)
                .expect("save subtitle template");
        assert!(saved_sub.path.exists());

        // 2. Adjustment template dengan ColorAdjust
        let mut adj_clip = Rona::new(RonaKind::Clip, "Teal Orange", RonaBody::Adjustment);
        adj_clip.style.set_color_adjust(Some(ColorAdjust {
            contrast: 1.25,
            temperature: 0.2,
            ..Default::default()
        }));
        let saved_adj = save_user_template_in(
            &tmp,
            "Teal & Orange",
            UserTemplateCategory::Adjustment,
            &adj_clip,
        )
        .expect("save adjustment template");
        assert!(saved_adj.path.exists());

        // Load semua & per kategori
        let all = load_user_templates_in(&tmp, None);
        assert_eq!(all.len(), 2);

        let subs = load_user_templates_in(&tmp, Some(UserTemplateCategory::Subtitle));
        assert_eq!(subs.len(), 1);
        assert_eq!(subs[0].package.manifest.name, "Karaoke Neon!");
        if let RonaBody::Text(doc) = &subs[0].package.root.body {
            assert_eq!(
                doc.spans[0]
                    .active_style
                    .as_ref()
                    .and_then(|a| a.scale),
                Some(1.18)
            );
        } else {
            panic!("expected Text body");
        }

        let adjs = load_user_templates_in(&tmp, Some(UserTemplateCategory::Adjustment));
        assert_eq!(adjs.len(), 1);
        assert!(matches!(adjs[0].package.root.body, RonaBody::Adjustment));
        assert!(adjs[0].package.root.style.color_adjust().is_some());

        // Hapus 1 template
        delete_user_template(&saved_sub.path).expect("delete template");
        assert_eq!(load_user_templates_in(&tmp, None).len(), 1);

        let _ = std::fs::remove_dir_all(&tmp);
    }
}
