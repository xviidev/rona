//! Geometri interaksi & viewport deterministik di atas `RenderPlan`.
//!
//! Sumber kebenaran tunggal untuk gizmo, seleksi, hit-test pointer, marquee selection,
//! dan snapping/smart guides di `rona-workspace`.

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::matrix::Mat2D;
use super::types::{RenderItem, RenderPlan, ResolvedContent, ResolvedShapeGeometry};

/// Persegi batas 2D sumbu-sejajar (*axis-aligned bounding box*).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, Default)]
pub struct Rect2D {
    pub min_x: f32,
    pub min_y: f32,
    pub max_x: f32,
    pub max_y: f32,
}

impl Rect2D {
    pub const fn new(min_x: f32, min_y: f32, max_x: f32, max_y: f32) -> Self {
        Self {
            min_x,
            min_y,
            max_x,
            max_y,
        }
    }

    pub fn from_size(width: f32, height: f32) -> Self {
        Self::new(0.0, 0.0, width.max(0.0), height.max(0.0))
    }

    pub fn width(&self) -> f32 {
        (self.max_x - self.min_x).max(0.0)
    }

    pub fn height(&self) -> f32 {
        (self.max_y - self.min_y).max(0.0)
    }

    pub fn center(&self) -> [f32; 2] {
        [
            (self.min_x + self.max_x) * 0.5,
            (self.min_y + self.max_y) * 0.5,
        ]
    }

    pub fn is_empty(&self) -> bool {
        self.width() <= 0.0 && self.height() <= 0.0
    }

    pub fn contains_point(&self, x: f32, y: f32) -> bool {
        x >= self.min_x && x <= self.max_x && y >= self.min_y && y <= self.max_y
    }

    pub fn intersects(&self, other: &Rect2D) -> bool {
        self.min_x <= other.max_x
            && self.max_x >= other.min_x
            && self.min_y <= other.max_y
            && self.max_y >= other.min_y
    }

    pub fn union(&self, other: &Rect2D) -> Rect2D {
        Rect2D {
            min_x: self.min_x.min(other.min_x),
            min_y: self.min_y.min(other.min_y),
            max_x: self.max_x.max(other.max_x),
            max_y: self.max_y.max(other.max_y),
        }
    }

    pub fn corners(&self) -> [[f32; 2]; 4] {
        [
            [self.min_x, self.min_y],
            [self.max_x, self.min_y],
            [self.max_x, self.max_y],
            [self.min_x, self.max_y],
        ]
    }
}

impl RenderItem {
    pub(super) fn mat2d(&self) -> Mat2D {
        Mat2D {
            a: self.world_matrix[0] as f64,
            b: self.world_matrix[1] as f64,
            c: self.world_matrix[2] as f64,
            d: self.world_matrix[3] as f64,
            tx: self.world_matrix[4] as f64,
            ty: self.world_matrix[5] as f64,
        }
    }

    /// 4 titik sudut item di ruang world `Scene` `[TL, TR, BR, BL]` untuk gizmo & handle.
    pub fn world_corners(&self) -> [[f32; 2]; 4] {
        let m = self.mat2d();
        let c = self.local_bounds.corners();
        [
            m.transform_point(c[0][0], c[0][1]),
            m.transform_point(c[1][0], c[1][1]),
            m.transform_point(c[2][0], c[2][1]),
            m.transform_point(c[3][0], c[3][1]),
        ]
    }

    /// Menguji apakah titik `(px, py)` di ruang world `Scene` mengenai item ini.
    pub fn hit_test_point(&self, px: f32, py: f32) -> bool {
        if self.opacity <= 0.0 || self.locked {
            return false;
        }
        let is_line = matches!(
            self.content,
            ResolvedContent::Shape(ResolvedShapeGeometry::Line { .. })
        );
        if self.local_bounds.is_empty() && !is_line {
            return false;
        }
        let Some(inv) = self.mat2d().inverse() else {
            return false;
        };
        let [lx, ly] = inv.transform_point(px, py);

        // Cepat: di luar AABB lokal (+ toleransi stroke) pasti miss
        let stroke_pad = self
            .style
            .strokes
            .iter()
            .map(|s| s.width.max(0.0) * 0.5)
            .fold(0.0_f32, f32::max);
        let has_fill = !self.style.fills.is_empty();
        let expanded = Rect2D::new(
            self.local_bounds.min_x - stroke_pad,
            self.local_bounds.min_y - stroke_pad,
            self.local_bounds.max_x + stroke_pad,
            self.local_bounds.max_y + stroke_pad,
        );
        if !is_line && !expanded.contains_point(lx, ly) {
            return false;
        }

        match &self.content {
            ResolvedContent::Shape(ResolvedShapeGeometry::Rect) => {
                let r = self.style.corners.radius;
                if r.iter().all(|v| *v <= 1e-3) {
                    return expanded.contains_point(lx, ly);
                }
                point_in_rounded_rect(lx, ly, expanded, r)
            }
            ResolvedContent::Shape(ResolvedShapeGeometry::Ellipse) => {
                let rx = self.local_bounds.width() * 0.5;
                let ry = self.local_bounds.height() * 0.5;
                if rx <= 0.0 || ry <= 0.0 {
                    return false;
                }
                let cx = self.local_bounds.min_x + rx;
                let cy = self.local_bounds.min_y + ry;
                let rx_eff = rx + stroke_pad;
                let ry_eff = ry + stroke_pad;
                let nx = (lx - cx) / rx_eff;
                let ny = (ly - cy) / ry_eff;
                let inside_outer = nx * nx + ny * ny <= 1.0;
                if !inside_outer {
                    return false;
                }
                if has_fill || stroke_pad <= 0.0 {
                    return true;
                }
                // Stroke-only ellipse: abaikan bagian tengah kosong
                let irx = (rx - stroke_pad.max(4.0)).max(0.0);
                let iry = (ry - stroke_pad.max(4.0)).max(0.0);
                if irx <= 0.0 || iry <= 0.0 {
                    return true;
                }
                let inx = (lx - cx) / irx;
                let iny = (ly - cy) / iry;
                inx * inx + iny * iny >= 1.0
            }
            ResolvedContent::Shape(ResolvedShapeGeometry::Polygon {
                sides,
                inner_radius,
                ..
            }) => {
                let poly = sample_polygon_points(self.local_bounds, *sides, *inner_radius);
                if poly.len() < 3 {
                    return self.local_bounds.contains_point(lx, ly);
                }
                let stroke_tol = stroke_pad.max(4.0);
                let on_edge = stroke_pad > 0.0 && point_near_polyline(lx, ly, &poly, true, stroke_tol);
                if on_edge {
                    return true;
                }
                has_fill && point_in_poly_even_odd(lx, ly, &poly)
            }
            ResolvedContent::Shape(ResolvedShapeGeometry::Line { from, to }) => {
                let sw = self.style.strokes.first().map(|s| s.width).unwrap_or(2.0);
                let half_tol = (sw * 0.5).max(4.0);
                point_to_segment_dist_sq(lx, ly, from.x, from.y, to.x, to.y) <= half_tol * half_tol
            }
            ResolvedContent::Shape(ResolvedShapeGeometry::Path {
                d,
                view_box,
                fill_rule,
                network,
                ..
            }) => {
                let owned_net;
                let net_ref = if let Some(n) = network.as_ref() {
                    n
                } else {
                    owned_net = crate::vector_network::VectorNetwork::from_svg_path(d);
                    &owned_net
                };
                if net_ref.segments.is_empty() || net_ref.vertices.is_empty() {
                    return self.local_bounds.contains_point(lx, ly);
                }
                let vb = (*view_box).or_else(|| net_ref.bounding_box());
                let (px_n, py_n, scale_avg) = if let Some([vx, vy, vw, vh]) = vb {
                    if vw > 1e-3 && vh > 1e-3 {
                        let lbw = self.local_bounds.width().max(1e-3);
                        let lbh = self.local_bounds.height().max(1e-3);
                        let sx = lbw / vw;
                        let sy = lbh / vh;
                        (
                            (lx - self.local_bounds.min_x) / sx + vx,
                            (ly - self.local_bounds.min_y) / sy + vy,
                            0.5 * (sx + sy),
                        )
                    } else {
                        (lx, ly, 1.0)
                    }
                } else {
                    (lx, ly, 1.0)
                };
                let loops = sample_network_loops(net_ref);
                if loops.is_empty() {
                    return self.local_bounds.contains_point(lx, ly);
                }
                let stroke_tol_net = (stroke_pad.max(4.0)) / scale_avg.max(1e-3);
                if stroke_pad > 0.0
                    && loops
                        .iter()
                        .any(|(poly, closed)| point_near_polyline(px_n, py_n, poly, *closed, stroke_tol_net))
                {
                    return true;
                }
                if !has_fill {
                    // Open/stroke-only path: izinkan klik dekat tepi dengan toleransi minimal
                    return loops
                        .iter()
                        .any(|(poly, closed)| point_near_polyline(px_n, py_n, poly, *closed, stroke_tol_net));
                }
                let closed_loops: Vec<&[[f32; 2]]> = loops
                    .iter()
                    .filter(|(_, closed)| *closed)
                    .map(|(poly, _)| poly.as_slice())
                    .collect();
                if closed_loops.is_empty() {
                    return loops
                        .iter()
                        .any(|(poly, closed)| point_near_polyline(px_n, py_n, poly, *closed, stroke_tol_net));
                }
                match fill_rule {
                    crate::content::FillRule::EvenOdd => {
                        let mut inside = false;
                        for poly in &closed_loops {
                            if point_in_poly_even_odd(px_n, py_n, poly) {
                                inside = !inside;
                            }
                        }
                        inside
                    }
                    crate::content::FillRule::NonZero => {
                        let mut winding = 0i32;
                        for poly in &closed_loops {
                            winding += poly_winding_number(px_n, py_n, poly);
                        }
                        winding != 0
                    }
                }
            }
            _ => self.local_bounds.contains_point(lx, ly),
        }
    }
}

impl RenderPlan {
    /// Item visual teratas yang terkena titik `(px, py)` (mengabaikan container `Empty`).
    pub fn hit_test(&self, px: f32, py: f32) -> Option<&RenderItem> {
        self.items
            .iter()
            .rev()
            .find(|item| !matches!(item.content, ResolvedContent::Empty) && item.hit_test_point(px, py))
    }

    /// Seluruh item yang terkena titik `(px, py)` terurut dari teratas ke terbawah.
    pub fn hit_test_all(&self, px: f32, py: f32) -> Vec<&RenderItem> {
        self.items
            .iter()
            .rev()
            .filter(|item| item.hit_test_point(px, py))
            .collect()
    }

    /// Seluruh item yang beririsan dengan kotak marquee `rect`.
    pub fn items_in_rect(&self, rect: &Rect2D) -> Vec<&RenderItem> {
        self.items
            .iter()
            .filter(|item| !item.locked && item.world_bounds.intersects(rect))
            .collect()
    }

    /// Mencari `RenderItem` berdasarkan `node_id`.
    pub fn find_item(&self, node_id: Uuid) -> Option<&RenderItem> {
        self.items.iter().find(|item| item.node_id == node_id)
    }

    /// Menghitung AABB gabungan untuk kumpulan node terseleksi (multi-select gizmo).
    pub fn selection_bounds(&self, ids: &[Uuid]) -> Option<Rect2D> {
        let mut acc: Option<Rect2D> = None;
        for item in &self.items {
            if ids.contains(&item.node_id) {
                acc = Some(match acc {
                    Some(cur) => cur.union(&item.world_bounds),
                    None => item.world_bounds,
                });
            }
        }
        acc
    }
}

fn point_to_segment_dist_sq(px: f32, py: f32, x1: f32, y1: f32, x2: f32, y2: f32) -> f32 {
    let dx = x2 - x1;
    let dy = y2 - y1;
    let len_sq = dx * dx + dy * dy;
    if len_sq <= 1e-6 {
        let ex = px - x1;
        let ey = py - y1;
        return ex * ex + ey * ey;
    }
    let t = (((px - x1) * dx + (py - y1) * dy) / len_sq).clamp(0.0, 1.0);
    let proj_x = x1 + t * dx;
    let proj_y = y1 + t * dy;
    let ex = px - proj_x;
    let ey = py - proj_y;
    ex * ex + ey * ey
}


fn point_in_rounded_rect(x: f32, y: f32, rect: Rect2D, radii: [f32; 4]) -> bool {
    let w = rect.width();
    let h = rect.height();
    if w <= 0.0 || h <= 0.0 {
        return false;
    }
    let cx = rect.min_x + w * 0.5;
    let cy = rect.min_y + h * 0.5;
    let px = x - cx;
    let py = y - cy;
    // Pilih radius sesuai kuadran: [TL, TR, BR, BL]
    let r_raw = if px >= 0.0 {
        if py >= 0.0 { radii[2] } else { radii[1] }
    } else if py >= 0.0 {
        radii[3]
    } else {
        radii[0]
    };
    let r = r_raw.max(0.0).min(w * 0.5).min(h * 0.5);
    let qx = px.abs() - (w * 0.5 - r);
    let qy = py.abs() - (h * 0.5 - r);
    let outside = qx.max(0.0).hypot(qy.max(0.0));
    let inside = qx.max(qy).min(0.0);
    outside + inside - r <= 0.0
}

fn sample_polygon_points(bounds: Rect2D, sides: u32, inner_radius: Option<f32>) -> Vec<[f32; 2]> {
    let n = sides.max(3) as usize;
    let rx = bounds.width() * 0.5;
    let ry = bounds.height() * 0.5;
    let cx = bounds.min_x + rx;
    let cy = bounds.min_y + ry;
    if let Some(ir) = inner_radius {
        let ir = ir.clamp(0.05, 0.99);
        let total = n * 2;
        let mut pts = Vec::with_capacity(total);
        for i in 0..total {
            let ang = -std::f32::consts::FRAC_PI_2 + (i as f32) * std::f32::consts::TAU / (total as f32);
            let scale = if i % 2 == 0 { 1.0 } else { ir };
            pts.push([cx + ang.cos() * rx * scale, cy + ang.sin() * ry * scale]);
        }
        pts
    } else {
        let mut pts = Vec::with_capacity(n);
        for i in 0..n {
            let ang = -std::f32::consts::FRAC_PI_2 + (i as f32) * std::f32::consts::TAU / (n as f32);
            pts.push([cx + ang.cos() * rx, cy + ang.sin() * ry]);
        }
        pts
    }
}

fn sample_network_loops(net: &crate::vector_network::VectorNetwork) -> Vec<(Vec<[f32; 2]>, bool)> {
    let mut used = vec![false; net.segments.len()];
    let mut adj: Vec<Vec<(usize, bool)>> = vec![Vec::new(); net.vertices.len()];
    for (si, seg) in net.segments.iter().enumerate() {
        if seg.start < adj.len() {
            adj[seg.start].push((si, true));
        }
        if seg.end < adj.len() {
            adj[seg.end].push((si, false));
        }
    }

    let mut out = Vec::new();
    for start_si in 0..net.segments.len() {
        if used[start_si] {
            continue;
        }
        let start_v = net.segments[start_si].start;
        let mut cur_si = start_si;
        let mut cur_fwd = true;
        let mut poly: Vec<[f32; 2]> = Vec::new();
        let mut closed = false;
        let mut guard = 0usize;

        while !used[cur_si] && guard <= net.segments.len() + 2 {
            guard += 1;
            used[cur_si] = true;
            let seg = net.segments[cur_si];
            let (Some(vs), Some(ve)) = (net.vertices.get(seg.start), net.vertices.get(seg.end)) else {
                break;
            };
            let p0 = [vs.x, vs.y];
            let c1 = [vs.x + seg.tangent_start.x, vs.y + seg.tangent_start.y];
            let c2 = [ve.x + seg.tangent_end.x, ve.y + seg.tangent_end.y];
            let p3 = [ve.x, ve.y];
            let straight = seg.tangent_start.x.hypot(seg.tangent_start.y) < 1e-3
                && seg.tangent_end.x.hypot(seg.tangent_end.y) < 1e-3;
            let steps = if straight { 1 } else { 14 };
            for k in 0..steps {
                let t = k as f32 / steps as f32;
                let (a, b, c, d) = if cur_fwd { (p0, c1, c2, p3) } else { (p3, c2, c1, p0) };
                let u = 1.0 - t;
                let x = u * u * u * a[0] + 3.0 * u * u * t * b[0] + 3.0 * u * t * t * c[0] + t * t * t * d[0];
                let y = u * u * u * a[1] + 3.0 * u * u * t * b[1] + 3.0 * u * t * t * c[1] + t * t * t * d[1];
                poly.push([x, y]);
            }
            let next_v = if cur_fwd { seg.end } else { seg.start };
            if next_v == start_v {
                closed = true;
                break;
            }
            let next_edge = adj
                .get(next_v)
                .and_then(|list| list.iter().copied().find(|&(si, _)| !used[si]));
            match next_edge {
                Some((nsi, nfwd)) => {
                    cur_si = nsi;
                    cur_fwd = nfwd;
                }
                None => {
                    let last = if cur_fwd { p3 } else { p0 };
                    poly.push(last);
                    break;
                }
            }
        }
        if poly.len() >= 2 {
            out.push((poly, closed));
        }
    }
    out
}

fn point_in_poly_even_odd(px: f32, py: f32, poly: &[[f32; 2]]) -> bool {
    let n = poly.len();
    if n < 3 {
        return false;
    }
    let mut inside = false;
    let mut j = n - 1;
    for i in 0..n {
        let [xi, yi] = poly[i];
        let [xj, yj] = poly[j];
        let hit = ((yi > py) != (yj > py))
            && (px < (xj - xi) * (py - yi) / (yj - yi + 1e-12) + xi);
        if hit {
            inside = !inside;
        }
        j = i;
    }
    inside
}

fn poly_winding_number(px: f32, py: f32, poly: &[[f32; 2]]) -> i32 {
    let n = poly.len();
    if n < 3 {
        return 0;
    }
    let mut wn = 0i32;
    for i in 0..n {
        let [x1, y1] = poly[i];
        let [x2, y2] = poly[(i + 1) % n];
        if y1 <= py {
            if y2 > py && (x2 - x1) * (py - y1) - (px - x1) * (y2 - y1) > 0.0 {
                wn += 1;
            }
        } else if y2 <= py && (x2 - x1) * (py - y1) - (px - x1) * (y2 - y1) < 0.0 {
            wn -= 1;
        }
    }
    wn
}

fn point_near_polyline(px: f32, py: f32, poly: &[[f32; 2]], closed: bool, tol: f32) -> bool {
    let n = poly.len();
    if n < 2 {
        return false;
    }
    let tol_sq = tol * tol;
    let edge_count = if closed { n } else { n - 1 };
    for i in 0..edge_count {
        let [x1, y1] = poly[i];
        let [x2, y2] = poly[(i + 1) % n];
        if point_to_segment_dist_sq(px, py, x1, y1, x2, y2) <= tol_sq {
            return true;
        }
    }
    false
}

#[cfg(test)]
mod hit_test_tests {
    use super::*;
    use crate::content::FillRule;
    use crate::primitives::Vec2;
    use crate::anim::EvalAnimation;
    use crate::render::types::ResolvedStyle;
    use crate::primitives::CornerSpec;
    use crate::style::{BlendMode, Paint};
    use crate::vector_network::VectorNetwork;

    fn make_item(content: ResolvedContent, w: f32, h: f32, corners: [f32; 4]) -> RenderItem {
        let style = ResolvedStyle {
            opacity: 1.0,
            blend_mode: BlendMode::Normal,
            fills: vec![Paint::solid("#FF0000")],
            strokes: Vec::new(),
            shadows: Vec::new(),
            corners: CornerSpec {
                radius: corners,
                smoothing: 0.0,
            },
            clip_content: false,
            crop: None,
            warp: None,
        };
        RenderItem {
            node_id: Uuid::nil(),
            parent_id: None,
            role: None,
            name: "test".to_string(),
            locked: false,
            local_time: 0.0,
            duration: 1.0,
            z_index: 0,
            world_matrix: [1.0, 0.0, 0.0, 1.0, 0.0, 0.0],
            local_bounds: Rect2D::from_size(w, h),
            world_bounds: Rect2D::from_size(w, h),
            world_pos: Vec2::new(w * 0.5, h * 0.5),
            scale: Vec2::new(1.0, 1.0),
            rotation: 0.0,
            skew: Vec2::ZERO,
            anchor: Vec2::new(0.5, 0.5),
            opacity: 1.0,
            style,
            masks: Vec::new(),
            effects: Vec::new(),
            anim: EvalAnimation::default(),
            content,
        }
    }

    #[test]
    fn rounded_rect_and_ellipse_reject_corner_box_hits() {
        let rr = make_item(ResolvedContent::Shape(ResolvedShapeGeometry::Rect), 100.0, 100.0, [30.0; 4]);
        assert!(rr.hit_test_point(50.0, 50.0));
        assert!(!rr.hit_test_point(2.0, 2.0), "Outside rounded corner must miss");

        let el = make_item(ResolvedContent::Shape(ResolvedShapeGeometry::Ellipse), 100.0, 100.0, [0.0; 4]);
        assert!(el.hit_test_point(50.0, 50.0));
        assert!(!el.hit_test_point(5.0, 5.0), "Corner outside circle must miss");
    }

    #[test]
    fn path_with_hole_respects_fill_rule_and_rejects_empty_box_area() {
        let mut net = VectorNetwork::new();
        let o0 = net.add_vertex(0.0, 0.0, 0.0);
        let o1 = net.add_vertex(100.0, 0.0, 0.0);
        let o2 = net.add_vertex(100.0, 100.0, 0.0);
        let o3 = net.add_vertex(0.0, 100.0, 0.0);
        net.add_segment(o0, o1, Vec2::ZERO, Vec2::ZERO);
        net.add_segment(o1, o2, Vec2::ZERO, Vec2::ZERO);
        net.add_segment(o2, o3, Vec2::ZERO, Vec2::ZERO);
        net.add_segment(o3, o0, Vec2::ZERO, Vec2::ZERO);
        let i0 = net.add_vertex(30.0, 30.0, 0.0);
        let i1 = net.add_vertex(70.0, 30.0, 0.0);
        let i2 = net.add_vertex(70.0, 70.0, 0.0);
        let i3 = net.add_vertex(30.0, 70.0, 0.0);
        net.add_segment(i0, i1, Vec2::ZERO, Vec2::ZERO);
        net.add_segment(i1, i2, Vec2::ZERO, Vec2::ZERO);
        net.add_segment(i2, i3, Vec2::ZERO, Vec2::ZERO);
        net.add_segment(i3, i0, Vec2::ZERO, Vec2::ZERO);

        let path_item = make_item(
            ResolvedContent::Shape(ResolvedShapeGeometry::Path {
                d: String::new(),
                view_box: Some([0.0, 0.0, 100.0, 100.0]),
                trim_start: 0.0,
                trim_end: 1.0,
                trim_offset: 0.0,
                fill_rule: FillRule::EvenOdd,
                network: Some(net),
            }),
            100.0,
            100.0,
            [0.0; 4],
        );
        assert!(path_item.hit_test_point(10.0, 10.0), "Solid border must hit");
        assert!(!path_item.hit_test_point(50.0, 50.0), "Cutout hole must miss");
    }
}
