//! Pengendali gizmo transform, seleksi multi-objek, marquee, dan penghasil `OverlayFrame`
//! dalam koordinat layar (*screen-space*) yang tajam 1px di semua UI host.

use rona_core::{Rect2D, RenderItem, RenderPlan, ResolvedContent, Vec2};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::camera::Camera2D;
use crate::config::{InteractionConfig, TextResizeBehavior};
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
    Crosshair,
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
    /// `true` jika delta berasal dari Scale Tool (`K` ala Figma): menskalakan font, stroke, corner radius, dan shadow secara proporsional.
    #[serde(default)]
    pub is_scale_tool: bool,
    /// Skala absolut terhadap ukuran awal drag (dipakai pada Scale Tool / corner resize Area Type).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_scale: Option<f32>,
    /// `true` jika handle ditarik melewati sisi berlawanan secara horizontal (flip sumbu X ala Figma/Illustrator).
    #[serde(default)]
    pub flip_x: bool,
    /// `true` jika handle ditarik melewati sisi berlawanan secara vertikal (flip sumbu Y ala Figma/Illustrator).
    #[serde(default)]
    pub flip_y: bool,
    /// Target `transform.scale` absolut `(sx, sy)` untuk Point Type (gaya Adobe Illustrator):
    /// mengubah skala langsung (bebas/proporsional/negatif-flip) tanpa reflow/wrapping kotak.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_scale_xy: Option<Vec2>,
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
            is_scale_tool: false,
            target_scale: None,
            flip_x: false,
            flip_y: false,
            target_scale_xy: None,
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
    pub show_hover_outline: bool,
    #[serde(default = "default_true")]
    pub show_member_outlines: bool,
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
            show_hover_outline: true,
            show_member_outlines: true,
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

/// Kontur visual sebuah node di viewport (mengikuti bentuk asli jika shape, atau OBB kotak).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OverlayOutline {
    pub node_id: Uuid,
    /// Kontur vektor asli (Ellipse, Rounded Rect, Polygon/Star, Line, atau Path/Boolean termasuk lubang).
    /// Kosong untuk layer non-shape atau kotak siku tajam (fallback ke `bounds`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub paths: Vec<OverlayPathGuide>,
    /// Fallback OBB kotak di koordinat layar.
    pub bounds: OverlayBox,
}

/// Data overlay siap-gambar dalam koordinat layar logis (px) untuk HTML/egui/Slint/Flutter.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct OverlayFrame {
    /// Batas kertas/layar `Scene` di koordinat layar.
    pub scene_rect: Rect2D,
    /// Kontur node yang sedang di-hover.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hover_outline: Option<OverlayOutline>,
    pub selection_box: Option<OverlayBox>,
    /// Kontur tiap node yang sedang terseleksi (single & multi-select).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub member_outlines: Vec<OverlayOutline>,
    pub handles: Vec<GizmoHandle>,
    pub guides: Vec<GuideLine>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub path_guides: Vec<OverlayPathGuide>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hud: Option<GizmoHud>,
    pub marquee_rect: Option<Rect2D>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub vector_edit: Option<crate::vector_edit::OverlayVectorEdit>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shape_builder: Option<crate::shape_builder::OverlayShapeBuilder>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub crop_edit: Option<crate::crop_edit::OverlayCropEdit>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub pen_drawing_armed: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub direct_selection_armed: bool,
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
struct DragNodeOrigin {
    node_id: Uuid,
    world_matrix: [f32; 6],
    local_bounds: Rect2D,
    world_bounds: Rect2D,
    world_pivot: Vec2,
    anchor: Vec2,
    rotation_deg: f32,
    scale: Vec2,
    warp_factors: (f32, f32),
    is_text: bool,
    /// `true` untuk Point Type (`Auto` width & height tanpa text-on-path): ditransformasi langsung lewat `transform.scale` (gaya Illustrator).
    is_point_text: bool,
}

#[derive(Debug, Clone)]
struct ActiveDrag {
    mode: DragMode,
    move_activated: bool,
    start_screen: Vec2,
    last_screen: Vec2,
    start_world: Vec2,
    start_selection_rect: Rect2D,
    start_pivot_world: Vec2,
    start_rotation_deg: f32,
    last_angle_rad: f32,
    accumulated_raw_deg: f32,
    node_origins: Vec<DragNodeOrigin>,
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
    last_modifiers: Modifiers,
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
            last_modifiers: Modifiers::default(),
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

    /// Mengembalikan delta kumulatif absolut sejak `PointerDown` untuk diterapkan dari snapshot asal.
    pub fn active_total_deltas(&self) -> &[NodeDelta] {
        self.active_drag.as_ref().map_or(&[], |d| d.accumulated_deltas.as_slice())
    }

    /// Membatalkan drag aktif tanpa commit, membersihkan garis magnet & HUD.
    pub fn is_panning(&self) -> bool {
        self.active_drag
            .as_ref()
            .is_some_and(|d| d.mode == DragMode::Pan)
    }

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

    fn show_vertical_edge_handles(&self, _plan: &RenderPlan) -> bool {
        // Semua objek spasial termasuk Point Type menampilkan 8 handle penuh (gaya Adobe Illustrator / Figma).
        true
    }

    /// Membangun daftar 10 handle gizmo yang mengikuti 4 sudut terotasi (OBB) dan titik `pivot_screen`.
    pub fn build_handles_from_corners(&self, corners: [Vec2; 4], pivot_screen: Vec2) -> Vec<GizmoHandle> {
        self.build_handles_from_corners_ext(corners, pivot_screen, true, 0.0)
    }

    fn build_handles_from_corners_ext(
        &self,
        corners: [Vec2; 4],
        pivot_screen: Vec2,
        include_vertical_edges: bool,
        rotation_deg: f32,
    ) -> Vec<GizmoHandle> {
        let [tl, tr, br, bl] = corners;
        let north = midpoint(tl, tr);
        let east = midpoint(tr, br);
        let south = midpoint(br, bl);
        let west = midpoint(bl, tl);

        let w_px = (tr.x - tl.x).hypot(tr.y - tl.y);
        let h_px = (bl.x - tl.x).hypot(bl.y - tl.y);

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
                out.push(GizmoHandle {
                    kind,
                    screen_pos: pos,
                    cursor: rotated_resize_cursor(kind, rotation_deg),
                });
            }
        }
        // Sembunyikan edge handle saat sisi kotak di layar terlalu sempit (< 40px) agar tidak menumpuk di atas body
        if self.interaction.can_resize() && self.config.show_edge_handles {
            if include_vertical_edges && w_px >= 40.0 {
                out.push(GizmoHandle {
                    kind: GizmoHandleKind::North,
                    screen_pos: north,
                    cursor: rotated_resize_cursor(GizmoHandleKind::North, rotation_deg),
                });
            }
            if h_px >= 40.0 {
                out.push(GizmoHandle {
                    kind: GizmoHandleKind::East,
                    screen_pos: east,
                    cursor: rotated_resize_cursor(GizmoHandleKind::East, rotation_deg),
                });
            }
            if include_vertical_edges && w_px >= 40.0 {
                out.push(GizmoHandle {
                    kind: GizmoHandleKind::South,
                    screen_pos: south,
                    cursor: rotated_resize_cursor(GizmoHandleKind::South, rotation_deg),
                });
            }
            if h_px >= 40.0 {
                out.push(GizmoHandle {
                    kind: GizmoHandleKind::West,
                    screen_pos: west,
                    cursor: rotated_resize_cursor(GizmoHandleKind::West, rotation_deg),
                });
            }
        }
        if self.interaction.can_rotate() && self.config.show_rotate_handle {
            out.push(GizmoHandle {
                kind: GizmoHandleKind::Rotate,
                screen_pos: rotate_pos,
                cursor: GizmoHandleKind::Rotate.cursor_hint(),
            });
        }
        if self.interaction.can_pivot()
            && self.config.show_pivot_handle
            && ((w_px >= 24.0 && h_px >= 24.0) || self.last_modifiers.edit_pivot)
        {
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
                let eff_wb = item_effective_world_bounds(it, camera);
                let sr = camera.world_rect_to_screen(eff_wb);
                let corners = item_effective_screen_corners(it, camera);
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

    /// Menguji apakah titik layar mengenai salah satu handle gizmo aktif (mempertimbangkan modifier aktif).
    pub fn hit_test_handle(&self, screen_pos: Vec2, plan: &RenderPlan, camera: &Camera2D) -> Option<GizmoHandleKind> {
        self.hit_test_handle_with_modifiers(screen_pos, self.last_modifiers, plan, camera)
    }

    pub fn hit_test_handle_with_modifiers(
        &self,
        screen_pos: Vec2,
        modifiers: Modifiers,
        plan: &RenderPlan,
        camera: &Camera2D,
    ) -> Option<GizmoHandleKind> {
        let (_, corners, pivot, rot) = self.selection_geometry(plan, camera)?;
        let hit_r = self.config.handle_hit_radius_px.clamp(4.0, 48.0);
        let r2 = hit_r * hit_r;
        let mut best: Option<(f32, GizmoHandleKind)> = None;
        for h in self.build_handles_from_corners_ext(corners, pivot, self.show_vertical_edge_handles(plan), rot) {
            // Pivot hanya dapat digeser saat 1 objek terpilih & tombol modifier `edit_pivot` ditahan (jika diwajibkan).
            if h.kind == GizmoHandleKind::Pivot {
                if self.selected.len() != 1 {
                    continue;
                }
                if self.interaction.require_modifier_for_pivot && !modifiers.edit_pivot {
                    continue;
                }
            }
            let dx = screen_pos.x - h.screen_pos.x;
            let dy = screen_pos.y - h.screen_pos.y;
            let d2 = dx * dx + dy * dy;
            if d2 <= r2 && best.is_none_or(|(bd2, _)| d2 < bd2) {
                best = Some((d2, h.kind));
            }
        }
        best.map(|(_, k)| k)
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
        self.last_modifiers = modifiers;
        self.active_guides_world.clear();
        self.active_hud = None;
        let world_pos = camera.screen_to_world(screen_pos);

        if is_pan_button {
            if !self.interaction.allow_pan {
                return false;
            }
            self.active_drag = Some(ActiveDrag {
                mode: DragMode::Pan,
                move_activated: true,
                start_screen: screen_pos,
                last_screen: screen_pos,
                start_world: world_pos,
                start_selection_rect: Rect2D::new(0.0, 0.0, 0.0, 0.0),
                start_pivot_world: Vec2::ZERO,
                start_rotation_deg: 0.0,
                last_angle_rad: 0.0,
                accumulated_raw_deg: 0.0,
                node_origins: Vec::new(),
                accumulated_deltas: Vec::new(),
            });
            return false;
        }

        if !self.interaction.can_select() {
            return false;
        }

        // 1. Prioritas tertinggi: handle gizmo seleksi aktif
        if let Some(handle) = self.hit_test_handle_with_modifiers(screen_pos, modifiers, plan, camera) {
            let allowed = match handle {
                GizmoHandleKind::Rotate => self.interaction.can_rotate(),
                GizmoHandleKind::Pivot => {
                    self.interaction.can_pivot()
                        && (!self.interaction.require_modifier_for_pivot || modifiers.edit_pivot)
                }
                _ => self.interaction.can_resize(),
            };
            if allowed {
                if let Some(sel_rect) = plan.selection_bounds(&self.selected) {
                    let node_origins = capture_node_origins(&self.selected, plan);
                    let fallback_center = Vec2::new(
                        (sel_rect.min_x + sel_rect.max_x) * 0.5,
                        (sel_rect.min_y + sel_rect.max_y) * 0.5,
                    );
                    let (pivot_world, start_rot_deg) = if node_origins.len() == 1 {
                        (node_origins[0].world_pivot, node_origins[0].rotation_deg)
                    } else {
                        (fallback_center, 0.0)
                    };
                    let init_angle = (world_pos.y - pivot_world.y).atan2(world_pos.x - pivot_world.x);
                    let mode = match handle {
                        GizmoHandleKind::Rotate => DragMode::Rotate,
                        GizmoHandleKind::Pivot => DragMode::Pivot,
                        other => DragMode::Resize(other),
                    };
                    self.active_drag = Some(ActiveDrag {
                        mode,
                        move_activated: true,
                        start_screen: screen_pos,
                        last_screen: screen_pos,
                        start_world: world_pos,
                        start_selection_rect: sel_rect,
                        start_pivot_world: pivot_world,
                        start_rotation_deg: start_rot_deg,
                        last_angle_rad: init_angle,
                        accumulated_raw_deg: 0.0,
                        node_origins,
                        accumulated_deltas: Vec::new(),
                    });
                    return false;
                }
            }
        }

        // 2. Hit-test body node (abaikan node locked)
        let mut selection_changed = false;
        let additive = modifiers.additive_select && self.interaction.can_multiselect();
        if let Some(hit) = hit_test_spatial(plan, world_pos.x, world_pos.y) {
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
                    let node_origins = capture_node_origins(&self.selected, plan);
                    self.active_drag = Some(ActiveDrag {
                        mode: DragMode::Move,
                        move_activated: false,
                        start_screen: screen_pos,
                        last_screen: screen_pos,
                        start_world: world_pos,
                        start_selection_rect: sel_rect,
                        start_pivot_world: Vec2::ZERO,
                        start_rotation_deg: 0.0,
                        last_angle_rad: 0.0,
                        accumulated_raw_deg: 0.0,
                        node_origins,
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
                move_activated: true,
                start_screen: screen_pos,
                last_screen: screen_pos,
                start_world: world_pos,
                start_selection_rect: Rect2D::new(0.0, 0.0, 0.0, 0.0),
                start_pivot_world: Vec2::ZERO,
                start_rotation_deg: 0.0,
                last_angle_rad: 0.0,
                accumulated_raw_deg: 0.0,
                node_origins: Vec::new(),
                accumulated_deltas: Vec::new(),
            });
        }
        selection_changed
    }

    /// Memproses pergerakan pointer (100% berbasis snapshot awal `drag.node_origins`, nol feedback-loop).
    /// Mengembalikan `(pan_delta, step_node_deltas, hover_changed)`.
    pub fn pointer_move(
        &mut self,
        screen_pos: Vec2,
        modifiers: Modifiers,
        plan: &RenderPlan,
        camera: &Camera2D,
        snap: &SnapEngine,
    ) -> (Option<Vec2>, Vec<NodeDelta>, bool) {
        self.last_modifiers = modifiers;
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
                    if !drag.move_activated {
                        let dist_px = (screen_pos.x - drag.start_screen.x)
                            .hypot(screen_pos.y - drag.start_screen.y);
                        if dist_px < 3.0 {
                            return (None, Vec::new(), false);
                        }
                        drag.move_activated = true;
                    }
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
                    let others = visible_snap_others(plan, &self.selected, camera);
                    let snap_res = snap.snap_move(
                        candidate,
                        (plan.width, plan.height),
                        &others,
                        camera.zoom,
                        modifiers.bypass_snap,
                    );
                    self.active_guides_world = snap_res.guides;
                    let snapped_move = !self.active_guides_world.is_empty();
                    let target_dx = raw_dx + snap_res.adjustment.x;
                    let target_dy = raw_dy + snap_res.adjustment.y;
                    let cur_x = (drag.start_selection_rect.min_x + target_dx).round() as i32;
                    let cur_y = (drag.start_selection_rect.min_y + target_dy).round() as i32;
                    self.active_hud = Some((format!("X: {cur_x}  Y: {cur_y}"), snapped_move));

                    let total_deltas: Vec<NodeDelta> = self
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
                            is_scale_tool: false,
                            target_scale: None,
                            flip_x: false,
                            flip_y: false,
                            target_scale_xy: None,
                        })
                        .collect();
                    drag.accumulated_deltas = total_deltas.clone();
                    return (None, total_deltas, false);
                }
                DragMode::Resize(handle) => {
                    let scale_tool = modifiers.scale_mode;
                    let is_corner = matches!(
                        handle,
                        GizmoHandleKind::NorthWest
                            | GizmoHandleKind::NorthEast
                            | GizmoHandleKind::SouthEast
                            | GizmoHandleKind::SouthWest
                    );
                    let is_single = drag.node_origins.len() == 1;
                    let is_point_text = is_single && drag.node_origins[0].is_point_text;
                    // Area Type (Fixed Box) tetap menskalakan font pada corner drag dalam mode Hybrid,
                    // sedangkan Point Type (gaya Illustrator) bebas stretch pada semua 8 handle dan proporsional dengan Shift.
                    let is_area_text_hybrid_corner = is_corner
                        && is_single
                        && !is_point_text
                        && self.interaction.text_resize_behavior == TextResizeBehavior::Hybrid
                        && drag.node_origins[0].is_text;
                    let keep_aspect = scale_tool
                        || is_area_text_hybrid_corner
                        || (self.config.lock_aspect_ratio ^ modifiers.constrain);

                    let total_world_dx = world_pos.x - drag.start_world.x;
                    let total_world_dy = world_pos.y - drag.start_world.y;
                    let mut snapped_resize = false;

                    let (total_deltas, display_w, display_h, is_flipped) = if is_single {
                        let orig = &drag.node_origins[0];
                        let (du, dv) = orig.warp_factors;
                        let sw0 = orig.local_bounds.width().max(1.0);
                        let sh0 = orig.local_bounds.height().max(1.0);
                        let aspect = sw0 / sh0;

                        // Proyeksikan delta pointer dunia ke ruang lokal awal node (menangani rotasi & scale +/- sekaligus).
                        let (loc_dx, loc_dy) = inv_linear_transform(
                            &orig.world_matrix,
                            total_world_dx,
                            total_world_dy,
                        );
                        let (mut tdw, mut tdh) = match handle {
                            GizmoHandleKind::East => (loc_dx, 0.0),
                            GizmoHandleKind::West => (-loc_dx, 0.0),
                            GizmoHandleKind::South => (0.0, loc_dy),
                            GizmoHandleKind::North => (0.0, -loc_dy),
                            GizmoHandleKind::SouthEast => (loc_dx, loc_dy),
                            GizmoHandleKind::NorthWest => (-loc_dx, -loc_dy),
                            GizmoHandleKind::NorthEast => (loc_dx, -loc_dy),
                            GizmoHandleKind::SouthWest => (-loc_dx, loc_dy),
                            _ => (0.0, 0.0),
                        };

                        if modifiers.from_center {
                            tdw *= 2.0;
                            tdh *= 2.0;
                        }

                        // Pure Pointer-Locked Bounding Box Controller (Figma / Illustrator):
                        // Handle selalu menempel 1:1 ke pointer dan ter-flip bersih saat melewati sisi berlawanan.
                        let mut pbox = compute_pointer_locked_box(
                            sw0,
                            sh0,
                            tdw,
                            tdh,
                            handle,
                            is_corner,
                            keep_aspect,
                            scale_tool,
                            modifiers.from_center,
                        );

                        // Magnet resize untuk objek sejajar sumbu (0°, 90°, 180°, 270°, |scale| == 1, belum ter-flip)
                        let rot_mod90 = orig.rotation_deg.rem_euclid(90.0);
                        let is_right_angle = rot_mod90 < 1e-3 || (90.0 - rot_mod90) < 1e-3;
                        let can_axis_snap = is_right_angle
                            && !pbox.flip_x
                            && !pbox.flip_y
                            && (orig.scale.x - 1.0).abs() < 1e-3
                            && (orig.scale.y - 1.0).abs() < 1e-3;
                        if can_axis_snap {
                            let quarter_turns = (orig.rotation_deg.rem_euclid(360.0) / 90.0).round() as i32 & 3;
                            let screen_handle = rotate_handle_quarter_turns(handle, quarter_turns);
                            let swap_axes = quarter_turns % 2 == 1;
                            let (world_w, world_h) = if swap_axes {
                                (pbox.new_h, pbox.new_w)
                            } else {
                                (pbox.new_w, pbox.new_h)
                            };
                            let (cand_rect, axes) = build_resize_snap_request(
                                drag.start_selection_rect,
                                world_w,
                                world_h,
                                screen_handle,
                                modifiers.from_center,
                                scale_tool,
                            );
                            let others = visible_snap_others(plan, &self.selected, camera);
                            let snap_res = snap.snap_resize(
                                cand_rect,
                                axes,
                                (plan.width, plan.height),
                                &others,
                                camera.zoom,
                                modifiers.bypass_snap,
                            );
                            let mut final_rect = snap_res.rect;
                            let world_aspect = if swap_axes { 1.0 / aspect } else { aspect };
                            if keep_aspect && is_corner && (snap_res.snapped_x ^ snap_res.snapped_y) {
                                if snap_res.snapped_x {
                                    let target_h = (final_rect.width() / world_aspect).max(1.0);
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
                                    let target_w = (final_rect.height() * world_aspect).max(1.0);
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
                            if snapped_resize {
                                let fw = final_rect.width().max(1.0);
                                let fh = final_rect.height().max(1.0);
                                let (snapped_w, snapped_h) = if swap_axes { (fh, fw) } else { (fw, fh) };
                                pbox = rebuild_box_interval(
                                    sw0,
                                    sh0,
                                    snapped_w,
                                    snapped_h,
                                    false,
                                    false,
                                    handle,
                                    modifiers.from_center,
                                );
                            }
                        } else {
                            self.active_guides_world.clear();
                        }

                        let d_center_local = Vec2::new(
                            (pbox.x_min + pbox.x_max) * 0.5 - sw0 * 0.5,
                            (pbox.y_min + pbox.y_max) * 0.5 - sh0 * 0.5,
                        );
                        let frame_w0 = sw0 / du;
                        let frame_h0 = sh0 / dv;

                        if is_point_text {
                            // Illustrator Point Type: ubah `transform.scale` langsung, frame tetap Auto,
                            // 0 reflow, 0 wrapping, 100% menempel pointer termasuk saat stretch atau flip!
                            let signed_sx = (if pbox.flip_x { -pbox.new_w } else { pbox.new_w }) / sw0;
                            let signed_sy = (if pbox.flip_y { -pbox.new_h } else { pbox.new_h }) / sh0;
                            let scale_new = Vec2::new(orig.scale.x * signed_sx, orig.scale.y * signed_sy);
                            let (dx_frame, dy_frame) = box_interval_frame_delta(
                                orig.rotation_deg,
                                orig.scale,
                                scale_new,
                                orig.anchor,
                                frame_w0,
                                frame_h0,
                                frame_w0,
                                frame_h0,
                                d_center_local,
                            );
                            let d = NodeDelta {
                                node_id: orig.node_id,
                                dx: dx_frame,
                                dy: dy_frame,
                                dw: 0.0,
                                dh: 0.0,
                                drotation_deg: 0.0,
                                danchor_x: 0.0,
                                danchor_y: 0.0,
                                is_corner_resize: is_corner,
                                is_group_resize: false,
                                is_scale_tool: scale_tool,
                                target_scale: if scale_tool {
                                    Some((pbox.new_w / sw0).clamp(0.01, 50.0))
                                } else {
                                    None
                                },
                                flip_x: pbox.flip_x,
                                flip_y: pbox.flip_y,
                                target_scale_xy: Some(scale_new),
                            };
                            (
                                vec![d],
                                pbox.new_w * orig.scale.x.abs(),
                                pbox.new_h * orig.scale.y.abs(),
                                pbox.flip_x || pbox.flip_y,
                            )
                        } else {
                            // Shape / Image / Video / Area Type: resize `frame.width`/`frame.height` + flip bersih.
                            // Area Type tetap menjaga teks tegak (box yang ter-flip posisinya, bukan mirror glyph).
                            let mirror_scale = !orig.is_text;
                            let scale_new = Vec2::new(
                                if mirror_scale && pbox.flip_x { -orig.scale.x } else { orig.scale.x },
                                if mirror_scale && pbox.flip_y { -orig.scale.y } else { orig.scale.y },
                            );
                            let frame_w_new = pbox.new_w / du;
                            let frame_h_new = pbox.new_h / dv;
                            let dw_base = frame_w_new - frame_w0;
                            let dh_base = frame_h_new - frame_h0;
                            let (dx_frame, dy_frame) = box_interval_frame_delta(
                                orig.rotation_deg,
                                orig.scale,
                                scale_new,
                                orig.anchor,
                                frame_w0,
                                frame_h0,
                                frame_w_new,
                                frame_h_new,
                                d_center_local,
                            );
                            let computed_target_scale = if is_area_text_hybrid_corner || scale_tool {
                                Some((pbox.new_w / sw0).clamp(0.01, 50.0))
                            } else {
                                None
                            };
                            let d = NodeDelta {
                                node_id: orig.node_id,
                                dx: dx_frame,
                                dy: dy_frame,
                                dw: dw_base,
                                dh: dh_base,
                                drotation_deg: 0.0,
                                danchor_x: 0.0,
                                danchor_y: 0.0,
                                is_corner_resize: is_corner,
                                is_group_resize: false,
                                is_scale_tool: scale_tool,
                                target_scale: computed_target_scale,
                                flip_x: mirror_scale && pbox.flip_x,
                                flip_y: mirror_scale && pbox.flip_y,
                                target_scale_xy: None,
                            };
                            (
                                vec![d],
                                pbox.new_w * orig.scale.x.abs(),
                                pbox.new_h * orig.scale.y.abs(),
                                pbox.flip_x || pbox.flip_y,
                            )
                        }
                    } else {
                        // Multi-select pointer-locked resize + flip across opposite edge
                        let sr0 = drag.start_selection_rect;
                        let sw0 = sr0.width().max(1.0);
                        let sh0 = sr0.height().max(1.0);

                        let (mut tdw, mut tdh) = match handle {
                            GizmoHandleKind::East => (total_world_dx, 0.0),
                            GizmoHandleKind::West => (-total_world_dx, 0.0),
                            GizmoHandleKind::South => (0.0, total_world_dy),
                            GizmoHandleKind::North => (0.0, -total_world_dy),
                            GizmoHandleKind::SouthEast => (total_world_dx, total_world_dy),
                            GizmoHandleKind::NorthWest => (-total_world_dx, -total_world_dy),
                            GizmoHandleKind::NorthEast => (total_world_dx, -total_world_dy),
                            GizmoHandleKind::SouthWest => (-total_world_dx, total_world_dy),
                            _ => (0.0, 0.0),
                        };
                        if modifiers.from_center {
                            tdw *= 2.0;
                            tdh *= 2.0;
                        }
                        let pbox = compute_pointer_locked_box(
                            sw0,
                            sh0,
                            tdw,
                            tdh,
                            handle,
                            is_corner,
                            keep_aspect,
                            scale_tool,
                            modifiers.from_center,
                        );
                        let raw_rect = Rect2D::new(
                            sr0.min_x + pbox.x_min,
                            sr0.min_y + pbox.y_min,
                            sr0.min_x + pbox.x_max,
                            sr0.min_y + pbox.y_max,
                        );
                        let final_rect = if !pbox.flip_x && !pbox.flip_y {
                            let (cand_rect, axes) = build_resize_snap_request(
                                sr0,
                                pbox.new_w,
                                pbox.new_h,
                                handle,
                                modifiers.from_center,
                                scale_tool,
                            );
                            let others = visible_snap_others(plan, &self.selected, camera);
                            let snap_res = snap.snap_resize(
                                cand_rect,
                                axes,
                                (plan.width, plan.height),
                                &others,
                                camera.zoom,
                                modifiers.bypass_snap,
                            );
                            self.active_guides_world = snap_res.guides;
                            snapped_resize = !self.active_guides_world.is_empty();
                            snap_res.rect
                        } else {
                            self.active_guides_world.clear();
                            raw_rect
                        };
                        let new_w = final_rect.width().max(1.0);
                        let new_h = final_rect.height().max(1.0);
                        let sx = new_w / sw0;
                        let sy = new_h / sh0;
                        let dominant_scale = if (sx - 1.0).abs() >= (sy - 1.0).abs() { sx } else { sy };

                        let deltas: Vec<NodeDelta> = drag
                            .node_origins
                            .iter()
                            .map(|orig| {
                                let ib = orig.world_bounds;
                                let iw = orig.local_bounds.width().max(1.0);
                                let ih = orig.local_bounds.height().max(1.0);
                                let (du, dv) = orig.warp_factors;
                                let cx = (ib.min_x + ib.max_x) * 0.5;
                                let cy = (ib.min_y + ib.max_y) * 0.5;
                                let rel_x = (cx - sr0.min_x) / sw0;
                                let rel_y = (cy - sr0.min_y) / sh0;
                                let target_cx = if pbox.flip_x {
                                    final_rect.max_x - rel_x * new_w
                                } else {
                                    final_rect.min_x + rel_x * new_w
                                };
                                let target_cy = if pbox.flip_y {
                                    final_rect.max_y - rel_y * new_h
                                } else {
                                    final_rect.min_y + rel_y * new_h
                                };
                                let frame_w0 = iw / du;
                                let frame_h0 = ih / dv;

                                if orig.is_point_text {
                                    let scale_new = Vec2::new(
                                        orig.scale.x * if pbox.flip_x { -sx } else { sx },
                                        orig.scale.y * if pbox.flip_y { -sy } else { sy },
                                    );
                                    let (comp_x, comp_y) = box_interval_frame_delta(
                                        orig.rotation_deg,
                                        orig.scale,
                                        scale_new,
                                        orig.anchor,
                                        frame_w0,
                                        frame_h0,
                                        frame_w0,
                                        frame_h0,
                                        Vec2::ZERO,
                                    );
                                    NodeDelta {
                                        node_id: orig.node_id,
                                        dx: (target_cx - cx) + comp_x,
                                        dy: (target_cy - cy) + comp_y,
                                        dw: 0.0,
                                        dh: 0.0,
                                        drotation_deg: 0.0,
                                        danchor_x: 0.0,
                                        danchor_y: 0.0,
                                        is_corner_resize: is_corner,
                                        is_group_resize: true,
                                        is_scale_tool: scale_tool,
                                        target_scale: Some(dominant_scale.clamp(0.01, 50.0)),
                                        flip_x: pbox.flip_x,
                                        flip_y: pbox.flip_y,
                                        target_scale_xy: Some(scale_new),
                                    }
                                } else {
                                    let mirror_scale = !orig.is_text;
                                    let scale_new = Vec2::new(
                                        if mirror_scale && pbox.flip_x { -orig.scale.x } else { orig.scale.x },
                                        if mirror_scale && pbox.flip_y { -orig.scale.y } else { orig.scale.y },
                                    );
                                    let frame_w_new = (iw * sx) / du;
                                    let frame_h_new = (ih * sy) / dv;
                                    let dw_base = frame_w_new - frame_w0;
                                    let dh_base = frame_h_new - frame_h0;
                                    let (comp_x, comp_y) = box_interval_frame_delta(
                                        orig.rotation_deg,
                                        orig.scale,
                                        scale_new,
                                        orig.anchor,
                                        frame_w0,
                                        frame_h0,
                                        frame_w_new,
                                        frame_h_new,
                                        Vec2::ZERO,
                                    );
                                    NodeDelta {
                                        node_id: orig.node_id,
                                        dx: (target_cx - cx) + comp_x,
                                        dy: (target_cy - cy) + comp_y,
                                        dw: dw_base,
                                        dh: dh_base,
                                        drotation_deg: 0.0,
                                        danchor_x: 0.0,
                                        danchor_y: 0.0,
                                        is_corner_resize: is_corner,
                                        is_group_resize: true,
                                        is_scale_tool: scale_tool,
                                        target_scale: Some(dominant_scale.clamp(0.01, 50.0)),
                                        flip_x: mirror_scale && pbox.flip_x,
                                        flip_y: mirror_scale && pbox.flip_y,
                                        target_scale_xy: None,
                                    }
                                }
                            })
                            .collect();
                        (deltas, new_w, new_h, pbox.flip_x || pbox.flip_y)
                    };

                    let cur_w = display_w.round() as i32;
                    let cur_h = display_h.round() as i32;
                    let label = if is_flipped {
                        format!("W: {cur_w} × H: {cur_h}  [Flip]")
                    } else if keep_aspect && is_corner {
                        format!("W: {cur_w} × H: {cur_h}  [Lock]")
                    } else {
                        format!("W: {cur_w} × H: {cur_h}")
                    };
                    self.active_hud = Some((label, snapped_resize || (keep_aspect && is_corner) || is_flipped));
                    drag.accumulated_deltas = total_deltas.clone();
                    return (None, total_deltas, false);
                }
                DragMode::Rotate => {
                    let cx = drag.start_pivot_world.x;
                    let cy = drag.start_pivot_world.y;
                    let cur_angle = (world_pos.y - cy).atan2(world_pos.x - cx);
                    let mut d_rad = cur_angle - drag.last_angle_rad;
                    while d_rad > std::f32::consts::PI {
                        d_rad -= std::f32::consts::TAU;
                    }
                    while d_rad < -std::f32::consts::PI {
                        d_rad += std::f32::consts::TAU;
                    }
                    drag.last_angle_rad = cur_angle;
                    drag.accumulated_raw_deg += d_rad.to_degrees();

                    // Magnet sudut mengacu pada sudut absolut objek (0°, 45°, 90°, ..., 315° atau kelipatan 15°)
                    let raw_total_deg = drag.start_rotation_deg + drag.accumulated_raw_deg;
                    let (total_deg, is_snapped) = snap.snap_angle_deg_with_flag(
                        raw_total_deg,
                        modifiers.constrain,
                        modifiers.bypass_snap,
                    );
                    let snapped = total_deg - drag.start_rotation_deg;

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
                        let rad = total_deg.to_radians();
                        let ux = rad.cos();
                        let uy = rad.sin();
                        let sr = drag.start_selection_rect;
                        let max_corner_dist = [
                            Vec2::new(sr.min_x, sr.min_y),
                            Vec2::new(sr.max_x, sr.min_y),
                            Vec2::new(sr.max_x, sr.max_y),
                            Vec2::new(sr.min_x, sr.max_y),
                        ]
                        .iter()
                        .map(|p| ((p.x - cx).powi(2) + (p.y - cy).powi(2)).sqrt())
                        .fold(40.0_f32, f32::max);
                        let desired = max_corner_dist + 24.0;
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

                    let is_multi = drag.node_origins.len() > 1;
                    let total_rad = snapped.to_radians();
                    let (sin_t, cos_t) = total_rad.sin_cos();
                    let total_deltas: Vec<NodeDelta> = drag
                        .node_origins
                        .iter()
                        .map(|orig| {
                            let (dx, dy) = if is_multi && snapped.abs() > 1e-6 {
                                let ix = (orig.world_bounds.min_x + orig.world_bounds.max_x) * 0.5;
                                let iy = (orig.world_bounds.min_y + orig.world_bounds.max_y) * 0.5;
                                let rx = ix - cx;
                                let ry = iy - cy;
                                let nx = rx * cos_t - ry * sin_t;
                                let ny = rx * sin_t + ry * cos_t;
                                ((cx + nx) - ix, (cy + ny) - iy)
                            } else {
                                (0.0, 0.0)
                            };
                            NodeDelta {
                                node_id: orig.node_id,
                                dx,
                                dy,
                                dw: 0.0,
                                dh: 0.0,
                                drotation_deg: snapped,
                                danchor_x: 0.0,
                                danchor_y: 0.0,
                                is_corner_resize: false,
                                is_group_resize: false,
                                is_scale_tool: false,
                                target_scale: None,
                                flip_x: false,
                                flip_y: false,
                                target_scale_xy: None,
                            }
                        })
                        .collect();
                    drag.accumulated_deltas = total_deltas.clone();
                    return (None, total_deltas, false);
                }
                DragMode::Pivot => {
                    if drag.node_origins.len() == 1 {
                        let orig = &drag.node_origins[0];
                        let total_world_dx = world_pos.x - drag.start_world.x;
                        let total_world_dy = world_pos.y - drag.start_world.y;
                        let (loc_dx, loc_dy) = inv_linear_transform(
                            &orig.world_matrix,
                            total_world_dx,
                            total_world_dy,
                        );
                        let (du, dv) = orig.warp_factors;
                        let lw = (orig.local_bounds.width() / du).max(1.0);
                        let lh = (orig.local_bounds.height() / dv).max(1.0);
                        let next_ax = (orig.anchor.x + loc_dx / lw).clamp(0.0, 1.0);
                        let next_ay = (orig.anchor.y + loc_dy / lh).clamp(0.0, 1.0);
                        let actual_dax = next_ax - orig.anchor.x;
                        let actual_day = next_ay - orig.anchor.y;

                        // Kompensasi frame.x/y agar posisi visual node terotasi tetap diam saat anchor digeser
                        let (comp_dx, comp_dy) = pivot_shift_frame_compensation(
                            orig.rotation_deg,
                            orig.scale,
                            actual_dax * lw,
                            actual_day * lh,
                        );
                        let total_d = NodeDelta {
                            node_id: orig.node_id,
                            dx: comp_dx,
                            dy: comp_dy,
                            dw: 0.0,
                            dh: 0.0,
                            drotation_deg: 0.0,
                            danchor_x: actual_dax,
                            danchor_y: actual_day,
                            is_corner_resize: false,
                            is_group_resize: false,
                            is_scale_tool: false,
                            target_scale: None,
                            flip_x: false,
                            flip_y: false,
                            target_scale_xy: None,
                        };
                        self.active_hud = Some((format!("Pivot: {next_ax:.2}, {next_ay:.2}"), false));
                        let total_deltas = vec![total_d];
                        drag.accumulated_deltas = total_deltas.clone();
                        return (None, total_deltas, false);
                    }
                    return (None, Vec::new(), false);
                }
                DragMode::None => {}
            }
        }

        // Tidak sedang drag → perbarui hover (kosongkan bila read_only / seleksi nonaktif)
        let next_hover = if self.interaction.can_select() {
            hit_test_spatial(plan, world_pos.x, world_pos.y).map(|i| i.node_id)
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

        let hover_outline = if self.config.show_hover_outline && self.interaction.can_select() {
            self.hovered.and_then(|hid| {
                let it = find_item(plan, hid)?;
                let is_selected = self.selected.contains(&hid);
                let (screen_rect, corners, paths) = item_effective_overlay_geometry(it, camera);
                if !is_selected || !paths.is_empty() {
                    Some(OverlayOutline {
                        node_id: hid,
                        paths,
                        bounds: OverlayBox {
                            node_id: Some(hid),
                            screen_rect,
                            corners,
                            rotation_deg: it.rotation,
                        },
                    })
                } else {
                    None
                }
            })
        } else {
            None
        };

        let mut member_outlines = Vec::new();
        if self.config.show_member_outlines && self.interaction.can_select() {
            for &sid in &self.selected {
                if let Some(it) = find_item(plan, sid) {
                    let (screen_rect, corners, paths) = item_effective_overlay_geometry(it, camera);
                    member_outlines.push(OverlayOutline {
                        node_id: sid,
                        paths,
                        bounds: OverlayBox {
                            node_id: Some(sid),
                            screen_rect,
                            corners,
                            rotation_deg: it.rotation,
                        },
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
                (sbox, self.build_handles_from_corners_ext(corners, pivot, self.show_vertical_edge_handles(plan), rot))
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

        let sel_rot = selection_box.as_ref().map_or(0.0, |sb| sb.rotation_deg);
        let cursor = match self.drag_mode() {
            DragMode::Pan => CursorHint::Grabbing,
            DragMode::Move => CursorHint::Move,
            DragMode::Rotate => CursorHint::Rotate,
            DragMode::Resize(h) => rotated_resize_cursor(h, sel_rot),
            _ => pointer_screen
                .and_then(|p| self.hit_test_handle(p, plan, camera))
                .map(|h| rotated_resize_cursor(h, sel_rot))
                .unwrap_or_else(|| {
                    if self.hovered.is_some() {
                        CursorHint::Move
                    } else {
                        CursorHint::Default
                    }
                }),
        };

        let hud = if self.config.show_hud {
            let (vw, vh) = (camera.viewport_size.0 as f32, camera.viewport_size.1 as f32);
            self.active_hud.as_ref().zip(selection_box.as_ref()).map(|((text, snapped), sb)| {
                let sr = sb.screen_rect;
                let cx = (sr.min_x + sr.max_x) * 0.5;
                let (raw_anchor, placement) = match self.config.rotate_placement {
                    RotatePlacement::Top => (Vec2::new(cx, sr.max_y + 18.0), GizmoHudPlacement::Below),
                    RotatePlacement::Bottom => (Vec2::new(cx, sr.min_y - 18.0), GizmoHudPlacement::Above),
                };
                // Clamp HUD ke dalam area viewport agar tidak pernah terpotong toolbar atas/tepi layar
                let anchor = Vec2::new(
                    raw_anchor.x.clamp(48.0, (vw - 48.0).max(48.0)),
                    raw_anchor.y.clamp(22.0, (vh - 22.0).max(22.0)),
                );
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


        OverlayFrame {
            scene_rect,
            hover_outline,
            selection_box,
            member_outlines,
            handles,
            guides,
            path_guides,
            hud,
            marquee_rect,
            vector_edit: None,
            shape_builder: None,
            crop_edit: None,
            pen_drawing_armed: false,
            direct_selection_armed: false,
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

pub(crate) fn transform_local_point(m: &[f32; 6], lx: f32, ly: f32) -> Vec2 {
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

fn item_world_pivot(item: &RenderItem) -> Vec2 {
    let b = item.local_bounds;
    let px = b.min_x + b.width() * item.anchor.x;
    let py = b.min_y + b.height() * item.anchor.y;
    transform_local_point(&item.world_matrix, px, py)
}

fn item_screen_pivot(item: &RenderItem, camera: &Camera2D) -> Vec2 {
    camera.world_to_screen(item_world_pivot(item))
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
            | ResolvedContent::Composition { .. }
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

fn capture_node_origins(selected: &[Uuid], plan: &RenderPlan) -> Vec<DragNodeOrigin> {
    selected
        .iter()
        .filter_map(|&id| {
            let it = find_item(plan, id)?;
            Some(DragNodeOrigin {
                node_id: id,
                world_matrix: it.world_matrix,
                local_bounds: it.local_bounds,
                world_bounds: it.world_bounds,
                world_pivot: item_world_pivot(it),
                anchor: it.anchor,
                rotation_deg: it.rotation,
                scale: it.scale,
                warp_factors: warp_scale_factors(it),
                is_text: matches!(it.content, ResolvedContent::Text(_)),
                is_point_text: matches!(
                    &it.content,
                    ResolvedContent::Text(td)
                        if td.path.is_none() && td.max_width.is_none() && td.max_height.is_none()
                ),
            })
        })
        .collect()
}

fn inv_linear_transform(m: &[f32; 6], wx: f32, wy: f32) -> (f32, f32) {
    let det = m[0] * m[3] - m[1] * m[2];
    if det.abs() > 1e-6 {
        ((m[3] * wx - m[2] * wy) / det, (-m[1] * wx + m[0] * wy) / det)
    } else {
        (wx, wy)
    }
}

/// Hasil perhitungan kotak target pointer-locked dalam koordinat lokal awal `[0..w0, 0..h0]`.
#[derive(Debug, Clone, Copy)]
struct PointerLockedBox {
    x_min: f32,
    x_max: f32,
    y_min: f32,
    y_max: f32,
    new_w: f32,
    new_h: f32,
    flip_x: bool,
    flip_y: bool,
}

fn rebuild_box_interval(
    w0: f32,
    h0: f32,
    new_w: f32,
    new_h: f32,
    flip_x: bool,
    flip_y: bool,
    handle: GizmoHandleKind,
    from_center: bool,
) -> PointerLockedBox {
    let (x_min, x_max) = if from_center {
        (w0 * 0.5 - new_w * 0.5, w0 * 0.5 + new_w * 0.5)
    } else if matches!(
        handle,
        GizmoHandleKind::East | GizmoHandleKind::NorthEast | GizmoHandleKind::SouthEast
    ) {
        if flip_x {
            (-new_w, 0.0)
        } else {
            (0.0, new_w)
        }
    } else if matches!(
        handle,
        GizmoHandleKind::West | GizmoHandleKind::NorthWest | GizmoHandleKind::SouthWest
    ) {
        if flip_x {
            (w0, w0 + new_w)
        } else {
            (w0 - new_w, w0)
        }
    } else {
        (w0 * 0.5 - new_w * 0.5, w0 * 0.5 + new_w * 0.5)
    };

    let (y_min, y_max) = if from_center {
        (h0 * 0.5 - new_h * 0.5, h0 * 0.5 + new_h * 0.5)
    } else if matches!(
        handle,
        GizmoHandleKind::South | GizmoHandleKind::SouthEast | GizmoHandleKind::SouthWest
    ) {
        if flip_y {
            (-new_h, 0.0)
        } else {
            (0.0, new_h)
        }
    } else if matches!(
        handle,
        GizmoHandleKind::North | GizmoHandleKind::NorthEast | GizmoHandleKind::NorthWest
    ) {
        if flip_y {
            (h0, h0 + new_h)
        } else {
            (h0 - new_h, h0)
        }
    } else {
        (h0 * 0.5 - new_h * 0.5, h0 * 0.5 + new_h * 0.5)
    };

    PointerLockedBox {
        x_min,
        x_max,
        y_min,
        y_max,
        new_w,
        new_h,
        flip_x,
        flip_y,
    }
}

/// Menghitung kotak target pointer-locked (standar Figma & Adobe Illustrator):
/// handle selalu menempel 1:1 ke pointer dan ter-flip bersih saat ditarik melewati sisi berlawanan.
#[allow(clippy::too_many_arguments)]
fn compute_pointer_locked_box(
    w0: f32,
    h0: f32,
    tdw: f32,
    tdh: f32,
    handle: GizmoHandleKind,
    is_corner: bool,
    keep_aspect: bool,
    scale_tool: bool,
    from_center: bool,
) -> PointerLockedBox {
    const MIN_DIM: f32 = 1.0;
    let raw_sw = w0 + tdw;
    let raw_sh = h0 + tdh;

    let (signed_w, signed_h) = if (keep_aspect && is_corner) || scale_tool {
        let min_s = (MIN_DIM / w0.min(h0).max(1.0)).max(1e-4);
        if is_corner {
            let sx_sign = if raw_sw < 0.0 { -1.0 } else { 1.0 };
            let sy_sign = if raw_sh < 0.0 { -1.0 } else { 1.0 };
            let diag_sq = (w0 * w0 + h0 * h0).max(1.0);
            let s = ((raw_sw.abs() * w0 + raw_sh.abs() * h0) / diag_sq).max(min_s);
            (sx_sign * w0 * s, sy_sign * h0 * s)
        } else if matches!(handle, GizmoHandleKind::East | GizmoHandleKind::West) {
            let sx_sign = if raw_sw < 0.0 { -1.0 } else { 1.0 };
            let s = (raw_sw.abs() / w0.max(1.0)).max(min_s);
            (sx_sign * w0 * s, h0 * s)
        } else if matches!(handle, GizmoHandleKind::North | GizmoHandleKind::South) {
            let sy_sign = if raw_sh < 0.0 { -1.0 } else { 1.0 };
            let s = (raw_sh.abs() / h0.max(1.0)).max(min_s);
            (w0 * s, sy_sign * h0 * s)
        } else {
            (w0, h0)
        }
    } else {
        (raw_sw, raw_sh)
    };

    let flip_x = signed_w < 0.0;
    let flip_y = signed_h < 0.0;
    let new_w = signed_w.abs().max(MIN_DIM);
    let new_h = signed_h.abs().max(MIN_DIM);

    rebuild_box_interval(w0, h0, new_w, new_h, flip_x, flip_y, handle, from_center)
}

/// Menghitung `(dx, dy)` pada `frame.x/y` secara tertutup agar pusat visual kotak baru
/// mendarat tepat di `M0 * (center_0 + d_center_local)` pada rotasi, skala (+/-), dan anchor berapa pun.
#[allow(clippy::too_many_arguments)]
fn box_interval_frame_delta(
    rotation_deg: f32,
    scale0: Vec2,
    scale_new: Vec2,
    anchor: Vec2,
    frame_w0: f32,
    frame_h0: f32,
    frame_w_new: f32,
    frame_h_new: f32,
    d_center_local: Vec2,
) -> (f32, f32) {
    let (sin_r, cos_r) = rotation_deg.to_radians().sin_cos();
    let apply_lin = |sc: Vec2, vx: f32, vy: f32| -> (f32, f32) {
        let m00 = cos_r * sc.x;
        let m01 = -sin_r * sc.y;
        let m10 = sin_r * sc.x;
        let m11 = cos_r * sc.y;
        (m00 * vx + m01 * vy, m10 * vx + m11 * vy)
    };

    let (dcw_x, dcw_y) = apply_lin(scale0, d_center_local.x, d_center_local.y);
    let (old_off_x, old_off_y) = apply_lin(
        scale0,
        frame_w0 * (0.5 - anchor.x),
        frame_h0 * (0.5 - anchor.y),
    );
    let (new_off_x, new_off_y) = apply_lin(
        scale_new,
        frame_w_new * (0.5 - anchor.x),
        frame_h_new * (0.5 - anchor.y),
    );

    let dx = dcw_x - anchor.x * (frame_w_new - frame_w0) - new_off_x + old_off_x;
    let dy = dcw_y - anchor.y * (frame_h_new - frame_h0) - new_off_y + old_off_y;
    (dx, dy)
}

/// Kompensasi `(dx, dy)` pada `frame.x/y` saat anchor digeser `(dp_x, dp_y)` dalam piksel lokal
/// agar sudut visual node yang sudah diputar tidak meloncat.
fn pivot_shift_frame_compensation(
    rotation_deg: f32,
    scale: Vec2,
    dp_x: f32,
    dp_y: f32,
) -> (f32, f32) {
    let (sin_r, cos_r) = rotation_deg.to_radians().sin_cos();
    let m00 = cos_r * scale.x;
    let m01 = -sin_r * scale.y;
    let m10 = sin_r * scale.x;
    let m11 = cos_r * scale.y;

    let dx = (m00 - 1.0) * dp_x + m01 * dp_y;
    let dy = m10 * dp_x + (m11 - 1.0) * dp_y;
    (dx, dy)
}

/// Menyaring kandidat target magnet hanya ke objek spasial lain yang berada di dalam area viewport aktif
/// (dengan margin 80px layar) agar tidak menarik ke objek tersembunyi di luar layar.
/// Memindai `RenderPlan` dari atas ke bawah untuk menemukan node spasial teratas yang tidak terkunci.
/// Node `Effect`, `Audio`, `Transition`, `Empty`, dan layer terkunci 100% tembus klik & hover di viewport.
pub(crate) fn hit_test_spatial(plan: &RenderPlan, px: f32, py: f32) -> Option<&RenderItem> {
    plan.items
        .iter()
        .rev()
        .find(|item| !item.locked && is_spatial_item(item) && hit_test_item_effective(item, px, py))
}

fn hit_test_item_effective(item: &RenderItem, px: f32, py: f32) -> bool {
    if !item.hit_test_point(px, py) {
        return false;
    }
    // Cek batas crop dalam ruang lokal dasar
    let (cl, cr, ct, cb) = effective_crop_bounds(item);
    if cl > 0.001 || cr < 0.999 || ct > 0.001 || cb < 0.999 {
        let inv = invert_affine_2x3(item.world_matrix);
        let lx = inv[0] * px + inv[2] * py + inv[4];
        let ly = inv[1] * px + inv[3] * py + inv[5];
        let base = unwarped_local_bounds(item);
        let bw = base.width().max(1.0);
        let bh = base.height().max(1.0);
        let cx0 = base.min_x + bw * cl;
        let cx1 = base.min_x + bw * cr;
        let cy0 = base.min_y + bh * ct;
        let cy1 = base.min_y + bh * cb;
        if lx < cx0 || lx > cx1 || ly < cy0 || ly > cy1 {
            return false;
        }
    }
    // Cek mask aktif (Alpha/Luminance = harus di dalam mask; Inverted = harus di luar mask)
    if !item.masks.is_empty() {
        let mut inside_mask = false;
        for (idx, m) in item.masks.iter().enumerate() {
            let hit = m.item.hit_test_point(px, py);
            if idx == 0 {
                inside_mask = hit;
            } else {
                inside_mask = match m.mode {
                    rona_core::MaskCombineMode::Add => inside_mask || hit,
                    rona_core::MaskCombineMode::Subtract => inside_mask && !hit,
                    rona_core::MaskCombineMode::Intersect => inside_mask && hit,
                    rona_core::MaskCombineMode::Exclude => inside_mask ^ hit,
                };
            }
        }
        let inverted = item.masks.first().is_some_and(|m| {
            matches!(
                m.kind,
                rona_core::MaskKind::InvertedAlpha | rona_core::MaskKind::InvertedLuminance
            )
        });
        let visible = if inverted { !inside_mask } else { inside_mask };
        if !visible {
            return false;
        }
    }
    true
}

/// Memutar ikon kursor resize mengikuti rotasi objek per sektor 45° (gaya Figma/Illustrator).
fn rotated_resize_cursor(kind: GizmoHandleKind, rotation_deg: f32) -> CursorHint {
    let base_deg = match kind {
        GizmoHandleKind::East | GizmoHandleKind::West => 0.0,
        GizmoHandleKind::SouthEast | GizmoHandleKind::NorthWest => 45.0,
        GizmoHandleKind::North | GizmoHandleKind::South => 90.0,
        GizmoHandleKind::NorthEast | GizmoHandleKind::SouthWest => 135.0,
        other => return other.cursor_hint(),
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

/// Memutar identifikasi handle lokal ke orientasi layar untuk rotasi kelipatan 90° (0..=3).
fn rotate_handle_quarter_turns(handle: GizmoHandleKind, quarter_turns: i32) -> GizmoHandleKind {
    let mut h = handle;
    for _ in 0..(quarter_turns & 3) {
        h = match h {
            GizmoHandleKind::North => GizmoHandleKind::East,
            GizmoHandleKind::East => GizmoHandleKind::South,
            GizmoHandleKind::South => GizmoHandleKind::West,
            GizmoHandleKind::West => GizmoHandleKind::North,
            GizmoHandleKind::NorthWest => GizmoHandleKind::NorthEast,
            GizmoHandleKind::NorthEast => GizmoHandleKind::SouthEast,
            GizmoHandleKind::SouthEast => GizmoHandleKind::SouthWest,
            GizmoHandleKind::SouthWest => GizmoHandleKind::NorthWest,
            other => other,
        };
    }
    h
}

/// Helper terpadu untuk membangun `cand_rect` dan `ResizeSnapAxes` bagi single-select & multi-select resize.
fn build_resize_snap_request(
    sr0: Rect2D,
    new_w: f32,
    new_h: f32,
    handle: GizmoHandleKind,
    from_center: bool,
    scale_tool: bool,
) -> (Rect2D, ResizeSnapAxes) {
    let cand_min_x = if from_center {
        (sr0.min_x + sr0.max_x) * 0.5 - new_w * 0.5
    } else if matches!(
        handle,
        GizmoHandleKind::West | GizmoHandleKind::NorthWest | GizmoHandleKind::SouthWest
    ) {
        sr0.max_x - new_w
    } else if matches!(handle, GizmoHandleKind::North | GizmoHandleKind::South) && scale_tool {
        (sr0.min_x + sr0.max_x) * 0.5 - new_w * 0.5
    } else {
        sr0.min_x
    };
    let cand_min_y = if from_center {
        (sr0.min_y + sr0.max_y) * 0.5 - new_h * 0.5
    } else if matches!(
        handle,
        GizmoHandleKind::North | GizmoHandleKind::NorthWest | GizmoHandleKind::NorthEast
    ) {
        sr0.max_y - new_h
    } else if matches!(handle, GizmoHandleKind::East | GizmoHandleKind::West) && scale_tool {
        (sr0.min_y + sr0.max_y) * 0.5 - new_h * 0.5
    } else {
        sr0.min_y
    };
    let cand_rect = Rect2D::new(cand_min_x, cand_min_y, cand_min_x + new_w, cand_min_y + new_h);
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
        from_center,
    };
    (cand_rect, axes)
}

fn visible_snap_others(plan: &RenderPlan, selected: &[Uuid], camera: &Camera2D) -> Vec<Rect2D> {
    let (vw, vh) = camera.viewport_size;
    let view_world = if vw > 0 && vh > 0 {
        let pad = 80.0;
        let tl = camera.screen_to_world(Vec2::new(-pad, -pad));
        let br = camera.screen_to_world(Vec2::new(vw as f32 + pad, vh as f32 + pad));
        Some(Rect2D::new(
            tl.x.min(br.x),
            tl.y.min(br.y),
            tl.x.max(br.x),
            tl.y.max(br.y),
        ))
    } else {
        None
    };

    plan.items
        .iter()
        .filter(|i| {
            is_spatial_item(i)
                && !selected.contains(&i.node_id)
                && view_world.is_none_or(|vw| rects_intersect(vw, i.world_bounds))
        })
        .map(|i| i.world_bounds)
        .collect()
}


/// Mengembalikan batas crop ternormalisasi `(left, right_end, top, bottom_end)` dalam `[0, 1]`
/// selaras 1:1 dengan `rona-render::vector::shapes::effective_crop_bounds`.
fn effective_crop_bounds(item: &RenderItem) -> (f32, f32, f32, f32) {
    let mut cl = item.anim.get_f32("style.crop.left").unwrap_or(0.0).clamp(0.0, 1.0);
    let mut cr = (1.0 - item.anim.get_f32("style.crop.right").unwrap_or(0.0).clamp(0.0, 1.0)).clamp(cl, 1.0);
    let mut ct = item.anim.get_f32("style.crop.top").unwrap_or(0.0).clamp(0.0, 1.0);
    let mut cb = (1.0 - item.anim.get_f32("style.crop.bottom").unwrap_or(0.0).clamp(0.0, 1.0)).clamp(ct, 1.0);
    if let Some(crop) = item.style.crop {
        cl = cl.max(crop.left.clamp(0.0, 1.0));
        cr = cr.min(1.0 - crop.right.clamp(0.0, 1.0)).max(cl);
        ct = ct.max(crop.top.clamp(0.0, 1.0));
        cb = cb.min(1.0 - crop.bottom.clamp(0.0, 1.0)).max(ct);
    }
    (cl, cr, ct, cb)
}

pub(crate) fn invert_affine_2x3(m: [f32; 6]) -> [f32; 6] {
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

/// Memulihkan kotak lokal dasar sebelum ekspansi `ResolvedWarpMesh::deformed_bounds()`.
pub(crate) fn unwarped_local_bounds(item: &RenderItem) -> Rect2D {
    let lb = item.local_bounds;
    if let Some(ref warp) = item.style.warp {
        if warp.is_valid() {
            let (min_u, min_v, max_u, max_v) = warp.deformed_bounds();
            let du = (max_u - min_u).max(0.05);
            let dv = (max_v - min_v).max(0.05);
            let bw = (lb.width() / du).max(1.0);
            let bh = (lb.height() / dv).max(1.0);
            let bx0 = lb.min_x - min_u * bw;
            let by0 = lb.min_y - min_v * bh;
            return Rect2D::new(bx0, by0, bx0 + bw, by0 + bh);
        }
    }
    lb
}

fn polylines_to_icurve(contours: &[Vec<Vec2>]) -> Vec<i_curve::FloatCurveShape<[f32; 2]>> {
    let mut builder = i_curve::CurveBuilder::<[f32; 2]>::new();
    let mut count = 0usize;
    for pts in contours {
        if pts.len() < 3 || !pts.iter().all(|p| p.x.is_finite() && p.y.is_finite()) {
            continue;
        }
        let first = pts[0];
        if builder.move_to([first.x, first.y]).is_err() {
            continue;
        }
        let mut prev = first;
        let mut ok = true;
        for &p in &pts[1..] {
            if (p.x - prev.x).hypot(p.y - prev.y) < 1e-4 {
                continue;
            }
            if builder.line_to([p.x, p.y]).is_err() {
                ok = false;
                break;
            }
            prev = p;
        }
        if ok && (first.x - prev.x).hypot(first.y - prev.y) >= 1e-4 {
            let _ = builder.line_to([first.x, first.y]);
        }
        if ok && builder.close_contour().is_ok() {
            count += 1;
        }
    }
    if count == 0 {
        return Vec::new();
    }
    builder.build().map(|s| vec![s]).unwrap_or_default()
}

fn icurve_to_polylines(shapes: &[i_curve::FloatCurveShape<[f32; 2]>]) -> Vec<Vec<Vec2>> {
    use i_curve::FloatCurveSegment;
    let mut out = Vec::new();
    for shape in shapes {
        for contour in shape.contours() {
            let segs = contour.segments();
            if segs.is_empty() {
                continue;
            }
            let mut cur = contour.start();
            let mut pts = Vec::with_capacity(segs.len());
            for seg in segs {
                match *seg {
                    FloatCurveSegment::Line { to } => {
                        pts.push(Vec2::new(cur[0], cur[1]));
                        cur = to;
                    }
                    FloatCurveSegment::Quad { ctrl, to } => {
                        for k in 0..6 {
                            let t = k as f32 / 6.0;
                            let u = 1.0 - t;
                            pts.push(Vec2::new(
                                u * u * cur[0] + 2.0 * u * t * ctrl[0] + t * t * to[0],
                                u * u * cur[1] + 2.0 * u * t * ctrl[1] + t * t * to[1],
                            ));
                        }
                        cur = to;
                    }
                    FloatCurveSegment::Cubic { ctrl0, ctrl1, to } => {
                        for k in 0..8 {
                            let t = k as f32 / 8.0;
                            let u = 1.0 - t;
                            pts.push(Vec2::new(
                                u * u * u * cur[0] + 3.0 * u * u * t * ctrl0[0] + 3.0 * u * t * t * ctrl1[0] + t * t * t * to[0],
                                u * u * u * cur[1] + 3.0 * u * u * t * ctrl0[1] + 3.0 * u * t * t * ctrl1[1] + t * t * t * to[1],
                            ));
                        }
                        cur = to;
                    }
                    FloatCurveSegment::Arc { .. } => {
                        pts.push(Vec2::new(cur[0], cur[1]));
                    }
                }
            }
            if pts.len() >= 3 {
                out.push(pts);
            }
        }
    }
    out
}

fn subdivide_polyline(pts: &[Vec2], closed: bool, max_seg_len: f32) -> Vec<Vec2> {
    if pts.len() < 2 || max_seg_len <= 1e-3 {
        return pts.to_vec();
    }
    let mut out = Vec::with_capacity(pts.len() * 2);
    let edge_count = if closed { pts.len() } else { pts.len() - 1 };
    for i in 0..edge_count {
        let a = pts[i];
        let b = pts[(i + 1) % pts.len()];
        let dist = (b.x - a.x).hypot(b.y - a.y);
        let steps = ((dist / max_seg_len).ceil() as usize).clamp(1, 32);
        for k in 0..steps {
            let t = k as f32 / steps as f32;
            out.push(Vec2::new(a.x + (b.x - a.x) * t, a.y + (b.y - a.y) * t));
        }
    }
    if !closed {
        if let Some(&last) = pts.last() {
            out.push(last);
        }
    }
    out
}

/// Membangun kontur dunia `(points_world, closed)` milik `item` secara penuh dengan dukungan
/// **Warp**, **Crop**, dan **Mask** (termasuk `Inverted` dan `MaskCombineMode`).
/// Jika `force_rect == false` dan item tidak punya bentuk kustom/warp/crop/mask, mengembalikan `Vec::new()`.
fn build_item_world_contours(
    item: &RenderItem,
    camera: &Camera2D,
    force_rect: bool,
    depth: u8,
) -> Vec<(Vec<Vec2>, bool)> {
    use i_curve::{CurveResourceOverlayExt, FillRule as ICurveFillRule, OverlayRule};
    use rona_core::ResolvedShapeGeometry;

    let base = unwarped_local_bounds(item);
    let bw = base.width().max(1.0);
    let bh = base.height().max(1.0);
    let active_warp = item.style.warp.as_ref().filter(|w| w.is_valid());
    let (cl, cr, ct, cb) = effective_crop_bounds(item);
    let is_cropped = cl > 0.001 || cr < 0.999 || ct > 0.001 || cb < 0.999;
    let has_masks = !item.masks.is_empty() && depth < 3;
    let needs_rect_outline = force_rect || active_warp.is_some() || has_masks;

    let wm = item.world_matrix;
    let local_to_screen = |lx: f32, ly: f32| -> Vec2 {
        let wx = wm[0] * lx + wm[2] * ly + wm[4];
        let wy = wm[1] * lx + wm[3] * ly + wm[5];
        camera.world_to_screen(Vec2::new(wx, wy))
    };

    // 1. Geometri lokal dasar (dalam ruang `base`)
    let mut local_contours: Vec<(Vec<Vec2>, bool)> = match &item.content {
        ResolvedContent::Shape(ResolvedShapeGeometry::Ellipse) => {
            let rx = bw * 0.5;
            let ry = bh * 0.5;
            if rx <= 0.5 || ry <= 0.5 {
                Vec::new()
            } else {
                let cx = base.min_x + rx;
                let cy = base.min_y + ry;
                let p0 = local_to_screen(cx, cy);
                let px = local_to_screen(cx + rx, cy);
                let py = local_to_screen(cx, cy + ry);
                let screen_r = ((px.x - p0.x).hypot(px.y - p0.y)).max((py.x - p0.x).hypot(py.y - p0.y));
                let steps = (screen_r * 0.75).round().clamp(96.0, 256.0) as usize;
                let mut pts = Vec::with_capacity(steps);
                for i in 0..steps {
                    let a = (i as f32) * std::f32::consts::TAU / (steps as f32);
                    pts.push(Vec2::new(cx + a.cos() * rx, cy + a.sin() * ry));
                }
                vec![(pts, true)]
            }
        }
        ResolvedContent::Shape(ResolvedShapeGeometry::Rect) => {
            let r = item.style.corners.radius;
            if r.iter().all(|v| *v <= 0.25) {
                if needs_rect_outline {
                    vec![(
                        vec![
                            Vec2::new(base.min_x, base.min_y),
                            Vec2::new(base.max_x, base.min_y),
                            Vec2::new(base.max_x, base.max_y),
                            Vec2::new(base.min_x, base.max_y),
                        ],
                        true,
                    )]
                } else {
                    Vec::new()
                }
            } else {
                let max_r = 0.5 * bw.min(bh);
                let tl = r[0].clamp(0.0, max_r);
                let tr = r[1].clamp(0.0, max_r);
                let br = r[2].clamp(0.0, max_r);
                let bl = r[3].clamp(0.0, max_r);
                let max_corner = tl.max(tr).max(br).max(bl);
                let c0 = local_to_screen(base.min_x, base.min_y);
                let c1 = local_to_screen(base.min_x + max_corner, base.min_y);
                let screen_cr = (c1.x - c0.x).hypot(c1.y - c0.y);
                let segs = (screen_cr * 0.5).round().clamp(12.0, 32.0) as usize;
                let mut pts = Vec::with_capacity(4 * (segs + 1));
                let corners = [
                    (base.min_x + bw - tr, base.min_y + tr, tr, -std::f32::consts::FRAC_PI_2, 0.0),
                    (base.min_x + bw - br, base.min_y + bh - br, br, 0.0, std::f32::consts::FRAC_PI_2),
                    (base.min_x + bl, base.min_y + bh - bl, bl, std::f32::consts::FRAC_PI_2, std::f32::consts::PI),
                    (base.min_x + tl, base.min_y + tl, tl, std::f32::consts::PI, 1.5 * std::f32::consts::PI),
                ];
                for (cx, cy, rad, a0, a1) in corners {
                    if rad <= 0.25 {
                        pts.push(Vec2::new(cx, cy));
                    } else {
                        for s in 0..=segs {
                            let t = s as f32 / segs as f32;
                            let a = a0 + (a1 - a0) * t;
                            pts.push(Vec2::new(cx + a.cos() * rad, cy + a.sin() * rad));
                        }
                    }
                }
                vec![(pts, true)]
            }
        }
        ResolvedContent::Shape(ResolvedShapeGeometry::Polygon {
            sides,
            inner_radius,
            ..
        }) => {
            let n = (*sides).max(3) as usize;
            let rx = bw * 0.5;
            let ry = bh * 0.5;
            let cx = base.min_x + rx;
            let cy = base.min_y + ry;
            let pts: Vec<Vec2> = if let Some(ir) = inner_radius {
                let ir = ir.clamp(0.05, 0.99);
                let total = n * 2;
                (0..total)
                    .map(|i| {
                        let a = -std::f32::consts::FRAC_PI_2
                            + (i as f32) * std::f32::consts::TAU / (total as f32);
                        let mul = if i % 2 == 0 { 1.0 } else { ir };
                        Vec2::new(cx + a.cos() * rx * mul, cy + a.sin() * ry * mul)
                    })
                    .collect()
            } else {
                (0..n)
                    .map(|i| {
                        let a = -std::f32::consts::FRAC_PI_2
                            + (i as f32) * std::f32::consts::TAU / (n as f32);
                        Vec2::new(cx + a.cos() * rx, cy + a.sin() * ry)
                    })
                    .collect()
            };
            vec![(pts, true)]
        }
        ResolvedContent::Shape(ResolvedShapeGeometry::Line { from, to }) => {
            vec![(vec![*from, *to], false)]
        }
        ResolvedContent::Shape(ResolvedShapeGeometry::Path {
            d,
            view_box,
            network,
            ..
        }) => {
            let owned_net;
            let net = if let Some(vn) = network.as_ref().filter(|n| !n.is_empty()) {
                vn
            } else {
                owned_net = rona_core::VectorNetwork::from_svg_path(d);
                if owned_net.is_empty() {
                    return Vec::new();
                }
                &owned_net
            };
            let vb = view_box.or_else(|| net.bounding_box());
            let (sx, sy, ox, oy) = if let Some([vx, vy, vw, vh]) = vb {
                if vw > 1e-3 && vh > 1e-3 {
                    (bw / vw, bh / vh, -vx, -vy)
                } else {
                    (1.0, 1.0, 0.0, 0.0)
                }
            } else {
                (1.0, 1.0, 0.0, 0.0)
            };
            let net_to_local = |nx: f32, ny: f32| -> Vec2 {
                Vec2::new(base.min_x + (nx + ox) * sx, base.min_y + (ny + oy) * sy)
            };

            let mut adj: Vec<Vec<(usize, bool)>> = vec![Vec::new(); net.vertices.len()];
            for (si, seg) in net.segments.iter().enumerate() {
                if seg.start < adj.len() && seg.end < adj.len() {
                    adj[seg.start].push((si, true));
                    adj[seg.end].push((si, false));
                }
            }
            let mut used = vec![false; net.segments.len()];
            let mut out = Vec::new();
            for start_si in 0..net.segments.len() {
                if used[start_si] {
                    continue;
                }
                let start_v = net.segments[start_si].start;
                let mut cur_si = start_si;
                let mut cur_fwd = true;
                let mut pts: Vec<Vec2> = Vec::new();
                let mut closed = false;
                let mut guard = 0usize;

                while !used[cur_si] && guard <= net.segments.len() + 2 {
                    guard += 1;
                    used[cur_si] = true;
                    let seg = net.segments[cur_si];
                    let (Some(vs), Some(ve)) = (net.vertices.get(seg.start), net.vertices.get(seg.end)) else {
                        break;
                    };
                    let p0 = [vs.x, vs.y];
                    let c1 = [vs.x + seg.tangent_start.x, vs.y + seg.tangent_start.y];
                    let c2 = [ve.x + seg.tangent_end.x, ve.y + seg.tangent_end.y];
                    let p3 = [ve.x, ve.y];
                    let straight = seg.tangent_start.x.hypot(seg.tangent_start.y) < 1e-3
                        && seg.tangent_end.x.hypot(seg.tangent_end.y) < 1e-3;
                    let steps = if straight { 1 } else { 16 };
                    for k in 0..steps {
                        let t = k as f32 / steps as f32;
                        let (a, b, c, d) = if cur_fwd { (p0, c1, c2, p3) } else { (p3, c2, c1, p0) };
                        let u = 1.0 - t;
                        let x = u * u * u * a[0] + 3.0 * u * u * t * b[0] + 3.0 * u * t * t * c[0] + t * t * t * d[0];
                        let y = u * u * u * a[1] + 3.0 * u * u * t * b[1] + 3.0 * u * t * t * c[1] + t * t * t * d[1];
                        pts.push(net_to_local(x, y));
                    }
                    let next_v = if cur_fwd { seg.end } else { seg.start };
                    if next_v == start_v {
                        closed = true;
                        break;
                    }
                    let next_edge = adj
                        .get(next_v)
                        .and_then(|list| list.iter().copied().find(|&(si, _)| !used[si]));
                    match next_edge {
                        Some((nsi, nfwd)) => {
                            cur_si = nsi;
                            cur_fwd = nfwd;
                        }
                        None => {
                            let last = if cur_fwd { p3 } else { p0 };
                            pts.push(net_to_local(last[0], last[1]));
                            break;
                        }
                    }
                }
                if pts.len() >= 2 {
                    out.push((pts, closed));
                }
            }
            out
        }
        _ => {
            // Image / Video / Text / Composition: buat kontur kotak dasar jika butuh warp/mask/force_rect
            if needs_rect_outline {
                vec![(
                    vec![
                        Vec2::new(base.min_x, base.min_y),
                        Vec2::new(base.max_x, base.min_y),
                        Vec2::new(base.max_x, base.max_y),
                        Vec2::new(base.min_x, base.max_y),
                    ],
                    true,
                )]
            } else {
                Vec::new()
            }
        }
    };

    if local_contours.is_empty() {
        return Vec::new();
    }

    // 2. Terapkan Warp pada ruang lokal dasar (subdivisi dulu agar garis lurus melengkung halus)
    if let Some(warp) = active_warp {
        let max_seg = (bw.max(bh) / 20.0).max(4.0);
        for (pts, closed) in &mut local_contours {
            let dense = subdivide_polyline(pts, *closed, max_seg);
            *pts = dense
                .into_iter()
                .map(|p| {
                    let u = (p.x - base.min_x) / bw;
                    let v = (p.y - base.min_y) / bh;
                    let wp = warp.eval(u, v);
                    Vec2::new(base.min_x + wp.x * bw, base.min_y + wp.y * bh)
                })
                .collect();
        }
    }

    // 3. Terapkan Crop pada ruang lokal dasar (Boolean Intersect terhadap kotak crop)
    if is_cropped {
        let cx0 = base.min_x + bw * cl;
        let cx1 = base.min_x + bw * cr;
        let cy0 = base.min_y + bh * ct;
        let cy1 = base.min_y + bh * cb;
        let crop_rect_poly = vec![vec![
            Vec2::new(cx0, cy0),
            Vec2::new(cx1, cy0),
            Vec2::new(cx1, cy1),
            Vec2::new(cx0, cy1),
        ]];
        let crop_shapes = polylines_to_icurve(&crop_rect_poly);
        let mut closed_in = Vec::new();
        let mut open_keep = Vec::new();
        for (pts, closed) in local_contours {
            if closed && pts.len() >= 3 {
                closed_in.push(pts);
            } else {
                open_keep.push((pts, closed));
            }
        }
        let mut next_contours = open_keep;
        if !closed_in.is_empty() && !crop_shapes.is_empty() {
            let subj = polylines_to_icurve(&closed_in);
            let clipped = subj.overlay(&crop_shapes, OverlayRule::Intersect, ICurveFillRule::NonZero);
            for poly in icurve_to_polylines(&clipped) {
                next_contours.push((poly, true));
            }
        }
        local_contours = next_contours;
    }

    // 4. Transformasi ke ruang dunia (world space)
    let mut world_contours: Vec<(Vec<Vec2>, bool)> = local_contours
        .into_iter()
        .map(|(pts, closed)| {
            let wpts = pts
                .into_iter()
                .map(|p| transform_local_point(&wm, p.x, p.y))
                .collect();
            (wpts, closed)
        })
        .collect();

    // 5. Terapkan Masks di ruang dunia (mendukung Add/Subtract/Intersect/Exclude & Inverted)
    if has_masks && !world_contours.is_empty() {
        let mut combined_mask: Vec<i_curve::FloatCurveShape<[f32; 2]>> = Vec::new();
        for (idx, m) in item.masks.iter().enumerate() {
            let m_contours = build_item_world_contours(&m.item, camera, true, depth + 1);
            let m_closed: Vec<Vec<Vec2>> = m_contours
                .into_iter()
                .filter_map(|(pts, closed)| if closed && pts.len() >= 3 { Some(pts) } else { None })
                .collect();
            let m_shapes = polylines_to_icurve(&m_closed);
            if idx == 0 {
                combined_mask = m_shapes;
            } else if !m_shapes.is_empty() {
                let rule = match m.mode {
                    rona_core::MaskCombineMode::Add => OverlayRule::Union,
                    rona_core::MaskCombineMode::Subtract => OverlayRule::Difference,
                    rona_core::MaskCombineMode::Intersect => OverlayRule::Intersect,
                    rona_core::MaskCombineMode::Exclude => OverlayRule::Xor,
                };
                combined_mask = combined_mask.overlay(&m_shapes, rule, ICurveFillRule::NonZero);
            }
        }
        if !combined_mask.is_empty() {
            let inverted = item.masks.first().is_some_and(|m| {
                matches!(
                    m.kind,
                    rona_core::MaskKind::InvertedAlpha | rona_core::MaskKind::InvertedLuminance
                )
            });
            let rule = if inverted {
                OverlayRule::Difference
            } else {
                OverlayRule::Intersect
            };
            let mut closed_in = Vec::new();
            let mut open_keep = Vec::new();
            for (pts, closed) in world_contours {
                if closed && pts.len() >= 3 {
                    closed_in.push(pts);
                } else {
                    open_keep.push((pts, closed));
                }
            }
            let mut next_world = open_keep;
            if !closed_in.is_empty() {
                let subj = polylines_to_icurve(&closed_in);
                let masked = subj.overlay(&combined_mask, rule, ICurveFillRule::NonZero);
                for poly in icurve_to_polylines(&masked) {
                    next_world.push((poly, true));
                }
            }
            world_contours = next_world;
        }
    }

    world_contours
}

/// Menghitung kotak batas lokal efektif (memperhitungkan Warp, Crop, dan Mask)
/// agar gizmo seleksi & handle menempel pas pada area yang benar-benar terlihat.
fn item_effective_local_bounds_from_contours(
    item: &RenderItem,
    world_contours: &[(Vec<Vec2>, bool)],
) -> Rect2D {
    // Jika memiliki mask dan siluet hasil mask tidak kosong, rekalkulasi tight local bounds dari kontur dunia.
    if !item.masks.is_empty() && !world_contours.is_empty() {
        let inv = invert_affine_2x3(item.world_matrix);
        let mut min_x = f32::INFINITY;
        let mut min_y = f32::INFINITY;
        let mut max_x = f32::NEG_INFINITY;
        let mut max_y = f32::NEG_INFINITY;
        for (pts, _) in world_contours {
            for p in pts {
                let lx = inv[0] * p.x + inv[2] * p.y + inv[4];
                let ly = inv[1] * p.x + inv[3] * p.y + inv[5];
                min_x = min_x.min(lx);
                min_y = min_y.min(ly);
                max_x = max_x.max(lx);
                max_y = max_y.max(ly);
            }
        }
        if min_x.is_finite() && max_x > min_x + 0.5 && max_y > min_y + 0.5 {
            return Rect2D::new(min_x, min_y, max_x, max_y);
        }
    }

    // Jika memiliki crop, potong `local_bounds` sesuai inset crop.
    let (cl, cr, ct, cb) = effective_crop_bounds(item);
    if cl > 0.001 || cr < 0.999 || ct > 0.001 || cb < 0.999 {
        let base = unwarped_local_bounds(item);
        let bw = base.width().max(1.0);
        let bh = base.height().max(1.0);
        let cx0 = base.min_x + bw * cl;
        let cx1 = base.min_x + bw * cr;
        let cy0 = base.min_y + bh * ct;
        let cy1 = base.min_y + bh * cb;
        let lb = item.local_bounds;
        let x0 = lb.min_x.max(cx0);
        let y0 = lb.min_y.max(cy0);
        let x1 = lb.max_x.min(cx1);
        let y1 = lb.max_y.min(cy1);
        if x1 > x0 + 0.5 && y1 > y0 + 0.5 {
            return Rect2D::new(x0, y0, x1, y1);
        }
    }

    item.local_bounds
}

fn item_effective_world_bounds(item: &RenderItem, camera: &Camera2D) -> Rect2D {
    let has_crop = {
        let (cl, cr, ct, cb) = effective_crop_bounds(item);
        cl > 0.001 || cr < 0.999 || ct > 0.001 || cb < 0.999
    };
    if !has_crop && item.masks.is_empty() {
        return item.world_bounds;
    }
    let contours = if !item.masks.is_empty() {
        build_item_world_contours(item, camera, false, 0)
    } else {
        Vec::new()
    };
    let eff_local = item_effective_local_bounds_from_contours(item, &contours);
    let m = &item.world_matrix;
    let pts = [
        transform_local_point(m, eff_local.min_x, eff_local.min_y),
        transform_local_point(m, eff_local.max_x, eff_local.min_y),
        transform_local_point(m, eff_local.max_x, eff_local.max_y),
        transform_local_point(m, eff_local.min_x, eff_local.max_y),
    ];
    let min_x = pts.iter().map(|p| p.x).fold(f32::INFINITY, f32::min);
    let min_y = pts.iter().map(|p| p.y).fold(f32::INFINITY, f32::min);
    let max_x = pts.iter().map(|p| p.x).fold(f32::NEG_INFINITY, f32::max);
    let max_y = pts.iter().map(|p| p.y).fold(f32::NEG_INFINITY, f32::max);
    Rect2D::new(min_x, min_y, max_x, max_y)
}

fn item_effective_screen_corners(item: &RenderItem, camera: &Camera2D) -> [Vec2; 4] {
    let has_crop = {
        let (cl, cr, ct, cb) = effective_crop_bounds(item);
        cl > 0.001 || cr < 0.999 || ct > 0.001 || cb < 0.999
    };
    if !has_crop && item.masks.is_empty() {
        return item_screen_corners(item, camera);
    }
    let contours = if !item.masks.is_empty() {
        build_item_world_contours(item, camera, false, 0)
    } else {
        Vec::new()
    };
    let b = item_effective_local_bounds_from_contours(item, &contours);
    let m = &item.world_matrix;
    [
        camera.world_to_screen(transform_local_point(m, b.min_x, b.min_y)),
        camera.world_to_screen(transform_local_point(m, b.max_x, b.min_y)),
        camera.world_to_screen(transform_local_point(m, b.max_x, b.max_y)),
        camera.world_to_screen(transform_local_point(m, b.min_x, b.max_y)),
    ]
}

/// Mengembalikan `(screen_rect, screen_corners, outline_paths)` efektif sebuah node
/// setelah memperhitungkan Warp, Crop, dan Mask dalam satu pass.
fn item_effective_overlay_geometry(
    item: &RenderItem,
    camera: &Camera2D,
) -> (Rect2D, [Vec2; 4], Vec<OverlayPathGuide>) {
    let world_contours = build_item_world_contours(item, camera, false, 0);
    let eff_local = item_effective_local_bounds_from_contours(item, &world_contours);
    let m = &item.world_matrix;
    let corners = [
        camera.world_to_screen(transform_local_point(m, eff_local.min_x, eff_local.min_y)),
        camera.world_to_screen(transform_local_point(m, eff_local.max_x, eff_local.min_y)),
        camera.world_to_screen(transform_local_point(m, eff_local.max_x, eff_local.max_y)),
        camera.world_to_screen(transform_local_point(m, eff_local.min_x, eff_local.max_y)),
    ];
    let min_x = corners.iter().map(|c| c.x).fold(f32::INFINITY, f32::min);
    let min_y = corners.iter().map(|c| c.y).fold(f32::INFINITY, f32::min);
    let max_x = corners.iter().map(|c| c.x).fold(f32::NEG_INFINITY, f32::max);
    let max_y = corners.iter().map(|c| c.y).fold(f32::NEG_INFINITY, f32::max);
    let screen_rect = Rect2D::new(min_x, min_y, max_x, max_y);

    let paths = world_contours
        .into_iter()
        .filter(|(pts, _)| pts.len() >= 2)
        .map(|(pts, closed)| OverlayPathGuide {
            node_id: item.node_id,
            points: pts.into_iter().map(|w| camera.world_to_screen(w)).collect(),
            closed,
        })
        .collect();

    (screen_rect, corners, paths)
}
