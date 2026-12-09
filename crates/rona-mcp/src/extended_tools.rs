use std::io::{self, BufRead, Write};
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;

use rona_ai::{AiCapability, AiMediaInput, AiOutput, AiRequest};
use rona_core::{
    Bindable, CanvasBackground, CanvasSpec, MediaFit, Paint, Rona, RonaBody, RonaKind,
    RonaPlacement, RonaStyle, RonaTiming,
};
use serde_json::{json, Value};
use uuid::Uuid;

use crate::{
    parse_uuid, remove_node_recursive, McpRequest, McpResponse, McpTool, RonaMcpServer,
    RonaMcpSession,
};

pub(crate) fn extended_tool_schemas() -> Vec<McpTool> {
    vec![
        McpTool {
            name: "get_rona_api".to_string(),
            description: "Returns the standard Rona Script API catalog (rona.doc, rona.node, rona.input, rona.asset, t/duration/progress) directly from rona-core along with a compact snapshot of the active project (canvas, nodes, assets, and script status). Call this first when you need node names or exact Rona Script signatures.".to_string(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "include_project": { "type": "boolean", "description": "Include active project snapshot (default: true)." },
                    "namespace": { "type": "string", "description": "Optional namespace prefix filter (e.g. 'rona.doc', 'rona.node', 'rona.asset', 'rona.input'); omit for all." }
                }
            }),
        },
        McpTool {
            name: "run_rona_script".to_string(),
            description: "Executes standard Rona Script (rona.doc.set, rona.node.add, rona.node(...), rona.asset.list, rona.input.add, etc.) directly against the active project. Prefer declarative native node `anim` (`in_presets`, `out_presets`, `loop_presets`, `keyframes`) with `persist_script: false` for standard component animations; only set `persist_script: true` for procedural/reactive fn init()/fn render() scripts.".to_string(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "script": { "type": "string", "description": "Standard Rona Script source code to execute on the active project." },
                    "time": { "type": "number", "description": "Evaluation timestamp in seconds (default: 0.0)." },
                    "persist_script": { "type": "boolean", "description": "Default: false (recommended for creating/updating nodes and native declarative `anim` presets/keyframes). Set true ONLY when persisting procedural/reactive fn init()/fn render() scripts." }
                },
                "required": ["script"]
            }),
        },
        McpTool {
            name: "update_node".to_string(),
            description: "Updates an existing node's name, visibility, lock, placement (x, y, width, height, scale_x, scale_y, rotation_deg, z_index), style (opacity, fill, corner_radius), timing (start, duration, in_point, speed), audio (volume, muted, pan), or text content.".to_string(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "node_id": { "type": "string", "description": "UUID of the target node (or use node_name)." },
                    "node_name": { "type": "string", "description": "Exact name of the target node if node_id is omitted." },
                    "name": { "type": "string" },
                    "visible": { "type": "boolean" },
                    "locked": { "type": "boolean" },
                    "x": { "type": "number" },
                    "y": { "type": "number" },
                    "width": { "type": "number" },
                    "height": { "type": "number" },
                    "scale_x": { "type": "number" },
                    "scale_y": { "type": "number" },
                    "rotation_deg": { "type": "number" },
                    "z_index": { "type": "integer" },
                    "opacity": { "type": "number", "minimum": 0.0, "maximum": 1.0 },
                    "fill": { "type": "string", "description": "Hex fill color e.g. '#FF4466'." },
                    "corner_radius": { "type": "number" },
                    "start": { "type": "number" },
                    "duration": { "type": "number" },
                    "in_point": { "type": "number" },
                    "speed": { "type": "number" },
                    "volume": { "type": "number" },
                    "muted": { "type": "boolean" },
                    "pan": { "type": "number" },
                    "text": { "type": "string", "description": "Replaces plain text on a Text node." }
                }
            }),
        },
        McpTool {
            name: "edit_clip".to_string(),
            description: "Edits a Reel timeline clip: move (new start time), trim (start/duration/in_point/speed), split (at split_time seconds), or delete.".to_string(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "clip_id": { "type": "string", "description": "UUID of the clip." },
                    "clip_name": { "type": "string", "description": "Name of the clip if clip_id is omitted." },
                    "action": { "type": "string", "enum": ["move", "trim", "split", "delete"] },
                    "start": { "type": "number", "description": "New timeline start in seconds (for move/trim)." },
                    "duration": { "type": "number", "description": "New duration in seconds (for trim)." },
                    "in_point": { "type": "number", "description": "Source media in-point in seconds." },
                    "speed": { "type": "number", "description": "Playback speed multiplier." },
                    "split_time": { "type": "number", "description": "Timeline timestamp in seconds where the clip should be split." }
                },
                "required": ["action"]
            }),
        },
        McpTool {
            name: "set_doc_settings".to_string(),
            description: "Updates document/canvas settings: title, width, height, fps, background hex color, and root duration.".to_string(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "title": { "type": "string" },
                    "width": { "type": "integer", "minimum": 64 },
                    "height": { "type": "integer", "minimum": 64 },
                    "fps": { "type": "integer", "minimum": 1, "maximum": 240 },
                    "background": { "type": "string", "description": "Hex color e.g. '#111218'." },
                    "duration": { "type": "number", "minimum": 0.1 }
                }
            }),
        },
        McpTool {
            name: "get_script".to_string(),
            description: "Returns the current Rona Mini DSL script attached to the active document (or a target node).".to_string(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "node_id": { "type": "string", "description": "Optional node UUID; defaults to document root." }
                }
            }),
        },
        McpTool {
            name: "set_script".to_string(),
            description: "Sets or replaces the Rona Mini DSL script on the active document (or a target node).".to_string(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "script": { "type": "string", "description": "Complete Rona Mini DSL script source code." },
                    "node_id": { "type": "string", "description": "Optional node UUID; defaults to document root." }
                },
                "required": ["script"]
            }),
        },
        McpTool {
            name: "list_assets".to_string(),
            description: "Lists all media assets (images, videos, audio) referenced by nodes or generated in the active project.".to_string(),
            input_schema: json!({
                "type": "object",
                "properties": {}
            }),
        },
        McpTool {
            name: "generate_image_asset".to_string(),
            description: "Generates an AI image using the configured OpenAI-compatible Image Generator, saves it to disk, and optionally inserts it as an Image node on the canvas/timeline.".to_string(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "prompt": { "type": "string", "description": "Detailed visual prompt for the image generator." },
                    "size": { "type": "string", "description": "Image dimensions e.g. '1024x1024', '1024x1792', '1792x1024'." },
                    "node_name": { "type": "string", "description": "Optional name for the inserted Image node." },
                    "insert_node": { "type": "boolean", "default": true, "description": "If true, immediately adds the generated image as a node on the active page/track." },
                    "parent_id": { "type": "string", "description": "Optional parent Page or Layer/Track UUID." },
                    "x": { "type": "number", "default": 0.0 },
                    "y": { "type": "number", "default": 0.0 },
                    "width": { "type": "number" },
                    "height": { "type": "number" },
                    "start": { "type": "number", "default": 0.0 },
                    "duration": { "type": "number", "default": 5.0 }
                },
                "required": ["prompt"]
            }),
        },
        McpTool {
            name: "auto_subtitle".to_string(),
            description: "Automatically extracts audio (pure-Rust, zero FFmpeg), transcribes speech with word-level timestamps using the configured STT provider (AssemblyAI, OpenAI/Groq Whisper, or Whisper CLI), and adds a synced caption track to the timeline.".to_string(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "audio_path": { "type": "string", "description": "Local path to video or audio file. If omitted, uses the first video/audio clip found in the project." },
                    "provider_id": { "type": "string", "description": "Optional STT provider id ('assemblyai', 'openai_whisper', 'whisper_cli')." },
                    "language": { "type": "string", "description": "ISO language code e.g. 'id', 'en', or 'auto'." },
                    "max_words_per_caption": { "type": "integer", "default": 5 },
                    "track_name": { "type": "string", "default": "Auto Subtitle" }
                }
            }),
        },
    ]
}

fn find_node_id_by_name(node: &Rona, name: &str) -> Option<Uuid> {
    if node.name.eq_ignore_ascii_case(name) {
        return Some(node.id);
    }
    for c in &node.children {
        if let Some(id) = find_node_id_by_name(c, name) {
            return Some(id);
        }
    }
    None
}

fn bindable_str(b: &Bindable<String>) -> String {
    match b {
        Bindable::Static(s) => s.clone(),
        _ => String::new(),
    }
}

fn collect_asset_refs(node: &Rona, out: &mut Vec<Value>) {
    match &node.body {
        RonaBody::Image {
            asset_id,
            src,
            width,
            height,
            ..
        } => {
            out.push(json!({
                "node_id": node.id.to_string(),
                "node_name": node.name,
                "kind": "image",
                "asset_id": asset_id.map(|u| u.to_string()),
                "src": bindable_str(src),
                "width": width,
                "height": height,
            }));
        }
        RonaBody::Video { asset_id, src, .. } => {
            out.push(json!({
                "node_id": node.id.to_string(),
                "node_name": node.name,
                "kind": "video",
                "asset_id": asset_id.map(|u| u.to_string()),
                "src": bindable_str(src),
                "start": node.timing.start,
                "duration": node.timing.duration,
            }));
        }
        RonaBody::Audio { asset_id, src, .. } => {
            out.push(json!({
                "node_id": node.id.to_string(),
                "node_name": node.name,
                "kind": "audio",
                "asset_id": asset_id.map(|u| u.to_string()),
                "src": bindable_str(src),
                "start": node.timing.start,
                "duration": node.timing.duration,
            }));
        }
        _ => {}
    }
    for c in &node.children {
        collect_asset_refs(c, out);
    }
}

impl RonaMcpSession {
    pub(crate) fn tool_get_rona_api(&self, args: &Value) -> Result<Value, String> {
        let include_project = args
            .get("include_project")
            .and_then(Value::as_bool)
            .unwrap_or(true);
        let ns_filter = args
            .get("namespace")
            .and_then(Value::as_str)
            .map(|s| s.trim().to_ascii_lowercase())
            .filter(|s| !s.is_empty());

        let api_entries: Vec<Value> = rona_core::script_completion_catalog()
            .into_iter()
            .filter(|spec| {
                if let Some(ref ns) = ns_filter {
                    spec.name.to_ascii_lowercase().starts_with(ns)
                        || spec.signature.to_ascii_lowercase().starts_with(ns)
                } else {
                    true
                }
            })
            .map(|spec| {
                json!({
                    "name": spec.name,
                    "signature": spec.signature,
                    "kind": spec.kind,
                    "description": spec.description,
                })
            })
            .collect();

        let mut res = json!({
            "ok": true,
            "api_count": api_entries.len(),
            "rona_script_api": api_entries,
            "rona_script_guide": {
                "syntax_rules": [
                    "Declare variables ONLY with `var` (never `let` or `const`).",
                    "Loops: use `while (i < n) { ... }` or `for (var item in list) { ... }` (NO C-style `for (var i = 0; ...)`).",
                    "Math: use top-level `sin(x)`, `cos(x)`, `pi`, `sqrt(x)`, `pow(a, b)`, `lerp(a, b, t)` (NO `Math.*`).",
                    "Prefer native declarative `anim` (`in_presets`, `out_presets`, `loop_presets`, `keyframes`) on nodes with `persist_script: false`; use `fn init()/fn render()` with `persist_script: true` ONLY for procedural/reactive animations."
                ],
                "node_examples": [
                    "rona.node.add(\"star\", { name: \"Star\", x: 540, y: 540, sides: 5, radius: 120, inner_radius: 50, fill: \"#FFD700\" });",
                    "rona.node.add(\"polygon\", { name: \"Hex\", x: 300, y: 300, sides: 6, radius: 100, fill: \"#4F46E5\" });",
                    "rona.node.add(\"rect\", { name: \"Card\", x: 100, y: 100, width: 400, height: 200, corner_radius: 16, fill: \"#18181C\" });",
                    "rona.node.add(\"circle\", { name: \"Dot\", x: 200, y: 200, radius: 60, fill: \"#38BDF8\" });",
                    "rona.node.add(\"ellipse\", { name: \"Oval\", x: 200, y: 200, rx: 120, ry: 60, fill: \"#C084FC\" });",
                    "rona.node.add(\"path\", { name: \"Arrow\", x: 200, y: 200, d: \"M 0 0 L 100 50 L 0 100 Z\", fill: \"#4ADE80\" });",
                    "rona.node.add(\"text\", { name: \"Title\", x: 100, y: 100, text: \"Hello\", font_size: 48, fill: \"#FFFFFF\" });",
                    "rona.node(\"Title\").set({ x: 200, fill: \"#FBBF24\", anim: { in_presets: [{ kind: \"slide_in\", duration: 0.45, easing: \"ease_out_cubic\", direction_deg: 90 }] } });",
                    "rona.doc.set({ width: 1080, height: 1920, fps: 30, background: \"#111114\" });"
                ]
            }
        });

        if include_project {
            let mut assets = Vec::new();
            collect_asset_refs(&self.root, &mut assets);
            let mut nodes = Vec::new();
            fn collect_nodes(n: &Rona, depth: usize, out: &mut Vec<Value>) {
                out.push(json!({
                    "id": n.id.to_string(),
                    "name": n.name,
                    "kind": format!("{:?}", n.kind),
                    "depth": depth,
                    "visible": n.visible,
                    "x": n.placement.x,
                    "y": n.placement.y,
                    "start": n.timing.start,
                    "duration": n.timing.duration,
                }));
                for c in &n.children {
                    collect_nodes(c, depth + 1, out);
                }
            }
            collect_nodes(&self.root, 0, &mut nodes);
            res["project"] = json!({
                "title": self.root.name,
                "canvas": self.root.canvas,
                "duration": self.root.timing.duration,
                "has_script": self.root.script.as_ref().is_some_and(|st| !st.trim().is_empty()),
                "nodes": nodes,
                "assets": assets,
            });
        }

        Ok(res)
    }

    pub(crate) fn tool_run_rona_script(&mut self, args: &Value) -> Result<Value, String> {
        let script = args
            .get("script")
            .and_then(Value::as_str)
            .ok_or_else(|| "Missing required parameter 'script'.".to_string())?;
        let time = args.get("time").and_then(Value::as_f64).unwrap_or(0.0);
        let persist_script = args
            .get("persist_script")
            .and_then(Value::as_bool)
            .unwrap_or(false);

        if persist_script {
            self.root.script = Some(script.to_string());
            let init_res = rona_core::run_script_init_force(&mut self.root)
                .map_err(|e| format!("Rona Script error (line {}, col {}): {}", e.line, e.col, e.message))?;
            return Ok(json!({
                "ok": true,
                "persisted": true,
                "init_ran": init_res.ran,
                "inputs_registered": init_res.inputs_registered,
                "mutations_applied": init_res.mutations_applied,
                "logs": init_res.logs,
                "node_count": self.root.children.len(),
            }));
        }

        // Eksekusi sekali pakai tanpa menimpa script permanen proyek
        let orig_script = self.root.script.clone();
        let orig_initialized = self.root.script_initialized;
        self.root.script_initialized = false;

        let effective_script = match rona_core::ScriptProgram::parse(script) {
            Ok(prog) if !prog.has_fn("init") && !prog.has_fn("render") => {
                format!("fn render() {{\n{script}\n}}")
            }
            Ok(_) => script.to_string(),
            Err(e) => {
                let mut hint = String::new();
                if script.contains("let ") || script.contains("const ") {
                    hint.push_str(" Hint: Rona Script only uses `var`, never `let` or `const`.");
                }
                if script.contains("Math.") {
                    hint.push_str(" Hint: use top-level `sin()`, `cos()`, `pi`, `sqrt()`, `pow()`, never `Math.*`.");
                }
                if script.contains("for (") && script.contains(";") {
                    hint.push_str(" Hint: use `while (i < n) { ... }` or `for (var x in list) { ... }` instead of C-style `for`.");
                }
                return Err(format!(
                    "Rona Script syntax error (line {}, col {}): {}{hint}",
                    e.line, e.col, e.message
                ));
            }
        };

        let doc_json = serde_json::to_string(&self.root)
            .map_err(|e| format!("Gagal serialisasi dokumen Rona: {e}"))?;
        let inputs_json = serde_json::to_string(&self.inputs).unwrap_or_else(|_| "{}".to_string());
        let raw_out = rona_core::execute_rona_script_json(&doc_json, &effective_script, &inputs_json, time);
        let parsed: Value = serde_json::from_str(&raw_out)
            .map_err(|e| format!("Output Rona Script tidak valid: {e}"))?;

        if parsed.get("ok").and_then(Value::as_bool) != Some(true) {
            self.root.script = orig_script;
            self.root.script_initialized = orig_initialized;
            let err = parsed
                .get("error")
                .and_then(Value::as_str)
                .unwrap_or("Rona Script execution failed.");
            return Err(err.to_string());
        }

        if let Some(doc_val) = parsed.get("doc") {
            let mut updated: Rona = serde_json::from_value(doc_val.clone())
                .map_err(|e| format!("Gagal memuat hasil mutasi Rona Script: {e}"))?;
            updated.script = orig_script;
            updated.script_initialized = orig_initialized;
            self.root = updated;
        } else {
            self.root.script = orig_script;
            self.root.script_initialized = orig_initialized;
        }

        Ok(json!({
            "ok": true,
            "persisted": false,
            "logs": parsed.get("logs").cloned().unwrap_or_else(|| json!([])),
            "vars": parsed.get("vars").cloned().unwrap_or_else(|| json!({})),
            "node_overrides": parsed.get("node_overrides").cloned().unwrap_or_else(|| json!({})),
            "node_count": self.root.children.len(),
        }))
    }

    fn resolve_target_id(&self, args: &Value, id_key: &str, name_key: &str) -> Result<Uuid, String> {
        if let Some(id_str) = args.get(id_key).and_then(Value::as_str) {
            return parse_uuid(id_str, id_key);
        }
        if let Some(name) = args.get(name_key).and_then(Value::as_str) {
            return find_node_id_by_name(&self.root, name)
                .ok_or_else(|| format!("Node dengan nama '{name}' tidak ditemukan"));
        }
        Err(format!("Membutuhkan parameter '{id_key}' atau '{name_key}'"))
    }

    pub(crate) fn tool_update_node(&mut self, args: &Value) -> Result<Value, String> {
        let target_id = self.resolve_target_id(args, "node_id", "node_name")?;
        let node = self
            .root
            .find_by_id_mut(target_id)
            .ok_or_else(|| format!("Node '{target_id}' tidak ditemukan"))?;

        if let Some(v) = args.get("name").and_then(Value::as_str) {
            node.name = v.to_string();
        }
        if let Some(v) = args.get("visible").and_then(Value::as_bool) {
            node.visible = v;
        }
        if let Some(v) = args.get("locked").and_then(Value::as_bool) {
            node.locked = v;
        }
        if let Some(v) = args.get("x").and_then(Value::as_f64) {
            node.placement.x = v as f32;
        }
        if let Some(v) = args.get("y").and_then(Value::as_f64) {
            node.placement.y = v as f32;
        }
        if let Some(v) = args.get("width").and_then(Value::as_f64) {
            let w = (v as f32).max(1.0);
            node.placement.width = Some(w);
            match &mut node.body {
                RonaBody::Rect { width, .. }
                | RonaBody::Image { width, .. }
                | RonaBody::Video { width, .. } => *width = w,
                RonaBody::Ellipse { rx, .. } => *rx = w * 0.5,
                _ => {}
            }
        }
        if let Some(v) = args.get("height").and_then(Value::as_f64) {
            let h = (v as f32).max(1.0);
            node.placement.height = Some(h);
            match &mut node.body {
                RonaBody::Rect { height, .. }
                | RonaBody::Image { height, .. }
                | RonaBody::Video { height, .. } => *height = h,
                RonaBody::Ellipse { ry, .. } => *ry = h * 0.5,
                _ => {}
            }
        }
        if let Some(v) = args.get("scale_x").and_then(Value::as_f64) {
            node.placement.scale_x = v as f32;
        }
        if let Some(v) = args.get("scale_y").and_then(Value::as_f64) {
            node.placement.scale_y = v as f32;
        }
        if let Some(v) = args.get("rotation_deg").and_then(Value::as_f64) {
            node.placement.rotation_deg = v as f32;
        }
        if let Some(v) = args.get("z_index").and_then(Value::as_i64) {
            node.placement.z_index = v as i32;
        }
        if let Some(v) = args.get("opacity").and_then(Value::as_f64) {
            node.style.opacity = (v as f32).clamp(0.0, 1.0);
        }
        if let Some(hex) = args.get("fill").and_then(Value::as_str) {
            let paint = Paint::Solid(hex.to_string());
            node.style.fills = vec![paint.clone()];
            match &mut node.body {
                RonaBody::Rect { fill, .. }
                | RonaBody::Circle { fill, .. }
                | RonaBody::Ellipse { fill, .. }
                | RonaBody::Polygon { fill, .. }
                | RonaBody::Path { fill, .. } => {
                    *fill = Some(Bindable::Static(paint.clone()));
                }
                RonaBody::Text(ref mut doc) => {
                    for span in &mut doc.spans {
                        span.fill = Some(Bindable::Static(paint.clone()));
                    }
                }
                _ => {}
            }
        }
        if let Some(v) = args.get("corner_radius").and_then(Value::as_f64) {
            let r = (v as f32).max(0.0);
            node.style.corner_radius = [r; 4];
            if let RonaBody::Rect { corner_radius, .. } | RonaBody::Image { corner_radius, .. } =
                &mut node.body
            {
                *corner_radius = [r; 4];
            }
        }
        if let Some(v) = args.get("start").and_then(Value::as_f64) {
            node.timing.start = v.max(0.0);
        }
        if let Some(v) = args.get("duration").and_then(Value::as_f64) {
            node.timing.duration = Some(v.max(0.05));
        }
        if let Some(v) = args.get("in_point").and_then(Value::as_f64) {
            if let RonaBody::Video { in_point, .. } | RonaBody::Audio { in_point, .. } =
                &mut node.body
            {
                *in_point = v.max(0.0);
            }
        }
        if let Some(v) = args.get("speed").and_then(Value::as_f64) {
            if let RonaBody::Video { speed, .. } | RonaBody::Audio { speed, .. } = &mut node.body {
                *speed = v.clamp(0.1, 16.0);
            }
        }
        if let Some(v) = args.get("volume").and_then(Value::as_f64) {
            node.audio.volume = (v as f32).clamp(0.0, 2.0);
        }
        if let Some(v) = args.get("muted").and_then(Value::as_bool) {
            node.audio.muted = v;
        }
        if let Some(v) = args.get("pan").and_then(Value::as_f64) {
            node.audio.pan = (v as f32).clamp(-1.0, 1.0);
        }
        if let Some(txt) = args.get("text").and_then(Value::as_str) {
            if let RonaBody::Text(ref mut doc) = node.body {
                doc.set_plain_text(txt);
            }
        }

        Ok(json!({
            "ok": true,
            "node_id": node.id.to_string(),
            "name": node.name,
            "placement": node.placement,
            "timing": node.timing,
        }))
    }

    pub(crate) fn tool_edit_clip(&mut self, args: &Value) -> Result<Value, String> {
        let action = args
            .get("action")
            .and_then(Value::as_str)
            .ok_or_else(|| "Parameter 'action' wajib diisi (move, trim, split, delete)".to_string())?;
        let clip_id = self.resolve_target_id(args, "clip_id", "clip_name")?;

        match action {
            "delete" => {
                let removed = remove_node_recursive(&mut self.root, clip_id)
                    .ok_or_else(|| format!("Klip '{clip_id}' tidak ditemukan"))?;
                Ok(json!({ "ok": true, "deleted_id": removed.id.to_string(), "name": removed.name }))
            }
            "move" => {
                let start = args
                    .get("start")
                    .and_then(Value::as_f64)
                    .ok_or_else(|| "Action 'move' membutuhkan parameter 'start'".to_string())?;
                let clip = self
                    .root
                    .find_by_id_mut(clip_id)
                    .ok_or_else(|| format!("Klip '{clip_id}' tidak ditemukan"))?;
                clip.timing.start = start.max(0.0);
                Ok(json!({ "ok": true, "clip_id": clip.id.to_string(), "start": clip.timing.start }))
            }
            "trim" => {
                let clip = self
                    .root
                    .find_by_id_mut(clip_id)
                    .ok_or_else(|| format!("Klip '{clip_id}' tidak ditemukan"))?;
                if let Some(s) = args.get("start").and_then(Value::as_f64) {
                    clip.timing.start = s.max(0.0);
                }
                if let Some(d) = args.get("duration").and_then(Value::as_f64) {
                    clip.timing.duration = Some(d.max(0.05));
                }
                if let Some(ip) = args.get("in_point").and_then(Value::as_f64) {
                    if let RonaBody::Video { in_point, .. } | RonaBody::Audio { in_point, .. } =
                        &mut clip.body
                    {
                        *in_point = ip.max(0.0);
                    }
                }
                if let Some(sp) = args.get("speed").and_then(Value::as_f64) {
                    if let RonaBody::Video { speed, .. } | RonaBody::Audio { speed, .. } =
                        &mut clip.body
                    {
                        *speed = sp.clamp(0.1, 16.0);
                    }
                }
                Ok(json!({ "ok": true, "clip_id": clip.id.to_string(), "timing": clip.timing }))
            }
            "split" => {
                let split_time = args
                    .get("split_time")
                    .and_then(Value::as_f64)
                    .ok_or_else(|| "Action 'split' membutuhkan parameter 'split_time'".to_string())?;
                fn split_in_parent(
                    parent: &mut Rona,
                    clip_id: Uuid,
                    split_time: f64,
                ) -> Result<Option<(Uuid, Uuid)>, String> {
                    if let Some(idx) = parent.children.iter().position(|c| c.id == clip_id) {
                        let orig = &mut parent.children[idx];
                        let dur = orig.timing.duration.unwrap_or(5.0);
                        let rel = split_time - orig.timing.start;
                        if rel <= 0.05 || rel >= dur - 0.05 {
                            return Err(format!(
                                "split_time ({split_time:.2}s) harus berada di dalam rentang klip ({:.2}s..{:.2}s)",
                                orig.timing.start,
                                orig.timing.start + dur
                            ));
                        }
                        let mut right = orig.clone();
                        right.id = Uuid::new_v4();
                        right.name = format!("{} (Part 2)", orig.name);
                        right.timing.start = split_time;
                        right.timing.duration = Some(dur - rel);
                        match &mut right.body {
                            RonaBody::Video { in_point, speed, .. }
                            | RonaBody::Audio { in_point, speed, .. } => {
                                *in_point += rel * speed.max(0.1);
                            }
                            _ => {}
                        }

                        orig.timing.duration = Some(rel);
                        let left_id = orig.id;
                        let right_id = right.id;
                        parent.children.insert(idx + 1, right);
                        return Ok(Some((left_id, right_id)));
                    }
                    for child in &mut parent.children {
                        if let Some(res) = split_in_parent(child, clip_id, split_time)? {
                            return Ok(Some(res));
                        }
                    }
                    Ok(None)
                }
                let (left_id, right_id) = split_in_parent(&mut self.root, clip_id, split_time)?
                    .ok_or_else(|| format!("Klip '{clip_id}' tidak ditemukan"))?;
                Ok(json!({
                    "ok": true,
                    "left_clip_id": left_id.to_string(),
                    "right_clip_id": right_id.to_string(),
                    "split_time": split_time,
                }))
            }
            other => Err(format!("Action edit_clip tidak dikenal: '{other}'")),
        }
    }

    pub(crate) fn tool_set_doc_settings(&mut self, args: &Value) -> Result<Value, String> {
        if let Some(title) = args.get("title").and_then(Value::as_str) {
            self.root.name = title.to_string();
        }
        if let Some(dur) = args.get("duration").and_then(Value::as_f64) {
            self.root.timing.duration = Some(dur.max(0.1));
        }
        let mut canvas = self.root.canvas.clone().unwrap_or(CanvasSpec {
            width: 1080,
            height: 1920,
            fps: 30,
            background: Some(CanvasBackground::solid("#121216")),
        });
        if let Some(w) = args.get("width").and_then(Value::as_u64) {
            canvas.width = (w as u32).max(64);
        }
        if let Some(h) = args.get("height").and_then(Value::as_u64) {
            canvas.height = (h as u32).max(64);
        }
        if let Some(fps) = args.get("fps").and_then(Value::as_u64) {
            canvas.fps = (fps as u32).clamp(1, 240);
        }
        if let Some(bg) = args.get("background").and_then(Value::as_str) {
            canvas.background = Some(CanvasBackground::solid(bg));
        }
        self.root.canvas = Some(canvas.clone());
        Ok(json!({
            "ok": true,
            "title": self.root.name,
            "canvas": canvas,
            "duration": self.root.timing.duration,
        }))
    }

    pub(crate) fn tool_get_script(&self, args: &Value) -> Result<Value, String> {
        let target = if let Some(id_str) = args.get("node_id").and_then(Value::as_str) {
            let id = parse_uuid(id_str, "node_id")?;
            self.root
                .find_by_id(id)
                .ok_or_else(|| format!("Node '{id}' tidak ditemukan"))?
        } else {
            &self.root
        };
        Ok(json!({
            "node_id": target.id.to_string(),
            "script": target.script.clone().unwrap_or_default(),
        }))
    }

    pub(crate) fn tool_set_script(&mut self, args: &Value) -> Result<Value, String> {
        let script = args
            .get("script")
            .and_then(Value::as_str)
            .ok_or_else(|| "Missing required parameter 'script'.".to_string())?;
        let target_id = if let Some(id_str) = args.get("node_id").and_then(Value::as_str) {
            Some(parse_uuid(id_str, "node_id")?)
        } else {
            None
        };
        if let Some(id) = target_id {
            let node = self
                .root
                .find_by_id_mut(id)
                .ok_or_else(|| format!("Node '{id}' tidak ditemukan"))?;
            node.script = if script.trim().is_empty() {
                None
            } else {
                Some(script.to_string())
            };
        } else {
            self.root.script = if script.trim().is_empty() {
                None
            } else {
                Some(script.to_string())
            };
        }
        Ok(json!({
            "ok": true,
            "chars": script.len(),
            "lines": script.lines().count(),
        }))
    }

    pub(crate) fn tool_list_assets(&self) -> Result<Value, String> {
        let mut refs = Vec::new();
        collect_asset_refs(&self.root, &mut refs);
        let generated: Vec<Value> = self
            .generated_assets
            .iter()
            .map(|(asset_id, path)| {
                json!({
                    "asset_id": asset_id,
                    "path": path.to_string_lossy(),
                })
            })
            .collect();
        Ok(json!({
            "ok": true,
            "node_asset_refs": refs,
            "generated_assets": generated,
        }))
    }

    pub(crate) fn tool_generate_image_asset(&mut self, args: &Value) -> Result<Value, String> {
        let prompt = args
            .get("prompt")
            .and_then(Value::as_str)
            .ok_or_else(|| "Parameter 'prompt' wajib diisi".to_string())?;
        let size = args
            .get("size")
            .and_then(Value::as_str)
            .unwrap_or("1024x1024");

        let req = AiRequest {
            capability: AiCapability::TextToImage,
            provider_id: Some("openai_image".to_string()),
            prompt: Some(prompt.to_string()),
            params: json!({ "prompt": prompt, "size": size }),
            inputs: Vec::new(),
        };
        let cancel = AtomicBool::new(false);
        let output = self
            .ai
            .execute(&req, &cancel, &|_| {})
            .map_err(|e| format!("Image Generator gagal: {e}"))?;

        let (filename, bytes) = match output {
            AiOutput::MediaAsset {
                filename, bytes, ..
            } => (filename, bytes),
            _ => return Err("Image Generator tidak mengembalikan MediaAsset".to_string()),
        };

        let out_dir = self
            .asset_output_dir
            .clone()
            .unwrap_or_else(|| std::env::temp_dir().join("rona_ai_assets"));
        std::fs::create_dir_all(&out_dir)
            .map_err(|e| format!("Gagal membuat folder aset '{}': {e}", out_dir.display()))?;
        let saved_path = out_dir.join(&filename);
        std::fs::write(&saved_path, &bytes)
            .map_err(|e| format!("Gagal menyimpan gambar AI ke '{}': {e}", saved_path.display()))?;

        let (img_w, img_h) = image::load_from_memory(&bytes)
            .map(|im| (im.width() as f32, im.height() as f32))
            .unwrap_or((1024.0, 1024.0));

        let asset_uuid = Uuid::new_v4();
        let path_str = saved_path.to_string_lossy().to_string();
        self.generated_assets
            .push((asset_uuid.to_string(), saved_path.clone()));

        let insert_node = args
            .get("insert_node")
            .and_then(Value::as_bool)
            .unwrap_or(true);
        let mut created_node_id = None;

        if insert_node {
            let node_name = args
                .get("node_name")
                .and_then(Value::as_str)
                .unwrap_or("AI Image")
                .to_string();
            let w = args
                .get("width")
                .and_then(Value::as_f64)
                .map(|v| v as f32)
                .unwrap_or(img_w.min(960.0));
            let h = args
                .get("height")
                .and_then(Value::as_f64)
                .map(|v| v as f32)
                .unwrap_or((w * (img_h / img_w.max(1.0))).max(64.0));
            let x = args.get("x").and_then(Value::as_f64).unwrap_or(0.0) as f32;
            let y = args.get("y").and_then(Value::as_f64).unwrap_or(0.0) as f32;
            let start = args.get("start").and_then(Value::as_f64).unwrap_or(0.0);
            let duration = args.get("duration").and_then(Value::as_f64).unwrap_or(5.0);

            let mut node = Rona::new(
                RonaKind::Element,
                node_name,
                RonaBody::Image {
                    asset_id: Some(asset_uuid),
                    src: Bindable::Static(path_str.clone()),
                    width: w,
                    height: h,
                    fit: MediaFit::Cover,
                    focal_point: [0.5, 0.5],
                    corner_radius: [0.0; 4],
                },
            );
            node.placement = RonaPlacement {
                x,
                y,
                width: Some(w),
                height: Some(h),
                ..RonaPlacement::default()
            };
            node.style = RonaStyle::default();
            node.timing = RonaTiming {
                start: start.max(0.0),
                duration: Some(duration.max(0.1)),
            };
            let nid = node.id;

            if let Some(pid_str) = args.get("parent_id").and_then(Value::as_str) {
                let pid = parse_uuid(pid_str, "parent_id")?;
                if let Some(parent) = self.root.find_by_id_mut(pid) {
                    parent.children.push(node);
                } else {
                    self.root.children.push(node);
                }
            } else if let Some(first_container) = self
                .root
                .children
                .iter_mut()
                .find(|c| matches!(c.kind, RonaKind::Page | RonaKind::Layer))
            {
                first_container.children.push(node);
            } else {
                self.root.children.push(node);
            }
            created_node_id = Some(nid.to_string());
        }

        Ok(json!({
            "ok": true,
            "asset_id": asset_uuid.to_string(),
            "saved_path": path_str,
            "width": img_w,
            "height": img_h,
            "node_id": created_node_id,
        }))
    }

    pub(crate) fn tool_auto_subtitle(&mut self, args: &Value) -> Result<Value, String> {
        let audio_path = args
            .get("audio_path")
            .and_then(Value::as_str)
            .map(PathBuf::from)
            .or_else(|| {
                let mut refs = Vec::new();
                collect_asset_refs(&self.root, &mut refs);
                refs.into_iter().find_map(|r| {
                    let k = r.get("kind").and_then(Value::as_str)?;
                    if k == "video" || k == "audio" {
                        let p = PathBuf::from(r.get("src")?.as_str()?);
                        if p.exists() {
                            return Some(p);
                        }
                    }
                    None
                })
            })
            .ok_or_else(|| {
                "Parameter 'audio_path' tidak diberikan dan tidak ada file video/audio lokal di proyek."
                    .to_string()
            })?;

        let provider_id = args
            .get("provider_id")
            .and_then(Value::as_str)
            .map(str::to_string)
            .or_else(|| self.preferred_stt_provider.clone());
        let language = args
            .get("language")
            .and_then(Value::as_str)
            .unwrap_or("auto");

        let req = AiRequest {
            capability: AiCapability::SpeechToText,
            provider_id,
            prompt: None,
            params: json!({
                "audio_path": audio_path.to_string_lossy(),
                "language": language,
            }),
            inputs: vec![AiMediaInput::FilePath(audio_path.clone())],
        };
        let cancel = AtomicBool::new(false);
        let output = self
            .ai
            .execute(&req, &cancel, &|_| {})
            .map_err(|e| format!("Auto Subtitle STT gagal: {e}"))?;

        let (words, full_text) = match output {
            AiOutput::Transcript { words, full_text } => (words, full_text),
            _ => return Err("Provider STT tidak mengembalikan Transcript".to_string()),
        };

        let word_json: Vec<Value> = words
            .iter()
            .map(|w| {
                json!({
                    "word": w.word,
                    "start": w.start_sec,
                    "end": w.end_sec,
                })
            })
            .collect();

        let cap_args = json!({
            "track_name": args.get("track_name").and_then(Value::as_str).unwrap_or("Auto Subtitle"),
            "max_words_per_caption": args.get("max_words_per_caption").and_then(Value::as_u64).unwrap_or(5),
            "words": word_json,
        });

        let cap_res = self.execute_tool("add_caption_track", cap_args)?;
        Ok(json!({
            "ok": true,
            "word_count": words.len(),
            "full_text": full_text,
            "caption_track": cap_res,
        }))
    }

    /// Menjalankan server MCP standar JSON-RPC 2.0 via stdio (untuk Claude Desktop, Cursor, VS Code).
    pub fn serve_stdio(&mut self) -> io::Result<()> {
        self.serve_stdio_with_path(None)
    }

    /// Menjalankan server MCP stdio dengan auto-save otomatis ke file `.rona` setiap kali ada mutasi.
    pub fn serve_stdio_with_path(&mut self, project_path: Option<&std::path::Path>) -> io::Result<()> {
        let stdin = io::stdin();
        let mut stdout = io::stdout();

        for line in stdin.lock().lines() {
            let line = line?;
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
                    writeln!(stdout, "{}", serde_json::to_string(&err_resp).unwrap_or_default())?;
                    stdout.flush()?;
                    continue;
                }
            };

            if req.method == "notifications/initialized" {
                continue;
            }

            let should_autosave = project_path.is_some()
                && req.method == "tools/call"
                && !matches!(
                    req.params
                        .as_ref()
                        .and_then(|p| p.get("name"))
                        .and_then(Value::as_str)
                        .unwrap_or(""),
                    "get_rona_api" | "inspect_project" | "list_ai_providers" | "list_assets" | "get_script"
                );
            let resp = match req.method.as_str() {
                "initialize" => McpResponse {
                    jsonrpc: "2.0".to_string(),
                    id: req.id,
                    result: Some(json!({
                        "protocolVersion": "2024-11-05",
                        "capabilities": { "tools": {} },
                        "serverInfo": {
                            "name": "rona-mcp",
                            "version": env!("CARGO_PKG_VERSION"),
                        }
                    })),
                    error: None,
                },
                "ping" => McpResponse {
                    jsonrpc: "2.0".to_string(),
                    id: req.id,
                    result: Some(json!({})),
                    error: None,
                },
                "tools/list" => McpResponse {
                    jsonrpc: "2.0".to_string(),
                    id: req.id,
                    result: Some(json!({
                        "tools": RonaMcpServer::standard_tools()
                    })),
                    error: None,
                },
                _ => RonaMcpServer::handle_request_with_session(self, req),
            };

            if should_autosave && resp.error.is_none() {
                if let Some(path) = project_path {
                    let pkg = rona_core::RonaPackage::new(self.root.clone());
                    let _ = rona_core::save_rona(path, &pkg);
                }
            }
            writeln!(stdout, "{}", serde_json::to_string(&resp).unwrap_or_default())?;
            stdout.flush()?;
        }
        Ok(())
    }
}

impl RonaMcpServer {
    /// Daftar tool MCP standar yang ringkas berbasis API Rona Script (single source of truth).
    pub fn standard_tools() -> Vec<McpTool> {
        const STANDARD_NAMES: &[&str] = &[
            "get_rona_api",
            "run_rona_script",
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

    /// Mengekspor tool MCP standar (Rona Script-first) dalam format OpenAI Function Calling (`tools: [...]`).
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
}

#[cfg(test)]
mod extended_tests {
    use crate::{RonaMcpServer, RonaMcpSession};
    use rona_core::{Bindable, Rona, RonaBody, RonaKind};
    use serde_json::json;

    #[test]
    fn openai_tools_uses_lean_rona_script_standard_surface() {
        let tools = RonaMcpServer::openai_tools();
        assert_eq!(tools.len(), 6);
        let names: Vec<&str> = tools
            .iter()
            .filter_map(|t| t.pointer("/function/name").and_then(|v| v.as_str()))
            .collect();
        assert_eq!(
            names,
            vec![
                "get_rona_api",
                "run_rona_script",
                "edit_clip",
                "auto_subtitle",
                "generate_image_asset",
                "list_ai_providers",
            ]
        );
    }

    #[test]
    fn get_rona_api_and_run_rona_script_mutate_project() {
        let mut session = RonaMcpSession::default_project("Demo", 1920, 1080, 30);

        let api = session
            .execute_tool("get_rona_api", json!({ "include_project": true }))
            .expect("get_rona_api failed");
        assert!(api["api_count"].as_u64().unwrap_or(0) > 10);
        assert_eq!(api["project"]["title"], "Demo");

        let res = session
            .execute_tool(
                "run_rona_script",
                json!({
                    "script": r##"
                        rona.doc.set({ width: 1080, height: 1920, fps: 60 });
                        rona.node.add("rect", { name: "BgCard", x: 40, y: 80, width: 1000, height: 400, fill: "#18181c" });
                        rona.node.add("text", { name: "Judul", text: "Halo Rona", x: 100, y: 160, font_size: 48 });
                    "##
                }),
            )
            .expect("run_rona_script failed");
        assert_eq!(res["ok"], true);
        assert_eq!(session.root.canvas.as_ref().unwrap().width, 1080);
        assert_eq!(session.root.canvas.as_ref().unwrap().height, 1920);
        assert!(session.root.children.iter().any(|c| c.name == "BgCard"));
        assert!(session.root.children.iter().any(|c| c.name == "Judul"));
        // Non-persistent run should not overwrite root.script
        assert!(session.root.script.is_none());
    }

    #[test]
    fn edit_clip_split_and_trim_work() {
        let mut session = RonaMcpSession::default_project("Demo", 1920, 1080, 30);
        let mut track = Rona::new(RonaKind::Layer, "Video 1", RonaBody::Empty);
        let mut clip = Rona::new(
            RonaKind::Clip,
            "Intro Clip",
            RonaBody::Video {
                asset_id: None,
                src: Bindable::Static("/tmp/demo.mp4".to_string()),
                width: 1920.0,
                height: 1080.0,
                fit: rona_core::MediaFit::Cover,
                in_point: 0.0,
                speed: 1.0,
                reversed: false,
                loop_media: false,
                freeze_frame: None,
            },
        );
        clip.timing.start = 0.0;
        clip.timing.duration = Some(10.0);
        let clip_id = clip.id;
        track.children.push(clip);
        session.root.children.push(track);

        let clip_res = session
            .execute_tool(
                "edit_clip",
                json!({
                    "action": "trim",
                    "clip_id": clip_id.to_string(),
                    "start": 1.5,
                    "duration": 6.0,
                    "speed": 1.25,
                    "in_point": 0.5
                }),
            )
            .expect("edit_clip trim failed");
        assert_eq!(clip_res["timing"]["start"], 1.5);

        let split_res = session
            .execute_tool(
                "edit_clip",
                json!({
                    "action": "split",
                    "clip_id": clip_id.to_string(),
                    "split_time": 4.0
                }),
            )
            .expect("split failed");
        assert!(split_res["right_clip_id"].as_str().is_some());
    }

    #[test]
    fn run_rona_script_creates_star_polygon_ellipse_and_path() {
        let mut session = RonaMcpSession::default_project("Shapes", 1080, 1080, 30);
        let res = session
            .execute_tool(
                "run_rona_script",
                json!({
                    "script": r##"
                        rona.node.add("star", { name: "Bintang", x: 540, y: 540, sides: 5, radius: 120, inner_radius: 50, fill: "#FFD700" });
                        rona.node.add("polygon", { name: "Hex", x: 200, y: 200, sides: 6, radius: 80, fill: "#4F46E5" });
                        rona.node.add("ellipse", { name: "Oval", x: 300, y: 300, rx: 90, ry: 45, fill: "#C084FC" });
                        rona.node.add("path", { name: "Tri", x: 400, y: 400, d: "M 0 0 L 80 0 L 40 70 Z", fill: "#4ADE80" });
                    "##
                }),
            )
            .expect("run_rona_script shapes failed");
        assert_eq!(res["ok"], true);
        let star = session.root.children.iter().find(|n| n.name == "Bintang").expect("Bintang missing");
        match &star.body {
            RonaBody::Polygon { sides, radius, inner_radius, .. } => {
                assert_eq!(*sides, 5);
                assert_eq!(*radius, 120.0);
                assert_eq!(*inner_radius, Some(50.0));
            }
            other => panic!("Expected Polygon for star, got {other:?}"),
        }
        assert!(session.root.children.iter().any(|n| n.name == "Hex"));
        assert!(session.root.children.iter().any(|n| n.name == "Oval"));
        assert!(session.root.children.iter().any(|n| n.name == "Tri"));
    }
}
