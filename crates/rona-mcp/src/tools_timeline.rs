//! Tool MCP untuk operasi timeline NLE: track, adjustment layer, trim/split, speed ramp,
//! compound clip, dan track matte di atas `Scene` Schema v1.

use rona_core::{
    prop, AnimValue, Content, EffectSpec, MaskCombineMode, MaskKind, MaskSpec, Node,
    Track, TrackKeyframe,
};
use serde_json::{json, Value};
use uuid::Uuid;

use crate::helpers::{
    find_node_by_id_mut, find_parent_id, json_to_param_value, parse_uuid, remove_node_by_id,
};
use crate::RonaMcpSession;

fn split_node_in_tree(parent: &mut Node, target_id: Uuid, at_time: f64) -> Result<(Uuid, Uuid), String> {
    if let Some(idx) = parent.children.iter().position(|c| c.id == target_id) {
        let orig = &mut parent.children[idx];
        let start = orig.timing.start;
        let dur = orig
            .timing
            .duration
            .ok_or_else(|| "Cannot split a clip with unbounded duration".to_string())?;
        let end = start + dur;
        if at_time <= start + 1e-4 || at_time >= end - 1e-4 {
            return Err(format!(
                "Split time {at_time:.3}s must be strictly inside clip range ({start:.3}s..{end:.3}s)"
            ));
        }

        let left_dur = at_time - start;
        let right_dur = end - at_time;

        let mut right = orig.clone();
        right.id = Uuid::new_v4();
        right.name = format!("{} (Part 2)", orig.name);
        right.timing.start = at_time;
        right.timing.duration = Some(right_dur);
        match &mut right.content {
            Content::Video { in_point, speed, .. } | Content::Audio { in_point, speed, .. } => {
                *in_point += left_dur * (*speed).abs();
            }
            _ => {}
        }

        orig.timing.duration = Some(left_dur);
        let right_id = right.id;
        parent.children.insert(idx + 1, right);
        return Ok((target_id, right_id));
    }
    for child in &mut parent.children {
        if let Ok(pair) = split_node_in_tree(child, target_id, at_time) {
            return Ok(pair);
        }
    }
    Err(format!("Clip node '{target_id}' not found"))
}

fn speed_ramp_preset_keyframes(preset: &str, dur: f64) -> Result<Vec<TrackKeyframe>, String> {
    let d = dur.max(0.5);
    let pts: Vec<(f64, f32)> = match preset.trim().to_ascii_lowercase().as_str() {
        "linear" => vec![(0.0, 1.0), (d, 1.0)],
        "montage" => vec![(0.0, 2.5), (d * 0.35, 0.5), (d * 0.7, 2.0), (d, 1.0)],
        "hero_time" => vec![(0.0, 2.0), (d * 0.4, 0.25), (d * 0.65, 0.25), (d, 2.0)],
        "bullet" => vec![(0.0, 3.0), (d * 0.3, 0.3), (d * 0.8, 0.3), (d, 3.0)],
        "jump_in" => vec![(0.0, 0.5), (d * 0.25, 3.0), (d * 0.6, 0.8), (d, 1.0)],
        "flash_in" => vec![(0.0, 3.5), (d * 0.3, 1.0), (d, 1.0)],
        "flash_out" => vec![(0.0, 1.0), (d * 0.7, 1.0), (d, 3.5)],
        other => return Err(format!("Unknown speed ramp preset '{other}'")),
    };
    Ok(pts
        .into_iter()
        .map(|(t, v)| TrackKeyframe::new(t, AnimValue::Float(v)).with_easing(rona_base::presets::easing::ease_in_out()))
        .collect())
}

impl RonaMcpSession {
    pub(crate) fn tool_add_track(&mut self, args: &Value) -> Result<Value, String> {
        let name = args
            .get("name")
            .and_then(Value::as_str)
            .ok_or_else(|| "Missing 'name'".to_string())?;
        let kind = args
            .get("kind")
            .and_then(Value::as_str)
            .unwrap_or("video")
            .to_ascii_lowercase();
        let z_index = args.get("z_index").and_then(Value::as_i64).unwrap_or(0) as i32;

        let mut track = Node::new(name, Content::Empty);
        track.role = Some(format!("track:{kind}"));
        track.frame.z = z_index;
        let track_id = track.id;
        self.scene.root.children.push(track);

        Ok(json!({
            "ok": true,
            "track_id": track_id.to_string(),
            "name": name,
            "role": format!("track:{kind}"),
        }))
    }

    pub(crate) fn tool_set_track_state(&mut self, args: &Value) -> Result<Value, String> {
        let id = self.resolve_target_id(args, "track_id", "name")?;
        let track = find_node_by_id_mut(&mut self.scene.root, id)
            .ok_or_else(|| format!("Track '{id}' not found"))?;

        if let Some(v) = args.get("visible").and_then(Value::as_bool) {
            track.visible = v;
        }
        if let Some(l) = args.get("locked").and_then(Value::as_bool) {
            track.locked = l;
        }
        if let Some(m) = args.get("muted").and_then(Value::as_bool) {
            track.audio.muted = m;
        }
        if let Some(vol) = args.get("volume").and_then(Value::as_f64) {
            track.audio.volume = (vol as f32).clamp(0.0, 2.0);
        }
        if let Some(solo) = args.get("solo").and_then(Value::as_bool) {
            track.extras.insert("solo".to_string(), Value::Bool(solo));
        }
        if let Some(name) = args.get("name").and_then(Value::as_str) {
            track.name = name.to_string();
        }

        Ok(json!({
            "ok": true,
            "track_id": id.to_string(),
            "name": track.name,
            "visible": track.visible,
            "locked": track.locked,
            "muted": track.audio.muted,
            "volume": track.audio.volume,
        }))
    }

    pub(crate) fn tool_add_adjustment_layer(&mut self, args: &Value) -> Result<Value, String> {
        let name = args
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or("Adjustment Layer");
        let start = args.get("start").and_then(Value::as_f64).unwrap_or(0.0);
        let duration = args.get("duration").and_then(Value::as_f64).unwrap_or(5.0);

        let mut layer = Node::new(name, Content::Empty);
        layer.role = Some("adjustment_layer".to_string());
        layer.timing.start = start;
        layer.timing.duration = Some(duration);

        if let Some(effects) = args.get("effects").and_then(Value::as_array) {
            for fx in effects {
                let raw_id = fx
                    .get("effect_id")
                    .or_else(|| fx.get("id"))
                    .and_then(Value::as_str)
                    .unwrap_or("base:color_adjust");
                let id = if raw_id.contains(':') {
                    raw_id.to_string()
                } else {
                    format!("base:{raw_id}")
                };
                let mut spec = EffectSpec::new(id.clone());
                if let Some(params) = fx.get("params").and_then(Value::as_object) {
                    for (k, v) in params {
                        spec = spec.with_param(k.clone(), json_to_param_value(v));
                    }
                }
                layer.children.push(Node::new(id, Content::Effect(spec)));
            }
        } else {
            let raw_id = args
                .get("effect_id")
                .and_then(Value::as_str)
                .unwrap_or("base:color_adjust");
            let id = if raw_id.contains(':') {
                raw_id.to_string()
            } else {
                format!("base:{raw_id}")
            };
            let mut spec = EffectSpec::new(id.clone());
            if let Some(params) = args.get("params").and_then(Value::as_object) {
                for (k, v) in params {
                    spec = spec.with_param(k.clone(), json_to_param_value(v));
                }
            }
            layer.children.push(Node::new(id, Content::Effect(spec)));
        }

        let layer_id = layer.id;
        let effect_count = layer.children.len();
        self.scene.root.children.push(layer);

        Ok(json!({
            "ok": true,
            "node_id": layer_id.to_string(),
            "name": name,
            "effect_count": effect_count,
        }))
    }

    pub(crate) fn tool_edit_clip(&mut self, args: &Value) -> Result<Value, String> {
        let action = args
            .get("action")
            .and_then(Value::as_str)
            .ok_or_else(|| "Missing 'action'".to_string())?
            .to_ascii_lowercase();
        let id = self.resolve_target_id(args, "node_id", "node_name")?;

        match action.as_str() {
            "trim" | "move" => {
                let node = find_node_by_id_mut(&mut self.scene.root, id)
                    .ok_or_else(|| format!("Clip '{id}' not found"))?;
                if let Some(new_start) = args.get("start").and_then(Value::as_f64) {
                    if action == "trim" {
                        let delta = new_start - node.timing.start;
                        if delta > 0.0 {
                            match &mut node.content {
                                Content::Video { in_point, speed, .. }
                                | Content::Audio { in_point, speed, .. } => {
                                    *in_point += delta * (*speed).abs();
                                }
                                _ => {}
                            }
                            if let Some(dur) = node.timing.duration {
                                node.timing.duration = Some((dur - delta).max(0.05));
                            }
                        }
                    }
                    node.timing.start = new_start.max(0.0);
                }
                if let Some(new_dur) = args.get("duration").and_then(Value::as_f64) {
                    node.timing.duration = Some(new_dur.max(0.05));
                }
                Ok(json!({
                    "ok": true,
                    "action": action,
                    "node_id": id.to_string(),
                    "start": node.timing.start,
                    "duration": node.timing.duration,
                }))
            }
            "split" => {
                let at_time = args
                    .get("at_time")
                    .and_then(Value::as_f64)
                    .ok_or_else(|| "Split action requires 'at_time'".to_string())?;
                let (left_id, right_id) = split_node_in_tree(&mut self.scene.root, id, at_time)?;
                Ok(json!({
                    "ok": true,
                    "action": "split",
                    "left_id": left_id.to_string(),
                    "right_id": right_id.to_string(),
                    "at_time": at_time,
                }))
            }
            other => Err(format!("Unknown edit_clip action '{other}'")),
        }
    }

    pub(crate) fn tool_set_speed_ramp(&mut self, args: &Value) -> Result<Value, String> {
        let id = self.resolve_target_id(args, "node_id", "node_name")?;
        let node = find_node_by_id_mut(&mut self.scene.root, id)
            .ok_or_else(|| format!("Node '{id}' not found"))?;

        if let Some(sp) = args.get("speed").and_then(Value::as_f64) {
            match &mut node.content {
                Content::Video { speed, .. } | Content::Audio { speed, .. } => {
                    *speed = sp.clamp(0.05, 16.0);
                }
                _ => {}
            }
        }

        let dur = node.timing.duration.unwrap_or(5.0);
        let kfs = if let Some(preset) = args.get("preset").and_then(Value::as_str) {
            speed_ramp_preset_keyframes(preset, dur)?
        } else if let Some(points) = args.get("points").and_then(Value::as_array) {
            let mut out = Vec::with_capacity(points.len());
            for pt in points {
                let t = pt.get("time").and_then(Value::as_f64).unwrap_or(0.0);
                let v = pt
                    .get("speed")
                    .or_else(|| pt.get("value"))
                    .and_then(Value::as_f64)
                    .unwrap_or(1.0) as f32;
                out.push(
                    TrackKeyframe::new(t, AnimValue::Float(v.clamp(0.05, 16.0)))
                        .with_easing(rona_base::presets::easing::ease_in_out()),
                );
            }
            out
        } else {
            Vec::new()
        };

        let keyframe_count = kfs.len();
        if !kfs.is_empty() {
            node.anim
                .tracks
                .insert(prop::MEDIA_SPEED.to_string(), Track::from_keyframes(kfs));
        }

        Ok(json!({
            "ok": true,
            "node_id": id.to_string(),
            "keyframe_count": keyframe_count,
        }))
    }

    pub(crate) fn tool_create_compound_clip(&mut self, args: &Value) -> Result<Value, String> {
        let raw_ids = args
            .get("clip_ids")
            .and_then(Value::as_array)
            .ok_or_else(|| "Missing 'clip_ids' array".to_string())?;
        if raw_ids.is_empty() {
            return Err("'clip_ids' cannot be empty".to_string());
        }
        let ids: Vec<Uuid> = raw_ids
            .iter()
            .filter_map(Value::as_str)
            .map(parse_uuid)
            .collect::<Result<Vec<_>, _>>()?;
        let name = args
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or("Compound Clip");

        let parent_id = find_parent_id(&self.scene.root, ids[0])
            .ok_or_else(|| format!("Clip '{}' not found", ids[0]))?;

        let mut extracted = Vec::new();
        for id in &ids {
            if let Some(node) = remove_node_by_id(&mut self.scene.root, *id) {
                extracted.push(node);
            }
        }
        if extracted.is_empty() {
            return Err("No matching clips found".to_string());
        }

        let min_start = extracted
            .iter()
            .map(|n| n.timing.start)
            .fold(f64::INFINITY, f64::min);
        let max_end = extracted
            .iter()
            .map(|n| n.timing.start + n.timing.duration.unwrap_or(0.0))
            .fold(0.0_f64, f64::max);

        for child in &mut extracted {
            child.timing.start = (child.timing.start - min_start).max(0.0);
        }

        let mut compound = Node::new(name, Content::Empty);
        compound.role = Some("compound_clip".to_string());
        compound.timing.start = if min_start.is_finite() { min_start } else { 0.0 };
        if max_end > compound.timing.start {
            compound.timing.duration = Some(max_end - compound.timing.start);
        }
        compound.children = extracted;
        let compound_id = compound.id;
        let child_count = compound.children.len();

        if let Some(parent) = find_node_by_id_mut(&mut self.scene.root, parent_id) {
            parent.children.push(compound);
        } else {
            self.scene.root.children.push(compound);
        }

        Ok(json!({
            "ok": true,
            "compound_id": compound_id.to_string(),
            "name": name,
            "child_count": child_count,
        }))
    }

    pub(crate) fn tool_ungroup_compound_clip(&mut self, args: &Value) -> Result<Value, String> {
        let compound_id = self.resolve_target_id(args, "compound_id", "name")?;
        let parent_id = find_parent_id(&self.scene.root, compound_id)
            .ok_or_else(|| format!("Compound clip '{compound_id}' not found"))?;
        let compound = remove_node_by_id(&mut self.scene.root, compound_id)
            .ok_or_else(|| format!("Compound clip '{compound_id}' not found"))?;

        let offset = compound.timing.start;
        let mut released_ids = Vec::new();
        for mut child in compound.children {
            child.timing.start += offset;
            released_ids.push(child.id.to_string());
            if let Some(parent) = find_node_by_id_mut(&mut self.scene.root, parent_id) {
                parent.children.push(child);
            } else {
                self.scene.root.children.push(child);
            }
        }

        Ok(json!({
            "ok": true,
            "ungrouped_id": compound_id.to_string(),
            "released_ids": released_ids,
        }))
    }

    pub(crate) fn tool_set_track_matte(&mut self, args: &Value) -> Result<Value, String> {
        let target_id = self.resolve_target_id(args, "node_id", "node_name")?;
        let clear = args.get("clear").and_then(Value::as_bool).unwrap_or(false);
        let node = find_node_by_id_mut(&mut self.scene.root, target_id)
            .ok_or_else(|| format!("Node '{target_id}' not found"))?;

        if clear {
            node.style.masks.clear();
            return Ok(json!({ "ok": true, "node_id": target_id.to_string(), "cleared": true }));
        }

        let matte_id = args
            .get("matte_node_id")
            .and_then(Value::as_str)
            .ok_or_else(|| "Missing 'matte_node_id'".to_string())?;
        let matte_uuid = parse_uuid(matte_id)?;
        let inverted = args
            .get("inverted")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let mode_str = args
            .get("mode")
            .and_then(Value::as_str)
            .unwrap_or("alpha")
            .to_ascii_lowercase();
        let kind = match (mode_str.as_str(), inverted) {
            ("luma" | "luminance", false) => MaskKind::Luminance,
            ("luma" | "luminance", true) => MaskKind::InvertedLuminance,
            (_, true) => MaskKind::InvertedAlpha,
            (_, false) => MaskKind::Alpha,
        };

        node.style.masks = vec![MaskSpec {
            mask_node_id: Some(matte_uuid),
            kind,
            mode: MaskCombineMode::Add,
            feather: 0.0,
            keep_mask_visible: false,
        }];

        Ok(json!({
            "ok": true,
            "node_id": target_id.to_string(),
            "matte_node_id": matte_uuid.to_string(),
            "kind": format!("{kind:?}"),
        }))
    }
}
