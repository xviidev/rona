//! Tool MCP untuk manipulasi `Scene`, `Node`, `InputDef`, keyframe, mask, caption, teks, dan preview render.

use std::io::Cursor;

use rona_core::{
    evaluate_scene, save_package_bytes, AnimValue, Bindable, Content, EasingKind, EffectSpec,
    EvalContext, FillRule, Frame, InputDef, InputKind, Length, MaskCombineMode, MaskKind, MaskSpec, MediaFit, Node, SizeSpec,
    Package, Paint, ShapeGeometry, SpanActiveStyle, SpanTiming, TextDoc, TextSpan, Track,
    TrackKeyframe, TransitionSpec, Vec2,
};
use rona_render::{AssetStore, RenderConfig, RenderContext};
use serde_json::{json, Value};
use uuid::Uuid;

use crate::helpers::{
    encode_base64, extract_template_placeholders, find_node_by_id, find_node_by_id_mut,
    find_node_id_by_name, infer_input_kind, json_to_param_value, parse_uuid, remove_node_by_id,
    upsert_input_def,
};
use crate::RonaMcpSession;

fn collect_node_summary(node: &Node, depth: usize, out: &mut Vec<Value>) {
    let kind = match &node.content {
        Content::Empty => "empty",
        Content::Shape { .. } => "shape",
        Content::Text(_) => "text",
        Content::Image { .. } => "image",
        Content::Video { .. } => "video",
        Content::Audio { .. } => "audio",
        Content::Effect(_) => "effect",
        Content::Transition(_) => "transition",
        Content::Composition { .. } => "composition",
    };
    out.push(json!({
        "id": node.id.to_string(),
        "name": node.name,
        "kind": kind,
        "role": node.role,
        "depth": depth,
        "visible": node.visible,
        "locked": node.locked,
        "x": node.frame.x,
        "y": node.frame.y,
        "width": node.frame.width,
        "height": node.frame.height,
        "start": node.timing.start,
        "duration": node.timing.duration,
        "children_count": node.children.len(),
    }));
    for child in &node.children {
        collect_node_summary(child, depth + 1, out);
    }
}

impl RonaMcpSession {
    pub(crate) fn resolve_target_id(
        &self,
        args: &Value,
        id_key: &str,
        name_key: &str,
    ) -> Result<Uuid, String> {
        if let Some(id_str) = args.get(id_key).and_then(Value::as_str) {
            return parse_uuid(id_str);
        }
        if let Some(name) = args.get(name_key).and_then(Value::as_str) {
            return find_node_id_by_name(&self.scene.root, name)
                .ok_or_else(|| format!("Node named '{name}' not found"));
        }
        Err(format!("Missing '{id_key}' or '{name_key}'"))
    }

    pub(crate) fn tool_inspect_project(&self, args: &Value) -> Result<Value, String> {
        let include_tree = args
            .get("include_tree")
            .and_then(Value::as_bool)
            .unwrap_or(true);
        let target = if let Some(id_str) = args.get("node_id").and_then(Value::as_str) {
            let id = parse_uuid(id_str)?;
            find_node_by_id(&self.scene.root, id)
                .ok_or_else(|| format!("Node '{id}' not found"))?
        } else {
            &self.scene.root
        };

        let mut nodes = Vec::new();
        if include_tree {
            collect_node_summary(target, 0, &mut nodes);
        }

        Ok(json!({
            "scene_id": self.scene.root.id.to_string(),
            "name": self.scene.root.name,
            "width": self.scene.width,
            "height": self.scene.height,
            "fps": self.scene.fps,
            "duration": self.scene.effective_duration(),
            "inputs_schema": self.scene.inputs,
            "live_inputs": self.inputs,
            "nodes_count": nodes.len(),
            "nodes": nodes,
        }))
    }

    pub(crate) fn tool_set_doc_settings(&mut self, args: &Value) -> Result<Value, String> {
        if let Some(name) = args
            .get("name")
            .or_else(|| args.get("title"))
            .and_then(Value::as_str)
        {
            self.scene.root.name = name.to_string();
        }
        if let Some(w_val) = args.get("width") {
            let w = w_val
                .as_u64()
                .ok_or_else(|| "'width' harus berupa bilangan bulat positif (64..=16384)".to_string())?;
            if !(64..=16_384).contains(&w) {
                return Err(format!("'width' ({w}) di luar rentang yang diizinkan (64..=16384)"));
            }
            self.scene.width = w as u32;
        }
        if let Some(h_val) = args.get("height") {
            let h = h_val
                .as_u64()
                .ok_or_else(|| "'height' harus berupa bilangan bulat positif (64..=16384)".to_string())?;
            if !(64..=16_384).contains(&h) {
                return Err(format!("'height' ({h}) di luar rentang yang diizinkan (64..=16384)"));
            }
            self.scene.height = h as u32;
        }
        if let Some(fps_val) = args.get("fps") {
            let fps = fps_val
                .as_u64()
                .ok_or_else(|| "'fps' harus berupa bilangan bulat positif (1..=240)".to_string())?;
            if !(1..=240).contains(&fps) {
                return Err(format!("'fps' ({fps}) di luar rentang yang diizinkan (1..=240)"));
            }
            self.scene.fps = fps as u32;
        }
        if let Some(dur_val) = args.get("duration") {
            let dur = dur_val
                .as_f64()
                .filter(|d| d.is_finite() && (0.0..=86_400.0).contains(d))
                .ok_or_else(|| "'duration' harus berupa angka finit dalam rentang 0..=86400 detik".to_string())?;
            self.scene.root.timing.duration = Some(dur);
        }
        Ok(json!({
            "ok": true,
            "name": self.scene.root.name,
            "width": self.scene.width,
            "height": self.scene.height,
            "fps": self.scene.fps,
            "duration": self.scene.effective_duration(),
        }))
    }

    pub(crate) fn tool_set_input(&mut self, args: &Value) -> Result<Value, String> {
        let key = args
            .get("key")
            .and_then(Value::as_str)
            .ok_or_else(|| "Missing 'key'".to_string())?
            .to_string();
        let value = args
            .get("value")
            .cloned()
            .ok_or_else(|| "Missing 'value'".to_string())?;
        let label = args
            .get("label")
            .and_then(Value::as_str)
            .unwrap_or(&key)
            .to_string();

        let kind = infer_input_kind(&value);
        let def = InputDef {
            key: key.clone(),
            label,
            kind,
            default_value: value.clone(),
            group: None,
            description: None,
        };
        upsert_input_def(&mut self.scene.inputs, def);
        self.inputs.insert(key.clone(), value.clone());

        Ok(json!({
            "ok": true,
            "key": key,
            "value": value,
        }))
    }

    pub(crate) fn tool_add_node(&mut self, args: &Value) -> Result<Value, String> {
        let name = args
            .get("name")
            .and_then(Value::as_str)
            .ok_or_else(|| "Missing 'name'".to_string())?;
        let kind = args
            .get("kind")
            .and_then(Value::as_str)
            .unwrap_or("empty")
            .to_ascii_lowercase();

        let content = match kind.as_str() {
            "rect" | "shape" => Content::shape(ShapeGeometry::Rect),
            "ellipse" | "circle" => Content::shape(ShapeGeometry::Ellipse),
            "polygon" => Content::shape(ShapeGeometry::Polygon {
                sides: args.get("sides").and_then(Value::as_u64).unwrap_or(6) as u32,
                inner_radius: args
                    .get("inner_radius")
                    .and_then(Value::as_f64)
                    .map(|v| v as f32),
                corner_rounding: args
                    .get("corner_rounding")
                    .and_then(Value::as_f64)
                    .unwrap_or(0.0) as f32,
            }),
            "path" => Content::shape(ShapeGeometry::Path {
                d: Bindable::Static(
                    args.get("d")
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                        .to_string(),
                ),
                view_box: None,
                trim_start: 0.0,
                trim_end: 1.0,
                trim_offset: 0.0,
                fill_rule: FillRule::NonZero,
                network: None,
            }),
            "text" => {
                let text = args
                    .get("text")
                    .and_then(Value::as_str)
                    .unwrap_or(name);
                let mut doc = TextDoc::plain(text);
                if let Some(sz) = args.get("font_size").and_then(Value::as_f64) {
                    doc.font_size = sz as f32;
                }
                Content::Text(doc)
            }
            "image" => Content::Image {
                asset_id: None,
                src: Bindable::Static(
                    args.get("src")
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                        .to_string(),
                ),
                fit: MediaFit::Contain,
                focal: Vec2::HALF,
            },
            "video" | "clip" => Content::Video {
                asset_id: None,
                src: Bindable::Static(
                    args.get("src")
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                        .to_string(),
                ),
                fit: MediaFit::Contain,
                in_point: args.get("in_point").and_then(Value::as_f64).unwrap_or(0.0),
                speed: args.get("speed").and_then(Value::as_f64).unwrap_or(1.0),
                reversed: false,
                loop_media: false,
                freeze_frame: None,
            },
            "audio" => Content::Audio {
                asset_id: None,
                src: Bindable::Static(
                    args.get("src")
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                        .to_string(),
                ),
                in_point: args.get("in_point").and_then(Value::as_f64).unwrap_or(0.0),
                speed: args.get("speed").and_then(Value::as_f64).unwrap_or(1.0),
                loop_media: false,
            },
            "effect" => {
                let id = args
                    .get("effect_id")
                    .and_then(Value::as_str)
                    .unwrap_or("base:blur");
                let mut spec = EffectSpec::new(id);
                if let Some(params) = args.get("params").and_then(Value::as_object) {
                    for (k, v) in params {
                        spec = spec.with_param(k.clone(), json_to_param_value(v));
                    }
                }
                Content::Effect(spec)
            }
            "transition" => {
                let id = args
                    .get("transition_id")
                    .and_then(Value::as_str)
                    .unwrap_or("base:crossfade");
                Content::Transition(TransitionSpec::new(id))
            }
            _ => Content::Empty,
        };

        let mut node = Node::new(name, content);
        let x = args.get("x").and_then(Value::as_f64).unwrap_or(0.0) as f32;
        let y = args.get("y").and_then(Value::as_f64).unwrap_or(0.0) as f32;
        node.frame.x = Length::Px(x);
        node.frame.y = Length::Px(y);
        if let Some(w) = args.get("width").and_then(Value::as_f64) {
            node.frame.width = SizeSpec::px(w as f32);
        }
        if let Some(h) = args.get("height").and_then(Value::as_f64) {
            node.frame.height = SizeSpec::px(h as f32);
        }
        if let Some(fill_hex) = args.get("fill").and_then(Value::as_str) {
            node.style.fills.push(Bindable::Static(Paint::solid(fill_hex)));
        }
        if let Some(timing) = args.get("timing").and_then(Value::as_object) {
            if let Some(st) = timing.get("start").and_then(Value::as_f64) {
                node.timing.start = st;
            }
            if let Some(dur) = timing.get("duration").and_then(Value::as_f64) {
                node.timing.duration = Some(dur);
            }
        }

        let new_id = node.id;
        let node_name = node.name.clone();
        let parent_id = args
            .get("parent_id")
            .and_then(Value::as_str)
            .map(parse_uuid)
            .transpose()?;

        let parent = match parent_id {
            Some(pid) => find_node_by_id_mut(&mut self.scene.root, pid)
                .ok_or_else(|| format!("Parent node '{pid}' not found"))?,
            None => &mut self.scene.root,
        };
        parent.children.push(node);

        Ok(json!({
            "ok": true,
            "node_id": new_id.to_string(),
            "name": node_name,
            "kind": kind,
        }))
    }

    pub(crate) fn tool_update_node(&mut self, args: &Value) -> Result<Value, String> {
        let id = self.resolve_target_id(args, "node_id", "node_name")?;
        let node = find_node_by_id_mut(&mut self.scene.root, id)
            .ok_or_else(|| format!("Node '{id}' not found"))?;

        if let Some(name) = args.get("name").and_then(Value::as_str) {
            node.name = name.to_string();
        }
        if let Some(x) = args.get("x").and_then(Value::as_f64) {
            node.frame.x = Length::Px(x as f32);
        }
        if let Some(y) = args.get("y").and_then(Value::as_f64) {
            node.frame.y = Length::Px(y as f32);
        }
        if let Some(w) = args.get("width").and_then(Value::as_f64) {
            node.frame.width = SizeSpec::px(w as f32);
        }
        if let Some(h) = args.get("height").and_then(Value::as_f64) {
            node.frame.height = SizeSpec::px(h as f32);
        }
        if let Some(rot) = args.get("rotation").and_then(Value::as_f64) {
            node.transform.rotation = rot as f32;
        }
        if let Some(op) = args.get("opacity").and_then(Value::as_f64) {
            node.style.opacity = (op as f32).clamp(0.0, 1.0);
        }
        if let Some(fill_hex) = args.get("fill").and_then(Value::as_str) {
            node.style.fills = vec![Bindable::Static(Paint::solid(fill_hex))];
        }
        if let Some(text) = args.get("text").and_then(Value::as_str) {
            if let Content::Text(doc) = &mut node.content {
                doc.spans = vec![TextSpan::plain(text)];
            }
        }
        if let Some(start) = args.get("start").and_then(Value::as_f64) {
            node.timing.start = start;
        }
        if let Some(dur) = args.get("duration").and_then(Value::as_f64) {
            node.timing.duration = Some(dur);
        }
        if let Some(vis) = args.get("visible").and_then(Value::as_bool) {
            node.visible = vis;
        }
        if let Some(locked) = args.get("locked").and_then(Value::as_bool) {
            node.locked = locked;
        }

        Ok(json!({
            "ok": true,
            "node_id": node.id.to_string(),
            "name": node.name,
        }))
    }

    pub(crate) fn tool_remove_node(&mut self, args: &Value) -> Result<Value, String> {
        let id = self.resolve_target_id(args, "node_id", "node_name")?;
        if id == self.scene.root.id {
            return Err("Cannot remove root scene node".to_string());
        }
        let removed = remove_node_by_id(&mut self.scene.root, id)
            .ok_or_else(|| format!("Node '{id}' not found"))?;
        Ok(json!({
            "ok": true,
            "deleted_id": removed.id.to_string(),
            "name": removed.name,
        }))
    }

    pub(crate) fn tool_set_keyframes(&mut self, args: &Value) -> Result<Value, String> {
        let id = self.resolve_target_id(args, "node_id", "node_name")?;
        let property = args
            .get("property")
            .and_then(Value::as_str)
            .ok_or_else(|| "Missing 'property'".to_string())?
            .to_string();
        let raw_kfs = args
            .get("keyframes")
            .and_then(Value::as_array)
            .ok_or_else(|| "Missing 'keyframes' array".to_string())?;

        let mut kfs = Vec::with_capacity(raw_kfs.len());
        for kf in raw_kfs {
            let time = kf
                .get("time")
                .and_then(Value::as_f64)
                .ok_or_else(|| "Keyframe missing 'time'".to_string())?;
            let raw_val = kf
                .get("value")
                .ok_or_else(|| "Keyframe missing 'value'".to_string())?;
            let anim_val = if let Some(n) = raw_val.as_f64() {
                AnimValue::Float(n as f32)
            } else if let Some(s) = raw_val.as_str() {
                let hex = s.trim();
                if hex.starts_with('#') {
                    AnimValue::Color(rona_core::Color::hex(hex))
                } else {
                    return Err(format!("Unsupported string keyframe value '{s}' (expected #hex color)"));
                }
            } else {
                return Err("Keyframe 'value' must be a number or #hex color string".to_string());
            };
            let easing = kf
                .get("easing")
                .cloned()
                .and_then(|v| {
                    v.as_str()
                        .and_then(rona_base::presets::easing::resolve)
                        .or_else(|| serde_json::from_value::<EasingKind>(v).ok())
                })
                .unwrap_or_else(rona_base::presets::easing::ease_in_out);
            kfs.push(TrackKeyframe::new(time, anim_val).with_easing(easing));
        }

        let node = find_node_by_id_mut(&mut self.scene.root, id)
            .ok_or_else(|| format!("Node '{id}' not found"))?;
        let count = kfs.len();
        node.anim
            .tracks
            .insert(property.clone(), Track::from_keyframes(kfs));

        Ok(json!({
            "ok": true,
            "node_id": id.to_string(),
            "property": property,
            "keyframe_count": count,
        }))
    }

    pub(crate) fn tool_set_mask(&mut self, args: &Value) -> Result<Value, String> {
        let id = self.resolve_target_id(args, "node_id", "node_name")?;
        let clear = args.get("clear").and_then(Value::as_bool).unwrap_or(false);
        let node = find_node_by_id_mut(&mut self.scene.root, id)
            .ok_or_else(|| format!("Node '{id}' not found"))?;

        if clear {
            node.style.masks.clear();
            return Ok(json!({ "ok": true, "node_id": id.to_string(), "cleared": true }));
        }

        let mask_node_id = args
            .get("mask_node_id")
            .and_then(Value::as_str)
            .map(parse_uuid)
            .transpose()?;
        let inverted = args
            .get("inverted")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let kind_str = args
            .get("kind")
            .and_then(Value::as_str)
            .unwrap_or("alpha")
            .to_ascii_lowercase();
        let kind = match (kind_str.as_str(), inverted) {
            ("luma" | "luminance", false) => MaskKind::Luminance,
            ("luma" | "luminance", true) => MaskKind::InvertedLuminance,
            (_, true) => MaskKind::InvertedAlpha,
            (_, false) => MaskKind::Alpha,
        };
        let feather = args
            .get("feather")
            .and_then(Value::as_f64)
            .unwrap_or(0.0) as f32;

        node.style.masks.push(MaskSpec {
            mask_node_id,
            kind,
            mode: MaskCombineMode::Add,
            feather,
            keep_mask_visible: false,
        });

        Ok(json!({
            "ok": true,
            "node_id": id.to_string(),
            "masks_count": node.style.masks.len(),
        }))
    }

    pub(crate) fn tool_add_caption_track(&mut self, args: &Value) -> Result<Value, String> {
        let track_name = args
            .get("track_name")
            .and_then(Value::as_str)
            .unwrap_or("Captions");
        let words = args
            .get("words")
            .and_then(Value::as_array)
            .ok_or_else(|| "Missing 'words' array".to_string())?;
        let raw_wpc = args
            .get("words_per_caption")
            .and_then(Value::as_u64)
            .unwrap_or(4);
        if !(1..=64).contains(&raw_wpc) {
            return Err(format!(
                "'words_per_caption' ({raw_wpc}) harus berada dalam rentang 1..=64"
            ));
        }
        let words_per_caption = raw_wpc as usize;
        let font_size = args
            .get("font_size")
            .and_then(Value::as_f64)
            .unwrap_or(54.0);
        if !font_size.is_finite() || !(4.0..=1024.0).contains(&font_size) {
            return Err("'font_size' harus berada dalam rentang 4..=1024".to_string());
        }
        let font_size = font_size as f32;
        let highlight_hex = args
            .get("highlight_color")
            .and_then(Value::as_str)
            .unwrap_or("#FFE047");

        let mut track = Node::new(track_name, Content::Empty);
        track.role = Some("track:captions".to_string());
        let scene_w = self.scene.width as f32;
        let scene_h = self.scene.height as f32;

        let mut clip_ids = Vec::new();
        for (idx, chunk) in words.chunks(words_per_caption).enumerate() {
            let mut spans = Vec::new();
            let mut chunk_start = f64::MAX;
            let mut chunk_end = 0.0_f64;

            for (wi, w) in chunk.iter().enumerate() {
                let text = w.get("word").and_then(Value::as_str).unwrap_or_default();
                let s = w.get("start_sec").and_then(Value::as_f64).unwrap_or(0.0);
                let e = w.get("end_sec").and_then(Value::as_f64).unwrap_or(s + 0.3);
                chunk_start = chunk_start.min(s);
                chunk_end = chunk_end.max(e);
                let display = if wi + 1 < chunk.len() {
                    format!("{text} ")
                } else {
                    text.to_string()
                };
                let mut span = TextSpan::plain(display);
                span.timing = Some(SpanTiming {
                    start_sec: s,
                    end_sec: e,
                });
                span.active_style = Some(SpanActiveStyle {
                    fill: Some(Paint::solid(highlight_hex)),
                    ..Default::default()
                });
                spans.push(span);
            }

            if chunk_start == f64::MAX {
                continue;
            }
            let duration = (chunk_end - chunk_start).max(0.1);
            // Relatifkan timing span ke local_t klip
            for sp in &mut spans {
                if let Some(ref mut t) = sp.timing {
                    t.start_sec = (t.start_sec - chunk_start).max(0.0);
                    t.end_sec = (t.end_sec - chunk_start).max(t.start_sec);
                }
            }

            let mut doc = TextDoc::from_spans(spans);
            doc.font_size = font_size;
            doc.font_weight = 700;

            let mut clip = Node::new(format!("Caption {}", idx + 1), Content::Text(doc));
            clip.frame = Frame::sized(scene_w * 0.85, font_size * 2.2);
            clip.frame.x = Length::Px(scene_w * 0.075);
            clip.frame.y = Length::Px(scene_h * 0.78);
            clip.style.fills.push(Bindable::Static(Paint::solid("#FFFFFF")));
            clip.timing.start = chunk_start;
            clip.timing.duration = Some(duration);
            clip_ids.push(clip.id.to_string());
            track.children.push(clip);
        }

        let track_id = track.id;
        self.scene.root.children.push(track);

        Ok(json!({
            "ok": true,
            "track_id": track_id.to_string(),
            "caption_count": clip_ids.len(),
            "clip_ids": clip_ids,
        }))
    }

    pub(crate) fn tool_create_text_or_template(&mut self, args: &Value) -> Result<Value, String> {
        let name = args
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or("Text Layer");
        let text = args
            .get("text")
            .and_then(Value::as_str)
            .ok_or_else(|| "Missing 'text'".to_string())?;
        let font_family = args
            .get("font_family")
            .and_then(Value::as_str)
            .unwrap_or("sans-serif");
        let font_size = args
            .get("font_size")
            .and_then(Value::as_f64)
            .unwrap_or(64.0) as f32;
        let fill_hex = args
            .get("fill")
            .and_then(Value::as_str)
            .unwrap_or("#FFFFFF");

        let mut doc = TextDoc::plain(text);
        doc.font_family = font_family.to_string();
        doc.font_size = font_size;

        let placeholders = extract_template_placeholders(&doc);
        for key in &placeholders {
            if !self.scene.inputs.iter().any(|d| d.key == *key) {
                self.scene.inputs.push(InputDef { key: key.clone(), label: key.clone(), kind: InputKind::Text, default_value: Value::String(String::new()), group: None, description: None });
            }
        }

        let mut node = Node::new(name, Content::Text(doc));
        let x = args.get("x").and_then(Value::as_f64).unwrap_or(0.0) as f32;
        let y = args.get("y").and_then(Value::as_f64).unwrap_or(0.0) as f32;
        let w = args
            .get("width")
            .and_then(Value::as_f64)
            .unwrap_or((self.scene.width as f64) * 0.8) as f32;
        let h = args
            .get("height")
            .and_then(Value::as_f64)
            .unwrap_or((font_size as f64) * 2.0) as f32;
        node.frame = Frame::sized(w, h);
        node.frame.x = Length::Px(x);
        node.frame.y = Length::Px(y);
        node.style.fills.push(Bindable::Static(Paint::solid(fill_hex)));

        let node_id = node.id;
        self.scene.root.children.push(node);

        let mut resp = json!({
            "ok": true,
            "node_id": node_id.to_string(),
            "name": name,
            "placeholders": placeholders,
        });

        if args
            .get("export_package")
            .and_then(Value::as_bool)
            .unwrap_or(false)
        {
            let pkg = Package::from_scene(self.scene.clone());
            let bytes = save_package_bytes(&pkg)
                .map_err(|e| format!("Failed to serialize .rona package: {e}"))?;
            resp["package_base64"] = Value::String(encode_base64(&bytes));
            resp["package_bytes"] = json!(bytes.len());
        }

        Ok(resp)
    }

    pub(crate) fn tool_render_preview_frame(&self, args: &Value) -> Result<Value, String> {
        let time = args
            .get("time")
            .and_then(Value::as_f64)
            .unwrap_or(0.0)
            .max(0.0);
        let doc_w = self.scene.width.max(1);
        let doc_h = self.scene.height.max(1);
        let out_w = match args.get("width") {
            Some(v) => {
                let w = v
                    .as_u64()
                    .ok_or_else(|| "'width' preview harus berupa bilangan bulat positif (1..=8192)".to_string())?;
                if !(1..=8192).contains(&w) {
                    return Err(format!("'width' preview ({w}) melebihi batas 1..=8192"));
                }
                w as u32
            }
            None => doc_w.min(8192),
        };
        let out_h = match args.get("height") {
            Some(v) => {
                let h = v
                    .as_u64()
                    .ok_or_else(|| "'height' preview harus berupa bilangan bulat positif (1..=8192)".to_string())?;
                if !(1..=8192).contains(&h) {
                    return Err(format!("'height' preview ({h}) melebihi batas 1..=8192"));
                }
                h as u32
            }
            None => doc_h.min(8192),
        };
        let bg_hex = args.get("bg_hex").and_then(Value::as_str);

        let mut eval_ctx = EvalContext::new().with_inputs(self.inputs.clone());
        if let Some(ref rt) = self.script_runtime {
            eval_ctx = eval_ctx.with_script_runtime(rt.as_ref());
        }
        let plan = evaluate_scene(&self.scene, time, &eval_ctx);

        let cfg = RenderConfig::scaled(doc_w, doc_h, out_w, out_h)
            .with_background_opt(bg_hex.map(ToOwned::to_owned));
        let mut ctx = RenderContext::new_headless(cfg)
            .map_err(|e| format!("Failed to initialize headless RenderContext: {e}"))?;
        let store = AssetStore::empty().with_allowed_roots(&self.input_roots);
        let rgba = ctx
            .render_to_rgba(&plan, None, &store)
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
