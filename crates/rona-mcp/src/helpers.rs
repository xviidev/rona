//! Helper utilitas bersama untuk `rona-mcp`: pencarian tree `Node`, validasi WGSL,
//! konversi `ParamValue`, serialisasi `AiOutput`, dan Base64.

use rona_ai::{AiCapability, AiOutput, RonaPatch};
use rona_core::{
    save_package_bytes, Color, InputDef, InputKind, Node, ParamValue, TextDoc, Vec2,
};
use serde_json::{json, Value};
use uuid::Uuid;

pub(crate) fn parse_uuid(s: &str) -> Result<Uuid, String> {
    Uuid::parse_str(s.trim()).map_err(|e| format!("Invalid UUID '{s}': {e}"))
}

pub(crate) fn find_node_by_id<'a>(node: &'a Node, id: Uuid) -> Option<&'a Node> {
    if node.id == id {
        return Some(node);
    }
    for c in &node.children {
        if let Some(hit) = find_node_by_id(c, id) {
            return Some(hit);
        }
    }
    None
}

pub(crate) fn find_node_by_id_mut(node: &mut Node, id: Uuid) -> Option<&mut Node> {
    if node.id == id {
        return Some(node);
    }
    for c in &mut node.children {
        if let Some(hit) = find_node_by_id_mut(c, id) {
            return Some(hit);
        }
    }
    None
}

pub(crate) fn find_node_id_by_name(node: &Node, name: &str) -> Option<Uuid> {
    if node.name.eq_ignore_ascii_case(name) {
        return Some(node.id);
    }
    for c in &node.children {
        if let Some(id) = find_node_id_by_name(c, name) {
            return Some(id);
        }
    }
    None
}

pub(crate) fn find_parent_id(current: &Node, target_id: Uuid) -> Option<Uuid> {
    for c in &current.children {
        if c.id == target_id {
            return Some(current.id);
        }
        if let Some(pid) = find_parent_id(c, target_id) {
            return Some(pid);
        }
    }
    None
}

pub(crate) fn remove_node_by_id(parent: &mut Node, target_id: Uuid) -> Option<Node> {
    if let Some(idx) = parent.children.iter().position(|c| c.id == target_id) {
        return Some(parent.children.remove(idx));
    }
    for c in &mut parent.children {
        if let Some(removed) = remove_node_by_id(c, target_id) {
            return Some(removed);
        }
    }
    None
}

pub(crate) fn upsert_input_def(list: &mut Vec<InputDef>, def: InputDef) {
    if let Some(existing) = list.iter_mut().find(|d| d.key == def.key) {
        *existing = def;
    } else {
        list.push(def);
    }
}

pub(crate) fn infer_input_kind(value: &Value) -> InputKind {
    match value {
        Value::Bool(_) => InputKind::Boolean,
        Value::Number(_) => InputKind::Number {
            min: 0.0,
            max: 1000.0,
            step: 1.0,
        },
        Value::String(s) if s.starts_with('#') && (s.len() == 7 || s.len() == 9) => {
            InputKind::Color
        }
        _ => InputKind::Text,
    }
}

pub(crate) fn json_to_param_value(v: &Value) -> ParamValue {
    match v {
        Value::Bool(b) => ParamValue::Bool(*b),
        Value::Number(n) => ParamValue::Float(n.as_f64().unwrap_or(0.0) as f32),
        Value::String(s) => {
            if s.starts_with('#') && (s.len() == 7 || s.len() == 9) {
                ParamValue::Color(Color::hex(s))
            } else {
                ParamValue::String(s.clone())
            }
        }
        Value::Array(arr) => {
            let nums: Vec<f32> = arr
                .iter()
                .filter_map(Value::as_f64)
                .map(|x| x as f32)
                .collect();
            match nums.len() {
                2 => ParamValue::Vec2(Vec2::new(nums[0], nums[1])),
                4 => ParamValue::Color(Color::from_rgba8([
                    (nums[0] * 255.0).clamp(0.0, 255.0) as u8,
                    (nums[1] * 255.0).clamp(0.0, 255.0) as u8,
                    (nums[2] * 255.0).clamp(0.0, 255.0) as u8,
                    (nums[3] * 255.0).clamp(0.0, 255.0) as u8,
                ])),
                _ => ParamValue::String(v.to_string()),
            }
        }
        other => ParamValue::String(other.to_string()),
    }
}

/// Validasi dasar sintaks & struktur shader WGSL sebelum dipakai oleh `EffectSpec` / `TransitionSpec`.
pub fn validate_wgsl_basic(wgsl: &str) -> Result<(), String> {
    let trimmed = wgsl.trim();
    if trimmed.is_empty() {
        return Err("WGSL source is empty".to_string());
    }
    if !trimmed.contains("@compute") && !trimmed.contains("@fragment") {
        return Err("WGSL must contain a @compute or @fragment entry point".to_string());
    }
    if !trimmed.contains("fn ") {
        return Err("WGSL must define at least one function".to_string());
    }
    let mut brace_depth: i32 = 0;
    let mut paren_depth: i32 = 0;
    for ch in trimmed.chars() {
        match ch {
            '{' => brace_depth += 1,
            '}' => {
                brace_depth -= 1;
                if brace_depth < 0 {
                    return Err("Unbalanced '}' in WGSL source".to_string());
                }
            }
            '(' => paren_depth += 1,
            ')' => {
                paren_depth -= 1;
                if paren_depth < 0 {
                    return Err("Unbalanced ')' in WGSL source".to_string());
                }
            }
            _ => {}
        }
    }
    if brace_depth != 0 {
        return Err(format!("Unclosed '{{' in WGSL source (depth={brace_depth})"));
    }
    if paren_depth != 0 {
        return Err(format!("Unclosed '(' in WGSL source (depth={paren_depth})"));
    }
    Ok(())
}

pub(crate) fn parse_ai_capability(val: &Value) -> Result<AiCapability, String> {
    if let Ok(cap) = serde_json::from_value::<AiCapability>(val.clone()) {
        return Ok(cap);
    }
    let raw = val
        .as_str()
        .ok_or_else(|| "capability must be a string or AiCapability object".to_string())?;
    match raw.trim().to_ascii_lowercase().as_str() {
        "speech_to_text" | "stt" | "transcribe" => Ok(AiCapability::SpeechToText),
        "text_to_speech" | "tts" => Ok(AiCapability::TextToSpeech),
        "text_to_image" | "image" => Ok(AiCapability::TextToImage),
        "text_to_video" | "video" => Ok(AiCapability::TextToVideo),
        "image_to_video" => Ok(AiCapability::ImageToVideo),
        "voice_clone" => Ok(AiCapability::VoiceClone),
        "music_generation" | "music" => Ok(AiCapability::MusicGeneration),
        "remove_background" | "bg_remove" | "background_removal" => Ok(AiCapability::BackgroundRemoval),
        "silence_cut" | "auto_cut" | "auto_edit" => Ok(AiCapability::AutoEdit),
        "generate_shader" | "shader" | "shader_synthesis" => Ok(AiCapability::ShaderSynthesis),
        "generate_transition" | "transition_synthesis" => Ok(AiCapability::TransitionSynthesis),
        "video_enhance" | "upscale" => Ok(AiCapability::VideoEnhance),
        other => Ok(AiCapability::Custom(other.to_string())),
    }
}

pub(crate) fn serialize_ai_output(output: AiOutput) -> Result<Value, String> {
    match output {
        AiOutput::MediaAsset {
            kind,
            filename,
            bytes,
            metadata,
        } => Ok(json!({
            "type": "media_asset",
            "kind": kind,
            "filename": filename,
            "byte_len": bytes.len(),
            "base64": encode_base64(&bytes),
            "metadata": metadata,
        })),
        AiOutput::RonaNodes(nodes) => Ok(json!({
            "type": "rona_nodes",
            "count": nodes.len(),
            "nodes": nodes,
        })),
        AiOutput::NodeMutations(patches) => {
            let serialized: Vec<RonaPatch> = patches;
            Ok(json!({
                "type": "node_mutations",
                "count": serialized.len(),
                "patches": serialized,
            }))
        }
        AiOutput::RonaPackage(pkg) => {
            let bytes = save_package_bytes(&pkg)
                .map_err(|e| format!("Failed to serialize AI Package: {e}"))?;
            Ok(json!({
                "type": "rona_package",
                "byte_len": bytes.len(),
                "base64": encode_base64(&bytes),
            }))
        }
        AiOutput::Transcript { words, full_text } => Ok(json!({
            "type": "transcript",
            "word_count": words.len(),
            "full_text": full_text,
            "words": words,
        })),
        AiOutput::WgslShader {
            name,
            wgsl_code,
            uniforms,
            is_transition,
        } => Ok(json!({
            "type": "wgsl_shader",
            "name": name,
            "wgsl_code": wgsl_code,
            "uniforms": uniforms,
            "is_transition": is_transition,
        })),
    }
}

pub(crate) fn extract_template_placeholders(doc: &TextDoc) -> Vec<String> {
    let mut keys = Vec::new();
    for span in &doc.spans {
        let mut rest = span.text.fallback().as_str();
        while let Some(start) = rest.find("{{") {
            let after = &rest[start + 2..];
            if let Some(end) = after.find("}}") {
                let raw = after[..end].trim();
                let key = raw
                    .split('(')
                    .next_back()
                    .unwrap_or(raw)
                    .trim_end_matches(')')
                    .trim();
                if !key.is_empty() && !keys.iter().any(|k| k == key) {
                    keys.push(key.to_string());
                }
                rest = &after[end + 2..];
            } else {
                break;
            }
        }
    }
    keys
}

pub(crate) fn slugify(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut prev_sep = false;
    for ch in input.chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
            prev_sep = false;
        } else if !prev_sep && !out.is_empty() {
            out.push('_');
            prev_sep = true;
        }
    }
    let trimmed = out.trim_matches('_').to_string();
    if trimmed.is_empty() {
        "custom".to_string()
    } else {
        trimmed
    }
}

pub(crate) fn encode_base64(input: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
    for chunk in input.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = chunk.get(1).copied().unwrap_or(0) as u32;
        let b2 = chunk.get(2).copied().unwrap_or(0) as u32;
        let triple = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((triple >> 18) & 0x3F) as usize] as char);
        out.push(TABLE[((triple >> 12) & 0x3F) as usize] as char);
        if chunk.len() > 1 {
            out.push(TABLE[((triple >> 6) & 0x3F) as usize] as char);
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(TABLE[(triple & 0x3F) as usize] as char);
        } else {
            out.push('=');
        }
    }
    out
}

/// Menormalkan nama berkas dari sumber tak tepercaya (provider AI) menjadi satu komponen nama
/// berkas yang aman: tanpa direktori, tanpa `..`, dan tanpa karakter terlarang di Windows.
/// Mengembalikan `None` bila hasilnya kosong.
pub(crate) fn sanitize_filename(raw: &str) -> Option<String> {
    let last = raw.rsplit(['/', '\\']).next().unwrap_or("");
    let cleaned: String = last
        .chars()
        .filter(|c| !c.is_control() && !matches!(c, '<' | '>' | ':' | '"' | '|' | '?' | '*'))
        .collect();
    let cleaned = cleaned.trim().trim_matches('.').trim().to_string();
    if cleaned.is_empty() {
        return None;
    }
    // Hindari nama perangkat reservasi Windows (CON, NUL, COM1, ...).
    let stem = cleaned.split('.').next().unwrap_or("").to_ascii_uppercase();
    let reserved = matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || (stem.len() == 4
            && (stem.starts_with("COM") || stem.starts_with("LPT"))
            && stem.as_bytes()[3].is_ascii_digit());
    if reserved {
        return None;
    }
    Some(cleaned.chars().take(120).collect())
}

#[cfg(test)]
mod sanitize_tests {
    use super::sanitize_filename;

    #[test]
    fn strips_directories_and_traversal() {
        assert_eq!(sanitize_filename("..\\..\\evil.png").as_deref(), Some("evil.png"));
        assert_eq!(sanitize_filename("../../etc/passwd").as_deref(), Some("passwd"));
        assert_eq!(sanitize_filename("C:\\Windows\\x.png").as_deref(), Some("x.png"));
        assert_eq!(sanitize_filename("/abs/path/a.png").as_deref(), Some("a.png"));
    }

    #[test]
    fn rejects_empty_and_reserved() {
        assert_eq!(sanitize_filename(""), None);
        assert_eq!(sanitize_filename(".."), None);
        assert_eq!(sanitize_filename("dir/"), None);
        assert_eq!(sanitize_filename("NUL.png"), None);
        assert_eq!(sanitize_filename("com1"), None);
    }

    #[test]
    fn keeps_normal_names() {
        assert_eq!(sanitize_filename("my image.png").as_deref(), Some("my image.png"));
    }
}
