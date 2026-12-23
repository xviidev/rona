//! Multi-Layer Interactive **Shape Builder** (gaya Adobe Illustrator) di `rona-viewport`.
//!
//! Memanfaatkan `boolean::build_multi_shape_arrangement` untuk memotong semua shape terpilih
//! pada ruang world bersama menjadi planar faces, lalu pengguna dapat:
//! - **Drag lintas face** untuk menggabungkan (*merge*) beberapa face menjadi satu shape utuh.
//! - **`Alt+Click` / `Alt+Drag`** untuk menghapus / melubangi face tertentu.
//! - **Apply (`Enter` / `Done`)** untuk menghasilkan node `Path` bersih dengan kurva Bézier utuh.

use std::collections::{HashMap, HashSet};

use rona_core::vector_network::{HandleMirroring, VectorNetwork, VectorVertex};
use rona_core::Vec2;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::boolean::build_multi_shape_arrangement;
use crate::camera::Camera2D;
use crate::input::Modifiers;

/// Satu face planar hasil irisan multi-shape dalam sesi Shape Builder.
#[derive(Debug, Clone)]
pub struct BuilderFace {
    pub id: usize,
    pub group_id: usize,
    pub active: bool,
    pub segment_indices: Vec<usize>,
    pub polygon_world: Vec<Vec2>,
}

/// Overlay satu region Shape Builder di koordinat layar.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OverlayBuilderRegion {
    pub id: usize,
    pub group_id: usize,
    pub polygon: Vec<Vec2>,
    pub hovered: bool,
    pub in_drag: bool,
}

/// Snapshot overlay Multi-Layer Shape Builder untuk dirender `viewport-overlay.ts`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OverlayShapeBuilder {
    pub source_node_ids: Vec<Uuid>,
    pub regions: Vec<OverlayBuilderRegion>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub drag_trail: Vec<Vec2>,
    pub is_erase_mode: bool,
}

#[derive(Debug, Clone)]
enum BuilderDrag {
    Merge {
        trail_screen: Vec<Vec2>,
        touched_faces: Vec<usize>,
    },
    Erase {
        trail_screen: Vec<Vec2>,
    },
}

/// State aktif sesi Multi-Layer Shape Builder di `ViewportSession`.
#[derive(Debug, Clone)]
pub struct MultiShapeBuilderState {
    pub source_node_ids: Vec<Uuid>,
    pub arrangement: VectorNetwork,
    pub faces: Vec<BuilderFace>,
    pub hover_face: Option<usize>,
    drag: Option<BuilderDrag>,
}

impl MultiShapeBuilderState {
    /// Membangun sesi Shape Builder dari daftar `operands` (sudah di ruang world bersama).
    pub fn from_operands(source_node_ids: Vec<Uuid>, operands: &[VectorNetwork]) -> Option<Self> {
        if operands.len() < 2 {
            return None;
        }
        let arrangement = build_multi_shape_arrangement(operands);
        let detected = arrangement.extract_planar_regions();
        if detected.is_empty() {
            return None;
        }

        // Bangun poligon per operand untuk memastikan hanya face yang benar-benar inside minimal 1 operand
        let operand_polys: Vec<Vec<Vec<Vec2>>> = operands
            .iter()
            .map(sample_operand_loops)
            .collect();

        let mut faces = Vec::new();
        for reg in detected {
            if reg.polygon.len() < 3 || reg.segment_indices.is_empty() {
                continue;
            }
            let Some(probe) = interior_point(&reg.polygon) else {
                continue;
            };
            let inside_any = operand_polys.iter().any(|loops| {
                let mut inside = false;
                for poly in loops {
                    if point_in_poly(probe, poly) {
                        inside = !inside;
                    }
                }
                inside
            });
            if !inside_any {
                continue;
            }
            let id = faces.len();
            faces.push(BuilderFace {
                id,
                group_id: id,
                active: true,
                segment_indices: reg.segment_indices,
                polygon_world: reg.polygon,
            });
        }

        if faces.is_empty() {
            return None;
        }

        Some(Self {
            source_node_ids,
            arrangement,
            faces,
            hover_face: None,
            drag: None,
        })
    }

    pub fn is_dragging(&self) -> bool {
        self.drag.is_some()
    }

    pub fn cancel_drag(&mut self) {
        self.drag = None;
    }

    fn hit_face_world(&self, world_pt: Vec2) -> Option<usize> {
        self.faces
            .iter()
            .find(|f| f.active && point_in_poly(world_pt, &f.polygon_world))
            .map(|f| f.id)
    }

    pub fn pointer_down(&mut self, screen: Vec2, modifiers: Modifiers, camera: &Camera2D) -> bool {
        let world_pt = camera.screen_to_world(screen);
        let hit = self.hit_face_world(world_pt);
        self.hover_face = hit;

        if modifiers.from_center {
            // Alt+Click / Alt+Drag = hapus face (atau seluruh grup face yang disentuh)
            let mut changed = false;
            if let Some(fid) = hit {
                let gid = self.faces[fid].group_id;
                for f in &mut self.faces {
                    if f.group_id == gid && f.active {
                        f.active = false;
                        changed = true;
                    }
                }
            }
            self.drag = Some(BuilderDrag::Erase {
                trail_screen: vec![screen],
            });
            return changed;
        }

        let mut touched = Vec::new();
        if let Some(fid) = hit {
            touched.push(fid);
        }
        self.drag = Some(BuilderDrag::Merge {
            trail_screen: vec![screen],
            touched_faces: touched,
        });
        false
    }

    pub fn pointer_move(&mut self, screen: Vec2, _modifiers: Modifiers, camera: &Camera2D) -> bool {
        let world_pt = camera.screen_to_world(screen);
        let hit = self.hit_face_world(world_pt);
        self.hover_face = hit;

        match self.drag {
            Some(BuilderDrag::Merge {
                ref mut trail_screen,
                ref mut touched_faces,
            }) => {
                if trail_screen
                    .last()
                    .is_none_or(|p| (p.x - screen.x).hypot(p.y - screen.y) >= 4.0)
                {
                    trail_screen.push(screen);
                }
                if let Some(fid) = hit {
                    if !touched_faces.contains(&fid) {
                        touched_faces.push(fid);
                    }
                }
                false
            }
            Some(BuilderDrag::Erase {
                ref mut trail_screen,
            }) => {
                if trail_screen
                    .last()
                    .is_none_or(|p| (p.x - screen.x).hypot(p.y - screen.y) >= 4.0)
                {
                    trail_screen.push(screen);
                }
                if let Some(fid) = hit {
                    let gid = self.faces[fid].group_id;
                    let mut changed = false;
                    for f in &mut self.faces {
                        if f.group_id == gid && f.active {
                            f.active = false;
                            changed = true;
                        }
                    }
                    return changed;
                }
                false
            }
            None => false,
        }
    }

    pub fn pointer_up(&mut self) -> bool {
        match self.drag.take() {
            Some(BuilderDrag::Merge { touched_faces, .. }) => {
                if touched_faces.len() < 2 {
                    return false;
                }
                let target_gid = self.faces[touched_faces[0]].group_id;
                let source_gids: HashSet<usize> = touched_faces
                    .iter()
                    .map(|&fid| self.faces[fid].group_id)
                    .collect();
                let mut merged = false;
                for f in &mut self.faces {
                    if f.active && source_gids.contains(&f.group_id) && f.group_id != target_gid {
                        f.group_id = target_gid;
                        merged = true;
                    }
                }
                merged
            }
            _ => false,
        }
    }

    /// Membangun daftar `VectorNetwork` final (satu per grup face aktif; segmen internal antar
    /// face dalam satu grup otomatis dibuang sehingga bentuknya menyatu mulus!).
    pub fn build_result_networks(&self) -> Vec<VectorNetwork> {
        let mut by_group: HashMap<usize, Vec<&BuilderFace>> = HashMap::new();
        let mut group_order: Vec<usize> = Vec::new();
        for f in &self.faces {
            if !f.active {
                continue;
            }
            if !by_group.contains_key(&f.group_id) {
                group_order.push(f.group_id);
            }
            by_group.entry(f.group_id).or_default().push(f);
        }

        let mut results = Vec::with_capacity(group_order.len());
        for gid in group_order {
            let Some(group_faces) = by_group.get(&gid) else {
                continue;
            };
            // Hitung frekuensi tiap segmen di dalam grup ini:
            // segmen yang muncul 1x = batas luar/lubang; muncul >= 2x = batas internal antar face yang di-merge!
            let mut seg_counts: HashMap<usize, usize> = HashMap::new();
            for f in group_faces {
                let mut uniq = f.segment_indices.clone();
                uniq.sort_unstable();
                uniq.dedup();
                for si in uniq {
                    *seg_counts.entry(si).or_insert(0) += 1;
                }
            }
            let boundary_segs: Vec<usize> = seg_counts
                .into_iter()
                .filter_map(|(si, cnt)| if cnt == 1 { Some(si) } else { None })
                .collect();
            if boundary_segs.is_empty() {
                continue;
            }
            let net = build_compact_from_indices(&self.arrangement, &boundary_segs);
            if !net.segments.is_empty() {
                results.push(net);
            }
        }
        results
    }

    pub fn build_overlay(&self, camera: &Camera2D) -> OverlayShapeBuilder {
        let hovered_gid = self
            .hover_face
            .and_then(|fid| self.faces.get(fid))
            .filter(|f| f.active)
            .map(|f| f.group_id);

        let (drag_trail, in_drag_gids, is_erase_mode) = match &self.drag {
            Some(BuilderDrag::Merge {
                trail_screen,
                touched_faces,
            }) => {
                let gids: HashSet<usize> = touched_faces
                    .iter()
                    .filter_map(|&fid| self.faces.get(fid).map(|f| f.group_id))
                    .collect();
                (trail_screen.clone(), gids, false)
            }
            Some(BuilderDrag::Erase { trail_screen }) => {
                (trail_screen.clone(), HashSet::new(), true)
            }
            None => (Vec::new(), HashSet::new(), false),
        };

        let regions = self
            .faces
            .iter()
            .filter(|f| f.active)
            .map(|f| OverlayBuilderRegion {
                id: f.id,
                group_id: f.group_id,
                polygon: f
                    .polygon_world
                    .iter()
                    .map(|&wp| camera.world_to_screen(wp))
                    .collect(),
                hovered: hovered_gid == Some(f.group_id),
                in_drag: in_drag_gids.contains(&f.group_id),
            })
            .collect();

        OverlayShapeBuilder {
            source_node_ids: self.source_node_ids.clone(),
            regions,
            drag_trail,
            is_erase_mode,
        }
    }
}

fn build_compact_from_indices(src: &VectorNetwork, seg_indices: &[usize]) -> VectorNetwork {
    let mut out = VectorNetwork::new();
    let mut v_map: Vec<Option<usize>> = vec![None; src.vertices.len()];
    for &si in seg_indices {
        let Some(seg) = src.segments.get(si) else {
            continue;
        };
        let ns = match v_map.get(seg.start).copied().flatten() {
            Some(i) => i,
            None => {
                let v = src.vertices[seg.start];
                let idx = out.vertices.len();
                out.vertices.push(VectorVertex {
                    x: v.x,
                    y: v.y,
                    corner_radius: v.corner_radius,
                    mirroring: HandleMirroring::None,
                });
                v_map[seg.start] = Some(idx);
                idx
            }
        };
        let ne = match v_map.get(seg.end).copied().flatten() {
            Some(i) => i,
            None => {
                let v = src.vertices[seg.end];
                let idx = out.vertices.len();
                out.vertices.push(VectorVertex {
                    x: v.x,
                    y: v.y,
                    corner_radius: v.corner_radius,
                    mirroring: HandleMirroring::None,
                });
                v_map[seg.end] = Some(idx);
                idx
            }
        };
        out.add_segment(ns, ne, seg.tangent_start, seg.tangent_end);
    }
    out
}

fn sample_operand_loops(net: &VectorNetwork) -> Vec<Vec<Vec2>> {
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
        let mut poly = Vec::new();
        let mut cur_si = start_si;
        let mut cur_fwd = true;
        let start_v = net.segments[start_si].start;
        let mut guard = 0;
        while !used[cur_si] && guard <= net.segments.len() + 2 {
            guard += 1;
            used[cur_si] = true;
            let s = net.segments[cur_si];
            let (Some(vs), Some(ve)) = (net.vertices.get(s.start), net.vertices.get(s.end)) else {
                break;
            };
            let p0 = vs.pos();
            let c1 = Vec2::new(vs.x + s.tangent_start.x, vs.y + s.tangent_start.y);
            let c2 = Vec2::new(ve.x + s.tangent_end.x, ve.y + s.tangent_end.y);
            let p3 = ve.pos();
            let straight = s.tangent_start.x.hypot(s.tangent_start.y) < 1e-3
                && s.tangent_end.x.hypot(s.tangent_end.y) < 1e-3;
            let steps = if straight { 1 } else { 16 };
            for k in 0..steps {
                let t = k as f32 / steps as f32;
                let u = 1.0 - t;
                let (a, b, c, d) = if cur_fwd { (p0, c1, c2, p3) } else { (p3, c2, c1, p0) };
                poly.push(Vec2::new(
                    u * u * u * a.x + 3.0 * u * u * t * b.x + 3.0 * u * t * t * c.x + t * t * t * d.x,
                    u * u * u * a.y + 3.0 * u * u * t * b.y + 3.0 * u * t * t * c.y + t * t * t * d.y,
                ));
            }
            let next_v = if cur_fwd { s.end } else { s.start };
            if next_v == start_v {
                break;
            }
            match adj.get(next_v).and_then(|l| l.iter().copied().find(|&(si, _)| !used[si])) {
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

fn point_in_poly(pt: Vec2, poly: &[Vec2]) -> bool {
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

fn interior_point(poly: &[Vec2]) -> Option<Vec2> {
    if poly.len() < 3 {
        return None;
    }
    let mut cx = 0.0_f32;
    let mut cy = 0.0_f32;
    for p in poly {
        cx += p.x;
        cy += p.y;
    }
    let c = Vec2::new(cx / poly.len() as f32, cy / poly.len() as f32);
    if point_in_poly(c, poly) {
        return Some(c);
    }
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
            if point_in_poly(p1, poly) {
                return Some(p1);
            }
            let p2 = Vec2::new(mid.x - nx * step, mid.y - ny * step);
            if point_in_poly(p2, poly) {
                return Some(p2);
            }
        }
    }
    None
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

    #[test]
    fn multi_shape_builder_merges_two_faces_and_erases_one() {
        let a = rect_net(0.0, 0.0, 100.0, 100.0);
        let b = rect_net(50.0, 0.0, 100.0, 100.0);
        let ids = vec![Uuid::new_v4(), Uuid::new_v4()];
        let mut sb = MultiShapeBuilderState::from_operands(ids, &[a, b]).expect("must detect 3 faces");
        assert_eq!(sb.faces.len(), 3);

        let cam = Camera2D::default();
        let mods = Modifiers::default();

        // Drag from left face (25, 50) to middle face (75, 50) -> merges them into 1 group!
        sb.pointer_down(cam.world_to_screen(Vec2::new(25.0, 50.0)), mods, &cam);
        sb.pointer_move(cam.world_to_screen(Vec2::new(75.0, 50.0)), mods, &cam);
        assert!(sb.pointer_up(), "dragging across 2 faces must merge them");

        // Alt+Click right face (125, 50) -> erases it!
        let alt = Modifiers { from_center: true, ..Default::default() };
        assert!(sb.pointer_down(cam.world_to_screen(Vec2::new(125.0, 50.0)), alt, &cam));
        sb.pointer_up();

        // Final result must be 1 single merged network covering [0..100, 0..100]!
        let nets = sb.build_result_networks();
        assert_eq!(nets.len(), 1);
        let bb = nets[0].tight_bounding_box().unwrap();
        assert!((bb[0] - 0.0).abs() < 0.5 && (bb[2] - 100.0).abs() < 0.5);
    }
}
