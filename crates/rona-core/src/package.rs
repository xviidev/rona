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
    {
        let mut file = File::create(&tmp)?;
        write_package_zip(pkg, &mut file)?;
        file.sync_all()?;
    }
    std::fs::rename(tmp, path)?;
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
        zip.start_file(entry_name, opts)?;
        zip.write_all(&pkg.assets[rel])?;
    }

    zip.finish()?;
    Ok(())
}

fn read_package_zip<R: Read + Seek>(reader: R) -> Result<Package, RonaError> {
    let mut archive = ZipArchive::new(reader)?;
    let mut manifest_raw: Option<Vec<u8>> = None;
    let mut scene_raw: Option<Vec<u8>> = None;
    let mut thumbnail_png: Option<Vec<u8>> = None;
    let mut assets = HashMap::new();

    for i in 0..archive.len() {
        let mut entry = archive.by_index(i)?;
        if entry.is_dir() {
            continue;
        }
        let name = entry.name().to_string();
        let mut buf = Vec::new();
        entry.read_to_end(&mut buf)?;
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

    Ok(Package {
        manifest,
        scene,
        assets,
        thumbnail_png,
    })
}
