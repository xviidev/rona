use std::collections::HashMap;
use std::fs::File;
use std::io::{Cursor, Read, Seek, Write};
use std::path::{Path, PathBuf};

use chrono::Utc;
use serde::{Deserialize, Serialize};
use uuid::Uuid;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

use crate::RonaError;

use super::{CanvasSpec, Rona};

/// Ekstensi file standar paket Rona.
pub const RONA_EXTENSION: &str = "rona";

/// Versi skema dokumen `.rona` saat ini untuk migrasi kompatibilitas mundur.
pub const CURRENT_SCHEMA_VERSION: u32 = 2;

/// Key internal pada `Rona.extras` untuk menyimpan override manifest hasil `rona.package.set({...})`.
pub const SCRIPT_PACKAGE_MANIFEST_KEY: &str = "__rona_package_manifest";

/// Tag tujuan (aplikasi / tool) yang dapat memakai paket `.rona`.
///
/// Core tidak mengenal nama tool apa pun: tag adalah string terbuka (selalu huruf kecil)
/// yang dimaknai sepenuhnya oleh pemanggil.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct RonaTarget(std::borrow::Cow<'static, str>);

impl RonaTarget {
    /// Konstruktor `const` untuk tag statis (harus sudah huruf kecil).
    pub const fn from_static(tag: &'static str) -> Self {
        Self(std::borrow::Cow::Borrowed(tag))
    }

    /// Membuat tag dari string apa pun (dinormalisasi ke huruf kecil + trim).
    pub fn new(tag: impl AsRef<str>) -> Self {
        Self(std::borrow::Cow::Owned(tag.as_ref().trim().to_ascii_lowercase()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Display for RonaTarget {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl From<&str> for RonaTarget {
    fn from(s: &str) -> Self {
        Self::new(s)
    }
}
/// Metadata tingkat paket untuk file `.rona` (Rona File).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RonaManifest {
    #[serde(default = "default_schema_version")]
    pub schema_version: u32,
    pub id: Uuid,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub role: Option<String>,
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub author: String,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub category: String,
    /// Daftar tujuan aplikasi yang mendukung paket ini (kosong = universal / semua aplikasi).
    #[serde(default)]
    pub targets: Vec<RonaTarget>,
    #[serde(default)]
    pub canvas: CanvasSpec,
    #[serde(default)]
    pub duration: Option<f64>,
    /// Ekstensi bebas (`app`, dll.) yang dimiliki crate tool; core hanya menyimpannya apa adanya.
    #[serde(default, flatten, skip_serializing_if = "HashMap::is_empty")]
    pub extensions: HashMap<String, serde_json::Value>,
    pub created_at: i64,
    pub updated_at: i64,
}

fn default_schema_version() -> u32 {
    CURRENT_SCHEMA_VERSION
}

impl RonaManifest {
    pub fn from_root(root: &Rona) -> Self {
        let now = Utc::now().timestamp();
        let mut manifest = Self {
            schema_version: CURRENT_SCHEMA_VERSION,
            id: root.id,
            role: root.role.clone(),
            name: root.name.clone(),
            description: String::new(),
            author: String::new(),
            tags: Vec::new(),
            category: String::new(),
            targets: Vec::new(),
            canvas: root.canvas.clone().unwrap_or_default(),
            duration: root.timing.duration.or_else(|| root.effective_duration()),
            extensions: HashMap::new(),
            created_at: now,
            updated_at: now,
        };
        if let Some(serde_json::Value::Object(obj)) = root.extras.get(SCRIPT_PACKAGE_MANIFEST_KEY) {
            if let Some(s) = obj.get("name").and_then(|v| v.as_str()) {
                manifest.name = s.to_string();
            }
            if let Some(s) = obj.get("description").and_then(|v| v.as_str()) {
                manifest.description = s.to_string();
            }
            if let Some(s) = obj.get("author").and_then(|v| v.as_str()) {
                manifest.author = s.to_string();
            }
            if let Some(s) = obj.get("category").and_then(|v| v.as_str()) {
                manifest.category = s.to_string();
            }
            if let Some(arr) = obj.get("tags").and_then(|v| v.as_array()) {
                manifest.tags = arr
                    .iter()
                    .filter_map(|v| v.as_str().map(str::to_string))
                    .collect();
            }
            if let Some(arr) = obj.get("targets").and_then(|v| v.as_array()) {
                manifest.targets = arr
                    .iter()
                    .filter_map(|v| v.as_str())
                    .map(RonaTarget::new)
                    .collect();
            }
            if let Some(r) = obj.get("role").and_then(|v| v.as_str()) {
                manifest.role = Some(r.to_string());
            }
        }
        manifest
    }

    /// Memeriksa apakah paket ini ditujukan untuk `target`.
    /// Jika `targets` kosong, paket dianggap universal (berlaku untuk semua tujuan).
    pub fn supports_target(&self, target: &RonaTarget) -> bool {
        self.targets.is_empty() || self.targets.contains(target)
    }

    pub fn with_targets(mut self, targets: impl IntoIterator<Item = RonaTarget>) -> Self {
        self.targets = targets.into_iter().collect();
        self
    }

    /// Membaca ekstensi bertipe dari manifest.
    pub fn extension<T: serde::de::DeserializeOwned>(&self, key: &str) -> Option<T> {
        self.extensions
            .get(key)
            .and_then(|v| serde_json::from_value(v.clone()).ok())
    }

    pub fn with_extension(mut self, key: impl Into<String>, value: serde_json::Value) -> Self {
        self.extensions.insert(key.into(), value);
        self
    }
}

/// Bundel arsip `.rona` terpadu yang menyimpan satu pohon `Rona` beserta aset & thumbnail.
#[derive(Debug, Clone)]
pub struct RonaPackage {
    pub manifest: RonaManifest,
    pub root: Rona,
    pub assets: HashMap<String, Vec<u8>>,
    pub thumbnail_png: Option<Vec<u8>>,
}

impl RonaPackage {
    pub fn new(root: Rona) -> Self {
        let manifest = RonaManifest::from_root(&root);
        Self {
            manifest,
            root,
            assets: HashMap::new(),
            thumbnail_png: None,
        }
    }
}

/// Direktori default pengguna untuk menyimpan paket `.rona` (`Documents/Rona/Library`).
pub fn default_rona_dir() -> PathBuf {
    let base = std::env::var_os("USERPROFILE")
        .or_else(|| std::env::var_os("HOME"))
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    base.join("Documents").join("Rona").join("Library")
}

/// Direktori default elemen `.rona` (`%APPDATA%/Evetry/Rona/elements`).
pub fn default_elements_dir() -> Option<PathBuf> {
    std::env::var_os("APPDATA")
        .or_else(|| std::env::var_os("HOME"))
        .map(|b| {
            PathBuf::from(b)
                .join("Evetry")
                .join("Rona")
                .join("elements")
        })
}

/// Direktori default pustaka template `.rona` buatan pengguna (`%APPDATA%/Evetry/Rona/templates`).
pub fn default_templates_dir() -> Option<PathBuf> {
    std::env::var_os("APPDATA")
        .or_else(|| std::env::var_os("HOME"))
        .map(|b| {
            PathBuf::from(b)
                .join("Evetry")
                .join("Rona")
                .join("templates")
        })
}

fn is_safe_rel_path(path: &str) -> bool {
    !path.is_empty()
        && !path.starts_with('/')
        && !path.contains('\0')
        && !path.split('/').any(|seg| seg == "..")
}

fn write_rona_zip<W: Write + Seek>(writer: W, pkg: &RonaPackage) -> Result<W, RonaError> {
    let mut zip = ZipWriter::new(writer);
    let opts = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);

    let manifest_json = serde_json::to_vec_pretty(&pkg.manifest)?;
    zip.start_file("manifest.json", opts)?;
    zip.write_all(&manifest_json)?;

    let rona_json = serde_json::to_vec_pretty(&pkg.root)?;
    zip.start_file("rona.json", opts)?;
    zip.write_all(&rona_json)?;

    if let Some(ref thumb) = pkg.thumbnail_png {
        zip.start_file("thumbnail.png", opts)?;
        zip.write_all(thumb)?;
    }

    for (rel_path, bytes) in &pkg.assets {
        let normalized = rel_path.replace('\\', "/");
        let clean = normalized.trim_start_matches('/');
        if !is_safe_rel_path(clean) {
            continue;
        }
        let archive_path = format!("assets/{clean}");
        zip.start_file(&archive_path, opts)?;
        zip.write_all(bytes)?;
    }

    let inner = zip.finish()?;
    Ok(inner)
}

/// Menserialisasi `RonaPackage` menjadi buffer byte arsip ZIP `.rona` di memori.
pub fn save_rona_bytes(pkg: &RonaPackage) -> Result<Vec<u8>, RonaError> {
    let cursor = write_rona_zip(Cursor::new(Vec::new()), pkg)?;
    Ok(cursor.into_inner())
}

/// Menyimpan `RonaPackage` ke file `.rona` berbasis arsip ZIP secara atomik.
pub fn save_rona(path: &Path, pkg: &RonaPackage) -> Result<(), RonaError> {
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent)?;
        }
    }

    let tmp_name = format!(
        ".{}.{}.tmp",
        path.file_name().and_then(|n| n.to_str()).unwrap_or("rona"),
        Uuid::new_v4()
    );
    let tmp_path = match path.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => parent.join(tmp_name),
        _ => PathBuf::from(tmp_name),
    };

    let write_res = (|| -> Result<(), RonaError> {
        let file = File::create(&tmp_path)?;
        let file = write_rona_zip(file, pkg)?;
        file.sync_all()?;
        Ok(())
    })();

    if let Err(err) = write_res {
        let _ = std::fs::remove_file(&tmp_path);
        return Err(err);
    }

    if let Err(err) = std::fs::rename(&tmp_path, path) {
        if path.exists() {
            let _ = std::fs::remove_file(path);
            if let Err(err2) = std::fs::rename(&tmp_path, path) {
                let _ = std::fs::remove_file(&tmp_path);
                return Err(err2.into());
            }
        } else {
            let _ = std::fs::remove_file(&tmp_path);
            return Err(err.into());
        }
    }
    Ok(())
}

fn take_f32(map: &mut serde_json::Map<String, serde_json::Value>, key: &str) -> Option<f32> {
    map.remove(key).and_then(|v| v.as_f64()).map(|f| f as f32)
}

fn migrate_dash_on_stroke(val: &mut serde_json::Value) {
    let Some(map) = val.as_object_mut() else {
        return;
    };
    let arr = map.remove("dash_array");
    let off = take_f32(map, "dash_offset");
    if map.contains_key("dash") {
        return;
    }
    let has_arr = arr
        .as_ref()
        .and_then(|v| v.as_array())
        .is_some_and(|a| !a.is_empty());
    let has_off = off.is_some_and(|o| o.abs() > f32::EPSILON);
    if has_arr || has_off {
        map.insert(
            "dash".to_string(),
            serde_json::json!({
                "pattern": arr.unwrap_or_else(|| serde_json::json!([])),
                "offset": off.unwrap_or(0.0),
            }),
        );
    }
}

fn migrate_shadow_v1(val: &mut serde_json::Value, inset: bool) -> serde_json::Value {
    let mut map = val.as_object().cloned().unwrap_or_default();
    if let (Some(ox), Some(oy)) = (
        take_f32(&mut map, "offset_x").or_else(|| (!map.contains_key("offset")).then_some(0.0)),
        take_f32(&mut map, "offset_y").or_else(|| (!map.contains_key("offset")).then_some(4.0)),
    ) {
        map.entry("offset".to_string())
            .or_insert_with(|| serde_json::json!({ "x": ox, "y": oy }));
    }
    if inset {
        if let Some(choke) = map.remove("choke") {
            map.entry("spread".to_string()).or_insert(choke);
        }
    }
    map.insert("inset".to_string(), serde_json::Value::Bool(inset));
    serde_json::Value::Object(map)
}

fn migrate_text_bg_v1(val: &mut serde_json::Value) {
    let Some(map) = val.as_object_mut() else {
        return;
    };
    let px = take_f32(map, "padding_x");
    let py = take_f32(map, "padding_y");
    if (px.is_some() || py.is_some()) && !map.contains_key("padding") {
        map.insert(
            "padding".to_string(),
            serde_json::json!({
                "x": px.unwrap_or(16.0),
                "y": py.unwrap_or(8.0),
            }),
        );
    }
}

fn migrate_placement_v1(pl: &mut serde_json::Value) {
    let Some(map) = pl.as_object_mut() else {
        return;
    };

    let x_ratio = take_f32(map, "x_ratio");
    if let Some(xr) = x_ratio {
        map.insert("x".to_string(), serde_json::json!({ "percent": xr * 100.0 }));
    } else if let Some(x_val) = map.get("x").and_then(|v| v.as_f64()) {
        map.insert("x".to_string(), serde_json::json!({ "px": x_val }));
    }

    let y_ratio = take_f32(map, "y_ratio");
    if let Some(yr) = y_ratio {
        map.insert("y".to_string(), serde_json::json!({ "percent": yr * 100.0 }));
    } else if let Some(y_val) = map.get("y").and_then(|v| v.as_f64()) {
        map.insert("y".to_string(), serde_json::json!({ "px": y_val }));
    }

    if let Some(z) = map.remove("z_index") {
        map.entry("z".to_string()).or_insert(z);
    }

    let w_ratio = take_f32(map, "width_ratio");
    let w_raw = map.get("width").cloned();
    if let Some(w_val) = w_raw {
        if let Some(w) = w_val.as_f64() {
            map.insert("width".to_string(), serde_json::json!({ "value": { "px": w } }));
        } else if w_val.is_null() {
            if let Some(wr) = w_ratio {
                map.insert(
                    "width".to_string(),
                    serde_json::json!({ "value": { "percent": wr * 100.0 } }),
                );
            } else {
                map.remove("width");
            }
        }
    } else if let Some(wr) = w_ratio {
        map.insert(
            "width".to_string(),
            serde_json::json!({ "value": { "percent": wr * 100.0 } }),
        );
    }

    let h_ratio = take_f32(map, "height_ratio");
    let h_raw = map.get("height").cloned();
    if let Some(h_val) = h_raw {
        if let Some(h) = h_val.as_f64() {
            map.insert("height".to_string(), serde_json::json!({ "value": { "px": h } }));
        } else if h_val.is_null() {
            if let Some(hr) = h_ratio {
                map.insert(
                    "height".to_string(),
                    serde_json::json!({ "value": { "percent": hr * 100.0 } }),
                );
            } else {
                map.remove("height");
            }
        }
    } else if let Some(hr) = h_ratio {
        map.insert(
            "height".to_string(),
            serde_json::json!({ "value": { "percent": hr * 100.0 } }),
        );
    }

    let sx = take_f32(map, "scale_x");
    let sy = take_f32(map, "scale_y");
    if (sx.is_some() || sy.is_some()) && !map.contains_key("scale") {
        map.insert(
            "scale".to_string(),
            serde_json::json!({ "x": sx.unwrap_or(1.0), "y": sy.unwrap_or(1.0) }),
        );
    }

    if let Some(rot) = map.remove("rotation_deg") {
        map.entry("rotation".to_string()).or_insert(rot);
    }

    let skx = take_f32(map, "skew_x");
    let sky = take_f32(map, "skew_y");
    if (skx.is_some() || sky.is_some()) && !map.contains_key("skew") {
        map.insert(
            "skew".to_string(),
            serde_json::json!({ "x": skx.unwrap_or(0.0), "y": sky.unwrap_or(0.0) }),
        );
    }

    let ax = take_f32(map, "anchor_x");
    let ay = take_f32(map, "anchor_y");
    if (ax.is_some() || ay.is_some()) && !map.contains_key("anchor") {
        map.insert(
            "anchor".to_string(),
            serde_json::json!({ "x": ax.unwrap_or(0.5), "y": ay.unwrap_or(0.5) }),
        );
    }
}

fn migrate_style_v1(style: &mut serde_json::Value) {
    let Some(map) = style.as_object_mut() else {
        return;
    };

    if let Some(cr) = map.remove("corner_radius") {
        map.entry("corners".to_string())
            .or_insert_with(|| serde_json::json!({ "radius": cr, "smoothing": 0.0 }));
    }

    if let Some(fills) = map.get_mut("fills").and_then(|v| v.as_array_mut()) {
        for f in fills.iter_mut() {
            if f.is_object() && !f.get("type").is_some_and(|_| true) {
                let inner = f.take();
                *f = serde_json::json!({ "type": "static", "value": inner });
            }
        }
    }

    if let Some(strokes) = map.get_mut("strokes").and_then(|v| v.as_array_mut()) {
        for st in strokes.iter_mut() {
            migrate_dash_on_stroke(st);
        }
    }

    let drops = map.remove("drop_shadows");
    let inners = map.remove("inner_shadows");
    if drops.is_some() || inners.is_some() {
        let mut combined = map
            .get("shadows")
            .and_then(|v| v.as_array())
            .cloned()
            .unwrap_or_default();
        if let Some(serde_json::Value::Array(arr)) = drops {
            for mut d in arr {
                combined.push(migrate_shadow_v1(&mut d, false));
            }
        }
        if let Some(serde_json::Value::Array(arr)) = inners {
            for mut i in arr {
                combined.push(migrate_shadow_v1(&mut i, true));
            }
        }
        if !combined.is_empty() {
            map.insert("shadows".to_string(), serde_json::Value::Array(combined));
        }
    }
}

fn lift_inline_paint(
    style_obj: &mut serde_json::Map<String, serde_json::Value>,
    fill_val: Option<serde_json::Value>,
) {
    let Some(mut fv) = fill_val else {
        return;
    };
    if fv.is_null() {
        return;
    }
    if fv.is_object() && !fv.get("type").is_some_and(|_| true) {
        fv = serde_json::json!({ "type": "static", "value": fv });
    }
    let fills = style_obj
        .entry("fills".to_string())
        .or_insert_with(|| serde_json::json!([]));
    if let Some(arr) = fills.as_array_mut() {
        if arr.is_empty() {
            arr.push(fv);
        }
    }
}

fn lift_inline_stroke(
    style_obj: &mut serde_json::Map<String, serde_json::Value>,
    stroke_val: Option<serde_json::Value>,
) {
    let Some(mut sv) = stroke_val else {
        return;
    };
    if sv.is_null() {
        return;
    }
    migrate_dash_on_stroke(&mut sv);
    let strokes = style_obj
        .entry("strokes".to_string())
        .or_insert_with(|| serde_json::json!([]));
    if let Some(arr) = strokes.as_array_mut() {
        if arr.is_empty() {
            arr.push(sv);
        }
    }
}

fn lift_inline_corners(
    style_obj: &mut serde_json::Map<String, serde_json::Value>,
    cr_val: Option<serde_json::Value>,
) {
    let Some(cr) = cr_val else {
        return;
    };
    if cr.is_null() {
        return;
    }
    let is_nonzero = cr
        .as_array()
        .is_some_and(|a| a.iter().any(|v| v.as_f64().is_some_and(|f| f != 0.0)));
    if is_nonzero && !style_obj.contains_key("corners") {
        style_obj.insert(
            "corners".to_string(),
            serde_json::json!({ "radius": cr, "smoothing": 0.0 }),
        );
    }
}

fn ensure_style_map(
    map: &mut serde_json::Map<String, serde_json::Value>,
) -> &mut serde_json::Map<String, serde_json::Value> {
    let entry = map
        .entry("style".to_string())
        .or_insert_with(|| serde_json::json!({}));
    if !entry.is_object() {
        *entry = serde_json::json!({});
    }
    entry
        .as_object_mut()
        .expect("style entry normalized to JSON object")
}

fn migrate_node_v1_to_v2(node: &mut serde_json::Value) -> Result<(), RonaError> {
    let Some(map) = node.as_object_mut() else {
        return Err(RonaError::InvalidPackage(
            "Node rona.json tidak berbentuk objek JSON".into(),
        ));
    };

    if let Some(kind_val) = map.remove("kind") {
        if map.get("role").is_none_or(|v| v.is_null()) {
            if let Some(ks) = kind_val.as_str() {
                map.insert("role".to_string(), serde_json::Value::String(ks.to_string()));
            }
        }
    }

    if let Some(extra) = map.remove("extra") {
        match map.get_mut("extras").and_then(|v| v.as_object_mut()) {
            Some(extras_map) => {
                if let Some(extra_map) = extra.as_object() {
                    for (k, v) in extra_map {
                        extras_map.entry(k.clone()).or_insert_with(|| v.clone());
                    }
                }
            }
            None => {
                map.insert("extras".to_string(), extra);
            }
        }
    }
    if let Some(extras_map) = map.get_mut("extras").and_then(|v| v.as_object_mut()) {
        if let Some(tk) = extras_map.remove("track_kind") {
            extras_map.entry("slot".to_string()).or_insert(tk);
        }
    }

    if let Some(pl) = map.get_mut("placement") {
        migrate_placement_v1(pl);
    }

    if let Some(layout) = map.get_mut("layout").and_then(|v| v.as_object_mut()) {
        if let Some(g) = layout.get("gap").and_then(|v| v.as_f64()) {
            layout.insert("gap".to_string(), serde_json::json!({ "x": g, "y": g }));
        }
        if let Some(pad_arr) = layout.get("padding").and_then(|v| v.as_array()).cloned() {
            if pad_arr.len() == 4 {
                layout.insert(
                    "padding".to_string(),
                    serde_json::json!({
                        "top": pad_arr[0],
                        "right": pad_arr[1],
                        "bottom": pad_arr[2],
                        "left": pad_arr[3],
                    }),
                );
            }
        }
    }

    if let Some(repeat) = map.get_mut("repeat").and_then(|v| v.as_object_mut()) {
        let sx = take_f32(repeat, "step_x");
        let sy = take_f32(repeat, "step_y");
        if (sx.is_some() || sy.is_some()) && !repeat.contains_key("step") {
            repeat.insert(
                "step".to_string(),
                serde_json::json!({ "x": sx.unwrap_or(0.0), "y": sy.unwrap_or(0.0) }),
            );
        }
    }

    if let Some(audio) = map.get_mut("audio").and_then(|v| v.as_object_mut()) {
        let fi = audio.remove("fade_in").and_then(|v| v.as_f64());
        let fo = audio.remove("fade_out").and_then(|v| v.as_f64());
        if (fi.is_some() || fo.is_some()) && !audio.contains_key("fade") {
            audio.insert(
                "fade".to_string(),
                serde_json::json!({
                    "in_sec": fi.unwrap_or(0.0),
                    "out_sec": fo.unwrap_or(0.0),
                }),
            );
        }
    }

    if let Some(anim) = map.get_mut("anim").and_then(|v| v.as_object_mut()) {
        let lm = anim.remove("loop_mode");
        let ld = anim.remove("loop_duration");
        let lc = anim.remove("loop_count");
        let fl = anim.remove("fit_loop_to_duration");
        if (lm.is_some() || ld.is_some() || lc.is_some() || fl.is_some())
            && !anim.contains_key("looping")
        {
            let mut looping = serde_json::Map::new();
            if let Some(v) = lm {
                looping.insert("mode".to_string(), v);
            }
            if let Some(v) = ld.filter(|v| !v.is_null()) {
                looping.insert("duration".to_string(), v);
            }
            if let Some(v) = lc.filter(|v| !v.is_null()) {
                looping.insert("count".to_string(), v);
            }
            if let Some(v) = fl {
                looping.insert("fit_to_duration".to_string(), v);
            }
            anim.insert("looping".to_string(), serde_json::Value::Object(looping));
        }

        let inp = anim.remove("in_presets");
        let outp = anim.remove("out_presets");
        let loopp = anim.remove("loop_presets");
        if (inp.is_some() || outp.is_some() || loopp.is_some()) && !anim.contains_key("presets") {
            let mut presets = serde_json::Map::new();
            if let Some(v) = inp {
                presets.insert("enter".to_string(), v);
            }
            if let Some(v) = outp {
                presets.insert("exit".to_string(), v);
            }
            if let Some(v) = loopp {
                presets.insert("active".to_string(), v);
            }
            anim.insert("presets".to_string(), serde_json::Value::Object(presets));
        }
    }

    if let Some(style) = map.get_mut("style") {
        migrate_style_v1(style);
    }

    let mut body_val = map.remove("body");
    if let Some(serde_json::Value::Object(mut bmap)) = body_val.take() {
        let btype = bmap
            .get("type")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();

        match btype.as_str() {
            "rect" | "circle" | "ellipse" | "polygon" | "line" | "path" => {
                let fill = bmap.remove("fill");
                let stroke = bmap.remove("stroke");
                let corners = bmap.remove("corner_radius");
                {
                    let style_obj = ensure_style_map(map);
                    lift_inline_paint(style_obj, fill);
                    lift_inline_stroke(style_obj, stroke);
                    lift_inline_corners(style_obj, corners);
                }
                bmap.insert("type".to_string(), serde_json::json!("shape"));
                bmap.insert("shape".to_string(), serde_json::json!(btype));
                if btype == "line" {
                    let x1 = take_f32(&mut bmap, "x1").unwrap_or(0.0);
                    let y1 = take_f32(&mut bmap, "y1").unwrap_or(0.0);
                    let x2 = take_f32(&mut bmap, "x2").unwrap_or(0.0);
                    let y2 = take_f32(&mut bmap, "y2").unwrap_or(0.0);
                    bmap.entry("from".to_string())
                        .or_insert_with(|| serde_json::json!({ "x": x1, "y": y1 }));
                    bmap.entry("to".to_string())
                        .or_insert_with(|| serde_json::json!({ "x": x2, "y": y2 }));
                }
            }
            "image" => {
                if let Some(serde_json::Value::Array(fp)) = bmap.remove("focal_point") {
                    if fp.len() == 2 && !bmap.contains_key("focal") {
                        bmap.insert(
                            "focal".to_string(),
                            serde_json::json!({ "x": fp[0], "y": fp[1] }),
                        );
                    }
                }
                if let Some(corners) = bmap.remove("corner_radius") {
                    let style_obj = ensure_style_map(map);
                    lift_inline_corners(style_obj, Some(corners));
                }
            }
            "text" => {
                if let Some(bg) = bmap.get_mut("background") {
                    migrate_text_bg_v1(bg);
                }
                if let Some(st) = bmap.get_mut("stroke") {
                    migrate_dash_on_stroke(st);
                }
                if let Some(spans) = bmap.get_mut("spans").and_then(|v| v.as_array_mut()) {
                    for sp in spans.iter_mut() {
                        let Some(sp_map) = sp.as_object_mut() else {
                            continue;
                        };
                        if let Some(st) = sp_map.get_mut("stroke") {
                            migrate_dash_on_stroke(st);
                        }
                        if let Some(act) = sp_map
                            .get_mut("active_style")
                            .and_then(|v| v.as_object_mut())
                        {
                            let ox = take_f32(act, "offset_x");
                            let oy = take_f32(act, "offset_y");
                            if (ox.is_some() || oy.is_some()) && !act.contains_key("offset") {
                                act.insert(
                                    "offset".to_string(),
                                    serde_json::json!({
                                        "x": ox.unwrap_or(0.0),
                                        "y": oy.unwrap_or(0.0),
                                    }),
                                );
                            }
                            if let Some(rot) = act.remove("rotation_deg") {
                                act.entry("rotation".to_string()).or_insert(rot);
                            }
                            if let Some(bg) = act.get_mut("background") {
                                migrate_text_bg_v1(bg);
                            }
                            if let Some(st) = act.get_mut("stroke") {
                                migrate_dash_on_stroke(st);
                            }
                            if let Some(mut ds) = act.remove("drop_shadow") {
                                if !ds.is_null() {
                                    act.entry("shadow".to_string())
                                        .or_insert_with(|| migrate_shadow_v1(&mut ds, false));
                                }
                            }
                        }
                    }
                }
            }
            _ => {}
        }
        map.insert("body".to_string(), serde_json::Value::Object(bmap));
    } else if let Some(v) = body_val {
        map.insert("body".to_string(), v);
    }

    if let Some(children) = map.get_mut("children").and_then(|v| v.as_array_mut()) {
        for ch in children.iter_mut() {
            migrate_node_v1_to_v2(ch)?;
        }
    }

    Ok(())
}

fn has_v1_markers(val: &serde_json::Value) -> bool {
    let Some(map) = val.as_object() else {
        return false;
    };
    if map.contains_key("kind") || map.contains_key("extra") {
        return true;
    }
    if let Some(pl) = map.get("placement").and_then(|v| v.as_object()) {
        if pl.contains_key("x_ratio")
            || pl.contains_key("y_ratio")
            || pl.contains_key("width_ratio")
            || pl.contains_key("height_ratio")
            || pl.contains_key("scale_x")
            || pl.contains_key("scale_y")
            || pl.contains_key("rotation_deg")
            || pl.contains_key("z_index")
            || pl.get("x").is_some_and(|v| v.is_number())
            || pl.get("y").is_some_and(|v| v.is_number())
            || pl.get("width").is_some_and(|v| v.is_number())
            || pl.get("height").is_some_and(|v| v.is_number())
        {
            return true;
        }
    }
    if let Some(st) = map.get("style").and_then(|v| v.as_object()) {
        if st.contains_key("drop_shadows")
            || st.contains_key("inner_shadows")
            || st.contains_key("corner_radius")
            || st
                .get("fills")
                .and_then(|v| v.as_array())
                .is_some_and(|a| a.iter().any(|f| f.get("type").is_none()))
        {
            return true;
        }
    }
    if map
        .get("audio")
        .and_then(|v| v.as_object())
        .is_some_and(|a| a.contains_key("fade_in") || a.contains_key("fade_out"))
    {
        return true;
    }
    if map
        .get("anim")
        .and_then(|v| v.as_object())
        .is_some_and(|a| {
            a.contains_key("in_presets")
                || a.contains_key("out_presets")
                || a.contains_key("loop_presets")
                || a.contains_key("loop_mode")
        })
    {
        return true;
    }
    if map
        .get("repeat")
        .and_then(|v| v.as_object())
        .is_some_and(|r| r.contains_key("step_x") || r.contains_key("step_y"))
    {
        return true;
    }
    if map
        .get("layout")
        .and_then(|v| v.as_object())
        .is_some_and(|l| l.get("gap").is_some_and(|v| v.is_number()) || l.get("padding").is_some_and(|v| v.is_array()))
    {
        return true;
    }
    if let Some(btype) = map
        .get("body")
        .and_then(|v| v.get("type"))
        .and_then(|v| v.as_str())
    {
        if matches!(
            btype,
            "rect" | "circle" | "ellipse" | "polygon" | "line" | "path"
        ) {
            return true;
        }
    }
    map.get("children")
        .and_then(|v| v.as_array())
        .is_some_and(|arr| arr.iter().any(has_v1_markers))
}

/// Migrasi bertahap JSON pohon `Rona` dari versi skema lama ke `CURRENT_SCHEMA_VERSION`.
pub fn migrate_rona_value(
    from_version: u32,
    root_val: &mut serde_json::Value,
) -> Result<(), RonaError> {
    if from_version > CURRENT_SCHEMA_VERSION {
        return Err(RonaError::InvalidPackage(format!(
            "Versi skema .rona ({}) tidak didukung (maks {})",
            from_version, CURRENT_SCHEMA_VERSION
        )));
    }
    let mut v = from_version;
    while v < CURRENT_SCHEMA_VERSION {
        match v {
            0 => {
                // Normalisasi paket v0: pastikan node root berupa objek JSON valid.
                if !root_val.is_object() {
                    return Err(RonaError::InvalidPackage(
                        "rona.json tidak berbentuk objek JSON".into(),
                    ));
                }
                v = 1;
            }
            1 => {
                migrate_node_v1_to_v2(root_val)?;
                v = 2;
            }
            _ => break,
        }
    }
    Ok(())
}

/// Membaca `RonaPackage` dari file `.rona` di disk.
pub fn load_rona(path: &Path) -> Result<RonaPackage, RonaError> {
    let bytes = std::fs::read(path)?;
    load_rona_bytes(&bytes)
}

/// Membaca `RonaPackage` dari buffer byte `.rona` (berguna untuk aset bawaan/embedded).
pub fn load_rona_bytes(bytes: &[u8]) -> Result<RonaPackage, RonaError> {
    let cursor = Cursor::new(bytes);
    let mut zip = ZipArchive::new(cursor)?;

    let mut manifest_bytes = Vec::new();
    zip.by_name("manifest.json")
        .map_err(|_| RonaError::InvalidPackage("manifest.json tidak ditemukan di .rona".into()))?
        .read_to_end(&mut manifest_bytes)?;
    let manifest_raw: serde_json::Value = serde_json::from_slice(&manifest_bytes)?;
    let has_explicit_schema = manifest_raw
        .as_object()
        .is_some_and(|m| m.contains_key("schema_version"));
    let mut manifest: RonaManifest = serde_json::from_value(manifest_raw)?;
    if manifest.schema_version > CURRENT_SCHEMA_VERSION {
        return Err(RonaError::InvalidPackage(format!(
            "Versi skema .rona ({}) lebih baru dari versi yang didukung ({})",
            manifest.schema_version, CURRENT_SCHEMA_VERSION
        )));
    }

    let mut rona_bytes = Vec::new();
    zip.by_name("rona.json")
        .map_err(|_| RonaError::InvalidPackage("rona.json tidak ditemukan di .rona".into()))?
        .read_to_end(&mut rona_bytes)?;
    let mut root_val: serde_json::Value = serde_json::from_slice(&rona_bytes)?;
    let effective_version = if !has_explicit_schema && has_v1_markers(&root_val) {
        1
    } else {
        manifest.schema_version
    };
    migrate_rona_value(effective_version, &mut root_val)?;
    manifest.schema_version = CURRENT_SCHEMA_VERSION;
    let root: Rona = serde_json::from_value(root_val)?;

    let mut thumbnail_png = None;
    let mut assets = HashMap::new();

    for i in 0..zip.len() {
        let mut entry = zip.by_index(i)?;
        if entry.is_dir() {
            continue;
        }
        let name = entry.name().replace('\\', "/");
        if name == "thumbnail.png" {
            let mut buf = Vec::new();
            entry.read_to_end(&mut buf)?;
            thumbnail_png = Some(buf);
        } else if let Some(rel) = name.strip_prefix("assets/") {
            let rel = rel.trim_start_matches('/');
            if is_safe_rel_path(rel) {
                let mut buf = Vec::new();
                entry.read_to_end(&mut buf)?;
                assets.insert(rel.to_string(), buf);
            }
        }
    }

    Ok(RonaPackage {
        manifest,
        root,
        assets,
        thumbnail_png,
    })
}

fn load_rona_manifest(path: &Path) -> Result<RonaManifest, RonaError> {
    let file = File::open(path)?;
    let mut zip = ZipArchive::new(file)?;
    let mut manifest_bytes = Vec::new();
    zip.by_name("manifest.json")
        .map_err(|_| RonaError::InvalidPackage("manifest.json tidak ditemukan di .rona".into()))?
        .read_to_end(&mut manifest_bytes)?;
    Ok(serde_json::from_slice(&manifest_bytes)?)
}

/// Memindai seluruh file `.rona` di sebuah direktori dan mengembalikan `(PathBuf, RonaManifest)`.
pub fn scan_rona_dir(dir: &Path) -> Vec<(PathBuf, RonaManifest)> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if path
            .extension()
            .and_then(|s| s.to_str())
            .is_some_and(|ext| ext.eq_ignore_ascii_case(RONA_EXTENSION))
        {
            if let Ok(manifest) = load_rona_manifest(&path) {
                out.push((path, manifest));
            }
        }
    }
    out.sort_by(|a, b| a.1.name.cmp(&b.1.name));
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::RonaBody;

    fn build_rona_zip(manifest_val: &serde_json::Value, root: &Rona) -> Vec<u8> {
        let mut cursor = Cursor::new(Vec::new());
        {
            let mut zip = ZipWriter::new(&mut cursor);
            let opts = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
            zip.start_file("manifest.json", opts).unwrap();
            zip.write_all(&serde_json::to_vec(manifest_val).unwrap())
                .unwrap();
            zip.start_file("rona.json", opts).unwrap();
            zip.write_all(&serde_json::to_vec(root).unwrap()).unwrap();
            zip.finish().unwrap();
        }
        cursor.into_inner()
    }

    #[test]
    fn test_schema_version_migration_and_future_rejection() {
        let root = Rona::new("SchemaTest", RonaBody::Empty).with_role("project");

        // 1. migrate_rona_value(0, &mut val) succeeds on valid JSON object
        let mut val = serde_json::to_value(&root).unwrap();
        assert!(migrate_rona_value(0, &mut val).is_ok());

        // 2. load_rona_bytes rejects schema_version = CURRENT_SCHEMA_VERSION + 1
        let manifest = RonaManifest::from_root(&root);
        let mut future_manifest = serde_json::to_value(&manifest).unwrap();
        future_manifest["schema_version"] = serde_json::json!(CURRENT_SCHEMA_VERSION + 1);
        let future_bytes = build_rona_zip(&future_manifest, &root);
        let future_res = load_rona_bytes(&future_bytes);
        assert!(
            matches!(future_res, Err(RonaError::InvalidPackage(_))),
            "expected InvalidPackage error for future schema_version, got {future_res:?}"
        );

        // 3. Omitted schema_version defaults to CURRENT_SCHEMA_VERSION
        let mut legacy_manifest = serde_json::to_value(&manifest).unwrap();
        legacy_manifest
            .as_object_mut()
            .unwrap()
            .remove("schema_version");
        let legacy_bytes = build_rona_zip(&legacy_manifest, &root);
        let loaded = load_rona_bytes(&legacy_bytes)
            .expect("package without schema_version should default to CURRENT_SCHEMA_VERSION");
        assert_eq!(loaded.manifest.schema_version, CURRENT_SCHEMA_VERSION);
        assert_eq!(loaded.root.name, "SchemaTest");
    }

    #[test]
    fn test_save_rona_bytes_roundtrip() {
        let root = Rona::new("BytesRoundtrip",
            RonaBody::Text(crate::TextDoc::plain("Halo {{nama}}")),
        );
        let mut pkg = RonaPackage::new(root);
        pkg.manifest.targets = vec![RonaTarget::from_static("forma"), RonaTarget::from_static("reel")];
        pkg.assets
            .insert("fonts/inter.ttf".to_string(), b"font-bytes".to_vec());
        pkg.thumbnail_png = Some(vec![0x89, b'P', b'N', b'G']);

        let bytes = save_rona_bytes(&pkg).expect("save_rona_bytes should succeed");
        let loaded = load_rona_bytes(&bytes).expect("load_rona_bytes should succeed");

        assert_eq!(loaded.manifest.schema_version, CURRENT_SCHEMA_VERSION);
        assert_eq!(loaded.root.name, "BytesRoundtrip");
        assert_eq!(
            loaded.assets.get("fonts/inter.ttf").map(Vec::as_slice),
            Some(b"font-bytes".as_slice())
        );
        assert_eq!(
            loaded.thumbnail_png.as_deref(),
            Some(&[0x89, b'P', b'N', b'G'][..])
        );
    }

    #[test]
    fn test_migrate_v1_comprehensive_to_v2() {
        let root_id = Uuid::new_v4();
        let rect_id = Uuid::new_v4();
        let circle_id = Uuid::new_v4();
        let ellipse_id = Uuid::new_v4();
        let poly_id = Uuid::new_v4();
        let line_id = Uuid::new_v4();
        let path_id = Uuid::new_v4();
        let img_id = Uuid::new_v4();
        let txt_id = Uuid::new_v4();

        let mut v1_doc = serde_json::json!({
            "id": root_id,
            "name": "V1Root",
            "kind": "page",
            "visible": true,
            "placement": {
                "x": 0.0,
                "y": 0.0,
                "z_index": 2,
                "width": 1080.0,
                "height": 1920.0,
                "scale_x": 1.0,
                "scale_y": 1.0,
                "rotation_deg": 0.0,
                "skew_x": 0.0,
                "skew_y": 0.0,
                "anchor_x": 0.5,
                "anchor_y": 0.5
            },
            "layout": {
                "direction": "column",
                "gap": 12.0,
                "padding": [10.0, 20.0, 30.0, 40.0]
            },
            "repeat": {
                "input_key": "items",
                "limit": 4,
                "step_x": 120.0,
                "step_y": 80.0
            },
            "audio": {
                "volume": 0.75,
                "fade_in": 0.5,
                "fade_out": 1.25
            },
            "anim": {
                "loop_mode": "repeat",
                "loop_duration": 2.0,
                "fit_loop_to_duration": true,
                "in_presets": [{ "kind": "fade_in", "duration": 0.4 }],
                "out_presets": [{ "kind": "fade_out", "duration": 0.4 }],
                "loop_presets": [{ "kind": "pulse", "duration": 1.0 }]
            },
            "style": {
                "fills": [{ "kind": "solid", "value": "#112233FF" }],
                "strokes": [{
                    "paint": { "kind": "solid", "value": "#FFFFFFFF" },
                    "width": 3.0,
                    "dash_array": [6.0, 3.0],
                    "dash_offset": 1.5
                }],
                "drop_shadows": [{
                    "color": "#000000AA",
                    "offset_x": 2.0,
                    "offset_y": 6.0,
                    "blur": 10.0,
                    "spread": 1.0
                }],
                "inner_shadows": [{
                    "color": "#FFFFFF44",
                    "offset_x": -1.0,
                    "offset_y": 3.0,
                    "blur": 5.0,
                    "choke": 0.25
                }],
                "corner_radius": [8.0, 8.0, 8.0, 8.0],
                "crop": { "left": 0.1, "right": 0.1, "top": 0.0, "bottom": 0.0 }
            },
            "extra": {
                "track_kind": "overlay",
                "custom_flag": true
            },
            "body": { "type": "empty" },
            "children": [
                {
                    "id": rect_id,
                    "name": "Rect",
                    "kind": "shape",
                    "placement": { "x": 10.0, "y": -20.0, "scale_x": 1.5, "scale_y": 0.8, "rotation_deg": 15.0 },
                    "body": {
                        "type": "rect",
                        "width": 200.0,
                        "height": 100.0,
                        "corner_radius": [12.0, 12.0, 12.0, 12.0],
                        "fill": { "type": "static", "value": { "kind": "solid", "value": "#FF0000FF" } },
                        "stroke": { "paint": { "kind": "solid", "value": "#00FF00FF" }, "width": 2.0, "dash_array": [4.0, 2.0], "dash_offset": 0.5 }
                    }
                },
                {
                    "id": circle_id,
                    "name": "Circle",
                    "body": { "type": "circle", "radius": 45.0, "fill": { "kind": "solid", "value": "#0000FFFF" } }
                },
                {
                    "id": ellipse_id,
                    "name": "Ellipse",
                    "body": { "type": "ellipse", "rx": 60.0, "ry": 30.0 }
                },
                {
                    "id": poly_id,
                    "name": "Poly",
                    "body": { "type": "polygon", "sides": 5, "radius": 40.0, "inner_radius": 20.0, "corner_rounding": 4.0 }
                },
                {
                    "id": line_id,
                    "name": "Line",
                    "body": { "type": "line", "x1": -50.0, "y1": 0.0, "x2": 50.0, "y2": 25.0, "stroke": { "paint": { "kind": "solid", "value": "#FFFFFFFF" }, "width": 4.0 } }
                },
                {
                    "id": path_id,
                    "name": "Path",
                    "body": { "type": "path", "d": { "type": "static", "value": "M 0 0 L 10 10" }, "trim_start": 0.1, "trim_end": 0.9, "trim_offset": 0.05 }
                },
                {
                    "id": img_id,
                    "name": "Img",
                    "placement": { "x_ratio": 0.25, "y_ratio": 0.75, "width_ratio": 0.5 },
                    "body": { "type": "image", "src": { "type": "static", "value": "img.png" }, "width": 400.0, "height": 300.0, "focal_point": [0.2, 0.8], "corner_radius": [16.0, 16.0, 16.0, 16.0] }
                },
                {
                    "id": txt_id,
                    "name": "Txt",
                    "body": {
                        "type": "text",
                        "background": { "paint": { "kind": "solid", "value": "#00000080" }, "padding_x": 14.0, "padding_y": 6.0, "corner_radius": 8.0 },
                        "stroke": { "paint": { "kind": "solid", "value": "#000000FF" }, "width": 2.0, "dash_array": [2.0], "dash_offset": 1.0 },
                        "spans": [{
                            "text": { "type": "static", "value": "Halo" },
                            "active_style": {
                                "offset_x": 3.0,
                                "offset_y": -4.0,
                                "rotation_deg": 5.0,
                                "background": { "paint": { "kind": "solid", "value": "#FFAA00FF" }, "padding_x": 8.0, "padding_y": 3.0 },
                                "drop_shadow": { "color": "#000000FF", "offset_x": 1.0, "offset_y": 2.0, "blur": 4.0, "spread": 0.5 }
                            }
                        }]
                    }
                }
            ]
        });

        migrate_rona_value(1, &mut v1_doc).expect("v1 -> v2 migration must succeed");
        let root: Rona = serde_json::from_value(v1_doc).expect("migrated JSON must deserialize to v2 Rona");

        assert_eq!(root.role.as_deref(), Some("page"));
        assert_eq!(root.placement.z, 2);
        assert_eq!(root.placement.width_px(), Some(1080.0));
        assert_eq!(root.placement.height_px(), Some(1920.0));
        assert_eq!(root.layout.as_ref().unwrap().gap, crate::Vec2::splat(12.0));
        assert_eq!(
            root.layout.as_ref().unwrap().padding,
            crate::Edges::new(10.0, 20.0, 30.0, 40.0)
        );
        assert_eq!(root.repeat.as_ref().unwrap().step, crate::Vec2::new(120.0, 80.0));
        assert!((root.audio.fade.in_sec - 0.5).abs() < 1e-6);
        assert!((root.audio.fade.out_sec - 1.25).abs() < 1e-6);
        assert_eq!(root.anim.looping.mode, crate::LoopMode::Repeat);
        assert_eq!(root.anim.presets.enter.len(), 1);
        assert_eq!(root.anim.presets.exit.len(), 1);
        assert_eq!(root.anim.presets.active.len(), 1);
        assert_eq!(root.style.fills.len(), 1);
        assert_eq!(root.style.strokes[0].dash.as_ref().unwrap().pattern, vec![6.0, 3.0]);
        assert_eq!(root.style.shadows.len(), 2);
        assert!(!root.style.shadows[0].inset);
        assert!(root.style.shadows[1].inset);
        assert_eq!(root.style.shadows[1].spread, 0.25);
        assert_eq!(root.style.corners.radius, [8.0; 4]);
        assert_eq!(root.extras.get("slot").and_then(|v| v.as_str()), Some("overlay"));

        // Children verification
        let r = &root.children[0];
        assert!(matches!(r.body, RonaBody::Shape(crate::ShapeGeometry::Rect { width: 200.0, height: 100.0 })));
        assert_eq!(r.style.corners.radius, [12.0; 4]);
        assert_eq!(r.style.fills.len(), 1);
        assert_eq!(r.style.strokes.len(), 1);
        assert_eq!(r.placement.scale, crate::Vec2::new(1.5, 0.8));
        assert_eq!(r.placement.rotation, 15.0);

        assert!(matches!(root.children[1].body, RonaBody::Shape(crate::ShapeGeometry::Circle { radius: 45.0 })));
        assert!(matches!(root.children[2].body, RonaBody::Shape(crate::ShapeGeometry::Ellipse { rx: 60.0, ry: 30.0 })));
        assert!(matches!(root.children[3].body, RonaBody::Shape(crate::ShapeGeometry::Polygon { sides: 5, .. })));
        assert!(matches!(
            root.children[4].body,
            RonaBody::Shape(crate::ShapeGeometry::Line { from, to })
                if from == crate::Vec2::new(-50.0, 0.0) && to == crate::Vec2::new(50.0, 25.0)
        ));
        assert!(matches!(root.children[5].body, RonaBody::Shape(crate::ShapeGeometry::Path { .. })));

        let img = &root.children[6];
        assert_eq!(img.placement.x, crate::Length::Percent(25.0));
        assert_eq!(img.placement.y, crate::Length::Percent(75.0));
        assert_eq!(img.placement.width.value, crate::Length::Percent(50.0));
        assert!(matches!(img.body, RonaBody::Image { focal, .. } if focal == crate::Vec2::new(0.2, 0.8)));
        assert_eq!(img.style.corners.radius, [16.0; 4]);

        let txt = &root.children[7];
        if let RonaBody::Text(doc) = &txt.body {
            assert_eq!(doc.background.as_ref().unwrap().padding, crate::Vec2::new(14.0, 6.0));
            let act = doc.spans[0].active_style.as_ref().unwrap();
            assert_eq!(act.offset, Some(crate::Vec2::new(3.0, -4.0)));
            assert_eq!(act.rotation, Some(5.0));
            assert_eq!(act.shadow.as_ref().unwrap().offset, crate::Vec2::new(1.0, 2.0));
        } else {
            panic!("expected Text body");
        }

        // Test load_rona_bytes on unversioned v1 zip
        let manifest_v1 = serde_json::json!({
            "id": root_id,
            "name": "V1Legacy",
            "app": { "kind": "forma" },
            "created_at": 1,
            "updated_at": 1
        });
        let v1_root_raw = serde_json::json!({
            "id": root_id,
            "name": "V1Legacy",
            "kind": "rect",
            "placement": { "x": 50.0, "y": -10.0 },
            "body": { "type": "rect", "width": 120.0, "height": 60.0 }
        });
        let mut cursor = Cursor::new(Vec::new());
        {
            let mut zip = ZipWriter::new(&mut cursor);
            let opts = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
            zip.start_file("manifest.json", opts).unwrap();
            zip.write_all(&serde_json::to_vec(&manifest_v1).unwrap()).unwrap();
            zip.start_file("rona.json", opts).unwrap();
            zip.write_all(&serde_json::to_vec(&v1_root_raw).unwrap()).unwrap();
            zip.finish().unwrap();
        }
        let loaded = load_rona_bytes(&cursor.into_inner()).expect("unversioned v1 zip should load & migrate");
        assert_eq!(loaded.manifest.schema_version, CURRENT_SCHEMA_VERSION);
        assert!(loaded.manifest.extensions.contains_key("app"));
        assert!(matches!(
            loaded.root.body,
            RonaBody::Shape(crate::ShapeGeometry::Rect { width: 120.0, height: 60.0 })
        ));
    }
}
