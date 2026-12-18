//! Pengendali gizmo transform, seleksi multi-objek, marquee, dan penghasil `OverlayFrame`
//! dalam koordinat layar (*screen-space*) yang tajam 1px di semua UI host.

use rona_core::{Rect2D, RenderItem, RenderPlan, ResolvedContent, Vec2};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::camera::Camera2D;
use crate::input::Modifiers;
use crate::snap::{GuideLine, SnapEngine};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GizmoHandleKind {
    NorthWest,
    North,
    NorthEast,
    East,
    SouthEast,
    South,
    SouthWest,
    West,
    Rotate,
    Pivot,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CursorHint {
    #[default]
    Default,
    Move,
    Grabbing,
    ResizeNs,
    ResizeEw,
    ResizeNwSe,
    ResizeNeSw,
    Rotate,
}

impl GizmoHandleKind {
    pub fn cursor_hint(self) -> CursorHint {
        match self {
            Self::North | Self::South => CursorHint::ResizeNs,
            Self::East | Self::West => CursorHint::ResizeEw,
            Self::NorthWest | Self::SouthEast => CursorHint::ResizeNwSe,
            Self::NorthEast | Self::SouthWest => CursorHint::ResizeNeSw,
            Self::Rotate => CursorHint::Rotate,
            Self::Pivot => CursorHint::Move,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GizmoHandle {
    pub kind: GizmoHandleKind,
    /// Posisi handle dalam koordinat layar logis (px).
    pub screen_pos: Vec2,
    pub cursor: CursorHint,
}

/// Kotak batas objek di koordinat layar logis (px).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OverlayBox {
    pub node_id: Option<Uuid>,
    pub screen_rect: Rect2D,
    pub rotation_deg: f32,
}

/// Perubahan transformasi yang dihasilkan oleh drag gizmo (siap diterapkan ke `Scene` & undo stack).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct NodeDelta {
    pub node_id: Uuid,
    pub dx: f32,
    pub dy: f32,
    pub dw: f32,
    pub dh: f32,
    pub drotation_deg: f32,
}

/// Data overlay siap-gambar dalam koordinat layar logis (px) untuk HTML/egui/Slint/Flutter.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct OverlayFrame {
    /// Batas kertas/layar `Scene` di koordinat layar.
    pub scene_rect: Rect2D,
    pub hover_box: Option<OverlayBox>,
    pub selection_box: Option<OverlayBox>,
    pub member_boxes: Vec<OverlayBox>,
    pub handles: Vec<GizmoHandle>,
    pub guides: Vec<GuideLine>,
    pub marquee_rect: Option<Rect2D>,
    pub cursor: CursorHint,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DragMode {
    None,
    Pan,
    Move,
    Resize(GizmoHandleKind),
    Rotate,
    Marquee,
}

#[derive(Debug, Clone)]
struct ActiveDrag {
    mode: DragMode,
    start_screen: Vec2,
    last_screen: Vec2,
    start_world: Vec2,
    start_selection_rect: Rect2D,
    start_angle_rad: f32,
    accumulated_deltas: Vec<NodeDelta>,
}

/// Pengendali interaksi seleksi, drag, resize, rotasi, dan marquee untuk `ViewportSession`.
#[derive(Debug, Clone)]
pub struct GizmoController {
    pub selected: Vec<Uuid>,
    pub hovered: Option<Uuid>,
    pub handle_hit_radius_px: f32,
    pub rotate_stem_px: f32,
    active_guides_world: Vec<GuideLine>,
    active_drag: Option<ActiveDrag>,
}

impl Default for GizmoController {
    fn default() -> Self {
        Self {
            selected: Vec::new(),
            hovered: None,
            handle_hit_radius_px: 8.0,
            rotate_stem_px: 26.0,
            active_guides_world: Vec::new(),
            active_drag: None,
        }
    }
}

impl GizmoController {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn drag_mode(&self) -> DragMode {
        self.active_drag.as_ref().map_or(DragMode::None, |d| d.mode)
    }

    pub fn set_selection(&mut self, ids: Vec<Uuid>) {
        self.selected = ids;
        self.active_guides_world.clear();
    }

    pub fn clear_selection(&mut self) {
        self.selected.clear();
        self.active_guides_world.clear();
    }

    /// Membangun daftar 10 handle gizmo (8 resize + rotate + pivot) dari kotak seleksi layar.
    pub fn build_handles(&self, screen_rect: Rect2D) -> Vec<GizmoHandle> {
        let cx = (screen_rect.min_x + screen_rect.max_x) * 0.5;
        let cy = (screen_rect.min_y + screen_rect.max_y) * 0.5;
        let pts = [
            (GizmoHandleKind::NorthWest, Vec2::new(screen_rect.min_x, screen_rect.min_y)),
            (GizmoHandleKind::North, Vec2::new(cx, screen_rect.min_y)),
            (GizmoHandleKind::NorthEast, Vec2::new(screen_rect.max_x, screen_rect.min_y)),
            (GizmoHandleKind::East, Vec2::new(screen_rect.max_x, cy)),
            (GizmoHandleKind::SouthEast, Vec2::new(screen_rect.max_x, screen_rect.max_y)),
            (GizmoHandleKind::South, Vec2::new(cx, screen_rect.max_y)),
            (GizmoHandleKind::SouthWest, Vec2::new(screen_rect.min_x, screen_rect.max_y)),
            (GizmoHandleKind::West, Vec2::new(screen_rect.min_x, cy)),
            (
                GizmoHandleKind::Rotate,
                Vec2::new(cx, screen_rect.min_y - self.rotate_stem_px),
            ),
            (GizmoHandleKind::Pivot, Vec2::new(cx, cy)),
        ];
        pts.into_iter()
            .map(|(kind, screen_pos)| GizmoHandle {
                kind,
                screen_pos,
                cursor: kind.cursor_hint(),
            })
            .collect()
    }

    /// Menguji apakah titik layar mengenai salah satu handle gizmo aktif.
    pub fn hit_test_handle(&self, screen_pos: Vec2, plan: &RenderPlan, camera: &Camera2D) -> Option<GizmoHandleKind> {
        let world_bounds = plan.selection_bounds(&self.selected)?;
        let screen_rect = camera.world_rect_to_screen(world_bounds);
        let r2 = self.handle_hit_radius_px * self.handle_hit_radius_px;
        for h in self.build_handles(screen_rect) {
            let dx = screen_pos.x - h.screen_pos.x;
            let dy = screen_pos.y - h.screen_pos.y;
            if dx * dx + dy * dy <= r2 {
                return Some(h.kind);
            }
        }
        None
    }

    /// Memulai interaksi saat tombol mouse/pointer ditekan.
    pub fn pointer_down(
        &mut self,
        screen_pos: Vec2,
        is_pan_button: bool,
        modifiers: Modifiers,
        plan: &RenderPlan,
        camera: &Camera2D,
    ) -> bool {
        self.active_guides_world.clear();
        let world_pos = camera.screen_to_world(screen_pos);

        if is_pan_button {
            self.active_drag = Some(ActiveDrag {
                mode: DragMode::Pan,
                start_screen: screen_pos,
                last_screen: screen_pos,
                start_world: world_pos,
                start_selection_rect: Rect2D::new(0.0, 0.0, 0.0, 0.0),
                start_angle_rad: 0.0,
                accumulated_deltas: Vec::new(),
            });
            return false;
        }

        // 1. Prioritas tertinggi: handle gizmo seleksi aktif
        if let Some(handle) = self.hit_test_handle(screen_pos, plan, camera) {
            if let Some(sel_rect) = plan.selection_bounds(&self.selected) {
                let cx = (sel_rect.min_x + sel_rect.max_x) * 0.5;
                let cy = (sel_rect.min_y + sel_rect.max_y) * 0.5;
                let mode = match handle {
                    GizmoHandleKind::Rotate => DragMode::Rotate,
                    GizmoHandleKind::Pivot => DragMode::Move,
                    other => DragMode::Resize(other),
                };
                self.active_drag = Some(ActiveDrag {
                    mode,
                    start_screen: screen_pos,
                    last_screen: screen_pos,
                    start_world: world_pos,
                    start_selection_rect: sel_rect,
                    start_angle_rad: (world_pos.y - cy).atan2(world_pos.x - cx),
                    accumulated_deltas: Vec::new(),
                });
                return false;
            }
        }

        // 2. Hit-test body node (abaikan node locked)
        let mut selection_changed = false;
        if let Some(hit) = plan.hit_test(world_pos.x, world_pos.y).filter(|i| !i.locked) {
            let hit_id = hit.node_id;
            if modifiers.shift {
                if let Some(idx) = self.selected.iter().position(|&id| id == hit_id) {
                    self.selected.remove(idx);
                } else {
                    self.selected.push(hit_id);
                }
                selection_changed = true;
            } else if !self.selected.contains(&hit_id) {
                self.selected = vec![hit_id];
                selection_changed = true;
            }

            if let Some(sel_rect) = plan.selection_bounds(&self.selected) {
                self.active_drag = Some(ActiveDrag {
                    mode: DragMode::Move,
                    start_screen: screen_pos,
                    last_screen: screen_pos,
                    start_world: world_pos,
                    start_selection_rect: sel_rect,
                    start_angle_rad: 0.0,
                    accumulated_deltas: Vec::new(),
                });
            }
            return selection_changed;
        }

        // 3. Area kosong → mulai Marquee selection
        if !modifiers.shift && !self.selected.is_empty() {
            self.selected.clear();
            selection_changed = true;
        }
        self.active_drag = Some(ActiveDrag {
            mode: DragMode::Marquee,
            start_screen: screen_pos,
            last_screen: screen_pos,
            start_world: world_pos,
            start_selection_rect: Rect2D::new(0.0, 0.0, 0.0, 0.0),
            start_angle_rad: 0.0,
            accumulated_deltas: Vec::new(),
        });
        selection_changed
    }

    /// Memproses pergerakan pointer; mengembalikan `(pan_delta, node_deltas, hover_changed)`.
    pub fn pointer_move(
        &mut self,
        screen_pos: Vec2,
        modifiers: Modifiers,
        plan: &RenderPlan,
        camera: &Camera2D,
        snap: &SnapEngine,
    ) -> (Option<Vec2>, Vec<NodeDelta>, bool) {
        let world_pos = camera.screen_to_world(screen_pos);

        if let Some(ref mut drag) = self.active_drag {
            let frame_screen_delta = Vec2::new(
                screen_pos.x - drag.last_screen.x,
                screen_pos.y - drag.last_screen.y,
            );
            drag.last_screen = screen_pos;

            match drag.mode {
                DragMode::Pan => {
                    return (Some(frame_screen_delta), Vec::new(), false);
                }
                DragMode::Marquee => {
                    return (None, Vec::new(), false);
                }
                DragMode::Move => {
                    let mut raw_dx = world_pos.x - drag.start_world.x;
                    let mut raw_dy = world_pos.y - drag.start_world.y;
                    if modifiers.shift {
                        if raw_dx.abs() >= raw_dy.abs() {
                            raw_dy = 0.0;
                        } else {
                            raw_dx = 0.0;
                        }
                    }
                    let candidate = Rect2D::new(
                        drag.start_selection_rect.min_x + raw_dx,
                        drag.start_selection_rect.min_y + raw_dy,
                        drag.start_selection_rect.max_x + raw_dx,
                        drag.start_selection_rect.max_y + raw_dy,
                    );
                    let others: Vec<Rect2D> = plan
                        .items
                        .iter()
                        .filter(|i| !matches!(i.content, ResolvedContent::Empty) && !self.selected.contains(&i.node_id))
                        .map(|i| i.world_bounds)
                        .collect();
                    let snap_res = snap.snap_move(
                        candidate,
                        (plan.width, plan.height),
                        &others,
                        camera.zoom,
                        modifiers.bypass_snap(),
                    );
                    self.active_guides_world = snap_res.guides;

                    let target_dx = raw_dx + snap_res.adjustment.x;
                    let target_dy = raw_dy + snap_res.adjustment.y;
                    let step_dx = target_dx
                        - drag.accumulated_deltas.first().map_or(0.0, |d| d.dx);
                    let step_dy = target_dy
                        - drag.accumulated_deltas.first().map_or(0.0, |d| d.dy);

                    let deltas: Vec<NodeDelta> = self
                        .selected
                        .iter()
                        .map(|&node_id| NodeDelta {
                            node_id,
                            dx: step_dx,
                            dy: step_dy,
                            dw: 0.0,
                            dh: 0.0,
                            drotation_deg: 0.0,
                        })
                        .collect();
                    drag.accumulated_deltas = self
                        .selected
                        .iter()
                        .map(|&node_id| NodeDelta {
                            node_id,
                            dx: target_dx,
                            dy: target_dy,
                            dw: 0.0,
                            dh: 0.0,
                            drotation_deg: 0.0,
                        })
                        .collect();
                    return (None, deltas, false);
                }
                DragMode::Resize(handle) => {
                    let dx_w = frame_screen_delta.x / camera.zoom.max(1e-4);
                    let dy_w = frame_screen_delta.y / camera.zoom.max(1e-4);
                    let (mut dx, mut dy, mut dw, mut dh) = match handle {
                        GizmoHandleKind::East => (0.0, 0.0, dx_w, 0.0),
                        GizmoHandleKind::West => (dx_w, 0.0, -dx_w, 0.0),
                        GizmoHandleKind::South => (0.0, 0.0, 0.0, dy_w),
                        GizmoHandleKind::North => (0.0, dy_w, 0.0, -dy_w),
                        GizmoHandleKind::SouthEast => (0.0, 0.0, dx_w, dy_w),
                        GizmoHandleKind::NorthWest => (dx_w, dy_w, -dx_w, -dy_w),
                        GizmoHandleKind::NorthEast => (0.0, dy_w, dx_w, -dy_w),
                        GizmoHandleKind::SouthWest => (dx_w, 0.0, -dx_w, dy_w),
                        _ => (0.0, 0.0, 0.0, 0.0),
                    };
                    if modifiers.shift && dw.abs() > 0.0 && dh.abs() > 0.0 {
                        let m = dw.abs().max(dh.abs());
                        dw = m.copysign(dw);
                        dh = m.copysign(dh);
                    }
                    if modifiers.alt {
                        dx -= dw * 0.5;
                        dy -= dh * 0.5;
                        dw *= 2.0;
                        dh *= 2.0;
                    }
                    let deltas: Vec<NodeDelta> = self
                        .selected
                        .iter()
                        .map(|&node_id| NodeDelta {
                            node_id,
                            dx,
                            dy,
                            dw,
                            dh,
                            drotation_deg: 0.0,
                        })
                        .collect();
                    drag.accumulated_deltas = deltas.clone();
                    return (None, deltas, false);
                }
                DragMode::Rotate => {
                    let cx = (drag.start_selection_rect.min_x + drag.start_selection_rect.max_x) * 0.5;
                    let cy = (drag.start_selection_rect.min_y + drag.start_selection_rect.max_y) * 0.5;
                    let cur_angle = (world_pos.y - cy).atan2(world_pos.x - cx);
                    let raw_deg = (cur_angle - drag.start_angle_rad).to_degrees();
                    let snapped = snap.snap_angle_deg(raw_deg, modifiers.shift, modifiers.bypass_snap());
                    let prev = drag
                        .accumulated_deltas
                        .first()
                        .map_or(0.0, |d| d.drotation_deg);
                    let step_rot = snapped - prev;
                    let deltas: Vec<NodeDelta> = self
                        .selected
                        .iter()
                        .map(|&node_id| NodeDelta {
                            node_id,
                            dx: 0.0,
                            dy: 0.0,
                            dw: 0.0,
                            dh: 0.0,
                            drotation_deg: step_rot,
                        })
                        .collect();
                    drag.accumulated_deltas = self
                        .selected
                        .iter()
                        .map(|&node_id| NodeDelta {
                            node_id,
                            dx: 0.0,
                            dy: 0.0,
                            dw: 0.0,
                            dh: 0.0,
                            drotation_deg: snapped,
                        })
                        .collect();
                    return (None, deltas, false);
                }
                DragMode::None => {}
            }
        }

        // Tidak sedang drag → perbarui hover
        let next_hover = plan
            .hit_test(world_pos.x, world_pos.y)
            .filter(|i| !i.locked)
            .map(|i| i.node_id);
        let changed = next_hover != self.hovered;
        self.hovered = next_hover;
        (None, Vec::new(), changed)
    }

    /// Mengakhiri drag; mengembalikan `(committed_deltas, selection_changed)`.
    pub fn pointer_up(&mut self, plan: &RenderPlan, camera: &Camera2D) -> (Vec<NodeDelta>, bool) {
        self.active_guides_world.clear();
        let Some(drag) = self.active_drag.take() else {
            return (Vec::new(), false);
        };

        if drag.mode == DragMode::Marquee {
            let w0 = camera.screen_to_world(drag.start_screen);
            let w1 = camera.screen_to_world(drag.last_screen);
            let marquee_world = Rect2D::new(
                w0.x.min(w1.x),
                w0.y.min(w1.y),
                w0.x.max(w1.x),
                w0.y.max(w1.y),
            );
            let hits: Vec<Uuid> = plan
                .items
                .iter()
                .filter(|i| !i.locked && !matches!(i.content, ResolvedContent::Empty) && rects_intersect(marquee_world, i.world_bounds))
                .map(|i| i.node_id)
                .collect();
            let changed = hits != self.selected;
            self.selected = hits;
            return (Vec::new(), changed);
        }

        (drag.accumulated_deltas, false)
    }

    /// Membangun `OverlayFrame` lengkap dalam koordinat layar logis (px) untuk digambar host UI.
    pub fn build_overlay(&self, plan: &RenderPlan, camera: &Camera2D, pointer_screen: Option<Vec2>) -> OverlayFrame {
        let scene_rect = camera.world_rect_to_screen(Rect2D::from_size(plan.width as f32, plan.height as f32));

        let hover_box = self.hovered.and_then(|hid| {
            if self.selected.contains(&hid) {
                return None;
            }
            find_item(plan, hid).map(|it| OverlayBox {
                node_id: Some(hid),
                screen_rect: camera.world_rect_to_screen(it.world_bounds),
                rotation_deg: it.rotation,
            })
        });

        let mut member_boxes = Vec::new();
        for &sid in &self.selected {
            if let Some(it) = find_item(plan, sid) {
                member_boxes.push(OverlayBox {
                    node_id: Some(sid),
                    screen_rect: camera.world_rect_to_screen(it.world_bounds),
                    rotation_deg: it.rotation,
                });
            }
        }

        let (selection_box, handles) = if let Some(wb) = plan.selection_bounds(&self.selected) {
            let sr = camera.world_rect_to_screen(wb);
            let rot = if self.selected.len() == 1 {
                find_item(plan, self.selected[0]).map_or(0.0, |i| i.rotation)
            } else {
                0.0
            };
            (
                Some(OverlayBox {
                    node_id: if self.selected.len() == 1 {
                        Some(self.selected[0])
                    } else {
                        None
                    },
                    screen_rect: sr,
                    rotation_deg: rot,
                }),
                self.build_handles(sr),
            )
        } else {
            (None, Vec::new())
        };

        let guides = self
            .active_guides_world
            .iter()
            .map(|g| GuideLine {
                from: camera.world_to_screen(g.from),
                to: camera.world_to_screen(g.to),
                kind: g.kind,
                label: g.label.clone(),
            })
            .collect();

        let marquee_rect = self.active_drag.as_ref().and_then(|d| {
            if d.mode == DragMode::Marquee {
                Some(Rect2D::new(
                    d.start_screen.x.min(d.last_screen.x),
                    d.start_screen.y.min(d.last_screen.y),
                    d.start_screen.x.max(d.last_screen.x),
                    d.start_screen.y.max(d.last_screen.y),
                ))
            } else {
                None
            }
        });

        let cursor = match self.drag_mode() {
            DragMode::Pan => CursorHint::Grabbing,
            DragMode::Move => CursorHint::Move,
            DragMode::Rotate => CursorHint::Rotate,
            DragMode::Resize(h) => h.cursor_hint(),
            _ => pointer_screen
                .and_then(|p| self.hit_test_handle(p, plan, camera))
                .map(|h| h.cursor_hint())
                .unwrap_or_else(|| {
                    if self.hovered.is_some() {
                        CursorHint::Move
                    } else {
                        CursorHint::Default
                    }
                }),
        };

        OverlayFrame {
            scene_rect,
            hover_box,
            selection_box,
            member_boxes,
            handles,
            guides,
            marquee_rect,
            cursor,
        }
    }
}

fn find_item<'a>(plan: &'a RenderPlan, id: Uuid) -> Option<&'a RenderItem> {
    plan.items.iter().find(|i| i.node_id == id)
}

fn rects_intersect(a: Rect2D, b: Rect2D) -> bool {
    a.min_x <= b.max_x && a.max_x >= b.min_x && a.min_y <= b.max_y && a.max_y >= b.min_y
}
