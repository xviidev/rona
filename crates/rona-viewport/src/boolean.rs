//! Mesin **Boolean** multi-layer untuk `rona-viewport` berbasis [`i_curve`] (kernel topologi
//! integer-grid `i_overlay` + rekonstruksi kurva Bézier eksak).
//!
//! Mendukung:
//! - `Unite`: gabungkan semua shape menjadi satu siluet utuh.
//! - `Subtract`: kurangi shape terbawah (`operands[0]`) dengan semua shape di atasnya.
//! - `Intersect`: ambil irisan semua shape.
//! - `Exclude`: XOR — area tumpang tindih menjadi lubang (*hole*) dengan winding konsisten.
//! - `Divide`: pecah seluruh area perpotongan menjadi beberapa `VectorNetwork` terpisah.
//!
//! Semua kurva Bézier kubik asli tetap dipertahankan mulus (tidak di-flatten menjadi poligon).

use i_curve::{
    CurveBuilder, CurveResourceOverlayExt, FillRule as ICurveFillRule, FloatCurveSegment,
    FloatCurveShape, OverlayRule,
};
use serde::{Deserialize, Serialize};

use rona_core::content::FillRule;
use rona_core::primitives::Vec2;
use rona_core::vector_network::{VectorNetwork, VectorSegment, VectorVertex};

/// Operasi boolean bergaya Adobe Illustrator / Figma.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BooleanOp {
    /// Gabungkan seluruh shape menjadi satu kontur luar.
    Unite,
    /// Kurangi shape paling bawah (`operands[0]`) dengan semua shape di atasnya (`operands[1..]`).
    Subtract,
    /// Ambil hanya area irisan tempat seluruh shape bertumpuk.
    Intersect,
    /// XOR: area dengan jumlah tumpukan genap menjadi lubang (*hole*).
    Exclude,
    /// Pecah seluruh area menjadi potongan-potongan `VectorNetwork` terpisah.
    Divide,
}

// Menjalankan operasi Boolean pada daftar `operands` (sudah dalam koordinat world bersama,
// terurut dari paling bawah `0` ke paling atas `n-1`).
//
// Mengembalikan `Vec<VectorNetwork>`:
// - Untuk `Unite`, `Subtract`, `Intersect`, `Exclude`: 0 atau 1 `VectorNetwork` gabungan.
// - Untuk `Divide`: 1 `VectorNetwork` per potongan face tertutup (termasuk bentuk berlubang).

/// Mengonversi [`vello::kurbo::BezPath`] secara eksak menjadi [`VectorNetwork`]
/// (mempertahankan segmen garis & kurva Bézier kubik, serta menaikkan kurva kuadratik ke kubik).
pub fn bezpath_to_vector_network(path: &vello::kurbo::BezPath) -> VectorNetwork {
    use vello::kurbo::PathEl;

    const EPS_SQ: f32 = 1e-4;
    let dist_sq = |a: Vec2, b: Vec2| -> f32 {
        let dx = a.x - b.x;
        let dy = a.y - b.y;
        dx * dx + dy * dy
    };
    let close_if_coincident = |net: &mut VectorNetwork,
                               cur: &mut Option<(usize, Vec2)>,
                               subpath_start: Option<(usize, Vec2)>| {
        if let (Some((from_idx, p0v)), Some((start_idx, start_pt))) = (*cur, subpath_start) {
            if from_idx != start_idx && dist_sq(p0v, start_pt) <= EPS_SQ {
                if let Some(last_seg) = net.segments.last_mut() {
                    if last_seg.end == from_idx {
                        last_seg.end = start_idx;
                        if from_idx + 1 == net.vertices.len() {
                            net.vertices.pop();
                        }
                    }
                }
                *cur = Some((start_idx, start_pt));
            }
        }
    };

    let mut net = VectorNetwork::new();
    let mut subpath_start: Option<(usize, Vec2)> = None;
    let mut cur: Option<(usize, Vec2)> = None;

    for el in path.elements() {
        match *el {
            PathEl::MoveTo(p) => {
                close_if_coincident(&mut net, &mut cur, subpath_start);
                let pt = Vec2::new(p.x as f32, p.y as f32);
                let idx = net.add_vertex(pt.x, pt.y, 0.0);
                subpath_start = Some((idx, pt));
                cur = Some((idx, pt));
            }
            PathEl::LineTo(p) => {
                let pt = Vec2::new(p.x as f32, p.y as f32);
                let Some((from_idx, p0v)) = cur else {
                    let idx = net.add_vertex(pt.x, pt.y, 0.0);
                    subpath_start = Some((idx, pt));
                    cur = Some((idx, pt));
                    continue;
                };
                if dist_sq(p0v, pt) <= EPS_SQ {
                    continue;
                }
                let to_idx = net.add_vertex(pt.x, pt.y, 0.0);
                net.add_segment(from_idx, to_idx, Vec2::ZERO, Vec2::ZERO);
                cur = Some((to_idx, pt));
            }
            PathEl::QuadTo(q1, p2) => {
                let p2v = Vec2::new(p2.x as f32, p2.y as f32);
                let Some((from_idx, p0v)) = cur else {
                    let idx = net.add_vertex(p2v.x, p2v.y, 0.0);
                    subpath_start = Some((idx, p2v));
                    cur = Some((idx, p2v));
                    continue;
                };
                let q1v = Vec2::new(q1.x as f32, q1.y as f32);
                if dist_sq(p0v, p2v) <= EPS_SQ && dist_sq(p0v, q1v) <= EPS_SQ {
                    continue;
                }
                let c1 = Vec2::new(
                    p0v.x + (2.0 / 3.0) * (q1v.x - p0v.x),
                    p0v.y + (2.0 / 3.0) * (q1v.y - p0v.y),
                );
                let c2 = Vec2::new(
                    p2v.x + (2.0 / 3.0) * (q1v.x - p2v.x),
                    p2v.y + (2.0 / 3.0) * (q1v.y - p2v.y),
                );
                let to_idx = net.add_vertex(p2v.x, p2v.y, 0.0);
                net.add_segment(
                    from_idx,
                    to_idx,
                    Vec2::new(c1.x - p0v.x, c1.y - p0v.y),
                    Vec2::new(c2.x - p2v.x, c2.y - p2v.y),
                );
                cur = Some((to_idx, p2v));
            }
            PathEl::CurveTo(c1, c2, p3) => {
                let p3v = Vec2::new(p3.x as f32, p3.y as f32);
                let Some((from_idx, p0v)) = cur else {
                    let idx = net.add_vertex(p3v.x, p3v.y, 0.0);
                    subpath_start = Some((idx, p3v));
                    cur = Some((idx, p3v));
                    continue;
                };
                let c1v = Vec2::new(c1.x as f32, c1.y as f32);
                let c2v = Vec2::new(c2.x as f32, c2.y as f32);
                if dist_sq(p0v, p3v) <= EPS_SQ
                    && dist_sq(p0v, c1v) <= EPS_SQ
                    && dist_sq(p0v, c2v) <= EPS_SQ
                {
                    continue;
                }
                let to_idx = net.add_vertex(p3v.x, p3v.y, 0.0);
                net.add_segment(
                    from_idx,
                    to_idx,
                    Vec2::new(c1v.x - p0v.x, c1v.y - p0v.y),
                    Vec2::new(c2v.x - p3v.x, c2v.y - p3v.y),
                );
                cur = Some((to_idx, p3v));
            }
            PathEl::ClosePath => {
                if let (Some((from_idx, p0v)), Some((start_idx, start_pt))) = (cur, subpath_start) {
                    if from_idx != start_idx {
                        if dist_sq(p0v, start_pt) > EPS_SQ {
                            net.add_segment(from_idx, start_idx, Vec2::ZERO, Vec2::ZERO);
                            cur = Some((start_idx, start_pt));
                        } else {
                            close_if_coincident(&mut net, &mut cur, subpath_start);
                        }
                    }
                }
            }
        }
    }
    close_if_coincident(&mut net, &mut cur, subpath_start);
    net
}

/// Mengekstrak geometri efektif `RenderItem` dalam koordinat world sebagai [`VectorNetwork`]
/// melalui Single Source of Truth `rona_render::build_item_local_bezpath` (mencakup `Style.warp`,
/// `corner_radius`, `corner_smoothing`, `polygon.corner_rounding`, dan fillet `VectorNetwork`).
pub fn render_item_to_world_network(item: &rona_core::RenderItem) -> Option<VectorNetwork> {
    let mut bez = rona_render::build_item_local_bezpath(item)?;
    let wm = item.world_matrix;
    bez.apply_affine(vello::kurbo::Affine::new([
        wm[0] as f64,
        wm[1] as f64,
        wm[2] as f64,
        wm[3] as f64,
        wm[4] as f64,
        wm[5] as f64,
    ]));
    let net = bezpath_to_vector_network(&bez);
    if net.segments.is_empty() {
        None
    } else {
        Some(net)
    }
}

pub fn run_boolean(operands: &[VectorNetwork], op: BooleanOp) -> Vec<VectorNetwork> {
    if operands.is_empty() {
        return Vec::new();
    }
    if operands.len() == 1 {
        return vec![operands[0].clone()];
    }

    let shapes: Vec<FloatCurveShape<[f32; 2]>> = operands
        .iter()
        .filter_map(vector_network_to_curve_shape)
        .collect();

    if shapes.is_empty() {
        return Vec::new();
    }
    if shapes.len() == 1 {
        let mut net = curve_shapes_to_vector_network(&shapes);
        simplify_collinear_vertices(&mut net);
        return if net.segments.is_empty() {
            Vec::new()
        } else {
            vec![net]
        };
    }

    if op == BooleanOp::Divide {
        return run_divide_icurve(&shapes);
    }

    let rule = match op {
        BooleanOp::Unite => OverlayRule::Union,
        BooleanOp::Subtract => OverlayRule::Difference,
        BooleanOp::Intersect => OverlayRule::Intersect,
        BooleanOp::Exclude => OverlayRule::Xor,
        BooleanOp::Divide => unreachable!(),
    };

    let mut acc: Vec<FloatCurveShape<[f32; 2]>> = vec![shapes[0].clone()];
    for next in &shapes[1..] {
        if acc.is_empty() && matches!(op, BooleanOp::Subtract | BooleanOp::Intersect) {
            break;
        }
        acc = acc.overlay(next, rule, ICurveFillRule::NonZero);
    }

    if acc.is_empty() {
        return Vec::new();
    }

    let mut result = curve_shapes_to_vector_network(&acc);
    simplify_collinear_vertices(&mut result);
    if result.segments.is_empty() {
        Vec::new()
    } else {
        vec![result]
    }
}

/// Memecah semua shape menjadi potongan-potongan non-overlapping yang eksak via `i_curve`
/// (mempertahankan kurva Bézier mulus sekaligus lubang/hole pada potongan luar).
fn run_divide_icurve(shapes: &[FloatCurveShape<[f32; 2]>]) -> Vec<VectorNetwork> {
    let mut pieces: Vec<FloatCurveShape<[f32; 2]>> = vec![shapes[0].clone()];
    let mut union_so_far: Vec<FloatCurveShape<[f32; 2]>> = vec![shapes[0].clone()];

    for next in &shapes[1..] {
        let mut next_pieces: Vec<FloatCurveShape<[f32; 2]>> = Vec::new();
        for piece in &pieces {
            let only_piece = piece.overlay(next, OverlayRule::Difference, ICurveFillRule::NonZero);
            let both = piece.overlay(next, OverlayRule::Intersect, ICurveFillRule::NonZero);
            next_pieces.extend(only_piece);
            next_pieces.extend(both);
        }
        let only_next = next.overlay(
            &union_so_far,
            OverlayRule::Difference,
            ICurveFillRule::NonZero,
        );
        next_pieces.extend(only_next);
        union_so_far = union_so_far.overlay(next, OverlayRule::Union, ICurveFillRule::NonZero);
        pieces = next_pieces;
    }

    pieces
        .into_iter()
        .filter_map(|shape| {
            let mut net = curve_shapes_to_vector_network(&[shape]);
            simplify_collinear_vertices(&mut net);
            if net.segments.is_empty() {
                None
            } else {
                Some(net)
            }
        })
        .collect()
}

/// Memanggang (*bake*) `corner_radius > 0` pada setiap vertex sudut lurus menjadi busur
/// kurva Bézier kubik mulus (`kappa = 4/3 * tan(theta/4)`), sehingga seluruh operasi Boolean
/// (`Unite`, `Subtract`, `Intersect`, `Exclude`, `Divide`) maupun Shape Builder menghormati border radius.
fn bake_corner_radii(net: &VectorNetwork) -> VectorNetwork {
    if !net.vertices.iter().any(|v| v.corner_radius > 1e-3) {
        return net.clone();
    }

    let mut used = vec![false; net.segments.len()];
    let mut adj: Vec<Vec<(usize, bool)>> = vec![Vec::new(); net.vertices.len()];
    for (si, s) in net.segments.iter().enumerate() {
        if s.start < adj.len() {
            adj[s.start].push((si, true));
        }
        if s.end < adj.len() {
            adj[s.end].push((si, false));
        }
    }

    let mut out = VectorNetwork::new();

    for start_si in 0..net.segments.len() {
        if used[start_si] {
            continue;
        }
        let start_v = net.segments[start_si].start;
        let mut cur_si = start_si;
        let mut cur_fwd = true;
        let mut loop_verts: Vec<usize> = Vec::new();
        let mut loop_segs: Vec<(Vec2, Vec2, Vec2, Vec2, bool)> = Vec::new();
        let mut closed = false;
        let mut guard = 0usize;

        while !used[cur_si] && guard <= net.segments.len() + 2 {
            guard += 1;
            used[cur_si] = true;
            let s = net.segments[cur_si];
            let Some((p0, c1, c2, p3)) = seg_cubic(net, s) else {
                break;
            };
            let straight = is_straight_seg(s);
            let v_from = if cur_fwd { s.start } else { s.end };
            loop_verts.push(v_from);
            if cur_fwd {
                loop_segs.push((p0, c1, c2, p3, straight));
            } else {
                loop_segs.push((p3, c2, c1, p0, straight));
            }
            let next_v = if cur_fwd { s.end } else { s.start };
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
                None => break,
            }
        }

        if !closed || loop_segs.len() < 3 {
            // Salin apa adanya untuk path terbuka / sangat pendek
            let mut v_map = vec![None; net.vertices.len()];
            for (k, &(p0, c1, c2, p3, straight)) in loop_segs.iter().enumerate() {
                let vi = loop_verts[k];
                let a = *v_map[vi].get_or_insert_with(|| out.add_vertex(p0.x, p0.y, 0.0));
                let b = out.add_vertex(p3.x, p3.y, 0.0);
                if straight {
                    out.add_segment(a, b, Vec2::ZERO, Vec2::ZERO);
                } else {
                    out.add_segment(a, b, Vec2::new(c1.x - p0.x, c1.y - p0.y), Vec2::new(c2.x - p3.x, c2.y - p3.y));
                }
            }
            continue;
        }

        let n = loop_segs.len();
        // Untuk setiap vertex sudut lurus dengan corner_radius > 0, hitung titik masuk & keluar busur
        #[derive(Clone, Copy)]
        struct CornerArc {
            in_pt: Vec2,
            out_pt: Vec2,
            c1: Vec2,
            c2: Vec2,
        }
        let mut corners: Vec<Option<CornerArc>> = vec![None; n];

        for i in 0..n {
            let vi = loop_verts[i];
            let r_req = net.vertices[vi].corner_radius;
            if r_req <= 1e-3 {
                continue;
            }
            let prev_idx = (i + n - 1) % n;
            let (p_prev, _, _, p_curr, prev_straight) = loop_segs[prev_idx];
            let (p_curr2, _, _, p_next, next_straight) = loop_segs[i];
            if !prev_straight || !next_straight {
                continue;
            }
            let p = Vec2::new(0.5 * (p_curr.x + p_curr2.x), 0.5 * (p_curr.y + p_curr2.y));
            let v_in = Vec2::new(p_prev.x - p.x, p_prev.y - p.y);
            let v_out = Vec2::new(p_next.x - p.x, p_next.y - p.y);
            let l_in = v_in.x.hypot(v_in.y);
            let l_out = v_out.x.hypot(v_out.y);
            if l_in < 1e-3 || l_out < 1e-3 {
                continue;
            }
            let u_in = Vec2::new(v_in.x / l_in, v_in.y / l_in);
            let u_out = Vec2::new(v_out.x / l_out, v_out.y / l_out);
            let dot = (u_in.x * u_out.x + u_in.y * u_out.y).clamp(-0.9999, 0.9999);
            let alpha = dot.acos(); // sudut dalam di sudut p
            if alpha <= 0.05 || alpha >= std::f32::consts::PI - 0.05 {
                continue;
            }
            let half_alpha = 0.5 * alpha;
            let tan_half = half_alpha.tan();
            if tan_half <= 1e-4 {
                continue;
            }
            let max_d = 0.499 * l_in.min(l_out);
            let d = (r_req / tan_half).min(max_d);
            let r_eff = d * tan_half;
            if r_eff <= 1e-3 {
                continue;
            }
            // Sudut belok busur = PI - alpha
            let sweep = std::f32::consts::PI - alpha;
            let handle_len = (4.0 / 3.0) * (sweep * 0.25).tan() * r_eff;

            let in_pt = Vec2::new(p.x + u_in.x * d, p.y + u_in.y * d);
            let out_pt = Vec2::new(p.x + u_out.x * d, p.y + u_out.y * d);
            let c1 = Vec2::new(in_pt.x - u_in.x * handle_len, in_pt.y - u_in.y * handle_len);
            let c2 = Vec2::new(out_pt.x - u_out.x * handle_len, out_pt.y - u_out.y * handle_len);
            corners[i] = Some(CornerArc { in_pt, out_pt, c1, c2 });
        }

        // Bangun kembali kontur tertutup dengan segmen lurus yang dipendekkan + busur Bézier kubik
        let mut entry_v: Vec<usize> = vec![0; n];
        let mut exit_v: Vec<usize> = vec![0; n];
        for i in 0..n {
            if let Some(ca) = &corners[i] {
                entry_v[i] = out.add_vertex(ca.in_pt.x, ca.in_pt.y, 0.0);
                exit_v[i] = out.add_vertex(ca.out_pt.x, ca.out_pt.y, 0.0);
                out.add_segment(
                    entry_v[i],
                    exit_v[i],
                    Vec2::new(ca.c1.x - ca.in_pt.x, ca.c1.y - ca.in_pt.y),
                    Vec2::new(ca.c2.x - ca.out_pt.x, ca.c2.y - ca.out_pt.y),
                );
            } else {
                let p = loop_segs[i].0;
                let idx = out.add_vertex(p.x, p.y, 0.0);
                entry_v[i] = idx;
                exit_v[i] = idx;
            }
        }
        for i in 0..n {
            let next_i = (i + 1) % n;
            let a = exit_v[i];
            let b = entry_v[next_i];
            let pa = out.vertices[a].pos();
            let pb = out.vertices[b].pos();
            if (pb.x - pa.x).hypot(pb.y - pa.y) < 1e-4 {
                continue;
            }
            let (p0, c1, c2, p3, straight) = loop_segs[i];
            if straight {
                out.add_segment(a, b, Vec2::ZERO, Vec2::ZERO);
            } else {
                out.add_segment(
                    a,
                    b,
                    Vec2::new(c1.x - p0.x, c1.y - p0.y),
                    Vec2::new(c2.x - p3.x, c2.y - p3.y),
                );
            }
        }
    }

    out
}

/// Mengonversi seluruh kontur tertutup pada `VectorNetwork` ke `FloatCurveShape<[f32; 2]>`.
fn vector_network_to_curve_shape(net: &VectorNetwork) -> Option<FloatCurveShape<[f32; 2]>> {
    if net.segments.is_empty() || net.vertices.is_empty() {
        return None;
    }
    let baked = bake_corner_radii(net);
    let net = &baked;

    let mut used = vec![false; net.segments.len()];
    let mut adj: Vec<Vec<(usize, bool)>> = vec![Vec::new(); net.vertices.len()];
    for (si, s) in net.segments.iter().enumerate() {
        if s.start < adj.len() {
            adj[s.start].push((si, true));
        }
        if s.end < adj.len() {
            adj[s.end].push((si, false));
        }
    }

    let mut builder = CurveBuilder::<[f32; 2]>::new();
    let mut contour_count = 0usize;

    for start_si in 0..net.segments.len() {
        if used[start_si] {
            continue;
        }

        let start_v = net.segments[start_si].start;
        let mut cur_si = start_si;
        let mut cur_fwd = true;
        let mut edges: Vec<(Vec2, Vec2, Vec2, Vec2, bool)> = Vec::new();
        let mut closed = false;
        let mut guard = 0usize;

        while !used[cur_si] && guard <= net.segments.len() + 2 {
            guard += 1;
            used[cur_si] = true;
            let s = net.segments[cur_si];
            let Some((p0, c1, c2, p3)) = seg_cubic(net, s) else {
                break;
            };
            let straight = is_straight_seg(s);
            if cur_fwd {
                edges.push((p0, c1, c2, p3, straight));
            } else {
                edges.push((p3, c2, c1, p0, straight));
            }
            let next_v = if cur_fwd { s.end } else { s.start };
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
                None => break,
            }
        }

        if !closed || edges.is_empty() {
            continue;
        }

        // Validasi semua koordinat finite sebelum diserahkan ke CurveBuilder
        let all_finite = edges.iter().all(|(p0, c1, c2, p3, _)| {
            p0.x.is_finite()
                && p0.y.is_finite()
                && c1.x.is_finite()
                && c1.y.is_finite()
                && c2.x.is_finite()
                && c2.y.is_finite()
                && p3.x.is_finite()
                && p3.y.is_finite()
        });
        if !all_finite {
            continue;
        }

        let first_pt = edges[0].0;
        if builder.move_to([first_pt.x, first_pt.y]).is_err() {
            continue;
        }
        let mut contour_ok = true;
        for &(p0, c1, c2, p3, straight) in &edges {
            // Lewati segmen nol-panjang pada garis lurus
            if straight && (p3.x - p0.x).hypot(p3.y - p0.y) < 1e-6 {
                continue;
            }
            let res = if straight {
                builder.line_to([p3.x, p3.y])
            } else {
                builder.cubic_to([c1.x, c1.y], [c2.x, c2.y], [p3.x, p3.y])
            };
            if res.is_err() {
                contour_ok = false;
                break;
            }
        }
        if contour_ok && builder.close_contour().is_ok() {
            contour_count += 1;
        }
    }

    if contour_count == 0 {
        return None;
    }

    builder.build().ok()
}

/// Mengonversi hasil `Vec<FloatCurveShape<[f32; 2]>>` dari `i_curve` kembali ke `VectorNetwork`
/// dengan mempertahankan seluruh kurva Bézier kubik eksak (termasuk degree-elevation jika Quad).
fn curve_shapes_to_vector_network(shapes: &[FloatCurveShape<[f32; 2]>]) -> VectorNetwork {
    let mut net = VectorNetwork::new();

    for shape in shapes {
        for contour in shape.contours() {
            let segs = contour.segments();
            if segs.is_empty() {
                continue;
            }
            let start = contour.start();
            let start_idx = net.add_vertex(start[0], start[1], 0.0);
            let mut prev_idx = start_idx;
            let mut prev_pt = start;
            let n = segs.len();

            for (i, seg) in segs.iter().enumerate() {
                let to = seg.end_point();
                let is_closing =
                    i + 1 == n && (to[0] - start[0]).hypot(to[1] - start[1]) <= 1e-3;
                let next_idx = if is_closing {
                    start_idx
                } else {
                    net.add_vertex(to[0], to[1], 0.0)
                };

                match seg {
                    FloatCurveSegment::Line { .. } => {
                        if prev_idx != next_idx {
                            net.add_segment(prev_idx, next_idx, Vec2::ZERO, Vec2::ZERO);
                        }
                    }
                    FloatCurveSegment::Cubic { ctrl0, ctrl1, to } => {
                        let ts = Vec2::new(ctrl0[0] - prev_pt[0], ctrl0[1] - prev_pt[1]);
                        let te = Vec2::new(ctrl1[0] - to[0], ctrl1[1] - to[1]);
                        net.add_segment(prev_idx, next_idx, ts, te);
                    }
                    FloatCurveSegment::Quad { ctrl, to } => {
                        // Degree-elevate Quadratic Bézier (p0, q, p2) -> Cubic Bézier eksak
                        let ts = Vec2::new(
                            (2.0 / 3.0) * (ctrl[0] - prev_pt[0]),
                            (2.0 / 3.0) * (ctrl[1] - prev_pt[1]),
                        );
                        let te = Vec2::new(
                            (2.0 / 3.0) * (ctrl[0] - to[0]),
                            (2.0 / 3.0) * (ctrl[1] - to[1]),
                        );
                        net.add_segment(prev_idx, next_idx, ts, te);
                    }
                    FloatCurveSegment::Arc { .. } => {
                        // Input kita hanya Line/Cubic sehingga Arc tidak diproduksi; fallback aman
                        if prev_idx != next_idx {
                            net.add_segment(prev_idx, next_idx, Vec2::ZERO, Vec2::ZERO);
                        }
                    }
                }

                prev_idx = next_idx;
                prev_pt = to;
            }
        }
    }

    net
}

/// Menggabungkan beberapa `VectorNetwork` (dalam ruang koordinat yang sama) menjadi satu
/// planar arrangement dengan seluruh perpotongan kurva & T-junction dipotong eksak via de Casteljau.
/// Juga dipakai sebagai fondasi **Multi-Layer Shape Builder**.
pub fn build_multi_shape_arrangement(operands: &[VectorNetwork]) -> VectorNetwork {
    const SNAP_EPS: f32 = 0.05;
    let mut combined = VectorNetwork::new();

    // Gabungkan semua vertex & segmen dari tiap operand (dengan snapping vertex berdekatan)
    for raw_op in operands {
        let baked_op = bake_corner_radii(raw_op);
        let op_net = &baked_op;
        let mut v_map: Vec<usize> = Vec::with_capacity(op_net.vertices.len());
        for v in &op_net.vertices {
            let idx = find_or_insert_vertex(&mut combined, v.pos(), v.corner_radius, SNAP_EPS);
            v_map.push(idx);
        }
        for seg in &op_net.segments {
            let (Some(&a), Some(&b)) = (v_map.get(seg.start), v_map.get(seg.end)) else {
                continue;
            };
            if a == b
                && seg.tangent_start.x.hypot(seg.tangent_start.y) < 1e-3
                && seg.tangent_end.x.hypot(seg.tangent_end.y) < 1e-3
            {
                continue;
            }
            combined.add_segment(a, b, seg.tangent_start, seg.tangent_end);
        }
    }

    // 1. Potong semua T-junction (vertex milik satu shape yang menempel di sisi shape lain)
    split_t_junctions(&mut combined, 0.15);

    // 2. Potong semua perpotongan interior antar segmen (garis & kurva Bézier kubik)
    split_all_curve_intersections(&mut combined, SNAP_EPS);

    // 3. Merge vertex yang sangat berdekatan lalu buang segmen duplikat / berimpit
    weld_and_deduplicate(&mut combined, 0.12);

    combined
}

fn find_or_insert_vertex(
    net: &mut VectorNetwork,
    pos: Vec2,
    corner_radius: f32,
    eps: f32,
) -> usize {
    for (i, v) in net.vertices.iter().enumerate() {
        if (v.x - pos.x).hypot(v.y - pos.y) <= eps {
            return i;
        }
    }
    net.add_vertex(pos.x, pos.y, corner_radius)
}

fn seg_cubic(net: &VectorNetwork, seg: VectorSegment) -> Option<(Vec2, Vec2, Vec2, Vec2)> {
    let vs = net.vertices.get(seg.start)?;
    let ve = net.vertices.get(seg.end)?;
    let p0 = vs.pos();
    let c1 = Vec2::new(vs.x + seg.tangent_start.x, vs.y + seg.tangent_start.y);
    let c2 = Vec2::new(ve.x + seg.tangent_end.x, ve.y + seg.tangent_end.y);
    let p3 = ve.pos();
    Some((p0, c1, c2, p3))
}

fn cubic_bbox(p0: Vec2, c1: Vec2, c2: Vec2, p3: Vec2) -> (f32, f32, f32, f32) {
    let min_x = p0.x.min(c1.x).min(c2.x).min(p3.x);
    let max_x = p0.x.max(c1.x).max(c2.x).max(p3.x);
    let min_y = p0.y.min(c1.y).min(c2.y).min(p3.y);
    let max_y = p0.y.max(c1.y).max(c2.y).max(p3.y);
    (min_x, min_y, max_x, max_y)
}

fn bboxes_overlap(a: (f32, f32, f32, f32), b: (f32, f32, f32, f32), pad: f32) -> bool {
    a.0 - pad <= b.2 && a.2 + pad >= b.0 && a.1 - pad <= b.3 && a.3 + pad >= b.1
}

fn eval_cubic(p0: Vec2, c1: Vec2, c2: Vec2, p3: Vec2, t: f32) -> Vec2 {
    let u = 1.0 - t;
    let uu = u * u;
    let tt = t * t;
    let uuu = uu * u;
    let ttt = tt * t;
    Vec2::new(
        uuu * p0.x + 3.0 * uu * t * c1.x + 3.0 * u * tt * c2.x + ttt * p3.x,
        uuu * p0.y + 3.0 * uu * t * c1.y + 3.0 * u * tt * c2.y + ttt * p3.y,
    )
}

fn is_straight_seg(seg: VectorSegment) -> bool {
    seg.tangent_start.x.hypot(seg.tangent_start.y) < 1e-3
        && seg.tangent_end.x.hypot(seg.tangent_end.y) < 1e-3
}

/// Memotong segmen jika ada vertex lain yang menempel pada interior segmen (T-junction).
fn split_t_junctions(net: &mut VectorNetwork, tol: f32) {
    let n_verts = net.vertices.len();
    let n_segs = net.segments.len();
    let mut splits: Vec<Vec<f32>> = vec![Vec::new(); n_segs];

    for si in 0..n_segs {
        let seg = net.segments[si];
        let Some((p0, c1, c2, p3)) = seg_cubic(net, seg) else {
            continue;
        };
        let bb = cubic_bbox(p0, c1, c2, p3);
        let straight = is_straight_seg(seg);

        for (vi, vert) in net.vertices.iter().enumerate().take(n_verts) {
            if vi == seg.start || vi == seg.end {
                continue;
            }
            let vp = vert.pos();
            if vp.x < bb.0 - tol || vp.x > bb.2 + tol || vp.y < bb.1 - tol || vp.y > bb.3 + tol {
                continue;
            }
            if straight {
                let dx = p3.x - p0.x;
                let dy = p3.y - p0.y;
                let len2 = dx * dx + dy * dy;
                if len2 < 1e-6 {
                    continue;
                }
                let t = ((vp.x - p0.x) * dx + (vp.y - p0.y) * dy) / len2;
                if t > 0.002 && t < 0.998 {
                    let proj = Vec2::new(p0.x + dx * t, p0.y + dy * t);
                    if (proj.x - vp.x).hypot(proj.y - vp.y) <= tol {
                        splits[si].push(t);
                    }
                }
            } else {
                // Sampling kasar + refinement bisection untuk mencari titik terdekat pada kurva kubik
                let mut best_t = 0.0_f32;
                let mut best_d = f32::MAX;
                const SAMPLES: usize = 24;
                for k in 0..=SAMPLES {
                    let t = k as f32 / SAMPLES as f32;
                    let pt = eval_cubic(p0, c1, c2, p3, t);
                    let d = (pt.x - vp.x).hypot(pt.y - vp.y);
                    if d < best_d {
                        best_d = d;
                        best_t = t;
                    }
                }
                let mut lo = (best_t - 1.0 / SAMPLES as f32).max(0.0);
                let mut hi = (best_t + 1.0 / SAMPLES as f32).min(1.0);
                for _ in 0..12 {
                    let m1 = lo + (hi - lo) / 3.0;
                    let m2 = hi - (hi - lo) / 3.0;
                    let d1 = {
                        let q = eval_cubic(p0, c1, c2, p3, m1);
                        (q.x - vp.x).hypot(q.y - vp.y)
                    };
                    let d2 = {
                        let q = eval_cubic(p0, c1, c2, p3, m2);
                        (q.x - vp.x).hypot(q.y - vp.y)
                    };
                    if d1 < d2 {
                        hi = m2;
                    } else {
                        lo = m1;
                    }
                }
                let t = 0.5 * (lo + hi);
                if t > 0.002 && t < 0.998 {
                    let q = eval_cubic(p0, c1, c2, p3, t);
                    if (q.x - vp.x).hypot(q.y - vp.y) <= tol {
                        splits[si].push(t);
                    }
                }
            }
        }
    }

    apply_segment_splits(net, splits);
}

/// Mencari seluruh titik perpotongan antar pasangan segmen (garis maupun kurva Bézier kubik)
/// dan memotong segmen secara eksak menggunakan de Casteljau.
fn split_all_curve_intersections(net: &mut VectorNetwork, snap_eps: f32) {
    let n = net.segments.len();
    if n < 2 {
        return;
    }

    let mut splits: Vec<Vec<f32>> = vec![Vec::new(); n];
    let cubics: Vec<Option<(Vec2, Vec2, Vec2, Vec2)>> =
        net.segments.iter().map(|&s| seg_cubic(net, s)).collect();
    let bboxes: Vec<Option<(f32, f32, f32, f32)>> = cubics
        .iter()
        .map(|c| c.map(|(p0, c1, c2, p3)| cubic_bbox(p0, c1, c2, p3)))
        .collect();

    for i in 0..n {
        let (Some(ca), Some(ba)) = (cubics[i], bboxes[i]) else {
            continue;
        };
        let sa = net.segments[i];
        let a_straight = is_straight_seg(sa);

        for j in (i + 1)..n {
            let (Some(cb), Some(bb)) = (cubics[j], bboxes[j]) else {
                continue;
            };
            if !bboxes_overlap(ba, bb, snap_eps) {
                continue;
            }
            let sb = net.segments[j];
            let b_straight = is_straight_seg(sb);

            if a_straight && b_straight {
                if let Some((ta, tb)) = line_line_intersection(ca.0, ca.3, cb.0, cb.3) {
                    if ta > 0.001 && ta < 0.999 {
                        splits[i].push(ta);
                    }
                    if tb > 0.001 && tb < 0.999 {
                        splits[j].push(tb);
                    }
                }
            } else {
                // Sampling polyline + refinement untuk pasangan kurva-kurva / garis-kurva
                let steps_a = if a_straight { 1 } else { 20 };
                let steps_b = if b_straight { 1 } else { 20 };
                let pts_a: Vec<Vec2> = (0..=steps_a)
                    .map(|k| eval_cubic(ca.0, ca.1, ca.2, ca.3, k as f32 / steps_a as f32))
                    .collect();
                let pts_b: Vec<Vec2> = (0..=steps_b)
                    .map(|k| eval_cubic(cb.0, cb.1, cb.2, cb.3, k as f32 / steps_b as f32))
                    .collect();

                for ka in 0..steps_a {
                    let a0 = pts_a[ka];
                    let a1 = pts_a[ka + 1];
                    let ab = (
                        a0.x.min(a1.x),
                        a0.y.min(a1.y),
                        a0.x.max(a1.x),
                        a0.y.max(a1.y),
                    );
                    for kb in 0..steps_b {
                        let b0 = pts_b[kb];
                        let b1 = pts_b[kb + 1];
                        let bb_sub = (
                            b0.x.min(b1.x),
                            b0.y.min(b1.y),
                            b0.x.max(b1.x),
                            b0.y.max(b1.y),
                        );
                        if !bboxes_overlap(ab, bb_sub, 0.05) {
                            continue;
                        }
                        if let Some((la, lb)) = line_line_intersection(a0, a1, b0, b1) {
                            let mut ta = (ka as f32 + la) / steps_a as f32;
                            let mut tb = (kb as f32 + lb) / steps_b as f32;
                            // Newton / secant refinement cepat agar titik potong eksak < 1e-4 px
                            refine_cubic_intersection(ca, cb, &mut ta, &mut tb);
                            if ta > 0.001 && ta < 0.999 {
                                splits[i].push(ta);
                            }
                            if tb > 0.001 && tb < 0.999 {
                                splits[j].push(tb);
                            }
                        }
                    }
                }
            }
        }
    }

    apply_segment_splits(net, splits);
}

fn line_line_intersection(a0: Vec2, a1: Vec2, b0: Vec2, b1: Vec2) -> Option<(f32, f32)> {
    let r = Vec2::new(a1.x - a0.x, a1.y - a0.y);
    let s = Vec2::new(b1.x - b0.x, b1.y - b0.y);
    let denom = r.x * s.y - r.y * s.x;
    if denom.abs() < 1e-7 {
        return None;
    }
    let qp = Vec2::new(b0.x - a0.x, b0.y - a0.y);
    let t = (qp.x * s.y - qp.y * s.x) / denom;
    let u = (qp.x * r.y - qp.y * r.x) / denom;
    if (-1e-4..=1.0 + 1e-4).contains(&t) && (-1e-4..=1.0 + 1e-4).contains(&u) {
        Some((t.clamp(0.0, 1.0), u.clamp(0.0, 1.0)))
    } else {
        None
    }
}

fn eval_cubic_deriv(p0: Vec2, c1: Vec2, c2: Vec2, p3: Vec2, t: f32) -> Vec2 {
    let u = 1.0 - t;
    Vec2::new(
        3.0 * u * u * (c1.x - p0.x)
            + 6.0 * u * t * (c2.x - c1.x)
            + 3.0 * t * t * (p3.x - c2.x),
        3.0 * u * u * (c1.y - p0.y)
            + 6.0 * u * t * (c2.y - c1.y)
            + 3.0 * t * t * (p3.y - c2.y),
    )
}

fn refine_cubic_intersection(
    ca: (Vec2, Vec2, Vec2, Vec2),
    cb: (Vec2, Vec2, Vec2, Vec2),
    ta: &mut f32,
    tb: &mut f32,
) {
    for _ in 0..6 {
        let pa = eval_cubic(ca.0, ca.1, ca.2, ca.3, *ta);
        let pb = eval_cubic(cb.0, cb.1, cb.2, cb.3, *tb);
        let fx = pa.x - pb.x;
        let fy = pa.y - pb.y;
        if fx.hypot(fy) < 1e-4 {
            break;
        }
        let da = eval_cubic_deriv(ca.0, ca.1, ca.2, ca.3, *ta);
        let db = eval_cubic_deriv(cb.0, cb.1, cb.2, cb.3, *tb);
        // Jacobian: [da.x, -db.x; da.y, -db.y]
        let det = -da.x * db.y + da.y * db.x;
        if det.abs() < 1e-8 {
            break;
        }
        let dta = (-db.y * fx + db.x * fy) / det;
        let dtb = (-da.y * fx + da.x * fy) / det;
        *ta = (*ta - dta).clamp(0.0, 1.0);
        *tb = (*tb - dtb).clamp(0.0, 1.0);
    }
}

/// Memotong setiap segmen pada daftar parameter `t` secara berurutan (dari besar ke kecil)
/// menggunakan `split_segment` (de Casteljau).
fn apply_segment_splits(net: &mut VectorNetwork, mut splits: Vec<Vec<f32>>) {
    for (si, ts) in splits.iter_mut().enumerate().rev() {
        if ts.is_empty() {
            continue;
        }
        ts.sort_by(|a, b| a.total_cmp(b));
        let mut clean: Vec<f32> = Vec::new();
        for &t in ts.iter() {
            if t <= 0.001 || t >= 0.999 {
                continue;
            }
            if clean.last().is_none_or(|&prev| (t - prev).abs() > 0.002) {
                clean.push(t);
            }
        }
        if clean.is_empty() {
            continue;
        }
        // Potong dari t terbesar ke terkecil pada segmen `si` (karena split_segment menyimpan
        // bagian kiri `[0..t]` di indeks `si` dan bagian kanan `[t..1]` di akhir vec!)
        let mut cur_max = 1.0_f32;
        for &t_orig in clean.iter().rev() {
            let local_t = (t_orig / cur_max).clamp(0.001, 0.999);
            let _ = net.split_segment(si, local_t);
            cur_max = t_orig;
        }
    }
}

/// Menyatukan vertex yang berjarak <= `eps` lalu menghapus segmen duplikat / degenerate.
fn seg_cubic_verts(verts: &[VectorVertex], seg: VectorSegment) -> Option<(Vec2, Vec2, Vec2, Vec2)> {
    let vs = verts.get(seg.start)?;
    let ve = verts.get(seg.end)?;
    let p0 = vs.pos();
    let c1 = Vec2::new(vs.x + seg.tangent_start.x, vs.y + seg.tangent_start.y);
    let c2 = Vec2::new(ve.x + seg.tangent_end.x, ve.y + seg.tangent_end.y);
    let p3 = ve.pos();
    Some((p0, c1, c2, p3))
}

/// Menyatukan vertex yang berjarak <= `eps` (terinspirasi shared discrete grid `i_curve`/`i_overlay`)
/// lalu menghapus segmen duplikat / berimpit dengan uji 3-titik (t=0.25, 0.5, 0.75).
fn weld_and_deduplicate(net: &mut VectorNetwork, eps: f32) {
    let n = net.vertices.len();
    // Kuantisasi ringan ke grid 1/64 px untuk mencegah floating-point drift antar operand
    const GRID: f32 = 64.0;
    for v in &mut net.vertices {
        v.x = (v.x * GRID).round() / GRID;
        v.y = (v.y * GRID).round() / GRID;
    }

    let mut remap: Vec<usize> = (0..n).collect();
    for i in 0..n {
        if remap[i] != i {
            continue;
        }
        let pi = net.vertices[i].pos();
        for j in (i + 1)..n {
            if remap[j] == j {
                let pj = net.vertices[j].pos();
                if (pi.x - pj.x).hypot(pi.y - pj.y) <= eps {
                    remap[j] = i;
                }
            }
        }
    }

    let old_segs = std::mem::take(&mut net.segments);
    let mut new_segs: Vec<VectorSegment> = Vec::with_capacity(old_segs.len());
    for mut seg in old_segs {
        seg.start = remap[seg.start];
        seg.end = remap[seg.end];
        if seg.start == seg.end
            && seg.tangent_start.x.hypot(seg.tangent_start.y) < 1e-2
            && seg.tangent_end.x.hypot(seg.tangent_end.y) < 1e-2
        {
            continue;
        }
        let Some((p0, c1, c2, p3)) = seg_cubic_verts(&net.vertices, seg) else {
            continue;
        };
        let m25 = eval_cubic(p0, c1, c2, p3, 0.25);
        let m50 = eval_cubic(p0, c1, c2, p3, 0.5);
        let m75 = eval_cubic(p0, c1, c2, p3, 0.75);
        let duplicate = new_segs.iter().any(|existing| {
            let same_fwd = existing.start == seg.start && existing.end == seg.end;
            let same_rev = existing.start == seg.end && existing.end == seg.start;
            if !same_fwd && !same_rev {
                return false;
            }
            let Some((ep0, ec1, ec2, ep3)) = seg_cubic_verts(&net.vertices, *existing) else {
                return false;
            };
            let em50 = eval_cubic(ep0, ec1, ec2, ep3, 0.5);
            if (em50.x - m50.x).hypot(em50.y - m50.y) > 0.25 {
                return false;
            }
            let (e25, e75) = if same_fwd {
                (eval_cubic(ep0, ec1, ec2, ep3, 0.25), eval_cubic(ep0, ec1, ec2, ep3, 0.75))
            } else {
                (eval_cubic(ep0, ec1, ec2, ep3, 0.75), eval_cubic(ep0, ec1, ec2, ep3, 0.25))
            };
            (e25.x - m25.x).hypot(e25.y - m25.y) <= 0.35
                && (e75.x - m75.x).hypot(e75.y - m75.y) <= 0.35
        });
        if !duplicate {
            new_segs.push(seg);
        }
    }
    net.segments = new_segs;
}

/// Menentukan `FillRule` terbaik untuk hasil Boolean (`Exclude` & `Subtract` memakai `EvenOdd`
/// agar lubang selalu tembus secara visual).
pub fn recommended_fill_rule(op: BooleanOp) -> FillRule {
    match op {
        BooleanOp::Exclude | BooleanOp::Subtract => FillRule::EvenOdd,
        _ => FillRule::NonZero,
    }
}


/// Menghapus vertex derajat-2 yang berada tepat di tengah dua segmen lurus sejajar (*collinear*)
/// agar hasil Boolean bersih dari titik-titik sisa potongan (seperti `i_overlay` simplify).
fn simplify_collinear_vertices(net: &mut VectorNetwork) {
    loop {
        let mut merged_any = false;
        let n_v = net.vertices.len();
        for vi in 0..n_v {
            let incident: Vec<(usize, bool)> = net
                .segments
                .iter()
                .enumerate()
                .filter_map(|(si, s)| {
                    if s.start == vi {
                        Some((si, true))
                    } else if s.end == vi {
                        Some((si, false))
                    } else {
                        None
                    }
                })
                .collect();
            if incident.len() != 2 {
                continue;
            }
            let (si0, _) = incident[0];
            let (si1, _) = incident[1];
            if si0 == si1 {
                continue;
            }
            let s0 = net.segments[si0];
            let s1 = net.segments[si1];
            if !is_straight_seg(s0) || !is_straight_seg(s1) {
                continue;
            }
            let other0 = if s0.start == vi { s0.end } else { s0.start };
            let other1 = if s1.start == vi { s1.end } else { s1.start };
            if other0 == other1 {
                continue;
            }
            let p_mid = net.vertices[vi].pos();
            let p0 = net.vertices[other0].pos();
            let p1 = net.vertices[other1].pos();
            let v0 = Vec2::new(p_mid.x - p0.x, p_mid.y - p0.y);
            let v1 = Vec2::new(p1.x - p_mid.x, p1.y - p_mid.y);
            let l0 = v0.x.hypot(v0.y);
            let l1 = v1.x.hypot(v1.y);
            if l0 < 1e-4 || l1 < 1e-4 {
                continue;
            }
            // Cek searah (cross product ~ 0 dan dot product > 0)
            let cross = (v0.x * v1.y - v0.y * v1.x).abs() / (l0 * l1);
            let dot = (v0.x * v1.x + v0.y * v1.y) / (l0 * l1);
            if cross < 1e-3 && dot > 0.999 {
                let (ns, ne) = if s0.end == vi && s1.start == vi {
                    (s0.start, s1.end)
                } else if s1.end == vi && s0.start == vi {
                    (s1.start, s0.end)
                } else {
                    (other0, other1)
                };
                let hi = si0.max(si1);
                let lo = si0.min(si1);
                net.segments.remove(hi);
                net.segments.remove(lo);
                net.add_segment(ns, ne, Vec2::ZERO, Vec2::ZERO);
                net.remove_vertex(vi);
                merged_any = true;
                break;
            }
        }
        if !merged_any {
            break;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rona_core::content::ShapeGeometry;

    fn rect_net(x: f32, y: f32, w: f32, h: f32) -> VectorNetwork {
        let mut net = VectorNetwork::from_shape_geometry(&ShapeGeometry::Rect, w, h, 0.0);
        net.translate(x, y);
        net
    }

    fn ellipse_net(x: f32, y: f32, w: f32, h: f32) -> VectorNetwork {
        let mut net = VectorNetwork::from_shape_geometry(&ShapeGeometry::Ellipse, w, h, 0.0);
        net.translate(x, y);
        net
    }

    fn extract_closed_loops_sampled(net: &VectorNetwork) -> Vec<Vec<Vec2>> {
        if net.segments.is_empty() {
            return Vec::new();
        }
        let mut used = vec![false; net.segments.len()];
        let mut adj: Vec<Vec<(usize, bool)>> = vec![Vec::new(); net.vertices.len()];
        for (si, s) in net.segments.iter().enumerate() {
            if s.start < adj.len() {
                adj[s.start].push((si, true));
            }
            if s.end < adj.len() {
                adj[s.end].push((si, false));
            }
        }
        let mut loops = Vec::new();
        for start_si in 0..net.segments.len() {
            if used[start_si] {
                continue;
            }
            let mut poly: Vec<Vec2> = Vec::new();
            let mut cur_si = start_si;
            let mut cur_fwd = true;
            let start_v = net.segments[start_si].start;
            let mut guard = 0;
            while !used[cur_si] && guard <= net.segments.len() + 2 {
                guard += 1;
                used[cur_si] = true;
                let s = net.segments[cur_si];
                let Some((p0, c1, c2, p3)) = seg_cubic(net, s) else {
                    break;
                };
                let steps = if is_straight_seg(s) { 1 } else { 20 };
                for k in 0..steps {
                    let t = k as f32 / steps as f32;
                    let pt = if cur_fwd {
                        eval_cubic(p0, c1, c2, p3, t)
                    } else {
                        eval_cubic(p3, c2, c1, p0, t)
                    };
                    poly.push(pt);
                }
                let next_v = if cur_fwd { s.end } else { s.start };
                if next_v == start_v {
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
                    None => break,
                }
            }
            if poly.len() >= 3 {
                loops.push(poly);
            }
        }
        loops
    }

    fn point_in_poly_even_odd(pt: Vec2, poly: &[Vec2]) -> bool {
        let n = poly.len();
        if n < 3 {
            return false;
        }
        let mut inside = false;
        let mut j = n - 1;
        for i in 0..n {
            let pi = poly[i];
            let pj = poly[j];
            let intersect = ((pi.y > pt.y) != (pj.y > pt.y))
                && (pt.x < (pj.x - pi.x) * (pt.y - pi.y) / (pj.y - pi.y + 1e-12) + pi.x);
            if intersect {
                inside = !inside;
            }
            j = i;
        }
        inside
    }

    fn point_in_operand(pt: Vec2, loops: &[Vec<Vec2>]) -> bool {
        let mut inside = false;
        for poly in loops {
            if point_in_poly_even_odd(pt, poly) {
                inside = !inside;
            }
        }
        inside
    }

    #[test]
    fn boolean_unite_two_overlapping_rects() {
        let a = rect_net(0.0, 0.0, 100.0, 100.0);
        let b = rect_net(50.0, 50.0, 100.0, 100.0);
        let out = run_boolean(&[a, b], BooleanOp::Unite);
        assert_eq!(out.len(), 1);
        let bb = out[0].tight_bounding_box().unwrap();
        assert!((bb[0] - 0.0).abs() < 0.5 && (bb[1] - 0.0).abs() < 0.5);
        assert!((bb[2] - 150.0).abs() < 0.5 && (bb[3] - 150.0).abs() < 0.5);
        // 8 segmen kontur L-ganda (garis internal 50..100 dibuang!)
        assert_eq!(out[0].segments.len(), 8);
    }

    #[test]
    fn boolean_minus_front_and_hole_in_center() {
        // Rect besar dikurangi rect kecil tepat di tengah -> membentuk lubang (hole)
        let outer = rect_net(0.0, 0.0, 200.0, 200.0);
        let inner = rect_net(60.0, 60.0, 80.0, 80.0);
        let out = run_boolean(&[outer, inner], BooleanOp::Subtract);
        assert_eq!(out.len(), 1);
        // 4 sisi luar + 4 sisi lubang = 8 segmen
        assert_eq!(out[0].segments.len(), 8);
        let loops = extract_closed_loops_sampled(&out[0]);
        assert_eq!(loops.len(), 2);
        // Titik tengah (100,100) harus di LUAR (lubang), titik pinggir (20,20) di DALAM
        assert!(!point_in_operand(Vec2::new(100.0, 100.0), &loops));
        assert!(point_in_operand(Vec2::new(20.0, 20.0), &loops));
    }

    #[test]
    fn boolean_intersect_and_exclude_preserve_bezier_curves() {
        // Lingkaran + Persegi tumpang tindih -> kurva Bézier tetap punya tangent non-zero!
        let rect = rect_net(0.0, 0.0, 100.0, 100.0);
        let circle = ellipse_net(50.0, 0.0, 100.0, 100.0);

        let inter = run_boolean(&[rect.clone(), circle.clone()], BooleanOp::Intersect);
        assert_eq!(inter.len(), 1);
        let bb = inter[0].tight_bounding_box().unwrap();
        assert!((bb[0] - 50.0).abs() < 1.0 && (bb[2] - 50.0).abs() < 1.0);
        let has_curve = inter[0].segments.iter().any(|s| !is_straight_seg(*s));
        assert!(has_curve, "Intersect must preserve smooth cubic Bézier tangents!");

        let excl = run_boolean(&[rect, circle], BooleanOp::Exclude);
        assert_eq!(excl.len(), 1);
        let loops = extract_closed_loops_sampled(&excl[0]);
        // Titik tengah irisan (75, 50) harus kosong (XOR)
        assert!(!point_in_operand(Vec2::new(75.0, 50.0), &loops));
        // Titik hanya di rect (20, 50) dan hanya di circle (130, 50) harus terisi
        assert!(point_in_operand(Vec2::new(20.0, 50.0), &loops));
        assert!(point_in_operand(Vec2::new(130.0, 50.0), &loops));
    }

    #[test]
    fn boolean_divide_produces_three_pieces_for_overlapping_rects() {
        let a = rect_net(0.0, 0.0, 100.0, 100.0);
        let b = rect_net(50.0, 0.0, 100.0, 100.0);
        let pieces = run_boolean(&[a, b], BooleanOp::Divide);
        assert_eq!(
            pieces.len(),
            3,
            "Two overlapping rects must divide into 3 pieces (left, middle, right)"
        );
    }

    #[test]
    fn boolean_coincident_edges_and_tangent_circles_are_robust() {
        // Dua persegi berdampingan dengan sisi tepat berimpit (coincident edge x=100)
        let left = rect_net(0.0, 0.0, 100.0, 100.0);
        let right = rect_net(100.0, 0.0, 100.0, 100.0);
        let united = run_boolean(&[left, right], BooleanOp::Unite);
        assert_eq!(united.len(), 1);
        let bb = united[0].tight_bounding_box().unwrap();
        assert!((bb[0] - 0.0).abs() < 0.5 && (bb[2] - 200.0).abs() < 0.5);
        assert_eq!(united[0].segments.len(), 4, "Merged adjacent rects should simplify to 4 edges");

        // Dua lingkaran saling bersinggungan tepat di x=100 (tangent circles)
        let c1 = ellipse_net(0.0, 0.0, 100.0, 100.0);
        let c2 = ellipse_net(100.0, 0.0, 100.0, 100.0);
        let inter = run_boolean(&[c1.clone(), c2.clone()], BooleanOp::Intersect);
        assert!(inter.is_empty(), "Externally tangent circles have zero-area intersection");
        let uni = run_boolean(&[c1, c2], BooleanOp::Unite);
        assert_eq!(uni.len(), 1);
        let has_curve = uni[0].segments.iter().any(|s| !is_straight_seg(*s));
        assert!(has_curve);
    }

    #[test]
    fn boolean_three_operand_chain_and_curved_divide() {
        // 3 shape: rect dasar dikurangi 2 lingkaran sekaligus
        let base = rect_net(0.0, 0.0, 200.0, 100.0);
        let hole1 = ellipse_net(20.0, 20.0, 60.0, 60.0);
        let hole2 = ellipse_net(120.0, 20.0, 60.0, 60.0);
        let sub = run_boolean(&[base.clone(), hole1.clone(), hole2], BooleanOp::Subtract);
        assert_eq!(sub.len(), 1);
        let loops = extract_closed_loops_sampled(&sub[0]);
        assert_eq!(loops.len(), 3, "Base rect with 2 circular holes must have 3 contours");
        assert!(!point_in_operand(Vec2::new(50.0, 50.0), &loops));
        assert!(!point_in_operand(Vec2::new(150.0, 50.0), &loops));
        assert!(point_in_operand(Vec2::new(100.0, 50.0), &loops));

        // Divide antara rect dan lingkaran di dalamnya -> 2 potongan (frame berlubang + cakram)
        let div = run_boolean(&[base, hole1], BooleanOp::Divide);
        assert_eq!(div.len(), 2, "Rect + interior circle must divide into frame + disc");
        assert!(
            div.iter().all(|p| p.segments.iter().any(|s| !is_straight_seg(*s))),
            "Both divided pieces must preserve smooth Bézier curves"
        );
    }

    #[test]
    fn boolean_subtract_preserves_rounded_rect_border_radius() {
        let mut outer = VectorNetwork::from_shape_geometry(&ShapeGeometry::Rect, 200.0, 200.0, 24.0);
        outer.translate(0.0, 0.0);
        let cut = rect_net(120.0, 60.0, 120.0, 80.0);
        let out = run_boolean(&[outer, cut], BooleanOp::Subtract);
        assert_eq!(out.len(), 1);
        let curved_count = out[0].segments.iter().filter(|s| !is_straight_seg(**s)).count();
        assert!(
            curved_count >= 4,
            "Subtract on rounded rect must preserve all 4 rounded corner Bézier arcs (got {curved_count})"
        );
    }

    #[test]
    fn warped_render_item_to_world_network_preserves_warp_curves() {
        use rona_core::{
            evaluate_scene, Content, Frame, Node, Scene, ShapeGeometry, Style, WarpMesh,
        };

        let mut scene = Scene::new("Test", 1080, 1080, 30);
        let mut rect = Node::new("WarpedRect", Content::Shape(ShapeGeometry::Rect));
        rect.frame = Frame::rect(100.0, 100.0, 200.0, 120.0);
        let mut style = Style::default();
        let mut mesh = WarpMesh::identity(3, 3);
        // Lengkungkan titik tengah baris atas & bawah ke atas membentuk busur
        mesh.points[1].y -= 0.35;
        mesh.points[7].y -= 0.25;
        style.warp = Some(mesh);
        rect.style = style;
        let rect_id = rect.id;
        scene.root.children.push(rect);

        let plan = evaluate_scene(&scene, 0.0, &rona_core::EvalContext::default());
        let item = plan.items.iter().find(|it| it.node_id == rect_id).unwrap();
        let net = render_item_to_world_network(item).expect("warped rect must produce network");
        let bb = net.tight_bounding_box().expect("warped rect bbox");
        assert!(
            net.segments.len() > 4 && bb[1] < 95.0,
            "Warped rect network must reflect subdivided deformed warp geometry (segs={}, min_y={})",
            net.segments.len(),
            bb[1]
        );
    }

    #[test]
    fn normal_and_warped_shapes_work_across_all_boolean_ops() {
        use rona_core::{
            evaluate_scene, Content, Frame, Node, Scene, ShapeGeometry, Style, WarpMesh,
        };

        // 1. Two normal rects (zero corner radius -> build_rounded_rect_path emits zero-length CurveTo)
        let mut scene = Scene::new("Test", 1080, 1080, 30);
        let mut r1 = Node::new("R1", Content::Shape(ShapeGeometry::Rect));
        r1.frame = Frame::rect(100.0, 100.0, 200.0, 200.0);
        let id1 = r1.id;
        let mut r2 = Node::new("R2", Content::Shape(ShapeGeometry::Rect));
        r2.frame = Frame::rect(200.0, 150.0, 200.0, 200.0);
        let id2 = r2.id;
        scene.root.children.push(r1);
        scene.root.children.push(r2);

        let plan = evaluate_scene(&scene, 0.0, &rona_core::EvalContext::default());
        let n1 = render_item_to_world_network(plan.items.iter().find(|i| i.node_id == id1).unwrap()).unwrap();
        let n2 = render_item_to_world_network(plan.items.iter().find(|i| i.node_id == id2).unwrap()).unwrap();
        assert_eq!(n1.vertices.len(), 4, "Normal rect must have 4 vertices without degenerate duplicates");
        assert_eq!(n1.segments.len(), 4, "Normal rect must have 4 segments without zero-length curves");

        for op in [BooleanOp::Unite, BooleanOp::Subtract, BooleanOp::Intersect, BooleanOp::Exclude] {
            let out = run_boolean(&[n1.clone(), n2.clone()], op);
            assert_eq!(out.len(), 1, "Op {op:?} on normal rects must produce 1 result");
        }
        assert_eq!(run_boolean(&[n1.clone(), n2.clone()], BooleanOp::Divide).len(), 3);

        // 2. Warped rect + normal ellipse across Unite and Subtract
        let mut scene2 = Scene::new("WarpTest", 1080, 1080, 30);
        let mut wr = Node::new("WarpedRect", Content::Shape(ShapeGeometry::Rect));
        wr.frame = Frame::rect(100.0, 100.0, 200.0, 160.0);
        let mut mesh = WarpMesh::identity(3, 3);
        mesh.points[1].y -= 0.35;
        mesh.points[7].y -= 0.25;
        let st = Style {
            warp: Some(mesh),
            ..Style::default()
        };
        wr.style = st;
        let wid = wr.id;
        let mut el = Node::new("Ellipse", Content::Shape(ShapeGeometry::Ellipse));
        el.frame = Frame::rect(180.0, 120.0, 140.0, 140.0);
        let eid = el.id;
        scene2.root.children.push(wr);
        scene2.root.children.push(el);

        let plan2 = evaluate_scene(&scene2, 0.0, &rona_core::EvalContext::default());
        let wn = render_item_to_world_network(plan2.items.iter().find(|i| i.node_id == wid).unwrap()).unwrap();
        let en = render_item_to_world_network(plan2.items.iter().find(|i| i.node_id == eid).unwrap()).unwrap();
        let u = run_boolean(&[wn.clone(), en.clone()], BooleanOp::Unite);
        assert_eq!(u.len(), 1, "Unite of warped rect + ellipse must produce 1 result");
        let bb = u[0].tight_bounding_box().unwrap();
        assert!(bb[1] < 95.0, "Warped top edge must remain deformed after Unite (min_y={})", bb[1]);
        let s = run_boolean(&[wn.clone(), en.clone()], BooleanOp::Subtract);
        assert_eq!(s.len(), 1, "Subtract on warped rect must produce 1 result");
        let d = run_boolean(&[wn, en], BooleanOp::Divide);
        assert!(d.len() >= 3, "Divide of overlapping warped rect + ellipse must produce >= 3 pieces (got {})", d.len());

        // 3. Normal Ellipse without explicit ClosePath must close to 4 verts & divide rect into 3 pieces
        let mut scene3 = Scene::new("EllipseCloseTest", 1080, 1080, 30);
        let mut nr = Node::new("Rect", Content::Shape(ShapeGeometry::Rect));
        nr.frame = Frame::rect(100.0, 100.0, 200.0, 150.0);
        let nrid = nr.id;
        let mut ne = Node::new("Ellipse", Content::Shape(ShapeGeometry::Ellipse));
        ne.frame = Frame::rect(200.0, 120.0, 180.0, 180.0);
        let neid = ne.id;
        scene3.root.children.push(nr);
        scene3.root.children.push(ne);
        let plan3 = evaluate_scene(&scene3, 0.0, &rona_core::EvalContext::default());
        let nrn = render_item_to_world_network(plan3.items.iter().find(|i| i.node_id == nrid).unwrap()).unwrap();
        let nen = render_item_to_world_network(plan3.items.iter().find(|i| i.node_id == neid).unwrap()).unwrap();
        assert_eq!(nen.vertices.len(), 4, "Ellipse must close coincident start/end vertices into 4 verts");
        assert!(vector_network_to_curve_shape(&nen).is_some(), "Closed ellipse must convert to curve shape");
        assert_eq!(run_boolean(&[nrn, nen], BooleanOp::Divide).len(), 3, "Divide of overlapping rect + ellipse must produce 3 pieces");
    }
}
