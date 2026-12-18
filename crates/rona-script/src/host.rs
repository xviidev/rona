use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use boa_engine::object::{FunctionObjectBuilder, ObjectInitializer};
use boa_engine::property::Attribute;
use boa_engine::{
    js_string, Context, Finalize, JsArgs, JsData, JsError, JsNativeError, JsObject, JsResult,
    JsValue, NativeFunction, Trace,
};
use rona_core::ops::{
    apply_node_patch, create_node, find_node_by_key, find_node_by_key_mut, insert_node,
    remove_node_by_key,
};
use rona_core::package::SCRIPT_PACKAGE_MANIFEST_KEY;
use rona_core::{
    CanvasBackground, CanvasSpec, InputDef, InputKind, Paint, Rona, RonaManifest, ScriptAssetInfo,
    ScriptEvalContext,
};
use serde_json::{json, Map, Value};

use crate::helpers::{js_to_json, json_to_js};

pub(crate) struct BridgeState {
    pub(crate) root: Rona,
    pub(crate) eval_ctx: ScriptEvalContext,
    pub(crate) _is_init: bool,
    pub(crate) mutations_enabled: bool,
    pub(crate) overrides: HashMap<String, Value>,
    pub(crate) logs: Vec<String>,
    pub(crate) inputs_registered: usize,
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

fn node_to_js_handle(node: &Rona, ctx: &mut Context) -> JsResult<JsValue> {
    let id_str = node.id.to_string();
    let mut node_json = serde_json::to_value(node).map_err(|e| err_msg(e.to_string()))?;
    if let Some(map) = node_json.as_object_mut() {
        map.entry("locked".to_string())
            .or_insert_with(|| Value::Bool(node.locked));
        map.entry("audio".to_string()).or_insert_with(|| {
            json!({
                "muted": node.audio.muted,
                "volume": node.audio.volume,
                "fade": { "in_sec": node.audio.fade.in_sec, "out_sec": node.audio.fade.out_sec },
                "pan": node.audio.pan,
            })
        });
    }
    let val = json_to_js(&node_json, ctx)?;
    if let Some(obj) = val.as_object() {
        let key_val = JsValue::from(js_string!(id_str));
        obj.set(js_string!("__rona_node_id"), key_val, false, ctx)?;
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

fn collect_nodes_rec<'a>(node: &'a Rona, role_filter: Option<&str>, out: &mut Vec<&'a Rona>) {
    let matches = role_filter.is_none_or(|f| {
        node.role.as_deref() == Some(f)
            || match &node.body {
                rona_core::RonaBody::Empty => f == "empty" || f == "group",
                rona_core::RonaBody::Text(_) => f == "text",
                rona_core::RonaBody::Image { .. } => f == "image",
                rona_core::RonaBody::Video { .. } => f == "video",
                rona_core::RonaBody::Audio { .. } => f == "audio",
                rona_core::RonaBody::ShaderEffect { .. } => f == "shader_effect",
                rona_core::RonaBody::Adjustment => f == "adjustment",
                rona_core::RonaBody::Transition { .. } => f == "transition",
                rona_core::RonaBody::ComponentRef { .. } => f == "component_ref",
                rona_core::RonaBody::Shape(s) => match s {
                    rona_core::ShapeGeometry::Rect { .. } => f == "rect" || f == "shape",
                    rona_core::ShapeGeometry::Circle { .. } => f == "circle" || f == "shape",
                    rona_core::ShapeGeometry::Ellipse { .. } => f == "ellipse" || f == "shape",
                    rona_core::ShapeGeometry::Polygon { .. } => f == "polygon" || f == "shape",
                    rona_core::ShapeGeometry::Line { .. } => f == "line" || f == "shape",
                    rona_core::ShapeGeometry::Path { .. } => f == "path" || f == "shape",
                },
                rona_core::RonaBody::Custom { kind, .. } => kind == f,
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
        let Some(node) = find_node_by_key_mut(&mut b.root, &target_key) else {
            return Ok(());
        };
        apply_node_patch(node, &patch_map).map_err(err_msg)?;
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

    let created_snapshot: Option<Rona> = with_bridge_mut(ctx, |b| {
        let node = create_node(shortcut_kind.as_deref(), &props_map).map_err(err_msg)?;
        let inserted_id = insert_node(&mut b.root, node, parent_key);
        b.mutations_applied += 1;
        let key = inserted_id.to_string();
        Ok(find_node_by_key(&b.root, &key).cloned())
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
        let ok = remove_node_by_key(&mut b.root, &target_key);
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
    let cloned = with_bridge(ctx, |b| Ok(find_node_by_key(&b.root, &key).cloned()))?;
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
    let nodes: Vec<Rona> = with_bridge(ctx, |b| {
        let mut refs = Vec::new();
        collect_nodes_rec(&b.root, filter.as_deref(), &mut refs);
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
        Value::String(s)
            if s.starts_with('#') && matches!(s.len(), 4 | 5 | 7 | 9) =>
        {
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
        if let Some(def) = b.root.inputs.iter_mut().find(|d| d.key == key) {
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
        let before = b.root.inputs.len();
        b.root.inputs.retain(|i| i.key != key);
        b.eval_ctx.inputs.remove(&key);
        b.overrides.remove(&key);
        let changed = b.root.inputs.len() != before;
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
        let def = b.root.inputs.iter().find(|d| d.key == key);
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
        if let Some(existing) = b.root.inputs.iter_mut().find(|d| d.key == key) {
            *existing = def;
        } else {
            b.root.inputs.push(def);
        }
        b.inputs_registered += 1;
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
        for def in &b.root.inputs {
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

fn fn_rona_package_set(this: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let val = js_to_json(args.get_or_undefined(0), ctx)?;
    let Some(patch) = val.as_object().cloned() else {
        return Err(err_msg("rona.package.set({...}) membutuhkan objek"));
    };
    with_bridge_mut(ctx, |b| {
        if !b.mutations_enabled {
            return Ok(());
        }
        if let Some(name) = patch.get("name").and_then(Value::as_str) {
            b.root.name = name.to_string();
        }
        if let Some(role) = patch.get("role").and_then(Value::as_str) {
            b.root.role = Some(role.to_string());
        }
        let existing = b
            .root
            .extras
            .entry(SCRIPT_PACKAGE_MANIFEST_KEY.to_string())
            .or_insert_with(|| json!({}));
        if let Some(obj) = existing.as_object_mut() {
            for (k, v) in &patch {
                obj.insert(k.clone(), v.clone());
            }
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

fn fn_rona_doc_set(this: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let val = js_to_json(args.get_or_undefined(0), ctx)?;
    let Some(patch) = val.as_object().cloned() else {
        return Err(err_msg("rona.doc.set({...}) membutuhkan objek"));
    };
    with_bridge_mut(ctx, |b| {
        if !b.mutations_enabled {
            return Ok(());
        }
        let canvas = b.root.canvas.get_or_insert_with(CanvasSpec::default);
        if let Some(w) = patch.get("width").and_then(Value::as_u64) {
            canvas.width = (w as u32).max(1);
        }
        if let Some(h) = patch.get("height").and_then(Value::as_u64) {
            canvas.height = (h as u32).max(1);
        }
        if let Some(fps) = patch.get("fps").and_then(Value::as_u64) {
            canvas.fps = (fps as u32).max(1);
        }
        if let Some(bg) = patch.get("background") {
            if bg.is_null() {
                canvas.background = None;
            } else if let Some(hex) = bg.as_str() {
                canvas.background = Some(CanvasBackground::Paint(Paint::Solid(hex.to_string())));
            } else if let Ok(cb) = serde_json::from_value::<CanvasBackground>(bg.clone()) {
                canvas.background = Some(cb);
            }
        }
        if let Some(dur) = patch.get("duration").and_then(Value::as_f64) {
            b.root.timing.duration = Some(dur.max(0.0));
        }
        if let Some(title) = patch.get("title").and_then(Value::as_str) {
            b.root.name = title.to_string();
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

fn build_package_obj(state: &BridgeState, ctx: &mut Context) -> JsResult<JsObject> {
    let manifest = RonaManifest::from_root(&state.root);
    let m_json = json!({
        "id": manifest.id.to_string(),
        "name": manifest.name,
        "description": manifest.description,
        "author": manifest.author,
        "category": manifest.category,
        "tags": manifest.tags,
        "targets": manifest.targets,
        "role": manifest.role,
        "schema_version": manifest.schema_version,
    });
    let val = json_to_js(&m_json, ctx)?;
    let obj = val
        .as_object()
        .cloned()
        .unwrap_or_else(|| ObjectInitializer::new(ctx).build());
    obj.set(
        js_string!("set"),
        FunctionObjectBuilder::new(
            ctx.realm(),
            NativeFunction::from_fn_ptr(fn_rona_package_set),
        )
        .name(js_string!("set"))
        .length(1)
        .build(),
        false,
        ctx,
    )?;
    Ok(obj)
}

fn build_doc_obj(state: &BridgeState, ctx: &mut Context) -> JsResult<JsObject> {
    let canvas = state.root.canvas.clone().unwrap_or_default();
    let duration = state
        .root
        .timing
        .duration
        .or_else(|| state.root.effective_duration())
        .unwrap_or(state.eval_ctx.duration);
    let bg_val = canvas
        .background
        .as_ref()
        .map(|b| Value::String(b.primary_hex().to_string()))
        .unwrap_or(Value::Null);
    let doc_json = json!({
        "width": canvas.width,
        "height": canvas.height,
        "fps": canvas.fps,
        "duration": duration,
        "title": state.root.name,
        "background": bg_val,
    });
    let val = json_to_js(&doc_json, ctx)?;
    let obj = val
        .as_object()
        .cloned()
        .unwrap_or_else(|| ObjectInitializer::new(ctx).build());
    obj.set(
        js_string!("set"),
        FunctionObjectBuilder::new(ctx.realm(), NativeFunction::from_fn_ptr(fn_rona_doc_set))
            .name(js_string!("set"))
            .length(1)
            .build(),
        false,
        ctx,
    )?;
    Ok(obj)
}

pub(crate) fn register_rona_api(ctx: &mut Context, holder: &Rc<RefCell<BridgeState>>) -> JsResult<()> {
    let (pkg_obj, doc_obj) = {
        let state = holder.borrow();
        (build_package_obj(&state, ctx)?, build_doc_obj(&state, ctx)?)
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
        .property(js_string!("package"), pkg_obj, Attribute::all())
        .property(js_string!("doc"), doc_obj, Attribute::all())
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
