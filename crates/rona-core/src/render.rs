use std::collections::HashMap;

use serde_json::Value;
use uuid::Uuid;

use super::anim::{eval_animation, EvalTransform};
use super::node::{
    FillRule, MediaFit, RonaBody, ShaderUniform, TextAlign, TextBackground, TextSpan,
    TransitionKind, VerticalAlign,
};
use super::style::{Bindable, BlendMode, DropShadow, FilterEffect, Paint, RonaStyle, StrokeSpec};
use super::{Rona, RonaKind, RonaTiming};

/// Hasil evaluasi akhir yang siap dirender oleh backend (egui canvas, resvg, wgpu, ffmpeg).
#[derive(Debug, Clone, PartialEq)]
pub struct RenderPlan {
    pub time: f64,
    pub items: Vec<RenderItem>,
    pub audio_items: Vec<AudioMixItem>,
}

/// Satu item visual hasil evaluasi pada waktu tertentu.
#[derive(Debug, Clone, PartialEq)]
pub struct RenderItem {
    pub node_id: Uuid,
    pub kind: RonaKind,
    pub name: String,
    pub local_time: f64,
    pub duration: f64,
    pub z_index: i32,
    pub world_x: f32,
    pub world_y: f32,
    pub scale_x: f32,
    pub scale_y: f32,
    pub rotation_deg: f32,
    pub skew_x: f32,
    pub skew_y: f32,
    pub anchor_x: f32,
    pub anchor_y: f32,
    pub opacity: f32,
    pub blend_mode: BlendMode,
    pub filters: Vec<FilterEffect>,
    pub transform: EvalTransform,
    pub style: RonaStyle,
    pub body: ResolvedNodeBody,
}

/// Satu item audio aktif pada waktu tertentu untuk mixer/playback.
#[derive(Debug, Clone, PartialEq)]
pub struct AudioMixItem {
    pub node_id: Uuid,
    pub name: String,
    pub asset_id: Option<Uuid>,
    pub src: String,
    pub media_time: f64,
    pub speed: f64,
    pub volume: f32,
    pub pan: f32,
    pub muted: bool,
    pub loop_media: bool,
}

/// Varian body yang sudah menyelesaikan seluruh `Bindable<T>` dan animasi properti.
#[derive(Debug, Clone, PartialEq)]
pub enum ResolvedNodeBody {
    Empty,
    Rect {
        width: f32,
        height: f32,
        corner_radius: [f32; 4],
        fill: Option<Paint>,
        stroke: Option<StrokeSpec>,
    },
    Circle {
        radius: f32,
        fill: Option<Paint>,
        stroke: Option<StrokeSpec>,
    },
    Ellipse {
        rx: f32,
        ry: f32,
        fill: Option<Paint>,
        stroke: Option<StrokeSpec>,
    },
    Polygon {
        sides: u32,
        radius: f32,
        inner_radius: Option<f32>,
        corner_rounding: f32,
        fill: Option<Paint>,
        stroke: Option<StrokeSpec>,
    },
    Line {
        x1: f32,
        y1: f32,
        x2: f32,
        y2: f32,
        stroke: StrokeSpec,
    },
    Path {
        d: String,
        fill: Option<Paint>,
        stroke: Option<StrokeSpec>,
        trim_start: f32,
        trim_end: f32,
        trim_offset: f32,
        fill_rule: FillRule,
    },
    Text {
        text: String,
        visible_chars: usize,
        font_family: String,
        font_size: f32,
        font_weight: u16,
        italic: bool,
        underline: bool,
        strikethrough: bool,
        letter_spacing: f32,
        line_height: f32,
        align: TextAlign,
        vertical_align: VerticalAlign,
        wrap_width: Option<f32>,
        ellipsis: bool,
        fill: Paint,
        stroke: Option<StrokeSpec>,
        background: Option<TextBackground>,
        shadow: Option<DropShadow>,
    },
    RichText {
        spans: Vec<TextSpan>,
        font_family: String,
        font_size: f32,
        letter_spacing: f32,
        line_height: f32,
        align: TextAlign,
        vertical_align: VerticalAlign,
        wrap_width: Option<f32>,
    },
    Image {
        asset_id: Option<Uuid>,
        src: String,
        width: f32,
        height: f32,
        fit: MediaFit,
        focal_point: [f32; 2],
        corner_radius: [f32; 4],
    },
    Video {
        asset_id: Option<Uuid>,
        src: String,
        width: f32,
        height: f32,
        fit: MediaFit,
        media_time: f64,
        speed: f64,
        volume: f32,
        muted: bool,
    },
    Transition {
        kind: TransitionKind,
        progress: f32,
        direction_deg: f32,
        target_a: Option<Uuid>,
        target_b: Option<Uuid>,
        custom_wgsl: Option<String>,
        uniforms: HashMap<String, f32>,
    },
    ShaderEffect {
        name: String,
        wgsl_rel_path: Option<String>,
        wgsl_inline: Option<String>,
        uniforms: HashMap<String, ShaderUniform>,
        mix: f32,
    },
    ComponentRef {
        target_id: Uuid,
        package_rel_path: Option<String>,
        param_overrides: HashMap<String, Value>,
    },
}

#[derive(Debug, Clone)]
struct ParentCtx {
    x: f32,
    y: f32,
    scale_x: f32,
    scale_y: f32,
    rotation_deg: f32,
    skew_x: f32,
    skew_y: f32,
    opacity: f32,
    z_base: i32,
    duration: Option<f64>,
    muted: bool,
    color: Option<String>,
    canvas_size: Option<(f32, f32)>,
    clip_left: f32,
    clip_right: f32,
    clip_top: f32,
    clip_bottom: f32,
}

/// Mengecek apakah node aktif pada `parent_local_t`, dan mengembalikan `(node_local_t, effective_duration)`.
pub fn eval_node_timing(
    timing: &RonaTiming,
    parent_duration: Option<f64>,
    parent_local_t: f64,
) -> Option<(f64, f64)> {
    if !timing.visible {
        return None;
    }
    if parent_local_t < timing.start {
        return None;
    }
    let local_t = parent_local_t - timing.start;
    let eff_dur = timing
        .duration
        .or_else(|| parent_duration.map(|d| (d - timing.start).max(0.0)))
        .unwrap_or(10.0);
    if let Some(d) = timing.duration {
        if d > 0.0 {
            if local_t >= d {
                return None;
            }
        } else if local_t > 0.0 {
            return None;
        }
    }
    Some((local_t, eff_dur))
}

/// Mengevaluasi seluruh pohon `Rona` pada waktu global `time` (detik) dengan parameter override.
pub fn evaluate_rona(root: &Rona, time: f64, params: &HashMap<String, Value>) -> RenderPlan {
    evaluate_rona_with_duration(root, time, None, params)
}

/// Mengevaluasi pohon `Rona` pada waktu global `time` dengan opsi override durasi root (berguna untuk `ComponentRef`).
pub fn evaluate_rona_with_duration(
    root: &Rona,
    time: f64,
    duration_override: Option<f64>,
    params: &HashMap<String, Value>,
) -> RenderPlan {
    let mut merged_params = HashMap::new();
    for p in &root.params {
        merged_params.insert(p.key.clone(), p.default_value.clone());
    }
    for (k, v) in params {
        merged_params.insert(k.clone(), v.clone());
    }

    let mut items = Vec::new();
    let mut audio_items = Vec::new();
    let root_ctx = ParentCtx {
        x: 0.0,
        y: 0.0,
        scale_x: 1.0,
        scale_y: 1.0,
        rotation_deg: 0.0,
        skew_x: 0.0,
        skew_y: 0.0,
        opacity: 1.0,
        z_base: 0,
        duration: duration_override
            .or(root.timing.duration)
            .or_else(|| root.effective_duration()),
        muted: false,
        color: None,
        canvas_size: None,
        clip_left: 0.0,
        clip_right: 1.0,
        clip_top: 0.0,
        clip_bottom: 1.0,
    };

    eval_recursive_with_dur(
        root,
        time,
        duration_override,
        &root_ctx,
        &merged_params,
        &mut items,
        &mut audio_items,
    );

    items.sort_by_key(|item| item.z_index);

    RenderPlan {
        time,
        items,
        audio_items,
    }
}

fn eval_recursive(
    node: &Rona,
    parent_local_t: f64,
    parent: &ParentCtx,
    params: &HashMap<String, Value>,
    items: &mut Vec<RenderItem>,
    audio_items: &mut Vec<AudioMixItem>,
) {
    eval_recursive_with_dur(node, parent_local_t, None, parent, params, items, audio_items);
}

fn eval_recursive_with_dur(
    node: &Rona,
    parent_local_t: f64,
    duration_override: Option<f64>,
    parent: &ParentCtx,
    params: &HashMap<String, Value>,
    items: &mut Vec<RenderItem>,
    audio_items: &mut Vec<AudioMixItem>,
) {
    let mut timing_eff = node.timing.clone();
    if let Some(d) = duration_override {
        timing_eff.duration = Some(d);
    }
    let Some((local_t, eff_dur)) = eval_node_timing(&timing_eff, parent.duration, parent_local_t)
    else {
        return;
    };

    let (ratio_x, ratio_y) = if let Some((cw, ch)) = parent.canvas_size {
        node.placement.resolve_offset_in(cw, ch)
    } else {
        (0.0, 0.0)
    };

    let (base_trim_start, base_trim_end) = match &node.body {
        RonaBody::Path {
            trim_start,
            trim_end,
            ..
        } => (*trim_start, *trim_end),
        _ => (0.0, 1.0),
    };

    let base_tr = EvalTransform {
        x: node.placement.x + ratio_x,
        y: node.placement.y + ratio_y,
        scale_x: node.placement.scale_x,
        scale_y: node.placement.scale_y,
        rotation_deg: node.placement.rotation_deg,
        skew_x: node.placement.skew_x,
        skew_y: node.placement.skew_y,
        anchor_x: node.placement.anchor_x,
        anchor_y: node.placement.anchor_y,
        opacity: node.style.opacity.clamp(0.0, 1.0),
        color: None,
        trim_start: base_trim_start,
        trim_end: base_trim_end,
        clip_left: node.style.crop.map_or(0.0, |c| c.left.clamp(0.0, 1.0)),
        clip_right: node.style.crop.map_or(1.0, |c| (1.0 - c.right).clamp(0.0, 1.0)),
        clip_top: node.style.crop.map_or(0.0, |c| c.top.clamp(0.0, 1.0)),
        clip_bottom: node.style.crop.map_or(1.0, |c| (1.0 - c.bottom).clamp(0.0, 1.0)),
        blur: 0.0,
        letter_spacing: 0.0,
        text_reveal: 1.0,
        ..Default::default()
    };

    let mut tr = eval_animation(&node.anim, local_t, eff_dur, &base_tr);
    tr.clip_left = tr.clip_left.max(parent.clip_left);
    tr.clip_right = tr.clip_right.min(parent.clip_right);
    tr.clip_top = tr.clip_top.max(parent.clip_top);
    tr.clip_bottom = tr.clip_bottom.min(parent.clip_bottom);
    if tr.color.is_none() {
        tr.color = parent.color.clone();
    }
    let (cl, cr, ct, cb) = (tr.clip_left, tr.clip_right, tr.clip_top, tr.clip_bottom);
    let eff_color = tr.color.clone();

    // Transformasi lokal ke dunia dengan skala & rotasi parent.
    let rad = parent.rotation_deg.to_radians();
    let sx = tr.x * parent.scale_x;
    let sy = tr.y * parent.scale_y;
    let world_x = parent.x + sx * rad.cos() - sy * rad.sin();
    let world_y = parent.y + sx * rad.sin() + sy * rad.cos();
    let world_scale_x = parent.scale_x * tr.scale_x;
    let world_scale_y = parent.scale_y * tr.scale_y;
    let world_rot = parent.rotation_deg + tr.rotation_deg;
    let world_skew_x = parent.skew_x + tr.skew_x;
    let world_skew_y = parent.skew_y + tr.skew_y;
    let world_opacity = (parent.opacity * tr.opacity).clamp(0.0, 1.0);
    let z_index = parent.z_base + node.timing.z_index;
    let muted = parent.muted || node.timing.muted;

    if let RonaBody::Audio {
        asset_id,
        src,
        in_point,
        speed,
        volume,
        muted: body_muted,
        fade_in,
        fade_out,
        pan,
        loop_media,
    } = &node.body
    {
        let mut gain = tr.volume.unwrap_or(*volume);
        if *fade_in > 0.0 && local_t < *fade_in {
            gain *= (local_t / *fade_in).clamp(0.0, 1.0) as f32;
        }
        if *fade_out > 0.0 && eff_dur > 0.0 && local_t > (eff_dur - *fade_out) {
            gain *= ((eff_dur - local_t) / *fade_out).clamp(0.0, 1.0) as f32;
        }
        audio_items.push(AudioMixItem {
            node_id: node.id,
            name: node.name.clone(),
            asset_id: *asset_id,
            src: src.resolve(params),
            media_time: *in_point + local_t * (*speed),
            speed: *speed,
            volume: gain,
            pan: tr.pan.unwrap_or(*pan),
            muted: muted || *body_muted,
            loop_media: *loop_media,
        });
    } else {
        let resolved_body = resolve_body(&node.body, &tr, local_t, eff_dur, muted, params);
        let mut filters = node.style.filters.clone();
        if tr.blur > 0.0 {
            if let Some(FilterEffect::Blur { radius }) =
                filters.iter_mut().find(|f| matches!(f, FilterEffect::Blur { .. }))
            {
                *radius = tr.blur;
            } else {
                filters.push(FilterEffect::Blur { radius: tr.blur });
            }
        }
        if tr.brightness.abs() > 1e-4 {
            if let Some(FilterEffect::Brightness { delta }) = filters
                .iter_mut()
                .find(|f| matches!(f, FilterEffect::Brightness { .. }))
            {
                *delta = tr.brightness;
            } else {
                filters.push(FilterEffect::Brightness { delta: tr.brightness });
            }
        }
        if (tr.contrast - 1.0).abs() > 1e-4 {
            if let Some(FilterEffect::Contrast { factor }) = filters
                .iter_mut()
                .find(|f| matches!(f, FilterEffect::Contrast { .. }))
            {
                *factor = tr.contrast;
            } else {
                filters.push(FilterEffect::Contrast { factor: tr.contrast });
            }
        }
        if (tr.saturation - 1.0).abs() > 1e-4 {
            if let Some(FilterEffect::Saturation { factor }) = filters
                .iter_mut()
                .find(|f| matches!(f, FilterEffect::Saturation { .. }))
            {
                *factor = tr.saturation;
            } else {
                filters.push(FilterEffect::Saturation { factor: tr.saturation });
            }
        }

        items.push(RenderItem {
            node_id: node.id,
            kind: node.kind.clone(),
            name: node.name.clone(),
            local_time: local_t,
            duration: eff_dur,
            z_index,
            world_x,
            world_y,
            scale_x: world_scale_x,
            scale_y: world_scale_y,
            rotation_deg: world_rot,
            skew_x: world_skew_x,
            skew_y: world_skew_y,
            anchor_x: tr.anchor_x,
            anchor_y: tr.anchor_y,
            opacity: world_opacity,
            blend_mode: node.style.blend_mode,
            filters,
            transform: tr,
            style: node.style.clone(),
            body: resolved_body,
        });
    }

    let child_canvas = node
        .canvas
        .as_ref()
        .map(|c| (c.width.max(1) as f32, c.height.max(1) as f32))
        .or(parent.canvas_size);
    let child_ctx = ParentCtx {
        x: world_x,
        y: world_y,
        scale_x: world_scale_x,
        scale_y: world_scale_y,
        rotation_deg: world_rot,
        skew_x: world_skew_x,
        skew_y: world_skew_y,
        opacity: world_opacity,
        z_base: z_index,
        duration: Some(eff_dur),
        muted,
        color: eff_color,
        canvas_size: child_canvas,
        clip_left: cl,
        clip_right: cr,
        clip_top: ct,
        clip_bottom: cb,
    };

    let has_solo = node.children.iter().any(|c| c.timing.solo);
    for child in &node.children {
        if has_solo && !child.timing.solo {
            continue;
        }
        eval_recursive(child, local_t, &child_ctx, params, items, audio_items);
    }
}

fn override_paint_color(paint: Paint, anim_color: Option<&str>) -> Paint {
    if let Some(hex) = anim_color {
        Paint::Solid(hex.to_string())
    } else {
        paint
    }
}

fn apply_stroke_anim(stroke: Option<&StrokeSpec>, stroke_width: Option<f32>) -> Option<StrokeSpec> {
    let mut s = stroke?.clone();
    if let Some(w) = stroke_width {
        s.width = w.max(0.0);
    }
    Some(s)
}

fn resolve_body(
    body: &RonaBody,
    tr: &EvalTransform,
    local_t: f64,
    eff_dur: f64,
    parent_muted: bool,
    params: &HashMap<String, Value>,
) -> ResolvedNodeBody {
    match body {
        RonaBody::Empty | RonaBody::Audio { .. } => ResolvedNodeBody::Empty,
        RonaBody::Rect {
            width,
            height,
            corner_radius,
            fill,
            stroke,
        } => ResolvedNodeBody::Rect {
            width: *width,
            height: *height,
            corner_radius: tr.corner_radius.map(|r| [r; 4]).unwrap_or(*corner_radius),
            fill: fill
                .as_ref()
                .map(|p| override_paint_color(p.resolve_paint(params), tr.color.as_deref())),
            stroke: apply_stroke_anim(stroke.as_ref(), tr.stroke_width),
        },
        RonaBody::Circle {
            radius,
            fill,
            stroke,
        } => ResolvedNodeBody::Circle {
            radius: *radius,
            fill: fill
                .as_ref()
                .map(|p| override_paint_color(p.resolve_paint(params), tr.color.as_deref())),
            stroke: apply_stroke_anim(stroke.as_ref(), tr.stroke_width),
        },
        RonaBody::Ellipse {
            rx,
            ry,
            fill,
            stroke,
        } => ResolvedNodeBody::Ellipse {
            rx: *rx,
            ry: *ry,
            fill: fill
                .as_ref()
                .map(|p| override_paint_color(p.resolve_paint(params), tr.color.as_deref())),
            stroke: apply_stroke_anim(stroke.as_ref(), tr.stroke_width),
        },
        RonaBody::Polygon {
            sides,
            radius,
            inner_radius,
            corner_rounding,
            fill,
            stroke,
        } => ResolvedNodeBody::Polygon {
            sides: *sides,
            radius: *radius,
            inner_radius: *inner_radius,
            corner_rounding: *corner_rounding,
            fill: fill
                .as_ref()
                .map(|p| override_paint_color(p.resolve_paint(params), tr.color.as_deref())),
            stroke: apply_stroke_anim(stroke.as_ref(), tr.stroke_width),
        },
        RonaBody::Line {
            x1,
            y1,
            x2,
            y2,
            stroke,
        } => ResolvedNodeBody::Line {
            x1: *x1,
            y1: *y1,
            x2: *x2,
            y2: *y2,
            stroke: apply_stroke_anim(Some(stroke), tr.stroke_width).unwrap_or_else(|| stroke.clone()),
        },
        RonaBody::Path {
            d,
            fill,
            stroke,
            trim_offset,
            fill_rule,
            ..
        } => ResolvedNodeBody::Path {
            d: d.resolve(params),
            fill: fill
                .as_ref()
                .map(|p| override_paint_color(p.resolve_paint(params), tr.color.as_deref())),
            stroke: apply_stroke_anim(stroke.as_ref(), tr.stroke_width),
            trim_start: tr.trim_start.clamp(0.0, 1.0),
            trim_end: tr.trim_end.clamp(0.0, 1.0),
            trim_offset: *trim_offset,
            fill_rule: *fill_rule,
        },
        RonaBody::Text {
            text,
            font_family,
            font_size,
            font_weight,
            italic,
            underline,
            strikethrough,
            uppercase,
            letter_spacing,
            line_height,
            align,
            vertical_align,
            wrap_width,
            ellipsis,
            fill,
            stroke,
            background,
            shadow,
        } => {
            let mut resolved_text = text.resolve(params);
            if *uppercase {
                resolved_text = resolved_text.to_uppercase();
            }
            let total_chars = resolved_text.chars().count();
            let visible_chars = ((total_chars as f32) * tr.text_reveal.clamp(0.0, 1.0)).round()
                as usize;
            ResolvedNodeBody::Text {
                text: resolved_text,
                visible_chars,
                font_family: font_family.resolve(params),
                font_size: tr.font_size.unwrap_or(*font_size).max(1.0),
                font_weight: *font_weight,
                italic: *italic,
                underline: *underline,
                strikethrough: *strikethrough,
                letter_spacing: *letter_spacing + tr.letter_spacing,
                line_height: *line_height,
                align: *align,
                vertical_align: *vertical_align,
                wrap_width: *wrap_width,
                ellipsis: *ellipsis,
                fill: override_paint_color(fill.resolve_paint(params), tr.color.as_deref()),
                stroke: apply_stroke_anim(stroke.as_ref(), tr.stroke_width),
                background: background.clone(),
                shadow: shadow.clone(),
            }
        }
        RonaBody::RichText {
            spans,
            font_family,
            font_size,
            letter_spacing,
            line_height,
            align,
            vertical_align,
            wrap_width,
        } => {
            let resolved_spans = spans
                .iter()
                .map(|sp| TextSpan {
                    text: Bindable::Static(sp.text.resolve(params)),
                    fill: sp.fill.as_ref().map(|f| {
                        Bindable::Static(override_paint_color(
                            f.resolve_paint(params),
                            tr.color.as_deref(),
                        ))
                    }),
                    font_family: sp.font_family.clone(),
                    font_size: sp.font_size,
                    font_weight: sp.font_weight,
                    italic: sp.italic,
                    underline: sp.underline,
                    strikethrough: sp.strikethrough,
                    highlight: sp.highlight.clone(),
                    stroke: apply_stroke_anim(sp.stroke.as_ref(), tr.stroke_width),
                })
                .collect();
            ResolvedNodeBody::RichText {
                spans: resolved_spans,
                font_family: font_family.clone(),
                font_size: tr.font_size.unwrap_or(*font_size).max(1.0),
                letter_spacing: *letter_spacing + tr.letter_spacing,
                line_height: *line_height,
                align: *align,
                vertical_align: *vertical_align,
                wrap_width: *wrap_width,
            }
        }
        RonaBody::Image {
            asset_id,
            src,
            width,
            height,
            fit,
            focal_point,
            corner_radius,
        } => ResolvedNodeBody::Image {
            asset_id: *asset_id,
            src: src.resolve(params),
            width: *width,
            height: *height,
            fit: *fit,
            focal_point: *focal_point,
            corner_radius: tr.corner_radius.map(|r| [r; 4]).unwrap_or(*corner_radius),
        },
        RonaBody::Video {
            asset_id,
            src,
            width,
            height,
            fit,
            in_point,
            speed,
            volume,
            muted,
            reversed,
            freeze_frame,
            ..
        } => {
            let media_time = if let Some(ff) = freeze_frame {
                *ff
            } else if *reversed {
                (*in_point + (eff_dur - local_t).max(0.0) * (*speed)).max(0.0)
            } else {
                *in_point + local_t * (*speed)
            };
            ResolvedNodeBody::Video {
                asset_id: *asset_id,
                src: src.resolve(params),
                width: *width,
                height: *height,
                fit: *fit,
                media_time,
                speed: *speed,
                volume: tr.volume.unwrap_or(*volume),
                muted: parent_muted || *muted,
            }
        }
        RonaBody::Transition {
            kind,
            duration,
            direction_deg,
            easing,
            target_a,
            target_b,
            custom_wgsl,
            uniforms,
        } => {
            let span = (*duration).max(1e-6);
            let raw = (local_t / span).clamp(0.0, 1.0) as f32;
            let progress = super::anim::apply_easing(easing, raw);
            ResolvedNodeBody::Transition {
                kind: *kind,
                progress,
                direction_deg: *direction_deg,
                target_a: *target_a,
                target_b: *target_b,
                custom_wgsl: custom_wgsl.clone(),
                uniforms: uniforms.clone(),
            }
        }
        RonaBody::ShaderEffect {
            name,
            wgsl_rel_path,
            wgsl_inline,
            uniforms,
            mix,
        } => ResolvedNodeBody::ShaderEffect {
            name: name.clone(),
            wgsl_rel_path: wgsl_rel_path.clone(),
            wgsl_inline: wgsl_inline.clone(),
            uniforms: uniforms.clone(),
            mix: *mix,
        },
        RonaBody::ComponentRef {
            target_id,
            package_rel_path,
            param_overrides,
        } => {
            let mut merged_overrides = params.clone();
            for (k, v) in param_overrides {
                merged_overrides.insert(k.clone(), v.clone());
            }
            if let Some(ref hex) = tr.color {
                merged_overrides.insert("color".to_string(), Value::String(hex.clone()));
            }
            ResolvedNodeBody::ComponentRef {
                target_id: *target_id,
                package_rel_path: package_rel_path.clone(),
                param_overrides: merged_overrides,
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        apply_easing, eval_keyframes, lerp_hex_color, load_rnf, resolve_loop_time, save_rnf,
        Bindable, EasingKind, Keyframe, LoopMode, MotionPreset, MotionPresetKind, ParamDef,
        ParamKind, RonaAnimation, RonaPackage, RonaPlacement,
    };

    #[test]
    fn easing_and_color_lerp_work() {
        assert!((apply_easing(&EasingKind::Linear, 0.5) - 0.5).abs() < 1e-5);
        assert_eq!(apply_easing(&EasingKind::Hold, 0.99), 0.0);
        assert_eq!(apply_easing(&EasingKind::Hold, 1.0), 1.0);
        let bez = apply_easing(&EasingKind::CubicBezier([0.42, 0.0, 0.58, 1.0]), 0.5);
        assert!((bez - 0.5).abs() < 0.05);
        let spring = apply_easing(
            &EasingKind::SpringPhysics {
                stiffness: 200.0,
                damping: 12.0,
                mass: 1.0,
            },
            1.0,
        );
        assert_eq!(spring, 1.0);
        assert_eq!(lerp_hex_color("#000000", "#FFFFFF", 0.5), "#808080");
    }

    #[test]
    fn pingpong_and_from_end_keyframes_work() {
        assert!((resolve_loop_time(3.0, 2.0, LoopMode::PingPong) - 1.0).abs() < 1e-6);

        let k0 = Keyframe::at(0.0)
            .with_f32(crate::AnimProp::X, 0.0)
            .with_f32(crate::AnimProp::Opacity, 0.0);

        let k_end = Keyframe::at(0.5)
            .with_from_end(true)
            .with_f32(crate::AnimProp::X, 100.0)
            .with_f32(crate::AnimProp::Opacity, 1.0);

        let tr = eval_keyframes(&[k0, k_end], 1.5, 2.0, &EvalTransform::default());
        assert!((tr.x - 100.0).abs() < 1e-4);
        assert!((tr.opacity - 1.0).abs() < 1e-4);
    }

    #[test]
    fn evaluate_rona_tree_and_rnf_roundtrip() {
        let text_node = Rona::new(
            RonaKind::Text,
            "Judul Utama",
            RonaBody::Text {
                text: Bindable::param("title", "Default Title".to_string()),
                font_family: Bindable::Static("Inter".into()),
                font_size: 72.0,
                font_weight: 700,
                italic: false,
                underline: false,
                strikethrough: false,
                uppercase: true,
                letter_spacing: 2.0,
                line_height: 1.2,
                align: TextAlign::Center,
                vertical_align: VerticalAlign::Middle,
                wrap_width: None,
                ellipsis: false,
                fill: Bindable::Static(Paint::Solid("#FFFFFF".into())),
                stroke: None,
                background: None,
                shadow: None,
            },
        )
        .with_placement(RonaPlacement {
            x: 20.0,
            y: 30.0,
            ..Default::default()
        })
        .with_anim(RonaAnimation {
            in_preset: Some(MotionPreset {
                kind: MotionPresetKind::Typewriter,
                duration: 1.0,
                easing: EasingKind::Linear,
                ..Default::default()
            }),
            ..Default::default()
        });

        let audio_node = Rona::new(
            RonaKind::Audio,
            "BGM",
            RonaBody::Audio {
                asset_id: None,
                src: Bindable::Static("bgm.mp3".into()),
                in_point: 2.0,
                speed: 1.0,
                volume: 0.8,
                muted: false,
                fade_in: 1.0,
                fade_out: 0.0,
                pan: 0.0,
                loop_media: true,
            },
        );

        let mut root = Rona::new(RonaKind::Template, "Template Teks", RonaBody::Empty)
            .with_timing(RonaTiming {
                start: 0.0,
                duration: Some(4.0),
                ..Default::default()
            })
            .with_placement(RonaPlacement {
                x: 100.0,
                y: 200.0,
                ..Default::default()
            })
            .with_child(text_node)
            .with_child(audio_node);

        root.params.push(ParamDef {
            key: "title".into(),
            label: "Judul".into(),
            kind: ParamKind::Text,
            default_value: Value::String("Halo".into()),
            group: None,
            description: None,
        });

        let mut overrides = HashMap::new();
        overrides.insert("title".into(), Value::String("rona".into()));

        let plan = evaluate_rona(&root, 0.5, &overrides);
        assert_eq!(plan.items.len(), 2);
        assert_eq!(plan.audio_items.len(), 1);
        assert!((plan.audio_items[0].volume - 0.4).abs() < 1e-4);

        let text_item = &plan.items[1];
        assert!((text_item.world_x - 120.0).abs() < 1e-4);
        assert!((text_item.world_y - 230.0).abs() < 1e-4);
        match &text_item.body {
            ResolvedNodeBody::Text {
                text,
                visible_chars,
                ..
            } => {
                assert_eq!(text, "RONA");
                assert_eq!(*visible_chars, 2);
            }
            other => panic!("unexpected body: {other:?}"),
        }

        let mut pkg = RonaPackage::new(root);
        pkg.assets
            .insert("bgm.mp3".into(), b"fake-mp3-data".to_vec());
        let tmp_path = std::env::temp_dir().join(format!("rona_test_{}.rnf", Uuid::new_v4()));
        save_rnf(&tmp_path, &pkg).expect("save_rnf should succeed");
        let loaded = load_rnf(&tmp_path).expect("load_rnf should succeed");
        let _ = std::fs::remove_file(&tmp_path);

        assert_eq!(loaded.root.name, "Template Teks");
        assert_eq!(loaded.root.node_count(), 3);
        assert_eq!(
            loaded.assets.get("bgm.mp3").map(Vec::as_slice),
            Some(b"fake-mp3-data".as_slice())
        );
    }

    #[test]
    fn parent_clip_color_solo_and_component_overrides_work() {
        use crate::{AnimProp, FillRule, TextSpan};

        let path_child = Rona::new(
            RonaKind::Element,
            "Path",
            RonaBody::Path {
                d: Bindable::Static("M0 0 L10 10".into()),
                fill: Some(Bindable::param("color", Paint::Solid("#ffffff".into()))),
                stroke: Some(StrokeSpec::default()),
                trim_start: 0.0,
                trim_end: 1.0,
                trim_offset: 0.0,
                fill_rule: FillRule::NonZero,
            },
        );
        let parent_layer = Rona::new(RonaKind::Layer, "Reveal", RonaBody::Empty)
            .with_anim(RonaAnimation {
                keyframes: vec![
                    Keyframe::at(0.0)
                        .with_f32(AnimProp::ClipLeft, 0.25)
                        .with_f32(AnimProp::ClipRight, 0.75)
                        .with_f32(AnimProp::StrokeWidth, 6.0)
                        .with_color(AnimProp::Color, "#ff0055"),
                ],
                ..Default::default()
            })
            .with_child(path_child);

        let muted_sibling = Rona::new(
            RonaKind::Layer,
            "NonSolo",
            RonaBody::Rect {
                width: 10.0,
                height: 10.0,
                corner_radius: [0.0; 4],
                fill: None,
                stroke: None,
            },
        );

        let solo_layer = Rona::new(
            RonaKind::Layer,
            "Solo",
            RonaBody::ComponentRef {
                target_id: Uuid::new_v4(),
                package_rel_path: None,
                param_overrides: HashMap::new(),
            },
        )
        .with_timing(RonaTiming {
            solo: true,
            duration: Some(20.0),
            ..Default::default()
        })
        .with_anim(RonaAnimation {
            keyframes: vec![Keyframe::at(0.0).with_color(AnimProp::Color, "#00ff88")],
            ..Default::default()
        });

        let mut parent_solo = parent_layer;
        parent_solo.timing.solo = true;

        let rich = Rona::new(
            RonaKind::Text,
            "Rich",
            RonaBody::RichText {
                spans: vec![TextSpan {
                    text: Bindable::param("label", "Default".into()),
                    fill: Some(Bindable::param("accent", Paint::Solid("#111111".into()))),
                    font_family: None,
                    font_size: None,
                    font_weight: None,
                    italic: false,
                    underline: false,
                    strikethrough: false,
                    highlight: None,
                    stroke: None,
                }],
                font_family: "Inter".into(),
                font_size: 24.0,
                letter_spacing: 0.0,
                line_height: 1.2,
                align: TextAlign::Center,
                vertical_align: VerticalAlign::Middle,
                wrap_width: None,
            },
        )
        .with_timing(RonaTiming {
            solo: true,
            ..Default::default()
        })
        .with_anim(RonaAnimation {
            keyframes: vec![Keyframe::at(0.0).with_f32(AnimProp::FontSize, 42.0)],
            ..Default::default()
        });

        let root = Rona::new(RonaKind::Project, "Root", RonaBody::Empty)
            .with_child(parent_solo)
            .with_child(muted_sibling)
            .with_child(solo_layer)
            .with_child(rich);

        assert_eq!(root.effective_duration(), Some(20.0));
        assert_eq!(root.collect_asset_ids().len(), 1);
        let cloned = root.clone_with_new_ids();
        assert_ne!(cloned.id, root.id);

        let mut params = HashMap::new();
        params.insert("label".into(), Value::String("Rona".into()));
        params.insert("accent".into(), Value::String("#2244ff".into()));
        let plan = evaluate_rona(&root, 0.0, &params);

        // muted_sibling skipped because siblings have solo=true
        assert!(!plan.items.iter().any(|i| i.name == "NonSolo"));

        let path_item = plan.items.iter().find(|i| i.name == "Path").unwrap();
        assert!((path_item.transform.clip_left - 0.25).abs() < 1e-5);
        assert!((path_item.transform.clip_right - 0.75).abs() < 1e-5);
        if let ResolvedNodeBody::Path { fill, .. } = &path_item.body {
            assert_eq!(fill.as_ref().unwrap().primary_hex(), "#ff0055");
        } else {
            panic!("expected Path");
        }

        let comp_item = plan.items.iter().find(|i| i.name == "Solo").unwrap();
        if let ResolvedNodeBody::ComponentRef { param_overrides, .. } = &comp_item.body {
            assert_eq!(
                param_overrides.get("color").and_then(|v| v.as_str()),
                Some("#00ff88")
            );
            assert_eq!(
                param_overrides.get("label").and_then(|v| v.as_str()),
                Some("Rona")
            );
        } else {
            panic!("expected ComponentRef");
        }

        let rich_item = plan.items.iter().find(|i| i.name == "Rich").unwrap();
        if let ResolvedNodeBody::RichText { spans, font_size, .. } = &rich_item.body {
            assert_eq!(*font_size, 42.0);
            assert_eq!(spans[0].text.fallback(), "Rona");
            assert_eq!(
                spans[0].fill.as_ref().unwrap().fallback().primary_hex(),
                "#2244ff"
            );
        } else {
            panic!("expected RichText");
        }
    }
}
