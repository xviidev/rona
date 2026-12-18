use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use rona_core::{
    register_script_runtime, run_script_init, set_project_assets, Bindable, BlendMode,
    FilterEffect, MediaFit, ResolvedNodeBody, ResolvedShapeGeometry, Rona, RonaBody, RonaManifest,
    RonaTarget, RonaTiming, ScriptAssetInfo, ScriptEvalContext, ScriptRuntime, ShapeGeometry,
};
use serde_json::{json, Value};

use crate::{eval_expr, eval_script, BoaScriptRuntime, ScriptLimits};

static GLOBAL_LOCK: Mutex<()> = Mutex::new(());

#[test]
fn test_var_fn_if_and_string_concat() {
    let mut inputs = HashMap::new();
    inputs.insert("harga".into(), json!(40000));
    inputs.insert("qty".into(), json!(3));

    let src = r#"
        function hitung_total(h, q) {
            var sub = h * q;
            if (sub >= 100000) {
                return sub * 0.9;
            }
            return sub;
        }
        var total = hitung_total(harga, qty);
        var label = "Total: Rp " + format_num(total);
        var ringkas = "Item: " + qty;
    "#;

    let out = eval_script(src, &inputs).expect("script must succeed");
    assert_eq!(out.overrides.get("total"), Some(&json!(108000)));
    assert_eq!(
        out.overrides.get("label"),
        Some(&json!("Total: Rp 108.000"))
    );
    assert_eq!(out.overrides.get("ringkas"), Some(&json!("Item: 3")));
}

#[test]
fn test_sandbox_loop_limit() {
    let rt = BoaScriptRuntime::with_limits(ScriptLimits {
        max_loop_iters: 200,
        max_recursion: 32,
        max_stack_size: 4096,
    });
    let mut root = Rona::new("LoopGuard", RonaBody::Empty);
    let ctx = ScriptEvalContext::default();
    let err = rt
        .run_eval("function render() { while (true) {} }", &mut root, &ctx)
        .expect_err("infinite loop must trigger RuntimeLimits");
    assert!(!err.is_empty());
}

#[test]
fn test_color_and_easing_helpers() {
    let inputs = HashMap::new();
    assert_eq!(
        eval_expr("rgba(255, 0, 128, 1.0)", &inputs).unwrap(),
        json!("#FF0080")
    );
    assert_eq!(
        eval_expr(r##"mix_color("#000000", "#FFFFFF", 0.5)"##, &inputs).unwrap(),
        json!("#808080")
    );
    let lin = eval_expr(r#"ease(0.5, "linear")"#, &inputs)
        .unwrap()
        .as_f64()
        .unwrap();
    assert!((lin - 0.5).abs() < 1e-4);
    let bez = eval_expr("bezier(0.5, 0.25, 0.1, 0.25, 1.0)", &inputs)
        .unwrap()
        .as_f64()
        .unwrap();
    assert!(bez > 0.5 && bez <= 1.0);
    let spr = eval_expr("spring(1.0)", &inputs)
        .unwrap()
        .as_f64()
        .unwrap();
    assert!((spr - 1.0).abs() < 1e-4);
    let stp = eval_expr("steps(0.4, 4, false)", &inputs)
        .unwrap()
        .as_f64()
        .unwrap();
    assert!((stp - 0.25).abs() < 1e-3);
}

#[test]
fn test_format_num_variants() {
    let inputs = HashMap::new();
    assert_eq!(eval_expr("format_num(10000)", &inputs).unwrap(), json!("10.000"));
    assert_eq!(eval_expr("format_num(10000, 1)", &inputs).unwrap(), json!("10.000,0"));
    assert_eq!(eval_expr("format_num(10000, 2)", &inputs).unwrap(), json!("10.000,00"));
    assert_eq!(
        eval_expr(r#"format_num(10000, 2, ",")"#, &inputs).unwrap(),
        json!("10,000.00")
    );
    assert_eq!(
        eval_expr(r#"format_num(10000, 2, ",", ",")"#, &inputs).unwrap(),
        json!("10,000,00")
    );
    assert_eq!(
        eval_expr(r#"format_num(10000.996, 2, ".", ",")"#, &inputs).unwrap(),
        json!("10.001,00")
    );
    assert_eq!(
        eval_expr(r#"format_num(10000, ",", ".", 1)"#, &inputs).unwrap(),
        json!("10,000.0")
    );
}

#[test]
fn test_datetime_helpers() {
    let inputs = HashMap::new();
    assert_eq!(
        eval_expr(r#"format_date("2026-12-04")"#, &inputs).unwrap(),
        json!("04 December 2026")
    );
    assert_eq!(
        eval_expr(
            r#"format_date("2026-12-04 09:05", "DDDD, DD MMM YYYY HH:mm")"#,
            &inputs
        )
        .unwrap(),
        json!("Friday, 04 Dec 2026 09:05")
    );
    let out = eval_script(
        r#"
        var id = {
            months: ["Januari", "Februari", "Maret", "April", "Mei", "Juni", "Juli", "Agustus", "September", "Oktober", "November", "Desember"],
            days: ["Senin", "Selasa", "Rabu", "Kamis", "Jumat", "Sabtu", "Minggu"],
            short: {
                months: ["Jan", "Feb", "Mar", "Apr", "Mei", "Jun", "Jul", "Agu", "Sep", "Okt", "Nov", "Des"],
                days: ["Sen", "Sel", "Rab", "Kam", "Jum", "Sab", "Min"]
            }
        };
        var tgl = format_date("2026-08-04", "DDDD, DD MMMM YYYY (DDD MMM)", id);
        "#,
        &inputs,
    )
    .unwrap();
    assert_eq!(
        out.overrides.get("tgl"),
        Some(&json!("Selasa, 04 Agustus 2026 (Sel Agu)"))
    );
    assert_eq!(eval_expr("format_time(125)", &inputs).unwrap(), json!("02:05"));
    assert_eq!(
        eval_expr("format_time(3665)", &inputs).unwrap(),
        json!("01:01:05")
    );
    assert!(eval_expr("now().year", &inputs).unwrap().as_i64().unwrap() >= 2024);
}

#[test]
fn test_text_formatting_helpers() {
    let out = eval_script(
        r##"
        var a = bold("Halo");
        var b = italic(bold("Rona"));
        var c = text_color("Promo", "#EF4444");
        var d = span("Diskon", { bold: true, color: "#3B82F6" });
        var u = upper("hello rona");
        var ttl = title("welcome to the jungle");
        "##,
        &HashMap::new(),
    )
    .unwrap();
    assert_eq!(out.overrides["a"]["text"], json!("Halo"));
    assert_eq!(out.overrides["a"]["bold"], json!(true));
    assert_eq!(out.overrides["b"]["italic"], json!(true));
    assert_eq!(out.overrides["b"]["bold"], json!(true));
    assert_eq!(out.overrides["c"]["color"], json!("#EF4444"));
    assert_eq!(out.overrides["d"]["color"], json!("#3B82F6"));
    assert_eq!(out.overrides["u"], json!("HELLO RONA"));
    assert_eq!(out.overrides["ttl"], json!("Welcome to the Jungle"));
}

#[test]
fn test_procedural_v2_nodes_patch_shadows_and_ellipse() {
    let rt = BoaScriptRuntime::new();
    let mut root = Rona::new("SchemaDriven", RonaBody::Empty).with_role("project");
    root.children.push(Rona::new(
        "Box",
        RonaBody::Shape(ShapeGeometry::Rect {
            width: 100.0,
            height: 100.0,
        }),
    ));

    let script = r##"
        function render() {
            var e_bez = ease(0.5, { cubic_bezier: [0.25, 0.1, 0.25, 1.0] });
            rona.node("Box").set({
                style: {
                    blend_mode: "screen",
                    filters: [{ kind: "blur", radius: 12.0 }],
                    shadows: [{ inset: false, color: "#00000080", offset: { x: 4, y: 8 }, blur: 16, spread: 0 }]
                }
            });
            rona.node.add({
                name: "Oval",
                placement: { x: { px: 120 }, y: { px: 80 } },
                body: { type: "shape", shape: "ellipse", rx: 90, ry: 45 },
                style: { fills: [{ type: "static", value: { kind: "solid", value: "#22C55E" } }] }
            });
            print("Generated nodes", len(rona.node.list()));
            return { e_bez: e_bez };
        }
    "##;

    let mut eval_root = root.clone();
    let out = rt
        .run_eval(script, &mut eval_root, &ScriptEvalContext::default())
        .expect("run_eval must succeed");
    assert_eq!(out.logs, vec!["Generated nodes 3"]);
    assert!(out.overrides["e_bez"].as_f64().unwrap() > 0.5);

    let plan = rona_core::evaluate_rona(&eval_root, 0.0, &HashMap::new());
    assert!(plan.items.iter().any(|it| matches!(
        it.body,
        ResolvedNodeBody::Shape(ResolvedShapeGeometry::Ellipse { rx, ry })
            if (rx - 90.0).abs() < 1e-3 && (ry - 45.0).abs() < 1e-3
    )));
    let box_item = plan
        .items
        .iter()
        .find(|it| it.name == "Box")
        .expect("Box render item");
    assert_eq!(box_item.style.blend_mode, BlendMode::Screen);
    assert_eq!(box_item.style.shadows.len(), 1);
    assert!(box_item
        .style
        .filters
        .iter()
        .any(|f| matches!(f, FilterEffect::Blur { radius } if *radius > 11.0)));
}

#[test]
fn test_rona_node_add_list_remove_and_v2_schema() {
    let rt = BoaScriptRuntime::new();
    let mut root = Rona::new("Doc", RonaBody::Empty).with_role("project");
    let kotak = Rona::new(
        "Kotak",
        RonaBody::Shape(ShapeGeometry::Rect {
            width: 100.0,
            height: 100.0,
        }),
    );
    root.children.push(kotak);

    let script = r#"
        function render() {
            rona.node("Kotak").set({
                visible: false,
                locked: true,
                placement: { z: 5 },
                audio: { muted: true, volume: 0.5 }
            });
            var ids = [];
            for (var item = 1; item < 5; item++) {
                var n = rona.node.add("rect", {
                    name: "Box_" + str(item),
                    placement: { y: { px: item * 200 - 500 } }
                });
                ids.push(n.id);
            }
            rona.node(ids[0]).set({ visible: false, placement: { x: { px: 42 } } });
            var count_all = len(rona.node.list());
            var fetched = rona.node(ids[0]);
            var by_name = rona.node("Box_3");
            rona.node(ids[1]).remove();
            return {
                count_all: count_all,
                fetched_x: fetched.placement.x.px,
                fetched_vis: fetched.visible,
                by_name_y: by_name.placement.y.px,
                count_after_remove: len(rona.node.list())
            };
        }
    "#;

    let out = rt
        .run_eval(script, &mut root, &ScriptEvalContext::default())
        .unwrap();
    // root + Kotak + 4 added = 6
    assert_eq!(out.overrides["count_all"], json!(6));
    assert_eq!(out.overrides["fetched_x"], json!(42));
    assert_eq!(out.overrides["fetched_vis"], json!(false));
    assert_eq!(out.overrides["by_name_y"], json!(100));
    assert_eq!(out.overrides["count_after_remove"], json!(5));

    let k = &root.children[0];
    assert!(!k.visible);
    assert!(k.locked);
    assert_eq!(k.placement.z, 5);
    assert!(k.audio.muted);
    assert!((k.audio.volume - 0.5).abs() < 1e-5);
    assert!(root.children.iter().all(|c| c.name != "Box_2"));
}

#[test]
fn test_rona_node_json_pure_v2_without_fake_flattened_fields() {
    let rt = BoaScriptRuntime::new();
    let mut root = Rona::new("PureDoc", RonaBody::Empty).with_role("project");
    root.children.push(Rona::new(
        "Clip1",
        RonaBody::Video {
            asset_id: None,
            src: Bindable::Static("a.mp4".into()),
            width: 1080.0,
            height: 1920.0,
            fit: MediaFit::Contain,
            in_point: 0.0,
            speed: 1.0,
            reversed: false,
            loop_media: false,
            freeze_frame: None,
        },
    ));
    let script = r#"
        function render() {
            var v = rona.node("Clip1");
            return {
                has_fake_x: v.x != null,
                has_fake_w: v.width != null,
                has_fake_op: v.opacity != null,
                has_body_muted: v.body.muted != null,
                locked_val: v.locked,
                audio_vol: v.audio.volume,
                audio_muted: v.audio.muted
            };
        }
    "#;
    let out = rt
        .run_eval(script, &mut root, &ScriptEvalContext::default())
        .unwrap();
    assert_eq!(out.overrides["has_fake_x"], json!(false));
    assert_eq!(out.overrides["has_fake_w"], json!(false));
    assert_eq!(out.overrides["has_fake_op"], json!(false));
    assert_eq!(out.overrides["has_body_muted"], json!(false));
    assert_eq!(out.overrides["locked_val"], json!(false));
    assert_eq!(out.overrides["audio_vol"].as_f64(), Some(1.0));
    assert_eq!(out.overrides["audio_muted"], json!(false));
}

#[test]
fn test_script_init_runs_once_and_render_runs_per_eval_e2e() {
    let _guard = GLOBAL_LOCK.lock().unwrap();
    register_script_runtime(Arc::new(BoaScriptRuntime::new()));
    set_project_assets(vec![ScriptAssetInfo {
        id: "asset-logo-1".into(),
        name: "logo.png".into(),
        kind: "image".into(),
        rel_path: "assets/logo.png".into(),
        width: Some(512),
        height: Some(512),
        duration_seconds: None,
        tags: vec![],
    }]);

    let mut root = Rona::new("Awal", RonaBody::Empty)
        .with_role("project")
        .with_script(
            r##"
            // Stray top-level call outside init()/render() must not mutate document!
            rona.node.add("rect", { name: "StrayRect" });

            function init() {
                rona.package.set({
                    name: "Template Promo",
                    author: "Rona Team",
                    category: "Promo",
                    tags: ["promo", "social"],
                    targets: ["forma", "reel"]
                });
                rona.doc.set({
                    width: 1080,
                    height: 1920,
                    fps: 60,
                    duration: 8.0,
                    background: "#111827"
                });
                rona.input.add("headline", {
                    label: "Judul",
                    type: "text",
                    default: "Diskon 50%"
                });
                rona.input.add("temp", "X");
                rona.input("temp").remove();
                var grp = rona.node.add("group", { name: "Kartu" });
                grp.add("text", { name: "JudulText", text: "{{upper(headline)}} - {{logo_id}}" });
                rona.node.add("rect", { name: "PermanentCard", placement: { x: { px: 20 }, y: { px: 30 } } });
            }

            function render() {
                var logo = rona.asset("logo.png");
                rona.node("PermanentCard").set({ placement: { x: { px: 100 } } });
                return {
                    pkg_author: rona.package.author,
                    doc_w: rona.doc.width,
                    logo_id: logo ? logo.id : "none",
                    headline: rona.input("headline").value
                };
            }
            "##,
        );

    let r1 = run_script_init(&mut root).expect("init must succeed");
    assert!(r1.ran);
    assert!(root.script_initialized);
    assert_eq!(root.inputs.len(), 1);
    assert_eq!(root.inputs[0].key, "headline");

    // Calling run_script_init again must be a no-op
    let r2 = run_script_init(&mut root).expect("second init must be no-op");
    assert!(!r2.ran);

    let manifest = RonaManifest::from_root(&root);
    assert_eq!(manifest.name, "Template Promo");
    assert_eq!(manifest.author, "Rona Team");
    assert_eq!(
        manifest.targets,
        vec![RonaTarget::new("forma"), RonaTarget::new("reel")]
    );
    let canvas = root.canvas.as_ref().unwrap();
    assert_eq!(canvas.width, 1080);
    assert_eq!(canvas.height, 1920);
    assert_eq!(canvas.fps, 60);

    // evaluate_rona invokes render() and renders non-destructively
    let mut ov = HashMap::new();
    ov.insert("headline".into(), json!("Flash Sale"));
    let plan = rona_core::evaluate_rona(&root, 0.0, &ov);

    assert!(!plan.items.iter().any(|it| it.name == "StrayRect"));
    let card = plan
        .items
        .iter()
        .find(|it| it.name == "PermanentCard")
        .expect("PermanentCard should exist");
    assert!((card.transform.x - 100.0).abs() < 1e-3);

    let text_item = plan
        .items
        .iter()
        .find(|it| it.name == "JudulText")
        .expect("JudulText");
    if let ResolvedNodeBody::Text(doc) = &text_item.body {
        let full: String = doc.spans.iter().map(|s| s.text.as_str()).collect();
        assert_eq!(full, "FLASH SALE - asset-logo-1");
    } else {
        panic!("expected Text body");
    }

    // Original root PermanentCard stays at x=20 (render() is non-destructive!)
    let perm = root.children.iter().find(|c| c.name == "PermanentCard").unwrap();
    assert!((perm.placement.x_px() - 20.0).abs() < 1e-3);

    set_project_assets(Vec::new());
}

#[test]
fn test_slotted_project_init_routes_added_rect_with_duration() {
    let rt = BoaScriptRuntime::new();
    let mut root = Rona::new("Proyek Slotted", RonaBody::Empty)
        .with_role("project")
        .with_timing(RonaTiming {
            start: 0.0,
            duration: Some(15.0),
            ..Default::default()
        });
    let mut t_overlay = Rona::new("Overlay", RonaBody::Empty);
    t_overlay
        .extras
        .insert("slot".to_string(), Value::String("text".to_string()));
    let mut t_video = Rona::new("Video Utama", RonaBody::Empty);
    t_video
        .extras
        .insert("slot".to_string(), Value::String("video".to_string()));
    root.children = vec![t_overlay, t_video];

    let script = r##"
        function init() {
            rona.node.add("rect", { name: "kotak_promo", width: 320, height: 180, fill: "#3B82F6" });
        }
    "##;
    rt.run_init(script, &mut root, &ScriptEvalContext::default())
        .unwrap();
    assert_eq!(root.children.len(), 2);
    assert_eq!(root.children[0].children.len(), 1);
    let added = &root.children[0].children[0];
    assert_eq!(added.name, "kotak_promo");
    assert!(added.timing.duration.unwrap_or(0.0) > 0.0);
}
