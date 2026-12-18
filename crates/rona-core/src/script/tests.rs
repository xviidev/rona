    use super::*;
    use serde_json::json;

    #[test]
    fn test_var_fn_if_and_string_concat() {
        let mut inputs = HashMap::new();
        inputs.insert("harga".into(), json!(40000));
        inputs.insert("qty".into(), json!(3));

        let src = r#"
            fn hitung_total(h, q) {
                var sub = h * q
                if (sub >= 100000) {
                    return sub * 0.9
                }
                return sub
            }
            var total = hitung_total(harga, qty)
            var label = "Total: Rp " + format_num(total)
            var ringkas = "Item: " + qty
        "#;

        let out = eval_script(src, &inputs).expect("script must succeed");
        assert_eq!(out.vars.get("total"), Some(&json!(108000)));
        assert_eq!(out.vars.get("label"), Some(&json!("Total: Rp 108.000")));
        assert_eq!(out.vars.get("ringkas"), Some(&json!("Item: 3")));
    }

    #[test]
    fn test_strict_operators_and_dynamic_var() {
        let inputs = HashMap::new();
        // Dynamic reassignment null -> string is allowed
        let out = eval_script(
            r#"
            var badge = null
            if true { badge = "Baru" }
            var eq_check = ("10" == 10)
            "#,
            &inputs,
        )
        .unwrap();
        assert_eq!(out.vars.get("badge"), Some(&json!("Baru")));
        assert_eq!(out.vars.get("eq_check"), Some(&json!(false)));

        // Strict arithmetic rejects string - number
        let err = eval_expr(r#""10" - 2"#, &inputs).unwrap_err();
        assert!(err.message.contains("number"));
    }

    #[test]
    fn test_for_in_list_map_and_range() {
        let inputs = HashMap::new();
        let src = r#"
            var nums = [10, 20, 30]
            var sum = 0
            for (var n in nums) {
                sum += n
            }

            var total_range = 0
            for (var i in 1..=4) {
                total_range += i
            }

            var meta = { a: 2, b: 5 }
            var map_sum = 0
            for (var k in meta) {
                map_sum += meta[k]
            }
        "#;
        let out = eval_script(src, &inputs).unwrap();
        assert_eq!(out.vars.get("sum"), Some(&json!(60)));
        assert_eq!(out.vars.get("total_range"), Some(&json!(10)));
        assert_eq!(out.vars.get("map_sum"), Some(&json!(7)));
    }

    #[test]
    fn test_rona_host_api_and_push_snapshot() {
        struct MockHost;
        impl ScriptHost for MockHost {
            fn assets(&self, kind: Option<&str>) -> Vec<ScriptAssetInfo> {
                let all = vec![
                    ScriptAssetInfo {
                        id: "img-1".into(),
                        name: "Cover".into(),
                        kind: "image".into(),
                        width: Some(1920),
                        height: Some(1080),
                        duration: None,
                    },
                    ScriptAssetInfo {
                        id: "vid-1".into(),
                        name: "Intro".into(),
                        kind: "video".into(),
                        width: Some(1920),
                        height: Some(1080),
                        duration: Some(5.0),
                    },
                ];
                match kind {
                    Some(k) => all.into_iter().filter(|m| m.kind == k).collect(),
                    None => all,
                }
            }

            fn doc(&self) -> ScriptDocInfo {
                ScriptDocInfo {
                    width: 1080.0,
                    height: 1920.0,
                    duration: 10.0,
                    fps: 30.0,
                    title: "Promo".into(),
                    background: "#18181c".into(),
                }
            }
        }

        let inputs = HashMap::new();
        let src = r#"
            var semua = rona.asset.list()
            var gambar = rona.asset.list("image")
            var doc_w = rona.doc.width
            var hasil = []
            for (var m in gambar) {
                push(hasil, m.name)
            }
            var jumlah_semua = len(semua)
            var nama_pertama = hasil[0]
        "#;
        let out = eval_script_with_host(src, &inputs, &MockHost, ScriptLimits::default()).unwrap();
        assert_eq!(out.vars.get("jumlah_semua"), Some(&json!(2)));
        assert_eq!(out.vars.get("doc_w"), Some(&json!(1080)));
        assert_eq!(out.vars.get("nama_pertama"), Some(&json!("Cover")));
    }

    #[test]
    fn test_sandbox_loop_limit() {
        let inputs = HashMap::new();
        let err = eval_script_with_host(
            "var x = 0\nwhile (true) { x += 1 }",
            &inputs,
            &EmptyScriptHost,
            ScriptLimits {
                max_steps: 500,
                max_loop_iters: 50,
                max_depth: 16,
            },
        )
        .unwrap_err();
        assert!(err.message.contains("limit"));
    }

    #[test]
    fn test_color_and_easing_helpers() {
        let inputs = HashMap::new();
        let c = eval_expr("rgba(255, 0, 128, 1.0)", &inputs).unwrap();
        assert_eq!(c, ScriptValue::String("#FF0080".into()));
        let e = eval_expr("ease_out(0.5)", &inputs).unwrap();
        assert_eq!(e, ScriptValue::Number(0.875));
    }

    #[test]
    fn test_evaluate_rona_with_mini_dsl_script_and_expressions() {
        let mut root = Rona::new(crate::RonaKind::Project, "Promo", RonaBody::Empty)
            .with_timing(crate::RonaTiming {
                start: 0.0,
                duration: Some(10.0),
                ..Default::default()
            })
            .with_script(
                r#"
                fn harga_akhir(h, q) {
                    var sub = h * q
                    if (sub >= 100000) { return sub * 0.9 }
                    return sub
                }
                fn render() {
                    var total = harga_akhir(harga, qty)
                    var label_total = "Rp " + format_num(total)
                    var media_img = rona.asset.list("image")
                    var jumlah_img = len(media_img)
                    var banner_w = rona.node("Banner").body.width
                    var judul_fill = rona.node("Judul").body.fill.value
                }
                "#,
            );

        let img_node = crate::helpers::new_image_layer("Banner", uuid::Uuid::new_v4(), 800.0, 600.0);
        let mut text_node = crate::helpers::new_text_layer(
            "Judul",
            "{{label_total}} ({{jumlah_img}} foto {{banner_w}}px {{judul_fill}}, {{qty * 2}} poin)",
            32.0,
            "#FFFFFF",
            600,
        );
        text_node
            .bindings
            .insert("x".into(), "100 + progress * 200".into());
        text_node
            .bindings
            .insert("visible".into(), "qty > 0 && t >= 0".into());

        root.children.push(img_node);
        root.children.push(text_node);

        let mut inputs = HashMap::new();
        inputs.insert("harga".into(), json!(40000));
        inputs.insert("qty".into(), json!(3));

        let plan = crate::evaluate_rona(&root, 5.0, &inputs);
        let text_item = plan
            .items
            .iter()
            .find(|it| matches!(it.body, crate::ResolvedNodeBody::Text(_)))
            .expect("text item should be visible");

        assert!(
            (text_item.transform.x - 200.0).abs() < 1e-3,
            "expected x=200.0, got {}",
            text_item.transform.x
        );
        if let crate::ResolvedNodeBody::Text(doc) = &text_item.body {
            let full: String = doc.spans.iter().map(|s| s.text.as_str()).collect();
            assert_eq!(full, "Rp 108.000 (1 foto 800px #FFFFFF, 6 poin)");
        }
    }

    #[test]
    fn test_format_num_variants() {
        let inputs = HashMap::new();
        assert_eq!(eval_expr("format_num(10000)", &inputs).unwrap(), ScriptValue::String("10.000".into()));
        assert_eq!(eval_expr("format_num(10000, 1)", &inputs).unwrap(), ScriptValue::String("10.000,0".into()));
        assert_eq!(eval_expr("format_num(10000, 2)", &inputs).unwrap(), ScriptValue::String("10.000,00".into()));
        assert_eq!(eval_expr(r#"format_num(10000, 2, ",")"#, &inputs).unwrap(), ScriptValue::String("10,000.00".into()));
        assert_eq!(eval_expr(r#"format_num(10000, 2, ",", ",")"#, &inputs).unwrap(), ScriptValue::String("10,000,00".into()));
        assert_eq!(eval_expr(r#"format_num(10000.996, 2, ".", ",")"#, &inputs).unwrap(), ScriptValue::String("10.001,00".into()));
        assert_eq!(eval_expr(r#"format_num(10000, ",", ".", 1)"#, &inputs).unwrap(), ScriptValue::String("10,000.0".into()));
    }

    #[test]
    fn test_datetime_helpers() {
        let inputs = HashMap::new();
        // Default English
        assert_eq!(
            eval_expr(r#"format_date("2026-12-04")"#, &inputs).unwrap(),
            ScriptValue::String("04 December 2026".into())
        );
        assert_eq!(
            eval_expr(r#"format_date("2026-12-04 09:05", "DDDD, DD MMM YYYY HH:mm")"#, &inputs).unwrap(),
            ScriptValue::String("Friday, 04 Dec 2026 09:05".into())
        );
        // Custom manual names map
        let out = eval_script(
            r#"
            var id = {
                months: ["Januari", "Februari", "Maret", "April", "Mei", "Juni", "Juli", "Agustus", "September", "Oktober", "November", "Desember"],
                days: ["Senin", "Selasa", "Rabu", "Kamis", "Jumat", "Sabtu", "Minggu"],
                short: {
                    months: ["Jan", "Feb", "Mar", "Apr", "Mei", "Jun", "Jul", "Agu", "Sep", "Okt", "Nov", "Des"],
                    days: ["Sen", "Sel", "Rab", "Kam", "Jum", "Sab", "Min"]
                }
            }
            var tgl = format_date("2026-08-04", "DDDD, DD MMMM YYYY (DDD MMM)", id)
            "#,
            &inputs,
        )
        .unwrap();
        assert_eq!(
            out.vars.get("tgl"),
            Some(&json!("Selasa, 04 Agustus 2026 (Sel Agu)"))
        );
        assert_eq!(
            eval_expr("format_time(125)", &inputs).unwrap(),
            ScriptValue::String("02:05".into())
        );
        assert_eq!(
            eval_expr("format_time(3665)", &inputs).unwrap(),
            ScriptValue::String("01:01:05".into())
        );
        let now_year = eval_expr("now().year", &inputs).unwrap();
        assert!(now_year.as_f64().unwrap() >= 2024.0);
    }

    #[test]
    fn test_rona_set_relative_layout_nodes_print_and_easings() {
        let mut root = Rona::new(crate::RonaKind::Project, "LayoutDemo", RonaBody::Empty)
            .with_script(
                r#"
                fn render() {
                var title_val = rona.input("title").value
                print("Title:", title_val)
                var semua = rona.node.list()
                var a = rona.node("node_a")
                rona.node("node_b").set({
                    placement: {
                        y: 50 + a.body.height,
                        x: 10 + ease(0.5, "ease_out_back") * 100
                    },
                    body: {
                        spans: [{ text: { type: "static", value: title_val + " (" + len(semua) + " node)" } }]
                    }
                })
                var b_after = rona.node("node_b")
                var b_y = b_after.placement.y
                var c_bez = bezier(0.5, 0.25, 0.1, 0.25, 1.0)
                var c_spr = spring(0.5, 180, 12, 1)
                var c_stp = steps(0.6, 4, false)
                }
                "#,
            );

        let mut node_a = crate::helpers::new_rect_layer("node_a", 200.0, 10.0, "#333333", 0.0);
        node_a.placement.x = 0.0;
        node_a.placement.y = 0.0;
        let node_b = crate::helpers::new_text_layer("node_b", "Placeholder", 24.0, "#FFFFFF", 600);
        root.children.push(node_a);
        root.children.push(node_b);

        let mut inputs = HashMap::new();
        inputs.insert("title".into(), json!("Halo Rona"));

        // Verify print() logs and chained rona.node.list() sees updated y
        let host = DocumentScriptHost::from_rona(&root, 1.0, &inputs, &[]);
        let out = eval_script_entry_with_host(
            root.script.as_deref().unwrap(),
            "render",
            &inputs,
            &host,
            ScriptLimits::default(),
        )
        .unwrap();
        assert_eq!(out.logs, vec!["Title: Halo Rona"]);
        assert_eq!(out.vars.get("b_y"), Some(&json!(60)));
        assert!(out.vars.get("c_bez").unwrap().as_f64().unwrap() > 0.5);
        assert!(out.vars.get("c_spr").unwrap().as_f64().unwrap() > 0.0);
        assert_eq!(out.vars.get("c_stp"), Some(&json!(0.5)));

        // Verify evaluate_rona applies rona.node() to actual rendered node_b
        let plan = crate::evaluate_rona(&root, 0.0, &inputs);
        let b_item = plan
            .items
            .iter()
            .find(|it| matches!(it.body, crate::ResolvedNodeBody::Text(_)))
            .expect("node_b should be rendered");
        assert!((b_item.transform.y - 60.0).abs() < 1e-3, "got y={}", b_item.transform.y);
        if let crate::ResolvedNodeBody::Text(doc) = &b_item.body {
            let full: String = doc.spans.iter().map(|sp| sp.text.as_str()).collect();
            assert_eq!(full, "Halo Rona (3 node)");
        }
    }

    #[test]
    fn test_procedural_rona_add_remove_and_json_bridge() {
        let root = Rona::new(crate::RonaKind::Project, "Procedural", RonaBody::Empty);
        let doc_json = serde_json::to_string(&root).unwrap();
        let script = r##"
            fn render() {
            for (var i in 0..3) {
                rona.node.add("rect", {
                    name: "bar_" + i,
                    placement: { x: 40 + i * 80, y: 100 },
                    body: {
                        width: 50,
                        height: 60 + i * 30,
                        fill: { type: "static", value: { kind: "solid", value: "#3B82F6" } },
                        corner_radius: [8, 8, 8, 8]
                    }
                })
            }
            rona.node.add("text", {
                name: "cap",
                placement: { x: 40, y: 40 },
                body: { spans: [{ text: { type: "static", value: "Chart" } }], font_size: 28 }
            })
            print("Generated 4 nodes")
            }
        "##;
        let res_str = execute_rona_script_json(&doc_json, script, "{}", 0.0);
        let res: Value = serde_json::from_str(&res_str).unwrap();
        assert_eq!(res["ok"], json!(true));
        assert_eq!(res["logs"], json!(["Generated 4 nodes"]));
        let children = res["doc"]["children"].as_array().unwrap();
        assert_eq!(children.len(), 4);
        assert_eq!(children[0]["name"], json!("bar_0"));
        assert_eq!(children[3]["name"], json!("cap"));
    }

    #[test]
    fn test_zero_hardcode_serde_schema_patch_add_and_easing() {
        let mut root = Rona::new(crate::RonaKind::Project, "SchemaDriven", RonaBody::Empty)
            .with_script(
                r##"
                fn render() {
                // 1. EasingKind langsung via serde (termasuk CubicBezier map!)
                var e_bez = ease(0.5, { cubic_bezier: [0.25, 0.1, 0.25, 1.0] })
                var e_back = ease(0.5, "ease_out_back")

                // 2. Patch fitur penuh rona-core (drop_shadows + filters + blend_mode) tanpa hardcode
                rona.node("Box").set({
                    style: {
                        blend_mode: "screen",
                        filters: [{ kind: "blur", radius: 12.0 }],
                        drop_shadows: [{ color: "#00000080", offset_x: 4, offset_y: 8, blur: 16 }]
                    }
                })

                // 3. Buat node varian RonaBody::Ellipse langsung dari skema Rona via rona.node.add({...})
                rona.node.add({
                    name: "Oval",
                    placement: { x: 120, y: 80 },
                    body: { type: "ellipse", rx: 90, ry: 45, fill: { type: "static", value: { kind: "solid", value: "#22C55E" } } }
                })

                var box_after = rona.node("Box")
                var box_blend = box_after.style.blend_mode
                }
                "##,
            );
        root.children.push(crate::helpers::new_rect_layer("Box", 100.0, 100.0, "#FF0000", 0.0));

        let plan = crate::evaluate_rona(&root, 0.0, &HashMap::new());
        assert_eq!(plan.items.len(), 3, "Root + Box + procedural Oval");
        assert!(plan.items.iter().any(|it| matches!(it.body, crate::ResolvedNodeBody::Ellipse { rx, ry, .. } if (rx - 90.0).abs() < 1e-3 && (ry - 45.0).abs() < 1e-3)));
        let box_item = plan.items.iter().find(|it| matches!(it.body, crate::ResolvedNodeBody::Rect { .. })).unwrap();
        assert_eq!(box_item.style.blend_mode, crate::BlendMode::Screen);
        assert_eq!(box_item.style.drop_shadows.len(), 1);
        assert!(box_item.style.filters.iter().any(|f| matches!(f, crate::FilterEffect::Blur { radius } if *radius > 11.0)));
    }

    #[test]
    fn rona_input_and_node_unified_api_and_catalog() {
        let mut root = Rona::new(crate::RonaKind::Group, "Root", RonaBody::Empty);
        root.children.push(Rona::new(
            crate::RonaKind::Element,
            "kotak_a",
            RonaBody::Rect {
                width: 100.0,
                height: 40.0,
                fill: None,
                stroke: None,
                corner_radius: [0.0; 4],
            },
        ));
        let mut inputs = HashMap::new();
        inputs.insert("title".to_string(), Value::from("Halo"));
        let host = DocumentScriptHost::from_rona(&root, 5.0, &inputs, &[]);
        let src = r#"
            var all_nodes = rona.node.list()
            var n_count = len(all_nodes)
            var single = rona.node("kotak_a")
            var all_in = rona.input.list()
            var t_val = rona.input("title").value
        "#;
        let out = eval_script_with_host(src, &inputs, &host, ScriptLimits::default()).unwrap();
        assert_eq!(out.vars.get("n_count").and_then(Value::as_f64), Some(2.0));
        assert_eq!(out.vars.get("t_val").and_then(Value::as_str), Some("Halo"));
        assert!(out.vars.get("single").and_then(|v| v.get("name")).and_then(Value::as_str) == Some("kotak_a"));
        assert_eq!(
            out.vars.get("all_in").and_then(|v| v.get("title")).and_then(Value::as_str),
            Some("Halo")
        );

        let cat = script_completion_catalog();
        assert!(cat.iter().any(|c| c.name == "rona.input"));
        assert!(cat.iter().any(|c| c.name == "rona.node"));
        assert!(!cat.iter().any(|c| c.name == "rona.inputs"));
        assert!(!cat.iter().any(|c| c.name == "rona.nodes"));
    }


    #[test]
    fn script_declared_inputs_are_virtual_and_respect_overrides() {
        let mut root = Rona::new(crate::RonaKind::Group, "Root", RonaBody::Empty);
        let src = r##"
            fn init() {
                rona.input.add("gap", 50)
                rona.input.add("accent", "#3B82F6")
                rona.input.add("speed", { label: "Kecepatan", min: 0.1, max: 5.0, default: 1.5 })
            }
            fn render() {
                var gap = rona.input("gap").value
                var speed = rona.input("speed").value
                var total = gap + speed
            }
        "##;
        root.script = Some(src.to_string());

        let defs = extract_script_declared_inputs(&root, None);
        assert_eq!(defs.len(), 3);
        assert_eq!(defs[0].key, "gap");
        assert!(matches!(defs[0].kind, crate::style::InputKind::Number { .. }));
        assert_eq!(defs[1].key, "accent");
        assert!(matches!(defs[1].kind, crate::style::InputKind::Color));
        assert_eq!(defs[2].label, "Kecepatan");
        assert!(root.inputs.is_empty(), "root.inputs must remain untouched");

        let mut overrides = HashMap::new();
        overrides.insert("gap".to_string(), Value::from(120.0));
        overrides.insert("speed".to_string(), Value::from(1.5));
        let host = DocumentScriptHost::from_rona(&root, 0.0, &overrides, &[]);
        let out = eval_script_entry_with_host(src, "render", &overrides, &host, ScriptLimits::default()).unwrap();
        assert_eq!(out.vars.get("total").and_then(Value::as_f64), Some(121.5));
    }

    #[test]
    fn render_fn_can_declare_dynamic_inputs_with_live_values() {
        let mut root = Rona::new(crate::RonaKind::Group, "Root", RonaBody::Empty);
        let src = r##"
            fn init() {
                rona.input.add("hook", { label: "Hook", type: "rich_text", default: "Halo", group: "Konten" })
                rona.input.add("total_clip", { label: "Total Klip", type: "number", default: 2, group: "Konten" })
            }
            fn render() {
                for (var item in 1..=total_clip) {
                    rona.input.add("clip_" + item, {
                        label: "Klip " + item,
                        type: "number",
                        default: 2,
                        group: "Konten"
                    })
                }
            }
        "##;
        root.script = Some(src.to_string());

        let defs_default = extract_script_declared_inputs(&root, None);
        let keys_default: Vec<&str> = defs_default.iter().map(|d| d.key.as_str()).collect();
        assert_eq!(keys_default, vec!["hook", "total_clip", "clip_1", "clip_2"]);

        let mut live = HashMap::new();
        live.insert("total_clip".to_string(), Value::from(4));
        let defs_4 = extract_script_declared_inputs_with_values(&root, None, &live);
        let keys_4: Vec<&str> = defs_4.iter().map(|d| d.key.as_str()).collect();
        assert_eq!(keys_4, vec!["hook", "total_clip", "clip_1", "clip_2", "clip_3", "clip_4"]);

        live.insert("total_clip".to_string(), Value::from(1));
        let defs_1 = extract_script_declared_inputs_with_values(&root, None, &live);
        let keys_1: Vec<&str> = defs_1.iter().map(|d| d.key.as_str()).collect();
        assert_eq!(keys_1, vec!["hook", "total_clip", "clip_1"]);
    }


    #[test]
    fn text_formatting_script_helpers_work() {
        let out = eval_script(
            r##"
                var a = bold("Halo")
                var b = italic(bold("Rona"))
                var c = text_color("Promo", "#EF4444")
                var d = span("Diskon", { bold: true, color: "#3B82F6" })
            "##,
            &HashMap::new(),
        )
        .unwrap();
        assert_eq!(out.vars.get("a").and_then(|v| v.get("text")).and_then(Value::as_str), Some("Halo"));
        assert_eq!(out.vars.get("a").and_then(|v| v.get("bold")).and_then(Value::as_bool), Some(true));
        assert_eq!(out.vars.get("b").and_then(|v| v.get("italic")).and_then(Value::as_bool), Some(true));
        assert_eq!(out.vars.get("b").and_then(|v| v.get("bold")).and_then(Value::as_bool), Some(true));
        assert_eq!(out.vars.get("c").and_then(|v| v.get("color")).and_then(Value::as_str), Some("#EF4444"));
        assert_eq!(out.vars.get("d").and_then(|v| v.get("color")).and_then(Value::as_str), Some("#3B82F6"));
    }


    #[test]
    fn rona_set_visible_locked_z_index_and_muted_work_with_new_schema() {
        let mut root = Rona::new(crate::RonaKind::Project, "Doc", RonaBody::Empty);
        let kotak = Rona::new(
            crate::RonaKind::Layer,
            "Kotak",
            RonaBody::Rect {
                width: 100.0,
                height: 100.0,
                corner_radius: [0.0; 4],
                fill: Some(crate::Bindable::Static(crate::Paint::Solid("#FFFFFF".into()))),
                stroke: None,
            },
        );
        root.children.push(kotak);
        root.script = Some(
            r#"fn render() { rona.node("Kotak").set({ visible: false, locked: true, placement: { z_index: 5 }, audio: { muted: true, volume: 0.5 } }) }"#
                .to_string(),
        );

        let mut merged = HashMap::new();
        let muts = apply_root_script(&root, 0.0, Some(5.0), &mut merged, None);
        let mut mutated = root.clone();
        apply_tree_mutations(&mut mutated, &muts);

        let node = &mutated.children[0];
        assert!(!node.visible);
        assert!(node.locked);
        assert_eq!(node.placement.z_index, 5);
        assert!(node.audio.muted);
        assert!((node.audio.volume - 0.5).abs() < 1e-5);

        let plan = crate::evaluate_rona(&root, 0.0, &HashMap::new());
        assert!(
            !plan.items.iter().any(|i| i.name == "Kotak"),
            "Kotak with visible: false from rona.set must be hidden in RenderPlan"
        );
    }

    #[test]
    fn rona_node_sees_newly_added_nodes_and_supports_rona_set() {
        let mut root = Rona::new(crate::RonaKind::Project, "Doc", RonaBody::Empty);
        let script = r#"
            fn render() {
            var ids = []
            for (var item in 1..5) {
                var n = rona.node.add("rect", {
                    name: "Box_" + str(item),
                    placement: { y: item * 200 - 500 }
                })
                ids = ids + [n.id]
            }
            rona.node(ids[0]).set({ visible: false, placement: { x: 42 } })
            var all_nodes = rona.node.list()
            var count_all = len(all_nodes)
            var fetched = rona.node(ids[0])
            var fetched_x = fetched.placement.x
            var fetched_vis = fetched.visible
            var by_name = rona.node("Box_3")
            var by_name_y = by_name.placement.y
            rona.node(ids[1]).remove()
            var count_after_remove = len(rona.node.list())
            }
        "#;

        let host = DocumentScriptHost::from_rona(&root, 5.0, &HashMap::new(), &[]);
        let out = eval_script_entry_with_host(script, "render", &HashMap::new(), &host, ScriptLimits::default()).unwrap();

        // 1 root ("Doc") + 4 added rects (1..5 is exclusive of 5)
        assert_eq!(out.vars.get("count_all").and_then(Value::as_f64), Some(5.0));
        assert_eq!(out.vars.get("fetched_x").and_then(Value::as_f64), Some(42.0));
        assert_eq!(out.vars.get("fetched_vis").and_then(Value::as_bool), Some(false));
        assert_eq!(out.vars.get("by_name_y").and_then(Value::as_f64), Some(100.0));
        assert_eq!(
            out.vars.get("count_after_remove").and_then(Value::as_f64),
            Some(4.0)
        );

        root.script = Some(script.to_string());
        let mut merged = HashMap::new();
        let muts = apply_root_script(&root, 0.0, Some(5.0), &mut merged, None);
        let mut mutated = root.clone();
        apply_tree_mutations(&mut mutated, &muts);

        // 4 added - 1 removed = 3 children
        assert_eq!(mutated.children.len(), 3);
        let box1 = mutated.children.iter().find(|c| c.name == "Box_1").unwrap();
        assert!(!box1.visible);
        assert_eq!(box1.placement.x, 42.0);
        assert!(mutated.children.iter().all(|c| c.name != "Box_2"));
    }

    #[test]
    fn rona_node_json_is_pure_rona_tree_and_legacy_body_audio_migrates() {
        let mut root = Rona::new(crate::RonaKind::Project, "PureDoc", RonaBody::Empty);
        let vid = Rona::new(
            crate::RonaKind::Clip,
            "Clip1",
            RonaBody::Video {
                asset_id: None,
                src: crate::Bindable::Static("a.mp4".into()),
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
        root.children.push(vid);

        let host = DocumentScriptHost::from_rona(&root, 5.0, &HashMap::new(), &[]);
        let script = r#"
            fn render() {
                var v = rona.node("Clip1")
                var has_fake_x = v.x != null
                var has_fake_w = v.width != null
                var has_fake_op = v.opacity != null
                var has_body_muted = v.body.muted != null
                var locked_val = v.locked
                var audio_vol = v.audio.volume
                var audio_muted = v.audio.muted
            }
        "#;
        let out = eval_script_entry_with_host(script, "render", &HashMap::new(), &host, ScriptLimits::default()).unwrap();
        assert_eq!(out.vars.get("has_fake_x").and_then(Value::as_bool), Some(false));
        assert_eq!(out.vars.get("has_fake_w").and_then(Value::as_bool), Some(false));
        assert_eq!(out.vars.get("has_fake_op").and_then(Value::as_bool), Some(false));
        assert_eq!(out.vars.get("has_body_muted").and_then(Value::as_bool), Some(false));
        assert_eq!(out.vars.get("locked_val").and_then(Value::as_bool), Some(false));
        assert_eq!(out.vars.get("audio_vol").and_then(Value::as_f64), Some(1.0));
        assert_eq!(out.vars.get("audio_muted").and_then(Value::as_bool), Some(false));

        // Verify legacy body.{muted, volume, fade_in, fade_out, pan} migration -> node.audio
        let mut legacy = serde_json::json!({
            "id": uuid::Uuid::new_v4(),
            "kind": "clip",
            "name": "OldAudio",
            "body": {
                "type": "audio",
                "src": { "type": "static", "value": "bgm.mp3" },
                "in_point": 0.0,
                "speed": 1.0,
                "volume": 0.4,
                "muted": true,
                "fade_in": 1.5,
                "fade_out": 2.0,
                "pan": -0.5,
                "loop_media": false
            }
        });
        crate::package::migrate_rona_value(1, &mut legacy).unwrap();
        let migrated: Rona = serde_json::from_value(legacy).unwrap();
        assert!(migrated.audio.muted);
        assert!((migrated.audio.volume - 0.4).abs() < 1e-5);
        assert!((migrated.audio.fade_in - 1.5).abs() < 1e-5);
        assert!((migrated.audio.fade_out - 2.0).abs() < 1e-5);
        assert!((migrated.audio.pan - (-0.5)).abs() < 1e-5);
    }

    #[test]
    fn test_script_init_runs_once_mutates_permanently_and_main_runs_per_eval() {
        let mut root = Rona::new(crate::RonaKind::Project, "InitDemo", RonaBody::Empty).with_script(
            r##"
            // Pernyataan di luar fn render() tidak boleh dieksekusi oleh evaluate_rona
            rona.node.add("rect", { name: "StrayRect" })

            fn init() {
                rona.input.add("judul", { label: "Judul", default: "Halo Init", group: "Konten" })
                rona.node.add("rect", { name: "PermanentCard", placement: { x: 20, y: 30 } })
            }

            fn render() {
                var j = rona.input("judul")
                rona.node("PermanentCard").set({ placement: { x: 100 } })
            }
            "##,
        );

        // 1. Pertama kali dokumen dibuka -> init() berjalan sekali dan mengubah root permanen
        let r1 = run_script_init(&mut root).expect("init must succeed");
        assert!(r1.ran);
        assert!(!r1.already_initialized);
        assert_eq!(r1.inputs_registered, 1);
        assert!(r1.mutations_applied);
        assert!(root.script_initialized);
        assert_eq!(root.inputs.len(), 1);
        assert_eq!(root.inputs[0].key, "judul");
        assert_eq!(root.inputs[0].group.as_deref(), Some("Konten"));
        assert_eq!(root.children.len(), 1);
        assert_eq!(root.children[0].name, "PermanentCard");

        // 2. Dipanggil lagi -> tidak berjalan dua kali (anak tidak terduplikasi!)
        let r2 = run_script_init(&mut root).expect("second init must be no-op");
        assert!(!r2.ran);
        assert!(r2.already_initialized);
        assert_eq!(root.children.len(), 1);

        // 3. evaluate_rona hanya menjalankan fn render() (StrayRect tidak pernah ditambahkan)
        let plan = crate::evaluate_rona(&root, 0.0, &HashMap::new());
        assert!(!plan.items.iter().any(|it| it.name == "StrayRect"));
        let card = plan
            .items
            .iter()
            .find(|it| it.name == "PermanentCard")
            .expect("PermanentCard should exist");
        assert!((card.transform.x - 100.0).abs() < 1e-3);
    }

    #[test]
    fn reel_project_script_init_places_added_rect_into_overlay_track_with_duration() {
        let mut root = Rona::new(crate::RonaKind::Project, "Proyek Reel", RonaBody::Empty).with_timing(
            crate::RonaTiming {
                start: 0.0,
                duration: Some(15.0),
                ..Default::default()
            },
        );
        let mut t_overlay = Rona::new(crate::RonaKind::Layer, "Overlay", RonaBody::Empty);
        t_overlay
            .extra
            .insert("track_kind".to_string(), Value::String("text".to_string()));
        let mut t_video = Rona::new(crate::RonaKind::Layer, "Video Utama", RonaBody::Empty);
        t_video
            .extra
            .insert("track_kind".to_string(), Value::String("video".to_string()));
        root.children = vec![t_overlay, t_video];
        root.script = Some(
            r##"
            fn init() {
                rona.input.add("judul", { label: "Judul", type: "text", default: "Halo" })
                rona.input.add("temp", { label: "Temp", type: "text", default: "X" })
                rona.input("temp").remove()
                rona.node.add("rect", { name: "kotak_promo", x: 0, y: 0, width: 320, height: 180, fill: "#3B82F6" })
            }
            "##
            .to_string(),
        );

        let res = run_script_init(&mut root).expect("reel init must succeed");
        assert!(res.ran);
        assert_eq!(root.inputs.len(), 1);
        assert_eq!(root.inputs[0].key, "judul");
        // Node baru harus masuk ke Track 0 (Overlay), bukan jadi sibling track di root.children!
        assert_eq!(root.children.len(), 2);
        assert_eq!(root.children[0].children.len(), 1);
        let added = &root.children[0].children[0];
        assert_eq!(added.name, "kotak_promo");
        assert!(added.timing.duration.unwrap_or(0.0) > 0.0);
    }

    #[test]
    fn five_namespace_api_package_doc_node_input_asset_end_to_end() {
        struct ResetGuard;
        impl Drop for ResetGuard { fn drop(&mut self) { set_project_assets(Vec::new()); } }
        let _guard = ResetGuard;
        set_project_assets(vec![ScriptAssetInfo {
            id: "asset-logo-1".into(),
            name: "logo.png".into(),
            kind: "image".into(),
            width: Some(512),
            height: Some(512),
            duration: None,
        }]);

        let mut root = Rona::new(crate::RonaKind::Project, "Awal", RonaBody::Empty);
        root.script = Some(r##"
            fn init() {
                rona.package.set({
                    name: "Template Promo",
                    author: "Rona Team",
                    category: "Promo",
                    tags: ["promo", "social"],
                    targets: ["forma", "reel"]
                })
                rona.doc.set({
                    width: 1080,
                    height: 1920,
                    fps: 60,
                    duration: 8.0,
                    background: "#111827"
                })
                rona.input.add("headline", {
                    label: "Judul",
                    type: "text",
                    default: "Diskon 50%"
                })
                var grp = rona.node.add("group", { name: "Kartu" })
                grp.add("text", { name: "JudulText" })
            }
            fn render() {
                var pkg_author = rona.package.author
                var doc_w = rona.doc.width
                var logo = rona.asset("logo.png")
                var logo_id = logo.id
                var headline = rona.input("headline").value
                rona.node("JudulText").set({ visible: true })
            }
        "##.to_string());

        let init_res = run_script_init(&mut root).expect("init should succeed");
        assert!(init_res.ran);
        assert_eq!(init_res.inputs_registered, 1);

        let manifest = crate::package::RonaManifest::from_root(&root);
        assert_eq!(manifest.name, "Template Promo");
        assert_eq!(manifest.author, "Rona Team");
        assert_eq!(manifest.category, "Promo");
        assert_eq!(manifest.tags, vec!["promo", "social"]);
        assert_eq!(
            manifest.targets,
            vec![crate::package::RonaTarget::new("forma"), crate::package::RonaTarget::new("reel")]
        );

        let canvas = root.canvas.as_ref().expect("canvas set");
        assert_eq!(canvas.width, 1080);
        assert_eq!(canvas.height, 1920);
        assert_eq!(canvas.fps, 60);
        assert_eq!(canvas.background.as_ref().unwrap().primary_hex(), "#111827");
        assert_eq!(root.timing.duration, Some(8.0));

        // Verify nested child added via grp.add(...)
        let kartu = root.children.iter().find(|c| c.name == "Kartu").expect("Kartu group");
        assert!(kartu.children.iter().any(|c| c.name == "JudulText"));

        let mut merged = HashMap::new();
        merged.insert("headline".into(), Value::from("Flash Sale"));
        let _muts = apply_root_script(&root, 0.0, Some(8.0), &mut merged, None);
        assert_eq!(merged.get("pkg_author").and_then(Value::as_str), Some("Rona Team"));
        assert_eq!(merged.get("doc_w").and_then(Value::as_f64), Some(1080.0));
        assert_eq!(merged.get("logo_id").and_then(Value::as_str), Some("asset-logo-1"));
        assert_eq!(merged.get("headline").and_then(Value::as_str), Some("Flash Sale"));

        set_project_assets(Vec::new());
    }
