//! Kontrak abstrak runtime skrip (`ScriptRuntime`) yang 100% *stateless* (nol global state).
//!
//! Implementasi (mis. `rona-script` berbasis Boa/ECMAScript dengan DOM Tree `scene` v1)
//! disuntikkan secara eksplisit lewat `EvalContext` sehingga multi-tab, preview, dan
//! background export aman secara paralel.

use std::collections::HashMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::{Scene, SharedAsset};

/// Informasi ringkas aset proyek yang dapat dibaca oleh runtime skrip.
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

/// Konteks eksekusi yang diberikan ke `ScriptRuntime` saat mengevaluasi sebuah `Scene` atau `Node`.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ScriptEvalContext {
    pub time: f64,
    pub duration: f64,
    pub scene_width: u32,
    pub scene_height: u32,
    pub fps: u32,
    pub inputs: HashMap<String, Value>,
    pub assets: Vec<ScriptAssetInfo>,
    /// ID node pemilik saat mengevaluasi `node.script` atau ekspresi `${...}` di dalam node.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub current_node_id: Option<String>,
    /// Waktu lokal relatif terhadap `node.timing.start` (sama dengan `time` untuk root scene).
    #[serde(default)]
    pub local_time: f64,
}

/// Hasil eksekusi skrip dari sebuah `ScriptRuntime`.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ScriptRuntimeOutput {
    pub overrides: HashMap<String, Value>,
    pub mutations_applied: usize,
    pub logs: Vec<String>,
}

/// Pemeriksaan cepat apakah sebuah skrip atau ekspresi bergantung pada waktu frame (`t`, `localTime`,
/// `progress`, `scene.time`, `onFrame`). Skrip yang tidak bergantung waktu dapat di-cache sekali.
pub fn is_script_time_dependent(source: &str) -> bool {
    let bytes = source.as_bytes();
    let is_ident_char = |b: u8| b.is_ascii_alphanumeric() || b == b'_' || b == b'$';
    let mut i = 0;
    while i < bytes.len() {
        if is_ident_char(bytes[i]) {
            let start = i;
            while i < bytes.len() && is_ident_char(bytes[i]) {
                i += 1;
            }
            let ident = &source[start..i];
            if matches!(
                ident,
                "t" | "localTime" | "progress" | "onFrame" | "render" | "time"
            ) {
                return true;
            }
        } else {
            i += 1;
        }
    }
    false
}

/// Trait universal untuk runtime skrip yang disuntikkan melalui `EvalContext`.
pub trait ScriptRuntime: Send + Sync {
    fn engine_name(&self) -> &'static str;

    fn run_eval(
        &self,
        source: &str,
        scene: &mut Scene,
        ctx: &ScriptEvalContext,
    ) -> Result<ScriptRuntimeOutput, String>;

    /// Evaluasi ekspresi inline read-only (mis. `${Math.round(inputs.harga * 0.8)}` di `TextDoc`).
    /// Tidak boleh memutasi pohon `Scene`. Default mengembalikan `Ok(None)`.
    fn eval_text_expr(
        &self,
        _expr: &str,
        _scene: &Scene,
        _ctx: &ScriptEvalContext,
    ) -> Result<Option<Value>, String> {
        Ok(None)
    }
}
