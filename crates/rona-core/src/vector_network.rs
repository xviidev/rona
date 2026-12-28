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

/// Konstanta kappa: panjang handle bezier kubik untuk mendekati seperempat lingkaran.
const ELLIPSE_KAPPA: f32 = 0.552_284_8;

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

fn default_true() -> bool {
    true
}

/// Region tertutup di dalam `VectorNetwork` (Paint Bucket & Shape Builder).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct VectorRegion {
    /// Daftar loop pembentuk region; tiap loop berisi urutan indeks segmen.
    pub loops: Vec<Vec<usize>>,
    #[serde(default)]
    pub fill_rule: FillRule,
    /// `true` jika region diisi warna fill, `false` jika dilubangi lewat Paint Bucket.
    #[serde(default = "default_true")]
    pub filled: bool,
}

/// Titik profil ketebalan stroke variabel pada suatu segmen (`Shift+W`).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct WidthProfilePoint {
    pub seg_index: usize,
    /// Posisi parameter sepanjang segmen (`0.0..=1.0`).
    pub t: f32,
    /// Setengah lebar ke sisi kiri normal kurva (koordinat lokal).
    pub left_width: f32,
    /// Setengah lebar ke sisi kanan normal kurva (koordinat lokal).
    pub right_width: f32,
}

/// Face planar tertutup hasil deteksi topologi graf untuk Paint Bucket & Shape Builder.
#[derive(Debug, Clone, PartialEq)]
pub struct DetectedRegion {
    pub segment_indices: Vec<usize>,
    pub polygon: Vec<Vec2>,
    pub filled: bool,
    pub area: f32,
}

/// Satu segmen terorientasi pada kontur hasil ekstraksi `VectorNetwork::extract_contours`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ContourEdge {
    /// Indeks segmen asli di `VectorNetwork::segments`.
    pub seg_index: usize,
    /// `true` bila arah kontur terbalik terhadap orientasi asli `segments[seg_index]`.
    pub reversed: bool,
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

    /// Mengevaluasi posisi dan tangent sepanjang edge ini pada parameter `t` (`0.0..=1.0`).
    pub fn eval_point_and_tangent(&self, vertices: &[VectorVertex], t: f32) -> Option<(Vec2, Vec2)> {
        let vs = vertices.get(self.start)?;
        let ve = vertices.get(self.end)?;
        let p0 = vs.pos();
        let c1 = Vec2::new(vs.x + self.tangent_start.x, vs.y + self.tangent_start.y);
        let c2 = Vec2::new(ve.x + self.tangent_end.x, ve.y + self.tangent_end.y);
        let p3 = ve.pos();
        Some(eval_cubic_point_and_tangent(p0, c1, c2, p3, t))
    }

    /// Membangun tabel arc-length kumulatif (33 sampel) untuk kurva kubik edge ini.
    pub fn arc_length_lut(&self, vertices: &[VectorVertex]) -> [f32; 33] {
        let mut lut = [0.0_f32; 33];
        let (Some(vs), Some(ve)) = (vertices.get(self.start), vertices.get(self.end)) else {
            return lut;
        };
        let p0 = vs.pos();
        let c1 = Vec2::new(vs.x + self.tangent_start.x, vs.y + self.tangent_start.y);
        let c2 = Vec2::new(ve.x + self.tangent_end.x, ve.y + self.tangent_end.y);
        let p3 = ve.pos();
        let mut prev = p0;
        let mut acc = 0.0_f32;
        for (i, slot) in lut.iter_mut().enumerate().skip(1) {
            let t = i as f32 / 32.0;
            let (pt, _) = eval_cubic_point_and_tangent(p0, c1, c2, p3, t);
            acc += (pt.x - prev.x).hypot(pt.y - prev.y);
            *slot = acc;
            prev = pt;
        }
        lut
    }
}

/// Profil ketebalan kontinu berbasis *arc-length* untuk satu `VectorContour`.
#[derive(Debug, Clone)]
pub struct ContourWidthProfile {
    edge_luts: Vec<[f32; 33]>,
    edge_starts: Vec<f32>,
    total_len: f32,
    closed: bool,
    base: f32,
    /// Stop terurut `(arc_s, left_width, right_width)` sepanjang kontur.
    stops: Vec<(f32, f32, f32)>,
}

impl ContourWidthProfile {
    /// Panjang total kontur dalam koordinat lokal.
    pub fn total_length(&self) -> f32 {
        self.total_len
    }

    /// Panjang arc-length untuk edge ke-`edge_idx`.
    pub fn edge_length(&self, edge_idx: usize) -> f32 {
        self.edge_luts.get(edge_idx).map(|lut| lut[32]).unwrap_or(0.0)
    }

    /// Mengonversi `(edge_idx, edge_t)` menjadi posisi *arc-length* kumulatif di sepanjang kontur.
    pub fn arc_s_at(&self, edge_idx: usize, edge_t: f32) -> f32 {
        let start = self.edge_starts.get(edge_idx).copied().unwrap_or(0.0);
        let local = self
            .edge_luts
            .get(edge_idx)
            .map(|lut| lut_t_to_arc(lut, edge_t))
            .unwrap_or(0.0);
        start + local
    }

    /// Mengevaluasi `(left_width, right_width)` secara halus di posisi `(edge_idx, edge_t)`.
    pub fn eval_at_edge(&self, edge_idx: usize, edge_t: f32) -> (f32, f32) {
        self.eval_at_s(self.arc_s_at(edge_idx, edge_t))
    }

    /// Mengevaluasi `(left_width, right_width)` secara halus (smoothstep) pada *arc-length* `s`.
    pub fn eval_at_s(&self, s: f32) -> (f32, f32) {
        if self.stops.is_empty() || self.total_len <= 1e-4 {
            return (self.base, self.base);
        }
        if self.stops.len() == 1 {
            let s0 = self.stops[0];
            return (s0.1, s0.2);
        }
        let sc = if self.closed {
            s.rem_euclid(self.total_len)
        } else {
            s.clamp(0.0, self.total_len)
        };
        for w in self.stops.windows(2) {
            let (s0, l0, r0) = w[0];
            let (s1, l1, r1) = w[1];
            if sc >= s0 && sc <= s1 {
                let span = (s1 - s0).max(1e-4);
                let u = ((sc - s0) / span).clamp(0.0, 1.0);
                let sm = u * u * (3.0 - 2.0 * u);
                return (l0 + (l1 - l0) * sm, r0 + (r1 - r0) * sm);
            }
        }
        let last = self.stops.last().copied().unwrap_or((self.total_len, self.base, self.base));
        (last.1, last.2)
    }
}

fn lut_t_to_arc(lut: &[f32; 33], t: f32) -> f32 {
    let tc = t.clamp(0.0, 1.0) * 32.0;
    let i0 = (tc.floor() as usize).min(31);
    let frac = tc - i0 as f32;
    lut[i0] + (lut[i0 + 1] - lut[i0]) * frac
}

fn eval_cubic_point_and_tangent(p0: Vec2, c1: Vec2, c2: Vec2, p3: Vec2, t: f32) -> (Vec2, Vec2) {
    let tc = t.clamp(0.0, 1.0);
    let u = 1.0 - tc;
    let pt = Vec2::new(
        u * u * u * p0.x
            + 3.0 * u * u * tc * c1.x
            + 3.0 * u * tc * tc * c2.x
            + tc * tc * tc * p3.x,
        u * u * u * p0.y
            + 3.0 * u * u * tc * c1.y
            + 3.0 * u * tc * tc * c2.y
            + tc * tc * tc * p3.y,
    );
    let dtx = 3.0 * u * u * (c1.x - p0.x)
        + 6.0 * u * tc * (c2.x - c1.x)
        + 3.0 * tc * tc * (p3.x - c2.x);
    let dty = 3.0 * u * u * (c1.y - p0.y)
        + 6.0 * u * tc * (c2.y - c1.y)
        + 3.0 * tc * tc * (p3.y - c2.y);
    let tan = if dtx.hypot(dty) > 1e-4 {
        Vec2::new(dtx, dty)
    } else {
        let chord = Vec2::new(p3.x - p0.x, p3.y - p0.y);
        if chord.x.hypot(chord.y) > 1e-4 {
            chord
        } else {
            Vec2::new(1.0, 0.0)
        }
    };
    (pt, tan)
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
    /// Profil ketebalan stroke variabel (kosong = 100% GPU stroke normal tanpa overhead).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub width_profile: Vec<WidthProfilePoint>,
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

    /// Menghapus anchor interior `v_idx` gaya Adobe Illustrator (Pen `-`):
    /// bila vertex terhubung tepat ke 2 segmen dengan 2 tetangga berbeda, kedua tetangga
    /// disambung ulang dalam satu segmen kubik agar kontur tetap utuh.
    pub fn dissolve_vertex(&mut self, v_idx: usize) -> bool {
        if v_idx >= self.vertices.len() {
            return false;
        }
        let incident: Vec<(usize, VectorSegment)> = self
            .segments
            .iter()
            .enumerate()
            .filter(|(_, s)| s.start == v_idx || s.end == v_idx)
            .map(|(i, s)| (i, *s))
            .collect();
        if incident.len() == 2 {
            let s0 = incident[0].1;
            let s1 = incident[1].1;
            let (n0, t0) = if s0.start == v_idx {
                (s0.end, s0.tangent_end)
            } else {
                (s0.start, s0.tangent_start)
            };
            let (n1, t1) = if s1.start == v_idx {
                (s1.end, s1.tangent_end)
            } else {
                (s1.start, s1.tangent_start)
            };
            if n0 != n1 && n0 != v_idx && n1 != v_idx {
                let adj = |idx: usize| if idx > v_idx { idx - 1 } else { idx };
                self.remove_vertex(v_idx);
                let a = adj(n0);
                let b = adj(n1);
                let exists = self
                    .segments
                    .iter()
                    .any(|s| (s.start == a && s.end == b) || (s.start == b && s.end == a));
                if !exists {
                    self.add_segment(a, b, t0, t1);
                }
                return true;
            }
        }
        self.remove_vertex(v_idx);
        true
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
                    seg_index: seed,
                    reversed: true,
                    start: s0.end,
                    end: s0.start,
                    tangent_start: s0.tangent_end,
                    tangent_end: s0.tangent_start,
                }
            } else {
                ContourEdge {
                    seg_index: seed,
                    reversed: false,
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
                                seg_index: idx,
                                reversed: false,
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
                                seg_index: idx,
                                reversed: true,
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
                let kx = rx * ELLIPSE_KAPPA;
                let ky = ry * ELLIPSE_KAPPA;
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
                    Self::from_svg_path(d.fallback())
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
            if let Some(c) = tok
                .chars()
                .next()
                .filter(|c| tok.len() == 1 && c.is_ascii_alphabetic())
            {
                cmd = c;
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


impl VectorNetwork {

    /// Menghitung tight bounding box `[min_x, min_y, max_x, max_y]` termasuk titik ekstremum kurva kubik.
    pub fn tight_bounding_box(&self) -> Option<[f32; 4]> {
        if self.vertices.is_empty() {
            return None;
        }
        let mut min_x = f32::INFINITY;
        let mut min_y = f32::INFINITY;
        let mut max_x = f32::NEG_INFINITY;
        let mut max_y = f32::NEG_INFINITY;
        let mut include = |pt: Vec2| {
            if pt.x.is_finite() && pt.y.is_finite() {
                min_x = min_x.min(pt.x);
                min_y = min_y.min(pt.y);
                max_x = max_x.max(pt.x);
                max_y = max_y.max(pt.y);
            }
        };
        for v in &self.vertices {
            include(v.pos());
        }
        for si in 0..self.segments.len() {
            if !self.segments[si].is_straight() {
                const STEPS: usize = 24;
                for k in 1..STEPS {
                    let t = k as f32 / STEPS as f32;
                    if let Some((pt, _)) = self.eval_segment_point_and_tangent(si, t) {
                        include(pt);
                    }
                }
            }
        }
        if !min_x.is_finite() {
            return None;
        }
        Some([min_x, min_y, (max_x - min_x).max(1.0), (max_y - min_y).max(1.0)])
    }

    /// Menggeser seluruh vertex di ruang lokal sebanyak `(dx, dy)`.
    /// Menerapkan transformasi affine 2D `[a, b, c, d, tx, ty]` ke seluruh vertex & tangent Bézier.
    pub fn transform_affine(&mut self, m: [f32; 6]) {
        let [a, b, c, d, tx, ty] = m;
        for v in &mut self.vertices {
            let nx = a * v.x + c * v.y + tx;
            let ny = b * v.x + d * v.y + ty;
            v.x = nx;
            v.y = ny;
        }
        for s in &mut self.segments {
            let tsx = a * s.tangent_start.x + c * s.tangent_start.y;
            let tsy = b * s.tangent_start.x + d * s.tangent_start.y;
            s.tangent_start = Vec2::new(tsx, tsy);
            let tex = a * s.tangent_end.x + c * s.tangent_end.y;
            let tey = b * s.tangent_end.x + d * s.tangent_end.y;
            s.tangent_end = Vec2::new(tex, tey);
        }
    }

    pub fn translate(&mut self, dx: f32, dy: f32) {
        for v in &mut self.vertices {
            v.x += dx;
            v.y += dy;
        }
    }

    /// Mengembalikan `true` jika path memiliki titik profil lebar stroke variabel.
    pub fn has_variable_width(&self) -> bool {
        !self.width_profile.is_empty()
    }

    /// Menambah atau memperbarui titik ketebalan variabel pada `(seg_index, t)`.
    /// Jika titik berada di ujung segmen (vertex sambungan), titik lama pada vertex yang sama
    /// di segmen tetangga juga diperbarui agar tidak muncul duplikat.
    pub fn upsert_width_point(
        &mut self,
        seg_index: usize,
        t: f32,
        left_width: f32,
        right_width: f32,
    ) {
        if seg_index >= self.segments.len() {
            return;
        }
        let tc = t.clamp(0.0, 1.0);
        let lw = left_width.clamp(0.25, 400.0);
        let rw = right_width.clamp(0.25, 400.0);
        let target_vertex = if tc <= 0.02 {
            Some(self.segments[seg_index].start)
        } else if tc >= 0.98 {
            Some(self.segments[seg_index].end)
        } else {
            None
        };

        if let Some(existing) = self.width_profile.iter_mut().find(|p| {
            if p.seg_index == seg_index && (p.t - tc).abs() <= 0.06 {
                return true;
            }
            if let Some(tv) = target_vertex {
                if let Some(pseg) = self.segments.get(p.seg_index) {
                    let pv = if p.t <= 0.02 {
                        Some(pseg.start)
                    } else if p.t >= 0.98 {
                        Some(pseg.end)
                    } else {
                        None
                    };
                    return pv == Some(tv);
                }
            }
            false
        }) {
            existing.seg_index = seg_index;
            existing.t = tc;
            existing.left_width = lw;
            existing.right_width = rw;
        } else {
            self.width_profile.push(WidthProfilePoint {
                seg_index,
                t: tc,
                left_width: lw,
                right_width: rw,
            });
        }
        self.width_profile.sort_by(|a, b| {
            a.seg_index
                .cmp(&b.seg_index)
                .then_with(|| a.t.total_cmp(&b.t))
        });
    }

    /// Membangun profil ketebalan kontinu berbasis *arc-length* untuk satu `VectorContour`.
    /// Titik lebar pada vertex sambungan otomatis berlaku mulus bagi segmen kiri dan kanan
    /// tanpa patahan (*cliff*), dan kontur tertutup melakukan *wrap-around* mulus di sambungan loop.
    pub fn build_contour_width_profile(
        &self,
        contour: &VectorContour,
        default_half_width: f32,
    ) -> ContourWidthProfile {
        let base = default_half_width.max(0.25);
        let mut edge_luts = Vec::with_capacity(contour.edges.len());
        let mut edge_starts = Vec::with_capacity(contour.edges.len());
        let mut total_len = 0.0_f32;
        for edge in &contour.edges {
            edge_starts.push(total_len);
            let lut = edge.arc_length_lut(&self.vertices);
            total_len += lut[32];
            edge_luts.push(lut);
        }

        if total_len <= 1e-4 || self.width_profile.is_empty() {
            return ContourWidthProfile {
                edge_luts,
                edge_starts,
                total_len,
                closed: contour.closed,
                base,
                stops: Vec::new(),
            };
        }

        let mut raw_stops: Vec<(f32, f32, f32)> = Vec::new();
        for wp in &self.width_profile {
            let mut matched = false;
            for (ei, edge) in contour.edges.iter().enumerate() {
                if edge.seg_index == wp.seg_index {
                    let (et, lw, rw) = if edge.reversed {
                        (1.0 - wp.t.clamp(0.0, 1.0), wp.right_width, wp.left_width)
                    } else {
                        (wp.t.clamp(0.0, 1.0), wp.left_width, wp.right_width)
                    };
                    let s = edge_starts[ei] + lut_t_to_arc(&edge_luts[ei], et);
                    raw_stops.push((s, lw, rw));
                    matched = true;
                    break;
                }
            }
            if !matched {
                if let Some(seg) = self.segments.get(wp.seg_index) {
                    let v_opt = if wp.t <= 0.02 {
                        Some(seg.start)
                    } else if wp.t >= 0.98 {
                        Some(seg.end)
                    } else {
                        None
                    };
                    if let Some(v_idx) = v_opt {
                        let avg = 0.5 * (wp.left_width + wp.right_width);
                        for (ei, edge) in contour.edges.iter().enumerate() {
                            if edge.start == v_idx {
                                raw_stops.push((edge_starts[ei], avg, avg));
                                break;
                            } else if edge.end == v_idx {
                                raw_stops.push((edge_starts[ei] + edge_luts[ei][32], avg, avg));
                                break;
                            }
                        }
                    }
                }
            }
        }

        if raw_stops.is_empty() {
            return ContourWidthProfile {
                edge_luts,
                edge_starts,
                total_len,
                closed: contour.closed,
                base,
                stops: Vec::new(),
            };
        }

        if contour.closed {
            for st in &mut raw_stops {
                st.0 = st.0.rem_euclid(total_len);
            }
        }
        raw_stops.sort_by(|a, b| a.0.total_cmp(&b.0));

        let eps = (total_len * 1e-4).max(1e-3);
        let mut dedup: Vec<(f32, f32, f32)> = Vec::with_capacity(raw_stops.len() + 2);
        for st in raw_stops {
            if let Some(last) = dedup.last_mut() {
                if (st.0 - last.0).abs() <= eps {
                    *last = st;
                    continue;
                }
            }
            dedup.push(st);
        }

        let mut stops = Vec::with_capacity(dedup.len() + 2);
        if contour.closed {
            if dedup.len() == 1 {
                let (s0, l0, r0) = dedup[0];
                let opp = (s0 + total_len * 0.5).rem_euclid(total_len);
                let mut pair = vec![(s0, l0, r0), (opp, base, base)];
                pair.sort_by(|a, b| a.0.total_cmp(&b.0));
                let first = pair[0];
                let last = pair[1];
                stops.push((last.0 - total_len, last.1, last.2));
                stops.extend_from_slice(&pair);
                stops.push((first.0 + total_len, first.1, first.2));
            } else {
                let first = dedup[0];
                let last = *dedup.last().expect("dedup non-empty");
                stops.push((last.0 - total_len, last.1, last.2));
                stops.extend_from_slice(&dedup);
                stops.push((first.0 + total_len, first.1, first.2));
            }
        } else {
            if dedup[0].0 > eps {
                stops.push((0.0, base, base));
            }
            stops.extend_from_slice(&dedup);
            if dedup.last().is_some_and(|s| s.0 < total_len - eps) {
                stops.push((total_len, base, base));
            }
        }

        ContourWidthProfile {
            edge_luts,
            edge_starts,
            total_len,
            closed: contour.closed,
            base,
            stops,
        }
    }

    /// Mengevaluasi `(left_width, right_width)` secara kontinu berbasis *arc-length* lintas segmen
    /// pada `(seg_index, t)` dalam orientasi segmen asli `segments[seg_index]`.
    pub fn eval_width_at(&self, seg_index: usize, t: f32, default_half_width: f32) -> (f32, f32) {
        let base = default_half_width.max(0.25);
        if self.width_profile.is_empty() || seg_index >= self.segments.len() {
            return (base, base);
        }
        let tc = t.clamp(0.0, 1.0);
        for contour in self.extract_contours() {
            if let Some((ei, edge)) = contour
                .edges
                .iter()
                .enumerate()
                .find(|(_, e)| e.seg_index == seg_index)
            {
                let profile = self.build_contour_width_profile(&contour, base);
                let edge_t = if edge.reversed { 1.0 - tc } else { tc };
                let (lw, rw) = profile.eval_at_edge(ei, edge_t);
                return if edge.reversed { (rw, lw) } else { (lw, rw) };
            }
        }
        (base, base)
    }

    /// Mengevaluasi posisi & tangent lokal pada `(seg_index, t)`.
    pub fn eval_segment_point_and_tangent(&self, seg_index: usize, t: f32) -> Option<(Vec2, Vec2)> {
        let seg = self.segments.get(seg_index)?;
        let vs = self.vertices.get(seg.start)?;
        let ve = self.vertices.get(seg.end)?;
        let p0 = vs.pos();
        let c1 = Vec2::new(vs.x + seg.tangent_start.x, vs.y + seg.tangent_start.y);
        let c2 = Vec2::new(ve.x + seg.tangent_end.x, ve.y + seg.tangent_end.y);
        let p3 = ve.pos();
        let tc = t.clamp(0.0, 1.0);
        let u = 1.0 - tc;
        let pt = Vec2::new(
            u * u * u * p0.x
                + 3.0 * u * u * tc * c1.x
                + 3.0 * u * tc * tc * c2.x
                + tc * tc * tc * p3.x,
            u * u * u * p0.y
                + 3.0 * u * u * tc * c1.y
                + 3.0 * u * tc * tc * c2.y
                + tc * tc * tc * p3.y,
        );
        let dtx = 3.0 * u * u * (c1.x - p0.x)
            + 6.0 * u * tc * (c2.x - c1.x)
            + 3.0 * tc * tc * (p3.x - c2.x);
        let dty = 3.0 * u * u * (c1.y - p0.y)
            + 6.0 * u * tc * (c2.y - c1.y)
            + 3.0 * tc * tc * (p3.y - c2.y);
        let tan = if dtx.hypot(dty) > 1e-4 {
            Vec2::new(dtx, dty)
        } else {
            Vec2::new(p3.x - p0.x, p3.y - p0.y)
        };
        Some((pt, tan))
    }

    /// Mengekstrak seluruh face planar tertutup dari graf menggunakan traversal half-edge.
    pub fn extract_planar_regions(&self) -> Vec<DetectedRegion> {
        if self.vertices.len() < 3 || self.segments.len() < 3 {
            return Vec::new();
        }
        // Setiap segmen menghasilkan 2 half-edge: 2*i (start->end) dan 2*i+1 (end->start)
        let num_he = self.segments.len() * 2;
        let mut adj: Vec<Vec<(usize, f32)>> = vec![Vec::new(); self.vertices.len()];
        for (si, seg) in self.segments.iter().enumerate() {
            let (Some(vs), Some(ve)) = (self.vertices.get(seg.start), self.vertices.get(seg.end)) else {
                continue;
            };
            if seg.start == seg.end {
                continue;
            }
            let d_fwd = if seg.tangent_start.x.hypot(seg.tangent_start.y) > 1e-3 {
                seg.tangent_start
            } else {
                Vec2::new(ve.x - vs.x, ve.y - vs.y)
            };
            let d_rev = if seg.tangent_end.x.hypot(seg.tangent_end.y) > 1e-3 {
                seg.tangent_end
            } else {
                Vec2::new(vs.x - ve.x, vs.y - ve.y)
            };
            adj[seg.start].push((si * 2, d_fwd.y.atan2(d_fwd.x)));
            adj[seg.end].push((si * 2 + 1, d_rev.y.atan2(d_rev.x)));
        }
        for list in &mut adj {
            list.sort_by(|a, b| a.1.total_cmp(&b.1));
        }

        let mut visited = vec![false; num_he];
        let mut faces: Vec<DetectedRegion> = Vec::new();

        for start_he in 0..num_he {
            if visited[start_he] {
                continue;
            }
            let mut cur_he = start_he;
            let mut seg_indices = Vec::new();
            let mut poly = Vec::new();
            let mut valid = true;
            let mut guard = 0usize;

            loop {
                if visited[cur_he] || guard > num_he + 2 {
                    valid = false;
                    break;
                }
                visited[cur_he] = true;
                guard += 1;

                let si = cur_he / 2;
                let fwd = cur_he % 2 == 0;
                let seg = self.segments[si];
                seg_indices.push(si);

                // Sample 6 titik sepanjang segmen untuk poligon uji hit & area
                let steps = if seg.is_straight() { 1 } else { 6 };
                for st in 0..steps {
                    let t_raw = st as f32 / steps as f32;
                    let t = if fwd { t_raw } else { 1.0 - t_raw };
                    if let Some((pt, _)) = self.eval_segment_point_and_tangent(si, t) {
                        poly.push(pt);
                    }
                }

                let dst_v = if fwd { seg.end } else { seg.start };
                let twin_he = cur_he ^ 1;
                let list = &adj[dst_v];
                if list.len() < 2 {
                    valid = false;
                    break;
                }
                let Some(pos) = list.iter().position(|(he, _)| *he == twin_he) else {
                    valid = false;
                    break;
                };
                // Belok paling tajam ke kanan (counter-clockwise di Y-down) = face minimal
                let next_pos = if pos == 0 { list.len() - 1 } else { pos - 1 };
                cur_he = list[next_pos].0;
                if cur_he == start_he {
                    break;
                }
            }

            if !valid || seg_indices.len() < 3 || poly.len() < 3 {
                continue;
            }
            // Signed area (Y-down: positif = searah jarum jam = face interior, negatif = outer boundary)
            let signed_area = polygon_signed_area(&poly);
            if signed_area <= 1.0 {
                continue;
            }
            let mut key = seg_indices.clone();
            key.sort_unstable();
            key.dedup();
            // Hindari duplikat face yang sama
            if faces.iter().any(|f| {
                let mut fk = f.segment_indices.clone();
                fk.sort_unstable();
                fk.dedup();
                fk == key
            }) {
                continue;
            }

            let filled = if self.regions.is_empty() {
                true
            } else {
                self.regions.iter().any(|r| {
                    r.filled
                        && r.loops.iter().any(|lp| {
                            let mut lk = lp.clone();
                            lk.sort_unstable();
                            lk.dedup();
                            lk == key
                        })
                })
            };

            faces.push(DetectedRegion {
                segment_indices: seg_indices,
                polygon: poly,
                filled,
                area: signed_area,
            });
        }

        faces.sort_by(|a, b| a.area.total_cmp(&b.area));
        faces
    }

    /// Paint Bucket: toggle status `filled` pada face planar terkecil yang mengandung `pt`.
    pub fn toggle_region_at(&mut self, pt: Vec2) -> bool {
        let faces = self.extract_planar_regions();
        let Some(hit_idx) = faces.iter().position(|f| point_in_poly_2d(pt, &f.polygon)) else {
            return false;
        };
        if self.regions.is_empty() {
            self.regions = faces
                .iter()
                .enumerate()
                .map(|(i, f)| VectorRegion {
                    loops: vec![f.segment_indices.clone()],
                    fill_rule: FillRule::NonZero,
                    filled: i != hit_idx,
                })
                .collect();
            return true;
        }
        let mut target_key = faces[hit_idx].segment_indices.clone();
        target_key.sort_unstable();
        target_key.dedup();

        if let Some(reg) = self.regions.iter_mut().find(|r| {
            r.loops.iter().any(|lp| {
                let mut lk = lp.clone();
                lk.sort_unstable();
                lk.dedup();
                lk == target_key
            })
        }) {
            reg.filled = !reg.filled;
        } else {
            self.regions.push(VectorRegion {
                loops: vec![faces[hit_idx].segment_indices.clone()],
                fill_rule: FillRule::NonZero,
                filled: !faces[hit_idx].filled,
            });
        }
        true
    }

    /// Memecah seluruh perpotongan segmen (planarisasi) untuk Shape Builder.
    /// Mengembalikan jumlah titik potong baru yang disisipkan.
    pub fn planarize_intersections(&mut self) -> usize {
        const SAMPLES: usize = 12;
        let seg_count = self.segments.len();
        if seg_count < 2 {
            return 0;
        }
        let mut polylines: Vec<Vec<(f32, Vec2)>> = Vec::with_capacity(seg_count);
        for si in 0..seg_count {
            let mut pts = Vec::with_capacity(SAMPLES + 1);
            for k in 0..=SAMPLES {
                let t = k as f32 / SAMPLES as f32;
                if let Some((pt, _)) = self.eval_segment_point_and_tangent(si, t) {
                    pts.push((t, pt));
                }
            }
            polylines.push(pts);
        }

        let mut splits: Vec<Vec<f32>> = vec![Vec::new(); seg_count];
        let mut found = 0usize;
        for i in 0..seg_count {
            for j in (i + 1)..seg_count {
                let si = self.segments[i];
                let sj = self.segments[j];
                let pi = &polylines[i];
                let pj = &polylines[j];
                for a in 0..pi.len().saturating_sub(1) {
                    for b in 0..pj.len().saturating_sub(1) {
                        if let Some((u, v)) =
                            segment_intersection_2d(pi[a].1, pi[a + 1].1, pj[b].1, pj[b + 1].1)
                        {
                            let ti = pi[a].0 + (pi[a + 1].0 - pi[a].0) * u;
                            let tj = pj[b].0 + (pj[b + 1].0 - pj[b].0) * v;
                            // Abaikan ujung segmen yang memang bertetangga di vertex sama
                            let near_end_i = ti < 0.02 || ti > 0.98;
                            let near_end_j = tj < 0.02 || tj > 0.98;
                            let shares_vertex = si.start == sj.start
                                || si.start == sj.end
                                || si.end == sj.start
                                || si.end == sj.end;
                            if shares_vertex && near_end_i && near_end_j {
                                continue;
                            }
                            if !near_end_i {
                                splits[i].push(ti);
                            }
                            if !near_end_j {
                                splits[j].push(tj);
                            }
                            found += 1;
                        }
                    }
                }
            }
        }

        if found == 0 {
            return 0;
        }

        // Belah tiap segmen dari t terbesar ke terkecil agar parameter t yang tersisa tetap proporsional
        for (si, seg_splits) in splits.iter_mut().enumerate().take(seg_count) {
            let mut ts = std::mem::take(seg_splits);
            ts.sort_by(|a, b| b.total_cmp(a));
            ts.dedup_by(|a, b| (*a - *b).abs() < 0.02);
            let mut prev_t = 1.0_f32;
            for t in ts {
                let rel_t = (t / prev_t.max(1e-4)).clamp(0.02, 0.98);
                let _ = self.split_segment(si, rel_t);
                prev_t = t;
            }
        }

        // Las (weld) vertex yang berimpit dalam epsilon 0.5px agar topologi face menyatu sempurna
        self.weld_coincident_vertices(0.5);
        found
    }

    fn weld_coincident_vertices(&mut self, eps: f32) {
        let n = self.vertices.len();
        let mut remap: Vec<usize> = (0..n).collect();
        for i in 0..n {
            if remap[i] != i {
                continue;
            }
            for j in (i + 1)..n {
                if remap[j] == j {
                    let dx = self.vertices[i].x - self.vertices[j].x;
                    let dy = self.vertices[i].y - self.vertices[j].y;
                    if dx.hypot(dy) <= eps {
                        remap[j] = i;
                    }
                }
            }
        }
        for seg in &mut self.segments {
            seg.start = remap[seg.start];
            seg.end = remap[seg.end];
        }
        self.segments.retain(|s| s.start != s.end);
    }

    /// Shape Builder (Merge): gabungkan semua face yang dilewati garis drag `pts` dengan menghapus
    /// segmen dinding pembatas internal di antara face-face tersebut.
    pub fn shape_builder_merge_regions(&mut self, pts: &[Vec2]) -> bool {
        if pts.is_empty() {
            return false;
        }
        let faces = self.extract_planar_regions();
        if faces.len() < 2 {
            return false;
        }
        let mut touched: Vec<usize> = Vec::new();
        for &p in pts {
            if let Some(fi) = faces.iter().position(|f| point_in_poly_2d(p, &f.polygon)) {
                if !touched.contains(&fi) {
                    touched.push(fi);
                }
            }
        }
        if touched.len() < 2 {
            return false;
        }
        // Hitung berapa kali tiap segmen muncul di antara face-face yang disentuh
        let mut seg_counts = std::collections::HashMap::<usize, usize>::new();
        for &fi in &touched {
            let mut uniq = faces[fi].segment_indices.clone();
            uniq.sort_unstable();
            uniq.dedup();
            for si in uniq {
                *seg_counts.entry(si).or_insert(0) += 1;
            }
        }
        let mut to_remove: Vec<usize> = seg_counts
            .into_iter()
            .filter_map(|(si, cnt)| if cnt >= 2 { Some(si) } else { None })
            .collect();
        if to_remove.is_empty() {
            return false;
        }
        to_remove.sort_unstable();
        for si in to_remove.into_iter().rev() {
            self.remove_segment(si);
        }
        self.regions.clear();
        true
    }

    /// Shape Builder (Alt+Click Subtract): hapus face di bawah `pt` (menghapus segmen tepi ekslusifnya,
    /// atau melubanginya jika seluruh segmennya dipakai bersama oleh face tetangga).
    pub fn shape_builder_remove_region(&mut self, pt: Vec2) -> bool {
        let faces = self.extract_planar_regions();
        let Some(hit_idx) = faces.iter().position(|f| point_in_poly_2d(pt, &f.polygon)) else {
            return false;
        };
        let mut seg_usage = std::collections::HashMap::<usize, usize>::new();
        for f in &faces {
            let mut uniq = f.segment_indices.clone();
            uniq.sort_unstable();
            uniq.dedup();
            for si in uniq {
                *seg_usage.entry(si).or_insert(0) += 1;
            }
        }
        let mut exclusive: Vec<usize> = faces[hit_idx]
            .segment_indices
            .iter()
            .copied()
            .filter(|si| seg_usage.get(si).copied().unwrap_or(0) == 1)
            .collect();
        exclusive.sort_unstable();
        exclusive.dedup();
        if !exclusive.is_empty() {
            for si in exclusive.into_iter().rev() {
                self.remove_segment(si);
            }
            self.regions.clear();
            true
        } else {
            self.toggle_region_at(pt)
        }
    }
}

fn polygon_signed_area(poly: &[Vec2]) -> f32 {
    let n = poly.len();
    if n < 3 {
        return 0.0;
    }
    let mut sum = 0.0_f32;
    for i in 0..n {
        let a = poly[i];
        let b = poly[(i + 1) % n];
        sum += a.x * b.y - b.x * a.y;
    }
    sum * 0.5
}

fn point_in_poly_2d(pt: Vec2, poly: &[Vec2]) -> bool {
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

fn segment_intersection_2d(a: Vec2, b: Vec2, c: Vec2, d: Vec2) -> Option<(f32, f32)> {
    let r = Vec2::new(b.x - a.x, b.y - a.y);
    let s = Vec2::new(d.x - c.x, d.y - c.y);
    let denom = r.x * s.y - r.y * s.x;
    if denom.abs() < 1e-6 {
        return None;
    }
    let qp = Vec2::new(c.x - a.x, c.y - a.y);
    let t = (qp.x * s.y - qp.y * s.x) / denom;
    let u = (qp.x * r.y - qp.y * r.x) / denom;
    if (0.0..=1.0).contains(&t) && (0.0..=1.0).contains(&u) {
        Some((t, u))
    } else {
        None
    }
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

    #[test]
    fn planar_regions_paint_bucket_shape_builder_and_variable_width() {
        // Dua kotak bersebelahan berbagi dinding tengah: [0..100, 0..100] & [100..200, 0..100]
        let mut net = VectorNetwork::new();
        let v0 = net.add_vertex(0.0, 0.0, 0.0);
        let v1 = net.add_vertex(100.0, 0.0, 0.0);
        let v2 = net.add_vertex(200.0, 0.0, 0.0);
        let v3 = net.add_vertex(200.0, 100.0, 0.0);
        let v4 = net.add_vertex(100.0, 100.0, 0.0);
        let v5 = net.add_vertex(0.0, 100.0, 0.0);
        net.add_segment(v0, v1, Vec2::ZERO, Vec2::ZERO);
        net.add_segment(v1, v2, Vec2::ZERO, Vec2::ZERO);
        net.add_segment(v2, v3, Vec2::ZERO, Vec2::ZERO);
        net.add_segment(v3, v4, Vec2::ZERO, Vec2::ZERO);
        net.add_segment(v4, v5, Vec2::ZERO, Vec2::ZERO);
        net.add_segment(v5, v0, Vec2::ZERO, Vec2::ZERO);
        // Dinding tengah pemisah
        net.add_segment(v1, v4, Vec2::ZERO, Vec2::ZERO);

        let regions = net.extract_planar_regions();
        assert_eq!(regions.len(), 2, "harus mendeteksi 2 face planar");
        assert!(regions.iter().all(|r| r.filled));

        // 1. Paint Bucket toggle region kiri -> jadi tidak terisi
        assert!(net.toggle_region_at(Vec2::new(50.0, 50.0)));
        let regions_after = net.extract_planar_regions();
        assert_eq!(regions_after.iter().filter(|r| r.filled).count(), 1);

        // 2. Shape Builder merge kedua region -> menghapus dinding tengah, tersisa 1 face besar
        assert!(net.shape_builder_merge_regions(&[Vec2::new(50.0, 50.0), Vec2::new(150.0, 50.0)]));
        let merged = net.extract_planar_regions();
        assert_eq!(merged.len(), 1);
        assert!((merged[0].area - 20000.0).abs() < 10.0);

        // 3. Variable width profile interpolation
        assert!(!net.has_variable_width());
        net.upsert_width_point(0, 0.5, 16.0, 16.0);
        assert!(net.has_variable_width());
        let (lw, rw) = net.eval_width_at(0, 0.5, 4.0);
        assert!((lw - 16.0).abs() < 0.01 && (rw - 16.0).abs() < 0.01);
        let (lw0, _) = net.eval_width_at(0, 0.0, 4.0);
        // Pada loop tertutup, ujung segmen 0 melandai halus (tidak patah langsung ke 4.0)
        assert!(lw0 > 4.0 && lw0 < 16.0, "expected smooth closed-loop taper, got {lw0}");
    }

    #[test]
    fn variable_width_is_continuous_across_shared_vertex_and_closed_loop() {
        // 2-segment open chain: v0(0,0) -> v1(100,0) -> v2(200,0)
        let mut net = VectorNetwork::new();
        let v0 = net.add_vertex(0.0, 0.0, 0.0);
        let v1 = net.add_vertex(100.0, 0.0, 0.0);
        let v2 = net.add_vertex(200.0, 0.0, 0.0);
        net.add_segment(v0, v1, Vec2::ZERO, Vec2::ZERO);
        net.add_segment(v1, v2, Vec2::ZERO, Vec2::ZERO);

        // Place width point exactly on the shared vertex (end of seg 0)
        net.upsert_width_point(0, 1.0, 24.0, 24.0);
        let (lw_left, _) = net.eval_width_at(0, 1.0, 4.0);
        let (lw_right, _) = net.eval_width_at(1, 0.0, 4.0);
        assert!(
            (lw_left - 24.0).abs() < 0.05 && (lw_right - 24.0).abs() < 0.05,
            "shared vertex must not cliff-drop: left={lw_left}, right={lw_right}"
        );
        // Midpoint of seg 1 must smoothly taper halfway between 24.0 and 4.0 (= 14.0)
        let (lw_mid1, _) = net.eval_width_at(1, 0.5, 4.0);
        assert!((lw_mid1 - 14.0).abs() < 0.25, "expected ~14.0, got {lw_mid1}");
        // End of open contour tapers back to base 4.0
        let (lw_end, _) = net.eval_width_at(1, 1.0, 4.0);
        assert!((lw_end - 4.0).abs() < 0.05);

        // Upserting on seg 1 at t=0.0 updates the SAME shared vertex stop without duplicating
        net.upsert_width_point(1, 0.0, 30.0, 30.0);
        assert_eq!(net.width_profile.len(), 1);
        let (lw_updated, _) = net.eval_width_at(0, 1.0, 4.0);
        assert!((lw_updated - 30.0).abs() < 0.05);

        // Closed 4-segment square loop with 1 width point wraps smoothly without cliff
        let mut rect = VectorNetwork::from_shape_geometry(&ShapeGeometry::Rect, 100.0, 100.0, 0.0);
        rect.upsert_width_point(0, 0.0, 20.0, 20.0);
        let (l_start, _) = rect.eval_width_at(0, 0.0, 4.0);
        let (l_seam, _) = rect.eval_width_at(3, 1.0, 4.0);
        assert!(
            (l_start - l_seam).abs() < 0.1,
            "closed loop seam must match: start={l_start}, seam={l_seam}"
        );
    }

}
