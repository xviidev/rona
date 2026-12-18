//! Tool MCP untuk kontrak terbuka efek visual/audio & transisi (`base:*` & `vendor:*`).

use rona_base::EffectDomain;
use rona_core::{
    save_package_bytes, Bindable, Content, EffectSpec, Node, Package, ShaderSource, TransitionSpec,
};
use serde_json::{json, Value};

use crate::helpers::{
    encode_base64, find_node_by_id_mut, json_to_param_value, parse_uuid, slugify,
    validate_wgsl_basic,
};
use crate::RonaMcpSession;

fn normalize_effect_id(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.contains(':') {
        trimmed.to_string()
    } else {
        format!("base:{trimmed}")
    }
}

fn normalize_transition_id(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.contains(':') {
        trimmed.to_string()
    } else {
        format!("base:{trimmed}")
    }
}

impl RonaMcpSession {
    pub(crate) fn tool_list_effects(&self, args: &Value) -> Result<Value, String> {
        let filter = args
            .get("kind")
            .and_then(Value::as_str)
            .map(|s| s.to_ascii_lowercase());

        let mut effects = Vec::new();
        for desc in self.catalog.list_effects() {
            let domain_str = match desc.domain {
                EffectDomain::Visual => "visual",
                EffectDomain::Audio => "audio",
            };
            if let Some(ref f) = filter {
                if f != domain_str && f != "all" {
                    continue;
                }
            }
            effects.push(json!({
                "id": desc.id,
                "name": desc.label,
                "domain": domain_str,
                "has_wgsl": desc.wgsl.is_some(),
                "params": desc.params.iter().map(|p| json!({
                    "key": p.key,
                    "label": p.label,
                    "default": p.default,
                })).collect::<Vec<_>>(),
            }));
        }

        let mut transitions = Vec::new();
        if filter.as_deref().is_none_or(|f| f == "transition" || f == "all") {
            for desc in self.catalog.list_transitions() {
                transitions.push(json!({
                    "id": desc.id,
                    "name": desc.label,
                    "has_wgsl": desc.wgsl.is_some(),
                    "params": desc.params.iter().map(|p| json!({
                        "key": p.key,
                        "label": p.label,
                        "default": p.default,
                    })).collect::<Vec<_>>(),
                }));
            }
        }

        Ok(json!({
            "effects_count": effects.len(),
            "effects": effects,
            "transitions_count": transitions.len(),
            "transitions": transitions,
        }))
    }

    pub(crate) fn tool_apply_effect(&mut self, args: &Value) -> Result<Value, String> {
        let target_id = self.resolve_target_id(args, "node_id", "node_name")?;
        let raw_id = args
            .get("effect_id")
            .or_else(|| args.get("filter"))
            .and_then(Value::as_str)
            .ok_or_else(|| "Missing 'effect_id' (or 'filter')".to_string())?;
        let effect_id = normalize_effect_id(raw_id);

        let mut spec = EffectSpec::new(effect_id.clone());
        if let Some(params) = args.get("params").and_then(Value::as_object) {
            for (k, v) in params {
                spec = spec.with_param(k.clone(), json_to_param_value(v));
            }
        }
        if let Some(code) = args.get("wgsl_code").and_then(Value::as_str) {
            validate_wgsl_basic(code)?;
            spec = spec.with_shader(ShaderSource::wgsl(code));
        }

        let fx_node = Node::new(format!("Effect ({effect_id})"), Content::Effect(spec));
        let fx_node_id = fx_node.id;

        let target = find_node_by_id_mut(&mut self.scene.root, target_id)
            .ok_or_else(|| format!("Target node '{target_id}' not found"))?;
        target.children.push(fx_node);

        Ok(json!({
            "ok": true,
            "target_node_id": target_id.to_string(),
            "effect_node_id": fx_node_id.to_string(),
            "effect_id": effect_id,
        }))
    }

    pub(crate) fn tool_create_shader_effect(&mut self, args: &Value) -> Result<Value, String> {
        let name = args
            .get("name")
            .and_then(Value::as_str)
            .ok_or_else(|| "Missing 'name'".to_string())?;
        let wgsl_code = args
            .get("wgsl_code")
            .and_then(Value::as_str)
            .ok_or_else(|| "Missing 'wgsl_code'".to_string())?;
        validate_wgsl_basic(wgsl_code)?;

        let effect_id = args
            .get("effect_id")
            .and_then(Value::as_str)
            .map(ToOwned::to_owned)
            .unwrap_or_else(|| format!("vendor:{}", slugify(name)));

        let mut spec = EffectSpec::new(effect_id.clone()).with_shader(ShaderSource::wgsl(wgsl_code));
        for map_key in ["params", "uniforms"] {
            if let Some(obj) = args.get(map_key).and_then(Value::as_object) {
                for (k, v) in obj {
                    spec = spec.with_param(k.clone(), json_to_param_value(v));
                }
            }
        }

        let fx_node = Node::new(name, Content::Effect(spec));
        let fx_node_id = fx_node.id;
        let parent_id = args
            .get("parent_id")
            .and_then(Value::as_str)
            .map(parse_uuid)
            .transpose()?;
        let parent = match parent_id {
            Some(pid) => find_node_by_id_mut(&mut self.scene.root, pid)
                .ok_or_else(|| format!("Parent node '{pid}' not found"))?,
            None => &mut self.scene.root,
        };
        parent.children.push(fx_node);

        let mut resp = json!({
            "ok": true,
            "node_id": fx_node_id.to_string(),
            "name": name,
            "effect_id": effect_id,
        });

        if args
            .get("export_package")
            .and_then(Value::as_bool)
            .unwrap_or(false)
        {
            let pkg = Package::from_scene(self.scene.clone());
            let bytes = save_package_bytes(&pkg)
                .map_err(|e| format!("Failed to serialize .rona package: {e}"))?;
            resp["package_base64"] = Value::String(encode_base64(&bytes));
            resp["package_bytes"] = json!(bytes.len());
        }

        Ok(resp)
    }

    pub(crate) fn tool_create_transition(&mut self, args: &Value) -> Result<Value, String> {
        let name = args
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or("Transition");
        let raw_id = args
            .get("transition_id")
            .and_then(Value::as_str)
            .unwrap_or("base:crossfade");
        let transition_id = normalize_transition_id(raw_id);
        let duration = args
            .get("duration")
            .and_then(Value::as_f64)
            .unwrap_or(0.6)
            .max(0.01);
        let start = args.get("start").and_then(Value::as_f64).unwrap_or(0.0);

        let target_a = args
            .get("target_a")
            .and_then(Value::as_str)
            .map(parse_uuid)
            .transpose()?;
        let target_b = args
            .get("target_b")
            .and_then(Value::as_str)
            .map(parse_uuid)
            .transpose()?;

        let mut spec = TransitionSpec::new(transition_id.clone()).with_targets(target_a, target_b);
        if let Some(code) = args.get("wgsl_code").and_then(Value::as_str) {
            validate_wgsl_basic(code)?;
            spec.shader = Some(ShaderSource::wgsl(code));
        }
        if let Some(params) = args.get("params").and_then(Value::as_object) {
            for (k, v) in params {
                spec = spec.with_param(k.clone(), json_to_param_value(v));
            }
        }

        let mut node = Node::new(name, Content::Transition(spec));
        node.timing.start = start;
        node.timing.duration = Some(duration);
        let node_id = node.id;
        self.scene.root.children.push(node);

        let mut resp = json!({
            "ok": true,
            "node_id": node_id.to_string(),
            "name": name,
            "transition_id": transition_id,
            "duration": duration,
        });

        if args
            .get("export_package")
            .and_then(Value::as_bool)
            .unwrap_or(false)
        {
            let pkg = Package::from_scene(self.scene.clone());
            let bytes = save_package_bytes(&pkg)
                .map_err(|e| format!("Failed to serialize .rona package: {e}"))?;
            resp["package_base64"] = Value::String(encode_base64(&bytes));
            resp["package_bytes"] = json!(bytes.len());
        }

        Ok(resp)
    }

    pub(crate) fn tool_update_shader_uniforms(&mut self, args: &Value) -> Result<Value, String> {
        let id = self.resolve_target_id(args, "node_id", "node_name")?;
        let node = find_node_by_id_mut(&mut self.scene.root, id)
            .ok_or_else(|| format!("Node '{id}' not found"))?;

        let mut updated_keys = Vec::new();
        let params_map = match &mut node.content {
            Content::Effect(spec) => &mut spec.params,
            Content::Transition(spec) => &mut spec.params,
            _ => {
                return Err(format!(
                    "Node '{id}' is not an Effect or Transition node"
                ));
            }
        };

        for map_key in ["params", "uniforms"] {
            if let Some(obj) = args.get(map_key).and_then(Value::as_object) {
                for (k, v) in obj {
                    params_map.insert(k.clone(), Bindable::Static(json_to_param_value(v)));
                    updated_keys.push(k.clone());
                }
            }
        }

        Ok(json!({
            "ok": true,
            "node_id": id.to_string(),
            "updated_keys": updated_keys,
        }))
    }
}
