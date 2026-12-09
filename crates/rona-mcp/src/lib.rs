mod extended_tools;
mod timeline_tools;

use std::collections::HashMap;
use std::io::Cursor;
use std::sync::atomic::AtomicBool;

use rona_ai::{AiCapability, AiMediaInput, AiOutput, AiRegistry, AiRequest, RonaPatch};
use rona_core::{
    build_caption_clips_from_words, evaluate_rona, save_rona_bytes, Bindable, CanvasBackground,
    CanvasSpec, CaptionStyle, ColorAdjust, EasingKind, FilterEffect, InputDef, InputKind, Keyframe,
    LoopMode, MaskCombineMode, MaskKind, MaskSpec, MotionPreset, Paint, Rona, RonaBody, RonaKind,
    RonaPackage, RonaPlacement, RonaStyle, RonaTiming, ShaderUniform, StrokeSpec, TextAlign,
    TextBackground, TextDoc, TextSpan, TransitionKind, WordTimestamp,
};
use rona_render::{AssetStore, RenderConfig, RenderContext};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use uuid::Uuid;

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

/// Interactive Co-Editor, WGSL Effect/Transition Creator, and AI Orchestration session.
pub struct RonaMcpSession {
    pub root: Rona,
    pub inputs: HashMap<String, Value>,
    pub ai: AiRegistry,
    pub asset_output_dir: Option<std::path::PathBuf>,
    pub preferred_stt_provider: Option<String>,
    pub generated_assets: Vec<(String, std::path::PathBuf)>,
}

impl RonaMcpSession {
    /// Creates a new MCP editing session around an existing `Rona` root tree with default AI providers.
    pub fn new(root: Rona) -> Self {
        Self {
            root,
            inputs: HashMap::new(),
            ai: AiRegistry::with_defaults(),
            asset_output_dir: None,
            preferred_stt_provider: None,
            generated_assets: Vec::new(),
        }
    }

    /// Creates a new MCP session with a custom `AiRegistry`.
    pub fn with_ai_registry(root: Rona, ai: AiRegistry) -> Self {
        Self {
            root,
            inputs: HashMap::new(),
            ai,
            asset_output_dir: None,
            preferred_stt_provider: None,
            generated_assets: Vec::new(),
        }
    }

    /// Creates a blank project session with the given title and canvas dimensions.
    pub fn default_project(title: impl Into<String>, width: u32, height: u32, fps: u32) -> Self {
        let root = Rona::new(RonaKind::Project, title, RonaBody::Empty).with_canvas(CanvasSpec {
            width: width.max(64),
            height: height.max(64),
            fps: fps.max(1),
            background: Some(CanvasBackground::solid("#121216")),
        });
        Self::new(root)
    }

    /// Executes any Rona MCP tool by name against the active session.
    pub fn execute_tool(&mut self, tool_name: &str, args: Value) -> Result<Value, String> {
        tracing::debug!(tool = %tool_name, "Executing Rona MCP tool");
        match tool_name {
            "inspect_project" => self.tool_inspect_project(&args),
            "set_input" => self.tool_set_input(&args),
            "add_node" => self.tool_add_node(&args),
            "remove_node" => self.tool_remove_node(&args),
            "set_keyframes" => self.tool_set_keyframes(&args),
            "set_mask" => self.tool_set_mask(&args),
            "add_caption_track" => self.tool_add_caption_track(&args),
            "create_shader_effect" => self.tool_create_shader_effect(&args),
            "create_transition" => self.tool_create_transition(&args),
            "apply_filter" => self.tool_apply_filter(&args),
            "create_text_or_template" => self.tool_create_text_or_template(&args),
            "list_ai_providers" => self.tool_list_ai_providers(&args),
            "run_ai_task" => self.tool_run_ai_task(&args),
            "add_track" => self.tool_add_track(&args),
            "set_track_state" => self.tool_set_track_state(&args),
            "add_adjustment_layer" => self.tool_add_adjustment_layer(&args),
            "set_speed_ramp" => self.tool_set_speed_ramp(&args),
            "create_compound_clip" => self.tool_create_compound_clip(&args),
            "ungroup_compound_clip" => self.tool_ungroup_compound_clip(&args),
            "set_track_matte" => self.tool_set_track_matte(&args),
            "update_shader_uniforms" => self.tool_update_shader_uniforms(&args),
            "render_preview_frame" => self.tool_render_preview_frame(&args),
            "get_rona_api" => self.tool_get_rona_api(&args),
            "run_rona_script" => self.tool_run_rona_script(&args),
            "update_node" => self.tool_update_node(&args),
            "edit_clip" => self.tool_edit_clip(&args),
            "set_doc_settings" => self.tool_set_doc_settings(&args),
            "get_script" => self.tool_get_script(&args),
            "set_script" => self.tool_set_script(&args),
            "list_assets" => self.tool_list_assets(),
            "generate_image_asset" => self.tool_generate_image_asset(&args),
            "auto_subtitle" => self.tool_auto_subtitle(&args),
            _ => Err(format!("Unknown MCP tool: '{tool_name}'")),
        }
    }

    fn tool_inspect_project(&self, args: &Value) -> Result<Value, String> {
        let include_tree = args
            .get("include_tree")
            .and_then(Value::as_bool)
            .unwrap_or(true);

        let target = if let Some(id_str) = args.get("node_id").and_then(Value::as_str) {
            let id = parse_uuid(id_str, "node_id")?;
            self.root
                .find_by_id(id)
                .ok_or_else(|| format!("Node '{id}' not found"))?
        } else {
            &self.root
        };

        let mut summary = json!({
            "root_id": self.root.id.to_string(),
            "target_id": target.id.to_string(),
            "name": target.name,
            "kind": target.kind,
            "node_count": target.node_count(),
            "effective_duration": target.effective_duration(),
            "canvas": self.root.canvas,
            "defined_inputs": self.root.inputs,
            "active_inputs": self.inputs,
            "child_count": target.children.len(),
        });

        if include_tree {
            summary["tree"] = serde_json::to_value(target)
                .map_err(|e| format!("Failed to serialize Rona tree: {e}"))?;
        } else {
            let children: Vec<Value> = target
                .children
                .iter()
                .map(|c| {
                    json!({
                        "id": c.id.to_string(),
                        "name": c.name,
                        "kind": c.kind,
                        "start": c.timing.start,
                        "duration": c.timing.duration,
                        "child_count": c.children.len(),
                        "filter_count": c.style.filters.len(),
                        "mask_count": c.style.masks.len(),
                        "keyframe_count": c.anim.keyframes.len(),
                    })
                })
                .collect();
            summary["children"] = Value::Array(children);
        }

        Ok(summary)
    }

    fn tool_set_input(&mut self, args: &Value) -> Result<Value, String> {
        let key = args
            .get("key")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| "Missing required non-empty string field 'key'".to_string())?
            .to_string();

        let value = args
            .get("value")
            .cloned()
            .ok_or_else(|| "Missing required field 'value'".to_string())?;

        self.inputs.insert(key.clone(), value.clone());

        if let Some(def_val) = args.get("input_def") {
            let def: InputDef = serde_json::from_value(def_val.clone())
                .map_err(|e| format!("Invalid 'input_def': {e}"))?;
            upsert_input_def(&mut self.root.inputs, def);
        } else if args
            .get("register_def")
            .and_then(Value::as_bool)
            .unwrap_or(false)
        {
            let kind = infer_input_kind(&value);
            let label = args
                .get("label")
                .and_then(Value::as_str)
                .map(ToOwned::to_owned)
                .unwrap_or_else(|| key.clone());
            upsert_input_def(
                &mut self.root.inputs,
                InputDef {
                    key: key.clone(),
                    label,
                    kind,
                    default_value: value.clone(),
                    group: None,
                    description: None,
                },
            );
        }

        Ok(json!({
            "key": key,
            "value": value,
            "total_active_inputs": self.inputs.len(),
        }))
    }

    fn tool_add_node(&mut self, args: &Value) -> Result<Value, String> {
        let parent_id = match args.get("parent_id").and_then(Value::as_str) {
            Some(s) if !s.is_empty() => parse_uuid(s, "parent_id")?,
            _ => self.root.id,
        };

        let node = if let Some(node_val) = args.get("node") {
            serde_json::from_value::<Rona>(node_val.clone())
                .map_err(|e| format!("Invalid 'node' payload: {e}"))?
        } else {
            let name = args
                .get("name")
                .and_then(Value::as_str)
                .unwrap_or("Untitled Node")
                .to_string();
            let kind = match args.get("kind") {
                Some(v) => serde_json::from_value::<RonaKind>(v.clone())
                    .map_err(|e| format!("Invalid 'kind': {e}"))?,
                None => RonaKind::Layer,
            };
            let body = match args.get("body") {
                Some(v) => serde_json::from_value::<RonaBody>(v.clone())
                    .map_err(|e| format!("Invalid 'body': {e}"))?,
                None => RonaBody::Empty,
            };
            let mut n = Rona::new(kind, name, body);
            if let Some(t) = args.get("timing") {
                n.timing = serde_json::from_value::<RonaTiming>(t.clone())
                    .map_err(|e| format!("Invalid 'timing': {e}"))?;
            }
            if let Some(p) = args.get("placement") {
                n.placement = serde_json::from_value::<RonaPlacement>(p.clone())
                    .map_err(|e| format!("Invalid 'placement': {e}"))?;
            }
            if let Some(s) = args.get("style") {
                n.style = serde_json::from_value::<RonaStyle>(s.clone())
                    .map_err(|e| format!("Invalid 'style': {e}"))?;
            }
            if let Some(inputs_val) = args.get("inputs") {
                n.inputs = serde_json::from_value::<Vec<InputDef>>(inputs_val.clone())
                    .map_err(|e| format!("Invalid 'inputs': {e}"))?;
            }
            n
        };

        let node_id = node.id;
        let node_name = node.name.clone();
        let node_kind = node.kind.clone();

        let parent = self
            .root
            .find_by_id_mut(parent_id)
            .ok_or_else(|| format!("Parent node '{parent_id}' not found"))?;
        parent.children.push(node);

        Ok(json!({
            "node_id": node_id.to_string(),
            "parent_id": parent_id.to_string(),
            "name": node_name,
            "kind": node_kind,
            "root_node_count": self.root.node_count(),
        }))
    }

    fn tool_remove_node(&mut self, args: &Value) -> Result<Value, String> {
        let id_str = args
            .get("node_id")
            .and_then(Value::as_str)
            .ok_or_else(|| "Missing required string field 'node_id'".to_string())?;
        let target_id = parse_uuid(id_str, "node_id")?;
        if target_id == self.root.id {
            return Err("Cannot remove the root project node".to_string());
        }

        let removed = remove_node_recursive(&mut self.root, target_id);
        match removed {
            Some(node) => Ok(json!({
                "removed": true,
                "node_id": node.id.to_string(),
                "name": node.name,
                "root_node_count": self.root.node_count(),
            })),
            None => Err(format!("Node '{target_id}' not found")),
        }
    }

    fn tool_set_keyframes(&mut self, args: &Value) -> Result<Value, String> {
        let id_str = args
            .get("node_id")
            .and_then(Value::as_str)
            .ok_or_else(|| "Missing required string field 'node_id'".to_string())?;
        let target_id = parse_uuid(id_str, "node_id")?;

        let keyframes: Vec<Keyframe> = match args.get("keyframes") {
            Some(v) => serde_json::from_value(v.clone())
                .map_err(|e| format!("Invalid 'keyframes': {e}"))?,
            None => Vec::new(),
        };

        let replace = args
            .get("replace")
            .and_then(Value::as_bool)
            .unwrap_or(true);

        let node = self
            .root
            .find_by_id_mut(target_id)
            .ok_or_else(|| format!("Node '{target_id}' not found"))?;

        if replace {
            node.anim.keyframes = keyframes;
        } else {
            node.anim.keyframes.extend(keyframes);
        }
        node.anim.keyframes.sort_by(|a, b| {
            a.time
                .partial_cmp(&b.time)
                .unwrap_or(std::cmp::Ordering::Equal)
        });

        if let Some(lm) = args.get("loop_mode") {
            node.anim.loop_mode = serde_json::from_value::<LoopMode>(lm.clone())
                .map_err(|e| format!("Invalid 'loop_mode': {e}"))?;
        }
        if let Some(presets) = args.get("in_presets") {
            node.anim.in_presets = serde_json::from_value::<Vec<MotionPreset>>(presets.clone())
                .map_err(|e| format!("Invalid 'in_presets': {e}"))?;
        }
        if let Some(presets) = args.get("out_presets") {
            node.anim.out_presets = serde_json::from_value::<Vec<MotionPreset>>(presets.clone())
                .map_err(|e| format!("Invalid 'out_presets': {e}"))?;
        }
        if let Some(presets) = args.get("loop_presets") {
            node.anim.loop_presets = serde_json::from_value::<Vec<MotionPreset>>(presets.clone())
                .map_err(|e| format!("Invalid 'loop_presets': {e}"))?;
        }

        Ok(json!({
            "node_id": target_id.to_string(),
            "keyframe_count": node.anim.keyframes.len(),
            "loop_mode": node.anim.loop_mode,
        }))
    }

    fn tool_set_mask(&mut self, args: &Value) -> Result<Value, String> {
        let id_str = args
            .get("node_id")
            .and_then(Value::as_str)
            .ok_or_else(|| "Missing required string field 'node_id'".to_string())?;
        let target_id = parse_uuid(id_str, "node_id")?;

        let replace = args
            .get("replace")
            .and_then(Value::as_bool)
            .unwrap_or(false);

        let mask = if let Some(mask_val) = args.get("mask") {
            serde_json::from_value::<MaskSpec>(mask_val.clone())
                .map_err(|e| format!("Invalid 'mask': {e}"))?
        } else {
            let mask_node_id = match args.get("mask_node_id").and_then(Value::as_str) {
                Some(s) if !s.is_empty() => Some(parse_uuid(s, "mask_node_id")?),
                _ => None,
            };
            let kind = match args.get("kind") {
                Some(v) => serde_json::from_value::<MaskKind>(v.clone())
                    .map_err(|e| format!("Invalid mask 'kind': {e}"))?,
                None => MaskKind::Alpha,
            };
            let mode = match args.get("mode") {
                Some(v) => serde_json::from_value::<MaskCombineMode>(v.clone())
                    .map_err(|e| format!("Invalid mask 'mode': {e}"))?,
                None => MaskCombineMode::Add,
            };
            let feather = args
                .get("feather")
                .and_then(Value::as_f64)
                .unwrap_or(0.0) as f32;
            MaskSpec {
                mask_node_id,
                kind,
                mode,
                feather,
                keep_mask_visible: false,
            }
        };

        let node = self
            .root
            .find_by_id_mut(target_id)
            .ok_or_else(|| format!("Node '{target_id}' not found"))?;

        if replace {
            node.style.masks = vec![mask];
        } else {
            node.style.masks.push(mask);
        }

        Ok(json!({
            "node_id": target_id.to_string(),
            "mask_count": node.style.masks.len(),
            "masks": node.style.masks,
        }))
    }

    fn tool_add_caption_track(&mut self, args: &Value) -> Result<Value, String> {
        let words_val = args
            .get("words")
            .ok_or_else(|| "Missing required array field 'words'".to_string())?;
        let words: Vec<WordTimestamp> = serde_json::from_value(words_val.clone())
            .map_err(|e| format!("Invalid 'words' array: {e}"))?;

        let style = match args.get("style") {
            Some(v) if !v.is_null() => serde_json::from_value::<CaptionStyle>(v.clone())
                .map_err(|e| format!("Invalid 'style': {e}"))?,
            _ => CaptionStyle::default(),
        };

        let max_words_per_clip = args
            .get("max_words_per_clip")
            .and_then(Value::as_u64)
            .map(|n| n as usize)
            .unwrap_or(4);

        let track_name = args
            .get("track_name")
            .and_then(Value::as_str)
            .unwrap_or("Captions")
            .to_string();

        let parent_id = match args.get("parent_id").and_then(Value::as_str) {
            Some(s) if !s.is_empty() => parse_uuid(s, "parent_id")?,
            _ => self.root.id,
        };

        let clips = build_caption_clips_from_words(&words, &style, max_words_per_clip);
        let clip_ids: Vec<String> = clips.iter().map(|c| c.id.to_string()).collect();
        let clip_count = clips.len();

        let mut track = Rona::new(RonaKind::Group, track_name, RonaBody::Empty);
        track.placement.z_index = args
            .get("z_index")
            .and_then(Value::as_i64)
            .unwrap_or(100) as i32;
        track.children = clips;
        let track_id = track.id;

        let parent = self
            .root
            .find_by_id_mut(parent_id)
            .ok_or_else(|| format!("Parent node '{parent_id}' not found"))?;
        parent.children.push(track);

        Ok(json!({
            "track_id": track_id.to_string(),
            "parent_id": parent_id.to_string(),
            "clip_count": clip_count,
            "clip_ids": clip_ids,
        }))
    }

    fn tool_create_shader_effect(&mut self, args: &Value) -> Result<Value, String> {
        let name = args
            .get("name")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| "Missing required non-empty string field 'name'".to_string())?
            .to_string();

        let wgsl = args
            .get("wgsl")
            .or_else(|| args.get("wgsl_inline"))
            .and_then(Value::as_str)
            .ok_or_else(|| "Missing required string field 'wgsl'".to_string())?
            .to_string();

        validate_wgsl_basic(&wgsl)?;

        let mix = args
            .get("mix")
            .and_then(Value::as_f64)
            .unwrap_or(1.0)
            .clamp(0.0, 1.0) as f32;

        let uniforms = parse_shader_uniforms(args.get("uniforms"))?;

        let wgsl_rel_path = args
            .get("wgsl_rel_path")
            .and_then(Value::as_str)
            .map(ToOwned::to_owned);

        let mut node = Rona::new(
            RonaKind::Effect,
            name.clone(),
            RonaBody::ShaderEffect {
                name: name.clone(),
                source: if let Some(ref rel) = wgsl_rel_path {
                    rona_core::ShaderSource::file(rel.clone())
                } else {
                    rona_core::ShaderSource::wgsl(wgsl.clone())
                },
                uniforms: uniforms.clone(),
                mix,
                requires: Vec::new(),
            },
        );

        if let Some(start) = args.get("start").and_then(Value::as_f64) {
            node.timing.start = start.max(0.0);
        }
        if let Some(dur) = args.get("duration").and_then(Value::as_f64) {
            node.timing.duration = Some(dur.max(0.05));
        }
        if let Some(z) = args.get("z_index").and_then(Value::as_i64) {
            node.placement.z_index = z as i32;
        }
        if let Some(inputs_val) = args.get("inputs") {
            node.inputs = serde_json::from_value::<Vec<InputDef>>(inputs_val.clone())
                .map_err(|e| format!("Invalid 'inputs': {e}"))?;
        }

        let package_rona = args
            .get("package_rona")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let attach_to_project = args
            .get("attach_to_project")
            .and_then(Value::as_bool)
            .unwrap_or(true);

        let package_info = if package_rona {
            let mut pkg = RonaPackage::new(node.clone());
            if let Some(ref rel) = wgsl_rel_path {
                pkg.assets.insert(rel.clone(), wgsl.as_bytes().to_vec());
            } else {
                let slug = slugify(&name);
                pkg.assets
                    .insert(format!("shaders/{slug}.wgsl"), wgsl.as_bytes().to_vec());
            }
            let bytes = save_rona_bytes(&pkg)
                .map_err(|e| format!("Failed to package shader effect into .rona bytes: {e}"))?;
            Some((encode_base64(&bytes), bytes.len()))
        } else {
            None
        };

        let node_id = node.id;
        let attached_parent = if attach_to_project {
            let parent_id = match args.get("parent_id").and_then(Value::as_str) {
                Some(s) if !s.is_empty() => parse_uuid(s, "parent_id")?,
                _ => self.root.id,
            };
            let parent = self
                .root
                .find_by_id_mut(parent_id)
                .ok_or_else(|| format!("Parent node '{parent_id}' not found"))?;
            parent.children.push(node);
            Some(parent_id.to_string())
        } else {
            None
        };

        let mut resp = json!({
            "node_id": node_id.to_string(),
            "name": name,
            "mix": mix,
            "uniform_count": uniforms.len(),
            "attached_parent_id": attached_parent,
        });

        if let Some((b64, byte_len)) = package_info {
            resp["rona_package_base64"] = Value::String(b64);
            resp["rona_package_bytes"] = json!(byte_len);
        }

        Ok(resp)
    }

    fn tool_create_transition(&mut self, args: &Value) -> Result<Value, String> {
        let name = args
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or("Custom Transition")
            .to_string();

        let custom_wgsl = args
            .get("custom_wgsl")
            .or_else(|| args.get("wgsl"))
            .and_then(Value::as_str)
            .map(ToOwned::to_owned);

        if let Some(ref code) = custom_wgsl {
            validate_wgsl_basic(code)?;
        }

        let kind = match args.get("kind") {
            Some(v) => serde_json::from_value::<TransitionKind>(v.clone())
                .map_err(|e| format!("Invalid transition 'kind': {e}"))?,
            None => {
                if custom_wgsl.is_some() {
                    TransitionKind::CustomWgsl
                } else {
                    TransitionKind::Crossfade
                }
            }
        };

        let duration = args
            .get("duration")
            .and_then(Value::as_f64)
            .unwrap_or(0.6)
            .max(0.05);

        let direction_deg = args
            .get("direction_deg")
            .and_then(Value::as_f64)
            .unwrap_or(0.0) as f32;

        let easing = match args.get("easing") {
            Some(v) => serde_json::from_value::<EasingKind>(v.clone())
                .map_err(|e| format!("Invalid 'easing': {e}"))?,
            None => EasingKind::EaseInOutCubic,
        };

        let target_a = match args.get("target_a").and_then(Value::as_str) {
            Some(s) if !s.is_empty() => Some(parse_uuid(s, "target_a")?),
            _ => None,
        };
        let target_b = match args.get("target_b").and_then(Value::as_str) {
            Some(s) if !s.is_empty() => Some(parse_uuid(s, "target_b")?),
            _ => None,
        };

        let mut uniforms = HashMap::new();
        if let Some(obj) = args.get("uniforms").and_then(Value::as_object) {
            for (k, v) in obj {
                let n = v
                    .as_f64()
                    .ok_or_else(|| format!("Transition uniform '{k}' must be a number"))?;
                uniforms.insert(k.clone(), n as f32);
            }
        }

        let mut node = Rona::new(
            RonaKind::Transition,
            name.clone(),
            RonaBody::Transition {
                kind,
                duration,
                direction_deg,
                easing,
                target_a,
                target_b,
                custom_wgsl: custom_wgsl.clone(),
                uniforms: uniforms.clone(),
            },
        );
        node.timing.start = args
            .get("start")
            .and_then(Value::as_f64)
            .unwrap_or(0.0)
            .max(0.0);
        node.timing.duration = Some(duration);

        let package_rona = args
            .get("package_rona")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let attach_to_project = args
            .get("attach_to_project")
            .and_then(Value::as_bool)
            .unwrap_or(true);

        let package_info = if package_rona {
            let mut pkg = RonaPackage::new(node.clone());
            if let Some(ref code) = custom_wgsl {
                let slug = slugify(&name);
                pkg.assets.insert(
                    format!("transitions/{slug}.wgsl"),
                    code.as_bytes().to_vec(),
                );
            }
            let bytes = save_rona_bytes(&pkg)
                .map_err(|e| format!("Failed to package transition into .rona bytes: {e}"))?;
            Some((encode_base64(&bytes), bytes.len()))
        } else {
            None
        };

        let node_id = node.id;
        let attached_parent = if attach_to_project {
            let parent_id = match args.get("parent_id").and_then(Value::as_str) {
                Some(s) if !s.is_empty() => parse_uuid(s, "parent_id")?,
                _ => self.root.id,
            };
            let parent = self
                .root
                .find_by_id_mut(parent_id)
                .ok_or_else(|| format!("Parent node '{parent_id}' not found"))?;
            parent.children.push(node);
            Some(parent_id.to_string())
        } else {
            None
        };

        let mut resp = json!({
            "node_id": node_id.to_string(),
            "name": name,
            "kind": kind,
            "duration": duration,
            "attached_parent_id": attached_parent,
        });
        if let Some((b64, byte_len)) = package_info {
            resp["rona_package_base64"] = Value::String(b64);
            resp["rona_package_bytes"] = json!(byte_len);
        }
        Ok(resp)
    }

    fn tool_apply_filter(&mut self, args: &Value) -> Result<Value, String> {
        let id_str = args
            .get("node_id")
            .and_then(Value::as_str)
            .ok_or_else(|| "Missing required string field 'node_id'".to_string())?;
        let target_id = parse_uuid(id_str, "node_id")?;

        let filter_val = args.get("filter").unwrap_or(args);
        let filter = parse_filter_effect(filter_val)?;

        let replace_same_kind = args
            .get("replace_same_kind")
            .and_then(Value::as_bool)
            .unwrap_or(false);

        let node = self
            .root
            .find_by_id_mut(target_id)
            .ok_or_else(|| format!("Node '{target_id}' not found"))?;

        if replace_same_kind {
            let target_disc = std::mem::discriminant(&filter);
            node.style
                .filters
                .retain(|existing| std::mem::discriminant(existing) != target_disc);
        }
        node.style.filters.push(filter.clone());

        Ok(json!({
            "node_id": target_id.to_string(),
            "applied_filter": filter,
            "filter_count": node.style.filters.len(),
        }))
    }

    fn tool_create_text_or_template(&mut self, args: &Value) -> Result<Value, String> {
        let name = args
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or("Text Layer")
            .to_string();

        let is_template = args
            .get("is_template")
            .and_then(Value::as_bool)
            .unwrap_or(false);

        let doc = if let Some(doc_val) = args.get("doc") {
            serde_json::from_value::<TextDoc>(doc_val.clone())
                .map_err(|e| format!("Invalid 'doc': {e}"))?
        } else {
            let spans = if let Some(spans_val) = args.get("spans") {
                serde_json::from_value::<Vec<TextSpan>>(spans_val.clone())
                    .map_err(|e| format!("Invalid 'spans': {e}"))?
            } else {
                let text = args
                    .get("text")
                    .and_then(Value::as_str)
                    .ok_or_else(|| {
                        "Provide either 'doc', 'spans', or 'text' for create_text_or_template"
                            .to_string()
                    })?;
                vec![TextSpan::plain(text)]
            };

            let mut d = TextDoc::from_spans(spans);
            if let Some(ff) = args.get("font_family").and_then(Value::as_str) {
                d.font_family = ff.to_string();
            }
            if let Some(fs) = args.get("font_size").and_then(Value::as_f64) {
                d.font_size = fs.max(4.0) as f32;
            }
            if let Some(fw) = args.get("font_weight").and_then(Value::as_u64) {
                d.font_weight = fw.clamp(100, 900) as u16;
            }
            if let Some(italic) = args.get("italic").and_then(Value::as_bool) {
                d.italic = italic;
            }
            if let Some(fill_val) = args.get("fill") {
                if let Some(hex) = fill_val.as_str() {
                    d.fill = Paint::Solid(hex.to_string());
                } else {
                    d.fill = serde_json::from_value::<Paint>(fill_val.clone())
                        .map_err(|e| format!("Invalid 'fill': {e}"))?;
                }
            }
            if let Some(stroke_val) = args.get("stroke") {
                d.stroke = Some(
                    serde_json::from_value::<StrokeSpec>(stroke_val.clone())
                        .map_err(|e| format!("Invalid 'stroke': {e}"))?,
                );
            }
            if let Some(align_val) = args.get("align") {
                d.align = serde_json::from_value::<TextAlign>(align_val.clone())
                    .map_err(|e| format!("Invalid 'align': {e}"))?;
            }
            if let Some(lh) = args.get("line_height").and_then(Value::as_f64) {
                d.line_height = lh as f32;
            }
            if let Some(ls) = args.get("letter_spacing").and_then(Value::as_f64) {
                d.letter_spacing = ls as f32;
            }
            // Lebar/tinggi kotak teks diatur lewat `placement.width` / `placement.height`
            if let Some(ov_val) = args.get("overflow") {
                d.overflow = serde_json::from_value::<rona_core::TextOverflow>(ov_val.clone())
                    .map_err(|e| format!("Invalid 'overflow': {e}"))?;
            }
            if let Some(bg_val) = args.get("background") {
                d.background = Some(
                    serde_json::from_value::<TextBackground>(bg_val.clone())
                        .map_err(|e| format!("Invalid 'background': {e}"))?,
                );
            }
            d
        };

        let mut inputs: Vec<InputDef> = match args.get("inputs") {
            Some(v) => serde_json::from_value(v.clone())
                .map_err(|e| format!("Invalid 'inputs': {e}"))?,
            None => Vec::new(),
        };

        let placeholders = extract_template_placeholders(&doc);
        let auto_register = args
            .get("auto_detect_inputs")
            .and_then(Value::as_bool)
            .unwrap_or(true);
        if auto_register {
            for key in &placeholders {
                if !inputs.iter().any(|d| d.key == *key) {
                    inputs.push(InputDef {
                        key: key.clone(),
                        label: key.clone(),
                        kind: InputKind::Text,
                        default_value: Value::String(format!("{{{{{key}}}}}")),
                        group: Some("Template".to_string()),
                        description: None,
                    });
                }
            }
        }

        let kind = if is_template || !inputs.is_empty() || !placeholders.is_empty() {
            RonaKind::Template
        } else {
            RonaKind::Text
        };

        let mut node = Rona::new(kind.clone(), name.clone(), RonaBody::Text(doc));
        node.inputs = inputs.clone();

        if let Some(t) = args.get("timing") {
            node.timing = serde_json::from_value::<RonaTiming>(t.clone())
                .map_err(|e| format!("Invalid 'timing': {e}"))?;
        }
        if let Some(p) = args.get("placement") {
            node.placement = serde_json::from_value::<RonaPlacement>(p.clone())
                .map_err(|e| format!("Invalid 'placement': {e}"))?;
        }

        for def in &inputs {
            upsert_input_def(&mut self.root.inputs, def.clone());
        }

        let package_rona = args
            .get("package_rona")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let package_info = if package_rona {
            let pkg = RonaPackage::new(node.clone());
            let bytes = save_rona_bytes(&pkg)
                .map_err(|e| format!("Failed to package text/template into .rona bytes: {e}"))?;
            Some((encode_base64(&bytes), bytes.len()))
        } else {
            None
        };

        let parent_id = match args.get("parent_id").and_then(Value::as_str) {
            Some(s) if !s.is_empty() => parse_uuid(s, "parent_id")?,
            _ => self.root.id,
        };
        let node_id = node.id;
        let parent = self
            .root
            .find_by_id_mut(parent_id)
            .ok_or_else(|| format!("Parent node '{parent_id}' not found"))?;
        parent.children.push(node);

        let mut resp = json!({
            "node_id": node_id.to_string(),
            "parent_id": parent_id.to_string(),
            "name": name,
            "kind": kind,
            "placeholders": placeholders,
            "input_count": inputs.len(),
        });
        if let Some((b64, byte_len)) = package_info {
            resp["rona_package_base64"] = Value::String(b64);
            resp["rona_package_bytes"] = json!(byte_len);
        }
        Ok(resp)
    }

    fn tool_list_ai_providers(&self, args: &Value) -> Result<Value, String> {
        let providers = if let Some(cap_val) = args.get("capability").filter(|v| !v.is_null()) {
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

    fn tool_run_ai_task(&mut self, args: &Value) -> Result<Value, String> {
        let cap_val = args
            .get("capability")
            .ok_or_else(|| "Missing required field 'capability'".to_string())?;
        let capability = parse_ai_capability(cap_val)?;

        let provider_id = args
            .get("provider_id")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .map(ToOwned::to_owned);

        let prompt = args
            .get("prompt")
            .and_then(Value::as_str)
            .map(ToOwned::to_owned);

        let params = args.get("params").cloned().unwrap_or_else(|| json!({}));

        let inputs: Vec<AiMediaInput> = match args.get("inputs") {
            Some(v) => serde_json::from_value(v.clone())
                .map_err(|e| format!("Invalid 'inputs' array: {e}"))?,
            None => Vec::new(),
        };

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
            .execute(&req, &cancel, &|_progress| {})
            .map_err(|e| format!("AI task failed: {e}"))?;

        serialize_ai_output(output)
    }

    fn tool_render_preview_frame(&self, args: &Value) -> Result<Value, String> {
        let time = args
            .get("time")
            .and_then(Value::as_f64)
            .unwrap_or(0.0)
            .max(0.0);

        let (doc_w, doc_h) = self
            .root
            .canvas
            .as_ref()
            .map(|c| (c.width.max(1), c.height.max(1)))
            .unwrap_or((1080, 1920));

        let out_w = args
            .get("width")
            .and_then(Value::as_u64)
            .map(|w| (w as u32).max(1))
            .unwrap_or(doc_w);
        let out_h = args
            .get("height")
            .and_then(Value::as_u64)
            .map(|h| (h as u32).max(1))
            .unwrap_or(doc_h);

        let bg_hex = args.get("bg_hex").and_then(Value::as_str);

        let plan = evaluate_rona(&self.root, time, &self.inputs);
        let cfg = RenderConfig::scaled(doc_w, doc_h, out_w, out_h)
            .with_background_opt(bg_hex.map(ToOwned::to_owned));
        let mut ctx = RenderContext::new_headless(cfg)
            .map_err(|e| format!("Failed to initialize headless RenderContext: {e}"))?;

        let rgba = ctx
            .render_to_rgba(&plan, None, &AssetStore::empty())
            .map_err(|e| format!("Headless frame render failed: {e}"))?;

        let img = image::RgbaImage::from_raw(out_w, out_h, rgba)
            .ok_or_else(|| "Rendered RGBA buffer dimensions mismatch".to_string())?;
        let mut png_bytes = Vec::new();
        image::DynamicImage::ImageRgba8(img)
            .write_to(&mut Cursor::new(&mut png_bytes), image::ImageFormat::Png)
            .map_err(|e| format!("PNG encoding failed: {e}"))?;

        Ok(json!({
            "mime_type": "image/png",
            "width": out_w,
            "height": out_h,
            "time": time,
            "byte_len": png_bytes.len(),
            "png_base64": encode_base64(&png_bytes),
        }))
    }
}

/// Server Model Context Protocol (MCP) bawaan Rona.
pub struct RonaMcpServer;

impl RonaMcpServer {
    /// Daftar lengkap tools dengan JSON Schema yang diekspos ke AI coding assistant / LLM.
    pub fn list_tools() -> Vec<McpTool> {
        let mut tools = vec![
            // --- Project & Timeline CRUD ---
            McpTool {
                name: "inspect_project".to_string(),
                description: "Inspects the active Rona document tree, canvas spec, timing, defined inputs, and active input values.".to_string(),
                input_schema: json!({
                    "type": "object",
                    "properties": {
                        "node_id": { "type": "string", "description": "Optional UUID of a specific subtree to inspect (defaults to root)." },
                        "include_tree": { "type": "boolean", "default": true, "description": "Whether to return the full serialized Rona subtree or a lightweight child summary." }
                    }
                }),
            },
            McpTool {
                name: "set_input".to_string(),
                description: "Sets a runtime template input value in the session and optionally registers an InputDef on the root document.".to_string(),
                input_schema: json!({
                    "type": "object",
                    "properties": {
                        "key": { "type": "string", "description": "Input parameter key (e.g. 'headline', 'accent_color')." },
                        "value": { "description": "JSON value to bind to the input key." },
                        "register_def": { "type": "boolean", "default": false, "description": "Automatically infer and register an InputDef on root.inputs." },
                        "label": { "type": "string", "description": "Optional display label when register_def is true." },
                        "input_def": { "type": "object", "description": "Optional explicit rona_core::InputDef object." }
                    },
                    "required": ["key", "value"]
                }),
            },
            McpTool {
                name: "add_node".to_string(),
                description: "Adds a Rona node (shape, media, group, layer, clip, etc.) to a parent node in the project tree.".to_string(),
                input_schema: json!({
                    "type": "object",
                    "properties": {
                        "parent_id": { "type": "string", "description": "Optional parent node UUID (defaults to root)." },
                        "node": { "type": "object", "description": "Full serialized rona_core::Rona node (overrides individual fields below)." },
                        "name": { "type": "string", "description": "Node display name." },
                        "kind": { "type": "string", "description": "RonaKind (e.g. 'layer', 'clip', 'group', 'page', 'text', 'effect', 'transition')." },
                        "body": { "type": "object", "description": "Tagged rona_core::RonaBody object." },
                        "timing": { "type": "object", "description": "Optional rona_core::RonaTiming." },
                        "placement": { "type": "object", "description": "Optional rona_core::RonaPlacement." },
                        "style": { "type": "object", "description": "Optional rona_core::RonaStyle." },
                        "inputs": { "type": "array", "description": "Optional Vec<InputDef>." }
                    }
                }),
            },
            McpTool {
                name: "remove_node".to_string(),
                description: "Removes a node by UUID recursively from the active Rona project tree.".to_string(),
                input_schema: json!({
                    "type": "object",
                    "properties": {
                        "node_id": { "type": "string", "description": "UUID of the node to remove." }
                    },
                    "required": ["node_id"]
                }),
            },
            McpTool {
                name: "set_keyframes".to_string(),
                description: "Sets or appends animation keyframes, loop mode, and motion presets on a target node.".to_string(),
                input_schema: json!({
                    "type": "object",
                    "properties": {
                        "node_id": { "type": "string", "description": "Target node UUID." },
                        "keyframes": { "type": "array", "items": { "type": "object" }, "description": "Array of rona_core::Keyframe objects." },
                        "replace": { "type": "boolean", "default": true, "description": "Replace existing keyframes (true) or append (false)." },
                        "loop_mode": { "type": "string", "enum": ["clamp", "repeat", "ping_pong"] },
                        "in_presets": { "type": "array", "items": { "type": "object" } },
                        "out_presets": { "type": "array", "items": { "type": "object" } },
                        "loop_presets": { "type": "array", "items": { "type": "object" } }
                    },
                    "required": ["node_id"]
                }),
            },
            McpTool {
                name: "set_mask".to_string(),
                description: "Attaches or replaces a MaskSpec (Alpha, Luminance, or InvertedAlpha) on a target node.".to_string(),
                input_schema: json!({
                    "type": "object",
                    "properties": {
                        "node_id": { "type": "string", "description": "Target node UUID." },
                        "mask": { "type": "object", "description": "Optional full rona_core::MaskSpec object." },
                        "mask_node_id": { "type": "string", "description": "UUID of the mask shape node." },
                        "kind": { "type": "string", "enum": ["alpha", "luminance", "inverted_alpha", "inverted_luminance"], "default": "alpha" },
                        "mode": { "type": "string", "enum": ["add", "subtract", "intersect", "exclude"], "default": "add" },
                        "feather": { "type": "number", "default": 0.0 },
                        "replace": { "type": "boolean", "default": false }
                    },
                    "required": ["node_id"]
                }),
            },
            McpTool {
                name: "add_caption_track".to_string(),
                description: "Builds karaoke caption clips from word-level timestamps using rona_core::build_caption_clips_from_words and adds them as a track.".to_string(),
                input_schema: json!({
                    "type": "object",
                    "properties": {
                        "words": {
                            "type": "array",
                            "description": "Array of WordTimestamp objects ({ word, start_sec, end_sec }).",
                            "items": {
                                "type": "object",
                                "properties": {
                                    "word": { "type": "string" },
                                    "start_sec": { "type": "number" },
                                    "end_sec": { "type": "number" }
                                },
                                "required": ["word", "start_sec", "end_sec"]
                            }
                        },
                        "style": { "type": "object", "description": "Optional rona_core::CaptionStyle configuration." },
                        "max_words_per_clip": { "type": "integer", "minimum": 1, "default": 4 },
                        "track_name": { "type": "string", "default": "Captions" },
                        "parent_id": { "type": "string", "description": "Optional parent node UUID (defaults to root)." },
                        "z_index": { "type": "integer", "default": 100 }
                    },
                    "required": ["words"]
                }),
            },
            // --- Effect, Filter, Transition & Template Creation ---
            McpTool {
                name: "create_shader_effect".to_string(),
                description: "Creates a custom WGSL ShaderEffect node (validating basic WGSL syntax), attaches it to the project, and optionally packages it as a .rona archive.".to_string(),
                input_schema: json!({
                    "type": "object",
                    "properties": {
                        "name": { "type": "string", "description": "Effect name." },
                        "wgsl": { "type": "string", "description": "WGSL compute/fragment shader source code." },
                        "wgsl_rel_path": { "type": "string", "description": "Optional relative path inside .rona package." },
                        "uniforms": { "type": "object", "description": "Map of uniform names to number, hex color string, vec2/3/4 array, or tagged ShaderUniform." },
                        "mix": { "type": "number", "minimum": 0.0, "maximum": 1.0, "default": 1.0 },
                        "start": { "type": "number", "default": 0.0 },
                        "duration": { "type": "number" },
                        "z_index": { "type": "integer", "default": 0 },
                        "inputs": { "type": "array", "items": { "type": "object" } },
                        "parent_id": { "type": "string" },
                        "attach_to_project": { "type": "boolean", "default": true },
                        "package_rona": { "type": "boolean", "default": false, "description": "If true, returns base64-encoded .rona ZIP package bytes." }
                    },
                    "required": ["name", "wgsl"]
                }),
            },
            McpTool {
                name: "create_transition".to_string(),
                description: "Creates a built-in or CustomWgsl Transition node between clips/pages, optionally packaged as a .rona archive.".to_string(),
                input_schema: json!({
                    "type": "object",
                    "properties": {
                        "name": { "type": "string", "default": "Custom Transition" },
                        "kind": { "type": "string", "enum": ["crossfade", "dip_to_black", "dip_to_white", "wipe", "slide", "push", "zoom_in", "zoom_out", "blur", "glitch", "custom_wgsl"] },
                        "custom_wgsl": { "type": "string", "description": "WGSL transition shader code (auto-selects custom_wgsl kind if kind is omitted)." },
                        "duration": { "type": "number", "default": 0.6 },
                        "start": { "type": "number", "default": 0.0 },
                        "direction_deg": { "type": "number", "default": 0.0 },
                        "easing": { "type": "string", "default": "ease_in_out_cubic" },
                        "target_a": { "type": "string", "description": "Optional UUID of outgoing clip." },
                        "target_b": { "type": "string", "description": "Optional UUID of incoming clip." },
                        "uniforms": { "type": "object", "additionalProperties": { "type": "number" } },
                        "parent_id": { "type": "string" },
                        "attach_to_project": { "type": "boolean", "default": true },
                        "package_rona": { "type": "boolean", "default": false }
                    }
                }),
            },
            McpTool {
                name: "apply_filter".to_string(),
                description: "Attaches a visual filter (ChromaKey, Lut3D, Adjust, Blur, Glow, Sharpen, Vignette, etc.) to any node's style.filters.".to_string(),
                input_schema: json!({
                    "type": "object",
                    "properties": {
                        "node_id": { "type": "string", "description": "Target node UUID." },
                        "filter": {
                            "type": "object",
                            "description": "Tagged FilterEffect object (e.g. { kind: 'chroma_key', color: '#00FF00', similarity: 0.35, smoothness: 0.12, spill: 0.25 })."
                        },
                        "replace_same_kind": { "type": "boolean", "default": false, "description": "Replace any existing filter of the same variant." }
                    },
                    "required": ["node_id", "filter"]
                }),
            },
            McpTool {
                name: "create_text_or_template".to_string(),
                description: "Creates a unified TextDoc node supporting karaoke SpanTiming, rich TextSpans, or {{key}} template placeholders with InputDefs.".to_string(),
                input_schema: json!({
                    "type": "object",
                    "properties": {
                        "name": { "type": "string", "default": "Text Layer" },
                        "text": { "type": "string", "description": "Plain or {{key}} template text." },
                        "spans": { "type": "array", "items": { "type": "object" }, "description": "Optional rich TextSpan array with SpanTiming/SpanActiveStyle." },
                        "doc": { "type": "object", "description": "Optional full rona_core::TextDoc object." },
                        "font_family": { "type": "string" },
                        "font_size": { "type": "number" },
                        "font_weight": { "type": "integer" },
                        "italic": { "type": "boolean" },
                        "fill": { "description": "Hex color string or Paint object." },
                        "stroke": { "type": "object" },
                        "align": { "type": "string", "enum": ["left", "center", "right", "justify"] },
                        "line_height": { "type": "number" },
                        "letter_spacing": { "type": "number" },
                        "max_width": { "type": "number" },
                        "max_height": { "type": "number" },
                        "overflow": { "type": "string", "enum": ["wrap", "ellipsis", "shrink_to_fit"] },
                        "background": { "type": "object" },
                        "inputs": { "type": "array", "items": { "type": "object" }, "description": "Explicit InputDef declarations." },
                        "auto_detect_inputs": { "type": "boolean", "default": true },
                        "is_template": { "type": "boolean", "default": false },
                        "timing": { "type": "object" },
                        "placement": { "type": "object" },
                        "parent_id": { "type": "string" },
                        "package_rona": { "type": "boolean", "default": false }
                    }
                }),
            },
            // --- AI Orchestration (rona-ai) ---
            McpTool {
                name: "list_ai_providers".to_string(),
                description: "Lists all registered AiProviders in AiRegistry along with their capabilities and JSON input_schema.".to_string(),
                input_schema: json!({
                    "type": "object",
                    "properties": {
                        "capability": { "description": "Optional AiCapability filter (e.g. 'SpeechToText', 'AutoEdit', 'ShaderSynthesis', or { 'Custom': 'name' })." }
                    }
                }),
            },
            McpTool {
                name: "run_ai_task".to_string(),
                description: "Dispatches an AiRequest for any AiCapability through AiRegistry and returns structured AiOutput.".to_string(),
                input_schema: json!({
                    "type": "object",
                    "properties": {
                        "capability": { "description": "Target AiCapability (e.g. 'SpeechToText', 'TextToSpeech', 'TextToVideo', 'VideoEnhance', 'ShaderSynthesis', 'AutoEdit', or { 'Custom': 'name' })." },
                        "provider_id": { "type": "string", "description": "Optional explicit provider ID override." },
                        "prompt": { "type": "string", "description": "Optional text prompt for generative or synthesis capabilities." },
                        "params": { "type": "object", "default": {}, "description": "Provider-specific JSON parameters." },
                        "inputs": { "type": "array", "items": { "type": "object" }, "description": "Optional array of rona_ai::AiMediaInput items." }
                    },
                    "required": ["capability"]
                }),
            },
            // --- Visual Agent Verification ---
            McpTool {
                name: "render_preview_frame".to_string(),
                description: "Renders the active Rona document at a given timestamp via headless GPU RenderContext and returns a base64-encoded PNG for visual verification.".to_string(),
                input_schema: json!({
                    "type": "object",
                    "properties": {
                        "time": { "type": "number", "default": 0.0, "description": "Timeline timestamp in seconds." },
                        "width": { "type": "integer", "minimum": 1, "description": "Optional output PNG width (defaults to canvas width)." },
                        "height": { "type": "integer", "minimum": 1, "description": "Optional output PNG height (defaults to canvas height)." },
                        "bg_hex": { "type": "string", "description": "Optional background hex color override (e.g. '#000000')." }
                    }
                }),
            },
        ];
        tools.extend(timeline_tools::timeline_tool_schemas());
        tools.extend(extended_tools::extended_tool_schemas());
        tools
    }

    /// Menangani request JSON-RPC stateless (misalnya `tools/list`).
    pub fn handle_request(req: McpRequest) -> McpResponse {
        match req.method.as_str() {
            "tools/list" => McpResponse {
                jsonrpc: "2.0".to_string(),
                id: req.id,
                result: Some(json!({ "tools": Self::list_tools() })),
                error: None,
            },
            _ => McpResponse {
                jsonrpc: "2.0".to_string(),
                id: req.id,
                result: None,
                error: Some(json!({
                    "code": -32601,
                    "message": format!("Method '{}' requires an active RonaMcpSession or is not implemented", req.method)
                })),
            },
        }
    }

    /// Menangani request JSON-RPC lengkap (`tools/list` dan `tools/call`) terhadap `RonaMcpSession`.
    pub fn handle_request_with_session(
        session: &mut RonaMcpSession,
        req: McpRequest,
    ) -> McpResponse {
        match req.method.as_str() {
            "tools/list" => Self::handle_request(req),
            "tools/call" => {
                let params = req.params.unwrap_or_else(|| json!({}));
                let Some(tool_name) = params.get("name").and_then(Value::as_str) else {
                    return McpResponse {
                        jsonrpc: "2.0".to_string(),
                        id: req.id,
                        result: None,
                        error: Some(json!({
                            "code": -32602,
                            "message": "Missing required parameter 'name' for tools/call"
                        })),
                    };
                };
                let args = params
                    .get("arguments")
                    .cloned()
                    .unwrap_or_else(|| json!({}));
                match session.execute_tool(tool_name, args) {
                    Ok(value) => McpResponse {
                        jsonrpc: "2.0".to_string(),
                        id: req.id,
                        result: Some(value),
                        error: None,
                    },
                    Err(msg) => McpResponse {
                        jsonrpc: "2.0".to_string(),
                        id: req.id,
                        result: None,
                        error: Some(json!({
                            "code": -32000,
                            "message": msg
                        })),
                    },
                }
            }
            _ => Self::handle_request(req),
        }
    }
}

pub(crate) fn parse_uuid(raw: &str, field: &str) -> Result<Uuid, String> {
    Uuid::parse_str(raw.trim()).map_err(|e| format!("Invalid UUID in '{field}': {e}"))
}

pub(crate) fn remove_node_recursive(parent: &mut Rona, target_id: Uuid) -> Option<Rona> {
    if let Some(pos) = parent.children.iter().position(|c| c.id == target_id) {
        return Some(parent.children.remove(pos));
    }
    for child in &mut parent.children {
        if let Some(found) = remove_node_recursive(child, target_id) {
            return Some(found);
        }
    }
    None
}

fn upsert_input_def(list: &mut Vec<InputDef>, def: InputDef) {
    if let Some(existing) = list.iter_mut().find(|d| d.key == def.key) {
        *existing = def;
    } else {
        list.push(def);
    }
}

fn infer_input_kind(value: &Value) -> InputKind {
    match value {
        Value::Bool(_) => InputKind::Boolean,
        Value::Number(_) => InputKind::Number {
            min: -10000.0,
            max: 10000.0,
            step: 0.01,
        },
        Value::String(s) if s.starts_with('#') && (s.len() == 4 || s.len() == 7 || s.len() == 9) => {
            InputKind::Color
        }
        Value::Array(arr) if arr.len() == 2 && arr.iter().all(Value::is_number) => InputKind::Vec2,
        _ => InputKind::Text,
    }
}

/// Validates basic WGSL syntax: non-empty, balanced delimiters outside comments, and a shader function/stage.
pub fn validate_wgsl_basic(wgsl: &str) -> Result<(), String> {
    let trimmed = wgsl.trim();
    if trimmed.is_empty() {
        return Err("WGSL shader source cannot be empty".to_string());
    }

    let bytes = trimmed.as_bytes();
    let mut i = 0usize;
    let mut stack: Vec<u8> = Vec::new();
    let mut in_line_comment = false;
    let mut block_comment_depth = 0usize;

    while i < bytes.len() {
        let b = bytes[i];
        let next = bytes.get(i + 1).copied();

        if in_line_comment {
            if b == b'\n' {
                in_line_comment = false;
            }
            i += 1;
            continue;
        }

        if block_comment_depth > 0 {
            if b == b'/' && next == Some(b'*') {
                block_comment_depth += 1;
                i += 2;
                continue;
            }
            if b == b'*' && next == Some(b'/') {
                block_comment_depth -= 1;
                i += 2;
                continue;
            }
            i += 1;
            continue;
        }

        if b == b'/' && next == Some(b'/') {
            in_line_comment = true;
            i += 2;
            continue;
        }
        if b == b'/' && next == Some(b'*') {
            block_comment_depth = 1;
            i += 2;
            continue;
        }

        match b {
            b'(' | b'{' | b'[' => stack.push(b),
            b')' => {
                if stack.pop() != Some(b'(') {
                    return Err("Unbalanced ')' in WGSL source".to_string());
                }
            }
            b'}' => {
                if stack.pop() != Some(b'{') {
                    return Err("Unbalanced '}' in WGSL source".to_string());
                }
            }
            b']' => {
                if stack.pop() != Some(b'[') {
                    return Err("Unbalanced ']' in WGSL source".to_string());
                }
            }
            _ => {}
        }
        i += 1;
    }

    if block_comment_depth > 0 {
        return Err("Unterminated block comment '/*' in WGSL source".to_string());
    }
    if let Some(unclosed) = stack.pop() {
        return Err(format!(
            "Unclosed delimiter '{}' in WGSL source",
            unclosed as char
        ));
    }

    let has_entry_or_fn = trimmed.contains("fn ")
        || trimmed.contains("@compute")
        || trimmed.contains("@fragment")
        || trimmed.contains("@vertex");
    if !has_entry_or_fn {
        return Err(
            "WGSL source must define at least one function ('fn ...') or stage entry point"
                .to_string(),
        );
    }

    Ok(())
}

pub(crate) fn parse_shader_uniforms(val: Option<&Value>) -> Result<HashMap<String, ShaderUniform>, String> {
    let mut out = HashMap::new();
    let Some(obj) = val.and_then(Value::as_object) else {
        return Ok(out);
    };

    for (key, v) in obj {
        let uniform = if let Some(n) = v.as_f64() {
            ShaderUniform::Float(n as f32)
        } else if let Some(s) = v.as_str() {
            ShaderUniform::Color(s.to_string())
        } else if let Some(arr) = v.as_array() {
            let nums: Option<Vec<f32>> = arr
                .iter()
                .map(|x| x.as_f64().map(|f| f as f32))
                .collect();
            let nums = nums.ok_or_else(|| format!("Uniform '{key}' array must contain numbers"))?;
            match nums.as_slice() {
                [a, b] => ShaderUniform::Vec2([*a, *b]),
                [a, b, c] => ShaderUniform::Vec3([*a, *b, *c]),
                [a, b, c, d] => ShaderUniform::Vec4([*a, *b, *c, *d]),
                _ => {
                    return Err(format!(
                        "Uniform '{key}' array must have 2, 3, or 4 numeric components"
                    ))
                }
            }
        } else if let Some(map) = v.as_object() {
            let kind = map
                .get("type")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_ascii_lowercase();
            let inner = map.get("value").ok_or_else(|| {
                format!("Tagged uniform '{key}' is missing 'value' field")
            })?;
            match kind.as_str() {
                "float" => ShaderUniform::Float(
                    inner
                        .as_f64()
                        .ok_or_else(|| format!("Uniform '{key}' float value must be a number"))?
                        as f32,
                ),
                "color" => ShaderUniform::Color(
                    inner
                        .as_str()
                        .ok_or_else(|| format!("Uniform '{key}' color value must be a string"))?
                        .to_string(),
                ),
                "vec2" => {
                    let a: [f32; 2] = serde_json::from_value(inner.clone())
                        .map_err(|e| format!("Invalid vec2 uniform '{key}': {e}"))?;
                    ShaderUniform::Vec2(a)
                }
                "vec3" => {
                    let a: [f32; 3] = serde_json::from_value(inner.clone())
                        .map_err(|e| format!("Invalid vec3 uniform '{key}': {e}"))?;
                    ShaderUniform::Vec3(a)
                }
                "vec4" => {
                    let a: [f32; 4] = serde_json::from_value(inner.clone())
                        .map_err(|e| format!("Invalid vec4 uniform '{key}': {e}"))?;
                    ShaderUniform::Vec4(a)
                }
                _ => {
                    return Err(format!(
                        "Unsupported ShaderUniform type '{kind}' for uniform '{key}'"
                    ))
                }
            }
        } else {
            return Err(format!("Unsupported uniform value for '{key}'"));
        };
        out.insert(key.clone(), uniform);
    }

    Ok(out)
}

pub(crate) fn parse_filter_effect(val: &Value) -> Result<FilterEffect, String> {
    if let Ok(effect) = serde_json::from_value::<FilterEffect>(val.clone()) {
        return Ok(effect);
    }

    let Some(obj) = val.as_object() else {
        return Err("Filter must be a JSON object with a 'kind' field".to_string());
    };

    let raw_kind = obj
        .get("kind")
        .or_else(|| obj.get("type"))
        .and_then(Value::as_str)
        .ok_or_else(|| "Filter object is missing 'kind' string field".to_string())?;

    let normalized = raw_kind.trim().to_ascii_lowercase();
    match normalized.as_str() {
        "lut3d" | "lut_3d" | "lut3_d" => {
            let asset_rel_path = obj
                .get("asset_rel_path")
                .or_else(|| obj.get("path"))
                .and_then(Value::as_str)
                .ok_or_else(|| "Lut3D filter requires 'asset_rel_path'".to_string())?
                .to_string();
            let intensity = obj
                .get("intensity")
                .and_then(Value::as_f64)
                .unwrap_or(1.0) as f32;
            Ok(FilterEffect::Lut3D {
                asset_rel_path,
                intensity,
            })
        }
        "chromakey" | "chroma_key" => {
            let color = obj
                .get("color")
                .and_then(Value::as_str)
                .unwrap_or("#00FF00")
                .to_string();
            let similarity = obj
                .get("similarity")
                .and_then(Value::as_f64)
                .unwrap_or(0.35) as f32;
            let smoothness = obj
                .get("smoothness")
                .and_then(Value::as_f64)
                .unwrap_or(0.12) as f32;
            let spill = obj
                .get("spill")
                .and_then(Value::as_f64)
                .unwrap_or(0.2) as f32;
            Ok(FilterEffect::ChromaKey {
                color,
                similarity,
                smoothness,
                spill,
            })
        }
        "adjust" | "color_adjust" => {
            let mut copy = obj.clone();
            copy.remove("kind");
            copy.remove("type");
            let adj: ColorAdjust = serde_json::from_value(Value::Object(copy))
                .map_err(|e| format!("Invalid Adjust filter parameters: {e}"))?;
            Ok(FilterEffect::Adjust(adj))
        }
        _ => {
            let mut copy = obj.clone();
            copy.insert("kind".to_string(), Value::String(normalized));
            serde_json::from_value::<FilterEffect>(Value::Object(copy))
                .map_err(|e| format!("Invalid FilterEffect '{raw_kind}': {e}"))
        }
    }
}

fn parse_ai_capability(val: &Value) -> Result<AiCapability, String> {
    if let Ok(cap) = serde_json::from_value::<AiCapability>(val.clone()) {
        return Ok(cap);
    }

    if let Some(raw) = val.as_str() {
        let trimmed = raw.trim();
        if let Some(custom_name) = trimmed.strip_prefix("custom:") {
            return Ok(AiCapability::Custom(custom_name.to_string()));
        }
        let norm = trimmed.to_ascii_lowercase().replace('-', "_");
        return match norm.as_str() {
            "speech_to_text" | "speechtotext" | "stt" => Ok(AiCapability::SpeechToText),
            "text_to_speech" | "texttospeech" | "tts" => Ok(AiCapability::TextToSpeech),
            "voice_clone" | "voiceclone" => Ok(AiCapability::VoiceClone),
            "music_generation" | "musicgeneration" => Ok(AiCapability::MusicGeneration),
            "text_to_video" | "texttovideo" => Ok(AiCapability::TextToVideo),
            "image_to_video" | "imagetovideo" => Ok(AiCapability::ImageToVideo),
            "text_to_image" | "texttoimage" => Ok(AiCapability::TextToImage),
            "video_enhance" | "videoenhance" => Ok(AiCapability::VideoEnhance),
            "background_removal" | "backgroundremoval" => Ok(AiCapability::BackgroundRemoval),
            "shader_synthesis" | "shadersynthesis" => Ok(AiCapability::ShaderSynthesis),
            "transition_synthesis" | "transitionsynthesis" => {
                Ok(AiCapability::TransitionSynthesis)
            }
            "auto_edit" | "autoedit" => Ok(AiCapability::AutoEdit),
            other => Ok(AiCapability::Custom(other.to_string())),
        };
    }

    Err(format!("Invalid AiCapability value: {val}"))
}

fn serialize_ai_output(output: AiOutput) -> Result<Value, String> {
    match output {
        AiOutput::MediaAsset {
            kind,
            filename,
            bytes,
            metadata,
        } => Ok(json!({
            "kind": "media_asset",
            "asset_kind": kind,
            "filename": filename,
            "byte_len": bytes.len(),
            "data_base64": encode_base64(&bytes),
            "metadata": metadata,
        })),
        AiOutput::RonaNodes(nodes) => Ok(json!({
            "kind": "rona_nodes",
            "count": nodes.len(),
            "nodes": nodes,
        })),
        AiOutput::NodeMutations(patches) => {
            let serialized: Vec<RonaPatch> = patches;
            Ok(json!({
                "kind": "node_mutations",
                "count": serialized.len(),
                "patches": serialized,
            }))
        }
        AiOutput::RonaPackage(pkg) => {
            let bytes = save_rona_bytes(&pkg)
                .map_err(|e| format!("Failed to serialize AI RonaPackage: {e}"))?;
            Ok(json!({
                "kind": "rona_package",
                "manifest": pkg.manifest,
                "byte_len": bytes.len(),
                "rona_package_base64": encode_base64(&bytes),
            }))
        }
        AiOutput::Transcript { words, full_text } => Ok(json!({
            "kind": "transcript",
            "word_count": words.len(),
            "full_text": full_text,
            "words": words,
        })),
        AiOutput::WgslShader {
            name,
            wgsl_code,
            uniforms,
            is_transition,
        } => Ok(json!({
            "kind": "wgsl_shader",
            "name": name,
            "wgsl_code": wgsl_code,
            "uniforms": uniforms,
            "is_transition": is_transition,
        })),
    }
}

fn extract_template_placeholders(doc: &TextDoc) -> Vec<String> {
    let mut keys = Vec::new();
    for span in &doc.spans {
        if let Bindable::Input { key, .. } = &span.text {
            if !keys.contains(key) {
                keys.push(key.clone());
            }
        }
        let text = span.text.fallback();
        let mut rest = text.as_str();
        while let Some(start) = rest.find("{{") {
            let after = &rest[start + 2..];
            if let Some(end) = after.find("}}") {
                let key = after[..end].trim();
                if !key.is_empty() && !keys.iter().any(|k| k == key) {
                    keys.push(key.to_string());
                }
                rest = &after[end + 2..];
            } else {
                break;
            }
        }
    }
    keys
}

fn slugify(input: &str) -> String {
    let slug: String = input
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() {
                c.to_ascii_lowercase()
            } else {
                '_'
            }
        })
        .collect();
    let trimmed = slug.trim_matches('_');
    if trimmed.is_empty() {
        "unnamed".to_string()
    } else {
        trimmed.to_string()
    }
}

/// Minimal standard RFC 4648 base64 encoder (no external crate required).
fn encode_base64(input: &[u8]) -> String {
    const TABLE: &[u8; 64] =
        b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
    for chunk in input.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = if chunk.len() > 1 { chunk[1] as u32 } else { 0 };
        let b2 = if chunk.len() > 2 { chunk[2] as u32 } else { 0 };
        let triple = (b0 << 16) | (b1 << 8) | b2;

        out.push(TABLE[((triple >> 18) & 0x3F) as usize] as char);
        out.push(TABLE[((triple >> 12) & 0x3F) as usize] as char);
        if chunk.len() > 1 {
            out.push(TABLE[((triple >> 6) & 0x3F) as usize] as char);
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(TABLE[(triple & 0x3F) as usize] as char);
        } else {
            out.push('=');
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_list_tools_exposes_all_schemas() {
        let tools = RonaMcpServer::list_tools();
        let names: Vec<&str> = tools.iter().map(|t| t.name.as_str()).collect();
        for expected in [
            "inspect_project",
            "set_input",
            "add_node",
            "remove_node",
            "set_keyframes",
            "set_mask",
            "add_caption_track",
            "create_shader_effect",
            "create_transition",
            "apply_filter",
            "create_text_or_template",
            "list_ai_providers",
            "run_ai_task",
            "add_track",
            "set_track_state",
            "add_adjustment_layer",
            "set_speed_ramp",
            "create_compound_clip",
            "ungroup_compound_clip",
            "set_track_matte",
            "update_shader_uniforms",
            "render_preview_frame",
        ] {
            assert!(
                names.contains(&expected),
                "Missing expected MCP tool: {expected}"
            );
        }
        for tool in &tools {
            assert_eq!(tool.input_schema["type"], "object");
            assert!(tool.input_schema.get("properties").is_some());
        }
    }

    #[test]
    fn test_create_shader_effect_and_validation() {
        let mut session = RonaMcpSession::default_project("Shader Demo", 1080, 1920, 30);

        let wgsl = r#"
@compute @workgroup_size(8, 8)
fn cs_main(@builtin(global_invocation_id) id: vec3<u32>) {
    let _x = id.x;
}
"#;
        let res = session
            .execute_tool(
                "create_shader_effect",
                json!({
                    "name": "Neon Glow",
                    "wgsl": wgsl,
                    "mix": 0.85,
                    "uniforms": {
                        "u_intensity": 1.5,
                        "u_tint": "#00FFCC"
                    },
                    "package_rona": true
                }),
            )
            .expect("valid WGSL shader effect should succeed");

        let node_id = Uuid::parse_str(res["node_id"].as_str().unwrap()).unwrap();
        assert!(res["rona_package_base64"].as_str().unwrap().len() > 20);
        let node = session.root.find_by_id(node_id).expect("effect node added");
        assert_eq!(node.kind, RonaKind::Effect);
        match &node.body {
            RonaBody::ShaderEffect {
                name,
                uniforms,
                mix,
                ..
            } => {
                assert_eq!(name, "Neon Glow");
                assert!((*mix - 0.85).abs() < 1e-5);
                assert_eq!(uniforms.len(), 2);
            }
            other => panic!("expected ShaderEffect body, got {other:?}"),
        }

        // Invalid WGSL (unbalanced brace) should fail cleanly
        let err = session
            .execute_tool(
                "create_shader_effect",
                json!({
                    "name": "Broken",
                    "wgsl": "@compute fn main() { let a = 1;"
                }),
            )
            .expect_err("unbalanced WGSL should fail");
        assert!(err.contains("Unclosed delimiter"));
    }

    #[test]
    fn test_apply_filter_chroma_key() {
        let mut session = RonaMcpSession::default_project("Chroma Demo", 1920, 1080, 30);
        let added = session
            .execute_tool(
                "add_node",
                json!({
                    "name": "Green Screen Clip",
                    "kind": "clip",
                    "body": {
                        "type": "rect",
                        "width": 1920.0,
                        "height": 1080.0
                    }
                }),
            )
            .expect("add_node should succeed");
        let node_id_str = added["node_id"].as_str().unwrap().to_string();

        let res = session
            .execute_tool(
                "apply_filter",
                json!({
                    "node_id": node_id_str,
                    "filter": {
                        "kind": "chroma_key",
                        "color": "#00FF00",
                        "similarity": 0.4,
                        "smoothness": 0.15,
                        "spill": 0.25
                    }
                }),
            )
            .expect("apply_filter ChromaKey should succeed");

        assert_eq!(res["filter_count"], 1);
        let node_id = Uuid::parse_str(&node_id_str).unwrap();
        let node = session.root.find_by_id(node_id).unwrap();
        assert_eq!(
            node.style.filters[0],
            FilterEffect::ChromaKey {
                color: "#00FF00".to_string(),
                similarity: 0.4,
                smoothness: 0.15,
                spill: 0.25,
            }
        );
    }

    #[test]
    fn test_add_caption_track() {
        let mut session = RonaMcpSession::default_project("Caption Demo", 1080, 1920, 30);
        let res = session
            .execute_tool(
                "add_caption_track",
                json!({
                    "words": [
                        { "word": "Halo", "start_sec": 0.0, "end_sec": 0.4 },
                        { "word": "Rona", "start_sec": 0.4, "end_sec": 0.9 },
                        { "word": "MCP", "start_sec": 0.9, "end_sec": 1.3 },
                        { "word": "Studio", "start_sec": 1.5, "end_sec": 2.0 }
                    ],
                    "max_words_per_clip": 2,
                    "track_name": "Auto Captions"
                }),
            )
            .expect("add_caption_track should succeed");

        assert_eq!(res["clip_count"], 2);
        let track_id = Uuid::parse_str(res["track_id"].as_str().unwrap()).unwrap();
        let track = session.root.find_by_id(track_id).unwrap();
        assert_eq!(track.name, "Auto Captions");
        assert_eq!(track.children.len(), 2);
        match &track.children[0].body {
            RonaBody::Text(doc) => {
                assert_eq!(doc.spans.iter().filter(|s| s.timing.is_some()).count(), 2);
                assert!(doc.spans[0].timing.is_some());
                assert!(doc.spans[0].active_style.is_some());
            }
            other => panic!("expected caption Text body, got {other:?}"),
        }
    }

    #[test]
    fn test_set_input_and_template_text() {
        let mut session = RonaMcpSession::default_project("Template Demo", 1080, 1080, 30);

        let created = session
            .execute_tool(
                "create_text_or_template",
                json!({
                    "name": "Promo Title",
                    "text": "Diskon {{percent}}% untuk {{product}}!",
                    "font_size": 72.0
                }),
            )
            .expect("create_text_or_template should succeed");
        assert_eq!(created["input_count"], 2);

        session
            .execute_tool(
                "set_input",
                json!({ "key": "percent", "value": "50", "register_def": true }),
            )
            .expect("set_input percent should succeed");
        session
            .execute_tool("set_input", json!({ "key": "product", "value": "Kopi" }))
            .expect("set_input product should succeed");

        assert_eq!(session.inputs.get("percent"), Some(&json!("50")));
        assert_eq!(session.inputs.get("product"), Some(&json!("Kopi")));
    }

    #[test]
    fn test_list_ai_providers() {
        let mut session = RonaMcpSession::default_project("AI Demo", 1080, 1920, 30);
        let res = session
            .execute_tool("list_ai_providers", json!({}))
            .expect("list_ai_providers should succeed");

        let providers = res["providers"].as_array().expect("providers array");
        assert!(providers.len() >= 2);
        let ids: Vec<&str> = providers
            .iter()
            .filter_map(|p| p.get("id").and_then(Value::as_str))
            .collect();
        assert!(ids.contains(&"whisper-cli"));
        assert!(ids.contains(&"silence-cut"));

        let filtered = session
            .execute_tool("list_ai_providers", json!({ "capability": "AutoEdit" }))
            .expect("filtered list_ai_providers should succeed");
        assert_eq!(filtered["count"], 1);
    }
}
