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

        match &self.content {
            ResolvedContent::Shape(ResolvedShapeGeometry::Ellipse) => {
                let rx = self.local_bounds.width() * 0.5;
                let ry = self.local_bounds.height() * 0.5;
                if rx <= 0.0 || ry <= 0.0 {
                    return false;
                }
                let cx = self.local_bounds.min_x + rx;
                let cy = self.local_bounds.min_y + ry;
                let nx = (lx - cx) / rx;
                let ny = (ly - cy) / ry;
                nx * nx + ny * ny <= 1.0
            }
            ResolvedContent::Shape(ResolvedShapeGeometry::Line { from, to }) => {
                let sw = self.style.strokes.first().map(|s| s.width).unwrap_or(2.0);
                let half_tol = (sw * 0.5).max(4.0);
                point_to_segment_dist_sq(lx, ly, from.x, from.y, to.x, to.y) <= half_tol * half_tol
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
