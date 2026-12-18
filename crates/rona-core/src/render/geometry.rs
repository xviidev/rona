//! Geometri interaksi & viewport deterministik di atas `RenderPlan`.
//!
//! Menjadi sumber kebenaran tunggal untuk gizmo (kotak seleksi, handle resize/rotate,
//! snapping, marquee selection, dan hit-test pointer) pada host UI apa pun
//! (Web/WASM, Jetpack Compose, Flutter, Tauri, maupun desktop native).

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::matrix::Mat2D;
use super::types::{RenderItem, RenderPlan, ResolvedNodeBody, ResolvedShapeGeometry};

/// Persegi batas 2D sumbu-sejajar (*axis-aligned bounding box*) dalam ruang lokal atau kanvas.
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
    /// Batas lokal item sebelum transformasi world (`world_x`, `world_y`, `rotation_deg`, `scale`, `skew`).
    pub fn local_bounds(&self) -> Rect2D {
        match &self.body {
            ResolvedNodeBody::Shape(ResolvedShapeGeometry::Rect { width, height })
            | ResolvedNodeBody::Image { width, height, .. }
            | ResolvedNodeBody::Video { width, height, .. } => Rect2D::from_size(*width, *height),
            ResolvedNodeBody::Shape(ResolvedShapeGeometry::Circle { radius }) => {
                let d = (radius.max(0.0)) * 2.0;
                Rect2D::from_size(d, d)
            }
            ResolvedNodeBody::Shape(ResolvedShapeGeometry::Ellipse { rx, ry }) => {
                Rect2D::from_size(rx.max(0.0) * 2.0, ry.max(0.0) * 2.0)
            }
            ResolvedNodeBody::Shape(ResolvedShapeGeometry::Polygon { radius, .. }) => {
                let d = (radius.max(0.0)) * 2.0;
                Rect2D::from_size(d, d)
            }
            ResolvedNodeBody::Shape(ResolvedShapeGeometry::Line { from, to }) => Rect2D::new(
                from.x.min(to.x),
                from.y.min(to.y),
                from.x.max(to.x),
                from.y.max(to.y),
            ),
            ResolvedNodeBody::Text(doc) => {
                let plain = doc.plain_text();
                let lines: Vec<&str> = if plain.is_empty() {
                    vec![""]
                } else {
                    plain.lines().collect()
                };
                let max_chars = lines.iter().map(|l| l.chars().count()).max().unwrap_or(1).max(1);
                let est_w = doc
                    .max_width
                    .unwrap_or_else(|| (max_chars as f32) * doc.font_size * 0.58)
                    .max(doc.font_size);
                let est_h = doc
                    .max_height
                    .unwrap_or_else(|| (lines.len().max(1) as f32) * doc.font_size * doc.line_height)
                    .max(doc.font_size);
                Rect2D::from_size(est_w, est_h)
            }
            ResolvedNodeBody::Shape(ResolvedShapeGeometry::Path { .. })
            | ResolvedNodeBody::Empty
            | ResolvedNodeBody::Transition { .. }
            | ResolvedNodeBody::Adjustment
            | ResolvedNodeBody::ShaderEffect { .. }
            | ResolvedNodeBody::ComponentRef { .. }
            | ResolvedNodeBody::Custom { .. } => Rect2D::default(),
        }
    }

    /// Matriks affine 2D `[a, b, c, d, tx, ty]` dari ruang lokal item ke ruang kanvas world,
    /// memperhitungkan `anchor_x`/`anchor_y`, `scale`, `skew`, `rotation_deg`, dan `world_x`/`world_y`.
    pub fn world_matrix(&self) -> [f32; 6] {
        self.world_mat2d().to_array()
    }

    pub(super) fn world_mat2d(&self) -> Mat2D {
        let bounds = self.local_bounds();
        let pivot_x = bounds.min_x + bounds.width() * self.anchor_x;
        let pivot_y = bounds.min_y + bounds.height() * self.anchor_y;
        let trs = Mat2D::from_trs(
            self.world_x,
            self.world_y,
            self.rotation_deg,
            self.skew_x,
            self.skew_y,
            self.scale_x,
            self.scale_y,
        );
        let shift = Mat2D {
            a: 1.0,
            b: 0.0,
            c: 0.0,
            d: 1.0,
            tx: -pivot_x as f64,
            ty: -pivot_y as f64,
        };
        trs.mul(&shift)
    }

    /// 4 titik sudut item di ruang kanvas `[TL, TR, BR, BL]` untuk merender gizmo seleksi & handle.
    pub fn world_corners(&self) -> [[f32; 2]; 4] {
        let m = self.world_mat2d();
        let c = self.local_bounds().corners();
        [
            m.transform_point(c[0][0], c[0][1]),
            m.transform_point(c[1][0], c[1][1]),
            m.transform_point(c[2][0], c[2][1]),
            m.transform_point(c[3][0], c[3][1]),
        ]
    }

    /// AABB item di ruang kanvas world (untuk marquee selection, culling, dan snapping).
    pub fn world_aabb(&self) -> Rect2D {
        let pts = self.world_corners();
        let mut min_x = pts[0][0];
        let mut max_x = pts[0][0];
        let mut min_y = pts[0][1];
        let mut max_y = pts[0][1];
        for p in &pts[1..] {
            min_x = min_x.min(p[0]);
            max_x = max_x.max(p[0]);
            min_y = min_y.min(p[1]);
            max_y = max_y.max(p[1]);
        }
        Rect2D::new(min_x, min_y, max_x, max_y)
    }

    /// Menguji apakah titik `(px, py)` di ruang kanvas mengenai item ini (memperhitungkan
    /// rotasi, skala, skew, anchor, dan bentuk geometris seperti lingkaran/elips/garis).
    pub fn hit_test_point(&self, px: f32, py: f32) -> bool {
        if self.opacity <= 0.0 {
            return false;
        }
        let bounds = self.local_bounds();
        if bounds.is_empty() && !matches!(self.body, ResolvedNodeBody::Shape(ResolvedShapeGeometry::Line { .. })) {
            return false;
        }
        let Some(inv) = self.world_mat2d().inverse() else {
            return false;
        };
        let [lx, ly] = inv.transform_point(px, py);

        match &self.body {
            ResolvedNodeBody::Shape(ResolvedShapeGeometry::Circle { radius }) => {
                let r = radius.max(0.0);
                if r <= 0.0 {
                    return false;
                }
                let dx = lx - r;
                let dy = ly - r;
                dx * dx + dy * dy <= r * r
            }
            ResolvedNodeBody::Shape(ResolvedShapeGeometry::Ellipse { rx, ry }) => {
                let rx = rx.max(0.0);
                let ry = ry.max(0.0);
                if rx <= 0.0 || ry <= 0.0 {
                    return false;
                }
                let nx = (lx - rx) / rx;
                let ny = (ly - ry) / ry;
                nx * nx + ny * ny <= 1.0
            }
            ResolvedNodeBody::Shape(ResolvedShapeGeometry::Line { from, to }) => {
                let sw = self.style.primary_stroke().map(|s| s.width).unwrap_or(2.0);
                let half_tol = (sw * 0.5).max(4.0);
                point_to_segment_dist_sq(lx, ly, from.x, from.y, to.x, to.y) <= half_tol * half_tol
            }
            _ => bounds.contains_point(lx, ly),
        }
    }
}

impl RenderPlan {
    /// Mengembalikan item teratas (berdasarkan urutan render / `z_index`) yang terkena titik `(px, py)`.
    pub fn hit_test(&self, px: f32, py: f32) -> Option<&RenderItem> {
        self.items.iter().rev().find(|item| item.hit_test_point(px, py))
    }

    /// Mengembalikan seluruh item yang terkena titik `(px, py)` terurut dari teratas ke terbawah.
    pub fn hit_test_all(&self, px: f32, py: f32) -> Vec<&RenderItem> {
        self.items
            .iter()
            .rev()
            .filter(|item| item.hit_test_point(px, py))
            .collect()
    }

    /// Menghitung AABB gabungan untuk sekumpulan `node_id` terpilih (untuk multi-select gizmo).
    pub fn selection_bounds(&self, node_ids: &[Uuid]) -> Option<Rect2D> {
        let mut acc: Option<Rect2D> = None;
        for item in &self.items {
            if node_ids.contains(&item.node_id) {
                let aabb = item.world_aabb();
                acc = Some(match acc {
                    Some(cur) => cur.union(&aabb),
                    None => aabb,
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
