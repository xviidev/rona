//! Spesifikasi paket **Rona App** (target `app`) dan kontrak bridge IPC lintas platform.
//!
//! Modul ini 100% pure Rust tanpa dependensi webview/OS agar dapat digunakan bersama oleh:
//! - Desktop (`wry` di `rona-app`)
//! - Android (Jetpack Compose `WebView` + `shouldInterceptRequest` / `WebMessageListener`)
//! - iOS / macOS (`WKWebView`)
//! - Web / WASM (`iframe` sandbox)
//!
//! Lihat `crates/rona-core/app.md` untuk dokumentasi lengkap format paket, izin, dan protokol bridge.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use rona_core::{RonaError, RonaManifest, RonaPackage};

/// Kunci ekstensi manifest tempat `AppSpec` disimpan.
pub const APP_MANIFEST_KEY: &str = "app";

/// Path entry HTML default di dalam `RonaPackage.assets`.
pub const DEFAULT_APP_ENTRY: &str = "app/index.html";

fn default_app_entry() -> String {
    DEFAULT_APP_ENTRY.to_string()
}

fn default_true() -> bool {
    true
}

/// Izin berbasis capability yang dapat diminta oleh sebuah paket `.rona` bertipe `App`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AppPermission {
    /// Akses read-only daftar media, aset, dan metadata proyek Rona aktif.
    ProjectMedia,
    /// Baca dan tulis clipboard sistem.
    Clipboard,
    /// Baca file yang dipilih pengguna melalui dialog sistem / Android SAF.
    FilesystemRead,
    /// Simpan atau ekspor file melalui dialog sistem / Android SAF.
    FilesystemWrite,
    /// Cetak dokumen/gambar lewat layanan cetak OS / Android `PrintManager`.
    Printer,
    /// Penemuan perangkat & transfer data pada jaringan lokal (mis. Relay).
    LocalNetwork,
    /// Eksekusi perintah/binary sistem (khusus desktop dengan konfirmasi eksplisit).
    ShellExec,
}

impl AppPermission {
    /// Menentukan izin yang dibutuhkan oleh sebuah method IPC JSON-RPC (`window.rona.invoke`).
    /// Mengembalikan `None` jika method aman dipanggil tanpa izin khusus.
    pub fn required_for_method(method: &str) -> Option<Self> {
        let m = method.trim();
        if m == "app.info" || m == "app.capabilities" {
            return None;
        }
        if m.starts_with("media.") || m.starts_with("project.") {
            return Some(Self::ProjectMedia);
        }
        if m.starts_with("clipboard.") {
            return Some(Self::Clipboard);
        }
        if m == "fs.read" || m == "fs.pick_open" || m.starts_with("fs.read_") {
            return Some(Self::FilesystemRead);
        }
        if m == "fs.write" || m == "fs.pick_save" || m.starts_with("fs.write_") {
            return Some(Self::FilesystemWrite);
        }
        if m.starts_with("printer.") {
            return Some(Self::Printer);
        }
        if m.starts_with("network.") || m.starts_with("relay.") {
            return Some(Self::LocalNetwork);
        }
        if m.starts_with("shell.") {
            return Some(Self::ShellExec);
        }
        None
    }

    /// Menandakan apakah capability ini hanya didukung di desktop (tidak tersedia di mobile/WASM).
    pub fn is_desktop_only(&self) -> bool {
        matches!(self, Self::ShellExec)
    }

    /// Label singkat ramah pengguna untuk dialog persetujuan izin.
    pub fn label(&self) -> &'static str {
        match self {
            Self::ProjectMedia => "Media & Info Proyek",
            Self::Clipboard => "Clipboard Sistem",
            Self::FilesystemRead => "Baca File Pilihan",
            Self::FilesystemWrite => "Simpan File",
            Self::Printer => "Printer",
            Self::LocalNetwork => "Jaringan Lokal (Nearby)",
            Self::ShellExec => "Jalankan Aplikasi/Perintah Sistem (Desktop)",
        }
    }
}

/// Mode tampilan jendela untuk Rona App di host.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AppDisplayMode {
    /// Jendela penuh atau tab utama.
    #[default]
    Window,
    /// Dialog modal terpusat.
    Modal,
    /// Panel samping / dock.
    Panel,
}

/// Konfigurasi tampilan opsional untuk Rona App.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppWindowSpec {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub width: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub height: Option<u32>,
    #[serde(default = "default_true")]
    pub resizable: bool,
    #[serde(default)]
    pub mode: AppDisplayMode,
}

impl Default for AppWindowSpec {
    fn default() -> Self {
        Self {
            width: None,
            height: None,
            resizable: true,
            mode: AppDisplayMode::Window,
        }
    }
}

/// Metadata khusus paket `.rona` bertipe `App` (`manifest.app`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppSpec {
    /// Path file HTML masuk di dalam `RonaPackage.assets` (default `"app/index.html"`).
    #[serde(default = "default_app_entry")]
    pub entry: String,
    /// Daftar izin yang dideklarasikan dan diminta saat aplikasi dibuka.
    #[serde(default)]
    pub permissions: Vec<AppPermission>,
    /// Path opsional ikon aplikasi di dalam `RonaPackage.assets` (mis. `"app/icon.svg"`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    /// Preferensi ukuran dan mode tampilan jendela.
    #[serde(default)]
    pub window: AppWindowSpec,
    /// Daftar putih (opsional) nama binary/perintah yang diizinkan jika `ShellExec` dideklarasikan.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub allowed_commands: Vec<String>,
}

impl Default for AppSpec {
    fn default() -> Self {
        Self {
            entry: default_app_entry(),
            permissions: Vec::new(),
            icon: None,
            window: AppWindowSpec::default(),
            allowed_commands: Vec::new(),
        }
    }
}

impl AppSpec {
    pub fn new() -> Self {
        Self::default()
    }

    /// Membaca `AppSpec` dari ekstensi manifest (`None` jika tidak ada / tidak valid).
    pub fn from_manifest(manifest: &RonaManifest) -> Option<Self> {
        manifest.extension(APP_MANIFEST_KEY)
    }

    /// Menyimpan spec ini ke ekstensi manifest (core tidak mengenal bentuknya).
    pub fn into_manifest(self, manifest: RonaManifest) -> RonaManifest {
        match serde_json::to_value(&self) {
            Ok(v) => manifest.with_extension(APP_MANIFEST_KEY, v),
            Err(_) => manifest,
        }
    }

    pub fn with_entry(mut self, entry: impl Into<String>) -> Self {
        self.entry = entry.into();
        self
    }

    pub fn with_permissions(mut self, permissions: impl IntoIterator<Item = AppPermission>) -> Self {
        self.permissions = permissions.into_iter().collect();
        self
    }

    pub fn with_icon(mut self, icon: impl Into<String>) -> Self {
        self.icon = Some(icon.into());
        self
    }

    pub fn with_window(mut self, window: AppWindowSpec) -> Self {
        self.window = window;
        self
    }

    pub fn with_allowed_commands(
        mut self,
        commands: impl IntoIterator<Item = impl Into<String>>,
    ) -> Self {
        self.allowed_commands = commands.into_iter().map(Into::into).collect();
        self
    }
}

/// Request JSON-RPC dari webview JS (`window.rona.invoke`) ke host native.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AppIpcRequest {
    pub id: String,
    pub method: String,
    #[serde(default)]
    pub params: Value,
}

/// Error terstruktur pada respons IPC.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppIpcError {
    pub code: String,
    pub message: String,
}

/// Respons JSON-RPC dari host native kembali ke Promise JS.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AppIpcResponse {
    pub id: String,
    pub ok: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub result: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<AppIpcError>,
}

impl AppIpcResponse {
    pub fn ok(id: impl Into<String>, result: Value) -> Self {
        Self {
            id: id.into(),
            ok: true,
            result: Some(result),
            error: None,
        }
    }

    pub fn err(
        id: impl Into<String>,
        code: impl Into<String>,
        message: impl Into<String>,
    ) -> Self {
        Self {
            id: id.into(),
            ok: false,
            result: None,
            error: Some(AppIpcError {
                code: code.into(),
                message: message.into(),
            }),
        }
    }
}

/// Memvalidasi apakah request IPC diizinkan berdasarkan manifest `AppSpec` dan izin yang telah
/// disetujui pengguna (`granted`).
pub fn validate_app_request(
    spec: &AppSpec,
    granted: &[AppPermission],
    req: &AppIpcRequest,
) -> Result<(), AppIpcError> {
    if let Some(required) = AppPermission::required_for_method(&req.method) {
        if !spec.permissions.contains(&required) {
            return Err(AppIpcError {
                code: "permission_undeclared".to_string(),
                message: format!(
                    "Method '{}' membutuhkan izin {:?} yang tidak dideklarasikan di manifest app",
                    req.method, required
                ),
            });
        }
        if !granted.contains(&required) {
            return Err(AppIpcError {
                code: "permission_denied".to_string(),
                message: format!(
                    "Izin '{}' belum disetujui oleh pengguna",
                    required.label()
                ),
            });
        }
        if required == AppPermission::ShellExec && !spec.allowed_commands.is_empty() {
            let cmd = req
                .params
                .get("command")
                .and_then(Value::as_str)
                .unwrap_or("");
            if !spec.allowed_commands.iter().any(|c| c == cmd) {
                return Err(AppIpcError {
                    code: "command_not_allowed".to_string(),
                    message: format!(
                        "Perintah '{}' tidak terdaftar di allowed_commands manifest app",
                        cmd
                    ),
                });
            }
        }
    }
    Ok(())
}

/// Memvalidasi kelengkapan paket `.rona` bertipe `App` (manifest `app` ada & file `entry` tersedia).
pub fn validate_app_package(pkg: &RonaPackage) -> Result<AppSpec, RonaError> {
    let spec = AppSpec::from_manifest(&pkg.manifest).ok_or_else(|| {
        RonaError::InvalidPackage("Manifest paket tidak memiliki bagian 'app'".to_string())
    })?;
    let entry = normalize_rel_path(&spec.entry).ok_or_else(|| {
        RonaError::InvalidPackage(format!("Path entry app tidak valid: '{}'", spec.entry))
    })?;
    if !pkg.assets.contains_key(&entry) {
        return Err(RonaError::InvalidPackage(format!(
            "File entry app '{}' tidak ditemukan di dalam aset paket .rona",
            entry
        )));
    }
    Ok(spec)
}

/// Menyelesaikan request path (mis. `"/"`, `"/style.css"`, `"app/main.js"`) ke bytes aset dan MIME type.
///
/// Melindungi dari path traversal (`..`) sehingga aman dipakai langsung oleh custom protocol `wry`
/// maupun `WebViewClient.shouldInterceptRequest` di Android.
pub fn resolve_app_asset<'a>(
    pkg: &'a RonaPackage,
    spec: &AppSpec,
    req_path: &str,
) -> Option<(&'a [u8], &'static str)> {
    let trimmed = req_path.split('?').next().unwrap_or(req_path).trim();
    let trimmed = trimmed.trim_start_matches('/');

    let candidate = if trimmed.is_empty() {
        normalize_rel_path(&spec.entry)?
    } else {
        normalize_rel_path(trimmed)?
    };

    if let Some(bytes) = pkg.assets.get(&candidate) {
        return Some((bytes.as_slice(), mime_type_for_path(&candidate)));
    }

    // Jika entry berada di subfolder (mis. "app/index.html"), dukung path relatif seperti "style.css" -> "app/style.css"
    if let Some((prefix, _)) = spec.entry.rsplit_once('/') {
        let prefixed = format!("{prefix}/{candidate}");
        if let Some(norm) = normalize_rel_path(&prefixed) {
            if let Some(bytes) = pkg.assets.get(&norm) {
                return Some((bytes.as_slice(), mime_type_for_path(&norm)));
            }
        }
    }

    None
}

fn normalize_rel_path(path: &str) -> Option<String> {
    let mut parts = Vec::new();
    let normalized = path.replace('\\', "/");
    for seg in normalized.split('/') {
        match seg {
            "" | "." => continue,
            ".." => return None,
            other => parts.push(other),
        }
    }
    if parts.is_empty() {
        None
    } else {
        Some(parts.join("/"))
    }
}

fn mime_type_for_path(path: &str) -> &'static str {
    let ext = path
        .rsplit('.')
        .next()
        .unwrap_or("")
        .to_ascii_lowercase();
    match ext.as_str() {
        "html" | "htm" => "text/html; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "js" | "mjs" => "application/javascript; charset=utf-8",
        "json" => "application/json; charset=utf-8",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "webp" => "image/webp",
        "gif" => "image/gif",
        "woff2" => "font/woff2",
        "woff" => "font/woff",
        "ttf" => "font/ttf",
        "wasm" => "application/wasm",
        "txt" => "text/plain; charset=utf-8",
        _ => "application/octet-stream",
    }
}

/// Skrip shim JS universal (~35 baris) yang disuntikkan oleh host (`wry`, Android Compose `WebView`,
/// `WKWebView`, atau `iframe`) sebelum `index.html` dieksekusi agar setiap Rona App cukup memanggil
/// `window.rona.invoke(method, params)`.
pub const RONA_BRIDGE_SHIM_JS: &str = r#"(function () {
  if (window.rona) return;
  let nextId = 1;
  const pending = new Map();
  function post(payload) {
    const raw = JSON.stringify(payload);
    if (window.ipc && typeof window.ipc.postMessage === "function") {
      window.ipc.postMessage(raw);
    } else if (window.RonaAndroidBridge && typeof window.RonaAndroidBridge.postMessage === "function") {
      window.RonaAndroidBridge.postMessage(raw);
    } else if (window.webkit && window.webkit.messageHandlers && window.webkit.messageHandlers.rona) {
      window.webkit.messageHandlers.rona.postMessage(raw);
    } else if (window.parent && window.parent !== window) {
      window.parent.postMessage({ __rona_ipc: true, payload }, "*");
    } else {
      throw new Error("Rona host bridge tidak tersedia");
    }
  }
  window.__ronaIpcReceive = function (resp) {
    const msg = typeof resp === "string" ? JSON.parse(resp) : resp;
    const entry = pending.get(msg.id);
    if (!entry) return;
    pending.delete(msg.id);
    if (msg.ok) entry.resolve(msg.result);
    else entry.reject(Object.assign(new Error(msg.error?.message || "IPC error"), { code: msg.error?.code }));
  };
  window.rona = {
    invoke(method, params = {}) {
      const id = String(nextId++);
      return new Promise((resolve, reject) => {
        pending.set(id, { resolve, reject });
        try { post({ id, method, params }); } catch (e) { pending.delete(id); reject(e); }
      });
    },
    capabilities() { return this.invoke("app.capabilities"); },
    media(kind = null) { return this.invoke("media.list", kind ? { kind } : {}); }
  };
})();"#;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::targets;
    use rona_core::{Rona, RonaBody, RonaKind};
    use serde_json::json;

    #[test]
    fn test_app_package_validation_and_asset_resolution() {
        let root = Rona::new(RonaKind::Project, "Relay", RonaBody::Empty);
        let mut pkg = RonaPackage::new(root);
        pkg.manifest = AppSpec::new()
            .with_entry("app/index.html")
            .with_permissions([AppPermission::LocalNetwork, AppPermission::Clipboard])
            .into_manifest(pkg.manifest.with_targets([targets::APP]));
        pkg.assets.insert(
            "app/index.html".to_string(),
            b"<!doctype html><h1>Relay</h1>".to_vec(),
        );
        pkg.assets.insert(
            "app/style.css".to_string(),
            b"body { color: white; }".to_vec(),
        );

        let spec = validate_app_package(&pkg).expect("valid app package");
        let spec = &spec;
        assert!(pkg.manifest.supports_target(&targets::APP));

        let (html, mime) = resolve_app_asset(&pkg, spec, "/").expect("entry html");
        assert_eq!(mime, "text/html; charset=utf-8");
        assert!(std::str::from_utf8(html).unwrap().contains("Relay"));

        // Relative path inside app/ subfolder resolves seamlessly
        let (_css, css_mime) = resolve_app_asset(&pkg, spec, "/style.css?v=1").expect("css");
        assert_eq!(css_mime, "text/css; charset=utf-8");

        // Path traversal must be rejected
        assert!(resolve_app_asset(&pkg, spec, "../secret.txt").is_none());
    }

    #[test]
    fn test_permission_validation_and_shell_whitelist() {
        let spec = AppSpec::new()
            .with_permissions([AppPermission::Printer, AppPermission::ShellExec])
            .with_allowed_commands(["lp"]);

        // Always-allowed method needs no permission
        let info_req = AppIpcRequest {
            id: "1".into(),
            method: "app.capabilities".into(),
            params: json!({}),
        };
        assert!(validate_app_request(&spec, &[], &info_req).is_ok());

        // Undeclared permission rejected
        let net_req = AppIpcRequest {
            id: "2".into(),
            method: "relay.discover".into(),
            params: json!({}),
        };
        assert_eq!(
            validate_app_request(&spec, &[AppPermission::LocalNetwork], &net_req)
                .unwrap_err()
                .code,
            "permission_undeclared"
        );

        // Declared but not granted rejected
        let print_req = AppIpcRequest {
            id: "3".into(),
            method: "printer.print".into(),
            params: json!({}),
        };
        assert_eq!(
            validate_app_request(&spec, &[], &print_req).unwrap_err().code,
            "permission_denied"
        );
        assert!(validate_app_request(&spec, &[AppPermission::Printer], &print_req).is_ok());

        // Shell command whitelist enforced
        let bad_shell = AppIpcRequest {
            id: "4".into(),
            method: "shell.exec".into(),
            params: json!({ "command": "rm" }),
        };
        assert_eq!(
            validate_app_request(&spec, &[AppPermission::ShellExec], &bad_shell)
                .unwrap_err()
                .code,
            "command_not_allowed"
        );

        let ok_shell = AppIpcRequest {
            id: "5".into(),
            method: "shell.exec".into(),
            params: json!({ "command": "lp" }),
        };
        assert!(validate_app_request(&spec, &[AppPermission::ShellExec], &ok_shell).is_ok());
    }
}
