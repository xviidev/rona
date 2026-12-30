use boa_engine::object::ObjectInitializer;
use boa_engine::{js_string, Context, JsArgs, JsError, JsNativeError, JsResult, JsValue, NativeFunction};
use chrono::{Datelike, NaiveDate, NaiveDateTime, Timelike};
use rona_core::{apply_easing, format_rgba_hex, lerp_hex_color, EasingKind, TextTransform};
use serde_json::{json, Value};

use crate::host::{snapshot_node_proxy_for_console, with_bridge_mut};

pub(crate) fn js_to_json(val: &JsValue, ctx: &mut Context) -> JsResult<Value> {
    js_to_json_depth(val, ctx, 0)
}

fn js_to_json_depth(val: &JsValue, ctx: &mut Context, depth: usize) -> JsResult<Value> {
    if depth > 64 {
        return Ok(Value::Null);
    }
    if val.is_undefined() || val.is_null() {
        return Ok(Value::Null);
    }
    if let Some(b) = val.as_boolean() {
        return Ok(Value::Bool(b));
    }
    if let Some(n) = val.as_number() {
        if n.is_finite()
            && n.fract() == 0.0
            && (n != 0.0 || !n.is_sign_negative())
            && n >= (i64::MIN as f64)
            && n <= (i64::MAX as f64)
        {
            return Ok(Value::Number(serde_json::Number::from(n as i64)));
        }
        return Ok(serde_json::Number::from_f64(n)
            .map(Value::Number)
            .unwrap_or(Value::Null));
    }
    if let Some(s) = val.as_string() {
        return Ok(Value::String(s.to_std_string_escaped()));
    }
    if let Some(obj) = val.as_object() {
        if obj.is_callable() {
            return Ok(Value::Null);
        }
        if obj.is_array() {
            let len = obj.get(js_string!("length"), ctx)?.to_number(ctx)? as usize;
            let mut arr = Vec::with_capacity(len.min(1024));
            for i in 0..len {
                let item = obj.get(i, ctx)?;
                arr.push(js_to_json_depth(&item, ctx, depth + 1)?);
            }
            return Ok(Value::Array(arr));
        }
        let keys = obj.own_property_keys(ctx)?;
        let mut map = serde_json::Map::new();
        for key in keys {
            let key_str = match &key {
                boa_engine::property::PropertyKey::String(s) => s.to_std_string_escaped(),
                boa_engine::property::PropertyKey::Index(i) => i.get().to_string(),
                boa_engine::property::PropertyKey::Symbol(_) => continue,
            };
            let v = obj.get(key, ctx)?;
            if v.is_undefined() || v.is_callable() {
                continue;
            }
            map.insert(key_str, js_to_json_depth(&v, ctx, depth + 1)?);
        }
        return Ok(Value::Object(map));
    }
    Ok(Value::Null)
}

pub(crate) fn json_to_js(val: &Value, ctx: &mut Context) -> JsResult<JsValue> {
    JsValue::from_json(val, ctx)
}

fn js_to_console_json(val: &JsValue, ctx: &mut Context, depth: usize) -> Value {
    if depth > 8 {
        return Value::String("…".into());
    }
    if val.is_undefined() {
        return Value::String("undefined".into());
    }
    if val.is_null() {
        return Value::Null;
    }
    if let Some(b) = val.as_boolean() {
        return Value::Bool(b);
    }
    if let Some(n) = val.as_number() {
        if n.is_finite()
            && n.fract() == 0.0
            && (n != 0.0 || !n.is_sign_negative())
            && n >= (i64::MIN as f64)
            && n <= (i64::MAX as f64)
        {
            return Value::Number(serde_json::Number::from(n as i64));
        }
        return serde_json::Number::from_f64(n)
            .map(Value::Number)
            .unwrap_or_else(|| Value::String(n.to_string()));
    }
    if let Some(s) = val.as_string() {
        return Value::String(s.to_std_string_escaped());
    }
    if let Some(obj) = val.as_object() {
        if let Some(node_snap) = snapshot_node_proxy_for_console(obj, ctx) {
            return node_snap;
        }
        if obj.is_callable() {
            return Value::String("[Function]".into());
        }
        if obj.is_array() {
            let len = obj
                .get(js_string!("length"), ctx)
                .ok()
                .and_then(|v| v.to_number(ctx).ok())
                .unwrap_or(0.0) as usize;
            let mut arr = Vec::with_capacity(len.min(64));
            for i in 0..len.min(64) {
                if let Ok(item) = obj.get(i, ctx) {
                    arr.push(js_to_console_json(&item, ctx, depth + 1));
                }
            }
            return Value::Array(arr);
        }
        if let Ok(keys) = obj.own_property_keys(ctx) {
            let mut map = serde_json::Map::new();
            for key in keys.into_iter().take(64) {
                let key_str = match &key {
                    boa_engine::property::PropertyKey::String(s) => s.to_std_string_escaped(),
                    boa_engine::property::PropertyKey::Index(i) => i.get().to_string(),
                    boa_engine::property::PropertyKey::Symbol(_) => continue,
                };
                if key_str.starts_with("__evetry_") {
                    continue;
                }
                if let Ok(v) = obj.get(key, ctx) {
                    if v.is_callable() {
                        continue;
                    }
                    map.insert(key_str, js_to_console_json(&v, ctx, depth + 1));
                }
            }
            return Value::Object(map);
        }
    }
    Value::Null
}

fn format_js_arg(val: &JsValue, ctx: &mut Context) -> String {
    if val.is_undefined() {
        return "undefined".to_string();
    }
    if val.is_null() {
        return "null".to_string();
    }
    if let Some(b) = val.as_boolean() {
        return b.to_string();
    }
    if let Some(n) = val.as_number() {
        return if n.fract() == 0.0 && n.abs() < 1e15 {
            format!("{}", n as i64)
        } else {
            n.to_string()
        };
    }
    if let Some(s) = val.as_string() {
        return s.to_std_string_escaped();
    }
    let json_val = js_to_console_json(val, ctx, 0);
    serde_json::to_string(&json_val).unwrap_or_else(|_| {
        val.to_string(ctx)
            .map(|s| s.to_std_string_escaped())
            .unwrap_or_default()
    })
}

fn log_args(_this: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let parts: Vec<String> = args.iter().map(|a| format_js_arg(a, ctx)).collect();
    let line = parts.join(" ");
    let _ = with_bridge_mut(ctx, |b| {
        b.logs.push(line);
        Ok(())
    });
    Ok(JsValue::undefined())
}

fn num_arg(args: &[JsValue], idx: usize, ctx: &mut Context) -> JsResult<f64> {
    args.get_or_undefined(idx).to_number(ctx)
}

fn opt_num_arg(args: &[JsValue], idx: usize, ctx: &mut Context) -> JsResult<Option<f64>> {
    let v = args.get_or_undefined(idx);
    if v.is_undefined() || v.is_null() {
        Ok(None)
    } else {
        Ok(Some(v.to_number(ctx)?))
    }
}

fn str_arg(args: &[JsValue], idx: usize, ctx: &mut Context) -> JsResult<String> {
    Ok(args
        .get_or_undefined(idx)
        .to_string(ctx)?
        .to_std_string_escaped())
}

fn eval_spring(t: f64, stiffness: f64, damping: f64, mass: f64) -> f64 {
    let t = t.clamp(0.0, 1.0);
    if t <= 0.0 {
        return 0.0;
    }
    if t >= 1.0 {
        return 1.0;
    }
    let omega = (stiffness / mass.max(0.01)).sqrt();
    let zeta = (damping / (2.0 * (stiffness * mass.max(0.01)).sqrt())).clamp(0.05, 2.0);
    let time = t * 1.5;
    if zeta < 1.0 {
        let wd = omega * (1.0 - zeta * zeta).sqrt();
        1.0 - (-zeta * omega * time).exp()
            * ((wd * time).cos() + (zeta * omega / wd) * (wd * time).sin())
    } else {
        1.0 - (-omega * time).exp() * (1.0 + omega * time)
    }
}

fn fn_clamp(_: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let v = num_arg(args, 0, ctx)?;
    let lo = num_arg(args, 1, ctx)?;
    let hi = num_arg(args, 2, ctx)?;
    let (a, b) = if lo <= hi { (lo, hi) } else { (hi, lo) };
    Ok(JsValue::from(v.clamp(a, b)))
}

fn fn_lerp(_: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let a = num_arg(args, 0, ctx)?;
    let b = num_arg(args, 1, ctx)?;
    let t = num_arg(args, 2, ctx)?;
    Ok(JsValue::from(a + (b - a) * t))
}

fn fn_remap(_: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let v = num_arg(args, 0, ctx)?;
    let in_min = num_arg(args, 1, ctx)?;
    let in_max = num_arg(args, 2, ctx)?;
    let out_min = num_arg(args, 3, ctx)?;
    let out_max = num_arg(args, 4, ctx)?;
    let span = in_max - in_min;
    let ratio = if span.abs() < 1e-12 {
        0.0
    } else {
        (v - in_min) / span
    };
    Ok(JsValue::from(out_min + (out_max - out_min) * ratio))
}

fn fn_ease(_: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let t = num_arg(args, 0, ctx)?.clamp(0.0, 1.0) as f32;
    let kind_val = js_to_json(args.get_or_undefined(1), ctx)?;
    let easing = if kind_val.is_null() {
        rona_base::presets::easing::ease_in_out_cubic()
    } else if let Some(s) = kind_val.as_str() {
        rona_base::presets::easing::resolve(s)
            .or_else(|| serde_json::from_value::<EasingKind>(Value::String(s.to_string())).ok())
            .unwrap_or_else(rona_base::presets::easing::ease_in_out_cubic)
    } else {
        serde_json::from_value::<EasingKind>(kind_val)
            .unwrap_or_else(|_| rona_base::presets::easing::ease_in_out_cubic())
    };
    Ok(JsValue::from(f64::from(apply_easing(t, &easing))))
}

fn fn_bezier(_: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let t = num_arg(args, 0, ctx)?.clamp(0.0, 1.0) as f32;
    let x1 = num_arg(args, 1, ctx)? as f32;
    let y1 = num_arg(args, 2, ctx)? as f32;
    let x2 = num_arg(args, 3, ctx)? as f32;
    let y2 = num_arg(args, 4, ctx)? as f32;
    Ok(JsValue::from(f64::from(apply_easing(
        t,
        &EasingKind::CubicBezier([x1, y1, x2, y2]),
    ))))
}

fn fn_spring(_: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let t = num_arg(args, 0, ctx)?;
    let stiffness = opt_num_arg(args, 1, ctx)?.unwrap_or(180.0);
    let damping = opt_num_arg(args, 2, ctx)?.unwrap_or(14.0);
    let mass = opt_num_arg(args, 3, ctx)?.unwrap_or(1.0);
    Ok(JsValue::from(eval_spring(t, stiffness, damping, mass)))
}

fn fn_steps(_: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let t = num_arg(args, 0, ctx)?.clamp(0.0, 1.0) as f32;
    let count = opt_num_arg(args, 1, ctx)?.unwrap_or(4.0).max(1.0) as u32;
    let jump_start = args
        .get_or_undefined(2)
        .as_boolean()
        .unwrap_or(false);
    Ok(JsValue::from(f64::from(apply_easing(
        t,
        &EasingKind::Steps { count, jump_start },
    ))))
}

fn fn_ease_in(_: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let t = num_arg(args, 0, ctx)?.clamp(0.0, 1.0) as f32;
    Ok(JsValue::from(f64::from(apply_easing(
        t,
        &rona_base::presets::easing::ease_in_cubic(),
    ))))
}

fn fn_ease_out(_: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let t = num_arg(args, 0, ctx)?.clamp(0.0, 1.0) as f32;
    Ok(JsValue::from(f64::from(apply_easing(
        t,
        &rona_base::presets::easing::ease_out_cubic(),
    ))))
}

fn fn_ease_in_out(_: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let t = num_arg(args, 0, ctx)?.clamp(0.0, 1.0) as f32;
    Ok(JsValue::from(f64::from(apply_easing(
        t,
        &rona_base::presets::easing::ease_in_out_cubic(),
    ))))
}

fn fn_len(_: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let v = js_to_json(args.get_or_undefined(0), ctx)?;
    let n = match v {
        Value::String(s) => s.chars().count(),
        Value::Array(a) => a.len(),
        Value::Object(m) => m.len(),
        _ => 0,
    };
    Ok(JsValue::from(n as f64))
}

fn fn_upper(_: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    Ok(JsValue::from(js_string!(str_arg(args, 0, ctx)?.to_uppercase())))
}

fn fn_lower(_: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    Ok(JsValue::from(js_string!(str_arg(args, 0, ctx)?.to_lowercase())))
}

fn fn_title(_: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let s = str_arg(args, 0, ctx)?;
    Ok(JsValue::from(js_string!(TextTransform::TitleCase.apply(&s))))
}

fn fn_trim(_: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    Ok(JsValue::from(js_string!(str_arg(args, 0, ctx)?.trim())))
}

fn fn_replace(_: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let s = str_arg(args, 0, ctx)?;
    let from = str_arg(args, 1, ctx)?;
    let to = str_arg(args, 2, ctx)?;
    Ok(JsValue::from(js_string!(s.replace(&from, &to))))
}

fn fn_contains(_: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let col = js_to_json(args.get_or_undefined(0), ctx)?;
    let needle = js_to_json(args.get_or_undefined(1), ctx)?;
    let hit = match col {
        Value::String(s) => needle.as_str().is_some_and(|sub| s.contains(sub)),
        Value::Array(arr) => arr.contains(&needle),
        Value::Object(map) => needle.as_str().is_some_and(|k| map.contains_key(k)),
        _ => false,
    };
    Ok(JsValue::from(hit))
}

fn fn_join(_: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let arr = js_to_json(args.get_or_undefined(0), ctx)?;
    let sep = if args.get_or_undefined(1).is_undefined() {
        ", ".to_string()
    } else {
        str_arg(args, 1, ctx)?
    };
    let items: Vec<String> = arr
        .as_array()
        .map(|a| {
            a.iter()
                .map(|v| match v {
                    Value::String(s) => s.clone(),
                    other => other.to_string(),
                })
                .collect()
        })
        .unwrap_or_default();
    Ok(JsValue::from(js_string!(items.join(&sep))))
}

fn fn_keys(_: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let v = js_to_json(args.get_or_undefined(0), ctx)?;
    let keys: Vec<Value> = v
        .as_object()
        .map(|m| m.keys().cloned().map(Value::String).collect())
        .unwrap_or_default();
    json_to_js(&Value::Array(keys), ctx)
}

fn fn_values(_: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let v = js_to_json(args.get_or_undefined(0), ctx)?;
    let vals: Vec<Value> = v
        .as_object()
        .map(|m| m.values().cloned().collect())
        .unwrap_or_default();
    json_to_js(&Value::Array(vals), ctx)
}

fn format_number_str(n: f64, decimals: usize, thousand_sep: &str, decimal_sep: &str) -> String {
    if !n.is_finite() {
        return "0".to_string();
    }
    let neg = n < 0.0;
    let fixed = format!("{:.prec$}", n.abs(), prec = decimals);
    let mut parts = fixed.splitn(2, '.');
    let int_part = parts.next().unwrap_or("0");
    let frac_part = parts.next();

    let mut grouped = String::with_capacity(int_part.len() + 8);
    for (idx, ch) in int_part.chars().rev().enumerate() {
        if idx > 0 && idx % 3 == 0 && !thousand_sep.is_empty() {
            for sep_ch in thousand_sep.chars().rev() {
                grouped.push(sep_ch);
            }
        }
        grouped.push(ch);
    }
    let int_out: String = grouped.chars().rev().collect();
    let mut out = if neg { format!("-{int_out}") } else { int_out };
    if let Some(frac) = frac_part {
        if decimals > 0 {
            out.push_str(decimal_sep);
            out.push_str(frac);
        }
    }
    out
}

fn fn_format_num(_: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let n = num_arg(args, 0, ctx)?;
    let mut decimals = 0usize;
    let mut thousand_sep = ".".to_string();
    let mut decimal_sep = ",".to_string();

    let a1 = args.get_or_undefined(1);
    if !a1.is_undefined() && !a1.is_null() {
        if let Some(s) = a1.as_string() {
            thousand_sep = s.to_std_string_escaped();
            if thousand_sep == "," {
                decimal_sep = ".".to_string();
            }
            if !args.get_or_undefined(2).is_undefined() {
                decimal_sep = str_arg(args, 2, ctx)?;
            }
            if let Some(d) = opt_num_arg(args, 3, ctx)? {
                decimals = d.clamp(0.0, 12.0) as usize;
            }
        } else {
            decimals = a1.to_number(ctx)?.clamp(0.0, 12.0) as usize;
            if !args.get_or_undefined(2).is_undefined() {
                thousand_sep = str_arg(args, 2, ctx)?;
                if thousand_sep == "," {
                    decimal_sep = ".".to_string();
                }
            }
            if !args.get_or_undefined(3).is_undefined() {
                decimal_sep = str_arg(args, 3, ctx)?;
            }
        }
    }

    Ok(JsValue::from(js_string!(format_number_str(
        n,
        decimals,
        &thousand_sep,
        &decimal_sep
    ))))
}

fn fn_str(_: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    Ok(JsValue::from(js_string!(format_js_arg(args.get_or_undefined(0), ctx))))
}

fn fn_num(_: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let v = args.get_or_undefined(0);
    if let Some(s) = v.as_string() {
        let parsed = s.to_std_string_escaped().trim().parse::<f64>().unwrap_or(0.0);
        return Ok(JsValue::from(parsed));
    }
    Ok(JsValue::from(v.to_number(ctx).unwrap_or(0.0)))
}

fn fn_bool(_: &JsValue, args: &[JsValue], _ctx: &mut Context) -> JsResult<JsValue> {
    Ok(JsValue::from(args.get_or_undefined(0).to_boolean()))
}

fn fn_type_of(_: &JsValue, args: &[JsValue], _ctx: &mut Context) -> JsResult<JsValue> {
    let v = args.get_or_undefined(0);
    let ty = if v.is_null() {
        "null"
    } else if v.is_undefined() {
        "undefined"
    } else if v.is_boolean() {
        "boolean"
    } else if v.is_number() {
        "number"
    } else if v.is_string() {
        "string"
    } else if v.as_object().is_some_and(|o| o.is_array()) {
        "list"
    } else if v.is_callable() {
        "function"
    } else {
        "map"
    };
    Ok(JsValue::from(js_string!(ty)))
}

fn fn_rgba(_: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let r = (num_arg(args, 0, ctx)?.clamp(0.0, 255.0)).round() as u8;
    let g = (num_arg(args, 1, ctx)?.clamp(0.0, 255.0)).round() as u8;
    let b = (num_arg(args, 2, ctx)?.clamp(0.0, 255.0)).round() as u8;
    let a = if args.get_or_undefined(3).is_undefined() {
        255u8
    } else {
        let av = num_arg(args, 3, ctx)?;
        if av <= 1.0 {
            (av.clamp(0.0, 1.0) * 255.0).round() as u8
        } else {
            av.clamp(0.0, 255.0).round() as u8
        }
    };
    Ok(JsValue::from(js_string!(format_rgba_hex([r, g, b, a]))))
}

fn fn_mix_color(_: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let c1 = str_arg(args, 0, ctx)?;
    let c2 = str_arg(args, 1, ctx)?;
    let t = num_arg(args, 2, ctx)?.clamp(0.0, 1.0) as f32;
    Ok(JsValue::from(js_string!(lerp_hex_color(&c1, &c2, t))))
}

fn make_rich_span(
    text_or_obj: Value,
    mut patch: serde_json::Map<String, Value>,
) -> Value {
    let mut base = match text_or_obj {
        Value::Object(m) => m,
        Value::String(s) => {
            let mut m = serde_json::Map::new();
            m.insert("text".to_string(), Value::String(s));
            m
        }
        other => {
            let mut m = serde_json::Map::new();
            m.insert("text".to_string(), Value::String(other.to_string()));
            m
        }
    };
    base.append(&mut patch);
    Value::Object(base)
}

fn fn_bold(_: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let v = js_to_json(args.get_or_undefined(0), ctx)?;
    let mut p = serde_json::Map::new();
    p.insert("bold".to_string(), Value::Bool(true));
    json_to_js(&make_rich_span(v, p), ctx)
}

fn fn_italic(_: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let v = js_to_json(args.get_or_undefined(0), ctx)?;
    let mut p = serde_json::Map::new();
    p.insert("italic".to_string(), Value::Bool(true));
    json_to_js(&make_rich_span(v, p), ctx)
}

fn fn_underline(_: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let v = js_to_json(args.get_or_undefined(0), ctx)?;
    let mut p = serde_json::Map::new();
    p.insert("underline".to_string(), Value::Bool(true));
    json_to_js(&make_rich_span(v, p), ctx)
}

fn fn_strike(_: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let v = js_to_json(args.get_or_undefined(0), ctx)?;
    let mut p = serde_json::Map::new();
    p.insert("strike".to_string(), Value::Bool(true));
    json_to_js(&make_rich_span(v, p), ctx)
}

fn fn_text_color(_: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let v = js_to_json(args.get_or_undefined(0), ctx)?;
    let hex = str_arg(args, 1, ctx)?;
    let mut p = serde_json::Map::new();
    p.insert("color".to_string(), Value::String(hex));
    json_to_js(&make_rich_span(v, p), ctx)
}

fn fn_highlight(_: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let v = js_to_json(args.get_or_undefined(0), ctx)?;
    let hex = str_arg(args, 1, ctx)?;
    let mut p = serde_json::Map::new();
    p.insert("highlight".to_string(), Value::String(hex));
    json_to_js(&make_rich_span(v, p), ctx)
}

fn fn_span(_: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let v = js_to_json(args.get_or_undefined(0), ctx)?;
    let opts = js_to_json(args.get_or_undefined(1), ctx)?;
    let patch = opts.as_object().cloned().unwrap_or_default();
    json_to_js(&make_rich_span(v, patch), ctx)
}

/// Waktu referensi deterministik (`2026-01-01 00:00:00` + `eval_ctx.time`, atau override `inputs.__now_iso`)
/// agar `now()` dan `format_date()` menghasilkan frame identik di preview, scrubbing, dan ekspor.
fn deterministic_datetime_from_ctx(ctx: &Context) -> NaiveDateTime {
    let base = NaiveDate::from_ymd_opt(2026, 1, 1)
        .and_then(|d| d.and_hms_opt(0, 0, 0))
        .expect("valid epoch");
    crate::host::with_bridge(ctx, |b| {
        if let Some(iso) = b.eval_ctx.inputs.get("__now_iso").and_then(Value::as_str) {
            if let Ok(parsed) = parse_naive_datetime(iso) {
                return Ok(parsed);
            }
        }
        let ms = if b.eval_ctx.time.is_finite() {
            (b.eval_ctx.time * 1000.0).round() as i64
        } else {
            0
        };
        Ok(base + chrono::TimeDelta::milliseconds(ms))
    })
    .unwrap_or(base)
}

fn fn_now(_: &JsValue, _args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let now = deterministic_datetime_from_ctx(ctx);
    json_to_js(
        &json!({
            "year": now.year(),
            "month": now.month(),
            "day": now.day(),
            "hour": now.hour(),
            "minute": now.minute(),
            "second": now.second(),
            "weekday": now.weekday().num_days_from_monday() + 1,
            "iso": now.format("%Y-%m-%d %H:%M:%S").to_string(),
        }),
        ctx,
    )
}

fn parse_naive_datetime(s: &str) -> Result<NaiveDateTime, JsError> {
    let s = s.trim();
    if let Ok(dt) = NaiveDateTime::parse_from_str(s, "%Y-%m-%d %H:%M:%S") {
        return Ok(dt);
    }
    if let Ok(dt) = NaiveDateTime::parse_from_str(s, "%Y-%m-%d %H:%M") {
        return Ok(dt);
    }
    if let Ok(dt) = NaiveDateTime::parse_from_str(s, "%Y-%m-%dT%H:%M:%S") {
        return Ok(dt);
    }
    if let Ok(d) = NaiveDate::parse_from_str(s, "%Y-%m-%d") {
        return Ok(d.and_hms_opt(0, 0, 0).expect("valid midnight"));
    }
    Err(JsNativeError::error()
        .with_message(format!("Format tanggal tidak valid: '{s}'"))
        .into())
}

fn fn_format_date(_: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let dt = if args.get_or_undefined(0).is_string() {
        parse_naive_datetime(&str_arg(args, 0, ctx)?)?
    } else if let Some(obj) = js_to_json(args.get_or_undefined(0), ctx)?.as_object() {
        if let Some(iso) = obj.get("iso").and_then(Value::as_str) {
            parse_naive_datetime(iso)?
        } else {
            let y = obj.get("year").and_then(Value::as_i64).unwrap_or(2026) as i32;
            let m = obj.get("month").and_then(Value::as_u64).unwrap_or(1) as u32;
            let d = obj.get("day").and_then(Value::as_u64).unwrap_or(1) as u32;
            let h = obj.get("hour").and_then(Value::as_u64).unwrap_or(0) as u32;
            let min = obj.get("minute").and_then(Value::as_u64).unwrap_or(0) as u32;
            let sec = obj.get("second").and_then(Value::as_u64).unwrap_or(0) as u32;
            NaiveDate::from_ymd_opt(y, m, d)
                .and_then(|nd| nd.and_hms_opt(h, min, sec))
                .ok_or_else(|| JsNativeError::error().with_message("Tanggal tidak valid"))?
        }
    } else {
        deterministic_datetime_from_ctx(ctx)
    };

    let fmt = if args.get_or_undefined(1).is_undefined() || args.get_or_undefined(1).is_null() {
        "DD MMMM YYYY".to_string()
    } else {
        str_arg(args, 1, ctx)?
    };
    let custom = js_to_json(args.get_or_undefined(2), ctx)?;

    const EN_MONTHS: [&str; 12] = [
        "January", "February", "March", "April", "May", "June",
        "July", "August", "September", "October", "November", "December",
    ];
    const EN_MONTHS_SHORT: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun",
        "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    const EN_DAYS: [&str; 7] = [
        "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday",
    ];
    const EN_DAYS_SHORT: [&str; 7] = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];

    let m_idx = (dt.month0() as usize).min(11);
    let d_idx = (dt.weekday().num_days_from_monday() as usize).min(6);

    let month_full = custom
        .get("months")
        .and_then(Value::as_array)
        .and_then(|a| a.get(m_idx))
        .and_then(Value::as_str)
        .unwrap_or(EN_MONTHS[m_idx]);
    let month_short = custom
        .get("short")
        .and_then(|s| s.get("months"))
        .and_then(Value::as_array)
        .and_then(|a| a.get(m_idx))
        .and_then(Value::as_str)
        .unwrap_or(EN_MONTHS_SHORT[m_idx]);
    let day_full = custom
        .get("days")
        .and_then(Value::as_array)
        .and_then(|a| a.get(d_idx))
        .and_then(Value::as_str)
        .unwrap_or(EN_DAYS[d_idx]);
    let day_short = custom
        .get("short")
        .and_then(|s| s.get("days"))
        .and_then(Value::as_array)
        .and_then(|a| a.get(d_idx))
        .and_then(Value::as_str)
        .unwrap_or(EN_DAYS_SHORT[d_idx]);

    let mut out = String::with_capacity(fmt.len() + 16);
    let mut rest = fmt.as_str();
    while !rest.is_empty() {
        let token = [
            ("YYYY", format!("{:04}", dt.year())),
            ("MMMM", month_full.to_string()),
            ("MMM", month_short.to_string()),
            ("MM", format!("{:02}", dt.month())),
            ("DDDD", day_full.to_string()),
            ("DDD", day_short.to_string()),
            ("DD", format!("{:02}", dt.day())),
            ("HH", format!("{:02}", dt.hour())),
            ("mm", format!("{:02}", dt.minute())),
            ("ss", format!("{:02}", dt.second())),
        ]
        .into_iter()
        .find(|(pat, _)| rest.starts_with(pat));

        if let Some((pat, rep)) = token {
            out.push_str(&rep);
            rest = &rest[pat.len()..];
        } else if let Some(ch) = rest.chars().next() {
            out.push(ch);
            rest = &rest[ch.len_utf8()..];
        }
    }

    Ok(JsValue::from(js_string!(out)))
}

fn fn_format_time(_: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let total = num_arg(args, 0, ctx)?.max(0.0).round() as u64;
    let h = total / 3600;
    let m = (total % 3600) / 60;
    let s = total % 60;
    let out = if h > 0 {
        format!("{h:02}:{m:02}:{s:02}")
    } else {
        format!("{m:02}:{s:02}")
    };
    Ok(JsValue::from(js_string!(out)))
}

fn math_unary(
    args: &[JsValue],
    ctx: &mut Context,
    op: impl FnOnce(f64) -> f64,
) -> JsResult<JsValue> {
    Ok(JsValue::from(op(num_arg(args, 0, ctx)?)))
}

fn math_binary(
    args: &[JsValue],
    ctx: &mut Context,
    op: impl FnOnce(f64, f64) -> f64,
) -> JsResult<JsValue> {
    Ok(JsValue::from(op(num_arg(args, 0, ctx)?, num_arg(args, 1, ctx)?)))
}


fn hash_u64(mut x: u64) -> u64 {
    x = x.wrapping_add(0x9e3779b97f4a7c15);
    x = (x ^ (x >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94d049bb133111eb);
    x ^ (x >> 31)
}

fn rand_01(seed: i64) -> f64 {
    let h = hash_u64(seed as u64);
    (h >> 11) as f64 / ((1u64 << 53) as f64)
}

fn fn_rand(_: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let seed = if let Some(a) = args.first() {
        if let Some(s) = a.as_string() {
            let mut h: u64 = 0xcbf29ce484222325;
            for b in s.to_std_string_escaped().as_bytes() {
                h ^= u64::from(*b);
                h = h.wrapping_mul(0x100000001b3);
            }
            h as i64
        } else {
            a.to_number(ctx).unwrap_or(0.0).to_bits() as i64
        }
    } else {
        0
    };
    Ok(JsValue::from(rand_01(seed)))
}

fn value_noise_1d(x: f64) -> f64 {
    let i = x.floor() as i64;
    let f = x - x.floor();
    let u = f * f * (3.0 - 2.0 * f);
    let a = rand_01(i) * 2.0 - 1.0;
    let b = rand_01(i.wrapping_add(1)) * 2.0 - 1.0;
    a + (b - a) * u
}

fn value_noise_2d(x: f64, y: f64) -> f64 {
    let ix = x.floor() as i64;
    let iy = y.floor() as i64;
    let fx = x - x.floor();
    let fy = y - y.floor();
    let ux = fx * fx * (3.0 - 2.0 * fx);
    let uy = fy * fy * (3.0 - 2.0 * fy);
    let h2 = |px: i64, py: i64| -> f64 {
        let k = (px as u64).wrapping_mul(374761393).wrapping_add((py as u64).wrapping_mul(668265263));
        rand_01(k as i64) * 2.0 - 1.0
    };
    let a = h2(ix, iy);
    let b = h2(ix + 1, iy);
    let c = h2(ix, iy + 1);
    let d = h2(ix + 1, iy + 1);
    let ab = a + (b - a) * ux;
    let cd = c + (d - c) * ux;
    ab + (cd - ab) * uy
}

fn fn_noise(_: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let x = num_arg(args, 0, ctx)?;
    let out = if args.len() >= 2 && !args[1].is_undefined() {
        let y = num_arg(args, 1, ctx)?;
        value_noise_2d(x, y)
    } else {
        value_noise_1d(x)
    };
    Ok(JsValue::from(out))
}

pub(crate) fn register_helpers(ctx: &mut Context) -> JsResult<()> {
    ctx.register_global_property(
        js_string!("pi"),
        std::f64::consts::PI,
        boa_engine::property::Attribute::READONLY,
    )?;

    let console_obj = ObjectInitializer::new(ctx)
        .function(NativeFunction::from_fn_ptr(log_args), js_string!("log"), 0)
        .function(NativeFunction::from_fn_ptr(log_args), js_string!("info"), 0)
        .function(NativeFunction::from_fn_ptr(log_args), js_string!("warn"), 0)
        .build();
    ctx.register_global_property(
        js_string!("console"),
        console_obj,
        boa_engine::property::Attribute::all(),
    )?;

    let fns: [(&str, NativeFunction, usize); 39] = [
        ("print", NativeFunction::from_fn_ptr(log_args), 0),
        ("sin", NativeFunction::from_fn_ptr(|_, a, c| math_unary(a, c, f64::sin)), 1),
        ("cos", NativeFunction::from_fn_ptr(|_, a, c| math_unary(a, c, f64::cos)), 1),
        ("tan", NativeFunction::from_fn_ptr(|_, a, c| math_unary(a, c, f64::tan)), 1),
        ("abs", NativeFunction::from_fn_ptr(|_, a, c| math_unary(a, c, f64::abs)), 1),
        ("sqrt", NativeFunction::from_fn_ptr(|_, a, c| math_unary(a, c, f64::sqrt)), 1),
        ("floor", NativeFunction::from_fn_ptr(|_, a, c| math_unary(a, c, f64::floor)), 1),
        ("ceil", NativeFunction::from_fn_ptr(|_, a, c| math_unary(a, c, f64::ceil)), 1),
        ("round", NativeFunction::from_fn_ptr(|_, a, c| math_unary(a, c, f64::round)), 1),
        ("pow", NativeFunction::from_fn_ptr(|_, a, c| math_binary(a, c, f64::powf)), 2),
        ("min", NativeFunction::from_fn_ptr(|_, a, c| math_binary(a, c, f64::min)), 2),
        ("max", NativeFunction::from_fn_ptr(|_, a, c| math_binary(a, c, f64::max)), 2),
        ("clamp", NativeFunction::from_fn_ptr(fn_clamp), 3),
        ("lerp", NativeFunction::from_fn_ptr(fn_lerp), 3),
        ("remap", NativeFunction::from_fn_ptr(fn_remap), 5),
        ("ease", NativeFunction::from_fn_ptr(fn_ease), 2),
        ("bezier", NativeFunction::from_fn_ptr(fn_bezier), 5),
        ("spring", NativeFunction::from_fn_ptr(fn_spring), 4),
        ("steps", NativeFunction::from_fn_ptr(fn_steps), 3),
        ("ease_in", NativeFunction::from_fn_ptr(fn_ease_in), 1),
        ("ease_out", NativeFunction::from_fn_ptr(fn_ease_out), 1),
        ("ease_in_out", NativeFunction::from_fn_ptr(fn_ease_in_out), 1),
        ("len", NativeFunction::from_fn_ptr(fn_len), 1),
        ("upper", NativeFunction::from_fn_ptr(fn_upper), 1),
        ("lower", NativeFunction::from_fn_ptr(fn_lower), 1),
        ("title", NativeFunction::from_fn_ptr(fn_title), 1),
        ("trim", NativeFunction::from_fn_ptr(fn_trim), 1),
        ("replace", NativeFunction::from_fn_ptr(fn_replace), 3),
        ("contains", NativeFunction::from_fn_ptr(fn_contains), 2),
        ("join", NativeFunction::from_fn_ptr(fn_join), 2),
        ("keys", NativeFunction::from_fn_ptr(fn_keys), 1),
        ("values", NativeFunction::from_fn_ptr(fn_values), 1),
        ("format_num", NativeFunction::from_fn_ptr(fn_format_num), 4),
        ("str", NativeFunction::from_fn_ptr(fn_str), 1),
        ("num", NativeFunction::from_fn_ptr(fn_num), 1),
        ("bool", NativeFunction::from_fn_ptr(fn_bool), 1),
        ("type_of", NativeFunction::from_fn_ptr(fn_type_of), 1),
        ("rgb", NativeFunction::from_fn_ptr(fn_rgba), 3),
        ("rgba", NativeFunction::from_fn_ptr(fn_rgba), 4),
    ];

    for (name, func, len) in fns {
        ctx.register_global_builtin_callable(js_string!(name), len, func)?;
    }

    let extra_fns: [(&str, NativeFunction, usize); 11] = [
        ("mix_color", NativeFunction::from_fn_ptr(fn_mix_color), 3),
        ("bold", NativeFunction::from_fn_ptr(fn_bold), 1),
        ("italic", NativeFunction::from_fn_ptr(fn_italic), 1),
        ("underline", NativeFunction::from_fn_ptr(fn_underline), 1),
        ("strike", NativeFunction::from_fn_ptr(fn_strike), 1),
        ("text_color", NativeFunction::from_fn_ptr(fn_text_color), 2),
        ("highlight", NativeFunction::from_fn_ptr(fn_highlight), 2),
        ("span", NativeFunction::from_fn_ptr(fn_span), 2),
        ("now", NativeFunction::from_fn_ptr(fn_now), 0),
        ("format_date", NativeFunction::from_fn_ptr(fn_format_date), 3),
        ("format_time", NativeFunction::from_fn_ptr(fn_format_time), 1),
    ];

    for (name, func, len) in extra_fns {
        ctx.register_global_builtin_callable(js_string!(name), len, func)?;
    }

    // Helper deterministik untuk animasi & procedural generation
    ctx.register_global_builtin_callable(
        js_string!("rand"),
        1,
        NativeFunction::from_fn_ptr(fn_rand),
    )?;
    ctx.register_global_builtin_callable(
        js_string!("noise"),
        2,
        NativeFunction::from_fn_ptr(fn_noise),
    )?;

    // Pasang properti easing cepat pada fungsi global `ease` (`ease.outCubic`, `ease.outBack`, dll.)
    if let Ok(ease_val) = ctx.global_object().get(js_string!("ease"), ctx) {
        if let Some(ease_obj) = ease_val.as_object() {
            let attach = |obj: &boa_engine::JsObject,
                          name: &str,
                          f: fn(&JsValue, &[JsValue], &mut Context) -> JsResult<JsValue>,
                          ctx: &mut Context|
             -> JsResult<()> {
                let func = boa_engine::object::FunctionObjectBuilder::new(
                    ctx.realm(),
                    NativeFunction::from_fn_ptr(f),
                )
                .name(js_string!(name))
                .length(1)
                .build();
                obj.set(js_string!(name), func, false, ctx)?;
                Ok(())
            };
            attach(ease_obj, "linear", |_, a, c| {
                let t = num_arg(a, 0, c)?.clamp(0.0, 1.0);
                Ok(JsValue::from(t))
            }, ctx)?;
            attach(ease_obj, "inQuad", |_, a, c| {
                let t = num_arg(a, 0, c)?.clamp(0.0, 1.0);
                Ok(JsValue::from(t * t))
            }, ctx)?;
            attach(ease_obj, "outQuad", |_, a, c| {
                let t = num_arg(a, 0, c)?.clamp(0.0, 1.0);
                Ok(JsValue::from(1.0 - (1.0 - t) * (1.0 - t)))
            }, ctx)?;
            attach(ease_obj, "inOutQuad", |_, a, c| {
                let t = num_arg(a, 0, c)?.clamp(0.0, 1.0);
                let v = if t < 0.5 { 2.0 * t * t } else { 1.0 - (-2.0 * t + 2.0).powi(2) / 2.0 };
                Ok(JsValue::from(v))
            }, ctx)?;
            attach(ease_obj, "inCubic", |_, a, c| {
                let t = num_arg(a, 0, c)?.clamp(0.0, 1.0);
                Ok(JsValue::from(t * t * t))
            }, ctx)?;
            attach(ease_obj, "outCubic", |_, a, c| {
                let t = num_arg(a, 0, c)?.clamp(0.0, 1.0);
                Ok(JsValue::from(1.0 - (1.0 - t).powi(3)))
            }, ctx)?;
            attach(ease_obj, "inOutCubic", |_, a, c| {
                let t = num_arg(a, 0, c)?.clamp(0.0, 1.0);
                let v = if t < 0.5 { 4.0 * t * t * t } else { 1.0 - (-2.0 * t + 2.0).powi(3) / 2.0 };
                Ok(JsValue::from(v))
            }, ctx)?;
            attach(ease_obj, "inQuart", |_, a, c| {
                let t = num_arg(a, 0, c)?.clamp(0.0, 1.0);
                Ok(JsValue::from(t.powi(4)))
            }, ctx)?;
            attach(ease_obj, "outQuart", |_, a, c| {
                let t = num_arg(a, 0, c)?.clamp(0.0, 1.0);
                Ok(JsValue::from(1.0 - (1.0 - t).powi(4)))
            }, ctx)?;
            attach(ease_obj, "inOutQuart", |_, a, c| {
                let t = num_arg(a, 0, c)?.clamp(0.0, 1.0);
                let v = if t < 0.5 { 8.0 * t.powi(4) } else { 1.0 - (-2.0 * t + 2.0).powi(4) / 2.0 };
                Ok(JsValue::from(v))
            }, ctx)?;
            attach(ease_obj, "inQuint", |_, a, c| {
                let t = num_arg(a, 0, c)?.clamp(0.0, 1.0);
                Ok(JsValue::from(t.powi(5)))
            }, ctx)?;
            attach(ease_obj, "outQuint", |_, a, c| {
                let t = num_arg(a, 0, c)?.clamp(0.0, 1.0);
                Ok(JsValue::from(1.0 - (1.0 - t).powi(5)))
            }, ctx)?;
            attach(ease_obj, "inOutQuint", |_, a, c| {
                let t = num_arg(a, 0, c)?.clamp(0.0, 1.0);
                let v = if t < 0.5 { 16.0 * t.powi(5) } else { 1.0 - (-2.0 * t + 2.0).powi(5) / 2.0 };
                Ok(JsValue::from(v))
            }, ctx)?;
            attach(ease_obj, "inExpo", |_, a, c| {
                let t = num_arg(a, 0, c)?.clamp(0.0, 1.0);
                let v = if t <= 0.0 { 0.0 } else { 2.0_f64.powf(10.0 * t - 10.0) };
                Ok(JsValue::from(v))
            }, ctx)?;
            attach(ease_obj, "outExpo", |_, a, c| {
                let t = num_arg(a, 0, c)?.clamp(0.0, 1.0);
                let v = if t >= 1.0 { 1.0 } else { 1.0 - 2.0_f64.powf(-10.0 * t) };
                Ok(JsValue::from(v))
            }, ctx)?;
            attach(ease_obj, "inOutExpo", |_, a, c| {
                let t = num_arg(a, 0, c)?.clamp(0.0, 1.0);
                let v = if t <= 0.0 {
                    0.0
                } else if t >= 1.0 {
                    1.0
                } else if t < 0.5 {
                    2.0_f64.powf(20.0 * t - 10.0) / 2.0
                } else {
                    (2.0 - 2.0_f64.powf(-20.0 * t + 10.0)) / 2.0
                };
                Ok(JsValue::from(v))
            }, ctx)?;
            attach(ease_obj, "inBack", |_, a, c| {
                let t = num_arg(a, 0, c)?.clamp(0.0, 1.0);
                let c1 = 1.70158_f64;
                let c3 = c1 + 1.0;
                Ok(JsValue::from(c3 * t * t * t - c1 * t * t))
            }, ctx)?;
            attach(ease_obj, "outBack", |_, a, c| {
                let t = num_arg(a, 0, c)?.clamp(0.0, 1.0);
                let c1 = 1.70158_f64;
                let c3 = c1 + 1.0;
                Ok(JsValue::from(1.0 + c3 * (t - 1.0).powi(3) + c1 * (t - 1.0).powi(2)))
            }, ctx)?;
            attach(ease_obj, "inOutBack", |_, a, c| {
                let t = num_arg(a, 0, c)?.clamp(0.0, 1.0);
                let c1 = 1.70158_f64;
                let c2 = c1 * 1.525;
                let v = if t < 0.5 {
                    ((2.0 * t).powi(2) * ((c2 + 1.0) * 2.0 * t - c2)) / 2.0
                } else {
                    ((2.0 * t - 2.0).powi(2) * ((c2 + 1.0) * (t * 2.0 - 2.0) + c2) + 2.0) / 2.0
                };
                Ok(JsValue::from(v))
            }, ctx)?;
            attach(ease_obj, "outElastic", |_, a, c| {
                let t = num_arg(a, 0, c)?.clamp(0.0, 1.0);
                let v = if t <= 0.0 {
                    0.0
                } else if t >= 1.0 {
                    1.0
                } else {
                    let c4 = (2.0 * std::f64::consts::PI) / 3.0;
                    2.0_f64.powf(-10.0 * t) * ((t * 10.0 - 0.75) * c4).sin() + 1.0
                };
                Ok(JsValue::from(v))
            }, ctx)?;
            attach(ease_obj, "outBounce", |_, a, c| {
                let mut t = num_arg(a, 0, c)?.clamp(0.0, 1.0);
                let n1 = 7.5625;
                let d1 = 2.75;
                let v = if t < 1.0 / d1 {
                    n1 * t * t
                } else if t < 2.0 / d1 {
                    t -= 1.5 / d1;
                    n1 * t * t + 0.75
                } else if t < 2.5 / d1 {
                    t -= 2.25 / d1;
                    n1 * t * t + 0.9375
                } else {
                    t -= 2.625 / d1;
                    n1 * t * t + 0.984375
                };
                Ok(JsValue::from(v))
            }, ctx)?;
            attach(ease_obj, "spring", |_, a, c| {
                let t = num_arg(a, 0, c)?.clamp(0.0, 1.0) as f32;
                let stiffness = if a.len() > 1 { num_arg(a, 1, c)? as f32 } else { 180.0 };
                let damping = if a.len() > 2 { num_arg(a, 2, c)? as f32 } else { 18.0 };
                let mass = if a.len() > 3 { num_arg(a, 3, c)? as f32 } else { 1.0 };
                let v = rona_core::anim::apply_easing(
                    t,
                    &rona_core::EasingKind::Spring { stiffness, damping, mass },
                );
                Ok(JsValue::from(f64::from(v)))
            }, ctx)?;
            let cb_func = boa_engine::object::FunctionObjectBuilder::new(
                ctx.realm(),
                NativeFunction::from_fn_ptr(|_, a, c| {
                    let t = num_arg(a, 0, c)?.clamp(0.0, 1.0) as f32;
                    let x1 = num_arg(a, 1, c)? as f32;
                    let y1 = num_arg(a, 2, c)? as f32;
                    let x2 = num_arg(a, 3, c)? as f32;
                    let y2 = num_arg(a, 4, c)? as f32;
                    let v = rona_core::anim::apply_easing(
                        t,
                        &rona_core::EasingKind::CubicBezier([x1, y1, x2, y2]),
                    );
                    Ok(JsValue::from(f64::from(v)))
                }),
            )
            .name(js_string!("cubicBezier"))
            .length(5)
            .build();
            ease_obj.set(js_string!("cubicBezier"), cb_func, false, ctx)?;
        }
    }

    // `Math.random` & `Date.now` dibuat deterministik: preview, scrubbing, dan export harus
    // menghasilkan frame identik untuk waktu yang sama.
    let global = ctx.global_object();
    for (holder, prop, func) in [
        ("Math", "random", math_random as fn(&JsValue, &[JsValue], &mut Context) -> JsResult<JsValue>),
        ("Date", "now", date_now as fn(&JsValue, &[JsValue], &mut Context) -> JsResult<JsValue>),
    ] {
        if let Ok(h) = global.get(js_string!(holder), ctx) {
            if let Some(obj) = h.as_object() {
                let f = boa_engine::object::FunctionObjectBuilder::new(
                    ctx.realm(),
                    NativeFunction::from_fn_ptr(func),
                )
                .name(js_string!(prop))
                .length(0)
                .build();
                obj.set(js_string!(prop), f, false, ctx)?;
            }
        }
    }

    Ok(())
}

/// Seed PRNG deterministik (FNV-1a) dari waktu evaluasi dan node pemilik skrip.
pub(crate) fn seed_from_eval(e: &rona_core::ScriptEvalContext) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    let mut feed = |bytes: &[u8]| {
        for b in bytes {
            h ^= u64::from(*b);
            h = h.wrapping_mul(0x0100_0000_01b3);
        }
    };
    feed(&e.time.to_bits().to_le_bytes());
    if let Some(id) = &e.current_node_id {
        feed(id.as_bytes());
    }
    h
}

fn math_random(_: &JsValue, _: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    with_bridge_mut(ctx, |b| {
        // SplitMix64
        b.rng_state = b.rng_state.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = b.rng_state;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^= z >> 31;
        Ok(JsValue::from((z >> 11) as f64 / (1u64 << 53) as f64))
    })
}

fn date_now(_: &JsValue, _: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    with_bridge_mut(ctx, |b| Ok(JsValue::from((b.eval_ctx.time * 1000.0).floor())))
}