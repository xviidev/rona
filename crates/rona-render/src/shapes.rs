use crate::cache::{draw_rgba_arc_into_scene, load_rona_cached, LruCache};
use crate::text_scene::{draw_gpu_glyph_runs, layout_text_doc_lines, parse_svg_path_cached};
use crate::{gpu, text, GpuGlyphRun};
use rona_core::{
    parse_hex_rgba, DropShadow, FilterEffect, LineCap, LineJoin, Paint, RenderItem,
    ResolvedNodeBody, RonaPackage, StrokeSpec,
};
use std::sync::{Arc, Mutex, OnceLock};
use vello::kurbo::{Affine, BezPath, Cap, Join, Rect, RoundedRect, Shape, Stroke};
use vello::peniko::{self, Color, Extend, Fill, Gradient, Mix};

#[allow(dead_code)]
pub(crate) fn can_inline_media_filters(item: &RenderItem) -> bool {
    matches!(
        item.body,
        ResolvedNodeBody::Video { .. } | ResolvedNodeBody::Image { .. }
    ) && item.style.drop_shadows.is_empty()
        && item.style.inner_shadows.is_empty()
        && item.style.strokes.is_empty()
        && item.filters.iter().all(|f| {
            !matches!(
                f,
                FilterEffect::Blur { .. }
                    | FilterEffect::MotionBlur { .. }
                    | FilterEffect::Glow { .. }
            )
        })
}

pub(crate) fn item_local_bounds_size(
    item: &RenderItem,
    doc_w: u32,
    elements: &[RonaPackage],
    text_renderer: &mut Option<&mut text::TextRenderer>,
) -> (f64, f64) {
    match &item.body {
        ResolvedNodeBody::Rect { width, height, .. }
        | ResolvedNodeBody::Image { width, height, .. }
        | ResolvedNodeBody::Video { width, height, .. } => (*width as f64, *height as f64),
        ResolvedNodeBody::Circle { radius, .. } => (*radius as f64 * 2.0, *radius as f64 * 2.0),
        ResolvedNodeBody::Ellipse { rx, ry, .. } => (*rx as f64 * 2.0, *ry as f64 * 2.0),
        ResolvedNodeBody::Polygon { radius, .. } => (*radius as f64 * 2.0, *radius as f64 * 2.0),
        ResolvedNodeBody::Line { x1, y1, x2, y2, .. } => {
            ((x2 - x1).abs() as f64, (y2 - y1).abs() as f64)
        }
        ResolvedNodeBody::Path { d, .. } => parse_svg_path_cached(d)
            .map(|p| {
                let bb = p.bounding_box();
                (bb.width(), bb.height())
            })
            .unwrap_or((0.0, 0.0)),
        ResolvedNodeBody::Text(doc) => {
            let layout = layout_text_doc_lines(doc, text_renderer);
            (layout.block_w, layout.block_h)
        }
        ResolvedNodeBody::ComponentRef {
            target_id,
            package_rel_path,
            ..
        } => {
            let loaded_arc: Option<Arc<RonaPackage>> = if elements.iter().any(|e| e.manifest.id == *target_id) {
                None
            } else if let Some(rel) = package_rel_path {
                load_rona_cached(std::path::Path::new(rel))
            } else {
                None
            };
            let loaded_pkg: Option<&RonaPackage> = elements
                .iter()
                .find(|e| e.manifest.id == *target_id)
                .or(loaded_arc.as_deref());
            if let Some(el) = loaded_pkg {
                let cw = el.manifest.canvas.width.max(1) as f64;
                let ch = el.manifest.canvas.height.max(1) as f64;
                let ratio_scale = el
                    .root
                    .placement
                    .resolve_scale_in(cw as f32, doc_w.max(1) as f32)
                    as f64;
                (cw * ratio_scale, ch * ratio_scale)
            } else {
                (0.0, 0.0)
            }
        }
        _ => (0.0, 0.0),
    }
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn build_item_affine(
    item: &RenderItem,
    cx: f64,
    cy: f64,
    sx_scale: f64,
    sy_scale: f64,
    doc_w: u32,
    elements: &[RonaPackage],
    text_renderer: &mut Option<&mut text::TextRenderer>,
) -> Affine {
    let lx = cx + (item.world_x as f64) * sx_scale;
    let ly = cy + (item.world_y as f64) * sy_scale;
    let rot = (item.rotation_deg as f64).to_radians();
    // Apply output scaling outside rotation so rotated items never skew when sx_scale != sy_scale.
    let mut tr = Affine::translate((lx, ly))
        * Affine::scale_non_uniform(sx_scale, sy_scale)
        * Affine::rotate(rot);
    if item.skew_x.abs() > 0.01 || item.skew_y.abs() > 0.01 {
        let kx = (item.skew_x as f64).to_radians().tan();
        let ky = (item.skew_y as f64).to_radians().tan();
        tr = tr * Affine::new([1.0, ky, kx, 1.0, 0.0, 0.0]);
    }
    tr = tr * Affine::scale_non_uniform(item.scale_x as f64, item.scale_y as f64);
    if (item.anchor_x - 0.5).abs() > 0.01 || (item.anchor_y - 0.5).abs() > 0.01 {
        let (bw, bh) = item_local_bounds_size(item, doc_w, elements, text_renderer);
        tr = tr * Affine::translate((
            -(item.anchor_x as f64 - 0.5) * bw,
            -(item.anchor_y as f64 - 0.5) * bh,
        ));
    }
    tr
}

pub(crate) fn effective_crop_bounds(item: &RenderItem) -> (f64, f64, f64, f64) {
    let mut cl = item.transform.clip_left.clamp(0.0, 1.0) as f64;
    let mut cr = item.transform.clip_right.clamp(cl as f32, 1.0) as f64;
    let mut ct = item.transform.clip_top.clamp(0.0, 1.0) as f64;
    let mut cb = item.transform.clip_bottom.clamp(ct as f32, 1.0) as f64;
    if let Some(crop) = item.style.crop {
        cl = cl.max(crop.left.clamp(0.0, 1.0) as f64);
        cr = cr.min((1.0 - crop.right.clamp(0.0, 1.0)) as f64).max(cl);
        ct = ct.max(crop.top.clamp(0.0, 1.0) as f64);
        cb = cb.min((1.0 - crop.bottom.clamp(0.0, 1.0)) as f64).max(ct);
    }
    (cl, cr, ct, cb)
}

pub(crate) fn cropped_local_rect(bw: f64, bh: f64, item: &RenderItem) -> Rect {
    let (cl, cr, ct, cb) = effective_crop_bounds(item);
    Rect::new(
        -bw * 0.5 + bw * cl,
        -bh * 0.5 + bh * ct,
        -bw * 0.5 + bw * cr,
        -bh * 0.5 + bh * cb,
    )
}

pub(crate) fn build_rounded_rect_path(w: f64, h: f64, r: [f32; 4]) -> BezPath {
    build_rounded_rect_path_from_rect(Rect::new(-w * 0.5, -h * 0.5, w * 0.5, h * 0.5), r)
}

pub(crate) fn build_rounded_rect_path_from_rect(rect: Rect, r: [f32; 4]) -> BezPath {
    let max_r = (rect.width().min(rect.height()) * 0.5).max(0.0);
    let tl = (r[0] as f64).clamp(0.0, max_r);
    let tr = (r[1] as f64).clamp(0.0, max_r);
    let br = (r[2] as f64).clamp(0.0, max_r);
    let bl = (r[3] as f64).clamp(0.0, max_r);
    if (tl - tr).abs() < 0.05 && (tl - br).abs() < 0.05 && (tl - bl).abs() < 0.05 {
        return RoundedRect::from_rect(rect, tl).to_path(0.1);
    }
    let x0 = rect.x0;
    let y0 = rect.y0;
    let x1 = rect.x1;
    let y1 = rect.y1;
    let mut p = BezPath::new();
    p.move_to((x0 + tl, y0));
    p.line_to((x1 - tr, y0));
    if tr > 0.01 {
        p.quad_to((x1, y0), (x1, y0 + tr));
    }
    p.line_to((x1, y1 - br));
    if br > 0.01 {
        p.quad_to((x1, y1), (x1 - br, y1));
    }
    p.line_to((x0 + bl, y1));
    if bl > 0.01 {
        p.quad_to((x0, y1), (x0, y1 - bl));
    }
    p.line_to((x0, y0 + tl));
    if tl > 0.01 {
        p.quad_to((x0, y0), (x0 + tl, y0));
    }
    p.close_path();
    p
}

pub(crate) fn build_polygon_path(pts: &[[f64; 2]], corner_rounding: f64) -> BezPath {
    let n = pts.len();
    let mut p = BezPath::new();
    if n < 3 {
        return p;
    }
    if corner_rounding <= 0.01 {
        p.move_to((pts[0][0], pts[0][1]));
        for pt in &pts[1..] {
            p.line_to((pt[0], pt[1]));
        }
        p.close_path();
        return p;
    }
    let r = corner_rounding.clamp(0.0, 0.45);
    for i in 0..n {
        let prev = pts[(i + n - 1) % n];
        let curr = pts[i];
        let next = pts[(i + 1) % n];
        let p_in = [curr[0] + (prev[0] - curr[0]) * r, curr[1] + (prev[1] - curr[1]) * r];
        let p_out = [curr[0] + (next[0] - curr[0]) * r, curr[1] + (next[1] - curr[1]) * r];
        if i == 0 {
            p.move_to((p_in[0], p_in[1]));
        } else {
            p.line_to((p_in[0], p_in[1]));
        }
        p.quad_to((curr[0], curr[1]), (p_out[0], p_out[1]));
    }
    p.close_path();
    p
}

pub(crate) fn draw_drop_shadows_for_shape(
    scene: &mut vello::Scene,
    shape: &impl Shape,
    tr: Affine,
    shadows: &[DropShadow],
    corner_radius: f64,
    sx_scale: f32,
) {
    let _ = sx_scale;
    for sh in shadows {
        if let Some([r, g, b, a]) = parse_hex_rgba(&sh.color) {
            let sh_tr = tr * Affine::translate((sh.offset_x as f64, sh.offset_y as f64));
            let color = Color::from_rgba8(r, g, b, ((a as f32) * 0.8).round() as u8);
            let spread = sh.spread as f64;
            if sh.blur > 0.5 {
                let bb = shape.bounding_box().inflate(spread, spread);
                if bb.width() > 0.0 && bb.height() > 0.0 {
                    let max_r = (bb.width().min(bb.height()) * 0.5).max(0.0);
                    let eff_r = (corner_radius + spread).clamp(0.0, max_r);
                    scene.draw_blurred_rounded_rect(sh_tr, bb, color, eff_r, sh.blur as f64);
                }
            } else {
                scene.fill(Fill::NonZero, sh_tr, color, None, shape);
                if spread > 0.01 {
                    let spread_stroke = Stroke::new(spread * 2.0);
                    scene.stroke(&spread_stroke, sh_tr, color, None, shape);
                }
            }
        }
    }
}

pub(crate) fn draw_inner_shadows_for_shape(
    scene: &mut vello::Scene,
    shape: &impl Shape,
    tr: Affine,
    shadows: &[rona_core::InnerShadow],
    bw: f64,
    bh: f64,
) {
    if shadows.is_empty() {
        return;
    }
    let outer_pad = bw.max(bh).max(64.0) * 2.0;
    let outer_rect = Rect::new(-outer_pad, -outer_pad, outer_pad, outer_pad);
    let mut ring = BezPath::new();
    ring.move_to((outer_rect.x0, outer_rect.y0));
    ring.line_to((outer_rect.x1, outer_rect.y0));
    ring.line_to((outer_rect.x1, outer_rect.y1));
    ring.line_to((outer_rect.x0, outer_rect.y1));
    ring.close_path();
    for el in shape.path_elements(0.1) {
        ring.push(el);
    }
    scene.push_layer(Fill::NonZero, Mix::Normal, 1.0, tr, shape);
    for sh in shadows {
        if let Some([r, g, b, a]) = parse_hex_rgba(&sh.color) {
            let sh_tr = tr * Affine::translate((sh.offset_x as f64, sh.offset_y as f64));
            let blur = sh.blur.max(0.0);
            let choke = sh.choke.clamp(0.0, 1.0);
            if blur <= 0.5 {
                let color = Color::from_rgba8(r, g, b, ((a as f32) * 0.85).round() as u8);
                scene.fill(Fill::EvenOdd, sh_tr, color, None, &ring);
            } else {
                // Soft inner shadow: base ring (dipertebal sesuai choke) + beberapa lapisan stroke halus
                // di dalam clip shape untuk menghasilkan falloff blur tanpa mid-frame readback.
                let steps: usize = (blur.ceil() as usize).clamp(3, 10);
                let base_alpha = (a as f32 / 255.0) * 0.85;
                if choke > 0.01 {
                    let choke_w = (blur * choke * 2.0).max(1.0) as f64;
                    let choke_col = Color::from_rgba8(r, g, b, (base_alpha * 255.0).round() as u8);
                    scene.fill(Fill::EvenOdd, sh_tr, choke_col, None, &ring);
                    scene.stroke(
                        &Stroke::new(choke_w),
                        sh_tr,
                        choke_col,
                        None,
                        shape,
                    );
                } else {
                    let core_col = Color::from_rgba8(r, g, b, (base_alpha * 0.45 * 255.0).round() as u8);
                    scene.fill(Fill::EvenOdd, sh_tr, core_col, None, &ring);
                }
                let per_step_a = (base_alpha / steps as f32).clamp(0.01, 0.5);
                for s in 1..=steps {
                    let frac = s as f32 / steps as f32;
                    let w = (blur * (choke + (1.0 - choke) * frac) * 2.0).max(1.0) as f64;
                    let falloff = (1.0 - frac * 0.65).max(0.15);
                    let ca = (per_step_a * falloff * 255.0).round().clamp(1.0, 255.0) as u8;
                    scene.stroke(
                        &Stroke::new(w),
                        sh_tr,
                        Color::from_rgba8(r, g, b, ca),
                        None,
                        shape,
                    );
                }
            }
        }
    }
    scene.pop_layer();
}

pub(crate) fn paint_to_peniko_gradient(paint: &Paint, bounds: Rect, alpha_mul: f32) -> Option<Gradient> {
    let x0 = bounds.x0;
    let y0 = bounds.y0;
    let bw = bounds.width().max(1.0);
    let bh = bounds.height().max(1.0);
    let push_stops = |grad: &mut Gradient, stops: &[rona_core::GradientStop]| {
        for s in stops {
            if let Some([r, g, b, a]) = parse_hex_rgba(&s.color) {
                let fa = ((a as f32) * alpha_mul).round().clamp(0.0, 255.0) as u8;
                grad.stops.push(peniko::ColorStop {
                    offset: s.offset.clamp(0.0, 1.0),
                    color: Color::from_rgba8(r, g, b, fa).into(),
                });
            }
        }
    };
    match paint {
        Paint::LinearGradient { start, end, stops } => {
            let sx = x0 + (start[0] as f64) * bw;
            let sy = y0 + (start[1] as f64) * bh;
            let ex = x0 + (end[0] as f64) * bw;
            let ey = y0 + (end[1] as f64) * bh;
            let mut grad = Gradient::new_linear((sx, sy), (ex, ey)).with_extend(Extend::Pad);
            push_stops(&mut grad, stops);
            Some(grad)
        }
        Paint::RadialGradient {
            center,
            radius,
            focal,
            stops,
        } => {
            let cx = x0 + (center[0] as f64) * bw;
            let cy = y0 + (center[1] as f64) * bh;
            let r = (bw.max(bh) * 0.5 * (*radius as f64)).max(1.0) as f32;
            let mut grad = if let Some(f) = focal {
                let fx = x0 + (f[0] as f64) * bw;
                let fy = y0 + (f[1] as f64) * bh;
                Gradient::new_two_point_radial((fx, fy), 0.0, (cx, cy), r).with_extend(Extend::Pad)
            } else {
                Gradient::new_radial((cx, cy), r).with_extend(Extend::Pad)
            };
            push_stops(&mut grad, stops);
            Some(grad)
        }
        Paint::ConicGradient {
            center,
            start_angle_deg,
            stops,
        } => {
            let cx = x0 + (center[0] as f64) * bw;
            let cy = y0 + (center[1] as f64) * bh;
            let a0 = start_angle_deg.to_radians();
            let a1 = a0 + std::f32::consts::TAU;
            let mut grad = Gradient::new_sweep((cx, cy), a0, a1).with_extend(Extend::Pad);
            push_stops(&mut grad, stops);
            Some(grad)
        }
        Paint::Solid(_) => None,
    }
}

pub(crate) fn draw_paint_fill(
    scene: &mut vello::Scene,
    paint: &Paint,
    fill_rule: Fill,
    tr: Affine,
    shape: &impl Shape,
    bounds: Rect,
    alpha_mul: f32,
) {
    match paint {
        Paint::Solid(hex) => {
            if let Some([r, g, b, a]) = parse_hex_rgba(hex) {
                let fa = ((a as f32) * alpha_mul).round().clamp(0.0, 255.0) as u8;
                scene.fill(fill_rule, tr, Color::from_rgba8(r, g, b, fa), None, shape);
            }
        }
        _ => {
            if let Some(grad) = paint_to_peniko_gradient(paint, bounds, alpha_mul) {
                scene.fill(fill_rule, tr, &grad, None, shape);
            }
        }
    }
}

pub(crate) fn map_stroke_spec_with_width(st: &StrokeSpec, width_override: f32) -> Stroke {
    let mut stroke = Stroke::new(width_override.max(0.0) as f64);
    stroke.start_cap = match st.line_cap {
        LineCap::Butt => Cap::Butt,
        LineCap::Round => Cap::Round,
        LineCap::Square => Cap::Square,
    };
    stroke.end_cap = stroke.start_cap;
    stroke.join = match st.line_join {
        LineJoin::Miter => Join::Miter,
        LineJoin::Round => Join::Round,
        LineJoin::Bevel => Join::Bevel,
    };
    stroke.miter_limit = st.miter_limit.max(1.0) as f64;
    if !st.dash_array.is_empty() {
        stroke.dash_pattern = st.dash_array.iter().map(|v| *v as f64).collect::<Vec<_>>().into();
        stroke.dash_offset = st.dash_offset as f64;
    }
    stroke
}

pub(crate) fn map_stroke_spec(st: &StrokeSpec) -> Stroke {
    map_stroke_spec_with_width(st, st.width)
}

pub(crate) fn draw_stroke_with_width(
    scene: &mut vello::Scene,
    st: &StrokeSpec,
    width_override: f32,
    tr: Affine,
    shape: &impl Shape,
    bounds: Rect,
    alpha_mul: f32,
) {
    if width_override <= 0.001 {
        return;
    }
    let vstroke = map_stroke_spec_with_width(st, width_override);
    draw_paint_stroke(scene, &st.paint, &vstroke, tr, shape, bounds, alpha_mul);
}

pub(crate) fn draw_stroke(
    scene: &mut vello::Scene,
    st: &StrokeSpec,
    tr: Affine,
    shape: &impl Shape,
    bounds: Rect,
    alpha_mul: f32,
) {
    if st.width <= 0.001 {
        return;
    }
    let vstroke = map_stroke_spec(st);
    draw_paint_stroke(scene, &st.paint, &vstroke, tr, shape, bounds, alpha_mul);
}

pub(crate) fn draw_paint_stroke(
    scene: &mut vello::Scene,
    paint: &Paint,
    vstroke: &Stroke,
    tr: Affine,
    shape: &impl Shape,
    bounds: Rect,
    alpha_mul: f32,
) {
    match paint {
        Paint::Solid(hex) => {
            if let Some([r, g, b, a]) = parse_hex_rgba(hex) {
                let fa = ((a as f32) * alpha_mul).round().clamp(0.0, 255.0) as u8;
                scene.stroke(vstroke, tr, Color::from_rgba8(r, g, b, fa), None, shape);
            }
        }
        _ => {
            if let Some(grad) = paint_to_peniko_gradient(paint, bounds, alpha_mul) {
                scene.stroke(vstroke, tr, &grad, None, shape);
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn draw_blurred_glyph_shadow(
    scene: &mut vello::Scene,
    runs: &[GpuGlyphRun],
    local_bounds: Rect,
    text_tr: Affine,
    sh: &DropShadow,
    sh_color: Color,
    runner: Option<&gpu::WgpuShaderRunner>,
    sx_scale: f32,
    sy_scale: f32,
) {
    let sh_tr = text_tr * Affine::translate((sh.offset_x as f64, sh.offset_y as f64));
    if sh.blur > 0.5 {
        if let Some(r) = runner {
            let scale = ((sx_scale + sy_scale) * 0.5).clamp(0.5, 4.0) as f64;
            let pad = (sh.blur as f64 * 2.5).ceil().max(4.0);
            let bx0 = local_bounds.x0 - pad;
            let by0 = local_bounds.y0 - pad;
            let bw = (local_bounds.width() + pad * 2.0).max(1.0);
            let bh = (local_bounds.height() + pad * 2.0).max(1.0);
            let px_w = (bw * scale).ceil().clamp(1.0, 4096.0) as u32;
            let px_h = (bh * scale).ceil().clamp(1.0, 4096.0) as u32;
            let eff_sx = px_w as f64 / bw;
            let eff_sy = px_h as f64 / bh;
            use std::hash::{Hash, Hasher};
            static SHADOW_CACHE: OnceLock<Mutex<LruCache<Arc<Vec<u8>>>>> = OnceLock::new();
            let blur_r = (sh.blur * ((eff_sx + eff_sy) * 0.5) as f32).max(0.5);
            let place_tr = sh_tr
                * Affine::translate((bx0, by0))
                * Affine::scale_non_uniform(1.0 / eff_sx, 1.0 / eff_sy);

            let mut h = std::collections::hash_map::DefaultHasher::new();
            px_w.hash(&mut h);
            px_h.hash(&mut h);
            blur_r.to_bits().hash(&mut h);
            bx0.to_bits().hash(&mut h);
            by0.to_bits().hash(&mut h);
            for c in sh_color.components {
                c.to_bits().hash(&mut h);
            }
            for run in runs {
                (Arc::as_ptr(&run.font_bytes) as usize).hash(&mut h);
                run.face_index.hash(&mut h);
                run.font_size.to_bits().hash(&mut h);
                run.glyphs.len().hash(&mut h);
                for g in &run.glyphs {
                    g.id.hash(&mut h);
                    g.x.to_bits().hash(&mut h);
                    g.y.to_bits().hash(&mut h);
                }
            }
            let key = h.finish();
            let cache = SHADOW_CACHE.get_or_init(|| Mutex::new(LruCache::new(128, 64 * 1024 * 1024)));
            if let Ok(mut guard) = cache.lock() {
                if let Some(hit) = guard.get(key) {
                    draw_rgba_arc_into_scene(scene, hit, px_w, px_h, place_tr, 1.0);
                    return;
                }
            }

            let mut sh_scene = vello::Scene::new();
            let off_tr = Affine::scale_non_uniform(eff_sx, eff_sy) * Affine::translate((-bx0, -by0));
            draw_gpu_glyph_runs(&mut sh_scene, runs, off_tr, sh_color);
            if let Ok(blurred) = r.render_vello_scene_with_filters_rgba(
                &sh_scene,
                px_w,
                px_h,
                Color::TRANSPARENT,
                &[FilterEffect::Blur { radius: blur_r }],
            ) {
                let bytes = blurred.len();
                let arc = Arc::new(blurred);
                if let Ok(mut guard) = cache.lock() {
                    guard.insert(key, bytes, Arc::clone(&arc));
                }
                draw_rgba_arc_into_scene(scene, arc, px_w, px_h, place_tr, 1.0);
                return;
            }
        }
    }
    draw_gpu_glyph_runs(scene, runs, sh_tr, sh_color);
}
