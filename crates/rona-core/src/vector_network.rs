//! Model graf vektor non-destruktif ala Figma (**Vector Network**) untuk `rona-core`.
//!
//! Mendukung:
//! - Vertex bebas dengan `corner_radius` individual per-titik dan `HandleMirroring`.
//! - Segmen garis & kurva kubik Bezier (`tangent_start`, `tangent_end`) dengan percabangan bebas.
//! - Region tertutup opsional (`VectorRegion`) untuk Paint Bucket & Shape Builder.
//! - Konversi 2 arah `ShapeGeometry` / SVG `d` ↔ `VectorNetwork`.
//! - Operasi edit deterministik: `move_vertex`, `set_vertex_radius`, `set_segment_tangent`,
//!   `bend_segment`, `split_segment` (de Casteljau), `remove_segment`, dan `remove_vertex`.

use crate::content::{FillRule, ShapeGeometry};
use crate::primitives::Vec2;
use serde::{Deserialize, Serialize};

/// Mode pencerminan handle tangent pada sebuah vertex (ala Figma Handle Mirroring).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HandleMirroring {
    /// Sudut tajam atau handle kiri/kanan bebas independen.
    #[default]
    None,
    /// Arah tangent selalu segaris (collinear), panjang boleh berbeda.
    Angle,
    /// Arah dan panjang tangent selalu simetris penuh.
    AngleAndLength,
}

/// Satu titik jangkar (anchor vertex) di dalam `VectorNetwork`.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct VectorVertex {
    pub x: f32,
    pub y: f32,
    /// Radius sudut individual pada titik ini (satuan koordinat lokal path).
    /// Jika `0.0`, renderer dapat memakai `style.corners.radius` seragam milik node.
    #[serde(default)]
    pub corner_radius: f32,
    #[serde(default)]
    pub mirroring: HandleMirroring,
}

impl VectorVertex {
    pub fn new(x: f32, y: f32) -> Self {
        Self {
            x,
            y,
            corner_radius: 0.0,
            mirroring: HandleMirroring::None,
        }
    }

    pub fn pos(&self) -> Vec2 {
        Vec2::new(self.x, self.y)
    }
}

/// Satu segmen terarah (garis lurus atau kurva kubik Bezier) yang menghubungkan dua vertex.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct VectorSegment {
    pub start: usize,
    pub end: usize,
    /// Offset handle tangent relatif terhadap `vertices[start]` (`Vec2::ZERO` = keluar lurus).
    #[serde(default)]
    pub tangent_start: Vec2,
    /// Offset handle tangent relatif terhadap `vertices[end]` (`Vec2::ZERO` = masuk lurus).
    #[serde(default)]
    pub tangent_end: Vec2,
}

impl VectorSegment {
    pub fn line(start: usize, end: usize) -> Self {
        Self {
            start,
            end,
            tangent_start: Vec2::ZERO,
            tangent_end: Vec2::ZERO,
        }
    }

    pub fn is_straight(&self) -> bool {
        self.tangent_start.x.abs() < 1e-4
            && self.tangent_start.y.abs() < 1e-4
            && self.tangent_end.x.abs() < 1e-4
            && self.tangent_end.y.abs() < 1e-4
    }
}

/// Region tertutup di dalam `VectorNetwork` (fondasi Paint Bucket & Shape Builder).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct VectorRegion {
    /// Daftar loop pembentuk region; tiap loop berisi urutan indeks segmen.
    pub loops: Vec<Vec<usize>>,
    #[serde(default)]
    pub fill_rule: FillRule,
}

/// Satu segmen terorientasi pada kontur hasil ekstraksi `VectorNetwork::extract_contours`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ContourEdge {
    pub start: usize,
    pub end: usize,
    pub tangent_start: Vec2,
    pub tangent_end: Vec2,
}

impl ContourEdge {
    pub fn is_straight(&self) -> bool {
        self.tangent_start.x.abs() < 1e-4
            && self.tangent_start.y.abs() < 1e-4
            && self.tangent_end.x.abs() < 1e-4
            && self.tangent_end.y.abs() < 1e-4
    }
}

/// Satu rantai/loop kontur berurutan yang siap dirender ke `BezPath` atau diserialisasi ke SVG `d`.
#[derive(Debug, Clone, PartialEq)]
pub struct VectorContour {
    pub edges: Vec<ContourEdge>,
    pub closed: bool,
}

/// Graf vektor non-destruktif ala Figma (`vertices` + `segments` + `regions`).
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct VectorNetwork {
    pub vertices: Vec<VectorVertex>,
    pub segments: Vec<VectorSegment>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub regions: Vec<VectorRegion>,
}

impl VectorNetwork {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn is_empty(&self) -> bool {
        self.vertices.is_empty() || self.segments.is_empty()
    }

    /// Menambahkan vertex baru dan mengembalikan indeksnya.
    pub fn add_vertex(&mut self, x: f32, y: f32, corner_radius: f32) -> usize {
        let idx = self.vertices.len();
        self.vertices.push(VectorVertex {
            x,
            y,
            corner_radius: corner_radius.max(0.0),
            mirroring: HandleMirroring::None,
        });
        idx
    }

    /// Menambahkan segmen baru dan mengembalikan indeksnya.
    pub fn add_segment(
        &mut self,
        start: usize,
        end: usize,
        tangent_start: Vec2,
        tangent_end: Vec2,
    ) -> usize {
        let idx = self.segments.len();
        self.segments.push(VectorSegment {
            start,
            end,
            tangent_start,
            tangent_end,
        });
        idx
    }

    /// Memindahkan posisi vertex `idx`.
    pub fn move_vertex(&mut self, idx: usize, x: f32, y: f32) {
        if let Some(v) = self.vertices.get_mut(idx) {
            v.x = x;
            v.y = y;
        }
    }

    /// Mengatur radius sudut individual pada vertex `idx`.
    pub fn set_vertex_radius(&mut self, idx: usize, radius: f32) {
        if let Some(v) = self.vertices.get_mut(idx) {
            v.corner_radius = if radius.is_finite() { radius.max(0.0) } else { 0.0 };
        }
    }

    /// Mengatur mode mirroring handle tangent pada vertex `idx`.
    pub fn set_vertex_mirroring(&mut self, idx: usize, mirroring: HandleMirroring) {
        if let Some(v) = self.vertices.get_mut(idx) {
            v.mirroring = mirroring;
        }
    }

    /// Mengatur handle tangent pada satu ujung segmen, sekaligus menyinkronkan segmen pasangannya
    /// bila vertex memiliki mode `HandleMirroring::Angle` atau `HandleMirroring::AngleAndLength`.
    pub fn set_segment_tangent(&mut self, seg_idx: usize, is_start: bool, tangent: Vec2) {
        let Some(seg) = self.segments.get_mut(seg_idx) else {
            return;
        };
        let vertex_idx = if is_start {
            seg.tangent_start = tangent;
            seg.start
        } else {
            seg.tangent_end = tangent;
            seg.end
        };

        let mirroring = self
            .vertices
            .get(vertex_idx)
            .map(|v| v.mirroring)
            .unwrap_or(HandleMirroring::None);
        if mirroring == HandleMirroring::None {
            return;
        }

        let mag = (tangent.x * tangent.x + tangent.y * tangent.y).sqrt();
        if mag < 1e-5 {
            return;
        }
        let ux = tangent.x / mag;
        let uy = tangent.y / mag;

        // Cari segmen lain yang menempel pada vertex_idx dan cerminkan handle-nya.
        for (i, other) in self.segments.iter_mut().enumerate() {
            if i == seg_idx {
                continue;
            }
            if other.start == vertex_idx {
                let target_len = match mirroring {
                    HandleMirroring::AngleAndLength => mag,
                    HandleMirroring::Angle => {
                        let cur = (other.tangent_start.x.powi(2) + other.tangent_start.y.powi(2)).sqrt();
                        if cur > 1e-4 { cur } else { mag }
                    }
                    HandleMirroring::None => continue,
                };
                other.tangent_start = Vec2::new(-ux * target_len, -uy * target_len);
            } else if other.end == vertex_idx {
                let target_len = match mirroring {
                    HandleMirroring::AngleAndLength => mag,
                    HandleMirroring::Angle => {
                        let cur = (other.tangent_end.x.powi(2) + other.tangent_end.y.powi(2)).sqrt();
                        if cur > 1e-4 { cur } else { mag }
                    }
                    HandleMirroring::None => continue,
                };
                other.tangent_end = Vec2::new(-ux * target_len, -uy * target_len);
            }
        }
    }

    /// Melengkungkan segmen `seg_idx` sehingga kurva melewati titik `target` pada parameter `t`
    /// (`0.1..=0.9`), ala tool **Bend** di Figma.
    pub fn bend_segment(&mut self, seg_idx: usize, t: f32, target: Vec2) {
        let Some(seg) = self.segments.get(seg_idx).copied() else {
            return;
        };
        let (Some(v0), Some(v1)) = (self.vertices.get(seg.start), self.vertices.get(seg.end)) else {
            return;
        };
        let t = t.clamp(0.1, 0.9);
        let u = 1.0 - t;
        let p0 = v0.pos();
        let p3 = v1.pos();
        let c1 = Vec2::new(p0.x + seg.tangent_start.x, p0.y + seg.tangent_start.y);
        let c2 = Vec2::new(p3.x + seg.tangent_end.x, p3.y + seg.tangent_end.y);

        // Evaluasi posisi kurva saat ini di t: B(t) = u^3 P0 + 3 u^2 t C1 + 3 u t^2 C2 + t^3 P3
        let cur_x = u * u * u * p0.x + 3.0 * u * u * t * c1.x + 3.0 * u * t * t * c2.x + t * t * t * p3.x;
        let cur_y = u * u * u * p0.y + 3.0 * u * u * t * c1.y + 3.0 * u * t * t * c2.y + t * t * t * p3.y;

        let dx = target.x - cur_x;
        let dy = target.y - cur_y;

        // Distribusikan delta ke C1 dan C2 secara proporsional terhadap bobot Bernstein b1 = 3 u^2 t, b2 = 3 u t^2
        let b1 = 3.0 * u * u * t;
        let b2 = 3.0 * u * t * t;
        let denom = (b1 * b1 + b2 * b2).max(1e-5);
        let w1 = b1 / denom;
        let w2 = b2 / denom;

        if let Some(s) = self.segments.get_mut(seg_idx) {
            s.tangent_start.x += dx * w1;
            s.tangent_start.y += dy * w1;
            s.tangent_end.x += dx * w2;
            s.tangent_end.y += dy * w2;
        }
    }

    /// Membelah segmen `seg_idx` secara presisi pada parameter `t` (`0.0..1.0`) menggunakan
    /// algoritma **de Casteljau** tanpa mengubah bentuk kurva, lalu mengembalikan indeks vertex baru.
    pub fn split_segment(&mut self, seg_idx: usize, t: f32) -> Option<usize> {
        let seg = *self.segments.get(seg_idx)?;
        let p0 = self.vertices.get(seg.start)?.pos();
        let p3 = self.vertices.get(seg.end)?.pos();
        let t = t.clamp(0.01, 0.99);

        let lerp = |a: Vec2, b: Vec2, f: f32| Vec2::new(a.x + (b.x - a.x) * f, a.y + (b.y - a.y) * f);

        let is_straight = seg.is_straight();
        let (mid, ts1, te1, ts2, te2) = if is_straight {
            let m = lerp(p0, p3, t);
            (m, Vec2::ZERO, Vec2::ZERO, Vec2::ZERO, Vec2::ZERO)
        } else {
            let p1 = Vec2::new(p0.x + seg.tangent_start.x, p0.y + seg.tangent_start.y);
            let p2 = Vec2::new(p3.x + seg.tangent_end.x, p3.y + seg.tangent_end.y);
            let q0 = lerp(p0, p1, t);
            let q1 = lerp(p1, p2, t);
            let q2 = lerp(p2, p3, t);
            let r0 = lerp(q0, q1, t);
            let r1 = lerp(q1, q2, t);
            let m = lerp(r0, r1, t);
            (
                m,
                Vec2::new(q0.x - p0.x, q0.y - p0.y),
                Vec2::new(r0.x - m.x, r0.y - m.y),
                Vec2::new(r1.x - m.x, r1.y - m.y),
                Vec2::new(q2.x - p3.x, q2.y - p3.y),
            )
        };

        let new_v = self.add_vertex(mid.x, mid.y, 0.0);
        if !is_straight {
            self.vertices[new_v].mirroring = HandleMirroring::Angle;
        }

        // Ganti segmen lama dengan potongan pertama, lalu sisipkan potongan kedua tepat setelahnya.
        self.segments[seg_idx] = VectorSegment {
            start: seg.start,
            end: new_v,
            tangent_start: ts1,
            tangent_end: te1,
        };
        self.segments.insert(
            seg_idx + 1,
            VectorSegment {
                start: new_v,
                end: seg.end,
                tangent_start: ts2,
                tangent_end: te2,
            },
        );
        // Bersihkan region lama karena indeks segmen berubah.
        self.regions.clear();
        Some(new_v)
    }

    /// Menghapus segmen `seg_idx`.
    pub fn remove_segment(&mut self, seg_idx: usize) {
        if seg_idx < self.segments.len() {
            self.segments.remove(seg_idx);
            self.regions.clear();
        }
    }

    /// Menghapus vertex `v_idx` beserta semua segmen yang terhubung kepadanya,
    /// lalu memetakan ulang indeks vertex pada segmen yang tersisa.
    pub fn remove_vertex(&mut self, v_idx: usize) {
        if v_idx >= self.vertices.len() {
            return;
        }
        self.vertices.remove(v_idx);
        self.segments.retain(|s| s.start != v_idx && s.end != v_idx);
        for s in &mut self.segments {
            if s.start > v_idx {
                s.start -= 1;
            }
            if s.end > v_idx {
                s.end -= 1;
            }
        }
        self.regions.clear();
    }

    /// Mengembalikan bounding box `[min_x, min_y, width, height]` dari semua vertex & handle.
    pub fn bounding_box(&self) -> Option<[f32; 4]> {
        if self.vertices.is_empty() {
            return None;
        }
        let mut min_x = f32::INFINITY;
        let mut min_y = f32::INFINITY;
        let mut max_x = f32::NEG_INFINITY;
        let mut max_y = f32::NEG_INFINITY;
        for v in &self.vertices {
            min_x = min_x.min(v.x);
            min_y = min_y.min(v.y);
            max_x = max_x.max(v.x);
            max_y = max_y.max(v.y);
        }
        Some([min_x, min_y, (max_x - min_x).max(1.0), (max_y - min_y).max(1.0)])
    }

    /// Mengekstrak rantai/loop kontur berurutan dari graf segmen agar siap dirender atau diekspor.
    pub fn extract_contours(&self) -> Vec<VectorContour> {
        let m = self.segments.len();
        if m == 0 || self.vertices.is_empty() {
            return Vec::new();
        }
        let mut used = vec![false; m];
        let mut contours = Vec::new();

        // Hitung derajat tiap vertex agar rantai terbuka dimulai dari ujung (degree == 1) bila ada.
        let mut degree = vec![0usize; self.vertices.len()];
        for s in &self.segments {
            if s.start < degree.len() {
                degree[s.start] += 1;
            }
            if s.end < degree.len() {
                degree[s.end] += 1;
            }
        }

        // Urutan pencarian awal: segmen yang salah satu ujungnya berderajat 1 dulu, lalu sisanya.
        let mut seed_order: Vec<usize> = (0..m).collect();
        seed_order.sort_by_key(|&i| {
            let s = self.segments[i];
            let d_start = degree.get(s.start).copied().unwrap_or(0);
            let d_end = degree.get(s.end).copied().unwrap_or(0);
            if d_start == 1 || d_end == 1 { 0 } else { 1 }
        });

        for seed in seed_order {
            if used[seed] {
                continue;
            }
            let s0 = self.segments[seed];
            if s0.start >= self.vertices.len() || s0.end >= self.vertices.len() {
                used[seed] = true;
                continue;
            }
            used[seed] = true;

            // Jika ujung `end` berderajat 1 dan `start` tidak, balik arah agar mulai dari ujung terbuka.
            let flip_seed = degree[s0.end] == 1 && degree[s0.start] != 1;
            let first_edge = if flip_seed {
                ContourEdge {
                    start: s0.end,
                    end: s0.start,
                    tangent_start: s0.tangent_end,
                    tangent_end: s0.tangent_start,
                }
            } else {
                ContourEdge {
                    start: s0.start,
                    end: s0.end,
                    tangent_start: s0.tangent_start,
                    tangent_end: s0.tangent_end,
                }
            };

            let chain_start = first_edge.start;
            let mut cur = first_edge.end;
            let mut edges = vec![first_edge];

            while cur != chain_start {
                let mut next_found: Option<(usize, ContourEdge)> = None;
                for (idx, seg) in self.segments.iter().enumerate() {
                    if used[idx] {
                        continue;
                    }
                    if seg.start == cur && seg.end < self.vertices.len() {
                        next_found = Some((
                            idx,
                            ContourEdge {
                                start: seg.start,
                                end: seg.end,
                                tangent_start: seg.tangent_start,
                                tangent_end: seg.tangent_end,
                            },
                        ));
                        break;
                    } else if seg.end == cur && seg.start < self.vertices.len() {
                        next_found = Some((
                            idx,
                            ContourEdge {
                                start: seg.end,
                                end: seg.start,
                                tangent_start: seg.tangent_end,
                                tangent_end: seg.tangent_start,
                            },
                        ));
                        break;
                    }
                }
                if let Some((idx, edge)) = next_found {
                    used[idx] = true;
                    cur = edge.end;
                    edges.push(edge);
                } else {
                    break;
                }
            }

            let closed = cur == chain_start && edges.len() >= 2;
            contours.push(VectorContour { edges, closed });
        }

        contours
    }

    /// Mengonversi `VectorNetwork` ke string SVG `d` yang bersih.
    pub fn to_svg_path(&self) -> String {
        let contours = self.extract_contours();
        let mut out = String::new();
        for c in contours {
            let Some(first) = c.edges.first() else {
                continue;
            };
            let v0 = self.vertices[first.start];
            if !out.is_empty() {
                out.push(' ');
            }
            out.push_str(&format!("M {:.2} {:.2}", v0.x, v0.y));
            for (ei, edge) in c.edges.iter().enumerate() {
                let vs = self.vertices[edge.start];
                let ve = self.vertices[edge.end];
                let is_last_close = c.closed && ei + 1 == c.edges.len() && edge.is_straight();
                if is_last_close {
                    out.push_str(" Z");
                } else if edge.is_straight() {
                    out.push_str(&format!(" L {:.2} {:.2}", ve.x, ve.y));
                } else {
                    let c1x = vs.x + edge.tangent_start.x;
                    let c1y = vs.y + edge.tangent_start.y;
                    let c2x = ve.x + edge.tangent_end.x;
                    let c2y = ve.y + edge.tangent_end.y;
                    out.push_str(&format!(
                        " C {:.2} {:.2} {:.2} {:.2} {:.2} {:.2}",
                        c1x, c1y, c2x, c2y, ve.x, ve.y
                    ));
                    if c.closed && ei + 1 == c.edges.len() {
                        out.push_str(" Z");
                    }
                }
            }
        }
        out
    }

    /// Membangun `VectorNetwork` dari `ShapeGeometry` apa pun di ruang lokal `0..width × 0..height`.
    pub fn from_shape_geometry(
        geom: &ShapeGeometry,
        width: f32,
        height: f32,
        corner_radius: f32,
    ) -> Self {
        let w = width.max(2.0);
        let h = height.max(2.0);
        match geom {
            ShapeGeometry::Rect => {
                let r = corner_radius.max(0.0);
                let mut net = Self::new();
                let v0 = net.add_vertex(0.0, 0.0, r);
                let v1 = net.add_vertex(w, 0.0, r);
                let v2 = net.add_vertex(w, h, r);
                let v3 = net.add_vertex(0.0, h, r);
                net.add_segment(v0, v1, Vec2::ZERO, Vec2::ZERO);
                net.add_segment(v1, v2, Vec2::ZERO, Vec2::ZERO);
                net.add_segment(v2, v3, Vec2::ZERO, Vec2::ZERO);
                net.add_segment(v3, v0, Vec2::ZERO, Vec2::ZERO);
                net
            }
            ShapeGeometry::Ellipse => {
                let rx = w * 0.5;
                let ry = h * 0.5;
                let kx = rx * 0.55228475;
                let ky = ry * 0.55228475;
                let mut net = Self::new();
                let top = net.add_vertex(rx, 0.0, 0.0);
                let right = net.add_vertex(w, ry, 0.0);
                let bottom = net.add_vertex(rx, h, 0.0);
                let left = net.add_vertex(0.0, ry, 0.0);
                for v in &mut net.vertices {
                    v.mirroring = HandleMirroring::AngleAndLength;
                }
                net.add_segment(top, right, Vec2::new(kx, 0.0), Vec2::new(0.0, -ky));
                net.add_segment(right, bottom, Vec2::new(0.0, ky), Vec2::new(kx, 0.0));
                net.add_segment(bottom, left, Vec2::new(-kx, 0.0), Vec2::new(0.0, ky));
                net.add_segment(left, top, Vec2::new(0.0, -ky), Vec2::new(-kx, 0.0));
                net
            }
            ShapeGeometry::Polygon {
                sides,
                inner_radius,
                ..
            } => {
                let n = (*sides).max(3) as usize;
                let cx = w * 0.5;
                let cy = h * 0.5;
                let rx = cx.max(1.0);
                let ry = cy.max(1.0);
                let mut net = Self::new();
                let total = if inner_radius.is_some() { n * 2 } else { n };
                for i in 0..total {
                    let angle = -std::f32::consts::FRAC_PI_2
                        + (i as f32) * std::f32::consts::TAU / (total as f32);
                    let scale = match inner_radius {
                        Some(ir) if i % 2 == 1 => ir.clamp(0.05, 0.99),
                        _ => 1.0,
                    };
                    net.add_vertex(
                        cx + rx * scale * angle.cos(),
                        cy + ry * scale * angle.sin(),
                        corner_radius.max(0.0),
                    );
                }
                for i in 0..total {
                    net.add_segment(i, (i + 1) % total, Vec2::ZERO, Vec2::ZERO);
                }
                net
            }
            ShapeGeometry::Line { from, to } => {
                let mut net = Self::new();
                let v0 = net.add_vertex(from.x, from.y, 0.0);
                let v1 = net.add_vertex(to.x, to.y, 0.0);
                net.add_segment(v0, v1, Vec2::ZERO, Vec2::ZERO);
                net
            }
            ShapeGeometry::Path { d, network, .. } => {
                if let Some(existing) = network {
                    existing.clone()
                } else {
                    Self::from_svg_path(&d.fallback())
                }
            }
        }
    }

    /// Mem-parsing string SVG path `d` (`M/m`, `L/l`, `H/h`, `V/v`, `C/c`, `Q/q`, `Z/z`)
    /// menjadi `VectorNetwork`.
    pub fn from_svg_path(d: &str) -> Self {
        let mut net = Self::new();
        let tokens = tokenize_svg_path(d);
        let mut i = 0usize;
        let mut cmd = '\0';
        let mut cur = Vec2::ZERO;
        let mut sub_start_pos = Vec2::ZERO;
        let mut cur_v: Option<usize> = None;
        let mut sub_start_v: Option<usize> = None;

        let parse_num = |toks: &[String], idx: &mut usize| -> Option<f32> {
            let val = toks.get(*idx)?.parse::<f32>().ok()?;
            *idx += 1;
            Some(val)
        };

        while i < tokens.len() {
            let tok = &tokens[i];
            if tok.len() == 1 && tok.chars().next().is_some_and(|c| c.is_ascii_alphabetic()) {
                cmd = tok.chars().next().unwrap();
                i += 1;
                if cmd == 'Z' || cmd == 'z' {
                    if let (Some(cv), Some(sv)) = (cur_v, sub_start_v) {
                        if cv != sv {
                            net.add_segment(cv, sv, Vec2::ZERO, Vec2::ZERO);
                        }
                        cur = sub_start_pos;
                        cur_v = Some(sv);
                    }
                    continue;
                }
            }

            match cmd {
                'M' | 'm' => {
                    let (Some(x), Some(y)) = (parse_num(&tokens, &mut i), parse_num(&tokens, &mut i))
                    else {
                        break;
                    };
                    let p = if cmd == 'm' {
                        Vec2::new(cur.x + x, cur.y + y)
                    } else {
                        Vec2::new(x, y)
                    };
                    let v = net.add_vertex(p.x, p.y, 0.0);
                    cur = p;
                    sub_start_pos = p;
                    cur_v = Some(v);
                    sub_start_v = Some(v);
                    // Pasangan koordinat lanjutan setelah M/m diperlakukan sebagai L/l sesuai spesifikasi SVG.
                    cmd = if cmd == 'm' { 'l' } else { 'L' };
                }
                'L' | 'l' => {
                    let (Some(x), Some(y)) = (parse_num(&tokens, &mut i), parse_num(&tokens, &mut i))
                    else {
                        break;
                    };
                    let p = if cmd == 'l' {
                        Vec2::new(cur.x + x, cur.y + y)
                    } else {
                        Vec2::new(x, y)
                    };
                    if let Some(prev) = cur_v {
                        if (p.x - cur.x).hypot(p.y - cur.y) > 1e-4 {
                            let next_v = if let Some(sv) = sub_start_v {
                                if (p.x - sub_start_pos.x).hypot(p.y - sub_start_pos.y) < 1e-3 {
                                    sv
                                } else {
                                    net.add_vertex(p.x, p.y, 0.0)
                                }
                            } else {
                                net.add_vertex(p.x, p.y, 0.0)
                            };
                            if prev != next_v {
                                net.add_segment(prev, next_v, Vec2::ZERO, Vec2::ZERO);
                            }
                            cur = p;
                            cur_v = Some(next_v);
                        }
                    }
                }
                'H' | 'h' => {
                    let Some(x) = parse_num(&tokens, &mut i) else {
                        break;
                    };
                    let p = Vec2::new(if cmd == 'h' { cur.x + x } else { x }, cur.y);
                    if let Some(prev) = cur_v {
                        if (p.x - cur.x).abs() > 1e-4 {
                            let next_v = net.add_vertex(p.x, p.y, 0.0);
                            net.add_segment(prev, next_v, Vec2::ZERO, Vec2::ZERO);
                            cur = p;
                            cur_v = Some(next_v);
                        }
                    }
                }
                'V' | 'v' => {
                    let Some(y) = parse_num(&tokens, &mut i) else {
                        break;
                    };
                    let p = Vec2::new(cur.x, if cmd == 'v' { cur.y + y } else { y });
                    if let Some(prev) = cur_v {
                        if (p.y - cur.y).abs() > 1e-4 {
                            let next_v = net.add_vertex(p.x, p.y, 0.0);
                            net.add_segment(prev, next_v, Vec2::ZERO, Vec2::ZERO);
                            cur = p;
                            cur_v = Some(next_v);
                        }
                    }
                }
                'C' | 'c' => {
                    let (Some(x1), Some(y1), Some(x2), Some(y2), Some(x), Some(y)) = (
                        parse_num(&tokens, &mut i),
                        parse_num(&tokens, &mut i),
                        parse_num(&tokens, &mut i),
                        parse_num(&tokens, &mut i),
                        parse_num(&tokens, &mut i),
                        parse_num(&tokens, &mut i),
                    ) else {
                        break;
                    };
                    let (c1, c2, p) = if cmd == 'c' {
                        (
                            Vec2::new(cur.x + x1, cur.y + y1),
                            Vec2::new(cur.x + x2, cur.y + y2),
                            Vec2::new(cur.x + x, cur.y + y),
                        )
                    } else {
                        (Vec2::new(x1, y1), Vec2::new(x2, y2), Vec2::new(x, y))
                    };
                    if let Some(prev) = cur_v {
                        let next_v = if let Some(sv) = sub_start_v {
                            if (p.x - sub_start_pos.x).hypot(p.y - sub_start_pos.y) < 1e-3 {
                                sv
                            } else {
                                net.add_vertex(p.x, p.y, 0.0)
                            }
                        } else {
                            net.add_vertex(p.x, p.y, 0.0)
                        };
                        net.add_segment(
                            prev,
                            next_v,
                            Vec2::new(c1.x - cur.x, c1.y - cur.y),
                            Vec2::new(c2.x - p.x, c2.y - p.y),
                        );
                        cur = p;
                        cur_v = Some(next_v);
                    }
                }
                'Q' | 'q' => {
                    let (Some(qx), Some(qy), Some(x), Some(y)) = (
                        parse_num(&tokens, &mut i),
                        parse_num(&tokens, &mut i),
                        parse_num(&tokens, &mut i),
                        parse_num(&tokens, &mut i),
                    ) else {
                        break;
                    };
                    let (q, p) = if cmd == 'q' {
                        (
                            Vec2::new(cur.x + qx, cur.y + qy),
                            Vec2::new(cur.x + x, cur.y + y),
                        )
                    } else {
                        (Vec2::new(qx, qy), Vec2::new(x, y))
                    };
                    // Promosikan kuadratik (P0, Q, P) -> kubik eksak (C1 = P0 + 2/3*(Q-P0), C2 = P + 2/3*(Q-P))
                    if let Some(prev) = cur_v {
                        let next_v = net.add_vertex(p.x, p.y, 0.0);
                        net.add_segment(
                            prev,
                            next_v,
                            Vec2::new((q.x - cur.x) * (2.0 / 3.0), (q.y - cur.y) * (2.0 / 3.0)),
                            Vec2::new((q.x - p.x) * (2.0 / 3.0), (q.y - p.y) * (2.0 / 3.0)),
                        );
                        cur = p;
                        cur_v = Some(next_v);
                    }
                }
                _ => {
                    i += 1;
                }
            }
        }
        net
    }
}

fn tokenize_svg_path(d: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    let bytes = d.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        let b = bytes[i];
        if b.is_ascii_whitespace() || b == b',' {
            i += 1;
            continue;
        }
        if b.is_ascii_alphabetic() {
            tokens.push((b as char).to_string());
            i += 1;
            continue;
        }
        // Angka (termasuk tanda +/-, desimal, dan eksponen e/E)
        let start = i;
        if b == b'+' || b == b'-' {
            i += 1;
        }
        let mut seen_dot = false;
        while i < bytes.len() {
            let c = bytes[i];
            if c.is_ascii_digit() {
                i += 1;
            } else if c == b'.' && !seen_dot {
                seen_dot = true;
                i += 1;
            } else if (c == b'e' || c == b'E') && i > start {
                i += 1;
                if i < bytes.len() && (bytes[i] == b'+' || bytes[i] == b'-') {
                    i += 1;
                }
            } else {
                break;
            }
        }
        if i > start {
            tokens.push(d[start..i].to_string());
        } else {
            i += 1;
        }
    }
    tokens
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rect_to_vector_network_and_back_to_svg() {
        let net = VectorNetwork::from_shape_geometry(&ShapeGeometry::Rect, 200.0, 100.0, 12.0);
        assert_eq!(net.vertices.len(), 4);
        assert_eq!(net.segments.len(), 4);
        assert!((net.vertices[0].corner_radius - 12.0).abs() < 1e-4);

        let contours = net.extract_contours();
        assert_eq!(contours.len(), 1);
        assert!(contours[0].closed);
        assert_eq!(contours[0].edges.len(), 4);

        let svg = net.to_svg_path();
        assert!(svg.starts_with("M 0.00 0.00"));
        assert!(svg.ends_with('Z'));
    }

    #[test]
    fn split_segment_de_casteljau_preserves_midpoint() {
        let mut net = VectorNetwork::new();
        let a = net.add_vertex(0.0, 0.0, 0.0);
        let b = net.add_vertex(100.0, 0.0, 0.0);
        net.add_segment(a, b, Vec2::new(0.0, 80.0), Vec2::new(0.0, 80.0));

        // Pada t = 0.5, titik tengah kubik dengan P0=(0,0), C1=(0,80), C2=(100,80), P3=(100,0) adalah (50, 60)
        let mid_idx = net.split_segment(0, 0.5).expect("split must succeed");
        assert_eq!(net.segments.len(), 2);
        let mid = net.vertices[mid_idx];
        assert!((mid.x - 50.0).abs() < 1e-3);
        assert!((mid.y - 60.0).abs() < 1e-3);
    }

    #[test]
    fn bend_segment_moves_curve_through_target() {
        let mut net = VectorNetwork::new();
        let a = net.add_vertex(0.0, 0.0, 0.0);
        let b = net.add_vertex(100.0, 0.0, 0.0);
        net.add_segment(a, b, Vec2::ZERO, Vec2::ZERO);

        net.bend_segment(0, 0.5, Vec2::new(50.0, 40.0));
        let seg = net.segments[0];
        let p0 = net.vertices[seg.start].pos();
        let p3 = net.vertices[seg.end].pos();
        let c1 = Vec2::new(p0.x + seg.tangent_start.x, p0.y + seg.tangent_start.y);
        let c2 = Vec2::new(p3.x + seg.tangent_end.x, p3.y + seg.tangent_end.y);
        let t = 0.5_f32;
        let u = 1.0 - t;
        let bx = u * u * u * p0.x + 3.0 * u * u * t * c1.x + 3.0 * u * t * t * c2.x + t * t * t * p3.x;
        let by = u * u * u * p0.y + 3.0 * u * u * t * c1.y + 3.0 * u * t * t * c2.y + t * t * t * p3.y;
        assert!((bx - 50.0).abs() < 1e-3);
        assert!((by - 40.0).abs() < 1e-3);
    }

    #[test]
    fn parse_svg_path_roundtrip() {
        let net = VectorNetwork::from_svg_path("M 0 0 L 100 0 L 100 50 C 100 80 50 80 0 50 Z");
        assert_eq!(net.vertices.len(), 4);
        assert_eq!(net.segments.len(), 4);
        let contours = net.extract_contours();
        assert_eq!(contours.len(), 1);
        assert!(contours[0].closed);
    }
}
