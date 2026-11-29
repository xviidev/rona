use std::collections::{HashMap, HashSet};

use serde_json::Value;
use uuid::Uuid;

use super::anim::{eval_animation, AnimProp, EvalTransform, MotionPresetKind};
use super::node::{
    FillRule, MediaFit, RonaBody, ShaderUniform, TextAlign, TextBackground, TextSpan,
    TransitionKind, VerticalAlign,
};
use super::style::{
    Bindable, BlendMode, DropShadow, FilterEffect, MaskCombineMode, MaskKind, Paint, RonaStyle,
    StrokeSpec,
};
use super::{CanvasBackground, LayoutAlign, LayoutDirection, Rona, RonaKind, RonaTiming};

/// Latar belakang kanvas yang sudah dievaluasi untuk `RenderPlan`.
#[derive(Debug, Clone, PartialEq)]
pub enum ResolvedCanvasBackground {
    Paint(Paint),
    Image {
        asset_id: Option<Uuid>,
        src: String,
        fit: MediaFit,
        blur: f32,
        opacity: f32,
    },
    Video {
        asset_id: Option<Uuid>,
        src: String,
        fit: MediaFit,
        media_time: f64,
        blur: f32,
        opacity: f32,
    },
    BlurredSource {
        blur: f32,
        opacity: f32,
        tint: Option<String>,
    },
}

/// Hasil evaluasi masking yang sudah terhubung ke item masker-nya.
#[derive(Debug, Clone, PartialEq)]
pub struct ResolvedMask {
    pub kind: MaskKind,
    pub mode: MaskCombineMode,
    pub feather: f32,
    pub item: Box<RenderItem>,
}

/// Hasil evaluasi akhir yang siap dirender oleh backend (egui canvas, resvg, wgpu, ffmpeg).
#[derive(Debug, Clone, PartialEq)]
pub struct RenderPlan {
    pub time: f64,
    pub background: Option<ResolvedCanvasBackground>,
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
    pub masks: Vec<ResolvedMask>,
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
    Custom {
        kind: String,
        data: HashMap<String, Value>,
    },
}

/// Matriks affine 2D `[a, b, c, d, tx, ty]` (`x' = a*x + c*y + tx`, `y' = b*x + d*y + ty`).
#[derive(Debug, Clone, Copy, PartialEq)]
struct Mat2D {
    a: f64,
    b: f64,
    c: f64,
    d: f64,
    tx: f64,
    ty: f64,
}

impl Mat2D {
    fn identity() -> Self {
        Self {
            a: 1.0,
            b: 0.0,
            c: 0.0,
            d: 1.0,
            tx: 0.0,
            ty: 0.0,
        }
    }

    fn from_trs(
        x: f32,
        y: f32,
        rot_deg: f32,
        skew_x_deg: f32,
        skew_y_deg: f32,
        scale_x: f32,
        scale_y: f32,
    ) -> Self {
        let r = (rot_deg as f64).to_radians();
        let (sr, cr) = r.sin_cos();
        let kx = (skew_x_deg as f64).to_radians().tan();
        let ky = (skew_y_deg as f64).to_radians().tan();
        let sx = scale_x as f64;
        let sy = scale_y as f64;
        // R * Skew * S
        let m00 = (cr - sr * ky) * sx;
        let m10 = (sr + cr * ky) * sx;
        let m01 = (cr * kx - sr) * sy;
        let m11 = (sr * kx + cr) * sy;
        Self {
            a: m00,
            b: m10,
            c: m01,
            d: m11,
            tx: x as f64,
            ty: y as f64,
        }
    }

    fn mul(&self, rhs: &Self) -> Self {
        Self {
            a: self.a * rhs.a + self.c * rhs.b,
            b: self.b * rhs.a + self.d * rhs.b,
            c: self.a * rhs.c + self.c * rhs.d,
            d: self.b * rhs.c + self.d * rhs.d,
            tx: self.a * rhs.tx + self.c * rhs.ty + self.tx,
            ty: self.b * rhs.tx + self.d * rhs.ty + self.ty,
        }
    }

    fn is_pure_translation(&self) -> bool {
        (self.a - 1.0).abs() < 1e-9
            && self.b.abs() < 1e-9
            && self.c.abs() < 1e-9
            && (self.d - 1.0).abs() < 1e-9
    }

    fn decompose(&self) -> (f32, f32, f32, f32, f32, f32, f32) {
        // Pure Y-skew (no rotation/X-skew): preserve skew_y cleanly for exact roundtrip.
        if self.c.abs() < 1e-9 && self.b.abs() > 1e-9 && self.a.abs() > 1e-9 && self.d.abs() > 1e-9 {
            let skew_y = (self.b / self.a).atan().to_degrees() as f32;
            return (
                self.tx as f32,
                self.ty as f32,
                self.a as f32,
                self.d as f32,
                0.0_f32,
                0.0_f32,
                skew_y,
            );
        }

        let mut sx = self.a.hypot(self.b);
        if sx <= 1e-9 {
            let sy = self.c.hypot(self.d);
            return (
                self.tx as f32,
                self.ty as f32,
                0.0_f32,
                sy as f32,
                0.0_f32,
                0.0_f32,
                0.0_f32,
            );
        }

        let det = self.a * self.d - self.b * self.c;
        if det < 0.0 {
            let rot_pos = self.b.atan2(self.a);
            let rot_neg = (-self.b).atan2(-self.a);
            if rot_neg.abs() < rot_pos.abs() {
                sx = -sx;
            }
        }

        let rot_rad = (self.b / sx).atan2(self.a / sx);
        let (sr, cr) = rot_rad.sin_cos();
        let u0 = cr * self.c + sr * self.d;
        let u1 = -sr * self.c + cr * self.d;
        let sy = u1;
        let skew_x = if u1.abs() > 1e-9 {
            (u0 / u1).atan().to_degrees() as f32
        } else {
            0.0_f32
        };

        (
            self.tx as f32,
            self.ty as f32,
            sx as f32,
            sy as f32,
            rot_rad.to_degrees() as f32,
            skew_x,
            0.0_f32,
        )
    }
}

#[derive(Debug, Clone)]
struct ParentCtx {
    matrix: Mat2D,
    opacity: f32,
    z_base: i32,
    duration: Option<f64>,
    muted: bool,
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
        if d <= 0.0 || local_t >= d {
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
    let mut blur_animated_nodes = HashSet::new();
    let root_ctx = ParentCtx {
        matrix: Mat2D::identity(),
        opacity: 1.0,
        z_base: 0,
        duration: duration_override
            .or(root.timing.duration)
            .or_else(|| root.effective_duration()),
        muted: false,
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
        &mut blur_animated_nodes,
    );

    items.sort_by_key(|item| item.z_index);

    // Hubungkan `style.masks` ke `RenderItem` masker-nya, lalu sembunyikan node masker dari render utama.
    let by_id: HashMap<Uuid, RenderItem> = items.iter().map(|it| (it.node_id, it.clone())).collect();
    let mut used_mask_ids = Vec::new();
    for item in &mut items {
        let mut resolved_list = Vec::new();
        let mut seen_mask_ids = Vec::new();
        for mask_spec in &item.style.masks {
            if let Some(mask_id) = mask_spec.mask_node_id {
                if mask_id != item.node_id && !seen_mask_ids.contains(&mask_id) {
                    if let Some(mask_item) = by_id.get(&mask_id) {
                        seen_mask_ids.push(mask_id);
                        let node_blur = mask_item
                            .filters
                            .iter()
                            .filter_map(|f| match f {
                                FilterEffect::Blur { radius } => Some(radius.max(0.0)),
                                _ => None,
                            })
                            .fold(0.0_f32, f32::max);
                        let feather = if blur_animated_nodes.contains(&mask_id) {
                            node_blur.max(0.0)
                        } else {
                            mask_spec.feather.max(0.0).max(node_blur)
                        };
                        resolved_list.push(ResolvedMask {
                            kind: mask_spec.kind,
                            mode: mask_spec.mode,
                            feather,
                            item: Box::new(mask_item.clone()),
                        });
                        if !used_mask_ids.contains(&mask_id) {
                            used_mask_ids.push(mask_id);
                        }
                    }
                }
            }
        }
        item.masks = resolved_list;
    }
    if !used_mask_ids.is_empty() {
        items.retain(|it| !used_mask_ids.contains(&it.node_id));
    }

    let background = root
        .canvas
        .as_ref()
        .and_then(|c| c.background.as_ref())
        .map(|bg| resolve_canvas_background(bg, time, &merged_params));

    RenderPlan {
        time,
        background,
        items,
        audio_items,
    }
}

/// Mengevaluasi pohon `Rona` sekaligus me-resolve `ComponentRef` menggunakan daftar `RonaPackage`.
///
/// Menghasilkan `RenderPlan` tunggal yang siap dirender oleh backend manapun tanpa perlu
/// evaluasi ulang `ComponentRef` di setiap kompositor.
const MAX_COMPONENT_DEPTH: usize = 32;

pub fn evaluate_rona_with_packages(
    root: &Rona,
    time: f64,
    duration_override: Option<f64>,
    params: &HashMap<String, Value>,
    doc_w: f32,
    doc_h: f32,
    packages: &[super::RonaPackage],
) -> RenderPlan {
    let mut visited = HashSet::new();
    evaluate_rona_with_packages_inner(
        root,
        time,
        duration_override,
        params,
        doc_w,
        doc_h,
        packages,
        &mut visited,
        0,
    )
}

#[allow(clippy::too_many_arguments)]
fn evaluate_rona_with_packages_inner(
    root: &Rona,
    time: f64,
    duration_override: Option<f64>,
    params: &HashMap<String, Value>,
    doc_w: f32,
    doc_h: f32,
    packages: &[super::RonaPackage],
    visited: &mut HashSet<Uuid>,
    depth: usize,
) -> RenderPlan {
    let mut plan = evaluate_rona_with_duration(root, time, duration_override, params);
    if packages.is_empty() || depth >= MAX_COMPONENT_DEPTH {
        return plan;
    }
    let mut expanded = Vec::with_capacity(plan.items.len());
    let mut extra_audio = Vec::new();
    for item in plan.items {
        if let ResolvedNodeBody::ComponentRef {
            target_id,
            ref param_overrides,
            ..
        } = item.body
        {
            if let Some(pkg) = packages.iter().find(|p| p.manifest.id == target_id) {
                if !visited.insert(target_id) {
                    continue;
                }
                let cw = pkg.manifest.canvas.width.max(1) as f32;
                let ch = pkg.manifest.canvas.height.max(1) as f32;
                let dw = doc_w.max(1.0);
                let dh = doc_h.max(1.0);
                let ratio_scale = pkg.root.placement.resolve_scale_in(cw, dw);
                let (rx_off, ry_off) = if pkg.root.placement.x.abs() < 1e-4
                    && pkg.root.placement.y.abs() < 1e-4
                {
                    pkg.root.placement.resolve_offset_in(dw, dh)
                } else {
                    (0.0, 0.0)
                };
                let sub_plan = evaluate_rona_with_packages_inner(
                    &pkg.root,
                    item.local_time,
                    Some(item.duration),
                    param_overrides,
                    cw,
                    ch,
                    packages,
                    visited,
                    depth + 1,
                );
                visited.remove(&target_id);
                let parent_mat = Mat2D::from_trs(
                    rx_off + item.world_x,
                    ry_off + item.world_y,
                    item.rotation_deg,
                    item.skew_x,
                    item.skew_y,
                    item.scale_x * ratio_scale,
                    item.scale_y * ratio_scale,
                );
                for mut sub in sub_plan.items {
                    if parent_mat.is_pure_translation() {
                        sub.world_x += parent_mat.tx as f32;
                        sub.world_y += parent_mat.ty as f32;
                    } else {
                        let sub_mat = Mat2D::from_trs(
                            sub.world_x,
                            sub.world_y,
                            sub.rotation_deg,
                            sub.skew_x,
                            sub.skew_y,
                            sub.scale_x,
                            sub.scale_y,
                        );
                        let comp_mat = parent_mat.mul(&sub_mat);
                        let (wx, wy, sx, sy, rot, kx, ky) = comp_mat.decompose();
                        sub.world_x = wx;
                        sub.world_y = wy;
                        sub.scale_x = sx;
                        sub.scale_y = sy;
                        sub.rotation_deg = rot;
                        sub.skew_x = kx;
                        sub.skew_y = ky;
                    }
                    sub.opacity = (item.opacity * sub.opacity).clamp(0.0, 1.0);
                    sub.z_index = item.z_index.saturating_add(sub.z_index);
                    sub.transform.clip_left = sub.transform.clip_left.max(item.transform.clip_left);
                    sub.transform.clip_right = sub.transform.clip_right.min(item.transform.clip_right);
                    sub.transform.clip_top = sub.transform.clip_top.max(item.transform.clip_top);
                    sub.transform.clip_bottom = sub.transform.clip_bottom.min(item.transform.clip_bottom);
                    expanded.push(sub);
                }
                extra_audio.extend(sub_plan.audio_items);
                continue;
            }
        }
        expanded.push(item);
    }
    expanded.sort_by_key(|item| item.z_index);
    plan.items = expanded;
    plan.audio_items.extend(extra_audio);
    plan
}

fn resolve_canvas_background(
    bg: &CanvasBackground,
    time: f64,
    params: &HashMap<String, Value>,
) -> ResolvedCanvasBackground {
    match bg {
        CanvasBackground::Paint(p) => ResolvedCanvasBackground::Paint(p.clone()),
        CanvasBackground::Image {
            asset_id,
            src,
            fit,
            blur,
            opacity,
        } => ResolvedCanvasBackground::Image {
            asset_id: *asset_id,
            src: src.resolve(params),
            fit: *fit,
            blur: blur.max(0.0),
            opacity: opacity.clamp(0.0, 1.0),
        },
        CanvasBackground::Video {
            asset_id,
            src,
            fit,
            in_point,
            speed,
            blur,
            opacity,
            loop_media,
        } => {
            let rel = time * (*speed);
            let wrapped = if *loop_media {
                params
                    .get("bg_source_duration")
                    .or_else(|| params.get("source_duration"))
                    .and_then(Value::as_f64)
                    .filter(|&d| d > 0.0)
                    .map_or(rel, |d| rel.rem_euclid(d))
            } else {
                rel
            };
            ResolvedCanvasBackground::Video {
                asset_id: *asset_id,
                src: src.resolve(params),
                fit: *fit,
                media_time: (*in_point + wrapped).max(0.0),
                blur: blur.max(0.0),
                opacity: opacity.clamp(0.0, 1.0),
            }
        }
        CanvasBackground::BlurredSource {
            blur,
            opacity,
            tint,
        } => ResolvedCanvasBackground::BlurredSource {
            blur: blur.max(0.0),
            opacity: opacity.clamp(0.0, 1.0),
            tint: tint.clone(),
        },
    }
}

fn eval_recursive(
    node: &Rona,
    parent_local_t: f64,
    parent: &ParentCtx,
    params: &HashMap<String, Value>,
    items: &mut Vec<RenderItem>,
    audio_items: &mut Vec<AudioMixItem>,
    blur_animated_nodes: &mut HashSet<Uuid>,
) {
    eval_recursive_with_dur(
        node,
        parent_local_t,
        None,
        parent,
        params,
        items,
        audio_items,
        blur_animated_nodes,
    );
}

#[allow(clippy::too_many_arguments)]
fn eval_recursive_with_dur(
    node: &Rona,
    parent_local_t: f64,
    duration_override: Option<f64>,
    parent: &ParentCtx,
    params: &HashMap<String, Value>,
    items: &mut Vec<RenderItem>,
    audio_items: &mut Vec<AudioMixItem>,
    blur_animated_nodes: &mut HashSet<Uuid>,
) {
    let mut timing_eff = node.timing.clone();
    if let Some(d) = duration_override {
        timing_eff.duration = Some(d);
    }
    let Some((local_t, eff_dur)) = eval_node_timing(&timing_eff, parent.duration, parent_local_t)
    else {
        return;
    };

    // Load child param defaults when not already present in params.
    let owned_params;
    let eff_params = if node.params.iter().any(|p| !params.contains_key(&p.key)) {
        let mut merged = params.clone();
        for p in &node.params {
            merged
                .entry(p.key.clone())
                .or_insert_with(|| p.default_value.clone());
        }
        owned_params = merged;
        &owned_params
    } else {
        params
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

    let mut base_tr = EvalTransform {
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
    apply_node_bindings(&node.bindings, eff_params, &mut base_tr);

    let mut tr = eval_animation(&node.anim, local_t, eff_dur, &base_tr);
    tr.clip_left = tr.clip_left.max(parent.clip_left);
    tr.clip_right = tr.clip_right.min(parent.clip_right);
    tr.clip_top = tr.clip_top.max(parent.clip_top);
    tr.clip_bottom = tr.clip_bottom.min(parent.clip_bottom);
    let (cl, cr, ct, cb) = (tr.clip_left, tr.clip_right, tr.clip_top, tr.clip_bottom);

    // Transformasi lokal ke dunia dengan komposisi matriks affine 2D parent.
    let local_mat = Mat2D::from_trs(
        tr.x,
        tr.y,
        tr.rotation_deg,
        tr.skew_x,
        tr.skew_y,
        tr.scale_x,
        tr.scale_y,
    );
    let world_mat = parent.matrix.mul(&local_mat);
    let (world_x, world_y, world_scale_x, world_scale_y, world_rot, world_skew_x, world_skew_y) =
        if parent.matrix.is_pure_translation() {
            (
                parent.matrix.tx as f32 + tr.x,
                parent.matrix.ty as f32 + tr.y,
                tr.scale_x,
                tr.scale_y,
                tr.rotation_deg,
                tr.skew_x,
                tr.skew_y,
            )
        } else {
            world_mat.decompose()
        };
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
            src: src.resolve(eff_params),
            media_time: (*in_point + local_t * (*speed)).max(0.0),
            speed: *speed,
            volume: gain,
            pan: tr.pan.unwrap_or(*pan),
            muted: muted || *body_muted,
            loop_media: *loop_media,
        });
    } else {
        let resolved_body = resolve_body(
            &node.body,
            &tr,
            local_t,
            eff_dur,
            muted,
            &node.bindings,
            eff_params,
        );
        let mut filters = node.style.filters.clone();
        let has_kf = |prop: &AnimProp| {
            node.anim
                .keyframes
                .iter()
                .any(|k| k.get_f32(prop).is_some())
        };
        let blur_animated = has_kf(&AnimProp::Blur)
            || node.bindings.contains_key("blur")
            || node
                .anim
                .in_presets
                .iter()
                .any(|p| p.kind == MotionPresetKind::BlurIn && p.duration > 0.0)
            || node
                .anim
                .out_presets
                .iter()
                .any(|p| p.kind == MotionPresetKind::BlurOut && p.duration > 0.0);
        if blur_animated {
            blur_animated_nodes.insert(node.id);
        }
        let brightness_animated =
            has_kf(&AnimProp::Brightness) || node.bindings.contains_key("brightness");
        let contrast_animated =
            has_kf(&AnimProp::Contrast) || node.bindings.contains_key("contrast");
        let saturation_animated =
            has_kf(&AnimProp::Saturation) || node.bindings.contains_key("saturation");

        if tr.blur > 0.0 {
            if let Some(FilterEffect::Blur { radius }) =
                filters.iter_mut().find(|f| matches!(f, FilterEffect::Blur { .. }))
            {
                *radius = tr.blur;
            } else {
                filters.push(FilterEffect::Blur { radius: tr.blur });
            }
        } else if blur_animated {
            filters.retain(|f| !matches!(f, FilterEffect::Blur { .. }));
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
        } else if brightness_animated {
            filters.retain(|f| !matches!(f, FilterEffect::Brightness { .. }));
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
        } else if contrast_animated {
            filters.retain(|f| !matches!(f, FilterEffect::Contrast { .. }));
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
        } else if saturation_animated {
            filters.retain(|f| !matches!(f, FilterEffect::Saturation { .. }));
        }

        let existing_adjust = filters.iter().find_map(|f| match f {
            FilterEffect::Adjust(a) => Some(a.clone()),
            _ => None,
        });
        let has_adjust_override = tr.exposure.is_some()
            || tr.vibrance.is_some()
            || tr.temperature.is_some()
            || tr.tint.is_some()
            || tr.highlights.is_some()
            || tr.shadows.is_some()
            || tr.whites.is_some()
            || tr.blacks.is_some()
            || tr.fade.is_some()
            || tr.clarity.is_some()
            || tr.sharpen.is_some();
        let mut eff_adjust = node
            .style
            .adjust
            .clone()
            .or(existing_adjust)
            .unwrap_or_default();
        if let Some(v) = tr.exposure { eff_adjust.exposure = v; }
        if let Some(v) = tr.vibrance { eff_adjust.vibrance = v; }
        if let Some(v) = tr.temperature { eff_adjust.temperature = v; }
        if let Some(v) = tr.tint { eff_adjust.tint = v; }
        if let Some(v) = tr.highlights { eff_adjust.highlights = v; }
        if let Some(v) = tr.shadows { eff_adjust.shadows = v; }
        if let Some(v) = tr.whites { eff_adjust.whites = v; }
        if let Some(v) = tr.blacks { eff_adjust.blacks = v; }
        if let Some(v) = tr.fade { eff_adjust.fade = v; }
        if let Some(v) = tr.clarity { eff_adjust.clarity = v; }
        if let Some(v) = tr.sharpen { eff_adjust.sharpen = v; }
        if !eff_adjust.is_neutral() {
            if let Some(FilterEffect::Adjust(existing)) = filters
                .iter_mut()
                .find(|f| matches!(f, FilterEffect::Adjust(_)))
            {
                *existing = eff_adjust;
            } else {
                filters.push(FilterEffect::Adjust(eff_adjust));
            }
        } else if has_adjust_override {
            filters.retain(|f| !matches!(f, FilterEffect::Adjust(_)));
        }

        let mut resolved_style = node.style.clone();
        if let Some(r) = tr.corner_radius {
            resolved_style.corner_radius = [r.max(0.0); 4];
        }

        #[allow(deprecated)]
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
            style: resolved_style,
            masks: Vec::new(),
            body: resolved_body,
        });
    }

    let child_canvas = node
        .canvas
        .as_ref()
        .map(|c| (c.width.max(1) as f32, c.height.max(1) as f32))
        .or(parent.canvas_size);
    let child_ctx = ParentCtx {
        matrix: world_mat,
        opacity: world_opacity,
        z_base: z_index,
        duration: Some(eff_dur),
        muted,
        canvas_size: child_canvas,
        clip_left: cl,
        clip_right: cr,
        clip_top: ct,
        clip_bottom: cb,
    };

    let has_solo = node.children.iter().any(|c| c.timing.solo);
    if let Some(ref layout) = node.layout.as_ref().filter(|l| l.direction != LayoutDirection::None) {
        let [pad_top, pad_right, pad_bottom, pad_left] = layout.padding;
        let visible_children: Vec<&Rona> = node
            .children
            .iter()
            .filter(|c| !has_solo || c.timing.solo)
            .collect();
        let max_cross = visible_children
            .iter()
            .map(|c| {
                let (cw, ch) = node_layout_size(c);
                match layout.direction {
                    LayoutDirection::Row => ch,
                    LayoutDirection::Column => cw,
                    LayoutDirection::None => 0.0,
                }
            })
            .fold(0.0_f32, f32::max);
        let (explicit_w, explicit_h) = node_explicit_size(node);
        let avail_cross = match layout.direction {
            LayoutDirection::Row => {
                if explicit_h > 0.0 {
                    (explicit_h - pad_top - pad_bottom).max(0.0)
                } else {
                    max_cross
                }
            }
            LayoutDirection::Column => {
                if explicit_w > 0.0 {
                    (explicit_w - pad_left - pad_right).max(0.0)
                } else {
                    max_cross
                }
            }
            LayoutDirection::None => 0.0,
        };
        let mut cursor = match layout.direction {
            LayoutDirection::Row => pad_left,
            LayoutDirection::Column => pad_top,
            LayoutDirection::None => 0.0,
        };
        for child in visible_children {
            let (cw, ch) = node_layout_size(child);
            let (dx, dy) = match layout.direction {
                LayoutDirection::Row => {
                    let cross = match layout.align {
                        LayoutAlign::Start => pad_top,
                        LayoutAlign::Center => pad_top + (avail_cross - ch) * 0.5,
                        LayoutAlign::End => pad_top + (avail_cross - ch),
                    };
                    let pos = (cursor, cross);
                    cursor += cw + layout.gap;
                    pos
                }
                LayoutDirection::Column => {
                    let cross = match layout.align {
                        LayoutAlign::Start => pad_left,
                        LayoutAlign::Center => pad_left + (avail_cross - cw) * 0.5,
                        LayoutAlign::End => pad_left + (avail_cross - cw),
                    };
                    let pos = (cross, cursor);
                    cursor += ch + layout.gap;
                    pos
                }
                LayoutDirection::None => (0.0, 0.0),
            };
            let mut layout_ctx = child_ctx.clone();
            layout_ctx.matrix = child_ctx.matrix.mul(&Mat2D::from_trs(dx, dy, 0.0, 0.0, 0.0, 1.0, 1.0));
            eval_recursive(child, local_t, &layout_ctx, eff_params, items, audio_items, blur_animated_nodes);
        }
    } else {
        for child in &node.children {
            if has_solo && !child.timing.solo {
                continue;
            }
            eval_recursive(child, local_t, &child_ctx, eff_params, items, audio_items, blur_animated_nodes);
        }
    }
}

fn node_explicit_size(node: &Rona) -> (f32, f32) {
    let (bw, bh) = match &node.body {
        RonaBody::Rect { width, height, .. }
        | RonaBody::Image { width, height, .. }
        | RonaBody::Video { width, height, .. } => (*width, *height),
        RonaBody::Circle { radius, .. } => (radius * 2.0, radius * 2.0),
        RonaBody::Ellipse { rx, ry, .. } => (rx * 2.0, ry * 2.0),
        RonaBody::Polygon { radius, .. } => (radius * 2.0, radius * 2.0),
        _ => (0.0, 0.0),
    };
    (
        node.placement.width.unwrap_or(bw) * node.placement.scale_x,
        node.placement.height.unwrap_or(bh) * node.placement.scale_y,
    )
}

fn node_layout_size(node: &Rona) -> (f32, f32) {
    let (ew, eh) = node_explicit_size(node);
    if ew > 0.0 || eh > 0.0 {
        return (ew, eh);
    }
    if let Some(ref layout) = node.layout.as_ref().filter(|l| l.direction != LayoutDirection::None) {
        let [pad_top, pad_right, pad_bottom, pad_left] = layout.padding;
        let has_solo = node.children.iter().any(|c| c.timing.solo);
        let mut count = 0usize;
        let mut sum_main = 0.0_f32;
        let mut max_cross = 0.0_f32;
        for child in &node.children {
            if has_solo && !child.timing.solo {
                continue;
            }
            let (cw, ch) = node_layout_size(child);
            match layout.direction {
                LayoutDirection::Row => {
                    sum_main += cw;
                    max_cross = max_cross.max(ch);
                }
                LayoutDirection::Column => {
                    sum_main += ch;
                    max_cross = max_cross.max(cw);
                }
                LayoutDirection::None => {}
            }
            count += 1;
        }
        let gaps = if count > 1 {
            layout.gap * (count - 1) as f32
        } else {
            0.0
        };
        let (w, h) = match layout.direction {
            LayoutDirection::Row => (
                pad_left + sum_main + gaps + pad_right,
                pad_top + max_cross + pad_bottom,
            ),
            LayoutDirection::Column => (
                pad_left + max_cross + pad_right,
                pad_top + sum_main + gaps + pad_bottom,
            ),
            LayoutDirection::None => (0.0, 0.0),
        };
        return (w * node.placement.scale_x, h * node.placement.scale_y);
    }
    (0.0, 0.0)
}

fn resolve_binding_f32(
    bindings: &HashMap<String, String>,
    params: &HashMap<String, Value>,
    prop: &str,
) -> Option<f32> {
    let param_name = bindings.get(prop)?;
    params
        .get(param_name)
        .and_then(Value::as_f64)
        .map(|n| n as f32)
}

fn apply_node_bindings(
    bindings: &HashMap<String, String>,
    params: &HashMap<String, Value>,
    tr: &mut EvalTransform,
) {
    if bindings.is_empty() {
        return;
    }
    if let Some(v) = resolve_binding_f32(bindings, params, "x") {
        tr.x = v;
    }
    if let Some(v) = resolve_binding_f32(bindings, params, "y") {
        tr.y = v;
    }
    if let Some(v) = resolve_binding_f32(bindings, params, "scale_x") {
        tr.scale_x = v;
    }
    if let Some(v) = resolve_binding_f32(bindings, params, "scale_y") {
        tr.scale_y = v;
    }
    if let Some(v) = resolve_binding_f32(bindings, params, "rotation_deg") {
        tr.rotation_deg = v;
    }
    if let Some(v) = resolve_binding_f32(bindings, params, "skew_x") {
        tr.skew_x = v;
    }
    if let Some(v) = resolve_binding_f32(bindings, params, "skew_y") {
        tr.skew_y = v;
    }
    if let Some(v) = resolve_binding_f32(bindings, params, "anchor_x") {
        tr.anchor_x = v;
    }
    if let Some(v) = resolve_binding_f32(bindings, params, "anchor_y") {
        tr.anchor_y = v;
    }
    if let Some(v) = resolve_binding_f32(bindings, params, "opacity") {
        tr.opacity = v.clamp(0.0, 1.0);
    }
    if let Some(v) = resolve_binding_f32(bindings, params, "trim_start") {
        tr.trim_start = v.clamp(0.0, 1.0);
    }
    if let Some(v) = resolve_binding_f32(bindings, params, "trim_end") {
        tr.trim_end = v.clamp(0.0, 1.0);
    }
    if let Some(v) = resolve_binding_f32(bindings, params, "clip_left") {
        tr.clip_left = v.clamp(0.0, 1.0);
    }
    if let Some(v) = resolve_binding_f32(bindings, params, "clip_right") {
        tr.clip_right = v.clamp(0.0, 1.0);
    }
    if let Some(v) = resolve_binding_f32(bindings, params, "clip_top") {
        tr.clip_top = v.clamp(0.0, 1.0);
    }
    if let Some(v) = resolve_binding_f32(bindings, params, "clip_bottom") {
        tr.clip_bottom = v.clamp(0.0, 1.0);
    }
    if let Some(v) = resolve_binding_f32(bindings, params, "blur") {
        tr.blur = v.max(0.0);
    }
    if let Some(v) = resolve_binding_f32(bindings, params, "letter_spacing") {
        tr.letter_spacing = v;
    }
    if let Some(v) = resolve_binding_f32(bindings, params, "font_size") {
        tr.font_size = Some(v);
    }
    if let Some(v) = resolve_binding_f32(bindings, params, "stroke_width") {
        tr.stroke_width = Some(v);
    }
    if let Some(v) = resolve_binding_f32(bindings, params, "corner_radius") {
        tr.corner_radius = Some(v);
    }
    if let Some(v) = resolve_binding_f32(bindings, params, "volume") {
        tr.volume = Some(v);
    }
    if let Some(v) = resolve_binding_f32(bindings, params, "pan") {
        tr.pan = Some(v);
    }
    if let Some(v) = resolve_binding_f32(bindings, params, "brightness") {
        tr.brightness = v;
    }
    if let Some(v) = resolve_binding_f32(bindings, params, "contrast") {
        tr.contrast = v;
    }
    if let Some(v) = resolve_binding_f32(bindings, params, "saturation") {
        tr.saturation = v;
    }
    if let Some(v) = resolve_binding_f32(bindings, params, "exposure") {
        tr.exposure = Some(v);
    }
    if let Some(v) = resolve_binding_f32(bindings, params, "vibrance") {
        tr.vibrance = Some(v);
    }
    if let Some(v) = resolve_binding_f32(bindings, params, "temperature") {
        tr.temperature = Some(v);
    }
    if let Some(v) = resolve_binding_f32(bindings, params, "tint") {
        tr.tint = Some(v);
    }
    if let Some(v) = resolve_binding_f32(bindings, params, "highlights") {
        tr.highlights = Some(v);
    }
    if let Some(v) = resolve_binding_f32(bindings, params, "shadows") {
        tr.shadows = Some(v);
    }
    if let Some(v) = resolve_binding_f32(bindings, params, "whites") {
        tr.whites = Some(v);
    }
    if let Some(v) = resolve_binding_f32(bindings, params, "blacks") {
        tr.blacks = Some(v);
    }
    if let Some(v) = resolve_binding_f32(bindings, params, "fade") {
        tr.fade = Some(v);
    }
    if let Some(v) = resolve_binding_f32(bindings, params, "clarity") {
        tr.clarity = Some(v);
    }
    if let Some(v) = resolve_binding_f32(bindings, params, "sharpen") {
        tr.sharpen = Some(v);
    }
    if let Some(param_name) = bindings.get("color") {
        if let Some(hex) = params.get(param_name).and_then(Value::as_str) {
            tr.color = Some(hex.to_string());
        }
    }
}

fn override_paint_color(paint: Paint, anim_color: Option<&str>) -> Paint {
    match (paint, anim_color) {
        (Paint::Solid(_), Some(hex)) => Paint::Solid(hex.to_string()),
        (other, _) => other,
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
    bindings: &HashMap<String, String>,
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
            width: resolve_binding_f32(bindings, params, "width").unwrap_or(*width),
            height: resolve_binding_f32(bindings, params, "height").unwrap_or(*height),
            corner_radius: tr
                .corner_radius
                .map(|r| [r.max(0.0); 4])
                .unwrap_or(*corner_radius),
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
            radius: resolve_binding_f32(bindings, params, "radius").unwrap_or(*radius),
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
            rx: resolve_binding_f32(bindings, params, "rx").unwrap_or(*rx),
            ry: resolve_binding_f32(bindings, params, "ry").unwrap_or(*ry),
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
            radius: resolve_binding_f32(bindings, params, "radius").unwrap_or(*radius),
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
                line_height: resolve_binding_f32(bindings, params, "line_height")
                    .unwrap_or(*line_height),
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
                line_height: resolve_binding_f32(bindings, params, "line_height")
                    .unwrap_or(*line_height),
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
            width: resolve_binding_f32(bindings, params, "width").unwrap_or(*width),
            height: resolve_binding_f32(bindings, params, "height").unwrap_or(*height),
            fit: *fit,
            focal_point: *focal_point,
            corner_radius: tr
                .corner_radius
                .map(|r| [r.max(0.0); 4])
                .unwrap_or(*corner_radius),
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
            loop_media,
            freeze_frame,
        } => {
            let src_dur = resolve_binding_f32(bindings, params, "source_duration")
                .map(|d| d as f64)
                .or_else(|| params.get("source_duration").and_then(Value::as_f64))
                .filter(|&d| d > 0.0);
            let media_time = if let Some(ff) = freeze_frame {
                (*ff).max(0.0)
            } else if *reversed {
                let rel = (eff_dur - local_t).max(0.0) * (*speed);
                let wrapped = if *loop_media {
                    src_dur.map_or(rel, |d| rel.rem_euclid(d))
                } else {
                    rel
                };
                (*in_point + wrapped).max(0.0)
            } else {
                let rel = local_t * (*speed);
                let wrapped = if *loop_media {
                    src_dur.map_or(rel, |d| rel.rem_euclid(d))
                } else {
                    rel
                };
                (*in_point + wrapped).max(0.0)
            };
            ResolvedNodeBody::Video {
                asset_id: *asset_id,
                src: src.resolve(params),
                width: resolve_binding_f32(bindings, params, "width").unwrap_or(*width),
                height: resolve_binding_f32(bindings, params, "height").unwrap_or(*height),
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
            let mut merged_uniforms = uniforms.clone();
            for (k, v) in &tr.scalars {
                merged_uniforms.insert(k.clone(), *v);
            }
            ResolvedNodeBody::Transition {
                kind: *kind,
                progress,
                direction_deg: *direction_deg,
                target_a: *target_a,
                target_b: *target_b,
                custom_wgsl: custom_wgsl.clone(),
                uniforms: merged_uniforms,
            }
        }
        RonaBody::ShaderEffect {
            name,
            wgsl_rel_path,
            wgsl_inline,
            uniforms,
            mix,
        } => {
            let mut merged_uniforms = uniforms.clone();
            for (k, v) in &tr.scalars {
                merged_uniforms.insert(k.clone(), ShaderUniform::Float(*v));
            }
            for (k, c) in &tr.colors {
                merged_uniforms.insert(k.clone(), ShaderUniform::Color(c.clone()));
            }
            let eff_mix = tr
                .scalars
                .get("mix")
                .copied()
                .or_else(|| resolve_binding_f32(bindings, params, "mix"))
                .unwrap_or(*mix)
                .clamp(0.0, 1.0);
            ResolvedNodeBody::ShaderEffect {
                name: name.clone(),
                wgsl_rel_path: wgsl_rel_path.clone(),
                wgsl_inline: wgsl_inline.clone(),
                uniforms: merged_uniforms,
                mix: eff_mix,
            }
        }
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
        RonaBody::Custom { kind, data } => {
            let mut resolved_data = data.clone();
            for (prop, param_name) in bindings {
                if let Some(val) = params.get(param_name) {
                    resolved_data.insert(prop.clone(), val.clone());
                }
            }
            for (k, v) in &tr.scalars {
                resolved_data.insert(k.clone(), serde_json::json!(v));
            }
            for (k, c) in &tr.colors {
                resolved_data.insert(k.clone(), Value::String(c.clone()));
            }
            ResolvedNodeBody::Custom {
                kind: kind.clone(),
                data: resolved_data,
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        apply_easing, eval_keyframes, lerp_hex_color, load_rona, resolve_loop_time, save_rona,
        Bindable, EasingKind, Keyframe, LoopMode, MotionPreset, MotionPresetKind, ParamDef,
        ParamKind, RonaAnimation, RonaPackage, RonaPlacement, RonaTarget,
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
        .with_anim(RonaAnimation::new().with_in_preset(MotionPreset {
            kind: MotionPresetKind::Typewriter,
            duration: 1.0,
            easing: EasingKind::Linear,
            ..Default::default()
        }));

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
        pkg.manifest.targets = vec![RonaTarget::Reel];
        pkg.assets
            .insert("bgm.mp3".into(), b"fake-mp3-data".to_vec());
        let tmp_path = std::env::temp_dir().join(format!("rona_test_{}.rona", Uuid::new_v4()));
        save_rona(&tmp_path, &pkg).expect("save_rona should succeed");
        let loaded = load_rona(&tmp_path).expect("load_rona should succeed");
        let _ = std::fs::remove_file(&tmp_path);

        assert_eq!(loaded.root.name, "Template Teks");
        assert_eq!(loaded.root.node_count(), 3);
        assert!(loaded.manifest.supports_target(RonaTarget::Reel));
        assert!(!loaded.manifest.supports_target(RonaTarget::Forma));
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
        )
        .with_anim(RonaAnimation {
            keyframes: vec![Keyframe::at(0.0).with_color(AnimProp::Color, "#ff0055")],
            ..Default::default()
        });
        let parent_layer = Rona::new(RonaKind::Layer, "Reveal", RonaBody::Empty)
            .with_anim(RonaAnimation {
                keyframes: vec![
                    Keyframe::at(0.0)
                        .with_f32(AnimProp::ClipLeft, 0.25)
                        .with_f32(AnimProp::ClipRight, 0.75)
                        .with_f32(AnimProp::StrokeWidth, 6.0),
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

    #[test]
    fn custom_body_bindings_shader_uniforms_stacked_presets_and_layout_work() {
        use crate::{AnimProp, LayoutSpec, ShaderUniform};

        let mut custom_data = HashMap::new();
        custom_data.insert("rows".into(), serde_json::json!(3));
        let custom_node = Rona::new(
            RonaKind::Custom("chart".into()),
            "Chart",
            RonaBody::Custom {
                kind: "bar_chart".into(),
                data: custom_data,
            },
        )
        .with_binding("title", "chart_title")
        .with_anim(
            RonaAnimation::new()
                .with_in_preset(
                    MotionPreset::new(MotionPresetKind::FadeIn)
                        .with_duration(0.5)
                        .with_easing(EasingKind::Linear),
                )
                .with_in_presets([MotionPreset::new(MotionPresetKind::SlideIn)
                    .with_duration(0.5)
                    .with_easing(EasingKind::Linear)])
                .with_keyframe(Keyframe::at(0.0).with_f32(AnimProp::Custom("progress".into()), 0.5)),
        );

        let rect_bound = Rona::new(
            RonaKind::Element,
            "BoundRect",
            RonaBody::Rect {
                width: 50.0,
                height: 20.0,
                corner_radius: [0.0; 4],
                fill: None,
                stroke: None,
            },
        )
        .with_binding("width", "box_w")
        .with_binding("height", "box_h");

        let box_b = Rona::new(
            RonaKind::Element,
            "BoxB",
            RonaBody::Rect {
                width: 80.0,
                height: 40.0,
                corner_radius: [0.0; 4],
                fill: None,
                stroke: None,
            },
        );

        let shader = Rona::new(
            RonaKind::Effect,
            "Glow",
            RonaBody::ShaderEffect {
                name: "glow".into(),
                wgsl_rel_path: None,
                wgsl_inline: None,
                uniforms: HashMap::new(),
                mix: 0.5,
            },
        )
        .with_anim(
            RonaAnimation::new().with_keyframe(
                Keyframe::at(0.0)
                    .with_f32(AnimProp::Custom("radius".into()), 12.0)
                    .with_f32(AnimProp::Custom("mix".into()), 0.8),
            ),
        );

        let row_container = Rona::new(RonaKind::Group, "Row", RonaBody::Empty)
            .with_layout(LayoutSpec {
                direction: LayoutDirection::Row,
                align: LayoutAlign::Center,
                gap: 10.0,
                padding: [5.0, 0.0, 0.0, 10.0],
            })
            .with_child(rect_bound)
            .with_child(box_b);

        let root = Rona::new(RonaKind::Project, "Root", RonaBody::Empty)
            .with_timing(RonaTiming {
                duration: Some(2.0),
                ..Default::default()
            })
            .with_child(custom_node)
            .with_child(row_container)
            .with_child(shader);

        let mut params = HashMap::new();
        params.insert("chart_title".into(), Value::String("Sales".into()));
        params.insert("box_w".into(), serde_json::json!(100.0));
        params.insert("box_h".into(), serde_json::json!(20.0));

        // Check Bindable<i32>, Bindable<[f32; 2]>, Bindable<Value>
        assert_eq!(Bindable::param("missing", 7).resolve_i32(&params), 7);
        params.insert("pos".into(), serde_json::json!([12.5, 24.0]));
        assert_eq!(
            Bindable::param("pos", [0.0, 0.0]).resolve_vec2(&params),
            [12.5, 24.0]
        );

        let plan = evaluate_rona(&root, 0.25, &params);

        // Stacked in_presets: FadeIn (0.5) * SlideIn (0.75) = 0.375, and SlideIn shifts x > 0
        let chart = plan.items.iter().find(|i| i.name == "Chart").unwrap();
        assert!((chart.opacity - 0.375).abs() < 1e-4);
        assert!(chart.world_x > 10.0);
        if let ResolvedNodeBody::Custom { kind, data } = &chart.body {
            assert_eq!(kind, "bar_chart");
            assert_eq!(data.get("title").and_then(|v| v.as_str()), Some("Sales"));
            assert!((data.get("progress").and_then(|v| v.as_f64()).unwrap() - 0.5).abs() < 1e-4);
        } else {
            panic!("expected Custom");
        }

        // BoundRect resolved width=100, height=20, placed at padding_left=10
        let br = plan.items.iter().find(|i| i.name == "BoundRect").unwrap();
        assert!((br.world_x - 10.0).abs() < 1e-4);
        if let ResolvedNodeBody::Rect { width, height, .. } = &br.body {
            assert_eq!(*width, 100.0);
            assert_eq!(*height, 20.0);
        } else {
            panic!("expected Rect");
        }

        // BoxB placed after BoundRect's base width (50.0) + gap (10.0) + padding_left (10.0) = 70.0
        let bb = plan.items.iter().find(|i| i.name == "BoxB").unwrap();
        assert!((bb.world_x - 70.0).abs() < 1e-4);

        // ShaderEffect picks up animated uniforms & mix
        let sh = plan.items.iter().find(|i| i.name == "Glow").unwrap();
        if let ResolvedNodeBody::ShaderEffect { uniforms, mix, .. } = &sh.body {
            assert_eq!(uniforms.get("radius"), Some(&ShaderUniform::Float(12.0)));
            assert!((*mix - 0.8).abs() < 1e-4);
        } else {
            panic!("expected ShaderEffect");
        }
    }

    #[test]
    #[allow(deprecated)]
    fn canvas_background_and_mask_evaluation_work() {
        use crate::{CanvasSpec, MaskKind, MaskSpec};

        let mask_circle = Rona::new(
            RonaKind::Element,
            "MaskShape",
            RonaBody::Circle {
                radius: 80.0,
                fill: Some(Bindable::Static(Paint::Solid("#ffffffff".into()))),
                stroke: None,
            },
        );
        let mask_id = mask_circle.id;

        let mut target_style = RonaStyle::default();
        target_style.masks.push(MaskSpec {
            mask_node_id: Some(mask_id),
            kind: MaskKind::Alpha,
            mode: MaskCombineMode::Add,
            feather: 8.0,
        });
        let mask_rect2 = Rona::new(
            RonaKind::Element,
            "MaskShape2",
            RonaBody::Rect {
                width: 60.0,
                height: 60.0,
                corner_radius: [0.0; 4],
                fill: Some(Bindable::Static(Paint::Solid("#ffffffff".into()))),
                stroke: None,
            },
        );
        let mask_id2 = mask_rect2.id;
        target_style.masks.push(MaskSpec {
            mask_node_id: Some(mask_id2),
            kind: MaskKind::Alpha,
            mode: MaskCombineMode::Subtract,
            feather: 2.0,
        });
        let target_rect = Rona::new(
            RonaKind::Element,
            "MaskedContent",
            RonaBody::Rect {
                width: 200.0,
                height: 200.0,
                corner_radius: [0.0; 4],
                fill: Some(Bindable::Static(Paint::Solid("#ff0055ff".into()))),
                stroke: None,
            },
        )
        .with_style(target_style);

        let root = Rona::new(RonaKind::Project, "MaskProject", RonaBody::Empty)
            .with_canvas(CanvasSpec {
                width: 1080,
                height: 1920,
                fps: 30,
                background: Some(CanvasBackground::BlurredSource {
                    blur: 32.0,
                    opacity: 0.85,
                    tint: Some("#00000044".into()),
                }),
            })
            .with_child(mask_circle)
            .with_child(mask_rect2)
            .with_child(target_rect);

        let plan = evaluate_rona(&root, 0.0, &HashMap::new());
        assert_eq!(
            plan.background,
            Some(ResolvedCanvasBackground::BlurredSource {
                blur: 32.0,
                opacity: 0.85,
                tint: Some("#00000044".into()),
            })
        );
        // Standalone mask node is hidden from top-level items and attached to MaskedContent.mask
        assert!(!plan.items.iter().any(|i| i.name == "MaskShape"));
        assert!(!plan.items.iter().any(|i| i.name == "MaskShape2"));
        let masked = plan
            .items
            .iter()
            .find(|i| i.name == "MaskedContent")
            .expect("MaskedContent should be present");
        assert_eq!(masked.masks.len(), 2);
        assert_eq!(masked.masks[0].kind, MaskKind::Alpha);
        assert!((masked.masks[0].feather - 8.0).abs() < 1e-4);
        assert_eq!(masked.masks[0].item.name, "MaskShape");
        assert_eq!(masked.masks[1].mode, MaskCombineMode::Subtract);
        assert_eq!(masked.masks[1].item.name, "MaskShape2");
    }

    #[test]
    fn color_adjust_static_and_keyframed_work() {
        use crate::{AnimProp, ColorAdjust};

        let mut style = RonaStyle::default();
        style.adjust = Some(ColorAdjust {
            exposure: 0.5,
            temperature: 0.25,
            fade: 0.1,
            ..Default::default()
        });

        let node = Rona::new(RonaKind::Clip, "GradedVideo", RonaBody::Empty)
            .with_timing(RonaTiming {
                start: 0.0,
                duration: Some(2.0),
                ..Default::default()
            })
            .with_style(style)
            .with_anim(
                RonaAnimation::new().with_keyframes([
                    Keyframe::at(0.0).with_f32(AnimProp::Vibrance, 0.0),
                    Keyframe::at(2.0).with_f32(AnimProp::Vibrance, 0.8),
                ]),
            );

        let plan = evaluate_rona(&node, 1.0, &HashMap::new());
        let item = &plan.items[0];
        let adj = item
            .filters
            .iter()
            .find_map(|f| match f {
                FilterEffect::Adjust(a) => Some(a),
                _ => None,
            })
            .expect("FilterEffect::Adjust should be emitted");
        assert!((adj.exposure - 0.5).abs() < 1e-4);
        assert!((adj.temperature - 0.25).abs() < 1e-4);
        assert!((adj.fade - 0.1).abs() < 1e-4);
        assert!((adj.vibrance - 0.4).abs() < 1e-4);
    }

    #[test]
    fn matrix_2d_transform_and_component_ref_resolver_work() {
        let mut parent = Rona::new(RonaKind::Group, "RotScaledGroup", RonaBody::Empty);
        parent.placement.rotation_deg = 90.0;
        parent.placement.scale_x = 2.0;
        parent.placement.scale_y = 1.0;

        let mut child = Rona::new(
            RonaKind::Layer,
            "ChildRect",
            RonaBody::Rect {
                width: 40.0,
                height: 20.0,
                fill: None,
                stroke: None,
                corner_radius: [0.0; 4],
            },
        );
        child.placement.x = 10.0;
        child.placement.y = 0.0;
        parent.children.push(child);

        let plan = evaluate_rona(&parent, 0.0, &HashMap::new());
        let child_item = plan
            .items
            .iter()
            .find(|it| it.name == "ChildRect")
            .expect("child should exist");
        // Rotasi 90° lalu scale_x=2 pada offset lokal (10, 0) -> (0, 20)
        assert!(child_item.world_x.abs() < 1e-3, "world_x={}", child_item.world_x);
        assert!((child_item.world_y - 20.0).abs() < 1e-3, "world_y={}", child_item.world_y);

        // Uji evaluate_rona_with_packages untuk ComponentRef
        let mut pkg_root = Rona::new(RonaKind::Project, "Badge", RonaBody::Empty);
        pkg_root.children.push(Rona::new(
            RonaKind::Layer,
            "InnerText",
            RonaBody::Rect {
                width: 100.0,
                height: 50.0,
                fill: None,
                stroke: None,
                corner_radius: [0.0; 4],
            },
        ));
        let pkg = crate::RonaPackage::new(pkg_root);
        let pkg_id = pkg.manifest.id;
        let host = Rona::new(
            RonaKind::Layer,
            "HostRef",
            RonaBody::ComponentRef {
                target_id: pkg_id,
                package_rel_path: None,
                param_overrides: HashMap::new(),
            },
        );
        let resolved_plan =
            evaluate_rona_with_packages(&host, 0.0, None, &HashMap::new(), 1080.0, 1920.0, &[pkg]);
        assert!(resolved_plan.items.iter().any(|it| it.name == "InnerText"));
        assert!(!resolved_plan
            .items
            .iter()
            .any(|it| matches!(it.body, ResolvedNodeBody::ComponentRef { .. })));
    }
}
