//! Server Model Context Protocol (MCP) untuk Rona Schema v1.
//!
//! Mendukung penyuntingan `Scene` interaktif, katalog efek/transisi terbuka (`base:*` & `vendor:*`),
//! eksekusi skrip *stateless* (`ScriptRuntime`), orkestrasi AI (`AiRegistry`), dan antarmuka
//! JSON-RPC 2.0 via `stdio` untuk klien agen seperti Claude Desktop, Cursor, dan VS Code.

mod helpers;
pub mod agent;
mod schema;

pub use agent::{run_chat_agent, AgentChatConfig, AgentChatMessage, AgentChatOutput, AgentToolStep};
mod tools_ai_script;
mod tools_effects;
mod tools_scene;
mod tools_timeline;

#[cfg(test)]
mod tests;

use std::collections::HashMap;
use std::io::{self, BufRead, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use rona_ai::AiRegistry;
use rona_base::PackageCatalog;
use rona_core::{save_package, Package, Scene, ScriptRuntime};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

pub use helpers::validate_wgsl_basic;

/// Definisi tool MCP. Di kabel JSON field skema bernama `inputSchema` sesuai spesifikasi MCP.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct McpTool {
    pub name: String,
    pub description: String,
    #[serde(rename = "inputSchema", alias = "input_schema")]
    pub input_schema: Value,
}

/// Request / notifikasi JSON-RPC. Notifikasi tidak memiliki `id` (dibaca sebagai `Null`).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct McpRequest {
    #[serde(default = "jsonrpc_version")]
    pub jsonrpc: String,
    #[serde(default)]
    pub id: Value,
    pub method: String,
    #[serde(default)]
    pub params: Option<Value>,
}

fn jsonrpc_version() -> String {
    "2.0".to_string()
}

/// Batas maksimum satu baris pesan JSON-RPC di `stdio` (16 MiB) untuk mencegah OOM.
pub const MAX_STDIO_LINE_BYTES: usize = 16 * 1024 * 1024;

/// Versi protokol MCP yang didukung (urut dari terbaru).
const SUPPORTED_PROTOCOL_VERSIONS: &[&str] = &["2025-06-18", "2025-03-26", "2024-11-05"];

/// Tool yang tidak memutasi `Scene` (tidak memicu auto-save).
pub fn is_readonly_tool(name: &str) -> bool {
    matches!(
        name,
        "get_rona_api"
            | "inspect_project"
            | "list_effects"
            | "list_ai_providers"
            | "list_assets"
            | "get_script"
            | "render_preview_frame"
    )
}

/// Serialisasi daftar tool ke JSON MCP lengkap dengan `annotations.readOnlyHint`.
pub fn tools_to_json(tools: &[McpTool]) -> Vec<Value> {
    tools
        .iter()
        .map(|t| {
            let mut v = serde_json::to_value(t).unwrap_or_else(|_| json!({}));
            if let Some(obj) = v.as_object_mut() {
                obj.insert(
                    "annotations".into(),
                    json!({ "readOnlyHint": is_readonly_tool(&t.name) }),
                );
            }
            v
        })
        .collect()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct McpResponse {
    pub jsonrpc: String,
    pub id: Value,
    pub result: Option<Value>,
    pub error: Option<Value>,
}

/// Sesi co-editor interaktif Rona MCP berbasis Schema v1 (`Scene`).
pub struct RonaMcpSession {
    pub scene: Scene,
    pub inputs: HashMap<String, Value>,
    pub ai: AiRegistry,
    pub catalog: PackageCatalog,
    pub script_runtime: Option<Arc<dyn ScriptRuntime>>,
    pub asset_output_dir: Option<PathBuf>,
    /// Direktori yang boleh dibaca sebagai masukan berkas oleh tool AI (default: kosong = ditolak).
    pub input_roots: Vec<PathBuf>,
    pub preferred_stt_provider: Option<String>,
    pub generated_assets: Vec<(String, PathBuf)>,
    /// Bila `true`, `tools/list` pada stdio mengekspor seluruh 29+ tool (default `false`: 7 tool standar ringkas).
    pub expose_all_tools: bool,
}

impl RonaMcpSession {
    /// Membuat sesi MCP dari `Scene` Schema v1 dengan AI provider & katalog `base:*` bawaan.
    pub fn new(scene: Scene) -> Self {
        Self {
            scene,
            inputs: HashMap::new(),
            ai: AiRegistry::with_defaults(),
            catalog: rona_base::default_catalog(),
            script_runtime: None,
            asset_output_dir: None,
            input_roots: Vec::new(),
            preferred_stt_provider: None,
            generated_assets: Vec::new(),
            expose_all_tools: false,
        }
    }

    /// Membuat sesi MCP dengan `AiRegistry` kustom.
    pub fn with_ai_registry(scene: Scene, ai: AiRegistry) -> Self {
        Self {
            scene,
            inputs: HashMap::new(),
            ai,
            catalog: rona_base::default_catalog(),
            script_runtime: None,
            asset_output_dir: None,
            input_roots: Vec::new(),
            preferred_stt_provider: None,
            generated_assets: Vec::new(),
            expose_all_tools: false,
        }
    }

    /// Menyuntikkan `ScriptRuntime` (mis. `BoaScriptRuntime` dari `rona-script`) secara *stateless*.
    pub fn with_script_runtime(mut self, runtime: Arc<dyn ScriptRuntime>) -> Self {
        self.script_runtime = Some(runtime);
        self
    }

    /// Membuat proyek kosong baru dengan ukuran scene dan FPS tertentu.
    pub fn default_project(title: impl Into<String>, width: u32, height: u32, fps: u32) -> Self {
        let scene = Scene::new(title, width.max(64), height.max(64), fps.max(1));
        Self::new(scene)
    }

    /// Mengeksekusi tool MCP berdasarkan nama terhadap sesi aktif.
    pub fn execute_tool(&mut self, tool_name: &str, args: Value) -> Result<Value, String> {
        tracing::debug!(tool = %tool_name, "Executing Rona MCP tool");
        match tool_name {
            // Scene & node tools
            "inspect_project" => self.tool_inspect_project(&args),
            "set_doc_settings" => self.tool_set_doc_settings(&args),
            "set_input" => self.tool_set_input(&args),
            "add_node" => self.tool_add_node(&args),
            "update_node" => self.tool_update_node(&args),
            "remove_node" => self.tool_remove_node(&args),
            "set_keyframes" => self.tool_set_keyframes(&args),
            "set_mask" => self.tool_set_mask(&args),
            "add_caption_track" => self.tool_add_caption_track(&args),
            "create_text_or_template" => self.tool_create_text_or_template(&args),
            "render_preview_frame" => self.tool_render_preview_frame(&args),

            // Open-contract effects & transitions (`base:*` & `vendor:*`)
            "list_effects" => self.tool_list_effects(&args),
            "apply_effect" | "apply_filter" => self.tool_apply_effect(&args),
            "create_shader_effect" => self.tool_create_shader_effect(&args),
            "create_transition" => self.tool_create_transition(&args),
            "update_shader_uniforms" => self.tool_update_shader_uniforms(&args),

            // Timeline & compositing tools
            "add_track" => self.tool_add_track(&args),
            "set_track_state" => self.tool_set_track_state(&args),
            "add_adjustment_layer" => self.tool_add_adjustment_layer(&args),
            "edit_clip" => self.tool_edit_clip(&args),
            "set_speed_ramp" => self.tool_set_speed_ramp(&args),
            "create_compound_clip" => self.tool_create_compound_clip(&args),
            "ungroup_compound_clip" => self.tool_ungroup_compound_clip(&args),
            "set_track_matte" => self.tool_set_track_matte(&args),

            // Script & AI tools
            "get_rona_api" => self.tool_get_rona_api(&args),
            "run_rona_script" => self.tool_run_rona_script(&args),
            "get_script" => self.tool_get_script(&args),
            "set_script" => self.tool_set_script(&args),
            "list_assets" => self.tool_list_assets(),
            "list_ai_providers" => self.tool_list_ai_providers(&args),
            "run_ai_task" => self.tool_run_ai_task(&args),
            "generate_image_asset" => self.tool_generate_image_asset(&args),
            "auto_subtitle" => self.tool_auto_subtitle(&args),

            _ => Err(format!("Unknown MCP tool: '{tool_name}'")),
        }
    }

    /// Menjalankan server MCP standar JSON-RPC 2.0 via `stdio`.
    pub fn serve_stdio(&mut self) -> io::Result<()> {
        self.serve_stdio_with_path(None)
    }

    /// Menjalankan server MCP `stdio` dengan auto-save otomatis ke file `.rona` setiap kali ada mutasi.
    pub fn serve_stdio_with_path(&mut self, project_path: Option<&Path>) -> io::Result<()> {
        let stdin = io::stdin();
        let mut reader = stdin.lock();
        let mut stdout = io::stdout();

        loop {
            let line = match read_bounded_line(&mut reader, MAX_STDIO_LINE_BYTES)? {
                BoundedLine::Eof => break,
                BoundedLine::TooLong => {
                    let err_resp = McpResponse {
                        jsonrpc: "2.0".to_string(),
                        id: Value::Null,
                        result: None,
                        error: Some(json!({
                            "code": -32600,
                            "message": format!("Invalid Request: baris JSON-RPC melebihi batas {} byte", MAX_STDIO_LINE_BYTES)
                        })),
                    };
                    write_response(&mut stdout, &err_resp)?;
                    continue;
                }
                BoundedLine::Line(s) => s,
            };
            let trimmed = line.trim();
            if trimmed.is_empty() {
                continue;
            }
            let req: McpRequest = match serde_json::from_str(trimmed) {
                Ok(r) => r,
                Err(e) => {
                    let err_resp = McpResponse {
                        jsonrpc: "2.0".to_string(),
                        id: Value::Null,
                        result: None,
                        error: Some(json!({ "code": -32700, "message": format!("Parse error: {e}") })),
                    };
                    write_response(&mut stdout, &err_resp)?;
                    continue;
                }
            };

            // Notifikasi (tanpa `id` / prefix `notifications/`) tidak boleh dibalas.
            if req.method.starts_with("notifications/") || req.id.is_null() {
                continue;
            }

            let should_autosave = project_path.is_some()
                && req.method == "tools/call"
                && !is_readonly_tool(
                    req.params
                        .as_ref()
                        .and_then(|p| p.get("name"))
                        .and_then(Value::as_str)
                        .unwrap_or(""),
                );

            let resp = match req.method.as_str() {
                "initialize" => {
                    let requested = req
                        .params
                        .as_ref()
                        .and_then(|p| p.get("protocolVersion"))
                        .and_then(Value::as_str)
                        .unwrap_or("");
                    let version = SUPPORTED_PROTOCOL_VERSIONS
                        .iter()
                        .find(|v| **v == requested)
                        .copied()
                        .unwrap_or(SUPPORTED_PROTOCOL_VERSIONS[0]);
                    McpResponse {
                    jsonrpc: "2.0".to_string(),
                    id: req.id,
                    result: Some(json!({
                        "protocolVersion": version,
                        "capabilities": { "tools": {} },
                        "serverInfo": {
                            "name": "rona-mcp",
                            "version": env!("CARGO_PKG_VERSION"),
                        }
                    })),
                    error: None,
                    }
                }
                "ping" => McpResponse {
                    jsonrpc: "2.0".to_string(),
                    id: req.id,
                    result: Some(json!({})),
                    error: None,
                },
                "tools/list" => {
                    let list = if self.expose_all_tools {
                        RonaMcpServer::list_tools()
                    } else {
                        RonaMcpServer::standard_tools()
                    };
                    McpResponse {
                        jsonrpc: "2.0".to_string(),
                        id: req.id,
                        result: Some(json!({
                            "tools": tools_to_json(&list)
                        })),
                        error: None,
                    }
                }
                _ => RonaMcpServer::handle_request_with_session(self, req),
            };

            let tool_failed = resp
                .result
                .as_ref()
                .and_then(|r| r.get("isError"))
                .and_then(Value::as_bool)
                .unwrap_or(false);
            if should_autosave && resp.error.is_none() && !tool_failed {
                if let Some(path) = project_path {
                    let pkg = Package::from_scene(self.scene.clone());
                    if let Err(e) = save_package(path, &pkg) {
                        tracing::error!(path = %path.display(), error = %e, "Auto-save gagal");
                    }
                }
            }
            write_response(&mut stdout, &resp)?;
        }
        Ok(())
    }
}

/// Menulis satu respons JSON-RPC sebagai satu baris; jika serialisasi gagal, kirim error internal.
fn write_response(out: &mut impl Write, resp: &McpResponse) -> io::Result<()> {
    let line = serde_json::to_string(resp).unwrap_or_else(|e| {
        json!({
            "jsonrpc": "2.0",
            "id": resp.id,
            "error": { "code": -32603, "message": format!("Internal error: {e}") }
        })
        .to_string()
    });
    writeln!(out, "{line}")?;
    out.flush()
}

pub(crate) enum BoundedLine {
    Eof,
    TooLong,
    Line(String),
}

/// Membaca satu baris `\n` dari `BufRead` tanpa pernah mengalokasikan lebih dari `max_bytes`.
pub(crate) fn read_bounded_line(
    reader: &mut impl BufRead,
    max_bytes: usize,
) -> io::Result<BoundedLine> {
    let mut buf = Vec::new();
    let mut overflow = false;
    loop {
        let available = reader.fill_buf()?;
        if available.is_empty() {
            if buf.is_empty() && !overflow {
                return Ok(BoundedLine::Eof);
            }
            break;
        }
        if let Some(pos) = available.iter().position(|&b| b == b'\n') {
            if !overflow {
                if buf.len() + pos > max_bytes {
                    overflow = true;
                } else {
                    buf.extend_from_slice(&available[..pos]);
                }
            }
            reader.consume(pos + 1);
            break;
        } else {
            let len = available.len();
            if !overflow {
                if buf.len() + len > max_bytes {
                    overflow = true;
                    buf.clear();
                } else {
                    buf.extend_from_slice(available);
                }
            }
            reader.consume(len);
        }
    }
    if overflow {
        return Ok(BoundedLine::TooLong);
    }
    if buf.last() == Some(&b'\r') {
        buf.pop();
    }
    let s = String::from_utf8(buf)
        .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
    Ok(BoundedLine::Line(s))
}

/// Server Model Context Protocol (MCP) bawaan Rona.
pub struct RonaMcpServer;

impl RonaMcpServer {
    /// Mengembalikan seluruh skema tool MCP yang tersedia di Rona Schema v1.
    pub fn list_tools() -> Vec<McpTool> {
        schema::all_tools()
    }

    /// Daftar tool MCP standar yang ringkas berbasis API Rona Script (single source of truth).
    pub fn standard_tools() -> Vec<McpTool> {
        const STANDARD_NAMES: &[&str] = &[
            "get_rona_api",
            "run_rona_script",
            "list_effects",
            "edit_clip",
            "auto_subtitle",
            "generate_image_asset",
            "list_ai_providers",
        ];
        let all = Self::list_tools();
        STANDARD_NAMES
            .iter()
            .filter_map(|name| all.iter().find(|t| t.name == *name).cloned())
            .collect()
    }

    /// Mengekspor tool MCP standar dalam format OpenAI Function Calling (`tools: [...]`).
    pub fn openai_tools() -> Vec<Value> {
        Self::standard_tools()
            .into_iter()
            .map(|t| {
                json!({
                    "type": "function",
                    "function": {
                        "name": t.name,
                        "description": t.description,
                        "parameters": t.input_schema,
                    }
                })
            })
            .collect()
    }

    /// Menangani satu request MCP secara *stateless* (menggunakan sesi sementara).
    pub fn handle_request(req: McpRequest) -> McpResponse {
        let mut session = RonaMcpSession::default_project("Untitled", 1080, 1920, 30);
        Self::handle_request_with_session(&mut session, req)
    }

    /// Menangani satu request MCP terhadap sesi aktif.
    pub fn handle_request_with_session(
        session: &mut RonaMcpSession,
        req: McpRequest,
    ) -> McpResponse {
        match req.method.as_str() {
            "tools/list" => McpResponse {
                jsonrpc: "2.0".to_string(),
                id: req.id,
                result: Some(json!({ "tools": tools_to_json(&Self::list_tools()) })),
                error: None,
            },
            "tools/call" => {
                let params = req.params.unwrap_or_else(|| json!({}));
                let name = params
                    .get("name")
                    .and_then(Value::as_str)
                    .unwrap_or_default();
                let args = params
                    .get("arguments")
                    .cloned()
                    .unwrap_or_else(|| json!({}));
                if name.is_empty() {
                    return McpResponse {
                        jsonrpc: "2.0".to_string(),
                        id: req.id,
                        result: None,
                        error: Some(json!({ "code": -32602, "message": "Invalid params: 'name' wajib diisi" })),
                    };
                }
                if !Self::list_tools().iter().any(|t| t.name == name) {
                    return McpResponse {
                        jsonrpc: "2.0".to_string(),
                        id: req.id,
                        result: None,
                        error: Some(json!({ "code": -32602, "message": format!("Unknown tool: '{name}'") })),
                    };
                }
                // Panic di dalam tool tidak boleh mematikan server stdio.
                let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    session.execute_tool(name, args)
                }))
                .unwrap_or_else(|_| Err(format!("Internal error: tool '{name}' mengalami panic")));
                match outcome {
                    Ok(res) => McpResponse {
                        jsonrpc: "2.0".to_string(),
                        id: req.id,
                        result: Some(json!({
                            "content": [{
                                "type": "text",
                                "text": serde_json::to_string_pretty(&res).unwrap_or_else(|_| res.to_string()),
                            }],
                            "structuredContent": res,
                        })),
                        error: None,
                    },
                    // Kegagalan eksekusi tool dilaporkan sebagai hasil `isError` (spesifikasi MCP),
                    // bukan error protokol JSON-RPC, agar model dapat membaca dan memperbaiki panggilannya.
                    Err(msg) => McpResponse {
                        jsonrpc: "2.0".to_string(),
                        id: req.id,
                        result: Some(json!({
                            "content": [{ "type": "text", "text": msg }],
                            "isError": true,
                        })),
                        error: None,
                    },
                }
            }
            other => McpResponse {
                jsonrpc: "2.0".to_string(),
                id: req.id,
                result: None,
                error: Some(json!({
                    "code": -32601,
                    "message": format!("Method not found: '{other}'")
                })),
            },
        }
    }
}
