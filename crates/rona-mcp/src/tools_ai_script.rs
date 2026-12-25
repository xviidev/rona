//! Tool MCP untuk Rona Script (`ScriptRuntime`), aset scene, dan orkestrasi AI (`AiRegistry`).

use std::path::PathBuf;
use std::sync::atomic::AtomicBool;

use rona_ai::{AiCapability, AiMediaInput, AiOutput, AiRequest};
use rona_core::{Bindable, Content, Frame, MediaFit, Node, ScriptEvalContext, Vec2};
use serde_json::{json, Value};

use crate::helpers::{
    find_node_by_id, find_node_by_id_mut, parse_ai_capability, sanitize_filename, serialize_ai_output, slugify,
};
use crate::RonaMcpSession;

fn collect_asset_refs(node: &Node, out: &mut Vec<Value>) {
    match &node.content {
        Content::Image { src, asset_id, .. } => out.push(json!({
            "node_id": node.id.to_string(),
            "name": node.name,
            "kind": "image",
            "src": src.fallback(),
            "asset_id": asset_id.map(|u| u.to_string()),
        })),
        Content::Video { src, asset_id, .. } => out.push(json!({
            "node_id": node.id.to_string(),
            "name": node.name,
            "kind": "video",
            "src": src.fallback(),
            "asset_id": asset_id.map(|u| u.to_string()),
        })),
        Content::Audio { src, asset_id, .. } => out.push(json!({
            "node_id": node.id.to_string(),
            "name": node.name,
            "kind": "audio",
            "src": src.fallback(),
            "asset_id": asset_id.map(|u| u.to_string()),
        })),
        _ => {}
    }
    for c in &node.children {
        collect_asset_refs(c, out);
    }
}

impl RonaMcpSession {
    /// Memvalidasi path berkas masukan dari agen sebelum dikirim ke provider AI.
    ///
    /// Path harus ada, berupa berkas, dan berada di bawah salah satu `input_roots` atau
    /// `asset_output_dir`. Tanpa root yang dikonfigurasi, semua path ditolak (aman secara
    /// default: agen tidak boleh mengirim berkas lokal sembarang ke layanan cloud).
    pub(crate) fn resolve_input_path(&self, raw: &str) -> Result<PathBuf, String> {
        let canonical = std::fs::canonicalize(raw)
            .map_err(|e| format!("File '{raw}' tidak dapat diakses: {e}"))?;
        if !canonical.is_file() {
            return Err(format!("'{raw}' bukan berkas"));
        }
        let allowed = self
            .input_roots
            .iter()
            .chain(self.asset_output_dir.iter())
            .filter_map(|root| std::fs::canonicalize(root).ok())
            .any(|root| canonical.starts_with(&root));
        if allowed {
            Ok(canonical)
        } else {
            Err(format!(
                "File '{raw}' berada di luar direktori yang diizinkan; konfigurasikan input_roots atau asset_output_dir"
            ))
        }
    }

    pub(crate) fn tool_get_rona_api(&self, _args: &Value) -> Result<Value, String> {
        let catalog = rona_script::build_script_catalog(&self.catalog);
        Ok(json!({
            "schema_version": rona_core::CURRENT_SCHEMA_VERSION,
            "engine": self.script_runtime.as_ref().map(|r| r.engine_name()).unwrap_or("none"),
            "scene": {
                "name": self.scene.root.name,
                "width": self.scene.width,
                "height": self.scene.height,
                "fps": self.scene.fps,
                "duration": self.scene.effective_duration(),
                "children_count": self.scene.root.children.len(),
                "has_live_script": self.scene.root.script.as_ref().is_some_and(|s| !s.trim().is_empty()),
            },
            "lifecycle": {
                "one_shot_bake": "Use `run_rona_script` to mutate the base Scene tree permanently (create nodes, set styles, inject keyframes via node.anim.setKeyframe). Leaves gizmos 100% free and adds zero per-frame render overhead.",
                "live_per_frame": "Use `set_script` to attach a reactive per-frame script evaluated on every frame (using `t`, `progress`, `inputs`). Unconditional writes (`node.x = ...`) lock that axis; relative writes (`node.x += ...`) keep the base editable.",
            },
            "quick_examples": [
                "const title = scene.querySelector('#Title'); if (title && t > 2) title.style.fill = '#FF0000';",
                "const badge = scene.createNode('text', { name: 'Badge', text: 'NEW', frame: { x: 80, y: 120, width: 320, height: 80 }, style: { opacity: 0.9, corners: [16,16,16,16] }, textStyle: { fontSize: 48, fontWeight: 700 } }); scene.root.append(badge);",
                "title.anim.setKeyframe('frame.x', 0.0, 100, 'ease_out'); title.anim.setKeyframe('frame.x', 1.5, 540, 'ease_in_out');",
                "title.addEffect('base:blur', { radius: 8 });"
            ],
            "catalog": catalog,
        }))
    }

    pub(crate) fn tool_run_rona_script(&mut self, args: &Value) -> Result<Value, String> {
        let script = args
            .get("script")
            .and_then(Value::as_str)
            .ok_or_else(|| "Missing 'script'".to_string())?;
        let time = args.get("time").and_then(Value::as_f64).unwrap_or(0.0);

        let runtime = self
            .script_runtime
            .as_ref()
            .ok_or_else(|| "No ScriptRuntime registered on RonaMcpSession".to_string())?;

        let ctx = ScriptEvalContext {
            time,
            duration: self.scene.effective_duration().unwrap_or(10.0),
            scene_width: self.scene.width,
            scene_height: self.scene.height,
            fps: self.scene.fps,
            inputs: self.inputs.clone(),
            assets: Vec::new(),
            current_node_id: None,
            local_time: time,
        };

        // Jalankan pada salinan kerja: skrip yang gagal di tengah jalan tidak boleh meninggalkan
        // scene dalam keadaan termutasi sebagian.
        let mut working = self.scene.clone();
        let out = runtime.run_eval(script, &mut working, &ctx)?;
        self.scene = working;
        for (k, v) in &out.overrides {
            self.inputs.insert(k.clone(), v.clone());
        }

        Ok(json!({
            "ok": true,
            "engine": runtime.engine_name(),
            "mutations_applied": out.mutations_applied,
            "overrides": out.overrides,
            "logs": out.logs,
            "controlled_nodes": out.controlled_nodes,
        }))
    }

    pub(crate) fn tool_get_script(&self, args: &Value) -> Result<Value, String> {
        let target = if args.get("node_id").is_some() || args.get("node_name").is_some() {
            let id = self.resolve_target_id(args, "node_id", "node_name")?;
            find_node_by_id(&self.scene.root, id)
                .ok_or_else(|| format!("Node '{id}' not found"))?
        } else {
            &self.scene.root
        };
        Ok(json!({
            "node_id": target.id.to_string(),
            "name": target.name,
            "script": target.script,
        }))
    }

    pub(crate) fn tool_set_script(&mut self, args: &Value) -> Result<Value, String> {
        let script = args.get("script").and_then(Value::as_str).map(ToOwned::to_owned);
        let target_id = if args.get("node_id").is_some() || args.get("node_name").is_some() {
            self.resolve_target_id(args, "node_id", "node_name")?
        } else {
            self.scene.root.id
        };
        let target = find_node_by_id_mut(&mut self.scene.root, target_id)
            .ok_or_else(|| format!("Node '{target_id}' not found"))?;
        target.script = script.filter(|s| !s.trim().is_empty());
        Ok(json!({
            "ok": true,
            "node_id": target.id.to_string(),
            "has_script": target.script.is_some(),
        }))
    }

    pub(crate) fn tool_list_assets(&self) -> Result<Value, String> {
        let mut refs = Vec::new();
        collect_asset_refs(&self.scene.root, &mut refs);
        let generated: Vec<Value> = self
            .generated_assets
            .iter()
            .map(|(name, path)| {
                json!({
                    "name": name,
                    "path": path.to_string_lossy(),
                })
            })
            .collect();
        Ok(json!({
            "scene_assets_count": refs.len(),
            "scene_assets": refs,
            "generated_assets": generated,
        }))
    }

    pub(crate) fn tool_list_ai_providers(&self, args: &Value) -> Result<Value, String> {
        let providers = if let Some(cap_val) = args.get("capability") {
            let cap = parse_ai_capability(cap_val)?;
            self.ai.providers_for(&cap)
        } else {
            self.ai.list_providers()
        };
        Ok(json!({
            "count": providers.len(),
            "providers": providers,
        }))
    }

    pub(crate) fn tool_run_ai_task(&mut self, args: &Value) -> Result<Value, String> {
        let cap_val = args
            .get("capability")
            .ok_or_else(|| "Missing 'capability'".to_string())?;
        let capability = parse_ai_capability(cap_val)?;
        let provider_id = args
            .get("provider_id")
            .and_then(Value::as_str)
            .map(ToOwned::to_owned);
        let prompt = args
            .get("prompt")
            .and_then(Value::as_str)
            .map(ToOwned::to_owned);
        let params = args.get("params").cloned().unwrap_or_else(|| json!({}));
        let mut inputs = Vec::new();
        if let Some(fp) = args.get("file_path").and_then(Value::as_str) {
            inputs.push(AiMediaInput::FilePath(self.resolve_input_path(fp)?));
        }

        let req = AiRequest {
            capability,
            provider_id,
            prompt,
            params,
            inputs,
        };
        let cancel = AtomicBool::new(false);
        let output = self
            .ai
            .execute(&req, &cancel, &|_| {})
            .map_err(|e| format!("AI execution failed: {e}"))?;
        serialize_ai_output(output)
    }

    pub(crate) fn tool_generate_image_asset(&mut self, args: &Value) -> Result<Value, String> {
        let prompt = args
            .get("prompt")
            .and_then(Value::as_str)
            .ok_or_else(|| "Missing 'prompt'".to_string())?;
        let provider_id = args
            .get("provider_id")
            .and_then(Value::as_str)
            .map(ToOwned::to_owned);
        let name = args
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or("Generated Image");
        let add_to_scene = args
            .get("add_to_scene")
            .and_then(Value::as_bool)
            .unwrap_or(true);

        let req = AiRequest {
            capability: AiCapability::TextToImage,
            provider_id,
            prompt: Some(prompt.to_string()),
            params: args.get("params").cloned().unwrap_or_else(|| json!({})),
            inputs: Vec::new(),
        };
        let cancel = AtomicBool::new(false);
        let output = self
            .ai
            .execute(&req, &cancel, &|_| {})
            .map_err(|e| format!("Image generation failed: {e}"))?;

        let (filename, bytes) = match output {
            AiOutput::MediaAsset {
                filename, bytes, ..
            } => (filename, bytes),
            other => return Err(format!("Unexpected AI output for TextToImage: {other:?}")),
        };

        let saved_path = if let Some(ref dir) = self.asset_output_dir {
            std::fs::create_dir_all(dir)
                .map_err(|e| format!("Failed to create asset directory: {e}"))?;
            // `filename` berasal dari provider AI (tak tepercaya): wajib dinormalisasi agar
            // tidak bisa menulis ke luar `asset_output_dir`.
            let out_name = sanitize_filename(&filename)
                .unwrap_or_else(|| format!("{}.png", slugify(name)));
            let full = dir.join(&out_name);
            std::fs::write(&full, &bytes)
                .map_err(|e| format!("Failed to write generated asset: {e}"))?;
            self.generated_assets.push((name.to_string(), full.clone()));
            full.to_string_lossy().to_string()
        } else {
            filename.clone()
        };

        let mut node_id = None;
        if add_to_scene {
            let mut img_node = Node::new(
                name,
                Content::Image {
                    asset_id: None,
                    src: Bindable::Static(saved_path.clone()),
                    fit: MediaFit::Contain,
                    focal: Vec2::HALF,
                },
            );
            img_node.frame = Frame::sized(self.scene.width as f32, self.scene.height as f32);
            node_id = Some(img_node.id.to_string());
            self.scene.root.children.push(img_node);
        }

        Ok(json!({
            "ok": true,
            "filename": filename,
            "saved_path": saved_path,
            "byte_len": bytes.len(),
            "node_id": node_id,
        }))
    }

    pub(crate) fn tool_auto_subtitle(&mut self, args: &Value) -> Result<Value, String> {
        let file_path = args
            .get("file_path")
            .and_then(Value::as_str)
            .ok_or_else(|| "Missing 'file_path'".to_string())?;
        let provider_id = args
            .get("provider_id")
            .and_then(Value::as_str)
            .map(ToOwned::to_owned)
            .or_else(|| self.preferred_stt_provider.clone());
        let track_name = args
            .get("track_name")
            .and_then(Value::as_str)
            .unwrap_or("Auto Subtitles");
        let words_per_caption = args
            .get("words_per_caption")
            .and_then(Value::as_u64)
            .unwrap_or(4);

        let req = AiRequest {
            capability: AiCapability::SpeechToText,
            provider_id,
            prompt: None,
            params: args.get("params").cloned().unwrap_or_else(|| json!({})),
            inputs: vec![AiMediaInput::FilePath(self.resolve_input_path(file_path)?)],
        };
        let cancel = AtomicBool::new(false);
        let output = self
            .ai
            .execute(&req, &cancel, &|_| {})
            .map_err(|e| format!("Speech-to-text failed: {e}"))?;

        let (words, full_text) = match output {
            AiOutput::Transcript { words, full_text } => (words, full_text),
            other => return Err(format!("Unexpected AI output for SpeechToText: {other:?}")),
        };

        let caption_res = self.tool_add_caption_track(&json!({
            "track_name": track_name,
            "words": words,
            "words_per_caption": words_per_caption,
        }))?;

        Ok(json!({
            "ok": true,
            "full_text": full_text,
            "word_count": words.len(),
            "caption_track": caption_res,
        }))
    }
}
