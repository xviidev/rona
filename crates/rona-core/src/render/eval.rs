//! Evaluasi rekursif tree `Node` menjadi `RenderItem` dan `AudioMixItem`.

use std::collections::{HashMap, HashSet};

use serde_json::Value;
use uuid::Uuid;

use crate::anim::{eval_speed_at, integrate_speed_curve, prop, EvalAnimation};
use crate::content::{Content, ShapeGeometry};
use crate::primitives::Vec2;
use crate::scene::{Node, Scene};
use crate::script_runtime::{ScriptControlMask, ScriptEvalContext, ScriptRuntime};
use crate::style::{BlendMode, MaskCombineMode, MaskKind, Paint};

use super::geometry::Rect2D;
use super::layout::{compute_hybrid_layout, compute_world_bounds, default_content_size};
use super::matrix::Mat2D;
use super::resolve::{
    eval_audio_fade, resolve_effect, resolve_shape, resolve_style, resolve_text_doc,
    resolve_transition, sanitize_f32, sanitize_non_neg,
};
use super::types::{
    AudioMixItem, RenderItem, ResolvedContent, ResolvedEffect, ResolvedMask, ResolvedShapeGeometry,
    ResolvedStyle,
};
use super::{eval_node_timing, interpolate_template, TextMeasurer};

#[derive(Debug, Clone)]
pub(super) struct ParentCtx {
    pub(super) parent_id: Option<Uuid>,
    pub(super) matrix: Mat2D,
    pub(super) opacity: f32,
    pub(super) z_base: i32,
    pub(super) duration: Option<f64>,
    pub(super) parent_size: Vec2,
    pub(super) muted: bool,
    pub(super) audio_volume: f32,
    pub(super) audio_pan: f32,
    pub(super) audio_effects: Vec<ResolvedEffect>,
    pub(super) clip_masks: Vec<ResolvedMask>,
}


pub(super) fn has_any_script(node: &Node) -> bool {
    has_any_script_bounded(node, 0)
}

fn has_any_script_bounded(node: &Node, depth: usize) -> bool {
    if depth > crate::validate::MAX_SCENE_DEPTH {
        return false;
    }
    if node.script.as_deref().is_some_and(|s| !s.trim().is_empty()) {
        return true;
    }
    node.children
        .iter()
        .any(|c| has_any_script_bounded(c, depth + 1))
}

pub(super) fn run_scripts_recursive(
    scene: &mut Scene,
    runtime: &dyn ScriptRuntime,
    ctx: &ScriptEvalContext,
    merged_inputs: &mut HashMap<String, Value>,
    controlled_nodes: &mut HashMap<Uuid, ScriptControlMask>,
) {
    // 1. Jalankan Scene Script (root.script) terlebih dahulu.
    if let Some(root_src) = scene.root.script.clone() {
        if !root_src.trim().is_empty() {
            let mut root_ctx = ctx.clone();
            root_ctx.inputs = merged_inputs.clone();
            root_ctx.current_node_id = None;
            root_ctx.local_time = ctx.time;
            if let Ok(out) = runtime.run_eval(&root_src, scene, &root_ctx) {
                for (k, v) in out.overrides {
                    merged_inputs.insert(k, v);
                }
                for (id, mask) in out.controlled_nodes {
                    let entry = controlled_nodes.entry(id).or_default();
                    entry.overwrite |= mask.overwrite;
                    entry.relative |= mask.relative;
                }
            }
            for def in &scene.inputs {
                merged_inputs
                    .entry(def.key.clone())
                    .or_insert_with(|| def.default_value.clone());
            }
        }
    }

    // 2. Kumpulkan Node Script anak yang aktif pada waktu `ctx.time` (time & visibility culling).
    let root_dur = scene.effective_duration();
    let mut active_node_scripts: Vec<(Uuid, f64, String)> = Vec::new();
    for child in &scene.root.children {
        collect_active_node_scripts(child, root_dur, ctx.time, 1, &mut active_node_scripts);
    }

    // 3. Jalankan setiap Node Script secara top-down dengan `node` dan `localTime` masing-masing.
    for (node_id, local_t, src) in active_node_scripts {
        let mut node_ctx = ctx.clone();
        node_ctx.inputs = merged_inputs.clone();
        node_ctx.current_node_id = Some(node_id.to_string());
        node_ctx.local_time = local_t;
        if let Ok(out) = runtime.run_eval(&src, scene, &node_ctx) {
            for (k, v) in out.overrides {
                merged_inputs.insert(k, v);
            }
            for (id, mask) in out.controlled_nodes {
                let entry = controlled_nodes.entry(id).or_default();
                entry.overwrite |= mask.overwrite;
                entry.relative |= mask.relative;
            }
        }
        for def in &scene.inputs {
            merged_inputs
                .entry(def.key.clone())
                .or_insert_with(|| def.default_value.clone());
        }
    }
}

fn collect_active_node_scripts(
    node: &Node,
    parent_duration: Option<f64>,
    parent_local_t: f64,
    depth: usize,
    out: &mut Vec<(Uuid, f64, String)>,
) {
    if !node.visible || depth > crate::validate::MAX_SCENE_DEPTH {
        return;
    }
    let Some((local_t, eff_dur)) = eval_node_timing(&node.timing, parent_duration, parent_local_t)
    else {
        return;
    };
    if let Some(ref s) = node.script {
        if !s.trim().is_empty() {
            out.push((node.id, local_t, s.clone()));
        }
    }
    for child in &node.children {
        collect_active_node_scripts(child, Some(eff_dur), local_t, depth + 1, out);
    }
}

pub(super) fn collect_hidden_mask_ids(node: &Node, depth: usize, hidden: &mut HashSet<Uuid>) {
    if depth > crate::validate::MAX_SCENE_DEPTH {
        return;
    }
    for m in &node.style.masks {
        if !m.keep_mask_visible {
            if let Some(id) = m.mask_node_id {
                hidden.insert(id);
            }
        }
    }
    for child in &node.children {
        collect_hidden_mask_ids(child, depth + 1, hidden);
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn eval_node(
    scene: &Scene,
    node: &Node,
    tree_root: &Node,
    parent: &ParentCtx,
    parent_local_t: f64,
    inputs: &HashMap<String, Value>,
    text_measurer: Option<&dyn TextMeasurer>,
    script_runtime: Option<&dyn ScriptRuntime>,
    base_script_ctx: Option<&ScriptEvalContext>,
    items: &mut Vec<RenderItem>,
    audio_items: &mut Vec<AudioMixItem>,
    layout_override: Option<(Vec2, Vec2)>,
    depth: usize,
    active_masks: &mut HashSet<Uuid>,
) {
    if !node.visible || depth > crate::validate::MAX_SCENE_DEPTH {
        return;
    }
    let Some((local_t, eff_dur)) = eval_node_timing(&node.timing, parent.duration, parent_local_t)
    else {
        return;
    };

    let anim = node.anim.evaluate(local_t, eff_dur);

    // 1. Selesaikan ukuran kotak (`Frame`) — satu sumber kebenaran.
    let (base_w, base_h) = if let Some((_, size)) = layout_override {
        (size.x, size.y)
    } else if let Content::Text(ref doc) = node.content {
        if let Some(measurer) = text_measurer {
            if node.frame.width.is_auto() {
                let measured = measurer.measure_text(doc, None);
                let w = node.frame.width.resolve(parent.parent_size.x, measured.x);
                let h = node.frame.height.resolve(parent.parent_size.y, measured.y);
                (w, h)
            } else if node.frame.height.is_auto() {
                let w = node.frame.width.resolve(parent.parent_size.x, parent.parent_size.x);
                let measured = measurer.measure_text(doc, Some(w));
                let h = node.frame.height.resolve(parent.parent_size.y, measured.y);
                (w, h)
            } else {
                let fallback_size = default_content_size(&node.content, parent.parent_size);
                let w = node.frame.width.resolve(parent.parent_size.x, fallback_size.x);
                let h = node.frame.height.resolve(parent.parent_size.y, fallback_size.y);
                (w, h)
            }
        } else {
            let fallback_size = default_content_size(&node.content, parent.parent_size);
            let w = node.frame.width.resolve(parent.parent_size.x, fallback_size.x);
            let h = node.frame.height.resolve(parent.parent_size.y, fallback_size.y);
            (w, h)
        }
    } else {
        let fallback_size = default_content_size(&node.content, parent.parent_size);
        let w = node.frame.width.resolve(parent.parent_size.x, fallback_size.x);
        let h = node.frame.height.resolve(parent.parent_size.y, fallback_size.y);
        (w, h)
    };
    let width = sanitize_non_neg(anim.get_f32(prop::FRAME_WIDTH).unwrap_or(base_w));
    let height = sanitize_non_neg(anim.get_f32(prop::FRAME_HEIGHT).unwrap_or(base_h));

    // 2. Selesaikan posisi lokal (`Frame.x`, `Frame.y`).
    let (base_x, base_y) = if let Some((pos, _)) = layout_override {
        (pos.x, pos.y)
    } else {
        (
            node.frame.x.resolve_or(parent.parent_size.x, 0.0),
            node.frame.y.resolve_or(parent.parent_size.y, 0.0),
        )
    };
    let local_x = sanitize_f32(anim.get_f32(prop::FRAME_X).unwrap_or(base_x));
    let local_y = sanitize_f32(anim.get_f32(prop::FRAME_Y).unwrap_or(base_y));

    // 3. Selesaikan transformasi affine (`Transform`).
    let scale = Vec2::new(
        sanitize_f32(anim.get_f32(prop::TRANSFORM_SCALE_X).unwrap_or(node.transform.scale.x)),
        sanitize_f32(anim.get_f32(prop::TRANSFORM_SCALE_Y).unwrap_or(node.transform.scale.y)),
    );
    let rotation =
        sanitize_f32(anim.get_f32(prop::TRANSFORM_ROTATION).unwrap_or(node.transform.rotation));
    let skew = Vec2::new(
        sanitize_f32(anim.get_f32(prop::TRANSFORM_SKEW_X).unwrap_or(node.transform.skew.x)),
        sanitize_f32(anim.get_f32(prop::TRANSFORM_SKEW_Y).unwrap_or(node.transform.skew.y)),
    );
    let anchor = Vec2::new(
        sanitize_f32(anim.get_f32(prop::TRANSFORM_ANCHOR_X).unwrap_or(node.transform.anchor.x)),
        sanitize_f32(anim.get_f32(prop::TRANSFORM_ANCHOR_Y).unwrap_or(node.transform.anchor.y)),
    );

    // 4. Selesaikan Style & Opacity lebih awal agar `Style.warp` dapat menentukan `local_bounds` 1:1.
    let node_opacity = sanitize_f32(anim.get_f32(prop::STYLE_OPACITY).unwrap_or(node.style.opacity))
        .clamp(0.0, 1.0);
    let effective_opacity = (parent.opacity * node_opacity).clamp(0.0, 1.0);
    let resolved_style = resolve_style(&node.style, &anim, inputs, effective_opacity);

    let base_bounds = match &node.content {
        Content::Shape { geometry: ShapeGeometry::Line { from, to }, .. } => Rect2D::new(
            from.x.min(to.x),
            from.y.min(to.y),
            from.x.max(to.x),
            from.y.max(to.y),
        ),
        _ => Rect2D::from_size(width, height),
    };

    // Pivot tetap mengacu pada kotak dasar agar mengubah intensitas warp tidak menggeser posisi node.
    let pivot_x = base_bounds.min_x + base_bounds.width() * anchor.x;
    let pivot_y = base_bounds.min_y + base_bounds.height() * anchor.y;
    let local_bounds = if let Some(ref warp) = resolved_style.warp {
        if warp.is_valid() {
            let (min_u, min_v, max_u, max_v) = warp.deformed_bounds();
            let bw = base_bounds.width();
            let bh = base_bounds.height();
            Rect2D::new(
                base_bounds.min_x + min_u * bw,
                base_bounds.min_y + min_v * bh,
                base_bounds.min_x + max_u * bw,
                base_bounds.min_y + max_v * bh,
            )
        } else {
            base_bounds
        }
    } else {
        base_bounds
    };

    // Bangun matriks lokal: T(local_x + pivot) * R * Skew * S * T(-pivot)
    let trs = Mat2D::from_trs(
        local_x + pivot_x,
        local_y + pivot_y,
        rotation,
        skew.x,
        skew.y,
        scale.x,
        scale.y,
    );
    let shift = Mat2D {
        a: 1.0,
        b: 0.0,
        c: 0.0,
        d: 1.0,
        tx: -pivot_x as f64,
        ty: -pivot_y as f64,
    };
    let local_mat = trs.mul(&shift);
    let world_mat = parent.matrix.mul(&local_mat);
    let world_matrix = world_mat.to_array();

    let world_bounds = compute_world_bounds(&world_mat, &local_bounds);
    let (wx, wy, sx, sy, rot, skx, sky) = world_mat.decompose();

    // 5. Selesaikan Audio hierarkis (+ kumpulkan efek audio anak langsung).
    let muted = parent.muted || node.audio.muted;
    let fade_gain = eval_audio_fade(local_t, eff_dur, node.audio.fade.in_sec, node.audio.fade.out_sec);
    let anim_vol = anim
        .get_f32(prop::AUDIO_VOLUME)
        .unwrap_or(node.audio.volume)
        .clamp(0.0, 4.0);
    let anim_pan = anim
        .get_f32(prop::AUDIO_PAN)
        .unwrap_or(node.audio.pan)
        .clamp(-1.0, 1.0);
    let effective_volume = sanitize_non_neg(parent.audio_volume * anim_vol * fade_gain);
    let effective_pan = sanitize_f32((parent.audio_pan + anim_pan).clamp(-1.0, 1.0));

    let is_visual_layer = matches!(
        node.content,
        Content::Shape { .. }
            | Content::Text(_)
            | Content::Image { .. }
            | Content::Video { .. }
            | Content::Composition { .. }
    );
    let mut effective_audio_effects = parent.audio_effects.clone();
    let mut attached_visual_effects = Vec::new();
    for child in &node.children {
        if child.visible {
            if let Content::Effect(ref spec) = child.content {
                if eval_node_timing(&child.timing, Some(eff_dur), local_t).is_some() {
                    let child_anim = child.anim.evaluate(local_t - child.timing.start, eff_dur);
                    let resolved = resolve_effect(spec, &child_anim, inputs);
                    if spec.is_audio() {
                        effective_audio_effects.push(resolved);
                    } else if is_visual_layer {
                        attached_visual_effects.push(resolved);
                    }
                }
            }
        }
    }

    let z_index = parent.z_base.saturating_add(node.frame.z);

    // 6. Selesaikan Masks (bila ada), dengan penjaga siklus `active_masks`.
    let mut resolved_masks = Vec::new();
    active_masks.insert(node.id);
    for m in &node.style.masks {
        if let Some(mid) = m.mask_node_id {
            if mid != node.id && !active_masks.contains(&mid) {
                if let Some(mask_node) = tree_root.find(mid) {
                    let mut mask_items = Vec::new();
                    let mut dummy_audio = Vec::new();
                    eval_node(
                        scene,
                        mask_node,
                        tree_root,
                        parent,
                        parent_local_t,
                        inputs,
                        text_measurer,
                        script_runtime,
                        base_script_ctx,
                        &mut mask_items,
                        &mut dummy_audio,
                        None,
                        depth + 1,
                        active_masks,
                    );
                    if let Some(mask_item) = mask_items.into_iter().next() {
                        resolved_masks.push(ResolvedMask {
                            kind: m.kind,
                            mode: m.mode,
                            feather: sanitize_non_neg(m.feather),
                            keep_mask_visible: m.keep_mask_visible,
                            item: Box::new(mask_item),
                        });
                    }
                }
            }
        }
    }
    active_masks.remove(&node.id);

    // Terapkan clip_content yang diwariskan dari ancestor (berurutan dengan Intersect bila sudah ada mask).
    for ancestor_clip in &parent.clip_masks {
        let mut clip_mask = ancestor_clip.clone();
        clip_mask.mode = if resolved_masks.is_empty() {
            MaskCombineMode::Add
        } else {
            MaskCombineMode::Intersect
        };
        resolved_masks.push(clip_mask);
    }

    // 7. Selesaikan Content & AudioMixItem.
    let resolved_content = match &node.content {
        Content::Empty => Some(ResolvedContent::Empty),
        Content::Shape { geometry: geom, morph } => Some(ResolvedContent::Shape(resolve_shape(
            geom,
            morph.as_ref(),
            width,
            height,
            resolved_style.corners.radius[0],
            scene,
            &anim,
            inputs,
        ))),
        Content::Text(doc) => {
            let node_sctx = base_script_ctx.map(|b| {
                let mut c = b.clone();
                c.current_node_id = Some(node.id.to_string());
                c.local_time = local_t;
                c
            });
            Some(ResolvedContent::Text(resolve_text_doc(
                doc,
                &resolved_style,
                &anim,
                local_t,
                inputs,
                Some(scene),
                script_runtime,
                node_sctx.as_ref(),
                if node.frame.width.is_auto() { 0.0 } else { width },
                if node.frame.height.is_auto() { 0.0 } else { height },
            )))
        }
        Content::Image {
            asset_id,
            src,
            fit,
            focal,
        } => Some(ResolvedContent::Image {
            asset_id: *asset_id,
            src: interpolate_template(&src.resolve(inputs), inputs),
            fit: *fit,
            focal: *focal,
        }),
        Content::Video {
            asset_id,
            src,
            fit,
            in_point,
            speed,
            reversed,
            loop_media,
            freeze_frame,
        } => {
            let resolved_src = interpolate_template(&src.resolve(inputs), inputs);
            let eff_speed = eval_speed_at(&node.anim, *speed, local_t, eff_dur);
            let media_time = if let Some(ff) = freeze_frame {
                *ff
            } else {
                let progressed = integrate_speed_curve(&node.anim, *speed, local_t, eff_dur);
                if *reversed {
                    (*in_point + (eff_dur * eff_speed - progressed)).max(0.0)
                } else {
                    (*in_point + progressed).max(0.0)
                }
            };
            audio_items.push(AudioMixItem {
                node_id: node.id,
                name: node.name.clone(),
                asset_id: *asset_id,
                src: resolved_src.clone(),
                media_time,
                speed: eff_speed,
                volume: effective_volume,
                pan: effective_pan,
                muted,
                loop_media: *loop_media,
                reversed: *reversed,
                from_video: true,
                effects: effective_audio_effects.clone(),
            });
            Some(ResolvedContent::Video {
                asset_id: *asset_id,
                src: resolved_src,
                fit: *fit,
                media_time,
                speed: eff_speed,
                reversed: *reversed,
                loop_media: *loop_media,
                freeze_frame: *freeze_frame,
            })
        }
        Content::Audio {
            asset_id,
            src,
            in_point,
            speed,
            loop_media,
        } => {
            let resolved_src = interpolate_template(&src.resolve(inputs), inputs);
            let eff_speed = eval_speed_at(&node.anim, *speed, local_t, eff_dur);
            let progressed = integrate_speed_curve(&node.anim, *speed, local_t, eff_dur);
            let media_time = (*in_point + progressed).max(0.0);
            audio_items.push(AudioMixItem {
                node_id: node.id,
                name: node.name.clone(),
                asset_id: *asset_id,
                src: resolved_src,
                media_time,
                speed: eff_speed,
                volume: effective_volume,
                pan: effective_pan,
                muted,
                loop_media: *loop_media,
                reversed: false,
                from_video: false,
                effects: effective_audio_effects.clone(),
            });
            None
        }
        Content::Effect(spec) => {
            if spec.is_audio() {
                None
            } else {
                Some(ResolvedContent::Effect(resolve_effect(spec, &anim, inputs)))
            }
        }
        Content::Transition(spec) => Some(ResolvedContent::Transition(resolve_transition(
            spec,
            local_t,
            eff_dur,
            &anim,
            inputs,
        ))),
        Content::Composition {
            element_id,
            scene: sub_scene_opt,
            in_point,
            speed,
            loop_media,
            inputs: comp_inputs,
        } => sub_scene_opt.as_ref().map(|sub_scene| {
            let eff_speed = if speed.is_finite() { *speed } else { 1.0 };
            let mut comp_t = (*in_point + local_t * eff_speed).max(0.0);
            if *loop_media {
                if let Some(sub_dur) = sub_scene.effective_duration().filter(|d| *d > 1e-4) {
                    comp_t = comp_t.rem_euclid(sub_dur);
                }
            }
            let mut merged = inputs.clone();
            for (k, v) in comp_inputs {
                merged.insert(k.clone(), v.clone());
            }
            let sub_ctx = super::EvalContext {
                inputs: merged,
                ..Default::default()
            };
            let sub_plan = super::evaluate_scene_with_depth(sub_scene, comp_t, &sub_ctx, depth + 1);
            // Gabungkan audio dari dalam Pre-Comp ke mix audio scene utama.
            for mut a in sub_plan.audio_items.clone() {
                a.volume *= effective_volume;
                a.pan = (a.pan + effective_pan).clamp(-1.0, 1.0);
                a.muted = a.muted || muted;
                a.speed *= eff_speed;
                if !effective_audio_effects.is_empty() {
                    a.effects.extend(effective_audio_effects.iter().cloned());
                }
                audio_items.push(a);
            }
            ResolvedContent::Composition {
                element_id: element_id.clone(),
                source_width: sub_scene.width.max(1),
                source_height: sub_scene.height.max(1),
                plan: Box::new(sub_plan),
            }
        }),
    };

    // Jika `clip_content` aktif pada node non-root dan ukuran kotak <= 0,
    // seluruh anak terpotong penuh (tidak boleh bocor tanpa mask).
    let clip_collapsed = node.id != tree_root.id
        && resolved_style.clip_content
        && (width <= 0.0 || height <= 0.0);

    // Siapkan clip mask untuk children bila `clip_content` aktif pada node non-root.
    // `scene.root` dikecualikan karena framebuffer kanvas sudah memotong ke ukuran scene.
    let self_clip_mask = if !node.children.is_empty()
        && node.id != tree_root.id
        && resolved_style.clip_content
        && width > 0.0
        && height > 0.0
    {
        let clip_shape = match &resolved_content {
            Some(ResolvedContent::Shape(geom)) => ResolvedContent::Shape(geom.clone()),
            _ => ResolvedContent::Shape(ResolvedShapeGeometry::Rect),
        };
        let clip_item = RenderItem {
            node_id: node.id,
            parent_id: parent.parent_id,
            role: None,
            name: format!("{} (Clip)", node.name),
            locked: false,
            local_time: local_t,
            duration: eff_dur,
            z_index,
            world_matrix,
            local_bounds,
            world_bounds,
            world_pos: Vec2::new(wx, wy),
            scale: Vec2::new(sx, sy),
            rotation: rot,
            skew: Vec2::new(skx, sky),
            anchor,
            opacity: 1.0,
            style: ResolvedStyle {
                opacity: 1.0,
                blend_mode: BlendMode::Normal,
                fills: vec![Paint::solid("#FFFFFF")],
                strokes: Vec::new(),
                shadows: Vec::new(),
                corners: resolved_style.corners,
                clip_content: false,
                crop: None,
                warp: resolved_style.warp.clone(),
            },
            masks: Vec::new(),
            effects: Vec::new(),
            anim: EvalAnimation::default(),
            content: clip_shape,
        };
        Some(ResolvedMask {
            kind: MaskKind::Alpha,
            mode: MaskCombineMode::Add,
            feather: 0.0,
            keep_mask_visible: true,
            item: Box::new(clip_item),
        })
    } else {
        None
    };

    if let Some(content) = resolved_content {
        items.push(RenderItem {
            node_id: node.id,
            parent_id: parent.parent_id,
            role: node.role.clone(),
            name: node.name.clone(),
            locked: node.locked,
            local_time: local_t,
            duration: eff_dur,
            z_index,
            world_matrix,
            local_bounds,
            world_bounds,
            world_pos: Vec2::new(wx, wy),
            scale: Vec2::new(sx, sy),
            rotation: rot,
            skew: Vec2::new(skx, sky),
            anchor,
            opacity: effective_opacity,
            style: resolved_style,
            masks: resolved_masks,
            effects: attached_visual_effects,
            anim,
            content,
        });
    }

    // 8. Evaluasi children (dengan layout hybrid: None / Flex / Grid + Flow / Absolute).
    if node.children.is_empty() || clip_collapsed {
        return;
    }

    let mut child_clip_masks = parent.clip_masks.clone();
    if let Some(mut cm) = self_clip_mask {
        cm.mode = if child_clip_masks.is_empty() {
            MaskCombineMode::Add
        } else {
            MaskCombineMode::Intersect
        };
        child_clip_masks.push(cm);
    }

    let child_parent = ParentCtx {
        parent_id: Some(node.id),
        matrix: world_mat,
        opacity: effective_opacity,
        z_base: z_index,
        duration: Some(eff_dur),
        parent_size: Vec2::new(width, height),
        muted,
        audio_volume: effective_volume,
        audio_pan: effective_pan,
        audio_effects: effective_audio_effects,
        clip_masks: child_clip_masks,
    };

    let flow_rects = node
        .layout
        .as_ref()
        .map(|layout| compute_hybrid_layout(layout, &node.children, Vec2::new(width, height)));

    for (idx, child) in node.children.iter().enumerate() {
        if is_visual_layer {
            if let Content::Effect(ref spec) = child.content {
                if !spec.is_audio() {
                    continue;
                }
            }
        }
        let override_rect = flow_rects
            .as_ref()
            .and_then(|map| map.get(&idx).copied());
        eval_node(
            scene,
            child,
            tree_root,
            &child_parent,
            local_t,
            inputs,
            text_measurer,
            script_runtime,
            base_script_ctx,
            items,
            audio_items,
            override_rect,
            depth + 1,
            active_masks,
        );
    }
}

