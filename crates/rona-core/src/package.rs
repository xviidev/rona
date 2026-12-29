//! Format paket portabel `.rona` (ZIP: `manifest.json`, `scene.json`, `assets/`, `thumbnail.png`)
//! untuk Rona Schema v1 (`CURRENT_SCHEMA_VERSION = 1`).

use std::borrow::Cow;
use std::collections::HashMap;
use std::fs::File;
use std::io::{Cursor, Read, Seek, Write};
use std::path::Path;

use chrono::Utc;
use serde::{Deserialize, Serialize};
use uuid::Uuid;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

use crate::{RonaError, Scene};

/// Ekstensi file standar paket Rona.
pub const RONA_EXTENSION: &str = "rona";

/// Versi skema dokumen `.rona` saat ini (Schema v1; skema pra-rilis lama adalah `v0`).
pub const CURRENT_SCHEMA_VERSION: u32 = 1;

/// Jumlah entri maksimum dalam satu arsip `.rona` (perlindungan zip-bomb).
pub const MAX_PACKAGE_ENTRIES: usize = 100_000;
/// Ukuran maksimum hasil dekompresi `manifest.json` / `scene.json`.
pub const MAX_JSON_ENTRY_BYTES: u64 = 256 * 1024 * 1024;
/// Ukuran maksimum hasil dekompresi satu aset atau thumbnail.
pub const MAX_ASSET_ENTRY_BYTES: u64 = 1024 * 1024 * 1024;
/// Total byte hasil dekompresi seluruh arsip.
pub const MAX_PACKAGE_TOTAL_BYTES: u64 = 4 * 1024 * 1024 * 1024;

/// Memastikan nama entri arsip relatif, memakai `/`, dan tidak mengandung `.`/`..`/kosong.
fn is_safe_entry_name(name: &str) -> bool {
    !name.is_empty()
        && !name.starts_with('/')
        && !name.contains(['\\', ':', '\0'])
        && name
            .split('/')
            .all(|part| !part.is_empty() && part != "." && part != "..")
}

fn read_limited<R: Read>(reader: R, limit: u64, name: &str) -> Result<Vec<u8>, RonaError> {
    let mut buf = Vec::new();
    reader.take(limit.saturating_add(1)).read_to_end(&mut buf)?;
    if buf.len() as u64 > limit {
        return Err(RonaError::InvalidPackage(format!(
            "Entri `{name}` melebihi batas ukuran {limit} byte"
        )));
    }
    Ok(buf)
}

/// Tag tujuan (aplikasi / ekosistem) terbuka yang selalu dinormalisasi ke huruf kecil.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Target(Cow<'static, str>);

impl Target {
    pub const fn from_static(tag: &'static str) -> Self {
        Self(Cow::Borrowed(tag))
    }

    pub fn new(tag: impl AsRef<str>) -> Self {
        Self(Cow::Owned(tag.as_ref().trim().to_ascii_lowercase()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Display for Target {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl From<&str> for Target {
    fn from(s: &str) -> Self {
        Self::new(s)
    }
}

/// Metadata tingkat paket untuk file `.rona` (Schema v1).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Manifest {
    #[serde(default = "default_schema_version")]
    pub schema_version: u32,
    pub id: Uuid,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub role: Option<String>,
    pub name: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub description: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub author: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<String>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub category: String,
    /// Tag opsional dari aplikasi (mis. `"forma"` / `"reel"` / `"all"` / daftar koma; tidak dihardcode oleh core).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub mode: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub targets: Vec<Target>,
    pub width: u32,
    pub height: u32,
    pub fps: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub duration: Option<f64>,
    #[serde(default, flatten, skip_serializing_if = "HashMap::is_empty")]
    pub extensions: HashMap<String, serde_json::Value>,
    pub created_at: i64,
    pub updated_at: i64,
}

fn default_schema_version() -> u32 {
    CURRENT_SCHEMA_VERSION
}

impl Manifest {
    pub fn from_scene(scene: &Scene) -> Self {
        let now = Utc::now().timestamp();
        Self {
            schema_version: CURRENT_SCHEMA_VERSION,
            id: scene.root.id,
            role: scene.root.role.clone(),
            name: scene.root.name.clone(),
            description: String::new(),
            author: String::new(),
            tags: Vec::new(),
            category: String::new(),
            mode: String::new(),
            targets: Vec::new(),
            width: scene.width,
            height: scene.height,
            fps: scene.fps,
            duration: scene.effective_duration(),
            extensions: HashMap::new(),
            created_at: now,
            updated_at: now,
        }
    }

    pub fn supports_target(&self, target: &Target) -> bool {
        self.targets.is_empty() || self.targets.contains(target)
    }

    /// Returns true when this package supports `mode` (empty, `"all"`, or comma-separated match, case-insensitive).
    pub fn supports_mode(&self, mode: &str) -> bool {
        crate::catalog::package_supports_mode(&self.mode, mode)
    }

    pub fn extension<T: serde::de::DeserializeOwned>(&self, key: &str) -> Option<T> {
        self.extensions
            .get(key)
            .and_then(|v| serde_json::from_value(v.clone()).ok())
    }

    pub fn with_extension<T: Serialize>(
        mut self,
        key: impl Into<String>,
        val: &T,
    ) -> Result<Self, RonaError> {
        self.extensions
            .insert(key.into(), serde_json::to_value(val)?);
        Ok(self)
    }
}

/// Paket `.rona` lengkap di memori.
#[derive(Debug, Clone, PartialEq)]
pub struct Package {
    pub manifest: Manifest,
    pub scene: Scene,
    /// Peta `rel_path` (di dalam `assets/`) -> byte mentah aset.
    pub assets: HashMap<String, Vec<u8>>,
    pub thumbnail_png: Option<Vec<u8>>,
}

impl Package {
    pub fn from_scene(scene: Scene) -> Self {
        let manifest = Manifest::from_scene(&scene);
        Self {
            manifest,
            scene,
            assets: HashMap::new(),
            thumbnail_png: None,
        }
    }
}

/// Menyimpan paket `.rona` ke byte in-memory (ZIP).
pub fn save_package_bytes(pkg: &Package) -> Result<Vec<u8>, RonaError> {
    let mut cursor = Cursor::new(Vec::new());
    write_package_zip(pkg, &mut cursor)?;
    Ok(cursor.into_inner())
}

/// Menyimpan paket `.rona` secara atomik ke disk.
pub fn save_package(path: impl AsRef<Path>, pkg: &Package) -> Result<(), RonaError> {
    let path = path.as_ref();
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent)?;
        }
    }
    let tmp = path.with_extension("rona.tmp");
    let write_result = (|| -> Result<(), RonaError> {
        let mut file = File::create(&tmp)?;
        write_package_zip(pkg, &mut file)?;
        file.sync_all()?;
        Ok(())
    })();
    if let Err(e) = write_result {
        let _ = std::fs::remove_file(&tmp);
        return Err(e);
    }
    if let Err(e) = std::fs::rename(&tmp, path) {
        let _ = std::fs::remove_file(&tmp);
        return Err(e.into());
    }
    Ok(())
}

/// Memuat paket `.rona` dari byte in-memory.
pub fn load_package_bytes(bytes: &[u8]) -> Result<Package, RonaError> {
    let cursor = Cursor::new(bytes);
    read_package_zip(cursor)
}

/// Memuat paket `.rona` dari disk.
pub fn load_package(path: impl AsRef<Path>) -> Result<Package, RonaError> {
    let file = File::open(path)?;
    read_package_zip(file)
}

fn write_package_zip<W: Write + Seek>(pkg: &Package, writer: W) -> Result<(), RonaError> {
    let mut zip = ZipWriter::new(writer);
    let opts = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);

    let manifest_bytes = serde_json::to_vec_pretty(&pkg.manifest)?;
    zip.start_file("manifest.json", opts)?;
    zip.write_all(&manifest_bytes)?;

    let scene_bytes = serde_json::to_vec_pretty(&pkg.scene)?;
    zip.start_file("scene.json", opts)?;
    zip.write_all(&scene_bytes)?;

    if let Some(ref thumb) = pkg.thumbnail_png {
        zip.start_file("thumbnail.png", opts)?;
        zip.write_all(thumb)?;
    }

    let mut asset_keys: Vec<&String> = pkg.assets.keys().collect();
    asset_keys.sort();
    for rel in asset_keys {
        let entry_name = if rel.starts_with("assets/") {
            rel.clone()
        } else {
            format!("assets/{rel}")
        };
        if !is_safe_entry_name(&entry_name) {
            return Err(RonaError::InvalidPackage(format!(
                "Nama aset tidak aman: `{rel}`"
            )));
        }
        zip.start_file(entry_name, opts)?;
        zip.write_all(&pkg.assets[rel])?;
    }

    zip.finish()?;
    Ok(())
}

fn read_package_zip<R: Read + Seek>(reader: R) -> Result<Package, RonaError> {
    let mut archive = ZipArchive::new(reader)?;
    if archive.len() > MAX_PACKAGE_ENTRIES {
        return Err(RonaError::InvalidPackage(format!(
            "Arsip memiliki terlalu banyak entri ({} > {MAX_PACKAGE_ENTRIES})",
            archive.len()
        )));
    }
    let mut total_bytes: u64 = 0;
    let mut manifest_raw: Option<Vec<u8>> = None;
    let mut scene_raw: Option<Vec<u8>> = None;
    let mut thumbnail_png: Option<Vec<u8>> = None;
    let mut assets = HashMap::new();

    for i in 0..archive.len() {
        let mut entry = archive.by_index(i)?;
        if entry.is_dir() {
            continue;
        }
        let name = entry.name()?.into_owned();
        if !is_safe_entry_name(&name) {
            return Err(RonaError::InvalidPackage(format!(
                "Nama entri arsip tidak aman: `{name}`"
            )));
        }
        let limit = if name == "manifest.json" || name == "scene.json" {
            MAX_JSON_ENTRY_BYTES
        } else {
            MAX_ASSET_ENTRY_BYTES
        };
        if entry.size() > limit {
            return Err(RonaError::InvalidPackage(format!(
                "Entri `{name}` melebihi batas ukuran {limit} byte"
            )));
        }
        let buf = read_limited(&mut entry, limit, &name)?;
        total_bytes = total_bytes.saturating_add(buf.len() as u64);
        if total_bytes > MAX_PACKAGE_TOTAL_BYTES {
            return Err(RonaError::InvalidPackage(
                "Total ukuran arsip melebihi batas yang diizinkan".into(),
            ));
        }
        match name.as_str() {
            "manifest.json" => manifest_raw = Some(buf),
            "scene.json" => scene_raw = Some(buf),
            "thumbnail.png" => thumbnail_png = Some(buf),
            _ if name.starts_with("assets/") => {
                assets.insert(name, buf);
            }
            _ => {}
        }
    }

    let scene_bytes = scene_raw
        .ok_or_else(|| RonaError::InvalidPackage("Berkas `scene.json` tidak ditemukan".into()))?;
    let scene: Scene = serde_json::from_slice(&scene_bytes)?;

    let manifest: Manifest = match manifest_raw {
        Some(bytes) => serde_json::from_slice(&bytes)?,
        None => Manifest::from_scene(&scene),
    };
    if manifest.schema_version > CURRENT_SCHEMA_VERSION {
        return Err(RonaError::InvalidPackage(format!(
            "schema_version {} tidak didukung (maksimum {CURRENT_SCHEMA_VERSION}); perbarui aplikasi",
            manifest.schema_version
        )));
    }

    Ok(Package {
        manifest,
        scene,
        assets,
        thumbnail_png,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn zip_with(entries: &[(&str, &[u8])]) -> Vec<u8> {
        let mut cursor = Cursor::new(Vec::new());
        {
            let mut zip = ZipWriter::new(&mut cursor);
            let opts = SimpleFileOptions::default();
            for (name, data) in entries {
                zip.start_file(*name, opts).unwrap();
                zip.write_all(data).unwrap();
            }
            zip.finish().unwrap();
        }
        cursor.into_inner()
    }

    fn scene_json() -> Vec<u8> {
        serde_json::to_vec(&Scene::new("T", 640, 360, 30)).unwrap()
    }

    #[test]
    fn roundtrip_preserves_scene_and_assets() {
        let mut pkg = Package::from_scene(Scene::new("T", 640, 360, 30));
        pkg.assets.insert("assets/a.bin".into(), vec![1, 2, 3]);
        let bytes = save_package_bytes(&pkg).unwrap();
        let loaded = load_package_bytes(&bytes).unwrap();
        assert_eq!(loaded.scene, pkg.scene);
        assert_eq!(loaded.assets.get("assets/a.bin"), Some(&vec![1, 2, 3]));
    }

    #[test]
    fn rejects_path_traversal_entries_on_read() {
        let scene = scene_json();
        for bad in ["assets/../evil", "/abs", "assets\\x", "assets//x", "C:/x"] {
            let bytes = zip_with(&[("scene.json", &scene), (bad, b"x")]);
            assert!(
                matches!(load_package_bytes(&bytes), Err(RonaError::InvalidPackage(_))),
                "must reject {bad}"
            );
        }
    }

    #[test]
    fn rejects_unsafe_asset_name_on_write() {
        let mut pkg = Package::from_scene(Scene::new("T", 64, 64, 30));
        pkg.assets.insert("../evil".into(), vec![0]);
        assert!(matches!(
            save_package_bytes(&pkg),
            Err(RonaError::InvalidPackage(_))
        ));
    }

    #[test]
    fn rejects_future_schema_version() {
        let pkg = Package::from_scene(Scene::new("T", 64, 64, 30));
        let mut manifest = serde_json::to_value(&pkg.manifest).unwrap();
        manifest["schema_version"] = serde_json::json!(CURRENT_SCHEMA_VERSION + 1);
        let bytes = zip_with(&[
            ("scene.json", &scene_json()),
            ("manifest.json", &serde_json::to_vec(&manifest).unwrap()),
        ]);
        assert!(matches!(
            load_package_bytes(&bytes),
            Err(RonaError::InvalidPackage(_))
        ));
    }

    #[test]
    fn read_limited_enforces_limit() {
        assert!(read_limited(&[0u8; 10][..], 10, "x").is_ok());
        assert!(read_limited(&[0u8; 11][..], 10, "x").is_err());
    }

    #[test]
    fn missing_scene_is_invalid() {
        let bytes = zip_with(&[("manifest.json", b"{}")]);
        assert!(load_package_bytes(&bytes).is_err());
    }

    #[test]
    fn manifest_mode_roundtrip_and_supports_mode() {
        let mut pkg = Package::from_scene(Scene::new("T", 64, 64, 30));
        assert!(pkg.manifest.mode.is_empty());
        assert!(pkg.manifest.supports_mode("forma"));
        assert!(pkg.manifest.supports_mode("reel"));

        // Empty mode is omitted when serialized
        let empty_json = serde_json::to_string(&pkg.manifest).unwrap();
        assert!(!empty_json.contains("\"mode\""));

        // Comma-separated mode roundtrip
        pkg.manifest.mode = "forma, reel".to_string();
        assert!(pkg.manifest.supports_mode("FORMA"));
        assert!(pkg.manifest.supports_mode("reel"));
        assert!(!pkg.manifest.supports_mode("audio"));

        let bytes = save_package_bytes(&pkg).unwrap();
        let loaded = load_package_bytes(&bytes).unwrap();
        assert_eq!(loaded.manifest.mode, "forma, reel");
    }
}
