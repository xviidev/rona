use std::collections::HashMap;
use std::fs::File;
use std::io::{Cursor, Read, Seek, Write};
use std::path::{Path, PathBuf};

use chrono::Utc;
use serde::{Deserialize, Serialize};
use uuid::Uuid;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

use crate::RonaError;

use super::{CanvasSpec, Rona, RonaKind};

/// Ekstensi file standar paket Rona.
pub const RONA_EXTENSION: &str = "rona";

/// Versi skema dokumen `.rona` saat ini untuk migrasi kompatibilitas mundur.
pub const CURRENT_SCHEMA_VERSION: u32 = 1;

/// Key internal pada `Rona.extra` untuk menyimpan override manifest hasil `rona.package.set({...})`.
pub const SCRIPT_PACKAGE_MANIFEST_KEY: &str = "__rona_package_manifest";

/// Tag tujuan (aplikasi / tool) yang dapat memakai paket `.rona`.
///
/// Core tidak mengenal nama tool apa pun: tag adalah string terbuka (selalu huruf kecil)
/// yang dimaknai sepenuhnya oleh pemanggil.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct RonaTarget(std::borrow::Cow<'static, str>);

impl RonaTarget {
    /// Konstruktor `const` untuk tag statis (harus sudah huruf kecil).
    pub const fn from_static(tag: &'static str) -> Self {
        Self(std::borrow::Cow::Borrowed(tag))
    }

    /// Membuat tag dari string apa pun (dinormalisasi ke huruf kecil + trim).
    pub fn new(tag: impl AsRef<str>) -> Self {
        Self(std::borrow::Cow::Owned(tag.as_ref().trim().to_ascii_lowercase()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Display for RonaTarget {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl From<&str> for RonaTarget {
    fn from(s: &str) -> Self {
        Self::new(s)
    }
}
/// Metadata tingkat paket untuk file `.rona` (Rona File).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RonaManifest {
    #[serde(default = "default_schema_version")]
    pub schema_version: u32,
    pub id: Uuid,
    #[serde(default)]
    pub kind: RonaKind,
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub author: String,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub category: String,
    /// Daftar tujuan aplikasi yang mendukung paket ini (kosong = universal / semua aplikasi).
    #[serde(default)]
    pub targets: Vec<RonaTarget>,
    #[serde(default)]
    pub canvas: CanvasSpec,
    #[serde(default)]
    pub duration: Option<f64>,
    /// Ekstensi bebas (`app`, dll.) yang dimiliki crate tool; core hanya menyimpannya apa adanya.
    #[serde(default, flatten, skip_serializing_if = "HashMap::is_empty")]
    pub extensions: HashMap<String, serde_json::Value>,
    pub created_at: i64,
    pub updated_at: i64,
}

fn default_schema_version() -> u32 {
    CURRENT_SCHEMA_VERSION
}

impl RonaManifest {
    pub fn from_root(root: &Rona) -> Self {
        let now = Utc::now().timestamp();
        let mut manifest = Self {
            schema_version: CURRENT_SCHEMA_VERSION,
            id: root.id,
            kind: root.kind.clone(),
            name: root.name.clone(),
            description: String::new(),
            author: String::new(),
            tags: Vec::new(),
            category: String::new(),
            targets: Vec::new(),
            canvas: root.canvas.clone().unwrap_or_default(),
            duration: root.timing.duration.or_else(|| root.effective_duration()),
            extensions: HashMap::new(),
            created_at: now,
            updated_at: now,
        };
        if let Some(serde_json::Value::Object(obj)) = root.extra.get(SCRIPT_PACKAGE_MANIFEST_KEY) {
            if let Some(s) = obj.get("name").and_then(|v| v.as_str()) {
                manifest.name = s.to_string();
            }
            if let Some(s) = obj.get("description").and_then(|v| v.as_str()) {
                manifest.description = s.to_string();
            }
            if let Some(s) = obj.get("author").and_then(|v| v.as_str()) {
                manifest.author = s.to_string();
            }
            if let Some(s) = obj.get("category").and_then(|v| v.as_str()) {
                manifest.category = s.to_string();
            }
            if let Some(arr) = obj.get("tags").and_then(|v| v.as_array()) {
                manifest.tags = arr
                    .iter()
                    .filter_map(|v| v.as_str().map(str::to_string))
                    .collect();
            }
            if let Some(arr) = obj.get("targets").and_then(|v| v.as_array()) {
                manifest.targets = arr
                    .iter()
                    .filter_map(|v| v.as_str())
                    .map(RonaTarget::new)
                    .collect();
            }
            if let Some(k_val) = obj.get("kind") {
                if let Ok(k) = serde_json::from_value::<RonaKind>(k_val.clone()) {
                    manifest.kind = k;
                }
            }
        }
        manifest
    }

    /// Memeriksa apakah paket ini ditujukan untuk `target`.
    /// Jika `targets` kosong, paket dianggap universal (berlaku untuk semua tujuan).
    pub fn supports_target(&self, target: &RonaTarget) -> bool {
        self.targets.is_empty() || self.targets.contains(target)
    }

    pub fn with_targets(mut self, targets: impl IntoIterator<Item = RonaTarget>) -> Self {
        self.targets = targets.into_iter().collect();
        self
    }

    /// Membaca ekstensi bertipe dari manifest.
    pub fn extension<T: serde::de::DeserializeOwned>(&self, key: &str) -> Option<T> {
        self.extensions
            .get(key)
            .and_then(|v| serde_json::from_value(v.clone()).ok())
    }

    pub fn with_extension(mut self, key: impl Into<String>, value: serde_json::Value) -> Self {
        self.extensions.insert(key.into(), value);
        self
    }
}

/// Bundel arsip `.rona` terpadu yang menyimpan satu pohon `Rona` beserta aset & thumbnail.
#[derive(Debug, Clone)]
pub struct RonaPackage {
    pub manifest: RonaManifest,
    pub root: Rona,
    pub assets: HashMap<String, Vec<u8>>,
    pub thumbnail_png: Option<Vec<u8>>,
}

impl RonaPackage {
    pub fn new(root: Rona) -> Self {
        let manifest = RonaManifest::from_root(&root);
        Self {
            manifest,
            root,
            assets: HashMap::new(),
            thumbnail_png: None,
        }
    }
}

/// Direktori default pengguna untuk menyimpan paket `.rona` (`Documents/Rona/Library`).
pub fn default_rona_dir() -> PathBuf {
    let base = std::env::var_os("USERPROFILE")
        .or_else(|| std::env::var_os("HOME"))
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    base.join("Documents").join("Rona").join("Library")
}

/// Direktori default elemen `.rona` (`%APPDATA%/Evetry/Rona/elements`).
pub fn default_elements_dir() -> Option<PathBuf> {
    std::env::var_os("APPDATA")
        .or_else(|| std::env::var_os("HOME"))
        .map(|b| {
            PathBuf::from(b)
                .join("Evetry")
                .join("Rona")
                .join("elements")
        })
}

/// Direktori default pustaka template `.rona` buatan pengguna (`%APPDATA%/Evetry/Rona/templates`).
pub fn default_templates_dir() -> Option<PathBuf> {
    std::env::var_os("APPDATA")
        .or_else(|| std::env::var_os("HOME"))
        .map(|b| {
            PathBuf::from(b)
                .join("Evetry")
                .join("Rona")
                .join("templates")
        })
}

fn is_safe_rel_path(path: &str) -> bool {
    !path.is_empty()
        && !path.starts_with('/')
        && !path.contains('\0')
        && !path.split('/').any(|seg| seg == "..")
}

fn write_rona_zip<W: Write + Seek>(writer: W, pkg: &RonaPackage) -> Result<W, RonaError> {
    let mut zip = ZipWriter::new(writer);
    let opts = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);

    let manifest_json = serde_json::to_vec_pretty(&pkg.manifest)?;
    zip.start_file("manifest.json", opts)?;
    zip.write_all(&manifest_json)?;

    let rona_json = serde_json::to_vec_pretty(&pkg.root)?;
    zip.start_file("rona.json", opts)?;
    zip.write_all(&rona_json)?;

    if let Some(ref thumb) = pkg.thumbnail_png {
        zip.start_file("thumbnail.png", opts)?;
        zip.write_all(thumb)?;
    }

    for (rel_path, bytes) in &pkg.assets {
        let normalized = rel_path.replace('\\', "/");
        let clean = normalized.trim_start_matches('/');
        if !is_safe_rel_path(clean) {
            continue;
        }
        let archive_path = format!("assets/{clean}");
        zip.start_file(&archive_path, opts)?;
        zip.write_all(bytes)?;
    }

    let inner = zip.finish()?;
    Ok(inner)
}

/// Menserialisasi `RonaPackage` menjadi buffer byte arsip ZIP `.rona` di memori.
pub fn save_rona_bytes(pkg: &RonaPackage) -> Result<Vec<u8>, RonaError> {
    let cursor = write_rona_zip(Cursor::new(Vec::new()), pkg)?;
    Ok(cursor.into_inner())
}

/// Menyimpan `RonaPackage` ke file `.rona` berbasis arsip ZIP secara atomik.
pub fn save_rona(path: &Path, pkg: &RonaPackage) -> Result<(), RonaError> {
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent)?;
        }
    }

    let tmp_name = format!(
        ".{}.{}.tmp",
        path.file_name().and_then(|n| n.to_str()).unwrap_or("rona"),
        Uuid::new_v4()
    );
    let tmp_path = match path.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => parent.join(tmp_name),
        _ => PathBuf::from(tmp_name),
    };

    let write_res = (|| -> Result<(), RonaError> {
        let file = File::create(&tmp_path)?;
        let file = write_rona_zip(file, pkg)?;
        file.sync_all()?;
        Ok(())
    })();

    if let Err(err) = write_res {
        let _ = std::fs::remove_file(&tmp_path);
        return Err(err);
    }

    if let Err(err) = std::fs::rename(&tmp_path, path) {
        if path.exists() {
            let _ = std::fs::remove_file(path);
            if let Err(err2) = std::fs::rename(&tmp_path, path) {
                let _ = std::fs::remove_file(&tmp_path);
                return Err(err2.into());
            }
        } else {
            let _ = std::fs::remove_file(&tmp_path);
            return Err(err.into());
        }
    }
    Ok(())
}

/// Migrasi bertahap JSON pohon `Rona` dari versi skema lama ke `CURRENT_SCHEMA_VERSION`.
fn migrate_legacy_node_fields(node: &mut serde_json::Value) {
    let Some(obj) = node.as_object_mut() else {
        return;
    };
    let (vis, lck, zi, muted) =
        if let Some(timing) = obj.get_mut("timing").and_then(|v| v.as_object_mut()) {
            let _ = timing.remove("solo");
            (
                timing.remove("visible"),
                timing.remove("locked"),
                timing.remove("z_index"),
                timing.remove("muted"),
            )
        } else {
            (None, None, None, None)
        };
    let eq = obj
        .get_mut("style")
        .and_then(|v| v.as_object_mut())
        .and_then(|st| st.remove("audio_eq"));
    let (body_muted, body_vol, body_fade_in, body_fade_out, body_pan) =
        if let Some(body) = obj.get_mut("body").and_then(|v| v.as_object_mut()) {
            let btype = body.get("type").and_then(|v| v.as_str()).unwrap_or("");
            if btype == "video" || btype == "audio" {
                (
                    body.remove("muted"),
                    body.remove("volume"),
                    body.remove("fade_in"),
                    body.remove("fade_out"),
                    body.remove("pan"),
                )
            } else {
                (None, None, None, None, None)
            }
        } else {
            (None, None, None, None, None)
        };

    if let Some(v) = vis {
        obj.entry("visible".to_string()).or_insert(v);
    }
    if let Some(v) = lck {
        obj.entry("locked".to_string()).or_insert(v);
    }
    if let Some(v) = zi {
        let pl = obj
            .entry("placement".to_string())
            .or_insert_with(|| serde_json::json!({}));
        if let Some(pl_obj) = pl.as_object_mut() {
            pl_obj.entry("z_index".to_string()).or_insert(v);
        }
    }
    if muted.is_some()
        || eq.is_some()
        || body_muted.is_some()
        || body_vol.is_some()
        || body_fade_in.is_some()
        || body_fade_out.is_some()
        || body_pan.is_some()
    {
        let aud = obj
            .entry("audio".to_string())
            .or_insert_with(|| serde_json::json!({}));
        if let Some(aud_obj) = aud.as_object_mut() {
            if let Some(v) = muted.or(body_muted) {
                aud_obj.entry("muted".to_string()).or_insert(v);
            }
            if let Some(v) = body_vol {
                aud_obj.entry("volume".to_string()).or_insert(v);
            }
            if let Some(v) = body_fade_in {
                aud_obj.entry("fade_in".to_string()).or_insert(v);
            }
            if let Some(v) = body_fade_out {
                aud_obj.entry("fade_out".to_string()).or_insert(v);
            }
            if let Some(v) = body_pan {
                aud_obj.entry("pan".to_string()).or_insert(v);
            }
            if let Some(v) = eq {
                aud_obj.entry("eq".to_string()).or_insert(v);
            }
        }
    }
    if let Some(children) = obj.get_mut("children").and_then(|v| v.as_array_mut()) {
        for ch in children {
            migrate_legacy_node_fields(ch);
        }
    }
}

pub fn migrate_rona_value(
    from_version: u32,
    root_val: &mut serde_json::Value,
) -> Result<(), RonaError> {
    migrate_legacy_node_fields(root_val);
    if from_version > CURRENT_SCHEMA_VERSION {
        return Err(RonaError::InvalidPackage(format!(
            "Versi skema .rona ({}) tidak didukung (maks {})",
            from_version, CURRENT_SCHEMA_VERSION
        )));
    }
    let mut v = from_version;
    while v < CURRENT_SCHEMA_VERSION {
        match v {
            0 => {
                // Normalisasi paket v0: pastikan node root berupa objek JSON valid.
                if !root_val.is_object() {
                    return Err(RonaError::InvalidPackage(
                        "rona.json tidak berbentuk objek JSON".into(),
                    ));
                }
                v = 1;
            }
            _ => break,
        }
    }
    Ok(())
}

/// Membaca `RonaPackage` dari file `.rona` di disk.
pub fn load_rona(path: &Path) -> Result<RonaPackage, RonaError> {
    let bytes = std::fs::read(path)?;
    load_rona_bytes(&bytes)
}

/// Membaca `RonaPackage` dari buffer byte `.rona` (berguna untuk aset bawaan/embedded).
pub fn load_rona_bytes(bytes: &[u8]) -> Result<RonaPackage, RonaError> {
    let cursor = Cursor::new(bytes);
    let mut zip = ZipArchive::new(cursor)?;

    let mut manifest_bytes = Vec::new();
    zip.by_name("manifest.json")
        .map_err(|_| RonaError::InvalidPackage("manifest.json tidak ditemukan di .rona".into()))?
        .read_to_end(&mut manifest_bytes)?;
    let mut manifest: RonaManifest = serde_json::from_slice(&manifest_bytes)?;
    if manifest.schema_version > CURRENT_SCHEMA_VERSION {
        return Err(RonaError::InvalidPackage(format!(
            "Versi skema .rona ({}) lebih baru dari versi yang didukung ({})",
            manifest.schema_version, CURRENT_SCHEMA_VERSION
        )));
    }

    let mut rona_bytes = Vec::new();
    zip.by_name("rona.json")
        .map_err(|_| RonaError::InvalidPackage("rona.json tidak ditemukan di .rona".into()))?
        .read_to_end(&mut rona_bytes)?;
    let mut root_val: serde_json::Value = serde_json::from_slice(&rona_bytes)?;
    migrate_rona_value(manifest.schema_version, &mut root_val)?;
    manifest.schema_version = CURRENT_SCHEMA_VERSION;
    let root: Rona = serde_json::from_value(root_val)?;

    let mut thumbnail_png = None;
    let mut assets = HashMap::new();

    for i in 0..zip.len() {
        let mut entry = zip.by_index(i)?;
        if entry.is_dir() {
            continue;
        }
        let name = entry.name().replace('\\', "/");
        if name == "thumbnail.png" {
            let mut buf = Vec::new();
            entry.read_to_end(&mut buf)?;
            thumbnail_png = Some(buf);
        } else if let Some(rel) = name.strip_prefix("assets/") {
            let rel = rel.trim_start_matches('/');
            if is_safe_rel_path(rel) {
                let mut buf = Vec::new();
                entry.read_to_end(&mut buf)?;
                assets.insert(rel.to_string(), buf);
            }
        }
    }

    Ok(RonaPackage {
        manifest,
        root,
        assets,
        thumbnail_png,
    })
}

fn load_rona_manifest(path: &Path) -> Result<RonaManifest, RonaError> {
    let file = File::open(path)?;
    let mut zip = ZipArchive::new(file)?;
    let mut manifest_bytes = Vec::new();
    zip.by_name("manifest.json")
        .map_err(|_| RonaError::InvalidPackage("manifest.json tidak ditemukan di .rona".into()))?
        .read_to_end(&mut manifest_bytes)?;
    Ok(serde_json::from_slice(&manifest_bytes)?)
}

/// Memindai seluruh file `.rona` di sebuah direktori dan mengembalikan `(PathBuf, RonaManifest)`.
pub fn scan_rona_dir(dir: &Path) -> Vec<(PathBuf, RonaManifest)> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if path
            .extension()
            .and_then(|s| s.to_str())
            .is_some_and(|ext| ext.eq_ignore_ascii_case(RONA_EXTENSION))
        {
            if let Ok(manifest) = load_rona_manifest(&path) {
                out.push((path, manifest));
            }
        }
    }
    out.sort_by(|a, b| a.1.name.cmp(&b.1.name));
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::RonaBody;

    fn build_rona_zip(manifest_val: &serde_json::Value, root: &Rona) -> Vec<u8> {
        let mut cursor = Cursor::new(Vec::new());
        {
            let mut zip = ZipWriter::new(&mut cursor);
            let opts = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
            zip.start_file("manifest.json", opts).unwrap();
            zip.write_all(&serde_json::to_vec(manifest_val).unwrap())
                .unwrap();
            zip.start_file("rona.json", opts).unwrap();
            zip.write_all(&serde_json::to_vec(root).unwrap()).unwrap();
            zip.finish().unwrap();
        }
        cursor.into_inner()
    }

    #[test]
    fn test_schema_version_migration_and_future_rejection() {
        let root = Rona::new(RonaKind::Project, "SchemaTest", RonaBody::Empty);

        // 1. migrate_rona_value(0, &mut val) succeeds on valid JSON object
        let mut val = serde_json::to_value(&root).unwrap();
        assert!(migrate_rona_value(0, &mut val).is_ok());

        // 2. load_rona_bytes rejects schema_version = CURRENT_SCHEMA_VERSION + 1
        let manifest = RonaManifest::from_root(&root);
        let mut future_manifest = serde_json::to_value(&manifest).unwrap();
        future_manifest["schema_version"] = serde_json::json!(CURRENT_SCHEMA_VERSION + 1);
        let future_bytes = build_rona_zip(&future_manifest, &root);
        let future_res = load_rona_bytes(&future_bytes);
        assert!(
            matches!(future_res, Err(RonaError::InvalidPackage(_))),
            "expected InvalidPackage error for future schema_version, got {future_res:?}"
        );

        // 3. Omitted schema_version defaults to CURRENT_SCHEMA_VERSION
        let mut legacy_manifest = serde_json::to_value(&manifest).unwrap();
        legacy_manifest
            .as_object_mut()
            .unwrap()
            .remove("schema_version");
        let legacy_bytes = build_rona_zip(&legacy_manifest, &root);
        let loaded = load_rona_bytes(&legacy_bytes)
            .expect("package without schema_version should default to CURRENT_SCHEMA_VERSION");
        assert_eq!(loaded.manifest.schema_version, CURRENT_SCHEMA_VERSION);
        assert_eq!(loaded.root.name, "SchemaTest");
    }

    #[test]
    fn test_save_rona_bytes_roundtrip() {
        let root = Rona::new(
            RonaKind::Template,
            "BytesRoundtrip",
            RonaBody::Text(crate::TextDoc::plain("Halo {{nama}}")),
        );
        let mut pkg = RonaPackage::new(root);
        pkg.manifest.targets = vec![RonaTarget::from_static("forma"), RonaTarget::from_static("reel")];
        pkg.assets
            .insert("fonts/inter.ttf".to_string(), b"font-bytes".to_vec());
        pkg.thumbnail_png = Some(vec![0x89, b'P', b'N', b'G']);

        let bytes = save_rona_bytes(&pkg).expect("save_rona_bytes should succeed");
        let loaded = load_rona_bytes(&bytes).expect("load_rona_bytes should succeed");

        assert_eq!(loaded.manifest.schema_version, CURRENT_SCHEMA_VERSION);
        assert_eq!(loaded.root.name, "BytesRoundtrip");
        assert_eq!(
            loaded.assets.get("fonts/inter.ttf").map(Vec::as_slice),
            Some(b"font-bytes".as_slice())
        );
        assert_eq!(
            loaded.thumbnail_png.as_deref(),
            Some(&[0x89, b'P', b'N', b'G'][..])
        );
    }
}
