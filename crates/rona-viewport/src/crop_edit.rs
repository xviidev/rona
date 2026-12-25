//! Mode **Interactive Crop** langsung di viewport (`rona-viewport`).
//!
//! Mendukung:
//! - Drag 4 sudut (L-bracket) & 4 sisi crop secara real-time dalam ruang lokal node (mendukung rotasi & skala).
//! - Tahan `Alt` (`modifiers.from_center`) saat drag sisi/sudut untuk crop simetris dari pusat.
//! - Drag di dalam bingkai crop untuk menggeser isi gambar/video sementara bingkai crop tetap diam di layar.
//! - `Enter` / klik di luar bingkai untuk menerapkan (`CropCommitted`), `Esc` untuk membatalkan dan mengembalikan state awal.

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use rona_core::{Edges, Length, Node, RenderItem, Vec2};

use crate::camera::Camera2D;
use crate::gizmo::{invert_affine_2x3, transform_local_point, unwarped_local_bounds, CursorHint};
use crate::input::Modifiers;

const MIN_CROP_SPAN: f32 = 0.05;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CropHandleKind {
    NorthWest,
    North,
    NorthEast,
    East,
    SouthEast,
    South,
    SouthWest,
    West,
    Inside,
}

impl CropHandleKind {
    pub fn cursor_hint(self, rotation_deg: f32) -> CursorHint {
        let base_deg = match self {
            Self::Inside => return CursorHint::Move,
            Self::East | Self::West => 0.0,
            Self::SouthEast | Self::NorthWest => 45.0,
            Self::North | Self::South => 90.0,
            Self::NorthEast | Self::SouthWest => 135.0,
        };
        let ang = (base_deg + rotation_deg).rem_euclid(180.0);
        let sector = ((ang + 22.5) / 45.0).floor() as i32 & 3;
        match sector {
            0 => CursorHint::ResizeEw,
            1 => CursorHint::ResizeNwSe,
            2 => CursorHint::ResizeNs,
            _ => CursorHint::ResizeNeSw,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OverlayCropHandle {
    pub kind: CropHandleKind,
    pub screen_pos: Vec2,
    pub hovered: bool,
    pub active: bool,
}

/// Data overlay siap-gambar untuk mode Interactive Crop di viewport.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OverlayCropEdit {
    pub node_id: Uuid,
    /// 4 sudut bingkai penuh asli (sebelum crop) di koordinat layar.
    pub full_corners: [Vec2; 4],
    /// 4 sudut bingkai crop aktif di koordinat layar.
    pub crop_corners: [Vec2; 4],
    pub rotation_deg: f32,
    pub handles: Vec<OverlayCropHandle>,
    pub active_handle: Option<CropHandleKind>,
    /// Inset crop aktif `[top, right, bottom, left]` (0..1).
    pub crop_edges: [f32; 4],
    pub is_dragging: bool,
}

#[derive(Debug, Clone)]
struct CropDragState {
    handle: CropHandleKind,
    start_local: Vec2,
    start_crop: Edges,
    start_pos: (Length, Length),
    start_world_matrix: [f32; 6],
    start_world_inv: [f32; 6],
    base_size: (f32, f32),
}

/// State aktif mode Interactive Crop di dalam `ViewportSession`.
#[derive(Debug, Clone)]
pub struct CropEditState {
    pub node_id: Uuid,
    pub original_crop: Option<Edges>,
    pub original_pos: (Length, Length),
    pub hovered_handle: Option<CropHandleKind>,
    drag: Option<CropDragState>,
    pub dirty: bool,
}

impl CropEditState {
    pub fn new(node: &Node) -> Self {
        Self {
            node_id: node.id,
            original_crop: node.style.crop,
            original_pos: (node.frame.x, node.frame.y),
            hovered_handle: None,
            drag: None,
            dirty: false,
        }
    }

    pub fn is_dragging(&self) -> bool {
        self.drag.is_some()
    }

    pub fn cancel(&self, node: &mut Node) {
        node.style.crop = self.original_crop;
        node.frame.x = self.original_pos.0;
        node.frame.y = self.original_pos.1;
    }

    fn compute_corners(item: &RenderItem, camera: &Camera2D) -> ([Vec2; 4], [Vec2; 4], Edges) {
        let base = unwarped_local_bounds(item);
        let bw = base.width().max(1.0);
        let bh = base.height().max(1.0);
        let c = item.style.crop.unwrap_or(Edges::ZERO);
        let cl = c.left.clamp(0.0, 0.95);
        let cr = (1.0 - c.right.clamp(0.0, 0.95)).max(cl + MIN_CROP_SPAN).min(1.0);
        let ct = c.top.clamp(0.0, 0.95);
        let cb = (1.0 - c.bottom.clamp(0.0, 0.95)).max(ct + MIN_CROP_SPAN).min(1.0);
        let m = &item.world_matrix;

        let to_scr = |lx: f32, ly: f32| camera.world_to_screen(transform_local_point(m, lx, ly));
        let full = [
            to_scr(base.min_x, base.min_y),
            to_scr(base.max_x, base.min_y),
            to_scr(base.max_x, base.max_y),
            to_scr(base.min_x, base.max_y),
        ];
        let x0 = base.min_x + bw * cl;
        let x1 = base.min_x + bw * cr;
        let y0 = base.min_y + bh * ct;
        let y1 = base.min_y + bh * cb;
        let crop = [to_scr(x0, y0), to_scr(x1, y0), to_scr(x1, y1), to_scr(x0, y1)];
        (
            full,
            crop,
            Edges {
                top: ct,
                right: 1.0 - cr,
                bottom: 1.0 - cb,
                left: cl,
            },
        )
    }

    fn handle_positions(c: &[Vec2; 4]) -> [(CropHandleKind, Vec2); 8] {
        let mid = |a: Vec2, b: Vec2| Vec2::new((a.x + b.x) * 0.5, (a.y + b.y) * 0.5);
        [
            (CropHandleKind::NorthWest, c[0]),
            (CropHandleKind::North, mid(c[0], c[1])),
            (CropHandleKind::NorthEast, c[1]),
            (CropHandleKind::East, mid(c[1], c[2])),
            (CropHandleKind::SouthEast, c[2]),
            (CropHandleKind::South, mid(c[2], c[3])),
            (CropHandleKind::SouthWest, c[3]),
            (CropHandleKind::West, mid(c[3], c[0])),
        ]
    }

    pub fn hit_test(&self, screen: Vec2, item: &RenderItem, camera: &Camera2D) -> Option<CropHandleKind> {
        let (_, crop_corners, _) = Self::compute_corners(item, camera);
        let handles = Self::handle_positions(&crop_corners);
        // Prioritaskan sudut terlebih dahulu lalu sisi
        let corner_r = 13.0_f32;
        for &(kind, pos) in &handles {
            if matches!(
                kind,
                CropHandleKind::NorthWest
                    | CropHandleKind::NorthEast
                    | CropHandleKind::SouthEast
                    | CropHandleKind::SouthWest
            ) && (screen.x - pos.x).hypot(screen.y - pos.y) <= corner_r
            {
                return Some(kind);
            }
        }
        let edge_r = 11.0_f32;
        for &(kind, pos) in &handles {
            if matches!(
                kind,
                CropHandleKind::North | CropHandleKind::East | CropHandleKind::South | CropHandleKind::West
            ) && (screen.x - pos.x).hypot(screen.y - pos.y) <= edge_r
            {
                return Some(kind);
            }
        }
        // Cek apakah kursor berada di dalam bingkai crop (untuk geser isi gambar/video)
        if point_in_quad(screen, &crop_corners) {
            return Some(CropHandleKind::Inside);
        }
        None
    }

    /// Memulai drag handle crop. Mengembalikan `true` jika mengenai handle/area crop, `false` jika klik di luar (tanda selesai).
    pub fn pointer_down(
        &mut self,
        screen: Vec2,
        item: &RenderItem,
        node: &Node,
        camera: &Camera2D,
    ) -> bool {
        let Some(handle) = self.hit_test(screen, item, camera) else {
            return false;
        };
        let world = camera.screen_to_world(screen);
        let inv = invert_affine_2x3(item.world_matrix);
        let start_local = Vec2::new(
            inv[0] * world.x + inv[2] * world.y + inv[4],
            inv[1] * world.x + inv[3] * world.y + inv[5],
        );
        let base = unwarped_local_bounds(item);
        self.hovered_handle = Some(handle);
        self.drag = Some(CropDragState {
            handle,
            start_local,
            start_crop: node.style.crop.unwrap_or(Edges::ZERO),
            start_pos: (node.frame.x, node.frame.y),
            start_world_matrix: item.world_matrix,
            start_world_inv: inv,
            base_size: (base.width().max(1.0), base.height().max(1.0)),
        });
        true
    }

    /// Memperbarui crop secara real-time saat drag atau memperbarui hover. Mengembalikan `true` jika node berubah.
    #[allow(clippy::too_many_arguments)]
    pub fn pointer_move(
        &mut self,
        screen: Vec2,
        modifiers: Modifiers,
        item: &RenderItem,
        node: &mut Node,
        camera: &Camera2D,
        scene_w: f32,
        scene_h: f32,
    ) -> bool {
        let Some(ref drag) = self.drag else {
            self.hovered_handle = self.hit_test(screen, item, camera);
            return false;
        };

        let world = camera.screen_to_world(screen);
        let inv = drag.start_world_inv;
        let cur_local = Vec2::new(
            inv[0] * world.x + inv[2] * world.y + inv[4],
            inv[1] * world.x + inv[3] * world.y + inv[5],
        );
        let (bw, bh) = drag.base_size;
        let du = (cur_local.x - drag.start_local.x) / bw;
        let dv = (cur_local.y - drag.start_local.y) / bh;
        let mut next = drag.start_crop;

        match drag.handle {
            CropHandleKind::Inside => {
                // Geser isi node sementara jendela crop tetap diam di layar
                let du_c = du.clamp(-drag.start_crop.right, drag.start_crop.left);
                let dv_c = dv.clamp(-drag.start_crop.bottom, drag.start_crop.top);
                next.left = (drag.start_crop.left - du_c).clamp(0.0, 0.95);
                next.right = (drag.start_crop.right + du_c).clamp(0.0, 0.95);
                next.top = (drag.start_crop.top - dv_c).clamp(0.0, 0.95);
                next.bottom = (drag.start_crop.bottom + dv_c).clamp(0.0, 0.95);

                let dlx = du_c * bw;
                let dly = dv_c * bh;
                let wm = drag.start_world_matrix;
                let dwx = wm[0] * dlx + wm[2] * dly;
                let dwy = wm[1] * dlx + wm[3] * dly;
                node.frame.x = match drag.start_pos.0 {
                    Length::Px(x) => Length::Px(x + dwx),
                    Length::Percent(p) => Length::Percent(p + (dwx / scene_w.max(1.0)) * 100.0),
                    Length::Auto => Length::Auto,
                };
                node.frame.y = match drag.start_pos.1 {
                    Length::Px(y) => Length::Px(y + dwy),
                    Length::Percent(p) => Length::Percent(p + (dwy / scene_h.max(1.0)) * 100.0),
                    Length::Auto => Length::Auto,
                };
            }
            handle => {
                let sym = modifiers.from_center;
                if matches!(
                    handle,
                    CropHandleKind::West | CropHandleKind::NorthWest | CropHandleKind::SouthWest
                ) {
                    if sym {
                        let max_l = (1.0 - MIN_CROP_SPAN) * 0.5;
                        let nl = (drag.start_crop.left + du).clamp(0.0, max_l);
                        let delta = nl - drag.start_crop.left;
                        next.left = nl;
                        next.right = (drag.start_crop.right + delta).clamp(0.0, 1.0 - nl - MIN_CROP_SPAN);
                    } else {
                        next.left = (drag.start_crop.left + du)
                            .clamp(0.0, (1.0 - drag.start_crop.right - MIN_CROP_SPAN).max(0.0));
                    }
                }
                if matches!(
                    handle,
                    CropHandleKind::East | CropHandleKind::NorthEast | CropHandleKind::SouthEast
                ) {
                    if sym {
                        let max_r = (1.0 - MIN_CROP_SPAN) * 0.5;
                        let nr = (drag.start_crop.right - du).clamp(0.0, max_r);
                        let delta = nr - drag.start_crop.right;
                        next.right = nr;
                        next.left = (drag.start_crop.left + delta).clamp(0.0, 1.0 - nr - MIN_CROP_SPAN);
                    } else {
                        next.right = (drag.start_crop.right - du)
                            .clamp(0.0, (1.0 - drag.start_crop.left - MIN_CROP_SPAN).max(0.0));
                    }
                }
                if matches!(
                    handle,
                    CropHandleKind::North | CropHandleKind::NorthWest | CropHandleKind::NorthEast
                ) {
                    if sym {
                        let max_t = (1.0 - MIN_CROP_SPAN) * 0.5;
                        let nt = (drag.start_crop.top + dv).clamp(0.0, max_t);
                        let delta = nt - drag.start_crop.top;
                        next.top = nt;
                        next.bottom = (drag.start_crop.bottom + delta).clamp(0.0, 1.0 - nt - MIN_CROP_SPAN);
                    } else {
                        next.top = (drag.start_crop.top + dv)
                            .clamp(0.0, (1.0 - drag.start_crop.bottom - MIN_CROP_SPAN).max(0.0));
                    }
                }
                if matches!(
                    handle,
                    CropHandleKind::South | CropHandleKind::SouthWest | CropHandleKind::SouthEast
                ) {
                    if sym {
                        let max_b = (1.0 - MIN_CROP_SPAN) * 0.5;
                        let nb = (drag.start_crop.bottom - dv).clamp(0.0, max_b);
                        let delta = nb - drag.start_crop.bottom;
                        next.bottom = nb;
                        next.top = (drag.start_crop.top + delta).clamp(0.0, 1.0 - nb - MIN_CROP_SPAN);
                    } else {
                        next.bottom = (drag.start_crop.bottom - dv)
                            .clamp(0.0, (1.0 - drag.start_crop.top - MIN_CROP_SPAN).max(0.0));
                    }
                }
            }
        }

        let is_zero = next.top < 1e-4 && next.right < 1e-4 && next.bottom < 1e-4 && next.left < 1e-4;
        node.style.crop = if is_zero { None } else { Some(next) };
        self.dirty = true;
        true
    }

    pub fn pointer_up(&mut self) {
        self.drag = None;
    }

    pub fn cursor_hint(&self, rotation_deg: f32) -> CursorHint {
        if let Some(ref d) = self.drag {
            if d.handle == CropHandleKind::Inside {
                return CursorHint::Grabbing;
            }
            return d.handle.cursor_hint(rotation_deg);
        }
        self.hovered_handle
            .map(|h| h.cursor_hint(rotation_deg))
            .unwrap_or(CursorHint::Default)
    }

    pub fn build_overlay(&self, item: &RenderItem, camera: &Camera2D) -> OverlayCropEdit {
        let (full_corners, crop_corners, edges) = Self::compute_corners(item, camera);
        let active_h = self.drag.as_ref().map(|d| d.handle);
        let handles = Self::handle_positions(&crop_corners)
            .into_iter()
            .map(|(kind, screen_pos)| OverlayCropHandle {
                kind,
                screen_pos,
                hovered: self.hovered_handle == Some(kind),
                active: active_h == Some(kind),
            })
            .collect();
        OverlayCropEdit {
            node_id: self.node_id,
            full_corners,
            crop_corners,
            rotation_deg: item.rotation,
            handles,
            active_handle: active_h.or(self.hovered_handle),
            crop_edges: [edges.top, edges.right, edges.bottom, edges.left],
            is_dragging: self.drag.is_some(),
        }
    }
}

fn point_in_quad(p: Vec2, q: &[Vec2; 4]) -> bool {
    let mut sign = 0i8;
    for i in 0..4 {
        let a = q[i];
        let b = q[(i + 1) % 4];
        let cross = (b.x - a.x) * (p.y - a.y) - (b.y - a.y) * (p.x - a.x);
        if cross.abs() > 1e-4 {
            let s = if cross > 0.0 { 1 } else { -1 };
            if sign == 0 {
                sign = s;
            } else if sign != s {
                return false;
            }
        }
    }
    sign != 0
}
