//! State machine & hit-test **Vector Edit Mode** ala Figma untuk `rona-viewport`.
//!
//! Mendukung:
//! - **Move**: pilih & geser vertex (multi-select via Shift), tarik handle Bezier (dengan `HandleMirroring`).
//! - **Pen**: klik tambah titik baru, klik titik pertama untuk menutup loop, klik-drag tarik kurva kubik.
//! - **Bend**: klik-drag langsung pada segmen untuk melengkungkan kurva lewat kursor.
//! - **Cut**: klik pada segmen untuk membelah kurva kubik presisi (*de Casteljau*).
//! - **Erase**: klik pada vertex atau segmen untuk menghapusnya rapi.

use rona_core::{
    Content, HandleMirroring, Node, RenderItem, ShapeGeometry, Vec2, VectorNetwork,
};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::camera::Camera2D;
use crate::gizmo::CursorHint;
use crate::input::Modifiers;

/// Tool aktif saat berada di dalam Vector Edit Mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VectorEditTool {
    #[default]
    Move,
    Lasso,
    Pen,
    Paint,
    Bend,
    Cut,
    Erase,
    ShapeBuilder,
    VariableWidth,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OverlayVectorVertex {
    pub index: usize,
    pub screen_pos: Vec2,
    pub selected: bool,
    pub hovered: bool,
    pub corner_radius: f32,
    pub mirroring: HandleMirroring,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OverlayVectorSegment {
    pub index: usize,
    pub p0: Vec2,
    pub c1: Vec2,
    pub c2: Vec2,
    pub p3: Vec2,
    pub hovered: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OverlayVectorHandle {
    pub seg_index: usize,
    pub is_start: bool,
    pub anchor_pos: Vec2,
    pub handle_pos: Vec2,
    pub hovered: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OverlayPenPreview {
    pub p0: Vec2,
    pub c1: Vec2,
    pub c2: Vec2,
    pub p3: Vec2,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OverlayVectorRegion {
    pub polygon: Vec<Vec2>,
    pub filled: bool,
    pub hovered: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OverlayWidthHandle {
    pub seg_index: usize,
    pub t: f32,
    pub center_pos: Vec2,
    pub left_pos: Vec2,
    pub right_pos: Vec2,
    pub width: f32,
}

/// Snapshot overlay layar penuh untuk Vector Edit Mode di dalam `OverlayFrame`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OverlayVectorEdit {
    pub node_id: Uuid,
    pub tool: VectorEditTool,
    pub vertices: Vec<OverlayVectorVertex>,
    pub segments: Vec<OverlayVectorSegment>,
    pub handles: Vec<OverlayVectorHandle>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pen_preview: Option<OverlayPenPreview>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub lasso_polygon: Vec<Vec2>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub regions: Vec<OverlayVectorRegion>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub shape_builder_trail: Vec<Vec2>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub width_handles: Vec<OverlayWidthHandle>,
    pub selected_vertices: Vec<usize>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum VectorHit {
    Vertex(usize),
    Handle { seg: usize, is_start: bool },
    Segment { seg: usize, t: f32 },
}

#[derive(Debug, Clone)]
enum VectorDrag {
    MoveVertices {
        start_local: Vec2,
        origins: Vec<(usize, Vec2)>,
    },
    MoveHandle {
        seg: usize,
        is_start: bool,
    },
    PullVertexHandles {
        v_idx: usize,
    },
    BendSegment {
        seg: usize,
        t: f32,
    },
    PenPullHandle {
        v_idx: usize,
        incoming_seg: Option<usize>,
    },
    Lasso {
        points_screen: Vec<Vec2>,
        additive: bool,
    },
    ShapeBuilderMerge {
        points_local: Vec<Vec2>,
        points_screen: Vec<Vec2>,
    },
    VariableWidthPull {
        seg: usize,
        t: f32,
    },
}

/// Transformasi 2D antara ruang koordinat lokal `VectorNetwork` dan ruang dunia `Scene`.
#[derive(Debug, Clone)]
pub(crate) struct VectorTransform {
    /// Matriks affine 2×3: `world = [a, b, c, d, tx, ty] * local` (jalur cepat non-warp)
    m: [f32; 6],
    /// Invers matriks affine: `local = inv * world` (jalur cepat non-warp)
    inv: [f32; 6],
    /// Matriks world asli node & inversnya (untuk pemetaan presisi saat `warp` aktif)
    wm: [f32; 6],
    wm_inv: [f32; 6],
    /// Skala & offset `view_box` → `box_space` `[0..base_w, 0..base_h]`
    vb_scale: (f32, f32),
    vb_offset: (f32, f32),
    base_size: (f32, f32),
    warp: Option<rona_core::ResolvedWarpMesh>,
}

fn invert_affine_2x3(m: [f32; 6]) -> [f32; 6] {
    let [a, b, c, d, tx, ty] = m;
    let det = a * d - b * c;
    if det.abs() > 1e-7 {
        let id = 1.0 / det;
        [
            d * id,
            -b * id,
            -c * id,
            a * id,
            (c * ty - d * tx) * id,
            (b * tx - a * ty) * id,
        ]
    } else {
        [1.0, 0.0, 0.0, 1.0, 0.0, 0.0]
    }
}

impl VectorTransform {
    pub(crate) fn from_item(item: &RenderItem, view_box: Option<[f32; 4]>) -> Self {
        let (du, dv) = crate::gizmo::warp_scale_factors(item);
        let base_w = (item.local_bounds.width() / du).max(1.0);
        let base_h = (item.local_bounds.height() / dv).max(1.0);
        // `rona-render` memetakan koordinat lokal `view_box` `[vx..vx+vw, vy..vy+vh]`
        // ke `[0..base_w, 0..base_h]` sebelum warp & `item.world_matrix`.
        let (sx, sy, ox, oy) = if let Some([vx, vy, vw, vh]) = view_box {
            if vw > 1e-3 && vh > 1e-3 {
                (base_w / vw, base_h / vh, -vx, -vy)
            } else {
                (1.0, 1.0, 0.0, 0.0)
            }
        } else {
            (1.0, 1.0, 0.0, 0.0)
        };

        let wm = item.world_matrix;
        let wm_inv = invert_affine_2x3(wm);
        let a = wm[0] * sx;
        let b = wm[1] * sx;
        let c = wm[2] * sy;
        let d = wm[3] * sy;
        let tx = wm[0] * (ox * sx) + wm[2] * (oy * sy) + wm[4];
        let ty = wm[1] * (ox * sx) + wm[3] * (oy * sy) + wm[5];
        let m = [a, b, c, d, tx, ty];
        let inv = invert_affine_2x3(m);
        let warp = item.style.warp.as_ref().filter(|w| w.is_valid()).cloned();

        Self {
            m,
            inv,
            wm,
            wm_inv,
            vb_scale: (sx, sy),
            vb_offset: (ox, oy),
            base_size: (base_w, base_h),
            warp,
        }
    }

    pub(crate) fn local_to_world(&self, p: Vec2) -> Vec2 {
        if let Some(ref w) = self.warp {
            let bx = (p.x + self.vb_offset.0) * self.vb_scale.0;
            let by = (p.y + self.vb_offset.1) * self.vb_scale.1;
            let u = bx / self.base_size.0;
            let v = by / self.base_size.1;
            let wp = w.eval(u, v);
            let wx = wp.x * self.base_size.0;
            let wy = wp.y * self.base_size.1;
            return Vec2::new(
                self.wm[0] * wx + self.wm[2] * wy + self.wm[4],
                self.wm[1] * wx + self.wm[3] * wy + self.wm[5],
            );
        }
        Vec2::new(
            self.m[0] * p.x + self.m[2] * p.y + self.m[4],
            self.m[1] * p.x + self.m[3] * p.y + self.m[5],
        )
    }

    pub(crate) fn world_to_local(&self, p: Vec2) -> Vec2 {
        if let Some(ref w) = self.warp {
            let wx = self.wm_inv[0] * p.x + self.wm_inv[2] * p.y + self.wm_inv[4];
            let wy = self.wm_inv[1] * p.x + self.wm_inv[3] * p.y + self.wm_inv[5];
            let tu = wx / self.base_size.0;
            let tv = wy / self.base_size.1;
            // Inversi numerik Newton-Raphson pada permukaan warp halus (konvergen < 1e-4 dalam 6 iterasi)
            let mut u = tu;
            let mut v = tv;
            let eps = 1e-3_f32;
            for _ in 0..6 {
                let f = w.eval(u, v);
                let ex = f.x - tu;
                let ey = f.y - tv;
                if ex * ex + ey * ey < 1e-9 {
                    break;
                }
                let fu = w.eval(u + eps, v);
                let fv = w.eval(u, v + eps);
                let j00 = (fu.x - f.x) / eps;
                let j10 = (fu.y - f.y) / eps;
                let j01 = (fv.x - f.x) / eps;
                let j11 = (fv.y - f.y) / eps;
                let det = j00 * j11 - j01 * j10;
                if det.abs() < 1e-7 {
                    break;
                }
                let du = (j11 * ex - j01 * ey) / det;
                let dv = (-j10 * ex + j00 * ey) / det;
                u -= du.clamp(-0.5, 0.5);
                v -= dv.clamp(-0.5, 0.5);
            }
            let bx = u * self.base_size.0;
            let by = v * self.base_size.1;
            return Vec2::new(
                bx / self.vb_scale.0.max(1e-5) - self.vb_offset.0,
                by / self.vb_scale.1.max(1e-5) - self.vb_offset.1,
            );
        }
        Vec2::new(
            self.inv[0] * p.x + self.inv[2] * p.y + self.inv[4],
            self.inv[1] * p.x + self.inv[3] * p.y + self.inv[5],
        )
    }

    pub(crate) fn local_to_screen(&self, p: Vec2, camera: &Camera2D) -> Vec2 {
        camera.world_to_screen(self.local_to_world(p))
    }

    pub(crate) fn screen_to_local(&self, screen: Vec2, camera: &Camera2D) -> Vec2 {
        self.world_to_local(camera.screen_to_world(screen))
    }
}

/// State aktif Vector Edit Mode pada `ViewportSession`.
#[derive(Debug, Clone)]
pub struct VectorEditState {
    pub node_id: Uuid,
    pub tool: VectorEditTool,
    pub selected_vertices: Vec<usize>,
    pub active_pen_vertex: Option<usize>,
    /// Outgoing tangent handle milik anchor Pen terakhir (gaya Adobe Illustrator).
    pub pending_out_tangent: Option<Vec2>,
    /// `true` jika sesi ini sedang menggambar node Path baru dari kanvas kosong.
    pub drawing_new_path: bool,
    hover: Option<VectorHit>,
    drag: Option<VectorDrag>,
}

impl VectorEditState {
    pub fn new(node_id: Uuid, tool: VectorEditTool) -> Self {
        Self {
            node_id,
            tool,
            selected_vertices: Vec::new(),
            active_pen_vertex: None,
            pending_out_tangent: None,
            drawing_new_path: false,
            hover: None,
            drag: None,
        }
    }

    pub fn is_dragging(&self) -> bool {
        self.drag.is_some()
    }

    /// Mulai tarikan outgoing handle langsung pada anchor pertama saat membuat node Path baru.
    pub fn begin_pen_pull(&mut self, v_idx: usize) {
        self.active_pen_vertex = Some(v_idx);
        self.selected_vertices = vec![v_idx];
        self.drag = Some(VectorDrag::PenPullHandle {
            v_idx,
            incoming_seg: None,
        });
    }

    pub fn cancel_drag(&mut self) {
        self.drag = None;
    }

    pub fn cursor(&self) -> CursorHint {
        match self.tool {
            VectorEditTool::Move => match self.hover {
                Some(VectorHit::Vertex(_)) | Some(VectorHit::Handle { .. }) => CursorHint::Move,
                _ => CursorHint::Default,
            },
            VectorEditTool::Lasso => match self.hover {
                Some(VectorHit::Vertex(i)) if self.selected_vertices.contains(&i) => CursorHint::Move,
                _ => CursorHint::Crosshair,
            },
            VectorEditTool::Pen => match self.hover {
                Some(VectorHit::Handle { .. }) => CursorHint::Move,
                Some(VectorHit::Vertex(_)) | Some(VectorHit::Segment { .. }) => CursorHint::Move,
                _ => CursorHint::Crosshair,
            },
            VectorEditTool::Cut => CursorHint::Crosshair,
            VectorEditTool::Bend => match self.hover {
                Some(VectorHit::Segment { .. }) | Some(VectorHit::Vertex(_)) => CursorHint::Move,
                _ => CursorHint::Crosshair,
            },
            VectorEditTool::Paint | VectorEditTool::Erase | VectorEditTool::ShapeBuilder | VectorEditTool::VariableWidth => CursorHint::Crosshair,
        }
    }

    /// Memastikan node target adalah `ShapeGeometry::Path` dengan `network: Some(...)`.
    pub fn ensure_node_network(node: &mut Node, eval_w: f32, eval_h: f32) -> bool {
        let Content::Shape(ref mut geom) = node.content else {
            return false;
        };
        let w = eval_w.max(2.0);
        let h = eval_h.max(2.0);
        match geom {
            ShapeGeometry::Path {
                d,
                view_box,
                network,
                ..
            } => {
                if network.is_none() {
                    let net = VectorNetwork::from_svg_path(d.fallback());
                    if view_box.is_none() {
                        *view_box = net.bounding_box();
                    }
                    *network = Some(net);
                }
                true
            }
            ref other => {
                let mut net =
                    VectorNetwork::from_shape_geometry(other, w, h, node.style.corners.radius[0]);
                if matches!(other, ShapeGeometry::Rect) && net.vertices.len() == 4 {
                    for (i, &r) in node.style.corners.radius.iter().enumerate() {
                        net.vertices[i].corner_radius = r.max(0.0);
                    }
                }
                let d_str = net.to_svg_path();
                *geom = ShapeGeometry::Path {
                    d: rona_core::Bindable::static_val(d_str),
                    view_box: Some([0.0, 0.0, w, h]),
                    trim_start: 0.0,
                    trim_end: 1.0,
                    trim_offset: 0.0,
                    fill_rule: rona_core::FillRule::NonZero,
                    network: Some(net),
                };
                true
            }
        }
    }

    pub(crate) fn hit_test(
        &self,
        screen: Vec2,
        net: &VectorNetwork,
        xf: &VectorTransform,
        camera: &Camera2D,
    ) -> Option<VectorHit> {
        const VERTEX_R: f32 = 9.0;
        const HANDLE_R: f32 = 8.0;
        const SEG_R: f32 = 7.0;

        // 1. Semua handle tangent Bezier yang terlihat (prioritas tertinggi di Move, Bend & Pen mode)
        if matches!(self.tool, VectorEditTool::Move | VectorEditTool::Bend | VectorEditTool::Pen) {
            for (seg_idx, seg) in net.segments.iter().enumerate() {
                if seg.tangent_start.x.hypot(seg.tangent_start.y) > 1e-3 {
                    if let Some(vs) = net.vertices.get(seg.start) {
                        let hp = xf.local_to_screen(
                            Vec2::new(vs.x + seg.tangent_start.x, vs.y + seg.tangent_start.y),
                            camera,
                        );
                        if (hp.x - screen.x).hypot(hp.y - screen.y) <= HANDLE_R {
                            return Some(VectorHit::Handle {
                                seg: seg_idx,
                                is_start: true,
                            });
                        }
                    }
                }
                if seg.tangent_end.x.hypot(seg.tangent_end.y) > 1e-3 {
                    if let Some(ve) = net.vertices.get(seg.end) {
                        let hp = xf.local_to_screen(
                            Vec2::new(ve.x + seg.tangent_end.x, ve.y + seg.tangent_end.y),
                            camera,
                        );
                        if (hp.x - screen.x).hypot(hp.y - screen.y) <= HANDLE_R {
                            return Some(VectorHit::Handle {
                                seg: seg_idx,
                                is_start: false,
                            });
                        }
                    }
                }
            }
        }

        // 2. Anchor vertices
        let mut best_v: Option<(usize, f32)> = None;
        for (i, v) in net.vertices.iter().enumerate() {
            let sp = xf.local_to_screen(v.pos(), camera);
            let dist = (sp.x - screen.x).hypot(sp.y - screen.y);
            if dist <= VERTEX_R && best_v.is_none_or(|(_, d)| dist < d) {
                best_v = Some((i, dist));
            }
        }
        if let Some((idx, _)) = best_v {
            return Some(VectorHit::Vertex(idx));
        }

        // 3. Segments (sampling 20 langkah per kubik untuk hit-test presisi)
        let mut best_seg: Option<(usize, f32, f32)> = None;
        for (seg_idx, seg) in net.segments.iter().enumerate() {
            let (Some(vs), Some(ve)) = (net.vertices.get(seg.start), net.vertices.get(seg.end)) else {
                continue;
            };
            let p0 = xf.local_to_screen(vs.pos(), camera);
            let c1 = xf.local_to_screen(
                Vec2::new(vs.x + seg.tangent_start.x, vs.y + seg.tangent_start.y),
                camera,
            );
            let c2 = xf.local_to_screen(
                Vec2::new(ve.x + seg.tangent_end.x, ve.y + seg.tangent_end.y),
                camera,
            );
            let p3 = xf.local_to_screen(ve.pos(), camera);

            const STEPS: usize = 20;
            for step in 0..=STEPS {
                let t = step as f32 / STEPS as f32;
                let pt = eval_cubic(p0, c1, c2, p3, t);
                let dist = (pt.x - screen.x).hypot(pt.y - screen.y);
                if dist <= SEG_R && best_seg.is_none_or(|(_, _, d)| dist < d) {
                    best_seg = Some((seg_idx, t, dist));
                }
            }
        }
        best_seg.map(|(seg, t, _)| VectorHit::Segment { seg, t })
    }

    /// Menangani `PointerDown` di Vector Edit Mode. Mengembalikan `true` jika `net` berubah.
    pub(crate) fn pointer_down(
        &mut self,
        screen: Vec2,
        modifiers: Modifiers,
        net: &mut VectorNetwork,
        xf: &VectorTransform,
        camera: &Camera2D,
    ) -> bool {
        let hit = self.hit_test(screen, net, xf, camera);
        self.hover = hit;
        let local = xf.screen_to_local(screen, camera);

        match self.tool {
            VectorEditTool::Move => {
                match hit {
                    Some(VectorHit::Handle { seg, is_start }) => {
                        if let Some(s) = net.segments.get(seg).copied() {
                            let vi = if is_start { s.start } else { s.end };
                            if !self.selected_vertices.contains(&vi) {
                                self.selected_vertices = vec![vi];
                            }
                            if modifiers.from_center {
                                // Alt+Drag pada handle = pecah mirroring jadi independen (sudut cusp)
                                net.set_vertex_mirroring(vi, HandleMirroring::None);
                            }
                        }
                        self.drag = Some(VectorDrag::MoveHandle { seg, is_start });
                        false
                    }
                    Some(VectorHit::Vertex(v_idx)) => {
                        if modifiers.from_center {
                            // Alt+Drag pada vertex di Move mode = tarik keluar handle Bezier simetris
                            self.selected_vertices = vec![v_idx];
                            self.drag = Some(VectorDrag::PullVertexHandles { v_idx });
                            return false;
                        }
                        if modifiers.additive_select {
                            if let Some(pos) = self.selected_vertices.iter().position(|&v| v == v_idx)
                            {
                                self.selected_vertices.remove(pos);
                            } else {
                                self.selected_vertices.push(v_idx);
                            }
                        } else if !self.selected_vertices.contains(&v_idx) {
                            self.selected_vertices = vec![v_idx];
                        }
                        let origins = self
                            .selected_vertices
                            .iter()
                            .filter_map(|&idx| net.vertices.get(idx).map(|v| (idx, v.pos())))
                            .collect();
                        self.drag = Some(VectorDrag::MoveVertices {
                            start_local: local,
                            origins,
                        });
                        false
                    }
                    Some(VectorHit::Segment { seg, .. }) => {
                        if let Some(s) = net.segments.get(seg).copied() {
                            self.selected_vertices = vec![s.start, s.end];
                            let origins = self
                                .selected_vertices
                                .iter()
                                .filter_map(|&idx| net.vertices.get(idx).map(|v| (idx, v.pos())))
                                .collect();
                            self.drag = Some(VectorDrag::MoveVertices {
                                start_local: local,
                                origins,
                            });
                        }
                        false
                    }
                    None => {
                        if !modifiers.additive_select {
                            self.selected_vertices.clear();
                        }
                        false
                    }
                }
            }
            VectorEditTool::Lasso => {
                // Klik langsung di atas vertex yang sudah terpilih = geser grup vertex terpilih
                if let Some(VectorHit::Vertex(v_idx)) = hit {
                    if self.selected_vertices.contains(&v_idx) && !modifiers.additive_select {
                        let origins = self
                            .selected_vertices
                            .iter()
                            .filter_map(|&idx| net.vertices.get(idx).map(|v| (idx, v.pos())))
                            .collect();
                        self.drag = Some(VectorDrag::MoveVertices {
                            start_local: local,
                            origins,
                        });
                        return false;
                    }
                }
                self.drag = Some(VectorDrag::Lasso {
                    points_screen: vec![screen],
                    additive: modifiers.additive_select,
                });
                false
            }
            VectorEditTool::Pen => {
                match hit {
                    Some(VectorHit::Handle { seg, is_start }) => {
                        // Gaya Illustrator: Pen tool dapat langsung menarik handle Bezier pada path yang sudah ada
                        if let Some(s) = net.segments.get(seg).copied() {
                            let vi = if is_start { s.start } else { s.end };
                            self.selected_vertices = vec![vi];
                            if modifiers.from_center || modifiers.edit_pivot {
                                net.set_vertex_mirroring(vi, HandleMirroring::None);
                            }
                        }
                        self.drag = Some(VectorDrag::MoveHandle { seg, is_start });
                        false
                    }
                    Some(VectorHit::Vertex(v_idx)) => {
                        if let Some(prev) = self.active_pen_vertex {
                            if prev == v_idx {
                                // Gaya Illustrator: klik ulang anchor aktif = potong outgoing handle (sudut tajam keluar)
                                self.pending_out_tangent = None;
                                return false;
                            }
                            let out_tan = self.pending_out_tangent.take().unwrap_or(Vec2::ZERO);
                            let seg_idx = net.add_segment(prev, v_idx, out_tan, Vec2::ZERO);
                            self.selected_vertices = vec![v_idx];
                            // Menutup loop: hentikan rantai pen aktif
                            self.active_pen_vertex = None;
                            self.pending_out_tangent = None;
                            self.drag = Some(VectorDrag::PenPullHandle {
                                v_idx,
                                incoming_seg: Some(seg_idx),
                            });
                            return true;
                        }
                        // Tidak sedang menyambung rantai pen -> edit anchor yang sudah ada (gaya Illustrator):
                        // - Alt+klik/drag: Convert Anchor Point (reset sudut tajam / tarik handle halus)
                        // - Ujung terbuka (degree <= 1): lanjutkan menggambar dari titik ujung tersebut
                        // - Titik tengah/interior (degree >= 2): hapus anchor sambil menyambung kurva (Pen `-`)
                        if modifiers.from_center || modifiers.edit_pivot {
                            net.set_vertex_mirroring(v_idx, HandleMirroring::AngleAndLength);
                            for s in &mut net.segments {
                                if s.start == v_idx {
                                    s.tangent_start = Vec2::ZERO;
                                }
                                if s.end == v_idx {
                                    s.tangent_end = Vec2::ZERO;
                                }
                            }
                            let incoming_seg = net
                                .segments
                                .iter()
                                .position(|s| s.end == v_idx || s.start == v_idx);
                            self.selected_vertices = vec![v_idx];
                            self.pending_out_tangent = None;
                            self.drag = Some(VectorDrag::PenPullHandle {
                                v_idx,
                                incoming_seg,
                            });
                            return true;
                        }
                        let degree = net
                            .segments
                            .iter()
                            .filter(|s| s.start == v_idx || s.end == v_idx)
                            .count();
                        if degree <= 1 {
                            self.active_pen_vertex = Some(v_idx);
                            self.pending_out_tangent = None;
                            self.selected_vertices = vec![v_idx];
                            let incoming_seg = net
                                .segments
                                .iter()
                                .position(|s| s.end == v_idx || s.start == v_idx);
                            self.drag = Some(VectorDrag::PenPullHandle {
                                v_idx,
                                incoming_seg,
                            });
                            false
                        } else {
                            let dissolved = net.dissolve_vertex(v_idx);
                            self.selected_vertices.clear();
                            self.active_pen_vertex = None;
                            self.pending_out_tangent = None;
                            dissolved
                        }
                    }
                    Some(VectorHit::Segment { seg, t }) => {
                        // Gaya Illustrator (Pen `+`): sisipkan titik baru di segmen tanpa membuat garis menggantung,
                        // dan langsung izinkan geser titik baru jika pengguna menahan klik-drag.
                        if let Some(new_v) = net.split_segment(seg, t) {
                            self.selected_vertices = vec![new_v];
                            self.active_pen_vertex = None;
                            self.pending_out_tangent = None;
                            if let Some(v) = net.vertices.get(new_v) {
                                self.drag = Some(VectorDrag::MoveVertices {
                                    start_local: local,
                                    origins: vec![(new_v, v.pos())],
                                });
                            }
                            return true;
                        }
                        false
                    }
                    _ => {
                        let new_v = net.add_vertex(local.x, local.y, 0.0);
                        let out_tan = self.pending_out_tangent.take().unwrap_or(Vec2::ZERO);
                        let incoming_seg = if let Some(prev) = self.active_pen_vertex {
                            if prev < net.vertices.len() && prev != new_v {
                                Some(net.add_segment(prev, new_v, out_tan, Vec2::ZERO))
                            } else {
                                None
                            }
                        } else {
                            None
                        };
                        self.active_pen_vertex = Some(new_v);
                        self.selected_vertices = vec![new_v];
                        self.drag = Some(VectorDrag::PenPullHandle {
                            v_idx: new_v,
                            incoming_seg,
                        });
                        true
                    }
                }
            }
            VectorEditTool::Bend => match hit {
                Some(VectorHit::Segment { seg, t }) => {
                    self.drag = Some(VectorDrag::BendSegment { seg, t });
                    false
                }
                Some(VectorHit::Vertex(v_idx)) => {
                    // Klik vertex di Bend mode = toggle sudut tajam <-> halus simetris
                    let has_tangents = net.segments.iter().any(|s| {
                        (s.start == v_idx && s.tangent_start.x.hypot(s.tangent_start.y) > 1e-3)
                            || (s.end == v_idx && s.tangent_end.x.hypot(s.tangent_end.y) > 1e-3)
                    });
                    if has_tangents {
                        net.set_vertex_mirroring(v_idx, HandleMirroring::None);
                        for s in &mut net.segments {
                            if s.start == v_idx {
                                s.tangent_start = Vec2::ZERO;
                            }
                            if s.end == v_idx {
                                s.tangent_end = Vec2::ZERO;
                            }
                        }
                    } else {
                        // Buat handle halus otomatis sejajar vektor antar tetangga
                        let neighbors: Vec<(usize, bool, Vec2)> = net
                            .segments
                            .iter()
                            .enumerate()
                            .filter_map(|(si, s)| {
                                if s.start == v_idx {
                                    net.vertices.get(s.end).map(|v| (si, true, v.pos()))
                                } else if s.end == v_idx {
                                    net.vertices.get(s.start).map(|v| (si, false, v.pos()))
                                } else {
                                    None
                                }
                            })
                            .collect();
                        if neighbors.len() >= 2 {
                            let p_prev = neighbors[0].2;
                            let p_next = neighbors[1].2;
                            let dx = p_next.x - p_prev.x;
                            let dy = p_next.y - p_prev.y;
                            let len = dx.hypot(dy).max(1.0);
                            let h_len = (len * 0.2).clamp(8.0, 60.0);
                            let ux = dx / len;
                            let uy = dy / len;
                            net.set_vertex_mirroring(v_idx, HandleMirroring::AngleAndLength);
                            let (si0, is_s0, _) = neighbors[0];
                            let (si1, is_s1, _) = neighbors[1];
                            if is_s0 {
                                net.segments[si0].tangent_start = Vec2::new(-ux * h_len, -uy * h_len);
                            } else {
                                net.segments[si0].tangent_end = Vec2::new(-ux * h_len, -uy * h_len);
                            }
                            if is_s1 {
                                net.segments[si1].tangent_start = Vec2::new(ux * h_len, uy * h_len);
                            } else {
                                net.segments[si1].tangent_end = Vec2::new(ux * h_len, uy * h_len);
                            }
                        }
                    }
                    self.selected_vertices = vec![v_idx];
                    true
                }
                _ => false,
            },
            VectorEditTool::Cut => {
                if let Some(VectorHit::Segment { seg, t }) = hit {
                    if let Some(new_v) = net.split_segment(seg, t) {
                        self.selected_vertices = vec![new_v];
                        return true;
                    }
                }
                false
            }
            VectorEditTool::Paint => net.toggle_region_at(local),
            VectorEditTool::Erase => match hit {
                Some(VectorHit::Vertex(v_idx)) => {
                    net.remove_vertex(v_idx);
                    self.selected_vertices.clear();
                    if self.active_pen_vertex == Some(v_idx) {
                        self.active_pen_vertex = None;
                    }
                    true
                }
                Some(VectorHit::Segment { seg, .. }) => {
                    net.remove_segment(seg);
                    true
                }
                _ => false,
            },
            VectorEditTool::ShapeBuilder => {
                let planarized = net.planarize_intersections() > 0;
                if modifiers.from_center {
                    // Alt+Click = hapus/lubangi face yang diklik
                    return net.shape_builder_remove_region(local) || planarized;
                }
                self.drag = Some(VectorDrag::ShapeBuilderMerge {
                    points_local: vec![local],
                    points_screen: vec![screen],
                });
                planarized
            }
            VectorEditTool::VariableWidth => {
                // 1. Cek width handle yang sudah ada agar bisa langsung ditarik ulang
                for wp in &net.width_profile {
                    if let Some((pt, tan)) = net.eval_segment_point_and_tangent(wp.seg_index, wp.t) {
                        let len = tan.x.hypot(tan.y).max(1e-4);
                        let nx = -tan.y / len;
                        let ny = tan.x / len;
                        let left_s = xf.local_to_screen(
                            Vec2::new(pt.x + nx * wp.left_width, pt.y + ny * wp.left_width),
                            camera,
                        );
                        let right_s = xf.local_to_screen(
                            Vec2::new(pt.x - nx * wp.right_width, pt.y - ny * wp.right_width),
                            camera,
                        );
                        let center_s = xf.local_to_screen(pt, camera);
                        let hit_existing = [left_s, right_s, center_s]
                            .iter()
                            .any(|sp| (sp.x - screen.x).hypot(sp.y - screen.y) <= 10.0);
                        if hit_existing {
                            self.drag = Some(VectorDrag::VariableWidthPull {
                                seg: wp.seg_index,
                                t: wp.t,
                            });
                            return false;
                        }
                    }
                }
                // 2. Dukungan langsung di area segmen MAUPUN area anchor/vertex (t=0.0 atau t=1.0)
                match hit {
                    Some(VectorHit::Segment { seg, t }) => {
                        self.drag = Some(VectorDrag::VariableWidthPull { seg, t });
                        false
                    }
                    Some(VectorHit::Vertex(v_idx)) => {
                        let incident = net.segments.iter().enumerate().find_map(|(si, seg)| {
                            if seg.start == v_idx {
                                Some((si, 0.0_f32))
                            } else if seg.end == v_idx {
                                Some((si, 1.0_f32))
                            } else {
                                None
                            }
                        });
                        if let Some((seg, t)) = incident {
                            self.drag = Some(VectorDrag::VariableWidthPull { seg, t });
                        }
                        false
                    }
                    _ => false,
                }
            }
        }
    }

    /// Menangani `PointerMove` di Vector Edit Mode. Mengembalikan `true` jika `net` berubah.
    pub(crate) fn pointer_move(
        &mut self,
        screen: Vec2,
        modifiers: Modifiers,
        net: &mut VectorNetwork,
        xf: &VectorTransform,
        camera: &Camera2D,
    ) -> bool {
        if let Some(VectorDrag::ShapeBuilderMerge {
            ref mut points_local,
            ref mut points_screen,
        }) = self.drag
        {
            let should_push = points_screen
                .last()
                .is_none_or(|last| (last.x - screen.x).hypot(last.y - screen.y) >= 4.0);
            if should_push {
                points_screen.push(screen);
                points_local.push(xf.screen_to_local(screen, camera));
            }
            return false;
        }
        if let Some(VectorDrag::Lasso {
            ref mut points_screen,
            ..
        }) = self.drag
        {
            let should_push = points_screen
                .last()
                .is_none_or(|last| (last.x - screen.x).hypot(last.y - screen.y) >= 3.0);
            if should_push {
                points_screen.push(screen);
            }
            return false;
        }
        let local = xf.screen_to_local(screen, camera);
        match self.drag.clone() {
            Some(VectorDrag::MoveVertices {
                start_local,
                origins,
            }) => {
                let mut dx = local.x - start_local.x;
                let mut dy = local.y - start_local.y;
                if modifiers.constrain {
                    if dx.abs() >= dy.abs() {
                        dy = 0.0;
                    } else {
                        dx = 0.0;
                    }
                }
                for (idx, orig) in origins {
                    net.move_vertex(idx, orig.x + dx, orig.y + dy);
                }
                true
            }
            Some(VectorDrag::MoveHandle { seg, is_start }) => {
                let info = net.segments.get(seg).and_then(|s| {
                    let vi = if is_start { s.start } else { s.end };
                    net.vertices.get(vi).map(|v| (vi, v.pos()))
                });
                if let Some((vi, a)) = info {
                    if modifiers.from_center {
                        net.set_vertex_mirroring(vi, HandleMirroring::None);
                    }
                    let mut vec = Vec2::new(local.x - a.x, local.y - a.y);
                    if modifiers.constrain {
                        vec = snap_angle_45(vec);
                    }
                    net.set_segment_tangent(seg, is_start, vec);
                    return true;
                }
                false
            }
            Some(VectorDrag::PullVertexHandles { v_idx }) => {
                if let Some(v) = net.vertices.get(v_idx).copied() {
                    let mut pull = Vec2::new(local.x - v.x, local.y - v.y);
                    if modifiers.constrain {
                        pull = snap_angle_45(pull);
                    }
                    let incident: Vec<(usize, bool)> = net
                        .segments
                        .iter()
                        .enumerate()
                        .filter_map(|(si, s)| {
                            if s.start == v_idx {
                                Some((si, true))
                            } else if s.end == v_idx {
                                Some((si, false))
                            } else {
                                None
                            }
                        })
                        .collect();
                    if !incident.is_empty() {
                        net.set_vertex_mirroring(v_idx, HandleMirroring::AngleAndLength);
                        let (si0, is_s0) = incident[0];
                        if is_s0 {
                            net.segments[si0].tangent_start = pull;
                        } else {
                            net.segments[si0].tangent_end = pull;
                        }
                        if incident.len() >= 2 {
                            let (si1, is_s1) = incident[1];
                            if is_s1 {
                                net.segments[si1].tangent_start = Vec2::new(-pull.x, -pull.y);
                            } else {
                                net.segments[si1].tangent_end = Vec2::new(-pull.x, -pull.y);
                            }
                        }
                        return true;
                    }
                }
                false
            }
            Some(VectorDrag::BendSegment { seg, t }) => {
                net.bend_segment(seg, t, local);
                true
            }
            Some(VectorDrag::PenPullHandle {
                v_idx,
                incoming_seg,
            }) => {
                if let Some(v) = net.vertices.get(v_idx).copied() {
                    let mut pull = Vec2::new(local.x - v.x, local.y - v.y);
                    if modifiers.constrain {
                        pull = snap_angle_45(pull);
                    }
                    if pull.x.hypot(pull.y) > 2.0 {
                        // Simpan outgoing handle untuk segmen berikutnya (gaya Illustrator)
                        if self.active_pen_vertex == Some(v_idx) {
                            self.pending_out_tangent = Some(pull);
                        }
                        if modifiers.from_center {
                            // Alt+Drag saat menarik = patahkan sudut handle keluar saja (cusp)
                            net.set_vertex_mirroring(v_idx, HandleMirroring::None);
                        } else {
                            net.set_vertex_mirroring(v_idx, HandleMirroring::AngleAndLength);
                            if let Some(si) = incoming_seg {
                                if let Some(s) = net.segments.get_mut(si) {
                                    // Handle masuk berlawanan arah dengan tarikan keluar
                                    s.tangent_end = Vec2::new(-pull.x, -pull.y);
                                }
                            }
                        }
                        return true;
                    }
                }
                false
            }
            Some(VectorDrag::VariableWidthPull { seg, t }) => {
                if let Some((pt, _)) = net.eval_segment_point_and_tangent(seg, t) {
                    let half_w = (local.x - pt.x).hypot(local.y - pt.y).clamp(0.5, 250.0);
                    net.upsert_width_point(seg, t, half_w, half_w);
                    return true;
                }
                false
            }
            Some(VectorDrag::Lasso { .. }) | Some(VectorDrag::ShapeBuilderMerge { .. }) => false,
            None => {
                self.hover = self.hit_test(screen, net, xf, camera);
                false
            }
        }
    }

    /// Double-click pada vertex di Move mode = toggle sudut tajam <-> kurva halus dengan handle Bezier.
    pub(crate) fn double_click(
        &mut self,
        screen: Vec2,
        net: &mut VectorNetwork,
        xf: &VectorTransform,
        camera: &Camera2D,
    ) -> bool {
        if let Some(VectorHit::Vertex(v_idx)) = self.hit_test(screen, net, xf, camera) {
            let has_tangents = net.segments.iter().any(|s| {
                (s.start == v_idx && s.tangent_start.x.hypot(s.tangent_start.y) > 1e-3)
                    || (s.end == v_idx && s.tangent_end.x.hypot(s.tangent_end.y) > 1e-3)
            });
            if has_tangents {
                net.set_vertex_mirroring(v_idx, HandleMirroring::None);
                for s in &mut net.segments {
                    if s.start == v_idx {
                        s.tangent_start = Vec2::ZERO;
                    }
                    if s.end == v_idx {
                        s.tangent_end = Vec2::ZERO;
                    }
                }
            } else {
                let neighbors: Vec<(usize, bool, Vec2)> = net
                    .segments
                    .iter()
                    .enumerate()
                    .filter_map(|(si, s)| {
                        if s.start == v_idx {
                            net.vertices.get(s.end).map(|v| (si, true, v.pos()))
                        } else if s.end == v_idx {
                            net.vertices.get(s.start).map(|v| (si, false, v.pos()))
                        } else {
                            None
                        }
                    })
                    .collect();
                if neighbors.len() >= 2 {
                    let p_prev = neighbors[0].2;
                    let p_next = neighbors[1].2;
                    let dx = p_next.x - p_prev.x;
                    let dy = p_next.y - p_prev.y;
                    let len = dx.hypot(dy).max(1.0);
                    let h_len = (len * 0.22).clamp(12.0, 72.0);
                    let ux = dx / len;
                    let uy = dy / len;
                    net.set_vertex_mirroring(v_idx, HandleMirroring::AngleAndLength);
                    let (si0, is_s0, _) = neighbors[0];
                    let (si1, is_s1, _) = neighbors[1];
                    if is_s0 {
                        net.segments[si0].tangent_start = Vec2::new(-ux * h_len, -uy * h_len);
                    } else {
                        net.segments[si0].tangent_end = Vec2::new(-ux * h_len, -uy * h_len);
                    }
                    if is_s1 {
                        net.segments[si1].tangent_start = Vec2::new(ux * h_len, uy * h_len);
                    } else {
                        net.segments[si1].tangent_end = Vec2::new(ux * h_len, uy * h_len);
                    }
                }
            }
            self.selected_vertices = vec![v_idx];
            return true;
        }
        false
    }

    pub(crate) fn pointer_up(
        &mut self,
        net: &mut VectorNetwork,
        xf: &VectorTransform,
        camera: &Camera2D,
    ) -> bool {
        match self.drag.take() {
            Some(VectorDrag::Lasso {
                points_screen,
                additive,
            }) => {
                if points_screen.len() >= 3 {
                    let mut inside = Vec::new();
                    for (i, v) in net.vertices.iter().enumerate() {
                        let sp = xf.local_to_screen(v.pos(), camera);
                        if point_in_polygon(sp, &points_screen) {
                            inside.push(i);
                        }
                    }
                    if additive {
                        for idx in inside {
                            if !self.selected_vertices.contains(&idx) {
                                self.selected_vertices.push(idx);
                            }
                        }
                    } else {
                        self.selected_vertices = inside;
                    }
                }
                false
            }
            Some(VectorDrag::ShapeBuilderMerge { points_local, .. }) => {
                net.shape_builder_merge_regions(&points_local)
            }
            _ => false,
        }
    }

    /// Membangun `OverlayVectorEdit` dalam koordinat layar untuk digambar frontend.
    pub(crate) fn build_overlay(
        &self,
        net: &VectorNetwork,
        xf: &VectorTransform,
        camera: &Camera2D,
        pointer_screen: Option<Vec2>,
    ) -> OverlayVectorEdit {
        let vertices = net
            .vertices
            .iter()
            .enumerate()
            .map(|(i, v)| OverlayVectorVertex {
                index: i,
                screen_pos: xf.local_to_screen(v.pos(), camera),
                selected: self.selected_vertices.contains(&i),
                hovered: self.hover == Some(VectorHit::Vertex(i)),
                corner_radius: v.corner_radius,
                mirroring: v.mirroring,
            })
            .collect();

        let mut segments = Vec::with_capacity(net.segments.len());
        let mut handles = Vec::new();
        for (i, seg) in net.segments.iter().enumerate() {
            let (Some(vs), Some(ve)) = (net.vertices.get(seg.start), net.vertices.get(seg.end)) else {
                continue;
            };
            let p0 = xf.local_to_screen(vs.pos(), camera);
            let c1 = xf.local_to_screen(
                Vec2::new(vs.x + seg.tangent_start.x, vs.y + seg.tangent_start.y),
                camera,
            );
            let c2 = xf.local_to_screen(
                Vec2::new(ve.x + seg.tangent_end.x, ve.y + seg.tangent_end.y),
                camera,
            );
            let p3 = xf.local_to_screen(ve.pos(), camera);
            let hovered = matches!(self.hover, Some(VectorHit::Segment { seg: hs, .. }) if hs == i);
            segments.push(OverlayVectorSegment {
                index: i,
                p0,
                c1,
                c2,
                p3,
                hovered,
            });

            let show_handles = matches!(self.tool, VectorEditTool::Move | VectorEditTool::Bend | VectorEditTool::Pen);
            if (show_handles || self.selected_vertices.contains(&seg.start))
                && seg.tangent_start.x.hypot(seg.tangent_start.y) > 1e-3
            {
                handles.push(OverlayVectorHandle {
                    seg_index: i,
                    is_start: true,
                    anchor_pos: p0,
                    handle_pos: c1,
                    hovered: self.hover
                        == Some(VectorHit::Handle {
                            seg: i,
                            is_start: true,
                        }),
                });
            }
            if (show_handles || self.selected_vertices.contains(&seg.end))
                && seg.tangent_end.x.hypot(seg.tangent_end.y) > 1e-3
            {
                handles.push(OverlayVectorHandle {
                    seg_index: i,
                    is_start: false,
                    anchor_pos: p3,
                    handle_pos: c2,
                    hovered: self.hover
                        == Some(VectorHit::Handle {
                            seg: i,
                            is_start: false,
                        }),
                });
            }
        }

        // Tampilkan outgoing handle aktif saat menggambar dengan Pen Tool
        if self.tool == VectorEditTool::Pen {
            if let (Some(av), Some(out_t)) = (self.active_pen_vertex, self.pending_out_tangent) {
                if out_t.x.hypot(out_t.y) > 1e-3 {
                    if let Some(v) = net.vertices.get(av) {
                        let ap = xf.local_to_screen(v.pos(), camera);
                        let hp = xf.local_to_screen(Vec2::new(v.x + out_t.x, v.y + out_t.y), camera);
                        handles.push(OverlayVectorHandle {
                            seg_index: usize::MAX,
                            is_start: true,
                            anchor_pos: ap,
                            handle_pos: hp,
                            hovered: false,
                        });
                    }
                }
            }
        }

        let pen_preview = if self.tool == VectorEditTool::Pen && self.drag.is_none() {
            if let (Some(av), Some(ptr)) = (self.active_pen_vertex, pointer_screen) {
                net.vertices.get(av).map(|v| {
                    let p0 = xf.local_to_screen(v.pos(), camera);
                    let c1 = match self.pending_out_tangent {
                        Some(ot) => xf.local_to_screen(Vec2::new(v.x + ot.x, v.y + ot.y), camera),
                        None => p0,
                    };
                    OverlayPenPreview {
                        p0,
                        c1,
                        c2: ptr,
                        p3: ptr,
                    }
                })
            } else {
                None
            }
        } else {
            None
        };

        let lasso_polygon = match &self.drag {
            Some(VectorDrag::Lasso { points_screen, .. }) => points_screen.clone(),
            _ => Vec::new(),
        };

        let regions = if matches!(
            self.tool,
            VectorEditTool::Paint | VectorEditTool::ShapeBuilder
        ) {
            let ptr_local = pointer_screen.map(|sp| xf.screen_to_local(sp, camera));
            net.extract_planar_regions()
                .into_iter()
                .map(|r| {
                    let hovered = ptr_local.is_some_and(|p| point_in_polygon(p, &r.polygon));
                    let polygon = r
                        .polygon
                        .into_iter()
                        .map(|p| xf.local_to_screen(p, camera))
                        .collect();
                    OverlayVectorRegion {
                        polygon,
                        filled: r.filled,
                        hovered,
                    }
                })
                .collect()
        } else {
            Vec::new()
        };

        let shape_builder_trail = match &self.drag {
            Some(VectorDrag::ShapeBuilderMerge { points_screen, .. }) => points_screen.clone(),
            _ => Vec::new(),
        };

        let width_handles = if self.tool == VectorEditTool::VariableWidth {
            net.width_profile
                .iter()
                .filter_map(|wp| {
                    let (pt, tan) = net.eval_segment_point_and_tangent(wp.seg_index, wp.t)?;
                    let len = tan.x.hypot(tan.y).max(1e-4);
                    let nx = -tan.y / len;
                    let ny = tan.x / len;
                    let left = Vec2::new(pt.x + nx * wp.left_width, pt.y + ny * wp.left_width);
                    let right = Vec2::new(pt.x - nx * wp.right_width, pt.y - ny * wp.right_width);
                    Some(OverlayWidthHandle {
                        seg_index: wp.seg_index,
                        t: wp.t,
                        center_pos: xf.local_to_screen(pt, camera),
                        left_pos: xf.local_to_screen(left, camera),
                        right_pos: xf.local_to_screen(right, camera),
                        width: wp.left_width + wp.right_width,
                    })
                })
                .collect()
        } else {
            Vec::new()
        };

        OverlayVectorEdit {
            node_id: self.node_id,
            tool: self.tool,
            vertices,
            segments,
            handles,
            pen_preview,
            lasso_polygon,
            regions,
            shape_builder_trail,
            width_handles,
            selected_vertices: self.selected_vertices.clone(),
        }
    }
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

fn snap_angle_45(v: Vec2) -> Vec2 {
    let len = v.x.hypot(v.y);
    if len < 1e-4 {
        return Vec2::ZERO;
    }
    let step = std::f32::consts::FRAC_PI_4;
    let angle = (v.y.atan2(v.x) / step).round() * step;
    Vec2::new(angle.cos() * len, angle.sin() * len)
}

fn point_in_polygon(pt: Vec2, poly: &[Vec2]) -> bool {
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
