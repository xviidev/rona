//! Rona Mini DSL â€” sandboxed, 100% pure-Rust scripting & expression engine di dalam `rona-core`.
//!
//! Dirancang ringan, deterministik, dan lintas platform (Windows, Linux, macOS, Android, WASM)
//! tanpa dependensi eksternal maupun perubahan pada `rona-render`.
//! Lihat `crates/rona-core/dsl.md` untuk dokumentasi lengkap sintaks, tipe data, fungsi bawaan,
//! dan API `rona.*`.

use std::collections::{BTreeMap, HashMap};
use std::fmt;

use chrono::{Datelike, Local, NaiveDate, NaiveDateTime, TimeZone, Timelike, Utc};
use serde_json::Value;

use crate::anim::{apply_easing, EasingKind};
use crate::style::{format_rgba_hex, lerp_hex_color};
use crate::{AssetKind, Rona, RonaBody, SharedAsset};

/// Batas keamanan sandbox agar skrip tidak dapat menyebabkan loop tak berujung atau stack overflow.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ScriptLimits {
    pub max_steps: usize,
    pub max_loop_iters: usize,
    pub max_depth: usize,
}

impl Default for ScriptLimits {
    fn default() -> Self {
        Self {
            max_steps: 20_000,
            max_loop_iters: 2_000,
            max_depth: 32,
        }
    }
}

/// Nilai runtime di dalam Rona Mini DSL (6 tipe data: Number, String, Bool, Null, List, Map).
#[derive(Debug, Clone, PartialEq)]
pub enum ScriptValue {
    Number(f64),
    String(String),
    Bool(bool),
    Null,
    List(Vec<ScriptValue>),
    Map(BTreeMap<String, ScriptValue>),
}

impl ScriptValue {
    pub fn type_name(&self) -> &'static str {
        match self {
            Self::Number(_) => "number",
            Self::String(_) => "string",
            Self::Bool(_) => "boolean",
            Self::Null => "null",
            Self::List(_) => "list",
            Self::Map(_) => "map",
        }
    }

    pub fn is_truthy(&self) -> bool {
        match self {
            Self::Bool(b) => *b,
            Self::Null => false,
            Self::Number(n) => *n != 0.0 && !n.is_nan(),
            Self::String(s) => !s.is_empty(),
            Self::List(v) => !v.is_empty(),
            Self::Map(m) => !m.is_empty(),
        }
    }

    pub fn as_f64(&self) -> Option<f64> {
        match self {
            Self::Number(n) => Some(*n),
            _ => None,
        }
    }

    pub fn as_bool(&self) -> Option<bool> {
        match self {
            Self::Bool(b) => Some(*b),
            _ => None,
        }
    }

    pub fn as_str(&self) -> Option<&str> {
        match self {
            Self::String(s) => Some(s.as_str()),
            _ => None,
        }
    }

    pub fn to_display_string(&self) -> String {
        match self {
            Self::Null => "null".to_string(),
            Self::Bool(b) => b.to_string(),
            Self::Number(n) => {
                if n.fract() == 0.0 && n.abs() < 1e15 {
                    format!("{}", *n as i64)
                } else {
                    format!("{n}")
                }
            }
            Self::String(s) => s.clone(),
            Self::List(items) => {
                if is_rich_span_list(items) {
                    let mut buf = String::new();
                    for item in items {
                        if let Self::Map(m) = item {
                            buf.push_str(&extract_span_plain_text(m));
                        }
                    }
                    buf
                } else {
                    let parts: Vec<String> = items.iter().map(|v| v.to_display_string()).collect();
                    format!("[{}]", parts.join(", "))
                }
            }
            Self::Map(map) => {
                if map.get("__rona_span").is_some_and(ScriptValue::is_truthy) {
                    extract_span_plain_text(map)
                } else {
                    let parts: Vec<String> = map
                        .iter()
                        .map(|(k, v)| format!("{k}: {}", v.to_display_string()))
                        .collect();
                    format!("{{{}}}", parts.join(", "))
                }
            }
        }
    }

    /// Pretty-prints lists and maps with 2-space indentation for console `print()`,
    /// while keeping scalars compact inline.
    pub fn to_pretty_string(&self) -> String {
        match self {
            Self::List(items) if !items.is_empty() => {
                serde_json::to_string_pretty(&self.to_json()).unwrap_or_else(|_| self.to_display_string())
            }
            Self::Map(map) if !map.is_empty() => {
                serde_json::to_string_pretty(&self.to_json()).unwrap_or_else(|_| self.to_display_string())
            }
            _ => self.to_display_string(),
        }
    }

    pub fn from_json(v: &Value) -> Self {
        match v {
            Value::Null => Self::Null,
            Value::Bool(b) => Self::Bool(*b),
            Value::Number(n) => Self::Number(n.as_f64().unwrap_or(0.0)),
            Value::String(s) => Self::String(s.clone()),
            Value::Array(arr) => Self::List(arr.iter().map(Self::from_json).collect()),
            Value::Object(obj) => {
                let mut map = BTreeMap::new();
                for (k, val) in obj {
                    map.insert(k.clone(), Self::from_json(val));
                }
                Self::Map(map)
            }
        }
    }

    pub fn to_json(&self) -> Value {
        match self {
            Self::Null => Value::Null,
            Self::Bool(b) => Value::Bool(*b),
            Self::Number(n) => {
                if n.fract() == 0.0 && n.is_finite() && n.abs() < 1e15 {
                    Value::Number(serde_json::Number::from(*n as i64))
                } else {
                    serde_json::Number::from_f64(*n)
                        .map(Value::Number)
                        .unwrap_or(Value::Null)
                }
            }
            Self::String(s) => Value::String(s.clone()),
            Self::List(items) => Value::Array(items.iter().map(Self::to_json).collect()),
            Self::Map(map) => {
                let mut obj = serde_json::Map::new();
                for (k, v) in map {
                    obj.insert(k.clone(), v.to_json());
                }
                Value::Object(obj)
            }
        }
    }
}

/// Error saat lexing, parsing, atau eksekusi Rona Mini DSL.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScriptError {
    pub message: String,
    pub line: usize,
    pub col: usize,
}

impl ScriptError {
    pub fn new(message: impl Into<String>, line: usize, col: usize) -> Self {
        Self {
            message: message.into(),
            line,
            col,
        }
    }

    fn runtime(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            line: 0,
            col: 0,
        }
    }
}

impl fmt::Display for ScriptError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.line > 0 {
            write!(f, "[line {}, col {}] {}", self.line, self.col, self.message)
        } else {
            write!(f, "{}", self.message)
        }
    }
}

impl std::error::Error for ScriptError {}

/// Registri aset proyek aktif yang sudah di-import ke aplikasi (agar langsung tersedia
/// di `rona.asset.list()` dan `rona.asset("...")` bahkan sebelum menjadi node).
static PROJECT_ASSETS_REGISTRY: std::sync::OnceLock<std::sync::RwLock<Vec<ScriptAssetInfo>>> =
    std::sync::OnceLock::new();

pub fn set_project_assets(assets: Vec<ScriptAssetInfo>) {
    let lock = PROJECT_ASSETS_REGISTRY.get_or_init(|| std::sync::RwLock::new(Vec::new()));
    if let Ok(mut guard) = lock.write() {
        *guard = assets;
    }
}

pub fn get_project_assets() -> Vec<ScriptAssetInfo> {
    let lock = PROJECT_ASSETS_REGISTRY.get_or_init(|| std::sync::RwLock::new(Vec::new()));
    lock.read().map(|g| g.clone()).unwrap_or_default()
}

/// Snapshot metadata aset proyek (gambar, video, audio, font) untuk `rona.asset`.
#[derive(Debug, Clone, PartialEq)]
pub struct ScriptAssetInfo {
    pub id: String,
    pub name: String,
    pub kind: String,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub duration: Option<f64>,
}

impl ScriptAssetInfo {
    pub fn from_shared_asset(asset: &SharedAsset) -> Self {
        let kind = match asset.kind {
            AssetKind::Image => "image",
            AssetKind::Video => "video",
            AssetKind::Audio => "audio",
            AssetKind::Font => "font",
        };
        Self {
            id: asset.id.to_string(),
            name: asset.name.clone(),
            kind: kind.to_string(),
            width: asset.width,
            height: asset.height,
            duration: asset.duration_seconds,
        }
    }

    pub fn to_script_value(&self) -> ScriptValue {
        let mut map = BTreeMap::new();
        map.insert("id".to_string(), ScriptValue::String(self.id.clone()));
        map.insert("name".to_string(), ScriptValue::String(self.name.clone()));
        map.insert("kind".to_string(), ScriptValue::String(self.kind.clone()));
        map.insert(
            "width".to_string(),
            self.width
                .map(|w| ScriptValue::Number(w as f64))
                .unwrap_or(ScriptValue::Null),
        );
        map.insert(
            "height".to_string(),
            self.height
                .map(|h| ScriptValue::Number(h as f64))
                .unwrap_or(ScriptValue::Null),
        );
        map.insert(
            "duration".to_string(),
            self.duration
                .map(ScriptValue::Number)
                .unwrap_or(ScriptValue::Null),
        );
        ScriptValue::Map(map)
    }
}

/// Snapshot metadata dokumen & kanvas untuk `rona.doc`.
#[derive(Debug, Clone, PartialEq)]
pub struct ScriptDocInfo {
    pub width: f64,
    pub height: f64,
    pub duration: f64,
    pub fps: f64,
    pub title: String,
    pub background: String,
}

impl Default for ScriptDocInfo {
    fn default() -> Self {
        Self {
            width: 1920.0,
            height: 1080.0,
            duration: 0.0,
            fps: 30.0,
            title: String::new(),
            background: "#18181c".to_string(),
        }
    }
}

impl ScriptDocInfo {
    pub fn to_script_value(&self) -> ScriptValue {
        let mut map = BTreeMap::new();
        map.insert("__rona_ns__".to_string(), ScriptValue::String("doc".to_string()));
        map.insert("width".to_string(), ScriptValue::Number(self.width));
        map.insert("height".to_string(), ScriptValue::Number(self.height));
        map.insert("duration".to_string(), ScriptValue::Number(self.duration));
        map.insert("fps".to_string(), ScriptValue::Number(self.fps));
        map.insert("title".to_string(), ScriptValue::String(self.title.clone()));
        map.insert("background".to_string(), ScriptValue::String(self.background.clone()));
        ScriptValue::Map(map)
    }
}

/// Snapshot metadata paket `.rona` (RonaManifest) untuk `rona.package`.
#[derive(Debug, Clone, PartialEq)]
pub struct ScriptPackageInfo {
    pub id: String,
    pub name: String,
    pub description: String,
    pub author: String,
    pub category: String,
    pub tags: Vec<String>,
    pub targets: Vec<String>,
    pub kind: String,
    pub schema_version: u32,
}

impl Default for ScriptPackageInfo {
    fn default() -> Self {
        Self {
            id: String::new(),
            name: String::new(),
            description: String::new(),
            author: String::new(),
            category: String::new(),
            tags: Vec::new(),
            targets: Vec::new(),
            kind: "document".to_string(),
            schema_version: crate::package::CURRENT_SCHEMA_VERSION,
        }
    }
}

impl ScriptPackageInfo {
    pub fn from_rona(root: &Rona) -> Self {
        let m = crate::package::RonaManifest::from_root(root);
        let kind = serde_json::to_value(&m.kind)
            .ok()
            .and_then(|v| v.as_str().map(str::to_string))
            .unwrap_or_else(|| "document".to_string());
        let targets = m
            .targets
            .iter()
            .map(|t| t.as_str().to_string())
            .collect();
        Self {
            id: m.id.to_string(),
            name: m.name,
            description: m.description,
            author: m.author,
            category: m.category,
            tags: m.tags,
            targets,
            kind,
            schema_version: m.schema_version,
        }
    }

    pub fn to_script_value(&self) -> ScriptValue {
        let mut map = BTreeMap::new();
        map.insert("__rona_ns__".to_string(), ScriptValue::String("package".to_string()));
        map.insert("id".to_string(), ScriptValue::String(self.id.clone()));
        map.insert("name".to_string(), ScriptValue::String(self.name.clone()));
        map.insert("description".to_string(), ScriptValue::String(self.description.clone()));
        map.insert("author".to_string(), ScriptValue::String(self.author.clone()));
        map.insert("category".to_string(), ScriptValue::String(self.category.clone()));
        map.insert(
            "tags".to_string(),
            ScriptValue::List(self.tags.iter().cloned().map(ScriptValue::String).collect()),
        );
        map.insert(
            "targets".to_string(),
            ScriptValue::List(self.targets.iter().cloned().map(ScriptValue::String).collect()),
        );
        map.insert("kind".to_string(), ScriptValue::String(self.kind.clone()));
        map.insert(
            "schema_version".to_string(),
            ScriptValue::Number(self.schema_version as f64),
        );
        ScriptValue::Map(map)
    }
}

/// Snapshot metadata node read-only untuk `rona.node(id_or_name)`.
#[derive(Debug, Clone, PartialEq)]
pub struct ScriptNodeInfo {
    pub id: String,
    pub name: String,
    pub kind: String,
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    pub scale_x: f64,
    pub scale_y: f64,
    pub rotation: f64,
    pub start: f64,
    pub duration: Option<f64>,
    pub visible: bool,
    pub locked: bool,
    pub opacity: f64,
    pub text: Option<String>,
    pub fill: Option<String>,
    pub asset_id: Option<String>,
    pub children_count: usize,
}

impl ScriptNodeInfo {
    pub fn to_script_value(&self) -> ScriptValue {
        let mut map = BTreeMap::new();
        map.insert("id".to_string(), ScriptValue::String(self.id.clone()));
        map.insert("name".to_string(), ScriptValue::String(self.name.clone()));
        map.insert("kind".to_string(), ScriptValue::String(self.kind.clone()));
        map.insert("x".to_string(), ScriptValue::Number(self.x));
        map.insert("y".to_string(), ScriptValue::Number(self.y));
        map.insert("width".to_string(), ScriptValue::Number(self.width));
        map.insert("height".to_string(), ScriptValue::Number(self.height));
        map.insert("scale_x".to_string(), ScriptValue::Number(self.scale_x));
        map.insert("scale_y".to_string(), ScriptValue::Number(self.scale_y));
        map.insert("rotation".to_string(), ScriptValue::Number(self.rotation));
        map.insert("start".to_string(), ScriptValue::Number(self.start));
        map.insert(
            "duration".to_string(),
            self.duration
                .map(ScriptValue::Number)
                .unwrap_or(ScriptValue::Null),
        );
        map.insert("visible".to_string(), ScriptValue::Bool(self.visible));
        map.insert("locked".to_string(), ScriptValue::Bool(self.locked));
        map.insert("opacity".to_string(), ScriptValue::Number(self.opacity));
        map.insert(
            "text".to_string(),
            self.text
                .clone()
                .map(ScriptValue::String)
                .unwrap_or(ScriptValue::Null),
        );
        map.insert(
            "fill".to_string(),
            self.fill
                .clone()
                .map(ScriptValue::String)
                .unwrap_or(ScriptValue::Null),
        );
        map.insert(
            "asset_id".to_string(),
            self.asset_id
                .clone()
                .map(ScriptValue::String)
                .unwrap_or(ScriptValue::Null),
        );
        map.insert(
            "children_count".to_string(),
            ScriptValue::Number(self.children_count as f64),
        );
        ScriptValue::Map(map)
    }
}

/// Trait provider read-only untuk API `rona.*` di dalam skrip.
///
/// Implementasi default (`DocumentScriptHost`) membaca langsung dari pohon `Rona`,
/// sementara aplikasi seperti `rona-app` atau `rona-reel` dapat menyuntikkan daftar
/// media proyek aktif tanpa mengubah `rona-render`.
pub trait ScriptHost {
    fn assets(&self, kind: Option<&str>) -> Vec<ScriptAssetInfo> {
        let _ = kind;
        Vec::new()
    }

    fn doc(&self) -> ScriptDocInfo {
        ScriptDocInfo::default()
    }

    fn package(&self) -> ScriptPackageInfo {
        ScriptPackageInfo::default()
    }

    /// Mengembalikan representasi JSON penuh skema `Rona` untuk node yang diminta (lazy).
    fn node_json(&self, id_or_name: &str) -> Option<Value> {
        let _ = id_or_name;
        None
    }

    /// Mengembalikan daftar representasi JSON penuh skema `Rona` (opsional filter `kind`).
    fn nodes_json(&self, kind: Option<&str>) -> Vec<Value> {
        let _ = kind;
        Vec::new()
    }

    fn inputs(&self) -> HashMap<String, Value> {
        HashMap::new()
    }
}

/// Host kosong untuk evaluasi skrip/ekspresi mandiri tanpa dokumen.
#[derive(Debug, Default, Clone, Copy)]
pub struct EmptyScriptHost;

impl ScriptHost for EmptyScriptHost {}

/// Host read-only bawaan yang dibangun dari pohon `Rona` (lazy: hanya men-serialize node yang
/// benar-benar diminta oleh `rona.node`, tanpa menyalin seluruh pohon di awal).
#[derive(Debug, Clone)]
pub struct DocumentScriptHost {
    root_snapshot: Rona,
    doc_info: ScriptDocInfo,
    package_info: ScriptPackageInfo,
    extra_assets: Vec<ScriptAssetInfo>,
    inputs_snapshot: HashMap<String, Value>,
}

impl DocumentScriptHost {
    pub fn from_rona(
        root: &Rona,
        duration: f64,
        inputs: &HashMap<String, Value>,
        extra_assets: &[ScriptAssetInfo],
    ) -> Self {
        let canvas = root.canvas.clone().unwrap_or_default();
        let doc_info = ScriptDocInfo {
            width: canvas.width as f64,
            height: canvas.height as f64,
            duration,
            fps: canvas.fps as f64,
            title: root.name.clone(),
            background: canvas.background.as_ref().map(|b| b.primary_hex().to_string()).unwrap_or_default(),
        };
        let package_info = ScriptPackageInfo::from_rona(root);
        let mut merged_assets = extra_assets.to_vec();
        let mut seen: std::collections::HashSet<String> =
            merged_assets.iter().map(|a| a.id.clone()).collect();
        for a in get_project_assets() {
            if seen.insert(a.id.clone()) {
                merged_assets.push(a);
            }
        }
        Self {
            root_snapshot: root.clone(),
            doc_info,
            package_info,
            extra_assets: merged_assets,
            inputs_snapshot: inputs.clone(),
        }
    }
}

fn rona_node_to_script_json(node: &Rona) -> Value {
    let mut val = serde_json::to_value(node).unwrap_or(Value::Null);
    if let Value::Object(ref mut obj) = val {
        // Pure Rona Tree: pastikan field yang memakai skip_serializing_if (locked, audio)
        // tetap tampil lengkap di skrip tanpa menyuntikkan alias datar palsu.
        obj.entry("visible".to_string())
            .or_insert_with(|| Value::from(node.visible));
        obj.entry("locked".to_string())
            .or_insert_with(|| Value::from(node.locked));
        let eq_val = serde_json::to_value(&node.audio.eq).unwrap_or(Value::Null);
        let audio_full = serde_json::json!({
            "muted": node.audio.muted,
            "volume": node.audio.volume,
            "fade_in": node.audio.fade_in,
            "fade_out": node.audio.fade_out,
            "pan": node.audio.pan,
            "eq": eq_val,
        });
        obj.insert("audio".to_string(), audio_full);
    }
    val
}

fn find_rona_node<'a>(node: &'a Rona, id_or_name: &str) -> Option<&'a Rona> {
    if node.id.to_string() == id_or_name || node.name == id_or_name {
        return Some(node);
    }
    for child in &node.children {
        if let Some(found) = find_rona_node(child, id_or_name) {
            return Some(found);
        }
    }
    None
}

fn collect_rona_nodes<'a>(node: &'a Rona, kind_filter: Option<&str>, out: &mut Vec<&'a Rona>) {
    let matches = match kind_filter {
        Some(k) => {
            let kind_str = serde_json::to_value(&node.kind)
                .ok()
                .and_then(|v| v.as_str().map(str::to_string))
                .unwrap_or_default();
            kind_str.eq_ignore_ascii_case(k)
        }
        None => true,
    };
    if matches {
        out.push(node);
    }
    for child in &node.children {
        collect_rona_nodes(child, kind_filter, out);
    }
}

fn collect_assets_lazy(
    node: &Rona,
    out: &mut Vec<ScriptAssetInfo>,
    seen: &mut std::collections::HashSet<String>,
) {
    match &node.body {
        RonaBody::Image {
            asset_id: Some(aid),
            width,
            height,
            ..
        } => {
            let id = aid.to_string();
            if seen.insert(id.clone()) {
                out.push(ScriptAssetInfo {
                    id,
                    name: node.name.clone(),
                    kind: "image".to_string(),
                    width: Some(*width as u32),
                    height: Some(*height as u32),
                    duration: None,
                });
            }
        }
        RonaBody::Video {
            asset_id: Some(aid),
            width,
            height,
            ..
        } => {
            let id = aid.to_string();
            if seen.insert(id.clone()) {
                out.push(ScriptAssetInfo {
                    id,
                    name: node.name.clone(),
                    kind: "video".to_string(),
                    width: Some(*width as u32),
                    height: Some(*height as u32),
                    duration: node.timing.duration,
                });
            }
        }
        RonaBody::Audio {
            asset_id: Some(aid),
            ..
        } => {
            let id = aid.to_string();
            if seen.insert(id.clone()) {
                out.push(ScriptAssetInfo {
                    id,
                    name: node.name.clone(),
                    kind: "audio".to_string(),
                    width: None,
                    height: None,
                    duration: node.timing.duration,
                });
            }
        }
        _ => {}
    }
    for child in &node.children {
        collect_assets_lazy(child, out, seen);
    }
}

impl ScriptHost for DocumentScriptHost {
    fn assets(&self, kind: Option<&str>) -> Vec<ScriptAssetInfo> {
        let mut all = self.extra_assets.clone();
        let mut seen: std::collections::HashSet<String> =
            all.iter().map(|m| m.id.clone()).collect();
        collect_assets_lazy(&self.root_snapshot, &mut all, &mut seen);
        match kind {
            Some(k) => all
                .into_iter()
                .filter(|m| m.kind.eq_ignore_ascii_case(k))
                .collect(),
            None => all,
        }
    }

    fn doc(&self) -> ScriptDocInfo {
        self.doc_info.clone()
    }

    fn package(&self) -> ScriptPackageInfo {
        self.package_info.clone()
    }

    fn node_json(&self, id_or_name: &str) -> Option<Value> {
        find_rona_node(&self.root_snapshot, id_or_name).map(rona_node_to_script_json)
    }

    fn nodes_json(&self, kind: Option<&str>) -> Vec<Value> {
        let mut refs = Vec::new();
        collect_rona_nodes(&self.root_snapshot, kind, &mut refs);
        refs.into_iter().map(rona_node_to_script_json).collect()
    }

    fn inputs(&self) -> HashMap<String, Value> {
        self.inputs_snapshot.clone()
    }
}

/// Hasil eksekusi skrip: semua variabel top-level (dalam format JSON) + nilai ekspresi terakhir.
#[derive(Debug, Clone)]
pub struct ScriptOutput {
    pub vars: HashMap<String, Value>,
    pub value: ScriptValue,
    pub logs: Vec<String>,
    pub node_overrides: HashMap<String, BTreeMap<String, ScriptValue>>,
    pub added_nodes: Vec<Rona>,
    pub added_children: Vec<(String, Rona)>,
    pub removed_nodes: Vec<String>,
    pub doc_overrides: BTreeMap<String, ScriptValue>,
    pub package_overrides: BTreeMap<String, ScriptValue>,
    /// Input dinamis yang dideklarasikan skrip via `rona.input.add("key", { ... })`.
    pub declared_inputs: Vec<crate::style::InputDef>,
    pub removed_inputs: Vec<String>,
}

// ---------------------------------------------------------------------------
// Lexer
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq)]
enum TokenKind {
    Number(f64),
    String(String),
    Ident(String),
    // Keywords
    Var,
    Fn,
    Return,
    If,
    Else,
    For,
    In,
    While,
    Break,
    Continue,
    True,
    False,
    Null,
    And,
    Or,
    Not,
    // Operators & punctuation
    Plus,
    Minus,
    Star,
    Slash,
    Percent,
    Eq,
    EqEq,
    BangEq,
    Lt,
    LtEq,
    Gt,
    GtEq,
    PlusEq,
    MinusEq,
    StarEq,
    SlashEq,
    Dot,
    DotDot,
    DotDotEq,
    Comma,
    Colon,
    Semi,
    LParen,
    RParen,
    LBrace,
    RBrace,
    LBracket,
    RBracket,
    Newline,
    Eof,
}

#[derive(Debug, Clone)]
struct Token {
    kind: TokenKind,
    line: usize,
    col: usize,
}

fn tokenize(src: &str) -> Result<Vec<Token>, ScriptError> {
    let chars: Vec<char> = src.chars().collect();
    let mut i = 0;
    let mut line = 1usize;
    let mut col = 1usize;
    let mut tokens = Vec::new();

    while i < chars.len() {
        let ch = chars[i];
        match ch {
            ' ' | '\t' | '\r' => {
                i += 1;
                col += 1;
            }
            '\n' => {
                tokens.push(Token {
                    kind: TokenKind::Newline,
                    line,
                    col,
                });
                i += 1;
                line += 1;
                col = 1;
            }
            '/' if i + 1 < chars.len() && chars[i + 1] == '/' => {
                while i < chars.len() && chars[i] != '\n' {
                    i += 1;
                    col += 1;
                }
            }
            '/' if i + 1 < chars.len() && chars[i + 1] == '*' => {
                let start_line = line;
                let start_col = col;
                i += 2;
                col += 2;
                let mut closed = false;
                while i + 1 < chars.len() {
                    if chars[i] == '*' && chars[i + 1] == '/' {
                        i += 2;
                        col += 2;
                        closed = true;
                        break;
                    }
                    if chars[i] == '\n' {
                        line += 1;
                        col = 1;
                    } else {
                        col += 1;
                    }
                    i += 1;
                }
                if !closed {
                    return Err(ScriptError::new(
                        "Unterminated block comment /*",
                        start_line,
                        start_col,
                    ));
                }
            }
            '"' | '\'' => {
                let quote = ch;
                let start_line = line;
                let start_col = col;
                i += 1;
                col += 1;
                let mut s = String::new();
                let mut closed = false;
                while i < chars.len() {
                    let c = chars[i];
                    if c == quote {
                        i += 1;
                        col += 1;
                        closed = true;
                        break;
                    }
                    if c == '\\' && i + 1 < chars.len() {
                        i += 1;
                        col += 1;
                        let esc = chars[i];
                        match esc {
                            'n' => s.push('\n'),
                            'r' => s.push('\r'),
                            't' => s.push('\t'),
                            '\\' => s.push('\\'),
                            '"' => s.push('"'),
                            '\'' => s.push('\''),
                            other => {
                                s.push('\\');
                                s.push(other);
                            }
                        }
                        i += 1;
                        col += 1;
                        continue;
                    }
                    if c == '\n' {
                        line += 1;
                        col = 1;
                    } else {
                        col += 1;
                    }
                    s.push(c);
                    i += 1;
                }
                if !closed {
                    return Err(ScriptError::new(
                        "Unterminated string literal",
                        start_line,
                        start_col,
                    ));
                }
                tokens.push(Token {
                    kind: TokenKind::String(s),
                    line: start_line,
                    col: start_col,
                });
            }
            '0'..='9' => {
                let start_col = col;
                let start = i;
                while i < chars.len() && (chars[i].is_ascii_digit() || chars[i] == '_') {
                    i += 1;
                    col += 1;
                }
                if i < chars.len()
                    && chars[i] == '.'
                    && i + 1 < chars.len()
                    && chars[i + 1].is_ascii_digit()
                {
                    i += 1;
                    col += 1;
                    while i < chars.len() && (chars[i].is_ascii_digit() || chars[i] == '_') {
                        i += 1;
                        col += 1;
                    }
                }
                let raw: String = chars[start..i].iter().filter(|&&c| c != '_').collect();
                let num: f64 = raw.parse().map_err(|_| {
                    ScriptError::new(format!("Invalid number literal: {raw}"), line, start_col)
                })?;
                tokens.push(Token {
                    kind: TokenKind::Number(num),
                    line,
                    col: start_col,
                });
            }
            c if c.is_ascii_alphabetic() || c == '_' => {
                let start_col = col;
                let start = i;
                while i < chars.len() && (chars[i].is_ascii_alphanumeric() || chars[i] == '_') {
                    i += 1;
                    col += 1;
                }
                let word: String = chars[start..i].iter().collect();
                let kind = match word.as_str() {
                    "var" => TokenKind::Var,
                    "fn" => TokenKind::Fn,
                    "return" => TokenKind::Return,
                    "if" => TokenKind::If,
                    "else" => TokenKind::Else,
                    "for" => TokenKind::For,
                    "in" => TokenKind::In,
                    "while" => TokenKind::While,
                    "break" => TokenKind::Break,
                    "continue" => TokenKind::Continue,
                    "true" => TokenKind::True,
                    "false" => TokenKind::False,
                    "null" => TokenKind::Null,
                    "and" => TokenKind::And,
                    "or" => TokenKind::Or,
                    "not" => TokenKind::Not,
                    _ => TokenKind::Ident(word),
                };
                tokens.push(Token {
                    kind,
                    line,
                    col: start_col,
                });
            }
            '+' => {
                if i + 1 < chars.len() && chars[i + 1] == '=' {
                    tokens.push(Token { kind: TokenKind::PlusEq, line, col });
                    i += 2;
                    col += 2;
                } else {
                    tokens.push(Token { kind: TokenKind::Plus, line, col });
                    i += 1;
                    col += 1;
                }
            }
            '-' => {
                if i + 1 < chars.len() && chars[i + 1] == '=' {
                    tokens.push(Token { kind: TokenKind::MinusEq, line, col });
                    i += 2;
                    col += 2;
                } else {
                    tokens.push(Token { kind: TokenKind::Minus, line, col });
                    i += 1;
                    col += 1;
                }
            }
            '*' => {
                if i + 1 < chars.len() && chars[i + 1] == '=' {
                    tokens.push(Token { kind: TokenKind::StarEq, line, col });
                    i += 2;
                    col += 2;
                } else {
                    tokens.push(Token { kind: TokenKind::Star, line, col });
                    i += 1;
                    col += 1;
                }
            }
            '/' => {
                if i + 1 < chars.len() && chars[i + 1] == '=' {
                    tokens.push(Token { kind: TokenKind::SlashEq, line, col });
                    i += 2;
                    col += 2;
                } else {
                    tokens.push(Token { kind: TokenKind::Slash, line, col });
                    i += 1;
                    col += 1;
                }
            }
            '%' => {
                tokens.push(Token { kind: TokenKind::Percent, line, col });
                i += 1;
                col += 1;
            }
            '=' => {
                if i + 1 < chars.len() && chars[i + 1] == '=' {
                    tokens.push(Token { kind: TokenKind::EqEq, line, col });
                    i += 2;
                    col += 2;
                } else {
                    tokens.push(Token { kind: TokenKind::Eq, line, col });
                    i += 1;
                    col += 1;
                }
            }
            '!' => {
                if i + 1 < chars.len() && chars[i + 1] == '=' {
                    tokens.push(Token { kind: TokenKind::BangEq, line, col });
                    i += 2;
                    col += 2;
                } else {
                    tokens.push(Token { kind: TokenKind::Not, line, col });
                    i += 1;
                    col += 1;
                }
            }
            '<' => {
                if i + 1 < chars.len() && chars[i + 1] == '=' {
                    tokens.push(Token { kind: TokenKind::LtEq, line, col });
                    i += 2;
                    col += 2;
                } else {
                    tokens.push(Token { kind: TokenKind::Lt, line, col });
                    i += 1;
                    col += 1;
                }
            }
            '>' => {
                if i + 1 < chars.len() && chars[i + 1] == '=' {
                    tokens.push(Token { kind: TokenKind::GtEq, line, col });
                    i += 2;
                    col += 2;
                } else {
                    tokens.push(Token { kind: TokenKind::Gt, line, col });
                    i += 1;
                    col += 1;
                }
            }
            '&' if i + 1 < chars.len() && chars[i + 1] == '&' => {
                tokens.push(Token { kind: TokenKind::And, line, col });
                i += 2;
                col += 2;
            }
            '|' if i + 1 < chars.len() && chars[i + 1] == '|' => {
                tokens.push(Token { kind: TokenKind::Or, line, col });
                i += 2;
                col += 2;
            }
            '.' => {
                if i + 2 < chars.len() && chars[i + 1] == '.' && chars[i + 2] == '=' {
                    tokens.push(Token { kind: TokenKind::DotDotEq, line, col });
                    i += 3;
                    col += 3;
                } else if i + 1 < chars.len() && chars[i + 1] == '.' {
                    tokens.push(Token { kind: TokenKind::DotDot, line, col });
                    i += 2;
                    col += 2;
                } else {
                    tokens.push(Token { kind: TokenKind::Dot, line, col });
                    i += 1;
                    col += 1;
                }
            }
            ',' => {
                tokens.push(Token { kind: TokenKind::Comma, line, col });
                i += 1;
                col += 1;
            }
            ':' => {
                tokens.push(Token { kind: TokenKind::Colon, line, col });
                i += 1;
                col += 1;
            }
            ';' => {
                tokens.push(Token { kind: TokenKind::Semi, line, col });
                i += 1;
                col += 1;
            }
            '(' => {
                tokens.push(Token { kind: TokenKind::LParen, line, col });
                i += 1;
                col += 1;
            }
            ')' => {
                tokens.push(Token { kind: TokenKind::RParen, line, col });
                i += 1;
                col += 1;
            }
            '{' => {
                tokens.push(Token { kind: TokenKind::LBrace, line, col });
                i += 1;
                col += 1;
            }
            '}' => {
                tokens.push(Token { kind: TokenKind::RBrace, line, col });
                i += 1;
                col += 1;
            }
            '[' => {
                tokens.push(Token { kind: TokenKind::LBracket, line, col });
                i += 1;
                col += 1;
            }
            ']' => {
                tokens.push(Token { kind: TokenKind::RBracket, line, col });
                i += 1;
                col += 1;
            }
            other => {
                return Err(ScriptError::new(
                    format!("Unexpected character: '{other}'"),
                    line,
                    col,
                ));
            }
        }
    }

    tokens.push(Token {
        kind: TokenKind::Eof,
        line,
        col,
    });
    Ok(tokens)
}

// ---------------------------------------------------------------------------
// AST
// ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
enum AssignOp {
    Assign,
    AddAssign,
    SubAssign,
    MulAssign,
    DivAssign,
}

#[derive(Debug, Clone)]
enum AssignTarget {
    Var(String),
    Index {
        root: String,
        path: Vec<PathStep>,
    },
}

#[derive(Debug, Clone)]
enum PathStep {
    Field(String),
    Index(Expr),
}

#[derive(Debug, Clone)]
enum Stmt {
    VarDecl {
        name: String,
        value: Expr,
    },
    FnDecl {
        name: String,
        params: Vec<String>,
        body: Vec<Stmt>,
    },
    Assign {
        target: AssignTarget,
        op: AssignOp,
        value: Expr,
    },
    Return(Option<Expr>),
    While {
        cond: Expr,
        body: Vec<Stmt>,
    },
    ForIn {
        var_name: String,
        iterable: ForIterable,
        body: Vec<Stmt>,
    },
    Break,
    Continue,
    Expr(Expr),
}

#[derive(Debug, Clone)]
enum ForIterable {
    Range {
        start: Expr,
        end: Expr,
        inclusive: bool,
    },
    Collection(Expr),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum BinOp {
    Add,
    Sub,
    Mul,
    Div,
    Mod,
    Eq,
    Neq,
    Lt,
    LtEq,
    Gt,
    GtEq,
    And,
    Or,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum UnaryOp {
    Neg,
    Not,
}

#[derive(Debug, Clone)]
enum Expr {
    Literal(ScriptValue),
    Ident(String),
    List(Vec<Expr>),
    Map(Vec<(String, Expr)>),
    Unary {
        op: UnaryOp,
        expr: Box<Expr>,
    },
    Binary {
        op: BinOp,
        left: Box<Expr>,
        right: Box<Expr>,
    },
    If {
        cond: Box<Expr>,
        then_block: Vec<Stmt>,
        else_block: Option<Vec<Stmt>>,
    },
    Call {
        callee: String,
        args: Vec<Expr>,
    },
    MethodCall {
        object: Box<Expr>,
        method: String,
        args: Vec<Expr>,
    },
    Member {
        object: Box<Expr>,
        field: String,
    },
    Index {
        object: Box<Expr>,
        index: Box<Expr>,
    },
}

/// Program DSL yang sudah di-parse ke AST (dapat di-cache untuk eksekusi 60fps).
#[derive(Debug, Clone)]
pub struct ScriptProgram {
    stmts: Vec<Stmt>,
}

impl ScriptProgram {
    pub fn parse(source: &str) -> Result<Self, ScriptError> {
        let tokens = tokenize(source)?;
        let mut parser = Parser::new(tokens);
        let stmts = parser.parse_program()?;
        Ok(Self { stmts })
    }

    pub fn parse_expr(source: &str) -> Result<Self, ScriptError> {
        let tokens = tokenize(source)?;
        let mut parser = Parser::new(tokens);
        parser.skip_separators();
        let expr = parser.parse_expr(0)?;
        parser.skip_separators();
        if !matches!(parser.peek().kind, TokenKind::Eof) {
            let tok = parser.peek();
            return Err(ScriptError::new(
                "Unexpected token at end of expression",
                tok.line,
                tok.col,
            ));
        }
        Ok(Self {
            stmts: vec![Stmt::Expr(expr)],
        })
    }

    pub fn eval(
        &self,
        inputs: &HashMap<String, Value>,
        host: &dyn ScriptHost,
        limits: ScriptLimits,
    ) -> Result<ScriptOutput, ScriptError> {
        let mut vm = Evaluator::new(inputs, host, limits);
        let value = vm.eval_program(&self.stmts)?;
        Ok(ScriptOutput {
            vars: vm.export_top_level_json(),
            value,
            logs: vm.logs,
            node_overrides: vm.node_overrides,
            added_nodes: vm.added_nodes,
            added_children: vm.added_children,
            removed_nodes: vm.removed_nodes,
            doc_overrides: vm.doc_overrides,
            package_overrides: vm.package_overrides,
            declared_inputs: vm.declared_inputs,
            removed_inputs: vm.removed_inputs,
        })
    }

    pub fn has_fn(&self, name: &str) -> bool {
        self.stmts
            .iter()
            .any(|st| matches!(st, Stmt::FnDecl { name: n, .. } if n == name))
    }

    /// Menjalankan fungsi entrypoint tertentu (`"main"` atau `"init"`).
    /// Hanya mendeklarasikan `fn` dan `var` top-level, lalu mengeksekusi isi fungsi `entry`
    /// pada scope root agar variabel hasil `main()` tetap tersedia untuk binding `{{var}}`.
    /// Jika fungsi `entry` tidak didefinisikan, mengembalikan `ScriptOutput` kosong.
    pub fn eval_entry(
        &self,
        entry: &str,
        inputs: &HashMap<String, Value>,
        host: &dyn ScriptHost,
        limits: ScriptLimits,
    ) -> Result<ScriptOutput, ScriptError> {
        let mut vm = Evaluator::new(inputs, host, limits);
        let value = vm.eval_program_entry(&self.stmts, entry)?;
        Ok(ScriptOutput {
            vars: vm.export_top_level_json(),
            value,
            logs: vm.logs,
            node_overrides: vm.node_overrides,
            added_nodes: vm.added_nodes,
            added_children: vm.added_children,
            removed_nodes: vm.removed_nodes,
            doc_overrides: vm.doc_overrides,
            package_overrides: vm.package_overrides,
            declared_inputs: vm.declared_inputs,
            removed_inputs: vm.removed_inputs,
        })
    }
}

// ---------------------------------------------------------------------------
// Parser
// ---------------------------------------------------------------------------

struct Parser {
    tokens: Vec<Token>,
    pos: usize,
}

impl Parser {
    fn new(tokens: Vec<Token>) -> Self {
        Self { tokens, pos: 0 }
    }

    fn peek(&self) -> &Token {
        self.tokens
            .get(self.pos)
            .unwrap_or_else(|| self.tokens.last().unwrap())
    }

    fn peek_offset(&self, offset: usize) -> &Token {
        self.tokens
            .get(self.pos + offset)
            .unwrap_or_else(|| self.tokens.last().unwrap())
    }

    fn advance(&mut self) -> Token {
        let tok = self.peek().clone();
        if self.pos + 1 < self.tokens.len() {
            self.pos += 1;
        }
        tok
    }

    fn skip_newlines(&mut self) {
        while matches!(self.peek().kind, TokenKind::Newline) {
            self.advance();
        }
    }

    fn skip_separators(&mut self) {
        while matches!(self.peek().kind, TokenKind::Newline | TokenKind::Semi) {
            self.advance();
        }
    }

    fn expect(&mut self, expected: TokenKind, msg: &str) -> Result<Token, ScriptError> {
        if self.peek().kind == expected {
            Ok(self.advance())
        } else {
            let tok = self.peek();
            Err(ScriptError::new(msg, tok.line, tok.col))
        }
    }

    fn parse_program(&mut self) -> Result<Vec<Stmt>, ScriptError> {
        let mut stmts = Vec::new();
        self.skip_separators();
        while !matches!(self.peek().kind, TokenKind::Eof) {
            stmts.push(self.parse_stmt()?);
            self.skip_separators();
        }
        Ok(stmts)
    }

    fn parse_block(&mut self) -> Result<Vec<Stmt>, ScriptError> {
        self.skip_newlines();
        self.expect(TokenKind::LBrace, "Expected '{' to start block")?;
        let mut stmts = Vec::new();
        self.skip_separators();
        while !matches!(self.peek().kind, TokenKind::RBrace | TokenKind::Eof) {
            stmts.push(self.parse_stmt()?);
            self.skip_separators();
        }
        self.expect(TokenKind::RBrace, "Expected '}' to close block")?;
        Ok(stmts)
    }

    fn parse_stmt(&mut self) -> Result<Stmt, ScriptError> {
        match self.peek().kind {
            TokenKind::Var => self.parse_var_decl(),
            TokenKind::Fn => self.parse_fn_decl(),
            TokenKind::Return => self.parse_return(),
            TokenKind::While => self.parse_while(),
            TokenKind::For => self.parse_for_in(),
            TokenKind::Break => {
                self.advance();
                Ok(Stmt::Break)
            }
            TokenKind::Continue => {
                self.advance();
                Ok(Stmt::Continue)
            }
            _ => {
                let expr = self.parse_expr(0)?;
                if let Some(op) = self.try_consume_assign_op() {
                    let target = expr_to_assign_target(expr, self.peek())?;
                    let value = self.parse_expr(0)?;
                    Ok(Stmt::Assign { target, op, value })
                } else {
                    Ok(Stmt::Expr(expr))
                }
            }
        }
    }

    fn try_consume_assign_op(&mut self) -> Option<AssignOp> {
        let op = match self.peek().kind {
            TokenKind::Eq => AssignOp::Assign,
            TokenKind::PlusEq => AssignOp::AddAssign,
            TokenKind::MinusEq => AssignOp::SubAssign,
            TokenKind::StarEq => AssignOp::MulAssign,
            TokenKind::SlashEq => AssignOp::DivAssign,
            _ => return None,
        };
        self.advance();
        Some(op)
    }

    fn parse_var_decl(&mut self) -> Result<Stmt, ScriptError> {
        self.advance(); // 'var'
        let name = match self.advance() {
            Token {
                kind: TokenKind::Ident(name),
                ..
            } => name,
            tok => {
                return Err(ScriptError::new(
                    "Expected variable name after 'var'",
                    tok.line,
                    tok.col,
                ))
            }
        };
        self.expect(TokenKind::Eq, "Expected '=' in variable declaration")?;
        let value = self.parse_expr(0)?;
        Ok(Stmt::VarDecl { name, value })
    }

    fn parse_fn_decl(&mut self) -> Result<Stmt, ScriptError> {
        self.advance(); // 'fn'
        let name = match self.advance() {
            Token {
                kind: TokenKind::Ident(name),
                ..
            } => name,
            tok => {
                return Err(ScriptError::new(
                    "Expected function name after 'fn'",
                    tok.line,
                    tok.col,
                ))
            }
        };
        self.expect(TokenKind::LParen, "Expected '(' after function name")?;
        let mut params = Vec::new();
        self.skip_newlines();
        if !matches!(self.peek().kind, TokenKind::RParen) {
            loop {
                self.skip_newlines();
                match self.advance() {
                    Token {
                        kind: TokenKind::Ident(p),
                        ..
                    } => params.push(p),
                    tok => {
                        return Err(ScriptError::new(
                            "Expected function parameter name",
                            tok.line,
                            tok.col,
                        ))
                    }
                }
                self.skip_newlines();
                if matches!(self.peek().kind, TokenKind::Comma) {
                    self.advance();
                    self.skip_newlines();
                    if matches!(self.peek().kind, TokenKind::RParen) {
                        break;
                    }
                } else {
                    break;
                }
            }
        }
        self.expect(TokenKind::RParen, "Expected ')' after function parameters")?;
        let body = self.parse_block()?;
        Ok(Stmt::FnDecl { name, params, body })
    }

    fn parse_return(&mut self) -> Result<Stmt, ScriptError> {
        self.advance(); // 'return'
        if matches!(
            self.peek().kind,
            TokenKind::Newline | TokenKind::Semi | TokenKind::RBrace | TokenKind::Eof
        ) {
            Ok(Stmt::Return(None))
        } else {
            let expr = self.parse_expr(0)?;
            Ok(Stmt::Return(Some(expr)))
        }
    }

    fn parse_while(&mut self) -> Result<Stmt, ScriptError> {
        self.advance(); // 'while'
        let cond = self.parse_optional_paren_cond()?;
        let body = self.parse_block()?;
        Ok(Stmt::While { cond, body })
    }

    fn parse_for_in(&mut self) -> Result<Stmt, ScriptError> {
        self.advance(); // 'for'
        let has_paren = if matches!(self.peek().kind, TokenKind::LParen) {
            self.advance();
            self.skip_newlines();
            true
        } else {
            false
        };

        // Optional 'var' inside for header: `for (var item in list)` or `for (item in list)`
        if matches!(self.peek().kind, TokenKind::Var) {
            self.advance();
        }

        let var_name = match self.advance() {
            Token {
                kind: TokenKind::Ident(name),
                ..
            } => name,
            tok => {
                return Err(ScriptError::new(
                    "Expected loop variable name in 'for'",
                    tok.line,
                    tok.col,
                ))
            }
        };

        self.expect(TokenKind::In, "Expected 'in' in 'for' loop")?;
        let first_expr = self.parse_expr(0)?;
        let iterable = if matches!(self.peek().kind, TokenKind::DotDot | TokenKind::DotDotEq) {
            let inclusive = matches!(self.advance().kind, TokenKind::DotDotEq);
            let end_expr = self.parse_expr(0)?;
            ForIterable::Range {
                start: first_expr,
                end: end_expr,
                inclusive,
            }
        } else {
            ForIterable::Collection(first_expr)
        };

        if has_paren {
            self.skip_newlines();
            self.expect(TokenKind::RParen, "Expected ')' to close 'for' header")?;
        }
        let body = self.parse_block()?;
        Ok(Stmt::ForIn {
            var_name,
            iterable,
            body,
        })
    }

    fn parse_optional_paren_cond(&mut self) -> Result<Expr, ScriptError> {
        // Parse expression; if wrapped in `(...)` it naturally parses as grouped expression.
        self.parse_expr(0)
    }

    fn parse_if_expr(&mut self) -> Result<Expr, ScriptError> {
        self.advance(); // 'if'
        let cond = self.parse_optional_paren_cond()?;
        let then_block = self.parse_block()?;
        self.skip_newlines();
        let else_block = if matches!(self.peek().kind, TokenKind::Else) {
            self.advance();
            self.skip_newlines();
            if matches!(self.peek().kind, TokenKind::If) {
                let nested_if = self.parse_if_expr()?;
                Some(vec![Stmt::Expr(nested_if)])
            } else {
                Some(self.parse_block()?)
            }
        } else {
            None
        };
        Ok(Expr::If {
            cond: Box::new(cond),
            then_block,
            else_block,
        })
    }

    fn parse_expr(&mut self, min_prec: u8) -> Result<Expr, ScriptError> {
        let mut left = self.parse_unary()?;
        loop {
            let Some((op, prec)) = binary_op_info(&self.peek().kind) else {
                break;
            };
            if prec < min_prec {
                break;
            }
            self.advance();
            self.skip_newlines();
            let right = self.parse_expr(prec + 1)?;
            left = Expr::Binary {
                op,
                left: Box::new(left),
                right: Box::new(right),
            };
        }
        Ok(left)
    }

    fn parse_unary(&mut self) -> Result<Expr, ScriptError> {
        match self.peek().kind {
            TokenKind::Minus => {
                self.advance();
                let expr = self.parse_unary()?;
                Ok(Expr::Unary {
                    op: UnaryOp::Neg,
                    expr: Box::new(expr),
                })
            }
            TokenKind::Not => {
                self.advance();
                let expr = self.parse_unary()?;
                Ok(Expr::Unary {
                    op: UnaryOp::Not,
                    expr: Box::new(expr),
                })
            }
            _ => self.parse_postfix(),
        }
    }

    fn parse_postfix(&mut self) -> Result<Expr, ScriptError> {
        let mut expr = self.parse_primary()?;
        loop {
            match self.peek().kind {
                TokenKind::Dot => {
                    self.advance();
                    let field = match self.advance() {
                        Token {
                            kind: TokenKind::Ident(f),
                            ..
                        } => f,
                        tok => {
                            return Err(ScriptError::new(
                                "Expected property or method name after '.'",
                                tok.line,
                                tok.col,
                            ))
                        }
                    };
                    if matches!(self.peek().kind, TokenKind::LParen) {
                        let args = self.parse_arg_list()?;
                        expr = Expr::MethodCall {
                            object: Box::new(expr),
                            method: field,
                            args,
                        };
                    } else {
                        expr = Expr::Member {
                            object: Box::new(expr),
                            field,
                        };
                    }
                }
                TokenKind::LBracket => {
                    self.advance();
                    self.skip_newlines();
                    let index = self.parse_expr(0)?;
                    self.skip_newlines();
                    self.expect(TokenKind::RBracket, "Expected ']' after index")?;
                    expr = Expr::Index {
                        object: Box::new(expr),
                        index: Box::new(index),
                    };
                }
                _ => break,
            }
        }
        Ok(expr)
    }

    fn parse_primary(&mut self) -> Result<Expr, ScriptError> {
        match self.peek().kind.clone() {
            TokenKind::Number(n) => {
                self.advance();
                Ok(Expr::Literal(ScriptValue::Number(n)))
            }
            TokenKind::String(s) => {
                self.advance();
                Ok(Expr::Literal(ScriptValue::String(s)))
            }
            TokenKind::True => {
                self.advance();
                Ok(Expr::Literal(ScriptValue::Bool(true)))
            }
            TokenKind::False => {
                self.advance();
                Ok(Expr::Literal(ScriptValue::Bool(false)))
            }
            TokenKind::Null => {
                self.advance();
                Ok(Expr::Literal(ScriptValue::Null))
            }
            TokenKind::If => self.parse_if_expr(),
            TokenKind::Ident(name) => {
                self.advance();
                if matches!(self.peek().kind, TokenKind::LParen) {
                    let args = self.parse_arg_list()?;
                    Ok(Expr::Call { callee: name, args })
                } else {
                    Ok(Expr::Ident(name))
                }
            }
            TokenKind::LParen => {
                self.advance();
                self.skip_newlines();
                let inner = self.parse_expr(0)?;
                self.skip_newlines();
                self.expect(TokenKind::RParen, "Expected ')' to close expression")?;
                Ok(inner)
            }
            TokenKind::LBracket => {
                self.advance();
                let mut items = Vec::new();
                self.skip_newlines();
                if !matches!(self.peek().kind, TokenKind::RBracket) {
                    loop {
                        self.skip_newlines();
                        items.push(self.parse_expr(0)?);
                        self.skip_newlines();
                        if matches!(self.peek().kind, TokenKind::Comma) {
                            self.advance();
                            self.skip_newlines();
                            if matches!(self.peek().kind, TokenKind::RBracket) {
                                break;
                            }
                        } else {
                            break;
                        }
                    }
                }
                self.expect(TokenKind::RBracket, "Expected ']' to close list")?;
                Ok(Expr::List(items))
            }
            TokenKind::LBrace => {
                self.advance();
                let mut entries = Vec::new();
                self.skip_newlines();
                if !matches!(self.peek().kind, TokenKind::RBrace) {
                    loop {
                        self.skip_newlines();
                        let key = match self.advance() {
                            Token {
                                kind: TokenKind::Ident(k),
                                ..
                            }
                            | Token {
                                kind: TokenKind::String(k),
                                ..
                            } => k,
                            tok => {
                                return Err(ScriptError::new(
                                    "Map key must be an identifier or string",
                                    tok.line,
                                    tok.col,
                                ))
                            }
                        };
                        self.skip_newlines();
                        self.expect(TokenKind::Colon, "Expected ':' after map key")?;
                        self.skip_newlines();
                        let val = self.parse_expr(0)?;
                        entries.push((key, val));
                        self.skip_newlines();
                        if matches!(self.peek().kind, TokenKind::Comma) {
                            self.advance();
                            self.skip_newlines();
                            if matches!(self.peek().kind, TokenKind::RBrace) {
                                break;
                            }
                        } else {
                            break;
                        }
                    }
                }
                self.expect(TokenKind::RBrace, "Expected '}' to close map")?;
                Ok(Expr::Map(entries))
            }
            _ => {
                let tok = self.peek();
                // Avoid unused peek_offset warning
                let _ = self.peek_offset(0);
                Err(ScriptError::new(
                    format!("Unexpected token: {:?}", tok.kind),
                    tok.line,
                    tok.col,
                ))
            }
        }
    }

    fn parse_arg_list(&mut self) -> Result<Vec<Expr>, ScriptError> {
        self.expect(TokenKind::LParen, "Expected '(' for argument list")?;
        let mut args = Vec::new();
        self.skip_newlines();
        if !matches!(self.peek().kind, TokenKind::RParen) {
            loop {
                self.skip_newlines();
                args.push(self.parse_expr(0)?);
                self.skip_newlines();
                if matches!(self.peek().kind, TokenKind::Comma) {
                    self.advance();
                    self.skip_newlines();
                    if matches!(self.peek().kind, TokenKind::RParen) {
                        break;
                    }
                } else {
                    break;
                }
            }
        }
        self.expect(TokenKind::RParen, "Expected ')' to close arguments")?;
        Ok(args)
    }
}

fn binary_op_info(kind: &TokenKind) -> Option<(BinOp, u8)> {
    match kind {
        TokenKind::Or => Some((BinOp::Or, 1)),
        TokenKind::And => Some((BinOp::And, 2)),
        TokenKind::EqEq => Some((BinOp::Eq, 3)),
        TokenKind::BangEq => Some((BinOp::Neq, 3)),
        TokenKind::Lt => Some((BinOp::Lt, 4)),
        TokenKind::LtEq => Some((BinOp::LtEq, 4)),
        TokenKind::Gt => Some((BinOp::Gt, 4)),
        TokenKind::GtEq => Some((BinOp::GtEq, 4)),
        TokenKind::Plus => Some((BinOp::Add, 5)),
        TokenKind::Minus => Some((BinOp::Sub, 5)),
        TokenKind::Star => Some((BinOp::Mul, 6)),
        TokenKind::Slash => Some((BinOp::Div, 6)),
        TokenKind::Percent => Some((BinOp::Mod, 6)),
        _ => None,
    }
}

fn expr_to_assign_target(expr: Expr, tok: &Token) -> Result<AssignTarget, ScriptError> {
    match expr {
        Expr::Ident(name) => Ok(AssignTarget::Var(name)),
        Expr::Member { .. } | Expr::Index { .. } => {
            let mut steps = Vec::new();
            let mut cur = expr;
            loop {
                match cur {
                    Expr::Ident(root) => {
                        steps.reverse();
                        return Ok(AssignTarget::Index { root, path: steps });
                    }
                    Expr::Member { object, field } => {
                        steps.push(PathStep::Field(field));
                        cur = *object;
                    }
                    Expr::Index { object, index } => {
                        steps.push(PathStep::Index(*index));
                        cur = *object;
                    }
                    _ => {
                        return Err(ScriptError::new(
                            "Invalid assignment target",
                            tok.line,
                            tok.col,
                        ));
                    }
                }
            }
        }
        _ => Err(ScriptError::new(
            "Assignment target must be a variable, map field, or list index",
            tok.line,
            tok.col,
        )),
    }
}

// ---------------------------------------------------------------------------
// Evaluator
// ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
struct UserFn {
    params: Vec<String>,
    body: Vec<Stmt>,
}

enum Flow {
    None(ScriptValue),
    Break,
    Continue,
    Return(ScriptValue),
}

struct Evaluator<'a> {
    scopes: Vec<HashMap<String, ScriptValue>>,
    functions: HashMap<String, UserFn>,
    host: &'a dyn ScriptHost,
    limits: ScriptLimits,
    steps: usize,
    depth: usize,
    logs: Vec<String>,
    node_overrides: HashMap<String, BTreeMap<String, ScriptValue>>,
    added_nodes: Vec<Rona>,
    added_children: Vec<(String, Rona)>,
    removed_nodes: Vec<String>,
    doc_overrides: BTreeMap<String, ScriptValue>,
    package_overrides: BTreeMap<String, ScriptValue>,
    declared_inputs: Vec<crate::style::InputDef>,
    removed_inputs: Vec<String>,
}

impl<'a> Evaluator<'a> {
    fn new(
        inputs: &HashMap<String, Value>,
        host: &'a dyn ScriptHost,
        limits: ScriptLimits,
    ) -> Self {
        let mut root_scope = HashMap::new();
        root_scope.insert("pi".to_string(), ScriptValue::Number(std::f64::consts::PI));
        for (k, v) in inputs {
            root_scope.insert(k.clone(), ScriptValue::from_json(v));
        }
        Self {
            scopes: vec![root_scope],
            functions: HashMap::new(),
            host,
            limits,
            steps: 0,
            depth: 0,
            logs: Vec::new(),
            node_overrides: HashMap::new(),
            added_nodes: Vec::new(),
            added_children: Vec::new(),
            removed_nodes: Vec::new(),
            doc_overrides: BTreeMap::new(),
            package_overrides: BTreeMap::new(),
            declared_inputs: Vec::new(),
            removed_inputs: Vec::new(),
        }
    }

    fn export_top_level_json(&self) -> HashMap<String, Value> {
        let mut out = HashMap::new();
        if let Some(root) = self.scopes.first() {
            for (k, v) in root {
                out.insert(k.clone(), v.to_json());
            }
        }
        out
    }

    fn tick(&mut self) -> Result<(), ScriptError> {
        self.steps += 1;
        if self.steps > self.limits.max_steps {
            return Err(ScriptError::runtime(format!(
                "Execution step limit exceeded ({})",
                self.limits.max_steps
            )));
        }
        Ok(())
    }

    fn enter_depth(&mut self) -> Result<(), ScriptError> {
        self.depth += 1;
        if self.depth > self.limits.max_depth {
            return Err(ScriptError::runtime(format!(
                "Expression/recursion depth limit exceeded ({})",
                self.limits.max_depth
            )));
        }
        Ok(())
    }

    fn leave_depth(&mut self) {
        self.depth = self.depth.saturating_sub(1);
    }

    fn lookup(&self, name: &str) -> Option<ScriptValue> {
        for scope in self.scopes.iter().rev() {
            if let Some(v) = scope.get(name) {
                return Some(v.clone());
            }
        }
        None
    }

    fn lookup_mut(&mut self, name: &str) -> Option<&mut ScriptValue> {
        for scope in self.scopes.iter_mut().rev() {
            if scope.contains_key(name) {
                return scope.get_mut(name);
            }
        }
        None
    }

    fn define_var(&mut self, name: String, value: ScriptValue) {
        if let Some(scope) = self.scopes.last_mut() {
            scope.insert(name, value);
        }
    }

    fn eval_program(&mut self, stmts: &[Stmt]) -> Result<ScriptValue, ScriptError> {
        // Hoist top-level `fn` declarations so functions can call each other cleanly.
        for stmt in stmts {
            if let Stmt::FnDecl { name, params, body } = stmt {
                self.functions.insert(
                    name.clone(),
                    UserFn {
                        params: params.clone(),
                        body: body.clone(),
                    },
                );
            }
        }
        let mut last = ScriptValue::Null;
        for stmt in stmts {
            match self.eval_stmt(stmt)? {
                Flow::None(v) => last = v,
                Flow::Return(v) => return Ok(v),
                Flow::Break => return Err(ScriptError::runtime("'break' used outside of a loop")),
                Flow::Continue => return Err(ScriptError::runtime("'continue' used outside of a loop")),
            }
        }
        Ok(last)
    }

    fn eval_program_entry(
        &mut self,
        stmts: &[Stmt],
        entry: &str,
    ) -> Result<ScriptValue, ScriptError> {
        let mut entry_body: Option<Vec<Stmt>> = None;
        for stmt in stmts {
            if let Stmt::FnDecl { name, params, body } = stmt {
                self.functions.insert(
                    name.clone(),
                    UserFn {
                        params: params.clone(),
                        body: body.clone(),
                    },
                );
                if name == entry {
                    entry_body = Some(body.clone());
                }
            }
        }
        let Some(body) = entry_body else {
            return Ok(ScriptValue::Null);
        };
        // Evaluasi deklarasi `var` top-level sebagai konstanta/variabel bersama
        for stmt in stmts {
            if matches!(stmt, Stmt::VarDecl { .. }) {
                self.eval_stmt(stmt)?;
            }
        }
        let mut last = ScriptValue::Null;
        for stmt in &body {
            match self.eval_stmt(stmt)? {
                Flow::None(v) => last = v,
                Flow::Return(v) => return Ok(v),
                Flow::Break => return Err(ScriptError::runtime("'break' used outside of a loop")),
                Flow::Continue => {
                    return Err(ScriptError::runtime("'continue' used outside of a loop"))
                }
            }
        }
        Ok(last)
    }

    fn eval_block(&mut self, stmts: &[Stmt]) -> Result<Flow, ScriptError> {
        self.scopes.push(HashMap::new());
        let mut last = ScriptValue::Null;
        let mut outcome = Flow::None(ScriptValue::Null);
        for stmt in stmts {
            match self.eval_stmt(stmt)? {
                Flow::None(v) => last = v,
                Flow::Break => {
                    outcome = Flow::Break;
                    break;
                }
                Flow::Continue => {
                    outcome = Flow::Continue;
                    break;
                }
                Flow::Return(v) => {
                    outcome = Flow::Return(v);
                    break;
                }
            }
        }
        self.scopes.pop();
        match outcome {
            Flow::None(_) => Ok(Flow::None(last)),
            other => Ok(other),
        }
    }

    fn eval_stmt(&mut self, stmt: &Stmt) -> Result<Flow, ScriptError> {
        self.tick()?;
        match stmt {
            Stmt::VarDecl { name, value } => {
                let v = self.eval_expr(value)?;
                self.define_var(name.clone(), v.clone());
                Ok(Flow::None(v))
            }
            Stmt::FnDecl { name, params, body } => {
                self.functions.insert(
                    name.clone(),
                    UserFn {
                        params: params.clone(),
                        body: body.clone(),
                    },
                );
                Ok(Flow::None(ScriptValue::Null))
            }
            Stmt::Assign { target, op, value } => {
                let rhs = self.eval_expr(value)?;
                self.apply_assignment(target, op, rhs.clone())?;
                Ok(Flow::None(rhs))
            }
            Stmt::Return(expr_opt) => {
                let v = match expr_opt {
                    Some(e) => self.eval_expr(e)?,
                    None => ScriptValue::Null,
                };
                Ok(Flow::Return(v))
            }
            Stmt::Break => Ok(Flow::Break),
            Stmt::Continue => Ok(Flow::Continue),
            Stmt::While { cond, body } => {
                let mut iters = 0usize;
                let mut last = ScriptValue::Null;
                while self.eval_expr(cond)?.is_truthy() {
                    iters += 1;
                    if iters > self.limits.max_loop_iters {
                        return Err(ScriptError::runtime(format!(
                            "Loop iteration limit exceeded ({})",
                            self.limits.max_loop_iters
                        )));
                    }
                    match self.eval_block(body)? {
                        Flow::None(v) => last = v,
                        Flow::Continue => continue,
                        Flow::Break => break,
                        Flow::Return(v) => return Ok(Flow::Return(v)),
                    }
                }
                Ok(Flow::None(last))
            }
            Stmt::ForIn {
                var_name,
                iterable,
                body,
            } => {
                let items: Vec<ScriptValue> = match iterable {
                    ForIterable::Range {
                        start,
                        end,
                        inclusive,
                    } => {
                        let s = self.eval_expr(start)?.as_f64().ok_or_else(|| {
                            ScriptError::runtime("Start of 'for' range must be a number")
                        })? as i64;
                        let e = self.eval_expr(end)?.as_f64().ok_or_else(|| {
                            ScriptError::runtime("End of 'for' range must be a number")
                        })? as i64;
                        let end_excl = if *inclusive { e + 1 } else { e };
                        let count = (end_excl - s).max(0) as usize;
                        if count > self.limits.max_loop_iters {
                            return Err(ScriptError::runtime(format!(
                                "Loop iteration limit exceeded ({})",
                                self.limits.max_loop_iters
                            )));
                        }
                        (s..end_excl).map(|n| ScriptValue::Number(n as f64)).collect()
                    }
                    ForIterable::Collection(expr) => match self.eval_expr(expr)? {
                        ScriptValue::List(list) => list,
                        ScriptValue::Map(map) => {
                            map.into_keys().map(ScriptValue::String).collect()
                        }
                        other => {
                            return Err(ScriptError::runtime(format!(
                                "'for ... in' loop only supports list, map, or range (got {})",
                                other.type_name()
                            )));
                        }
                    },
                };

                let mut last = ScriptValue::Null;
                for (iters, item) in items.into_iter().enumerate() {
                    if iters >= self.limits.max_loop_iters {
                        return Err(ScriptError::runtime(format!(
                            "Loop iteration limit exceeded ({})",
                            self.limits.max_loop_iters
                        )));
                    }
                    self.scopes.push(HashMap::new());
                    self.define_var(var_name.clone(), item);
                    let mut broke = false;
                    let mut ret_val = None;
                    for s in body {
                        match self.eval_stmt(s)? {
                            Flow::None(v) => last = v,
                            Flow::Continue => break,
                            Flow::Break => {
                                broke = true;
                                break;
                            }
                            Flow::Return(v) => {
                                ret_val = Some(v);
                                break;
                            }
                        }
                    }
                    self.scopes.pop();
                    if let Some(v) = ret_val {
                        return Ok(Flow::Return(v));
                    }
                    if broke {
                        break;
                    }
                }
                Ok(Flow::None(last))
            }
            Stmt::Expr(Expr::If {
                cond,
                then_block,
                else_block,
            }) => {
                if self.eval_expr(cond)?.is_truthy() {
                    self.eval_block(then_block)
                } else if let Some(eb) = else_block {
                    self.eval_block(eb)
                } else {
                    Ok(Flow::None(ScriptValue::Null))
                }
            }
            Stmt::Expr(expr) => {
                let v = self.eval_expr(expr)?;
                Ok(Flow::None(v))
            }
        }
    }

    fn apply_assignment(
        &mut self,
        target: &AssignTarget,
        op: &AssignOp,
        rhs: ScriptValue,
    ) -> Result<(), ScriptError> {
        match target {
            AssignTarget::Var(name) => {
                if let Some(existing) = self.lookup_mut(name) {
                    let new_val = compute_assign_op(existing, op, rhs)?;
                    *existing = new_val;
                } else if matches!(op, AssignOp::Assign) {
                    self.define_var(name.clone(), rhs);
                } else {
                    return Err(ScriptError::runtime(format!(
                        "Variable '{name}' is not defined"
                    )));
                }
                Ok(())
            }
            AssignTarget::Index { root, path } => {
                let mut eval_keys = Vec::with_capacity(path.len());
                for step in path {
                    match step {
                        PathStep::Field(f) => eval_keys.push(ScriptValue::String(f.clone())),
                        PathStep::Index(e) => eval_keys.push(self.eval_expr(e)?),
                    }
                }
                let root_val = self.lookup_mut(root).ok_or_else(|| {
                    ScriptError::runtime(format!("Variable '{root}' is not defined"))
                })?;
                assign_nested(root_val, &eval_keys, op, rhs)
            }
        }
    }

    fn eval_expr(&mut self, expr: &Expr) -> Result<ScriptValue, ScriptError> {
        self.tick()?;
        self.enter_depth()?;
        let res = self.eval_expr_inner(expr);
        self.leave_depth();
        res
    }

    fn eval_expr_inner(&mut self, expr: &Expr) -> Result<ScriptValue, ScriptError> {
        match expr {
            Expr::Literal(v) => Ok(v.clone()),
            Expr::Ident(name) => self.lookup(name).ok_or_else(|| {
                ScriptError::runtime(format!("Undefined variable: '{name}'"))
            }),
            Expr::List(items) => {
                let mut out = Vec::with_capacity(items.len());
                for item in items {
                    out.push(self.eval_expr(item)?);
                }
                Ok(ScriptValue::List(out))
            }
            Expr::Map(entries) => {
                let mut map = BTreeMap::new();
                for (k, v_expr) in entries {
                    let v = self.eval_expr(v_expr)?;
                    map.insert(k.clone(), v);
                }
                Ok(ScriptValue::Map(map))
            }
            Expr::Unary { op, expr } => {
                let v = self.eval_expr(expr)?;
                match op {
                    UnaryOp::Neg => match v {
                        ScriptValue::Number(n) => Ok(ScriptValue::Number(-n)),
                        other => Err(ScriptError::runtime(format!(
                            "Unary '-' only applies to number, got {}",
                            other.type_name()
                        ))),
                    },
                    UnaryOp::Not => Ok(ScriptValue::Bool(!v.is_truthy())),
                }
            }
            Expr::Binary { op, left, right } => {
                // Short-circuit logical ops
                match op {
                    BinOp::And => {
                        let l = self.eval_expr(left)?;
                        if !l.is_truthy() {
                            return Ok(ScriptValue::Bool(false));
                        }
                        let r = self.eval_expr(right)?;
                        return Ok(ScriptValue::Bool(r.is_truthy()));
                    }
                    BinOp::Or => {
                        let l = self.eval_expr(left)?;
                        if l.is_truthy() {
                            return Ok(ScriptValue::Bool(true));
                        }
                        let r = self.eval_expr(right)?;
                        return Ok(ScriptValue::Bool(r.is_truthy()));
                    }
                    _ => {}
                }
                let l = self.eval_expr(left)?;
                let r = self.eval_expr(right)?;
                eval_binary_op(*op, l, r)
            }
            Expr::If {
                cond,
                then_block,
                else_block,
            } => {
                if self.eval_expr(cond)?.is_truthy() {
                    match self.eval_block(then_block)? {
                        Flow::None(v) => Ok(v),
                        Flow::Return(v) => Ok(v),
                        Flow::Break | Flow::Continue => {
                            Err(ScriptError::runtime("break/continue is not valid inside an if expression"))
                        }
                    }
                } else if let Some(eb) = else_block {
                    match self.eval_block(eb)? {
                        Flow::None(v) => Ok(v),
                        Flow::Return(v) => Ok(v),
                        Flow::Break | Flow::Continue => {
                            Err(ScriptError::runtime("break/continue is not valid inside an else expression"))
                        }
                    }
                } else {
                    Ok(ScriptValue::Null)
                }
            }
            Expr::Member { object, field } => {
                if let Expr::Ident(ns) = object.as_ref() {
                    if ns == "rona" && self.lookup("rona").is_none() {
                        return self.access_rona_namespace(field);
                    }
                }
                let obj = self.eval_expr(object)?;
                match obj {
                    ScriptValue::Map(map) => Ok(map.get(field).cloned().unwrap_or(ScriptValue::Null)),
                    other => Err(ScriptError::runtime(format!(
                        "Cannot access field '.{field}' on type {}",
                        other.type_name()
                    ))),
                }
            }
            Expr::Index { object, index } => {
                let obj = self.eval_expr(object)?;
                let idx = self.eval_expr(index)?;
                match (obj, idx) {
                    (ScriptValue::List(list), ScriptValue::Number(n)) => {
                        let i = n as isize;
                        if i < 0 || (i as usize) >= list.len() {
                            Ok(ScriptValue::Null)
                        } else {
                            Ok(list[i as usize].clone())
                        }
                    }
                    (ScriptValue::Map(map), ScriptValue::String(k)) => {
                        Ok(map.get(&k).cloned().unwrap_or(ScriptValue::Null))
                    }
                    (o, i) => Err(ScriptError::runtime(format!(
                        "Index of type {} is not valid for type {}",
                        i.type_name(),
                        o.type_name()
                    ))),
                }
            }
            Expr::MethodCall {
                object,
                method,
                args,
            } => {
                if let Expr::Ident(ns) = object.as_ref() {
                    if ns == "rona" && self.lookup("rona").is_none() {
                        let mut eval_args = Vec::with_capacity(args.len());
                        for a in args {
                            eval_args.push(self.eval_expr(a)?);
                        }
                        return self.call_rona_api(method, &eval_args);
                    }
                }
                let recv = self.eval_expr(object)?;
                if let ScriptValue::Map(ref map) = recv {
                    let mut eval_args = Vec::with_capacity(args.len());
                    for a in args {
                        eval_args.push(self.eval_expr(a)?);
                    }
                    if let Some(ScriptValue::String(ns_name)) = map.get("__rona_ns__") {
                        return self.call_rona_namespace_method(ns_name, method, &eval_args);
                    }
                    if matches!(map.get("__rona_node__"), Some(ScriptValue::Bool(true))) {
                        if let Some(ScriptValue::String(node_id)) = map.get("id") {
                            return self.call_node_handle_method(node_id, method, &eval_args);
                        }
                    }
                    if matches!(map.get("__rona_input__"), Some(ScriptValue::Bool(true))) {
                        if let Some(ScriptValue::String(key)) = map.get("key") {
                            return self.call_input_handle_method(key, method, &eval_args);
                        }
                    }
                }
                Err(ScriptError::runtime(format!(
                    "Unknown method '.{method}()'"
                )))
            }
            Expr::Call { callee, args } => {
                // Special in-place mutator `push(list_var, val)`
                if callee == "push" {
                    if args.len() != 2 {
                        return Err(ScriptError::runtime("push() requires 2 arguments (list, item)"));
                    }
                    let item = self.eval_expr(&args[1])?;
                    if let Expr::Ident(var_name) = &args[0] {
                        if let Some(target) = self.lookup_mut(var_name) {
                            match target {
                                ScriptValue::List(list) => {
                                    list.push(item);
                                    return Ok(ScriptValue::List(list.clone()));
                                }
                                other => {
                                    return Err(ScriptError::runtime(format!(
                                        "push() only applies to list, got {}",
                                        other.type_name()
                                    )));
                                }
                            }
                        }
                    }
                    let mut list = match self.eval_expr(&args[0])? {
                        ScriptValue::List(l) => l,
                        other => {
                            return Err(ScriptError::runtime(format!(
                                "push() only applies to list, got {}",
                                other.type_name()
                            )));
                        }
                    };
                    list.push(item);
                    return Ok(ScriptValue::List(list));
                }

                let mut eval_args = Vec::with_capacity(args.len());
                for a in args {
                    eval_args.push(self.eval_expr(a)?);
                }

                if callee == "print" {
                    let line = eval_args
                        .iter()
                        .map(ScriptValue::to_pretty_string)
                        .collect::<Vec<_>>()
                        .join(" ");
                    self.logs.push(line.clone());
                    return Ok(ScriptValue::String(line));
                }

                if let Some(func) = self.functions.get(callee).cloned() {
                    return self.call_user_fn(callee, &func, eval_args);
                }
                call_builtin(callee, &eval_args)
            }
        }
    }

    fn call_user_fn(
        &mut self,
        name: &str,
        func: &UserFn,
        args: Vec<ScriptValue>,
    ) -> Result<ScriptValue, ScriptError> {
        if args.len() != func.params.len() {
            return Err(ScriptError::runtime(format!(
                "Function '{name}' expects {} argument(s), got {}",
                func.params.len(),
                args.len()
            )));
        }
        self.enter_depth()?;
        // Function scope sees top-level globals + its own local frame
        let mut local_frame = HashMap::new();
        for (p, v) in func.params.iter().zip(args.into_iter()) {
            local_frame.insert(p.clone(), v);
        }
        self.scopes.push(local_frame);
        let mut result = ScriptValue::Null;
        for stmt in &func.body {
            match self.eval_stmt(stmt)? {
                Flow::None(v) => result = v,
                Flow::Return(v) => {
                    result = v;
                    break;
                }
                Flow::Break => {
                    self.scopes.pop();
                    self.leave_depth();
                    return Err(ScriptError::runtime("'break' used outside of a loop"));
                }
                Flow::Continue => {
                    self.scopes.pop();
                    self.leave_depth();
                    return Err(ScriptError::runtime("'continue' used outside of a loop"));
                }
            }
        }
        self.scopes.pop();
        self.leave_depth();
        Ok(result)
    }

    fn is_removed_json_node(&self, val: &Value) -> bool {
        if self.removed_nodes.is_empty() {
            return false;
        }
        let id = val.get("id").and_then(Value::as_str).unwrap_or("");
        let name = val.get("name").and_then(Value::as_str).unwrap_or("");
        self.removed_nodes
            .iter()
            .any(|t| (!id.is_empty() && t == id) || (!name.is_empty() && t == name))
    }

    fn live_nodes_json(&self, kind_filter: Option<&str>) -> Vec<Value> {
        let mut out: Vec<Value> = self
            .host
            .nodes_json(kind_filter)
            .into_iter()
            .filter(|v| !self.is_removed_json_node(v))
            .map(|v| self.apply_live_overrides_to_json(v))
            .collect();
        for added in self.added_nodes.iter().chain(self.added_children.iter().map(|(_, c)| c)) {
            let mut refs = Vec::new();
            collect_rona_nodes(added, kind_filter, &mut refs);
            for node_ref in refs {
                let v = rona_node_to_script_json(node_ref);
                if !self.is_removed_json_node(&v) {
                    out.push(self.apply_live_overrides_to_json(v));
                }
            }
        }
        out
    }

    fn live_node_json(&self, id_or_name: &str) -> Option<Value> {
        for added in self
            .added_children
            .iter()
            .map(|(_, c)| c)
            .rev()
            .chain(self.added_nodes.iter().rev())
        {
            if let Some(found) = find_rona_node(added, id_or_name) {
                let v = rona_node_to_script_json(found);
                if !self.is_removed_json_node(&v) {
                    return Some(self.apply_live_overrides_to_json(v));
                }
            }
        }
        self.host
            .node_json(id_or_name)
            .filter(|v| !self.is_removed_json_node(v))
            .map(|v| self.apply_live_overrides_to_json(v))
    }

    fn apply_live_overrides_to_json(&self, mut val: Value) -> Value {
        let id = val
            .get("id")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let name = val
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        for key in [name.as_str(), id.as_str()] {
            if !key.is_empty() {
                if let Some(patch_map) = self.node_overrides.get(key) {
                    let normalized = Value::Object(script_map_to_json_map(patch_map));
                    crate::ops::json_deep_merge(&mut val, &normalized);
                }
            }
        }
        val
    }

    fn live_doc_value(&self) -> ScriptValue {
        let mut val = self.host.doc().to_script_value();
        if let ScriptValue::Map(ref mut map) = val {
            for (k, v) in &self.doc_overrides {
                map.insert(k.clone(), v.clone());
            }
        }
        val
    }

    fn live_package_value(&self) -> ScriptValue {
        let mut val = self.host.package().to_script_value();
        if let ScriptValue::Map(ref mut map) = val {
            for (k, v) in &self.package_overrides {
                map.insert(k.clone(), v.clone());
            }
        }
        val
    }

    fn make_node_handle(&self, v: Value) -> ScriptValue {
        match ScriptValue::from_json(&v) {
            ScriptValue::Map(mut m) => {
                m.insert("__rona_node__".to_string(), ScriptValue::Bool(true));
                ScriptValue::Map(m)
            }
            other => other,
        }
    }

    fn access_rona_namespace(&self, field: &str) -> Result<ScriptValue, ScriptError> {
        match field {
            "package" => Ok(self.live_package_value()),
            "doc" => Ok(self.live_doc_value()),
            "node" | "input" | "asset" => {
                let mut m = BTreeMap::new();
                m.insert("__rona_ns__".to_string(), ScriptValue::String(field.to_string()));
                Ok(ScriptValue::Map(m))
            }
            _ => Err(ScriptError::runtime(format!(
                "Unknown namespace rona.{field} (available: package, doc, node, input, asset)"
            ))),
        }
    }

    fn call_rona_api(
        &mut self,
        method: &str,
        args: &[ScriptValue],
    ) -> Result<ScriptValue, ScriptError> {
        match method {
            "node" => match args.first() {
                Some(ScriptValue::String(id_or_name)) => Ok(self
                    .live_node_json(id_or_name)
                    .map(|v| self.make_node_handle(v))
                    .unwrap_or(ScriptValue::Null)),
                _ => Err(ScriptError::runtime(
                    "rona.node(id_or_name) expects 1 string argument (use rona.node.list() for all nodes)",
                )),
            },
            "input" => match args.first() {
                Some(ScriptValue::String(key)) => {
                    let all = self.host.inputs();
                    let declared = self.declared_inputs.iter().find(|d| d.key == *key);
                    let val = all
                        .get(key)
                        .map(ScriptValue::from_json)
                        .or_else(|| declared.map(|d| ScriptValue::from_json(&d.default_value)))
                        .unwrap_or(ScriptValue::Null);
                    Ok(make_input_handle(key, val, declared))
                }
                _ => Err(ScriptError::runtime(
                    "rona.input(key) expects 1 string argument (use rona.input.list() for all inputs)",
                )),
            },
            "asset" => match args.first() {
                Some(ScriptValue::String(id_or_name)) => {
                    let all = self.host.assets(None);
                    let found = all
                        .iter()
                        .find(|a| a.id == *id_or_name || a.name == *id_or_name)
                        .or_else(|| {
                            all.iter()
                                .find(|a| a.name.eq_ignore_ascii_case(id_or_name))
                        });
                    Ok(found.map(|a| a.to_script_value()).unwrap_or(ScriptValue::Null))
                }
                _ => Err(ScriptError::runtime(
                    "rona.asset(id_or_name) expects 1 string argument (use rona.asset.list() for all assets)",
                )),
            },
            _ => Err(ScriptError::runtime(format!(
                "Unknown API rona.{method}() (available namespaces: package, doc, node, input, asset)"
            ))),
        }
    }

    fn call_rona_namespace_method(
        &mut self,
        ns: &str,
        method: &str,
        args: &[ScriptValue],
    ) -> Result<ScriptValue, ScriptError> {
        match (ns, method) {
            ("package", "set") => {
                let props = match args.first() {
                    Some(ScriptValue::Map(m)) => m.clone(),
                    _ => {
                        return Err(ScriptError::runtime(
                            "rona.package.set(props) expects a map argument",
                        ));
                    }
                };
                for (k, v) in props {
                    self.package_overrides.insert(k, v);
                }
                Ok(self.live_package_value())
            }
            ("doc", "set") => {
                let props = match args.first() {
                    Some(ScriptValue::Map(m)) => m.clone(),
                    _ => {
                        return Err(ScriptError::runtime(
                            "rona.doc.set(props) expects a map argument",
                        ));
                    }
                };
                for (k, v) in props {
                    self.doc_overrides.insert(k, v);
                }
                Ok(self.live_doc_value())
            }
            ("node", "list") => {
                let kind_filter = match args.first() {
                    None | Some(ScriptValue::Null) => None,
                    Some(ScriptValue::String(s)) => Some(s.as_str()),
                    Some(other) => {
                        return Err(ScriptError::runtime(format!(
                            "rona.node.list(kind?) expects string, got {}",
                            other.type_name()
                        )));
                    }
                };
                let items = self
                    .live_nodes_json(kind_filter)
                    .into_iter()
                    .map(|v| self.make_node_handle(v))
                    .collect();
                Ok(ScriptValue::List(items))
            }
            ("node", "add") => {
                let node = Self::parse_add_node_args("rona.node.add", args)?;
                let id_str = node.id.to_string();
                self.added_nodes.push(node);
                Ok(self
                    .live_node_json(&id_str)
                    .map(|v| self.make_node_handle(v))
                    .unwrap_or(ScriptValue::Null))
            }
            ("input", "add") => {
                let key = match args.first() {
                    Some(ScriptValue::String(k)) if !k.trim().is_empty() => k.clone(),
                    _ => {
                        return Err(ScriptError::runtime(
                            "rona.input.add(key, spec) expects a non-empty string key as first argument",
                        ));
                    }
                };
                let spec_arg = args.get(1).cloned().unwrap_or(ScriptValue::Map(BTreeMap::new()));
                let def = build_declared_input_def(&key, &spec_arg);
                self.removed_inputs.retain(|k| k != &key);
                if let Some(existing) = self.declared_inputs.iter_mut().find(|d| d.key == def.key) {
                    *existing = def.clone();
                } else {
                    self.declared_inputs.push(def.clone());
                }
                let all = self.host.inputs();
                let val = all
                    .get(&key)
                    .map(ScriptValue::from_json)
                    .unwrap_or_else(|| ScriptValue::from_json(&def.default_value));
                Ok(make_input_handle(&key, val, Some(&def)))
            }
            ("input", "list") => {
                let mut map = BTreeMap::new();
                for def in &self.declared_inputs {
                    map.insert(def.key.clone(), ScriptValue::from_json(&def.default_value));
                }
                for (k, v) in self.host.inputs() {
                    if !self.removed_inputs.iter().any(|rk| rk == &k) {
                        map.insert(k, ScriptValue::from_json(&v));
                    }
                }
                Ok(ScriptValue::Map(map))
            }
            ("asset", "list") => {
                let kind_filter = match args.first() {
                    None | Some(ScriptValue::Null) => None,
                    Some(ScriptValue::String(s)) => Some(s.as_str()),
                    Some(other) => {
                        return Err(ScriptError::runtime(format!(
                            "rona.asset.list(kind?) expects string, got {}",
                            other.type_name()
                        )));
                    }
                };
                let items = self
                    .host
                    .assets(kind_filter)
                    .into_iter()
                    .map(|a| a.to_script_value())
                    .collect();
                Ok(ScriptValue::List(items))
            }
            _ => Err(ScriptError::runtime(format!(
                "Unknown method '.{method}()' on rona.{ns}"
            ))),
        }
    }

    fn parse_add_node_args(caller: &str, args: &[ScriptValue]) -> Result<Rona, ScriptError> {
        match (args.first(), args.get(1)) {
            (Some(ScriptValue::Map(map)), None | Some(ScriptValue::Null)) => {
                build_node_from_schema_map(None, map)
            }
            (Some(ScriptValue::String(kind_str)), second) => {
                let props = match second {
                    Some(ScriptValue::Map(m)) => m.clone(),
                    None | Some(ScriptValue::Null) => BTreeMap::new(),
                    _ => {
                        return Err(ScriptError::runtime(format!(
                            "{caller}(type, props) expects map as argument 2"
                        )));
                    }
                };
                build_node_from_schema_map(Some(kind_str.as_str()), &props)
            }
            _ => Err(ScriptError::runtime(format!(
                "{caller}() expects (\"rect\", {{ ... }}) or ({{ body: {{ type: ... }}, ... }})"
            ))),
        }
    }

    fn call_node_handle_method(
        &mut self,
        node_id: &str,
        method: &str,
        args: &[ScriptValue],
    ) -> Result<ScriptValue, ScriptError> {
        match method {
            "set" => {
                let props = match args.first() {
                    Some(ScriptValue::Map(m)) => m.clone(),
                    _ => {
                        return Err(ScriptError::runtime(
                            "rona.node(id).set(props) expects a map argument",
                        ));
                    }
                };
                let entry = self.node_overrides.entry(node_id.to_string()).or_default();
                for (k, v) in props {
                    entry.insert(k, v);
                }
                Ok(self
                    .live_node_json(node_id)
                    .map(|v| self.make_node_handle(v))
                    .unwrap_or(ScriptValue::Null))
            }
            "remove" => {
                self.removed_nodes.push(node_id.to_string());
                Ok(ScriptValue::Bool(true))
            }
            "add" => {
                let child = Self::parse_add_node_args("rona.node(id).add", args)?;
                let child_id = child.id.to_string();
                self.added_children.push((node_id.to_string(), child));
                Ok(self
                    .live_node_json(&child_id)
                    .map(|v| self.make_node_handle(v))
                    .unwrap_or(ScriptValue::Null))
            }
            _ => Err(ScriptError::runtime(format!(
                "Unknown method '.{method}()' on rona.node(\"{node_id}\")"
            ))),
        }
    }

    fn call_input_handle_method(
        &mut self,
        key: &str,
        method: &str,
        args: &[ScriptValue],
    ) -> Result<ScriptValue, ScriptError> {
        match method {
            "set" => {
                let spec_arg = args.first().ok_or_else(|| {
                    ScriptError::runtime(
                        "rona.input(key).set() requires a spec object or default value",
                    )
                })?;
                let def = build_declared_input_def(key, spec_arg);
                self.removed_inputs.retain(|k| k != key);
                if let Some(existing) = self.declared_inputs.iter_mut().find(|d| d.key == def.key) {
                    *existing = def.clone();
                } else {
                    self.declared_inputs.push(def.clone());
                }
                let all = self.host.inputs();
                let val = all
                    .get(key)
                    .map(ScriptValue::from_json)
                    .unwrap_or_else(|| ScriptValue::from_json(&def.default_value));
                Ok(make_input_handle(key, val, Some(&def)))
            }
            "remove" => {
                self.declared_inputs.retain(|d| d.key != key);
                if !self.removed_inputs.iter().any(|k| k == key) {
                    self.removed_inputs.push(key.to_string());
                }
                Ok(ScriptValue::Bool(true))
            }
            _ => Err(ScriptError::runtime(format!(
                "Unknown method '.{method}()' on rona.input(\"{key}\")"
            ))),
        }
    }
}

fn input_kind_label(kind: &crate::style::InputKind) -> &'static str {
    match kind {
        crate::style::InputKind::Text => "text",
        crate::style::InputKind::RichText { .. } => "rich_text",
        crate::style::InputKind::Color => "color",
        crate::style::InputKind::Number { .. } => "number",
        crate::style::InputKind::Boolean => "boolean",
        crate::style::InputKind::Duration => "duration",
        crate::style::InputKind::Select { .. } => "select",
        crate::style::InputKind::Asset { .. } => "asset",
        crate::style::InputKind::Font => "font",
        crate::style::InputKind::Vec2 => "vec2",
        crate::style::InputKind::List { .. } => "list",
    }
}

fn make_input_handle(
    key: &str,
    val: ScriptValue,
    def: Option<&crate::style::InputDef>,
) -> ScriptValue {
    let mut handle = BTreeMap::new();
    handle.insert("__rona_input__".to_string(), ScriptValue::Bool(true));
    handle.insert("key".to_string(), ScriptValue::String(key.to_string()));
    handle.insert("value".to_string(), val);
    if let Some(d) = def {
        handle.insert("default".to_string(), ScriptValue::from_json(&d.default_value));
        handle.insert("label".to_string(), ScriptValue::String(d.label.clone()));
        handle.insert(
            "type".to_string(),
            ScriptValue::String(input_kind_label(&d.kind).to_string()),
        );
    } else {
        handle.insert("default".to_string(), ScriptValue::Null);
        handle.insert("label".to_string(), ScriptValue::String(title_case_key(key)));
        handle.insert("type".to_string(), ScriptValue::String("text".to_string()));
    }
    ScriptValue::Map(handle)
}

fn assign_nested(
    target: &mut ScriptValue,
    keys: &[ScriptValue],
    op: &AssignOp,
    rhs: ScriptValue,
) -> Result<(), ScriptError> {
    if keys.is_empty() {
        let new_val = compute_assign_op(target, op, rhs)?;
        *target = new_val;
        return Ok(());
    }
    let key = &keys[0];
    let rest = &keys[1..];
    match target {
        ScriptValue::List(list) => {
            let idx = key.as_f64().ok_or_else(|| {
                ScriptError::runtime("List index must be a number")
            })? as isize;
            if idx < 0 || (idx as usize) >= list.len() {
                return Err(ScriptError::runtime(format!(
                    "List index out of bounds: {idx}"
                )));
            }
            assign_nested(&mut list[idx as usize], rest, op, rhs)
        }
        ScriptValue::Map(map) => {
            let k = key.as_str().ok_or_else(|| {
                ScriptError::runtime("Map key must be a string")
            })?;
            if rest.is_empty() {
                let entry = map.entry(k.to_string()).or_insert(ScriptValue::Null);
                let new_val = compute_assign_op(entry, op, rhs)?;
                *entry = new_val;
                Ok(())
            } else {
                let child = map.get_mut(k).ok_or_else(|| {
                    ScriptError::runtime(format!("Map key '{k}' not found"))
                })?;
                assign_nested(child, rest, op, rhs)
            }
        }
        other => Err(ScriptError::runtime(format!(
            "Cannot index into type {}",
            other.type_name()
        ))),
    }
}

fn compute_assign_op(
    existing: &ScriptValue,
    op: &AssignOp,
    rhs: ScriptValue,
) -> Result<ScriptValue, ScriptError> {
    match op {
        AssignOp::Assign => Ok(rhs),
        AssignOp::AddAssign => eval_binary_op(BinOp::Add, existing.clone(), rhs),
        AssignOp::SubAssign => eval_binary_op(BinOp::Sub, existing.clone(), rhs),
        AssignOp::MulAssign => eval_binary_op(BinOp::Mul, existing.clone(), rhs),
        AssignOp::DivAssign => eval_binary_op(BinOp::Div, existing.clone(), rhs),
    }
}

fn eval_binary_op(
    op: BinOp,
    left: ScriptValue,
    right: ScriptValue,
) -> Result<ScriptValue, ScriptError> {
    match op {
        BinOp::Add => {
            if is_rich_text_value(&left) || is_rich_text_value(&right) {
                let mut combined = to_rich_span_list(left);
                combined.extend(to_rich_span_list(right));
                return Ok(ScriptValue::List(combined));
            }
            match (left, right) {
                (ScriptValue::Number(a), ScriptValue::Number(b)) => Ok(ScriptValue::Number(a + b)),
                (ScriptValue::String(a), b) => {
                    Ok(ScriptValue::String(format!("{a}{}", b.to_display_string())))
                }
                (a, ScriptValue::String(b)) => {
                    Ok(ScriptValue::String(format!("{}{b}", a.to_display_string())))
                }
                (ScriptValue::List(mut a), ScriptValue::List(b)) => {
                    a.extend(b);
                    Ok(ScriptValue::List(a))
                }
                (l, r) => Err(ScriptError::runtime(format!(
                    "Operator '+' does not support {} + {}",
                    l.type_name(),
                    r.type_name()
                ))),
            }
        }
        BinOp::Sub => num_bin_op("-", left, right, |a, b| Ok(a - b)),
        BinOp::Mul => num_bin_op("*", left, right, |a, b| Ok(a * b)),
        BinOp::Div => num_bin_op("/", left, right, |a, b| {
            if b == 0.0 {
                Err(ScriptError::runtime("Division by zero"))
            } else {
                Ok(a / b)
            }
        }),
        BinOp::Mod => num_bin_op("%", left, right, |a, b| {
            if b == 0.0 {
                Err(ScriptError::runtime("Modulo by zero"))
            } else {
                Ok(a % b)
            }
        }),
        BinOp::Eq => Ok(ScriptValue::Bool(left == right)),
        BinOp::Neq => Ok(ScriptValue::Bool(left != right)),
        BinOp::Lt => cmp_op("<", left, right, |o| o.is_lt()),
        BinOp::LtEq => cmp_op("<=", left, right, |o| o.is_le()),
        BinOp::Gt => cmp_op(">", left, right, |o| o.is_gt()),
        BinOp::GtEq => cmp_op(">=", left, right, |o| o.is_ge()),
        BinOp::And | BinOp::Or => unreachable!("ditangani short-circuit"),
    }
}

fn num_bin_op(
    sym: &str,
    left: ScriptValue,
    right: ScriptValue,
    f: impl FnOnce(f64, f64) -> Result<f64, ScriptError>,
) -> Result<ScriptValue, ScriptError> {
    match (left, right) {
        (ScriptValue::Number(a), ScriptValue::Number(b)) => Ok(ScriptValue::Number(f(a, b)?)),
        (l, r) => Err(ScriptError::runtime(format!(
            "Operator '{sym}' only supports number, got {} and {}",
            l.type_name(),
            r.type_name()
        ))),
    }
}

fn cmp_op(
    sym: &str,
    left: ScriptValue,
    right: ScriptValue,
    pred: impl FnOnce(std::cmp::Ordering) -> bool,
) -> Result<ScriptValue, ScriptError> {
    match (left, right) {
        (ScriptValue::Number(a), ScriptValue::Number(b)) => {
            let ord = a.partial_cmp(&b).unwrap_or(std::cmp::Ordering::Equal);
            Ok(ScriptValue::Bool(pred(ord)))
        }
        (ScriptValue::String(a), ScriptValue::String(b)) => Ok(ScriptValue::Bool(pred(a.cmp(&b)))),
        (l, r) => Err(ScriptError::runtime(format!(
            "Operator '{sym}' cannot compare {} and {}",
            l.type_name(),
            r.type_name()
        ))),
    }
}

// ---------------------------------------------------------------------------
// Built-in Functions
// ---------------------------------------------------------------------------

fn expect_num(args: &[ScriptValue], idx: usize, fn_name: &str) -> Result<f64, ScriptError> {
    args.get(idx)
        .and_then(ScriptValue::as_f64)
        .ok_or_else(|| ScriptError::runtime(format!("{fn_name}() expects number at argument {}", idx + 1)))
}

fn expect_str<'a>(args: &'a [ScriptValue], idx: usize, fn_name: &str) -> Result<&'a str, ScriptError> {
    args.get(idx)
        .and_then(ScriptValue::as_str)
        .ok_or_else(|| ScriptError::runtime(format!("{fn_name}() expects string at argument {}", idx + 1)))
}


fn is_span_map_entry(m: &BTreeMap<String, ScriptValue>) -> bool {
    if m.get("__rona_span").is_some_and(ScriptValue::is_truthy) {
        return true;
    }
    m.contains_key("text")
        && (m.contains_key("italic")
            || m.contains_key("underline")
            || m.contains_key("strikethrough")
            || m.contains_key("font_weight")
            || m.contains_key("fill")
            || m.contains_key("highlight")
            || m.contains_key("font_family")
            || m.contains_key("font_size"))
}

fn is_rich_span_list(items: &[ScriptValue]) -> bool {
    !items.is_empty()
        && items.iter().all(|v| match v {
            ScriptValue::Map(m) => is_span_map_entry(m),
            _ => false,
        })
}

fn is_rich_text_value(val: &ScriptValue) -> bool {
    match val {
        ScriptValue::List(items) => is_rich_span_list(items),
        ScriptValue::Map(m) => m.get("__rona_span").is_some_and(ScriptValue::is_truthy),
        _ => false,
    }
}

fn extract_span_plain_text(m: &BTreeMap<String, ScriptValue>) -> String {
    match m.get("text") {
        Some(ScriptValue::String(s)) => s.clone(),
        Some(ScriptValue::Map(bind)) => {
            if let Some(ScriptValue::String(s)) = bind.get("value") {
                s.clone()
            } else if let Some(ScriptValue::Map(inner)) = bind.get("value") {
                inner
                    .get("fallback")
                    .map(ScriptValue::to_display_string)
                    .unwrap_or_default()
            } else if let Some(fb) = bind.get("fallback") {
                fb.to_display_string()
            } else {
                String::new()
            }
        }
        Some(other) => other.to_display_string(),
        None => String::new(),
    }
}

fn set_span_map_text(m: &mut BTreeMap<String, ScriptValue>, new_txt: String) {
    if m.get("__rona_span").is_some_and(ScriptValue::is_truthy) {
        m.insert("text".to_string(), ScriptValue::String(new_txt));
    } else {
        let mut bind = BTreeMap::new();
        bind.insert("type".to_string(), ScriptValue::String("static".to_string()));
        bind.insert("value".to_string(), ScriptValue::String(new_txt));
        m.insert("text".to_string(), ScriptValue::Map(bind));
    }
}

fn make_bindable_solid_fill_value(hex: &str) -> ScriptValue {
    let v = serde_json::to_value(crate::Bindable::Static(crate::Paint::Solid(
        hex.to_string(),
    )))
    .unwrap_or(Value::Null);
    ScriptValue::from_json(&v)
}

fn to_rich_span_list(val: ScriptValue) -> Vec<ScriptValue> {
    match val {
        ScriptValue::List(items) if is_rich_span_list(&items) => items,
        ScriptValue::Map(m) if m.get("__rona_span").is_some_and(ScriptValue::is_truthy) => {
            vec![ScriptValue::Map(m)]
        }
        other => {
            let mut m = BTreeMap::new();
            m.insert("__rona_span".to_string(), ScriptValue::Bool(true));
            m.insert("text".to_string(), ScriptValue::String(other.to_display_string()));
            vec![ScriptValue::Map(m)]
        }
    }
}

fn transform_rich_text_value(
    val: Option<&ScriptValue>,
    f: impl Fn(&str) -> String,
) -> ScriptValue {
    let Some(v) = val else {
        return ScriptValue::String(String::new());
    };
    match v {
        ScriptValue::List(items) if is_rich_span_list(items) => {
            let mapped = items
                .iter()
                .map(|item| match item {
                    ScriptValue::Map(m) => {
                        let mut nm = m.clone();
                        let cur = extract_span_plain_text(&nm);
                        set_span_map_text(&mut nm, f(&cur));
                        ScriptValue::Map(nm)
                    }
                    other => other.clone(),
                })
                .collect();
            ScriptValue::List(mapped)
        }
        ScriptValue::Map(m) if m.get("__rona_span").is_some_and(ScriptValue::is_truthy) => {
            let mut nm = m.clone();
            let cur = extract_span_plain_text(&nm);
            set_span_map_text(&mut nm, f(&cur));
            ScriptValue::Map(nm)
        }
        other => ScriptValue::String(f(&other.to_display_string())),
    }
}

fn apply_style_to_value(
    val: Option<&ScriptValue>,
    mutate: impl Fn(&mut BTreeMap<String, ScriptValue>, bool),
) -> ScriptValue {
    if let Some(ScriptValue::List(items)) = val {
        if is_rich_span_list(items) {
            let mapped = items
                .iter()
                .map(|item| match item {
                    ScriptValue::Map(m) => {
                        let mut nm = m.clone();
                        let is_script_span = nm
                            .get("__rona_span")
                            .is_some_and(ScriptValue::is_truthy);
                        mutate(&mut nm, is_script_span);
                        ScriptValue::Map(nm)
                    }
                    other => other.clone(),
                })
                .collect();
            return ScriptValue::List(mapped);
        }
    }
    let mut m = into_span_map(val);
    mutate(&mut m, true);
    ScriptValue::Map(m)
}

fn into_span_map(val: Option<&ScriptValue>) -> BTreeMap<String, ScriptValue> {
    if let Some(ScriptValue::Map(existing)) = val {
        if existing.get("__rona_span").is_some_and(ScriptValue::is_truthy) {
            return existing.clone();
        }
    }
    let mut m = BTreeMap::new();
    m.insert("__rona_span".to_string(), ScriptValue::Bool(true));
    let txt = val.map(ScriptValue::to_display_string).unwrap_or_default();
    m.insert("text".to_string(), ScriptValue::String(txt));
    m
}

fn call_builtin(name: &str, args: &[ScriptValue]) -> Result<ScriptValue, ScriptError> {
    match name {
        // Math & Motion
        "sin" => Ok(ScriptValue::Number(expect_num(args, 0, "sin")?.sin())),
        "cos" => Ok(ScriptValue::Number(expect_num(args, 0, "cos")?.cos())),
        "tan" => Ok(ScriptValue::Number(expect_num(args, 0, "tan")?.tan())),
        "abs" => Ok(ScriptValue::Number(expect_num(args, 0, "abs")?.abs())),
        "sqrt" => Ok(ScriptValue::Number(expect_num(args, 0, "sqrt")?.sqrt())),
        "floor" => Ok(ScriptValue::Number(expect_num(args, 0, "floor")?.floor())),
        "ceil" => Ok(ScriptValue::Number(expect_num(args, 0, "ceil")?.ceil())),
        "round" => Ok(ScriptValue::Number(expect_num(args, 0, "round")?.round())),
        "pow" => {
            let a = expect_num(args, 0, "pow")?;
            let b = expect_num(args, 1, "pow")?;
            Ok(ScriptValue::Number(a.powf(b)))
        }
        "min" => {
            let a = expect_num(args, 0, "min")?;
            let b = expect_num(args, 1, "min")?;
            Ok(ScriptValue::Number(a.min(b)))
        }
        "max" => {
            let a = expect_num(args, 0, "max")?;
            let b = expect_num(args, 1, "max")?;
            Ok(ScriptValue::Number(a.max(b)))
        }
        "clamp" => {
            let v = expect_num(args, 0, "clamp")?;
            let lo = expect_num(args, 1, "clamp")?;
            let hi = expect_num(args, 2, "clamp")?;
            Ok(ScriptValue::Number(v.clamp(lo, hi)))
        }
        "lerp" => {
            let a = expect_num(args, 0, "lerp")?;
            let b = expect_num(args, 1, "lerp")?;
            let t = expect_num(args, 2, "lerp")?;
            Ok(ScriptValue::Number(a + (b - a) * t))
        }
        "remap" => {
            let v = expect_num(args, 0, "remap")?;
            let in_min = expect_num(args, 1, "remap")?;
            let in_max = expect_num(args, 2, "remap")?;
            let out_min = expect_num(args, 3, "remap")?;
            let out_max = expect_num(args, 4, "remap")?;
            let span = in_max - in_min;
            let t = if span.abs() < f64::EPSILON {
                0.0
            } else {
                (v - in_min) / span
            };
            Ok(ScriptValue::Number(out_min + (out_max - out_min) * t))
        }
        "ease_in" => {
            let t = expect_num(args, 0, "ease_in")?.clamp(0.0, 1.0);
            Ok(ScriptValue::Number(t * t * t))
        }
        "ease_out" => {
            let t = expect_num(args, 0, "ease_out")?.clamp(0.0, 1.0);
            let inv = 1.0 - t;
            Ok(ScriptValue::Number(1.0 - inv * inv * inv))
        }
        "ease_in_out" => {
            let t = expect_num(args, 0, "ease_in_out")?.clamp(0.0, 1.0);
            Ok(ScriptValue::Number(apply_easing(&EasingKind::EaseInOutCubic, t as f32) as f64))
        }
        "ease" => {
            let t = expect_num(args, 0, "ease")?.clamp(0.0, 1.0);
            let spec_val = args
                .get(1)
                .map(ScriptValue::to_json)
                .unwrap_or_else(|| Value::String("ease_in_out".to_string()));
            let kind: EasingKind = serde_json::from_value(spec_val.clone()).map_err(|_| {
                ScriptError::runtime(format!(
                    "Invalid EasingKind curve: {spec_val}"
                ))
            })?;
            Ok(ScriptValue::Number(apply_easing(&kind, t as f32) as f64))
        }
        "bezier" => {
            let t = expect_num(args, 0, "bezier")?.clamp(0.0, 1.0);
            let x1 = expect_num(args, 1, "bezier")? as f32;
            let y1 = expect_num(args, 2, "bezier")? as f32;
            let x2 = expect_num(args, 3, "bezier")? as f32;
            let y2 = expect_num(args, 4, "bezier")? as f32;
            Ok(ScriptValue::Number(apply_easing(
                &EasingKind::CubicBezier([x1, y1, x2, y2]),
                t as f32,
            ) as f64))
        }
        "spring" => {
            let t = expect_num(args, 0, "spring")?.clamp(0.0, 1.0);
            let kind = if args.len() >= 2 {
                let stiffness = expect_num(args, 1, "spring")? as f32;
                let damping = args.get(2).and_then(ScriptValue::as_f64).unwrap_or(14.0) as f32;
                let mass = args.get(3).and_then(ScriptValue::as_f64).unwrap_or(1.0) as f32;
                EasingKind::SpringPhysics {
                    stiffness,
                    damping,
                    mass,
                }
            } else {
                EasingKind::Spring
            };
            Ok(ScriptValue::Number(apply_easing(&kind, t as f32) as f64))
        }
        "steps" => {
            let t = expect_num(args, 0, "steps")?.clamp(0.0, 1.0);
            let count = expect_num(args, 1, "steps")?.max(1.0).round() as u32;
            let jump_start = args.get(2).and_then(ScriptValue::as_bool).unwrap_or(false);
            Ok(ScriptValue::Number(apply_easing(
                &EasingKind::Steps { count, jump_start },
                t as f32,
            ) as f64))
        }

        // String & Collection
        "len" => match args.first() {
            Some(v) if is_rich_text_value(v) => {
                Ok(ScriptValue::Number(v.to_display_string().chars().count() as f64))
            }
            Some(ScriptValue::String(s)) => Ok(ScriptValue::Number(s.chars().count() as f64)),
            Some(ScriptValue::List(l)) => Ok(ScriptValue::Number(l.len() as f64)),
            Some(ScriptValue::Map(m)) => Ok(ScriptValue::Number(m.len() as f64)),
            Some(other) => Err(ScriptError::runtime(format!(
                "len() does not support type {}",
                other.type_name()
            ))),
            None => Err(ScriptError::runtime("len() expects 1 argument")),
        },
        "upper" => Ok(transform_rich_text_value(args.first(), |s| crate::TextTransform::Uppercase.apply(s))),
        "lower" => Ok(transform_rich_text_value(args.first(), |s| crate::TextTransform::Lowercase.apply(s))),
        "title" => Ok(transform_rich_text_value(args.first(), |s| crate::TextTransform::TitleCase.apply(s))),
        "capitalize" => Ok(transform_rich_text_value(args.first(), |s| crate::TextTransform::Capitalize.apply(s))),
        "sentence" => Ok(transform_rich_text_value(args.first(), |s| crate::TextTransform::SentenceCase.apply(s))),
        "toggle_case" => Ok(transform_rich_text_value(args.first(), |s| crate::TextTransform::ToggleCase.apply(s))),
        "trim" => {
            if let Some(ScriptValue::List(items)) = args.first() {
                if is_rich_span_list(items) {
                    let mut out = items.clone();
                    if let Some(ScriptValue::Map(first)) = out.first_mut() {
                        let cur = extract_span_plain_text(first);
                        set_span_map_text(first, cur.trim_start().to_string());
                    }
                    if let Some(ScriptValue::Map(last)) = out.last_mut() {
                        let cur = extract_span_plain_text(last);
                        set_span_map_text(last, cur.trim_end().to_string());
                    }
                    return Ok(ScriptValue::List(out));
                }
            }
            Ok(transform_rich_text_value(args.first(), |s| s.trim().to_string()))
        }
        "replace" => {
            let from = expect_str(args, 1, "replace")?;
            let to = expect_str(args, 2, "replace")?;
            if let Some(v) = args.first() {
                if is_rich_text_value(v) {
                    return Ok(transform_rich_text_value(Some(v), |s| s.replace(from, to)));
                }
            }
            let s = expect_str(args, 0, "replace")?;
            Ok(ScriptValue::String(s.replace(from, to)))
        }
        "contains" => match (args.first(), args.get(1)) {
            (Some(v), Some(ScriptValue::String(sub))) if is_rich_text_value(v) => {
                Ok(ScriptValue::Bool(v.to_display_string().contains(sub.as_str())))
            }
            (Some(ScriptValue::String(s)), Some(ScriptValue::String(sub))) => {
                Ok(ScriptValue::Bool(s.contains(sub.as_str())))
            }
            (Some(ScriptValue::List(list)), Some(item)) => {
                Ok(ScriptValue::Bool(list.iter().any(|x| x == item)))
            }
            (Some(ScriptValue::Map(map)), Some(ScriptValue::String(k))) => {
                Ok(ScriptValue::Bool(map.contains_key(k)))
            }
            _ => Err(ScriptError::runtime(
                "contains() expects (string, string), (list, item), or (map, key)",
            )),
        },
        "join" => {
            let list = match args.first() {
                Some(ScriptValue::List(l)) => l,
                _ => return Err(ScriptError::runtime("join() expects list as argument 1")),
            };
            let sep = args.get(1).and_then(ScriptValue::as_str).unwrap_or(", ");
            let parts: Vec<String> = list.iter().map(ScriptValue::to_display_string).collect();
            Ok(ScriptValue::String(parts.join(sep)))
        }
        "keys" => match args.first() {
            Some(ScriptValue::Map(m)) => Ok(ScriptValue::List(
                m.keys().cloned().map(ScriptValue::String).collect(),
            )),
            _ => Err(ScriptError::runtime("keys() expects 1 map argument")),
        },
        "values" => match args.first() {
            Some(ScriptValue::Map(m)) => Ok(ScriptValue::List(m.values().cloned().collect())),
            _ => Err(ScriptError::runtime("values() expects 1 map argument")),
        },
        "format_num" => {
            let n = expect_num(args, 0, "format_num")?;
            let (decimals, thousand_sep, decimal_sep) = match args.get(1) {
                Some(ScriptValue::Number(d)) => {
                    let dec = Some((*d).round().clamp(0.0, 10.0) as usize);
                    let t_sep = args.get(2).and_then(ScriptValue::as_str).unwrap_or(".");
                    let default_d = if t_sep == "," { "." } else { "," };
                    let d_sep = args.get(3).and_then(ScriptValue::as_str).unwrap_or(default_d);
                    (dec, t_sep, d_sep)
                }
                Some(ScriptValue::String(t_sep)) => {
                    let default_d = if t_sep == "," { "." } else { "," };
                    let d_sep = args.get(2).and_then(ScriptValue::as_str).unwrap_or(default_d);
                    let dec = args
                        .get(3)
                        .and_then(ScriptValue::as_f64)
                        .map(|d| d.round().clamp(0.0, 10.0) as usize);
                    (dec, t_sep.as_str(), d_sep)
                }
                _ => (None, ".", ","),
            };
            Ok(ScriptValue::String(format_thousands(
                n,
                decimals,
                thousand_sep,
                decimal_sep,
            )))
        }

        // Type conversion
        "str" => Ok(ScriptValue::String(
            args.first()
                .map(ScriptValue::to_display_string)
                .unwrap_or_default(),
        )),
        "num" => match args.first() {
            Some(ScriptValue::Number(n)) => Ok(ScriptValue::Number(*n)),
            Some(ScriptValue::Bool(b)) => Ok(ScriptValue::Number(if *b { 1.0 } else { 0.0 })),
            Some(ScriptValue::String(s)) => s.trim().parse::<f64>().map(ScriptValue::Number).map_err(
                |_| ScriptError::runtime(format!("Cannot convert '{s}' to number")),
            ),
            _ => Err(ScriptError::runtime("num() expects number, string, or boolean")),
        },
        "bool" => Ok(ScriptValue::Bool(
            args.first().map(ScriptValue::is_truthy).unwrap_or(false),
        )),
        "type_of" => Ok(ScriptValue::String(
            args.first()
                .map(|v| v.type_name().to_string())
                .unwrap_or_else(|| "null".to_string()),
        )),

        // Color helpers
        "rgba" => {
            let r = expect_num(args, 0, "rgba")?.round().clamp(0.0, 255.0) as u8;
            let g = expect_num(args, 1, "rgba")?.round().clamp(0.0, 255.0) as u8;
            let b = expect_num(args, 2, "rgba")?.round().clamp(0.0, 255.0) as u8;
            let a_raw = args.get(3).and_then(ScriptValue::as_f64).unwrap_or(1.0);
            let a = if a_raw <= 1.0 {
                (a_raw.clamp(0.0, 1.0) * 255.0).round() as u8
            } else {
                a_raw.round().clamp(0.0, 255.0) as u8
            };
            Ok(ScriptValue::String(format_rgba_hex([r, g, b, a])))
        }
        "mix_color" => {
            let c1 = expect_str(args, 0, "mix_color")?;
            let c2 = expect_str(args, 1, "mix_color")?;
            let t = expect_num(args, 2, "mix_color")?.clamp(0.0, 1.0) as f32;
            Ok(ScriptValue::String(lerp_hex_color(c1, c2, t)))
        }
        "bold" => Ok(apply_style_to_value(args.first(), |m, is_script| {
            if is_script {
                m.insert("bold".to_string(), ScriptValue::Bool(true));
            } else {
                m.insert("font_weight".to_string(), ScriptValue::Number(700.0));
            }
        })),
        "italic" => Ok(apply_style_to_value(args.first(), |m, _| {
            m.insert("italic".to_string(), ScriptValue::Bool(true));
        })),
        "underline" => Ok(apply_style_to_value(args.first(), |m, _| {
            m.insert("underline".to_string(), ScriptValue::Bool(true));
        })),
        "strike" => Ok(apply_style_to_value(args.first(), |m, is_script| {
            let key = if is_script { "strike" } else { "strikethrough" };
            m.insert(key.to_string(), ScriptValue::Bool(true));
        })),
        "highlight" => {
            let bg = args
                .get(1)
                .and_then(|v| match v {
                    ScriptValue::String(s) if !s.trim().is_empty() => Some(s.clone()),
                    _ => None,
                })
                .unwrap_or_else(|| "#F59E0B55".to_string());
            Ok(apply_style_to_value(args.first(), |m, _| {
                m.insert("highlight".to_string(), ScriptValue::String(bg.clone()));
            }))
        }
        "text_color" => {
            let hex = expect_str(args, 1, "color")?.to_string();
            Ok(apply_style_to_value(args.first(), |m, is_script| {
                if is_script {
                    m.insert("color".to_string(), ScriptValue::String(hex.clone()));
                } else {
                    m.insert("fill".to_string(), make_bindable_solid_fill_value(&hex));
                }
            }))
        }
        "span" => {
            let opts_opt = match args.get(1) {
                Some(ScriptValue::Map(opts)) => Some(opts.clone()),
                _ => None,
            };
            Ok(apply_style_to_value(args.first(), |m, is_script| {
                if let Some(ref opts) = opts_opt {
                    for (k, v) in opts {
                        if k == "__rona_span" || k == "text" {
                            continue;
                        }
                        if !is_script {
                            match k.as_str() {
                                "bold" | "strong" if v.is_truthy() => {
                                    m.insert("font_weight".to_string(), ScriptValue::Number(700.0));
                                }
                                "weight" => {
                                    m.insert("font_weight".to_string(), v.clone());
                                }
                                "strike" => {
                                    m.insert("strikethrough".to_string(), v.clone());
                                }
                                "color" => {
                                    if let Some(hex) = v.as_str() {
                                        m.insert("fill".to_string(), make_bindable_solid_fill_value(hex));
                                    }
                                }
                                _ => {
                                    m.insert(k.clone(), v.clone());
                                }
                            }
                        } else {
                            m.insert(k.clone(), v.clone());
                        }
                    }
                }
            }))
        }

        // Date & Time
        "now" => Ok(naive_dt_to_map(Local::now().naive_local())),
        "format_date" => {
            let val = args
                .first()
                .ok_or_else(|| ScriptError::runtime("format_date() expects a date argument"))?;
            let dt = parse_script_datetime(val)?;
            let fmt = args
                .get(1)
                .and_then(ScriptValue::as_str)
                .unwrap_or("DD MMMM YYYY");
            let custom_names = match args.get(2) {
                Some(ScriptValue::Map(m)) => Some(m),
                _ => None,
            };
            Ok(ScriptValue::String(format_naive_datetime(
                dt,
                fmt,
                custom_names,
            )))
        }
        "format_time" => {
            let secs = expect_num(args, 0, "format_time")?.max(0.0).floor() as u64;
            let h = secs / 3600;
            let m = (secs % 3600) / 60;
            let sc = secs % 60;
            let out = if h > 0 {
                format!("{h:02}:{m:02}:{sc:02}")
            } else {
                format!("{m:02}:{sc:02}")
            };
            Ok(ScriptValue::String(out))
        }

        _ => Err(ScriptError::runtime(format!(
            "Unknown function: '{name}'"
        ))),
    }
}

fn format_thousands(
    n: f64,
    decimals: Option<usize>,
    thousand_sep: &str,
    decimal_sep: &str,
) -> String {
    if !n.is_finite() {
        return n.to_string();
    }
    let neg = n < 0.0;
    let abs = n.abs();

    let (int_digits, frac_digits) = match decimals {
        Some(0) => (format!("{:.0}", abs), String::new()),
        Some(d) => {
            let formatted = format!("{abs:.d$}");
            if let Some((i, f)) = formatted.split_once('.') {
                (i.to_string(), f.to_string())
            } else {
                (formatted, String::new())
            }
        }
        None => {
            let formatted = format!("{abs:.6}");
            if let Some((i, f)) = formatted.split_once('.') {
                let trimmed = f.trim_end_matches('0');
                (i.to_string(), trimmed.to_string())
            } else {
                (formatted, String::new())
            }
        }
    };

    let mut grouped = String::with_capacity(int_digits.len() + int_digits.len() / 3 * thousand_sep.len());
    for (idx, ch) in int_digits.chars().rev().enumerate() {
        if idx > 0 && idx % 3 == 0 {
            for sc in thousand_sep.chars().rev() {
                grouped.push(sc);
            }
        }
        grouped.push(ch);
    }
    let int_str: String = grouped.chars().rev().collect();
    let prefix = if neg && (int_str != "0" || !frac_digits.is_empty()) {
        "-"
    } else {
        ""
    };
    if frac_digits.is_empty() {
        format!("{prefix}{int_str}")
    } else {
        format!("{prefix}{int_str}{decimal_sep}{frac_digits}")
    }
}

fn naive_dt_to_map(dt: NaiveDateTime) -> ScriptValue {
    let mut map = BTreeMap::new();
    map.insert(
        "timestamp".to_string(),
        ScriptValue::Number(dt.and_utc().timestamp() as f64),
    );
    map.insert("year".to_string(), ScriptValue::Number(dt.year() as f64));
    map.insert("month".to_string(), ScriptValue::Number(dt.month() as f64));
    map.insert("day".to_string(), ScriptValue::Number(dt.day() as f64));
    map.insert("hour".to_string(), ScriptValue::Number(dt.hour() as f64));
    map.insert(
        "minute".to_string(),
        ScriptValue::Number(dt.minute() as f64),
    );
    map.insert(
        "second".to_string(),
        ScriptValue::Number(dt.second() as f64),
    );
    map.insert(
        "weekday".to_string(),
        ScriptValue::Number(dt.weekday().number_from_monday() as f64),
    );
    map.insert(
        "iso".to_string(),
        ScriptValue::String(dt.format("%Y-%m-%dT%H:%M:%S").to_string()),
    );
    ScriptValue::Map(map)
}

fn parse_script_datetime(val: &ScriptValue) -> Result<NaiveDateTime, ScriptError> {
    match val {
        ScriptValue::Number(ts) => Utc
            .timestamp_opt(*ts as i64, 0)
            .single()
            .map(|d| d.naive_utc())
            .ok_or_else(|| ScriptError::runtime(format!("Invalid timestamp: {ts}"))),
        ScriptValue::Map(map) => {
            if let Some(ScriptValue::Number(ts)) = map.get("timestamp") {
                return Utc
                    .timestamp_opt(*ts as i64, 0)
                    .single()
                    .map(|d| d.naive_utc())
                    .ok_or_else(|| ScriptError::runtime("Invalid timestamp in date map"));
            }
            if let Some(ScriptValue::String(iso)) = map.get("iso") {
                return parse_date_str(iso);
            }
            Err(ScriptError::runtime(
                "Date map must contain 'timestamp' or 'iso' field",
            ))
        }
        ScriptValue::String(s) => parse_date_str(s),
        other => Err(ScriptError::runtime(format!(
            "Date must be string, number (timestamp), or date map, got {}",
            other.type_name()
        ))),
    }
}

fn parse_date_str(raw: &str) -> Result<NaiveDateTime, ScriptError> {
    let s = raw.trim();
    if let Ok(rfc) = chrono::DateTime::parse_from_rfc3339(s) {
        return Ok(rfc.naive_local());
    }
    for fmt in [
        "%Y-%m-%dT%H:%M:%S",
        "%Y-%m-%d %H:%M:%S",
        "%Y-%m-%dT%H:%M",
        "%Y-%m-%d %H:%M",
        "%d/%m/%Y %H:%M:%S",
        "%d/%m/%Y %H:%M",
    ] {
        if let Ok(dt) = NaiveDateTime::parse_from_str(s, fmt) {
            return Ok(dt);
        }
    }
    for fmt in ["%Y-%m-%d", "%d/%m/%Y", "%d-%m-%Y"] {
        if let Ok(d) = NaiveDate::parse_from_str(s, fmt) {
            if let Some(dt) = d.and_hms_opt(0, 0, 0) {
                return Ok(dt);
            }
        }
    }
    Err(ScriptError::runtime(format!(
        "Unrecognized date format: '{s}' (use YYYY-MM-DD or YYYY-MM-DD HH:MM:SS)"
    )))
}

fn extract_name_at(
    custom: Option<&BTreeMap<String, ScriptValue>>,
    key: &str,
    idx: usize,
) -> Option<String> {
    let map = custom?;
    if let Some(ScriptValue::List(list)) = map.get(key) {
        if let Some(ScriptValue::String(s)) = list.get(idx) {
            return Some(s.clone());
        }
    }
    None
}

fn format_naive_datetime(
    dt: NaiveDateTime,
    fmt: &str,
    custom: Option<&BTreeMap<String, ScriptValue>>,
) -> String {
    if fmt.contains('%') {
        return dt.format(fmt).to_string();
    }
    const MONTHS_EN: [&str; 12] = [
        "January", "February", "March", "April", "May", "June",
        "July", "August", "September", "October", "November", "December",
    ];
    const DAYS_EN: [&str; 7] = [
        "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday",
    ];

    let m_idx = (dt.month().saturating_sub(1) as usize).min(11);
    let d_idx = (dt.weekday().num_days_from_monday() as usize).min(6);

    let short_map = custom.and_then(|m| {
        m.get("short")
            .or_else(|| m.get("shorts"))
            .and_then(|v| match v {
                ScriptValue::Map(sm) => Some(sm),
                _ => None,
            })
    });

    let month_full = extract_name_at(custom, "months", m_idx)
        .unwrap_or_else(|| MONTHS_EN[m_idx].to_string());
    let month_short = extract_name_at(short_map, "months", m_idx)
        .or_else(|| extract_name_at(custom, "months_short", m_idx))
        .unwrap_or_else(|| month_full.chars().take(3).collect());
    let day_full = extract_name_at(custom, "days", d_idx)
        .unwrap_or_else(|| DAYS_EN[d_idx].to_string());
    let day_short = extract_name_at(short_map, "days", d_idx)
        .or_else(|| extract_name_at(custom, "days_short", d_idx))
        .unwrap_or_else(|| day_full.chars().take(3).collect());

    let year = dt.year();
    let month = dt.month();
    let day = dt.day();
    let hour = dt.hour();
    let minute = dt.minute();
    let second = dt.second();

    let mut out = String::with_capacity(fmt.len() + 16);
    let bytes = fmt.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        let rest = &fmt[i..];
        if rest.starts_with("YYYY") {
            out.push_str(&format!("{year:04}"));
            i += 4;
        } else if rest.starts_with("YY") {
            out.push_str(&format!("{:02}", year.rem_euclid(100)));
            i += 2;
        } else if rest.starts_with("MMMM") {
            out.push_str(&month_full);
            i += 4;
        } else if rest.starts_with("MMM") {
            out.push_str(&month_short);
            i += 3;
        } else if rest.starts_with("MM") {
            out.push_str(&format!("{month:02}"));
            i += 2;
        } else if rest.starts_with("DDDD") {
            out.push_str(&day_full);
            i += 4;
        } else if rest.starts_with("DDD") {
            out.push_str(&day_short);
            i += 3;
        } else if rest.starts_with("DD") {
            out.push_str(&format!("{day:02}"));
            i += 2;
        } else if rest.starts_with("HH") {
            out.push_str(&format!("{hour:02}"));
            i += 2;
        } else if rest.starts_with("mm") {
            out.push_str(&format!("{minute:02}"));
            i += 2;
        } else if rest.starts_with("ss") {
            out.push_str(&format!("{second:02}"));
            i += 2;
        } else if rest.starts_with('M') {
            out.push_str(&month.to_string());
            i += 1;
        } else if rest.starts_with('D') {
            out.push_str(&day.to_string());
            i += 1;
        } else if rest.starts_with('H') {
            out.push_str(&hour.to_string());
            i += 1;
        } else if rest.starts_with('m') {
            out.push_str(&minute.to_string());
            i += 1;
        } else if rest.starts_with('s') {
            out.push_str(&second.to_string());
            i += 1;
        } else {
            let ch = rest.chars().next().unwrap();
            out.push(ch);
            i += ch.len_utf8();
        }
    }
    out
}

// ---------------------------------------------------------------------------
// Public Convenience Entrypoints
// ---------------------------------------------------------------------------

/// Mengeksekusi skrip Rona Mini DSL secara mandiri tanpa host dokumen.
pub fn eval_script(
    source: &str,
    inputs: &HashMap<String, Value>,
) -> Result<ScriptOutput, ScriptError> {
    eval_script_with_host(source, inputs, &EmptyScriptHost, ScriptLimits::default())
}

/// Mengeksekusi skrip Rona Mini DSL dengan `ScriptHost` (untuk API `rona.*`) dan `ScriptLimits`.
pub fn eval_script_with_host(
    source: &str,
    inputs: &HashMap<String, Value>,
    host: &dyn ScriptHost,
    limits: ScriptLimits,
) -> Result<ScriptOutput, ScriptError> {
    let program = ScriptProgram::parse(source)?;
    program.eval(inputs, host, limits)
}

/// Menjalankan fungsi entrypoint tertentu (`"main"` atau `"init"`) dari skrip Rona.
pub fn eval_script_entry_with_host(
    source: &str,
    entry: &str,
    inputs: &HashMap<String, Value>,
    host: &dyn ScriptHost,
    limits: ScriptLimits,
) -> Result<ScriptOutput, ScriptError> {
    let program = ScriptProgram::parse(source)?;
    program.eval_entry(entry, inputs, host, limits)
}

/// Hasil eksekusi satu-kali `fn init()` pada dokumen `Rona`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ScriptInitResult {
    pub ran: bool,
    pub already_initialized: bool,
    pub inputs_registered: usize,
    pub mutations_applied: bool,
    pub logs: Vec<String>,
}

fn run_script_init_impl(root: &mut Rona, force: bool) -> Result<ScriptInitResult, ScriptError> {
    if !force && root.script_initialized {
        return Ok(ScriptInitResult {
            already_initialized: true,
            ..Default::default()
        });
    }
    let Some(script_src) = root.script.clone() else {
        return Ok(ScriptInitResult::default());
    };
    if script_src.trim().is_empty() {
        return Ok(ScriptInitResult::default());
    }
    let program = ScriptProgram::parse(&script_src)?;
    if !program.has_fn("init") {
        return Ok(ScriptInitResult::default());
    }

    let dur = root
        .timing
        .duration
        .or_else(|| root.effective_duration())
        .unwrap_or(0.0);
    let mut env = HashMap::new();
    for inp in &root.inputs {
        env.insert(inp.key.clone(), inp.default_value.clone());
    }
    env.entry("t".to_string()).or_insert_with(|| Value::from(0.0));
    env.entry("duration".to_string())
        .or_insert_with(|| Value::from(dur));
    env.entry("progress".to_string())
        .or_insert_with(|| Value::from(0.0));

    let host = DocumentScriptHost::from_rona(root, dur, &env, &[]);
    let out = program.eval_entry("init", &env, &host, ScriptLimits::default())?;

    if !out.removed_inputs.is_empty() {
        root.inputs
            .retain(|i| !out.removed_inputs.iter().any(|rk| rk == &i.key));
    }
    let mut inputs_registered = 0usize;
    for def in out.declared_inputs {
        if let Some(existing) = root.inputs.iter_mut().find(|i| i.key == def.key) {
            *existing = def;
        } else {
            root.inputs.push(def);
        }
        inputs_registered += 1;
    }

    let muts = ScriptTreeMutations {
        overrides: out.node_overrides,
        added_nodes: out.added_nodes,
        added_children: out.added_children,
        removed_nodes: out.removed_nodes,
        doc_overrides: out.doc_overrides,
        package_overrides: out.package_overrides,
    };
    let mutations_applied = !muts.is_empty();
    if mutations_applied {
        apply_tree_mutations(root, &muts);
    }
    root.script_initialized = true;

    Ok(ScriptInitResult {
        ran: true,
        already_initialized: false,
        inputs_registered,
        mutations_applied,
        logs: out.logs,
    })
}

/// Menjalankan `fn init()` satu kali saat dokumen pertama kali dibuka.
/// Mutasi node dan deklarasi `rona.input(...)` di dalam `init()` disimpan permanen ke `root`.
pub fn run_script_init(root: &mut Rona) -> Result<ScriptInitResult, ScriptError> {
    run_script_init_impl(root, false)
}

/// Menjalankan ulang `fn init()` secara paksa (mis. saat pengguna mengedit & menjalankan skrip di editor).
pub fn run_script_init_force(root: &mut Rona) -> Result<ScriptInitResult, ScriptError> {
    run_script_init_impl(root, true)
}

/// Mengevaluasi satu ekspresi Rona Mini DSL secara mandiri.
pub fn eval_expr(
    source: &str,
    inputs: &HashMap<String, Value>,
) -> Result<ScriptValue, ScriptError> {
    eval_expr_with_host(source, inputs, &EmptyScriptHost, ScriptLimits::default())
}

/// Mengevaluasi satu ekspresi Rona Mini DSL dengan `ScriptHost`.
pub fn eval_expr_with_host(
    source: &str,
    inputs: &HashMap<String, Value>,
    host: &dyn ScriptHost,
    limits: ScriptLimits,
) -> Result<ScriptValue, ScriptError> {
    let program = ScriptProgram::parse_expr(source)?;
    Ok(program.eval(inputs, host, limits)?.value)
}


/// Menyiapkan variabel konteks bawaan (`t`, `duration`, `progress`) dan mengeksekusi
/// `root.script` (jika ada) secara fail-soft lalu menggabungkan variabel top-level ke `merged_inputs`.
#[derive(Default)]
pub(crate) struct ScriptTreeMutations {
    pub overrides: HashMap<String, BTreeMap<String, ScriptValue>>,
    pub added_nodes: Vec<Rona>,
    pub added_children: Vec<(String, Rona)>,
    pub removed_nodes: Vec<String>,
    pub doc_overrides: BTreeMap<String, ScriptValue>,
    pub package_overrides: BTreeMap<String, ScriptValue>,
}

impl ScriptTreeMutations {
    pub fn is_empty(&self) -> bool {
        self.overrides.is_empty()
            && self.added_nodes.is_empty()
            && self.added_children.is_empty()
            && self.removed_nodes.is_empty()
            && self.doc_overrides.is_empty()
            && self.package_overrides.is_empty()
    }
}

fn script_map_to_json_map(props: &BTreeMap<String, ScriptValue>) -> serde_json::Map<String, Value> {
    let mut out = serde_json::Map::new();
    for (k, v) in props {
        out.insert(k.clone(), v.to_json());
    }
    out
}

/// Membangun node `Rona` baru melalui satu pintu `crate::ops::create_node`.
fn build_node_from_schema_map(
    shortcut_body_type: Option<&str>,
    props: &BTreeMap<String, ScriptValue>,
) -> Result<Rona, ScriptError> {
    let patch_map = script_map_to_json_map(props);
    crate::ops::create_node(shortcut_body_type, &patch_map).map_err(ScriptError::runtime)
}

pub(crate) fn apply_root_script(
    root: &Rona,
    time: f64,
    duration: Option<f64>,
    merged_inputs: &mut HashMap<String, Value>,
    extra_script: Option<&str>,
) -> ScriptTreeMutations {
    let dur_val = duration.unwrap_or(0.0);
    let progress_val = if dur_val > 0.0 {
        (time / dur_val).clamp(0.0, 1.0)
    } else {
        0.0
    };
    merged_inputs
        .entry("t".to_string())
        .or_insert_with(|| Value::from(time));
    merged_inputs
        .entry("duration".to_string())
        .or_insert_with(|| Value::from(dur_val));
    merged_inputs
        .entry("progress".to_string())
        .or_insert_with(|| Value::from(progress_val));

    let script_opt = extra_script.or(root.script.as_deref());
    if let Some(script_src) = script_opt {
        if !script_src.trim().is_empty() {
            let has_render = ScriptProgram::parse(script_src)
                .ok()
                .is_some_and(|p| p.has_fn("render"));
            let host = DocumentScriptHost::from_rona(root, dur_val, merged_inputs, &[]);
            if has_render {
                if let Ok(out) = eval_script_entry_with_host(
                    script_src,
                    "render",
                    merged_inputs,
                    &host,
                    ScriptLimits::default(),
                ) {
                    for (k, v) in out.vars {
                        merged_inputs.insert(k, v);
                    }
                    return ScriptTreeMutations {
                        overrides: out.node_overrides,
                        added_nodes: out.added_nodes,
                        added_children: out.added_children,
                        removed_nodes: out.removed_nodes,
                        doc_overrides: out.doc_overrides,
                        package_overrides: out.package_overrides,
                    };
                }
            }
        }
    }
    ScriptTreeMutations::default()
}

/// Menerapkan override properti node hasil `rona.set(id_atau_nama, { ... })` lewat `serde`
/// JSON Merge Patch â€” hanya men-serialize node yang benar-benar disentuh (zero overhead untuk node lain)
/// dan otomatis mendukung 100% seluruh fitur `rona-core` (filter, shadow, mask, anim, layout, repeat, audio, dll.).
pub(crate) fn apply_node_overrides(
    node: &mut Rona,
    overrides: &HashMap<String, BTreeMap<String, ScriptValue>>,
) {
    let id_str = node.id.to_string();
    let matched = overrides.get(&id_str).or_else(|| overrides.get(&node.name));
    if let Some(props) = matched {
        let patch_map = script_map_to_json_map(props);
        let _ = crate::ops::apply_node_patch(node, &patch_map);
    }
    for child in &mut node.children {
        apply_node_overrides(child, overrides);
    }
}

pub(crate) fn apply_tree_mutations(root: &mut Rona, muts: &ScriptTreeMutations) {
    if !muts.doc_overrides.is_empty() {
        let canvas = root.canvas.get_or_insert_with(Default::default);
        if let Some(w) = muts.doc_overrides.get("width").and_then(ScriptValue::as_f64) {
            if w > 0.0 {
                canvas.width = w.round() as u32;
            }
        }
        if let Some(h) = muts.doc_overrides.get("height").and_then(ScriptValue::as_f64) {
            if h > 0.0 {
                canvas.height = h.round() as u32;
            }
        }
        if let Some(fps) = muts.doc_overrides.get("fps").and_then(ScriptValue::as_f64) {
            if fps > 0.0 {
                canvas.fps = fps.round() as u32;
            }
        }
        if let Some(bg) = muts.doc_overrides.get("background").and_then(ScriptValue::as_str) {
            canvas.background = if bg.is_empty() || bg.eq_ignore_ascii_case("transparent") {
                None
            } else {
                Some(crate::CanvasBackground::solid(bg))
            };
        }
        if let Some(dur) = muts.doc_overrides.get("duration").and_then(ScriptValue::as_f64) {
            if dur >= 0.0 {
                root.timing.duration = Some(dur);
            }
        }
        if let Some(title) = muts.doc_overrides.get("title").and_then(ScriptValue::as_str) {
            root.name = title.to_string();
        }
        // Sinkronkan canvas ke kontainer slot default pertama jika root adalah Project multi-bagian
        if root.kind == crate::RonaKind::Project {
            if let Some(page) = root
                .children
                .iter_mut()
                .find(|c| crate::ops::slot_of(c) == Some(crate::ops::SLOT_DEFAULT))
            {
                page.canvas = root.canvas.clone();
            }
        }
    }
    if !muts.package_overrides.is_empty() {
        let entry = root
            .extra
            .entry(crate::package::SCRIPT_PACKAGE_MANIFEST_KEY.to_string())
            .or_insert_with(|| Value::Object(serde_json::Map::new()));
        if !entry.is_object() {
            *entry = Value::Object(serde_json::Map::new());
        }
        if let Some(obj) = entry.as_object_mut() {
            for (k, v) in &muts.package_overrides {
                obj.insert(k.clone(), v.to_json());
            }
        }
        if let Some(name) = muts.package_overrides.get("name").and_then(ScriptValue::as_str) {
            root.name = name.to_string();
        }
        if let Some(kind_v) = muts.package_overrides.get("kind") {
            if let Ok(k) = serde_json::from_value::<crate::RonaKind>(kind_v.to_json()) {
                root.kind = k;
            }
        }
    }
    if !muts.overrides.is_empty() {
        apply_node_overrides(root, &muts.overrides);
    }
    if !muts.removed_nodes.is_empty() {
        crate::ops::remove_nodes_by_keys(root, &muts.removed_nodes);
    }
    if !muts.added_nodes.is_empty() {
        for mut n in muts.added_nodes.iter().cloned() {
            let id_s = n.id.to_string();
            if muts
                .removed_nodes
                .iter()
                .any(|t| t == &id_s || t == &n.name)
            {
                continue;
            }
            if !muts.overrides.is_empty() {
                apply_node_overrides(&mut n, &muts.overrides);
            }
            crate::ops::insert_node(root, n, None);
        }
    }
    if !muts.added_children.is_empty() {
        for (parent_key, mut child) in muts.added_children.iter().cloned() {
            let id_s = child.id.to_string();
            if muts
                .removed_nodes
                .iter()
                .any(|t| t == &id_s || t == &child.name)
            {
                continue;
            }
            if !muts.overrides.is_empty() {
                apply_node_overrides(&mut child, &muts.overrides);
            }
            crate::ops::insert_node(root, child, Some(&parent_key));
        }
    }
}

pub(crate) fn eval_template_expr(expr: &str, inputs: &HashMap<String, Value>) -> Option<String> {
    eval_expr(expr, inputs).ok().map(|v| v.to_display_string())
}

pub(crate) fn eval_template_expr_value(expr: &str, inputs: &HashMap<String, Value>) -> Option<Value> {
    eval_expr(expr, inputs).ok().map(|v| v.to_json())
}

pub(crate) fn eval_binding_f32(expr: &str, inputs: &HashMap<String, Value>) -> Option<f32> {
    eval_expr(expr, inputs)
        .ok()
        .and_then(|v| v.as_f64())
        .map(|n| n as f32)
}

pub(crate) fn eval_binding_bool(expr: &str, inputs: &HashMap<String, Value>) -> Option<bool> {
    eval_expr(expr, inputs).ok().and_then(|v| v.as_bool())
}

/// Entrypoint JSON-in / JSON-out lintas bahasa (WASM/JS, Flutter/Dart FFI, Kotlin JNI, Swift)
/// untuk mengeksekusi Rona Mini DSL terhadap dokumen `Rona` JSON dan mengembalikan hasil
/// lengkap (`ok`, `vars`, `logs`, `node_overrides`, `doc`, `error`) sebagai string JSON.
pub fn execute_rona_script_json(
    doc_json: &str,
    script: &str,
    inputs_json: &str,
    time: f64,
) -> String {
    let mut root: Rona = match serde_json::from_str(doc_json) {
        Ok(r) => r,
        Err(e) => {
            return serde_json::json!({
                "ok": false,
                "error": format!("Invalid Rona JSON document: {e}")
            })
            .to_string();
        }
    };
    let mut inputs: HashMap<String, Value> = if inputs_json.trim().is_empty() {
        HashMap::new()
    } else {
        match serde_json::from_str(inputs_json) {
            Ok(m) => m,
            Err(e) => {
                return serde_json::json!({
                    "ok": false,
                    "error": format!("Invalid inputs JSON: {e}")
                })
                .to_string();
            }
        }
    };

    let dur = root
        .timing
        .duration
        .or_else(|| root.effective_duration())
        .unwrap_or(0.0);
    let progress = if dur > 0.0 {
        (time / dur).clamp(0.0, 1.0)
    } else {
        0.0
    };
    inputs.entry("t".to_string()).or_insert_with(|| Value::from(time));
    inputs
        .entry("duration".to_string())
        .or_insert_with(|| Value::from(dur));
    inputs
        .entry("progress".to_string())
        .or_insert_with(|| Value::from(progress));

    if !root.script_initialized {
        root.script = Some(script.to_string());
        if let Err(err) = run_script_init(&mut root) {
            return serde_json::json!({
                "ok": false,
                "error": err.to_string(),
                "line": err.line,
                "col": err.col
            })
            .to_string();
        }
        for inp in &root.inputs {
            inputs
                .entry(inp.key.clone())
                .or_insert_with(|| inp.default_value.clone());
        }
    }
    let host = DocumentScriptHost::from_rona(&root, dur, &inputs, &[]);
    match eval_script_entry_with_host(script, "render", &inputs, &host, ScriptLimits::default()) {
        Ok(out) => {
            let muts = ScriptTreeMutations {
                overrides: out.node_overrides.clone(),
                added_nodes: out.added_nodes,
                added_children: out.added_children,
                removed_nodes: out.removed_nodes,
                doc_overrides: out.doc_overrides,
                package_overrides: out.package_overrides,
            };
            if !muts.is_empty() {
                apply_tree_mutations(&mut root, &muts);
            }
            let overrides_json: HashMap<String, serde_json::Map<String, Value>> = out
                .node_overrides
                .into_iter()
                .map(|(k, props)| {
                    let map = props
                        .into_iter()
                        .map(|(pk, pv)| (pk, pv.to_json()))
                        .collect();
                    (k, map)
                })
                .collect();
            serde_json::json!({
                "ok": true,
                "vars": out.vars,
                "logs": out.logs,
                "node_overrides": overrides_json,
                "doc": root
            })
            .to_string()
        }
        Err(err) => serde_json::json!({
            "ok": false,
            "error": err.to_string(),
            "line": err.line,
            "col": err.col
        })
        .to_string(),
    }
}


/// Item autocomplete dinamis yang disediakan langsung oleh `rona-core` (single source of truth
/// untuk editor di `rona-app`, WASM/JS, maupun klien native lainnya).
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ScriptCompletionSpec {
    pub name: String,
    pub signature: String,
    pub insert: String,
    pub kind: String,
    pub description: String,
}

/// Mengembalikan katalog lengkap keyword, konteks, API `rona.*`, dan fungsi bawaan langsung dari `rona-core`.

fn looks_like_hex_color(s: &str) -> bool {
    let t = s.trim();
    if let Some(hex) = t.strip_prefix('#') {
        matches!(hex.len(), 3 | 6 | 8) && hex.chars().all(|c| c.is_ascii_hexdigit())
    } else {
        false
    }
}

fn title_case_key(key: &str) -> String {
    key.split(['_', '-', '.'])
        .filter(|p| !p.is_empty())
        .map(|w| {
            let mut ch = w.chars();
            match ch.next() {
                Some(first) => first.to_uppercase().collect::<String>() + ch.as_str(),
                None => String::new(),
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

fn infer_input_kind_from_value(v: &ScriptValue) -> crate::style::InputKind {
    match v {
        ScriptValue::Bool(_) => crate::style::InputKind::Boolean,
        ScriptValue::Number(n) => {
            let abs = n.abs();
            let (min, max) = if abs <= 1.0 {
                (0.0, 10.0)
            } else if abs <= 100.0 {
                (0.0, 200.0)
            } else {
                (-abs * 2.0, abs * 2.0)
            };
            crate::style::InputKind::Number {
                min,
                max,
                step: 0.1,
            }
        }
        ScriptValue::String(s) if looks_like_hex_color(s) => crate::style::InputKind::Color,
        _ => crate::style::InputKind::Text,
    }
}

fn parse_asset_kinds(m: &BTreeMap<String, ScriptValue>) -> Vec<String> {
    let mut out = Vec::new();
    let mut push_kind = |raw: &str| {
        let low = raw.trim().to_ascii_lowercase();
        let norm = match low.as_str() {
            "image" | "img" | "photo" => "image",
            "video" | "vid" => "video",
            "audio" | "sound" | "music" => "audio",
            "font" => "font",
            _ => return,
        };
        if !out.iter().any(|k: &String| k == norm) {
            out.push(norm.to_string());
        }
    };
    if let Some(v) = m.get("kinds") {
        match v {
            ScriptValue::List(items) => {
                for it in items {
                    push_kind(&it.to_display_string());
                }
            }
            ScriptValue::String(s) => {
                for part in s.split(',') {
                    push_kind(part);
                }
            }
            _ => {}
        }
    } else if m.contains_key("type") {
        if let Some(ScriptValue::String(s)) = m.get("kind") {
            push_kind(s);
        }
    }
    out
}

fn build_declared_input_def(key: &str, spec: &ScriptValue) -> crate::style::InputDef {
    let default_label = title_case_key(key);
    if let ScriptValue::Map(m) = spec {
        let label = m
            .get("label")
            .and_then(|v| match v {
                ScriptValue::String(s) if !s.trim().is_empty() => Some(s.clone()),
                _ => None,
            })
            .unwrap_or(default_label);
        let group = m.get("group").and_then(|v| match v {
            ScriptValue::String(s) if !s.trim().is_empty() => Some(s.clone()),
            _ => None,
        });
        let description = m.get("description").and_then(|v| match v {
            ScriptValue::String(s) if !s.trim().is_empty() => Some(s.clone()),
            _ => None,
        });
        let def_sv = m
            .get("default")
            .or_else(|| m.get("default_value"))
            .cloned()
            .unwrap_or(ScriptValue::Null);
        let type_str = m
            .get("type")
            .or_else(|| m.get("kind"))
            .and_then(|v| match v {
                ScriptValue::String(s) => Some(s.to_ascii_lowercase()),
                _ => None,
            });
        let kind = match type_str.as_deref() {
            Some("color") => crate::style::InputKind::Color,
            Some("bool" | "boolean") => crate::style::InputKind::Boolean,
            Some("duration") => crate::style::InputKind::Duration,
            Some("asset" | "media") => crate::style::InputKind::Asset {
                kinds: parse_asset_kinds(m),
            },
            Some("image") => {
                let explicit = parse_asset_kinds(m);
                crate::style::InputKind::Asset {
                    kinds: if explicit.is_empty() {
                        vec!["image".to_string()]
                    } else {
                        explicit
                    },
                }
            }
            Some("video") => {
                let explicit = parse_asset_kinds(m);
                crate::style::InputKind::Asset {
                    kinds: if explicit.is_empty() {
                        vec!["video".to_string()]
                    } else {
                        explicit
                    },
                }
            }
            Some("audio") => {
                let explicit = parse_asset_kinds(m);
                crate::style::InputKind::Asset {
                    kinds: if explicit.is_empty() {
                        vec!["audio".to_string()]
                    } else {
                        explicit
                    },
                }
            }
            Some("font") => crate::style::InputKind::Font,
            Some("rich_text" | "richtext") => crate::style::InputKind::RichText {
                features: crate::style::RichTextFeatures::default(),
            },
            Some("vec2") => crate::style::InputKind::Vec2,
            Some("list") => crate::style::InputKind::List {
                item_fields: Vec::new(),
            },
            Some("select") => {
                let options = m
                    .get("options")
                    .and_then(|v| match v {
                        ScriptValue::List(items) => Some(
                            items
                                .iter()
                                .map(ScriptValue::to_display_string)
                                .collect::<Vec<_>>(),
                        ),
                        _ => None,
                    })
                    .unwrap_or_default();
                crate::style::InputKind::Select { options }
            }
            Some("number" | "float" | "int") => {
                let min = m.get("min").and_then(ScriptValue::as_f64).unwrap_or(0.0);
                let max = m.get("max").and_then(ScriptValue::as_f64).unwrap_or(100.0);
                let step = m.get("step").and_then(ScriptValue::as_f64).unwrap_or(0.1);
                crate::style::InputKind::Number { min, max, step }
            }
            Some("text" | "string") => crate::style::InputKind::Text,
            _ => {
                if let Some(ScriptValue::List(items)) = m.get("options") {
                    crate::style::InputKind::Select {
                        options: items.iter().map(ScriptValue::to_display_string).collect(),
                    }
                } else if m.contains_key("min") || m.contains_key("max") {
                    let min = m.get("min").and_then(ScriptValue::as_f64).unwrap_or(0.0);
                    let max = m.get("max").and_then(ScriptValue::as_f64).unwrap_or(100.0);
                    let step = m.get("step").and_then(ScriptValue::as_f64).unwrap_or(0.1);
                    crate::style::InputKind::Number { min, max, step }
                } else {
                    infer_input_kind_from_value(&def_sv)
                }
            }
        };
        let default_value = if matches!(def_sv, ScriptValue::Null) {
            match &kind {
                crate::style::InputKind::Number { min, .. } => Value::from(*min),
                crate::style::InputKind::Boolean => Value::from(false),
                crate::style::InputKind::Color => Value::from("#FFFFFF"),
                crate::style::InputKind::Select { options } => {
                    Value::from(options.first().cloned().unwrap_or_default())
                }
                crate::style::InputKind::Duration => Value::from(1.0),
                _ => Value::from(""),
            }
        } else {
            def_sv.to_json()
        };
        crate::style::InputDef {
            key: key.to_string(),
            label,
            kind,
            default_value,
            group,
            description,
        }
    } else {
        crate::style::InputDef {
            key: key.to_string(),
            label: default_label,
            kind: infer_input_kind_from_value(spec),
            default_value: spec.to_json(),
            group: None,
            description: None,
        }
    }
}

/// Mengekstrak daftar `InputDef` virtual yang dideklarasikan skrip (`rona.input("key", ...)`).
/// Tidak mengubah `root.inputs`; jika baris `rona.input` dihapus dari skrip, input otomatis hilang.
pub fn extract_script_declared_inputs(
    root: &Rona,
    extra_script: Option<&str>,
) -> Vec<crate::style::InputDef> {
    extract_script_declared_inputs_with_values(root, extra_script, &HashMap::new())
}

/// Mengekstrak daftar `InputDef` virtual yang dideklarasikan skrip (`rona.input.add(...)`)
/// dari `fn init()` dan `fn render()` secara berurutan dengan memperhitungkan nilai input live (`input_overrides`),
/// sehingga input dinamis (mis. di dalam `for` atau `if` pada `fn render()`) ikut reaktif saat nilai input berubah.
pub fn extract_script_declared_inputs_with_values(
    root: &Rona,
    extra_script: Option<&str>,
    input_overrides: &HashMap<String, Value>,
) -> Vec<crate::style::InputDef> {
    let mut out_defs: Vec<crate::style::InputDef> = Vec::new();
    let scripts = [extra_script, root.script.as_deref()];
    let mut env = HashMap::new();
    for inp in &root.inputs {
        env.insert(inp.key.clone(), inp.default_value.clone());
    }
    for (k, v) in input_overrides {
        env.insert(k.clone(), v.clone());
    }
    env.entry("t".to_string()).or_insert_with(|| Value::from(0.0));
    env.entry("duration".to_string()).or_insert_with(|| Value::from(0.0));
    env.entry("progress".to_string()).or_insert_with(|| Value::from(0.0));

    let apply_output = |res: ScriptOutput,
                        out_defs: &mut Vec<crate::style::InputDef>,
                        env: &mut HashMap<String, Value>| {
        if !res.removed_inputs.is_empty() {
            out_defs.retain(|d| !res.removed_inputs.iter().any(|rk| rk == &d.key));
        }
        for def in res.declared_inputs {
            env.entry(def.key.clone())
                .or_insert_with(|| def.default_value.clone());
            if let Some(existing) = out_defs.iter_mut().find(|d| d.key == def.key) {
                *existing = def;
            } else {
                out_defs.push(def);
            }
        }
    };

    for src_opt in scripts {
        let Some(src) = src_opt.map(str::trim).filter(|s| !s.is_empty()) else {
            continue;
        };
        if let Ok(prog) = ScriptProgram::parse(src) {
            if prog.has_fn("init") {
                let host = DocumentScriptHost::from_rona(root, 0.0, &env, &[]);
                if let Ok(res) = prog.eval_entry("init", &env, &host, ScriptLimits::default()) {
                    apply_output(res, &mut out_defs, &mut env);
                }
            }
            if prog.has_fn("render") {
                let host = DocumentScriptHost::from_rona(root, 0.0, &env, &[]);
                if let Ok(res) = prog.eval_entry("render", &env, &host, ScriptLimits::default()) {
                    apply_output(res, &mut out_defs, &mut env);
                }
            }
        }
    }
    out_defs
}

pub fn script_completion_catalog() -> Vec<ScriptCompletionSpec> {
    let mut out = Vec::new();
    let push = |out: &mut Vec<ScriptCompletionSpec>, name: &str, sig: &str, ins: &str, kind: &str, desc: &str| {
        out.push(ScriptCompletionSpec {
            name: name.to_string(),
            signature: sig.to_string(),
            insert: ins.to_string(),
            kind: kind.to_string(),
            description: desc.to_string(),
        });
    };

    // API 5 Namespace Inti `rona.*`
    for &(name, sig, ins, desc) in &[
        ("rona.package", "rona.package.set({ name, author, targets })", "rona.package.", "Manifest & metadata paket .rona"),
        ("rona.doc", "rona.doc.set({ width, height, fps, background })", "rona.doc.", "Properti kanvas & timeline dokumen"),
        ("rona.node", "rona.node(\"id\").set({ ... }) / rona.node.add(...)", "rona.node", "Akses handle node, tambah, atau daftar node"),
        ("rona.input", "rona.input.add(\"key\", {...}) / rona.input(\"key\").value", "rona.input", "Skema & nilai input dokumen (.add, .list, .value, .set, .remove)"),
        ("rona.asset", "rona.asset(\"nama\") / rona.asset.list(kind?)", "rona.asset", "Aset proyek ter-import (image, video, audio, font)"),
    ] {
        push(&mut out, name, sig, ins, "A", desc);
    }

    // Context globals
    for &(name, ins, desc) in &[
        ("t", "t", "Waktu playhead (detik)"),
        ("duration", "duration", "Durasi dokumen (detik)"),
        ("progress", "progress", "Progres animasi (0..1)"),
        ("pi", "pi", "Konstanta matematika Pi (3.14159...)"),
        ("rona", "rona.", "Namespace API Rona"),
    ] {
        push(&mut out, name, name, ins, "V", desc);
    }

    // Built-in functions
    for &(name, sig, desc) in &[
        ("print", "print(a, ...)", "Cetak nilai ke konsol"),
        ("ease", "ease(t, \"ease_out_back\")", "Seluruh kurva EasingKind Rona"),
        ("bezier", "bezier(t, x1, y1, x2, y2)", "Kurva Cubic Bezier"),
        ("spring", "spring(t, stiffness?, damping?, mass?)", "Kurva fisika pegas"),
        ("steps", "steps(t, count, jump_start?)", "Kurva langkah diskrit"),
        ("format_num", "format_num(n, dec?, sep?, dec_sep?)", "Format angka fleksibel"),
        ("now", "now()", "Tanggal & jam lokal"),
        ("format_date", "format_date(val, fmt?, names?)", "Format tanggal (EN / map kustom)"),
        ("format_time", "format_time(detik)", "Format durasi ke MM:SS"),
        ("clamp", "clamp(v, lo, hi)", "Batasi nilai lo..hi"),
        ("lerp", "lerp(a, b, t)", "Interpolasi linear"),
        ("remap", "remap(v, i0, i1, o0, o1)", "Petakan rentang nilai"),
        ("sin", "sin(x)", "Sinus"),
        ("cos", "cos(x)", "Kosinus"),
        ("tan", "tan(x)", "Tangen"),
        ("abs", "abs(x)", "Nilai mutlak"),
        ("sqrt", "sqrt(x)", "Akar kuadrat"),
        ("pow", "pow(a, b)", "Pangkat a^b"),
        ("floor", "floor(x)", "Bulatkan ke bawah"),
        ("ceil", "ceil(x)", "Bulatkan ke atas"),
        ("round", "round(x)", "Bulatkan terdekat"),
        ("min", "min(a, b)", "Nilai terkecil"),
        ("max", "max(a, b)", "Nilai terbesar"),
        ("ease_in", "ease_in(t)", "Easing masuk"),
        ("ease_out", "ease_out(t)", "Easing keluar"),
        ("ease_in_out", "ease_in_out(t)", "Easing masuk-keluar"),
        ("len", "len(x)", "Panjang teks/list/map"),
        ("upper", "upper(s)", "HURUF BESAR"),
        ("lower", "lower(s)", "huruf kecil"),
        ("title", "title(s)", "Title Case (kecuali kata hubung)"),
        ("capitalize", "capitalize(s)", "Kapital Setiap Kata"),
        ("sentence", "sentence(s)", "Kapital Awal Kalimat"),
        ("toggle_case", "toggle_case(s)", "Balik Kapitalisasi Huruf"),
        ("trim", "trim(s)", "Hapus spasi tepi"),
        ("replace", "replace(s, from, to)", "Ganti teks"),
        ("contains", "contains(col, item)", "Cek isi koleksi"),
        ("join", "join(list, sep)", "Gabungkan list"),
        ("push", "push(list, item)", "Tambah item ke list"),
        ("keys", "keys(map)", "Daftar key map"),
        ("values", "values(map)", "Daftar value map"),
        ("str", "str(x)", "Konversi ke string"),
        ("num", "num(x)", "Konversi ke number"),
        ("bool", "bool(x)", "Konversi ke boolean"),
        ("type_of", "type_of(x)", "Nama tipe data"),
        ("rgba", "rgba(r, g, b, a)", "Warna hex RGBA"),
        ("mix_color", "mix_color(c1, c2, t)", "Campur dua warna hex"),
        ("bold", "bold(s)", "Format teks tebal (bold)"),
        ("italic", "italic(s)", "Format teks miring (italic)"),
        ("underline", "underline(s)", "Format garis bawah"),
        ("strike", "strike(s)", "Format coret (strikethrough)"),
        ("highlight", "highlight(s)", "Format sorotan teks"),
        ("text_color", "text_color(s, hex)", "Format warna teks rich-text (hex)"),
        ("span", "span(s, { bold, italic, color })", "Format teks multi-gaya"),
    ] {
        push(&mut out, name, sig, &format!("{name}()"), "F", desc);
    }

    // Keywords & literals
    for &(kw, ins) in &[
        ("var", "var "),
        ("fn", "fn nama() {

}"),
        ("if", "if () {

}"),
        ("else", "else {

}"),
        ("for", "for (var item in ) {

}"),
        ("in", "in "),
        ("while", "while () {

}"),
        ("return", "return "),
        ("break", "break"),
        ("continue", "continue"),
        ("true", "true"),
        ("false", "false"),
        ("null", "null"),
    ] {
        push(&mut out, kw, kw, ins, "K", "Keyword");
    }

    out
}

/// Mengembalikan daftar nama field nyata dari skema `Rona` pada path tertentu (mis. `""`, `"style"`,
/// `"placement"`, `"timing"`, `"anim"`, `"body"`) secara dinamis melalui `serde` â€” otomatis
/// mengikuti field baru yang ditambahkan ke `rona-core` tanpa hardcode di editor!
pub fn script_schema_fields_at(path: &str) -> Vec<String> {
    let mut sample = crate::helpers::new_rect_layer("sample", 100.0, 100.0, "#FFFFFF", 0.0);
    sample.locked = true;
    sample.audio.muted = true;
    let root_val = rona_node_to_script_json(&sample);
    let mut cur = &root_val;
    for seg in path.split('.').filter(|s| !s.is_empty()) {
        if let Some(next) = cur.get(seg) {
            cur = next;
        } else {
            return Vec::new();
        }
    }
    let mut fields: Vec<String> = match cur {
        Value::Object(map) => map.keys().cloned().collect(),
        _ => Vec::new(),
    };
    fields.sort();
    fields
}

#[cfg(test)]
mod tests;
