//! Resolver properti style, shape, text, effect, transition, dan audio fade.

use std::collections::HashMap;

use serde_json::Value;

use crate::anim::{apply_easing, prop, AnimValue, EvalAnimation};
use crate::content::{EffectSpec, ShapeGeometry, TextDoc, TransitionSpec};
use crate::primitives::{Color, ParamValue, Vec2};
use crate::style::{Paint, StrokeSpec};

use super::types::{
    ResolvedEffect, ResolvedShadow, ResolvedShapeGeometry, ResolvedStroke,
    ResolvedStyle, ResolvedTextBackground, ResolvedTextDoc, ResolvedTextPath, ResolvedTextSpan, ResolvedTransition, ResolvedWarpMesh,
};
use crate::scene::Scene;
use crate::script_runtime::{ScriptEvalContext, ScriptRuntime};
use super::interpolate_template_with_runtime;

pub(super) fn resolve_style(
    style: &crate::style::Style,
    anim: &EvalAnimation,
    inputs: &HashMap<String, Value>,
    effective_opacity: f32,
) -> ResolvedStyle {
    let mut fills: Vec<Paint> = style.fills.iter().map(|f| f.resolve_paint(inputs)).collect();
    if let Some(anim_color) = anim.get_color(prop::STYLE_FILL) {
        if fills.is_empty() {
            fills.push(Paint::Solid(anim_color.clone()));
        } else {
            fills[0] = Paint::Solid(anim_color.clone());
        }
    }

    let anim_stroke_w = anim.get_f32(prop::STYLE_STROKE_WIDTH);
    let strokes: Vec<ResolvedStroke> = style
        .strokes
        .iter()
        .enumerate()
        .map(|(i, s)| resolve_stroke(s, inputs, if i == 0 { anim_stroke_w } else { None }))
        .collect();

    let shadows: Vec<ResolvedShadow> = style
        .shadows
        .iter()
        .map(|sh| ResolvedShadow {
            inset: sh.inset,
            color: sh.color.resolve_color(inputs),
            offset: sh.offset,
            blur: sanitize_non_neg(sh.blur),
            spread: sanitize_f32(sh.spread),
        })
        .collect();

    let mut corners = style.corners;
    if let Some(r) = anim.get_f32(prop::STYLE_CORNER_RADIUS) {
        corners.radius = [sanitize_non_neg(r); 4];
    }

    ResolvedStyle {
        opacity: effective_opacity,
        blend_mode: style.blend_mode,
        fills,
        strokes,
        shadows,
        corners,
        clip_content: style.clip_content,
        crop: style.crop,
        warp: style.warp.as_ref().filter(|w| w.is_valid()).map(|w| {
            let intensity = sanitize_f32(
                anim.get_f32("style.warp.intensity")
                    .unwrap_or_else(|| w.intensity.resolve_f32(inputs)),
            );
            ResolvedWarpMesh {
                cols: w.cols,
                rows: w.rows,
                points: w.points.clone(),
                intensity,
            }
        }),
    }
}

fn resolve_stroke(
    s: &StrokeSpec,
    inputs: &HashMap<String, Value>,
    width_override: Option<f32>,
) -> ResolvedStroke {
    ResolvedStroke {
        paint: s.paint.resolve_paint(inputs),
        width: sanitize_non_neg(width_override.unwrap_or(s.width)),
        line_cap: s.line_cap,
        line_join: s.line_join,
        miter_limit: sanitize_non_neg(s.miter_limit),
        dash: s.dash.clone(),
        align: s.align,
    }
}

pub(super) fn resolve_shape(
    geom: &ShapeGeometry,
    morph: Option<&crate::morph::ShapeMorph>,
    frame_w: f32,
    frame_h: f32,
    corner_radius: f32,
    scene: &Scene,
    anim: &EvalAnimation,
    inputs: &HashMap<String, Value>,
) -> ResolvedShapeGeometry {
    if let Some(m) = morph {
        if m.enabled && !m.targets.is_empty() {
            let progress = sanitize_f32(
                anim.get_f32(prop::SHAPE_MORPH_PROGRESS)
                    .unwrap_or(m.progress),
            )
            .clamp(0.0, 1.0);
            if progress > 1e-4 {
                let (base_d, base_vb, trim_start, trim_end, trim_offset, fill_rule) = match geom {
                    ShapeGeometry::Path {
                        d,
                        view_box,
                        trim_start,
                        trim_end,
                        trim_offset,
                        fill_rule,
                        ..
                    } => (
                        d.resolve(inputs),
                        *view_box,
                        sanitize_f32(anim.get_f32(prop::PATH_TRIM_START).unwrap_or(*trim_start))
                            .clamp(0.0, 1.0),
                        sanitize_f32(anim.get_f32(prop::PATH_TRIM_END).unwrap_or(*trim_end))
                            .clamp(0.0, 1.0),
                        sanitize_f32(*trim_offset),
                        *fill_rule,
                    ),
                    other => (
                        other.to_svg_path(frame_w, frame_h, corner_radius),
                        None,
                        sanitize_f32(anim.get_f32(prop::PATH_TRIM_START).unwrap_or(0.0))
                            .clamp(0.0, 1.0),
                        sanitize_f32(anim.get_f32(prop::PATH_TRIM_END).unwrap_or(1.0))
                            .clamp(0.0, 1.0),
                        0.0,
                        crate::content::FillRule::NonZero,
                    ),
                };

                let mut owned_stages: Vec<(String, Option<[f32; 4]>)> =
                    Vec::with_capacity(1 + m.targets.len());
                owned_stages.push((base_d, base_vb));

                for tgt in &m.targets {
                    if let Some(src_id) = tgt.source_node_id {
                        if let Some(ref_node) = scene.find_node(src_id) {
                            if let crate::content::Content::Shape(ref_geom) = &ref_node.content {
                                let (td, tvb) = match ref_geom {
                                    ShapeGeometry::Path { d, view_box, .. } => {
                                        (d.resolve(inputs), *view_box)
                                    }
                                    other => {
                                        let rw = frame_w.max(2.0);
                                        let rh = frame_h.max(2.0);
                                        let rc = ref_node.style.corners.radius[0];
                                        (other.to_svg_path(rw, rh, rc), None)
                                    }
                                };
                                owned_stages.push((td, tvb));
                                continue;
                            }
                        }
                    }
                    owned_stages.push((tgt.d.clone(), tgt.view_box));
                }

                let stage_refs: Vec<(&str, Option<[f32; 4]>)> = owned_stages
                    .iter()
                    .map(|(d, vb)| (d.as_str(), *vb))
                    .collect();
                if let Some(morphed_d) = crate::morph::evaluate_shape_morph(
                    &stage_refs,
                    progress,
                    m,
                    frame_w.max(2.0),
                    frame_h.max(2.0),
                ) {
                    return ResolvedShapeGeometry::Path {
                        d: morphed_d,
                        view_box: Some([0.0, 0.0, frame_w.max(2.0), frame_h.max(2.0)]),
                        trim_start,
                        trim_end,
                        trim_offset,
                        fill_rule,
                        network: None,
                    };
                }
            }
        }
    }

    match geom {
        ShapeGeometry::Rect => ResolvedShapeGeometry::Rect,
        ShapeGeometry::Ellipse => ResolvedShapeGeometry::Ellipse,
        ShapeGeometry::Polygon {
            sides,
            inner_radius,
            corner_rounding,
        } => ResolvedShapeGeometry::Polygon {
            sides: (*sides).max(3),
            inner_radius: *inner_radius,
            corner_rounding: sanitize_non_neg(*corner_rounding),
        },
        ShapeGeometry::Line { from, to } => ResolvedShapeGeometry::Line {
            from: *from,
            to: *to,
        },
        ShapeGeometry::Path {
            d,
            view_box,
            trim_start,
            trim_end,
            trim_offset,
            fill_rule,
            network,
        } => ResolvedShapeGeometry::Path {
            d: d.resolve(inputs),
            view_box: *view_box,
            trim_start: sanitize_f32(anim.get_f32(prop::PATH_TRIM_START).unwrap_or(*trim_start))
                .clamp(0.0, 1.0),
            trim_end: sanitize_f32(anim.get_f32(prop::PATH_TRIM_END).unwrap_or(*trim_end))
                .clamp(0.0, 1.0),
            trim_offset: sanitize_f32(*trim_offset),
            fill_rule: *fill_rule,
            network: network.clone(),
        },
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn resolve_text_doc(
    doc: &TextDoc,
    style: &ResolvedStyle,
    anim: &EvalAnimation,
    local_t: f64,
    inputs: &HashMap<String, Value>,
    scene: Option<&Scene>,
    script_runtime: Option<&dyn ScriptRuntime>,
    script_ctx: Option<&ScriptEvalContext>,
    max_w: f32,
    max_h: f32,
) -> ResolvedTextDoc {
    let default_fill = style
        .fills
        .first()
        .cloned()
        .unwrap_or_else(|| Paint::Solid(Color::white()));
    let default_stroke = style.strokes.first().cloned();
    let font_size = sanitize_non_neg(anim.get_f32(prop::TEXT_FONT_SIZE).unwrap_or(doc.font_size));
    let letter_spacing =
        sanitize_f32(anim.get_f32(prop::TEXT_LETTER_SPACING).unwrap_or(doc.letter_spacing));
    let text_reveal = sanitize_f32(anim.get_f32(prop::TEXT_REVEAL).unwrap_or(1.0)).clamp(0.0, 1.0);

    let doc_bg = doc.background.as_ref().map(|bg| ResolvedTextBackground {
        paint: bg.paint.resolve_paint(inputs),
        padding: bg.padding,
        corner_radius: sanitize_non_neg(bg.corner_radius),
        mode: bg.mode,
    });

    let spans = doc
        .spans
        .iter()
        .map(|sp| {
            let raw = interpolate_template_with_runtime(&sp.text.resolve(inputs), inputs, scene, script_runtime, script_ctx);
            let transformed = doc.text_transform.apply(&raw);

            let active_progress = sp
                .timing
                .map(|tm| {
                    if local_t >= tm.start_sec && local_t <= tm.end_sec {
                        1.0_f32
                    } else {
                        0.0_f32
                    }
                })
                .unwrap_or(0.0);

            let mut fill = sp
                .fill
                .as_ref()
                .map(|f| f.resolve_paint(inputs))
                .unwrap_or_else(|| default_fill.clone());
            let mut stroke = sp
                .stroke
                .as_ref()
                .map(|st| resolve_stroke(st, inputs, None))
                .or_else(|| default_stroke.clone());
            let mut highlight = sp.highlight.as_ref().map(|c| Paint::Solid(c.clone()));
            let mut background = None;
            let mut scale = 1.0_f32;
            let mut offset = Vec2::ZERO;
            let mut rotation = 0.0_f32;
            let mut opacity = 1.0_f32;
            let mut font_family = sp
                .font_family
                .clone()
                .unwrap_or_else(|| doc.font_family.clone());
            let mut font_weight = sp.font_weight.unwrap_or(doc.font_weight);
            let mut italic = sp.italic || doc.italic;
            let mut underline = sp.underline;
            let mut strikethrough = sp.strikethrough;
            let mut drop_shadow = None;

            if active_progress > 0.0 {
                if let Some(ref act) = sp.active_style {
                    if let Some(ref f) = act.fill {
                        fill = f.clone();
                    }
                    if let Some(ref h) = act.highlight {
                        highlight = Some(h.clone());
                    }
                    if let Some(ref bg) = act.background {
                        background = Some(ResolvedTextBackground {
                            paint: bg.paint.resolve_paint(inputs),
                            padding: bg.padding,
                            corner_radius: sanitize_non_neg(bg.corner_radius),
                            mode: bg.mode,
                        });
                    }
                    if let Some(s) = act.scale {
                        scale = s;
                    }
                    if let Some(o) = act.offset {
                        offset = o;
                    }
                    if let Some(r) = act.rotation {
                        rotation = r;
                    }
                    if let Some(op) = act.opacity {
                        opacity = op.clamp(0.0, 1.0);
                    }
                    if let Some(ref ff) = act.font_family {
                        if !ff.trim().is_empty() {
                            font_family = ff.clone();
                        }
                    }
                    if let Some(fw) = act.font_weight {
                        font_weight = fw;
                    }
                    if let Some(it) = act.italic {
                        italic = it;
                    }
                    if let Some(ul) = act.underline {
                        underline = ul;
                    }
                    if let Some(st) = act.strikethrough {
                        strikethrough = st;
                    }
                    if let Some(ref st) = act.stroke {
                        stroke = Some(resolve_stroke(st, inputs, None));
                    }
                    if let Some(ref sh) = act.shadow {
                        drop_shadow = Some(ResolvedShadow {
                            inset: sh.inset,
                            color: sh.color.resolve_color(inputs),
                            offset: sh.offset,
                            blur: sanitize_non_neg(sh.blur),
                            spread: sanitize_f32(sh.spread),
                        });
                    }
                }
            }

            ResolvedTextSpan {
                text: transformed,
                fill,
                font_family,
                font_size: sp.font_size.unwrap_or(font_size),
                font_weight,
                italic,
                underline,
                strikethrough,
                highlight,
                background,
                stroke,
                drop_shadow,
                scale,
                offset,
                rotation,
                opacity,
                active_progress,
            }
        })
        .collect();

    ResolvedTextDoc {
        spans,
        font_family: doc.font_family.clone(),
        font_size,
        font_weight: doc.font_weight,
        italic: doc.italic,
        fill: default_fill,
        stroke: default_stroke,
        align: doc.align,
        vertical_align: doc.vertical_align,
        line_height: sanitize_non_neg(doc.line_height),
        letter_spacing,
        max_width: if max_w > 0.0 { Some(max_w) } else { None },
        max_height: if max_h > 0.0 { Some(max_h) } else { None },
        overflow: doc.overflow,
        background: doc_bg,
        text_reveal,
        path: doc.path.as_ref().filter(|p| !p.d.trim().is_empty()).map(|p| ResolvedTextPath {
            d: p.d.clone(),
            start_offset: sanitize_f32(
                anim.get_f32("text.path.offset")
                    .unwrap_or_else(|| p.start_offset.resolve_f32(inputs)),
            ),
            baseline_offset: sanitize_f32(
                anim.get_f32("text.path.baseline_offset")
                    .unwrap_or_else(|| p.baseline_offset.resolve_f32(inputs)),
            ),
            align: p.align,
            side: p.side,
            effect: p.effect,
            fit_to_path: p.fit_to_path,
            flip: p.flip,
        }),
    }
}

pub(super) fn resolve_effect(
    spec: &EffectSpec,
    anim: &EvalAnimation,
    inputs: &HashMap<String, Value>,
) -> ResolvedEffect {
    let mut params: HashMap<String, ParamValue> = spec
        .params
        .iter()
        .map(|(k, v)| (k.clone(), v.resolve_param(inputs)))
        .collect();

    for (name, val) in anim.effect_overrides() {
        let pv = match val {
            AnimValue::Float(f) => ParamValue::Float(sanitize_f32(*f)),
            AnimValue::Vec2(v) => ParamValue::Vec2(*v),
            AnimValue::Color(c) => ParamValue::Color(c.clone()),
        };
        params.insert(name.to_string(), pv);
    }

    ResolvedEffect {
        id: spec.id.clone(),
        params,
        shader: spec.shader.clone(),
        requires: spec.requires.clone(),
    }
}

pub(super) fn resolve_transition(
    spec: &TransitionSpec,
    local_t: f64,
    eff_dur: f64,
    anim: &EvalAnimation,
    inputs: &HashMap<String, Value>,
) -> ResolvedTransition {
    let raw_p = if eff_dur > 1e-6 {
        (local_t / eff_dur).clamp(0.0, 1.0) as f32
    } else {
        1.0
    };
    let progress = apply_easing(raw_p, &spec.easing);
    let mut params: HashMap<String, ParamValue> = spec
        .params
        .iter()
        .map(|(k, v)| (k.clone(), v.resolve_param(inputs)))
        .collect();

    for (name, val) in anim.effect_overrides() {
        let pv = match val {
            AnimValue::Float(f) => ParamValue::Float(sanitize_f32(*f)),
            AnimValue::Vec2(v) => ParamValue::Vec2(*v),
            AnimValue::Color(c) => ParamValue::Color(c.clone()),
        };
        params.insert(name.to_string(), pv);
    }

    ResolvedTransition {
        id: spec.id.clone(),
        progress,
        easing: spec.easing.clone(),
        target_a: spec.target_a,
        target_b: spec.target_b,
        params,
        shader: spec.shader.clone(),
    }
}

pub(super) fn eval_audio_fade(local_t: f64, duration: f64, fade_in: f64, fade_out: f64) -> f32 {
    let mut gain = 1.0_f64;
    if fade_in > 1e-6 && local_t < fade_in {
        gain *= (local_t / fade_in).clamp(0.0, 1.0);
    }
    if fade_out > 1e-6 && duration > 0.0 {
        let rem = (duration - local_t).max(0.0);
        if rem < fade_out {
            gain *= (rem / fade_out).clamp(0.0, 1.0);
        }
    }
    gain.clamp(0.0, 1.0) as f32
}

pub(super) fn sanitize_f32(v: f32) -> f32 {
    if v.is_finite() {
        v
    } else {
        0.0
    }
}

pub(super) fn sanitize_non_neg(v: f32) -> f32 {
    if v.is_finite() {
        v.max(0.0)
    } else {
        0.0
    }
}
