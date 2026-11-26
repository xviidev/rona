use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct McpTool {
    pub name: String,
    pub description: String,
    pub input_schema: Value,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct McpRequest {
    pub jsonrpc: String,
    pub id: Value,
    pub method: String,
    pub params: Option<Value>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct McpResponse {
    pub jsonrpc: String,
    pub id: Value,
    pub result: Option<Value>,
    pub error: Option<Value>,
}

/// Server Model Context Protocol (MCP) bawaan Rona
pub struct RonaMcpServer;

impl RonaMcpServer {
    /// Daftar kemampuan / tools yang diekspos ke AI coding assistant / LLM
    pub fn list_tools() -> Vec<McpTool> {
        vec![
            McpTool {
                name: "rona_create_project".to_string(),
                description: "Membuat proyek baru .rona dengan shared asset pool.".to_string(),
                input_schema: serde_json::json!({
                    "type": "object",
                    "properties": {
                        "title": { "type": "string", "description": "Judul proyek" },
                        "fps": { "type": "number", "default": 30 }
                    },
                    "required": ["title"]
                }),
            },
            McpTool {
                name: "rona_apply_template".to_string(),
                description: "Menyuntikkan data (hook, foto, harga promo) ke dalam template otomatis Rona.".to_string(),
                input_schema: serde_json::json!({
                    "type": "object",
                    "properties": {
                        "template_id": { "type": "string" },
                        "bindings": { "type": "object", "description": "Key-value slot binding" }
                    },
                    "required": ["template_id", "bindings"]
                }),
            },
            McpTool {
                name: "rona_extract_still".to_string(),
                description: "Mengekstrak frame video pada detik tertentu dan mendaftarkannya ke Shared Asset Pool.".to_string(),
                input_schema: serde_json::json!({
                    "type": "object",
                    "properties": {
                        "video_asset_id": { "type": "string" },
                        "timestamp": { "type": "number", "description": "Posisi detik video" }
                    },
                    "required": ["video_asset_id", "timestamp"]
                }),
            },
            McpTool {
                name: "rona_batch_generate".to_string(),
                description: "Me-render batch otomatis N video atau banner sekaligus dari dataset CSV/JSON.".to_string(),
                input_schema: serde_json::json!({
                    "type": "object",
                    "properties": {
                        "template_id": { "type": "string" },
                        "rows": { "type": "array", "description": "Daftar data produk/konten" },
                        "output_dir": { "type": "string" }
                    },
                    "required": ["template_id", "rows", "output_dir"]
                }),
            },
        ]
    }

    /// Menangani request JSON-RPC dari agen AI
    pub fn handle_request(req: McpRequest) -> McpResponse {
        match req.method.as_str() {
            "tools/list" => McpResponse {
                jsonrpc: "2.0".to_string(),
                id: req.id,
                result: Some(serde_json::to_value(Self::list_tools()).unwrap_or(Value::Null)),
                error: None,
            },
            _ => McpResponse {
                jsonrpc: "2.0".to_string(),
                id: req.id,
                result: None,
                error: Some(serde_json::json!({
                    "code": -32601,
                    "message": format!("Method '{}' belum diimplementasikan", req.method)
                })),
            },
        }
    }
}
