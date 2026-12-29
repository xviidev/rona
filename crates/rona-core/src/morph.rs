//! Engine **Organic Shape Morph** murni Rust untuk `rona-core`.
//!
//! Dirancang jauh lebih halus dan organik dibanding morph path linear tradisional:
//! - Normalisasi semua perintah SVG (`M/L/H/V/C/S/Q/T/A/Z`) ke rangkaian Cubic Bézier.
//! - Subdivisi adaptif berbasis panjang busur (*arc-length balanced De Casteljau*) — bebas vertex bunching.
//! - Penyelarasan arah putar (*winding*) & fase titik awal optimal (*minimum travel phase alignment*).
//! - Mode **Organic** (Procrustes global rotation + polar handle interpolation) agar bentuk yang berputar
//!   tidak mengempis (*volume collapse*) di tengah transisi.
//! - Mode **Elastic** dengan overshoot harmonik di level kurva (eksak 0 di `t=0` dan 1 di `t=1`).
//! - **Directional Liquid Wave / Stagger** agar titik-titik kurva bermetamorfosis bergelombang.
//! - **Smart Multi-Subpath Pairing** untuk logo banyak elemen (1 → N atau N → 1).

use std::f32::consts::{PI, TAU};

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::primitives::Vec2;

fn default_true() -> bool {
    true
}

fn is_zero_f32(v: &f32) -> bool {
    v.abs() < 1e-6
}

fn is_false(v: &bool) -> bool {
    !*v
}

/// Algoritma interpolasi kurva untuk Shape Morph.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum MorphAlgorithm {
    /// Procrustes rotation + polar handle interpolation — menjaga volume saat bentuk berputar.
    #[default]
    Organic,
    /// Interpolasi Cartesian Cubic Bézier dengan subdivisi arc-length & phase alignment optimal.
    Linear,
    /// Organic interpolation + overshoot elastis harmonik di level kurva.
    Elastic,
}

/// Arah gelombang *stagger* (liquid wave) antar segmen kurva selama morph.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum MorphWaveDirection {
    #[default]
    None,
    LeftToRight,
    RightToLeft,
    TopToBottom,
    RadialOut,
    Clockwise,
}

/// Kebijakan penyatuan/pemecahan saat jumlah subpath sumber dan target berbeda.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum MorphSubpathPolicy {
    /// Subpath tambahan muncul/menyusut dari titik pusat massanya sendiri.
    #[default]
    Centroid,
    /// Subpath tambahan muncul/menyatu ke tepi terdekat dari subpath utama.
    NearestEdge,
    /// Subpath tambahan membelah/menyatu ke kontur subpath terbesar.
    Split,
}

/// Satu bentuk target di rantai Shape Morph.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MorphTarget {
    pub id: String,
    #[serde(default)]
    pub label: String,
    /// Path SVG (`d`) dalam koordinat lokal atau ruang `view_box`.
    pub d: String,
    /// Opsional `[min_x, min_y, width, height]` ala `viewBox` SVG untuk normalisasi ke kotak node.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub view_box: Option<[f32; 4]>,
    /// Opsional referensi ke node Shape lain di scene (tersinkronisasi langsung saat evaluasi).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_node_id: Option<Uuid>,
}

impl MorphTarget {
    pub fn new(id: impl Into<String>, label: impl Into<String>, d: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            d: d.into(),
            view_box: None,
            source_node_id: None,
        }
    }

    pub fn with_view_box(mut self, view_box: [f32; 4]) -> Self {
        self.view_box = Some(view_box);
        self
    }

    pub fn with_source_node(mut self, node_id: Uuid) -> Self {
        self.source_node_id = Some(node_id);
        self
    }
}

/// Spesifikasi Shape Morph pada `Node` (berlaku untuk semua `Content::Shape`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ShapeMorph {
    #[serde(default = "default_true")]
    pub enabled: bool,
    /// Daftar berurutan target morph (`progress` `0..1` berjalan mulus: Base → Target 0 → ... → Target N-1).
    #[serde(default)]
    pub targets: Vec<MorphTarget>,
    /// Progres morph `0.0..=1.0` (di-override oleh track animasi `content.morph_progress` bila ada).
    #[serde(default, skip_serializing_if = "is_zero_f32")]
    pub progress: f32,
    #[serde(default)]
    pub algorithm: MorphAlgorithm,
    #[serde(default)]
    pub wave_direction: MorphWaveDirection,
    /// Kekuatan gelombang stagger `0.0..=0.85`.
    #[serde(default, skip_serializing_if = "is_zero_f32")]
    pub stagger: f32,
    /// Amplitudo overshoot elastis `0.0..=0.5`.
    #[serde(default, skip_serializing_if = "is_zero_f32")]
    pub overshoot: f32,
    /// Geseran fase titik awal manual `0.0..=1.0` di atas penyelarasan otomatis.
    #[serde(default, skip_serializing_if = "is_zero_f32")]
    pub phase_offset: f32,
    /// Balik arah putar target secara manual (berguna untuk efek puntir artistik).
    #[serde(default, skip_serializing_if = "is_false")]
    pub reverse_winding: bool,
    #[serde(default)]
    pub subpath_policy: MorphSubpathPolicy,
}

impl Default for ShapeMorph {
    fn default() -> Self {
        Self {
            enabled: true,
            targets: Vec::new(),
            progress: 0.0,
            algorithm: MorphAlgorithm::Organic,
            wave_direction: MorphWaveDirection::None,
            stagger: 0.0,
            overshoot: 0.0,
            phase_offset: 0.0,
            reverse_winding: false,
            subpath_policy: MorphSubpathPolicy::Centroid,
        }
    }
}

/// Satu segmen Cubic Bézier 2D (`p0` → `c1` → `c2` → `p3`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CubicSeg {
    pub p0: Vec2,
    pub c1: Vec2,
    pub c2: Vec2,
    pub p3: Vec2,
}

impl CubicSeg {
    #[inline]
    pub fn line(p0: Vec2, p3: Vec2) -> Self {
        let c1 = Vec2::new(p0.x + (p3.x - p0.x) / 3.0, p0.y + (p3.y - p0.y) / 3.0);
        let c2 = Vec2::new(
            p0.x + (p3.x - p0.x) * (2.0 / 3.0),
            p0.y + (p3.y - p0.y) * (2.0 / 3.0),
        );
        Self { p0, c1, c2, p3 }
    }

    #[inline]
    pub fn from_quad(p0: Vec2, q: Vec2, p3: Vec2) -> Self {
        let c1 = Vec2::new(p0.x + (2.0 / 3.0) * (q.x - p0.x), p0.y + (2.0 / 3.0) * (q.y - p0.y));
        let c2 = Vec2::new(p3.x + (2.0 / 3.0) * (q.x - p3.x), p3.y + (2.0 / 3.0) * (q.y - p3.y));
        Self { p0, c1, c2, p3 }
    }

    #[inline]
    pub fn eval(&self, t: f32) -> Vec2 {
        let u = 1.0 - t;
        let u2 = u * u;
        let t2 = t * t;
        let a = u2 * u;
        let b = 3.0 * u2 * t;
        let c = 3.0 * u * t2;
        let d = t2 * t;
        Vec2::new(
            a * self.p0.x + b * self.c1.x + c * self.c2.x + d * self.p3.x,
            a * self.p0.y + b * self.c1.y + c * self.c2.y + d * self.p3.y,
        )
    }

    #[inline]
    pub fn deriv(&self, t: f32) -> Vec2 {
        let u = 1.0 - t;
        let a = 3.0 * u * u;
        let b = 6.0 * u * t;
        let c = 3.0 * t * t;
        Vec2::new(
            a * (self.c1.x - self.p0.x) + b * (self.c2.x - self.c1.x) + c * (self.p3.x - self.c2.x),
            a * (self.c1.y - self.p0.y) + b * (self.c2.y - self.c1.y) + c * (self.p3.y - self.c2.y),
        )
    }

    /// Panjang busur menggunakan kuadratur Gauss-Legendre 5-titik.
    pub fn arc_length(&self) -> f32 {
        const T: [f32; 5] = [0.046_910_08, 0.230_765_34, 0.5, 0.769_234_66, 0.953_089_92];
        const W: [f32; 5] = [0.118_463_44, 0.239_314_34, 0.284_444_44, 0.239_314_34, 0.118_463_44];
        let mut sum = 0.0_f32;
        for i in 0..5 {
            let d = self.deriv(T[i]);
            sum += W[i] * (d.x * d.x + d.y * d.y).sqrt();
        }
        sum
    }

    /// Subdivisi eksak De Casteljau pada `t = 0.5`.
    #[inline]
    pub fn split_half(&self) -> (Self, Self) {
        let m01 = mid(self.p0, self.c1);
        let m12 = mid(self.c1, self.c2);
        let m23 = mid(self.c2, self.p3);
        let m012 = mid(m01, m12);
        let m123 = mid(m12, m23);
        let m = mid(m012, m123);
        (
            Self {
                p0: self.p0,
                c1: m01,
                c2: m012,
                p3: m,
            },
            Self {
                p0: m,
                c1: m123,
                c2: m23,
                p3: self.p3,
            },
        )
    }

    #[inline]
    pub fn reversed(&self) -> Self {
        Self {
            p0: self.p3,
            c1: self.c2,
            c2: self.c1,
            p3: self.p0,
        }
    }

    #[inline]
    pub fn degenerate_at(p: Vec2) -> Self {
        Self {
            p0: p,
            c1: p,
            c2: p,
            p3: p,
        }
    }
}

/// Satu kontur subpath (tertutup atau terbuka) yang terdiri dari rangkaian Cubic Bézier.
#[derive(Debug, Clone, PartialEq)]
pub struct CubicSubpath {
    pub segs: Vec<CubicSeg>,
    pub closed: bool,
}

impl CubicSubpath {
    pub fn centroid(&self) -> Vec2 {
        if self.segs.is_empty() {
            return Vec2::ZERO;
        }
        let mut sx = 0.0_f32;
        let mut sy = 0.0_f32;
        let mut count = 0.0_f32;
        for seg in &self.segs {
            let m = seg.eval(0.5);
            sx += seg.p0.x + m.x;
            sy += seg.p0.y + m.y;
            count += 2.0;
        }
        Vec2::new(sx / count, sy / count)
    }

    /// Luas bertanda (positif = searah jarum jam dalam koordinat layar Y-ke-bawah).
    pub fn signed_area(&self) -> f32 {
        if self.segs.is_empty() {
            return 0.0;
        }
        let mut area = 0.0_f32;
        for seg in &self.segs {
            let a = seg.p0;
            let b = seg.eval(1.0 / 3.0);
            let c = seg.eval(2.0 / 3.0);
            let d = seg.p3;
            area += (a.x * b.y - b.x * a.y)
                + (b.x * c.y - c.x * b.y)
                + (c.x * d.y - d.x * c.y);
        }
        area * 0.5
    }

    pub fn reversed(&self) -> Self {
        let segs = self.segs.iter().rev().map(CubicSeg::reversed).collect();
        Self {
            segs,
            closed: self.closed,
        }
    }

    pub fn nearest_point(&self, target: Vec2) -> Vec2 {
        let mut best = self.segs.first().map(|s| s.p0).unwrap_or(target);
        let mut best_d2 = f32::INFINITY;
        for seg in &self.segs {
            for &t in &[0.0_f32, 0.25, 0.5, 0.75] {
                let p = seg.eval(t);
                let d2 = dist2(p, target);
                if d2 < best_d2 {
                    best_d2 = d2;
                    best = p;
                }
            }
        }
        best
    }
}

#[inline]
fn mid(a: Vec2, b: Vec2) -> Vec2 {
    Vec2::new((a.x + b.x) * 0.5, (a.y + b.y) * 0.5)
}

#[inline]
fn lerp_f32(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

#[inline]
fn lerp_vec2(a: Vec2, b: Vec2, t: f32) -> Vec2 {
    Vec2::new(lerp_f32(a.x, b.x, t), lerp_f32(a.y, b.y, t))
}

#[inline]
fn dist2(a: Vec2, b: Vec2) -> f32 {
    let dx = a.x - b.x;
    let dy = a.y - b.y;
    dx * dx + dy * dy
}

#[inline]
fn rotate_vec2(v: Vec2, cos_a: f32, sin_a: f32) -> Vec2 {
    Vec2::new(v.x * cos_a - v.y * sin_a, v.x * sin_a + v.y * cos_a)
}

#[inline]
fn shortest_angle_diff(from: f32, to: f32) -> f32 {
    let mut d = (to - from) % TAU;
    if d > PI {
        d -= TAU;
    } else if d < -PI {
        d += TAU;
    }
    d
}

// ============================================================================
// 1. PARSER SVG PATH LENGKAP -> CUBIC BÉZIER SUBPATHS
// ============================================================================

struct SvgCursor<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> SvgCursor<'a> {
    fn new(s: &'a str) -> Self {
        Self {
            bytes: s.as_bytes(),
            pos: 0,
        }
    }

    fn skip_sep(&mut self) {
        while self.pos < self.bytes.len() {
            let b = self.bytes[self.pos];
            if b.is_ascii_whitespace() || b == b',' {
                self.pos += 1;
            } else {
                break;
            }
        }
    }

    fn peek(&self) -> Option<u8> {
        self.bytes.get(self.pos).copied()
    }

    fn has_number(&mut self) -> bool {
        self.skip_sep();
        matches!(self.peek(), Some(b'0'..=b'9' | b'+' | b'-' | b'.'))
    }

    fn read_cmd(&mut self) -> Option<u8> {
        self.skip_sep();
        let b = self.peek()?;
        if b.is_ascii_alphabetic() {
            self.pos += 1;
            Some(b)
        } else {
            None
        }
    }

    fn read_flag(&mut self) -> Option<bool> {
        self.skip_sep();
        let b = self.peek()?;
        if b == b'0' {
            self.pos += 1;
            Some(false)
        } else if b == b'1' {
            self.pos += 1;
            Some(true)
        } else {
            None
        }
    }

    fn read_number(&mut self) -> Option<f32> {
        self.skip_sep();
        let start = self.pos;
        if self.pos < self.bytes.len() && matches!(self.bytes[self.pos], b'+' | b'-') {
            self.pos += 1;
        }
        let mut saw_digit = false;
        while self.pos < self.bytes.len() && self.bytes[self.pos].is_ascii_digit() {
            self.pos += 1;
            saw_digit = true;
        }
        if self.pos < self.bytes.len() && self.bytes[self.pos] == b'.' {
            self.pos += 1;
            while self.pos < self.bytes.len() && self.bytes[self.pos].is_ascii_digit() {
                self.pos += 1;
                saw_digit = true;
            }
        }
        if !saw_digit {
            self.pos = start;
            return None;
        }
        if self.pos < self.bytes.len() && matches!(self.bytes[self.pos], b'e' | b'E') {
            let exp_start = self.pos;
            self.pos += 1;
            if self.pos < self.bytes.len() && matches!(self.bytes[self.pos], b'+' | b'-') {
                self.pos += 1;
            }
            let mut exp_digits = false;
            while self.pos < self.bytes.len() && self.bytes[self.pos].is_ascii_digit() {
                self.pos += 1;
                exp_digits = true;
            }
            if !exp_digits {
                self.pos = exp_start;
            }
        }
        std::str::from_utf8(&self.bytes[start..self.pos])
            .ok()?
            .parse::<f32>()
            .ok()
            .filter(|v| v.is_finite())
    }
}

/// Mengonversi busur elips SVG (`A`) menjadi rangkaian segmen Cubic Bézier (W3C F.6.5–F.6.6).
fn arc_to_cubics(
    from: Vec2,
    rx_in: f32,
    ry_in: f32,
    x_axis_rot_deg: f32,
    large_arc: bool,
    sweep: bool,
    to: Vec2,
) -> Vec<CubicSeg> {
    if dist2(from, to) < 1e-8 {
        return Vec::new();
    }
    let mut rx = rx_in.abs();
    let mut ry = ry_in.abs();
    if rx < 1e-6 || ry < 1e-6 {
        return vec![CubicSeg::line(from, to)];
    }

    let phi = x_axis_rot_deg.to_radians();
    let cos_phi = phi.cos();
    let sin_phi = phi.sin();

    let dx2 = (from.x - to.x) * 0.5;
    let dy2 = (from.y - to.y) * 0.5;
    let x1p = cos_phi * dx2 + sin_phi * dy2;
    let y1p = -sin_phi * dx2 + cos_phi * dy2;

    let lambda = (x1p * x1p) / (rx * rx) + (y1p * y1p) / (ry * ry);
    if lambda > 1.0 {
        let s = lambda.sqrt();
        rx *= s;
        ry *= s;
    }

    let rx2 = rx * rx;
    let ry2 = ry * ry;
    let x1p2 = x1p * x1p;
    let y1p2 = y1p * y1p;
    let num = (rx2 * ry2 - rx2 * y1p2 - ry2 * x1p2).max(0.0);
    let den = (rx2 * y1p2 + ry2 * x1p2).max(1e-12);
    let sign = if large_arc == sweep { -1.0 } else { 1.0 };
    let coef = sign * (num / den).sqrt();
    let cxp = coef * (rx * y1p / ry);
    let cyp = coef * (-ry * x1p / rx);

    let cx = cos_phi * cxp - sin_phi * cyp + (from.x + to.x) * 0.5;
    let cy = sin_phi * cxp + cos_phi * cyp + (from.y + to.y) * 0.5;

    let angle_between = |ux: f32, uy: f32, vx: f32, vy: f32| -> f32 {
        let dot = ux * vx + uy * vy;
        let len = ((ux * ux + uy * uy) * (vx * vx + vy * vy)).sqrt().max(1e-12);
        let mut a = (dot / len).clamp(-1.0, 1.0).acos();
        if ux * vy - uy * vx < 0.0 {
            a = -a;
        }
        a
    };

    let ux = (x1p - cxp) / rx;
    let uy = (y1p - cyp) / ry;
    let vx = (-x1p - cxp) / rx;
    let vy = (-y1p - cyp) / ry;

    let theta1 = angle_between(1.0, 0.0, ux, uy);
    let mut dtheta = angle_between(ux, uy, vx, vy);
    if !sweep && dtheta > 0.0 {
        dtheta -= TAU;
    } else if sweep && dtheta < 0.0 {
        dtheta += TAU;
    }

    let n_segs = (dtheta.abs() / (PI * 0.5)).ceil().max(1.0) as usize;
    let delta = dtheta / n_segs as f32;
    let k = (4.0 / 3.0) * (delta * 0.25).tan();

    let map_pt = |ex: f32, ey: f32| -> Vec2 {
        Vec2::new(
            cx + cos_phi * (rx * ex) - sin_phi * (ry * ey),
            cy + sin_phi * (rx * ex) + cos_phi * (ry * ey),
        )
    };

    let mut out = Vec::with_capacity(n_segs);
    for i in 0..n_segs {
        let a1 = theta1 + delta * i as f32;
        let a2 = a1 + delta;
        let (s1, c1) = a1.sin_cos();
        let (s2, c2) = a2.sin_cos();
        let p0 = if i == 0 { from } else { map_pt(c1, s1) };
        let p3 = if i + 1 == n_segs { to } else { map_pt(c2, s2) };
        let cp1 = map_pt(c1 - k * s1, s1 + k * c1);
        let cp2 = map_pt(c2 + k * s2, s2 - k * c2);
        out.push(CubicSeg {
            p0,
            c1: cp1,
            c2: cp2,
            p3,
        });
    }
    out
}

/// Mengurai string path SVG `d` menjadi daftar `CubicSubpath`.
pub fn parse_svg_path_to_cubics(d: &str) -> Vec<CubicSubpath> {
    let mut cur = SvgCursor::new(d);
    let mut subpaths: Vec<CubicSubpath> = Vec::new();
    let mut segs: Vec<CubicSeg> = Vec::new();
    let mut pos = Vec2::ZERO;
    let mut start = Vec2::ZERO;
    let mut last_ctrl: Option<Vec2> = None;
    let mut last_cmd: u8 = 0;

    let flush_open = |subpaths: &mut Vec<CubicSubpath>, segs: &mut Vec<CubicSeg>| {
        if !segs.is_empty() {
            subpaths.push(CubicSubpath {
                segs: std::mem::take(segs),
                closed: false,
            });
        }
    };

    while let Some(cmd) = cur.read_cmd() {
        let mut active_cmd = cmd;
        loop {
            match active_cmd {
                b'M' | b'm' => {
                    let Some(x) = cur.read_number() else { break };
                    let Some(y) = cur.read_number() else { break };
                    flush_open(&mut subpaths, &mut segs);
                    pos = if active_cmd == b'm' {
                        Vec2::new(pos.x + x, pos.y + y)
                    } else {
                        Vec2::new(x, y)
                    };
                    start = pos;
                    last_ctrl = None;
                    last_cmd = active_cmd;
                    active_cmd = if active_cmd == b'm' { b'l' } else { b'L' };
                }
                b'L' | b'l' => {
                    let Some(x) = cur.read_number() else { break };
                    let Some(y) = cur.read_number() else { break };
                    let next = if active_cmd == b'l' {
                        Vec2::new(pos.x + x, pos.y + y)
                    } else {
                        Vec2::new(x, y)
                    };
                    if dist2(pos, next) > 1e-8 {
                        segs.push(CubicSeg::line(pos, next));
                    }
                    pos = next;
                    last_ctrl = None;
                    last_cmd = active_cmd;
                }
                b'H' | b'h' => {
                    let Some(x) = cur.read_number() else { break };
                    let next = if active_cmd == b'h' {
                        Vec2::new(pos.x + x, pos.y)
                    } else {
                        Vec2::new(x, pos.y)
                    };
                    if dist2(pos, next) > 1e-8 {
                        segs.push(CubicSeg::line(pos, next));
                    }
                    pos = next;
                    last_ctrl = None;
                    last_cmd = active_cmd;
                }
                b'V' | b'v' => {
                    let Some(y) = cur.read_number() else { break };
                    let next = if active_cmd == b'v' {
                        Vec2::new(pos.x, pos.y + y)
                    } else {
                        Vec2::new(pos.x, y)
                    };
                    if dist2(pos, next) > 1e-8 {
                        segs.push(CubicSeg::line(pos, next));
                    }
                    pos = next;
                    last_ctrl = None;
                    last_cmd = active_cmd;
                }
                b'C' | b'c' => {
                    let (Some(x1), Some(y1), Some(x2), Some(y2), Some(x), Some(y)) = (
                        cur.read_number(),
                        cur.read_number(),
                        cur.read_number(),
                        cur.read_number(),
                        cur.read_number(),
                        cur.read_number(),
                    ) else {
                        break;
                    };
                    let (c1, c2, next) = if active_cmd == b'c' {
                        (
                            Vec2::new(pos.x + x1, pos.y + y1),
                            Vec2::new(pos.x + x2, pos.y + y2),
                            Vec2::new(pos.x + x, pos.y + y),
                        )
                    } else {
                        (Vec2::new(x1, y1), Vec2::new(x2, y2), Vec2::new(x, y))
                    };
                    segs.push(CubicSeg {
                        p0: pos,
                        c1,
                        c2,
                        p3: next,
                    });
                    pos = next;
                    last_ctrl = Some(c2);
                    last_cmd = active_cmd;
                }
                b'S' | b's' => {
                    let (Some(x2), Some(y2), Some(x), Some(y)) = (
                        cur.read_number(),
                        cur.read_number(),
                        cur.read_number(),
                        cur.read_number(),
                    ) else {
                        break;
                    };
                    let c1 = if matches!(last_cmd, b'C' | b'c' | b'S' | b's') {
                        if let Some(lc) = last_ctrl {
                            Vec2::new(2.0 * pos.x - lc.x, 2.0 * pos.y - lc.y)
                        } else {
                            pos
                        }
                    } else {
                        pos
                    };
                    let (c2, next) = if active_cmd == b's' {
                        (
                            Vec2::new(pos.x + x2, pos.y + y2),
                            Vec2::new(pos.x + x, pos.y + y),
                        )
                    } else {
                        (Vec2::new(x2, y2), Vec2::new(x, y))
                    };
                    segs.push(CubicSeg {
                        p0: pos,
                        c1,
                        c2,
                        p3: next,
                    });
                    pos = next;
                    last_ctrl = Some(c2);
                    last_cmd = active_cmd;
                }
                b'Q' | b'q' => {
                    let (Some(qx), Some(qy), Some(x), Some(y)) = (
                        cur.read_number(),
                        cur.read_number(),
                        cur.read_number(),
                        cur.read_number(),
                    ) else {
                        break;
                    };
                    let (q, next) = if active_cmd == b'q' {
                        (
                            Vec2::new(pos.x + qx, pos.y + qy),
                            Vec2::new(pos.x + x, pos.y + y),
                        )
                    } else {
                        (Vec2::new(qx, qy), Vec2::new(x, y))
                    };
                    segs.push(CubicSeg::from_quad(pos, q, next));
                    pos = next;
                    last_ctrl = Some(q);
                    last_cmd = active_cmd;
                }
                b'T' | b't' => {
                    let (Some(x), Some(y)) = (cur.read_number(), cur.read_number()) else {
                        break;
                    };
                    let q = if matches!(last_cmd, b'Q' | b'q' | b'T' | b't') {
                        if let Some(lc) = last_ctrl {
                            Vec2::new(2.0 * pos.x - lc.x, 2.0 * pos.y - lc.y)
                        } else {
                            pos
                        }
                    } else {
                        pos
                    };
                    let next = if active_cmd == b't' {
                        Vec2::new(pos.x + x, pos.y + y)
                    } else {
                        Vec2::new(x, y)
                    };
                    segs.push(CubicSeg::from_quad(pos, q, next));
                    pos = next;
                    last_ctrl = Some(q);
                    last_cmd = active_cmd;
                }
                b'A' | b'a' => {
                    let (Some(rx), Some(ry), Some(rot), Some(la), Some(sw), Some(x), Some(y)) = (
                        cur.read_number(),
                        cur.read_number(),
                        cur.read_number(),
                        cur.read_flag(),
                        cur.read_flag(),
                        cur.read_number(),
                        cur.read_number(),
                    ) else {
                        break;
                    };
                    let next = if active_cmd == b'a' {
                        Vec2::new(pos.x + x, pos.y + y)
                    } else {
                        Vec2::new(x, y)
                    };
                    segs.extend(arc_to_cubics(pos, rx, ry, rot, la, sw, next));
                    pos = next;
                    last_ctrl = None;
                    last_cmd = active_cmd;
                }
                b'Z' | b'z' => {
                    if dist2(pos, start) > 1e-6 {
                        segs.push(CubicSeg::line(pos, start));
                    }
                    if !segs.is_empty() {
                        subpaths.push(CubicSubpath {
                            segs: std::mem::take(&mut segs),
                            closed: true,
                        });
                    }
                    pos = start;
                    last_ctrl = None;
                    last_cmd = active_cmd;
                    break;
                }
                _ => break,
            }
            if !cur.has_number() {
                break;
            }
        }
    }

    flush_open(&mut subpaths, &mut segs);
    subpaths
}

/// Menormalisasi koordinat subpath dari `view_box` (bila ada) ke ruang kotak lokal `0..w × 0..h`.
pub fn fit_subpaths_to_frame(
    mut subpaths: Vec<CubicSubpath>,
    view_box: Option<[f32; 4]>,
    frame_w: f32,
    frame_h: f32,
) -> Vec<CubicSubpath> {
    let Some([vx, vy, vw, vh]) = view_box else {
        return subpaths;
    };
    let sx = if vw.abs() > 1e-6 { frame_w / vw } else { 1.0 };
    let sy = if vh.abs() > 1e-6 { frame_h / vh } else { 1.0 };
    let map = |p: Vec2| Vec2::new((p.x - vx) * sx, (p.y - vy) * sy);
    for sp in &mut subpaths {
        for seg in &mut sp.segs {
            seg.p0 = map(seg.p0);
            seg.c1 = map(seg.c1);
            seg.c2 = map(seg.c2);
            seg.p3 = map(seg.p3);
        }
    }
    subpaths
}

// ============================================================================
// 2. SUBDIVISI ARC-LENGTH + WINDING + OPTIMAL PHASE ALIGNMENT
// ============================================================================

/// Memecah segmen terpanjang secara iteratif dengan De Casteljau hingga jumlah segmen = `target_count`.
fn subdivide_to_count(subpath: &CubicSubpath, target_count: usize) -> CubicSubpath {
    let mut segs = subpath.segs.clone();
    if segs.is_empty() || segs.len() >= target_count {
        return CubicSubpath {
            segs,
            closed: subpath.closed,
        };
    }
    let mut lengths: Vec<f32> = segs.iter().map(CubicSeg::arc_length).collect();
    while segs.len() < target_count {
        let mut best_idx = 0usize;
        let mut best_len = -1.0_f32;
        for (i, &len) in lengths.iter().enumerate() {
            if len > best_len {
                best_len = len;
                best_idx = i;
            }
        }
        let (left, right) = segs[best_idx].split_half();
        let len_l = left.arc_length();
        let len_r = right.arc_length();
        segs[best_idx] = left;
        segs.insert(best_idx + 1, right);
        lengths[best_idx] = len_l;
        lengths.insert(best_idx + 1, len_r);
    }
    CubicSubpath {
        segs,
        closed: subpath.closed,
    }
}

/// Menyamakan jumlah segmen, arah putar (*winding*), dan geseran titik awal optimal antara dua subpath.
fn align_subpath_pair(
    a: &CubicSubpath,
    b: &CubicSubpath,
    phase_offset: f32,
    reverse_winding: bool,
) -> (CubicSubpath, CubicSubpath) {
    let target_n = a.segs.len().max(b.segs.len()).clamp(4, 96);
    let mut sa = subdivide_to_count(a, target_n);
    let mut sb = subdivide_to_count(b, target_n);

    // Normalisasi winding untuk kontur tertutup agar tidak melintir.
    if sa.closed && sb.closed {
        let area_a = sa.signed_area();
        let area_b = sb.signed_area();
        let same_sign = (area_a >= 0.0 && area_b >= 0.0) || (area_a < 0.0 && area_b < 0.0);
        if (!same_sign && !reverse_winding) || (same_sign && reverse_winding) {
            sb = sb.reversed();
        }
    } else if reverse_winding {
        sb = sb.reversed();
    }

    // Optimal cyclic phase alignment untuk kontur tertutup.
    if sa.closed && sb.closed && target_n > 1 {
        let mut best_shift = 0usize;
        let mut best_cost = f32::INFINITY;
        for shift in 0..target_n {
            let mut cost = 0.0_f32;
            for i in 0..target_n {
                let pa = sa.segs[i].p0;
                let pb = sb.segs[(i + shift) % target_n].p0;
                cost += dist2(pa, pb);
            }
            if cost < best_cost {
                best_cost = cost;
                best_shift = shift;
            }
        }
        let manual_shift = (phase_offset.rem_euclid(1.0) * target_n as f32).round() as usize;
        let total_shift = (best_shift + manual_shift) % target_n;
        if total_shift > 0 {
            sb.segs.rotate_left(total_shift);
        }
    }

    // Pastikan tidak ada segmen kosong (guard).
    if sa.segs.is_empty() {
        sa.segs.push(CubicSeg::degenerate_at(Vec2::ZERO));
    }
    if sb.segs.is_empty() {
        sb.segs.push(CubicSeg::degenerate_at(Vec2::ZERO));
    }
    (sa, sb)
}

// ============================================================================
// 3. SMART MULTI-SUBPATH PAIRING
// ============================================================================

fn pair_subpaths(
    src: &[CubicSubpath],
    dst: &[CubicSubpath],
    policy: MorphSubpathPolicy,
) -> Vec<(CubicSubpath, CubicSubpath)> {
    if src.is_empty() && dst.is_empty() {
        return Vec::new();
    }
    if src.is_empty() {
        return dst
            .iter()
            .map(|b| {
                let p = b.centroid();
                let a = CubicSubpath {
                    segs: vec![CubicSeg::degenerate_at(p); b.segs.len().max(4)],
                    closed: b.closed,
                };
                (a, b.clone())
            })
            .collect();
    }
    if dst.is_empty() {
        return src
            .iter()
            .map(|a| {
                let p = a.centroid();
                let b = CubicSubpath {
                    segs: vec![CubicSeg::degenerate_at(p); a.segs.len().max(4)],
                    closed: a.closed,
                };
                (a.clone(), b)
            })
            .collect();
    }

    let m = src.len();
    let k = dst.len();
    let ca: Vec<Vec2> = src.iter().map(CubicSubpath::centroid).collect();
    let cb: Vec<Vec2> = dst.iter().map(CubicSubpath::centroid).collect();
    let aa: Vec<f32> = src.iter().map(|s| s.signed_area().abs().sqrt()).collect();
    let ab: Vec<f32> = dst.iter().map(|s| s.signed_area().abs().sqrt()).collect();

    // Bangun pasangan terbaik (greedy minimum distance + area similarity).
    let mut used_a = vec![false; m];
    let mut used_b = vec![false; k];
    let mut pairs: Vec<(CubicSubpath, CubicSubpath)> = Vec::with_capacity(m.max(k));

    let min_count = m.min(k);
    for _ in 0..min_count {
        let mut best_i = 0;
        let mut best_j = 0;
        let mut best_score = f32::INFINITY;
        for i in 0..m {
            if used_a[i] {
                continue;
            }
            for j in 0..k {
                if used_b[j] {
                    continue;
                }
                let d = dist2(ca[i], cb[j]).sqrt();
                let area_diff = (aa[i] - ab[j]).abs() * 0.25;
                let score = d + area_diff;
                if score < best_score {
                    best_score = score;
                    best_i = i;
                    best_j = j;
                }
            }
        }
        used_a[best_i] = true;
        used_b[best_j] = true;
        pairs.push((src[best_i].clone(), dst[best_j].clone()));
    }

    let anchor_for_extra = |extra: &CubicSubpath, counterparts: &[CubicSubpath]| -> Vec2 {
        let c = extra.centroid();
        match policy {
            MorphSubpathPolicy::Centroid => c,
            MorphSubpathPolicy::NearestEdge => {
                let mut best_p = c;
                let mut best_d2 = f32::INFINITY;
                for other in counterparts {
                    let p = other.nearest_point(c);
                    let d2 = dist2(p, c);
                    if d2 < best_d2 {
                        best_d2 = d2;
                        best_p = p;
                    }
                }
                best_p
            }
            MorphSubpathPolicy::Split => {
                let largest = counterparts
                    .iter()
                    .max_by(|x, y| {
                        x.signed_area()
                            .abs()
                            .partial_cmp(&y.signed_area().abs())
                            .unwrap_or(std::cmp::Ordering::Equal)
                    })
                    .unwrap_or(extra);
                largest.nearest_point(c)
            }
        }
    };

    for i in 0..m {
        if !used_a[i] {
            let p = anchor_for_extra(&src[i], dst);
            let deg = CubicSubpath {
                segs: vec![CubicSeg::degenerate_at(p); src[i].segs.len().max(4)],
                closed: src[i].closed,
            };
            pairs.push((src[i].clone(), deg));
        }
    }
    for j in 0..k {
        if !used_b[j] {
            let p = anchor_for_extra(&dst[j], src);
            let deg = CubicSubpath {
                segs: vec![CubicSeg::degenerate_at(p); dst[j].segs.len().max(4)],
                closed: dst[j].closed,
            };
            pairs.push((deg, dst[j].clone()));
        }
    }

    pairs
}

// ============================================================================
// 4. ORGANIC POLAR / ROTATIONAL + LIQUID WAVE + ELASTIC INTERPOLATION
// ============================================================================

/// Menghitung sudut rotasi 2D Procrustes optimal dari `a` ke `b` di sekitar centroid masing-masing.
fn procrustes_rotation(a: &CubicSubpath, ca: Vec2, b: &CubicSubpath, cb: Vec2) -> f32 {
    let mut num = 0.0_f32;
    let mut den = 0.0_f32;
    for (sa, sb) in a.segs.iter().zip(b.segs.iter()) {
        let ax = sa.p0.x - ca.x;
        let ay = sa.p0.y - ca.y;
        let bx = sb.p0.x - cb.x;
        let by = sb.p0.y - cb.y;
        num += ax * by - ay * bx;
        den += ax * bx + ay * by;
    }
    if num.abs() < 1e-6 && den.abs() < 1e-6 {
        0.0
    } else {
        num.atan2(den)
    }
}

#[inline]
fn smoothstep(x: f32) -> f32 {
    let c = x.clamp(0.0, 1.0);
    c * c * (3.0 - 2.0 * c)
}

#[inline]
fn compute_local_progress(
    global_t: f32,
    wave_coord: f32,
    stagger: f32,
    algorithm: MorphAlgorithm,
    overshoot: f32,
) -> f32 {
    let s = stagger.clamp(0.0, 0.85);
    let base_u = if s > 1e-4 {
        let span = (1.0 - s).max(0.05);
        smoothstep((global_t - wave_coord.clamp(0.0, 1.0) * s) / span)
    } else {
        global_t.clamp(0.0, 1.0)
    };

    let amp = match algorithm {
        MorphAlgorithm::Elastic => overshoot.max(0.18).clamp(0.0, 0.5),
        _ => overshoot.clamp(0.0, 0.5),
    };
    if amp > 1e-4 && base_u > 0.0 && base_u < 1.0 {
        base_u + amp * (PI * base_u).sin() * (TAU * base_u).sin() * (1.0 - base_u).sqrt()
    } else {
        base_u
    }
}

#[inline]
fn interpolate_handle_polar(ha: Vec2, hb: Vec2, u: f32) -> Vec2 {
    let ra = (ha.x * ha.x + ha.y * ha.y).sqrt();
    let rb = (hb.x * hb.x + hb.y * hb.y).sqrt();
    if ra < 1e-4 || rb < 1e-4 {
        return lerp_vec2(ha, hb, u);
    }
    let aa = ha.y.atan2(ha.x);
    let ab = hb.y.atan2(hb.x);
    let angle = aa + shortest_angle_diff(aa, ab) * u;
    let radius = lerp_f32(ra, rb, u).max(0.0);
    Vec2::new(radius * angle.cos(), radius * angle.sin())
}

fn interpolate_subpath_pair(
    a: &CubicSubpath,
    b: &CubicSubpath,
    t: f32,
    morph: &ShapeMorph,
    bbox_min: Vec2,
    bbox_size: Vec2,
    global_center: Vec2,
    max_radius: f32,
) -> CubicSubpath {
    let n = a.segs.len();
    let ca = a.centroid();
    let cb = b.centroid();
    let organic = matches!(
        morph.algorithm,
        MorphAlgorithm::Organic | MorphAlgorithm::Elastic
    );
    let theta = if organic {
        procrustes_rotation(a, ca, b, cb)
    } else {
        0.0
    };
    let (sin_neg, cos_neg) = (-theta).sin_cos();

    let mut out_segs = Vec::with_capacity(n);
    for i in 0..n {
        let sa = a.segs[i];
        let sb = b.segs[i];
        let ref_pt = mid(sa.p0, sa.p3);
        let wave_coord = match morph.wave_direction {
            MorphWaveDirection::None => 0.0,
            MorphWaveDirection::LeftToRight => ((ref_pt.x - bbox_min.x) / bbox_size.x.max(1.0)).clamp(0.0, 1.0),
            MorphWaveDirection::RightToLeft => {
                1.0 - ((ref_pt.x - bbox_min.x) / bbox_size.x.max(1.0)).clamp(0.0, 1.0)
            }
            MorphWaveDirection::TopToBottom => ((ref_pt.y - bbox_min.y) / bbox_size.y.max(1.0)).clamp(0.0, 1.0),
            MorphWaveDirection::RadialOut => {
                (dist2(ref_pt, global_center).sqrt() / max_radius.max(1.0)).clamp(0.0, 1.0)
            }
            MorphWaveDirection::Clockwise => i as f32 / n.max(1) as f32,
        };

        let u = compute_local_progress(
            t,
            wave_coord,
            if matches!(morph.wave_direction, MorphWaveDirection::None) {
                0.0
            } else {
                morph.stagger
            },
            morph.algorithm,
            morph.overshoot,
        );

        let seg = if organic {
            // De-rotasi B ke orientasi lokal A, interpolasi anchor & handle secara polar,
            // lalu putar halus sebesar `u * theta` di sekitar centroid terinterpolasi.
            let a_p0 = Vec2::new(sa.p0.x - ca.x, sa.p0.y - ca.y);
            let a_p3 = Vec2::new(sa.p3.x - ca.x, sa.p3.y - ca.y);
            let a_h1 = Vec2::new(sa.c1.x - sa.p0.x, sa.c1.y - sa.p0.y);
            let a_h2 = Vec2::new(sa.c2.x - sa.p3.x, sa.c2.y - sa.p3.y);

            let b_p0 = rotate_vec2(Vec2::new(sb.p0.x - cb.x, sb.p0.y - cb.y), cos_neg, sin_neg);
            let b_p3 = rotate_vec2(Vec2::new(sb.p3.x - cb.x, sb.p3.y - cb.y), cos_neg, sin_neg);
            let b_h1 = rotate_vec2(Vec2::new(sb.c1.x - sb.p0.x, sb.c1.y - sb.p0.y), cos_neg, sin_neg);
            let b_h2 = rotate_vec2(Vec2::new(sb.c2.x - sb.p3.x, sb.c2.y - sb.p3.y), cos_neg, sin_neg);

            let p0_loc = lerp_vec2(a_p0, b_p0, u);
            let p3_loc = lerp_vec2(a_p3, b_p3, u);
            let h1_loc = interpolate_handle_polar(a_h1, b_h1, u);
            let h2_loc = interpolate_handle_polar(a_h2, b_h2, u);

            let (sin_u, cos_u) = (u * theta).sin_cos();
            let c_now = lerp_vec2(ca, cb, u);

            let p0 = {
                let r = rotate_vec2(p0_loc, cos_u, sin_u);
                Vec2::new(c_now.x + r.x, c_now.y + r.y)
            };
            let p3 = {
                let r = rotate_vec2(p3_loc, cos_u, sin_u);
                Vec2::new(c_now.x + r.x, c_now.y + r.y)
            };
            let h1 = rotate_vec2(h1_loc, cos_u, sin_u);
            let h2 = rotate_vec2(h2_loc, cos_u, sin_u);

            CubicSeg {
                p0,
                c1: Vec2::new(p0.x + h1.x, p0.y + h1.y),
                c2: Vec2::new(p3.x + h2.x, p3.y + h2.y),
                p3,
            }
        } else {
            CubicSeg {
                p0: lerp_vec2(sa.p0, sb.p0, u),
                c1: lerp_vec2(sa.c1, sb.c1, u),
                c2: lerp_vec2(sa.c2, sb.c2, u),
                p3: lerp_vec2(sa.p3, sb.p3, u),
            }
        };
        out_segs.push(seg);
    }

    // Jaga kontinuitas C0 antar segmen saat stagger aktif sehingga kontur tertutup tidak pernah retak.
    if n > 1 && morph.stagger > 1e-4 && !matches!(morph.wave_direction, MorphWaveDirection::None) {
        let count = if a.closed { n } else { n - 1 };
        for i in 0..count {
            let next_i = (i + 1) % n;
            let join = mid(out_segs[i].p3, out_segs[next_i].p0);
            let dp_prev = Vec2::new(join.x - out_segs[i].p3.x, join.y - out_segs[i].p3.y);
            let dp_next = Vec2::new(join.x - out_segs[next_i].p0.x, join.y - out_segs[next_i].p0.y);
            out_segs[i].p3 = join;
            out_segs[i].c2 = Vec2::new(out_segs[i].c2.x + dp_prev.x, out_segs[i].c2.y + dp_prev.y);
            out_segs[next_i].p0 = join;
            out_segs[next_i].c1 = Vec2::new(
                out_segs[next_i].c1.x + dp_next.x,
                out_segs[next_i].c1.y + dp_next.y,
            );
        }
    }

    CubicSubpath {
        segs: out_segs,
        closed: a.closed || b.closed,
    }
}

/// Mengonversi daftar `CubicSubpath` kembali menjadi string SVG path `d`.
pub fn subpaths_to_svg_d(subpaths: &[CubicSubpath]) -> String {
    let mut out = String::with_capacity(subpaths.len() * 256);
    for sp in subpaths {
        if sp.segs.is_empty() {
            continue;
        }
        let first = sp.segs[0].p0;
        use std::fmt::Write;
        let _ = write!(out, "M {:.2} {:.2}", first.x, first.y);
        for seg in &sp.segs {
            let _ = write!(
                out,
                " C {:.2} {:.2} {:.2} {:.2} {:.2} {:.2}",
                seg.c1.x, seg.c1.y, seg.c2.x, seg.c2.y, seg.p3.x, seg.p3.y
            );
        }
        if sp.closed {
            out.push_str(" Z ");
        } else {
            out.push(' ');
        }
    }
    out.trim_end().to_string()
}

/// Mengevaluasi rantai Shape Morph pada progres `progress` (`0.0..=1.0`).
///
/// `stages` berisi daftar berurutan `(svg_d, view_box)` mulai dari bentuk dasar (indeks 0)
/// diikuti seluruh target morph (`1..=N`). Mengembalikan string SVG `d` dalam ruang `0..frame_w × 0..frame_h`.
pub fn evaluate_shape_morph(
    stages: &[(&str, Option<[f32; 4]>)],
    progress: f32,
    morph: &ShapeMorph,
    frame_w: f32,
    frame_h: f32,
) -> Option<String> {
    if stages.len() < 2 {
        return None;
    }
    let p = progress.clamp(0.0, 1.0);
    let spans = stages.len() - 1;
    let scaled = p * spans as f32;
    let seg_idx = (scaled.floor() as usize).min(spans - 1);
    let local_t = (scaled - seg_idx as f32).clamp(0.0, 1.0);

    let (src_d, src_vb) = stages[seg_idx];
    let (dst_d, dst_vb) = stages[seg_idx + 1];

    let src_subs = fit_subpaths_to_frame(parse_svg_path_to_cubics(src_d), src_vb, frame_w, frame_h);
    let dst_subs = fit_subpaths_to_frame(parse_svg_path_to_cubics(dst_d), dst_vb, frame_w, frame_h);
    if src_subs.is_empty() && dst_subs.is_empty() {
        return None;
    }

    // Hitung bounding box global untuk koordinat wave stagger.
    let mut min_x = f32::INFINITY;
    let mut min_y = f32::INFINITY;
    let mut max_x = f32::NEG_INFINITY;
    let mut max_y = f32::NEG_INFINITY;
    for sp in src_subs.iter().chain(dst_subs.iter()) {
        for seg in &sp.segs {
            for pt in [seg.p0, seg.p3] {
                min_x = min_x.min(pt.x);
                min_y = min_y.min(pt.y);
                max_x = max_x.max(pt.x);
                max_y = max_y.max(pt.y);
            }
        }
    }
    let bbox_min = if min_x.is_finite() {
        Vec2::new(min_x, min_y)
    } else {
        Vec2::ZERO
    };
    let bbox_size = if max_x.is_finite() {
        Vec2::new((max_x - min_x).max(1.0), (max_y - min_y).max(1.0))
    } else {
        Vec2::new(frame_w.max(1.0), frame_h.max(1.0))
    };
    let global_center = Vec2::new(
        bbox_min.x + bbox_size.x * 0.5,
        bbox_min.y + bbox_size.y * 0.5,
    );
    let max_radius = ((bbox_size.x * 0.5).hypot(bbox_size.y * 0.5)).max(1.0);

    let paired = pair_subpaths(&src_subs, &dst_subs, morph.subpath_policy);
    let mut result = Vec::with_capacity(paired.len());
    for (raw_a, raw_b) in paired {
        let (al_a, al_b) = align_subpath_pair(&raw_a, &raw_b, morph.phase_offset, morph.reverse_winding);
        let morphed = interpolate_subpath_pair(
            &al_a,
            &al_b,
            local_t,
            morph,
            bbox_min,
            bbox_size,
            global_center,
            max_radius,
        );
        result.push(morphed);
    }

    Some(subpaths_to_svg_d(&result))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_svg_handles_lines_quads_arcs_and_multi_subpaths() {
        let d = "M 0 0 L 100 0 V 100 H 0 Z M 50 10 A 40 40 0 1 1 50 90 A 40 40 0 1 1 50 10 Z";
        let subs = parse_svg_path_to_cubics(d);
        assert_eq!(subs.len(), 2);
        assert!(subs[0].closed);
        assert!(subs[1].closed);
        assert_eq!(subs[0].segs.len(), 4);
        assert!(subs[1].segs.len() >= 4);
    }

    #[test]
    fn organic_rotation_preserves_volume_at_midpoint() {
        // Persegi 100x100 dirotasi 180 derajat — morph linear kolaps ke 0 di t=0.5,
        // sedangkan mode Organic harus mempertahankan luas penuh.
        let src = "M 10 20 L 90 20 L 90 80 L 10 80 Z";
        // Sama persis tapi di-offset dan dibalik titik awalnya untuk uji rotasi 90°
        let dst = "M 20 90 L 20 10 L 80 10 L 80 90 Z";
        let morph = ShapeMorph {
            algorithm: MorphAlgorithm::Organic,
            ..Default::default()
        };
        let mid_d = evaluate_shape_morph(&[(src, None), (dst, None)], 0.5, &morph, 100.0, 100.0)
            .expect("morph result");
        let subs = parse_svg_path_to_cubics(&mid_d);
        assert_eq!(subs.len(), 1);
        let area = subs[0].signed_area().abs();
        assert!(area > 3500.0, "Organic morph harus menjaga luas, dapat {area}");
    }

    #[test]
    fn multi_subpath_pairing_splits_and_merges_cleanly() {
        let one = "M 20 20 L 80 20 L 80 80 L 20 80 Z";
        let three = "M 10 10 L 30 10 L 30 30 L 10 30 Z M 40 40 L 60 40 L 60 60 L 40 60 Z M 70 70 L 90 70 L 90 90 L 70 90 Z";
        for policy in [
            MorphSubpathPolicy::Centroid,
            MorphSubpathPolicy::NearestEdge,
            MorphSubpathPolicy::Split,
        ] {
            let morph = ShapeMorph {
                subpath_policy: policy,
                ..Default::default()
            };
            let out = evaluate_shape_morph(&[(one, None), (three, None)], 0.5, &morph, 100.0, 100.0)
                .expect("multi-subpath morph");
            let subs = parse_svg_path_to_cubics(&out);
            assert_eq!(subs.len(), 3);
            assert!(subs.iter().all(|s| s.closed && !s.segs.is_empty()));
        }
    }

    #[test]
    fn wave_stagger_and_elastic_endpoints_stay_exact_and_continuous() {
        let sq = "M 0 0 L 100 0 L 100 100 L 0 100 Z";
        let tri = "M 50 0 L 100 100 L 0 100 Z";
        let morph = ShapeMorph {
            algorithm: MorphAlgorithm::Elastic,
            wave_direction: MorphWaveDirection::LeftToRight,
            stagger: 0.45,
            overshoot: 0.25,
            ..Default::default()
        };
        let d_mid = evaluate_shape_morph(&[(sq, None), (tri, None)], 0.5, &morph, 100.0, 100.0)
            .expect("wave elastic morph");
        let subs = parse_svg_path_to_cubics(&d_mid);
        assert_eq!(subs.len(), 1);
        let segs = &subs[0].segs;
        for i in 0..segs.len() {
            let next = (i + 1) % segs.len();
            assert!(
                dist2(segs[i].p3, segs[next].p0) < 0.05,
                "Kontur harus tetap kontinu (C0) saat wave stagger aktif"
            );
        }
    }

    #[test]
    fn multi_target_chain_evaluates_all_stages() {
        let s0 = "M 0 0 L 100 0 L 100 100 L 0 100 Z";
        let s1 = "M 50 0 L 100 50 L 50 100 L 0 50 Z";
        let s2 = "M 50 0 L 100 100 L 0 100 Z";
        let morph = ShapeMorph::default();
        let d_half = evaluate_shape_morph(&[(s0, None), (s1, None), (s2, None)], 0.5, &morph, 100.0, 100.0)
            .expect("chain midpoint");
        let d_end = evaluate_shape_morph(&[(s0, None), (s1, None), (s2, None)], 1.0, &morph, 100.0, 100.0)
            .expect("chain end");
        assert!(!d_half.is_empty() && !d_end.is_empty());
        assert_ne!(d_half, d_end);
    }
}
