use std::collections::HashMap;

use rona_core::{
    evaluate_scene, Bindable, Content, EvalContext, Frame, Node, Paint, ResolvedContent, Scene,
    ScriptAssetInfo, ShapeGeometry, TextDoc,
};
use serde_json::json;

use crate::{eval_expr, eval_script, BoaScriptRuntime, ScriptLimits};

#[test]
fn eval_expr_computes_math_and_inputs() {
    let inputs = HashMap::from([("price".to_string(), json!(25000))]);
    let val = eval_expr("price * 2 + 500", &inputs).expect("eval_expr failed");
    assert_eq!(val, json!(50500));
}

#[test]
fn eval_script_uses_scene_dom_and_has_no_legacy_rona_global() {
    let src = r##"
        console.log("hello", 42);
        scene.export("has_rona", typeof rona !== "undefined");
        scene.export("clamped", clamp(120, 0, 100));
        scene.export("eased", ease.outCubic(0.5));
        scene.export("r1", rand(7));
        scene.export("r2", rand(7));
    "##;
    let out = eval_script(src, &HashMap::new()).expect("eval_script failed");
    assert_eq!(out.overrides.get("has_rona"), Some(&json!(false)));
    assert_eq!(out.overrides.get("clamped"), Some(&json!(100)));
    assert_eq!(out.overrides.get("r1"), out.overrides.get("r2"));
    assert_eq!(out.logs, vec!["hello 42".to_string()]);
}

#[test]
fn scene_dom_query_selector_tree_mutation_and_define_inputs() {
    let mut title = Node::new("Title", Content::Text(TextDoc::plain("DEFAULT")))
        .with_role("headline");
    title.frame = Frame::sized(400.0, 60.0);
    title.style.fills.push(Bindable::Static(Paint::solid("#FFFFFF")));

    let card = Node::empty("Card")
        .with_role("card")
        .with_frame(Frame::sized(500.0, 300.0))
        .with_child(title);

    let mut scene = Scene::new("DomDemo", 1080, 1920, 30);
    scene.root = scene.root.with_child(card);
    scene.root.script = Some(
        r##"
        const inp = scene.defineInputs({
            judul:  { type: "text", label: "Judul", default: "EVETRY STUDIO" },
            accent: { type: "color", label: "Aksen", default: "#7c3aed" },
            speed:  { type: "number", label: "Speed", default: 1.5, min: 0.5, max: 3, step: 0.1 },
        });
        const badgeText = scene.inputs.text("badge", "BARU");

        const h = scene.querySelector("#Card > text.headline");
        h.x = 120;
        h.y = 240;
        h.opacity = 0.75;
        h.text = inp.judul;

        const badge = scene.createNode("rect", {
            name: "Badge",
            width: 80,
            height: 32,
            fill: inp.accent,
        });
        const label = scene.createNode("text", { name: "BadgeLabel", text: badgeText });
        badge.append(label);
        scene.querySelector("#Card").append(badge);
        "##
        .to_string(),
    );

    let rt = BoaScriptRuntime::new();
    let ctx = EvalContext::new().with_script_runtime(&rt);
    let plan = evaluate_scene(&scene, 0.5, &ctx);

    let title_item = plan
        .items
        .iter()
        .find(|i| i.name == "Title")
        .expect("Title item missing");
    assert!((title_item.world_pos.x - 120.0).abs() < 0.01);
    assert!((title_item.world_pos.y - 240.0).abs() < 0.01);
    assert!((title_item.opacity - 0.75).abs() < 0.01);
    if let ResolvedContent::Text(doc) = &title_item.content {
        assert_eq!(doc.spans[0].text, "EVETRY STUDIO");
    } else {
        panic!("Expected ResolvedContent::Text");
    }

    assert!(plan.items.iter().any(|i| i.name == "Badge"));
    let badge_label = plan
        .items
        .iter()
        .find(|i| i.name == "BadgeLabel")
        .expect("BadgeLabel missing");
    if let ResolvedContent::Text(doc) = &badge_label.content {
        assert_eq!(doc.spans[0].text, "BARU");
    } else {
        panic!("Expected ResolvedContent::Text for BadgeLabel");
    }
}

#[test]
fn node_script_uses_local_time_and_culls_inactive_nodes() {
    let mut active = Node::new("ActiveBox", Content::Shape(ShapeGeometry::Rect))
        .with_frame(Frame::rect(0.0, 0.0, 100.0, 100.0))
        .with_timing(1.0, Some(3.0));
    active.script = Some(
        r##"
        node.x = Math.round(localTime * 100);
        node.opacity = clamp(localTime / 2.0, 0, 1);
        "##
        .to_string(),
    );

    let mut future = Node::new("FutureBox", Content::Shape(ShapeGeometry::Rect))
        .with_frame(Frame::rect(0.0, 0.0, 100.0, 100.0))
        .with_timing(5.0, Some(2.0));
    future.script = Some("throw new Error('Seharusnya di-cull dan tidak jalan!');".to_string());

    let mut scene = Scene::new("CullingTest", 1280, 720, 30);
    scene.root = scene.root.with_child(active).with_child(future);

    let rt = BoaScriptRuntime::new();
    let plan = evaluate_scene(&scene, 2.0, &EvalContext::new().with_script_runtime(&rt));

    let item = plan
        .items
        .iter()
        .find(|i| i.name == "ActiveBox")
        .expect("ActiveBox missing");
    // time = 2.0, start = 1.0 => localTime = 1.0 => x = 100, opacity = 0.5
    assert!((item.world_pos.x - 100.0).abs() < 0.01);
    assert!((item.opacity - 0.5).abs() < 0.01);
    assert!(!plan.items.iter().any(|i| i.name == "FutureBox"));
}

#[test]
fn text_inline_dollar_brace_evaluates_fastpath_js_and_escape() {
    let mut txt = Node::new(
        "Promo",
        Content::Text(TextDoc::plain(
            "Halo ${inputs.nama}, Diskon ${Math.round(inputs.diskon * 100)}% di ${t.toFixed(1)}s \\${literal}",
        )),
    );
    txt.frame = Frame::sized(600.0, 80.0);

    let mut scene = Scene::new("TextExprTest", 1280, 720, 30);
    scene.root = scene.root.with_child(txt);

    let inputs = HashMap::from([
        ("nama".to_string(), json!("Ismail")),
        ("diskon".to_string(), json!(0.25)),
    ]);
    let rt = BoaScriptRuntime::new();
    let ctx = EvalContext::new()
        .with_inputs(inputs)
        .with_script_runtime(&rt);
    let plan = evaluate_scene(&scene, 1.5, &ctx);

    let item = plan
        .items
        .iter()
        .find(|i| i.name == "Promo")
        .expect("Promo missing");
    if let ResolvedContent::Text(doc) = &item.content {
        assert_eq!(
            doc.spans[0].text,
            "Halo Ismail, Diskon 25% di 1.5s ${literal}"
        );
    } else {
        panic!("Expected ResolvedContent::Text");
    }
}

#[test]
fn scene_resize_and_assets_api_work_with_on_frame_hook() {
    let mut scene = Scene::new("HookTest", 640, 360, 30);
    scene.root.script = Some(
        r##"
        function onSetup(scene) {
            scene.width = 1280;
            scene.height = 720;
        }
        function onFrame(scene, t) {
            const box = scene.querySelector("#BG");
            if (box) box.x = Math.round(t * 100);
            const hasVideo = scene.assets.some((a) => a.name === "intro.mp4");
            return { found_asset: hasVideo };
        }
        "##
        .to_string(),
    );
    let mut bg = Node::new("BG", Content::Shape(ShapeGeometry::Rect));
    bg.frame = Frame::sized(100.0, 100.0);
    scene.root = scene.root.with_child(bg);

    let assets = vec![ScriptAssetInfo {
        id: "asset-1".to_string(),
        name: "intro.mp4".to_string(),
        kind: "video".to_string(),
        rel_path: "assets/intro.mp4".to_string(),
        width: Some(1920),
        height: Some(1080),
        duration_seconds: Some(5.0),
        tags: vec!["hero".to_string()],
    }];

    let rt = BoaScriptRuntime::new();
    let ctx = EvalContext::new()
        .with_assets(&assets)
        .with_script_runtime(&rt);
    let plan = evaluate_scene(&scene, 2.0, &ctx);
    assert_eq!(plan.width, 1280);
    assert_eq!(plan.height, 720);
    let bg_item = plan.items.iter().find(|i| i.name == "BG").unwrap();
    assert!((bg_item.world_pos.x - 200.0).abs() < 0.01);
}

#[test]
fn sandbox_stops_infinite_loop() {
    let rt = BoaScriptRuntime::with_limits(ScriptLimits {
        max_loop_iters: 1_000,
        max_recursion: 32,
        max_stack_size: 4096,
    });
    let mut scene = Scene::new("LoopTest", 64, 64, 30);
    let res = rona_core::ScriptRuntime::run_eval(
        &rt,
        "while (true) {}",
        &mut scene,
        &rona_core::ScriptEvalContext::default(),
    );
    assert!(res.is_err(), "Expected loop limit error");
}

#[test]
fn script_catalog_includes_base_and_third_party_effects() {
    let mut effects = rona_base::default_catalog();
    effects.register_effect(rona_base::EffectDescriptor {
        id: "vendor:crt_glitch".to_string(),
        label: "CRT Glitch".to_string(),
        category: "Retro".to_string(),
        domain: rona_base::EffectDomain::Visual,
        params: vec![rona_base::ParamSchema::float("scanlines", "Scanlines", 0.5, 0.0, 1.0, 0.05)],
        requires: Vec::new(),
        shader: None,
        wgsl: None,
        passes: Vec::new(),
        dsp_chain: None,
    });

    let catalog = crate::build_script_catalog(&effects);
    assert!(catalog.effects.iter().any(|e| e.id == "base:blur"));
    let vendor = catalog
        .effects
        .iter()
        .find(|e| e.id == "vendor:crt_glitch")
        .expect("Third-party vendor effect missing from ScriptCatalog");
    assert_eq!(vendor.params.len(), 1);
    assert_eq!(vendor.params[0].key, "scanlines");
    assert!(catalog.scene_members.iter().any(|m| m.name == "querySelector"));
    assert!(catalog.node_members.iter().any(|m| m.name == "transform"));
    assert!(catalog.sub_members.contains_key("transform"));
}

#[test]
fn validate_script_syntax_reports_ok_and_error_location() {
    let ok = crate::validate_script_syntax("const el = scene.querySelector('#Title'); if (el) el.x = t * 50;");
    assert!(ok.ok, "Valid script should pass: {:?}", ok);

    let bad = crate::validate_script_syntax("const x = 1;
const y = (;");
    assert!(!bad.ok, "Invalid syntax must fail");
    assert!(bad.message.is_some());
    assert!(bad.line.is_some());
}


#[test]
fn console_log_serializes_scene_node_as_structured_dom_snapshot() {
    let mut title = Node::new("Title", Content::Text(TextDoc::plain("Nano Glaze")))
        .with_role("text");
    title.frame = Frame::sized(948.0, 139.0);

    let mut scene = Scene::new("ConsoleDomDemo", 1080, 1350, 30);
    scene.root = scene.root.with_child(title);
    let script = r##"console.log("node:", scene.querySelector("#Title"));"##;

    let rt = BoaScriptRuntime::new();
    let out = rona_core::ScriptRuntime::run_eval(&rt, script, &mut scene, &rona_core::ScriptEvalContext::default())
        .expect("run_eval failed");
    assert_eq!(out.logs.len(), 1);
    let line = &out.logs[0];
    assert!(line.starts_with("node: "), "unexpected line: {line}");
    let parsed: serde_json::Value =
        serde_json::from_str(&line["node: ".len()..]).expect("node json must parse");
    assert_eq!(parsed["__rona_node"], true);
    assert_eq!(parsed["name"], "Title");
    assert_eq!(parsed["type"], "text");
    assert_eq!(parsed["role"], "text");
    assert_eq!(parsed["text"], "Nano Glaze");
}
