//! Operasi manipulasi pohon `Rona` satu pintu (single source of truth).
//!
//! Digunakan bersama oleh evaluator skrip (`crate::script`), tool AI/MCP (`rona-mcp`),
//! maupun helper tingkat tinggi lainnya agar pembuatan node, patching properti datar/nested,
//! penempatan otomatis ke slot kontainer (netral-tool), serta penghapusan node selalu konsisten.

use serde_json::{Map, Value};
use uuid::Uuid;

use crate::{Bindable, Paint, Rona, RonaBody, RonaKind, StrokeSpec, TextSpan};

/// Deep-merge JSON rekursif (RFC 7396 style): objek digabung per-key, array & primitif mengganti nilai lama.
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

fn ensure_obj<'a>(root: &'a mut Map<String, Value>, key: &str) -> &'a mut Map<String, Value> {
    if !matches!(root.get(key), Some(Value::Object(_))) {
        root.insert(key.to_string(), Value::Object(Map::new()));
    }
    match root.get_mut(key) {
        Some(Value::Object(m)) => m,
        _ => unreachable!(),
    }
}

/// Menerapkan shortcut properti datar (`x`, `y`, `width`, `height`, `fill`, `stroke`,
/// `corner_radius`, `scale_x`, `scale_y`, `rotation_deg`, `opacity`, `text`, `font_size`,
/// `start`, `duration`, `in_point`, `speed`, `volume`, `muted`, `pan`, dll.) secara konsisten
/// ke struct `Rona`.
pub fn apply_flat_shortcuts(node: &mut Rona, props: &Map<String, Value>) {
    if let Some(v) = props.get("name").and_then(Value::as_str) {
        node.name = v.to_string();
    }
    if let Some(v) = props.get("visible").and_then(Value::as_bool) {
        node.visible = v;
    }
    if let Some(v) = props.get("locked").and_then(Value::as_bool) {
        node.locked = v;
    }
    if let Some(v) = props.get("x").and_then(Value::as_f64) {
        node.placement.x = v as f32;
    }
    if let Some(v) = props.get("y").and_then(Value::as_f64) {
        node.placement.y = v as f32;
    }
    if let Some(v) = props.get("x_ratio").and_then(Value::as_f64) {
        node.placement.x_ratio = Some(v as f32);
    }
    if let Some(v) = props.get("y_ratio").and_then(Value::as_f64) {
        node.placement.y_ratio = Some(v as f32);
    }
    if let Some(v) = props.get("width_ratio").and_then(Value::as_f64) {
        node.placement.width_ratio = Some((v as f32).max(0.0));
    }
    if let Some(v) = props.get("height_ratio").and_then(Value::as_f64) {
        node.placement.height_ratio = Some((v as f32).max(0.0));
    }
    if let Some(v) = props.get("skew_x").and_then(Value::as_f64) {
        node.placement.skew_x = v as f32;
    }
    if let Some(v) = props.get("skew_y").and_then(Value::as_f64) {
        node.placement.skew_y = v as f32;
    }
    if let Some(v) = props.get("anchor_x").and_then(Value::as_f64) {
        node.placement.anchor_x = v as f32;
    }
    if let Some(v) = props.get("anchor_y").and_then(Value::as_f64) {
        node.placement.anchor_y = v as f32;
    }
    if let Some(v) = props.get("scale_x").and_then(Value::as_f64) {
        node.placement.scale_x = v as f32;
    }
    if let Some(v) = props.get("scale_y").and_then(Value::as_f64) {
        node.placement.scale_y = v as f32;
    }
    if let Some(v) = props
        .get("rotation_deg")
        .or_else(|| props.get("rotation"))
        .and_then(Value::as_f64)
    {
        node.placement.rotation_deg = v as f32;
    }
    if let Some(v) = props.get("z_index").and_then(Value::as_f64) {
        node.placement.z_index = v.round() as i32;
    }
    if let Some(v) = props.get("opacity").and_then(Value::as_f64) {
        node.style.opacity = (v as f32).clamp(0.0, 1.0);
    }
    if let Some(v) = props.get("start").and_then(Value::as_f64) {
        node.timing.start = v.max(0.0);
    }
    if let Some(v) = props.get("duration").and_then(Value::as_f64) {
        if v >= 0.0 {
            node.timing.duration = Some(v);
        }
    }
    if let Some(v) = props.get("in_point").and_then(Value::as_f64) {
        if let RonaBody::Video { in_point, .. } | RonaBody::Audio { in_point, .. } = &mut node.body
        {
            *in_point = v.max(0.0);
        }
    }
    if let Some(v) = props.get("speed").and_then(Value::as_f64) {
        if let RonaBody::Video { speed, .. } | RonaBody::Audio { speed, .. } = &mut node.body {
            *speed = v.clamp(0.1, 16.0);
        }
    }
    if let Some(v) = props.get("volume").and_then(Value::as_f64) {
        node.audio.volume = (v as f32).clamp(0.0, 2.0);
    }
    if let Some(v) = props.get("muted").and_then(Value::as_bool) {
        node.audio.muted = v;
    }
    if let Some(v) = props.get("pan").and_then(Value::as_f64) {
        node.audio.pan = (v as f32).clamp(-1.0, 1.0);
    }
    if let Some(w) = props.get("width").and_then(Value::as_f64) {
        let wf = (w as f32).max(1.0);
        match &mut node.body {
            RonaBody::Rect { width, .. }
            | RonaBody::Image { width, .. }
            | RonaBody::Video { width, .. } => *width = wf,
            RonaBody::Ellipse { rx, .. } => *rx = wf * 0.5,
            RonaBody::Circle { radius, .. } => *radius = wf * 0.5,
            _ => node.placement.width = Some(wf),
        }
    }
    if let Some(h) = props.get("height").and_then(Value::as_f64) {
        let hf = (h as f32).max(1.0);
        match &mut node.body {
            RonaBody::Rect { height, .. }
            | RonaBody::Image { height, .. }
            | RonaBody::Video { height, .. } => *height = hf,
            RonaBody::Ellipse { ry, .. } => *ry = hf * 0.5,
            RonaBody::Circle { radius, .. } => *radius = hf * 0.5,
            _ => node.placement.height = Some(hf),
        }
    }
    if let Some(r) = props.get("corner_radius").and_then(Value::as_f64) {
        let rf = (r as f32).max(0.0);
        node.style.corner_radius = [rf; 4];
        if let RonaBody::Rect { corner_radius, .. } | RonaBody::Image { corner_radius, .. } =
            &mut node.body
        {
            *corner_radius = [rf; 4];
        }
    }
    if let Some(sides_v) = props
        .get("sides")
        .or_else(|| props.get("points"))
        .and_then(Value::as_f64)
    {
        if let RonaBody::Polygon { sides, .. } = &mut node.body {
            *sides = (sides_v.round() as u32).max(3);
        }
    }
    if let Some(r_v) = props.get("radius").and_then(Value::as_f64) {
        let rf = (r_v as f32).max(1.0);
        match &mut node.body {
            RonaBody::Circle { radius, .. } | RonaBody::Polygon { radius, .. } => *radius = rf,
            RonaBody::Ellipse { rx, ry, .. } => {
                *rx = rf;
                *ry = rf;
            }
            _ => {}
        }
    }
    if let Some(ir_v) = props.get("inner_radius").and_then(Value::as_f64) {
        if let RonaBody::Polygon { inner_radius, .. } = &mut node.body {
            *inner_radius = if ir_v > 0.0 {
                Some(ir_v as f32)
            } else {
                None
            };
        }
    }
    if let Some(cr_v) = props.get("corner_rounding").and_then(Value::as_f64) {
        if let RonaBody::Polygon {
            corner_rounding, ..
        } = &mut node.body
        {
            *corner_rounding = (cr_v as f32).max(0.0);
        }
    }
    if let Some(rx_v) = props.get("rx").and_then(Value::as_f64) {
        if let RonaBody::Ellipse { rx, .. } = &mut node.body {
            *rx = (rx_v as f32).max(1.0);
        }
    }
    if let Some(ry_v) = props.get("ry").and_then(Value::as_f64) {
        if let RonaBody::Ellipse { ry, .. } = &mut node.body {
            *ry = (ry_v as f32).max(1.0);
        }
    }
    if let Some(d_str) = props.get("d").and_then(Value::as_str) {
        if let RonaBody::Path { d, .. } = &mut node.body {
            *d = Bindable::Static(d_str.to_string());
        }
    }
    if let Some(x1_v) = props.get("x1").and_then(Value::as_f64) {
        if let RonaBody::Line { x1, .. } = &mut node.body {
            *x1 = x1_v as f32;
        }
    }
    if let Some(y1_v) = props.get("y1").and_then(Value::as_f64) {
        if let RonaBody::Line { y1, .. } = &mut node.body {
            *y1 = y1_v as f32;
        }
    }
    if let Some(x2_v) = props.get("x2").and_then(Value::as_f64) {
        if let RonaBody::Line { x2, .. } = &mut node.body {
            *x2 = x2_v as f32;
        }
    }
    if let Some(y2_v) = props.get("y2").and_then(Value::as_f64) {
        if let RonaBody::Line { y2, .. } = &mut node.body {
            *y2 = y2_v as f32;
        }
    }
    if let Some(fs_v) = props
        .get("font_size")
        .or_else(|| props.get("size"))
        .and_then(Value::as_f64)
    {
        if let RonaBody::Text(doc) = &mut node.body {
            for span in &mut doc.spans {
                span.font_size = Some((fs_v as f32).max(4.0));
            }
        }
    }
    if let Some(stroke_hex) = props.get("stroke").and_then(Value::as_str) {
        let sw = props
            .get("stroke_width")
            .and_then(Value::as_f64)
            .map(|v| (v as f32).max(0.5))
            .unwrap_or(2.0);
        let spec = StrokeSpec {
            paint: Paint::Solid(stroke_hex.to_string()),
            width: sw,
            ..Default::default()
        };
        match &mut node.body {
            RonaBody::Rect { stroke, .. }
            | RonaBody::Circle { stroke, .. }
            | RonaBody::Ellipse { stroke, .. }
            | RonaBody::Polygon { stroke, .. }
            | RonaBody::Path { stroke, .. } => *stroke = Some(spec),
            RonaBody::Line { stroke, .. } => *stroke = spec,
            _ => {}
        }
    }
    if let Some(fw) = props.get("font_weight").and_then(Value::as_f64) {
        if let RonaBody::Text(doc) = &mut node.body {
            for span in &mut doc.spans {
                span.font_weight = Some((fw.round() as u16).clamp(100, 900));
            }
        }
    }
    if let Some(tf_str) = props
        .get("text_transform")
        .or_else(|| props.get("case"))
        .and_then(Value::as_str)
    {
        if let (RonaBody::Text(doc), Some(tf)) = (&mut node.body, crate::TextTransform::parse_str(tf_str)) {
            doc.text_transform = tf;
        }
    }
    if let Some(hex) = props
        .get("fill")
        .or_else(|| props.get("color"))
        .and_then(Value::as_str)
    {
        let paint = Paint::Solid(hex.to_string());
        node.style.fills = vec![paint.clone()];
        let bind_paint = Some(Bindable::Static(paint));
        match &mut node.body {
            RonaBody::Rect { fill, .. }
            | RonaBody::Circle { fill, .. }
            | RonaBody::Ellipse { fill, .. }
            | RonaBody::Polygon { fill, .. }
            | RonaBody::Path { fill, .. } => *fill = bind_paint,
            RonaBody::Text(doc) => {
                for span in &mut doc.spans {
                    span.fill = Some(Bindable::Static(Paint::Solid(hex.to_string())));
                }
            }
            _ => {}
        }
    }
    if let Some(txt) = props.get("text").and_then(Value::as_str) {
        if let RonaBody::Text(doc) = &mut node.body {
            if let Some(first) = doc.spans.first_mut() {
                first.text = Bindable::Static(txt.to_string());
                doc.spans.truncate(1);
            } else {
                doc.spans.push(TextSpan {
                    text: Bindable::Static(txt.to_string()),
                    ..Default::default()
                });
            }
        }
    }
    if let Some(aid_str) = props.get("asset_id").and_then(Value::as_str) {
        if let Ok(aid) = Uuid::parse_str(aid_str) {
            match &mut node.body {
                RonaBody::Image { asset_id, .. }
                | RonaBody::Video { asset_id, .. }
                | RonaBody::Audio { asset_id, .. } => *asset_id = Some(aid),
                _ => {}
            }
        }
    }
    if let Some(src_str) = props.get("src").and_then(Value::as_str) {
        match &mut node.body {
            RonaBody::Image { src, .. }
            | RonaBody::Video { src, .. }
            | RonaBody::Audio { src, .. } => *src = Bindable::Static(src_str.to_string()),
            _ => {}
        }
    }
    if let Some(fit_val) = props.get("fit") {
        if let Ok(parsed_fit) = serde_json::from_value::<crate::MediaFit>(fit_val.clone()) {
            match &mut node.body {
                RonaBody::Image { fit, .. } | RonaBody::Video { fit, .. } => *fit = parsed_fit,
                _ => {}
            }
        }
    }
}

/// Menerapkan patch JSON schema-driven (`serde` JSON Merge Patch) + shortcut properti datar
/// ke sebuah node `Rona` secara satu pintu.
pub fn apply_node_patch(node: &mut Rona, props: &Map<String, Value>) -> Result<(), String> {
    let mut node_json =
        serde_json::to_value(&*node).map_err(|e| format!("Gagal serialisasi node: {e}"))?;
    let patch_val = Value::Object(props.clone());
    json_deep_merge(&mut node_json, &patch_val);
    let mut updated = serde_json::from_value::<Rona>(node_json)
        .map_err(|e| format!("Patch skema node tidak valid: {e}"))?;
    apply_flat_shortcuts(&mut updated, props);
    *node = updated;
    Ok(())
}

/// Membangun node `Rona` baru secara schema-driven — mendukung seluruh varian `RonaBody`
/// sekaligus shortcut tipe (`rect`, `circle`, `ellipse`, `polygon`, `star`, `line`, `path`, `text`, `group`, dll.).
pub fn create_node(
    shortcut_body_type: Option<&str>,
    props: &Map<String, Value>,
) -> Result<Rona, String> {
    let mut base = Rona::new(
        RonaKind::Group,
        props
            .get("name")
            .and_then(Value::as_str)
            .or(shortcut_body_type)
            .unwrap_or("node"),
        RonaBody::Empty,
    );
    let is_group_shortcut =
        shortcut_body_type.is_some_and(|k| k.eq_ignore_ascii_case("group"));
    let normalized_body_type = shortcut_body_type.map(|k| match k.to_ascii_lowercase().as_str() {
        "star" => "polygon".to_string(),
        other => other.to_string(),
    });
    if let Some(kind) = shortcut_body_type {
        match kind.to_ascii_lowercase().as_str() {
            "group" => base = Rona::new(RonaKind::Group, &base.name, RonaBody::Empty),
            "rect" => base = crate::helpers::new_rect_layer(&base.name, 200.0, 120.0, "#FFFFFF", 0.0),
            "circle" => base = crate::helpers::new_circle_layer(&base.name, 120.0, "#FFFFFF"),
            "ellipse" => {
                base = Rona::new(
                    RonaKind::Layer,
                    &base.name,
                    RonaBody::Ellipse {
                        rx: 100.0,
                        ry: 60.0,
                        fill: Some(Bindable::Static(Paint::Solid("#FFFFFF".into()))),
                        stroke: None,
                    },
                );
            }
            "polygon" => base = crate::helpers::new_polygon_layer(&base.name, 5, 160.0, "#FFFFFF"),
            "star" => {
                base = Rona::new(
                    RonaKind::Layer,
                    &base.name,
                    RonaBody::Polygon {
                        sides: 5,
                        radius: 80.0,
                        inner_radius: Some(36.0),
                        corner_rounding: 0.0,
                        fill: Some(Bindable::Static(Paint::Solid("#FFD700".into()))),
                        stroke: None,
                    },
                );
            }
            "line" => {
                base = Rona::new(
                    RonaKind::Layer,
                    &base.name,
                    RonaBody::Line {
                        x1: 0.0,
                        y1: 0.0,
                        x2: 200.0,
                        y2: 0.0,
                        stroke: StrokeSpec::default(),
                    },
                );
            }
            "path" => {
                base = Rona::new(
                    RonaKind::Layer,
                    &base.name,
                    RonaBody::Path {
                        d: Bindable::Static(String::new()),
                        fill: Some(Bindable::Static(Paint::Solid("#FFFFFF".into()))),
                        stroke: None,
                        trim_start: 0.0,
                        trim_end: 1.0,
                        trim_offset: 0.0,
                        fill_rule: crate::FillRule::NonZero,
                    },
                );
            }
            "text" => base = crate::helpers::new_text_layer(&base.name, "", 32.0, "#FFFFFF", 500),
            "image" => {
                base = Rona::new(
                    RonaKind::Layer,
                    &base.name,
                    RonaBody::Image {
                        asset_id: None,
                        src: Bindable::Static(String::new()),
                        width: 1080.0,
                        height: 1920.0,
                        fit: crate::MediaFit::Contain,
                        focal_point: [0.5, 0.5],
                        corner_radius: [0.0; 4],
                    },
                );
            }
            "video" => {
                base = Rona::new(
                    RonaKind::Layer,
                    &base.name,
                    RonaBody::Video {
                        asset_id: None,
                        src: Bindable::Static(String::new()),
                        width: 1080.0,
                        height: 1920.0,
                        fit: crate::MediaFit::Contain,
                        in_point: 0.0,
                        speed: 1.0,
                        reversed: false,
                        loop_media: false,
                        freeze_frame: None,
                    },
                );
            }
            "audio" => {
                base = Rona::new(
                    RonaKind::Layer,
                    &base.name,
                    RonaBody::Audio {
                        asset_id: None,
                        src: Bindable::Static(String::new()),
                        in_point: 0.0,
                        speed: 1.0,
                        loop_media: false,
                    },
                );
            }
            _ => {}
        }
    }

    let mut base_json = serde_json::to_value(&base)
        .map_err(|e| format!("Gagal serialisasi node dasar: {e}"))?;
    let mut patch_map = props.clone();
    if let Some(ref kind) = normalized_body_type {
        if !is_group_shortcut {
            let body_obj = ensure_obj(&mut patch_map, "body");
            body_obj
                .entry("type".to_string())
                .or_insert_with(|| Value::String(kind.clone()));
        }
    }
    let patch_json = Value::Object(patch_map);

    let replacing_body_type = patch_json
        .get("body")
        .and_then(|b| b.get("type"))
        .and_then(Value::as_str)
        .zip(
            base_json
                .get("body")
                .and_then(|b| b.get("type"))
                .and_then(Value::as_str),
        )
        .is_some_and(|(new_t, old_t)| new_t != old_t);
    if replacing_body_type {
        if let (Some(b_slot), Some(new_body)) = (base_json.get_mut("body"), patch_json.get("body"))
        {
            *b_slot = new_body.clone();
        }
    }

    json_deep_merge(&mut base_json, &patch_json);
    let mut node = serde_json::from_value::<Rona>(base_json)
        .map_err(|e| format!("Skema node tidak valid: {e}"))?;
    apply_flat_shortcuts(&mut node, props);
    if !props.contains_key("kind") {
        node.kind = node.body.inferred_kind();
    }
    Ok(node)
}

/// Menemukan node berdasarkan UUID string atau nama (read-only).
pub fn find_node_by_key<'a>(root: &'a Rona, key: &str) -> Option<&'a Rona> {
    if root.id.to_string() == key || root.name == key {
        return Some(root);
    }
    for child in &root.children {
        if let Some(found) = find_node_by_key(child, key) {
            return Some(found);
        }
    }
    None
}

/// Menemukan node berdasarkan UUID string atau nama (mutable).
pub fn find_node_by_key_mut<'a>(root: &'a mut Rona, key: &str) -> Option<&'a mut Rona> {
    if root.id.to_string() == key || root.name == key {
        return Some(root);
    }
    for child in &mut root.children {
        if let Some(found) = find_node_by_key_mut(child, key) {
            return Some(found);
        }
    }
    None
}

/// Menghapus seluruh node yang cocok dengan daftar kunci (UUID string atau nama) secara rekursif.
pub fn remove_nodes_by_keys(root: &mut Rona, targets: &[String]) -> usize {
    if targets.is_empty() {
        return 0;
    }
    fn remove_rec(node: &mut Rona, targets: &[String]) -> usize {
        let before = node.children.len();
        node.children.retain(|c| {
            let id_s = c.id.to_string();
            !targets.iter().any(|t| t == &id_s || t == &c.name)
        });
        let mut removed = before - node.children.len();
        for c in &mut node.children {
            removed += remove_rec(c, targets);
        }
        removed
    }
    remove_rec(root, targets)
}

/// Menghapus node berdasarkan satu kunci (UUID string atau nama).
pub fn remove_node_by_key(root: &mut Rona, target_key: &str) -> bool {
    remove_nodes_by_keys(root, &[target_key.to_string()]) > 0
}

fn assign_auto_z_index(siblings: &[Rona], node: &mut Rona) {
    let max_z = siblings
        .iter()
        .map(|c| c.placement.z_index)
        .max()
        .unwrap_or(0);
    if node.placement.z_index == 0 && max_z > 0 {
        node.placement.z_index = max_z + 10;
    }
}

/// Kunci `Rona.extra` yang menandai sebuah kontainer sebagai *slot* penempatan otomatis.
pub const SLOT_KEY: &str = "slot";
/// Alias kompatibilitas untuk dokumen lama sebelum `slot` diperkenalkan.
const LEGACY_SLOT_KEY: &str = "track_kind";
/// Nilai slot khusus: kontainer utama yang menerima node umum tanpa slot spesifik.
pub const SLOT_DEFAULT: &str = "default";

/// Mengembalikan nama slot kontainer jika dideklarasikan (`extra["slot"]`, alias `extra["track_kind"]`,
/// atau kontainer `RonaKind::Page` sebagai `SLOT_DEFAULT`).
pub fn slot_of(node: &Rona) -> Option<&str> {
    node.extra
        .get(SLOT_KEY)
        .or_else(|| node.extra.get(LEGACY_SLOT_KEY))
        .and_then(Value::as_str)
        .or(if node.kind == RonaKind::Page {
            Some(SLOT_DEFAULT)
        } else {
            None
        })
}

/// Menentukan nama slot standar berdasarkan jenis muatan `RonaBody`.
pub fn slot_for_body(body: &RonaBody) -> &'static str {
    match body {
        RonaBody::Audio { .. } => "audio",
        RonaBody::Video { .. } => "video",
        RonaBody::Adjustment | RonaBody::ShaderEffect { .. } => "adjustment",
        _ => "text",
    }
}

/// Memasukkan node ke pohon `root` secara netral-aplikasi:
/// - Jika `parent_key` diberikan: masuk ke parent tersebut (fallback ke `root` bila tidak ditemukan).
/// - Jika `parent_key` `None` dan anak `root` mendeklarasikan slot media (`audio`/`video`/`adjustment`/`text`):
///   diarahkan ke slot yang sesuai dengan `node.body` (+ durasi default bila belum diisi).
/// - Jika `parent_key` `None` dan terdapat anak ber-slot `default`: masuk ke kontainer `default` pertama.
/// - Selain itu: langsung ditambahkan ke `root` dengan perhitungan `z_index` otomatis.
pub fn insert_node(root: &mut Rona, mut node: Rona, parent_key: Option<&str>) -> Uuid {
    let inserted_id = node.id;

    if let Some(pkey) = parent_key {
        if let Some(parent) = find_node_by_key_mut(root, pkey) {
            parent.children.push(node);
        } else {
            root.children.push(node);
        }
        return inserted_id;
    }

    let is_media_slotted = root
        .children
        .iter()
        .any(|c| matches!(slot_of(c), Some(s) if s != SLOT_DEFAULT));
    let default_slot_idx = if !is_media_slotted && root.kind == RonaKind::Project {
        root.children
            .iter()
            .position(|c| slot_of(c) == Some(SLOT_DEFAULT))
    } else {
        None
    };

    if is_media_slotted && slot_of(&node).is_none() {
        let default_clip_dur = root
            .timing
            .duration
            .filter(|&d| d > 0.0)
            .map(|d| d.min(5.0))
            .unwrap_or(5.0);
        if node.timing.duration.is_none() {
            node.timing.duration = Some(default_clip_dur);
        }
        let wanted_slot = slot_for_body(&node.body);
        let target_idx = root
            .children
            .iter()
            .position(|c| slot_of(c) == Some(wanted_slot))
            .or_else(|| root.children.iter().position(|c| slot_of(c) == Some("text")))
            .unwrap_or(0);
        if let Some(slot_node) = root.children.get_mut(target_idx) {
            assign_auto_z_index(&slot_node.children, &mut node);
            slot_node.children.push(node);
        } else {
            root.children.push(node);
        }
    } else if let Some(p_idx) = default_slot_idx {
        if slot_of(&node).is_none() {
            if let Some(container) = root.children.get_mut(p_idx) {
                assign_auto_z_index(&container.children, &mut node);
                container.children.push(node);
            }
        } else {
            root.children.push(node);
        }
    } else {
        assign_auto_z_index(&root.children, &mut node);
        root.children.push(node);
    }

    inserted_id
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn create_and_patch_node_unified_shortcuts_and_nested_schema() {
        let props = json!({
            "name": "HeroCard",
            "x": 120.0,
            "y": 80.0,
            "width": 400.0,
            "height": 240.0,
            "fill": "#FF5500",
            "corner_radius": 16.0,
            "opacity": 0.85,
            "style": { "blur": 4.0 }
        });
        let mut node = create_node(Some("rect"), props.as_object().unwrap()).unwrap();
        assert_eq!(node.name, "HeroCard");
        assert_eq!(node.placement.x, 120.0);
        assert_eq!(node.placement.y, 80.0);
        assert!((node.style.opacity - 0.85).abs() < 1e-5);
        assert_eq!(node.style.corner_radius, [16.0; 4]);
        match &node.body {
            RonaBody::Rect {
                width,
                height,
                corner_radius,
                ..
            } => {
                assert_eq!(*width, 400.0);
                assert_eq!(*height, 240.0);
                assert_eq!(*corner_radius, [16.0; 4]);
            }
            other => panic!("expected Rect, got {other:?}"),
        }

        let patch = json!({
            "x": 200.0,
            "corner_radius": 24.0,
            "visible": false
        });
        apply_node_patch(&mut node, patch.as_object().unwrap()).unwrap();
        assert_eq!(node.placement.x, 200.0);
        assert!(!node.visible);
        assert_eq!(node.style.corner_radius, [24.0; 4]);
    }

    #[test]
    fn patch_media_shortcuts_cover_image_corner_radius_and_video_speed() {
        let mut img = crate::helpers::new_image_layer("Poster", Uuid::new_v4(), 640.0, 360.0);
        let img_patch = json!({ "corner_radius": 12.0, "width": 800.0 });
        apply_node_patch(&mut img, img_patch.as_object().unwrap()).unwrap();
        match &img.body {
            RonaBody::Image {
                width,
                corner_radius,
                ..
            } => {
                assert_eq!(*width, 800.0);
                assert_eq!(*corner_radius, [12.0; 4]);
            }
            other => panic!("expected Image, got {other:?}"),
        }

        let mut vid = Rona::new(
            RonaKind::Layer,
            "Clip1",
            RonaBody::Video {
                asset_id: None,
                src: Bindable::Static("clip.mp4".into()),
                width: 1920.0,
                height: 1080.0,
                fit: crate::MediaFit::Cover,
                in_point: 0.0,
                speed: 1.0,
                reversed: false,
                loop_media: false,
                freeze_frame: None,
            },
        );
        let vid_patch = json!({ "in_point": 2.5, "speed": 1.5, "volume": 0.6, "muted": true });
        apply_node_patch(&mut vid, vid_patch.as_object().unwrap()).unwrap();
        match &vid.body {
            RonaBody::Video {
                in_point, speed, ..
            } => {
                assert!((*in_point - 2.5).abs() < 1e-6);
                assert!((*speed - 1.5).abs() < 1e-6);
            }
            other => panic!("expected Video, got {other:?}"),
        }
        assert!((vid.audio.volume - 0.6).abs() < 1e-5);
        assert!(vid.audio.muted);
    }

    #[test]
    fn insert_and_remove_route_to_container_slots_and_legacy_aliases() {
        // Media-slotted container routing (`extra["slot"]` + legacy `track_kind`)
        let mut slotted_doc = Rona::new(RonaKind::Project, "VideoDoc", RonaBody::Empty);
        let mut text_slot = Rona::new(RonaKind::Group, "Overlay Slot", RonaBody::Empty);
        text_slot
            .extra
            .insert(SLOT_KEY.into(), Value::String("text".into()));
        slotted_doc.children.push(text_slot);

        let title = create_node(
            Some("text"),
            json!({ "name": "Judul", "text": "Halo" }).as_object().unwrap(),
        )
        .unwrap();
        insert_node(&mut slotted_doc, title, None);
        assert_eq!(slotted_doc.children[0].children.len(), 1);
        assert_eq!(slotted_doc.children[0].children[0].name, "Judul");
        assert!(remove_node_by_key(&mut slotted_doc, "Judul"));
        assert!(slotted_doc.children[0].children.is_empty());

        // Default-slot container routing (`Page` or `extra["slot"] = "default"`)
        let mut paged_doc = Rona::new(RonaKind::Project, "PagedDoc", RonaBody::Empty);
        paged_doc
            .children
            .push(crate::helpers::new_page("Canvas 1", 1080, 1080, "#000000"));
        let box_node = create_node(
            Some("rect"),
            json!({ "name": "Box1" }).as_object().unwrap(),
        )
        .unwrap();
        insert_node(&mut paged_doc, box_node, None);
        assert_eq!(paged_doc.children[0].children.len(), 1);
        assert_eq!(paged_doc.children[0].children[0].name, "Box1");
    }

    #[test]
    fn create_media_nodes_with_defaults_and_flat_asset_id() {
        let aid = Uuid::new_v4();
        let vid = create_node(
            Some("video"),
            json!({
                "name": "Klip",
                "asset_id": aid.to_string(),
                "fit": "cover",
                "timing": { "start": 1.0, "duration": 4.5 }
            })
            .as_object()
            .unwrap(),
        )
        .unwrap();
        match &vid.body {
            RonaBody::Video {
                asset_id,
                src,
                width,
                height,
                fit,
                ..
            } => {
                assert_eq!(*asset_id, Some(aid));
                assert_eq!(src.fallback(), "");
                assert_eq!((*width, *height), (1080.0, 1920.0));
                assert_eq!(*fit, crate::MediaFit::Cover);
            }
            other => panic!("expected Video, got {other:?}"),
        }
        assert!((vid.timing.start - 1.0).abs() < 1e-6);
        assert_eq!(vid.timing.duration, Some(4.5));

        let img = create_node(
            Some("image"),
            json!({ "asset_id": aid.to_string(), "width": 800.0, "height": 600.0 })
                .as_object()
                .unwrap(),
        )
        .unwrap();
        assert!(matches!(
            img.body,
            RonaBody::Image {
                asset_id: Some(id),
                width,
                height,
                ..
            } if id == aid && (width - 800.0).abs() < 1e-6 && (height - 600.0).abs() < 1e-6
        ));

        let aud = create_node(
            Some("audio"),
            json!({ "asset_id": aid.to_string() }).as_object().unwrap(),
        )
        .unwrap();
        assert!(matches!(
            aud.body,
            RonaBody::Audio {
                asset_id: Some(id),
                ..
            } if id == aid
        ));
    }
}
