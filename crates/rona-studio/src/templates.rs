//! Akses kompatibilitas template standar dari katalog paket `rona-base/packages/templates/`.
//! Template berdesain/konten sepenuhnya dikelola sebagai paket frontend (offline/online)
//! atau paket eksternal user via `register_package_files` / `load_packages`.

use rona_core::Scene;
use serde_json::{json, Value};

pub fn list_templates() -> Value {
    let catalog = rona_base::default_catalog();
    let entries: Vec<Value> = catalog
        .list_templates()
        .into_iter()
        .map(|tpl| {
            let w = tpl.width.or_else(|| tpl.scene.as_ref().map(|s| s.width)).unwrap_or(1920);
            let h = tpl.height.or_else(|| tpl.scene.as_ref().map(|s| s.height)).unwrap_or(1080);
            let dur = tpl
                .duration
                .or_else(|| tpl.scene.as_ref().and_then(|s| s.root.timing.duration))
                .unwrap_or(6.0);
            json!({
                "id": tpl.id,
                "name": tpl.label,
                "category": tpl.category,
                "description": tpl.description,
                "mode": tpl.mode,
                "width": w,
                "height": h,
                "duration": dur,
                "thumbnail": tpl.thumbnail,
            })
        })
        .collect();
    Value::Array(entries)
}

pub fn build_template_scene(template_id: &str) -> Result<(Scene, String), String> {
    let catalog = rona_base::default_catalog();
    let tpl = catalog
        .get_template(template_id)
        .or_else(|| catalog.get_template(&format!("base:{template_id}")))
        .ok_or_else(|| format!("Template '{template_id}' tidak ditemukan"))?;
    let scene = tpl
        .scene
        .clone()
        .ok_or_else(|| format!("Template '{template_id}' tidak memiliki definisi scene"))?;
    Ok((scene, tpl.bg_hex.clone()))
}
