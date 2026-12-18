use std::collections::HashMap;
use std::io::{Cursor, Write};

use rona_core::{
    evaluate_rona, load_rona_bytes, save_rona_bytes, CURRENT_SCHEMA_VERSION, RonaPackage,
};
use rona_files::{elements, forma_presets, subtitle_presets, text_presets, transitions};
use serde_json::{json, Map, Value};
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipWriter};

fn downgrade_stroke(val: &mut Value) {
    let Some(map) = val.as_object_mut() else {
        return;
    };
    if let Some(dash) = map.remove("dash").and_then(|v| v.as_object().cloned()) {
        if let Some(pat) = dash.get("pattern") {
            map.insert("dash_array".to_string(), pat.clone());
        }
        if let Some(off) = dash.get("offset") {
            map.insert("dash_offset".to_string(), off.clone());
        }
    }
}

fn downgrade_shadow(val: &Value) -> (bool, Value) {
    let inset = val.get("inset").and_then(|v| v.as_bool()).unwrap_or(false);
    let ox = val
        .get("offset")
        .and_then(|o| o.get("x"))
        .and_then(|v| v.as_f64())
        .unwrap_or(0.0);
    let oy = val
        .get("offset")
        .and_then(|o| o.get("y"))
        .and_then(|v| v.as_f64())
        .unwrap_or(4.0);
    let color = val
        .get("color")
        .cloned()
        .unwrap_or_else(|| json!("#00000080"));
    let blur = val.get("blur").cloned().unwrap_or_else(|| json!(12.0));
    let spread = val.get("spread").cloned().unwrap_or_else(|| json!(0.0));
    if inset {
        (
            true,
            json!({
                "color": color,
                "offset_x": ox,
                "offset_y": oy,
                "blur": blur,
                "choke": spread,
            }),
        )
    } else {
        (
            false,
            json!({
                "color": color,
                "offset_x": ox,
                "offset_y": oy,
                "blur": blur,
                "spread": spread,
            }),
        )
    }
}

fn downgrade_text_bg(val: &mut Value) {
    let Some(map) = val.as_object_mut() else {
        return;
    };
    if let Some(pad) = map.remove("padding").and_then(|v| v.as_object().cloned()) {
        if let Some(px) = pad.get("x") {
            map.insert("padding_x".to_string(), px.clone());
        }
        if let Some(py) = pad.get("y") {
            map.insert("padding_y".to_string(), py.clone());
        }
    }
}

fn downgrade_length_and_ratio(
    map: &mut Map<String, Value>,
    key: &str,
    ratio_key: &str,
    default_px: f64,
) {
    let Some(val) = map.remove(key) else {
        map.insert(key.to_string(), json!(default_px));
        return;
    };
    if let Some(px) = val.get("px").and_then(|v| v.as_f64()) {
        map.insert(key.to_string(), json!(px));
    } else if let Some(pct) = val.get("percent").and_then(|v| v.as_f64()) {
        map.insert(key.to_string(), json!(default_px));
        map.insert(ratio_key.to_string(), json!(pct / 100.0));
    } else {
        map.insert(key.to_string(), json!(default_px));
    }
}

fn downgrade_size_spec(map: &mut Map<String, Value>, key: &str, ratio_key: &str) {
    let Some(val) = map.remove(key) else {
        return;
    };
    let inner = val.get("value").unwrap_or(&val);
    if let Some(px) = inner.get("px").and_then(|v| v.as_f64()) {
        map.insert(key.to_string(), json!(px));
    } else if let Some(pct) = inner.get("percent").and_then(|v| v.as_f64()) {
        map.insert(ratio_key.to_string(), json!(pct / 100.0));
    }
}

fn downgrade_node_v2_to_v1(node: &mut Value) {
    let Some(map) = node.as_object_mut() else {
        return;
    };

    if let Some(role) = map.get("role").cloned() {
        if !role.is_null() {
            map.insert("kind".to_string(), role);
        }
    }

    if let Some(mut extras) = map.remove("extras") {
        if let Some(emap) = extras.as_object_mut() {
            if let Some(slot) = emap.remove("slot") {
                emap.insert("track_kind".to_string(), slot);
            }
        }
        map.insert("extra".to_string(), extras);
    }

    if let Some(pl) = map.get_mut("placement").and_then(|v| v.as_object_mut()) {
        downgrade_length_and_ratio(pl, "x", "x_ratio", 0.0);
        downgrade_length_and_ratio(pl, "y", "y_ratio", 0.0);
        if let Some(z) = pl.remove("z") {
            pl.insert("z_index".to_string(), z);
        }
        downgrade_size_spec(pl, "width", "width_ratio");
        downgrade_size_spec(pl, "height", "height_ratio");
        if let Some(scale) = pl.remove("scale").and_then(|v| v.as_object().cloned()) {
            pl.insert(
                "scale_x".to_string(),
                scale.get("x").cloned().unwrap_or_else(|| json!(1.0)),
            );
            pl.insert(
                "scale_y".to_string(),
                scale.get("y").cloned().unwrap_or_else(|| json!(1.0)),
            );
        }
        if let Some(rot) = pl.remove("rotation") {
            pl.insert("rotation_deg".to_string(), rot);
        }
        if let Some(skew) = pl.remove("skew").and_then(|v| v.as_object().cloned()) {
            pl.insert(
                "skew_x".to_string(),
                skew.get("x").cloned().unwrap_or_else(|| json!(0.0)),
            );
            pl.insert(
                "skew_y".to_string(),
                skew.get("y").cloned().unwrap_or_else(|| json!(0.0)),
            );
        }
        if let Some(anchor) = pl.remove("anchor").and_then(|v| v.as_object().cloned()) {
            pl.insert(
                "anchor_x".to_string(),
                anchor.get("x").cloned().unwrap_or_else(|| json!(0.5)),
            );
            pl.insert(
                "anchor_y".to_string(),
                anchor.get("y").cloned().unwrap_or_else(|| json!(0.5)),
            );
        }
    }

    if let Some(layout) = map.get_mut("layout").and_then(|v| v.as_object_mut()) {
        if let Some(gap) = layout.get("gap").and_then(|v| v.as_object()).cloned() {
            let gx = gap.get("x").and_then(|v| v.as_f64()).unwrap_or(0.0);
            layout.insert("gap".to_string(), json!(gx));
        }
        if let Some(pad) = layout.get("padding").and_then(|v| v.as_object()).cloned() {
            layout.insert(
                "padding".to_string(),
                json!([
                    pad.get("top").cloned().unwrap_or_else(|| json!(0.0)),
                    pad.get("right").cloned().unwrap_or_else(|| json!(0.0)),
                    pad.get("bottom").cloned().unwrap_or_else(|| json!(0.0)),
                    pad.get("left").cloned().unwrap_or_else(|| json!(0.0)),
                ]),
            );
        }
    }

    if let Some(repeat) = map.get_mut("repeat").and_then(|v| v.as_object_mut()) {
        if let Some(step) = repeat.remove("step").and_then(|v| v.as_object().cloned()) {
            repeat.insert(
                "step_x".to_string(),
                step.get("x").cloned().unwrap_or_else(|| json!(0.0)),
            );
            repeat.insert(
                "step_y".to_string(),
                step.get("y").cloned().unwrap_or_else(|| json!(0.0)),
            );
        }
    }

    if let Some(audio) = map.get_mut("audio").and_then(|v| v.as_object_mut()) {
        if let Some(fade) = audio.remove("fade").and_then(|v| v.as_object().cloned()) {
            audio.insert(
                "fade_in".to_string(),
                fade.get("in_sec").cloned().unwrap_or_else(|| json!(0.0)),
            );
            audio.insert(
                "fade_out".to_string(),
                fade.get("out_sec").cloned().unwrap_or_else(|| json!(0.0)),
            );
        }
    }

    if let Some(anim) = map.get_mut("anim").and_then(|v| v.as_object_mut()) {
        if let Some(looping) = anim.remove("looping").and_then(|v| v.as_object().cloned()) {
            if let Some(v) = looping.get("mode") {
                anim.insert("loop_mode".to_string(), v.clone());
            }
            if let Some(v) = looping.get("duration") {
                anim.insert("loop_duration".to_string(), v.clone());
            }
            if let Some(v) = looping.get("count") {
                anim.insert("loop_count".to_string(), v.clone());
            }
            if let Some(v) = looping.get("fit_to_duration") {
                anim.insert("fit_loop_to_duration".to_string(), v.clone());
            }
        }
        if let Some(presets) = anim.remove("presets").and_then(|v| v.as_object().cloned()) {
            if let Some(v) = presets.get("enter") {
                anim.insert("in_presets".to_string(), v.clone());
            }
            if let Some(v) = presets.get("exit") {
                anim.insert("out_presets".to_string(), v.clone());
            }
            if let Some(v) = presets.get("active") {
                anim.insert("loop_presets".to_string(), v.clone());
            }
        }
    }

    if let Some(style) = map.get_mut("style").and_then(|v| v.as_object_mut()) {
        if let Some(corners) = style.remove("corners").and_then(|v| v.as_object().cloned()) {
            if let Some(rad) = corners.get("radius") {
                style.insert("corner_radius".to_string(), rad.clone());
            }
        }
        if let Some(fills) = style.get_mut("fills").and_then(|v| v.as_array_mut()) {
            for f in fills.iter_mut() {
                if f.get("type").and_then(|t| t.as_str()) == Some("static") {
                    if let Some(inner) = f.get("value").cloned() {
                        *f = inner;
                    }
                }
            }
        }
        if let Some(strokes) = style.get_mut("strokes").and_then(|v| v.as_array_mut()) {
            for st in strokes.iter_mut() {
                downgrade_stroke(st);
            }
        }
        if let Some(shadows) = style.remove("shadows").and_then(|v| v.as_array().cloned()) {
            let mut drops = Vec::new();
            let mut inners = Vec::new();
            for s in &shadows {
                let (is_inner, ds) = downgrade_shadow(s);
                if is_inner {
                    inners.push(ds);
                } else {
                    drops.push(ds);
                }
            }
            if !drops.is_empty() {
                style.insert("drop_shadows".to_string(), Value::Array(drops));
            }
            if !inners.is_empty() {
                style.insert("inner_shadows".to_string(), Value::Array(inners));
            }
        }
    }

    if let Some(body) = map.get_mut("body").and_then(|v| v.as_object_mut()) {
        let btype = body
            .get("type")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        if btype == "shape" {
            let shape = body
                .remove("shape")
                .and_then(|v| v.as_str().map(str::to_string))
                .unwrap_or_else(|| "rect".to_string());
            body.insert("type".to_string(), json!(shape));
            if shape == "line" {
                if let Some(from) = body.remove("from").and_then(|v| v.as_object().cloned()) {
                    body.insert("x1".to_string(), from.get("x").cloned().unwrap_or(json!(0.0)));
                    body.insert("y1".to_string(), from.get("y").cloned().unwrap_or(json!(0.0)));
                }
                if let Some(to) = body.remove("to").and_then(|v| v.as_object().cloned()) {
                    body.insert("x2".to_string(), to.get("x").cloned().unwrap_or(json!(0.0)));
                    body.insert("y2".to_string(), to.get("y").cloned().unwrap_or(json!(0.0)));
                }
            }
        } else if btype == "image" {
            if let Some(focal) = body.remove("focal").and_then(|v| v.as_object().cloned()) {
                body.insert(
                    "focal_point".to_string(),
                    json!([
                        focal.get("x").cloned().unwrap_or(json!(0.5)),
                        focal.get("y").cloned().unwrap_or(json!(0.5)),
                    ]),
                );
            }
        } else if btype == "text" {
            if let Some(bg) = body.get_mut("background") {
                downgrade_text_bg(bg);
            }
            if let Some(st) = body.get_mut("stroke") {
                downgrade_stroke(st);
            }
            if let Some(spans) = body.get_mut("spans").and_then(|v| v.as_array_mut()) {
                for sp in spans.iter_mut() {
                    let Some(sp_map) = sp.as_object_mut() else {
                        continue;
                    };
                    if let Some(st) = sp_map.get_mut("stroke") {
                        downgrade_stroke(st);
                    }
                    if let Some(act) = sp_map
                        .get_mut("active_style")
                        .and_then(|v| v.as_object_mut())
                    {
                        if let Some(off) = act.remove("offset").and_then(|v| v.as_object().cloned()) {
                            if let Some(x) = off.get("x") {
                                act.insert("offset_x".to_string(), x.clone());
                            }
                            if let Some(y) = off.get("y") {
                                act.insert("offset_y".to_string(), y.clone());
                            }
                        }
                        if let Some(rot) = act.remove("rotation") {
                            act.insert("rotation_deg".to_string(), rot);
                        }
                        if let Some(bg) = act.get_mut("background") {
                            downgrade_text_bg(bg);
                        }
                        if let Some(st) = act.get_mut("stroke") {
                            downgrade_stroke(st);
                        }
                        if let Some(sh) = act.remove("shadow") {
                            let (_, ds) = downgrade_shadow(&sh);
                            act.insert("drop_shadow".to_string(), ds);
                        }
                    }
                }
            }
        }
    }

    if let Some(children) = map.get_mut("children").and_then(|v| v.as_array_mut()) {
        for ch in children.iter_mut() {
            downgrade_node_v2_to_v1(ch);
        }
    }
}

fn build_v1_package_zip(pkg: &RonaPackage, omit_schema_version: bool) -> Vec<u8> {
    let mut manifest_val = serde_json::to_value(&pkg.manifest).unwrap();
    if let Some(m) = manifest_val.as_object_mut() {
        if omit_schema_version {
            m.remove("schema_version");
        } else {
            m.insert("schema_version".to_string(), json!(1));
        }
    }
    let mut root_val = serde_json::to_value(&pkg.root).unwrap();
    downgrade_node_v2_to_v1(&mut root_val);

    let mut cursor = Cursor::new(Vec::new());
    {
        let mut zip = ZipWriter::new(&mut cursor);
        let opts = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
        zip.start_file("manifest.json", opts).unwrap();
        zip.write_all(&serde_json::to_vec(&manifest_val).unwrap())
            .unwrap();
        zip.start_file("rona.json", opts).unwrap();
        zip.write_all(&serde_json::to_vec(&root_val).unwrap())
            .unwrap();
        for (rel, bytes) in &pkg.assets {
            zip.start_file(format!("assets/{rel}"), opts).unwrap();
            zip.write_all(bytes).unwrap();
        }
        zip.finish().unwrap();
    }
    cursor.into_inner()
}

fn collect_all_builtin_packages() -> Vec<RonaPackage> {
    let mut all = Vec::new();
    for (_, b) in elements::all_builtin() {
        all.push(b());
    }
    all.extend(text_presets::builtin_text_templates());
    all.extend(text_presets::builtin_forma_text_presets());
    all.extend(subtitle_presets::builtin_subtitle_templates());
    all.extend(forma_presets::builtin_forma_templates());
    all.extend(transitions::builtin_transitions());
    all
}

#[test]
fn all_builtin_packages_roundtrip_and_v1_migration_evaluates_identically() {
    let pkgs = collect_all_builtin_packages();
    assert!(!pkgs.is_empty());

    let no_overrides: HashMap<String, Value> = HashMap::new();
    for pkg in &pkgs {
        // 1. Round-trip v2 save/load preserves CURRENT_SCHEMA_VERSION
        let v2_bytes = save_rona_bytes(pkg).expect("save v2 bytes");
        let reloaded_v2 = load_rona_bytes(&v2_bytes).expect("reload v2 bytes");
        assert_eq!(reloaded_v2.manifest.schema_version, CURRENT_SCHEMA_VERSION);

        // 2. Downgrade to v1 JSON -> load_rona_bytes with explicit schema_version = 1
        let v1_bytes = build_v1_package_zip(pkg, false);
        let migrated = load_rona_bytes(&v1_bytes).unwrap_or_else(|e| {
            panic!("failed migrating '{}' from v1: {e}", pkg.manifest.name)
        });
        assert_eq!(migrated.manifest.schema_version, CURRENT_SCHEMA_VERSION);

        // 3. Downgrade to unversioned v1 JSON -> load_rona_bytes still auto-detects & migrates
        let v1_unversioned_bytes = build_v1_package_zip(pkg, true);
        let migrated_unver = load_rona_bytes(&v1_unversioned_bytes).unwrap_or_else(|e| {
            panic!(
                "failed migrating unversioned '{}' from v1: {e}",
                pkg.manifest.name
            )
        });
        assert_eq!(migrated_unver.manifest.schema_version, CURRENT_SCHEMA_VERSION);

        // 4. Compare evaluate_rona RenderPlan across multiple timestamps
        for t in [0.0_f64, 0.5_f64, 1.5_f64] {
            let plan_v2 = evaluate_rona(&reloaded_v2.root, t, &no_overrides);
            let plan_v1 = evaluate_rona(&migrated.root, t, &no_overrides);
            assert_eq!(
                plan_v1, plan_v2,
                "RenderPlan mismatch after v1->v2 migration on '{}' at t={t}",
                pkg.manifest.name
            );
            let plan_unver = evaluate_rona(&migrated_unver.root, t, &no_overrides);
            assert_eq!(
                plan_unver, plan_v2,
                "RenderPlan mismatch for unversioned v1 '{}' at t={t}",
                pkg.manifest.name
            );
        }
    }
}
