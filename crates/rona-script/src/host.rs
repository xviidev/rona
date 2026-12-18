//! Host API (`rona.*`) untuk ECMAScript di Rona Schema v1.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use boa_engine::object::{FunctionObjectBuilder, ObjectInitializer};
use boa_engine::property::Attribute;
use boa_engine::{
    js_string, Context, Finalize, JsArgs, JsData, JsError, JsNativeError, JsObject, JsResult,
    JsValue, NativeFunction, Trace,
};
use rona_core::ops::{apply_flat_patch, insert_node, remove_node};
use rona_core::{
    Bindable, Content, EffectSpec, FillRule, InputDef, InputKind, MediaFit, Node, ParamValue, Scene,
    ScriptAssetInfo, ScriptEvalContext, ShapeGeometry, TextDoc, TransitionSpec, Vec2,
};
use serde_json::{json, Map, Value};
use uuid::Uuid;

use crate::helpers::{js_to_json, json_to_js};

pub(crate) struct BridgeState {
    pub(crate) scene: Scene,
    pub(crate) eval_ctx: ScriptEvalContext,
    pub(crate) mutations_enabled: bool,
    pub(crate) overrides: HashMap<String, Value>,
    pub(crate) logs: Vec<String>,
    pub(crate) mutations_applied: usize,
}

#[derive(Clone, Trace, Finalize, JsData)]
pub(crate) struct BridgeHolder {
    #[unsafe_ignore_trace]
    pub(crate) inner: Rc<RefCell<BridgeState>>,
}

pub(crate) fn with_bridge<R>(
    ctx: &Context,
    f: impl FnOnce(&BridgeState) -> JsResult<R>,
) -> JsResult<R> {
    let holder = ctx
        .get_data::<BridgeHolder>()
        .ok_or_else(|| JsNativeError::error().with_message("BridgeState tidak tersedia"))?
        .inner
        .clone();
    let borrowed = holder.borrow();
    f(&borrowed)
}

pub(crate) fn with_bridge_mut<R>(
    ctx: &Context,
    f: impl FnOnce(&mut BridgeState) -> JsResult<R>,
) -> JsResult<R> {
    let holder = ctx
        .get_data::<BridgeHolder>()
        .ok_or_else(|| JsNativeError::error().with_message("BridgeState tidak tersedia"))?
        .inner
        .clone();
    let mut borrowed = holder.borrow_mut();
    f(&mut borrowed)
}

fn err_msg(msg: impl Into<String>) -> JsError {
    JsNativeError::error().with_message(msg.into()).into()
}

fn find_node_by_key<'a>(node: &'a Node, key: &str) -> Option<&'a Node> {
    if let Ok(uid) = Uuid::parse_str(key) {
        return node.find(uid);
    }
    if node.name == key || node.role.as_deref() == Some(key) {
        return Some(node);
    }
    for ch in &node.children {
        if let Some(found) = find_node_by_key(ch, key) {
            return Some(found);
        }
    }
    None
}

fn find_node_by_key_mut<'a>(node: &'a mut Node, key: &str) -> Option<&'a mut Node> {
    if let Ok(uid) = Uuid::parse_str(key) {
        return node.find_mut(uid);
    }
    if node.name == key || node.role.as_deref() == Some(key) {
        return Some(node);
    }
    for ch in &mut node.children {
        if let Some(found) = find_node_by_key_mut(ch, key) {
            return Some(found);
        }
    }
    None
}

fn json_to_param_value(v: &Value) -> ParamValue {
    match v {
        Value::Bool(b) => ParamValue::Bool(*b),
        Value::Number(n) => {
            if let Some(i) = n.as_i64() {
                if n.as_f64().is_some_and(|f| f.fract() == 0.0) {
                    return ParamValue::Float(i as f32);
                }
            }
            ParamValue::Float(n.as_f64().unwrap_or(0.0) as f32)
        }
        Value::String(s) => ParamValue::String(s.clone()),
        Value::Array(arr) if arr.len() == 2 => ParamValue::Vec2(Vec2::new(
            arr[0].as_f64().unwrap_or(0.0) as f32,
            arr[1].as_f64().unwrap_or(0.0) as f32,
        )),
        _ => ParamValue::Float(0.0),
    }
}

fn create_node_v1(shortcut_kind: Option<&str>, props: &Map<String, Value>) -> Node {
    let kind = shortcut_kind
        .or_else(|| props.get("kind").and_then(Value::as_str))
        .unwrap_or("empty");
    let name = props
        .get("name")
        .and_then(Value::as_str)
        .unwrap_or(kind);

    let content = match kind {
        "rect" | "shape" => Content::Shape(ShapeGeometry::Rect),
        "ellipse" | "circle" => Content::Shape(ShapeGeometry::Ellipse),
        "polygon" => Content::Shape(ShapeGeometry::Polygon {
            sides: props.get("sides").and_then(Value::as_u64).unwrap_or(6) as u32,
            inner_radius: props
                .get("inner_radius")
                .or_else(|| props.get("inner_radius_ratio"))
                .and_then(Value::as_f64)
                .map(|v| v as f32),
            corner_rounding: props
                .get("corner_rounding")
                .and_then(Value::as_f64)
                .unwrap_or(0.0) as f32,
        }),
        "line" => Content::Shape(ShapeGeometry::Line {
            from: Vec2::ZERO,
            to: Vec2::new(100.0, 0.0),
        }),
        "path" => Content::Shape(ShapeGeometry::Path {
            d: Bindable::Static(
                props
                    .get("d")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string(),
            ),
            trim_start: 0.0,
            trim_end: 1.0,
            trim_offset: 0.0,
            fill_rule: FillRule::NonZero,
        }),
        "text" => {
            let text_str = props
                .get("text")
                .and_then(Value::as_str)
                .unwrap_or_default();
            let mut doc = TextDoc::plain(text_str);
            if let Some(sz) = props.get("font_size").and_then(Value::as_f64) {
                doc.font_size = sz as f32;
            }
            if let Some(fam) = props.get("font_family").and_then(Value::as_str) {
                doc.font_family = fam.to_string();
            }
            Content::Text(doc)
        }
        "image" => Content::Image {
            asset_id: None,
            src: Bindable::Static(
                props
                    .get("src")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string(),
            ),
            fit: MediaFit::Contain,
            focal: Vec2::HALF,
        },
        "video" => Content::Video {
            asset_id: None,
            src: Bindable::Static(
                props
                    .get("src")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string(),
            ),
            fit: MediaFit::Contain,
            in_point: props.get("in_point").and_then(Value::as_f64).unwrap_or(0.0),
            speed: props.get("speed").and_then(Value::as_f64).unwrap_or(1.0),
            loop_media: props
                .get("loop_media")
                .and_then(Value::as_bool)
                .unwrap_or(false),
            reversed: props
                .get("reversed")
                .and_then(Value::as_bool)
                .unwrap_or(false),
            freeze_frame: None,
        },
        "audio" => Content::Audio {
            asset_id: None,
            src: Bindable::Static(
                props
                    .get("src")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string(),
            ),
            in_point: props.get("in_point").and_then(Value::as_f64).unwrap_or(0.0),
            speed: props.get("speed").and_then(Value::as_f64).unwrap_or(1.0),
            loop_media: props
                .get("loop_media")
                .and_then(Value::as_bool)
                .unwrap_or(false),
        },
        "effect" => {
            let id = props
                .get("effect_id")
                .or_else(|| props.get("id"))
                .and_then(Value::as_str)
                .unwrap_or("base:blur");
            let mut spec = EffectSpec::new(id);
            if let Some(params) = props.get("params").and_then(Value::as_object) {
                for (k, v) in params {
                    spec = spec.with_param(k.clone(), json_to_param_value(v));
                }
            }
            Content::Effect(spec)
        }
        "transition" => {
            let id = props
                .get("transition_id")
                .or_else(|| props.get("id"))
                .and_then(Value::as_str)
                .unwrap_or("base:crossfade");
            let mut spec = TransitionSpec::new(id);
            if let Some(params) = props.get("params").and_then(Value::as_object) {
                for (k, v) in params {
                    spec.params
                        .insert(k.clone(), Bindable::Static(json_to_param_value(v)));
                }
            }
            Content::Transition(spec)
        }
        _ => Content::Empty,
    };

    let mut node = Node::new(name, content);
    apply_flat_patch(&mut node, props);
    node
}

fn node_to_js_handle(node: &Node, ctx: &mut Context) -> JsResult<JsValue> {
    let id_str = node.id.to_string();
    let node_json = serde_json::to_value(node).map_err(|e| err_msg(e.to_string()))?;
    let val = json_to_js(&node_json, ctx)?;
    if let Some(obj) = val.as_object() {
        obj.set(
            js_string!("__rona_node_id"),
            JsValue::from(js_string!(id_str)),
            false,
            ctx,
        )?;
        obj.set(
            js_string!("set"),
            FunctionObjectBuilder::new(ctx.realm(), NativeFunction::from_fn_ptr(node_handle_set))
                .name(js_string!("set"))
                .length(1)
                .build(),
            false,
            ctx,
        )?;
        obj.set(
            js_string!("add"),
            FunctionObjectBuilder::new(ctx.realm(), NativeFunction::from_fn_ptr(node_handle_add))
                .name(js_string!("add"))
                .length(2)
                .build(),
            false,
            ctx,
        )?;
        obj.set(
            js_string!("remove"),
            FunctionObjectBuilder::new(
                ctx.realm(),
                NativeFunction::from_fn_ptr(node_handle_remove),
            )
            .name(js_string!("remove"))
            .length(0)
            .build(),
            false,
            ctx,
        )?;
    }
    Ok(val)
}

fn collect_nodes_rec<'a>(node: &'a Node, role_filter: Option<&str>, out: &mut Vec<&'a Node>) {
    let matches = role_filter.is_none_or(|f| {
        node.role.as_deref() == Some(f)
            || match &node.content {
                Content::Empty => f == "empty" || f == "group",
                Content::Text(_) => f == "text",
                Content::Image { .. } => f == "image",
                Content::Video { .. } => f == "video",
                Content::Audio { .. } => f == "audio",
                Content::Effect(_) => f == "effect",
                Content::Transition(_) => f == "transition",
                Content::Shape(s) => match s {
                    ShapeGeometry::Rect => f == "rect" || f == "shape",
                    ShapeGeometry::Ellipse => f == "ellipse" || f == "circle" || f == "shape",
                    ShapeGeometry::Polygon { .. } => f == "polygon" || f == "shape",
                    ShapeGeometry::Line { .. } => f == "line" || f == "shape",
                    ShapeGeometry::Path { .. } => f == "path" || f == "shape",
                },
            }
    });
    if matches {
        out.push(node);
    }
    for ch in &node.children {
        collect_nodes_rec(ch, role_filter, out);
    }
}

fn node_handle_id(this: &JsValue, ctx: &mut Context) -> JsResult<String> {
    let obj = this
        .as_object()
        .ok_or_else(|| err_msg("Method node dipanggil di luar Node Handle"))?;
    let id_val = obj.get(js_string!("__rona_node_id"), ctx)?;
    if let Some(s) = id_val.as_string() {
        return Ok(s.to_std_string_escaped());
    }
    let fallback = obj.get(js_string!("id"), ctx)?;
    Ok(fallback.to_string(ctx)?.to_std_string_escaped())
}

fn node_handle_set(this: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let target_key = node_handle_id(this, ctx)?;
    let patch_val = js_to_json(args.get_or_undefined(0), ctx)?;
    let Some(patch_map) = patch_val.as_object().cloned() else {
        return Err(err_msg("rona.node(...).set({...}) membutuhkan objek patch"));
    };

    with_bridge_mut(ctx, |b| {
        if !b.mutations_enabled {
            return Ok(());
        }
        let Some(node) = find_node_by_key_mut(&mut b.scene.root, &target_key) else {
            return Ok(());
        };
        apply_flat_patch(node, &patch_map);
        if let Some(text) = patch_map.get("text").and_then(Value::as_str) {
            if let Content::Text(doc) = &mut node.content {
                *doc = TextDoc::plain(text);
            }
        }
        b.mutations_applied += 1;
        Ok(())
    })?;

    Ok(this.clone())
}

fn create_and_insert_node(
    parent_key: Option<&str>,
    args: &[JsValue],
    ctx: &mut Context,
) -> JsResult<JsValue> {
    let (shortcut_kind, props_json) = if args.get_or_undefined(0).is_string() {
        let kind = args
            .get_or_undefined(0)
            .to_string(ctx)?
            .to_std_string_escaped();
        let props = js_to_json(args.get_or_undefined(1), ctx)?;
        (Some(kind), props)
    } else {
        let props = js_to_json(args.get_or_undefined(0), ctx)?;
        (None, props)
    };
    let props_map = props_json.as_object().cloned().unwrap_or_default();

    let enabled = with_bridge(ctx, |b| Ok(b.mutations_enabled))?;
    if !enabled {
        return Ok(JsValue::null());
    }

    let created_snapshot: Option<Node> = with_bridge_mut(ctx, |b| {
        let node = create_node_v1(shortcut_kind.as_deref(), &props_map);
        let inserted_id = node.id;
        let parent_id = parent_key
            .and_then(|k| find_node_by_key(&b.scene.root, k))
            .map(|n| n.id);
        insert_node(&mut b.scene, parent_id, None, node);
        b.mutations_applied += 1;
        Ok(b.scene.find_node(inserted_id).cloned())
    })?;

    match created_snapshot {
        Some(n) => node_to_js_handle(&n, ctx),
        None => Ok(JsValue::null()),
    }
}

fn node_handle_add(this: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let parent_id = node_handle_id(this, ctx)?;
    create_and_insert_node(Some(&parent_id), args, ctx)
}

fn node_handle_remove(this: &JsValue, _args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let target_key = node_handle_id(this, ctx)?;
    let removed = with_bridge_mut(ctx, |b| {
        if !b.mutations_enabled {
            return Ok(false);
        }
        let target_id = find_node_by_key(&b.scene.root, &target_key).map(|n| n.id);
        let ok = target_id.is_some_and(|id| remove_node(&mut b.scene, id).is_some());
        if ok {
            b.mutations_applied += 1;
        }
        Ok(ok)
    })?;
    Ok(JsValue::from(removed))
}

fn fn_rona_node_get(_: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let key = args
        .get_or_undefined(0)
        .to_string(ctx)?
        .to_std_string_escaped();
    let cloned = with_bridge(ctx, |b| Ok(find_node_by_key(&b.scene.root, &key).cloned()))?;
    match cloned {
        Some(node) => node_to_js_handle(&node, ctx),
        None => Ok(JsValue::null()),
    }
}

fn fn_rona_node_add(_: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    create_and_insert_node(None, args, ctx)
}

fn fn_rona_node_list(_: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let filter = if args.get_or_undefined(0).is_undefined() || args.get_or_undefined(0).is_null() {
        None
    } else {
        Some(
            args.get_or_undefined(0)
                .to_string(ctx)?
                .to_std_string_escaped(),
        )
    };
    let nodes: Vec<Node> = with_bridge(ctx, |b| {
        let mut refs = Vec::new();
        collect_nodes_rec(&b.scene.root, filter.as_deref(), &mut refs);
        Ok(refs.into_iter().cloned().collect())
    })?;
    let arr = boa_engine::object::builtins::JsArray::new(ctx);
    for n in &nodes {
        let handle = node_to_js_handle(n, ctx)?;
        arr.push(handle, ctx)?;
    }
    Ok(arr.into())
}

fn number_kind_from_map(m: &Map<String, Value>) -> InputKind {
    InputKind::Number {
        min: m.get("min").and_then(Value::as_f64).unwrap_or(0.0),
        max: m.get("max").and_then(Value::as_f64).unwrap_or(10000.0),
        step: m.get("step").and_then(Value::as_f64).unwrap_or(1.0),
    }
}

fn infer_input_kind(spec: Option<&Map<String, Value>>, default_val: &Value) -> InputKind {
    if let Some(m) = spec {
        if let Some(ty) = m.get("type").and_then(Value::as_str) {
            return match ty {
                "rich_text" => InputKind::RichText {
                    features: rona_core::RichTextFeatures::default(),
                },
                "number" => number_kind_from_map(m),
                "boolean" => InputKind::Boolean,
                "color" => InputKind::Color,
                "select" => {
                    let opts = m
                        .get("options")
                        .and_then(Value::as_array)
                        .map(|a| {
                            a.iter()
                                .filter_map(|v| v.as_str().map(str::to_string))
                                .collect()
                        })
                        .unwrap_or_default();
                    InputKind::Select { options: opts }
                }
                "duration" => InputKind::Duration,
                "asset" => InputKind::Asset { kinds: Vec::new() },
                "font" => InputKind::Font,
                "vec2" => InputKind::Vec2,
                "list" => InputKind::List {
                    item_fields: Vec::new(),
                },
                _ => InputKind::Text,
            };
        }
        if m.contains_key("min") || m.contains_key("max") || m.contains_key("step") {
            return number_kind_from_map(m);
        }
    }
    match default_val {
        Value::Bool(_) => InputKind::Boolean,
        Value::Number(_) => InputKind::Number {
            min: 0.0,
            max: 10000.0,
            step: 1.0,
        },
        Value::String(s) if s.starts_with('#') && matches!(s.len(), 4 | 5 | 7 | 9) => {
            InputKind::Color
        }
        Value::Array(_) => InputKind::List {
            item_fields: Vec::new(),
        },
        _ => InputKind::Text,
    }
}

fn input_kind_tag(kind: &InputKind) -> &'static str {
    match kind {
        InputKind::Text => "text",
        InputKind::RichText { .. } => "rich_text",
        InputKind::Number { .. } => "number",
        InputKind::Boolean => "boolean",
        InputKind::Color => "color",
        InputKind::Select { .. } => "select",
        InputKind::Duration => "duration",
        InputKind::Asset { .. } => "asset",
        InputKind::Font => "font",
        InputKind::Vec2 => "vec2",
        InputKind::List { .. } => "list",
    }
}

fn input_handle_set(this: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let key = this
        .as_object()
        .ok_or_else(|| err_msg("Invalid input handle"))?
        .get(js_string!("__rona_input_key"), ctx)?
        .to_string(ctx)?
        .to_std_string_escaped();
    let patch_val = js_to_json(args.get_or_undefined(0), ctx)?;
    let Some(m) = patch_val.as_object() else {
        return Err(err_msg("rona.input(...).set({...}) membutuhkan objek"));
    };

    with_bridge_mut(ctx, |b| {
        if !b.mutations_enabled {
            return Ok(());
        }
        if let Some(def) = b.scene.inputs.iter_mut().find(|d| d.key == key) {
            if let Some(lbl) = m.get("label").and_then(Value::as_str) {
                def.label = lbl.to_string();
            }
            if let Some(dval) = m.get("default") {
                def.default_value = dval.clone();
            }
            if let Some(grp) = m.get("group").and_then(Value::as_str) {
                def.group = Some(grp.to_string());
            }
            if let Some(desc) = m.get("description").and_then(Value::as_str) {
                def.description = Some(desc.to_string());
            }
            if m.contains_key("type") || m.contains_key("min") || m.contains_key("max") {
                def.kind = infer_input_kind(Some(m), &def.default_value);
            }
            b.mutations_applied += 1;
        }
        if let Some(val) = m.get("value") {
            b.eval_ctx.inputs.insert(key.clone(), val.clone());
            b.overrides.insert(key, val.clone());
        }
        Ok(())
    })?;
    Ok(this.clone())
}

fn input_handle_remove(this: &JsValue, _args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let key = this
        .as_object()
        .ok_or_else(|| err_msg("Invalid input handle"))?
        .get(js_string!("__rona_input_key"), ctx)?
        .to_string(ctx)?
        .to_std_string_escaped();

    let removed = with_bridge_mut(ctx, |b| {
        if !b.mutations_enabled {
            return Ok(false);
        }
        let before = b.scene.inputs.len();
        b.scene.inputs.retain(|i| i.key != key);
        b.eval_ctx.inputs.remove(&key);
        b.overrides.remove(&key);
        let changed = b.scene.inputs.len() != before;
        if changed {
            b.mutations_applied += 1;
        }
        Ok(changed)
    })?;
    Ok(JsValue::from(removed))
}

fn fn_rona_input_get(_: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let key = args
        .get_or_undefined(0)
        .to_string(ctx)?
        .to_std_string_escaped();
    let info = with_bridge(ctx, |b| {
        let def = b.scene.inputs.iter().find(|d| d.key == key);
        let active_val = b
            .eval_ctx
            .inputs
            .get(&key)
            .cloned()
            .or_else(|| def.map(|d| d.default_value.clone()))
            .unwrap_or(Value::Null);
        let default_val = def.map(|d| d.default_value.clone()).unwrap_or(Value::Null);
        let label = def.map(|d| d.label.clone()).unwrap_or_else(|| key.clone());
        let ty = def.map(|d| input_kind_tag(&d.kind)).unwrap_or("text");
        Ok(json!({
            "key": key,
            "value": active_val,
            "default": default_val,
            "label": label,
            "type": ty,
        }))
    })?;

    let val = json_to_js(&info, ctx)?;
    if let Some(obj) = val.as_object() {
        obj.set(
            js_string!("__rona_input_key"),
            JsValue::from(js_string!(key)),
            false,
            ctx,
        )?;
        obj.set(
            js_string!("set"),
            FunctionObjectBuilder::new(
                ctx.realm(),
                NativeFunction::from_fn_ptr(input_handle_set),
            )
            .name(js_string!("set"))
            .length(1)
            .build(),
            false,
            ctx,
        )?;
        obj.set(
            js_string!("remove"),
            FunctionObjectBuilder::new(
                ctx.realm(),
                NativeFunction::from_fn_ptr(input_handle_remove),
            )
            .name(js_string!("remove"))
            .length(0)
            .build(),
            false,
            ctx,
        )?;
    }
    Ok(val)
}

fn fn_rona_input_add(_: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let key = args
        .get_or_undefined(0)
        .to_string(ctx)?
        .to_std_string_escaped();
    let spec_val = js_to_json(args.get_or_undefined(1), ctx)?;

    let (default_val, label, kind, group, description) = if let Some(m) = spec_val.as_object() {
        let def = m.get("default").cloned().unwrap_or(Value::Null);
        let label = m
            .get("label")
            .and_then(Value::as_str)
            .unwrap_or(&key)
            .to_string();
        let kind = infer_input_kind(Some(m), &def);
        let group = m.get("group").and_then(Value::as_str).map(str::to_string);
        let desc = m
            .get("description")
            .and_then(Value::as_str)
            .map(str::to_string);
        (def, label, kind, group, desc)
    } else {
        let kind = infer_input_kind(None, &spec_val);
        (spec_val, key.clone(), kind, None, None)
    };

    with_bridge_mut(ctx, |b| {
        if !b.mutations_enabled {
            return Ok(());
        }
        let def = InputDef {
            key: key.clone(),
            label,
            kind,
            default_value: default_val.clone(),
            group,
            description,
        };
        if let Some(existing) = b.scene.inputs.iter_mut().find(|d| d.key == key) {
            *existing = def;
        } else {
            b.scene.inputs.push(def);
        }
        if !b.eval_ctx.inputs.contains_key(&key) {
            b.eval_ctx.inputs.insert(key.clone(), default_val.clone());
        }
        if !b.overrides.contains_key(&key) {
            let eff = b
                .eval_ctx
                .inputs
                .get(&key)
                .cloned()
                .unwrap_or(default_val);
            b.overrides.insert(key.clone(), eff);
        }
        Ok(())
    })?;

    fn_rona_input_get(&JsValue::undefined(), &[JsValue::from(js_string!(key))], ctx)
}

fn fn_rona_input_list(_: &JsValue, _args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let map = with_bridge(ctx, |b| {
        let mut out = Map::new();
        for def in &b.scene.inputs {
            let v = b
                .eval_ctx
                .inputs
                .get(&def.key)
                .cloned()
                .unwrap_or_else(|| def.default_value.clone());
            out.insert(def.key.clone(), v);
        }
        for (k, v) in &b.eval_ctx.inputs {
            out.entry(k.clone()).or_insert_with(|| v.clone());
        }
        Ok(Value::Object(out))
    })?;
    json_to_js(&map, ctx)
}

fn fn_rona_scene_set(this: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let val = js_to_json(args.get_or_undefined(0), ctx)?;
    let Some(patch) = val.as_object().cloned() else {
        return Err(err_msg("rona.scene.set({...}) membutuhkan objek"));
    };
    with_bridge_mut(ctx, |b| {
        if !b.mutations_enabled {
            return Ok(());
        }
        if let Some(w) = patch.get("width").and_then(Value::as_u64) {
            b.scene.width = (w as u32).max(1);
        }
        if let Some(h) = patch.get("height").and_then(Value::as_u64) {
            b.scene.height = (h as u32).max(1);
        }
        if let Some(fps) = patch.get("fps").and_then(Value::as_u64) {
            b.scene.fps = (fps as u32).max(1);
        }
        if let Some(dur) = patch.get("duration").and_then(Value::as_f64) {
            b.scene.root.timing.duration = Some(dur.max(0.0));
        }
        if let Some(name) = patch
            .get("name")
            .or_else(|| patch.get("title"))
            .and_then(Value::as_str)
        {
            b.scene.root.name = name.to_string();
        }
        b.mutations_applied += 1;
        Ok(())
    })?;
    if let Some(obj) = this.as_object() {
        for (k, v) in &patch {
            if let Ok(jv) = json_to_js(v, ctx) {
                let _ = obj.set(js_string!(k.as_str()), jv, false, ctx);
            }
        }
    }
    Ok(JsValue::undefined())
}

fn asset_matches(a: &ScriptAssetInfo, key: &str) -> bool {
    a.id == key || a.name == key || a.rel_path == key
}

fn asset_to_json(a: &ScriptAssetInfo) -> Value {
    json!({
        "id": a.id,
        "name": a.name,
        "kind": a.kind,
        "rel_path": a.rel_path,
        "width": a.width,
        "height": a.height,
        "duration": a.duration_seconds,
        "duration_seconds": a.duration_seconds,
        "tags": a.tags,
    })
}

fn fn_rona_asset_get(_: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let key = args
        .get_or_undefined(0)
        .to_string(ctx)?
        .to_std_string_escaped();
    let hit = with_bridge(ctx, |b| {
        Ok(b.eval_ctx
            .assets
            .iter()
            .find(|a| asset_matches(a, &key))
            .map(asset_to_json))
    })?;
    match hit {
        Some(v) => json_to_js(&v, ctx),
        None => Ok(JsValue::null()),
    }
}

fn fn_rona_asset_list(_: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let kind_filter =
        if args.get_or_undefined(0).is_undefined() || args.get_or_undefined(0).is_null() {
            None
        } else {
            Some(
                args.get_or_undefined(0)
                    .to_string(ctx)?
                    .to_std_string_escaped(),
            )
        };
    let list: Vec<Value> = with_bridge(ctx, |b| {
        Ok(b.eval_ctx
            .assets
            .iter()
            .filter(|a| kind_filter.as_deref().is_none_or(|k| a.kind == k))
            .map(asset_to_json)
            .collect())
    })?;
    json_to_js(&Value::Array(list), ctx)
}

fn fn_rona_export(_: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let key = args
        .get_or_undefined(0)
        .to_string(ctx)?
        .to_std_string_escaped();
    let val = js_to_json(args.get_or_undefined(1), ctx)?;
    with_bridge_mut(ctx, |b| {
        b.overrides.insert(key, val);
        Ok(())
    })?;
    Ok(JsValue::undefined())
}

fn build_scene_obj(state: &BridgeState, ctx: &mut Context) -> JsResult<JsObject> {
    let doc_json = json!({
        "id": state.scene.root.id.to_string(),
        "name": state.scene.root.name,
        "width": state.scene.width,
        "height": state.scene.height,
        "fps": state.scene.fps,
        "duration": state.scene.effective_duration(),
    });
    let val = json_to_js(&doc_json, ctx)?;
    let obj = val
        .as_object()
        .cloned()
        .unwrap_or_else(|| ObjectInitializer::new(ctx).build());
    obj.set(
        js_string!("set"),
        FunctionObjectBuilder::new(ctx.realm(), NativeFunction::from_fn_ptr(fn_rona_scene_set))
            .name(js_string!("set"))
            .length(1)
            .build(),
        false,
        ctx,
    )?;
    Ok(obj)
}

pub(crate) fn register_rona_api(ctx: &mut Context, holder: &Rc<RefCell<BridgeState>>) -> JsResult<()> {
    let scene_obj = {
        let state = holder.borrow();
        build_scene_obj(&state, ctx)?
    };

    let node_fn = FunctionObjectBuilder::new(ctx.realm(), NativeFunction::from_fn_ptr(fn_rona_node_get))
        .name(js_string!("node"))
        .length(1)
        .build();
    node_fn.set(
        js_string!("add"),
        FunctionObjectBuilder::new(ctx.realm(), NativeFunction::from_fn_ptr(fn_rona_node_add))
            .name(js_string!("add"))
            .length(2)
            .build(),
        false,
        ctx,
    )?;
    node_fn.set(
        js_string!("list"),
        FunctionObjectBuilder::new(ctx.realm(), NativeFunction::from_fn_ptr(fn_rona_node_list))
            .name(js_string!("list"))
            .length(1)
            .build(),
        false,
        ctx,
    )?;

    let input_fn =
        FunctionObjectBuilder::new(ctx.realm(), NativeFunction::from_fn_ptr(fn_rona_input_get))
            .name(js_string!("input"))
            .length(1)
            .build();
    input_fn.set(
        js_string!("add"),
        FunctionObjectBuilder::new(ctx.realm(), NativeFunction::from_fn_ptr(fn_rona_input_add))
            .name(js_string!("add"))
            .length(2)
            .build(),
        false,
        ctx,
    )?;
    input_fn.set(
        js_string!("list"),
        FunctionObjectBuilder::new(ctx.realm(), NativeFunction::from_fn_ptr(fn_rona_input_list))
            .name(js_string!("list"))
            .length(0)
            .build(),
        false,
        ctx,
    )?;

    let asset_fn =
        FunctionObjectBuilder::new(ctx.realm(), NativeFunction::from_fn_ptr(fn_rona_asset_get))
            .name(js_string!("asset"))
            .length(1)
            .build();
    asset_fn.set(
        js_string!("list"),
        FunctionObjectBuilder::new(ctx.realm(), NativeFunction::from_fn_ptr(fn_rona_asset_list))
            .name(js_string!("list"))
            .length(1)
            .build(),
        false,
        ctx,
    )?;

    let rona_obj = ObjectInitializer::new(ctx)
        .property(js_string!("scene"), scene_obj.clone(), Attribute::all())
        .property(js_string!("doc"), scene_obj, Attribute::all())
        .property(js_string!("node"), node_fn, Attribute::all())
        .property(js_string!("input"), input_fn, Attribute::all())
        .property(js_string!("asset"), asset_fn, Attribute::all())
        .function(
            NativeFunction::from_fn_ptr(fn_rona_export),
            js_string!("export"),
            2,
        )
        .build();

    ctx.register_global_property(js_string!("rona"), rona_obj, Attribute::all())?;
    Ok(())
}
