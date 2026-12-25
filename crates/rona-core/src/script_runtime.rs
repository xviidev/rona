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
/// Per-axis & per-domain bitmask tracking which properties of a node
/// are actively driven by a live script during frame evaluation.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScriptControlMask {
    /// Properties overwritten unconditionally (`node.x = 200`): gizmo handle is locked.
    pub overwrite: u32,
    /// Properties read before being written (`node.x += Math.sin(t) * 20`): base stays editable.
    pub relative: u32,
}

impl ScriptControlMask {
    pub const POS_X: u32 = 1 << 0;
    pub const POS_Y: u32 = 1 << 1;
    pub const WIDTH: u32 = 1 << 2;
    pub const HEIGHT: u32 = 1 << 3;
    pub const Z: u32 = 1 << 4;
    pub const ROTATION: u32 = 1 << 5;
    pub const SCALE_X: u32 = 1 << 6;
    pub const SCALE_Y: u32 = 1 << 7;
    pub const SKEW: u32 = 1 << 8;
    pub const STYLE: u32 = 1 << 9;
    pub const TEXT: u32 = 1 << 10;
    pub const AUDIO: u32 = 1 << 11;
    pub const MEDIA: u32 = 1 << 12;
    pub const PATH: u32 = 1 << 13;
    pub const TIMING: u32 = 1 << 14;

    pub fn record_write(&mut self, bits: u32, was_read_bits: u32) {
        let rel = bits & was_read_bits;
        let ovr = bits & !was_read_bits;
        self.relative |= rel;
        self.overwrite |= ovr;
    }

    pub fn is_locked(&self, bits: u32) -> bool {
        (self.overwrite & bits) != 0
    }

    pub fn is_driven(&self, bits: u32) -> bool {
        ((self.overwrite | self.relative) & bits) != 0
    }

    pub fn any(&self) -> bool {
        (self.overwrite | self.relative) != 0
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ScriptRuntimeOutput {
    pub overrides: HashMap<String, Value>,
    pub mutations_applied: usize,
    pub logs: Vec<String>,
    #[serde(default)]
    pub controlled_nodes: HashMap<uuid::Uuid, ScriptControlMask>,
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
