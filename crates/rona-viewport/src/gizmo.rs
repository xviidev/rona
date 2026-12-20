//! Pengendali gizmo transform, seleksi multi-objek, marquee, dan penghasil `OverlayFrame`
//! dalam koordinat layar (*screen-space*) yang tajam 1px di semua UI host.

use rona_core::{Rect2D, RenderItem, RenderPlan, ResolvedContent, Vec2};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::camera::{Camera2D, ViewportScrollbars};
use crate::config::InteractionConfig;
use crate::input::Modifiers;
use crate::snap::{GuideLine, ResizeSnapAxes, SnapEngine};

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
    /// AABB kotak di koordinat layar CSS (px) — praktis untuk menaruh floating toolbar HTML di atas/bawah objek.
    pub screen_rect: Rect2D,
    /// 4 titik sudut sejati `[TL, TR, BR, BL]` di koordinat layar CSS (px) yang mengikuti rotasi objek (OBB).
    pub corners: [Vec2; 4],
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
    #[serde(default)]
    pub danchor_x: f32,
    #[serde(default)]
    pub danchor_y: f32,
    #[serde(default)]
    pub is_corner_resize: bool,
    /// `true` jika delta berasal dari resize multi-seleksi (menskalakan font teks secara proporsional).
    #[serde(default)]
    pub is_group_resize: bool,
}

impl NodeDelta {
    pub const fn new(node_id: Uuid) -> Self {
        Self {
            node_id,
            dx: 0.0,
            dy: 0.0,
            dw: 0.0,
            dh: 0.0,
            drotation_deg: 0.0,
            danchor_x: 0.0,
            danchor_y: 0.0,
            is_corner_resize: false,
            is_group_resize: false,
        }
    }
}

/// Posisi tombol rotate relatif terhadap bounding box objek.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RotatePlacement {
    Bottom,
    #[default]
    Top,
}

fn default_true() -> bool {
    true
}

fn default_hit_radius() -> f32 {
    12.0
}

fn default_rotate_stem() -> f32 {
    30.0
}

/// Konfigurasi visibilitas, geometri, dan perilaku handle gizmo agar tiap host
/// (mis. editor video vs desain grafis vs mobile) dapat menyesuaikan tampilan tanpa menyentuh `rona-core`.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct GizmoConfig {
    #[serde(default = "default_true")]
    pub show_selection_box: bool,
    #[serde(default = "default_true")]
    pub show_hover_box: bool,
    #[serde(default = "default_true")]
    pub show_member_boxes: bool,
    #[serde(default = "default_true")]
    pub show_corner_handles: bool,
    #[serde(default = "default_true")]
    pub show_edge_handles: bool,
    #[serde(default = "default_true")]
    pub show_rotate_handle: bool,
    #[serde(default = "default_true")]
    pub show_pivot_handle: bool,
    #[serde(default = "default_true")]
    pub show_hud: bool,
    #[serde(default = "default_true")]
    pub show_guides: bool,
    /// Menampilkan garis kurva panduan `Text on Path` saat node teks melengkung terseleksi.
    #[serde(default = "default_true")]
    pub show_path_guides: bool,
    #[serde(default)]
    pub rotate_placement: RotatePlacement,
    /// Saat `true`, drag handle sudut mengunci rasio aspek objek secara default (tahan `Shift` untuk bebas).
    #[serde(default)]
    pub lock_aspect_ratio: bool,
    /// Radius area klik handle gizmo dalam piksel layar logis (default `12.0`, perbesar untuk sentuh/mobile).
    #[serde(default = "default_hit_radius")]
    pub handle_hit_radius_px: f32,
    /// Jarak tangkai tombol rotasi dari tepi bounding box dalam piksel layar logis (default `30.0`).
    #[serde(default = "default_rotate_stem")]
    pub rotate_stem_px: f32,
}

impl Default for GizmoConfig {
    fn default() -> Self {
        Self {
            show_selection_box: true,
            show_hover_box: true,
            show_member_boxes: true,
            show_corner_handles: true,
            show_edge_handles: true,
            show_rotate_handle: true,
            show_pivot_handle: true,
            show_hud: true,
            show_guides: true,
            show_path_guides: true,
            rotate_placement: RotatePlacement::Top,
            lock_aspect_ratio: false,
            handle_hit_radius_px: default_hit_radius(),
            rotate_stem_px: default_rotate_stem(),
        }
    }
}

/// Posisi pill HUD relatif terhadap bounding box (berlawanan dengan tombol Rotate).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GizmoHudPlacement {
    #[default]
    Below,
    Above,
}

/// Pill informasi kontekstual saat pengguna sedang menggeser, resize, memutar, atau memindah pivot.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GizmoHud {
    pub anchor: Vec2,
    pub placement: GizmoHudPlacement,
    pub text: String,
    pub snapped: bool,
}

/// Garis panduan vektor kurva (mis. `Text on Path`) di koordinat layar saat node terseleksi.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OverlayPathGuide {
    pub node_id: Uuid,
    pub points: Vec<Vec2>,
    pub closed: bool,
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
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub path_guides: Vec<OverlayPathGuide>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hud: Option<GizmoHud>,
    pub marquee_rect: Option<Rect2D>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scrollbars: Option<ViewportScrollbars>,
    pub cursor: CursorHint,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DragMode {
    None,
    Pan,
    Move,
    Resize(GizmoHandleKind),
    Rotate,
    Pivot,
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
    pub config: GizmoConfig,
    pub interaction: InteractionConfig,
    active_guides_world: Vec<GuideLine>,
    active_hud: Option<(String, bool)>,
    active_drag: Option<ActiveDrag>,
}

impl Default for GizmoController {
    fn default() -> Self {
        Self {
            selected: Vec::new(),
            hovered: None,
            config: GizmoConfig::default(),
            interaction: InteractionConfig::default(),
            active_guides_world: Vec::new(),
            active_hud: None,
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

    /// Membatalkan drag aktif tanpa commit, membersihkan garis magnet & HUD.
    pub fn cancel_drag(&mut self) -> bool {
        self.active_guides_world.clear();
        self.active_hud = None;
        self.active_drag.take().is_some()
    }

    pub fn set_selection(&mut self, ids: Vec<Uuid>) {
        self.selected = ids;
        self.active_guides_world.clear();
        self.active_hud = None;
    }

    pub fn clear_selection(&mut self) {
        self.selected.clear();
        self.active_guides_world.clear();
        self.active_hud = None;
    }

    /// Membangun daftar 10 handle gizmo dari kotak AABB layar (tanpa rotasi).
    pub fn build_handles(&self, screen_rect: Rect2D) -> Vec<GizmoHandle> {
        let corners = rect_corners(screen_rect);
        let pivot = Vec2::new(
            (screen_rect.min_x + screen_rect.max_x) * 0.5,
            (screen_rect.min_y + screen_rect.max_y) * 0.5,
        );
        self.build_handles_from_corners(corners, pivot)
    }

    fn show_vertical_edge_handles(&self, plan: &RenderPlan) -> bool {
        if self.selected.len() != 1 {
            return true;
        }
        if let Some(it) = find_item(plan, self.selected[0]) {
            if let ResolvedContent::Text(ref doc) = it.content {
                // Pola standar 6-handle untuk teks Auto Width / Auto Height:
                // sembunyikan handle North/South agar tidak tak sengaja mengunci ke Fixed Box.
                if doc.path.is_none() && doc.max_height.is_none() {
                    return false;
                }
            }
        }
        true
    }

    /// Membangun daftar 10 handle gizmo yang mengikuti 4 sudut terotasi (OBB) dan titik `pivot_screen`.
    pub fn build_handles_from_corners(&self, corners: [Vec2; 4], pivot_screen: Vec2) -> Vec<GizmoHandle> {
        self.build_handles_from_corners_ext(corners, pivot_screen, true)
    }

    fn build_handles_from_corners_ext(
        &self,
        corners: [Vec2; 4],
        pivot_screen: Vec2,
        include_vertical_edges: bool,
    ) -> Vec<GizmoHandle> {
        let [tl, tr, br, bl] = corners;
        let north = midpoint(tl, tr);
        let east = midpoint(tr, br);
        let south = midpoint(br, bl);
        let west = midpoint(bl, tl);

        let down_x = south.x - north.x;
        let down_y = south.y - north.y;
        let down_len = (down_x * down_x + down_y * down_y).sqrt();
        let (ux, uy) = if down_len > 1e-4 {
            (down_x / down_len, down_y / down_len)
        } else {
            (0.0, 1.0)
        };
        let stem = self.config.rotate_stem_px.clamp(8.0, 120.0);
        let rotate_pos = match self.config.rotate_placement {
            RotatePlacement::Bottom => Vec2::new(
                south.x + ux * stem,
                south.y + uy * stem,
            ),
            RotatePlacement::Top => Vec2::new(
                north.x - ux * stem,
                north.y - uy * stem,
            ),
        };

        let mut out = Vec::with_capacity(10);
        if self.interaction.can_resize() && self.config.show_corner_handles {
            for (kind, pos) in [
                (GizmoHandleKind::NorthWest, tl),
                (GizmoHandleKind::NorthEast, tr),
                (GizmoHandleKind::SouthEast, br),
                (GizmoHandleKind::SouthWest, bl),
            ] {
                out.push(GizmoHandle { kind, screen_pos: pos, cursor: kind.cursor_hint() });
            }
        }
        if self.interaction.can_resize() && self.config.show_edge_handles {
            if include_vertical_edges {
                out.push(GizmoHandle { kind: GizmoHandleKind::North, screen_pos: north, cursor: GizmoHandleKind::North.cursor_hint() });
            }
            out.push(GizmoHandle { kind: GizmoHandleKind::East, screen_pos: east, cursor: GizmoHandleKind::East.cursor_hint() });
            if include_vertical_edges {
                out.push(GizmoHandle { kind: GizmoHandleKind::South, screen_pos: south, cursor: GizmoHandleKind::South.cursor_hint() });
            }
            out.push(GizmoHandle { kind: GizmoHandleKind::West, screen_pos: west, cursor: GizmoHandleKind::West.cursor_hint() });
        }
        if self.interaction.can_rotate() && self.config.show_rotate_handle {
            out.push(GizmoHandle {
                kind: GizmoHandleKind::Rotate,
                screen_pos: rotate_pos,
                cursor: GizmoHandleKind::Rotate.cursor_hint(),
            });
        }
        if self.interaction.can_pivot() && self.config.show_pivot_handle {
            out.push(GizmoHandle {
                kind: GizmoHandleKind::Pivot,
                screen_pos: pivot_screen,
                cursor: GizmoHandleKind::Pivot.cursor_hint(),
            });
        }
        out
    }

    fn selection_geometry(&self, plan: &RenderPlan, camera: &Camera2D) -> Option<(Rect2D, [Vec2; 4], Vec2, f32)> {
        let spatial_ids: Vec<Uuid> = self
            .selected
            .iter()
            .copied()
            .filter(|id| find_item(plan, *id).is_some_and(is_spatial_item))
            .collect();
        if spatial_ids.is_empty() {
            return None;
        }
        if spatial_ids.len() == 1 {
            if let Some(it) = find_item(plan, spatial_ids[0]) {
                let sr = camera.world_rect_to_screen(it.world_bounds);
                let corners = item_screen_corners(it, camera);
                let pivot = item_screen_pivot(it, camera);
                return Some((sr, corners, pivot, it.rotation));
            }
        }
        // Saat multi-select sedang dirotasi, putar kotak gizmo awal secara kaku (OBB)
        // agar bingkai gizmo ikut berputar bersama objek, bukan melebar sebagai AABB.
        if let Some(drag) = &self.active_drag {
            if drag.mode == DragMode::Rotate {
                let wb0 = drag.start_selection_rect;
                let rot_deg = drag
                    .accumulated_deltas
                    .first()
                    .map_or(0.0, |d| d.drotation_deg);
                let cx = (wb0.min_x + wb0.max_x) * 0.5;
                let cy = (wb0.min_y + wb0.max_y) * 0.5;
                let (sin_r, cos_r) = rot_deg.to_radians().sin_cos();
                let rotate_pt = |wx: f32, wy: f32| -> Vec2 {
                    let rx = wx - cx;
                    let ry = wy - cy;
                    camera.world_to_screen(Vec2::new(
                        cx + rx * cos_r - ry * sin_r,
                        cy + rx * sin_r + ry * cos_r,
                    ))
                };
                let corners = [
                    rotate_pt(wb0.min_x, wb0.min_y),
                    rotate_pt(wb0.max_x, wb0.min_y),
                    rotate_pt(wb0.max_x, wb0.max_y),
                    rotate_pt(wb0.min_x, wb0.max_y),
                ];
                let min_x = corners.iter().map(|c| c.x).fold(f32::INFINITY, f32::min);
                let min_y = corners.iter().map(|c| c.y).fold(f32::INFINITY, f32::min);
                let max_x = corners.iter().map(|c| c.x).fold(f32::NEG_INFINITY, f32::max);
                let max_y = corners.iter().map(|c| c.y).fold(f32::NEG_INFINITY, f32::max);
                let pivot = camera.world_to_screen(Vec2::new(cx, cy));
                return Some((Rect2D::new(min_x, min_y, max_x, max_y), corners, pivot, rot_deg));
            }
        }
        let wb = plan.selection_bounds(&spatial_ids)?;
        let sr = camera.world_rect_to_screen(wb);
        let corners = rect_corners(sr);
        let pivot = Vec2::new((sr.min_x + sr.max_x) * 0.5, (sr.min_y + sr.max_y) * 0.5);
        Some((sr, corners, pivot, 0.0))
    }

    /// Menguji apakah titik layar mengenai salah satu handle gizmo aktif.
    pub fn hit_test_handle(&self, screen_pos: Vec2, plan: &RenderPlan, camera: &Camera2D) -> Option<GizmoHandleKind> {
        let (_, corners, pivot, _) = self.selection_geometry(plan, camera)?;
        let hit_r = self.config.handle_hit_radius_px.clamp(4.0, 48.0);
        let r2 = hit_r * hit_r;
        for h in self.build_handles_from_corners_ext(corners, pivot, self.show_vertical_edge_handles(plan)) {
            // Pivot hanya dapat digeser saat 1 objek terpilih.
            if h.kind == GizmoHandleKind::Pivot && self.selected.len() != 1 {
                continue;
            }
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
        self.active_hud = None;
        let world_pos = camera.screen_to_world(screen_pos);

        if is_pan_button {
            if !self.interaction.allow_pan {
                return false;
            }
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

        if !self.interaction.can_select() {
            return false;
        }

        // 1. Prioritas tertinggi: handle gizmo seleksi aktif
        if let Some(handle) = self.hit_test_handle(screen_pos, plan, camera) {
            let allowed = match handle {
                GizmoHandleKind::Rotate => self.interaction.can_rotate(),
                GizmoHandleKind::Pivot => self.interaction.can_pivot(),
                _ => self.interaction.can_resize(),
            };
            if allowed {
                if let Some(sel_rect) = plan.selection_bounds(&self.selected) {
                    let cx = (sel_rect.min_x + sel_rect.max_x) * 0.5;
                    let cy = (sel_rect.min_y + sel_rect.max_y) * 0.5;
                    let mode = match handle {
                        GizmoHandleKind::Rotate => DragMode::Rotate,
                        GizmoHandleKind::Pivot => DragMode::Pivot,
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
        }

        // 2. Hit-test body node (abaikan node locked)
        let mut selection_changed = false;
        let additive = modifiers.additive_select && self.interaction.can_multiselect();
        if let Some(hit) = plan.hit_test(world_pos.x, world_pos.y).filter(|i| !i.locked) {
            let hit_id = hit.node_id;
            if additive {
                if let Some(idx) = self.selected.iter().position(|&id| id == hit_id) {
                    self.selected.remove(idx);
                } else {
                    self.selected.push(hit_id);
                }
                selection_changed = true;
            } else if !self.selected.contains(&hit_id) || (!self.interaction.can_multiselect() && self.selected.len() > 1) {
                self.selected = vec![hit_id];
                selection_changed = true;
            }

            if self.interaction.can_move() {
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
            }
            return selection_changed;
        }

        // 3. Area kosong → bersihkan seleksi (kecuali additive) & mulai Marquee bila diizinkan
        if !additive && !self.selected.is_empty() {
            self.selected.clear();
            selection_changed = true;
        }
        if self.interaction.can_marquee() {
            self.active_drag = Some(ActiveDrag {
                mode: DragMode::Marquee,
                start_screen: screen_pos,
                last_screen: screen_pos,
                start_world: world_pos,
                start_selection_rect: Rect2D::new(0.0, 0.0, 0.0, 0.0),
                start_angle_rad: 0.0,
                accumulated_deltas: Vec::new(),
            });
        }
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
                    if modifiers.constrain {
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
                        .filter(|i| is_spatial_item(i) && !self.selected.contains(&i.node_id))
                        .map(|i| i.world_bounds)
                        .collect();
                    let snap_res = snap.snap_move(
                        candidate,
                        (plan.width, plan.height),
                        &others,
                        camera.zoom,
                        modifiers.bypass_snap,
                    );
                    self.active_guides_world = snap_res.guides;
                    let snapped_move = !self.active_guides_world.is_empty();
                    let cur_x = (drag.start_selection_rect.min_x + raw_dx + snap_res.adjustment.x).round() as i32;
                    let cur_y = (drag.start_selection_rect.min_y + raw_dy + snap_res.adjustment.y).round() as i32;
                    self.active_hud = Some((format!("X: {cur_x}  Y: {cur_y}"), snapped_move));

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
                            danchor_x: 0.0,
                            danchor_y: 0.0,
                            is_corner_resize: false,
            is_group_resize: false,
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
                            danchor_x: 0.0,
                            danchor_y: 0.0,
                            is_corner_resize: false,
            is_group_resize: false,
                        })
                        .collect();
                    return (None, deltas, false);
                }
                DragMode::Resize(handle) => {
                    let rot_rad = if self.selected.len() == 1 {
                        find_item(plan, self.selected[0])
                            .map_or(0.0_f32, |it| it.rotation.to_radians())
                    } else {
                        0.0
                    };
                    let keep_aspect = self.config.lock_aspect_ratio ^ modifiers.constrain;
                    let is_corner = matches!(
                        handle,
                        GizmoHandleKind::NorthWest
                            | GizmoHandleKind::NorthEast
                            | GizmoHandleKind::SouthEast
                            | GizmoHandleKind::SouthWest
                    );
                    let cur_rect = plan
                        .selection_bounds(&self.selected)
                        .unwrap_or(drag.start_selection_rect);
                    let gw = cur_rect.width().max(1.0);
                    let gh = cur_rect.height().max(1.0);

                    let mut snapped_resize = false;
                    let (dx, dy, dw, dh, new_w, new_h) = if rot_rad.abs() < 1e-3 {
                        // Hitung kotak kandidat langsung dari start_world + start_selection_rect
                        // agar magnet resize (tepi/tengah + lebar/tinggi sama) halus tanpa jitter.
                        let total_dx = world_pos.x - drag.start_world.x;
                        let total_dy = world_pos.y - drag.start_world.y;
                        let (mut tdx, mut tdy, mut tdw, mut tdh) = match handle {
                            GizmoHandleKind::East => (0.0, 0.0, total_dx, 0.0),
                            GizmoHandleKind::West => (total_dx, 0.0, -total_dx, 0.0),
                            GizmoHandleKind::South => (0.0, 0.0, 0.0, total_dy),
                            GizmoHandleKind::North => (0.0, total_dy, 0.0, -total_dy),
                            GizmoHandleKind::SouthEast => (0.0, 0.0, total_dx, total_dy),
                            GizmoHandleKind::NorthWest => (total_dx, total_dy, -total_dx, -total_dy),
                            GizmoHandleKind::NorthEast => (0.0, total_dy, total_dx, -total_dy),
                            GizmoHandleKind::SouthWest => (total_dx, 0.0, -total_dx, total_dy),
                            _ => (0.0, 0.0, 0.0, 0.0),
                        };
                        let sw0 = drag.start_selection_rect.width().max(1.0);
                        let sh0 = drag.start_selection_rect.height().max(1.0);
                        let aspect = sw0 / sh0;
                        if keep_aspect && is_corner && (tdw.abs() > 0.0 || tdh.abs() > 0.0) {
                            if (tdw / sw0).abs() >= (tdh / sh0).abs() {
                                tdh = tdw / aspect;
                            } else {
                                tdw = tdh * aspect;
                            }
                            tdx = match handle {
                                GizmoHandleKind::NorthWest | GizmoHandleKind::SouthWest => -tdw,
                                _ => 0.0,
                            };
                            tdy = match handle {
                                GizmoHandleKind::NorthWest | GizmoHandleKind::NorthEast => -tdh,
                                _ => 0.0,
                            };
                        }
                        if modifiers.from_center {
                            tdx -= tdw * 0.5;
                            tdy -= tdh * 0.5;
                            tdw *= 2.0;
                            tdh *= 2.0;
                        }
                        let raw_w = (sw0 + tdw).max(4.0);
                        let raw_h = (sh0 + tdh).max(4.0);
                        let cand_min_x = if matches!(
                            handle,
                            GizmoHandleKind::West | GizmoHandleKind::NorthWest | GizmoHandleKind::SouthWest
                        ) && !modifiers.from_center
                        {
                            drag.start_selection_rect.max_x - raw_w
                        } else if modifiers.from_center {
                            (drag.start_selection_rect.min_x + drag.start_selection_rect.max_x) * 0.5 - raw_w * 0.5
                        } else {
                            drag.start_selection_rect.min_x + tdx
                        };
                        let cand_min_y = if matches!(
                            handle,
                            GizmoHandleKind::North | GizmoHandleKind::NorthWest | GizmoHandleKind::NorthEast
                        ) && !modifiers.from_center
                        {
                            drag.start_selection_rect.max_y - raw_h
                        } else if modifiers.from_center {
                            (drag.start_selection_rect.min_y + drag.start_selection_rect.max_y) * 0.5 - raw_h * 0.5
                        } else {
                            drag.start_selection_rect.min_y + tdy
                        };
                        let cand_rect = Rect2D::new(cand_min_x, cand_min_y, cand_min_x + raw_w, cand_min_y + raw_h);

                        let axes = ResizeSnapAxes {
                            left: matches!(
                                handle,
                                GizmoHandleKind::West | GizmoHandleKind::NorthWest | GizmoHandleKind::SouthWest
                            ),
                            right: matches!(
                                handle,
                                GizmoHandleKind::East | GizmoHandleKind::NorthEast | GizmoHandleKind::SouthEast
                            ),
                            top: matches!(
                                handle,
                                GizmoHandleKind::North | GizmoHandleKind::NorthWest | GizmoHandleKind::NorthEast
                            ),
                            bottom: matches!(
                                handle,
                                GizmoHandleKind::South | GizmoHandleKind::SouthWest | GizmoHandleKind::SouthEast
                            ),
                            from_center: modifiers.from_center,
                        };
                        let others: Vec<Rect2D> = plan
                            .items
                            .iter()
                            .filter(|i| is_spatial_item(i) && !self.selected.contains(&i.node_id))
                            .map(|i| i.world_bounds)
                            .collect();
                        let snap_res = snap.snap_resize(
                            cand_rect,
                            axes,
                            (plan.width, plan.height),
                            &others,
                            camera.zoom,
                            modifiers.bypass_snap,
                        );
                        let mut final_rect = snap_res.rect;
                        // Jaga kunci rasio aspek bila aktif dan salah satu sumbu tertarik magnet
                        if keep_aspect && is_corner && (snap_res.snapped_x ^ snap_res.snapped_y) {
                            if snap_res.snapped_x {
                                let target_h = (final_rect.width() / aspect).max(4.0);
                                if modifiers.from_center {
                                    let cy = (final_rect.min_y + final_rect.max_y) * 0.5;
                                    final_rect.min_y = cy - target_h * 0.5;
                                    final_rect.max_y = cy + target_h * 0.5;
                                } else if axes.top {
                                    final_rect.min_y = final_rect.max_y - target_h;
                                } else {
                                    final_rect.max_y = final_rect.min_y + target_h;
                                }
                            } else {
                                let target_w = (final_rect.height() * aspect).max(4.0);
                                if modifiers.from_center {
                                    let cx = (final_rect.min_x + final_rect.max_x) * 0.5;
                                    final_rect.min_x = cx - target_w * 0.5;
                                    final_rect.max_x = cx + target_w * 0.5;
                                } else if axes.left {
                                    final_rect.min_x = final_rect.max_x - target_w;
                                } else {
                                    final_rect.max_x = final_rect.min_x + target_w;
                                }
                            }
                        }

                        self.active_guides_world = snap_res.guides;
                        snapped_resize = !self.active_guides_world.is_empty();
                        let nw = final_rect.width().max(4.0);
                        let nh = final_rect.height().max(4.0);
                        (
                            final_rect.min_x - cur_rect.min_x,
                            final_rect.min_y - cur_rect.min_y,
                            nw - gw,
                            nh - gh,
                            nw,
                            nh,
                        )
                    } else {
                        self.active_guides_world.clear();
                        let raw_dx = frame_screen_delta.x / camera.zoom.max(1e-4);
                        let raw_dy = frame_screen_delta.y / camera.zoom.max(1e-4);
                        let (sin_r, cos_r) = rot_rad.sin_cos();
                        let dx_w = raw_dx * cos_r + raw_dy * sin_r;
                        let dy_w = -raw_dx * sin_r + raw_dy * cos_r;
                        let (mut rdx, mut rdy, mut rdw, mut rdh) = match handle {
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
                        if keep_aspect && is_corner && (rdw.abs() > 0.0 || rdh.abs() > 0.0) {
                            let sw = drag.start_selection_rect.width().max(1.0);
                            let sh = drag.start_selection_rect.height().max(1.0);
                            let aspect = sw / sh;
                            if (rdw / sw).abs() >= (rdh / sh).abs() {
                                rdh = rdw / aspect;
                            } else {
                                rdw = rdh * aspect;
                            }
                            rdx = match handle {
                                GizmoHandleKind::NorthWest | GizmoHandleKind::SouthWest => -rdw,
                                _ => 0.0,
                            };
                            rdy = match handle {
                                GizmoHandleKind::NorthWest | GizmoHandleKind::NorthEast => -rdh,
                                _ => 0.0,
                            };
                        }
                        if modifiers.from_center {
                            rdx -= rdw * 0.5;
                            rdy -= rdh * 0.5;
                            rdw *= 2.0;
                            rdh *= 2.0;
                        }
                        (rdx, rdy, rdw, rdh, (gw + rdw).max(4.0), (gh + rdh).max(4.0))
                    };

                    let deltas: Vec<NodeDelta> = if self.selected.len() > 1 {
                        let eff_dw = new_w - gw;
                        let eff_dh = new_h - gh;
                        let (eff_dx, eff_dy) = if modifiers.from_center {
                            (-eff_dw * 0.5, -eff_dh * 0.5)
                        } else {
                            let edx = match handle {
                                GizmoHandleKind::West
                                | GizmoHandleKind::NorthWest
                                | GizmoHandleKind::SouthWest => -eff_dw,
                                _ => 0.0,
                            };
                            let edy = match handle {
                                GizmoHandleKind::North
                                | GizmoHandleKind::NorthWest
                                | GizmoHandleKind::NorthEast => -eff_dh,
                                _ => 0.0,
                            };
                            (edx, edy)
                        };
                        let sx = new_w / gw;
                        let sy = new_h / gh;
                        let new_min_x = cur_rect.min_x + eff_dx;
                        let new_min_y = cur_rect.min_y + eff_dy;

                        self.selected
                            .iter()
                            .map(|&node_id| {
                                if let Some(it) = find_item(plan, node_id) {
                                    let ib = it.world_bounds;
                                    let iw = it.local_bounds.width().max(1.0);
                                    let ih = it.local_bounds.height().max(1.0);
                                    let (du, dv) = warp_scale_factors(it);
                                    let node_dw = iw * (sx - 1.0);
                                    let node_dh = ih * (sy - 1.0);
                                    let cx = (ib.min_x + ib.max_x) * 0.5;
                                    let cy = (ib.min_y + ib.max_y) * 0.5;
                                    let target_cx = new_min_x + (cx - cur_rect.min_x) * sx;
                                    let target_cy = new_min_y + (cy - cur_rect.min_y) * sy;
                                    let node_dx = (target_cx - cx) - (node_dw / du) * 0.5;
                                    let node_dy = (target_cy - cy) - (node_dh / dv) * 0.5;
                                    NodeDelta {
                                        node_id,
                                        dx: node_dx,
                                        dy: node_dy,
                                        dw: node_dw / du,
                                        dh: node_dh / dv,
                                        drotation_deg: 0.0,
                                        danchor_x: 0.0,
                                        danchor_y: 0.0,
                                        is_corner_resize: is_corner,
                                        is_group_resize: true,
                                    }
                                } else {
                                    NodeDelta::new(node_id)
                                }
                            })
                            .collect()
                    } else {
                        self.selected
                            .iter()
                            .map(|&node_id| {
                                let (du, dv) = find_item(plan, node_id)
                                    .map(warp_scale_factors)
                                    .unwrap_or((1.0, 1.0));
                                NodeDelta {
                                    node_id,
                                    dx,
                                    dy,
                                    dw: dw / du,
                                    dh: dh / dv,
                                    drotation_deg: 0.0,
                                    danchor_x: 0.0,
                                    danchor_y: 0.0,
                                    is_corner_resize: is_corner,
                                    is_group_resize: false,
                                }
                            })
                            .collect()
                    };
                    let cur_w = new_w.round() as i32;
                    let cur_h = new_h.round() as i32;
                    let label = if keep_aspect && is_corner {
                        format!("W: {cur_w} × H: {cur_h}  [Lock]")
                    } else {
                        format!("W: {cur_w} × H: {cur_h}")
                    };
                    self.active_hud = Some((label, snapped_resize || (keep_aspect && is_corner)));
                    drag.accumulated_deltas = deltas.clone();
                    return (None, deltas, false);
                }
                DragMode::Rotate => {
                    let cx = (drag.start_selection_rect.min_x + drag.start_selection_rect.max_x) * 0.5;
                    let cy = (drag.start_selection_rect.min_y + drag.start_selection_rect.max_y) * 0.5;
                    let cur_angle = (world_pos.y - cy).atan2(world_pos.x - cx);
                    let raw_deg = (cur_angle - drag.start_angle_rad).to_degrees();
                    let snapped = snap.snap_angle_deg(raw_deg, modifiers.constrain, modifiers.bypass_snap);
                    let is_snapped = (snapped - raw_deg).abs() > 0.05;
                    let total_deg = if self.selected.len() == 1 {
                        find_item(plan, self.selected[0])
                            .map_or(snapped, |it| it.rotation + (snapped - drag.accumulated_deltas.first().map_or(0.0, |d| d.drotation_deg)))
                    } else {
                        snapped
                    };
                    let norm = total_deg.rem_euclid(360.0);
                    let display = if norm > 180.0 { norm - 360.0 } else { norm };
                    let txt = if (display - display.round()).abs() < 0.05 {
                        format!("{:.0}°", display.round())
                    } else {
                        format!("{:.1}°", display)
                    };
                    self.active_hud = Some((txt, is_snapped));
                    self.active_guides_world.clear();
                    if is_snapped {
                        let bw = (drag.start_selection_rect.max_x - drag.start_selection_rect.min_x).max(1.0);
                        let bh = (drag.start_selection_rect.max_y - drag.start_selection_rect.min_y).max(1.0);
                        let rad = total_deg.to_radians();
                        let ux = rad.cos();
                        let uy = rad.sin();
                        // Proporsional ke objek (+24px) dan dijepit agar tidak keluar batas scene.
                        let desired = (bw * 0.5) * ux.abs() + (bh * 0.5) * uy.abs() + 24.0;
                        let sw = plan.width as f32;
                        let sh = plan.height as f32;
                        let clamp_t = |dx: f32, dy: f32| -> f32 {
                            let tx = if dx > 1e-5 {
                                (sw - cx) / dx
                            } else if dx < -1e-5 {
                                -cx / dx
                            } else {
                                f32::INFINITY
                            };
                            let ty = if dy > 1e-5 {
                                (sh - cy) / dy
                            } else if dy < -1e-5 {
                                -cy / dy
                            } else {
                                f32::INFINITY
                            };
                            tx.min(ty).max(0.0).min(desired)
                        };
                        let t_pos = clamp_t(ux, uy);
                        let t_neg = clamp_t(-ux, -uy);
                        self.active_guides_world.push(GuideLine {
                            from: Vec2::new(cx - ux * t_neg, cy - uy * t_neg),
                            to: Vec2::new(cx + ux * t_pos, cy + uy * t_pos),
                            kind: crate::snap::GuideKind::AngleSnap,
                            label: None,
                        });
                    }
                    let prev = drag
                        .accumulated_deltas
                        .first()
                        .map_or(0.0, |d| d.drotation_deg);
                    let step_rot = snapped - prev;
                    let is_multi = self.selected.len() > 1;
                    let step_rad = step_rot.to_radians();
                    let (sin_s, cos_s) = step_rad.sin_cos();
                    let deltas: Vec<NodeDelta> = self
                        .selected
                        .iter()
                        .map(|&node_id| {
                            let (dx, dy) = if is_multi && step_rot.abs() > 1e-6 {
                                if let Some(it) = find_item(plan, node_id) {
                                    let ix = (it.world_bounds.min_x + it.world_bounds.max_x) * 0.5;
                                    let iy = (it.world_bounds.min_y + it.world_bounds.max_y) * 0.5;
                                    let rx = ix - cx;
                                    let ry = iy - cy;
                                    let nx = rx * cos_s - ry * sin_s;
                                    let ny = rx * sin_s + ry * cos_s;
                                    ((cx + nx) - ix, (cy + ny) - iy)
                                } else {
                                    (0.0, 0.0)
                                }
                            } else {
                                (0.0, 0.0)
                            };
                            NodeDelta {
                                node_id,
                                dx,
                                dy,
                                dw: 0.0,
                                dh: 0.0,
                                drotation_deg: step_rot,
                                danchor_x: 0.0,
                                danchor_y: 0.0,
                                is_corner_resize: false,
            is_group_resize: false,
                            }
                        })
                        .collect();
                    drag.accumulated_deltas = deltas
                        .iter()
                        .map(|d| {
                            let prev_acc = drag
                                .accumulated_deltas
                                .iter()
                                .find(|p| p.node_id == d.node_id);
                            NodeDelta {
                                node_id: d.node_id,
                                dx: prev_acc.map_or(0.0, |p| p.dx) + d.dx,
                                dy: prev_acc.map_or(0.0, |p| p.dy) + d.dy,
                                dw: 0.0,
                                dh: 0.0,
                                drotation_deg: snapped,
                                danchor_x: 0.0,
                                danchor_y: 0.0,
                                is_corner_resize: false,
            is_group_resize: false,
                            }
                        })
                        .collect();
                    return (None, deltas, false);
                }
                DragMode::Pivot => {
                    if self.selected.len() == 1 {
                        if let Some(it) = find_item(plan, self.selected[0]) {
                            let raw_dx = frame_screen_delta.x / camera.zoom.max(1e-4);
                            let raw_dy = frame_screen_delta.y / camera.zoom.max(1e-4);
                            let (sin_r, cos_r) = it.rotation.to_radians().sin_cos();
                            let local_dx = raw_dx * cos_r + raw_dy * sin_r;
                            let local_dy = -raw_dx * sin_r + raw_dy * cos_r;
                            let lw = it.local_bounds.width().max(1.0);
                            let lh = it.local_bounds.height().max(1.0);
                            let d = NodeDelta {
                                node_id: it.node_id,
                                dx: 0.0,
                                dy: 0.0,
                                dw: 0.0,
                                dh: 0.0,
                                drotation_deg: 0.0,
                                danchor_x: local_dx / lw,
                                danchor_y: local_dy / lh,
                                is_corner_resize: false,
            is_group_resize: false,
                            };
                            let next_ax = (it.anchor.x + d.danchor_x).clamp(0.0, 1.0);
                            let next_ay = (it.anchor.y + d.danchor_y).clamp(0.0, 1.0);
                            self.active_hud = Some((format!("Pivot: {next_ax:.2}, {next_ay:.2}"), false));
                            drag.accumulated_deltas.push(d.clone());
                            return (None, vec![d], false);
                        }
                    }
                    return (None, Vec::new(), false);
                }
                DragMode::None => {}
            }
        }

        // Tidak sedang drag → perbarui hover (kosongkan bila read_only / seleksi nonaktif)
        let next_hover = if self.interaction.can_select() {
            plan.hit_test(world_pos.x, world_pos.y)
                .filter(|i| !i.locked && is_spatial_item(i))
                .map(|i| i.node_id)
        } else {
            None
        };
        let changed = next_hover != self.hovered;
        self.hovered = next_hover;
        (None, Vec::new(), changed)
    }

    /// Mengakhiri drag; mengembalikan `(committed_deltas, selection_changed)`.
    pub fn pointer_up(&mut self, plan: &RenderPlan, camera: &Camera2D) -> (Vec<NodeDelta>, bool) {
        self.active_guides_world.clear();
        self.active_hud = None;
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
                .filter(|i| !i.locked && is_spatial_item(i) && rects_intersect(marquee_world, i.world_bounds))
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

        let hover_box = if self.config.show_hover_box && self.interaction.can_select() {
            self.hovered.and_then(|hid| {
                if self.selected.contains(&hid) {
                    return None;
                }
                find_item(plan, hid).map(|it| OverlayBox {
                    node_id: Some(hid),
                    screen_rect: camera.world_rect_to_screen(it.world_bounds),
                    corners: item_screen_corners(it, camera),
                    rotation_deg: it.rotation,
                })
            })
        } else {
            None
        };

        let mut member_boxes = Vec::new();
        if self.config.show_member_boxes && self.interaction.can_select() {
            for &sid in &self.selected {
                if let Some(it) = find_item(plan, sid) {
                    member_boxes.push(OverlayBox {
                        node_id: Some(sid),
                        screen_rect: camera.world_rect_to_screen(it.world_bounds),
                        corners: item_screen_corners(it, camera),
                        rotation_deg: it.rotation,
                    });
                }
            }
        }

        let (selection_box, handles) = if self.interaction.can_select() {
            if let Some((sr, corners, pivot, rot)) = self.selection_geometry(plan, camera) {
                let sbox = if self.config.show_selection_box {
                    Some(OverlayBox {
                        node_id: if self.selected.len() == 1 {
                            Some(self.selected[0])
                        } else {
                            None
                        },
                        screen_rect: sr,
                        corners,
                        rotation_deg: rot,
                    })
                } else {
                    None
                };
                (sbox, self.build_handles_from_corners_ext(corners, pivot, self.show_vertical_edge_handles(plan)))
            } else {
                (None, Vec::new())
            }
        } else {
            (None, Vec::new())
        };

        let guides = if self.config.show_guides {
            self.active_guides_world
                .iter()
                .map(|g| GuideLine {
                    from: camera.world_to_screen(g.from),
                    to: camera.world_to_screen(g.to),
                    kind: g.kind,
                    label: g.label.clone(),
                })
                .collect()
        } else {
            Vec::new()
        };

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

        let hud = if self.config.show_hud {
            self.active_hud.as_ref().zip(selection_box.as_ref()).map(|((text, snapped), sb)| {
            let sr = sb.screen_rect;
            let cx = (sr.min_x + sr.max_x) * 0.5;
            let (anchor, placement) = match self.config.rotate_placement {
                RotatePlacement::Top => (Vec2::new(cx, sr.max_y + 18.0), GizmoHudPlacement::Below),
                RotatePlacement::Bottom => (Vec2::new(cx, sr.min_y - 18.0), GizmoHudPlacement::Above),
            };
            GizmoHud {
                anchor,
                placement,
                text: text.clone(),
                snapped: *snapped,
            }
        })
        } else {
            None
        };

        let mut path_guides = Vec::new();
        if self.config.show_path_guides && self.interaction.can_select() {
            for &sid in &self.selected {
                if let Some(it) = find_item(plan, sid) {
                    if let ResolvedContent::Text(ref doc) = it.content {
                        if let Some(ref tp) = doc.path {
                            if let Some((local_pts, closed, path_sz)) =
                                rona_render::sample_text_path_local_points(&tp.d, tp.flip)
                            {
                                let sx = if path_sz.x > 1e-3 {
                                    it.local_bounds.width() / path_sz.x
                                } else {
                                    1.0
                                };
                                let sy = if path_sz.y > 1e-3 {
                                    it.local_bounds.height() / path_sz.y
                                } else {
                                    1.0
                                };
                                let screen_pts = local_pts
                                    .into_iter()
                                    .map(|pt| {
                                        let lx = it.local_bounds.min_x + pt.x * sx;
                                        let ly = it.local_bounds.min_y + pt.y * sy;
                                        camera.world_to_screen(transform_local_point(
                                            &it.world_matrix,
                                            lx,
                                            ly,
                                        ))
                                    })
                                    .collect();
                                path_guides.push(OverlayPathGuide {
                                    node_id: sid,
                                    points: screen_pts,
                                    closed,
                                });
                            }
                        }
                    }
                }
            }
        }

        let content_bounds = workspace_content_bounds(plan);
        let scrollbars = Some(camera.compute_scrollbars(content_bounds));

        OverlayFrame {
            scene_rect,
            hover_box,
            selection_box,
            member_boxes,
            handles,
            guides,
            path_guides,
            hud,
            marquee_rect,
            scrollbars,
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

fn midpoint(a: Vec2, b: Vec2) -> Vec2 {
    Vec2::new((a.x + b.x) * 0.5, (a.y + b.y) * 0.5)
}

fn rect_corners(r: Rect2D) -> [Vec2; 4] {
    [
        Vec2::new(r.min_x, r.min_y),
        Vec2::new(r.max_x, r.min_y),
        Vec2::new(r.max_x, r.max_y),
        Vec2::new(r.min_x, r.max_y),
    ]
}

fn transform_local_point(m: &[f32; 6], lx: f32, ly: f32) -> Vec2 {
    Vec2::new(m[0] * lx + m[2] * ly + m[4], m[1] * lx + m[3] * ly + m[5])
}

fn item_screen_corners(item: &RenderItem, camera: &Camera2D) -> [Vec2; 4] {
    let b = item.local_bounds;
    let m = &item.world_matrix;
    [
        camera.world_to_screen(transform_local_point(m, b.min_x, b.min_y)),
        camera.world_to_screen(transform_local_point(m, b.max_x, b.min_y)),
        camera.world_to_screen(transform_local_point(m, b.max_x, b.max_y)),
        camera.world_to_screen(transform_local_point(m, b.min_x, b.max_y)),
    ]
}

fn item_screen_pivot(item: &RenderItem, camera: &Camera2D) -> Vec2 {
    let b = item.local_bounds;
    let px = b.min_x + b.width() * item.anchor.x;
    let py = b.min_y + b.height() * item.anchor.y;
    camera.world_to_screen(transform_local_point(&item.world_matrix, px, py))
}

/// Mengembalikan `true` hanya untuk node visual yang memiliki kotak posisi/transformasi di kanvas.
/// Node `Effect`, `Audio`, `Transition`, dan `Empty` tidak menampilkan gizmo maupun target magnet.
pub fn is_spatial_item(item: &RenderItem) -> bool {
    matches!(
        item.content,
        ResolvedContent::Shape(_)
            | ResolvedContent::Text(_)
            | ResolvedContent::Image { .. }
            | ResolvedContent::Video { .. }
    )
}

pub(crate) fn warp_scale_factors(item: &RenderItem) -> (f32, f32) {
    if let Some(ref warp) = item.style.warp {
        if warp.is_valid() {
            let (min_u, min_v, max_u, max_v) = warp.deformed_bounds();
            return ((max_u - min_u).max(0.05), (max_v - min_v).max(0.05));
        }
    }
    (1.0, 1.0)
}

/// Menghitung kotak union antara batas `Scene` (`0..w, 0..h`) dan seluruh objek spasial aktif
/// untuk keperluan kalkulasi scrollbar virtual di `Camera2D`.
pub(crate) fn workspace_content_bounds(plan: &RenderPlan) -> Rect2D {
    let mut b = Rect2D::from_size(plan.width.max(1) as f32, plan.height.max(1) as f32);
    for it in &plan.items {
        if is_spatial_item(it) {
            b.min_x = b.min_x.min(it.world_bounds.min_x);
            b.min_y = b.min_y.min(it.world_bounds.min_y);
            b.max_x = b.max_x.max(it.world_bounds.max_x);
            b.max_y = b.max_y.max(it.world_bounds.max_y);
        }
    }
    b
}
