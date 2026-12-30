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
    let mut active = Node::new("ActiveBox", Content::shape(ShapeGeometry::Rect))
        .with_frame(Frame::rect(0.0, 0.0, 100.0, 100.0))
        .with_timing(1.0, Some(3.0));
    active.script = Some(
        r##"
        node.x = Math.round(localTime * 100);
        node.opacity = clamp(localTime / 2.0, 0, 1);
        "##
        .to_string(),
    );

    let mut future = Node::new("FutureBox", Content::shape(ShapeGeometry::Rect))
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
    let mut bg = Node::new("BG", Content::shape(ShapeGeometry::Rect));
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
        mode: String::new(),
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
    assert!(parsed["frame"].is_object());
    assert!(parsed["transform"].is_object());
    assert!(parsed["style"].is_object());
    assert!(parsed["textStyle"].is_object());
    assert!(parsed["timing"].is_object());
    assert!(parsed["audio"].is_object());
}


#[test]
fn full_power_script_api_style_text_effects_media_path_audio_and_anim() {
    let mut title = Node::new("Title", Content::Text(TextDoc::plain("Hello"))).with_role("text");
    title.frame = Frame::sized(600.0, 120.0);

    let mut path_node = Node::new(
        "StrokePath",
        Content::shape(rona_core::ShapeGeometry::Path {
            d: Bindable::Static("M0 0 L100 100".into()),
            view_box: None,
            trim_start: 0.0,
            trim_end: 1.0,
            trim_offset: 0.0,
            fill_rule: Default::default(),
            network: None,
        }),
    );
    path_node.frame = Frame::sized(200.0, 200.0);

    let mut vid = Node::new(
        "Clip",
        Content::Video {
            asset_id: None,
            src: Bindable::Static("clip.mp4".into()),
            fit: Default::default(),
            in_point: 0.0,
            speed: 1.0,
            reversed: false,
            loop_media: false,
            freeze_frame: None,
        },
    );
    vid.frame = Frame::sized(1080.0, 1920.0);

    let mut scene = Scene::new("FullApiTest", 1080, 1920, 30);
    scene.root = scene.root.with_child(title).with_child(path_node).with_child(vid);

    let script = r##"
        const tNode = scene.querySelector("#Title");
        tNode.style.blendMode = "screen";
        tNode.style.clipContent = true;
        tNode.style.corners = [12, 12, 4, 4];
        tNode.style.stroke = "#FACC15";
        tNode.style.strokeWidth = 3;
        tNode.style.setGradient([[0, "#FFF1DB"], [1, "#FFC19B"]], [0.5, 0], [0.5, 1]);
        tNode.style.setShadow({ color: "#00000088", x: 0, y: 6, blur: 16 });

        tNode.textStyle.fontFamily = "Oswald";
        tNode.textStyle.fontSize = 96;
        tNode.textStyle.fontWeight = 700;
        tNode.textStyle.align = "left";
        tNode.textStyle.lineHeight = 1.08;
        tNode.textStyle.transform = "uppercase";
        tNode.textStyle.setBackground({ color: "#1A0D17CC", paddingX: 20, paddingY: 10, radius: 14, mode: "per_line" });

        const fx = tNode.addEffect("base:blur", { radius: 8 }, "SoftBlur");
        tNode.setEffectParam("SoftBlur", "radius", 12);

        tNode.anim.setKeyframe("style.opacity", 0.0, 0.0, "linear");
        tNode.anim.setKeyframe("style.opacity", 0.5, 1.0, "linear");

        const pNode = scene.querySelector("#StrokePath");
        pNode.path.trimStart = 0.1;
        pNode.path.trimEnd = 0.85;
        pNode.path.trimOffset = 0.25;

        const vNode = scene.querySelector("#Clip");
        vNode.media.fit = "cover";
        vNode.media.speed = 1.5;
        vNode.media.inPoint = 2.0;
        vNode.media.loop = true;
        vNode.audio.pan = -0.5;
        vNode.audio.fadeIn = 0.4;
        vNode.audio.fadeOut = 0.6;

        scene.export("fxCount", tNode.getEffects().length);
        scene.export("trackCount", tNode.anim.tracks.length);
        scene.export("trimEnd", pNode.path.trimEnd);
        scene.export("speed", vNode.media.speed);
        scene.export("pan", vNode.audio.pan);
    "##;

    let rt = BoaScriptRuntime::new();
    let out = rona_core::ScriptRuntime::run_eval(&rt, script, &mut scene, &rona_core::ScriptEvalContext::default())
        .expect("full power script failed");

    assert_eq!(out.overrides.get("fxCount"), Some(&json!(1)));
    assert_eq!(out.overrides.get("trackCount"), Some(&json!(1)));
    assert!((out.overrides["trimEnd"].as_f64().unwrap() - 0.85).abs() < 1e-4);
    assert!((out.overrides["speed"].as_f64().unwrap() - 1.5).abs() < 1e-4);
    assert!((out.overrides["pan"].as_f64().unwrap() - (-0.5)).abs() < 1e-4);

    let title_after = &scene.root.children[0];
    assert_eq!(title_after.style.blend_mode, rona_core::BlendMode::Screen);
    assert!(title_after.style.clip_content);
    assert_eq!(title_after.style.corners.radius, [12.0, 12.0, 4.0, 4.0]);
    assert_eq!(title_after.style.shadows.len(), 1);
    assert_eq!(title_after.children.len(), 1);
    assert_eq!(title_after.anim.tracks.get("style.opacity").unwrap().keyframes.len(), 2);
}

#[test]
fn hybrid_js_object_style_set_object_assign_and_create_node() {
    let mut scene = Scene::new("HybridApiTest", 1080, 1920, 30);
    let script = r##"
        const badge = scene.createNode("text", {
            name: "PromoBadge",
            text: "FLASH SALE",
            frame: { x: 80, y: 120, width: 420, height: 96 },
            style: { opacity: 0.9, blendMode: "screen", corners: [20, 20, 20, 20], stroke: "#FFFFFF", strokeWidth: 3 },
            textStyle: { fontSize: 54, fontWeight: 800, align: "center" }
        });
        scene.root.append(badge);

        // Standard JS Object.assign on sub-proxy
        Object.assign(badge.style, { opacity: 0.75, clipContent: true });

        // Chainable nested node.set({...})
        badge.set({
            text: "DISKON 50%",
            textStyle: { italic: true, letterSpacing: 2.5 },
            audio: { volume: 0.6, pan: -0.25, fadeIn: 0.5 }
        });
    "##;
    let rt = BoaScriptRuntime::new();
    let out = rona_core::ScriptRuntime::run_eval(
        &rt,
        script,
        &mut scene,
        &rona_core::ScriptEvalContext::default(),
    )
    .expect("hybrid script ok");
    assert!(out.mutations_applied > 0);
    let badge = scene
        .root
        .children
        .iter()
        .find(|n| n.name == "PromoBadge")
        .expect("PromoBadge node should exist");
    assert!((badge.style.opacity - 0.75).abs() < 1e-4);
    assert!(badge.style.clip_content);
    assert_eq!(badge.style.blend_mode, rona_core::BlendMode::Screen);
    assert!((badge.audio.volume - 0.6).abs() < 1e-4);
    assert!((badge.audio.pan - (-0.25)).abs() < 1e-4);
    assert!((badge.audio.fade.in_sec - 0.5).abs() < 1e-4);
    if let Content::Text(t) = &badge.content {
        assert_eq!(t.plain_text(), "DISKON 50%");
        assert!((t.font_size - 54.0).abs() < 1e-4);
        assert_eq!(t.font_weight, 800);
        assert!(t.italic);
        assert!((t.letter_spacing - 2.5).abs() < 1e-4);
    } else {
        panic!("expected Content::Text node");
    }
}

#[test]
fn per_axis_script_control_mask_distinguishes_overwrite_vs_relative() {
    let mut title = Node::new("Title", Content::Text(TextDoc::plain("Hi"))).with_role("text");
    title.frame = Frame::sized(400.0, 100.0);
    let tid = title.id;
    let mut scene = Scene::new("MaskTest", 1080, 1920, 30);
    scene.root = scene.root.with_child(title);

    let script = r##"
        const n = scene.querySelector("#Title");
        n.x = 240;                 // overwrite POS_X (locked)
        n.y += 35;                 // relative POS_Y (base stays editable!)
        n.transform.rotation = 15; // overwrite ROTATION (locked)
        n.style.opacity = 0.8;     // overwrite STYLE
    "##;

    let rt = BoaScriptRuntime::new();
    let out = rona_core::ScriptRuntime::run_eval(
        &rt,
        script,
        &mut scene,
        &rona_core::ScriptEvalContext::default(),
    )
    .expect("mask test ok");

    let mask = out.controlled_nodes.get(&tid).expect("Title mask should be recorded");
    assert!(mask.is_locked(rona_core::ScriptControlMask::POS_X));
    assert!(!mask.is_locked(rona_core::ScriptControlMask::POS_Y));
    assert!(mask.is_driven(rona_core::ScriptControlMask::POS_Y));
    assert!(mask.is_locked(rona_core::ScriptControlMask::ROTATION));
    assert!(!mask.is_driven(rona_core::ScriptControlMask::WIDTH));
    assert!(!mask.is_driven(rona_core::ScriptControlMask::HEIGHT));
    assert!(mask.is_locked(rona_core::ScriptControlMask::STYLE));
}

mod hardening {
    use rona_core::{Scene, ScriptEvalContext, ScriptRuntime};
    use serde_json::json;

    use crate::BoaScriptRuntime;

    fn ctx_at(time: f64) -> ScriptEvalContext {
        ScriptEvalContext {
            time,
            local_time: time,
            duration: 5.0,
            scene_width: 100,
            scene_height: 100,
            fps: 30,
            ..Default::default()
        }
    }

    #[test]
    fn math_random_and_date_now_are_deterministic() {
        let rt = BoaScriptRuntime::new();
        let src = "scene.export('r', [Math.random(), Math.random()]); scene.export('d', Date.now());";
        let mut a = Scene::new("A", 100, 100, 30);
        let mut b = Scene::new("A", 100, 100, 30);
        let o1 = rt.run_eval(src, &mut a, &ctx_at(1.5)).unwrap();
        let o2 = rt.run_eval(src, &mut b, &ctx_at(1.5)).unwrap();
        assert_eq!(o1.overrides.get("r"), o2.overrides.get("r"));
        assert_eq!(o1.overrides.get("d"), Some(&json!(1500)));

        let r = o1.overrides.get("r").unwrap().as_array().unwrap();
        assert_ne!(r[0], r[1], "successive calls must differ");
        assert!(r.iter().all(|v| (0.0..1.0).contains(&v.as_f64().unwrap())));

        let o3 = rt.run_eval(src, &mut a, &ctx_at(2.0)).unwrap();
        assert_ne!(o1.overrides.get("r"), o3.overrides.get("r"));
    }

    #[test]
    fn failed_script_returns_scene_intact() {
        let rt = BoaScriptRuntime::new();
        let mut scene = Scene::new("Keep", 640, 360, 30);
        let res = rt.run_eval("throw new Error('boom')", &mut scene, &ctx_at(0.0));
        assert!(res.is_err());
        assert_eq!(scene.root.name, "Keep");
        assert_eq!(scene.width, 640);
    }

    #[test]
    fn infinite_loop_is_stopped_by_limits() {
        let rt = BoaScriptRuntime::new();
        let mut scene = Scene::new("Loop", 100, 100, 30);
        assert!(rt.run_eval("while (true) {}", &mut scene, &ctx_at(0.0)).is_err());
        // Sesi tetap sehat setelah kegagalan.
        assert!(rt
            .run_eval("scene.export('ok', 1)", &mut scene, &ctx_at(0.0))
            .is_ok());
    }

    #[test]
    fn unbounded_recursion_is_stopped_by_limits() {
        let rt = BoaScriptRuntime::new();
        let mut scene = Scene::new("Rec", 100, 100, 30);
        assert!(rt
            .run_eval("function f(){ return f(); } f();", &mut scene, &ctx_at(0.0))
            .is_err());
    }

    #[test]
    fn globals_and_intrinsics_do_not_leak_or_corrupt_across_evaluations() {
        let rt = BoaScriptRuntime::new();
        let mut s1 = Scene::new("S1", 100, 100, 30);
        let mut s2 = Scene::new("S2", 100, 100, 30);

        // 1. Menambah properti global secara paksa di eval pertama tidak boleh bocor ke eval kedua.
        let _ = rt.run_eval("globalThis.__leaked_secret = 'oops';", &mut s1, &ctx_at(1.0));
        let o2 = rt
            .run_eval(
                "scene.export('leaked', typeof globalThis.__leaked_secret); \
                 scene.export('cache_hidden', typeof globalThis.__evetry_fn_cache);",
                &mut s2,
                &ctx_at(1.0),
            )
            .unwrap();
        assert_eq!(o2.overrides.get("leaked"), Some(&json!("undefined")));
        assert_eq!(o2.overrides.get("cache_hidden"), Some(&json!("undefined")));

        // 2. Percobaan menimpa Math.sin ditolak oleh Object.freeze (strict mode melempar TypeError)
        //    dan Math.sin tetap murni untuk evaluasi berikutnya.
        assert!(rt
            .run_eval("Math.sin = function() { return 999; };", &mut s1, &ctx_at(0.0))
            .is_err());
        let o3 = rt
            .run_eval("scene.export('sin0', Math.sin(0)); scene.export('now_iso', now().iso);", &mut s2, &ctx_at(65.0))
            .unwrap();
        assert_eq!(o3.overrides.get("sin0"), Some(&json!(0)));
        assert_eq!(o3.overrides.get("now_iso"), Some(&json!("2026-01-01 00:01:05")));
    }

    #[test]
    fn dom_track_point_child_node_drives_script_at_current_time() {
        let rt = BoaScriptRuntime::new();
        let mut scene = Scene::new("TrackPointScript", 1920, 1080, 30);

        let mut video = rona_core::Node::new(
            "Clip",
            rona_core::Content::Video {
                src: rona_core::Bindable::Static(String::new()),
                asset_id: Some(uuid::Uuid::new_v4()),
                in_point: 0.0,
                speed: 1.0,
                reversed: false,
                loop_media: false,
                fit: rona_core::MediaFit::Cover,
                freeze_frame: None,
            },
        );
        video.timing.start = 1.0;
        video.timing.duration = Some(4.0);

        let mut tp = rona_core::Node::new("Eye", rona_core::Content::Empty).with_role("track_point");
        tp.frame.x = rona_core::Length::Px(100.0);
        tp.frame.y = rona_core::Length::Px(200.0);
        let mut tx = rona_core::Track::new();
        tx.keyframes.push(rona_core::TrackKeyframe::new(0.0, 200.0));
        tx.keyframes.push(rona_core::TrackKeyframe::new(2.0, 600.0));
        let mut ty = rona_core::Track::new();
        ty.keyframes.push(rona_core::TrackKeyframe::new(0.0, 300.0));
        ty.keyframes.push(rona_core::TrackKeyframe::new(2.0, 500.0));
        tp.anim.tracks.insert(rona_core::anim::prop::FRAME_X.to_string(), tx);
        tp.anim.tracks.insert(rona_core::anim::prop::FRAME_Y.to_string(), ty);
        let tp_id = tp.id;
        video.children.push(tp);

        let callout = rona_core::Node::new(
            "Balloon",
            rona_core::Content::shape(rona_core::ShapeGeometry::Rect),
        );
        let callout_id = callout.id;

        scene.root.children.push(video);
        scene.root.children.push(callout);

        let script = r##"
            const eye = scene.querySelector("#Eye");
            const same = scene.querySelector("video > .track_point");
            const balloon = scene.querySelector("#Balloon");
            scene.export("same_id", eye.id === same.id);
            balloon.x = eye.x + 50;
            balloon.y = eye.y - 30;
        "##;

        // Global time = 2.0 -> video starts at 1.0 -> Track Point local_t = 1.0 (midpoint of 0..2)
        // Expected eye.x = 400.0, eye.y = 400.0 -> balloon = (450.0, 370.0)
        let out = rt.run_eval(script, &mut scene, &ctx_at(2.0)).unwrap();
        assert_eq!(out.overrides.get("same_id"), Some(&json!(true)));
        assert_eq!(scene.find_node(tp_id).unwrap().role.as_deref(), Some("track_point"));
        let b = scene.find_node(callout_id).unwrap();
        assert!((b.frame.x.resolve(1920.0).unwrap() - 450.0).abs() < 1e-3);
        assert!((b.frame.y.resolve(1080.0).unwrap() - 370.0).abs() < 1e-3);
    }

    #[test]
    fn test_morph_proxy_and_evaluate_at() {
        let rt = BoaScriptRuntime::new();
        let mut scene = Scene::new("MorphTest", 1000, 1000, 30);
        let script = r##"
            const n = scene.createNode("path", {
                name: "Blob",
                x: 100, y: 100, width: 400, height: 400,
                d: "M 0 0 L 400 0 L 400 400 L 0 400 Z",
                fillRule: "evenodd"
            });
            scene.root.append(n);
            n.morph.enabled = true;
            n.morph.algorithm = "elastic";
            n.morph.waveDirection = "radial_out";
            n.morph.stagger = 0.35;
            n.morph.overshoot = 0.2;
            n.morph.phaseOffset = 0.15;
            n.morph.reverseWinding = true;
            n.morph.subpathPolicy = "split_largest";
            const count = n.morph.addTarget("M 200 0 L 400 200 L 200 400 L 0 200 Z", { label: "Diamond" });
            n.morph.progress = 0.5;
            const midD = n.morph.evaluateAt(0.5);
            scene.export("count", count);
            scene.export("algo", n.morph.algorithm);
            scene.export("mid_has_m", typeof midD === "string" && midD.includes("M "));
            scene.export("fill_rule", n.shape.fillRule);
        "##;
        let out = rt.run_eval(script, &mut scene, &ctx_at(0.0)).unwrap();
        assert_eq!(out.overrides.get("count"), Some(&json!(1)));
        assert_eq!(out.overrides.get("algo"), Some(&json!("elastic")));
        assert_eq!(out.overrides.get("mid_has_m"), Some(&json!(true)));
        assert_eq!(out.overrides.get("fill_rule"), Some(&json!("evenodd")));
        let blob = scene.root.children.iter().find(|c| c.name == "Blob").unwrap();
        let m = blob.content.shape_morph().expect("morph attached");
        assert!(m.enabled);
        assert_eq!(m.targets.len(), 1);
        assert!((m.progress - 0.5).abs() < 1e-4);
    }

    #[test]
    fn test_shape_layout_frame_transform_and_style_extensions() {
        let rt = BoaScriptRuntime::new();
        let mut scene = Scene::new("StyleLayoutTest", 1920, 1080, 30);
        let script = r##"
            const box = scene.createNode("group", { name: "Card", width: 800, height: 400 });
            box.layout.enabled = true;
            box.layout.mode = "grid";
            box.layout.columns = 3;
            box.layout.gap = 16;
            box.layout.padding = { top: 10, right: 20, bottom: 10, left: 20 };
            box.layout.align = "center";
            box.layout.justify = "space_between";

            const star = scene.createNode("star", { name: "Badge", width: 200, height: 200 });
            star.shape.sides = 7;
            star.shape.innerRadius = 0.4;
            star.shape.cornerRounding = 0.25;
            star.frame.position = "flow";
            star.frame.flex = { grow: 1, shrink: 0, alignSelf: "stretch" };
            star.transform.anchorX = 0.25;
            star.transform.anchorY = 0.75;
            star.style.stroke = "#FF3366";
            star.style.strokeWidth = 6;
            star.style.strokeAlign = "outside";
            star.style.strokeCap = "round";
            star.style.strokeJoin = "bevel";
            star.style.strokeDash = [12, 6];
            star.style.strokeDashOffset = 4;
            star.style.setConicGradient([[0, "#FF0000"], [0.5, "#00FF00"], [1, "#0000FF"]], [0.5, 0.5], 45);
            star.style.crop = { left: 0.1, top: 0.05, right: 0.1, bottom: 0.05 };
            star.style.setWarp("arc", 0.5);
            star.style.warpIntensity = 0.6;

            const maskShape = scene.createNode("ellipse", { name: "MaskCircle", width: 200, height: 200 });
            box.append(star, maskShape);
            scene.root.append(box);
            const mCount = star.style.addMask(maskShape, { kind: "inverted_alpha", feather: 4 });

            const line = scene.createNode("line", { name: "Divider", from: [0, 0], to: [300, 120] });
            scene.root.append(line);

            scene.export("mask_count", mCount);
            scene.export("cols", box.layout.columns);
            scene.export("sides", star.shape.sides);
            scene.export("anchor_x", star.transform.anchorX);
            scene.export("line_to", line.shape.to);
            scene.export("stroke_cap", star.style.strokeCap);
            scene.export("warp_i", star.style.warpIntensity);
        "##;
        let out = rt.run_eval(script, &mut scene, &ctx_at(0.0)).unwrap();
        assert_eq!(out.overrides.get("mask_count"), Some(&json!(1)));
        assert_eq!(out.overrides.get("cols"), Some(&json!(3)));
        assert_eq!(out.overrides.get("sides"), Some(&json!(7)));
        assert_eq!(out.overrides.get("anchor_x"), Some(&json!(0.25)));
        assert_eq!(out.overrides.get("line_to"), Some(&json!([300, 120])));
        assert_eq!(out.overrides.get("stroke_cap"), Some(&json!("round")));
        assert!((out.overrides.get("warp_i").unwrap().as_f64().unwrap() - 0.6).abs() < 1e-4);
    }

    #[test]
    fn test_vector_network_text_path_anim_loop_shader_and_ease() {
        let rt = BoaScriptRuntime::new();
        let mut scene = Scene::new("PowerUserTest", 1920, 1080, 30);
        let script = r##"
            const p = scene.createNode("path", { name: "PenPath", d: "M 0 0 C 50 100 150 100 200 0" });
            p.path.widthProfile = [{ seg_index: 0, t: 0.5, left_width: 12, right_width: 12 }];
            const vn = p.path.vectorNetwork;

            const txt = scene.createNode("text", { name: "CurvedText", text: "RONA SCRIPT" });
            txt.textStyle.setPath({ d: "M 0 200 Q 300 0 600 200", startOffset: 0.1, align: "center", side: "inside", effect: "skew" });
            txt.anim.setKeyframe("style.opacity", 0.0, 0.0, "cubic_bezier(0.16, 1, 0.3, 1)");
            txt.anim.setKeyframe("style.opacity", 2.0, 1.0, "ease_out_cubic");
            txt.anim.loop = { mode: "ping_pong", count: 3, fitToDuration: true };
            const midOpacity = txt.anim.eval("style.opacity", 1.0);

            const fx = scene.createNode("effect", { name: "CustomFX", effectId: "vendor:wave", wgsl: "@fragment fn fs_main() -> @location(0) vec4<f32> { return vec4<f32>(1.0); }" });
            const tr = scene.createNode("transition", { name: "WipeTr", transitionId: "base:wipe", easing: "cubic_bezier(0.25, 0.1, 0.25, 1)" });
            tr.setShader("@fragment fn tr_main() -> @location(0) vec4<f32> { return vec4<f32>(0.5); }");

            const comp = scene.createNode("composition", { name: "SubComp", elementId: "intro_card", speed: 1.5 });
            comp.script = "node.opacity = ease.outBounce(progress);";

            scene.root.append(p, txt, fx, tr, comp);

            scene.export("vn_verts", vn ? vn.vertices.length : 0);
            scene.export("wp_len", p.path.widthProfile.length);
            scene.export("txt_path_d", txt.textStyle.path.d);
            scene.export("mid_op_ok", midOpacity > 0.5 && midOpacity <= 1.0);
            scene.export("loop_mode", txt.anim.loop.mode);
            scene.export("tr_id", tr.transition.id);
            scene.export("comp_script", comp.script);
            scene.export("ease_cb", ease.cubicBezier(0.5, 0.16, 1, 0.3, 1));
            scene.export("ease_bounce", ease.outBounce(0.75));
            scene.export("ease_spring", ease.spring(0.5));
        "##;
        let out = rt.run_eval(script, &mut scene, &ctx_at(1.0)).unwrap();
        assert!(out.overrides.get("vn_verts").unwrap().as_u64().unwrap() >= 2);
        assert_eq!(out.overrides.get("wp_len"), Some(&json!(1)));
        assert_eq!(out.overrides.get("txt_path_d"), Some(&json!("M 0 200 Q 300 0 600 200")));
        assert_eq!(out.overrides.get("mid_op_ok"), Some(&json!(true)));
        assert_eq!(out.overrides.get("loop_mode"), Some(&json!("ping_pong")));
        assert_eq!(out.overrides.get("tr_id"), Some(&json!("base:wipe")));
        assert_eq!(out.overrides.get("comp_script"), Some(&json!("node.opacity = ease.outBounce(progress);")));
        assert!(out.overrides.get("ease_cb").unwrap().as_f64().unwrap() > 0.5);
        assert!(out.overrides.get("ease_bounce").unwrap().as_f64().unwrap() > 0.5);
        assert!(out.overrides.get("ease_spring").unwrap().as_f64().unwrap() > 0.0);
    }

    #[test]
    fn test_scene_tracks_pages_and_catalog_completeness() {
        let rt = BoaScriptRuntime::new();
        let mut scene = Scene::new("SceneExtTest", 1080, 1920, 30);
        let mut tp = rona_core::Node::empty("FaceTrack").with_role("track_point");
        let mut tx = rona_core::Track::new();
        tx.keyframes.push(rona_core::TrackKeyframe::new(0.0, 100.0_f32));
        tx.keyframes.push(rona_core::TrackKeyframe::new(2.0, 300.0_f32));
        let mut ty = rona_core::Track::new();
        ty.keyframes.push(rona_core::TrackKeyframe::new(0.0, 200.0_f32));
        ty.keyframes.push(rona_core::TrackKeyframe::new(2.0, 400.0_f32));
        let mut trot = rona_core::Track::new();
        trot.keyframes.push(rona_core::TrackKeyframe::new(0.0, 0.0_f32));
        trot.keyframes.push(rona_core::TrackKeyframe::new(2.0, 90.0_f32));
        tp.anim.tracks.insert(rona_core::anim::prop::FRAME_X.to_string(), tx);
        tp.anim.tracks.insert(rona_core::anim::prop::FRAME_Y.to_string(), ty);
        tp.anim.tracks.insert(rona_core::anim::prop::TRANSFORM_ROTATION.to_string(), trot);
        scene.root.children.push(tp);

        let script = r##"
            const s = scene.sampleTrack("FaceTrack", 1.0);
            scene.export("track_count", scene.tracks.length);
            scene.export("sx", s.x);
            scene.export("sy", s.y);
            scene.export("srot", s.rotation);
            scene.export("pages_len", scene.pages.length);
            scene.export("fonts_len", scene.fonts.length);
        "##;
        let out = rt.run_eval(script, &mut scene, &ctx_at(1.0)).unwrap();
        assert_eq!(out.overrides.get("track_count"), Some(&json!(1)));
        assert!((out.overrides.get("sx").unwrap().as_f64().unwrap() - 200.0).abs() < 1e-3);
        assert!((out.overrides.get("sy").unwrap().as_f64().unwrap() - 300.0).abs() < 1e-3);
        assert!((out.overrides.get("srot").unwrap().as_f64().unwrap() - 45.0).abs() < 1e-3);

        let catalog = crate::build_script_catalog(&rona_base::PackageCatalog::new());
        assert!(catalog.node_types.contains(&"path".to_string()));
        assert!(catalog.node_types.contains(&"transition".to_string()));
        assert!(catalog.node_types.contains(&"composition".to_string()));
        assert!(catalog.sub_members.contains_key("morph"));
        assert!(catalog.sub_members.contains_key("shape"));
        assert!(catalog.sub_members.contains_key("layout"));
        assert!(catalog.sub_members.contains_key("transition"));
    }

}
