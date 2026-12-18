//! Kontrak abstrak mesin skrip (`ScriptRuntime`) untuk ECMAScript / Boa Engine.
//!
//! `rona-core` tidak menyertakan interpreter DSL kustom. Host aplikasi (server Evetry,
//! Rona Studio, CLI, WASM, maupun `rona-mcp`) cukup mendaftarkan implementasi
//! `ScriptRuntime` (mis. berbasis `boa_engine`) lewat `register_script_runtime(...)`.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock, RwLock};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::{Rona, SharedAsset};

/// Informasi ringkas aset proyek yang dapat dibaca oleh runtime skrip (ECMAScript/Boa).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ScriptAssetInfo {
    pub id: String,
    pub name: String,
    pub kind: String,
    pub rel_path: String,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub duration_seconds: Option<f64>,
    pub tags: Vec<String>,
}

impl ScriptAssetInfo {
    pub fn from_shared_asset(asset: &SharedAsset) -> Self {
        let kind = match asset.kind {
            crate::AssetKind::Image => "image",
            crate::AssetKind::Video => "video",
            crate::AssetKind::Audio => "audio",
            crate::AssetKind::Font => "font",
        };
        Self {
            id: asset.id.to_string(),
            name: asset.name.clone(),
            kind: kind.to_string(),
            rel_path: asset.rel_path.clone(),
            width: asset.width,
            height: asset.height,
            duration_seconds: asset.duration_seconds,
            tags: asset.tags.clone(),
        }
    }
}

static PROJECT_ASSETS: OnceLock<Mutex<Vec<ScriptAssetInfo>>> = OnceLock::new();
static ACTIVE_RUNTIME: OnceLock<RwLock<Option<Arc<dyn ScriptRuntime>>>> = OnceLock::new();

/// Menyimpan daftar aset proyek aktif agar dapat dibaca oleh runtime skrip (ECMAScript/Boa).
pub fn set_project_assets(assets: Vec<ScriptAssetInfo>) {
    let lock = PROJECT_ASSETS.get_or_init(|| Mutex::new(Vec::new()));
    if let Ok(mut guard) = lock.lock() {
        *guard = assets;
    }
}

/// Mengambil salinan daftar aset proyek aktif yang didaftarkan host.
pub fn get_project_assets() -> Vec<ScriptAssetInfo> {
    let lock = PROJECT_ASSETS.get_or_init(|| Mutex::new(Vec::new()));
    lock.lock().map(|g| g.clone()).unwrap_or_default()
}

/// Mendaftarkan implementasi `ScriptRuntime` aktif (mis. Boa Engine / ECMAScript) untuk proses ini.
pub fn register_script_runtime(runtime: Arc<dyn ScriptRuntime>) {
    let lock = ACTIVE_RUNTIME.get_or_init(|| RwLock::new(None));
    if let Ok(mut guard) = lock.write() {
        *guard = Some(runtime);
    }
}

/// Menghapus registrasi `ScriptRuntime` aktif.
pub fn clear_script_runtime() {
    let lock = ACTIVE_RUNTIME.get_or_init(|| RwLock::new(None));
    if let Ok(mut guard) = lock.write() {
        *guard = None;
    }
}

/// Mengembalikan `ScriptRuntime` yang sedang terdaftar, jika ada.
pub fn active_script_runtime() -> Option<Arc<dyn ScriptRuntime>> {
    let lock = ACTIVE_RUNTIME.get_or_init(|| RwLock::new(None));
    lock.read().ok().and_then(|g| g.clone())
}

/// Konteks eksekusi yang diberikan ke `ScriptRuntime` saat mengevaluasi pohon `Rona`.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ScriptEvalContext {
    pub time: f64,
    pub duration: f64,
    pub canvas_width: u32,
    pub canvas_height: u32,
    pub fps: u32,
    pub inputs: HashMap<String, Value>,
    pub assets: Vec<ScriptAssetInfo>,
}

/// Hasil eksekusi skrip dari sebuah `ScriptRuntime`.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ScriptRuntimeOutput {
    /// Nilai override variabel/properti yang dihasilkan skrip (`node_id.prop` atau `key`).
    pub overrides: HashMap<String, Value>,
    /// Input baru yang dideklarasikan skrip (opsional).
    pub inputs_registered: usize,
    /// Jumlah mutasi pohon yang diterapkan.
    pub mutations_applied: usize,
    /// Log diagnostik yang dicetak skrip (`console.log`).
    pub logs: Vec<String>,
}

/// Ringkasan hasil eksekusi fase inisialisasi skrip (`init`).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ScriptInitResult {
    pub ran: bool,
    pub inputs_registered: usize,
    pub mutations_applied: usize,
    pub logs: Vec<String>,
}

/// Trait universal untuk runtime skrip ECMAScript (mis. `boa_engine`) yang dapat
/// disematkan ke `rona-core` tanpa menambah dependensi engine ke crate inti.
pub trait ScriptRuntime: Send + Sync {
    /// Nama engine (mis. `"boa-ecmascript"`).
    fn engine_name(&self) -> &'static str;

    /// Menjalankan fase inisialisasi (`init`) sekali pada pohon `Rona` (boleh memutasi pohon).
    fn run_init(
        &self,
        source: &str,
        root: &mut Rona,
        ctx: &ScriptEvalContext,
    ) -> Result<ScriptRuntimeOutput, String>;

    /// Menjalankan fase evaluasi per-frame (`render`) pada pohon `Rona`.
    fn run_eval(
        &self,
        source: &str,
        root: &mut Rona,
        ctx: &ScriptEvalContext,
    ) -> Result<ScriptRuntimeOutput, String>;
}

/// Menjalankan fase `init` skrip pada `root` jika `script_initialized == false`
/// dan sebuah `ScriptRuntime` (ECMAScript/Boa) telah didaftarkan.
pub fn run_script_init(root: &mut Rona) -> Result<ScriptInitResult, String> {
    if root.script_initialized {
        return Ok(ScriptInitResult::default());
    }
    run_script_init_force(root)
}

/// Memaksa eksekusi ulang fase `init` skrip pada `root` melalui `ScriptRuntime` aktif.
pub fn run_script_init_force(root: &mut Rona) -> Result<ScriptInitResult, String> {
    let Some(source) = root.script.clone().filter(|s| !s.trim().is_empty()) else {
        return Ok(ScriptInitResult::default());
    };
    let Some(runtime) = active_script_runtime() else {
        return Ok(ScriptInitResult::default());
    };
    let canvas = root.canvas.clone().unwrap_or_default();
    let mut inputs = HashMap::new();
    for inp in &root.inputs {
        inputs.insert(inp.key.clone(), inp.default_value.clone());
    }
    let ctx = ScriptEvalContext {
        time: 0.0,
        duration: root.timing.duration.or_else(|| root.effective_duration()).unwrap_or(0.0),
        canvas_width: canvas.width,
        canvas_height: canvas.height,
        fps: canvas.fps,
        inputs,
        assets: get_project_assets(),
    };
    let out = runtime.run_init(&source, root, &ctx)?;
    root.script_initialized = true;
    Ok(ScriptInitResult {
        ran: true,
        inputs_registered: out.inputs_registered,
        mutations_applied: out.mutations_applied,
        logs: out.logs,
    })
}
