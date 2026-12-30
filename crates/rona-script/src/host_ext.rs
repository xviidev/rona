//! Ekstensi penuh API `rona-script` untuk paritas 100% `rona-core` + fitur power-user
//! (Morph, Shape, Layout, VectorNetwork/Variable-Width, Mask/Crop/Warp/Conic/Multi-Stroke,
//! Text-on-Path, Anim Loop/Eval, Transition, Custom Inline WGSL Shader, Tracks/Pages/Fonts).

use boa_engine::property::Attribute;
use boa_engine::{js_string, Context, JsObject, JsResult, JsValue, NativeFunction};
use boa_engine::object::ObjectInitializer;
use rona_core::{
    AnimValue, Bindable, Content, DashSpec, Edges, EasingKind, FillRule, FlexItem, FontSpec,
    Layout, LayoutAlign, LayoutDirection, LayoutJustify, LayoutMode, LineCap, LineJoin, LoopMode,
    LoopSpec, MaskCombineMode, MaskKind, MaskSpec, MorphAlgorithm, MorphSubpathPolicy, MorphTarget,
    MorphWaveDirection, Paint, ParamValue, PositionMode, ShaderSource, ShapeGeometry,
    ShapeMorph, StrokeAlign, StrokeSpec, TextPathAlign, TextPathEffect, TextPathSide, TextPathSpec,
    Vec2, VectorNetwork, WarpMesh,
};
use rona_core::vector_network::WidthProfilePoint;
use serde_json::{json, Map, Value};
use uuid::Uuid;

use crate::helpers::{js_to_json, json_to_js};
use crate::host::{
    ensure_mutations_allowed, err_msg, extract_node_id, find_node_any, find_node_any_mut,
    make_getter, make_setter, parse_gradient_stops, parse_vec2, with_bridge, with_bridge_mut,
    NODE_ID_KEY,
};

pub(crate) fn parse_easing_any(raw: &str) -> EasingKind {
    let trimmed = raw.trim();
    if let Some(inner) = trimmed
        .strip_prefix("cubic_bezier(")
        .or_else(|| trimmed.strip_prefix("cubic-bezier("))
        .and_then(|s| s.strip_suffix(')'))
    {
        let nums: Vec<f32> = inner
            .split(',')
            .filter_map(|p| p.trim().parse::<f32>().ok())
            .collect();
        if nums.len() == 4 {
            return EasingKind::CubicBezier([nums[0], nums[1], nums[2], nums[3]]);
        }
    }
    if let Some(preset) = rona_base::presets::easing::resolve(trimmed) {
        return preset;
    }
    serde_json::from_value::<EasingKind>(Value::String(trimmed.to_ascii_lowercase()))
        .unwrap_or(EasingKind::Linear)
}

fn parse_param_value(v: &Value) -> Option<ParamValue> {
    if let Some(i) = v.as_i64() {
        Some(ParamValue::Int(i))
    } else if let Some(f) = v.as_f64() {
        Some(ParamValue::Float(f as f32))
    } else if let Some(b) = v.as_bool() {
        Some(ParamValue::Bool(b))
    } else if let Some(s) = v.as_str() {
        if s.starts_with('#') {
            Some(ParamValue::Color(rona_core::Color::hex(s)))
        } else {
            Some(ParamValue::String(s.to_string()))
        }
    } else if let Some(arr) = v.as_array() {
        if arr.len() >= 2 {
            Some(ParamValue::Vec2(Vec2::new(
                arr[0].as_f64().unwrap_or(0.0) as f32,
                arr[1].as_f64().unwrap_or(0.0) as f32,
            )))
        } else {
            None
        }
    } else {
        None
    }
}

// ============================================================================
// 1. node.morph — Engine Shape Morph Penuh
// ============================================================================

pub(crate) fn build_morph_proxy(id: Uuid, ctx: &mut Context) -> JsObject {
    let g_enabled = make_getter(ctx, |this, _, c| {
        let id = extract_node_id(this, c)?;
        with_bridge(c, |b| {
            let v = find_node_any(b, id)
                .and_then(|n| n.content.shape_morph().map(|m| m.enabled))
                .unwrap_or(false);
            Ok(JsValue::from(v))
        })
    });
    let s_enabled = make_setter(ctx, |this, args, c| {
        let id = extract_node_id(this, c)?;
        let v = args.first().map(|a| a.to_boolean()).unwrap_or(true);
        with_bridge_mut(c, |b| {
            ensure_mutations_allowed(b, "node.morph.enabled")?;
            if let Some(slot) = find_node_any_mut(b, id).and_then(|n| n.content.shape_morph_mut()) {
                let m = slot.get_or_insert_with(ShapeMorph::default);
                m.enabled = v;
                b.mutations_applied += 1;            }
            Ok(JsValue::undefined())
        })
    });

    let g_prog = make_getter(ctx, |this, _, c| {
        let id = extract_node_id(this, c)?;
        with_bridge(c, |b| {
            let v = find_node_any(b, id)
                .and_then(|n| n.content.shape_morph().map(|m| m.progress))
                .unwrap_or(0.0);
            Ok(JsValue::from(f64::from(v)))
        })
    });
    let s_prog = make_setter(ctx, |this, args, c| {
        let id = extract_node_id(this, c)?;
        let v = args.first().map(|a| a.to_number(c)).transpose()?.unwrap_or(0.0).clamp(0.0, 1.0) as f32;
        with_bridge_mut(c, |b| {
            ensure_mutations_allowed(b, "node.morph.progress")?;
            if let Some(slot) = find_node_any_mut(b, id).and_then(|n| n.content.shape_morph_mut()) {
                let m = slot.get_or_insert_with(ShapeMorph::default);
                m.progress = v;
                b.mutations_applied += 1;            }
            Ok(JsValue::undefined())
        })
    });

    let g_algo = make_getter(ctx, |this, _, c| {
        let id = extract_node_id(this, c)?;
        with_bridge(c, |b| {
            let s = match find_node_any(b, id).and_then(|n| n.content.shape_morph()).map(|m| m.algorithm).unwrap_or_default() {
                MorphAlgorithm::Organic => "organic",
                MorphAlgorithm::Linear => "linear",
                MorphAlgorithm::Elastic => "elastic",
            };
            Ok(JsValue::from(js_string!(s)))
        })
    });
    let s_algo = make_setter(ctx, |this, args, c| {
        let id = extract_node_id(this, c)?;
        let s = args.first().map(|a| a.to_string(c)).transpose()?.map(|x| x.to_std_string_escaped()).unwrap_or_default();
        let algo = match s.trim().to_ascii_lowercase().as_str() {
            "linear" => MorphAlgorithm::Linear,
            "elastic" => MorphAlgorithm::Elastic,
            _ => MorphAlgorithm::Organic,
        };
        with_bridge_mut(c, |b| {
            ensure_mutations_allowed(b, "node.morph.algorithm")?;
            if let Some(slot) = find_node_any_mut(b, id).and_then(|n| n.content.shape_morph_mut()) {
                let m = slot.get_or_insert_with(ShapeMorph::default);
                m.algorithm = algo;
                b.mutations_applied += 1;            }
            Ok(JsValue::undefined())
        })
    });

    let g_wave = make_getter(ctx, |this, _, c| {
        let id = extract_node_id(this, c)?;
        with_bridge(c, |b| {
            let s = match find_node_any(b, id).and_then(|n| n.content.shape_morph()).map(|m| m.wave_direction).unwrap_or_default() {
                MorphWaveDirection::None => "none",
                MorphWaveDirection::LeftToRight => "left_to_right",
                MorphWaveDirection::RightToLeft => "right_to_left",
                MorphWaveDirection::TopToBottom => "top_to_bottom",
                MorphWaveDirection::RadialOut => "radial_out",
                MorphWaveDirection::Clockwise => "clockwise",
            };
            Ok(JsValue::from(js_string!(s)))
        })
    });
    let s_wave = make_setter(ctx, |this, args, c| {
        let id = extract_node_id(this, c)?;
        let s = args.first().map(|a| a.to_string(c)).transpose()?.map(|x| x.to_std_string_escaped()).unwrap_or_default();
        let wd = match s.trim().to_ascii_lowercase().as_str() {
            "left_to_right" | "ltr" => MorphWaveDirection::LeftToRight,
            "right_to_left" | "rtl" => MorphWaveDirection::RightToLeft,
            "top_to_bottom" | "ttb" => MorphWaveDirection::TopToBottom,
            "radial_out" | "radial" => MorphWaveDirection::RadialOut,
            "clockwise" | "cw" => MorphWaveDirection::Clockwise,
            _ => MorphWaveDirection::None,
        };
        with_bridge_mut(c, |b| {
            ensure_mutations_allowed(b, "node.morph.waveDirection")?;
            if let Some(slot) = find_node_any_mut(b, id).and_then(|n| n.content.shape_morph_mut()) {
                let m = slot.get_or_insert_with(ShapeMorph::default);
                m.wave_direction = wd;
                b.mutations_applied += 1;            }
            Ok(JsValue::undefined())
        })
    });

    let g_stagger = make_getter(ctx, |this, _, c| {
        let id = extract_node_id(this, c)?;
        with_bridge(c, |b| {
            let v = find_node_any(b, id).and_then(|n| n.content.shape_morph().map(|m| m.stagger)).unwrap_or(0.0);
            Ok(JsValue::from(f64::from(v)))
        })
    });
    let s_stagger = make_setter(ctx, |this, args, c| {
        let id = extract_node_id(this, c)?;
        let v = args.first().map(|a| a.to_number(c)).transpose()?.unwrap_or(0.0).clamp(0.0, 0.85) as f32;
        with_bridge_mut(c, |b| {
            ensure_mutations_allowed(b, "node.morph.stagger")?;
            if let Some(n) = find_node_any_mut(b, id) {
                if let Some(slot) = n.content.shape_morph_mut() { slot.get_or_insert_with(ShapeMorph::default).stagger = v; }
                b.mutations_applied += 1;
            }
            Ok(JsValue::undefined())
        })
    });

    let g_over = make_getter(ctx, |this, _, c| {
        let id = extract_node_id(this, c)?;
        with_bridge(c, |b| {
            let v = find_node_any(b, id).and_then(|n| n.content.shape_morph().map(|m| m.overshoot)).unwrap_or(0.0);
            Ok(JsValue::from(f64::from(v)))
        })
    });
    let s_over = make_setter(ctx, |this, args, c| {
        let id = extract_node_id(this, c)?;
        let v = args.first().map(|a| a.to_number(c)).transpose()?.unwrap_or(0.0).clamp(0.0, 0.5) as f32;
        with_bridge_mut(c, |b| {
            ensure_mutations_allowed(b, "node.morph.overshoot")?;
            if let Some(n) = find_node_any_mut(b, id) {
                if let Some(slot) = n.content.shape_morph_mut() { slot.get_or_insert_with(ShapeMorph::default).overshoot = v; }
                b.mutations_applied += 1;
            }
            Ok(JsValue::undefined())
        })
    });

    let g_phase = make_getter(ctx, |this, _, c| {
        let id = extract_node_id(this, c)?;
        with_bridge(c, |b| {
            let v = find_node_any(b, id).and_then(|n| n.content.shape_morph().map(|m| m.phase_offset)).unwrap_or(0.0);
            Ok(JsValue::from(f64::from(v)))
        })
    });
    let s_phase = make_setter(ctx, |this, args, c| {
        let id = extract_node_id(this, c)?;
        let v = args.first().map(|a| a.to_number(c)).transpose()?.unwrap_or(0.0).clamp(0.0, 1.0) as f32;
        with_bridge_mut(c, |b| {
            ensure_mutations_allowed(b, "node.morph.phaseOffset")?;
            if let Some(n) = find_node_any_mut(b, id) {
                if let Some(slot) = n.content.shape_morph_mut() { slot.get_or_insert_with(ShapeMorph::default).phase_offset = v; }
                b.mutations_applied += 1;
            }
            Ok(JsValue::undefined())
        })
    });

    let g_rev = make_getter(ctx, |this, _, c| {
        let id = extract_node_id(this, c)?;
        with_bridge(c, |b| {
            let v = find_node_any(b, id).and_then(|n| n.content.shape_morph().map(|m| m.reverse_winding)).unwrap_or(false);
            Ok(JsValue::from(v))
        })
    });
    let s_rev = make_setter(ctx, |this, args, c| {
        let id = extract_node_id(this, c)?;
        let v = args.first().map(|a| a.to_boolean()).unwrap_or(false);
        with_bridge_mut(c, |b| {
            ensure_mutations_allowed(b, "node.morph.reverseWinding")?;
            if let Some(n) = find_node_any_mut(b, id) {
                if let Some(slot) = n.content.shape_morph_mut() { slot.get_or_insert_with(ShapeMorph::default).reverse_winding = v; }
                b.mutations_applied += 1;
            }
            Ok(JsValue::undefined())
        })
    });

    let g_policy = make_getter(ctx, |this, _, c| {
        let id = extract_node_id(this, c)?;
        with_bridge(c, |b| {
            let s = match find_node_any(b, id).and_then(|n| n.content.shape_morph()).map(|m| m.subpath_policy).unwrap_or_default() {
                MorphSubpathPolicy::Centroid => "centroid",
                MorphSubpathPolicy::NearestEdge => "nearest_edge",
                MorphSubpathPolicy::Split => "split",
            };
            Ok(JsValue::from(js_string!(s)))
        })
    });
    let s_policy = make_setter(ctx, |this, args, c| {
        let id = extract_node_id(this, c)?;
        let s = args.first().map(|a| a.to_string(c)).transpose()?.map(|x| x.to_std_string_escaped()).unwrap_or_default();
        let pol = match s.trim().to_ascii_lowercase().as_str() {
            "nearest_edge" | "nearest" => MorphSubpathPolicy::NearestEdge,
            "split" => MorphSubpathPolicy::Split,
            _ => MorphSubpathPolicy::Centroid,
        };
        with_bridge_mut(c, |b| {
            ensure_mutations_allowed(b, "node.morph.subpathPolicy")?;
            if let Some(n) = find_node_any_mut(b, id) {
                if let Some(slot) = n.content.shape_morph_mut() { slot.get_or_insert_with(ShapeMorph::default).subpath_policy = pol; }
                b.mutations_applied += 1;
            }
            Ok(JsValue::undefined())
        })
    });

    let g_targets = make_getter(ctx, |this, _, c| {
        let id = extract_node_id(this, c)?;
        let val = with_bridge(c, |b| {
            let v = find_node_any(b, id)
                .and_then(|n| n.content.shape_morph())
                .and_then(|m| serde_json::to_value(&m.targets).ok())
                .unwrap_or_else(|| Value::Array(Vec::new()));
            Ok(v)
        })?;
        json_to_js(&val, c)
    });
    let s_targets = make_setter(ctx, |this, args, c| {
        let id = extract_node_id(this, c)?;
        let jv = args.first().map(|a| js_to_json(a, c)).transpose()?.unwrap_or(Value::Null);
        let parsed: Vec<MorphTarget> = serde_json::from_value(jv)
            .map_err(|e| err_msg(format!("Format morph.targets tidak valid: {e}")))?;
        with_bridge_mut(c, |b| {
            ensure_mutations_allowed(b, "node.morph.targets")?;
            if let Some(slot) = find_node_any_mut(b, id).and_then(|n| n.content.shape_morph_mut()) {
                let m = slot.get_or_insert_with(ShapeMorph::default);
                m.targets = parsed;
                b.mutations_applied += 1;            }
            Ok(JsValue::undefined())
        })
    });

    ObjectInitializer::new(ctx)
        .property(js_string!(NODE_ID_KEY), js_string!(id.to_string()), Attribute::READONLY)
        .accessor(js_string!("enabled"), Some(g_enabled), Some(s_enabled), Attribute::all())
        .accessor(js_string!("progress"), Some(g_prog), Some(s_prog), Attribute::all())
        .accessor(js_string!("algorithm"), Some(g_algo), Some(s_algo), Attribute::all())
        .accessor(js_string!("waveDirection"), Some(g_wave), Some(s_wave), Attribute::all())
        .accessor(js_string!("stagger"), Some(g_stagger), Some(s_stagger), Attribute::all())
        .accessor(js_string!("overshoot"), Some(g_over), Some(s_over), Attribute::all())
        .accessor(js_string!("phaseOffset"), Some(g_phase), Some(s_phase), Attribute::all())
        .accessor(js_string!("reverseWinding"), Some(g_rev), Some(s_rev), Attribute::all())
        .accessor(js_string!("subpathPolicy"), Some(g_policy), Some(s_policy), Attribute::all())
        .accessor(js_string!("targets"), Some(g_targets), Some(s_targets), Attribute::all())
        .function(NativeFunction::from_fn_ptr(morph_fn_add_target), js_string!("addTarget"), 3)
        .function(NativeFunction::from_fn_ptr(morph_fn_clear_targets), js_string!("clearTargets"), 0)
        .function(NativeFunction::from_fn_ptr(morph_fn_evaluate_at), js_string!("evaluateAt"), 1)
        .build()
}

fn morph_fn_add_target(this: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let id = extract_node_id(this, ctx)?;
    let first = args.first().map(|a| js_to_json(a, ctx)).transpose()?.unwrap_or(Value::Null);
    let label_arg = args.get(1).and_then(|a| if a.is_undefined() || a.is_null() { None } else { a.to_string(ctx).ok().map(|s| s.to_std_string_escaped()) });
    let vb_arg = args.get(2).and_then(|a| if a.is_undefined() || a.is_null() { None } else { js_to_json(a, ctx).ok() });

    let parse_vb = |v: &Value| -> Option<[f32; 4]> {
        let arr = v.as_array()?;
        if arr.len() >= 4 {
            Some([
                arr[0].as_f64()? as f32,
                arr[1].as_f64()? as f32,
                arr[2].as_f64()? as f32,
                arr[3].as_f64()? as f32,
            ])
        } else {
            None
        }
    };

    let target = if let Some(d_str) = first.as_str() {
        let tid = format!("target_{}", Uuid::new_v4().simple());
        let mut t = MorphTarget::new(tid, label_arg.unwrap_or_else(|| "Target".to_string()), d_str);
        if let Some(vb) = vb_arg.as_ref().and_then(parse_vb) {
            t.view_box = Some(vb);
        }
        t
    } else if let Some(obj) = first.as_object() {
        let d_str = obj.get("d").and_then(Value::as_str).unwrap_or("");
        let tid = obj
            .get("id")
            .and_then(Value::as_str)
            .map(ToString::to_string)
            .unwrap_or_else(|| format!("target_{}", Uuid::new_v4().simple()));
        let label = obj
            .get("label")
            .and_then(Value::as_str)
            .map(ToString::to_string)
            .or(label_arg)
            .unwrap_or_else(|| "Target".to_string());
        let mut t = MorphTarget::new(tid, label, d_str);
        if let Some(vb) = obj.get("viewBox").or_else(|| obj.get("view_box")).and_then(parse_vb) {
            t.view_box = Some(vb);
        }
        if let Some(src_id) = obj
            .get("sourceNodeId")
            .or_else(|| obj.get("source_node_id"))
            .and_then(Value::as_str)
            .and_then(|s| Uuid::parse_str(s).ok())
        {
            t.source_node_id = Some(src_id);
        }
        t
    } else {
        return Err(err_msg("morph.addTarget membutuhkan string SVG d atau objek { d, label?, viewBox? }"));
    };

    with_bridge_mut(ctx, |b| {
        ensure_mutations_allowed(b, "node.morph.addTarget")?;
        if let Some(slot) = find_node_any_mut(b, id).and_then(|n| n.content.shape_morph_mut()) {
                let m = slot.get_or_insert_with(ShapeMorph::default);
            m.enabled = true;
            m.targets.push(target);
            let new_len = m.targets.len() as i32;
            b.mutations_applied += 1;
            return Ok(JsValue::from(new_len));            }
        Ok(JsValue::from(0))
    })
}

fn morph_fn_clear_targets(this: &JsValue, _args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let id = extract_node_id(this, ctx)?;
    with_bridge_mut(ctx, |b| {
        ensure_mutations_allowed(b, "node.morph.clearTargets")?;
        if let Some(n) = find_node_any_mut(b, id) {
            if let Some(Some(ref mut m)) = n.content.shape_morph_mut() {
                m.targets.clear();
                b.mutations_applied += 1;
            }
        }
        Ok(JsValue::undefined())
    })
}

fn morph_fn_evaluate_at(this: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let id = extract_node_id(this, ctx)?;
    let t_arg = args.first().and_then(|a| if a.is_undefined() || a.is_null() { None } else { a.to_number(ctx).ok() });
    with_bridge(ctx, |b| {
        let Some(n) = find_node_any(b, id) else {
            return Ok(JsValue::null());
        };
        let Some(m) = n.content.shape_morph() else {
            return Ok(JsValue::null());
        };
        let w = n.frame.width.resolve(b.scene.width as f32, 200.0).max(1.0);
        let h = n.frame.height.resolve(b.scene.height as f32, 200.0).max(1.0);
        let corner = n.style.corners.radius[0];
        let (base_d, base_vb) = match &n.content {
            Content::Shape { geometry: ShapeGeometry::Path { d, view_box, .. }, .. } => (d.fallback().clone(), *view_box),
            Content::Shape { geometry: geom, .. } => (geom.to_svg_path(w, h, corner), None),
            _ => return Ok(JsValue::null()),
        };
        let mut owned: Vec<(String, Option<[f32; 4]>)> = Vec::with_capacity(1 + m.targets.len());
        owned.push((base_d, base_vb));
        for tg in &m.targets {
            owned.push((tg.d.clone(), tg.view_box));
        }
        let stage_refs: Vec<(&str, Option<[f32; 4]>)> =
            owned.iter().map(|(s, vb)| (s.as_str(), *vb)).collect();
        let p = t_arg.map(|v| v as f32).unwrap_or(m.progress).clamp(0.0, 1.0);
        match rona_core::morph::evaluate_shape_morph(&stage_refs, p, m, w, h) {
            Some(out_d) => Ok(JsValue::from(js_string!(out_d))),
            None => Ok(JsValue::null()),
        }
    })
}

// ============================================================================
// 2. node.shape — Parameter Primitif Shape (Polygon, Star, Line, FillRule)
// ============================================================================

pub(crate) fn build_shape_proxy(id: Uuid, ctx: &mut Context) -> JsObject {
    let g_kind = make_getter(ctx, |this, _, c| {
        let id = extract_node_id(this, c)?;
        with_bridge(c, |b| {
            let k = find_node_any(b, id).and_then(|n| match &n.content {
                Content::Shape { geometry: ShapeGeometry::Rect, .. } => Some("rect"),
                Content::Shape { geometry: ShapeGeometry::Ellipse, .. } => Some("ellipse"),
                Content::Shape { geometry: ShapeGeometry::Polygon { inner_radius: Some(_), .. }, .. } => Some("star"),
                Content::Shape { geometry: ShapeGeometry::Polygon { inner_radius: None, .. }, .. } => Some("polygon"),
                Content::Shape { geometry: ShapeGeometry::Line { .. }, .. } => Some("line"),
                Content::Shape { geometry: ShapeGeometry::Path { .. }, .. } => Some("path"),
                _ => None,
            });
            Ok(match k {
                Some(s) => JsValue::from(js_string!(s)),
                None => JsValue::null(),
            })
        })
    });

    let g_sides = make_getter(ctx, |this, _, c| {
        let id = extract_node_id(this, c)?;
        with_bridge(c, |b| {
            let v = find_node_any(b, id).and_then(|n| match &n.content {
                Content::Shape { geometry: ShapeGeometry::Polygon { sides, .. }, .. } => Some(*sides as i32),
                _ => None,
            });
            Ok(match v { Some(x) => JsValue::from(x), None => JsValue::null() })
        })
    });
    let s_sides = make_setter(ctx, |this, args, c| {
        let id = extract_node_id(this, c)?;
        let v = args.first().map(|a| a.to_number(c)).transpose()?.unwrap_or(5.0).round().max(3.0) as u32;
        with_bridge_mut(c, |b| {
            ensure_mutations_allowed(b, "node.shape.sides")?;
            if let Some(n) = find_node_any_mut(b, id) {
                if let Content::Shape { geometry: ShapeGeometry::Polygon { ref mut sides, .. }, .. } = n.content {
                    *sides = v;
                    b.mutations_applied += 1;
                }
            }
            Ok(JsValue::undefined())
        })
    });

    let g_inner = make_getter(ctx, |this, _, c| {
        let id = extract_node_id(this, c)?;
        with_bridge(c, |b| {
            let v = find_node_any(b, id).and_then(|n| match &n.content {
                Content::Shape { geometry: ShapeGeometry::Polygon { inner_radius, .. }, .. } => *inner_radius,
                _ => None,
            });
            Ok(match v { Some(x) => JsValue::from(f64::from(x)), None => JsValue::null() })
        })
    });
    let s_inner = make_setter(ctx, |this, args, c| {
        let id = extract_node_id(this, c)?;
        let first = args.first().cloned().unwrap_or(JsValue::null());
        let next = if first.is_null() || first.is_undefined() {
            None
        } else {
            Some((first.to_number(c)? as f32).clamp(0.05, 0.99))
        };
        with_bridge_mut(c, |b| {
            ensure_mutations_allowed(b, "node.shape.innerRadius")?;
            if let Some(n) = find_node_any_mut(b, id) {
                if let Content::Shape { geometry: ShapeGeometry::Polygon { ref mut inner_radius, .. }, .. } = n.content {
                    *inner_radius = next;
                    b.mutations_applied += 1;
                }
            }
            Ok(JsValue::undefined())
        })
    });

    let g_cr = make_getter(ctx, |this, _, c| {
        let id = extract_node_id(this, c)?;
        with_bridge(c, |b| {
            let v = find_node_any(b, id).and_then(|n| match &n.content {
                Content::Shape { geometry: ShapeGeometry::Polygon { corner_rounding, .. }, .. } => Some(*corner_rounding),
                _ => None,
            }).unwrap_or(0.0);
            Ok(JsValue::from(f64::from(v)))
        })
    });
    let s_cr = make_setter(ctx, |this, args, c| {
        let id = extract_node_id(this, c)?;
        let v = args.first().map(|a| a.to_number(c)).transpose()?.unwrap_or(0.0).clamp(0.0, 1.0) as f32;
        with_bridge_mut(c, |b| {
            ensure_mutations_allowed(b, "node.shape.cornerRounding")?;
            if let Some(n) = find_node_any_mut(b, id) {
                if let Content::Shape { geometry: ShapeGeometry::Polygon { ref mut corner_rounding, .. }, .. } = n.content {
                    *corner_rounding = v;
                    b.mutations_applied += 1;
                }
            }
            Ok(JsValue::undefined())
        })
    });

    let g_from = make_getter(ctx, |this, _, c| {
        let id = extract_node_id(this, c)?;
        let val = with_bridge(c, |b| {
            Ok(find_node_any(b, id).and_then(|n| match &n.content {
                Content::Shape { geometry: ShapeGeometry::Line { from, .. }, .. } => Some(json!([from.x, from.y])),
                _ => None,
            }).unwrap_or(Value::Null))
        })?;
        json_to_js(&val, c)
    });
    let s_from = make_setter(ctx, |this, args, c| {
        let id = extract_node_id(this, c)?;
        let jv = args.first().map(|a| js_to_json(a, c)).transpose()?.unwrap_or(Value::Null);
        let pt = parse_vec2(Some(&jv), Vec2::ZERO);
        with_bridge_mut(c, |b| {
            ensure_mutations_allowed(b, "node.shape.from")?;
            if let Some(n) = find_node_any_mut(b, id) {
                if let Content::Shape { geometry: ShapeGeometry::Line { ref mut from, .. }, .. } = n.content {
                    *from = pt;
                    b.mutations_applied += 1;
                }
            }
            Ok(JsValue::undefined())
        })
    });

    let g_to = make_getter(ctx, |this, _, c| {
        let id = extract_node_id(this, c)?;
        let val = with_bridge(c, |b| {
            Ok(find_node_any(b, id).and_then(|n| match &n.content {
                Content::Shape { geometry: ShapeGeometry::Line { to, .. }, .. } => Some(json!([to.x, to.y])),
                _ => None,
            }).unwrap_or(Value::Null))
        })?;
        json_to_js(&val, c)
    });
    let s_to = make_setter(ctx, |this, args, c| {
        let id = extract_node_id(this, c)?;
        let jv = args.first().map(|a| js_to_json(a, c)).transpose()?.unwrap_or(Value::Null);
        let pt = parse_vec2(Some(&jv), Vec2::new(100.0, 0.0));
        with_bridge_mut(c, |b| {
            ensure_mutations_allowed(b, "node.shape.to")?;
            if let Some(n) = find_node_any_mut(b, id) {
                if let Content::Shape { geometry: ShapeGeometry::Line { ref mut to, .. }, .. } = n.content {
                    *to = pt;
                    b.mutations_applied += 1;
                }
            }
            Ok(JsValue::undefined())
        })
    });

    let g_fr = make_getter(ctx, |this, _, c| {
        let id = extract_node_id(this, c)?;
        with_bridge(c, |b| {
            let s = find_node_any(b, id).and_then(|n| match &n.content {
                Content::Shape { geometry: ShapeGeometry::Path { fill_rule, .. }, .. } => Some(match fill_rule {
                    FillRule::EvenOdd => "evenodd",
                    FillRule::NonZero => "nonzero",
                }),
                _ => None,
            }).unwrap_or("nonzero");
            Ok(JsValue::from(js_string!(s)))
        })
    });
    let s_fr = make_setter(ctx, |this, args, c| {
        let id = extract_node_id(this, c)?;
        let s = args.first().map(|a| a.to_string(c)).transpose()?.map(|x| x.to_std_string_escaped()).unwrap_or_default();
        let fr = match s.trim().to_ascii_lowercase().as_str() {
            "evenodd" | "even_odd" => FillRule::EvenOdd,
            _ => FillRule::NonZero,
        };
        with_bridge_mut(c, |b| {
            ensure_mutations_allowed(b, "node.shape.fillRule")?;
            if let Some(n) = find_node_any_mut(b, id) {
                if let Content::Shape { geometry: ShapeGeometry::Path { ref mut fill_rule, .. }, .. } = n.content {
                    *fill_rule = fr;
                    b.mutations_applied += 1;
                }
            }
            Ok(JsValue::undefined())
        })
    });

    ObjectInitializer::new(ctx)
        .property(js_string!(NODE_ID_KEY), js_string!(id.to_string()), Attribute::READONLY)
        .accessor(js_string!("kind"), Some(g_kind), None, Attribute::all())
        .accessor(js_string!("sides"), Some(g_sides), Some(s_sides), Attribute::all())
        .accessor(js_string!("innerRadius"), Some(g_inner), Some(s_inner), Attribute::all())
        .accessor(js_string!("cornerRounding"), Some(g_cr), Some(s_cr), Attribute::all())
        .accessor(js_string!("from"), Some(g_from), Some(s_from), Attribute::all())
        .accessor(js_string!("to"), Some(g_to), Some(s_to), Attribute::all())
        .accessor(js_string!("fillRule"), Some(g_fr), Some(s_fr), Attribute::all())
        .build()
}

// ============================================================================
// 3. node.layout — Auto-Layout Flex & Grid
// ============================================================================

pub(crate) fn build_layout_proxy(id: Uuid, ctx: &mut Context) -> JsObject {
    let g_en = make_getter(ctx, |this, _, c| {
        let id = extract_node_id(this, c)?;
        with_bridge(c, |b| Ok(JsValue::from(find_node_any(b, id).and_then(|n| n.layout.as_ref()).is_some())))
    });
    let s_en = make_setter(ctx, |this, args, c| {
        let id = extract_node_id(this, c)?;
        let v = args.first().map(|a| a.to_boolean()).unwrap_or(false);
        with_bridge_mut(c, |b| {
            ensure_mutations_allowed(b, "node.layout.enabled")?;
            if let Some(n) = find_node_any_mut(b, id) {
                if v {
                    n.layout.get_or_insert_with(Layout::default);
                } else {
                    n.layout = None;
                }
                b.mutations_applied += 1;
            }
            Ok(JsValue::undefined())
        })
    });

    let g_mode = make_getter(ctx, |this, _, c| {
        let id = extract_node_id(this, c)?;
        with_bridge(c, |b| {
            let s = match find_node_any(b, id).and_then(|n| n.layout.as_ref()).map(|l| l.mode).unwrap_or_default() {
                LayoutMode::Grid => "grid",
                LayoutMode::Flex => "flex",
            };
            Ok(JsValue::from(js_string!(s)))
        })
    });
    let s_mode = make_setter(ctx, |this, args, c| {
        let id = extract_node_id(this, c)?;
        let s = args.first().map(|a| a.to_string(c)).transpose()?.map(|x| x.to_std_string_escaped()).unwrap_or_default();
        let mode = match s.trim().to_ascii_lowercase().as_str() {
            "grid" => LayoutMode::Grid,
            _ => LayoutMode::Flex,
        };
        with_bridge_mut(c, |b| {
            ensure_mutations_allowed(b, "node.layout.mode")?;
            if let Some(n) = find_node_any_mut(b, id) {
                n.layout.get_or_insert_with(Layout::default).mode = mode;
                b.mutations_applied += 1;
            }
            Ok(JsValue::undefined())
        })
    });

    let g_dir = make_getter(ctx, |this, _, c| {
        let id = extract_node_id(this, c)?;
        with_bridge(c, |b| {
            let s = match find_node_any(b, id).and_then(|n| n.layout.as_ref()).map(|l| l.direction).unwrap_or_default() {
                LayoutDirection::Column => "column",
                LayoutDirection::Row => "row",
            };
            Ok(JsValue::from(js_string!(s)))
        })
    });
    let s_dir = make_setter(ctx, |this, args, c| {
        let id = extract_node_id(this, c)?;
        let s = args.first().map(|a| a.to_string(c)).transpose()?.map(|x| x.to_std_string_escaped()).unwrap_or_default();
        let dir = match s.trim().to_ascii_lowercase().as_str() {
            "column" | "col" => LayoutDirection::Column,
            _ => LayoutDirection::Row,
        };
        with_bridge_mut(c, |b| {
            ensure_mutations_allowed(b, "node.layout.direction")?;
            if let Some(n) = find_node_any_mut(b, id) {
                n.layout.get_or_insert_with(Layout::default).direction = dir;
                b.mutations_applied += 1;
            }
            Ok(JsValue::undefined())
        })
    });

    let g_gap = make_getter(ctx, |this, _, c| {
        let id = extract_node_id(this, c)?;
        with_bridge(c, |b| {
            let v = find_node_any(b, id).and_then(|n| n.layout.as_ref()).map(|l| l.gap.x).unwrap_or(0.0);
            Ok(JsValue::from(f64::from(v)))
        })
    });
    let s_gap = make_setter(ctx, |this, args, c| {
        let id = extract_node_id(this, c)?;
        let jv = args.first().map(|a| js_to_json(a, c)).transpose()?.unwrap_or(Value::Null);
        let gap = if let Some(num) = jv.as_f64() {
            Vec2::new(num.max(0.0) as f32, num.max(0.0) as f32)
        } else {
            parse_vec2(Some(&jv), Vec2::ZERO)
        };
        with_bridge_mut(c, |b| {
            ensure_mutations_allowed(b, "node.layout.gap")?;
            if let Some(n) = find_node_any_mut(b, id) {
                n.layout.get_or_insert_with(Layout::default).gap = gap;
                b.mutations_applied += 1;
            }
            Ok(JsValue::undefined())
        })
    });

    let g_pad = make_getter(ctx, |this, _, c| {
        let id = extract_node_id(this, c)?;
        let val = with_bridge(c, |b| {
            Ok(find_node_any(b, id)
                .and_then(|n| n.layout.as_ref())
                .map(|l| json!([l.padding.top, l.padding.right, l.padding.bottom, l.padding.left]))
                .unwrap_or_else(|| json!([0.0, 0.0, 0.0, 0.0])))
        })?;
        json_to_js(&val, c)
    });
    let s_pad = make_setter(ctx, |this, args, c| {
        let id = extract_node_id(this, c)?;
        let jv = args.first().map(|a| js_to_json(a, c)).transpose()?.unwrap_or(Value::Null);
        let pad = parse_edges_value(&jv);
        with_bridge_mut(c, |b| {
            ensure_mutations_allowed(b, "node.layout.padding")?;
            if let Some(n) = find_node_any_mut(b, id) {
                n.layout.get_or_insert_with(Layout::default).padding = pad;
                b.mutations_applied += 1;
            }
            Ok(JsValue::undefined())
        })
    });

    let g_align = make_getter(ctx, |this, _, c| {
        let id = extract_node_id(this, c)?;
        with_bridge(c, |b| {
            let s = match find_node_any(b, id).and_then(|n| n.layout.as_ref()).map(|l| l.align).unwrap_or_default() {
                LayoutAlign::Start => "start",
                LayoutAlign::Center => "center",
                LayoutAlign::End => "end",
                LayoutAlign::Stretch => "stretch",
            };
            Ok(JsValue::from(js_string!(s)))
        })
    });
    let s_align = make_setter(ctx, |this, args, c| {
        let id = extract_node_id(this, c)?;
        let s = args.first().map(|a| a.to_string(c)).transpose()?.map(|x| x.to_std_string_escaped()).unwrap_or_default();
        let align = match s.trim().to_ascii_lowercase().as_str() {
            "center" => LayoutAlign::Center,
            "end" => LayoutAlign::End,
            "stretch" => LayoutAlign::Stretch,
            _ => LayoutAlign::Start,
        };
        with_bridge_mut(c, |b| {
            ensure_mutations_allowed(b, "node.layout.align")?;
            if let Some(n) = find_node_any_mut(b, id) {
                n.layout.get_or_insert_with(Layout::default).align = align;
                b.mutations_applied += 1;
            }
            Ok(JsValue::undefined())
        })
    });

    let g_just = make_getter(ctx, |this, _, c| {
        let id = extract_node_id(this, c)?;
        with_bridge(c, |b| {
            let s = match find_node_any(b, id).and_then(|n| n.layout.as_ref()).map(|l| l.justify).unwrap_or_default() {
                LayoutJustify::Start => "start",
                LayoutJustify::Center => "center",
                LayoutJustify::End => "end",
                LayoutJustify::SpaceBetween => "space_between",
                LayoutJustify::SpaceAround => "space_around",
                LayoutJustify::SpaceEvenly => "space_evenly",
            };
            Ok(JsValue::from(js_string!(s)))
        })
    });
    let s_just = make_setter(ctx, |this, args, c| {
        let id = extract_node_id(this, c)?;
        let s = args.first().map(|a| a.to_string(c)).transpose()?.map(|x| x.to_std_string_escaped()).unwrap_or_default();
        let j = match s.trim().to_ascii_lowercase().as_str() {
            "center" => LayoutJustify::Center,
            "end" => LayoutJustify::End,
            "space_between" | "space-between" => LayoutJustify::SpaceBetween,
            "space_around" | "space-around" => LayoutJustify::SpaceAround,
            "space_evenly" | "space-evenly" => LayoutJustify::SpaceEvenly,
            _ => LayoutJustify::Start,
        };
        with_bridge_mut(c, |b| {
            ensure_mutations_allowed(b, "node.layout.justify")?;
            if let Some(n) = find_node_any_mut(b, id) {
                n.layout.get_or_insert_with(Layout::default).justify = j;
                b.mutations_applied += 1;
            }
            Ok(JsValue::undefined())
        })
    });

    let g_cols = make_getter(ctx, |this, _, c| {
        let id = extract_node_id(this, c)?;
        with_bridge(c, |b| {
            Ok(match find_node_any(b, id).and_then(|n| n.layout.as_ref()).and_then(|l| l.columns) {
                Some(x) => JsValue::from(x as i32),
                None => JsValue::null(),
            })
        })
    });
    let s_cols = make_setter(ctx, |this, args, c| {
        let id = extract_node_id(this, c)?;
        let first = args.first().cloned().unwrap_or(JsValue::null());
        let cols = if first.is_null() || first.is_undefined() {
            None
        } else {
            Some(first.to_number(c)?.round().max(1.0) as u32)
        };
        with_bridge_mut(c, |b| {
            ensure_mutations_allowed(b, "node.layout.columns")?;
            if let Some(n) = find_node_any_mut(b, id) {
                n.layout.get_or_insert_with(Layout::default).columns = cols;
                b.mutations_applied += 1;
            }
            Ok(JsValue::undefined())
        })
    });

    let g_wrap = make_getter(ctx, |this, _, c| {
        let id = extract_node_id(this, c)?;
        with_bridge(c, |b| {
            Ok(JsValue::from(find_node_any(b, id).and_then(|n| n.layout.as_ref()).map(|l| l.wrap).unwrap_or(false)))
        })
    });
    let s_wrap = make_setter(ctx, |this, args, c| {
        let id = extract_node_id(this, c)?;
        let v = args.first().map(|a| a.to_boolean()).unwrap_or(false);
        with_bridge_mut(c, |b| {
            ensure_mutations_allowed(b, "node.layout.wrap")?;
            if let Some(n) = find_node_any_mut(b, id) {
                n.layout.get_or_insert_with(Layout::default).wrap = v;
                b.mutations_applied += 1;
            }
            Ok(JsValue::undefined())
        })
    });

    ObjectInitializer::new(ctx)
        .property(js_string!(NODE_ID_KEY), js_string!(id.to_string()), Attribute::READONLY)
        .accessor(js_string!("enabled"), Some(g_en), Some(s_en), Attribute::all())
        .accessor(js_string!("mode"), Some(g_mode), Some(s_mode), Attribute::all())
        .accessor(js_string!("direction"), Some(g_dir), Some(s_dir), Attribute::all())
        .accessor(js_string!("gap"), Some(g_gap), Some(s_gap), Attribute::all())
        .accessor(js_string!("padding"), Some(g_pad), Some(s_pad), Attribute::all())
        .accessor(js_string!("align"), Some(g_align), Some(s_align), Attribute::all())
        .accessor(js_string!("justify"), Some(g_just), Some(s_just), Attribute::all())
        .accessor(js_string!("columns"), Some(g_cols), Some(s_cols), Attribute::all())
        .accessor(js_string!("wrap"), Some(g_wrap), Some(s_wrap), Attribute::all())
        .function(NativeFunction::from_fn_ptr(layout_fn_clear), js_string!("clear"), 0)
        .build()
}

fn layout_fn_clear(this: &JsValue, _args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let id = extract_node_id(this, ctx)?;
    with_bridge_mut(ctx, |b| {
        ensure_mutations_allowed(b, "node.layout.clear")?;
        if let Some(n) = find_node_any_mut(b, id) {
            n.layout = None;
            b.mutations_applied += 1;
        }
        Ok(JsValue::undefined())
    })
}

pub(crate) fn parse_edges_value(v: &Value) -> Edges {
    if let Some(num) = v.as_f64() {
        Edges::all(num as f32)
    } else if let Some(arr) = v.as_array() {
        match arr.len() {
            1 => Edges::all(arr[0].as_f64().unwrap_or(0.0) as f32),
            2 => {
                let vert = arr[0].as_f64().unwrap_or(0.0) as f32;
                let horiz = arr[1].as_f64().unwrap_or(0.0) as f32;
                Edges { top: vert, right: horiz, bottom: vert, left: horiz }
            }
            _ if arr.len() >= 4 => Edges {
                top: arr[0].as_f64().unwrap_or(0.0) as f32,
                right: arr[1].as_f64().unwrap_or(0.0) as f32,
                bottom: arr[2].as_f64().unwrap_or(0.0) as f32,
                left: arr[3].as_f64().unwrap_or(0.0) as f32,
            },
            _ => Edges::ZERO,
        }
    } else if let Some(obj) = v.as_object() {
        Edges {
            top: obj.get("top").and_then(Value::as_f64).unwrap_or(0.0) as f32,
            right: obj.get("right").and_then(Value::as_f64).unwrap_or(0.0) as f32,
            bottom: obj.get("bottom").and_then(Value::as_f64).unwrap_or(0.0) as f32,
            left: obj.get("left").and_then(Value::as_f64).unwrap_or(0.0) as f32,
        }
    } else {
        Edges::ZERO
    }
}

// ============================================================================
// 4. node.transition — Kontrol Node Transisi
// ============================================================================

pub(crate) fn build_transition_proxy(id: Uuid, ctx: &mut Context) -> JsObject {
    let g_id = make_getter(ctx, |this, _, c| {
        let id = extract_node_id(this, c)?;
        with_bridge(c, |b| {
            let s = find_node_any(b, id).and_then(|n| match &n.content {
                Content::Transition(tr) => Some(tr.id.clone()),
                _ => None,
            }).unwrap_or_default();
            Ok(JsValue::from(js_string!(s)))
        })
    });
    let s_id = make_setter(ctx, |this, args, c| {
        let id = extract_node_id(this, c)?;
        let v = args.first().map(|a| a.to_string(c)).transpose()?.map(|s| s.to_std_string_escaped()).unwrap_or_default();
        with_bridge_mut(c, |b| {
            ensure_mutations_allowed(b, "node.transition.id")?;
            if let Some(n) = find_node_any_mut(b, id) {
                if let Content::Transition(ref mut tr) = n.content {
                    tr.id = v;
                    b.mutations_applied += 1;
                }
            }
            Ok(JsValue::undefined())
        })
    });

    let g_ease = make_getter(ctx, |this, _, c| {
        let id = extract_node_id(this, c)?;
        with_bridge(c, |b| {
            let s = find_node_any(b, id).and_then(|n| match &n.content {
                Content::Transition(tr) => Some(rona_base::presets::easing::label_key(&tr.easing).to_string()),
                _ => None,
            }).unwrap_or_else(|| "ease_in_out".to_string());
            Ok(JsValue::from(js_string!(s)))
        })
    });
    let s_ease = make_setter(ctx, |this, args, c| {
        let id = extract_node_id(this, c)?;
        let s = args.first().map(|a| a.to_string(c)).transpose()?.map(|x| x.to_std_string_escaped()).unwrap_or_default();
        let easing = parse_easing_any(&s);
        with_bridge_mut(c, |b| {
            ensure_mutations_allowed(b, "node.transition.easing")?;
            if let Some(n) = find_node_any_mut(b, id) {
                if let Content::Transition(ref mut tr) = n.content {
                    tr.easing = easing;
                    b.mutations_applied += 1;
                }
            }
            Ok(JsValue::undefined())
        })
    });

    let g_params = make_getter(ctx, |this, _, c| {
        let id = extract_node_id(this, c)?;
        let val = with_bridge(c, |b| {
            let v = find_node_any(b, id).and_then(|n| match &n.content {
                Content::Transition(tr) => {
                    let mut m = Map::new();
                    for (k, pv) in &tr.params {
                        if let Ok(jv) = serde_json::to_value(pv.fallback()) {
                            m.insert(k.clone(), jv);
                        }
                    }
                    Some(Value::Object(m))
                }
                _ => None,
            }).unwrap_or_else(|| Value::Object(Map::new()));
            Ok(v)
        })?;
        json_to_js(&val, c)
    });
    let s_params = make_setter(ctx, |this, args, c| {
        let id = extract_node_id(this, c)?;
        let jv = args.first().map(|a| js_to_json(a, c)).transpose()?.unwrap_or(Value::Null);
        let Some(map) = jv.as_object() else {
            return Ok(JsValue::undefined());
        };
        with_bridge_mut(c, |b| {
            ensure_mutations_allowed(b, "node.transition.params")?;
            if let Some(n) = find_node_any_mut(b, id) {
                if let Content::Transition(ref mut tr) = n.content {
                    for (k, v) in map {
                        if let Some(pv) = parse_param_value(v) {
                            tr.params.insert(k.clone(), Bindable::Static(pv));
                        }
                    }
                    b.mutations_applied += 1;
                }
            }
            Ok(JsValue::undefined())
        })
    });

    ObjectInitializer::new(ctx)
        .property(js_string!(NODE_ID_KEY), js_string!(id.to_string()), Attribute::READONLY)
        .accessor(js_string!("id"), Some(g_id), Some(s_id), Attribute::all())
        .accessor(js_string!("easing"), Some(g_ease), Some(s_ease), Attribute::all())
        .accessor(js_string!("params"), Some(g_params), Some(s_params), Attribute::all())
        .build()
}

// ============================================================================
// 5. Ekstensi Metode & Properti pada node.style, node.path, node.textStyle,
//    node.frame, node.transform, node.anim, node, dan scene
// ============================================================================

pub(crate) fn attach_style_extensions(init: &mut ObjectInitializer<'_>) {
    let g_sa = make_getter(init.context(), |this, _, c| {
        let id = extract_node_id(this, c)?;
        with_bridge(c, |b| {
            let s = match find_node_any(b, id).and_then(|n| n.style.strokes.first()).map(|st| st.align).unwrap_or_default() {
                StrokeAlign::Inside => "inside",
                StrokeAlign::Outside => "outside",
                StrokeAlign::Center => "center",
            };
            Ok(JsValue::from(js_string!(s)))
        })
    });
    let s_sa = make_setter(init.context(), |this, args, c| {
        let id = extract_node_id(this, c)?;
        let s = args.first().map(|a| a.to_string(c)).transpose()?.map(|x| x.to_std_string_escaped()).unwrap_or_default();
        let align = match s.trim().to_ascii_lowercase().as_str() {
            "inside" => StrokeAlign::Inside,
            "outside" => StrokeAlign::Outside,
            _ => StrokeAlign::Center,
        };
        with_bridge_mut(c, |b| {
            ensure_mutations_allowed(b, "node.style.strokeAlign")?;
            if let Some(n) = find_node_any_mut(b, id) {
                if n.style.strokes.is_empty() {
                    n.style.strokes.push(StrokeSpec::default());
                }
                n.style.strokes[0].align = align;
                b.mutations_applied += 1;
            }
            Ok(JsValue::undefined())
        })
    });

    let g_cap = make_getter(init.context(), |this, _, c| {
        let id = extract_node_id(this, c)?;
        with_bridge(c, |b| {
            let s = match find_node_any(b, id).and_then(|n| n.style.strokes.first()).map(|st| st.line_cap).unwrap_or_default() {
                LineCap::Butt => "butt",
                LineCap::Square => "square",
                LineCap::Round => "round",
            };
            Ok(JsValue::from(js_string!(s)))
        })
    });
    let s_cap = make_setter(init.context(), |this, args, c| {
        let id = extract_node_id(this, c)?;
        let s = args.first().map(|a| a.to_string(c)).transpose()?.map(|x| x.to_std_string_escaped()).unwrap_or_default();
        let cap = match s.trim().to_ascii_lowercase().as_str() {
            "butt" => LineCap::Butt,
            "square" => LineCap::Square,
            _ => LineCap::Round,
        };
        with_bridge_mut(c, |b| {
            ensure_mutations_allowed(b, "node.style.strokeCap")?;
            if let Some(n) = find_node_any_mut(b, id) {
                if n.style.strokes.is_empty() {
                    n.style.strokes.push(StrokeSpec::default());
                }
                n.style.strokes[0].line_cap = cap;
                b.mutations_applied += 1;
            }
            Ok(JsValue::undefined())
        })
    });

    let g_join = make_getter(init.context(), |this, _, c| {
        let id = extract_node_id(this, c)?;
        with_bridge(c, |b| {
            let s = match find_node_any(b, id).and_then(|n| n.style.strokes.first()).map(|st| st.line_join).unwrap_or_default() {
                LineJoin::Miter => "miter",
                LineJoin::Bevel => "bevel",
                LineJoin::Round => "round",
            };
            Ok(JsValue::from(js_string!(s)))
        })
    });
    let s_join = make_setter(init.context(), |this, args, c| {
        let id = extract_node_id(this, c)?;
        let s = args.first().map(|a| a.to_string(c)).transpose()?.map(|x| x.to_std_string_escaped()).unwrap_or_default();
        let join = match s.trim().to_ascii_lowercase().as_str() {
            "miter" => LineJoin::Miter,
            "bevel" => LineJoin::Bevel,
            _ => LineJoin::Round,
        };
        with_bridge_mut(c, |b| {
            ensure_mutations_allowed(b, "node.style.strokeJoin")?;
            if let Some(n) = find_node_any_mut(b, id) {
                if n.style.strokes.is_empty() {
                    n.style.strokes.push(StrokeSpec::default());
                }
                n.style.strokes[0].line_join = join;
                b.mutations_applied += 1;
            }
            Ok(JsValue::undefined())
        })
    });

    let g_dash = make_getter(init.context(), |this, _, c| {
        let id = extract_node_id(this, c)?;
        let val = with_bridge(c, |b| {
            Ok(find_node_any(b, id)
                .and_then(|n| n.style.strokes.first())
                .and_then(|st| st.dash.as_ref())
                .map(|d| json!(d.pattern))
                .unwrap_or(Value::Null))
        })?;
        json_to_js(&val, c)
    });
    let s_dash = make_setter(init.context(), |this, args, c| {
        let id = extract_node_id(this, c)?;
        let first = args.first().cloned().unwrap_or(JsValue::null());
        let next = if first.is_null() || first.is_undefined() {
            None
        } else {
            let jv = js_to_json(&first, c)?;
            if let Some(arr) = jv.as_array() {
                let pat: Vec<f32> = arr.iter().filter_map(Value::as_f64).map(|x| x.max(0.0) as f32).collect();
                if pat.is_empty() { None } else { Some(pat) }
            } else {
                None
            }
        };
        with_bridge_mut(c, |b| {
            ensure_mutations_allowed(b, "node.style.strokeDash")?;
            if let Some(n) = find_node_any_mut(b, id) {
                if n.style.strokes.is_empty() {
                    n.style.strokes.push(StrokeSpec::default());
                }
                let prev_off = n.style.strokes[0].dash.as_ref().map(|d| d.offset).unwrap_or(0.0);
                n.style.strokes[0].dash = next.map(|pattern| DashSpec { pattern, offset: prev_off });
                b.mutations_applied += 1;
            }
            Ok(JsValue::undefined())
        })
    });

    let g_dash_off = make_getter(init.context(), |this, _, c| {
        let id = extract_node_id(this, c)?;
        with_bridge(c, |b| {
            let v = find_node_any(b, id)
                .and_then(|n| n.style.strokes.first())
                .and_then(|st| st.dash.as_ref())
                .map(|d| d.offset)
                .unwrap_or(0.0);
            Ok(JsValue::from(f64::from(v)))
        })
    });
    let s_dash_off = make_setter(init.context(), |this, args, c| {
        let id = extract_node_id(this, c)?;
        let v = args.first().map(|a| a.to_number(c)).transpose()?.unwrap_or(0.0) as f32;
        with_bridge_mut(c, |b| {
            ensure_mutations_allowed(b, "node.style.strokeDashOffset")?;
            if let Some(n) = find_node_any_mut(b, id) {
                if let Some(st) = n.style.strokes.first_mut() {
                    if let Some(ref mut d) = st.dash {
                        d.offset = v;
                        b.mutations_applied += 1;
                    }
                }
            }
            Ok(JsValue::undefined())
        })
    });

    let g_strokes = make_getter(init.context(), |this, _, c| {
        let id = extract_node_id(this, c)?;
        let val = with_bridge(c, |b| {
            Ok(find_node_any(b, id)
                .and_then(|n| serde_json::to_value(&n.style.strokes).ok())
                .unwrap_or_else(|| Value::Array(Vec::new())))
        })?;
        json_to_js(&val, c)
    });
    let s_strokes = make_setter(init.context(), |this, args, c| {
        let id = extract_node_id(this, c)?;
        let jv = args.first().map(|a| js_to_json(a, c)).transpose()?.unwrap_or(Value::Null);
        let parsed: Vec<StrokeSpec> = serde_json::from_value(jv)
            .map_err(|e| err_msg(format!("Format style.strokes tidak valid: {e}")))?;
        with_bridge_mut(c, |b| {
            ensure_mutations_allowed(b, "node.style.strokes")?;
            if let Some(n) = find_node_any_mut(b, id) {
                n.style.strokes = parsed;
                b.mutations_applied += 1;
            }
            Ok(JsValue::undefined())
        })
    });

    let g_fills = make_getter(init.context(), |this, _, c| {
        let id = extract_node_id(this, c)?;
        let val = with_bridge(c, |b| {
            Ok(find_node_any(b, id)
                .and_then(|n| serde_json::to_value(&n.style.fills).ok())
                .unwrap_or_else(|| Value::Array(Vec::new())))
        })?;
        json_to_js(&val, c)
    });
    let s_fills = make_setter(init.context(), |this, args, c| {
        let id = extract_node_id(this, c)?;
        let jv = args.first().map(|a| js_to_json(a, c)).transpose()?.unwrap_or(Value::Null);
        let parsed: Vec<Bindable<Paint>> = serde_json::from_value(jv)
            .map_err(|e| err_msg(format!("Format style.fills tidak valid: {e}")))?;
        with_bridge_mut(c, |b| {
            ensure_mutations_allowed(b, "node.style.fills")?;
            if let Some(n) = find_node_any_mut(b, id) {
                n.style.fills = parsed;
                b.mutations_applied += 1;
            }
            Ok(JsValue::undefined())
        })
    });

    let g_crop = make_getter(init.context(), |this, _, c| {
        let id = extract_node_id(this, c)?;
        let val = with_bridge(c, |b| {
            Ok(find_node_any(b, id)
                .and_then(|n| n.style.crop)
                .map(|cr| json!({ "top": cr.top, "right": cr.right, "bottom": cr.bottom, "left": cr.left }))
                .unwrap_or(Value::Null))
        })?;
        json_to_js(&val, c)
    });
    let s_crop = make_setter(init.context(), |this, args, c| {
        let id = extract_node_id(this, c)?;
        let first = args.first().cloned().unwrap_or(JsValue::null());
        let next = if first.is_null() || first.is_undefined() {
            None
        } else {
            Some(parse_edges_value(&js_to_json(&first, c)?))
        };
        with_bridge_mut(c, |b| {
            ensure_mutations_allowed(b, "node.style.crop")?;
            if let Some(n) = find_node_any_mut(b, id) {
                n.style.crop = next;
                b.mutations_applied += 1;
            }
            Ok(JsValue::undefined())
        })
    });

    let g_masks = make_getter(init.context(), |this, _, c| {
        let id = extract_node_id(this, c)?;
        let val = with_bridge(c, |b| {
            Ok(find_node_any(b, id)
                .and_then(|n| serde_json::to_value(&n.style.masks).ok())
                .unwrap_or_else(|| Value::Array(Vec::new())))
        })?;
        json_to_js(&val, c)
    });

    let g_warp = make_getter(init.context(), |this, _, c| {
        let id = extract_node_id(this, c)?;
        let val = with_bridge(c, |b| {
            Ok(find_node_any(b, id)
                .and_then(|n| n.style.warp.as_ref())
                .and_then(|w| serde_json::to_value(w).ok())
                .unwrap_or(Value::Null))
        })?;
        json_to_js(&val, c)
    });
    let s_warp = make_setter(init.context(), |this, args, c| {
        let id = extract_node_id(this, c)?;
        let first = args.first().cloned().unwrap_or(JsValue::null());
        let next = if first.is_null() || first.is_undefined() {
            None
        } else {
            let mesh: WarpMesh = serde_json::from_value(js_to_json(&first, c)?)
                .map_err(|e| err_msg(format!("Format style.warp (WarpMesh) tidak valid: {e}")))?;
            Some(mesh)
        };
        with_bridge_mut(c, |b| {
            ensure_mutations_allowed(b, "node.style.warp")?;
            if let Some(n) = find_node_any_mut(b, id) {
                n.style.warp = next;
                b.mutations_applied += 1;
            }
            Ok(JsValue::undefined())
        })
    });

    let g_wi = make_getter(init.context(), |this, _, c| {
        let id = extract_node_id(this, c)?;
        with_bridge(c, |b| {
            let v = find_node_any(b, id)
                .and_then(|n| n.style.warp.as_ref())
                .map(|w| *w.intensity.fallback())
                .unwrap_or(0.0);
            Ok(JsValue::from(f64::from(v)))
        })
    });
    let s_wi = make_setter(init.context(), |this, args, c| {
        let id = extract_node_id(this, c)?;
        let v = args.first().map(|a| a.to_number(c)).transpose()?.unwrap_or(1.0).clamp(-2.0, 2.0) as f32;
        with_bridge_mut(c, |b| {
            ensure_mutations_allowed(b, "node.style.warpIntensity")?;
            if let Some(n) = find_node_any_mut(b, id) {
                if let Some(ref mut w) = n.style.warp {
                    w.intensity = Bindable::Static(v);
                    b.mutations_applied += 1;
                }
            }
            Ok(JsValue::undefined())
        })
    });

    init
        .accessor(js_string!("strokeAlign"), Some(g_sa), Some(s_sa), Attribute::all())
        .accessor(js_string!("strokeCap"), Some(g_cap), Some(s_cap), Attribute::all())
        .accessor(js_string!("strokeJoin"), Some(g_join), Some(s_join), Attribute::all())
        .accessor(js_string!("strokeDash"), Some(g_dash), Some(s_dash), Attribute::all())
        .accessor(js_string!("strokeDashOffset"), Some(g_dash_off), Some(s_dash_off), Attribute::all())
        .accessor(js_string!("strokes"), Some(g_strokes), Some(s_strokes), Attribute::all())
        .accessor(js_string!("fills"), Some(g_fills), Some(s_fills), Attribute::all())
        .accessor(js_string!("crop"), Some(g_crop), Some(s_crop), Attribute::all())
        .accessor(js_string!("masks"), Some(g_masks), None, Attribute::all())
        .accessor(js_string!("warp"), Some(g_warp), Some(s_warp), Attribute::all())
        .accessor(js_string!("warpIntensity"), Some(g_wi), Some(s_wi), Attribute::all())
        .function(NativeFunction::from_fn_ptr(style_fn_set_conic_gradient), js_string!("setConicGradient"), 3)
        .function(NativeFunction::from_fn_ptr(style_fn_add_mask), js_string!("addMask"), 2)
        .function(NativeFunction::from_fn_ptr(style_fn_clear_masks), js_string!("clearMasks"), 0)
        .function(NativeFunction::from_fn_ptr(style_fn_set_warp), js_string!("setWarp"), 5);
}

fn style_fn_set_conic_gradient(this: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let id = extract_node_id(this, ctx)?;
    let stops_val = args.first().map(|a| js_to_json(a, ctx)).transpose()?.unwrap_or(Value::Null);
    let stops = parse_gradient_stops(&stops_val);
    if stops.is_empty() {
        return Err(err_msg("setConicGradient membutuhkan array stops [[pos, \"#hex\"], ...]"));
    }
    let center_val = args.get(1).and_then(|a| if a.is_undefined() || a.is_null() { None } else { js_to_json(a, ctx).ok() });
    let angle = args.get(2).and_then(|a| if a.is_undefined() || a.is_null() { None } else { a.to_number(ctx).ok() }).unwrap_or(0.0) as f32;
    let center = parse_vec2(center_val.as_ref(), Vec2::HALF);
    with_bridge_mut(ctx, |b| {
        ensure_mutations_allowed(b, "node.style.setConicGradient")?;
        if let Some(n) = find_node_any_mut(b, id) {
            n.style.fills = vec![Bindable::Static(Paint::ConicGradient {
                center,
                start_angle_deg: angle,
                stops,
            })];
            b.mutations_applied += 1;
        }
        Ok(JsValue::undefined())
    })
}

fn style_fn_add_mask(this: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let id = extract_node_id(this, ctx)?;
    let mask_target = args.first().ok_or_else(|| err_msg("addMask membutuhkan node atau UUID mask"))?;
    let mask_uuid = if let Some(obj) = mask_target.as_object() {
        if let Ok(mid) = extract_node_id(&JsValue::from(obj.clone()), ctx) {
            mid
        } else {
            return Err(err_msg("Objek target mask bukan SceneNode valid"));
        }
    } else {
        let s = mask_target.to_string(ctx)?.to_std_string_escaped();
        Uuid::parse_str(s.trim()).map_err(|_| err_msg("UUID mask tidak valid"))?
    };
    let opts = args.get(1).and_then(|a| if a.is_undefined() || a.is_null() { None } else { js_to_json(a, ctx).ok() });
    let mut spec = MaskSpec {
        mask_node_id: Some(mask_uuid),
        kind: MaskKind::Alpha,
        mode: MaskCombineMode::Intersect,
        feather: 0.0,
        keep_mask_visible: false,
    };
    if let Some(obj) = opts.as_ref().and_then(Value::as_object) {
        if let Some(k) = obj.get("kind").and_then(Value::as_str) {
            spec.kind = match k.to_ascii_lowercase().as_str() {
                "luma" | "luminance" => MaskKind::Luminance,
                "alpha_inverted" | "inverted_alpha" => MaskKind::InvertedAlpha,
                "luma_inverted" | "luminance_inverted" | "inverted_luminance" => MaskKind::InvertedLuminance,
                _ => MaskKind::Alpha,
            };
        }
        if let Some(m) = obj.get("mode").or_else(|| obj.get("combineMode")).and_then(Value::as_str) {
            spec.mode = match m.to_ascii_lowercase().as_str() {
                "add" | "union" => MaskCombineMode::Add,
                "subtract" => MaskCombineMode::Subtract,
                _ => MaskCombineMode::Intersect,
            };
        }
        if let Some(f) = obj.get("feather").and_then(Value::as_f64) {
            spec.feather = (f as f32).max(0.0);
        }
        if let Some(kv) = obj.get("keepMaskVisible").or_else(|| obj.get("keep_mask_visible")).and_then(Value::as_bool) {
            spec.keep_mask_visible = kv;
        }
    }
    with_bridge_mut(ctx, |b| {
        ensure_mutations_allowed(b, "node.style.addMask")?;
        if let Some(n) = find_node_any_mut(b, id) {
            n.style.masks.push(spec);
            let new_len = n.style.masks.len() as i32;
            b.mutations_applied += 1;
            return Ok(JsValue::from(new_len));
        }
        Ok(JsValue::from(0))
    })
}

fn style_fn_clear_masks(this: &JsValue, _args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let id = extract_node_id(this, ctx)?;
    with_bridge_mut(ctx, |b| {
        ensure_mutations_allowed(b, "node.style.clearMasks")?;
        if let Some(n) = find_node_any_mut(b, id) {
            n.style.masks.clear();
            b.mutations_applied += 1;
        }
        Ok(JsValue::undefined())
    })
}

fn style_fn_set_warp(this: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let id = extract_node_id(this, ctx)?;
    let first = args.first().cloned().unwrap_or(JsValue::null());
    if first.is_null() || first.is_undefined() {
        return with_bridge_mut(ctx, |b| {
            ensure_mutations_allowed(b, "node.style.setWarp")?;
            if let Some(n) = find_node_any_mut(b, id) {
                n.style.warp = None;
                b.mutations_applied += 1;
            }
            Ok(JsValue::undefined())
        });
    }
    let mesh = if let Some(s) = first.as_string() {
        let preset = s.to_std_string_escaped();
        let bend = args.get(1).and_then(|a| a.to_number(ctx).ok()).unwrap_or(0.5) as f32;
        let hd = args.get(2).and_then(|a| a.to_number(ctx).ok()).unwrap_or(0.0) as f32;
        let vd = args.get(3).and_then(|a| a.to_number(ctx).ok()).unwrap_or(0.0) as f32;
        let intensity = args.get(4).and_then(|a| a.to_number(ctx).ok()).unwrap_or(1.0) as f32;
        let mut m = rona_base::presets::warp::resolve(&preset, bend, hd, vd)
            .ok_or_else(|| err_msg(format!("Preset warp tidak dikenal: {preset}")))?;
        m.intensity = Bindable::Static(intensity.clamp(-2.0, 2.0));
        m
    } else {
        serde_json::from_value::<WarpMesh>(js_to_json(&first, ctx)?)
            .map_err(|e| err_msg(format!("Objek WarpMesh tidak valid: {e}")))?
    };
    with_bridge_mut(ctx, |b| {
        ensure_mutations_allowed(b, "node.style.setWarp")?;
        if let Some(n) = find_node_any_mut(b, id) {
            n.style.warp = Some(mesh);
            b.mutations_applied += 1;
        }
        Ok(JsValue::undefined())
    })
}

pub(crate) fn attach_path_extensions(init: &mut ObjectInitializer<'_>) {
    let g_net = make_getter(init.context(), |this, _, c| {
        let id = extract_node_id(this, c)?;
        let val = with_bridge(c, |b| {
            Ok(find_node_any(b, id).and_then(|n| match &n.content {
                Content::Shape { geometry: ShapeGeometry::Path { network: Some(net), .. }, .. } => serde_json::to_value(net).ok(),
                _ => None,
            }).unwrap_or(Value::Null))
        })?;
        json_to_js(&val, c)
    });
    let s_net = make_setter(init.context(), |this, args, c| {
        let id = extract_node_id(this, c)?;
        let first = args.first().cloned().unwrap_or(JsValue::null());
        let next = if first.is_null() || first.is_undefined() {
            None
        } else {
            let net: VectorNetwork = serde_json::from_value(js_to_json(&first, c)?)
                .map_err(|e| err_msg(format!("Format VectorNetwork tidak valid: {e}")))?;
            Some(net)
        };
        with_bridge_mut(c, |b| {
            ensure_mutations_allowed(b, "node.path.vectorNetwork")?;
            if let Some(n) = find_node_any_mut(b, id) {
                if let Content::Shape { geometry: ShapeGeometry::Path { ref mut network, .. }, .. } = n.content {
                    *network = next;
                    b.mutations_applied += 1;
                }
            }
            Ok(JsValue::undefined())
        })
    });

    let g_wp = make_getter(init.context(), |this, _, c| {
        let id = extract_node_id(this, c)?;
        let val = with_bridge(c, |b| {
            Ok(find_node_any(b, id).and_then(|n| match &n.content {
                Content::Shape { geometry: ShapeGeometry::Path { network: Some(net), .. }, .. } => serde_json::to_value(&net.width_profile).ok(),
                _ => None,
            }).unwrap_or_else(|| Value::Array(Vec::new())))
        })?;
        json_to_js(&val, c)
    });
    let s_wp = make_setter(init.context(), |this, args, c| {
        let id = extract_node_id(this, c)?;
        let jv = args.first().map(|a| js_to_json(a, c)).transpose()?.unwrap_or(Value::Null);
        let pts: Vec<WidthProfilePoint> = serde_json::from_value(jv)
            .map_err(|e| err_msg(format!("Format widthProfile tidak valid: {e}")))?;
        with_bridge_mut(c, |b| {
            ensure_mutations_allowed(b, "node.path.widthProfile")?;
            if let Some(n) = find_node_any_mut(b, id) {
                if let Content::Shape { geometry: ShapeGeometry::Path { ref mut network, ref d, .. }, .. } = n.content {
                    let net = network.get_or_insert_with(|| VectorNetwork::from_svg_path(d.fallback()));
                    net.width_profile = pts;
                    b.mutations_applied += 1;
                }
            }
            Ok(JsValue::undefined())
        })
    });

    init
        .accessor(js_string!("vectorNetwork"), Some(g_net), Some(s_net), Attribute::all())
        .accessor(js_string!("widthProfile"), Some(g_wp), Some(s_wp), Attribute::all());
}

pub(crate) fn attach_text_style_extensions(init: &mut ObjectInitializer<'_>) {
    let g_path = make_getter(init.context(), |this, _, c| {
        let id = extract_node_id(this, c)?;
        let val = with_bridge(c, |b| {
            Ok(find_node_any(b, id).and_then(|n| match &n.content {
                Content::Text(d) => d.path.as_ref().and_then(|p| serde_json::to_value(p).ok()),
                _ => None,
            }).unwrap_or(Value::Null))
        })?;
        json_to_js(&val, c)
    });
    let s_path = make_setter(init.context(), |this, args, c| {
        text_style_fn_set_path(this, args, c)
    });

    init
        .accessor(js_string!("path"), Some(g_path), Some(s_path), Attribute::all())
        .function(NativeFunction::from_fn_ptr(text_style_fn_set_path), js_string!("setPath"), 1);
}

fn text_style_fn_set_path(this: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let id = extract_node_id(this, ctx)?;
    let first = args.first().cloned().unwrap_or(JsValue::null());
    let next = if first.is_null() || first.is_undefined() {
        None
    } else if let Some(s) = first.as_string() {
        Some(TextPathSpec { d: s.to_std_string_escaped(), ..Default::default() })
    } else {
        let jv = js_to_json(&first, ctx)?;
        let Some(obj) = jv.as_object() else {
            return Err(err_msg("textStyle.setPath membutuhkan string SVG d, objek { d, startOffset?, align?, side?, effect? }, atau null"));
        };
        let mut spec = TextPathSpec {
            d: obj.get("d").and_then(Value::as_str).unwrap_or("").to_string(),
            ..Default::default()
        };
        if let Some(off) = obj.get("startOffset").or_else(|| obj.get("start_offset")).and_then(Value::as_f64) {
            spec.start_offset = Bindable::Static(off as f32);
        }
        if let Some(a) = obj.get("align").and_then(Value::as_str) {
            spec.align = match a.to_ascii_lowercase().as_str() {
                "center" => TextPathAlign::Center,
                "ascender" | "top" => TextPathAlign::Ascender,
                "descender" | "bottom" => TextPathAlign::Descender,
                _ => TextPathAlign::Baseline,
            };
        }
        if let Some(sd) = obj.get("side").and_then(Value::as_str) {
            spec.side = match sd.to_ascii_lowercase().as_str() {
                "inside" | "right" | "bottom" => TextPathSide::Inside,
                _ => TextPathSide::Outside,
            };
        }
        if let Some(ef) = obj.get("effect").and_then(Value::as_str) {
            spec.effect = match ef.to_ascii_lowercase().as_str() {
                "skew" => TextPathEffect::Skew,
                "stair_step" | "stairstep" => TextPathEffect::StairStep,
                _ => TextPathEffect::Rainbow,
            };
        }
        Some(spec)
    };
    with_bridge_mut(ctx, |b| {
        ensure_mutations_allowed(b, "node.textStyle.setPath")?;
        if let Some(n) = find_node_any_mut(b, id) {
            if let Content::Text(ref mut d) = n.content {
                d.path = next;
                b.mutations_applied += 1;
            }
        }
        Ok(JsValue::undefined())
    })
}

pub(crate) fn attach_frame_extensions(init: &mut ObjectInitializer<'_>) {
    let g_pos = make_getter(init.context(), |this, _, c| {
        let id = extract_node_id(this, c)?;
        with_bridge(c, |b| {
            let s = match find_node_any(b, id).map(|n| n.frame.position).unwrap_or_default() {
                PositionMode::Flow => "flow",
                PositionMode::Absolute => "absolute",
            };
            Ok(JsValue::from(js_string!(s)))
        })
    });
    let s_pos = make_setter(init.context(), |this, args, c| {
        let id = extract_node_id(this, c)?;
        let s = args.first().map(|a| a.to_string(c)).transpose()?.map(|x| x.to_std_string_escaped()).unwrap_or_default();
        let pos = match s.trim().to_ascii_lowercase().as_str() {
            "flow" => PositionMode::Flow,
            _ => PositionMode::Absolute,
        };
        with_bridge_mut(c, |b| {
            ensure_mutations_allowed(b, "node.frame.position")?;
            if let Some(n) = find_node_any_mut(b, id) {
                n.frame.position = pos;
                b.mutations_applied += 1;
            }
            Ok(JsValue::undefined())
        })
    });

    let g_flex = make_getter(init.context(), |this, _, c| {
        let id = extract_node_id(this, c)?;
        let val = with_bridge(c, |b| {
            Ok(find_node_any(b, id)
                .and_then(|n| serde_json::to_value(&n.frame.flex).ok())
                .unwrap_or(Value::Null))
        })?;
        json_to_js(&val, c)
    });
    let s_flex = make_setter(init.context(), |this, args, c| {
        let id = extract_node_id(this, c)?;
        let jv = args.first().map(|a| js_to_json(a, c)).transpose()?.unwrap_or(Value::Null);
        let parsed: FlexItem = serde_json::from_value(jv)
            .map_err(|e| err_msg(format!("Format frame.flex tidak valid: {e}")))?;
        with_bridge_mut(c, |b| {
            ensure_mutations_allowed(b, "node.frame.flex")?;
            if let Some(n) = find_node_any_mut(b, id) {
                n.frame.flex = parsed;
                b.mutations_applied += 1;
            }
            Ok(JsValue::undefined())
        })
    });

    init
        .accessor(js_string!("position"), Some(g_pos), Some(s_pos), Attribute::all())
        .accessor(js_string!("flex"), Some(g_flex), Some(s_flex), Attribute::all());
}

pub(crate) fn attach_transform_extensions(init: &mut ObjectInitializer<'_>) {
    let g_ax = make_getter(init.context(), |this, _, c| {
        let id = extract_node_id(this, c)?;
        with_bridge(c, |b| Ok(JsValue::from(f64::from(find_node_any(b, id).map(|n| n.transform.anchor.x).unwrap_or(0.5)))))
    });
    let s_ax = make_setter(init.context(), |this, args, c| {
        let id = extract_node_id(this, c)?;
        let v = args.first().map(|a| a.to_number(c)).transpose()?.unwrap_or(0.5) as f32;
        with_bridge_mut(c, |b| {
            ensure_mutations_allowed(b, "node.transform.anchorX")?;
            if let Some(n) = find_node_any_mut(b, id) {
                n.transform.anchor.x = v;
                b.mutations_applied += 1;
            }
            Ok(JsValue::undefined())
        })
    });
    let g_ay = make_getter(init.context(), |this, _, c| {
        let id = extract_node_id(this, c)?;
        with_bridge(c, |b| Ok(JsValue::from(f64::from(find_node_any(b, id).map(|n| n.transform.anchor.y).unwrap_or(0.5)))))
    });
    let s_ay = make_setter(init.context(), |this, args, c| {
        let id = extract_node_id(this, c)?;
        let v = args.first().map(|a| a.to_number(c)).transpose()?.unwrap_or(0.5) as f32;
        with_bridge_mut(c, |b| {
            ensure_mutations_allowed(b, "node.transform.anchorY")?;
            if let Some(n) = find_node_any_mut(b, id) {
                n.transform.anchor.y = v;
                b.mutations_applied += 1;
            }
            Ok(JsValue::undefined())
        })
    });

    init
        .accessor(js_string!("anchorX"), Some(g_ax), Some(s_ax), Attribute::all())
        .accessor(js_string!("anchorY"), Some(g_ay), Some(s_ay), Attribute::all());
}

pub(crate) fn attach_anim_extensions(init: &mut ObjectInitializer<'_>) {
    let g_loop = make_getter(init.context(), |this, _, c| {
        let id = extract_node_id(this, c)?;
        let val = with_bridge(c, |b| {
            let ls = find_node_any(b, id)
                .and_then(|n| n.anim.tracks.values().next().map(|tr| tr.looping))
                .unwrap_or_default();
            Ok(json!({
                "mode": match ls.mode {
                    LoopMode::Repeat => "repeat",
                    LoopMode::PingPong => "ping_pong",
                    LoopMode::Clamp => "clamp",
                },
                "duration": ls.duration,
                "count": ls.count,
                "fitToDuration": ls.fit_to_duration,
            }))
        })?;
        json_to_js(&val, c)
    });
    let s_loop = make_setter(init.context(), |this, args, c| {
        let id = extract_node_id(this, c)?;
        let jv = args.first().map(|a| js_to_json(a, c)).transpose()?.unwrap_or(Value::Null);
        let Some(obj) = jv.as_object() else {
            return Ok(JsValue::undefined());
        };
        let mode = match obj.get("mode").and_then(Value::as_str).unwrap_or("clamp").to_ascii_lowercase().as_str() {
            "repeat" => LoopMode::Repeat,
            "ping_pong" | "pingpong" => LoopMode::PingPong,
            _ => LoopMode::Clamp,
        };
        let count = obj.get("count").and_then(Value::as_u64).map(|x| x as u32);
        let fit = obj
            .get("fitToDuration")
            .or_else(|| obj.get("fit_to_duration"))
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let duration = obj.get("duration").and_then(Value::as_f64);
        let spec = LoopSpec { mode, duration, count, fit_to_duration: fit };
        with_bridge_mut(c, |b| {
            ensure_mutations_allowed(b, "node.anim.loop")?;
            if let Some(n) = find_node_any_mut(b, id) {
                for tr in n.anim.tracks.values_mut() {
                    tr.looping = spec;
                }
                b.mutations_applied += 1;
            }
            Ok(JsValue::undefined())
        })
    });

    init
        .accessor(js_string!("loop"), Some(g_loop), Some(s_loop), Attribute::all())
        .function(NativeFunction::from_fn_ptr(anim_fn_eval), js_string!("eval"), 2);
}

fn anim_fn_eval(this: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let id = extract_node_id(this, ctx)?;
    let track_name = args.first().map(|a| a.to_string(ctx)).transpose()?.map(|s| s.to_std_string_escaped()).unwrap_or_default();
    let t_arg = args.get(1).and_then(|a| if a.is_undefined() || a.is_null() { None } else { a.to_number(ctx).ok() });
    let val = with_bridge(ctx, |b| {
        let Some(n) = find_node_any(b, id) else {
            return Ok(Value::Null);
        };
        let Some(tr) = n.anim.tracks.get(&track_name) else {
            return Ok(Value::Null);
        };
        let dur = n.timing.duration.unwrap_or(b.eval_ctx.duration).max(0.001);
        let local_t = t_arg.unwrap_or((b.eval_ctx.time - n.timing.start).max(0.0));
        Ok(match tr.evaluate(local_t, dur) {
            Some(AnimValue::Float(f)) => json!(f),
            Some(AnimValue::Vec2(v)) => json!([v.x, v.y]),
            Some(AnimValue::Color(col)) => json!(col.0),
            None => Value::Null,
        })
    })?;
    json_to_js(&val, ctx)
}

pub(crate) fn node_fn_set_shader(this: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let id = extract_node_id(this, ctx)?;
    let first = args.first().cloned().unwrap_or(JsValue::null());
    let next = if first.is_null() || first.is_undefined() {
        None
    } else {
        let code = first.to_string(ctx)?.to_std_string_escaped();
        Some(ShaderSource::Wgsl { code })
    };
    with_bridge_mut(ctx, |b| {
        ensure_mutations_allowed(b, "node.setShader")?;
        if let Some(n) = find_node_any_mut(b, id) {
            match &mut n.content {
                Content::Effect(fx) => {
                    fx.shader = next;
                    b.mutations_applied += 1;
                }
                Content::Transition(tr) => {
                    tr.shader = next;
                    b.mutations_applied += 1;
                }
                _ => return Err(err_msg("setShader hanya berlaku pada node bertipe effect atau transition")),
            }
        }
        Ok(JsValue::undefined())
    })
}

fn collect_track_point_nodes<'a>(node: &'a rona_core::Node, parent_start: f64, out: &mut Vec<(&'a rona_core::Node, f64)>) {
    let abs_start = parent_start + node.timing.start;
    if node.role.as_deref() == Some("track_point") {
        out.push((node, abs_start));
    }
    for c in &node.children {
        collect_track_point_nodes(c, abs_start, out);
    }
}

pub(crate) fn attach_scene_extensions(init: &mut ObjectInitializer<'_>) {
    let g_tracks = make_getter(init.context(), |_, _, c| {
        let val = with_bridge(c, |b| {
            let mut pts = Vec::new();
            collect_track_point_nodes(&b.scene.root, 0.0, &mut pts);
            let arr: Vec<Value> = pts
                .into_iter()
                .map(|(n, _)| {
                    json!({
                        "id": n.id.to_string(),
                        "name": n.name,
                        "x": n.frame.x.resolve(b.scene.width as f32).unwrap_or(0.0),
                        "y": n.frame.y.resolve(b.scene.height as f32).unwrap_or(0.0),
                        "keyframeCount": n.anim.tracks.get(rona_core::anim::prop::FRAME_X).map(|t| t.keyframes.len()).unwrap_or(0),
                    })
                })
                .collect();
            Ok(Value::Array(arr))
        })?;
        json_to_js(&val, c)
    });

    let g_pages = make_getter(init.context(), |_, _, c| {
        let val = with_bridge(c, |b| {
            let pages = b.scene.page_nodes();
            let arr: Vec<Value> = if pages.is_empty() {
                vec![json!({
                    "id": b.scene.root.id.to_string(),
                    "name": b.scene.root.name,
                    "width": b.scene.width,
                    "height": b.scene.height,
                    "visible": true,
                    "layerCount": b.scene.root.children.len(),
                })]
            } else {
                pages
                    .into_iter()
                    .map(|p| {
                        json!({
                            "id": p.id.to_string(),
                            "name": p.name,
                            "width": p.frame.width.resolve(b.scene.width as f32, b.scene.width as f32).round() as u32,
                            "height": p.frame.height.resolve(b.scene.height as f32, b.scene.height as f32).round() as u32,
                            "visible": p.visible,
                            "layerCount": p.children.len(),
                        })
                    })
                    .collect()
            };
            Ok(Value::Array(arr))
        })?;
        json_to_js(&val, c)
    });
    let g_page_idx = make_getter(init.context(), |_, _, c| {
        with_bridge(c, |b| Ok(JsValue::from(b.scene.active_page_index() as i32)))
    });
    let s_page_idx = make_setter(init.context(), |_, args, c| {
        let idx = args.first().map(|a| a.to_number(c)).transpose()?.unwrap_or(0.0).max(0.0) as usize;
        with_bridge_mut(c, |b| {
            ensure_mutations_allowed(b, "scene.activePageIndex")?;
            let _ = b.scene.set_active_page(idx);
            b.mutations_applied += 1;
            Ok(JsValue::undefined())
        })
    });

    let g_fonts = make_getter(init.context(), |_, _, c| {
        let val = with_bridge(c, |b| {
            Ok(serde_json::to_value(&b.scene.fonts).unwrap_or_else(|_| Value::Array(Vec::new())))
        })?;
        json_to_js(&val, c)
    });
    let s_fonts = make_setter(init.context(), |_, args, c| {
        let jv = args.first().map(|a| js_to_json(a, c)).transpose()?.unwrap_or(Value::Null);
        let parsed: Vec<FontSpec> = serde_json::from_value(jv)
            .map_err(|e| err_msg(format!("Format scene.fonts tidak valid: {e}")))?;
        with_bridge_mut(c, |b| {
            ensure_mutations_allowed(b, "scene.fonts")?;
            b.scene.fonts = parsed;
            b.mutations_applied += 1;
            Ok(JsValue::undefined())
        })
    });

    init
        .accessor(js_string!("tracks"), Some(g_tracks), None, Attribute::all())
        .accessor(js_string!("pages"), Some(g_pages), None, Attribute::all())
        .accessor(js_string!("activePageIndex"), Some(g_page_idx), Some(s_page_idx), Attribute::all())
        .accessor(js_string!("fonts"), Some(g_fonts), Some(s_fonts), Attribute::all())
        .function(NativeFunction::from_fn_ptr(fn_scene_sample_track), js_string!("sampleTrack"), 2);
}

fn fn_scene_sample_track(_: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let key = args.first().map(|a| a.to_string(ctx)).transpose()?.map(|s| s.to_std_string_escaped()).unwrap_or_default();
    let t_arg = args.get(1).and_then(|a| if a.is_undefined() || a.is_null() { None } else { a.to_number(ctx).ok() });
    let val = with_bridge(ctx, |b| {
        let query_uuid = Uuid::parse_str(key.trim()).ok();
        let mut pts = Vec::new();
        collect_track_point_nodes(&b.scene.root, 0.0, &mut pts);
        let Some((tp, abs_start)) = pts.into_iter().find(|(n, _)| {
            query_uuid.is_some_and(|u| n.id == u) || n.name.eq_ignore_ascii_case(key.trim())
        }) else {
            return Ok(Value::Null);
        };
        let t = t_arg.unwrap_or(b.eval_ctx.time);
        let local_t = (t - abs_start).max(0.0);
        let dur = tp.timing.duration.unwrap_or_else(|| b.eval_ctx.duration.max(1.0));
        let ev = tp.anim.evaluate(local_t, dur);
        let cx = ev
            .get_f32(rona_core::anim::prop::FRAME_X)
            .unwrap_or_else(|| tp.frame.x.resolve(b.scene.width as f32).unwrap_or(0.0));
        let cy = ev
            .get_f32(rona_core::anim::prop::FRAME_Y)
            .unwrap_or_else(|| tp.frame.y.resolve(b.scene.height as f32).unwrap_or(0.0));
        let sx = ev
            .get_f32(rona_core::anim::prop::TRANSFORM_SCALE_X)
            .unwrap_or(tp.transform.scale.x);
        let sy = ev
            .get_f32(rona_core::anim::prop::TRANSFORM_SCALE_Y)
            .unwrap_or(tp.transform.scale.y);
        let rot = ev
            .get_f32(rona_core::anim::prop::TRANSFORM_ROTATION)
            .unwrap_or(tp.transform.rotation);
        let conf = tp
            .extras
            .get("avg_confidence")
            .and_then(Value::as_f64)
            .unwrap_or(1.0) as f32;
        Ok(json!({
            "x": cx,
            "y": cy,
            "scaleX": sx,
            "scaleY": sy,
            "rotation": rot,
            "confidence": conf,
        }))
    })?;
    json_to_js(&val, ctx)
}
