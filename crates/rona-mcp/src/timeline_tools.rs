use rona_core::{
    eval_speed_at, has_speed_ramp, AnimProp, AnimValue, EasingKind, FilterEffect, Keyframe,
    MaskCombineMode, MaskKind, MaskSpec, Rona, RonaBody, SpeedRampPreset,
};
use serde_json::{json, Value};
use uuid::Uuid;

use crate::{
    parse_filter_effect, parse_shader_uniforms, parse_uuid, remove_node_recursive,
    validate_wgsl_basic, McpTool, RonaMcpSession,
};

/// JSON Schema untuk seluruh tool timeline & compositing lanjutan (Fase 2–3).
pub(crate) fn timeline_tool_schemas() -> Vec<McpTool> {
    vec![
        McpTool {
            name: "add_track".to_string(),
            description: "Creates a new multi-track timeline container (video, audio, text, or adjustment) with visibility, lock, solo, mute, and z_index state.".to_string(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "name": { "type": "string", "description": "Track display name (e.g. 'Video 2', 'Adjustment 1')." },
                    "track_kind": { "type": "string", "enum": ["video", "audio", "text", "adjustment"], "default": "video" },
                    "z_index": { "type": "integer", "description": "Optional explicit z-index (defaults by track_kind: adjustment=200, text=100, video=10, audio=0)." },
                    "visible": { "type": "boolean", "default": true },
                    "locked": { "type": "boolean", "default": false },
                    "solo": { "type": "boolean", "default": false },
                    "muted": { "type": "boolean", "default": false },
                    "parent_id": { "type": "string", "description": "Optional parent node UUID (defaults to root)." }
                }
            }),
        },
        McpTool {
            name: "set_track_state".to_string(),
            description: "Updates visibility, lock, solo, mute, z_index, or name on an existing track or timeline node.".to_string(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "track_id": { "type": "string", "description": "UUID of the target track or node (alias: 'node_id')." },
                    "node_id": { "type": "string", "description": "Alias for 'track_id'." },
                    "name": { "type": "string" },
                    "visible": { "type": "boolean" },
                    "locked": { "type": "boolean" },
                    "solo": { "type": "boolean" },
                    "muted": { "type": "boolean" },
                    "z_index": { "type": "integer" }
                }
            }),
        },
        McpTool {
            name: "add_adjustment_layer".to_string(),
            description: "Creates a non-destructive GPU Adjustment Layer clip (RonaBody::Adjustment) with optional color/visual filters stacked above lower tracks.".to_string(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "name": { "type": "string", "default": "Adjustment Layer" },
                    "start": { "type": "number", "default": 0.0 },
                    "duration": { "type": "number", "default": 5.0 },
                    "z_index": { "type": "integer", "default": 200 },
                    "filters": { "type": "array", "items": { "type": "object" }, "description": "Optional list of FilterEffect objects (e.g. Adjust, Vignette, Blur, Lut3D)." },
                    "parent_id": { "type": "string", "description": "Optional parent track or container UUID (defaults to root)." }
                }
            }),
        },
        McpTool {
            name: "set_speed_ramp".to_string(),
            description: "Applies a keyframed Speed Ramp curve (AnimProp::Speed) to a clip using a built-in preset (normal, montage, hero, bullet, flash_in, flash_out) or custom control points.".to_string(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "node_id": { "type": "string", "description": "Target clip UUID." },
                    "preset": { "type": "string", "enum": ["normal", "montage", "hero", "bullet", "flash_in", "flash_out"], "description": "Built-in speed ramp preset." },
                    "points": {
                        "type": "array",
                        "description": "Custom speed points: each item has 'speed' (0.1..=8.0) and either 'norm_t' (0.0..=1.0) or 'time' (local seconds), plus optional 'easing'.",
                        "items": {
                            "type": "object",
                            "properties": {
                                "norm_t": { "type": "number", "minimum": 0.0, "maximum": 1.0 },
                                "time": { "type": "number", "minimum": 0.0 },
                                "speed": { "type": "number", "minimum": 0.1, "maximum": 8.0 },
                                "easing": { "type": "string" }
                            },
                            "required": ["speed"]
                        }
                    }
                },
                "required": ["node_id"]
            }),
        },
        McpTool {
            name: "create_compound_clip".to_string(),
            description: "Groups one or more clips into a nested Compound Clip / Pre-Comp (RonaBody::Empty), rebasing child start times relative to the compound clip start.".to_string(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "clip_ids": {
                        "type": "array",
                        "items": { "type": "string" },
                        "minItems": 1,
                        "description": "UUIDs of the clips to pack into the compound clip."
                    },
                    "name": { "type": "string", "default": "Compound Clip" },
                    "parent_id": { "type": "string", "description": "Optional destination parent UUID (defaults to the first clip's parent or root)." }
                },
                "required": ["clip_ids"]
            }),
        },
        McpTool {
            name: "ungroup_compound_clip".to_string(),
            description: "Unpacks a Compound Clip (RonaBody::Empty) back into its parent container, restoring each child's absolute timeline start time.".to_string(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "node_id": { "type": "string", "description": "UUID of the compound clip group to unpack." }
                },
                "required": ["node_id"]
            }),
        },
        McpTool {
            name: "set_track_matte".to_string(),
            description: "Assigns or clears a cross-track Track Matte on a target clip referencing another clip/layer as an Alpha, Luminance, InvertedAlpha, or InvertedLuminance matte.".to_string(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "node_id": { "type": "string", "description": "Target clip UUID to be matted." },
                    "matte_node_id": { "type": "string", "description": "UUID of the matte source clip/layer (omit or set clear=true to remove track matte)." },
                    "kind": { "type": "string", "enum": ["alpha", "luminance", "inverted_alpha", "inverted_luminance"], "default": "alpha" },
                    "feather": { "type": "number", "default": 0.0, "minimum": 0.0 },
                    "clear": { "type": "boolean", "default": false, "description": "If true, removes existing masks/track mattes from the target node." }
                },
                "required": ["node_id"]
            }),
        },
        McpTool {
            name: "update_shader_uniforms".to_string(),
            description: "Updates uniforms, mix factor, or inline WGSL source on an existing ShaderEffect node without recreating it.".to_string(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "node_id": { "type": "string", "description": "UUID of the target ShaderEffect node." },
                    "uniforms": { "type": "object", "description": "Map of uniform names to number, hex color string, vec2/3/4 array, or tagged ShaderUniform." },
                    "replace_uniforms": { "type": "boolean", "default": false, "description": "If true, replaces all existing uniforms instead of merging." },
                    "mix": { "type": "number", "minimum": 0.0, "maximum": 1.0 },
                    "wgsl": { "type": "string", "description": "Optional updated WGSL shader source (validated before applying)." }
                },
                "required": ["node_id"]
            }),
        },
    ]
}

impl RonaMcpSession {
    pub(crate) fn tool_add_track(&mut self, args: &Value) -> Result<Value, String> {
        let track_kind = args
            .get("slot")
            .or_else(|| args.get("track_kind"))
            .and_then(Value::as_str)
            .unwrap_or("video")
            .trim()
            .to_ascii_lowercase();

        let (default_name, default_z) = match track_kind.as_str() {
            "video" => ("Video Track", 10),
            "audio" => ("Audio Track", 0),
            "text" => ("Text Track", 100),
            "adjustment" => ("Adjustment Track", 200),
            other => {
                return Err(format!(
                    "Invalid 'track_kind'/'slot': '{other}' (expected video, audio, text, or adjustment)"
                ))
            }
        };

        let name = args
            .get("name")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(default_name)
            .to_string();

        let parent_id = match args.get("parent_id").and_then(Value::as_str) {
            Some(s) if !s.is_empty() => parse_uuid(s, "parent_id")?,
            _ => self.root.id,
        };

        let mut track = Rona::new(name.clone(), RonaBody::Empty);
        track
            .extras
            .insert(rona_core::ops::SLOT_KEY.to_string(), json!(track_kind));
        track.placement.z = args
            .get("z_index")
            .and_then(Value::as_i64)
            .map(|z| z as i32)
            .unwrap_or(default_z);
        track.visible = args
            .get("visible")
            .and_then(Value::as_bool)
            .unwrap_or(true);
        track.locked = args
            .get("locked")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        track.audio.muted = args.get("muted").and_then(Value::as_bool).unwrap_or(false);
        if args.get("solo").and_then(Value::as_bool).unwrap_or(false) {
            track.extras.insert("solo".to_string(), json!(true));
        }

        let track_id = track.id;
        let z_index = track.placement.z;

        let parent = self
            .root
            .find_by_id_mut(parent_id)
            .ok_or_else(|| format!("Parent node '{parent_id}' not found"))?;
        parent.children.push(track);

        Ok(json!({
            "track_id": track_id.to_string(),
            "parent_id": parent_id.to_string(),
            "name": name,
            "track_kind": track_kind,
            "z_index": z_index,
            "root_node_count": self.root.node_count(),
        }))
    }

    pub(crate) fn tool_set_track_state(&mut self, args: &Value) -> Result<Value, String> {
        let id_str = args
            .get("track_id")
            .or_else(|| args.get("node_id"))
            .and_then(Value::as_str)
            .ok_or_else(|| "Missing required string field 'track_id' (or 'node_id')".to_string())?;
        let target_id = parse_uuid(id_str, "track_id")?;

        let node = self
            .root
            .find_by_id_mut(target_id)
            .ok_or_else(|| format!("Track/node '{target_id}' not found"))?;

        if let Some(name) = args
            .get("name")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            node.name = name.to_string();
        }
        if let Some(v) = args.get("visible").and_then(Value::as_bool) {
            node.visible = v;
        }
        if let Some(l) = args.get("locked").and_then(Value::as_bool) {
            node.locked = l;
        }
        if let Some(s) = args.get("solo").and_then(Value::as_bool) {
            if s {
                node.extras.insert("solo".to_string(), json!(true));
            } else {
                node.extras.remove("solo");
            }
        }
        if let Some(m) = args.get("muted").and_then(Value::as_bool) {
            node.audio.muted = m;
        }
        if let Some(z) = args.get("z_index").and_then(Value::as_i64) {
            node.placement.z = z as i32;
        }

        let solo = node.extras.get("solo").and_then(Value::as_bool).unwrap_or(false);
        Ok(json!({
            "track_id": node.id.to_string(),
            "name": node.name,
            "visible": node.visible,
            "locked": node.locked,
            "solo": solo,
            "muted": node.audio.muted,
            "z_index": node.placement.z,
        }))
    }

    pub(crate) fn tool_add_adjustment_layer(&mut self, args: &Value) -> Result<Value, String> {
        let name = args
            .get("name")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("Adjustment Layer")
            .to_string();

        let start = args
            .get("start")
            .and_then(Value::as_f64)
            .unwrap_or(0.0)
            .max(0.0);
        let duration = args
            .get("duration")
            .and_then(Value::as_f64)
            .unwrap_or(5.0)
            .max(0.05);
        let z_index = args
            .get("z_index")
            .and_then(Value::as_i64)
            .unwrap_or(200) as i32;

        let mut filters: Vec<FilterEffect> = Vec::new();
        if let Some(arr) = args.get("filters").and_then(Value::as_array) {
            for f_val in arr {
                filters.push(parse_filter_effect(f_val)?);
            }
        }

        let parent_id = match args.get("parent_id").and_then(Value::as_str) {
            Some(s) if !s.is_empty() => parse_uuid(s, "parent_id")?,
            _ => self.root.id,
        };

        let mut clip = Rona::new(name.clone(), RonaBody::Adjustment);
        clip.timing.start = start;
        clip.timing.duration = Some(duration);
        clip.placement.z = z_index;
        clip.style.filters = filters;

        let node_id = clip.id;
        let filter_count = clip.style.filters.len();

        let parent = self
            .root
            .find_by_id_mut(parent_id)
            .ok_or_else(|| format!("Parent node '{parent_id}' not found"))?;
        parent.children.push(clip);

        Ok(json!({
            "node_id": node_id.to_string(),
            "parent_id": parent_id.to_string(),
            "name": name,
            "start": start,
            "duration": duration,
            "z_index": z_index,
            "filter_count": filter_count,
        }))
    }

    pub(crate) fn tool_set_speed_ramp(&mut self, args: &Value) -> Result<Value, String> {
        let id_str = args
            .get("node_id")
            .and_then(Value::as_str)
            .ok_or_else(|| "Missing required string field 'node_id'".to_string())?;
        let target_id = parse_uuid(id_str, "node_id")?;

        let node = self
            .root
            .find_by_id_mut(target_id)
            .ok_or_else(|| format!("Node '{target_id}' not found"))?;

        let dur = node.timing.duration.unwrap_or(5.0).max(0.05);

        // Bersihkan keyframe AnimProp::Speed sebelumnya tanpa mengganggu properti animasi lain
        for kf in &mut node.anim.keyframes {
            kf.values.remove(&AnimProp::Speed);
        }
        node.anim.keyframes.retain(|kf| !kf.values.is_empty());

        let mut applied_points: Vec<(f64, f32, EasingKind)> = Vec::new();

        if let Some(preset_str) = args.get("preset").and_then(Value::as_str) {
            let preset = parse_speed_ramp_preset(preset_str)?;
            for &(norm_t, spd) in preset.control_points() {
                applied_points.push((
                    norm_t.clamp(0.0, 1.0) * dur,
                    spd.clamp(0.1, 8.0),
                    EasingKind::EaseInOutCubic,
                ));
            }
        } else if let Some(points_arr) = args.get("points").and_then(Value::as_array) {
            for pt in points_arr {
                let speed = pt
                    .get("speed")
                    .and_then(Value::as_f64)
                    .ok_or_else(|| "Each speed ramp point requires numeric 'speed'".to_string())?
                    .clamp(0.1, 8.0) as f32;
                let local_t = if let Some(t) = pt.get("time").and_then(Value::as_f64) {
                    t.max(0.0)
                } else if let Some(nt) = pt.get("norm_t").and_then(Value::as_f64) {
                    nt.clamp(0.0, 1.0) * dur
                } else {
                    return Err(
                        "Each speed ramp point requires either 'time' (seconds) or 'norm_t' (0..1)"
                            .to_string(),
                    );
                };
                let easing = match pt.get("easing") {
                    Some(v) => serde_json::from_value::<EasingKind>(v.clone())
                        .map_err(|e| format!("Invalid speed ramp point 'easing': {e}"))?,
                    None => EasingKind::EaseInOutCubic,
                };
                applied_points.push((local_t, speed, easing));
            }
        } else {
            return Err("Provide either 'preset' or 'points' for set_speed_ramp".to_string());
        }

        for (local_t, speed, easing) in applied_points {
            if let Some(existing) = node
                .anim
                .keyframes
                .iter_mut()
                .find(|kf| (kf.time - local_t).abs() < 1e-4)
            {
                existing
                    .values
                    .insert(AnimProp::Speed, AnimValue::Float(speed));
                existing.easing = easing;
            } else {
                node.anim.keyframes.push(
                    Keyframe::at(local_t)
                        .with_f32(AnimProp::Speed, speed)
                        .with_easing(easing),
                );
            }
        }
        node.anim.keyframes.sort_by(|a, b| {
            a.time
                .partial_cmp(&b.time)
                .unwrap_or(std::cmp::Ordering::Equal)
        });

        let speed_kf_count = node
            .anim
            .keyframes
            .iter()
            .filter(|kf| kf.values.contains_key(&AnimProp::Speed))
            .count();
        let mid_speed = eval_speed_at(&node.anim, dur * 0.5, 1.0);

        Ok(json!({
            "node_id": target_id.to_string(),
            "has_speed_ramp": has_speed_ramp(&node.anim),
            "speed_keyframe_count": speed_kf_count,
            "sample_speed_mid": mid_speed,
        }))
    }

    pub(crate) fn tool_create_compound_clip(&mut self, args: &Value) -> Result<Value, String> {
        let ids_arr = args
            .get("clip_ids")
            .and_then(Value::as_array)
            .filter(|a| !a.is_empty())
            .ok_or_else(|| "Missing required non-empty array field 'clip_ids'".to_string())?;

        let mut clip_ids = Vec::with_capacity(ids_arr.len());
        for v in ids_arr {
            let s = v
                .as_str()
                .ok_or_else(|| "Every element in 'clip_ids' must be a UUID string".to_string())?;
            let id = parse_uuid(s, "clip_ids")?;
            if id == self.root.id {
                return Err("Cannot include root project node in a compound clip".to_string());
            }
            if !clip_ids.contains(&id) {
                clip_ids.push(id);
            }
        }

        // Pastikan semua clip_ids ada sebelum memutasi tree
        for &cid in &clip_ids {
            if self.root.find_by_id(cid).is_none() {
                return Err(format!("Clip '{cid}' not found"));
            }
        }

        let explicit_parent = match args.get("parent_id").and_then(Value::as_str) {
            Some(s) if !s.is_empty() => Some(parse_uuid(s, "parent_id")?),
            _ => None,
        };
        let dest_parent_id = explicit_parent
            .or_else(|| find_parent_id(&self.root, clip_ids[0]))
            .unwrap_or(self.root.id);

        if self.root.find_by_id(dest_parent_id).is_none() {
            return Err(format!("Destination parent '{dest_parent_id}' not found"));
        }

        let mut extracted: Vec<Rona> = Vec::with_capacity(clip_ids.len());
        for cid in clip_ids {
            if let Some(node) = remove_node_recursive(&mut self.root, cid) {
                extracted.push(node);
            }
        }
        if extracted.is_empty() {
            return Err("No clips could be extracted for compound clip".to_string());
        }

        let min_start = extracted
            .iter()
            .map(|c| c.timing.start)
            .fold(f64::INFINITY, f64::min);
        let max_end = extracted
            .iter()
            .map(|c| c.timing.start + c.timing.duration.unwrap_or(5.0))
            .fold(min_start + 0.1, f64::max);
        let comp_dur = (max_end - min_start).max(0.1);
        let z_index = extracted
            .iter()
            .map(|c| c.placement.z)
            .max()
            .unwrap_or(0);

        for child in &mut extracted {
            child.timing.start = (child.timing.start - min_start).max(0.0);
        }

        let name = args
            .get("name")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("Compound Clip")
            .to_string();

        let mut compound = Rona::new(name.clone(), RonaBody::Empty);
        compound.timing.start = min_start;
        compound.timing.duration = Some(comp_dur);
        compound.placement.z = z_index;
        compound.children = extracted;

        let compound_id = compound.id;
        let child_count = compound.children.len();

        let parent = self
            .root
            .find_by_id_mut(dest_parent_id)
            .ok_or_else(|| format!("Destination parent '{dest_parent_id}' not found"))?;
        parent.children.push(compound);

        Ok(json!({
            "compound_id": compound_id.to_string(),
            "parent_id": dest_parent_id.to_string(),
            "name": name,
            "start": min_start,
            "duration": comp_dur,
            "child_count": child_count,
        }))
    }

    pub(crate) fn tool_ungroup_compound_clip(&mut self, args: &Value) -> Result<Value, String> {
        let id_str = args
            .get("node_id")
            .and_then(Value::as_str)
            .ok_or_else(|| "Missing required string field 'node_id'".to_string())?;
        let target_id = parse_uuid(id_str, "node_id")?;

        if target_id == self.root.id {
            return Err("Cannot ungroup the root project node".to_string());
        }

        {
            let target = self
                .root
                .find_by_id(target_id)
                .ok_or_else(|| format!("Compound clip '{target_id}' not found"))?;
            if !matches!(target.body, RonaBody::Empty) || target.children.is_empty() {
                return Err(format!(
                    "Node '{target_id}' is not a Group/Compound Clip"
                ));
            }
        }

        let parent_id = find_parent_id(&self.root, target_id)
            .ok_or_else(|| format!("Parent of compound clip '{target_id}' not found"))?;

        let group = remove_node_recursive(&mut self.root, target_id)
            .ok_or_else(|| format!("Compound clip '{target_id}' not found"))?;
        let base_start = group.timing.start;
        let mut restored_ids = Vec::with_capacity(group.children.len());
        let mut children = group.children;
        for child in &mut children {
            child.timing.start = (child.timing.start + base_start).max(0.0);
            restored_ids.push(child.id.to_string());
        }

        let parent = self
            .root
            .find_by_id_mut(parent_id)
            .ok_or_else(|| format!("Parent '{parent_id}' not found"))?;
        parent.children.extend(children);

        Ok(json!({
            "ungrouped_id": target_id.to_string(),
            "parent_id": parent_id.to_string(),
            "restored_count": restored_ids.len(),
            "restored_clip_ids": restored_ids,
        }))
    }

    pub(crate) fn tool_set_track_matte(&mut self, args: &Value) -> Result<Value, String> {
        let id_str = args
            .get("node_id")
            .and_then(Value::as_str)
            .ok_or_else(|| "Missing required string field 'node_id'".to_string())?;
        let target_id = parse_uuid(id_str, "node_id")?;

        let clear = args.get("clear").and_then(Value::as_bool).unwrap_or(false);
        let matte_id = match args.get("matte_node_id").and_then(Value::as_str) {
            Some(s) if !s.trim().is_empty() => Some(parse_uuid(s, "matte_node_id")?),
            _ => None,
        };

        if let Some(mid) = matte_id {
            if mid == target_id {
                return Err("A node cannot use itself as its own track matte".to_string());
            }
            if self.root.find_by_id(mid).is_none() {
                return Err(format!("Matte source node '{mid}' not found"));
            }
        }

        let kind = match args.get("kind") {
            Some(v) => serde_json::from_value::<MaskKind>(v.clone())
                .map_err(|e| format!("Invalid track matte 'kind': {e}"))?,
            None => MaskKind::Alpha,
        };
        let feather = args
            .get("feather")
            .and_then(Value::as_f64)
            .unwrap_or(0.0)
            .max(0.0) as f32;

        let node = self
            .root
            .find_by_id_mut(target_id)
            .ok_or_else(|| format!("Node '{target_id}' not found"))?;

        if clear || matte_id.is_none() {
            node.style.masks.clear();
            return Ok(json!({
                "node_id": target_id.to_string(),
                "matte_node_id": Value::Null,
                "mask_count": 0,
            }));
        }

        let spec = MaskSpec {
            mask_node_id: matte_id,
            kind,
            mode: MaskCombineMode::Add,
            feather,
            keep_mask_visible: false,
        };
        node.style.masks = vec![spec];

        Ok(json!({
            "node_id": target_id.to_string(),
            "matte_node_id": matte_id.map(|u| u.to_string()),
            "kind": kind,
            "feather": feather,
            "mask_count": node.style.masks.len(),
        }))
    }

    pub(crate) fn tool_update_shader_uniforms(&mut self, args: &Value) -> Result<Value, String> {
        let id_str = args
            .get("node_id")
            .and_then(Value::as_str)
            .ok_or_else(|| "Missing required string field 'node_id'".to_string())?;
        let target_id = parse_uuid(id_str, "node_id")?;

        let new_uniforms = if args.get("uniforms").is_some() {
            Some(parse_shader_uniforms(args.get("uniforms"))?)
        } else {
            None
        };
        let replace_uniforms = args
            .get("replace_uniforms")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let new_mix = args
            .get("mix")
            .and_then(Value::as_f64)
            .map(|m| m.clamp(0.0, 1.0) as f32);
        let new_wgsl = args.get("wgsl").and_then(Value::as_str).map(ToOwned::to_owned);
        if let Some(ref code) = new_wgsl {
            validate_wgsl_basic(code)?;
        }

        let node = self
            .root
            .find_by_id_mut(target_id)
            .ok_or_else(|| format!("Node '{target_id}' not found"))?;

        match &mut node.body {
            RonaBody::ShaderEffect {
                name,
                source,
                uniforms,
                mix,
                ..
            } => {
                if let Some(u_map) = new_uniforms {
                    if replace_uniforms {
                        *uniforms = u_map;
                    } else {
                        uniforms.extend(u_map);
                    }
                }
                if let Some(m) = new_mix {
                    *mix = m;
                }
                if let Some(code) = new_wgsl {
                    *source = rona_core::ShaderSource::wgsl(code);
                }
                Ok(json!({
                    "node_id": target_id.to_string(),
                    "name": name,
                    "mix": *mix,
                    "uniform_count": uniforms.len(),
                    "uniform_keys": uniforms.keys().cloned().collect::<Vec<_>>(),
                }))
            }
            other => Err(format!(
                "Node '{target_id}' is not a ShaderEffect (found {other:?})"
            )),
        }
    }
}

fn find_parent_id(current: &Rona, target_id: Uuid) -> Option<Uuid> {
    if current.children.iter().any(|c| c.id == target_id) {
        return Some(current.id);
    }
    for child in &current.children {
        if let Some(found) = find_parent_id(child, target_id) {
            return Some(found);
        }
    }
    None
}

fn parse_speed_ramp_preset(raw: &str) -> Result<SpeedRampPreset, String> {
    match raw.trim().to_ascii_lowercase().replace('-', "_").as_str() {
        "normal" => Ok(SpeedRampPreset::Normal),
        "montage" => Ok(SpeedRampPreset::Montage),
        "hero" => Ok(SpeedRampPreset::Hero),
        "bullet" => Ok(SpeedRampPreset::Bullet),
        "flash_in" | "flashin" => Ok(SpeedRampPreset::FlashIn),
        "flash_out" | "flashout" => Ok(SpeedRampPreset::FlashOut),
        other => Err(format!(
            "Unknown speed ramp preset '{other}' (expected normal, montage, hero, bullet, flash_in, or flash_out)"
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rona_core::ShaderUniform;

    #[test]
    fn test_add_track_and_set_track_state() {
        let mut session = RonaMcpSession::default_project("MultiTrack", 1920, 1080, 30);
        let track = session
            .execute_tool(
                "add_track",
                json!({
                    "name": "Adjustment 1",
                    "track_kind": "adjustment",
                    "visible": true
                }),
            )
            .expect("add_track should succeed");
        let track_id = track["track_id"].as_str().unwrap().to_string();
        assert_eq!(track["z_index"], 200);

        let updated = session
            .execute_tool(
                "set_track_state",
                json!({
                    "track_id": track_id,
                    "locked": true,
                    "solo": true,
                    "visible": false,
                    "z_index": 250
                }),
            )
            .expect("set_track_state should succeed");
        assert_eq!(updated["locked"], true);
        assert_eq!(updated["solo"], true);
        assert_eq!(updated["visible"], false);
        assert_eq!(updated["z_index"], 250);
    }

    #[test]
    fn test_add_adjustment_layer_with_filters() {
        let mut session = RonaMcpSession::default_project("Adj Demo", 1920, 1080, 30);
        let res = session
            .execute_tool(
                "add_adjustment_layer",
                json!({
                    "name": "Warm Grade",
                    "start": 1.0,
                    "duration": 4.0,
                    "filters": [
                        { "kind": "adjust", "exposure": 0.25, "saturation": 1.2 },
                        { "kind": "vignette", "intensity": 0.4, "radius": 0.65 }
                    ]
                }),
            )
            .expect("add_adjustment_layer should succeed");
        assert_eq!(res["filter_count"], 2);
        let id = Uuid::parse_str(res["node_id"].as_str().unwrap()).unwrap();
        let node = session.root.find_by_id(id).unwrap();
        assert!(matches!(node.body, RonaBody::Adjustment));
        assert_eq!(node.style.filters.len(), 2);
    }

    #[test]
    fn test_set_speed_ramp_preset_and_custom() {
        let mut session = RonaMcpSession::default_project("Speed Demo", 1920, 1080, 30);
        let clip = session
            .execute_tool(
                "add_node",
                json!({
                    "name": "Action Shot",
                    "kind": "clip",
                    "timing": { "start": 0.0, "duration": 4.0 }
                }),
            )
            .unwrap();
        let cid = clip["node_id"].as_str().unwrap().to_string();

        let res = session
            .execute_tool(
                "set_speed_ramp",
                json!({ "node_id": cid, "preset": "hero" }),
            )
            .expect("hero preset should succeed");
        assert_eq!(res["has_speed_ramp"], true);
        assert_eq!(res["speed_keyframe_count"], 5);

        // Reset back to normal clears AnimProp::Speed keyframes
        let reset = session
            .execute_tool(
                "set_speed_ramp",
                json!({ "node_id": cid, "preset": "normal" }),
            )
            .expect("normal preset should succeed");
        assert_eq!(reset["has_speed_ramp"], false);
        assert_eq!(reset["speed_keyframe_count"], 0);

        // Custom points
        let custom = session
            .execute_tool(
                "set_speed_ramp",
                json!({
                    "node_id": cid,
                    "points": [
                        { "norm_t": 0.0, "speed": 2.0 },
                        { "norm_t": 0.5, "speed": 0.5 },
                        { "norm_t": 1.0, "speed": 2.0 }
                    ]
                }),
            )
            .expect("custom speed ramp should succeed");
        assert_eq!(custom["speed_keyframe_count"], 3);
        let mid = custom["sample_speed_mid"].as_f64().unwrap();
        assert!((mid - 0.5).abs() < 0.05);
    }

    #[test]
    fn test_compound_clip_create_and_ungroup() {
        let mut session = RonaMcpSession::default_project("Comp Demo", 1920, 1080, 30);
        let c1 = session
            .execute_tool(
                "add_node",
                json!({ "name": "Clip A", "kind": "clip", "timing": { "start": 2.0, "duration": 3.0 } }),
            )
            .unwrap()["node_id"]
            .as_str()
            .unwrap()
            .to_string();
        let c2 = session
            .execute_tool(
                "add_node",
                json!({ "name": "Clip B", "kind": "clip", "timing": { "start": 4.0, "duration": 2.0 } }),
            )
            .unwrap()["node_id"]
            .as_str()
            .unwrap()
            .to_string();

        let comp = session
            .execute_tool(
                "create_compound_clip",
                json!({ "clip_ids": [c1, c2], "name": "Intro Pre-Comp" }),
            )
            .expect("create_compound_clip should succeed");
        assert_eq!(comp["start"], 2.0);
        assert_eq!(comp["duration"], 4.0);
        assert_eq!(comp["child_count"], 2);

        let comp_id = Uuid::parse_str(comp["compound_id"].as_str().unwrap()).unwrap();
        let comp_node = session.root.find_by_id(comp_id).unwrap();
        assert_eq!(comp_node.children[0].timing.start, 0.0);
        assert_eq!(comp_node.children[1].timing.start, 2.0);

        let ungrouped = session
            .execute_tool(
                "ungroup_compound_clip",
                json!({ "node_id": comp_id.to_string() }),
            )
            .expect("ungroup_compound_clip should succeed");
        assert_eq!(ungrouped["restored_count"], 2);
        assert!(session.root.find_by_id(comp_id).is_none());
        let c2_node = session
            .root
            .find_by_id(Uuid::parse_str(&c2).unwrap())
            .unwrap();
        assert!((c2_node.timing.start - 4.0).abs() < 1e-6);
    }

    #[test]
    fn test_set_track_matte_and_clear() {
        let mut session = RonaMcpSession::default_project("Matte Demo", 1920, 1080, 30);
        let video = session
            .execute_tool("add_node", json!({ "name": "Footage", "kind": "clip" }))
            .unwrap()["node_id"]
            .as_str()
            .unwrap()
            .to_string();
        let matte = session
            .execute_tool("add_node", json!({ "name": "Luma Title", "kind": "clip" }))
            .unwrap()["node_id"]
            .as_str()
            .unwrap()
            .to_string();

        let res = session
            .execute_tool(
                "set_track_matte",
                json!({
                    "node_id": video,
                    "matte_node_id": matte,
                    "kind": "inverted_luminance",
                    "feather": 4.0
                }),
            )
            .expect("set_track_matte should succeed");
        assert_eq!(res["mask_count"], 1);
        let v_node = session
            .root
            .find_by_id(Uuid::parse_str(&video).unwrap())
            .unwrap();
        assert_eq!(v_node.style.masks[0].kind, MaskKind::InvertedLuminance);
        assert_eq!(
            v_node.style.masks[0].mask_node_id,
            Some(Uuid::parse_str(&matte).unwrap())
        );

        let cleared = session
            .execute_tool("set_track_matte", json!({ "node_id": video, "clear": true }))
            .expect("clear track matte should succeed");
        assert_eq!(cleared["mask_count"], 0);
    }

    #[test]
    fn test_update_shader_uniforms() {
        let mut session = RonaMcpSession::default_project("Shader Tune", 1080, 1920, 30);
        let created = session
            .execute_tool(
                "create_shader_effect",
                json!({
                    "name": "Chromatic",
                    "wgsl": "@fragment fn fs_main() -> @location(0) vec4<f32> { return vec4<f32>(1.0); }",
                    "uniforms": { "u_amount": 0.2 },
                    "mix": 0.5
                }),
            )
            .unwrap();
        let sid = created["node_id"].as_str().unwrap().to_string();

        let updated = session
            .execute_tool(
                "update_shader_uniforms",
                json!({
                    "node_id": sid,
                    "uniforms": { "u_amount": 0.85, "u_tint": "#FF00AA" },
                    "mix": 0.9
                }),
            )
            .expect("update_shader_uniforms should succeed");
        assert_eq!(updated["uniform_count"], 2);
        let node = session
            .root
            .find_by_id(Uuid::parse_str(&sid).unwrap())
            .unwrap();
        match &node.body {
            RonaBody::ShaderEffect { uniforms, mix, .. } => {
                assert!((*mix - 0.9).abs() < 1e-5);
                assert_eq!(uniforms.get("u_amount"), Some(&ShaderUniform::Float(0.85)));
                assert_eq!(
                    uniforms.get("u_tint"),
                    Some(&ShaderUniform::Color("#FF00AA".to_string()))
                );
            }
            other => panic!("expected ShaderEffect, got {other:?}"),
        }
    }
}
