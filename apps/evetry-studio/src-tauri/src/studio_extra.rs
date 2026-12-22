//! Penyimpanan lokal (Recent Projects, Brand Kit, Settings), Template bawaan,
//! dan parser perintah AI lokal (offline) untuk Rona Studio (Schema v1).

use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};

use std::time::{SystemTime, UNIX_EPOCH};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

fn config_dir() -> PathBuf {
    if let Some(d) = std::env::var_os("APPDATA").or_else(|| std::env::var_os("XDG_CONFIG_HOME")) {
        let p = PathBuf::from(d).join("rona-studio");
        let _ = std::fs::create_dir_all(&p);
        return p;
    }
    if let Some(h) = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")) {
        let p = PathBuf::from(h).join(".rona-studio");
        let _ = std::fs::create_dir_all(&p);
        return p;
    }
    std::env::temp_dir().join("rona-studio")
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RecentProjectEntry {
    pub name: String,
    pub path: String,
    pub width: u32,
    pub height: u32,
    pub updated_at: i64,
}

static RECENT_CACHE: OnceLock<Mutex<Vec<RecentProjectEntry>>> = OnceLock::new();
static BRAND_KIT_CACHE: OnceLock<Mutex<BrandKit>> = OnceLock::new();

fn recent_cache() -> &'static Mutex<Vec<RecentProjectEntry>> {
    RECENT_CACHE.get_or_init(|| {
        let p = config_dir().join("recent_projects.json");
        let loaded = std::fs::read_to_string(p)
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default();
        Mutex::new(loaded)
    })
}

pub fn load_recent_projects() -> Vec<RecentProjectEntry> {
    recent_cache().lock().map(|g| g.clone()).unwrap_or_default()
}

pub fn record_recent_project(name: &str, path: &str, width: u32, height: u32) -> Vec<RecentProjectEntry> {
    let mut list = load_recent_projects();
    list.retain(|e| e.path != path);
    list.insert(
        0,
        RecentProjectEntry {
            name: name.to_string(),
            path: path.to_string(),
            width,
            height,
            updated_at: SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0),
        },
    );
    list.truncate(20);
    if let Ok(mut guard) = recent_cache().lock() {
        *guard = list.clone();
    }
    let p = config_dir().join("recent_projects.json");
    if let Ok(text) = serde_json::to_string_pretty(&list) {
        let _ = std::fs::write(p, text);
    }
    list
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BrandKit {
    pub brand_name: String,
    pub colors: Vec<String>,
    pub font_family: String,
}

impl Default for BrandKit {
    fn default() -> Self {
        Self {
            brand_name: "Rona Brand".to_string(),
            colors: vec![
                "#2563EB".to_string(),
                "#F43F5E".to_string(),
                "#10B981".to_string(),
                "#F59E0B".to_string(),
                "#0F172A".to_string(),
                "#F8FAFC".to_string(),
            ],
            font_family: "Inter".to_string(),
        }
    }
}

fn brand_kit_cache() -> &'static Mutex<BrandKit> {
    BRAND_KIT_CACHE.get_or_init(|| {
        let p = config_dir().join("brand_kit.json");
        let loaded = std::fs::read_to_string(p)
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default();
        Mutex::new(loaded)
    })
}

pub fn load_brand_kit() -> BrandKit {
    brand_kit_cache().lock().map(|g| g.clone()).unwrap_or_default()
}

pub fn save_brand_kit(kit: &BrandKit) -> Result<(), String> {
    if let Ok(mut guard) = brand_kit_cache().lock() {
        *guard = kit.clone();
    }
    let p = config_dir().join("brand_kit.json");
    let text = serde_json::to_string_pretty(kit).map_err(|e| e.to_string())?;
    std::fs::write(p, text).map_err(|e| e.to_string())
}

pub fn load_settings() -> Value {
    let p = config_dir().join("settings.json");
    std::fs::read_to_string(p)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_else(|| {
            json!({
                "default_mode": "forma",
                "snap_threshold_px": 5.5,
                "angle_magnet_deg": 3.5,
                "gizmo": {
                    "show_corner_handles": true,
                    "show_edge_handles": true,
                    "show_rotate_handle": true,
                    "show_pivot_handle": true,
                    "rotate_placement": "top",
                    "lock_aspect_ratio": false
                },
                "keymap": {
                    "additive_select": "shift",
                    "constrain": "shift",
                    "from_center": "alt",
                    "bypass_snap": "ctrl",
                    "edit_pivot": "alt",
                    "pan_button": "middle"
                }
            })
        })
}

pub fn save_settings(val: &Value) -> Result<(), String> {
    let p = config_dir().join("settings.json");
    let text = serde_json::to_string_pretty(val).map_err(|e| e.to_string())?;
    std::fs::write(p, text).map_err(|e| e.to_string())
}

