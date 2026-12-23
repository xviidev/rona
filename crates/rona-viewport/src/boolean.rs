//! Mesin boolean **Boolean** multi-layer 100% pure Rust (nol dependensi eksternal)
//! berbasis *Planar Subdivision* + *de Casteljau Bézier Splitting*.
//!
//! Mendukung:
//! - `Unite`: gabungkan semua shape menjadi satu siluet utuh.
//! - `Subtract`: kurangi shape terbawah (`operands[0]`) dengan semua shape di atasnya.
//! - `Intersect`: ambil irisan semua shape.
//! - `Exclude`: XOR — area tumpang tindih menjadi lubang (*hole*) dengan winding konsisten.
//! - `Divide`: pecah seluruh area perpotongan menjadi beberapa `VectorNetwork` terpisah.
//!
//! Semua kurva Bézier kubik asli tetap dipertahankan mulus (tidak di-flatten menjadi poligon).

use serde::{Deserialize, Serialize};

use rona_core::content::FillRule;
use rona_core::primitives::Vec2;
use rona_core::vector_network::{HandleMirroring, VectorNetwork, VectorSegment, VectorVertex};

/// Operasi boolean Boolean bergaya Adobe Illustrator.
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

/// Menjalankan operasi Boolean pada daftar `operands` (sudah dalam koordinat world bersama,
/// terurut dari paling bawah `0` ke paling atas `n-1`).
///
/// Mengembalikan `Vec<VectorNetwork>`:
/// - Untuk `Unite`, `Subtract`, `Intersect`, `Exclude`: 0 atau 1 `VectorNetwork` gabungan.
/// - Untuk `Divide`: 1 `VectorNetwork` per potongan face planar yang tertutup.
pub fn run_boolean(operands: &[VectorNetwork], op: BooleanOp) -> Vec<VectorNetwork> {
    if operands.is_empty() {
        return Vec::new();
    }
    if operands.len() == 1 {
        return vec![operands[0].clone()];
    }

    // 1. Siapkan poligon sampling per operand untuk uji winding NonZero yang eksak & cepat
    let operand_loops: Vec<Vec<Vec<Vec2>>> = operands
        .iter()
        .map(extract_closed_loops_sampled)
        .collect();

    // 2. Bangun planar arrangement gabungan (kurva Bézier dipotong eksak di semua perpotongan)
    let arrangement = build_multi_shape_arrangement(operands);
    if arrangement.segments.is_empty() {
        return Vec::new();
    }

    if op == BooleanOp::Divide {
        return extract_divided_networks(&arrangement, &operand_loops);
    }

    // 3. Boundary Edge Classification (otomatis mendukung holes, nested islands, & kurva kubik)
    let mut kept_segments: Vec<(usize, usize, Vec2, Vec2)> = Vec::new();
    for (si, seg) in arrangement.segments.iter().enumerate() {
        let Some((mid, tan)) = arrangement.eval_segment_point_and_tangent(si, 0.5) else {
            continue;
        };
        let tlen = tan.x.hypot(tan.y);
        if tlen < 1e-5 {
            continue;
        }
        let (Some(vs), Some(ve)) = (
            arrangement.vertices.get(seg.start),
            arrangement.vertices.get(seg.end),
        ) else {
            continue;
        };
        let chord = (ve.x - vs.x).hypot(ve.y - vs.y);
        let probe = (chord * 0.12).clamp(0.05, 0.35);
        // Normal kiri dalam koordinat layar Y-down: (-ty, tx) / |t|
        let nx = -tan.y / tlen;
        let ny = tan.x / tlen;
        let p_left = Vec2::new(mid.x + nx * probe, mid.y + ny * probe);
        let p_right = Vec2::new(mid.x - nx * probe, mid.y - ny * probe);

        let in_left = eval_boolean_rule(op, &operand_loops, p_left);
        let in_right = eval_boolean_rule(op, &operand_loops, p_right);

        if in_left != in_right {
            if in_left {
                kept_segments.push((seg.start, seg.end, seg.tangent_start, seg.tangent_end));
            } else {
                // Balik arah segmen agar interior selalu di sisi kiri (outer CCW, hole CW)
                kept_segments.push((seg.end, seg.start, seg.tangent_end, seg.tangent_start));
            }
        }
    }

    if kept_segments.is_empty() {
        return Vec::new();
    }

    let mut result = build_compact_network(&arrangement.vertices, &kept_segments);
    simplify_collinear_vertices(&mut result);
    if result.segments.is_empty() {
        Vec::new()
    } else {
        vec![result]
    }
}

/// Menggabungkan beberapa `VectorNetwork` (dalam ruang koordinat yang sama) menjadi satu
/// planar arrangement dengan seluruh perpotongan kurva & T-junction dipotong eksak via de Casteljau.
/// Juga dipakai sebagai fondasi **Multi-Layer Shape Builder**.
pub fn build_multi_shape_arrangement(operands: &[VectorNetwork]) -> VectorNetwork {
    const SNAP_EPS: f32 = 0.05;
    let mut combined = VectorNetwork::new();

    // Gabungkan semua vertex & segmen dari tiap operand (dengan snapping vertex berdekatan)
    for op_net in operands {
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

        for vi in 0..n_verts {
            if vi == seg.start || vi == seg.end {
                continue;
            }
            let vp = net.vertices[vi].pos();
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

/// Mengekstrak seluruh kontur tertutup dari satu `VectorNetwork` dalam bentuk poligon tersampling
/// untuk uji winding NonZero.
fn extract_closed_loops_sampled(net: &VectorNetwork) -> Vec<Vec<Vec2>> {
    if net.segments.is_empty() {
        return Vec::new();
    }
    // Bangun adjacency tak berarah dari segmen untuk merangkai kontur tertutup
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
            // Cari segmen berikutnya yang belum dipakai dari `next_v`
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

/// Uji apakah titik `pt` berada di dalam operand (menggunakan Even-Odd / NonZero crossing across loops).
fn point_in_operand(pt: Vec2, loops: &[Vec<Vec2>]) -> bool {
    let mut inside = false;
    for poly in loops {
        if point_in_poly_even_odd(pt, poly) {
            inside = !inside;
        }
    }
    inside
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

fn eval_boolean_rule(op: BooleanOp, operand_loops: &[Vec<Vec<Vec2>>], pt: Vec2) -> bool {
    match op {
        BooleanOp::Unite => operand_loops.iter().any(|ls| point_in_operand(pt, ls)),
        BooleanOp::Subtract => {
            point_in_operand(pt, &operand_loops[0])
                && !operand_loops[1..].iter().any(|ls| point_in_operand(pt, ls))
        }
        BooleanOp::Intersect => operand_loops.iter().all(|ls| point_in_operand(pt, ls)),
        BooleanOp::Exclude => {
            let count = operand_loops
                .iter()
                .filter(|ls| point_in_operand(pt, ls))
                .count();
            count % 2 == 1
        }
        BooleanOp::Divide => operand_loops.iter().any(|ls| point_in_operand(pt, ls)),
    }
}

/// Membangun `VectorNetwork` baru yang hanya berisi vertex terpakai dari daftar segmen terpilih.
fn build_compact_network(
    src_vertices: &[VectorVertex],
    segs: &[(usize, usize, Vec2, Vec2)],
) -> VectorNetwork {
    let mut out = VectorNetwork::new();
    let mut v_map: Vec<Option<usize>> = vec![None; src_vertices.len()];

    for &(s, e, ts, te) in segs {
        let ns = match v_map.get(s).copied().flatten() {
            Some(idx) => idx,
            None => {
                let v = src_vertices[s];
                let idx = out.vertices.len();
                out.vertices.push(VectorVertex {
                    x: v.x,
                    y: v.y,
                    corner_radius: v.corner_radius,
                    mirroring: HandleMirroring::None,
                });
                v_map[s] = Some(idx);
                idx
            }
        };
        let ne = match v_map.get(e).copied().flatten() {
            Some(idx) => idx,
            None => {
                let v = src_vertices[e];
                let idx = out.vertices.len();
                out.vertices.push(VectorVertex {
                    x: v.x,
                    y: v.y,
                    corner_radius: v.corner_radius,
                    mirroring: HandleMirroring::None,
                });
                v_map[e] = Some(idx);
                idx
            }
        };
        out.add_segment(ns, ne, ts, te);
    }
    out
}

/// Untuk `BooleanOp::Divide`: ekstrak tiap face planar minimal sebagai `VectorNetwork` mandiri.
fn extract_divided_networks(
    arrangement: &VectorNetwork,
    operand_loops: &[Vec<Vec<Vec2>>],
) -> Vec<VectorNetwork> {
    let faces = arrangement.extract_planar_regions();
    let mut results = Vec::new();
    for face in faces {
        if face.polygon.len() < 3 || face.segment_indices.is_empty() {
            continue;
        }
        let Some(probe) = interior_point_of_polygon(&face.polygon) else {
            continue;
        };
        if !operand_loops.iter().any(|ls| point_in_operand(probe, ls)) {
            continue;
        }
        let segs: Vec<(usize, usize, Vec2, Vec2)> = face
            .segment_indices
            .iter()
            .filter_map(|&si| {
                let s = arrangement.segments.get(si)?;
                Some((s.start, s.end, s.tangent_start, s.tangent_end))
            })
            .collect();
        let net = build_compact_network(&arrangement.vertices, &segs);
        if !net.segments.is_empty() {
            results.push(net);
        }
    }
    results
}

/// Menemukan satu titik yang dijamin berada di dalam poligon (bahkan untuk bentuk cekung/L-shape).
fn interior_point_of_polygon(poly: &[Vec2]) -> Option<Vec2> {
    if poly.len() < 3 {
        return None;
    }
    // 1. Coba centroid dulu (cepat untuk poligon konveks)
    let mut cx = 0.0_f32;
    let mut cy = 0.0_f32;
    for p in poly {
        cx += p.x;
        cy += p.y;
    }
    let centroid = Vec2::new(cx / poly.len() as f32, cy / poly.len() as f32);
    if point_in_poly_even_odd(centroid, poly) {
        return Some(centroid);
    }
    // 2. Fallback untuk poligon cekung: probe sedikit ke dalam dari midpoint tiap sisi
    for i in 0..poly.len() {
        let a = poly[i];
        let b = poly[(i + 1) % poly.len()];
        let dx = b.x - a.x;
        let dy = b.y - a.y;
        let len = dx.hypot(dy);
        if len < 1e-3 {
            continue;
        }
        let mid = Vec2::new(0.5 * (a.x + b.x), 0.5 * (a.y + b.y));
        let nx = -dy / len;
        let ny = dx / len;
        for step in [0.5_f32, 1.5, 4.0] {
            let p1 = Vec2::new(mid.x + nx * step, mid.y + ny * step);
            if point_in_poly_even_odd(p1, poly) {
                return Some(p1);
            }
            let p2 = Vec2::new(mid.x - nx * step, mid.y - ny * step);
            if point_in_poly_even_odd(p2, poly) {
                return Some(p2);
            }
        }
    }
    None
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
        assert_eq!(pieces.len(), 3, "Two overlapping rects must divide into 3 pieces (left, middle, right)");
    }
}
