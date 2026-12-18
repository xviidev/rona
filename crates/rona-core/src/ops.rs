//! Operasi manipulasi pohon `Scene` / `Node` satu pintu (Schema v1).
//!
//! Digunakan bersama oleh `rona-workspace`, `rona-script`, `rona-mcp`, maupun controller Tauri
//! untuk penyisipan, pemindahan (reparenting), penghapusan, dan patching properti node.

use serde_json::{Map, Value};
use uuid::Uuid;

use crate::primitives::{Color, Length, SizeSpec, Vec2};
use crate::scene::{Node, Scene};
use crate::style::{Bindable, Paint};

/// Deep-merge JSON rekursif (RFC 7396).
pub fn json_deep_merge(target: &mut Value, patch: &Value) {
    match (target, patch) {
        (Value::Object(t_map), Value::Object(p_map)) => {
            for (k, v) in p_map {
                if let Some(existing) = t_map.get_mut(k) {
                    json_deep_merge(existing, v);
                } else {
                    t_map.insert(k.clone(), v.clone());
                }
            }
        }
        (slot, new_val) => *slot = new_val.clone(),
    }
}

/// Menyisipkan `node` ke induk `parent_id` (atau `scene.root` jika `None`) pada indeks opsional.
pub fn insert_node(
    scene: &mut Scene,
    parent_id: Option<Uuid>,
    index: Option<usize>,
    node: Node,
) -> bool {
    let target = match parent_id {
        Some(pid) => match scene.find_node_mut(pid) {
            Some(n) => n,
            None => return false,
        },
        None => &mut scene.root,
    };
    match index {
        Some(idx) if idx <= target.children.len() => target.children.insert(idx, node),
        _ => target.children.push(node),
    }
    true
}

/// Menghapus dan mengembalikan `Node` berdasarkan `id` (tidak menghapus `scene.root`).
pub fn remove_node(scene: &mut Scene, id: Uuid) -> Option<Node> {
    if scene.root.id == id {
        return None;
    }
    remove_recursive(&mut scene.root, id)
}

fn remove_recursive(parent: &mut Node, id: Uuid) -> Option<Node> {
    if let Some(pos) = parent.children.iter().position(|c| c.id == id) {
        return Some(parent.children.remove(pos));
    }
    for child in &mut parent.children {
        if let Some(found) = remove_recursive(child, id) {
            return Some(found);
        }
    }
    None
}

/// Memindahkan (reparent) sebuah `Node` ke induk baru pada indeks opsional (mencegah siklus).
pub fn move_node(
    scene: &mut Scene,
    node_id: Uuid,
    new_parent_id: Uuid,
    index: Option<usize>,
) -> bool {
    if node_id == scene.root.id || node_id == new_parent_id {
        return false;
    }
    // Cegah memindahkan node ke dalam turunannya sendiri.
    if let Some(node) = scene.find_node(node_id) {
        if node.find(new_parent_id).is_some() {
            return false;
        }
    } else {
        return false;
    }
    if scene.find_node(new_parent_id).is_none() {
        return false;
    }

    let Some(extracted) = remove_node(scene, node_id) else {
        return false;
    };
    insert_node(scene, Some(new_parent_id), index, extracted)
}

/// Membangun indeks `NodeId -> ParentId` untuk lookup $O(1)$ di `rona-workspace`.
pub fn build_parent_index(scene: &Scene) -> std::collections::HashMap<Uuid, Option<Uuid>> {
    let mut map = std::collections::HashMap::new();
    collect_parents(&scene.root, None, &mut map);
    map
}

fn collect_parents(
    node: &Node,
    parent_id: Option<Uuid>,
    map: &mut std::collections::HashMap<Uuid, Option<Uuid>>,
) {
    map.insert(node.id, parent_id);
    for child in &node.children {
        collect_parents(child, Some(node.id), map);
    }
}

/// Menerapkan patch properti datar yang umum (`name`, `visible`, `locked`, `x`, `y`, `width`,
/// `height`, `z`, `rotation`, `scale`, `opacity`, `fill`, `start`, `duration`, `volume`, `muted`, `pan`).
pub fn apply_flat_patch(node: &mut Node, props: &Map<String, Value>) {
    if let Some(v) = props.get("name").and_then(Value::as_str) {
        node.name = v.to_string();
    }
    if let Some(v) = props.get("role") {
        node.role = v.as_str().map(ToOwned::to_owned);
    }
    if let Some(v) = props.get("visible").and_then(Value::as_bool) {
        node.visible = v;
    }
    if let Some(v) = props.get("locked").and_then(Value::as_bool) {
        node.locked = v;
    }
    if let Some(v) = props.get("x") {
        if let Some(n) = v.as_f64() {
            node.frame.x = Length::Px(n as f32);
        } else if let Ok(l) = serde_json::from_value::<Length>(v.clone()) {
            node.frame.x = l;
        }
    }
    if let Some(v) = props.get("y") {
        if let Some(n) = v.as_f64() {
            node.frame.y = Length::Px(n as f32);
        } else if let Ok(l) = serde_json::from_value::<Length>(v.clone()) {
            node.frame.y = l;
        }
    }
    if let Some(v) = props.get("width") {
        if let Some(n) = v.as_f64() {
            node.frame.width = SizeSpec::px((n as f32).max(0.0));
        } else if let Ok(s) = serde_json::from_value::<SizeSpec>(v.clone()) {
            node.frame.width = s;
        }
    }
    if let Some(v) = props.get("height") {
        if let Some(n) = v.as_f64() {
            node.frame.height = SizeSpec::px((n as f32).max(0.0));
        } else if let Ok(s) = serde_json::from_value::<SizeSpec>(v.clone()) {
            node.frame.height = s;
        }
    }
    if let Some(v) = props.get("z").and_then(Value::as_i64) {
        node.frame.z = v as i32;
    }
    if let Some(v) = props.get("rotation").and_then(Value::as_f64) {
        node.transform.rotation = v as f32;
    }
    if let Some(v) = props
        .get("scale")
        .and_then(|v| serde_json::from_value::<Vec2>(v.clone()).ok())
    {
        node.transform.scale = v;
    }
    if let Some(v) = props
        .get("skew")
        .and_then(|v| serde_json::from_value::<Vec2>(v.clone()).ok())
    {
        node.transform.skew = v;
    }
    if let Some(v) = props
        .get("anchor")
        .and_then(|v| serde_json::from_value::<Vec2>(v.clone()).ok())
    {
        node.transform.anchor = v;
    }
    if let Some(v) = props.get("opacity").and_then(Value::as_f64) {
        node.style.opacity = (v as f32).clamp(0.0, 1.0);
    }
    if let Some(v) = props.get("fill").and_then(Value::as_str) {
        node.style
            .set_primary_fill(Some(Bindable::Static(Paint::Solid(Color::hex(v)))));
    }
    if let Some(v) = props.get("start").and_then(Value::as_f64) {
        node.timing.start = v.max(0.0);
    }
    if let Some(v) = props.get("duration").and_then(Value::as_f64) {
        if v >= 0.0 {
            node.timing.duration = Some(v);
        }
    }
    if let Some(v) = props.get("volume").and_then(Value::as_f64) {
        node.audio.volume = (v as f32).clamp(0.0, 4.0);
    }
    if let Some(v) = props.get("muted").and_then(Value::as_bool) {
        node.audio.muted = v;
    }
    if let Some(v) = props.get("pan").and_then(Value::as_f64) {
        node.audio.pan = (v as f32).clamp(-1.0, 1.0);
    }
}
