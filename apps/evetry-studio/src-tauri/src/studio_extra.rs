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
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub mode: String,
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

pub fn record_recent_project(
    name: &str,
    path: &str,
    width: u32,
    height: u32,
    mode: &str,
) -> Vec<RecentProjectEntry> {
    let mut list = load_recent_projects();
    list.retain(|e| e.path != path);
    list.insert(
        0,
        RecentProjectEntry {
            name: name.to_string(),
            path: path.to_string(),
            width,
            height,
            mode: mode.trim().to_ascii_lowercase(),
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

/// Menormalkan nama berkas dari input UI/clipboard/paket menjadi satu komponen nama berkas aman.
pub fn sanitize_single_filename(raw: &str, fallback: &str) -> String {
    let last = raw.rsplit(['/', '\\']).next().unwrap_or("");
    let cleaned: String = last
        .chars()
        .filter(|c| !c.is_control() && !matches!(c, '<' | '>' | ':' | '"' | '|' | '?' | '*'))
        .collect();
    let cleaned = cleaned.trim().trim_matches('.').trim().to_string();
    if cleaned.is_empty() {
        return fallback.to_string();
    }
    let stem = cleaned.split('.').next().unwrap_or("").to_ascii_uppercase();
    let reserved = matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || (stem.len() == 4
            && (stem.starts_with("COM") || stem.starts_with("LPT"))
            && stem.as_bytes()[3].is_ascii_digit());
    if reserved {
        return fallback.to_string();
    }
    if cleaned.chars().count() <= 120 {
        return cleaned;
    }
    if let Some((stem_part, ext_part)) = cleaned.rsplit_once('.') {
        let ext_len = ext_part.chars().count();
        if !stem_part.is_empty() && ext_len > 0 && ext_len <= 16 {
            let max_stem = 120usize.saturating_sub(ext_len + 1).max(1);
            let truncated_stem: String = stem_part.chars().take(max_stem).collect();
            return format!("{truncated_stem}.{ext_part}");
        }
    }
    cleaned.chars().take(120).collect()
}

/// Memastikan URL endpoint AI memakai skema `http://` atau `https://` tanpa karakter kontrol.
pub fn validate_http_endpoint_url(raw: &str, label: &str) -> Result<String, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(format!("{label} tidak boleh kosong"));
    }
    if trimmed.chars().any(char::is_control) {
        return Err(format!("{label} mengandung karakter kontrol yang tidak valid"));
    }
    let rest = trimmed
        .strip_prefix("https://")
        .or_else(|| trimmed.strip_prefix("http://"))
        .ok_or_else(|| format!("{label} harus diawali http:// atau https://"))?;
    let host = rest.split(['/', '?', '#']).next().unwrap_or("");
    if host.is_empty() {
        return Err(format!("{label} tidak memiliki host yang valid"));
    }
    Ok(trimmed.to_string())
}

fn is_local_verbatim_drive(s: &str) -> bool {
    let bytes = s.as_bytes();
    bytes.len() >= 7
        && &bytes[0..4] == b"\\\\?\\"
        && bytes[4].is_ascii_alphabetic()
        && bytes[5] == b':'
        && (bytes[6] == b'\\' || bytes[6] == b'/')
}

/// Memeriksa invarian keamanan dasar pada path dari IPC JS: menolak path kosong, karakter kontrol,
/// skema URL (`file://`), path jaringan UNC (`\\server\share`), dan segmen traversal `..`.
fn parse_safe_ipc_path(raw: &str, label: &str) -> Result<PathBuf, String> {
    let trimmed = raw.trim().trim_matches('"');
    if trimmed.is_empty() {
        return Err(format!("Path {label} tidak boleh kosong"));
    }
    if trimmed.chars().any(char::is_control) {
        return Err(format!("Path {label} mengandung karakter kontrol"));
    }
    let lower = trimmed.to_ascii_lowercase();
    if lower.contains("://") || lower.starts_with("file:") {
        return Err(format!("Path {label} harus berupa path lokal, bukan URL"));
    }
    if (trimmed.starts_with("\\\\") || trimmed.starts_with("//")) && !is_local_verbatim_drive(trimmed)
    {
        return Err(format!(
            "Path jaringan UNC tidak diizinkan untuk {label}"
        ));
    }
    let pb = PathBuf::from(trimmed);
    for comp in pb.components() {
        if matches!(comp, std::path::Component::ParentDir) {
            return Err(format!(
                "Path {label} tidak boleh mengandung segmen traversal '..'"
            ));
        }
    }
    Ok(pb)
}

/// Memvalidasi path berkas masukan yang sudah ada di disk (mis. `import_media`, `open_project`).
pub fn validate_input_file_path(
    raw: &str,
    allowed_exts: Option<&[&str]>,
) -> Result<PathBuf, String> {
    let pb = parse_safe_ipc_path(raw, "berkas masukan")?;
    if let Some(exts) = allowed_exts {
        let ext = pb
            .extension()
            .and_then(|s| s.to_str())
            .map(str::to_ascii_lowercase)
            .unwrap_or_default();
        if !exts.iter().any(|allowed| allowed.eq_ignore_ascii_case(&ext)) {
            return Err(format!(
                "Ekstensi berkas '.{ext}' tidak diizinkan (harus salah satu dari: {})",
                exts.join(", ")
            ));
        }
    }
    let canonical = std::fs::canonicalize(&pb)
        .map_err(|e| format!("Berkas '{}' tidak ditemukan atau tidak dapat diakses: {e}", pb.display()))?;
    if !canonical.is_file() {
        return Err(format!("'{}' bukan berkas biasa", pb.display()));
    }
    Ok(canonical)
}

/// Memvalidasi path berkas keluaran (`save_project`, `export_*`) dan membatasi ekstensi yang boleh ditulis.
pub fn validate_output_file_path(
    raw: &str,
    allowed_exts: &[&str],
    default_ext: Option<&str>,
) -> Result<PathBuf, String> {
    let mut pb = parse_safe_ipc_path(raw, "berkas keluaran")?;
    if pb.extension().is_none() {
        if let Some(def) = default_ext {
            pb.set_extension(def);
        }
    }
    let file_name = pb
        .file_name()
        .and_then(|s| s.to_str())
        .filter(|s| !s.trim().is_empty())
        .ok_or_else(|| "Path keluaran tidak memiliki nama berkas yang valid".to_string())?
        .to_string();
    let ext = pb
        .extension()
        .and_then(|s| s.to_str())
        .map(str::to_ascii_lowercase)
        .unwrap_or_default();
    if !allowed_exts
        .iter()
        .any(|allowed| allowed.eq_ignore_ascii_case(&ext))
    {
        return Err(format!(
            "Ekstensi keluaran '.{ext}' tidak diizinkan (harus salah satu dari: {})",
            allowed_exts.join(", ")
        ));
    }
    if let Some(parent) = pb.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent).map_err(|e| {
                format!(
                    "Gagal menyiapkan direktori keluaran '{}': {e}",
                    parent.display()
                )
            })?;
            let canon_parent = std::fs::canonicalize(parent).map_err(|e| {
                format!(
                    "Direktori keluaran '{}' tidak valid: {e}",
                    parent.display()
                )
            })?;
            return Ok(canon_parent.join(file_name));
        }
    }
    Ok(pb)
}

/// Memvalidasi path direktori (`load_external_packages`, `export_image_sequence`).
pub fn validate_dir_path(raw: &str, must_exist: bool) -> Result<PathBuf, String> {
    let pb = parse_safe_ipc_path(raw, "direktori")?;
    if must_exist {
        let canonical = std::fs::canonicalize(&pb).map_err(|e| {
            format!(
                "Direktori '{}' tidak ditemukan atau tidak dapat diakses: {e}",
                pb.display()
            )
        })?;
        if !canonical.is_dir() {
            return Err(format!("'{}' bukan direktori", pb.display()));
        }
        Ok(canonical)
    } else {
        let non_root_depth = pb
            .components()
            .filter(|c| matches!(c, std::path::Component::Normal(_)))
            .count();
        if non_root_depth == 0 {
            return Err("Tidak diizinkan menulis urutan frame langsung ke root drive".to_string());
        }
        Ok(pb)
    }
}

#[cfg(test)]
mod security_tests {
    use super::*;

    #[test]
    fn sanitizes_filenames_against_traversal_and_reserved_devices() {
        assert_eq!(sanitize_single_filename("..\\..\\evil.png", "fb.png"), "evil.png");
        assert_eq!(sanitize_single_filename("NUL.png", "fb.png"), "fb.png");
        assert_eq!(sanitize_single_filename("...", "fb.png"), "fb.png");
        assert_eq!(sanitize_single_filename("clip 01.png", "fb.png"), "clip 01.png");
    }

    #[test]
    fn rejects_unc_schemes_parent_traversal_and_dangerous_output_extensions() {
        assert!(validate_input_file_path("\\\\attacker\\share\\a.png", None).is_err());
        assert!(validate_input_file_path("file:///C:/a.png", None).is_err());
        assert!(validate_input_file_path("C:\\temp\\..\\secret.rona", Some(&["rona"])).is_err());

        let tmp = std::env::temp_dir().join("evetry_cmd_sec_test");
        let _ = std::fs::create_dir_all(&tmp);
        let bad_exe = tmp.join("payload.exe");
        assert!(validate_output_file_path(bad_exe.to_str().unwrap(), &["png"], None).is_err());

        let ok_png = tmp.join("frame.png");
        assert!(validate_output_file_path(ok_png.to_str().unwrap(), &["png"], Some("png")).is_ok());
        assert!(validate_dir_path("C:\\", false).is_err());
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn validates_http_urls() {
        assert!(validate_http_endpoint_url("https://api.openai.com/v1", "base_url").is_ok());
        assert!(validate_http_endpoint_url("http://localhost:11434/v1", "base_url").is_ok());
        assert!(validate_http_endpoint_url("file:///etc/passwd", "base_url").is_err());
        assert!(validate_http_endpoint_url("-K /tmp/curlrc", "base_url").is_err());
    }
}

