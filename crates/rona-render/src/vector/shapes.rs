use super::cache::VectorCache;
use crate::text::fonts::FontRegistry;
use rona_core::{
    LineCap, LineJoin, Paint, RenderItem, ResolvedContent, ResolvedShapeGeometry, ResolvedStroke, ResolvedWarpMesh,
    Package,
};
use vello::kurbo::{Affine, BezPath, Cap, Join, Rect, RoundedRect, Shape, Stroke};
use vello::peniko::{self, Color, Extend, Fill, Gradient};

/// Mengembalikan ukuran kotak dasar (sebelum ekspansi `Style.warp`) agar origin lokal `(0, 0)`
/// pada `rona-render` selaras 1:1 dengan `(base_w * 0.5, base_h * 0.5)` milik `rona-core`.
pub(crate) fn unwarped_item_size(item: &RenderItem) -> (f64, f64) {
    let lbw = item.local_bounds.width() as f64;
    let lbh = item.local_bounds.height() as f64;
    if let Some(ref warp) = item.style.warp {
        if warp.is_valid() {
            let (min_u, min_v, max_u, max_v) = warp.deformed_bounds();
            let du = (max_u - min_u).max(0.05) as f64;
            let dv = (max_v - min_v).max(0.05) as f64;
            return (lbw / du, lbh / dv);
        }
    }
    (lbw, lbh)
}

pub(crate) fn item_local_bounds_size(
    item: &RenderItem,
    _doc_w: u32,
    _elements: &[Package],
    _fonts: &mut FontRegistry,
    cache: &mut VectorCache,
) -> (f64, f64) {
    let (lbw, lbh) = unwarped_item_size(item);
    match &item.content {
        ResolvedContent::Shape(ResolvedShapeGeometry::Rect)
        | ResolvedContent::Shape(ResolvedShapeGeometry::Ellipse)
        | ResolvedContent::Shape(ResolvedShapeGeometry::Polygon { .. })
        | ResolvedContent::Image { .. }
        | ResolvedContent::Video { .. } => (lbw, lbh),
        ResolvedContent::Shape(ResolvedShapeGeometry::Line { from, to }) => {
            ((to.x - from.x).abs() as f64, (to.y - from.y).abs() as f64)
        }
        ResolvedContent::Shape(ResolvedShapeGeometry::Path { d, view_box, .. }) => {
            if view_box.is_some() {
                (lbw, lbh)
            } else {
                cache
                    .parse_svg_path(d)
                    .map(|p| {
                        let bb = p.bounding_box();
                        (bb.width(), bb.height())
                    })
                    .unwrap_or((lbw, lbh))
            }
        }
        // `rona-core` sudah menentukan `item.local_bounds` sebagai kotak acuan 1:1
        // baik untuk Point Type (hasil ukur glyph) maupun Area Type (`frame.width`/`frame.height`).
        // Menggeser origin ke `(lbw * 0.5, lbh * 0.5)` memastikan teks selalu selaras presisi
        // di dalam bounding box gizmo tanpa pernah melayang ke atas/kiri atau terpotong ROI.
        ResolvedContent::Text(_) => (lbw, lbh),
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
    // `rona-core` v1 mengevaluasi `world_matrix` dalam ruang kanvas Top-Left `[0..doc_w, 0..doc_h]`.
    // Geometri lokal di `rona-render` berpusat di `(0, 0)` (`[-bw/2..+bw/2, -bh/2..+bh/2]`),
    // sehingga menggeser `+bw/2, +bh/2` sebelum `world_matrix` menyelaraskan render 1:1 dengan gizmo.
    let (bw, bh) = item_local_bounds_size(item, doc_w, elements, fonts, cache);
    let m = item.world_matrix;
    let world_aff = Affine::new([
        m[0] as f64,
        m[1] as f64,
        m[2] as f64,
        m[3] as f64,
        m[4] as f64,
        m[5] as f64,
    ]);
    Affine::translate((cx, cy))
        * Affine::scale_non_uniform(sx_scale, sy_scale)
        * world_aff
        * Affine::translate((bw * 0.5, bh * 0.5))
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

pub(crate) fn build_rounded_rect_path(w: f64, h: f64, r: [f32; 4], smoothing: f32) -> BezPath {
    build_rounded_rect_path_from_rect(Rect::new(-w * 0.5, -h * 0.5, w * 0.5, h * 0.5), r, smoothing)
}

pub(crate) fn build_rounded_rect_path_from_rect(rect: Rect, r: [f32; 4], smoothing: f32) -> BezPath {
    let hw = (rect.width() * 0.5).max(0.0);
    let hh = (rect.height() * 0.5).max(0.0);
    let max_r = hw.min(hh);
    let tl = (r[0] as f64).clamp(0.0, max_r);
    let tr = (r[1] as f64).clamp(0.0, max_r);
    let br = (r[2] as f64).clamp(0.0, max_r);
    let bl = (r[3] as f64).clamp(0.0, max_r);
    let s = (smoothing as f64).clamp(0.0, 1.0);
    if s < 0.005 && (tl - tr).abs() < 0.05 && (tl - br).abs() < 0.05 && (tl - bl).abs() < 0.05 {
        return RoundedRect::from_rect(rect, tl).to_path(0.1);
    }
    let x0 = rect.x0;
    let y0 = rect.y0;
    let x1 = rect.x1;
    let y1 = rect.y1;
    // Panjang bahu sudut untuk continuous corner smoothing (squircle ala Figma/iOS).
    let ext = |rad: f64| -> (f64, f64) {
        let p = (rad * (1.0 + 0.5 * s)).min(hw).min(hh);
        let k = rad * (1.0 - 0.55228475) * (1.0 - 0.65 * s);
        (p, k)
    };
    let (ptl, ktl) = ext(tl);
    let (ptr, ktr) = ext(tr);
    let (pbr, kbr) = ext(br);
    let (pbl, kbl) = ext(bl);
    let mut p = BezPath::new();
    p.move_to((x0 + ptl, y0));
    p.line_to((x1 - ptr, y0));
    if tr > 0.01 {
        p.curve_to((x1 - ktr, y0), (x1, y0 + ktr), (x1, y0 + ptr));
    }
    p.line_to((x1, y1 - pbr));
    if br > 0.01 {
        p.curve_to((x1, y1 - kbr), (x1 - kbr, y1), (x1 - pbr, y1));
    }
    p.line_to((x0 + pbl, y1));
    if bl > 0.01 {
        p.curve_to((x0 + kbl, y1), (x0, y1 - kbl), (x0, y1 - pbl));
    }
    p.line_to((x0, y0 + ptl));
    if tl > 0.01 {
        p.curve_to((x0, y0 + ktl), (x0 + ktl, y0), (x0 + ptl, y0));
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

/// Mendistorsi `kurbo::BezPath` menggunakan permukaan `ResolvedWarpMesh` dalam koordinat `bounds`.
/// Garis lurus panjang disubdivisi otomatis (langkah maks `4.0px`) agar tetap melengkung halus.
pub(crate) fn warp_bezpath(path: &BezPath, bounds: Rect, warp: &ResolvedWarpMesh) -> BezPath {
    if !warp.is_valid() {
        return path.clone();
    }
    let bw = bounds.width().max(1.0);
    let bh = bounds.height().max(1.0);
    let map_pt = |p: vello::kurbo::Point| -> vello::kurbo::Point {
        let u = ((p.x - bounds.x0) / bw) as f32;
        let v = ((p.y - bounds.y0) / bh) as f32;
        let w = warp.eval(u, v);
        vello::kurbo::Point::new(
            bounds.x0 + (w.x as f64) * bw,
            bounds.y0 + (w.y as f64) * bh,
        )
    };

    let mut out = BezPath::new();
    let mut cur = vello::kurbo::Point::ZERO;
    let mut sub_start = vello::kurbo::Point::ZERO;
    const MAX_STEP: f64 = 4.0;

    let push_subdivided_line = |out: &mut BezPath, a: vello::kurbo::Point, b: vello::kurbo::Point| {
        let dist = a.distance(b);
        let steps = ((dist / MAX_STEP).ceil() as usize).clamp(1, 64);
        for s in 1..=steps {
            let t = s as f64 / steps as f64;
            let p = vello::kurbo::Point::new(a.x + (b.x - a.x) * t, a.y + (b.y - a.y) * t);
            out.line_to(map_pt(p));
        }
    };

    vello::kurbo::flatten(path.elements().iter().copied(), 0.25, |el| match el {
        vello::kurbo::PathEl::MoveTo(p) => {
            cur = p;
            sub_start = p;
            out.move_to(map_pt(p));
        }
        vello::kurbo::PathEl::LineTo(p) => {
            push_subdivided_line(&mut out, cur, p);
            cur = p;
        }
        vello::kurbo::PathEl::ClosePath => {
            if cur.distance(sub_start) > 1e-3 {
                push_subdivided_line(&mut out, cur, sub_start);
            }
            out.close_path();
            cur = sub_start;
        }
        _ => {}
    });
    out
}

/// Menerapkan *vertex filleting* non-destruktif pada sudut tajam (`LineTo` -> `LineTo`
/// atau penutup `ClosePath` -> `LineTo`) di setiap subpath `BezPath`.
///
/// Segmen kurva halus (`QuadTo` / `CurveTo`) dibiarkan utuh, dan jarak potong setiap sudut
/// di-clamp ke `min(radius, 0.49 * len_in, 0.49 * len_out)` agar sudut berdekatan tidak
/// pernah tumpang tindih. Parameter `smoothing` (`0.0..=1.0`) memperhalus transisi bahu
/// sudut ala continuous corners (squircle).
pub(crate) fn build_rounded_bezpath(path: &BezPath, radius: f64, smoothing: f64) -> BezPath {
    use vello::kurbo::{PathEl, Point};

    if radius <= 0.05 {
        return path.clone();
    }
    let s = smoothing.clamp(0.0, 1.0);
    // Faktor kontrol kubik Bezier: 0.55228475 = busur lingkaran standar 90°, meningkat menuju
    // kurva continuous corner (squircle) saat smoothing > 0.
    let kappa = 0.55228475 + 0.25 * s;

    #[derive(Clone, Copy)]
    enum Seg {
        Line { from: Point, to: Point },
        Quad { from: Point, c: Point, to: Point },
        Cubic { from: Point, c1: Point, c2: Point, to: Point },
    }

    impl Seg {
        fn start(&self) -> Point {
            match *self {
                Seg::Line { from, .. } | Seg::Quad { from, .. } | Seg::Cubic { from, .. } => from,
            }
        }
        fn end(&self) -> Point {
            match *self {
                Seg::Line { to, .. } | Seg::Quad { to, .. } | Seg::Cubic { to, .. } => to,
            }
        }
    }

    let mut out = BezPath::new();
    let mut segs: Vec<Seg> = Vec::new();
    let mut cur = Point::ZERO;
    let mut sub_start = Point::ZERO;
    let mut has_sub = false;

    let flush_subpath = |out: &mut BezPath, segs: &mut Vec<Seg>, closed: bool| {
        if segs.is_empty() {
            return;
        }
        let n = segs.len();
        // Untuk tiap vertex transisi antara seg[i] (masuk) -> seg[next_i] (keluar),
        // hitung fillet (p_start, vertex, p_end) bila keduanya garis lurus.
        let mut fillets: Vec<Option<(Point, Point, Point)>> = vec![None; n];
        for i in 0..n {
            let next_i = if i + 1 < n {
                i + 1
            } else if closed {
                0
            } else {
                continue;
            };
            if let (
                Seg::Line { from: a, to: p },
                Seg::Line { from: _, to: b },
            ) = (segs[i], segs[next_i])
            {
                let v_in = a - p;
                let v_out = b - p;
                let len_in = v_in.hypot();
                let len_out = v_out.hypot();
                if len_in > 1e-4 && len_out > 1e-4 {
                    let u_in = v_in / len_in;
                    let u_out = v_out / len_out;
                    let cross = (u_in.x * u_out.y - u_in.y * u_out.x).abs();
                    if cross > 1e-4 {
                        let d = radius.min(len_in * 0.49).min(len_out * 0.49);
                        if d > 0.05 {
                            let p_start = p + u_in * d;
                            let p_end = p + u_out * d;
                            fillets[i] = Some((p_start, p, p_end));
                        }
                    }
                }
            }
        }

        // Titik awal subpath: jika tertutup dan vertex penutup (n-1 -> 0) di-fillet,
        // mulai dari p_end fillet terakhir agar loop menutup mulus.
        let first_pt = if closed {
            fillets[n - 1].map(|(_, _, p_end)| p_end).unwrap_or_else(|| segs[0].start())
        } else {
            segs[0].start()
        };
        out.move_to(first_pt);

        for i in 0..n {
            let trimmed_end = fillets[i].map(|(p_start, _, _)| p_start).unwrap_or_else(|| segs[i].end());
            match segs[i] {
                Seg::Line { .. } => {
                    out.line_to(trimmed_end);
                }
                Seg::Quad { c, .. } => {
                    out.quad_to(c, trimmed_end);
                }
                Seg::Cubic { c1, c2, .. } => {
                    out.curve_to(c1, c2, trimmed_end);
                }
            }
            if let Some((p_start, corner, p_end)) = fillets[i] {
                let c1 = p_start.lerp(corner, kappa);
                let c2 = p_end.lerp(corner, kappa);
                out.curve_to(c1, c2, p_end);
            }
        }
        if closed {
            out.close_path();
        }
        segs.clear();
    };

    for el in path.elements() {
        match *el {
            PathEl::MoveTo(p) => {
                if has_sub {
                    flush_subpath(&mut out, &mut segs, false);
                }
                cur = p;
                sub_start = p;
                has_sub = true;
            }
            PathEl::LineTo(p) => {
                if cur.distance(p) > 1e-5 {
                    segs.push(Seg::Line { from: cur, to: p });
                    cur = p;
                }
            }
            PathEl::QuadTo(c, p) => {
                segs.push(Seg::Quad { from: cur, c, to: p });
                cur = p;
            }
            PathEl::CurveTo(c1, c2, p) => {
                segs.push(Seg::Cubic { from: cur, c1, c2, to: p });
                cur = p;
            }
            PathEl::ClosePath => {
                if cur.distance(sub_start) > 1e-4 {
                    segs.push(Seg::Line { from: cur, to: sub_start });
                }
                flush_subpath(&mut out, &mut segs, true);
                cur = sub_start;
                has_sub = false;
            }
        }
    }
    if has_sub {
        flush_subpath(&mut out, &mut segs, false);
    }
    out
}


/// Membangun `BezPath` langsung dari `rona_core::VectorNetwork` dengan dukungan
/// **per-vertex corner radius** (`vertex.corner_radius`, fallback ke `fallback_radius`)
/// serta continuous corner smoothing (`smoothing`).
pub(crate) fn build_vector_network_path(
    net: &rona_core::VectorNetwork,
    fallback_radius: f64,
    smoothing: f64,
) -> BezPath {
    use vello::kurbo::Point;

    let mut out = BezPath::new();
    let s = smoothing.clamp(0.0, 1.0);
    let kappa = 0.55228475 + 0.25 * s;

    for contour in net.extract_contours() {
        let n = contour.edges.len();
        if n == 0 {
            continue;
        }
        let closed = contour.closed;

        // Hitung fillet per-vertex transisi antara edge[i] -> edge[next_i]
        let mut fillets: Vec<Option<(Point, Point, Point)>> = vec![None; n];
        for i in 0..n {
            let next_i = if i + 1 < n {
                i + 1
            } else if closed {
                0
            } else {
                continue;
            };
            let e_in = contour.edges[i];
            let e_out = contour.edges[next_i];
            if !e_in.is_straight() || !e_out.is_straight() {
                continue;
            }
            let corner_v = net.vertices[e_in.end];
            let rad = if corner_v.corner_radius > 0.05 {
                corner_v.corner_radius as f64
            } else {
                fallback_radius
            };
            if rad <= 0.05 {
                continue;
            }
            let va = net.vertices[e_in.start];
            let vb = net.vertices[e_out.end];
            let a = Point::new(va.x as f64, va.y as f64);
            let p = Point::new(corner_v.x as f64, corner_v.y as f64);
            let b = Point::new(vb.x as f64, vb.y as f64);
            let v_in = a - p;
            let v_out = b - p;
            let len_in = v_in.hypot();
            let len_out = v_out.hypot();
            if len_in > 1e-4 && len_out > 1e-4 {
                let u_in = v_in / len_in;
                let u_out = v_out / len_out;
                let cross = (u_in.x * u_out.y - u_in.y * u_out.x).abs();
                if cross > 1e-4 {
                    let d = rad.min(len_in * 0.49).min(len_out * 0.49);
                    if d > 0.05 {
                        fillets[i] = Some((p + u_in * d, p, p + u_out * d));
                    }
                }
            }
        }

        let first_v = net.vertices[contour.edges[0].start];
        let first_pt = if closed {
            fillets[n - 1]
                .map(|(_, _, p_end)| p_end)
                .unwrap_or_else(|| Point::new(first_v.x as f64, first_v.y as f64))
        } else {
            Point::new(first_v.x as f64, first_v.y as f64)
        };
        out.move_to(first_pt);

        for i in 0..n {
            let edge = contour.edges[i];
            let vs = net.vertices[edge.start];
            let ve = net.vertices[edge.end];
            let end_pt = fillets[i]
                .map(|(p_start, _, _)| p_start)
                .unwrap_or_else(|| Point::new(ve.x as f64, ve.y as f64));
            if edge.is_straight() {
                out.line_to(end_pt);
            } else {
                let c1 = Point::new(
                    (vs.x + edge.tangent_start.x) as f64,
                    (vs.y + edge.tangent_start.y) as f64,
                );
                let c2 = Point::new(
                    (ve.x + edge.tangent_end.x) as f64,
                    (ve.y + edge.tangent_end.y) as f64,
                );
                out.curve_to(c1, c2, end_pt);
            }
            if let Some((p_start, corner, p_end)) = fillets[i] {
                let c1 = p_start.lerp(corner, kappa);
                let c2 = p_end.lerp(corner, kappa);
                out.curve_to(c1, c2, p_end);
            }
        }
        if closed {
            out.close_path();
        }
    }
    out
}


/// Membangun `BezPath` khusus region yang berstatus `filled == true` (untuk Paint Bucket).
pub(crate) fn build_vector_network_fill_path(net: &rona_core::VectorNetwork) -> BezPath {
    let mut out = BezPath::new();
    for region in net.extract_planar_regions() {
        if !region.filled || region.polygon.len() < 3 {
            continue;
        }
        out.move_to((region.polygon[0].x as f64, region.polygon[0].y as f64));
        for pt in &region.polygon[1..] {
            out.line_to((pt.x as f64, pt.y as f64));
        }
        out.close_path();
    }
    out
}

#[derive(Clone, Copy)]
struct VarWidthSample {
    pt: (f64, f64),
    tan: (f64, f64),
    normal: (f64, f64),
    lw: f64,
    rw: f64,
    left: (f64, f64),
    right: (f64, f64),
}

fn push_round_arc(
    dst: &mut Vec<(f64, f64)>,
    center: (f64, f64),
    radius: f64,
    start_angle: f64,
    end_angle: f64,
    ccw: bool,
) {
    if radius <= 1e-4 {
        return;
    }
    let mut delta = end_angle - start_angle;
    if ccw {
        while delta < 0.0 {
            delta += std::f64::consts::TAU;
        }
        if delta > std::f64::consts::TAU - 1e-5 {
            delta = 0.0;
        }
    } else {
        while delta > 0.0 {
            delta -= std::f64::consts::TAU;
        }
        if delta < -std::f64::consts::TAU + 1e-5 {
            delta = 0.0;
        }
    }
    let steps = ((delta.abs() / (std::f64::consts::PI / 14.0)).ceil() as usize).clamp(2, 24);
    for i in 1..steps {
        let a = start_angle + delta * (i as f64 / steps as f64);
        dst.push((center.0 + radius * a.cos(), center.1 + radius * a.sin()));
    }
}

fn intersect_offset_lines(
    p1: (f64, f64),
    d1: (f64, f64),
    p2: (f64, f64),
    d2: (f64, f64),
) -> Option<(f64, f64)> {
    let denom = d1.0 * d2.1 - d1.1 * d2.0;
    if denom.abs() < 1e-6 {
        return None;
    }
    let dx = p2.0 - p1.0;
    let dy = p2.1 - p1.1;
    let t = (dx * d2.1 - dy * d2.0) / denom;
    Some((p1.0 + d1.0 * t, p1.1 + d1.1 * t))
}

fn append_corner_join(
    left_rail: &mut Vec<(f64, f64)>,
    right_rail: &mut Vec<(f64, f64)>,
    prev: VarWidthSample,
    next: VarWidthSample,
    line_join: rona_core::LineJoin,
    miter_limit: f64,
) {
    let dot = (prev.tan.0 * next.tan.0 + prev.tan.1 * next.tan.1).clamp(-1.0, 1.0);
    if dot > 0.9995 {
        return;
    }
    let cross = prev.tan.0 * next.tan.1 - prev.tan.1 * next.tan.0;
    let v = prev.pt;
    let ml = miter_limit.max(1.0);

    // cross < 0 -> belok kanan (sisi kiri adalah sisi luar); cross > 0 -> belok kiri (sisi kanan luar).
    if cross < -1e-5 {
        let outer_w = 0.5 * (prev.lw + next.lw);
        match line_join {
            rona_core::LineJoin::Round => {
                let a0 = prev.normal.1.atan2(prev.normal.0);
                let a1 = next.normal.1.atan2(next.normal.0);
                push_round_arc(left_rail, v, outer_w, a0, a1, false);
            }
            rona_core::LineJoin::Miter => {
                if dot > -0.98 {
                    if let Some(m) = intersect_offset_lines(prev.left, prev.tan, next.left, next.tan)
                    {
                        let dist = (m.0 - v.0).hypot(m.1 - v.1);
                        if dist <= ml * outer_w.max(0.5) {
                            left_rail.push(m);
                        }
                    }
                }
            }
            rona_core::LineJoin::Bevel => {}
        }
    } else if cross > 1e-5 {
        let outer_w = 0.5 * (prev.rw + next.rw);
        match line_join {
            rona_core::LineJoin::Round => {
                let a0 = (-prev.normal.1).atan2(-prev.normal.0);
                let a1 = (-next.normal.1).atan2(-next.normal.0);
                push_round_arc(right_rail, v, outer_w, a0, a1, true);
            }
            rona_core::LineJoin::Miter => {
                if dot > -0.98 {
                    if let Some(m) =
                        intersect_offset_lines(prev.right, prev.tan, next.right, next.tan)
                    {
                        let dist = (m.0 - v.0).hypot(m.1 - v.1);
                        if dist <= ml * outer_w.max(0.5) {
                            right_rail.push(m);
                        }
                    }
                }
            }
            rona_core::LineJoin::Bevel => {}
        }
    }
}

fn append_open_cap(
    out: &mut BezPath,
    from_pt: (f64, f64),
    to_pt: (f64, f64),
    outward_tan: (f64, f64),
    line_cap: rona_core::LineCap,
) {
    match line_cap {
        rona_core::LineCap::Butt => {
            out.line_to(to_pt);
        }
        rona_core::LineCap::Square => {
            let half_span = 0.5 * (to_pt.0 - from_pt.0).hypot(to_pt.1 - from_pt.1);
            let ext_from = (
                from_pt.0 + outward_tan.0 * half_span,
                from_pt.1 + outward_tan.1 * half_span,
            );
            let ext_to = (
                to_pt.0 + outward_tan.0 * half_span,
                to_pt.1 + outward_tan.1 * half_span,
            );
            out.line_to(ext_from);
            out.line_to(ext_to);
            out.line_to(to_pt);
        }
        rona_core::LineCap::Round => {
            let cx = 0.5 * (from_pt.0 + to_pt.0);
            let cy = 0.5 * (from_pt.1 + to_pt.1);
            let r = 0.5 * (to_pt.0 - from_pt.0).hypot(to_pt.1 - from_pt.1);
            if r <= 1e-4 {
                out.line_to(to_pt);
                return;
            }
            let a0 = (from_pt.1 - cy).atan2(from_pt.0 - cx);
            let a1 = (to_pt.1 - cy).atan2(to_pt.0 - cx);
            let cross = (from_pt.0 - cx) * outward_tan.1 - (from_pt.1 - cy) * outward_tan.0;
            let ccw = cross > 0.0;
            let mut arc_pts = Vec::with_capacity(16);
            push_round_arc(&mut arc_pts, (cx, cy), r, a0, a1, ccw);
            for p in arc_pts {
                out.line_to(p);
            }
            out.line_to(to_pt);
        }
    }
}

/// Mengekspansi stroke variabel menjadi outline kontinu `BezPath` per kontur untuk di-fill Vello di GPU.
/// Menggunakan profil *arc-length* kontinu lintas segmen, join sudut (`Miter`/`Round`/`Bevel`),
/// dan cap ujung (`Butt`/`Round`/`Square`). Hanya dipanggil bila `net.has_variable_width() == true`.
pub(crate) fn build_variable_width_stroke_outline(
    net: &rona_core::VectorNetwork,
    base_stroke_width: f64,
    line_cap: rona_core::LineCap,
    line_join: rona_core::LineJoin,
    miter_limit: f64,
) -> BezPath {
    let default_half = (base_stroke_width.max(0.5) * 0.5) as f32;
    let mut out = BezPath::new();

    for contour in net.extract_contours() {
        if contour.edges.is_empty() {
            continue;
        }
        let profile = net.build_contour_width_profile(&contour, default_half);
        let mut left_rail: Vec<(f64, f64)> = Vec::new();
        let mut right_rail: Vec<(f64, f64)> = Vec::new();
        let mut first_sample: Option<VarWidthSample> = None;
        let mut prev_edge_end: Option<VarWidthSample> = None;

        for (ei, edge) in contour.edges.iter().enumerate() {
            let edge_len = profile.edge_length(ei);
            let steps = if edge.is_straight() {
                ((edge_len / 8.0).ceil() as usize).clamp(8, 32)
            } else {
                ((edge_len / 4.0).ceil() as usize).clamp(16, 64)
            };

            let mut last_n = (0.0_f64, -1.0_f64);
            let mut last_t = (1.0_f64, 0.0_f64);
            let mut edge_end_sample: Option<VarWidthSample> = None;

            for k in 0..=steps {
                let t = k as f32 / steps as f32;
                let Some((pt, tan)) = edge.eval_point_and_tangent(&net.vertices, t) else {
                    continue;
                };
                let tlen = (tan.x as f64).hypot(tan.y as f64);
                let (tx, ty, nx, ny) = if tlen > 1e-4 {
                    let tx = (tan.x as f64) / tlen;
                    let ty = (tan.y as f64) / tlen;
                    let nx = -ty;
                    let ny = tx;
                    last_t = (tx, ty);
                    last_n = (nx, ny);
                    (tx, ty, nx, ny)
                } else {
                    (last_t.0, last_t.1, last_n.0, last_n.1)
                };
                let (lw_f32, rw_f32) = profile.eval_at_edge(ei, t);
                let lw = lw_f32 as f64;
                let rw = rw_f32 as f64;
                let px = pt.x as f64;
                let py = pt.y as f64;
                let sample = VarWidthSample {
                    pt: (px, py),
                    tan: (tx, ty),
                    normal: (nx, ny),
                    lw,
                    rw,
                    left: (px + nx * lw, py + ny * lw),
                    right: (px - nx * rw, py - ny * rw),
                };

                if k == 0 {
                    if first_sample.is_none() {
                        first_sample = Some(sample);
                    }
                    if let Some(prev) = prev_edge_end {
                        append_corner_join(
                            &mut left_rail,
                            &mut right_rail,
                            prev,
                            sample,
                            line_join,
                            miter_limit,
                        );
                    }
                }

                let push_l = left_rail
                    .last()
                    .is_none_or(|p| (p.0 - sample.left.0).hypot(p.1 - sample.left.1) > 1e-3);
                if push_l {
                    left_rail.push(sample.left);
                }
                let push_r = right_rail
                    .last()
                    .is_none_or(|p| (p.0 - sample.right.0).hypot(p.1 - sample.right.1) > 1e-3);
                if push_r {
                    right_rail.push(sample.right);
                }

                if k == steps {
                    edge_end_sample = Some(sample);
                }
            }
            if edge_end_sample.is_some() {
                prev_edge_end = edge_end_sample;
            }
        }

        if left_rail.len() < 2 || right_rail.len() < 2 {
            continue;
        }

        if contour.closed {
            if let (Some(last), Some(first)) = (prev_edge_end, first_sample) {
                append_corner_join(
                    &mut left_rail,
                    &mut right_rail,
                    last,
                    first,
                    line_join,
                    miter_limit,
                );
            }
            out.move_to(left_rail[0]);
            for &p in &left_rail[1..] {
                out.line_to(p);
            }
            out.close_path();

            out.move_to(*right_rail.last().expect("right_rail non-empty"));
            for &p in right_rail[..right_rail.len() - 1].iter().rev() {
                out.line_to(p);
            }
            out.close_path();
        } else {
            let start_sample = first_sample.expect("first_sample present");
            let end_sample = prev_edge_end.expect("end_sample present");
            out.move_to(left_rail[0]);
            for &p in &left_rail[1..] {
                out.line_to(p);
            }
            append_open_cap(
                &mut out,
                *left_rail.last().expect("left_rail non-empty"),
                *right_rail.last().expect("right_rail non-empty"),
                end_sample.tan,
                line_cap,
            );
            for &p in right_rail[..right_rail.len() - 1].iter().rev() {
                out.line_to(p);
            }
            append_open_cap(
                &mut out,
                right_rail[0],
                left_rail[0],
                (-start_sample.tan.0, -start_sample.tan.1),
                line_cap,
            );
            out.close_path();
        }
    }
    out
}

/// **Single Source of Truth** untuk geometri vektor efektif `RenderItem` (`Rect`, `Ellipse`,
/// `Polygon`, `Line`, `Path`) dalam ruang lokal `RenderItem` (sebelum `item.world_matrix`),
/// sudah mencakup `corner_radius` (termasuk fillet per-vertex `VectorNetwork`), `corner_smoothing`,
/// `polygon.corner_rounding`, dan `Style.warp` yang 100% identik dengan pipeline GPU `rona-render`.
pub fn build_item_local_bezpath(item: &RenderItem) -> Option<BezPath> {
    let lb = item.local_bounds;
    let active_warp = item.style.warp.as_ref().filter(|w| w.is_valid());
    let (bx0, by0, bw, bh) = if let Some(warp) = active_warp {
        let (min_u, min_v, max_u, max_v) = warp.deformed_bounds();
        let du = (max_u - min_u).max(0.05) as f64;
        let dv = (max_v - min_v).max(0.05) as f64;
        let bw = (lb.width() as f64 / du).max(1.0);
        let bh = (lb.height() as f64 / dv).max(1.0);
        (
            lb.min_x as f64 - (min_u as f64) * bw,
            lb.min_y as f64 - (min_v as f64) * bh,
            bw,
            bh,
        )
    } else {
        (
            lb.min_x as f64,
            lb.min_y as f64,
            (lb.width() as f64).max(1.0),
            (lb.height() as f64).max(1.0),
        )
    };
    let to_local = Affine::translate((bx0 + bw * 0.5, by0 + bh * 0.5));

    match &item.content {
        ResolvedContent::Shape(ResolvedShapeGeometry::Rect) => {
            let mut path = build_rounded_rect_path(
                bw,
                bh,
                item.style.corners.radius,
                item.style.corners.smoothing,
            );
            if let Some(w) = active_warp {
                path = warp_bezpath(&path, Rect::new(-bw * 0.5, -bh * 0.5, bw * 0.5, bh * 0.5), w);
            }
            path.apply_affine(to_local);
            Some(path)
        }
        ResolvedContent::Shape(ResolvedShapeGeometry::Ellipse) => {
            let mut path =
                vello::kurbo::Ellipse::new((0.0, 0.0), (bw * 0.5, bh * 0.5), 0.0).to_path(0.1);
            if let Some(w) = active_warp {
                path = warp_bezpath(&path, Rect::new(-bw * 0.5, -bh * 0.5, bw * 0.5, bh * 0.5), w);
            }
            path.apply_affine(to_local);
            Some(path)
        }
        ResolvedContent::Shape(ResolvedShapeGeometry::Polygon {
            sides,
            inner_radius,
            corner_rounding,
        }) => {
            let count = (*sides).max(3);
            let outer_r = (bw.min(bh) * 0.5).max(1.0);
            let raw_pts: Vec<[f64; 2]> = if let Some(ir) = inner_radius {
                let inner_r = outer_r * (*ir as f64).clamp(0.05, 0.99);
                let total = count * 2;
                (0..total)
                    .map(|i| {
                        let r = if i % 2 == 0 { outer_r } else { inner_r };
                        let a = -std::f64::consts::FRAC_PI_2
                            + (i as f64 / total as f64) * std::f64::consts::TAU;
                        [r * a.cos(), r * a.sin()]
                    })
                    .collect()
            } else {
                (0..count)
                    .map(|i| {
                        let a = -std::f64::consts::FRAC_PI_2
                            + (i as f64 / count as f64) * std::f64::consts::TAU;
                        [outer_r * a.cos(), outer_r * a.sin()]
                    })
                    .collect()
            };
            let mut path = build_polygon_path(&raw_pts, *corner_rounding as f64);
            if let Some(w) = active_warp {
                path = warp_bezpath(&path, Rect::new(-outer_r, -outer_r, outer_r, outer_r), w);
            }
            path.apply_affine(to_local);
            Some(path)
        }
        ResolvedContent::Shape(ResolvedShapeGeometry::Line { from, to }) => {
            let mut path = vello::kurbo::Line::new(
                (from.x as f64, from.y as f64),
                (to.x as f64, to.y as f64),
            )
            .to_path(0.1);
            if let Some(w) = active_warp {
                let bb = path.bounding_box();
                let bounds = Rect::new(bb.x0, bb.y0, bb.x0 + bb.width().max(1.0), bb.y0 + bb.height().max(1.0));
                path = warp_bezpath(&path, bounds, w);
            }
            path.apply_affine(to_local);
            Some(path)
        }
        ResolvedContent::Shape(ResolvedShapeGeometry::Path {
            d,
            view_box,
            network,
            ..
        }) => {
            let vb_scale = if let Some([_, _, vw, vh]) = view_box {
                if *vw > 1e-3 && *vh > 1e-3 {
                    ((bw / (*vw as f64)) + (bh / (*vh as f64))) * 0.5
                } else {
                    1.0
                }
            } else {
                1.0
            };
            let corner_r = item
                .style
                .corners
                .radius
                .iter()
                .copied()
                .fold(0.0_f32, f32::max) as f64
                / vb_scale.max(1e-3);
            let smoothing = item.style.corners.smoothing as f64;

            let mut path = if let Some(vn) = network.as_ref().filter(|n| !n.is_empty()) {
                build_vector_network_path(vn, corner_r, smoothing)
            } else {
                let parsed = BezPath::from_svg(d).ok()?;
                if corner_r > 0.05 {
                    build_rounded_bezpath(&parsed, corner_r, smoothing)
                } else {
                    parsed
                }
            };
            if path.elements().is_empty() {
                return None;
            }
            let bbox = path.bounding_box();
            let bounds = Rect::new(
                bbox.x0,
                bbox.y0,
                bbox.x0 + bbox.width().max(1.0),
                bbox.y0 + bbox.height().max(1.0),
            );
            let warp_bounds = if let Some([vx, vy, vw, vh]) = view_box {
                if *vw > 1e-3 && *vh > 1e-3 {
                    Rect::new(*vx as f64, *vy as f64, (*vx + *vw) as f64, (*vy + *vh) as f64)
                } else {
                    bounds
                }
            } else {
                bounds
            };
            if let Some(w) = active_warp {
                path = warp_bezpath(&path, warp_bounds, w);
            }
            let path_tr = if let Some([vx, vy, vw, vh]) = view_box {
                if *vw > 1e-3 && *vh > 1e-3 {
                    let sx = bw / (*vw as f64);
                    let sy = bh / (*vh as f64);
                    to_local
                        * Affine::scale_non_uniform(sx, sy)
                        * Affine::translate((
                            -((*vx as f64) + (*vw as f64) * 0.5),
                            -((*vy as f64) + (*vh as f64) * 0.5),
                        ))
                } else {
                    to_local * Affine::translate((-bbox.center().x, -bbox.center().y))
                }
            } else {
                to_local * Affine::translate((-bbox.center().x, -bbox.center().y))
            };
            path.apply_affine(path_tr);
            Some(path)
        }
        _ => None,
    }
}

#[cfg(test)]
mod path_fillet_tests {
    use super::build_rounded_bezpath;
    use vello::kurbo::{BezPath, PathEl, Shape};

    #[test]
    fn closed_square_fillets_all_four_corners() {
        let mut p = BezPath::new();
        p.move_to((0.0, 0.0));
        p.line_to((100.0, 0.0));
        p.line_to((100.0, 100.0));
        p.line_to((0.0, 100.0));
        p.close_path();

        let rounded = build_rounded_bezpath(&p, 20.0, 0.0);
        let curve_count = rounded
            .elements()
            .iter()
            .filter(|e| matches!(e, PathEl::CurveTo(..)))
            .count();
        assert_eq!(curve_count, 4, "all 4 corners of closed square must be filleted");
        let bb = rounded.bounding_box();
        assert!((bb.x0 - 0.0).abs() < 0.5 && (bb.x1 - 100.0).abs() < 0.5);
        assert!((bb.y0 - 0.0).abs() < 0.5 && (bb.y1 - 100.0).abs() < 0.5);
    }

    #[test]
    fn open_polyline_fillets_only_interior_vertex() {
        let mut p = BezPath::new();
        p.move_to((0.0, 0.0));
        p.line_to((100.0, 0.0));
        p.line_to((100.0, 100.0));

        let rounded = build_rounded_bezpath(&p, 16.0, 0.5);
        let curve_count = rounded
            .elements()
            .iter()
            .filter(|e| matches!(e, PathEl::CurveTo(..)))
            .count();
        assert_eq!(curve_count, 1, "open 2-segment polyline has exactly 1 interior corner");
    }


    #[test]
    fn vector_network_per_vertex_radius_fillets_only_rounded_vertices() {
        use super::build_vector_network_path;
        let mut net = rona_core::VectorNetwork::from_shape_geometry(
            &rona_core::ShapeGeometry::Rect,
            100.0,
            100.0,
            0.0,
        );
        // Hanya sudut ke-0 dan ke-2 yang diberi radius; sudut ke-1 & ke-3 tetap tajam (0)
        net.set_vertex_radius(0, 20.0);
        net.set_vertex_radius(2, 12.0);
        let path = build_vector_network_path(&net, 0.0, 0.0);
        let curve_count = path
            .elements()
            .iter()
            .filter(|e| matches!(e, PathEl::CurveTo(..)))
            .count();
        assert_eq!(curve_count, 2, "only the 2 vertices with corner_radius > 0 should be filleted");
    }

    #[test]
    fn oversized_radius_clamps_without_self_intersection() {
        let mut p = BezPath::new();
        p.move_to((0.0, 0.0));
        p.line_to((20.0, 0.0));
        p.line_to((20.0, 20.0));
        p.line_to((0.0, 20.0));
        p.close_path();

        let rounded = build_rounded_bezpath(&p, 500.0, 0.0);
        let bb = rounded.bounding_box();
        assert!(bb.x0 >= -0.1 && bb.x1 <= 20.1 && bb.y0 >= -0.1 && bb.y1 <= 20.1);
    }

    #[test]
    fn variable_width_outline_and_region_fill_path_generate_valid_geometry() {
        use super::{build_variable_width_stroke_outline, build_vector_network_fill_path};
        let mut net = rona_core::VectorNetwork::from_shape_geometry(
            &rona_core::ShapeGeometry::Rect,
            120.0,
            80.0,
            0.0,
        );
        net.upsert_width_point(0, 0.5, 14.0, 14.0);
        let outline = build_variable_width_stroke_outline(
            &net,
            4.0,
            rona_core::LineCap::Round,
            rona_core::LineJoin::Miter,
            4.0,
        );
        assert!(!outline.elements().is_empty());
        assert!(outline.bounding_box().height() > 80.0);

        let fill_before = build_vector_network_fill_path(&net);
        assert!(!fill_before.elements().is_empty());
        assert!(net.toggle_region_at(rona_core::Vec2::new(60.0, 40.0)));
        let fill_after = build_vector_network_fill_path(&net);
        assert!(fill_after.elements().is_empty());
    }

}
