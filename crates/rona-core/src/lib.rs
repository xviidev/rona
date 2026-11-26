pub mod element;
pub mod package;
pub mod scene;
pub mod template;

use chrono::Utc;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Debug, thiserror::Error)]
pub enum RonaError {
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("Serialization error: {0}")]
    Json(#[from] serde_json::Error),
    #[error("Zip package error: {0}")]
    Zip(#[from] zip::result::ZipError),
    #[error("Aset tidak ditemukan: {0}")]
    AssetNotFound(Uuid),
    #[error("Format file .rona tidak valid: {0}")]
    InvalidPackage(String),
}

/// Dokumen Proyek Terpadu Rona (Sumber Kebenaran Tunggal / Single Source of Truth)
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RonaProject {
    pub version: u32,
    pub id: Uuid,
    pub title: String,
    pub created_at: i64,
    pub updated_at: i64,

    /// Pengaturan dasar render & komposisi (resolusi & framerate target)
    pub settings: ProjectSettings,

    /// Shared Central Asset Pool (Semua foto, video, audio dipakai bersama lintas tool)
    pub assets: Vec<SharedAsset>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProjectSettings {
    pub width: u32,
    pub height: u32,
    pub fps: u32,
}

impl Default for ProjectSettings {
    fn default() -> Self {
        Self {
            width: 1080,
            height: 1920, // 9:16 vertikal
            fps: 30,
        }
    }
}

impl Default for RonaProject {
    fn default() -> Self {
        let now = Utc::now().timestamp();
        Self {
            version: 1,
            id: Uuid::new_v4(),
            title: "Proyek Rona #1".to_string(),
            created_at: now,
            updated_at: now,
            settings: ProjectSettings::default(),
            assets: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AssetKind {
    Image,
    Video,
    Audio,
    Font,
}

/// Aset media bersama yang bisa diakses dan digunakan oleh Forma, Reel, Still, maupun Spark
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SharedAsset {
    pub id: Uuid,
    pub name: String,
    pub kind: AssetKind,
    /// Path relatif di dalam arsip `.rona`, misalnya `assets/8f3b2a.mp4`
    pub rel_path: String,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub duration_seconds: Option<f64>,
    pub tags: Vec<String>,
}

impl RonaProject {
    pub fn add_asset(&mut self, name: String, kind: AssetKind, rel_path: String) -> Uuid {
        let id = Uuid::new_v4();
        self.assets.push(SharedAsset {
            id,
            name,
            kind,
            rel_path,
            width: None,
            height: None,
            duration_seconds: None,
            tags: Vec::new(),
        });
        self.touch();
        id
    }

    pub fn find_asset(&self, id: Uuid) -> Option<&SharedAsset> {
        self.assets.iter().find(|a| a.id == id)
    }

    pub fn touch(&mut self) {
        self.updated_at = Utc::now().timestamp();
    }
}
