use std::collections::HashMap;

use rona_core::{
    evaluate_scene, Bindable, Content, EvalContext, Frame, Node, Paint, Scene, ScriptAssetInfo,
    ShapeGeometry, TextDoc,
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
fn eval_script_captures_exports_and_logs() {
    let src = r##"
        console.log("hello", 42);
        rona.export("greeting", "Halo Rona v1");
        var computed = clamp(120, 0, 100);
    "##;
    let out = eval_script(src, &HashMap::new()).expect("eval_script failed");
    assert_eq!(out.overrides.get("greeting"), Some(&json!("Halo Rona v1")));
    assert_eq!(out.overrides.get("computed"), Some(&json!(100)));
    assert_eq!(out.logs, vec!["hello 42".to_string()]);
}

#[test]
fn runtime_injects_into_evaluate_scene_and_mutates_nodes_statelessly() {
    let mut headline_span = rona_core::TextSpan::plain("DEFAULT");
    headline_span.text = Bindable::input("headline", "DEFAULT".to_string());
    let mut title = Node::new("Title", Content::Text(TextDoc::from_spans(vec![headline_span])));
    title.frame = Frame::sized(400.0, 60.0);
    title.style.fills.push(Bindable::Static(Paint::solid("#FFFFFF")));

    let mut scene = Scene::new("ScriptDemo", 1080, 1920, 30);
    scene.root.script = Some(
        r##"
        function render() {
            var n = rona.node("Title");
            n.set({ x: 120, y: 240, opacity: 0.75 });
            rona.node.add("rect", { name: "Badge", width: 80, height: 32, fill: "#FF3B30" });
            rona.node.add("effect", { name: "SoftBlur", effect_id: "base:blur", params: { radius: 8 } });
            return { headline: "RONA SCRIPT V1" };
        }
        "##
        .to_string(),
    );
    scene.root = scene.root.with_child(title);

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
    if let rona_core::ResolvedContent::Text(doc) = &title_item.content {
        assert_eq!(doc.spans[0].text, "RONA SCRIPT V1");
    } else {
        panic!("Expected ResolvedContent::Text");
    }

    assert!(plan.items.iter().any(|i| i.name == "Badge"));
    assert!(plan.items.iter().any(|i| {
        i.name == "SoftBlur"
            && matches!(&i.content, rona_core::ResolvedContent::Effect(fx) if fx.id == "base:blur")
    }));
}

#[test]
fn rona_scene_input_and_asset_apis_work() {
    let mut scene = Scene::new("ApiTest", 640, 360, 30);
    scene.root.script = Some(
        r##"
        function render() {
            rona.scene.set({ width: 1280, height: 720, fps: 60 });
            rona.input.add("accent", { default: "#00FFAA", label: "Accent" });
            var clip = rona.asset("intro.mp4");
            return {
                found_asset: clip ? clip.name : "none",
                accent_val: rona.input("accent").value
            };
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
    let plan = evaluate_scene(&scene, 0.0, &ctx);
    assert_eq!(plan.width, 1280);
    assert_eq!(plan.height, 720);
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
