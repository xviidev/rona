//! Evaluator ekspresi template ringan untuk placeholder `${...}` di `TextDoc`.
//!
//! Mendukung pembacaan variabel input, penggabungan string (`+`), transformasi teks
//! (`upper`, `lower`, `title`, `trim`), serta pemformatan rich-text (`bold`, `italic`,
//! `underline`, `strike`, `highlight`, `text_color`) tanpa mesin DSL kustom.

use std::collections::HashMap;

use serde_json::{json, Value};

use super::format_input_value;

pub(super) fn eval_template_expr_value(expr: &str, inputs: &HashMap<String, Value>) -> Option<Value> {
    let trimmed = expr.trim();
    if trimmed.is_empty() {
        return None;
    }
    let parts = split_top_level(trimmed, '+');
    if parts.len() > 1 {
        let mut evaluated = Vec::with_capacity(parts.len());
        for part in parts {
            evaluated.push(eval_single(part.trim(), inputs)?);
        }
        return Some(concat_values(evaluated));
    }
    eval_single(trimmed, inputs)
}

pub(super) fn eval_template_expr(expr: &str, inputs: &HashMap<String, Value>) -> Option<String> {
    eval_template_expr_value(expr, inputs).map(|v| format_input_value(&v))
}

fn eval_single(expr: &str, inputs: &HashMap<String, Value>) -> Option<Value> {
    if let Some(s) = parse_string_literal(expr) {
        return Some(Value::String(s));
    }
    if let Some(open) = expr.find('(') {
        if expr.ends_with(')') {
            let fn_name = expr[..open].trim();
            let inner = &expr[open + 1..expr.len() - 1];
            let args = split_top_level(inner, ',');
            return eval_call(fn_name, &args, inputs);
        }
    }
    let key = expr
        .strip_prefix("scene.inputs.")
        .or_else(|| expr.strip_prefix("inputs."))
        .unwrap_or(expr);
    inputs.get(key).cloned()
}

fn eval_call(name: &str, raw_args: &[&str], inputs: &HashMap<String, Value>) -> Option<Value> {
    match name {
        "upper" => {
            let v = eval_template_expr_value(raw_args.first()?, inputs)?;
            Some(map_text_value(v, |s| s.to_uppercase()))
        }
        "lower" => {
            let v = eval_template_expr_value(raw_args.first()?, inputs)?;
            Some(map_text_value(v, |s| s.to_lowercase()))
        }
        "title" => {
            let v = eval_template_expr_value(raw_args.first()?, inputs)?;
            Some(map_text_value(v, to_title_case))
        }
        "trim" => {
            let v = eval_template_expr_value(raw_args.first()?, inputs)?;
            Some(map_text_value(v, |s| s.trim().to_string()))
        }
        "bold" => {
            let v = eval_template_expr_value(raw_args.first()?, inputs)?;
            Some(wrap_styled_span(v, |obj| {
                obj.insert("__rona_span".into(), json!(true)); obj.insert("bold".into(), json!(true)); obj.insert("font_weight".into(), json!(700));
            }))
        }
        "italic" => {
            let v = eval_template_expr_value(raw_args.first()?, inputs)?;
            Some(wrap_styled_span(v, |obj| {
                obj.insert("__rona_span".into(), json!(true)); obj.insert("italic".into(), json!(true));
            }))
        }
        "underline" => {
            let v = eval_template_expr_value(raw_args.first()?, inputs)?;
            Some(wrap_styled_span(v, |obj| {
                obj.insert("__rona_span".into(), json!(true)); obj.insert("underline".into(), json!(true));
            }))
        }
        "strike" => {
            let v = eval_template_expr_value(raw_args.first()?, inputs)?;
            Some(wrap_styled_span(v, |obj| {
                obj.insert("__rona_span".into(), json!(true)); obj.insert("strikethrough".into(), json!(true));
            }))
        }
        "highlight" => {
            let v = eval_template_expr_value(raw_args.first()?, inputs)?;
            let color = raw_args
                .get(1)
                .and_then(|a| eval_template_expr_value(a, inputs))
                .map(|c| format_input_value(&c))
                .unwrap_or_else(|| "#FDE047".to_string());
            Some(wrap_styled_span(v, |obj| {
                obj.insert("__rona_span".into(), json!(true)); obj.insert("highlight".into(), json!(color));
            }))
        }
        "text_color" => {
            let v = eval_template_expr_value(raw_args.first()?, inputs)?;
            let color = eval_template_expr_value(raw_args.get(1)?, inputs)
                .map(|c| format_input_value(&c))?;
            Some(wrap_styled_span(v, |obj| {
                obj.insert("__rona_span".into(), json!(true)); obj.insert("color".into(), json!(color));
            }))
        }
        _ => None,
    }
}

fn is_span_array(v: &Value) -> bool {
    v.as_array().is_some_and(|arr| {
        !arr.is_empty()
            && arr
                .iter()
                .all(|item| item.as_object().is_some_and(|o| o.contains_key("text")))
    })
}

fn map_text_value(v: Value, f: impl Fn(&str) -> String) -> Value {
    if is_span_array(&v) {
        let mut arr = v.as_array().cloned().unwrap_or_default();
        for item in &mut arr {
            if let Some(obj) = item.as_object_mut() {
                if let Some(t) = obj.get("text").and_then(Value::as_str) {
                    obj.insert("text".into(), Value::String(f(t)));
                } else if let Some(st) = obj
                    .get("text")
                    .and_then(|tv| tv.as_object())
                    .filter(|o| o.get("type").and_then(Value::as_str) == Some("static"))
                    .and_then(|o| o.get("value"))
                    .and_then(Value::as_str)
                {
                    obj.insert("text".into(), json!({ "type": "static", "value": f(st) }));
                }
            }
        }
        Value::Array(arr)
    } else {
        Value::String(f(&format_input_value(&v)))
    }
}

fn wrap_styled_span(v: Value, style_fn: impl Fn(&mut serde_json::Map<String, Value>)) -> Value {
    if is_span_array(&v) {
        let mut arr = v.as_array().cloned().unwrap_or_default();
        for item in &mut arr {
            if let Some(obj) = item.as_object_mut() {
                style_fn(obj);
            }
        }
        Value::Array(arr)
    } else {
        let mut obj = serde_json::Map::new();
        obj.insert("text".into(), Value::String(format_input_value(&v)));
        style_fn(&mut obj);
        Value::Array(vec![Value::Object(obj)])
    }
}

fn concat_values(values: Vec<Value>) -> Value {
    let any_spans = values.iter().any(is_span_array);
    if !any_spans {
        let mut s = String::new();
        for v in values {
            s.push_str(&format_input_value(&v));
        }
        return Value::String(s);
    }
    let mut spans = Vec::new();
    for v in values {
        if is_span_array(&v) {
            if let Value::Array(arr) = v {
                spans.extend(arr);
            }
        } else {
            let text = format_input_value(&v);
            if !text.is_empty() {
                spans.push(json!({ "__rona_span": true, "text": text }));
            }
        }
    }
    Value::Array(spans)
}

fn to_title_case(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut cap_next = true;
    for ch in input.chars() {
        if ch.is_whitespace() || ch == '-' || ch == '_' {
            out.push(ch);
            cap_next = true;
        } else if cap_next {
            for up in ch.to_uppercase() {
                out.push(up);
            }
            cap_next = false;
        } else {
            for lo in ch.to_lowercase() {
                out.push(lo);
            }
        }
    }
    out
}

fn parse_string_literal(s: &str) -> Option<String> {
    let bytes = s.as_bytes();
    if bytes.len() >= 2 && ((bytes[0] == b'"' && *bytes.last()? == b'"') || (bytes[0] == b'\'' && *bytes.last()? == b'\'')) {
        let quote = bytes[0] as char;
        let inner = &s[1..s.len() - 1];
        let mut out = String::with_capacity(inner.len());
        let mut chars = inner.chars();
        while let Some(c) = chars.next() {
            if c == '\\' {
                match chars.next() {
                    Some('n') => out.push('\n'),
                    Some('t') => out.push('\t'),
                    Some('\\') => out.push('\\'),
                    Some(q) if q == quote => out.push(q),
                    Some(other) => {
                        out.push('\\');
                        out.push(other);
                    }
                    None => out.push('\\'),
                }
            } else if c == quote {
                return None;
            } else {
                out.push(c);
            }
        }
        return Some(out);
    }
    None
}

fn split_top_level(s: &str, sep: char) -> Vec<&str> {
    let mut out = Vec::new();
    let mut depth = 0usize;
    let mut in_quote: Option<char> = None;
    let mut escaped = false;
    let mut start = 0usize;
    for (idx, ch) in s.char_indices() {
        if escaped {
            escaped = false;
            continue;
        }
        if let Some(q) = in_quote {
            if ch == '\\' {
                escaped = true;
            } else if ch == q {
                in_quote = None;
            }
            continue;
        }
        match ch {
            '"' | '\'' => in_quote = Some(ch),
            '(' | '[' | '{' => depth += 1,
            ')' | ']' | '}' => depth = depth.saturating_sub(1),
            c if c == sep && depth == 0 => {
                out.push(&s[start..idx]);
                start = idx + ch.len_utf8();
            }
            _ => {}
        }
    }
    out.push(&s[start..]);
    out
}
