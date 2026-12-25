use rona_core::{default_rona_dir, scan_rona_dir, RonaManifest, RonaTarget};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

const MAX_RECENT_PROJECTS: usize = 16;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RecentTarget {
    Forma,
    Reel,
    Universal,
}

impl RecentTarget {
    pub fn from_manifest(manifest: &RonaManifest) -> Self {
        let has_forma = manifest.targets.contains(&RonaTarget::from_static("forma"));
        let has_reel = manifest.targets.contains(&RonaTarget::from_static("reel"));
        if has_forma && !has_reel {
            Self::Forma
        } else if has_reel && !has_forma {
            Self::Reel
        } else {
            Self::Universal
        }
    }

    pub fn badge_label(self) -> &'static str {
        match self {
            Self::Forma => "Forma",
            Self::Reel => "Reel",
            Self::Universal => "Rona",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RecentProjectEntry {
    pub path: PathBuf,
    pub name: String,
    pub target: RecentTarget,
    pub width: u32,
    pub height: u32,
    pub fps: u32,
    pub opened_at: u64,
}

#[derive(Debug, Clone)]
pub struct LibraryProjectEntry {
    pub path: PathBuf,
    pub name: String,
    pub target: RecentTarget,
    pub width: u32,
    pub height: u32,
    pub fps: u32,
}

fn recent_index_path() -> PathBuf {
    default_rona_dir().join("recent_projects.json")
}

fn now_unix_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn normalize_path_key(p: &Path) -> String {
    let s = p.to_string_lossy().replace('\\', "/");
    if cfg!(windows) {
        s.to_ascii_lowercase()
    } else {
        s
    }
}

#[derive(Debug, Clone, Default)]
pub struct ProjectLibraryState {
    pub recent: Vec<RecentProjectEntry>,
    pub library: Vec<LibraryProjectEntry>,
}

impl ProjectLibraryState {
    pub fn load_initial() -> Self {
        let mut st = Self::default();
        st.reload_recent();
        st.refresh_library();
        st
    }

    pub fn reload_recent(&mut self) {
        let idx_path = recent_index_path();
        if let Ok(raw) = std::fs::read_to_string(&idx_path) {
            if let Ok(mut list) = serde_json::from_str::<Vec<RecentProjectEntry>>(&raw) {
                list.retain(|e| e.path.is_file());
                list.sort_by(|a, b| b.opened_at.cmp(&a.opened_at));
                list.truncate(MAX_RECENT_PROJECTS);
                self.recent = list;
                return;
            }
        }
        self.recent.clear();
    }

    fn persist_recent(&self) {
        let dir = default_rona_dir();
        let _ = std::fs::create_dir_all(&dir);
        let idx_path = recent_index_path();
        if let Ok(json) = serde_json::to_string_pretty(&self.recent) {
            let _ = std::fs::write(idx_path, json);
        }
    }

    pub fn record_opened(&mut self, path: &Path, manifest: &RonaManifest) {
        let key = normalize_path_key(path);
        self.recent.retain(|e| normalize_path_key(&e.path) != key);
        let name = if manifest.name.trim().is_empty() {
            path.file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("Proyek Rona")
                .to_string()
        } else {
            manifest.name.clone()
        };
        self.recent.insert(
            0,
            RecentProjectEntry {
                path: path.to_path_buf(),
                name,
                target: RecentTarget::from_manifest(manifest),
                width: manifest.canvas.width,
                height: manifest.canvas.height,
                fps: manifest.canvas.fps,
                opened_at: now_unix_secs(),
            },
        );
        self.recent.truncate(MAX_RECENT_PROJECTS);
        self.persist_recent();
    }

    pub fn remove_recent(&mut self, path: &Path) {
        let key = normalize_path_key(path);
        self.recent.retain(|e| normalize_path_key(&e.path) != key);
        self.persist_recent();
    }

    pub fn refresh_library(&mut self) {
        let dir = default_rona_dir();
        let mut items: Vec<LibraryProjectEntry> = scan_rona_dir(&dir)
            .into_iter()
            .map(|(path, manifest)| LibraryProjectEntry {
                path,
                name: manifest.name.clone(),
                target: RecentTarget::from_manifest(&manifest),
                width: manifest.canvas.width,
                height: manifest.canvas.height,
                fps: manifest.canvas.fps,
            })
            .collect();
        items.sort_by(|a, b| a.name.to_ascii_lowercase().cmp(&b.name.to_ascii_lowercase()));
        self.library = items;
    }
}

pub fn shorten_display_path(path: &Path) -> String {
    let s = path.to_string_lossy();
    if s.chars().count() <= 46 {
        return s.into_owned();
    }
    let fname = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or(&s);
    let parent = path
        .parent()
        .and_then(|p| p.file_name())
        .and_then(|n| n.to_str())
        .unwrap_or("");
    if parent.is_empty() {
        format!("…/{fname}")
    } else {
        format!("…/{parent}/{fname}")
    }
}
