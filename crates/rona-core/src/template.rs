use crate::scene::{CanvasSpec, FontSpec, SceneLayer};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs::File;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use uuid::Uuid;
use zip::write::SimpleFileOptions;
use zip::{ZipArchive, ZipWriter};

#[derive(Debug, thiserror::Error)]
pub enum TemplateError {
    #[error("Input wajib diisi: {0}")]
    MissingInput(String),
    #[error("Format data binding salah: {0}")]
    InvalidBinding(String),
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("JSON error: {0}")]
    Json(#[from] serde_json::Error),
    #[error("Zip error: {0}")]
    Zip(#[from] zip::result::ZipError),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InputSection {
    pub id: String,
    pub label: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SelectOption {
    pub value: String,
    pub label: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum TemplateInputKind {
    Text {
        #[serde(default)]
        default_value: Option<String>,
        #[serde(default)]
        max_length: Option<usize>,
    },
    Textarea {
        #[serde(default)]
        default_value: Option<String>,
        #[serde(default)]
        max_length: Option<usize>,
        #[serde(default)]
        rows: Option<u8>,
        #[serde(default)]
        formats: Vec<String>, // e.g. ["highlight"]
    },
    Range {
        default_value: f32,
        min: f32,
        max: f32,
        step: f32,
    },
    Color {
        default_value: String,
    },
    Image {
        #[serde(default)]
        default_value: Option<String>,
        #[serde(default)]
        aspect_ratio: Option<String>,
    },
    Video {
        #[serde(default)]
        default_value: Option<String>,
        #[serde(default)]
        min_duration: Option<f64>,
    },
    Audio {
        #[serde(default)]
        duck_against_voice: bool,
    },
    Boolean {
        default_value: bool,
    },
    Select {
        default_value: String,
        options: Vec<SelectOption>,
    },
    /// Referensi data terstruktur (mis. produk katalog, baris CSV, item playlist).
    Record {
        #[serde(default)]
        schema_hint: Option<String>,
    },
}

/// Definisi field input dinamis pada template `.rntf` (setara `inputs` di Forma `manifest.json`).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TemplateInput {
    pub id: String,
    pub label: String,
    /// Jalur binding data, mis. `"page.title"`, `"page.image"`, `"timeline.intro"`.
    pub source: String,
    #[serde(default)]
    pub section: Option<InputSection>,
    #[serde(flatten)]
    pub kind: TemplateInputKind,
}

/// Metadata utama di `manifest.json` dalam file `.rntf`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TemplateManifest {
    pub version: u32,
    pub id: Uuid,
    pub slug: String,
    pub name: String,
    pub description: String,
    pub category: String,
    /// Kosong berarti universal (dapat dipakai lintas tool).
    #[serde(default)]
    pub target_tools: Vec<String>,
    #[serde(default)]
    pub role: Option<String>,
    #[serde(default)]
    pub canvas: CanvasSpec,
    #[serde(default)]
    pub fonts: Vec<FontSpec>,
    #[serde(default)]
    pub layer_order: Vec<String>,
    #[serde(default)]
    pub inputs: Vec<TemplateInput>,
}

/// Susunan layer & node grafis di `layout.json` dalam file `.rntf`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TemplateLayout {
    pub layers: Vec<SceneLayer>,
}

/// Paket template pluggable yang dimuat dari file `.rntf`.
#[derive(Debug, Clone)]
pub struct LoadedTemplate {
    pub manifest: TemplateManifest,
    pub layout: TemplateLayout,
    pub thumbnail_png: Option<Vec<u8>>,
    pub source_path: PathBuf,
}

pub struct TemplateEngine;

impl TemplateEngine {
    /// Direktori AppData default untuk template `.rntf` (`%APPDATA%/Evetry/Rona/templates`).
    pub fn default_templates_dir() -> Option<PathBuf> {
        #[cfg(target_os = "windows")]
        {
            std::env::var_os("APPDATA")
                .map(|base| PathBuf::from(base).join("Evetry").join("Rona").join("templates"))
        }
        #[cfg(not(target_os = "windows"))]
        {
            std::env::var_os("HOME").map(|base| {
                PathBuf::from(base)
                    .join(".config")
                    .join("evetry")
                    .join("rona")
                    .join("templates")
            })
        }
    }

    /// Menyuntikkan data binding ke dalam teks JSON layout (placeholder `{{source}}` atau `{{id}}`).
    pub fn apply_bindings(
        layout: &TemplateLayout,
        bindings: &HashMap<String, String>,
    ) -> Result<TemplateLayout, TemplateError> {
        let mut raw = serde_json::to_string(layout)?;
        for (key, val) in bindings {
            let placeholder = format!("{{{{{}}}}}", key);
            raw = raw.replace(&placeholder, val);
        }
        Ok(serde_json::from_str(&raw)?)
    }

    /// Menyimpan template sebagai arsip `.rntf` (ZIP).
    pub fn save_rntf<P: AsRef<Path>>(
        path: P,
        manifest: &TemplateManifest,
        layout: &TemplateLayout,
        thumbnail_png: Option<&[u8]>,
    ) -> Result<(), TemplateError> {
        let file = File::create(path)?;
        let mut zip = ZipWriter::new(file);
        let opts = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);

        zip.start_file("manifest.json", opts)?;
        zip.write_all(serde_json::to_string_pretty(manifest)?.as_bytes())?;

        zip.start_file("layout.json", opts)?;
        zip.write_all(serde_json::to_string_pretty(layout)?.as_bytes())?;

        if let Some(thumb) = thumbnail_png {
            zip.start_file("thumbnail.png", opts)?;
            zip.write_all(thumb)?;
        }

        zip.finish()?;
        Ok(())
    }

    /// Memuat satu file `.rntf` (ZIP) dari path di disk.
    pub fn load_rntf<P: AsRef<Path>>(path: P) -> Result<LoadedTemplate, TemplateError> {
        let path_ref = path.as_ref();
        let file = File::open(path_ref)?;
        Self::load_rntf_from_reader(file, path_ref.to_path_buf())
    }

    /// Memuat `.rntf` langsung dari byte slice (mis. dari `include_bytes!`).
    pub fn load_rntf_bytes(bytes: &[u8], virtual_name: &str) -> Result<LoadedTemplate, TemplateError> {
        Self::load_rntf_from_reader(std::io::Cursor::new(bytes), PathBuf::from(virtual_name))
    }

    fn load_rntf_from_reader<R: Read + std::io::Seek>(
        reader: R,
        source_path: PathBuf,
    ) -> Result<LoadedTemplate, TemplateError> {
        let mut archive = ZipArchive::new(reader)?;

        let mut manifest_raw = String::new();
        archive
            .by_name("manifest.json")?
            .read_to_string(&mut manifest_raw)?;
        let manifest: TemplateManifest = serde_json::from_str(&manifest_raw)?;

        let mut layout_raw = String::new();
        archive
            .by_name("layout.json")?
            .read_to_string(&mut layout_raw)?;
        let layout: TemplateLayout = serde_json::from_str(&layout_raw)?;

        let thumbnail_png = if let Ok(mut thumb_entry) = archive.by_name("thumbnail.png") {
            let mut buf = Vec::new();
            thumb_entry.read_to_end(&mut buf)?;
            Some(buf)
        } else {
            None
        };

        Ok(LoadedTemplate {
            manifest,
            layout,
            thumbnail_png,
            source_path,
        })
    }

    /// Membaca file aset internal dari dalam arsip `.rntf` (mis. `"assets/evetry-logo.svg"`).
    pub fn read_asset_bytes<P: AsRef<Path>>(
        rntf_path: P,
        rel_path: &str,
    ) -> Result<Vec<u8>, TemplateError> {
        let file = File::open(rntf_path)?;
        let mut archive = ZipArchive::new(file)?;
        let mut entry = archive.by_name(rel_path)?;
        let mut buf = Vec::new();
        entry.read_to_end(&mut buf)?;
        Ok(buf)
    }

    /// Memindai seluruh file `.rntf` dari sebuah direktori (mis. folder AppData).
    pub fn scan_dir<P: AsRef<Path>>(dir: P) -> Vec<LoadedTemplate> {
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
            if path.extension().and_then(|e| e.to_str()) == Some("rntf") {
                match Self::load_rntf(&path) {
                    Ok(tpl) => loaded.push(tpl),
                    Err(e) => tracing::warn!("Gagal memuat template {:?}: {}", path, e),
                }
            }
        }
        loaded
    }
}
