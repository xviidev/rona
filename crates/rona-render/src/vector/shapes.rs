use super::cache::VectorCache;
use crate::text::fonts::FontRegistry;
use crate::text::layout::cached_text_doc_bounds;
use rona_core::{
    LineCap, LineJoin, Paint, RenderItem, ResolvedContent, ResolvedShapeGeometry, ResolvedStroke,
    Package,
};
use vello::kurbo::{Affine, BezPath, Cap, Join, Rect, RoundedRect, Shape, Stroke};
use vello::peniko::{self, Color, Extend, Fill, Gradient};

pub(crate) fn item_local_bounds_size(
    item: &RenderItem,
    _doc_w: u32,
    _elements: &[Package],
    fonts: &mut FontRegistry,
    cache: &mut VectorCache,
) -> (f64, f64) {
    let lbw = item.local_bounds.width() as f64;
    let lbh = item.local_bounds.height() as f64;
    match &item.content {
        ResolvedContent::Shape(ResolvedShapeGeometry::Rect)
        | ResolvedContent::Shape(ResolvedShapeGeometry::Ellipse)
        | ResolvedContent::Shape(ResolvedShapeGeometry::Polygon { .. })
        | ResolvedContent::Image { .. }
        | ResolvedContent::Video { .. } => (lbw, lbh),
        ResolvedContent::Shape(ResolvedShapeGeometry::Line { from, to }) => {
            ((to.x - from.x).abs() as f64, (to.y - from.y).abs() as f64)
        }
        ResolvedContent::Shape(ResolvedShapeGeometry::Path { d, .. }) => cache
            .parse_svg_path(d)
            .map(|p| {
                let bb = p.bounding_box();
                (bb.width(), bb.height())
            })
            .unwrap_or((lbw, lbh)),
        ResolvedContent::Text(doc) => cached_text_doc_bounds(doc, fonts),
        _ => (lbw, lbh),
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
    elements: &[Package],
    fonts: &mut FontRegistry,
    cache: &mut VectorCache,
) -> Affine {
    let lx = cx + (item.world_pos.x as f64) * sx_scale;
    let ly = cy + (item.world_pos.y as f64) * sy_scale;
    let rot = (item.rotation as f64).to_radians();
    let mut tr = Affine::translate((lx, ly))
        * Affine::scale_non_uniform(sx_scale, sy_scale)
        * Affine::rotate(rot);
    if item.skew.x.abs() > 0.01 || item.skew.y.abs() > 0.01 {
        let kx = (item.skew.x as f64).to_radians().tan();
        let ky = (item.skew.y as f64).to_radians().tan();
        tr = tr * Affine::new([1.0, ky, kx, 1.0, 0.0, 0.0]);
    }
    tr = tr * Affine::scale_non_uniform(item.scale.x as f64, item.scale.y as f64);
    if (item.anchor.x - 0.5).abs() > 0.01 || (item.anchor.y - 0.5).abs() > 0.01 {
        let (bw, bh) = item_local_bounds_size(item, doc_w, elements, fonts, cache);
        tr = tr * Affine::translate((
            -(item.anchor.x as f64 - 0.5) * bw,
            -(item.anchor.y as f64 - 0.5) * bh,
        ));
    }
    tr
}

pub(crate) fn effective_crop_bounds(item: &RenderItem) -> (f64, f64, f64, f64) {
    let mut cl = item.anim.get_f32("style.crop.left").unwrap_or(0.0).clamp(0.0, 1.0) as f64;
    let mut cr = (1.0 - item.anim.get_f32("style.crop.right").unwrap_or(0.0).clamp(0.0, 1.0)).clamp(cl as f32, 1.0) as f64;
    let mut ct = item.anim.get_f32("style.crop.top").unwrap_or(0.0).clamp(0.0, 1.0) as f64;
    let mut cb = (1.0 - item.anim.get_f32("style.crop.bottom").unwrap_or(0.0).clamp(0.0, 1.0)).clamp(ct as f32, 1.0) as f64;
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
        let p_in = [
            curr[0] + (prev[0] - curr[0]) * r,
            curr[1] + (prev[1] - curr[1]) * r,
        ];
        let p_out = [
            curr[0] + (next[0] - curr[0]) * r,
            curr[1] + (next[1] - curr[1]) * r,
        ];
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

pub(crate) fn paint_to_peniko_gradient(
    paint: &Paint,
    bounds: Rect,
    alpha_mul: f32,
) -> Option<Gradient> {
    let x0 = bounds.x0;
    let y0 = bounds.y0;
    let bw = bounds.width().max(1.0);
    let bh = bounds.height().max(1.0);
    let push_stops = |grad: &mut Gradient, stops: &[rona_core::GradientStop]| {
        for s in stops {
            if let Some([r, g, b, a]) = s.color.to_rgba8() {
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
            let sx = x0 + (start.x as f64) * bw;
            let sy = y0 + (start.y as f64) * bh;
            let ex = x0 + (end.x as f64) * bw;
            let ey = y0 + (end.y as f64) * bh;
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
            let cx = x0 + (center.x as f64) * bw;
            let cy = y0 + (center.y as f64) * bh;
            let r = (bw.max(bh) * 0.5 * (*radius as f64)).max(1.0) as f32;
            let mut grad = if let Some(f) = focal {
                let fx = x0 + (f.x as f64) * bw;
                let fy = y0 + (f.y as f64) * bh;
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
            let cx = x0 + (center.x as f64) * bw;
            let cy = y0 + (center.y as f64) * bh;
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
        Paint::Solid(color) => {
            if let Some([r, g, b, a]) = color.to_rgba8() {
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

pub(crate) fn map_stroke_spec_with_width(st: &ResolvedStroke, width_override: f32) -> Stroke {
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
    if let Some(dash) = &st.dash {
        if !dash.pattern.is_empty() {
            stroke.dash_pattern = dash
                .pattern
                .iter()
                .map(|v| *v as f64)
                .collect::<Vec<_>>()
                .into();
            stroke.dash_offset = dash.offset as f64;
        }
    }
    stroke
}

pub(crate) fn map_stroke_spec(st: &ResolvedStroke) -> Stroke {
    map_stroke_spec_with_width(st, st.width)
}

pub(crate) fn draw_stroke_with_width(
    scene: &mut vello::Scene,
    st: &ResolvedStroke,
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
    st: &ResolvedStroke,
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
        Paint::Solid(color) => {
            if let Some([r, g, b, a]) = color.to_rgba8() {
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
