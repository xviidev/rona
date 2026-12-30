//! Host API v1 berbasis **`scene` DOM Tree** (Evetry / Rona Studio).
//!
//! Tidak ada lagi namespace global `rona.*` lama: root dokumen adalah `scene`,
//! dan setiap entitas pohon direpresentasikan sebagai proxy `SceneNode` yang
//! mendukung traversal (`parent`, `children`, `querySelector`, `closest`),
//! mutasi pohon (`append`, `prepend`, `insertBefore`, `remove`, `clone`),
//! serta getter/setter langsung (`x`, `y`, `opacity`, `text`, `style.*`, `transform.*`).

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use boa_engine::object::builtins::{JsArray, JsFunction};
use boa_engine::JsData;
use boa_gc::{Finalize, Trace};
use boa_engine::object::{FunctionObjectBuilder, ObjectInitializer};
use boa_engine::property::Attribute;
use boa_engine::{js_string, Context, JsError, JsObject, JsResult, JsValue, NativeFunction};
use rona_core::{
    AnimValue, Bindable, BlendMode, Color, Content, CornerSpec, EasingKind, EffectSpec, FillRule,
    Frame, GradientStop, InputDef, InputKind, Length, MediaFit, Node, Paint, ParamValue, Scene,
    ScriptAssetInfo, ScriptEvalContext, ShaderSource, ShadowSpec, ShapeGeometry, SizeSpec,
    StrokeSpec, TextAlign, TextBackground, TextBackgroundMode, TextDoc, TextOverflow, TextSpan,
    TextTransform, TrackKeyframe, TransitionSpec, Vec2, VerticalAlign,
};
use serde_json::{json, Map, Value};
use uuid::Uuid;

use crate::helpers::{js_to_json, json_to_js};
use crate::selector::{
    closest_ancestor, find_ancestor_path, node_type_tag, query_selector, query_selector_all,
};

const MAX_CREATED_NODES_PER_EVAL: usize = 2000;
pub(crate) const NODE_ID_KEY: &str = "__evetry_node_id";
const NODE_PROXY_MARKER: &str = "__evetry_is_node";

pub(crate) struct BridgeState {
    pub(crate) scene: Scene,
    pub(crate) detached_nodes: HashMap<Uuid, Node>,
    pub(crate) eval_ctx: ScriptEvalContext,
    pub(crate) mutations_enabled: bool,
    pub(crate) overrides: HashMap<String, Value>,
    pub(crate) logs: Vec<String>,
    pub(crate) mutations_applied: usize,
    pub(crate) created_nodes_count: usize,
    pub(crate) read_masks: HashMap<Uuid, u32>,
    pub(crate) controlled_nodes: HashMap<Uuid, rona_core::ScriptControlMask>,
    /// State PRNG deterministik untuk `Math.random` (di-seed ulang tiap evaluasi).
    pub(crate) rng_state: u64,
}

impl BridgeState {
    #[inline]
    pub(crate) fn record_read(&mut self, id: Uuid, bits: u32) {
        *self.read_masks.entry(id).or_insert(0) |= bits;
    }

    #[inline]
    pub(crate) fn record_write(&mut self, id: Uuid, bits: u32) {
        let read_bits = self.read_masks.get(&id).copied().unwrap_or(0);
        self.controlled_nodes
            .entry(id)
            .or_default()
            .record_write(bits, read_bits);
    }
}

impl Default for BridgeState {
    fn default() -> Self {
        Self {
            scene: Scene::new("Empty", 1920, 1080, 30),
            detached_nodes: HashMap::new(),
            eval_ctx: ScriptEvalContext::default(),
            mutations_enabled: true,
            overrides: HashMap::new(),
            logs: Vec::new(),
            mutations_applied: 0,
            created_nodes_count: 0,
            read_masks: HashMap::new(),
            controlled_nodes: HashMap::new(),
            rng_state: 0,
        }
    }
}

#[derive(Trace, Finalize, JsData)]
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
        .ok_or_else(|| err_msg("Script bridge belum diinisialisasi"))?;
    let borrowed = holder.inner.borrow();
    f(&borrowed)
}

pub(crate) fn with_bridge_mut<R>(
    ctx: &Context,
    f: impl FnOnce(&mut BridgeState) -> JsResult<R>,
) -> JsResult<R> {
    let holder = ctx
        .get_data::<BridgeHolder>()
        .ok_or_else(|| err_msg("Script bridge belum diinisialisasi"))?;
    let mut borrowed = holder.inner.borrow_mut();
    f(&mut borrowed)
}

pub(crate) fn err_msg(msg: impl Into<String>) -> JsError {
    JsError::from_opaque(JsValue::from(js_string!(msg.into())))
}

pub(crate) fn ensure_mutations_allowed(b: &BridgeState, op: &str) -> JsResult<()> {
    if !b.mutations_enabled {
        return Err(err_msg(format!(
            "Operasi '{op}' tidak diizinkan dalam mode read-only (ekspresi inline)"
        )));
    }
    Ok(())
}

// ============================================================================
// Pencarian & Mutasi Pohon Node (termasuk detached_nodes)
// ============================================================================

pub(crate) fn find_node_any(b: &BridgeState, id: Uuid) -> Option<&Node> {
    b.scene
        .root
        .find(id)
        .or_else(|| b.detached_nodes.get(&id))
}

fn node_local_time_and_duration(b: &BridgeState, id: Uuid) -> (f64, f64) {
    let root_dur = b.scene.effective_duration().unwrap_or(b.eval_ctx.duration);
    let mut path = Vec::new();
    if !find_ancestor_path(&b.scene.root, id, &mut path) || path.len() <= 1 {
        return (b.eval_ctx.time, root_dur.max(0.0));
    }
    let mut t = b.eval_ctx.time;
    let mut parent_dur = Some(root_dur);
    for node in &path[1..] {
        let local_t = (t - node.timing.start).max(0.0);
        let eff_dur = node
            .timing
            .duration
            .or_else(|| parent_dur.map(|pd| (pd - node.timing.start).max(0.0)));
        t = local_t;
        parent_dur = eff_dur;
    }
    (t, parent_dur.unwrap_or(root_dur).max(0.0))
}

fn eval_node_anim_f32(b: &BridgeState, id: Uuid, prop_key: &str, mask_bit: u32) -> Option<f32> {
    if mask_bit != 0
        && b.controlled_nodes
            .get(&id)
            .is_some_and(|m| ((m.overwrite | m.relative) & mask_bit) != 0)
    {
        return None;
    }
    let node = find_node_any(b, id)?;
    let track = node.anim.tracks.get(prop_key)?;
    if track.keyframes.is_empty() {
        return None;
    }
    let (local_t, eff_dur) = node_local_time_and_duration(b, id);
    track.evaluate(local_t, eff_dur)?.as_f32()
}

pub(crate) fn find_node_any_mut(b: &mut BridgeState, id: Uuid) -> Option<&mut Node> {
    if let Some(n) = b.scene.root.find_mut(id) {
        return Some(n);
    }
    b.detached_nodes.get_mut(&id)
}

fn find_node_by_id_or_name<'a>(node: &'a Node, key: &str) -> Option<&'a Node> {
    if node.id.to_string() == key || node.name == key {
        return Some(node);
    }
    for ch in &node.children {
        if let Some(found) = find_node_by_id_or_name(ch, key) {
            return Some(found);
        }
    }
    None
}

fn detach_node_from_tree(parent: &mut Node, target_id: Uuid) -> Option<Node> {
    if let Some(pos) = parent.children.iter().position(|c| c.id == target_id) {
        return Some(parent.children.remove(pos));
    }
    for ch in &mut parent.children {
        if let Some(removed) = detach_node_from_tree(ch, target_id) {
            return Some(removed);
        }
    }
    None
}

fn take_node_for_reparent(b: &mut BridgeState, target_id: Uuid) -> Option<Node> {
    if target_id == b.scene.root.id {
        return None;
    }
    if let Some(n) = b.detached_nodes.remove(&target_id) {
        return Some(n);
    }
    detach_node_from_tree(&mut b.scene.root, target_id)
}

fn clone_node_with_new_ids(node: &Node, deep: bool) -> Node {
    let mut cloned = node.clone();
    cloned.id = Uuid::new_v4();
    if deep {
        cloned.children = node
            .children
            .iter()
            .map(|c| clone_node_with_new_ids(c, true))
            .collect();
    } else {
        cloned.children.clear();
    }
    cloned
}

pub(crate) fn extract_node_id(val: &JsValue, ctx: &mut Context) -> JsResult<Uuid> {
    let obj = val
        .as_object()
        .ok_or_else(|| err_msg("Argumen bukan SceneNode yang valid"))?;
    let raw = obj.get(js_string!(NODE_ID_KEY), ctx)?;
    let s = raw
        .as_string()
        .ok_or_else(|| err_msg("SceneNode tidak memiliki ID valid"))?
        .to_std_string_escaped();
    Uuid::parse_str(&s).map_err(|_| err_msg(format!("UUID SceneNode tidak valid: {s}")))
}

// ============================================================================
// Pembuatan Node & Penerapan Properti
// ============================================================================

pub(crate) fn json_to_param_value(v: &Value) -> ParamValue {
    match v {
        Value::Bool(b) => ParamValue::Bool(*b),
        Value::Number(n) => ParamValue::Float(n.as_f64().unwrap_or(0.0) as f32),
        Value::String(s) => ParamValue::String(s.clone()),
        Value::Array(arr) => {
            if arr.len() == 2 {
                if let (Some(x), Some(y)) = (arr[0].as_f64(), arr[1].as_f64()) {
                    return ParamValue::Vec2(rona_core::Vec2::new(x as f32, y as f32));
                }
            }
            ParamValue::String(v.to_string())
        }
        other => ParamValue::String(other.to_string()),
    }
}

fn apply_node_patch_map(node: &mut Node, props: &Map<String, Value>) {
    if let Some(name) = props.get("name").and_then(Value::as_str) {
        node.name = name.to_string();
    }
    if let Some(role) = props.get("role") {
        node.role = role.as_str().map(ToString::to_string);
    }
    if let Some(v) = props.get("visible").and_then(Value::as_bool) {
        node.visible = v;
    }
    if let Some(v) = props.get("locked").and_then(Value::as_bool) {
        node.locked = v;
    }
    if let Some(x) = props.get("x").and_then(Value::as_f64) {
        node.frame.x = Length::Px(x as f32);
    }
    if let Some(y) = props.get("y").and_then(Value::as_f64) {
        node.frame.y = Length::Px(y as f32);
    }
    if let Some(w) = props.get("width").and_then(Value::as_f64) {
        node.frame.width = SizeSpec::px(w as f32);
    }
    if let Some(h) = props.get("height").and_then(Value::as_f64) {
        node.frame.height = SizeSpec::px(h as f32);
    }
    if let Some(z) = props.get("z").and_then(Value::as_i64) {
        node.frame.z = z as i32;
    }
    if let Some(op) = props.get("opacity").and_then(Value::as_f64) {
        node.style.opacity = (op as f32).clamp(0.0, 1.0);
    }
    if let Some(rot) = props.get("rotation").and_then(Value::as_f64) {
        node.transform.rotation = rot as f32;
    }
    if let Some(sc) = props.get("scale").and_then(Value::as_f64) {
        node.transform.scale.x = sc as f32;
        node.transform.scale.y = sc as f32;
    }
    if let Some(sx) = props.get("scaleX").and_then(Value::as_f64) {
        node.transform.scale.x = sx as f32;
    }
    if let Some(sy) = props.get("scaleY").and_then(Value::as_f64) {
        node.transform.scale.y = sy as f32;
    }
    if let Some(fill) = props.get("fill").and_then(Value::as_str) {
        let paint = Bindable::Static(Paint::solid(fill));
        if node.style.fills.is_empty() {
            node.style.fills.push(paint);
        } else {
            node.style.fills[0] = paint;
        }
    }
    if let Some(stroke_col) = props.get("stroke").and_then(Value::as_str) {
        let width = props
            .get("strokeWidth")
            .or_else(|| props.get("stroke_width"))
            .and_then(Value::as_f64)
            .unwrap_or(2.0) as f32;
        let st = StrokeSpec { paint: Bindable::Static(Paint::solid(Color::hex(stroke_col))), width, ..Default::default() };
        if node.style.strokes.is_empty() {
            node.style.strokes.push(st);
        } else {
            node.style.strokes[0].paint = Bindable::Static(Paint::solid(stroke_col));
            if props.contains_key("strokeWidth") || props.contains_key("stroke_width") {
                node.style.strokes[0].width = width;
            }
        }
    }
    if let Some(rad) = props
        .get("radius")
        .or_else(|| props.get("cornerRadius"))
        .or_else(|| props.get("corner_radius"))
        .and_then(Value::as_f64)
    {
        node.style.corners = CornerSpec::all(rad.max(0.0) as f32);
    }
    if let Some(txt) = props.get("text").and_then(Value::as_str) {
        set_node_plain_text(node, txt);
    }
    if let Some(start) = props.get("start").and_then(Value::as_f64) {
        node.timing.start = start.max(0.0);
    }
    if let Some(dur) = props.get("duration").and_then(Value::as_f64) {
        node.timing.duration = Some(dur.max(0.0));
    }
    if let Some(fs) = props
        .get("fontSize")
        .or_else(|| props.get("font_size"))
        .and_then(Value::as_f64)
    {
        if let Content::Text(ref mut doc) = node.content {
            doc.font_size = fs.max(1.0) as f32;
        }
    }
}

fn get_node_plain_text(node: &Node) -> String {
    if let Content::Text(ref doc) = node.content {
        doc.spans
            .iter()
            .map(|s| match &s.text {
                Bindable::Static(t) => t.as_str(),
                Bindable::Input { fallback, .. } => fallback.as_str(),
            })
            .collect::<Vec<_>>()
            .join("")
    } else {
        String::new()
    }
}

fn set_node_plain_text(node: &mut Node, text: &str) {
    if let Content::Text(ref mut doc) = node.content {
        if let Some(first) = doc.spans.first_mut() {
            first.text = Bindable::Static(text.to_string());
            doc.spans.truncate(1);
        } else {
            doc.spans.push(TextSpan::plain(text));
        }
    }
}

fn create_node_from_type(kind: &str, props: &Map<String, Value>) -> Node {
    let kind_lc = kind.trim().to_ascii_lowercase();
    let default_name = match kind_lc.as_str() {
        "text" => "Text",
        "shape" | "rect" => "Rect",
        "circle" | "ellipse" => "Ellipse",
        "polygon" => "Polygon",
        "star" => "Star",
        "image" => "Image",
        "video" => "Video",
        "audio" => "Audio",
        "path" => "Path",
        "line" => "Line",
        "effect" => "Effect",
        "transition" => "Transition",
        "composition" | "comp" => "Composition",
        _ => "Group",
    };
    let name = props
        .get("name")
        .and_then(Value::as_str)
        .unwrap_or(default_name);

    let content = match kind_lc.as_str() {
        "text" => {
            let txt = props.get("text").and_then(Value::as_str).unwrap_or("");
            let mut doc = TextDoc::plain(txt);
            if let Some(fs) = props
                .get("fontSize")
                .or_else(|| props.get("font_size"))
                .and_then(Value::as_f64)
            {
                doc.font_size = fs.max(1.0) as f32;
            }
            if let Some(fam) = props
                .get("fontFamily")
                .or_else(|| props.get("font_family"))
                .and_then(Value::as_str)
            {
                doc.font_family = fam.to_string();
            }
            Content::Text(doc)
        }
        "shape" | "rect" => Content::shape(ShapeGeometry::Rect),
        "circle" | "ellipse" => Content::shape(ShapeGeometry::Ellipse),
        "polygon" => {
            let sides = props.get("sides").and_then(Value::as_u64).unwrap_or(6) as u32;
            Content::Shape { geometry: ShapeGeometry::Polygon {
                sides: sides.max(3),
                inner_radius: None,
                corner_rounding: 0.0,
            }, morph: None }
        }
        "star" => {
            let points = props
                .get("points")
                .or_else(|| props.get("sides"))
                .and_then(Value::as_u64)
                .unwrap_or(5) as u32;
            let inner = props
                .get("innerRatio")
                .or_else(|| props.get("inner_ratio"))
                .and_then(Value::as_f64)
                .unwrap_or(0.45) as f32;
            Content::Shape { geometry: ShapeGeometry::Polygon {
                sides: points.max(3),
                inner_radius: Some(inner.clamp(0.05, 0.95)),
                corner_rounding: 0.0,
            }, morph: None }
        }
        "image" => {
            let src = props.get("src").and_then(Value::as_str).unwrap_or("");
            Content::Image {
                asset_id: None,
                src: Bindable::Static(src.to_string()),
                fit: Default::default(),
                focal: rona_core::Vec2::HALF,
            }
        }
        "video" => {
            let src = props.get("src").and_then(Value::as_str).unwrap_or("");
            Content::Video {
                asset_id: None,
                src: Bindable::Static(src.to_string()),
                fit: Default::default(),
                in_point: 0.0,
                speed: 1.0,
                reversed: false,
                loop_media: false,
                freeze_frame: None,
            }
        }
        "audio" => {
            let src = props.get("src").and_then(Value::as_str).unwrap_or("");
            Content::Audio {
                asset_id: None,
                src: Bindable::Static(src.to_string()),
                in_point: 0.0,
                speed: 1.0,
                loop_media: false,
            }
        }
        "path" => {
            let d = props
                .get("d")
                .and_then(Value::as_str)
                .unwrap_or("M 0 0 L 100 0 L 100 100 Z")
                .to_string();
            let view_box = props
                .get("viewBox")
                .or_else(|| props.get("view_box"))
                .and_then(Value::as_array)
                .and_then(|a| {
                    if a.len() >= 4 {
                        Some([
                            a[0].as_f64().unwrap_or(0.0) as f32,
                            a[1].as_f64().unwrap_or(0.0) as f32,
                            a[2].as_f64().unwrap_or(100.0) as f32,
                            a[3].as_f64().unwrap_or(100.0) as f32,
                        ])
                    } else {
                        None
                    }
                });
            let fill_rule = match props
                .get("fillRule")
                .or_else(|| props.get("fill_rule"))
                .and_then(Value::as_str)
                .map(|s| s.to_ascii_lowercase())
                .as_deref()
            {
                Some("evenodd") | Some("even_odd") => FillRule::EvenOdd,
                _ => FillRule::NonZero,
            };
            Content::Shape { geometry: ShapeGeometry::Path {
                d: Bindable::Static(d),
                view_box,
                trim_start: props
                    .get("trimStart")
                    .or_else(|| props.get("trim_start"))
                    .and_then(Value::as_f64)
                    .unwrap_or(0.0) as f32,
                trim_end: props
                    .get("trimEnd")
                    .or_else(|| props.get("trim_end"))
                    .and_then(Value::as_f64)
                    .unwrap_or(1.0) as f32,
                trim_offset: props
                    .get("trimOffset")
                    .or_else(|| props.get("trim_offset"))
                    .and_then(Value::as_f64)
                    .unwrap_or(0.0) as f32,
                fill_rule,
                network: None,
            }, morph: None }
        }
        "line" => {
            let from = parse_vec2(props.get("from"), Vec2::ZERO);
            let to = parse_vec2(props.get("to"), Vec2::new(100.0, 0.0));
            Content::shape(ShapeGeometry::Line { from, to })
        }
        "effect" => {
            let eff_id = props
                .get("effectId")
                .or_else(|| props.get("effect_id"))
                .and_then(Value::as_str)
                .unwrap_or("base:blur");
            let mut spec = EffectSpec::new(eff_id);
            if let Some(pm) = props.get("params").and_then(Value::as_object) {
                for (k, v) in pm {
                    spec.params
                        .insert(k.clone(), Bindable::Static(json_to_param_value(v)));
                }
            }
            if let Some(code) = props.get("wgsl").and_then(Value::as_str) {
                spec.shader = Some(ShaderSource::wgsl(code));
            }
            Content::Effect(spec)
        }
        "transition" => {
            let tr_id = props
                .get("transitionId")
                .or_else(|| props.get("transition_id"))
                .or_else(|| props.get("id"))
                .and_then(Value::as_str)
                .unwrap_or("base:crossfade");
            let mut spec = TransitionSpec::new(tr_id);
            if let Some(e) = props.get("easing").and_then(Value::as_str) {
                spec.easing = crate::host_ext::parse_easing_any(e);
            }
            if let Some(pm) = props.get("params").and_then(Value::as_object) {
                for (k, v) in pm {
                    spec.params
                        .insert(k.clone(), Bindable::Static(json_to_param_value(v)));
                }
            }
            if let Some(code) = props.get("wgsl").and_then(Value::as_str) {
                spec.shader = Some(ShaderSource::wgsl(code));
            }
            Content::Transition(spec)
        }
        "composition" | "comp" => {
            let element_id = props
                .get("elementId")
                .or_else(|| props.get("element_id"))
                .and_then(Value::as_str)
                .map(|s| s.to_string());
            let in_point = props
                .get("inPoint")
                .or_else(|| props.get("in_point"))
                .and_then(Value::as_f64)
                .unwrap_or(0.0);
            let speed = props
                .get("speed")
                .and_then(Value::as_f64)
                .unwrap_or(1.0);
            let loop_media = props
                .get("loop")
                .or_else(|| props.get("loopMedia"))
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let inputs = props
                .get("inputs")
                .and_then(Value::as_object)
                .map(|m| m.iter().map(|(k, v)| (k.clone(), v.clone())).collect())
                .unwrap_or_default();
            Content::Composition {
                element_id,
                scene: None,
                in_point,
                speed,
                loop_media,
                inputs,
            }
        }
        _ => Content::Empty,
    };

    let mut node = Node::new(name, content);
    apply_node_patch_map(&mut node, props);
    node
}

// ============================================================================
// Helper InputDef (`scene.defineInputs` & `scene.inputs.*`)
// ============================================================================

fn number_kind_from_map(m: &Map<String, Value>) -> InputKind {
    InputKind::Number {
        min: m.get("min").and_then(Value::as_f64).unwrap_or(0.0),
        max: m.get("max").and_then(Value::as_f64).unwrap_or(100.0),
        step: m.get("step").and_then(Value::as_f64).unwrap_or(1.0),
    }
}

fn infer_input_kind(spec: Option<&Map<String, Value>>, default_val: &Value) -> InputKind {
    if let Some(m) = spec {
        if let Some(ty) = m.get("type").and_then(Value::as_str) {
            return match ty.to_ascii_lowercase().as_str() {
                "text" | "string" => InputKind::Text,
                "richtext" | "rich_text" => InputKind::RichText {
                    features: Default::default(),
                },
                "color" => InputKind::Color,
                "number" | "float" | "int" => number_kind_from_map(m),
                "boolean" | "bool" => InputKind::Boolean,
                "select" | "enum" => {
                    let options = m
                        .get("options")
                        .and_then(Value::as_array)
                        .map(|arr| {
                            arr.iter()
                                .filter_map(|v| v.as_str().map(ToString::to_string))
                                .collect()
                        })
                        .unwrap_or_default();
                    InputKind::Select { options }
                }
                "asset" | "media" => {
                    let kinds = m
                        .get("kinds")
                        .and_then(Value::as_array)
                        .map(|arr| {
                            arr.iter()
                                .filter_map(|v| v.as_str().map(ToString::to_string))
                                .collect()
                        })
                        .unwrap_or_default();
                    InputKind::Asset { kinds }
                }
                "font" => InputKind::Font,
                "vec2" => InputKind::Vec2,
                "duration" => InputKind::Duration,
                "list" => InputKind::List {
                    item_fields: Vec::new(),
                },
                _ => InputKind::Text,
            };
        }
    }
    match default_val {
        Value::Bool(_) => InputKind::Boolean,
        Value::Number(_) => InputKind::Number {
            min: 0.0,
            max: 1000.0,
            step: 1.0,
        },
        Value::String(s) if s.starts_with('#') && (s.len() == 7 || s.len() == 9) => {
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
        InputKind::RichText { .. } => "richtext",
        InputKind::Color => "color",
        InputKind::Number { .. } => "number",
        InputKind::Boolean => "boolean",
        InputKind::Select { .. } => "select",
        InputKind::Asset { .. } => "asset",
        InputKind::Font => "font",
        InputKind::Vec2 => "vec2",
        InputKind::Duration => "duration",
        InputKind::List { .. } => "list",
    }
}

/// Mendaftarkan `InputDef` secara idempotent dan mengembalikan nilai aktifnya.
fn register_input_def(
    b: &mut BridgeState,
    key: String,
    spec_val: Value,
    default_group: Option<String>,
) -> Value {
    let (kind, default_val, label, group, description) = if let Some(m) = spec_val.as_object() {
        let def = m.get("default").cloned().unwrap_or(Value::Null);
        let kind = infer_input_kind(Some(m), &def);
        let label = m
            .get("label")
            .and_then(Value::as_str)
            .unwrap_or(&key)
            .to_string();
        let group = m
            .get("group")
            .and_then(Value::as_str)
            .map(ToString::to_string)
            .or(default_group);
        let desc = m
            .get("description")
            .and_then(Value::as_str)
            .map(ToString::to_string);
        (kind, def, label, group, desc)
    } else {
        let kind = infer_input_kind(None, &spec_val);
        (kind, spec_val, key.clone(), default_group, None)
    };

    let def = InputDef {
        key: key.clone(),
        label,
        kind,
        default_value: default_val.clone(),
        group,
        description,
    };

    if b.mutations_enabled {
        if let Some(existing) = b.scene.inputs.iter_mut().find(|d| d.key == key) {
            *existing = def;
        } else {
            b.scene.inputs.push(def);
        }
        b.mutations_applied += 1;
    }

    let active_val = b
        .eval_ctx
        .inputs
        .entry(key.clone())
        .or_insert_with(|| default_val.clone())
        .clone();
    b.overrides.insert(key, active_val.clone());
    active_val
}

// ============================================================================
// Helper Pembuatan Accessor Boa 0.20
// ============================================================================

pub(crate) fn make_getter(
    ctx: &mut Context,
    f: fn(&JsValue, &[JsValue], &mut Context) -> JsResult<JsValue>,
) -> JsFunction {
    FunctionObjectBuilder::new(ctx.realm(), NativeFunction::from_fn_ptr(f))
        .length(0)
        .build()
}

pub(crate) fn make_setter(
    ctx: &mut Context,
    f: fn(&JsValue, &[JsValue], &mut Context) -> JsResult<JsValue>,
) -> JsFunction {
    FunctionObjectBuilder::new(ctx.realm(), NativeFunction::from_fn_ptr(f))
        .length(1)
        .build()
}

// ============================================================================
// Sub-Proxy untuk `node.frame`, `node.transform`, `node.style`, `node.timing`, `node.audio`
// ============================================================================

fn build_frame_proxy(id: Uuid, ctx: &mut Context) -> JsObject {
    let g_x = make_getter(ctx, |this, _, c| {
        let id = extract_node_id(this, c)?;
        with_bridge_mut(c, |b| {
            b.record_read(id, rona_core::ScriptControlMask::POS_X);
            let v = eval_node_anim_f32(
                b,
                id,
                rona_core::anim::prop::FRAME_X,
                rona_core::ScriptControlMask::POS_X,
            )
            .unwrap_or_else(|| {
                find_node_any(b, id)
                    .map(|n| n.frame.x.resolve(b.scene.width as f32).unwrap_or(0.0))
                    .unwrap_or(0.0)
            });
            Ok(JsValue::from(f64::from(v)))
        })
    });
    let s_x = make_setter(ctx, |this, args, c| {
        let id = extract_node_id(this, c)?;
        let v = args.first().map(|a| a.to_number(c)).transpose()?.unwrap_or(0.0);
        with_bridge_mut(c, |b| {
            ensure_mutations_allowed(b, "node.frame.x")?;
            if let Some(n) = find_node_any_mut(b, id) {
                n.frame.x = Length::Px(v as f32);
                b.record_write(id, rona_core::ScriptControlMask::POS_X);
                b.mutations_applied += 1;
            }
            Ok(JsValue::undefined())
        })
    });
    let g_y = make_getter(ctx, |this, _, c| {
        let id = extract_node_id(this, c)?;
        with_bridge_mut(c, |b| {
            b.record_read(id, rona_core::ScriptControlMask::POS_Y);
            let v = eval_node_anim_f32(
                b,
                id,
                rona_core::anim::prop::FRAME_Y,
                rona_core::ScriptControlMask::POS_Y,
            )
            .unwrap_or_else(|| {
                find_node_any(b, id)
                    .map(|n| n.frame.y.resolve(b.scene.height as f32).unwrap_or(0.0))
                    .unwrap_or(0.0)
            });
            Ok(JsValue::from(f64::from(v)))
        })
    });
    let s_y = make_setter(ctx, |this, args, c| {
        let id = extract_node_id(this, c)?;
        let v = args.first().map(|a| a.to_number(c)).transpose()?.unwrap_or(0.0);
        with_bridge_mut(c, |b| {
            ensure_mutations_allowed(b, "node.frame.y")?;
            if let Some(n) = find_node_any_mut(b, id) {
                n.frame.y = Length::Px(v as f32);
                b.record_write(id, rona_core::ScriptControlMask::POS_Y);
                b.mutations_applied += 1;
            }
            Ok(JsValue::undefined())
        })
    });
    let g_w = make_getter(ctx, |this, _, c| {
        let id = extract_node_id(this, c)?;
        with_bridge(c, |b| {
            let v = eval_node_anim_f32(
                b,
                id,
                rona_core::anim::prop::FRAME_WIDTH,
                rona_core::ScriptControlMask::WIDTH,
            )
            .unwrap_or_else(|| {
                find_node_any(b, id)
                    .map(|n| n.frame.width.resolve(b.scene.width as f32, 0.0))
                    .unwrap_or(0.0)
            });
            Ok(JsValue::from(f64::from(v)))
        })
    });
    let s_w = make_setter(ctx, |this, args, c| {
        let id = extract_node_id(this, c)?;
        let v = args.first().map(|a| a.to_number(c)).transpose()?.unwrap_or(0.0);
        with_bridge_mut(c, |b| {
            ensure_mutations_allowed(b, "node.frame.width")?;
            if let Some(n) = find_node_any_mut(b, id) {
                n.frame.width = SizeSpec::px(v.max(0.0) as f32);
                b.record_write(id, rona_core::ScriptControlMask::WIDTH);
                b.mutations_applied += 1;
            }
            Ok(JsValue::undefined())
        })
    });
    let g_h = make_getter(ctx, |this, _, c| {
        let id = extract_node_id(this, c)?;
        with_bridge(c, |b| {
            let v = eval_node_anim_f32(
                b,
                id,
                rona_core::anim::prop::FRAME_HEIGHT,
                rona_core::ScriptControlMask::HEIGHT,
            )
            .unwrap_or_else(|| {
                find_node_any(b, id)
                    .map(|n| n.frame.height.resolve(b.scene.height as f32, 0.0))
                    .unwrap_or(0.0)
            });
            Ok(JsValue::from(f64::from(v)))
        })
    });
    let s_h = make_setter(ctx, |this, args, c| {
        let id = extract_node_id(this, c)?;
        let v = args.first().map(|a| a.to_number(c)).transpose()?.unwrap_or(0.0);
        with_bridge_mut(c, |b| {
            ensure_mutations_allowed(b, "node.frame.height")?;
            if let Some(n) = find_node_any_mut(b, id) {
                n.frame.height = SizeSpec::px(v.max(0.0) as f32);
                b.record_write(id, rona_core::ScriptControlMask::HEIGHT);
                b.mutations_applied += 1;
            }
            Ok(JsValue::undefined())
        })
    });
    let g_z = make_getter(ctx, |this, _, c| {
        let id = extract_node_id(this, c)?;
        with_bridge(c, |b| {
            let v = find_node_any(b, id).map(|n| n.frame.z).unwrap_or(0);
            Ok(JsValue::from(v))
        })
    });
    let s_z = make_setter(ctx, |this, args, c| {
        let id = extract_node_id(this, c)?;
        let v = args.first().map(|a| a.to_number(c)).transpose()?.unwrap_or(0.0);
        with_bridge_mut(c, |b| {
            ensure_mutations_allowed(b, "node.frame.z")?;
            if let Some(n) = find_node_any_mut(b, id) {
                n.frame.z = v.round() as i32;
                b.record_write(id, rona_core::ScriptControlMask::Z);
                b.mutations_applied += 1;
            }
            Ok(JsValue::undefined())
        })
    });

    let mut init = ObjectInitializer::new(ctx);
    init
        .property(js_string!(NODE_ID_KEY), js_string!(id.to_string()), Attribute::READONLY)
        .accessor(js_string!("x"), Some(g_x), Some(s_x), Attribute::all())
        .accessor(js_string!("y"), Some(g_y), Some(s_y), Attribute::all())
        .accessor(js_string!("width"), Some(g_w), Some(s_w), Attribute::all())
        .accessor(js_string!("height"), Some(g_h), Some(s_h), Attribute::all())
        .accessor(js_string!("z"), Some(g_z), Some(s_z), Attribute::all())
        ;
    crate::host_ext::attach_frame_extensions(&mut init);
    init.build()
}

fn build_transform_proxy(id: Uuid, ctx: &mut Context) -> JsObject {
    let g_sx = make_getter(ctx, |this, _, c| {
        let id = extract_node_id(this, c)?;
        with_bridge_mut(c, |b| {
            b.record_read(id, rona_core::ScriptControlMask::SCALE_X);
            let v = eval_node_anim_f32(
                b,
                id,
                rona_core::anim::prop::TRANSFORM_SCALE_X,
                rona_core::ScriptControlMask::SCALE_X,
            )
            .unwrap_or_else(|| find_node_any(b, id).map(|n| n.transform.scale.x).unwrap_or(1.0));
            Ok(JsValue::from(f64::from(v)))
        })
    });
    let s_sx = make_setter(ctx, |this, args, c| {
        let id = extract_node_id(this, c)?;
        let v = args.first().map(|a| a.to_number(c)).transpose()?.unwrap_or(1.0);
        with_bridge_mut(c, |b| {
            ensure_mutations_allowed(b, "node.transform.scaleX")?;
            if let Some(n) = find_node_any_mut(b, id) {
                n.transform.scale.x = v as f32;
                b.record_write(id, rona_core::ScriptControlMask::SCALE_X);
                b.mutations_applied += 1;
            }
            Ok(JsValue::undefined())
        })
    });
    let g_sy = make_getter(ctx, |this, _, c| {
        let id = extract_node_id(this, c)?;
        with_bridge_mut(c, |b| {
            b.record_read(id, rona_core::ScriptControlMask::SCALE_Y);
            let v = eval_node_anim_f32(
                b,
                id,
                rona_core::anim::prop::TRANSFORM_SCALE_Y,
                rona_core::ScriptControlMask::SCALE_Y,
            )
            .unwrap_or_else(|| find_node_any(b, id).map(|n| n.transform.scale.y).unwrap_or(1.0));
            Ok(JsValue::from(f64::from(v)))
        })
    });
    let s_sy = make_setter(ctx, |this, args, c| {
        let id = extract_node_id(this, c)?;
        let v = args.first().map(|a| a.to_number(c)).transpose()?.unwrap_or(1.0);
        with_bridge_mut(c, |b| {
            ensure_mutations_allowed(b, "node.transform.scaleY")?;
            if let Some(n) = find_node_any_mut(b, id) {
                n.transform.scale.y = v as f32;
                b.record_write(id, rona_core::ScriptControlMask::SCALE_Y);
                b.mutations_applied += 1;
            }
            Ok(JsValue::undefined())
        })
    });
    let g_rot = make_getter(ctx, |this, _, c| {
        let id = extract_node_id(this, c)?;
        with_bridge_mut(c, |b| {
            b.record_read(id, rona_core::ScriptControlMask::ROTATION);
            let v = eval_node_anim_f32(
                b,
                id,
                rona_core::anim::prop::TRANSFORM_ROTATION,
                rona_core::ScriptControlMask::ROTATION,
            )
            .unwrap_or_else(|| find_node_any(b, id).map(|n| n.transform.rotation).unwrap_or(0.0));
            Ok(JsValue::from(f64::from(v)))
        })
    });
    let s_rot = make_setter(ctx, |this, args, c| {
        let id = extract_node_id(this, c)?;
        let v = args.first().map(|a| a.to_number(c)).transpose()?.unwrap_or(0.0);
        with_bridge_mut(c, |b| {
            ensure_mutations_allowed(b, "node.transform.rotation")?;
            if let Some(n) = find_node_any_mut(b, id) {
                n.transform.rotation = v as f32;
                b.record_write(id, rona_core::ScriptControlMask::ROTATION);
                b.mutations_applied += 1;
            }
            Ok(JsValue::undefined())
        })
    });
    let g_skx = make_getter(ctx, |this, _, c| {
        let id = extract_node_id(this, c)?;
        with_bridge(c, |b| {
            Ok(JsValue::from(f64::from(
                find_node_any(b, id).map(|n| n.transform.skew.x).unwrap_or(0.0),
            )))
        })
    });
    let s_skx = make_setter(ctx, |this, args, c| {
        let id = extract_node_id(this, c)?;
        let v = args.first().map(|a| a.to_number(c)).transpose()?.unwrap_or(0.0);
        with_bridge_mut(c, |b| {
            ensure_mutations_allowed(b, "node.transform.skewX")?;
            if let Some(n) = find_node_any_mut(b, id) {
                n.transform.skew.x = v as f32;
                b.record_write(id, rona_core::ScriptControlMask::SKEW);
                b.mutations_applied += 1;
            }
            Ok(JsValue::undefined())
        })
    });
    let g_sky = make_getter(ctx, |this, _, c| {
        let id = extract_node_id(this, c)?;
        with_bridge(c, |b| {
            Ok(JsValue::from(f64::from(
                find_node_any(b, id).map(|n| n.transform.skew.y).unwrap_or(0.0),
            )))
        })
    });
    let s_sky = make_setter(ctx, |this, args, c| {
        let id = extract_node_id(this, c)?;
        let v = args.first().map(|a| a.to_number(c)).transpose()?.unwrap_or(0.0);
        with_bridge_mut(c, |b| {
            ensure_mutations_allowed(b, "node.transform.skewY")?;
            if let Some(n) = find_node_any_mut(b, id) {
                n.transform.skew.y = v as f32;
                b.record_write(id, rona_core::ScriptControlMask::SKEW);
                b.mutations_applied += 1;
            }
            Ok(JsValue::undefined())
        })
    });

    let mut init = ObjectInitializer::new(ctx);
    init
        .property(js_string!(NODE_ID_KEY), js_string!(id.to_string()), Attribute::READONLY)
        .accessor(js_string!("scaleX"), Some(g_sx), Some(s_sx), Attribute::all())
        .accessor(js_string!("scaleY"), Some(g_sy), Some(s_sy), Attribute::all())
        .accessor(js_string!("rotation"), Some(g_rot), Some(s_rot), Attribute::all())
        .accessor(js_string!("skewX"), Some(g_skx), Some(s_skx), Attribute::all())
        .accessor(js_string!("skewY"), Some(g_sky), Some(s_sky), Attribute::all())
        ;
    crate::host_ext::attach_transform_extensions(&mut init);
    init.build()
}

fn build_style_proxy(id: Uuid, ctx: &mut Context) -> JsObject {
    let g_op = make_getter(ctx, |this, _, c| {
        let id = extract_node_id(this, c)?;
        with_bridge(c, |b| {
            let v = eval_node_anim_f32(
                b,
                id,
                rona_core::anim::prop::STYLE_OPACITY,
                0,
            )
            .unwrap_or_else(|| find_node_any(b, id).map(|n| n.style.opacity).unwrap_or(1.0));
            Ok(JsValue::from(f64::from(v)))
        })
    });
    let s_op = make_setter(ctx, |this, args, c| {
        let id = extract_node_id(this, c)?;
        let v = args.first().map(|a| a.to_number(c)).transpose()?.unwrap_or(1.0);
        with_bridge_mut(c, |b| {
            ensure_mutations_allowed(b, "node.style.opacity")?;
            if let Some(n) = find_node_any_mut(b, id) {
                n.style.opacity = (v as f32).clamp(0.0, 1.0);
                b.record_write(id, rona_core::ScriptControlMask::STYLE);
                b.mutations_applied += 1;
            }
            Ok(JsValue::undefined())
        })
    });
    let g_fill = make_getter(ctx, |this, _, c| {
        let id = extract_node_id(this, c)?;
        with_bridge(c, |b| {
            let hex = find_node_any(b, id)
                .and_then(|n| n.style.fills.first())
                .map(|f| match f.resolve_paint(&b.eval_ctx.inputs) {
                    Paint::Solid(col) => col.0.clone(),
                    _ => String::new(),
                })
                .unwrap_or_default();
            Ok(JsValue::from(js_string!(hex)))
        })
    });
    let s_fill = make_setter(ctx, |this, args, c| {
        let id = extract_node_id(this, c)?;
        let col = args
            .first()
            .map(|a| a.to_string(c))
            .transpose()?
            .map(|s| s.to_std_string_escaped())
            .unwrap_or_default();
        with_bridge_mut(c, |b| {
            ensure_mutations_allowed(b, "node.style.fill")?;
            if let Some(n) = find_node_any_mut(b, id) {
                let paint = Bindable::Static(Paint::solid(Color::hex(col)));
                if n.style.fills.is_empty() {
                    n.style.fills.push(paint);
                } else {
                    n.style.fills[0] = paint;
                }
                b.mutations_applied += 1;
            }
            Ok(JsValue::undefined())
        })
    });
    let g_rad = make_getter(ctx, |this, _, c| {
        let id = extract_node_id(this, c)?;
        with_bridge(c, |b| {
            let v = find_node_any(b, id)
                .map(|n| n.style.corners.radius[0])
                .unwrap_or(0.0);
            Ok(JsValue::from(f64::from(v)))
        })
    });
    let s_rad = make_setter(ctx, |this, args, c| {
        let id = extract_node_id(this, c)?;
        let v = args.first().map(|a| a.to_number(c)).transpose()?.unwrap_or(0.0);
        with_bridge_mut(c, |b| {
            ensure_mutations_allowed(b, "node.style.radius")?;
            if let Some(n) = find_node_any_mut(b, id) {
                n.style.corners = CornerSpec::all(v.max(0.0) as f32);
                b.mutations_applied += 1;
            }
            Ok(JsValue::undefined())
        })
    });

    let g_blend = make_getter(ctx, |this, _, c| {
        let id = extract_node_id(this, c)?;
        with_bridge(c, |b| {
            let s = find_node_any(b, id)
                .and_then(|n| serde_json::to_value(n.style.blend_mode).ok())
                .and_then(|v| v.as_str().map(ToString::to_string))
                .unwrap_or_else(|| "normal".into());
            Ok(JsValue::from(js_string!(s)))
        })
    });
    let s_blend = make_setter(ctx, |this, args, c| {
        let id = extract_node_id(this, c)?;
        let raw = args.first().map(|a| a.to_string(c)).transpose()?.map(|s| s.to_std_string_escaped()).unwrap_or_default();
        with_bridge_mut(c, |b| {
            ensure_mutations_allowed(b, "node.style.blendMode")?;
            if let Ok(bm) = serde_json::from_value::<BlendMode>(Value::String(raw.to_lowercase())) {
                if let Some(n) = find_node_any_mut(b, id) {
                    n.style.blend_mode = bm;
                    b.mutations_applied += 1;
                }
            }
            Ok(JsValue::undefined())
        })
    });
    let g_clip = make_getter(ctx, |this, _, c| {
        let id = extract_node_id(this, c)?;
        with_bridge(c, |b| {
            Ok(JsValue::from(find_node_any(b, id).map(|n| n.style.clip_content).unwrap_or(false)))
        })
    });
    let s_clip = make_setter(ctx, |this, args, c| {
        let id = extract_node_id(this, c)?;
        let v = args.first().map(|a| a.to_boolean()).unwrap_or(false);
        with_bridge_mut(c, |b| {
            ensure_mutations_allowed(b, "node.style.clipContent")?;
            if let Some(n) = find_node_any_mut(b, id) {
                n.style.clip_content = v;
                b.mutations_applied += 1;
            }
            Ok(JsValue::undefined())
        })
    });
    let g_corners = make_getter(ctx, |this, _, c| {
        let id = extract_node_id(this, c)?;
        let val = with_bridge(c, |b| {
            let r = find_node_any(b, id).map(|n| n.style.corners.radius).unwrap_or([0.0; 4]);
            Ok(json!([r[0], r[1], r[2], r[3]]))
        })?;
        json_to_js(&val, c)
    });
    let s_corners = make_setter(ctx, |this, args, c| {
        let id = extract_node_id(this, c)?;
        let jv = args.first().map(|a| js_to_json(a, c)).transpose()?.unwrap_or(Value::Null);
        with_bridge_mut(c, |b| {
            ensure_mutations_allowed(b, "node.style.corners")?;
            if let Some(n) = find_node_any_mut(b, id) {
                if let Some(num) = jv.as_f64() {
                    n.style.corners = CornerSpec::all(num.max(0.0) as f32);
                    b.mutations_applied += 1;
                } else if let Some(arr) = jv.as_array() {
                    let mut r = [0.0f32; 4];
                    for (i, slot) in r.iter_mut().enumerate() {
                        *slot = arr.get(i).and_then(Value::as_f64).unwrap_or(0.0).max(0.0) as f32;
                    }
                    n.style.corners.radius = r;
                    b.mutations_applied += 1;
                }
            }
            Ok(JsValue::undefined())
        })
    });
    let g_stroke = make_getter(ctx, |this, _, c| {
        let id = extract_node_id(this, c)?;
        with_bridge(c, |b| {
            let hex = find_node_any(b, id)
                .and_then(|n| n.style.strokes.first())
                .map(|st| match st.paint.resolve_paint(&b.eval_ctx.inputs) {
                    Paint::Solid(col) => col.0.clone(),
                    _ => String::new(),
                })
                .unwrap_or_default();
            Ok(JsValue::from(js_string!(hex)))
        })
    });
    let s_stroke = make_setter(ctx, |this, args, c| {
        let id = extract_node_id(this, c)?;
        let col = args.first().map(|a| a.to_string(c)).transpose()?.map(|s| s.to_std_string_escaped()).unwrap_or_default();
        with_bridge_mut(c, |b| {
            ensure_mutations_allowed(b, "node.style.stroke")?;
            if let Some(n) = find_node_any_mut(b, id) {
                if col.trim().is_empty() {
                    n.style.strokes.clear();
                } else if n.style.strokes.is_empty() {
                    n.style.strokes.push(StrokeSpec { paint: Bindable::Static(Paint::solid(Color::hex(col))), width: 2.0, ..Default::default() });
                } else {
                    n.style.strokes[0].paint = Bindable::Static(Paint::solid(Color::hex(col)));
                }
                b.mutations_applied += 1;
            }
            Ok(JsValue::undefined())
        })
    });
    let g_stroke_w = make_getter(ctx, |this, _, c| {
        let id = extract_node_id(this, c)?;
        with_bridge(c, |b| {
            let w = find_node_any(b, id).and_then(|n| n.style.strokes.first()).map(|s| s.width).unwrap_or(0.0);
            Ok(JsValue::from(f64::from(w)))
        })
    });
    let s_stroke_w = make_setter(ctx, |this, args, c| {
        let id = extract_node_id(this, c)?;
        let v = args.first().map(|a| a.to_number(c)).transpose()?.unwrap_or(0.0).max(0.0) as f32;
        with_bridge_mut(c, |b| {
            ensure_mutations_allowed(b, "node.style.strokeWidth")?;
            if let Some(n) = find_node_any_mut(b, id) {
                if n.style.strokes.is_empty() && v > 0.0 {
                    n.style.strokes.push(StrokeSpec { paint: Bindable::Static(Paint::solid(Color::hex("#FFFFFF"))), width: v, ..Default::default() });
                } else if let Some(st) = n.style.strokes.first_mut() {
                    st.width = v;
                }
                b.mutations_applied += 1;
            }
            Ok(JsValue::undefined())
        })
    });
    let g_shadows = make_getter(ctx, |this, _, c| {
        let id = extract_node_id(this, c)?;
        let val = with_bridge(c, |b| {
            let list: Vec<Value> = find_node_any(b, id)
                .map(|n| n.style.shadows.iter().map(|sh| json!({
                    "color": sh.color.fallback().0,
                    "x": sh.offset.x,
                    "y": sh.offset.y,
                    "blur": sh.blur,
                    "spread": sh.spread,
                    "inset": sh.inset,
                })).collect())
                .unwrap_or_default();
            Ok(Value::Array(list))
        })?;
        json_to_js(&val, c)
    });

    let mut init = ObjectInitializer::new(ctx);
    init
        .property(js_string!(NODE_ID_KEY), js_string!(id.to_string()), Attribute::READONLY)
        .accessor(js_string!("opacity"), Some(g_op), Some(s_op), Attribute::all())
        .accessor(js_string!("fill"), Some(g_fill), Some(s_fill), Attribute::all())
        .accessor(js_string!("radius"), Some(g_rad), Some(s_rad), Attribute::all())
        .accessor(js_string!("blendMode"), Some(g_blend), Some(s_blend), Attribute::all())
        .accessor(js_string!("clipContent"), Some(g_clip), Some(s_clip), Attribute::all())
        .accessor(js_string!("corners"), Some(g_corners), Some(s_corners), Attribute::all())
        .accessor(js_string!("stroke"), Some(g_stroke), Some(s_stroke), Attribute::all())
        .accessor(js_string!("strokeWidth"), Some(g_stroke_w), Some(s_stroke_w), Attribute::all())
        .accessor(js_string!("shadows"), Some(g_shadows), None, Attribute::all())
        .function(NativeFunction::from_fn_ptr(style_fn_set_gradient), js_string!("setGradient"), 3)
        .function(NativeFunction::from_fn_ptr(style_fn_set_radial_gradient), js_string!("setRadialGradient"), 3)
        .function(NativeFunction::from_fn_ptr(style_fn_set_shadow), js_string!("setShadow"), 1)
        .function(NativeFunction::from_fn_ptr(style_fn_add_shadow), js_string!("addShadow"), 1)
        .function(NativeFunction::from_fn_ptr(style_fn_clear_shadows), js_string!("clearShadows"), 0)
        ;
    crate::host_ext::attach_style_extensions(&mut init);
    init.build()
}

fn build_timing_proxy(id: Uuid, ctx: &mut Context) -> JsObject {
    let g_start = make_getter(ctx, |this, _, c| {
        let id = extract_node_id(this, c)?;
        with_bridge(c, |b| {
            Ok(JsValue::from(
                find_node_any(b, id).map(|n| n.timing.start).unwrap_or(0.0),
            ))
        })
    });
    let s_start = make_setter(ctx, |this, args, c| {
        let id = extract_node_id(this, c)?;
        let v = args.first().map(|a| a.to_number(c)).transpose()?.unwrap_or(0.0);
        with_bridge_mut(c, |b| {
            ensure_mutations_allowed(b, "node.timing.start")?;
            if let Some(n) = find_node_any_mut(b, id) {
                n.timing.start = v.max(0.0);
                b.mutations_applied += 1;
            }
            Ok(JsValue::undefined())
        })
    });
    let g_dur = make_getter(ctx, |this, _, c| {
        let id = extract_node_id(this, c)?;
        with_bridge(c, |b| {
            match find_node_any(b, id).and_then(|n| n.timing.duration) {
                Some(d) => Ok(JsValue::from(d)),
                None => Ok(JsValue::null()),
            }
        })
    });
    let s_dur = make_setter(ctx, |this, args, c| {
        let id = extract_node_id(this, c)?;
        let val = args.first().cloned().unwrap_or(JsValue::null());
        let dur = if val.is_null() || val.is_undefined() {
            None
        } else {
            Some(val.to_number(c)?.max(0.0))
        };
        with_bridge_mut(c, |b| {
            ensure_mutations_allowed(b, "node.timing.duration")?;
            if let Some(n) = find_node_any_mut(b, id) {
                n.timing.duration = dur;
                b.mutations_applied += 1;
            }
            Ok(JsValue::undefined())
        })
    });

    ObjectInitializer::new(ctx)
        .property(js_string!(NODE_ID_KEY), js_string!(id.to_string()), Attribute::READONLY)
        .accessor(js_string!("start"), Some(g_start), Some(s_start), Attribute::all())
        .accessor(js_string!("duration"), Some(g_dur), Some(s_dur), Attribute::all())
        .build()
}

fn build_audio_proxy(id: Uuid, ctx: &mut Context) -> JsObject {
    let g_muted = make_getter(ctx, |this, _, c| {
        let id = extract_node_id(this, c)?;
        with_bridge(c, |b| {
            Ok(JsValue::from(
                find_node_any(b, id).map(|n| n.audio.muted).unwrap_or(false),
            ))
        })
    });
    let s_muted = make_setter(ctx, |this, args, c| {
        let id = extract_node_id(this, c)?;
        let v = args.first().map(|a| a.to_boolean()).unwrap_or(false);
        with_bridge_mut(c, |b| {
            ensure_mutations_allowed(b, "node.audio.muted")?;
            if let Some(n) = find_node_any_mut(b, id) {
                n.audio.muted = v;
                b.mutations_applied += 1;
            }
            Ok(JsValue::undefined())
        })
    });
    let g_vol = make_getter(ctx, |this, _, c| {
        let id = extract_node_id(this, c)?;
        with_bridge(c, |b| {
            Ok(JsValue::from(f64::from(
                find_node_any(b, id).map(|n| n.audio.volume).unwrap_or(1.0),
            )))
        })
    });
    let s_vol = make_setter(ctx, |this, args, c| {
        let id = extract_node_id(this, c)?;
        let v = args.first().map(|a| a.to_number(c)).transpose()?.unwrap_or(1.0);
        with_bridge_mut(c, |b| {
            ensure_mutations_allowed(b, "node.audio.volume")?;
            if let Some(n) = find_node_any_mut(b, id) {
                n.audio.volume = (v as f32).clamp(0.0, 4.0);
                b.mutations_applied += 1;
            }
            Ok(JsValue::undefined())
        })
    });

    let g_pan = make_getter(ctx, |this, _, c| {
        let id = extract_node_id(this, c)?;
        with_bridge(c, |b| Ok(JsValue::from(f64::from(find_node_any(b, id).map(|n| n.audio.pan).unwrap_or(0.0)))))
    });
    let s_pan = make_setter(ctx, |this, args, c| {
        let id = extract_node_id(this, c)?;
        let v = args.first().map(|a| a.to_number(c)).transpose()?.unwrap_or(0.0);
        with_bridge_mut(c, |b| {
            ensure_mutations_allowed(b, "node.audio.pan")?;
            if let Some(n) = find_node_any_mut(b, id) {
                n.audio.pan = (v as f32).clamp(-1.0, 1.0);
                b.mutations_applied += 1;
            }
            Ok(JsValue::undefined())
        })
    });
    let g_fi = make_getter(ctx, |this, _, c| {
        let id = extract_node_id(this, c)?;
        with_bridge(c, |b| Ok(JsValue::from(find_node_any(b, id).map(|n| n.audio.fade.in_sec).unwrap_or(0.0))))
    });
    let s_fi = make_setter(ctx, |this, args, c| {
        let id = extract_node_id(this, c)?;
        let v = args.first().map(|a| a.to_number(c)).transpose()?.unwrap_or(0.0).max(0.0);
        with_bridge_mut(c, |b| {
            ensure_mutations_allowed(b, "node.audio.fadeIn")?;
            if let Some(n) = find_node_any_mut(b, id) {
                n.audio.fade.in_sec = v;
                b.mutations_applied += 1;
            }
            Ok(JsValue::undefined())
        })
    });
    let g_fo = make_getter(ctx, |this, _, c| {
        let id = extract_node_id(this, c)?;
        with_bridge(c, |b| Ok(JsValue::from(find_node_any(b, id).map(|n| n.audio.fade.out_sec).unwrap_or(0.0))))
    });
    let s_fo = make_setter(ctx, |this, args, c| {
        let id = extract_node_id(this, c)?;
        let v = args.first().map(|a| a.to_number(c)).transpose()?.unwrap_or(0.0).max(0.0);
        with_bridge_mut(c, |b| {
            ensure_mutations_allowed(b, "node.audio.fadeOut")?;
            if let Some(n) = find_node_any_mut(b, id) {
                n.audio.fade.out_sec = v;
                b.mutations_applied += 1;
            }
            Ok(JsValue::undefined())
        })
    });

    ObjectInitializer::new(ctx)
        .property(js_string!(NODE_ID_KEY), js_string!(id.to_string()), Attribute::READONLY)
        .accessor(js_string!("muted"), Some(g_muted), Some(s_muted), Attribute::all())
        .accessor(js_string!("volume"), Some(g_vol), Some(s_vol), Attribute::all())
        .accessor(js_string!("pan"), Some(g_pan), Some(s_pan), Attribute::all())
        .accessor(js_string!("fadeIn"), Some(g_fi), Some(s_fi), Attribute::all())
        .accessor(js_string!("fadeOut"), Some(g_fo), Some(s_fo), Attribute::all())
        .build()
}

// ============================================================================
// Proxy Utama `SceneNode` (DOM-style Element)
// ============================================================================

pub(crate) fn build_node_proxy(id: Uuid, ctx: &mut Context) -> JsObject {
    let g_id = make_getter(ctx, |this, _, c| {
        let id = extract_node_id(this, c)?;
        Ok(JsValue::from(js_string!(id.to_string())))
    });
    let g_name = make_getter(ctx, |this, _, c| {
        let id = extract_node_id(this, c)?;
        with_bridge(c, |b| {
            let s = find_node_any(b, id).map(|n| n.name.clone()).unwrap_or_default();
            Ok(JsValue::from(js_string!(s)))
        })
    });
    let s_name = make_setter(ctx, |this, args, c| {
        let id = extract_node_id(this, c)?;
        let s = args
            .first()
            .map(|a| a.to_string(c))
            .transpose()?
            .map(|x| x.to_std_string_escaped())
            .unwrap_or_default();
        with_bridge_mut(c, |b| {
            ensure_mutations_allowed(b, "node.name")?;
            if let Some(n) = find_node_any_mut(b, id) {
                n.name = s;
                b.mutations_applied += 1;
            }
            Ok(JsValue::undefined())
        })
    });
    let g_role = make_getter(ctx, |this, _, c| {
        let id = extract_node_id(this, c)?;
        with_bridge(c, |b| {
            match find_node_any(b, id).and_then(|n| n.role.clone()) {
                Some(r) => Ok(JsValue::from(js_string!(r))),
                None => Ok(JsValue::null()),
            }
        })
    });
    let s_role = make_setter(ctx, |this, args, c| {
        let id = extract_node_id(this, c)?;
        let val = args.first().cloned().unwrap_or(JsValue::null());
        let role = if val.is_null() || val.is_undefined() {
            None
        } else {
            Some(val.to_string(c)?.to_std_string_escaped())
        };
        with_bridge_mut(c, |b| {
            ensure_mutations_allowed(b, "node.role")?;
            if let Some(n) = find_node_any_mut(b, id) {
                n.role = role;
                b.mutations_applied += 1;
            }
            Ok(JsValue::undefined())
        })
    });
    let g_type = make_getter(ctx, |this, _, c| {
        let id = extract_node_id(this, c)?;
        with_bridge(c, |b| {
            let t = find_node_any(b, id).map(node_type_tag).unwrap_or("empty");
            Ok(JsValue::from(js_string!(t)))
        })
    });
    let g_vis = make_getter(ctx, |this, _, c| {
        let id = extract_node_id(this, c)?;
        with_bridge(c, |b| {
            Ok(JsValue::from(
                find_node_any(b, id).map(|n| n.visible).unwrap_or(false),
            ))
        })
    });
    let s_vis = make_setter(ctx, |this, args, c| {
        let id = extract_node_id(this, c)?;
        let v = args.first().map(|a| a.to_boolean()).unwrap_or(true);
        with_bridge_mut(c, |b| {
            ensure_mutations_allowed(b, "node.visible")?;
            if let Some(n) = find_node_any_mut(b, id) {
                n.visible = v;
                b.mutations_applied += 1;
            }
            Ok(JsValue::undefined())
        })
    });
    let g_locked = make_getter(ctx, |this, _, c| {
        let id = extract_node_id(this, c)?;
        with_bridge(c, |b| {
            Ok(JsValue::from(
                find_node_any(b, id).map(|n| n.locked).unwrap_or(false),
            ))
        })
    });
    let s_locked = make_setter(ctx, |this, args, c| {
        let id = extract_node_id(this, c)?;
        let v = args.first().map(|a| a.to_boolean()).unwrap_or(false);
        with_bridge_mut(c, |b| {
            ensure_mutations_allowed(b, "node.locked")?;
            if let Some(n) = find_node_any_mut(b, id) {
                n.locked = v;
                b.mutations_applied += 1;
            }
            Ok(JsValue::undefined())
        })
    });
    let g_x = make_getter(ctx, |this, _, c| {
        let id = extract_node_id(this, c)?;
        with_bridge_mut(c, |b| {
            b.record_read(id, rona_core::ScriptControlMask::POS_X);
            let v = eval_node_anim_f32(
                b,
                id,
                rona_core::anim::prop::FRAME_X,
                rona_core::ScriptControlMask::POS_X,
            )
            .unwrap_or_else(|| {
                find_node_any(b, id)
                    .map(|n| n.frame.x.resolve(b.scene.width as f32).unwrap_or(0.0))
                    .unwrap_or(0.0)
            });
            Ok(JsValue::from(f64::from(v)))
        })
    });
    let s_x = make_setter(ctx, |this, args, c| {
        let id = extract_node_id(this, c)?;
        let v = args.first().map(|a| a.to_number(c)).transpose()?.unwrap_or(0.0);
        with_bridge_mut(c, |b| {
            ensure_mutations_allowed(b, "node.x")?;
            if let Some(n) = find_node_any_mut(b, id) {
                n.frame.x = Length::Px(v as f32);
                b.record_write(id, rona_core::ScriptControlMask::POS_X);
                b.mutations_applied += 1;
            }
            Ok(JsValue::undefined())
        })
    });
    let g_y = make_getter(ctx, |this, _, c| {
        let id = extract_node_id(this, c)?;
        with_bridge_mut(c, |b| {
            b.record_read(id, rona_core::ScriptControlMask::POS_Y);
            let v = eval_node_anim_f32(
                b,
                id,
                rona_core::anim::prop::FRAME_Y,
                rona_core::ScriptControlMask::POS_Y,
            )
            .unwrap_or_else(|| {
                find_node_any(b, id)
                    .map(|n| n.frame.y.resolve(b.scene.height as f32).unwrap_or(0.0))
                    .unwrap_or(0.0)
            });
            Ok(JsValue::from(f64::from(v)))
        })
    });
    let s_y = make_setter(ctx, |this, args, c| {
        let id = extract_node_id(this, c)?;
        let v = args.first().map(|a| a.to_number(c)).transpose()?.unwrap_or(0.0);
        with_bridge_mut(c, |b| {
            ensure_mutations_allowed(b, "node.y")?;
            if let Some(n) = find_node_any_mut(b, id) {
                n.frame.y = Length::Px(v as f32);
                b.record_write(id, rona_core::ScriptControlMask::POS_Y);
                b.mutations_applied += 1;
            }
            Ok(JsValue::undefined())
        })
    });
    let g_w = make_getter(ctx, |this, _, c| {
        let id = extract_node_id(this, c)?;
        with_bridge(c, |b| {
            let v = eval_node_anim_f32(
                b,
                id,
                rona_core::anim::prop::FRAME_WIDTH,
                rona_core::ScriptControlMask::WIDTH,
            )
            .unwrap_or_else(|| {
                find_node_any(b, id)
                    .map(|n| n.frame.width.resolve(b.scene.width as f32, 0.0))
                    .unwrap_or(0.0)
            });
            Ok(JsValue::from(f64::from(v)))
        })
    });
    let s_w = make_setter(ctx, |this, args, c| {
        let id = extract_node_id(this, c)?;
        let v = args.first().map(|a| a.to_number(c)).transpose()?.unwrap_or(0.0);
        with_bridge_mut(c, |b| {
            ensure_mutations_allowed(b, "node.width")?;
            if let Some(n) = find_node_any_mut(b, id) {
                n.frame.width = SizeSpec::px(v.max(0.0) as f32);
                b.record_write(id, rona_core::ScriptControlMask::WIDTH);
                b.mutations_applied += 1;
            }
            Ok(JsValue::undefined())
        })
    });
    let g_h = make_getter(ctx, |this, _, c| {
        let id = extract_node_id(this, c)?;
        with_bridge(c, |b| {
            let v = eval_node_anim_f32(
                b,
                id,
                rona_core::anim::prop::FRAME_HEIGHT,
                rona_core::ScriptControlMask::HEIGHT,
            )
            .unwrap_or_else(|| {
                find_node_any(b, id)
                    .map(|n| n.frame.height.resolve(b.scene.height as f32, 0.0))
                    .unwrap_or(0.0)
            });
            Ok(JsValue::from(f64::from(v)))
        })
    });
    let s_h = make_setter(ctx, |this, args, c| {
        let id = extract_node_id(this, c)?;
        let v = args.first().map(|a| a.to_number(c)).transpose()?.unwrap_or(0.0);
        with_bridge_mut(c, |b| {
            ensure_mutations_allowed(b, "node.height")?;
            if let Some(n) = find_node_any_mut(b, id) {
                n.frame.height = SizeSpec::px(v.max(0.0) as f32);
                b.record_write(id, rona_core::ScriptControlMask::HEIGHT);
                b.mutations_applied += 1;
            }
            Ok(JsValue::undefined())
        })
    });
    let g_z = make_getter(ctx, |this, _, c| {
        let id = extract_node_id(this, c)?;
        with_bridge(c, |b| {
            Ok(JsValue::from(
                find_node_any(b, id).map(|n| n.frame.z).unwrap_or(0),
            ))
        })
    });
    let s_z = make_setter(ctx, |this, args, c| {
        let id = extract_node_id(this, c)?;
        let v = args.first().map(|a| a.to_number(c)).transpose()?.unwrap_or(0.0);
        with_bridge_mut(c, |b| {
            ensure_mutations_allowed(b, "node.z")?;
            if let Some(n) = find_node_any_mut(b, id) {
                n.frame.z = v.round() as i32;
                b.record_write(id, rona_core::ScriptControlMask::Z);
                b.mutations_applied += 1;
            }
            Ok(JsValue::undefined())
        })
    });
    let g_rot = make_getter(ctx, |this, _, c| {
        let id = extract_node_id(this, c)?;
        with_bridge_mut(c, |b| {
            b.record_read(id, rona_core::ScriptControlMask::ROTATION);
            let v = eval_node_anim_f32(
                b,
                id,
                rona_core::anim::prop::TRANSFORM_ROTATION,
                rona_core::ScriptControlMask::ROTATION,
            )
            .unwrap_or_else(|| find_node_any(b, id).map(|n| n.transform.rotation).unwrap_or(0.0));
            Ok(JsValue::from(f64::from(v)))
        })
    });
    let s_rot = make_setter(ctx, |this, args, c| {
        let id = extract_node_id(this, c)?;
        let v = args.first().map(|a| a.to_number(c)).transpose()?.unwrap_or(0.0);
        with_bridge_mut(c, |b| {
            ensure_mutations_allowed(b, "node.rotation")?;
            if let Some(n) = find_node_any_mut(b, id) {
                n.transform.rotation = v as f32;
                b.record_write(id, rona_core::ScriptControlMask::ROTATION);
                b.mutations_applied += 1;
            }
            Ok(JsValue::undefined())
        })
    });
    let g_scale = make_getter(ctx, |this, _, c| {
        let id = extract_node_id(this, c)?;
        with_bridge_mut(c, |b| {
            b.record_read(id, rona_core::ScriptControlMask::SCALE_X);
            let v = eval_node_anim_f32(
                b,
                id,
                rona_core::anim::prop::TRANSFORM_SCALE_X,
                rona_core::ScriptControlMask::SCALE_X,
            )
            .unwrap_or_else(|| find_node_any(b, id).map(|n| n.transform.scale.x).unwrap_or(1.0));
            Ok(JsValue::from(f64::from(v)))
        })
    });
    let s_scale = make_setter(ctx, |this, args, c| {
        let id = extract_node_id(this, c)?;
        let v = args.first().map(|a| a.to_number(c)).transpose()?.unwrap_or(1.0);
        with_bridge_mut(c, |b| {
            ensure_mutations_allowed(b, "node.scale")?;
            if let Some(n) = find_node_any_mut(b, id) {
                n.transform.scale.x = v as f32;
                n.transform.scale.y = v as f32;
                b.record_write(id, rona_core::ScriptControlMask::SCALE_Y);
                b.mutations_applied += 1;
            }
            Ok(JsValue::undefined())
        })
    });
    let g_op = make_getter(ctx, |this, _, c| {
        let id = extract_node_id(this, c)?;
        with_bridge(c, |b| {
            let v = eval_node_anim_f32(
                b,
                id,
                rona_core::anim::prop::STYLE_OPACITY,
                0,
            )
            .unwrap_or_else(|| find_node_any(b, id).map(|n| n.style.opacity).unwrap_or(1.0));
            Ok(JsValue::from(f64::from(v)))
        })
    });
    let s_op = make_setter(ctx, |this, args, c| {
        let id = extract_node_id(this, c)?;
        let v = args.first().map(|a| a.to_number(c)).transpose()?.unwrap_or(1.0);
        with_bridge_mut(c, |b| {
            ensure_mutations_allowed(b, "node.opacity")?;
            if let Some(n) = find_node_any_mut(b, id) {
                n.style.opacity = (v as f32).clamp(0.0, 1.0);
                b.record_write(id, rona_core::ScriptControlMask::STYLE);
                b.mutations_applied += 1;
            }
            Ok(JsValue::undefined())
        })
    });
    let g_text = make_getter(ctx, |this, _, c| {
        let id = extract_node_id(this, c)?;
        with_bridge(c, |b| {
            let txt = find_node_any(b, id)
                .map(get_node_plain_text)
                .unwrap_or_default();
            Ok(JsValue::from(js_string!(txt)))
        })
    });
    let s_text = make_setter(ctx, |this, args, c| {
        let id = extract_node_id(this, c)?;
        let txt = args
            .first()
            .map(|a| a.to_string(c))
            .transpose()?
            .map(|s| s.to_std_string_escaped())
            .unwrap_or_default();
        with_bridge_mut(c, |b| {
            ensure_mutations_allowed(b, "node.text")?;
            if let Some(n) = find_node_any_mut(b, id) {
                set_node_plain_text(n, &txt);
                b.record_write(id, rona_core::ScriptControlMask::TEXT);
                b.mutations_applied += 1;
            }
            Ok(JsValue::undefined())
        })
    });

    // Traversal getters: parent, children, firstChild, lastChild, nextSibling, prevSibling
    let g_parent = make_getter(ctx, |this, _, c| {
        let id = extract_node_id(this, c)?;
        let parent_id = with_bridge(c, |b| {
            let mut path = Vec::new();
            if find_ancestor_path(&b.scene.root, id, &mut path) && path.len() >= 2 {
                Ok(Some(path[path.len() - 2].id))
            } else {
                Ok(None)
            }
        })?;
        Ok(match parent_id {
            Some(pid) => JsValue::from(build_node_proxy(pid, c)),
            None => JsValue::null(),
        })
    });
    let g_children = make_getter(ctx, |this, _, c| {
        let id = extract_node_id(this, c)?;
        let child_ids = with_bridge(c, |b| {
            Ok(find_node_any(b, id)
                .map(|n| n.children.iter().map(|ch| ch.id).collect::<Vec<_>>())
                .unwrap_or_default())
        })?;
        let arr = JsArray::new(c);
        for cid in child_ids {
            arr.push(build_node_proxy(cid, c), c)?;
        }
        Ok(arr.into())
    });
    let g_first = make_getter(ctx, |this, _, c| {
        let id = extract_node_id(this, c)?;
        let cid = with_bridge(c, |b| {
            Ok(find_node_any(b, id).and_then(|n| n.children.first().map(|ch| ch.id)))
        })?;
        Ok(match cid {
            Some(x) => JsValue::from(build_node_proxy(x, c)),
            None => JsValue::null(),
        })
    });
    let g_last = make_getter(ctx, |this, _, c| {
        let id = extract_node_id(this, c)?;
        let cid = with_bridge(c, |b| {
            Ok(find_node_any(b, id).and_then(|n| n.children.last().map(|ch| ch.id)))
        })?;
        Ok(match cid {
            Some(x) => JsValue::from(build_node_proxy(x, c)),
            None => JsValue::null(),
        })
    });
    let g_next = make_getter(ctx, |this, _, c| {
        let id = extract_node_id(this, c)?;
        let sid = with_bridge(c, |b| {
            let mut path = Vec::new();
            if find_ancestor_path(&b.scene.root, id, &mut path) && path.len() >= 2 {
                let parent = path[path.len() - 2];
                if let Some(pos) = parent.children.iter().position(|ch| ch.id == id) {
                    return Ok(parent.children.get(pos + 1).map(|ch| ch.id));
                }
            }
            Ok(None)
        })?;
        Ok(match sid {
            Some(x) => JsValue::from(build_node_proxy(x, c)),
            None => JsValue::null(),
        })
    });
    let g_prev = make_getter(ctx, |this, _, c| {
        let id = extract_node_id(this, c)?;
        let sid = with_bridge(c, |b| {
            let mut path = Vec::new();
            if find_ancestor_path(&b.scene.root, id, &mut path) && path.len() >= 2 {
                let parent = path[path.len() - 2];
                if let Some(pos) = parent.children.iter().position(|ch| ch.id == id) {
                    if pos > 0 {
                        return Ok(Some(parent.children[pos - 1].id));
                    }
                }
            }
            Ok(None)
        })?;
        Ok(match sid {
            Some(x) => JsValue::from(build_node_proxy(x, c)),
            None => JsValue::null(),
        })
    });
    let g_dataset = make_getter(ctx, |this, _, c| {
        let id = extract_node_id(this, c)?;
        let map_val = with_bridge(c, |b| {
            let mut m = Map::new();
            if let Some(n) = find_node_any(b, id) {
                for (k, v) in &n.extras {
                    m.insert(k.clone(), v.clone());
                }
            }
            Ok(Value::Object(m))
        })?;
        json_to_js(&map_val, c)
    });

    let g_script = make_getter(ctx, |this, _, c| {
        let id = extract_node_id(this, c)?;
        with_bridge(c, |b| {
            Ok(find_node_any(b, id)
                .and_then(|n| n.script.as_deref())
                .map(|s| JsValue::from(js_string!(s)))
                .unwrap_or_else(JsValue::null))
        })
    });
    let s_script = make_setter(ctx, |this, args, c| {
        let id = extract_node_id(this, c)?;
        let val = args.first().cloned().unwrap_or_else(JsValue::undefined);
        let next = if val.is_null() || val.is_undefined() {
            None
        } else {
            let s = val.to_string(c)?.to_std_string_escaped();
            if s.trim().is_empty() { None } else { Some(s) }
        };
        with_bridge_mut(c, |b| {
            ensure_mutations_allowed(b, "node.script")?;
            if let Some(n) = find_node_any_mut(b, id) {
                n.script = next;
                b.mutations_applied += 1;
            }
            Ok(JsValue::undefined())
        })
    });

    // Sub-proxies
    let frame_obj = build_frame_proxy(id, ctx);
    let transform_obj = build_transform_proxy(id, ctx);
    let style_obj = build_style_proxy(id, ctx);
    let timing_obj = build_timing_proxy(id, ctx);
    let audio_obj = build_audio_proxy(id, ctx);
    let text_style_obj = build_text_style_proxy(id, ctx);
    let media_obj = build_media_proxy(id, ctx);
    let path_obj = build_path_proxy(id, ctx);
    let anim_obj = build_anim_proxy(id, ctx);
    let morph_obj = crate::host_ext::build_morph_proxy(id, ctx);
    let shape_obj = crate::host_ext::build_shape_proxy(id, ctx);
    let layout_obj = crate::host_ext::build_layout_proxy(id, ctx);
    let transition_obj = crate::host_ext::build_transition_proxy(id, ctx);

    ObjectInitializer::new(ctx)
        .property(js_string!(NODE_ID_KEY), js_string!(id.to_string()), Attribute::READONLY)
        .property(js_string!(NODE_PROXY_MARKER), true, Attribute::READONLY)
        .accessor(js_string!("id"), Some(g_id), None, Attribute::all())
        .accessor(js_string!("name"), Some(g_name), Some(s_name), Attribute::all())
        .accessor(js_string!("role"), Some(g_role), Some(s_role), Attribute::all())
        .accessor(js_string!("type"), Some(g_type), None, Attribute::all())
        .accessor(js_string!("visible"), Some(g_vis), Some(s_vis), Attribute::all())
        .accessor(js_string!("locked"), Some(g_locked), Some(s_locked), Attribute::all())
        .accessor(js_string!("x"), Some(g_x), Some(s_x), Attribute::all())
        .accessor(js_string!("y"), Some(g_y), Some(s_y), Attribute::all())
        .accessor(js_string!("width"), Some(g_w), Some(s_w), Attribute::all())
        .accessor(js_string!("height"), Some(g_h), Some(s_h), Attribute::all())
        .accessor(js_string!("z"), Some(g_z), Some(s_z), Attribute::all())
        .accessor(js_string!("rotation"), Some(g_rot), Some(s_rot), Attribute::all())
        .accessor(js_string!("scale"), Some(g_scale), Some(s_scale), Attribute::all())
        .accessor(js_string!("opacity"), Some(g_op), Some(s_op), Attribute::all())
        .accessor(js_string!("text"), Some(g_text), Some(s_text), Attribute::all())
        .accessor(js_string!("parent"), Some(g_parent), None, Attribute::all())
        .accessor(js_string!("children"), Some(g_children), None, Attribute::all())
        .accessor(js_string!("firstChild"), Some(g_first), None, Attribute::all())
        .accessor(js_string!("lastChild"), Some(g_last), None, Attribute::all())
        .accessor(js_string!("nextSibling"), Some(g_next), None, Attribute::all())
        .accessor(js_string!("prevSibling"), Some(g_prev), None, Attribute::all())
        .accessor(js_string!("dataset"), Some(g_dataset), None, Attribute::all())
        .accessor(js_string!("script"), Some(g_script), Some(s_script), Attribute::all())
        .property(js_string!("frame"), frame_obj, Attribute::READONLY)
        .property(js_string!("transform"), transform_obj, Attribute::READONLY)
        .property(js_string!("style"), style_obj, Attribute::READONLY)
        .property(js_string!("timing"), timing_obj, Attribute::READONLY)
        .property(js_string!("audio"), audio_obj, Attribute::READONLY)
        .property(js_string!("textStyle"), text_style_obj, Attribute::READONLY)
        .property(js_string!("media"), media_obj, Attribute::READONLY)
        .property(js_string!("path"), path_obj, Attribute::READONLY)
        .property(js_string!("anim"), anim_obj, Attribute::READONLY)
        .property(js_string!("morph"), morph_obj, Attribute::READONLY)
        .property(js_string!("shape"), shape_obj, Attribute::READONLY)
        .property(js_string!("layout"), layout_obj, Attribute::READONLY)
        .property(js_string!("transition"), transition_obj, Attribute::READONLY)
        .function(NativeFunction::from_fn_ptr(node_fn_query_selector), js_string!("querySelector"), 1)
        .function(NativeFunction::from_fn_ptr(node_fn_query_selector_all), js_string!("querySelectorAll"), 1)
        .function(NativeFunction::from_fn_ptr(node_fn_closest), js_string!("closest"), 1)
        .function(NativeFunction::from_fn_ptr(node_fn_append), js_string!("append"), 1)
        .function(NativeFunction::from_fn_ptr(node_fn_prepend), js_string!("prepend"), 1)
        .function(NativeFunction::from_fn_ptr(node_fn_insert_before), js_string!("insertBefore"), 2)
        .function(NativeFunction::from_fn_ptr(node_fn_remove), js_string!("remove"), 0)
        .function(NativeFunction::from_fn_ptr(node_fn_clone), js_string!("clone"), 1)
        .function(NativeFunction::from_fn_ptr(node_fn_set), js_string!("set"), 1)
        .function(NativeFunction::from_fn_ptr(node_fn_get_bounds), js_string!("getBounds"), 0)
        .function(NativeFunction::from_fn_ptr(node_fn_get_data), js_string!("getData"), 1)
        .function(NativeFunction::from_fn_ptr(node_fn_set_data), js_string!("setData"), 2)
        .function(NativeFunction::from_fn_ptr(node_fn_define_input), js_string!("defineInput"), 2)
        .function(NativeFunction::from_fn_ptr(node_fn_add_effect), js_string!("addEffect"), 3)
        .function(NativeFunction::from_fn_ptr(node_fn_get_effects), js_string!("getEffects"), 0)
        .function(NativeFunction::from_fn_ptr(node_fn_set_effect_param), js_string!("setEffectParam"), 3)
        .function(NativeFunction::from_fn_ptr(node_fn_remove_effect), js_string!("removeEffect"), 1)
        .function(NativeFunction::from_fn_ptr(crate::host_ext::node_fn_set_shader), js_string!("setShader"), 1)
        .build()
}

// --- Metode SceneNode ---

fn node_fn_query_selector(this: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let id = extract_node_id(this, ctx)?;
    let sel = args
        .first()
        .map(|a| a.to_string(ctx))
        .transpose()?
        .map(|s| s.to_std_string_escaped())
        .unwrap_or_default();
    let found = with_bridge(ctx, |b| {
        Ok(find_node_any(b, id).and_then(|n| query_selector(n, &sel)))
    })?;
    Ok(match found {
        Some(fid) => JsValue::from(build_node_proxy(fid, ctx)),
        None => JsValue::null(),
    })
}

fn node_fn_query_selector_all(
    this: &JsValue,
    args: &[JsValue],
    ctx: &mut Context,
) -> JsResult<JsValue> {
    let id = extract_node_id(this, ctx)?;
    let sel = args
        .first()
        .map(|a| a.to_string(ctx))
        .transpose()?
        .map(|s| s.to_std_string_escaped())
        .unwrap_or_default();
    let ids = with_bridge(ctx, |b| {
        Ok(find_node_any(b, id)
            .map(|n| query_selector_all(n, &sel))
            .unwrap_or_default())
    })?;
    let arr = JsArray::new(ctx);
    for fid in ids {
        arr.push(build_node_proxy(fid, ctx), ctx)?;
    }
    Ok(arr.into())
}

fn node_fn_closest(this: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let id = extract_node_id(this, ctx)?;
    let sel = args
        .first()
        .map(|a| a.to_string(ctx))
        .transpose()?
        .map(|s| s.to_std_string_escaped())
        .unwrap_or_default();
    let found = with_bridge(ctx, |b| Ok(closest_ancestor(&b.scene.root, id, &sel)))?;
    Ok(match found {
        Some(fid) => JsValue::from(build_node_proxy(fid, ctx)),
        None => JsValue::null(),
    })
}

fn node_fn_append(this: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let parent_id = extract_node_id(this, ctx)?;
    let mut child_ids = Vec::with_capacity(args.len());
    for a in args {
        child_ids.push(extract_node_id(a, ctx)?);
    }
    with_bridge_mut(ctx, |b| {
        ensure_mutations_allowed(b, "node.append")?;
        for cid in child_ids {
            if cid == parent_id {
                continue;
            }
            if let Some(child_node) = take_node_for_reparent(b, cid) {
                if let Some(parent) = find_node_any_mut(b, parent_id) {
                    parent.children.push(child_node);
                    b.mutations_applied += 1;
                }
            }
        }
        Ok(JsValue::undefined())
    })
}

fn node_fn_prepend(this: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let parent_id = extract_node_id(this, ctx)?;
    let mut child_ids = Vec::with_capacity(args.len());
    for a in args {
        child_ids.push(extract_node_id(a, ctx)?);
    }
    with_bridge_mut(ctx, |b| {
        ensure_mutations_allowed(b, "node.prepend")?;
        for cid in child_ids.into_iter().rev() {
            if cid == parent_id {
                continue;
            }
            if let Some(child_node) = take_node_for_reparent(b, cid) {
                if let Some(parent) = find_node_any_mut(b, parent_id) {
                    parent.children.insert(0, child_node);
                    b.mutations_applied += 1;
                }
            }
        }
        Ok(JsValue::undefined())
    })
}

fn node_fn_insert_before(
    this: &JsValue,
    args: &[JsValue],
    ctx: &mut Context,
) -> JsResult<JsValue> {
    let parent_id = extract_node_id(this, ctx)?;
    let new_id = extract_node_id(args.first().unwrap_or(&JsValue::undefined()), ctx)?;
    let ref_id = args
        .get(1)
        .filter(|v| !v.is_null() && !v.is_undefined())
        .map(|v| extract_node_id(v, ctx))
        .transpose()?;
    with_bridge_mut(ctx, |b| {
        ensure_mutations_allowed(b, "node.insertBefore")?;
        if new_id == parent_id {
            return Ok(JsValue::undefined());
        }
        if let Some(new_node) = take_node_for_reparent(b, new_id) {
            if let Some(parent) = find_node_any_mut(b, parent_id) {
                if let Some(rid) = ref_id {
                    if let Some(pos) = parent.children.iter().position(|c| c.id == rid) {
                        parent.children.insert(pos, new_node);
                    } else {
                        parent.children.push(new_node);
                    }
                } else {
                    parent.children.push(new_node);
                }
                b.mutations_applied += 1;
            }
        }
        Ok(JsValue::undefined())
    })
}

fn node_fn_remove(this: &JsValue, _args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let id = extract_node_id(this, ctx)?;
    with_bridge_mut(ctx, |b| {
        ensure_mutations_allowed(b, "node.remove")?;
        if id == b.scene.root.id {
            return Ok(JsValue::from(false));
        }
        let removed = b.detached_nodes.remove(&id).is_some()
            || detach_node_from_tree(&mut b.scene.root, id).is_some();
        if removed {
            b.mutations_applied += 1;
        }
        Ok(JsValue::from(removed))
    })
}

fn node_fn_clone(this: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let id = extract_node_id(this, ctx)?;
    let deep = args.first().map(|a| a.to_boolean()).unwrap_or(true);
    let cloned_id = with_bridge_mut(ctx, |b| {
        ensure_mutations_allowed(b, "node.clone")?;
        if b.created_nodes_count >= MAX_CREATED_NODES_PER_EVAL {
            return Err(err_msg("Batas maksimum pembuatan node per evaluasi tercapai"));
        }
        let src = find_node_any(b, id)
            .ok_or_else(|| err_msg("Node yang akan di-clone tidak ditemukan"))?
            .clone();
        let cloned = clone_node_with_new_ids(&src, deep);
        let new_id = cloned.id;
        b.detached_nodes.insert(new_id, cloned);
        b.created_nodes_count += 1;
        b.mutations_applied += 1;
        Ok(new_id)
    })?;
    Ok(JsValue::from(build_node_proxy(cloned_id, ctx)))
}


/// Applies nested JS object sections (`frame`, `transform`, `style`, `textStyle`,
/// `media`, `path`, `audio`, `timing`) directly onto a SceneNode proxy using
/// standard JS property assignment so `node.set({ style: {...}, textStyle: {...} })`
/// and `scene.createNode(type, { ... })` automatically stay in 100% parity with
/// every sub-proxy getter/setter.
fn apply_nested_js_patch(
    proxy_obj: &JsObject,
    patch_obj: &JsObject,
    ctx: &mut Context,
) -> JsResult<()> {
    const SUB_SECTIONS: &[&str] = &[
        "frame",
        "transform",
        "style",
        "textStyle",
        "media",
        "path",
        "audio",
        "timing",
        "morph",
        "shape",
        "layout",
        "transition",
    ];
    for &section in SUB_SECTIONS {
        let sec_key = js_string!(section);
        let patch_val = patch_obj.get(sec_key.clone(), ctx)?;
        if let Some(patch_sub) = patch_val.as_object() {
            let target_val = proxy_obj.get(sec_key, ctx)?;
            if let Some(target_sub) = target_val.as_object() {
                let keys = patch_sub.own_property_keys(ctx)?;
                for k in keys {
                    let v = patch_sub.get(k.clone(), ctx)?;
                    target_sub.set(k, v, false, ctx)?;
                }
            }
        }
    }
    Ok(())
}

fn node_fn_set(this: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let id = extract_node_id(this, ctx)?;
    let undef = JsValue::undefined();
    let arg0 = args.first().unwrap_or(&undef);
    let patch_val = js_to_json(arg0, ctx)?;
    let Some(map) = patch_val.as_object() else {
        return Err(err_msg("node.set({...}) membutuhkan objek"));
    };
    with_bridge_mut(ctx, |b| {
        ensure_mutations_allowed(b, "node.set")?;
        if let Some(n) = find_node_any_mut(b, id) {
            apply_node_patch_map(n, map);
            b.mutations_applied += 1;
        }
        Ok(JsValue::undefined())
    })?;
    if let (Some(proxy_obj), Some(patch_obj)) = (this.as_object(), arg0.as_object()) {
        apply_nested_js_patch(proxy_obj, patch_obj, ctx)?;
    }
    Ok(this.clone())
}

fn node_fn_get_bounds(this: &JsValue, _args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let id = extract_node_id(this, ctx)?;
    let bounds = with_bridge(ctx, |b| {
        let Some(n) = find_node_any(b, id) else {
            return Ok(json!({ "x": 0.0, "y": 0.0, "width": 0.0, "height": 0.0 }));
        };
        let x = n.frame.x.resolve(b.scene.width as f32).unwrap_or(0.0);
        let y = n.frame.y.resolve(b.scene.height as f32).unwrap_or(0.0);
        let w = n.frame.width.resolve(b.scene.width as f32, 0.0);
        let h = n.frame.height.resolve(b.scene.height as f32, 0.0);
        Ok(json!({ "x": x, "y": y, "width": w, "height": h }))
    })?;
    json_to_js(&bounds, ctx)
}

fn node_fn_get_data(this: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let id = extract_node_id(this, ctx)?;
    let key = args
        .first()
        .map(|a| a.to_string(ctx))
        .transpose()?
        .map(|s| s.to_std_string_escaped())
        .unwrap_or_default();
    let val = with_bridge(ctx, |b| {
        Ok(find_node_any(b, id)
            .and_then(|n| n.extras.get(&key).cloned())
            .unwrap_or(Value::Null))
    })?;
    json_to_js(&val, ctx)
}

fn node_fn_set_data(this: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let id = extract_node_id(this, ctx)?;
    let key = args
        .first()
        .map(|a| a.to_string(ctx))
        .transpose()?
        .map(|s| s.to_std_string_escaped())
        .unwrap_or_default();
    let val = js_to_json(args.get(1).unwrap_or(&JsValue::undefined()), ctx)?;
    with_bridge_mut(ctx, |b| {
        ensure_mutations_allowed(b, "node.setData")?;
        if let Some(n) = find_node_any_mut(b, id) {
            n.extras.insert(key, val);
            b.mutations_applied += 1;
        }
        Ok(JsValue::undefined())
    })
}

fn node_fn_define_input(
    this: &JsValue,
    args: &[JsValue],
    ctx: &mut Context,
) -> JsResult<JsValue> {
    let id = extract_node_id(this, ctx)?;
    let key = args
        .first()
        .map(|a| a.to_string(ctx))
        .transpose()?
        .map(|s| s.to_std_string_escaped())
        .unwrap_or_default();
    if key.is_empty() {
        return Err(err_msg("node.defineInput(key, spec) membutuhkan key"));
    }
    let spec = js_to_json(args.get(1).unwrap_or(&JsValue::undefined()), ctx)?;
    let val = with_bridge_mut(ctx, |b| {
        let group = find_node_any(b, id).map(|n| n.name.clone());
        Ok(register_input_def(b, key, spec, group))
    })?;
    json_to_js(&val, ctx)
}

// ============================================================================
// Objek `scene.inputs` & Root `scene`
// ============================================================================

fn inputs_define_helper(
    key: String,
    ty: &str,
    default_val: Value,
    opts: Option<Value>,
    ctx: &mut Context,
) -> JsResult<JsValue> {
    let mut map = opts
        .and_then(|v| v.as_object().cloned())
        .unwrap_or_default();
    map.insert("type".to_string(), Value::String(ty.to_string()));
    if !map.contains_key("default") {
        map.insert("default".to_string(), default_val);
    }
    let val = with_bridge_mut(ctx, |b| {
        Ok(register_input_def(b, key, Value::Object(map), None))
    })?;
    json_to_js(&val, ctx)
}

fn fn_inputs_define(_: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let key = args
        .first()
        .map(|a| a.to_string(ctx))
        .transpose()?
        .map(|s| s.to_std_string_escaped())
        .unwrap_or_default();
    if key.is_empty() {
        return Err(err_msg("scene.inputs.define(key, spec) membutuhkan key"));
    }
    let spec = js_to_json(args.get(1).unwrap_or(&JsValue::undefined()), ctx)?;
    let val = with_bridge_mut(ctx, |b| Ok(register_input_def(b, key, spec, None)))?;
    json_to_js(&val, ctx)
}

fn fn_inputs_text(_: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let key = args.first().map(|a| a.to_string(ctx)).transpose()?.map(|s| s.to_std_string_escaped()).unwrap_or_default();
    let def = js_to_json(args.get(1).unwrap_or(&JsValue::from(js_string!(""))), ctx)?;
    let opts = args.get(2).map(|a| js_to_json(a, ctx)).transpose()?;
    inputs_define_helper(key, "text", def, opts, ctx)
}

fn fn_inputs_number(_: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let key = args.first().map(|a| a.to_string(ctx)).transpose()?.map(|s| s.to_std_string_escaped()).unwrap_or_default();
    let def = js_to_json(args.get(1).unwrap_or(&JsValue::from(0.0)), ctx)?;
    let opts = args.get(2).map(|a| js_to_json(a, ctx)).transpose()?;
    inputs_define_helper(key, "number", def, opts, ctx)
}

fn fn_inputs_color(_: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let key = args.first().map(|a| a.to_string(ctx)).transpose()?.map(|s| s.to_std_string_escaped()).unwrap_or_default();
    let def = js_to_json(args.get(1).unwrap_or(&JsValue::from(js_string!("#ffffff"))), ctx)?;
    let opts = args.get(2).map(|a| js_to_json(a, ctx)).transpose()?;
    inputs_define_helper(key, "color", def, opts, ctx)
}

fn fn_inputs_boolean(_: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let key = args.first().map(|a| a.to_string(ctx)).transpose()?.map(|s| s.to_std_string_escaped()).unwrap_or_default();
    let def = js_to_json(args.get(1).unwrap_or(&JsValue::from(false)), ctx)?;
    let opts = args.get(2).map(|a| js_to_json(a, ctx)).transpose()?;
    inputs_define_helper(key, "boolean", def, opts, ctx)
}

fn fn_inputs_select(_: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let key = args.first().map(|a| a.to_string(ctx)).transpose()?.map(|s| s.to_std_string_escaped()).unwrap_or_default();
    let options = js_to_json(args.get(1).unwrap_or(&JsValue::undefined()), ctx)?;
    let def = args
        .get(2)
        .map(|a| js_to_json(a, ctx))
        .transpose()?
        .unwrap_or_else(|| {
            options
                .as_array()
                .and_then(|arr| arr.first().cloned())
                .unwrap_or(Value::String(String::new()))
        });
    let mut map = args
        .get(3)
        .map(|a| js_to_json(a, ctx))
        .transpose()?
        .and_then(|v| v.as_object().cloned())
        .unwrap_or_default();
    map.insert("options".to_string(), options);
    inputs_define_helper(key, "select", def, Some(Value::Object(map)), ctx)
}

fn fn_inputs_asset(_: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let key = args.first().map(|a| a.to_string(ctx)).transpose()?.map(|s| s.to_std_string_escaped()).unwrap_or_default();
    let opts = args.get(1).map(|a| js_to_json(a, ctx)).transpose()?;
    inputs_define_helper(key, "asset", Value::String(String::new()), opts, ctx)
}

fn fn_inputs_get(_: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let key = args
        .first()
        .map(|a| a.to_string(ctx))
        .transpose()?
        .map(|s| s.to_std_string_escaped())
        .unwrap_or_default();
    let val = with_bridge(ctx, |b| {
        let v = b
            .eval_ctx
            .inputs
            .get(&key)
            .cloned()
            .or_else(|| {
                b.scene
                    .inputs
                    .iter()
                    .find(|d| d.key == key)
                    .map(|d| d.default_value.clone())
            })
            .unwrap_or(Value::Null);
        Ok(v)
    })?;
    json_to_js(&val, ctx)
}

fn fn_inputs_has(_: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let key = args
        .first()
        .map(|a| a.to_string(ctx))
        .transpose()?
        .map(|s| s.to_std_string_escaped())
        .unwrap_or_default();
    let has = with_bridge(ctx, |b| {
        Ok(b.eval_ctx.inputs.contains_key(&key) || b.scene.inputs.iter().any(|d| d.key == key))
    })?;
    Ok(JsValue::from(has))
}

fn fn_inputs_list(_: &JsValue, _args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let list = with_bridge(ctx, |b| {
        let arr: Vec<Value> = b
            .scene
            .inputs
            .iter()
            .map(|d| {
                let val = b
                    .eval_ctx
                    .inputs
                    .get(&d.key)
                    .cloned()
                    .unwrap_or_else(|| d.default_value.clone());
                json!({
                    "key": d.key,
                    "label": d.label,
                    "type": input_kind_tag(&d.kind),
                    "value": val,
                    "default": d.default_value,
                    "group": d.group,
                })
            })
            .collect();
        Ok(Value::Array(arr))
    })?;
    json_to_js(&list, ctx)
}

fn fn_inputs_remove(_: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let key = args
        .first()
        .map(|a| a.to_string(ctx))
        .transpose()?
        .map(|s| s.to_std_string_escaped())
        .unwrap_or_default();
    with_bridge_mut(ctx, |b| {
        ensure_mutations_allowed(b, "scene.inputs.remove")?;
        let before = b.scene.inputs.len();
        b.scene.inputs.retain(|d| d.key != key);
        b.eval_ctx.inputs.remove(&key);
        b.overrides.remove(&key);
        let changed = b.scene.inputs.len() != before;
        if changed {
            b.mutations_applied += 1;
        }
        Ok(JsValue::from(changed))
    })
}

pub(crate) fn build_inputs_object(ctx: &mut Context) -> JsResult<JsObject> {
    let g_value = make_getter(ctx, |_, _, c| {
        let map = with_bridge(c, |b| {
            let mut m = Map::new();
            for d in &b.scene.inputs {
                m.insert(d.key.clone(), d.default_value.clone());
            }
            for (k, v) in &b.eval_ctx.inputs {
                m.insert(k.clone(), v.clone());
            }
            Ok(Value::Object(m))
        })?;
        json_to_js(&map, c)
    });

    let obj = ObjectInitializer::new(ctx)
        .accessor(js_string!("value"), Some(g_value), None, Attribute::all())
        .function(NativeFunction::from_fn_ptr(fn_inputs_define), js_string!("define"), 2)
        .function(NativeFunction::from_fn_ptr(fn_inputs_text), js_string!("text"), 3)
        .function(NativeFunction::from_fn_ptr(fn_inputs_number), js_string!("number"), 3)
        .function(NativeFunction::from_fn_ptr(fn_inputs_color), js_string!("color"), 3)
        .function(NativeFunction::from_fn_ptr(fn_inputs_boolean), js_string!("boolean"), 3)
        .function(NativeFunction::from_fn_ptr(fn_inputs_select), js_string!("select"), 4)
        .function(NativeFunction::from_fn_ptr(fn_inputs_asset), js_string!("asset"), 2)
        .function(NativeFunction::from_fn_ptr(fn_inputs_get), js_string!("get"), 1)
        .function(NativeFunction::from_fn_ptr(fn_inputs_has), js_string!("has"), 1)
        .function(NativeFunction::from_fn_ptr(fn_inputs_list), js_string!("list"), 0)
        .function(NativeFunction::from_fn_ptr(fn_inputs_remove), js_string!("remove"), 1)
        .build();

    // Pasang key input langsung pada objek `inputs` (selama tidak menimpa nama method)
    const RESERVED: &[&str] = &[
        "value", "define", "text", "number", "color", "boolean", "select", "asset", "get", "has",
        "list", "remove",
    ];
    let entries: Vec<(String, Value)> = with_bridge(ctx, |b| {
        let mut merged = HashMap::new();
        for d in &b.scene.inputs {
            merged.insert(d.key.clone(), d.default_value.clone());
        }
        for (k, v) in &b.eval_ctx.inputs {
            merged.insert(k.clone(), v.clone());
        }
        Ok(merged.into_iter().collect())
    })?;
    for (k, v) in entries {
        if !RESERVED.contains(&k.as_str()) {
            let js_v = json_to_js(&v, ctx)?;
            obj.set(js_string!(k), js_v, false, ctx)?;
        }
    }

    Ok(obj)
}

fn asset_to_json(a: &ScriptAssetInfo) -> Value {
    json!({
        "id": a.id,
        "name": a.name,
        "kind": a.kind,
        "path": a.rel_path,
        "width": a.width,
        "height": a.height,
        "duration": a.duration_seconds,
        "tags": a.tags,
    })
}

fn fn_scene_get_by_id(_: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let key = args
        .first()
        .map(|a| a.to_string(ctx))
        .transpose()?
        .map(|s| s.to_std_string_escaped())
        .unwrap_or_default();
    let trimmed = key.strip_prefix('#').unwrap_or(&key);
    let found = with_bridge(ctx, |b| {
        Ok(find_node_by_id_or_name(&b.scene.root, trimmed).map(|n| n.id))
    })?;
    Ok(match found {
        Some(id) => JsValue::from(build_node_proxy(id, ctx)),
        None => JsValue::null(),
    })
}

fn fn_scene_query_selector(_: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let sel = args
        .first()
        .map(|a| a.to_string(ctx))
        .transpose()?
        .map(|s| s.to_std_string_escaped())
        .unwrap_or_default();
    let found = with_bridge(ctx, |b| Ok(query_selector(&b.scene.root, &sel)))?;
    Ok(match found {
        Some(id) => JsValue::from(build_node_proxy(id, ctx)),
        None => JsValue::null(),
    })
}

fn fn_scene_query_selector_all(
    _: &JsValue,
    args: &[JsValue],
    ctx: &mut Context,
) -> JsResult<JsValue> {
    let sel = args
        .first()
        .map(|a| a.to_string(ctx))
        .transpose()?
        .map(|s| s.to_std_string_escaped())
        .unwrap_or_default();
    let ids = with_bridge(ctx, |b| Ok(query_selector_all(&b.scene.root, &sel)))?;
    let arr = JsArray::new(ctx);
    for id in ids {
        arr.push(build_node_proxy(id, ctx), ctx)?;
    }
    Ok(arr.into())
}

fn fn_scene_create_node(_: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let kind = args
        .first()
        .map(|a| a.to_string(ctx))
        .transpose()?
        .map(|s| s.to_std_string_escaped())
        .unwrap_or_else(|| "group".to_string());
    let props_val = args
        .get(1)
        .map(|a| js_to_json(a, ctx))
        .transpose()?
        .unwrap_or(Value::Object(Map::new()));
    let props = props_val.as_object().cloned().unwrap_or_default();

    let new_id = with_bridge_mut(ctx, |b| {
        ensure_mutations_allowed(b, "scene.createNode")?;
        if b.created_nodes_count >= MAX_CREATED_NODES_PER_EVAL {
            return Err(err_msg("Batas maksimum pembuatan node per evaluasi tercapai"));
        }
        let node = create_node_from_type(&kind, &props);
        let id = node.id;
        b.detached_nodes.insert(id, node);
        b.created_nodes_count += 1;
        b.mutations_applied += 1;
        Ok(id)
    })?;

    let proxy = build_node_proxy(new_id, ctx);
    if let Some(props_obj) = args.get(1).and_then(|a| a.as_object()) {
        apply_nested_js_patch(&proxy, props_obj, ctx)?;
    }
    Ok(JsValue::from(proxy))
}

fn fn_scene_define_inputs(_: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let spec_val = js_to_json(args.first().unwrap_or(&JsValue::undefined()), ctx)?;
    let Some(map) = spec_val.as_object() else {
        return Err(err_msg("scene.defineInputs({...}) membutuhkan objek"));
    };
    let result_map = with_bridge_mut(ctx, |b| {
        let mut out = Map::new();
        for (k, v) in map {
            let active = register_input_def(b, k.clone(), v.clone(), None);
            out.insert(k.clone(), active);
        }
        Ok(Value::Object(out))
    })?;
    json_to_js(&result_map, ctx)
}

fn fn_scene_export(_: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let key = args
        .first()
        .map(|a| a.to_string(ctx))
        .transpose()?
        .map(|s| s.to_std_string_escaped())
        .unwrap_or_default();
    if key.is_empty() {
        return Err(err_msg("scene.export(key, value) membutuhkan key"));
    }
    let val = js_to_json(args.get(1).unwrap_or(&JsValue::undefined()), ctx)?;
    with_bridge_mut(ctx, |b| {
        b.overrides.insert(key, val);
        Ok(JsValue::undefined())
    })
}

pub(crate) fn build_scene_root_object(ctx: &mut Context) -> JsResult<JsObject> {
    let g_width = make_getter(ctx, |_, _, c| {
        with_bridge(c, |b| Ok(JsValue::from(b.scene.width)))
    });
    let s_width = make_setter(ctx, |_, args, c| {
        let v = args.first().map(|a| a.to_number(c)).transpose()?.unwrap_or(1920.0);
        with_bridge_mut(c, |b| {
            ensure_mutations_allowed(b, "scene.width")?;
            b.scene.width = (v.round() as u32).clamp(16, 8192);
            b.mutations_applied += 1;
            Ok(JsValue::undefined())
        })
    });
    let g_height = make_getter(ctx, |_, _, c| {
        with_bridge(c, |b| Ok(JsValue::from(b.scene.height)))
    });
    let s_height = make_setter(ctx, |_, args, c| {
        let v = args.first().map(|a| a.to_number(c)).transpose()?.unwrap_or(1080.0);
        with_bridge_mut(c, |b| {
            ensure_mutations_allowed(b, "scene.height")?;
            b.scene.height = (v.round() as u32).clamp(16, 8192);
            b.mutations_applied += 1;
            Ok(JsValue::undefined())
        })
    });
    let g_fps = make_getter(ctx, |_, _, c| {
        with_bridge(c, |b| Ok(JsValue::from(b.scene.fps)))
    });
    let s_fps = make_setter(ctx, |_, args, c| {
        let v = args.first().map(|a| a.to_number(c)).transpose()?.unwrap_or(30.0);
        with_bridge_mut(c, |b| {
            ensure_mutations_allowed(b, "scene.fps")?;
            b.scene.fps = (v.round() as u32).clamp(1, 240);
            b.mutations_applied += 1;
            Ok(JsValue::undefined())
        })
    });
    let g_time = make_getter(ctx, |_, _, c| {
        with_bridge(c, |b| Ok(JsValue::from(b.eval_ctx.time)))
    });
    let g_dur = make_getter(ctx, |_, _, c| {
        with_bridge(c, |b| {
            let d = if b.eval_ctx.duration > 0.0 {
                b.eval_ctx.duration
            } else {
                b.scene.effective_duration().unwrap_or(0.0)
            };
            Ok(JsValue::from(d))
        })
    });
    let g_prog = make_getter(ctx, |_, _, c| {
        with_bridge(c, |b| {
            let d = if b.eval_ctx.duration > 0.0 {
                b.eval_ctx.duration
            } else {
                b.scene.effective_duration().unwrap_or(0.0)
            };
            let p = if d > 0.0 {
                (b.eval_ctx.time / d).clamp(0.0, 1.0)
            } else {
                0.0
            };
            Ok(JsValue::from(p))
        })
    });
    let g_root = make_getter(ctx, |_, _, c| {
        let rid = with_bridge(c, |b| Ok(b.scene.root.id))?;
        Ok(JsValue::from(build_node_proxy(rid, c)))
    });
    let g_children = make_getter(ctx, |_, _, c| {
        let cids = with_bridge(c, |b| {
            Ok(b.scene.root.children.iter().map(|ch| ch.id).collect::<Vec<_>>())
        })?;
        let arr = JsArray::new(c);
        for cid in cids {
            arr.push(build_node_proxy(cid, c), c)?;
        }
        Ok(arr.into())
    });
    let g_assets = make_getter(ctx, |_, _, c| {
        let arr_val = with_bridge(c, |b| {
            Ok(Value::Array(
                b.eval_ctx.assets.iter().map(asset_to_json).collect(),
            ))
        })?;
        json_to_js(&arr_val, c)
    });

    let inputs_obj = build_inputs_object(ctx)?;

    let mut init = ObjectInitializer::new(ctx);
    init
        .accessor(js_string!("width"), Some(g_width), Some(s_width), Attribute::all())
        .accessor(js_string!("height"), Some(g_height), Some(s_height), Attribute::all())
        .accessor(js_string!("fps"), Some(g_fps), Some(s_fps), Attribute::all())
        .accessor(js_string!("time"), Some(g_time), None, Attribute::all())
        .accessor(js_string!("duration"), Some(g_dur), None, Attribute::all())
        .accessor(js_string!("progress"), Some(g_prog), None, Attribute::all())
        .accessor(js_string!("root"), Some(g_root), None, Attribute::all())
        .accessor(js_string!("children"), Some(g_children), None, Attribute::all())
        .accessor(js_string!("assets"), Some(g_assets), None, Attribute::all())
        .property(js_string!("inputs"), inputs_obj, Attribute::READONLY)
        .function(NativeFunction::from_fn_ptr(fn_scene_get_by_id), js_string!("getById"), 1)
        .function(NativeFunction::from_fn_ptr(fn_scene_query_selector), js_string!("querySelector"), 1)
        .function(NativeFunction::from_fn_ptr(fn_scene_query_selector_all), js_string!("querySelectorAll"), 1)
        .function(NativeFunction::from_fn_ptr(fn_scene_create_node), js_string!("createNode"), 2)
        .function(NativeFunction::from_fn_ptr(fn_scene_define_inputs), js_string!("defineInputs"), 1)
        .function(NativeFunction::from_fn_ptr(fn_scene_export), js_string!("export"), 2)
        ;
    crate::host_ext::attach_scene_extensions(&mut init);
    let obj = init.build();

    Ok(obj)
}


fn r2(v: f32) -> f64 {
    ((f64::from(v)) * 100.0).round() / 100.0
}

fn r3(v: f32) -> f64 {
    ((f64::from(v)) * 1000.0).round() / 1000.0
}

fn color_to_json(c: &rona_core::Color) -> Value {
    serde_json::to_value(c).unwrap_or(Value::Null)
}

fn bindable_static<T>(b: &Bindable<T>) -> Option<&T> {
    match b {
        Bindable::Static(v) => Some(v),
        Bindable::Input { fallback, .. } => Some(fallback),
    }
}

fn serialize_paint_for_console(paint: &rona_core::Paint) -> Value {
    match paint {
        rona_core::Paint::Solid(c) => color_to_json(c),
        other => serde_json::to_value(other).unwrap_or(Value::Null),
    }
}

fn serialize_node_for_console(node: &Node, scene_w: f32, scene_h: f32, depth: usize) -> Value {
    let kind = node_type_tag(node);
    let x = node.frame.x.resolve(scene_w).unwrap_or(0.0);
    let y = node.frame.y.resolve(scene_h).unwrap_or(0.0);
    let w = node.frame.width.resolve(scene_w, 0.0);
    let h = node.frame.height.resolve(scene_h, 0.0);

    let mut map = serde_json::Map::new();
    map.insert("__rona_node".into(), Value::Bool(true));
    map.insert("id".into(), Value::String(node.id.to_string()));
    map.insert("name".into(), Value::String(node.name.clone()));
    map.insert("type".into(), Value::String(kind.into()));
    if let Some(ref role) = node.role {
        map.insert("role".into(), Value::String(role.clone()));
    }
    map.insert("visible".into(), Value::Bool(node.visible));

    if let Content::Text(ref doc) = node.content {
        let txt = doc.plain_text();
        if !txt.is_empty() {
            map.insert("text".into(), Value::String(txt));
        }
    }

    // frame
    map.insert(
        "frame".into(),
        json!({
            "x": r2(x),
            "y": r2(y),
            "width": r2(w),
            "height": r2(h),
            "z": node.frame.z,
        }),
    );

    // transform
    map.insert(
        "transform".into(),
        json!({
            "scaleX": r3(node.transform.scale.x),
            "scaleY": r3(node.transform.scale.y),
            "rotation": r2(node.transform.rotation),
            "skewX": r2(node.transform.skew.x),
            "skewY": r2(node.transform.skew.y),
            "anchorX": r3(node.transform.anchor.x),
            "anchorY": r3(node.transform.anchor.y),
        }),
    );

    // style
    let mut style_map = serde_json::Map::new();
    style_map.insert("opacity".into(), json!(r3(node.style.opacity)));
    style_map.insert(
        "fill".into(),
        node.style
            .fills
            .first()
            .and_then(|f| bindable_static(f))
            .map(serialize_paint_for_console)
            .unwrap_or(Value::Null),
    );
    if let Some(st) = node.style.strokes.first() {
        let st_paint = bindable_static(&st.paint)
            .map(serialize_paint_for_console)
            .unwrap_or(Value::Null);
        style_map.insert("stroke".into(), st_paint);
        style_map.insert("strokeWidth".into(), json!(r2(st.width)));
    } else {
        style_map.insert("stroke".into(), Value::Null);
        style_map.insert("strokeWidth".into(), json!(0));
    }
    style_map.insert(
        "blendMode".into(),
        serde_json::to_value(node.style.blend_mode).unwrap_or(Value::String("normal".into())),
    );
    style_map.insert("clipContent".into(), Value::Bool(node.style.clip_content));
    style_map.insert(
        "corners".into(),
        json!(node.style.corners.radius.map(r2)),
    );
    if !node.style.shadows.is_empty() {
        let shadows: Vec<Value> = node
            .style
            .shadows
            .iter()
            .map(|sh| {
                let col = bindable_static(&sh.color)
                    .map(color_to_json)
                    .unwrap_or_else(|| Value::String("#00000080".into()));
                json!({
                    "color": col,
                    "x": r2(sh.offset.x),
                    "y": r2(sh.offset.y),
                    "blur": r2(sh.blur),
                    "spread": r2(sh.spread),
                    "inset": sh.inset,
                })
            })
            .collect();
        style_map.insert("shadows".into(), Value::Array(shadows));
    }
    map.insert("style".into(), Value::Object(style_map));

    // content-specific sub-objects
    match &node.content {
        Content::Text(doc) => {
            let mut ts = serde_json::Map::new();
            ts.insert("fontFamily".into(), Value::String(doc.font_family.clone()));
            ts.insert("fontSize".into(), json!(r2(doc.font_size)));
            ts.insert("fontWeight".into(), json!(doc.font_weight));
            ts.insert("italic".into(), Value::Bool(doc.italic));
            ts.insert("align".into(), serde_json::to_value(doc.align).unwrap_or(Value::Null));
            ts.insert("verticalAlign".into(), serde_json::to_value(doc.vertical_align).unwrap_or(Value::Null));
            ts.insert("lineHeight".into(), json!(r3(doc.line_height)));
            ts.insert("letterSpacing".into(), json!(r2(doc.letter_spacing)));
            ts.insert("overflow".into(), serde_json::to_value(doc.overflow).unwrap_or(Value::Null));
            ts.insert("transform".into(), serde_json::to_value(doc.text_transform).unwrap_or(Value::Null));
            if let Some(ref bg) = doc.background {
                let bg_col = bindable_static(&bg.paint)
                    .map(serialize_paint_for_console)
                    .unwrap_or(Value::Null);
                ts.insert(
                    "background".into(),
                    json!({
                        "color": bg_col,
                        "paddingX": r2(bg.padding.x),
                        "paddingY": r2(bg.padding.y),
                        "radius": r2(bg.corner_radius),
                        "mode": serde_json::to_value(bg.mode).unwrap_or(Value::Null),
                    }),
                );
            }
            if doc.spans.len() > 1 {
                ts.insert("spans".into(), serde_json::to_value(&doc.spans).unwrap_or(Value::Null));
            }
            map.insert("textStyle".into(), Value::Object(ts));
        }
        Content::Image { src, fit, .. } => {
            map.insert(
                "media".into(),
                json!({
                    "src": bindable_static(src).cloned().unwrap_or_default(),
                    "fit": serde_json::to_value(fit).unwrap_or(Value::Null),
                }),
            );
        }
        Content::Video { src, fit, in_point, speed, reversed, loop_media, .. } => {
            map.insert(
                "media".into(),
                json!({
                    "src": bindable_static(src).cloned().unwrap_or_default(),
                    "fit": serde_json::to_value(fit).unwrap_or(Value::Null),
                    "inPoint": (in_point * 1000.0).round() / 1000.0,
                    "speed": (speed * 1000.0).round() / 1000.0,
                    "reversed": reversed,
                    "loop": loop_media,
                }),
            );
        }
        Content::Shape { geometry: rona_core::ShapeGeometry::Path { d, trim_start, trim_end, trim_offset, .. }, .. } => {
            map.insert(
                "path".into(),
                json!({
                    "d": bindable_static(d).cloned().unwrap_or_default(),
                    "trimStart": r3(*trim_start),
                    "trimEnd": r3(*trim_end),
                    "trimOffset": r3(*trim_offset),
                }),
            );
        }
        Content::Effect(eff) => {
            map.insert(
                "effect".into(),
                json!({
                    "id": eff.id,
                    "enabled": node.visible,
                    "params": serde_json::to_value(&eff.params).unwrap_or(Value::Null),
                }),
            );
        }
        _ => {}
    }

    // timing
    map.insert(
        "timing".into(),
        json!({
            "start": (node.timing.start * 1000.0).round() / 1000.0,
            "duration": node.timing.duration.map(|d| (d * 1000.0).round() / 1000.0),
        }),
    );

    // audio
    map.insert(
        "audio".into(),
        json!({
            "volume": r3(node.audio.volume),
            "muted": node.audio.muted,
            "pan": r3(node.audio.pan),
            "fadeIn": (node.audio.fade.in_sec * 1000.0).round() / 1000.0,
            "fadeOut": (node.audio.fade.out_sec * 1000.0).round() / 1000.0,
        }),
    );

    // direct child effects summary
    let effects: Vec<Value> = node
        .children
        .iter()
        .filter_map(|c| match &c.content {
            Content::Effect(eff) => Some(json!({
                "id": c.id.to_string(),
                "name": c.name,
                "effectId": eff.id,
                "enabled": c.visible,
                "params": serde_json::to_value(&eff.params).unwrap_or(Value::Null),
            })),
            _ => None,
        })
        .collect();
    if !effects.is_empty() {
        map.insert("effects".into(), Value::Array(effects));
    }

    // animation tracks
    if !node.anim.tracks.is_empty() {
        let mut tracks_map = serde_json::Map::new();
        for (k, tr) in &node.anim.tracks {
            tracks_map.insert(k.clone(), json!(format!("{} keyframe(s)", tr.keyframes.len())));
        }
        map.insert("anim".into(), json!({ "tracks": tracks_map }));
    }

    // custom data / extras
    if !node.extras.is_empty() {
        map.insert("data".into(), serde_json::to_value(&node.extras).unwrap_or(Value::Null));
    }

    // children
    if !node.children.is_empty() {
        if depth < 4 {
            let kids: Vec<Value> = node
                .children
                .iter()
                .map(|c| serialize_node_for_console(c, scene_w, scene_h, depth + 1))
                .collect();
            map.insert("children".into(), Value::Array(kids));
        } else {
            map.insert("childCount".into(), json!(node.children.len()));
        }
    }

    Value::Object(map)
}

/// Mengonversi proxy `SceneNode` menjadi JSON terstruktur agar Console UI dapat merendernya ala DOM DevTools.
pub(crate) fn snapshot_node_proxy_for_console(obj: &JsObject, ctx: &mut Context) -> Option<Value> {
    let is_node = obj
        .get(js_string!(NODE_PROXY_MARKER), ctx)
        .ok()
        .and_then(|v| v.as_boolean())
        .unwrap_or(false);
    if !is_node {
        return None;
    }
    let id = obj
        .get(js_string!(NODE_ID_KEY), ctx)
        .ok()
        .and_then(|v| v.as_string().map(|s| s.to_std_string_escaped()))
        .and_then(|s| Uuid::parse_str(&s).ok())?;
    with_bridge(ctx, |b| {
        let sw = b.scene.width as f32;
        let sh = b.scene.height as f32;
        Ok(find_node_any(b, id).map(|n| serialize_node_for_console(n, sw, sh, 0)))
    })
    .ok()
    .flatten()
}


// ============================================================================
// Full-Power Sub-Proxies: style methods, textStyle, media, path, anim, effects
// ============================================================================

pub(crate) fn parse_gradient_stops(val: &Value) -> Vec<GradientStop> {
    let mut stops = Vec::new();
    if let Some(arr) = val.as_array() {
        for item in arr {
            if let Some(pair) = item.as_array() {
                if let (Some(off), Some(col)) = (pair.first().and_then(Value::as_f64), pair.get(1).and_then(Value::as_str)) {
                    stops.push(GradientStop { offset: off.clamp(0.0, 1.0) as f32, color: Color::hex(col) });
                }
            } else if let Some(obj) = item.as_object() {
                if let (Some(off), Some(col)) = (obj.get("offset").and_then(Value::as_f64), obj.get("color").and_then(Value::as_str)) {
                    stops.push(GradientStop { offset: off.clamp(0.0, 1.0) as f32, color: Color::hex(col) });
                }
            }
        }
    }
    stops
}

pub(crate) fn parse_vec2(val: Option<&Value>, default: Vec2) -> Vec2 {
    match val {
        Some(Value::Array(a)) if a.len() >= 2 => Vec2::new(
            a[0].as_f64().unwrap_or(f64::from(default.x)) as f32,
            a[1].as_f64().unwrap_or(f64::from(default.y)) as f32,
        ),
        Some(Value::Object(m)) => Vec2::new(
            m.get("x").and_then(Value::as_f64).unwrap_or(f64::from(default.x)) as f32,
            m.get("y").and_then(Value::as_f64).unwrap_or(f64::from(default.y)) as f32,
        ),
        _ => default,
    }
}

fn parse_shadow_spec(val: &Value) -> ShadowSpec {
    let mut sh = ShadowSpec::default();
    if let Some(m) = val.as_object() {
        if let Some(c) = m.get("color").and_then(Value::as_str) {
            sh.color = Bindable::Static(Color::hex(c));
        }
        if let Some(x) = m.get("x").or_else(|| m.get("offsetX")).and_then(Value::as_f64) {
            sh.offset.x = x as f32;
        }
        if let Some(y) = m.get("y").or_else(|| m.get("offsetY")).and_then(Value::as_f64) {
            sh.offset.y = y as f32;
        }
        if let Some(blur) = m.get("blur").and_then(Value::as_f64) {
            sh.blur = blur.max(0.0) as f32;
        }
        if let Some(sp) = m.get("spread").and_then(Value::as_f64) {
            sh.spread = sp as f32;
        }
        if let Some(ins) = m.get("inset").and_then(Value::as_bool) {
            sh.inset = ins;
        }
    }
    sh
}

fn style_fn_set_gradient(this: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let id = extract_node_id(this, ctx)?;
    let stops_val = args.first().map(|a| js_to_json(a, ctx)).transpose()?.unwrap_or(Value::Null);
    let start_val = args.get(1).map(|a| js_to_json(a, ctx)).transpose()?;
    let end_val = args.get(2).map(|a| js_to_json(a, ctx)).transpose()?;
    let stops = parse_gradient_stops(&stops_val);
    let start = parse_vec2(start_val.as_ref(), Vec2::new(0.5, 0.0));
    let end = parse_vec2(end_val.as_ref(), Vec2::new(0.5, 1.0));
    with_bridge_mut(ctx, |b| {
        ensure_mutations_allowed(b, "node.style.setGradient")?;
        if let Some(n) = find_node_any_mut(b, id) {
            let paint = Bindable::Static(Paint::LinearGradient { start, end, stops });
            if n.style.fills.is_empty() { n.style.fills.push(paint); } else { n.style.fills[0] = paint; }
            b.mutations_applied += 1;
        }
        Ok(JsValue::undefined())
    })
}

fn style_fn_set_radial_gradient(this: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let id = extract_node_id(this, ctx)?;
    let stops_val = args.first().map(|a| js_to_json(a, ctx)).transpose()?.unwrap_or(Value::Null);
    let center_val = args.get(1).map(|a| js_to_json(a, ctx)).transpose()?;
    let radius = args.get(2).map(|a| a.to_number(ctx)).transpose()?.unwrap_or(0.5).max(0.01) as f32;
    let stops = parse_gradient_stops(&stops_val);
    let center = parse_vec2(center_val.as_ref(), Vec2::HALF);
    with_bridge_mut(ctx, |b| {
        ensure_mutations_allowed(b, "node.style.setRadialGradient")?;
        if let Some(n) = find_node_any_mut(b, id) {
            let paint = Bindable::Static(Paint::RadialGradient { center, radius, focal: None, stops });
            if n.style.fills.is_empty() { n.style.fills.push(paint); } else { n.style.fills[0] = paint; }
            b.mutations_applied += 1;
        }
        Ok(JsValue::undefined())
    })
}

fn style_fn_set_shadow(this: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let id = extract_node_id(this, ctx)?;
    let first = args.first().cloned().unwrap_or(JsValue::null());
    let opt = if first.is_null() || first.is_undefined() { None } else { Some(js_to_json(&first, ctx)?) };
    with_bridge_mut(ctx, |b| {
        ensure_mutations_allowed(b, "node.style.setShadow")?;
        if let Some(n) = find_node_any_mut(b, id) {
            n.style.shadows.clear();
            if let Some(v) = opt {
                n.style.shadows.push(parse_shadow_spec(&v));
            }
            b.mutations_applied += 1;
        }
        Ok(JsValue::undefined())
    })
}

fn style_fn_add_shadow(this: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let id = extract_node_id(this, ctx)?;
    let jv = args.first().map(|a| js_to_json(a, ctx)).transpose()?.unwrap_or(Value::Null);
    with_bridge_mut(ctx, |b| {
        ensure_mutations_allowed(b, "node.style.addShadow")?;
        if let Some(n) = find_node_any_mut(b, id) {
            n.style.shadows.push(parse_shadow_spec(&jv));
            b.mutations_applied += 1;
        }
        Ok(JsValue::undefined())
    })
}

fn style_fn_clear_shadows(this: &JsValue, _args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let id = extract_node_id(this, ctx)?;
    with_bridge_mut(ctx, |b| {
        ensure_mutations_allowed(b, "node.style.clearShadows")?;
        if let Some(n) = find_node_any_mut(b, id) {
            n.style.shadows.clear();
            b.mutations_applied += 1;
        }
        Ok(JsValue::undefined())
    })
}

fn build_text_style_proxy(id: Uuid, ctx: &mut Context) -> JsObject {
    let g_family = make_getter(ctx, |this, _, c| {
        let id = extract_node_id(this, c)?;
        with_bridge(c, |b| {
            let s = find_node_any(b, id).and_then(|n| match &n.content { Content::Text(d) => Some(d.font_family.clone()), _ => None }).unwrap_or_default();
            Ok(JsValue::from(js_string!(s)))
        })
    });
    let s_family = make_setter(ctx, |this, args, c| {
        let id = extract_node_id(this, c)?;
        let v = args.first().map(|a| a.to_string(c)).transpose()?.map(|s| s.to_std_string_escaped()).unwrap_or_default();
        with_bridge_mut(c, |b| {
            ensure_mutations_allowed(b, "node.textStyle.fontFamily")?;
            if let Some(n) = find_node_any_mut(b, id) {
                if let Content::Text(ref mut d) = n.content { d.font_family = v; b.mutations_applied += 1; }
            }
            Ok(JsValue::undefined())
        })
    });
    let g_size = make_getter(ctx, |this, _, c| {
        let id = extract_node_id(this, c)?;
        with_bridge(c, |b| {
            let v = find_node_any(b, id).and_then(|n| match &n.content { Content::Text(d) => Some(d.font_size), _ => None }).unwrap_or(48.0);
            Ok(JsValue::from(f64::from(v)))
        })
    });
    let s_size = make_setter(ctx, |this, args, c| {
        let id = extract_node_id(this, c)?;
        let v = args.first().map(|a| a.to_number(c)).transpose()?.unwrap_or(48.0).max(1.0) as f32;
        with_bridge_mut(c, |b| {
            ensure_mutations_allowed(b, "node.textStyle.fontSize")?;
            if let Some(n) = find_node_any_mut(b, id) {
                if let Content::Text(ref mut d) = n.content { d.font_size = v; b.mutations_applied += 1; }
            }
            Ok(JsValue::undefined())
        })
    });
    let g_weight = make_getter(ctx, |this, _, c| {
        let id = extract_node_id(this, c)?;
        with_bridge(c, |b| {
            let v = find_node_any(b, id).and_then(|n| match &n.content { Content::Text(d) => Some(d.font_weight), _ => None }).unwrap_or(400);
            Ok(JsValue::from(i32::from(v)))
        })
    });
    let s_weight = make_setter(ctx, |this, args, c| {
        let id = extract_node_id(this, c)?;
        let v = args.first().map(|a| a.to_number(c)).transpose()?.unwrap_or(400.0).clamp(100.0, 900.0) as u16;
        with_bridge_mut(c, |b| {
            ensure_mutations_allowed(b, "node.textStyle.fontWeight")?;
            if let Some(n) = find_node_any_mut(b, id) {
                if let Content::Text(ref mut d) = n.content { d.font_weight = v; b.mutations_applied += 1; }
            }
            Ok(JsValue::undefined())
        })
    });
    let g_italic = make_getter(ctx, |this, _, c| {
        let id = extract_node_id(this, c)?;
        with_bridge(c, |b| {
            let v = find_node_any(b, id).and_then(|n| match &n.content { Content::Text(d) => Some(d.italic), _ => None }).unwrap_or(false);
            Ok(JsValue::from(v))
        })
    });
    let s_italic = make_setter(ctx, |this, args, c| {
        let id = extract_node_id(this, c)?;
        let v = args.first().map(|a| a.to_boolean()).unwrap_or(false);
        with_bridge_mut(c, |b| {
            ensure_mutations_allowed(b, "node.textStyle.italic")?;
            if let Some(n) = find_node_any_mut(b, id) {
                if let Content::Text(ref mut d) = n.content { d.italic = v; b.mutations_applied += 1; }
            }
            Ok(JsValue::undefined())
        })
    });
    let g_align = make_getter(ctx, |this, _, c| {
        let id = extract_node_id(this, c)?;
        with_bridge(c, |b| {
            let s = find_node_any(b, id)
                .and_then(|n| match &n.content { Content::Text(d) => serde_json::to_value(d.align).ok(), _ => None })
                .and_then(|v| v.as_str().map(ToString::to_string))
                .unwrap_or_else(|| "center".into());
            Ok(JsValue::from(js_string!(s)))
        })
    });
    let s_align = make_setter(ctx, |this, args, c| {
        let id = extract_node_id(this, c)?;
        let raw = args.first().map(|a| a.to_string(c)).transpose()?.map(|s| s.to_std_string_escaped()).unwrap_or_default();
        with_bridge_mut(c, |b| {
            ensure_mutations_allowed(b, "node.textStyle.align")?;
            if let Ok(a) = serde_json::from_value::<TextAlign>(Value::String(raw.to_lowercase())) {
                if let Some(n) = find_node_any_mut(b, id) {
                    if let Content::Text(ref mut d) = n.content { d.align = a; b.mutations_applied += 1; }
                }
            }
            Ok(JsValue::undefined())
        })
    });
    let g_valign = make_getter(ctx, |this, _, c| {
        let id = extract_node_id(this, c)?;
        with_bridge(c, |b| {
            let s = find_node_any(b, id)
                .and_then(|n| match &n.content { Content::Text(d) => serde_json::to_value(d.vertical_align).ok(), _ => None })
                .and_then(|v| v.as_str().map(ToString::to_string))
                .unwrap_or_else(|| "middle".into());
            Ok(JsValue::from(js_string!(s)))
        })
    });
    let s_valign = make_setter(ctx, |this, args, c| {
        let id = extract_node_id(this, c)?;
        let raw = args.first().map(|a| a.to_string(c)).transpose()?.map(|s| s.to_std_string_escaped()).unwrap_or_default();
        with_bridge_mut(c, |b| {
            ensure_mutations_allowed(b, "node.textStyle.verticalAlign")?;
            if let Ok(a) = serde_json::from_value::<VerticalAlign>(Value::String(raw.to_lowercase())) {
                if let Some(n) = find_node_any_mut(b, id) {
                    if let Content::Text(ref mut d) = n.content { d.vertical_align = a; b.mutations_applied += 1; }
                }
            }
            Ok(JsValue::undefined())
        })
    });
    let g_lh = make_getter(ctx, |this, _, c| {
        let id = extract_node_id(this, c)?;
        with_bridge(c, |b| {
            let v = find_node_any(b, id).and_then(|n| match &n.content { Content::Text(d) => Some(d.line_height), _ => None }).unwrap_or(1.2);
            Ok(JsValue::from(f64::from(v)))
        })
    });
    let s_lh = make_setter(ctx, |this, args, c| {
        let id = extract_node_id(this, c)?;
        let v = args.first().map(|a| a.to_number(c)).transpose()?.unwrap_or(1.2).max(0.5) as f32;
        with_bridge_mut(c, |b| {
            ensure_mutations_allowed(b, "node.textStyle.lineHeight")?;
            if let Some(n) = find_node_any_mut(b, id) {
                if let Content::Text(ref mut d) = n.content { d.line_height = v; b.mutations_applied += 1; }
            }
            Ok(JsValue::undefined())
        })
    });
    let g_ls = make_getter(ctx, |this, _, c| {
        let id = extract_node_id(this, c)?;
        with_bridge(c, |b| {
            let v = find_node_any(b, id).and_then(|n| match &n.content { Content::Text(d) => Some(d.letter_spacing), _ => None }).unwrap_or(0.0);
            Ok(JsValue::from(f64::from(v)))
        })
    });
    let s_ls = make_setter(ctx, |this, args, c| {
        let id = extract_node_id(this, c)?;
        let v = args.first().map(|a| a.to_number(c)).transpose()?.unwrap_or(0.0) as f32;
        with_bridge_mut(c, |b| {
            ensure_mutations_allowed(b, "node.textStyle.letterSpacing")?;
            if let Some(n) = find_node_any_mut(b, id) {
                if let Content::Text(ref mut d) = n.content { d.letter_spacing = v; b.mutations_applied += 1; }
            }
            Ok(JsValue::undefined())
        })
    });
    let g_ov = make_getter(ctx, |this, _, c| {
        let id = extract_node_id(this, c)?;
        with_bridge(c, |b| {
            let s = find_node_any(b, id)
                .and_then(|n| match &n.content { Content::Text(d) => serde_json::to_value(d.overflow).ok(), _ => None })
                .and_then(|v| v.as_str().map(ToString::to_string))
                .unwrap_or_else(|| "wrap".into());
            Ok(JsValue::from(js_string!(s)))
        })
    });
    let s_ov = make_setter(ctx, |this, args, c| {
        let id = extract_node_id(this, c)?;
        let raw = args.first().map(|a| a.to_string(c)).transpose()?.map(|s| s.to_std_string_escaped()).unwrap_or_default();
        with_bridge_mut(c, |b| {
            ensure_mutations_allowed(b, "node.textStyle.overflow")?;
            if let Ok(ov) = serde_json::from_value::<TextOverflow>(Value::String(raw.to_lowercase())) {
                if let Some(n) = find_node_any_mut(b, id) {
                    if let Content::Text(ref mut d) = n.content { d.overflow = ov; b.mutations_applied += 1; }
                }
            }
            Ok(JsValue::undefined())
        })
    });
    let g_tf = make_getter(ctx, |this, _, c| {
        let id = extract_node_id(this, c)?;
        with_bridge(c, |b| {
            let s = find_node_any(b, id)
                .and_then(|n| match &n.content { Content::Text(d) => serde_json::to_value(d.text_transform).ok(), _ => None })
                .and_then(|v| v.as_str().map(ToString::to_string))
                .unwrap_or_else(|| "none".into());
            Ok(JsValue::from(js_string!(s)))
        })
    });
    let s_tf = make_setter(ctx, |this, args, c| {
        let id = extract_node_id(this, c)?;
        let raw = args.first().map(|a| a.to_string(c)).transpose()?.map(|s| s.to_std_string_escaped()).unwrap_or_default();
        with_bridge_mut(c, |b| {
            ensure_mutations_allowed(b, "node.textStyle.transform")?;
            if let Ok(tf) = serde_json::from_value::<TextTransform>(Value::String(raw.to_lowercase())) {
                if let Some(n) = find_node_any_mut(b, id) {
                    if let Content::Text(ref mut d) = n.content { d.text_transform = tf; b.mutations_applied += 1; }
                }
            }
            Ok(JsValue::undefined())
        })
    });
    let g_spans = make_getter(ctx, |this, _, c| {
        let id = extract_node_id(this, c)?;
        let val = with_bridge(c, |b| {
            let v = find_node_any(b, id)
                .and_then(|n| match &n.content { Content::Text(d) => serde_json::to_value(&d.spans).ok(), _ => None })
                .unwrap_or_else(|| Value::Array(Vec::new()));
            Ok(v)
        })?;
        json_to_js(&val, c)
    });
    let s_spans = make_setter(ctx, |this, args, c| {
        let id = extract_node_id(this, c)?;
        let jv = args.first().map(|a| js_to_json(a, c)).transpose()?.unwrap_or(Value::Null);
        with_bridge_mut(c, |b| {
            ensure_mutations_allowed(b, "node.textStyle.spans")?;
            if let Ok(spans) = serde_json::from_value::<Vec<TextSpan>>(jv) {
                if let Some(n) = find_node_any_mut(b, id) {
                    if let Content::Text(ref mut d) = n.content {
                        d.spans = spans;
                        b.mutations_applied += 1;
                    }
                }
            }
            Ok(JsValue::undefined())
        })
    });

    let mut init = ObjectInitializer::new(ctx);
    init
        .property(js_string!(NODE_ID_KEY), js_string!(id.to_string()), Attribute::READONLY)
        .accessor(js_string!("fontFamily"), Some(g_family), Some(s_family), Attribute::all())
        .accessor(js_string!("fontSize"), Some(g_size), Some(s_size), Attribute::all())
        .accessor(js_string!("fontWeight"), Some(g_weight), Some(s_weight), Attribute::all())
        .accessor(js_string!("italic"), Some(g_italic), Some(s_italic), Attribute::all())
        .accessor(js_string!("align"), Some(g_align), Some(s_align), Attribute::all())
        .accessor(js_string!("verticalAlign"), Some(g_valign), Some(s_valign), Attribute::all())
        .accessor(js_string!("lineHeight"), Some(g_lh), Some(s_lh), Attribute::all())
        .accessor(js_string!("letterSpacing"), Some(g_ls), Some(s_ls), Attribute::all())
        .accessor(js_string!("overflow"), Some(g_ov), Some(s_ov), Attribute::all())
        .accessor(js_string!("transform"), Some(g_tf), Some(s_tf), Attribute::all())
        .accessor(js_string!("spans"), Some(g_spans), Some(s_spans), Attribute::all())
        .function(NativeFunction::from_fn_ptr(text_style_fn_set_background), js_string!("setBackground"), 1)
        ;
    crate::host_ext::attach_text_style_extensions(&mut init);
    init.build()
}

fn text_style_fn_set_background(this: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let id = extract_node_id(this, ctx)?;
    let first = args.first().cloned().unwrap_or(JsValue::null());
    let opt = if first.is_null() || first.is_undefined() { None } else { Some(js_to_json(&first, ctx)?) };
    with_bridge_mut(ctx, |b| {
        ensure_mutations_allowed(b, "node.textStyle.setBackground")?;
        if let Some(n) = find_node_any_mut(b, id) {
            if let Content::Text(ref mut d) = n.content {
                if let Some(v) = opt {
                    let mut bg = d.background.clone().unwrap_or(TextBackground {
                        paint: Bindable::Static(Paint::solid(Color::hex("#000000AA"))),
                        padding: Vec2::new(16.0, 8.0),
                        corner_radius: 12.0,
                        mode: TextBackgroundMode::Box,
                    });
                    if let Some(m) = v.as_object() {
                        if let Some(c) = m.get("color").and_then(Value::as_str) {
                            bg.paint = Bindable::Static(Paint::solid(Color::hex(c)));
                        }
                        if let Some(px) = m.get("paddingX").and_then(Value::as_f64) {
                            bg.padding.x = px.max(0.0) as f32;
                        }
                        if let Some(py) = m.get("paddingY").and_then(Value::as_f64) {
                            bg.padding.y = py.max(0.0) as f32;
                        }
                        if let Some(r) = m.get("radius").or_else(|| m.get("cornerRadius")).and_then(Value::as_f64) {
                            bg.corner_radius = r.max(0.0) as f32;
                        }
                        if let Some(mode_str) = m.get("mode").and_then(Value::as_str) {
                            if let Ok(mode) = serde_json::from_value::<TextBackgroundMode>(Value::String(mode_str.to_lowercase())) {
                                bg.mode = mode;
                            }
                        }
                    }
                    d.background = Some(bg);
                } else {
                    d.background = None;
                }
                b.mutations_applied += 1;
            }
        }
        Ok(JsValue::undefined())
    })
}

fn build_media_proxy(id: Uuid, ctx: &mut Context) -> JsObject {
    let g_src = make_getter(ctx, |this, _, c| {
        let id = extract_node_id(this, c)?;
        with_bridge(c, |b| {
            let s = find_node_any(b, id).and_then(|n| match &n.content {
                Content::Image { src, .. } | Content::Video { src, .. } | Content::Audio { src, .. } => Some(src.fallback().clone()),
                _ => None,
            }).unwrap_or_default();
            Ok(JsValue::from(js_string!(s)))
        })
    });
    let s_src = make_setter(ctx, |this, args, c| {
        let id = extract_node_id(this, c)?;
        let v = args.first().map(|a| a.to_string(c)).transpose()?.map(|s| s.to_std_string_escaped()).unwrap_or_default();
        with_bridge_mut(c, |b| {
            ensure_mutations_allowed(b, "node.media.src")?;
            if let Some(n) = find_node_any_mut(b, id) {
                match &mut n.content {
                    Content::Image { src, .. } | Content::Video { src, .. } | Content::Audio { src, .. } => {
                        *src = Bindable::Static(v);
                        b.mutations_applied += 1;
                    }
                    _ => {}
                }
            }
            Ok(JsValue::undefined())
        })
    });
    let g_fit = make_getter(ctx, |this, _, c| {
        let id = extract_node_id(this, c)?;
        with_bridge(c, |b| {
            let s = find_node_any(b, id).and_then(|n| match &n.content {
                Content::Image { fit, .. } | Content::Video { fit, .. } => serde_json::to_value(fit).ok(),
                _ => None,
            }).and_then(|v| v.as_str().map(ToString::to_string)).unwrap_or_else(|| "contain".into());
            Ok(JsValue::from(js_string!(s)))
        })
    });
    let s_fit = make_setter(ctx, |this, args, c| {
        let id = extract_node_id(this, c)?;
        let raw = args.first().map(|a| a.to_string(c)).transpose()?.map(|s| s.to_std_string_escaped()).unwrap_or_default();
        with_bridge_mut(c, |b| {
            ensure_mutations_allowed(b, "node.media.fit")?;
            if let Ok(f) = serde_json::from_value::<MediaFit>(Value::String(raw.to_lowercase())) {
                if let Some(n) = find_node_any_mut(b, id) {
                    match &mut n.content {
                        Content::Image { fit, .. } | Content::Video { fit, .. } => { *fit = f; b.mutations_applied += 1; }
                        _ => {}
                    }
                }
            }
            Ok(JsValue::undefined())
        })
    });
    let g_in = make_getter(ctx, |this, _, c| {
        let id = extract_node_id(this, c)?;
        with_bridge(c, |b| {
            let v = find_node_any(b, id).and_then(|n| match &n.content {
                Content::Video { in_point, .. } | Content::Audio { in_point, .. } => Some(*in_point),
                _ => None,
            }).unwrap_or(0.0);
            Ok(JsValue::from(v))
        })
    });
    let s_in = make_setter(ctx, |this, args, c| {
        let id = extract_node_id(this, c)?;
        let v = args.first().map(|a| a.to_number(c)).transpose()?.unwrap_or(0.0).max(0.0);
        with_bridge_mut(c, |b| {
            ensure_mutations_allowed(b, "node.media.inPoint")?;
            if let Some(n) = find_node_any_mut(b, id) {
                match &mut n.content {
                    Content::Video { in_point, .. } | Content::Audio { in_point, .. } => { *in_point = v; b.mutations_applied += 1; }
                    _ => {}
                }
            }
            Ok(JsValue::undefined())
        })
    });
    let g_speed = make_getter(ctx, |this, _, c| {
        let id = extract_node_id(this, c)?;
        with_bridge(c, |b| {
            let v = find_node_any(b, id).and_then(|n| match &n.content {
                Content::Video { speed, .. } | Content::Audio { speed, .. } => Some(*speed),
                _ => None,
            }).unwrap_or(1.0);
            Ok(JsValue::from(v))
        })
    });
    let s_speed = make_setter(ctx, |this, args, c| {
        let id = extract_node_id(this, c)?;
        let v = args.first().map(|a| a.to_number(c)).transpose()?.unwrap_or(1.0).clamp(0.1, 16.0);
        with_bridge_mut(c, |b| {
            ensure_mutations_allowed(b, "node.media.speed")?;
            if let Some(n) = find_node_any_mut(b, id) {
                match &mut n.content {
                    Content::Video { speed, .. } | Content::Audio { speed, .. } => { *speed = v; b.mutations_applied += 1; }
                    _ => {}
                }
            }
            Ok(JsValue::undefined())
        })
    });
    let g_rev = make_getter(ctx, |this, _, c| {
        let id = extract_node_id(this, c)?;
        with_bridge(c, |b| {
            let v = find_node_any(b, id).and_then(|n| match &n.content {
                Content::Video { reversed, .. } => Some(*reversed),
                _ => None,
            }).unwrap_or(false);
            Ok(JsValue::from(v))
        })
    });
    let s_rev = make_setter(ctx, |this, args, c| {
        let id = extract_node_id(this, c)?;
        let v = args.first().map(|a| a.to_boolean()).unwrap_or(false);
        with_bridge_mut(c, |b| {
            ensure_mutations_allowed(b, "node.media.reversed")?;
            if let Some(n) = find_node_any_mut(b, id) {
                if let Content::Video { reversed, .. } = &mut n.content { *reversed = v; b.mutations_applied += 1; }
            }
            Ok(JsValue::undefined())
        })
    });
    let g_loop = make_getter(ctx, |this, _, c| {
        let id = extract_node_id(this, c)?;
        with_bridge(c, |b| {
            let v = find_node_any(b, id).and_then(|n| match &n.content {
                Content::Video { loop_media, .. } | Content::Audio { loop_media, .. } => Some(*loop_media),
                _ => None,
            }).unwrap_or(false);
            Ok(JsValue::from(v))
        })
    });
    let s_loop = make_setter(ctx, |this, args, c| {
        let id = extract_node_id(this, c)?;
        let v = args.first().map(|a| a.to_boolean()).unwrap_or(false);
        with_bridge_mut(c, |b| {
            ensure_mutations_allowed(b, "node.media.loop")?;
            if let Some(n) = find_node_any_mut(b, id) {
                match &mut n.content {
                    Content::Video { loop_media, .. } | Content::Audio { loop_media, .. } => { *loop_media = v; b.mutations_applied += 1; }
                    _ => {}
                }
            }
            Ok(JsValue::undefined())
        })
    });

    ObjectInitializer::new(ctx)
        .property(js_string!(NODE_ID_KEY), js_string!(id.to_string()), Attribute::READONLY)
        .accessor(js_string!("src"), Some(g_src), Some(s_src), Attribute::all())
        .accessor(js_string!("fit"), Some(g_fit), Some(s_fit), Attribute::all())
        .accessor(js_string!("inPoint"), Some(g_in), Some(s_in), Attribute::all())
        .accessor(js_string!("speed"), Some(g_speed), Some(s_speed), Attribute::all())
        .accessor(js_string!("reversed"), Some(g_rev), Some(s_rev), Attribute::all())
        .accessor(js_string!("loop"), Some(g_loop), Some(s_loop), Attribute::all())
        .build()
}

fn build_path_proxy(id: Uuid, ctx: &mut Context) -> JsObject {
    let g_d = make_getter(ctx, |this, _, c| {
        let id = extract_node_id(this, c)?;
        with_bridge(c, |b| {
            let s = find_node_any(b, id).and_then(|n| match &n.content {
                Content::Shape { geometry: ShapeGeometry::Path { d, .. }, .. } => Some(d.fallback().clone()),
                _ => None,
            }).unwrap_or_default();
            Ok(JsValue::from(js_string!(s)))
        })
    });
    let s_d = make_setter(ctx, |this, args, c| {
        let id = extract_node_id(this, c)?;
        let v = args.first().map(|a| a.to_string(c)).transpose()?.map(|s| s.to_std_string_escaped()).unwrap_or_default();
        with_bridge_mut(c, |b| {
            ensure_mutations_allowed(b, "node.path.d")?;
            if let Some(n) = find_node_any_mut(b, id) {
                if let Content::Shape { geometry: ShapeGeometry::Path { d, .. }, .. } = &mut n.content {
                    *d = Bindable::Static(v);
                    b.mutations_applied += 1;
                }
            }
            Ok(JsValue::undefined())
        })
    });
    let g_ts = make_getter(ctx, |this, _, c| {
        let id = extract_node_id(this, c)?;
        with_bridge(c, |b| {
            let v = find_node_any(b, id).and_then(|n| match &n.content {
                Content::Shape { geometry: ShapeGeometry::Path { trim_start, .. }, .. } => Some(*trim_start),
                _ => None,
            }).unwrap_or(0.0);
            Ok(JsValue::from(f64::from(v)))
        })
    });
    let s_ts = make_setter(ctx, |this, args, c| {
        let id = extract_node_id(this, c)?;
        let v = args.first().map(|a| a.to_number(c)).transpose()?.unwrap_or(0.0).clamp(0.0, 1.0) as f32;
        with_bridge_mut(c, |b| {
            ensure_mutations_allowed(b, "node.path.trimStart")?;
            if let Some(n) = find_node_any_mut(b, id) {
                if let Content::Shape { geometry: ShapeGeometry::Path { trim_start, .. }, .. } = &mut n.content {
                    *trim_start = v;
                    b.mutations_applied += 1;
                }
            }
            Ok(JsValue::undefined())
        })
    });
    let g_te = make_getter(ctx, |this, _, c| {
        let id = extract_node_id(this, c)?;
        with_bridge(c, |b| {
            let v = find_node_any(b, id).and_then(|n| match &n.content {
                Content::Shape { geometry: ShapeGeometry::Path { trim_end, .. }, .. } => Some(*trim_end),
                _ => None,
            }).unwrap_or(1.0);
            Ok(JsValue::from(f64::from(v)))
        })
    });
    let s_te = make_setter(ctx, |this, args, c| {
        let id = extract_node_id(this, c)?;
        let v = args.first().map(|a| a.to_number(c)).transpose()?.unwrap_or(1.0).clamp(0.0, 1.0) as f32;
        with_bridge_mut(c, |b| {
            ensure_mutations_allowed(b, "node.path.trimEnd")?;
            if let Some(n) = find_node_any_mut(b, id) {
                if let Content::Shape { geometry: ShapeGeometry::Path { trim_end, .. }, .. } = &mut n.content {
                    *trim_end = v;
                    b.mutations_applied += 1;
                }
            }
            Ok(JsValue::undefined())
        })
    });
    let g_to = make_getter(ctx, |this, _, c| {
        let id = extract_node_id(this, c)?;
        with_bridge(c, |b| {
            let v = find_node_any(b, id).and_then(|n| match &n.content {
                Content::Shape { geometry: ShapeGeometry::Path { trim_offset, .. }, .. } => Some(*trim_offset),
                _ => None,
            }).unwrap_or(0.0);
            Ok(JsValue::from(f64::from(v)))
        })
    });
    let s_to = make_setter(ctx, |this, args, c| {
        let id = extract_node_id(this, c)?;
        let v = args.first().map(|a| a.to_number(c)).transpose()?.unwrap_or(0.0) as f32;
        with_bridge_mut(c, |b| {
            ensure_mutations_allowed(b, "node.path.trimOffset")?;
            if let Some(n) = find_node_any_mut(b, id) {
                if let Content::Shape { geometry: ShapeGeometry::Path { trim_offset, .. }, .. } = &mut n.content {
                    *trim_offset = v;
                    b.mutations_applied += 1;
                }
            }
            Ok(JsValue::undefined())
        })
    });

    let mut init = ObjectInitializer::new(ctx);
    init
        .property(js_string!(NODE_ID_KEY), js_string!(id.to_string()), Attribute::READONLY)
        .accessor(js_string!("d"), Some(g_d), Some(s_d), Attribute::all())
        .accessor(js_string!("trimStart"), Some(g_ts), Some(s_ts), Attribute::all())
        .accessor(js_string!("trimEnd"), Some(g_te), Some(s_te), Attribute::all())
        .accessor(js_string!("trimOffset"), Some(g_to), Some(s_to), Attribute::all())
        ;
    crate::host_ext::attach_path_extensions(&mut init);
    init.build()
}

fn build_anim_proxy(id: Uuid, ctx: &mut Context) -> JsObject {
    let g_tracks = make_getter(ctx, |this, _, c| {
        let id = extract_node_id(this, c)?;
        let val = with_bridge(c, |b| {
            let keys: Vec<Value> = find_node_any(b, id)
                .map(|n| n.anim.tracks.keys().cloned().map(Value::String).collect())
                .unwrap_or_default();
            Ok(Value::Array(keys))
        })?;
        json_to_js(&val, c)
    });

    let mut init = ObjectInitializer::new(ctx);
    init
        .property(js_string!(NODE_ID_KEY), js_string!(id.to_string()), Attribute::READONLY)
        .accessor(js_string!("tracks"), Some(g_tracks), None, Attribute::all())
        .function(NativeFunction::from_fn_ptr(anim_fn_set_keyframe), js_string!("setKeyframe"), 4)
        .function(NativeFunction::from_fn_ptr(anim_fn_clear_track), js_string!("clearTrack"), 1)
        .function(NativeFunction::from_fn_ptr(anim_fn_clear_all), js_string!("clearAll"), 0)
        ;
    crate::host_ext::attach_anim_extensions(&mut init);
    init.build()
}

fn anim_fn_set_keyframe(this: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let id = extract_node_id(this, ctx)?;
    let path = args.first().map(|a| a.to_string(ctx)).transpose()?.map(|s| s.to_std_string_escaped()).unwrap_or_default();
    let time = args.get(1).map(|a| a.to_number(ctx)).transpose()?.unwrap_or(0.0).max(0.0);
    let val_json = args.get(2).map(|a| js_to_json(a, ctx)).transpose()?.unwrap_or(Value::Null);
    let easing_str = args.get(3).and_then(|a| if a.is_undefined() || a.is_null() { None } else { a.to_string(ctx).ok().map(|s| s.to_std_string_escaped()) });

    let anim_val = match &val_json {
        Value::Number(n) => AnimValue::Float(n.as_f64().unwrap_or(0.0) as f32),
        Value::String(s) => AnimValue::Color(Color::hex(s)),
        Value::Array(a) if a.len() >= 2 => AnimValue::Vec2(Vec2::new(
            a[0].as_f64().unwrap_or(0.0) as f32,
            a[1].as_f64().unwrap_or(0.0) as f32,
        )),
        _ => return Err(err_msg("Nilai keyframe harus berupa angka, [x, y], atau warna #hex")),
    };
    let easing = easing_str
        .as_deref()
        .map(crate::host_ext::parse_easing_any)
        .unwrap_or(EasingKind::Linear);

    with_bridge_mut(ctx, |b| {
        ensure_mutations_allowed(b, "node.anim.setKeyframe")?;
        if let Some(n) = find_node_any_mut(b, id) {
            let track = n.anim.tracks.entry(path).or_default();
            track.keyframes.retain(|kf| (kf.time - time).abs() > 1e-4);
            track.keyframes.push(TrackKeyframe { time, from_end: false, value: anim_val, easing });
            track.keyframes.sort_by(|a, b| a.time.partial_cmp(&b.time).unwrap_or(std::cmp::Ordering::Equal));
            b.mutations_applied += 1;
        }
        Ok(JsValue::undefined())
    })
}

fn anim_fn_clear_track(this: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let id = extract_node_id(this, ctx)?;
    let path = args.first().map(|a| a.to_string(ctx)).transpose()?.map(|s| s.to_std_string_escaped()).unwrap_or_default();
    with_bridge_mut(ctx, |b| {
        ensure_mutations_allowed(b, "node.anim.clearTrack")?;
        if let Some(n) = find_node_any_mut(b, id) {
            n.anim.tracks.remove(&path);
            b.mutations_applied += 1;
        }
        Ok(JsValue::undefined())
    })
}

fn anim_fn_clear_all(this: &JsValue, _args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let id = extract_node_id(this, ctx)?;
    with_bridge_mut(ctx, |b| {
        ensure_mutations_allowed(b, "node.anim.clearAll")?;
        if let Some(n) = find_node_any_mut(b, id) {
            n.anim.tracks.clear();
            b.mutations_applied += 1;
        }
        Ok(JsValue::undefined())
    })
}

fn node_fn_add_effect(this: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let parent_id = extract_node_id(this, ctx)?;
    let effect_id = args
        .first()
        .map(|a| a.to_string(ctx))
        .transpose()?
        .map(|s| s.to_std_string_escaped())
        .unwrap_or_default();
    if effect_id.trim().is_empty() {
        return Err(err_msg("addEffect membutuhkan effectId (mis. \"base:blur\")"));
    }
    let params_val = args.get(1).and_then(|a| if a.is_undefined() || a.is_null() { None } else { js_to_json(a, ctx).ok() });
    let custom_name = args.get(2).and_then(|a| if a.is_undefined() || a.is_null() { None } else { a.to_string(ctx).ok().map(|s| s.to_std_string_escaped()) });

    let new_id = with_bridge_mut(ctx, |b| {
        ensure_mutations_allowed(b, "node.addEffect")?;
        if b.created_nodes_count >= MAX_CREATED_NODES_PER_EVAL {
            return Err(err_msg("Batas pembuatan node per evaluasi tercapai"));
        }
        let mut spec = EffectSpec::new(effect_id.clone());
        if let Some(Value::Object(map)) = params_val {
            for (k, v) in map {
                spec.params.insert(k, Bindable::Static(json_to_param_value(&v)));
            }
        }
        let label = custom_name.unwrap_or_else(|| effect_id.clone());
        let mut fx = Node::new(label, Content::Effect(spec)).with_frame(Frame::full());
        fx.timing.start = 0.0;
        fx.timing.duration = None;
        let fx_id = fx.id;
        if let Some(parent) = find_node_any_mut(b, parent_id) {
            parent.children.push(fx);
            b.created_nodes_count += 1;
            b.mutations_applied += 1;
            Ok(Some(fx_id))
        } else {
            Ok(None)
        }
    })?;

    match new_id {
        Some(id) => Ok(JsValue::from(build_node_proxy(id, ctx))),
        None => Ok(JsValue::null()),
    }
}

fn node_fn_get_effects(this: &JsValue, _args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let id = extract_node_id(this, ctx)?;
    let ids = with_bridge(ctx, |b| {
        let list: Vec<Uuid> = find_node_any(b, id)
            .map(|n| {
                n.children
                    .iter()
                    .filter(|c| matches!(c.content, Content::Effect(_)))
                    .map(|c| c.id)
                    .collect()
            })
            .unwrap_or_default();
        Ok(list)
    })?;
    let arr = JsArray::new(ctx);
    for fx_id in ids {
        arr.push(JsValue::from(build_node_proxy(fx_id, ctx)), ctx)?;
    }
    Ok(arr.into())
}

fn node_fn_set_effect_param(this: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let id = extract_node_id(this, ctx)?;
    let a0 = args.first().map(|a| a.to_string(ctx)).transpose()?.map(|s| s.to_std_string_escaped()).unwrap_or_default();
    let a1 = args.get(1).cloned().unwrap_or(JsValue::undefined());
    let a2 = args.get(2).cloned();

    // Support both:
    //   effectNode.setEffectParam("radius", 12)
    //   parentNode.setEffectParam("base:blur", "radius", 12)
    let (target_fx, param_key, val_js) = if let Some(v) = a2 {
        let key = a1.to_string(ctx)?.to_std_string_escaped();
        (Some(a0), key, v)
    } else {
        (None, a0, a1)
    };
    let val_json = js_to_json(&val_js, ctx)?;
    let pv = json_to_param_value(&val_json);

    let updated = with_bridge_mut(ctx, |b| {
        ensure_mutations_allowed(b, "node.setEffectParam")?;
        if let Some(n) = find_node_any_mut(b, id) {
            if let Some(ref fx_key) = target_fx {
                for ch in &mut n.children {
                    if let Content::Effect(ref mut spec) = ch.content {
                        if spec.id == *fx_key || ch.name == *fx_key {
                            spec.params.insert(param_key.clone(), Bindable::Static(pv.clone()));
                            b.mutations_applied += 1;
                            return Ok(true);
                        }
                    }
                }
            } else if let Content::Effect(ref mut spec) = n.content {
                spec.params.insert(param_key, Bindable::Static(pv));
                b.mutations_applied += 1;
                return Ok(true);
            }
        }
        Ok(false)
    })?;
    Ok(JsValue::from(updated))
}

fn node_fn_remove_effect(this: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let id = extract_node_id(this, ctx)?;
    let target = args.first().map(|a| a.to_string(ctx)).transpose()?.map(|s| s.to_std_string_escaped()).unwrap_or_default();
    let removed = with_bridge_mut(ctx, |b| {
        ensure_mutations_allowed(b, "node.removeEffect")?;
        if let Some(n) = find_node_any_mut(b, id) {
            let before = n.children.len();
            n.children.retain(|ch| match &ch.content {
                Content::Effect(spec) => spec.id != target && ch.name != target,
                _ => true,
            });
            if n.children.len() < before {
                b.mutations_applied += 1;
                return Ok(true);
            }
        }
        Ok(false)
    })?;
    Ok(JsValue::from(removed))
}
