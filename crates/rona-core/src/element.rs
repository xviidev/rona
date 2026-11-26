use crate::scene::{CanvasSpec, FontSpec, Keyframe, SceneLayer};
use serde::{Deserialize, Serialize};
use std::fs::File;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use uuid::Uuid;
use zip::write::SimpleFileOptions;
use zip::{ZipArchive, ZipWriter};

#[derive(Debug, thiserror::Error)]
pub enum ElementError {
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("JSON error: {0}")]
    Json(#[from] serde_json::Error),
    #[error("Zip error: {0}")]
    Zip(#[from] zip::result::ZipError),
    #[error("Format .rnef tidak valid: {0}")]
    InvalidElement(String),
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ElementCategory {
    Logo,
    Text,
    Shape,
    Overlay,
    Effect,
    Transition,
    Audio,
    Custom(String),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ElementParamKind {
    Text {
        default: String,
        #[serde(default)]
        max_length: Option<usize>,
    },
    Color {
        default_hex: String,
    },
    Number {
        default: f32,
        min: f32,
        max: f32,
        #[serde(default = "default_step")]
        step: f32,
    },
    Boolean {
        default: bool,
    },
    Select {
        default: String,
        options: Vec<String>,
    },
    Asset {
        accept: String, // e.g. "image/*" | "video/*" | "audio/*"
    },
}

fn default_step() -> f32 {
    0.1
}

/// Parameter yang dapat dikustomisasi pengguna di Inspector untuk elemen `.rnef`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ElementParam {
    pub key: String,
    pub label: String,
    #[serde(flatten)]
    pub kind: ElementParamKind,
}

/// Metadata utama di `manifest.json` dalam file `.rnef`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ElementManifest {
    pub version: u32,
    pub id: Uuid,
    pub title: String,
    pub description: String,
    pub category: ElementCategory,
    /// Kosong berarti universal (dapat dipakai di tool mana saja).
    #[serde(default)]
    pub target_tools: Vec<String>,
    #[serde(default)]
    pub default_duration: Option<f64>,
    #[serde(default)]
    pub fonts: Vec<FontSpec>,
    #[serde(default)]
    pub params: Vec<ElementParam>,
}

/// Penempatan default elemen relatif terhadap kanvas target (mis. 9:16, 16:9).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ElementPlacement {
    /// Rasio lebar elemen terhadap lebar kanvas target (mis. 0.19 = 19% lebar frame).
    #[serde(default)]
    pub width_ratio: Option<f32>,
    /// Posisi X pusat elemen relatif terhadap kanvas target (0.5 = tengah).
    #[serde(default = "default_half")]
    pub x_ratio: f32,
    /// Posisi Y pusat elemen relatif terhadap kanvas target (0.5 = tengah).
    #[serde(default = "default_half")]
    pub y_ratio: f32,
    /// Opasitas dasar elemen (0.0 .. 1.0).
    #[serde(default = "default_one")]
    pub opacity: f32,
}

impl Default for ElementPlacement {
    fn default() -> Self {
        Self {
            width_ratio: None,
            x_ratio: 0.5,
            y_ratio: 0.5,
            opacity: 1.0,
        }
    }
}

fn default_half() -> f32 {
    0.5
}

fn default_one() -> f32 {
    1.0
}

/// Definisi visual & animasi di `definition.json` dalam file `.rnef`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ElementDefinition {
    #[serde(default)]
    pub canvas: CanvasSpec,
    #[serde(default)]
    pub placement: ElementPlacement,
    /// Keyframe level-akar (mis. enter/exit seluruh elemen).
    #[serde(default)]
    pub keyframes: Vec<Keyframe>,
    pub layers: Vec<SceneLayer>,
}

/// Elemen pluggable yang dimuat dari file `.rnef` di folder AppData.
#[derive(Debug, Clone)]
pub struct LoadedElement {
    pub manifest: ElementManifest,
    pub definition: ElementDefinition,
    pub thumbnail_png: Option<Vec<u8>>,
    pub source_path: PathBuf,
}

pub struct ElementPackage;

impl ElementPackage {
    /// Direktori AppData default untuk elemen `.rnef` (`%APPDATA%/Evetry/Rona/elements`).
    pub fn default_elements_dir() -> Option<PathBuf> {
        #[cfg(target_os = "windows")]
        {
            std::env::var_os("APPDATA")
                .map(|base| PathBuf::from(base).join("Evetry").join("Rona").join("elements"))
        }
        #[cfg(not(target_os = "windows"))]
        {
            std::env::var_os("HOME").map(|base| {
                PathBuf::from(base)
                    .join(".config")
                    .join("evetry")
                    .join("rona")
                    .join("elements")
            })
        }
    }

    /// Menyimpan elemen sebagai arsip `.rnef` (ZIP).
    pub fn save_rnef<P: AsRef<Path>>(
        path: P,
        manifest: &ElementManifest,
        definition: &ElementDefinition,
        thumbnail_png: Option<&[u8]>,
    ) -> Result<(), ElementError> {
        let file = File::create(path)?;
        let mut zip = ZipWriter::new(file);
        let opts = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);

        zip.start_file("manifest.json", opts)?;
        zip.write_all(serde_json::to_string_pretty(manifest)?.as_bytes())?;

        zip.start_file("definition.json", opts)?;
        zip.write_all(serde_json::to_string_pretty(definition)?.as_bytes())?;

        if let Some(thumb) = thumbnail_png {
            zip.start_file("thumbnail.png", opts)?;
            zip.write_all(thumb)?;
        }

        zip.finish()?;
        Ok(())
    }

    /// Memuat satu file `.rnef` (ZIP) dari path di disk.
    pub fn load_rnef<P: AsRef<Path>>(path: P) -> Result<LoadedElement, ElementError> {
        let path_ref = path.as_ref();
        let file = File::open(path_ref)?;
        Self::load_rnef_from_reader(file, path_ref.to_path_buf())
    }

    /// Memuat `.rnef` langsung dari byte slice (mis. dari `include_bytes!`).
    pub fn load_rnef_bytes(bytes: &[u8], virtual_name: &str) -> Result<LoadedElement, ElementError> {
        Self::load_rnef_from_reader(std::io::Cursor::new(bytes), PathBuf::from(virtual_name))
    }

    fn load_rnef_from_reader<R: Read + std::io::Seek>(
        reader: R,
        source_path: PathBuf,
    ) -> Result<LoadedElement, ElementError> {
        let mut archive = ZipArchive::new(reader)?;

        let mut manifest_raw = String::new();
        archive
            .by_name("manifest.json")?
            .read_to_string(&mut manifest_raw)?;
        let manifest: ElementManifest = serde_json::from_str(&manifest_raw)?;

        let mut def_raw = String::new();
        archive
            .by_name("definition.json")?
            .read_to_string(&mut def_raw)?;
        let definition: ElementDefinition = serde_json::from_str(&def_raw)?;

        let thumbnail_png = if let Ok(mut thumb_entry) = archive.by_name("thumbnail.png") {
            let mut buf = Vec::new();
            thumb_entry.read_to_end(&mut buf)?;
            Some(buf)
        } else {
            None
        };

        Ok(LoadedElement {
            manifest,
            definition,
            thumbnail_png,
            source_path,
        })
    }

    /// Membaca file aset/shader internal dari dalam arsip `.rnef` (mis. `"assets/logo.svg"` atau `"effect.wgsl"`).
    pub fn read_asset_bytes<P: AsRef<Path>>(
        rnef_path: P,
        rel_path: &str,
    ) -> Result<Vec<u8>, ElementError> {
        let file = File::open(rnef_path)?;
        let mut archive = ZipArchive::new(file)?;
        let mut entry = archive.by_name(rel_path)?;
        let mut buf = Vec::new();
        entry.read_to_end(&mut buf)?;
        Ok(buf)
    }

    /// Memindai seluruh file `.rnef` dari sebuah direktori (mis. folder AppData).
    pub fn scan_dir<P: AsRef<Path>>(dir: P) -> Vec<LoadedElement> {
        let dir_ref = dir.as_ref();
        if !dir_ref.exists() {
            return Vec::new();
        }
        let Ok(entries) = std::fs::read_dir(dir_ref) else {
            return Vec::new();
        };
        let mut loaded = Vec::new();
        for entry in entries.flatten() {
            let path = entry.path();
            if path.extension().and_then(|e| e.to_str()) == Some("rnef") {
                match Self::load_rnef(&path) {
                    Ok(el) => loaded.push(el),
                    Err(e) => tracing::warn!("Gagal memuat elemen {:?}: {}", path, e),
                }
            }
        }
        loaded
    }
}
