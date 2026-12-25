//! Unit tests untuk `rona-mcp` (Schema v1: Scene, base:*/vendor:* catalog, timeline, stateless script, AI).

use std::collections::HashMap;
use std::sync::Arc;

use rona_core::{Scene, ScriptEvalContext, ScriptRuntime, ScriptRuntimeOutput};
use serde_json::{json, Value};

use crate::{McpRequest, RonaMcpServer, RonaMcpSession};

#[test]
fn list_tools_and_standard_openai_surface_are_consistent() {
    let all = RonaMcpServer::list_tools();
    assert!(all.len() >= 25);
    assert!(all.iter().any(|t| t.name == "list_effects"));
    assert!(all.iter().any(|t| t.name == "apply_effect"));
    assert!(all.iter().any(|t| t.name == "run_rona_script"));

    let std_tools = RonaMcpServer::standard_tools();
    let openai = RonaMcpServer::openai_tools();
    assert_eq!(std_tools.len(), openai.len());
    assert!(std_tools.iter().any(|t| t.name == "list_effects"));
    assert!(std_tools.iter().any(|t| t.name == "get_rona_api"));
}

#[test]
fn list_effects_and_apply_base_or_vendor_effect() {
    let mut session = RonaMcpSession::default_project("EffectsTest", 1080, 1920, 30);

    let catalog = session.execute_tool("list_effects", json!({})).unwrap();
    assert!(catalog["effects_count"].as_u64().unwrap() >= 6);
    assert!(catalog["transitions_count"].as_u64().unwrap() >= 2);
    let ids: Vec<&str> = catalog["effects"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|e| e["id"].as_str())
        .collect();
    assert!(ids.contains(&"base:blur"));
    assert!(ids.contains(&"base:audio/eq"));

    let clip = session
        .execute_tool(
            "add_node",
            json!({ "name": "Green Screen Clip", "kind": "clip", "src": "clip.mp4" }),
        )
        .unwrap();
    let clip_id = clip["node_id"].as_str().unwrap().to_string();

    let applied = session
        .execute_tool(
            "apply_filter",
            json!({
                "node_id": clip_id,
                "filter": "chroma_key",
                "params": { "key_color": "#00FF00", "similarity": 0.35 }
            }),
        )
        .unwrap();
    assert_eq!(applied["effect_id"], "base:chroma_key");
}

#[test]
fn create_shader_effect_validates_wgsl_and_updates_uniforms() {
    let mut session = RonaMcpSession::default_project("ShaderTest", 1280, 720, 30);

    let valid_wgsl = r#"
@compute @workgroup_size(8, 8)
fn cs_main(@builtin(global_invocation_id) id: vec3<u32>) {
    let _ = id;
}
"#;
    let created = session
        .execute_tool(
            "create_shader_effect",
            json!({
                "name": "Neon Glow",
                "wgsl_code": valid_wgsl,
                "params": { "intensity": 1.5 },
                "export_package": true
            }),
        )
        .unwrap();
    assert_eq!(created["effect_id"], "vendor:neon_glow");
    assert!(created["package_bytes"].as_u64().unwrap() > 100);

    let fx_id = created["node_id"].as_str().unwrap();
    let updated = session
        .execute_tool(
            "update_shader_uniforms",
            json!({ "node_id": fx_id, "params": { "intensity": 2.25 } }),
        )
        .unwrap();
    assert_eq!(updated["updated_keys"][0], "intensity");

    let bad = session.execute_tool(
        "create_shader_effect",
        json!({ "name": "Broken", "wgsl_code": "not wgsl {{" }),
    );
    assert!(bad.is_err());
}

#[test]
fn text_template_inputs_and_caption_track_work() {
    let mut session = RonaMcpSession::default_project("TemplateTest", 1080, 1920, 30);

    let txt = session
        .execute_tool(
            "create_text_or_template",
            json!({ "name": "Promo Title", "text": "Hello {{brand_name}}!" }),
        )
        .unwrap();
    assert_eq!(txt["placeholders"], json!(["brand_name"]));

    let set_res = session
        .execute_tool("set_input", json!({ "key": "brand_name", "value": "Rona" }))
        .unwrap();
    assert_eq!(set_res["value"], "Rona");

    let cap = session
        .execute_tool(
            "add_caption_track",
            json!({
                "track_name": "Subs",
                "words_per_caption": 2,
                "words": [
                    { "word": "Rona", "start_sec": 0.0, "end_sec": 0.4 },
                    { "word": "Schema", "start_sec": 0.4, "end_sec": 0.8 },
                    { "word": "Version", "start_sec": 0.8, "end_sec": 1.2 },
                    { "word": "One", "start_sec": 1.2, "end_sec": 1.6 }
                ]
            }),
        )
        .unwrap();
    assert_eq!(cap["caption_count"], 2);
}

#[test]
fn timeline_track_split_trim_speed_ramp_and_compound_clip_work() {
    let mut session = RonaMcpSession::default_project("TimelineTest", 1920, 1080, 30);

    let tr = session
        .execute_tool("add_track", json!({ "name": "Video 1", "kind": "video" }))
        .unwrap();
    let tr_id = tr["track_id"].as_str().unwrap();
    let st = session
        .execute_tool(
            "set_track_state",
            json!({ "track_id": tr_id, "muted": true, "volume": 0.5 }),
        )
        .unwrap();
    assert_eq!(st["muted"], true);

    let c1 = session
        .execute_tool(
            "add_node",
            json!({ "name": "Clip A", "kind": "clip", "timing": { "start": 2.0, "duration": 6.0 } }),
        )
        .unwrap();
    let c1_id = c1["node_id"].as_str().unwrap().to_string();

    let split = session
        .execute_tool(
            "edit_clip",
            json!({ "action": "split", "node_id": c1_id, "at_time": 5.0 }),
        )
        .unwrap();
    let right_id = split["right_id"].as_str().unwrap().to_string();

    let ramp = session
        .execute_tool(
            "set_speed_ramp",
            json!({ "node_id": c1_id, "preset": "hero_time" }),
        )
        .unwrap();
    assert_eq!(ramp["keyframe_count"], 4);

    let compound = session
        .execute_tool(
            "create_compound_clip",
            json!({ "clip_ids": [c1_id, right_id], "name": "Intro Pre-Comp" }),
        )
        .unwrap();
    assert_eq!(compound["child_count"], 2);

    let ungrouped = session
        .execute_tool(
            "ungroup_compound_clip",
            json!({ "compound_id": compound["compound_id"] }),
        )
        .unwrap();
    assert_eq!(ungrouped["released_ids"].as_array().unwrap().len(), 2);
}

#[test]
fn stateless_script_runtime_and_jsonrpc_dispatch_work() {
    struct MockScriptRuntime;
    impl ScriptRuntime for MockScriptRuntime {
        fn engine_name(&self) -> &'static str {
            "mock-js"
        }
        fn run_eval(
            &self,
            _source: &str,
            scene: &mut Scene,
            _ctx: &ScriptEvalContext,
        ) -> Result<ScriptRuntimeOutput, String> {
            scene.width = 1920;
            let mut overrides = HashMap::new();
            overrides.insert("accent".to_string(), Value::String("#00FFAA".to_string()));
            Ok(ScriptRuntimeOutput {
                overrides,
                logs: vec!["ran mock".to_string()],
                mutations_applied: 1,
                controlled_nodes: Default::default(),
            })
        }
    }

    let mut no_rt = RonaMcpSession::default_project("NoRt", 1080, 1920, 30);
    assert!(no_rt
        .execute_tool("run_rona_script", json!({ "script": "1+1" }))
        .is_err());

    let mut session = RonaMcpSession::default_project("WithRt", 1080, 1920, 30)
        .with_script_runtime(Arc::new(MockScriptRuntime));

    let resp = RonaMcpServer::handle_request_with_session(
        &mut session,
        McpRequest {
            jsonrpc: "2.0".to_string(),
            id: json!(1),
            method: "tools/call".to_string(),
            params: Some(json!({
                "name": "run_rona_script",
                "arguments": { "script": "rona.scene.set({ width: 1920 })" }
            })),
        },
    );
    assert!(resp.error.is_none());
    assert_eq!(session.scene.width, 1920);
    assert_eq!(session.inputs.get("accent"), Some(&json!("#00FFAA")));

    let providers = session.execute_tool("list_ai_providers", json!({})).unwrap();
    assert!(providers["count"].as_u64().unwrap() >= 2);
}
