//! Renderer GPU Vello untuk `OverlayFrame` (`rona-viewport`).
//!
//! Menggambar seluruh gizmo, bounding box, handles, smart guides, vector edit bezier handles,
//! dan Multi-Layer Shape Builder langsung ke `vello::Scene` pada pass swapchain yang sama
//! dengan kanvas scene (**0-frame desync** saat zoom/pan/drag cepat di Desktop maupun WebGPU).
//!
//! Seluruh warna, ketebalan garis, ukuran handle, dan bentuk handle dapat dikustomisasi secara
//! runtime lewat [`GizmoStyle`] (JSON-serializable) tanpa perlu recompile Rust.

use serde::{Deserialize, Serialize};
use vello::kurbo::{Affine, Arc, BezPath, Cap, Circle, Join, Line, Point, Rect, RoundedRect, Stroke, Vec2 as KVec2};
use vello::peniko::{Color, Fill};
use vello::Scene;

use crate::crop_edit::CropHandleKind;
use crate::gizmo::{GizmoHandleKind, OverlayBox, OverlayFrame};
use crate::snap::GuideKind;

/// Bentuk handle sudut gizmo yang dapat dikustomisasi lewat [`GizmoStyle`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HandleShape {
    #[default]
    Circle,
    Square,
    RoundedSquare,
}

/// Token desain gizmo yang dapat diubah runtime dari UI / Settings / tema host.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct GizmoStyle {
    pub scene_outline_rgba: [u8; 4],
    pub hover_outline_rgba: [u8; 4],
    pub member_outline_rgba: [u8; 4],
    pub selection_box_rgba: [u8; 4],
    pub selection_halo_rgba: [u8; 4],
    pub selection_stroke_width: f32,
    pub handle_fill_rgba: [u8; 4],
    pub handle_stroke_rgba: [u8; 4],
    pub handle_shadow_rgba: [u8; 4],
    pub rotate_fill_rgba: [u8; 4],
    pub rotate_stroke_rgba: [u8; 4],
    pub rotate_icon_rgba: [u8; 4],
    pub corner_handle_radius: f32,
    pub corner_handle_shape: HandleShape,
    pub edge_handle_length: f32,
    pub edge_handle_thickness: f32,
    pub guide_primary_rgba: [u8; 4],
    pub guide_secondary_rgba: [u8; 4],
    pub guide_halo_rgba: [u8; 4],
    pub marquee_fill_rgba: [u8; 4],
    pub marquee_stroke_rgba: [u8; 4],
    pub erase_accent_rgba: [u8; 4],
    pub script_accent_rgba: [u8; 4],
}

impl Default for GizmoStyle {
    fn default() -> Self {
        Self {
            scene_outline_rgba: [255, 255, 255, 20],
            hover_outline_rgba: [255, 255, 255, 96],
            member_outline_rgba: [255, 255, 255, 255],
            selection_box_rgba: [255, 255, 255, 255],
            selection_halo_rgba: [0, 0, 0, 140],
            selection_stroke_width: 1.25,
            handle_fill_rgba: [255, 255, 255, 255],
            handle_stroke_rgba: [24, 24, 27, 102],
            handle_shadow_rgba: [0, 0, 0, 96],
            rotate_fill_rgba: [0, 0, 0, 0],
            rotate_stroke_rgba: [255, 255, 255, 210],
            rotate_icon_rgba: [255, 255, 255, 255],
            corner_handle_radius: 5.5,
            corner_handle_shape: HandleShape::Circle,
            edge_handle_length: 18.0,
            edge_handle_thickness: 5.0,
            guide_primary_rgba: [250, 250, 250, 235],
            guide_secondary_rgba: [228, 228, 231, 210],
            guide_halo_rgba: [9, 9, 11, 115],
            marquee_fill_rgba: [255, 255, 255, 20],
            marquee_stroke_rgba: [250, 250, 250, 192],
            erase_accent_rgba: [248, 113, 113, 242],
            script_accent_rgba: [245, 158, 11, 255],
        }
    }
}

#[inline]
fn rgba(c: [u8; 4]) -> Color {
    Color::from_rgba8(c[0], c[1], c[2], c[3])
}

#[inline]
fn snap_half(v: f32) -> f64 {
    (v.floor() + 0.5) as f64
}

fn box_path(b: &OverlayBox) -> BezPath {
    let mut path = BezPath::new();
    path.move_to(Point::new(b.corners[0].x as f64, b.corners[0].y as f64));
    for c in &b.corners[1..] {
        path.line_to(Point::new(c.x as f64, c.y as f64));
    }
    path.close_path();
    path
}

fn poly_path(pts: &[rona_core::Vec2], closed: bool) -> BezPath {
    let mut path = BezPath::new();
    if pts.is_empty() {
        return path;
    }
    path.move_to(Point::new(pts[0].x as f64, pts[0].y as f64));
    for p in &pts[1..] {
        path.line_to(Point::new(p.x as f64, p.y as f64));
    }
    if closed {
        path.close_path();
    }
    path
}

/// Membangun `vello::Scene` lengkap dari `OverlayFrame` dalam koordinat fisik (`dpr`-scaled)
/// sehingga dapat dirender langsung ke tekstur overlay GPU tanpa readback CPU.
/// Mengekstrak handle gizmo standar ke array SDF GPU (`SurfacePresenter`) agar seluruh
/// lingkaran, pil tepi, tombol rotasi, dan ring pivot tergambar silky-smooth tanpa artifact tile Vello.
pub fn extract_sdf_gizmo_handles(
    overlay: &OverlayFrame,
    viewport_origin: [f32; 2],
    dpr: f32,
    style: &GizmoStyle,
) -> (
    [rona_render::GizmoHandleGpu; rona_render::MAX_SDF_GIZMO_HANDLES],
    u32,
) {
    let mut out = [rona_render::GizmoHandleGpu::default(); rona_render::MAX_SDF_GIZMO_HANDLES];
    let mut count = 0usize;
    let d = dpr.max(1.0);
    let sel_rot_rad = overlay
        .selection_box
        .as_ref()
        .map(|b| b.rotation_deg.to_radians())
        .unwrap_or(0.0);
    let to_f = |c: [u8; 4]| -> [f32; 4] {
        [
            c[0] as f32 / 255.0,
            c[1] as f32 / 255.0,
            c[2] as f32 / 255.0,
            c[3] as f32 / 255.0,
        ]
    };

    for h in &overlay.handles {
        if count >= rona_render::MAX_SDF_GIZMO_HANDLES {
            break;
        }
        let cx = viewport_origin[0] + h.screen_pos.x * d;
        let cy = viewport_origin[1] + h.screen_pos.y * d;
        let handle_fill = if h.script_controlled {
            style.script_accent_rgba
        } else {
            style.handle_fill_rgba
        };
        let rotate_stroke = if h.script_controlled {
            style.script_accent_rgba
        } else {
            style.rotate_stroke_rgba
        };
        let item = match h.kind {
            GizmoHandleKind::Pivot => rona_render::GizmoHandleGpu {
                geom: [cx, cy, 0.0, 3.0],
                size: [5.0 * d, 1.8 * d, 0.0, 1.5 * d],
                fill: to_f(handle_fill),
                stroke: [0.0; 4],
            },
            GizmoHandleKind::Rotate => rona_render::GizmoHandleGpu {
                geom: [cx, cy, 0.0, 2.0],
                size: [12.0 * d, 12.0 * d, 12.0 * d, 1.15 * d],
                fill: to_f(style.rotate_fill_rgba),
                stroke: to_f(rotate_stroke),
            },
            GizmoHandleKind::North
            | GizmoHandleKind::South
            | GizmoHandleKind::East
            | GizmoHandleKind::West => {
                let vertical = matches!(h.kind, GizmoHandleKind::East | GizmoHandleKind::West);
                let hw = if vertical {
                    style.edge_handle_thickness * 0.5 * d
                } else {
                    style.edge_handle_length * 0.5 * d
                };
                let hh = if vertical {
                    style.edge_handle_length * 0.5 * d
                } else {
                    style.edge_handle_thickness * 0.5 * d
                };
                let rr = hw.min(hh);
                rona_render::GizmoHandleGpu {
                    geom: [cx, cy, sel_rot_rad, 1.0],
                    size: [hw, hh, rr, 1.0 * d],
                    fill: to_f(handle_fill),
                    stroke: to_f(style.handle_stroke_rgba),
                }
            }
            _ => {
                let r = style.corner_handle_radius * d;
                match style.corner_handle_shape {
                    HandleShape::Circle => rona_render::GizmoHandleGpu {
                        geom: [cx, cy, 0.0, 0.0],
                        size: [r, r, r, 1.0 * d],
                        fill: to_f(handle_fill),
                        stroke: to_f(style.handle_stroke_rgba),
                    },
                    HandleShape::Square => rona_render::GizmoHandleGpu {
                        geom: [cx, cy, sel_rot_rad, 4.0],
                        size: [r, r, 0.0, 1.0 * d],
                        fill: to_f(handle_fill),
                        stroke: to_f(style.handle_stroke_rgba),
                    },
                    HandleShape::RoundedSquare => rona_render::GizmoHandleGpu {
                        geom: [cx, cy, sel_rot_rad, 5.0],
                        size: [r, r, 2.0 * d, 1.0 * d],
                        fill: to_f(handle_fill),
                        stroke: to_f(style.handle_stroke_rgba),
                    },
                }
            }
        };
        out[count] = item;
        count += 1;
    }

    (out, count as u32)
}

pub fn build_overlay_vello_scene(overlay: &OverlayFrame, dpr: f32, style: &GizmoStyle) -> Scene {
    build_overlay_vello_scene_ex(overlay, dpr, style, true)
}

pub fn build_overlay_vello_scene_ex(
    overlay: &OverlayFrame,
    dpr: f32,
    style: &GizmoStyle,
    include_handles: bool,
) -> Scene {
    let mut scene = Scene::new();
    let xf = Affine::scale(dpr.max(1.0) as f64);

    // 1. Scene outline
    let sr = overlay.scene_rect;
    let sw = (sr.max_x - sr.min_x).round().max(1.0) as f64;
    let sh = (sr.max_y - sr.min_y).round().max(1.0) as f64;
    let scene_rect = Rect::from_origin_size((snap_half(sr.min_x), snap_half(sr.min_y)), (sw, sh));
    if style.scene_outline_rgba[3] > 0 {
        scene.stroke(
            &Stroke::new(0.75),
            xf,
            rgba(style.scene_outline_rgba),
            None,
            &scene_rect,
        );
    }

    // 2. Hover outline (transparan saat tidak terseleksi; penuh opacity 1 saat gizmo aktif)
    if let Some(ho) = &overlay.hover_outline {
        let in_members = overlay.member_outlines.iter().any(|m| m.node_id == ho.node_id);
        let is_selected = in_members
            || overlay
                .selection_box
                .as_ref()
                .and_then(|sb| sb.node_id)
                == Some(ho.node_id);
        // Jika sudah digambar oleh `member_outlines` di bawah (opacity 1), lewati agar tidak dobel stroke.
        if !(in_members && style.member_outline_rgba[3] > 0) {
            let (col_rgba, path_w, box_w) = if is_selected {
                (
                    style.selection_box_rgba,
                    style.selection_stroke_width as f64,
                    style.selection_stroke_width as f64,
                )
            } else {
                (style.hover_outline_rgba, 1.0, 0.75)
            };
            if col_rgba[3] > 0 {
                let col = rgba(col_rgba);
                if !ho.paths.is_empty() {
                    let st = Stroke::new(path_w).with_caps(Cap::Round).with_join(Join::Round);
                    for hp in &ho.paths {
                        if hp.points.len() >= 2 {
                            let p = poly_path(&hp.points, hp.closed);
                            scene.stroke(&st, xf, col, None, &p);
                        }
                    }
                } else {
                    let p = box_path(&ho.bounds);
                    scene.stroke(&Stroke::new(box_w), xf, col, None, &p);
                }
            }
        }
    }

    // 3. Member outlines (single-select shape contour & multi-select member outlines, opacity 1 setara gizmo)
    if style.member_outline_rgba[3] > 0 && !overlay.member_outlines.is_empty() {
        let col = rgba(style.member_outline_rgba);
        let w = style.selection_stroke_width as f64;
        let path_st = Stroke::new(w).with_caps(Cap::Round).with_join(Join::Round);
        let box_st = Stroke::new(w);
        let is_multi = overlay.member_outlines.len() > 1;
        for mo in &overlay.member_outlines {
            if !mo.paths.is_empty() {
                for mp in &mo.paths {
                    if mp.points.len() >= 2 {
                        let p = poly_path(&mp.points, mp.closed);
                        scene.stroke(&path_st, xf, col, None, &p);
                    }
                }
            } else if is_multi {
                let p = box_path(&mo.bounds);
                scene.stroke(&box_st, xf, col, None, &p);
            }
        }
    }

    // 4. Smart guides & angle snap guides (T-caps & crisp hairlines)
    for g in &overlay.guides {
        let (col, dash, halo): (Color, Option<&[f64]>, bool) = match g.kind {
            GuideKind::SceneCenter | GuideKind::ObjectCenter | GuideKind::AngleSnap => {
                (rgba(style.guide_primary_rgba), None, true)
            }
            GuideKind::SceneEdge | GuideKind::ObjectEdge => {
                (rgba(style.guide_secondary_rgba), Some(&[4.0, 3.0]), true)
            }
            GuideKind::EqualSpacing => (rgba(style.guide_primary_rgba), Some(&[2.0, 2.0]), true),
            GuideKind::EqualSize => (rgba(style.guide_primary_rgba), Some(&[3.0, 2.0]), true),
            GuideKind::SafeArea => (
                Color::from_rgba8(161, 161, 170, 140),
                Some(&[6.0, 4.0]),
                false,
            ),
            GuideKind::Grid => (Color::from_rgba8(113, 113, 122, 82), None, false),
        };

        let is_vert = (g.from.x - g.to.x).abs() < 0.25;
        let is_horiz = (g.from.y - g.to.y).abs() < 0.25;
        let x1 = if is_vert { snap_half(g.from.x) } else { g.from.x as f64 };
        let y1 = if is_horiz { snap_half(g.from.y) } else { g.from.y as f64 };
        let x2 = if is_vert { snap_half(g.to.x) } else { g.to.x as f64 };
        let y2 = if is_horiz { snap_half(g.to.y) } else { g.to.y as f64 };
        let line = Line::new((x1, y1), (x2, y2));

        if halo {
            scene.stroke(&Stroke::new(2.25), xf, rgba(style.guide_halo_rgba), None, &line);
        }
        let mut st = Stroke::new(1.0);
        if let Some(d) = dash {
            st = st.with_dashes(0.0, d);
        }
        scene.stroke(&st, xf, col, None, &line);

        if matches!(g.kind, GuideKind::EqualSpacing | GuideKind::EqualSize) {
            let dx = x2 - x1;
            let dy = y2 - y1;
            let len = dx.hypot(dy);
            if len > 1.0 {
                let nx = (-dy / len) * 4.5;
                let ny = (dx / len) * 4.5;
                let cap1 = Line::new((x1 - nx, y1 - ny), (x1 + nx, y1 + ny));
                let cap2 = Line::new((x2 - nx, y2 - ny), (x2 + nx, y2 + ny));
                let halo_col = Color::from_rgba8(9, 9, 11, 128);
                scene.stroke(&Stroke::new(2.25), xf, halo_col, None, &cap1);
                scene.stroke(&Stroke::new(2.25), xf, halo_col, None, &cap2);
                scene.stroke(&Stroke::new(1.1), xf, col, None, &cap1);
                scene.stroke(&Stroke::new(1.1), xf, col, None, &cap2);
            }
        }
    }

    // 5. Marquee selection rect
    if let Some(mr) = overlay.marquee_rect {
        let mw = (mr.max_x - mr.min_x).max(0.0) as f64;
        let mh = (mr.max_y - mr.min_y).max(0.0) as f64;
        let fill_rect = Rect::from_origin_size((mr.min_x as f64, mr.min_y as f64), (mw, mh));
        scene.fill(Fill::NonZero, xf, rgba(style.marquee_fill_rgba), None, &fill_rect);
        let stroke_rect = Rect::from_origin_size(
            (snap_half(mr.min_x), snap_half(mr.min_y)),
            (mw.round(), mh.round()),
        );
        scene.stroke(
            &Stroke::new(1.0),
            xf,
            rgba(style.marquee_stroke_rgba),
            None,
            &stroke_rect,
        );
    }

    // 6. Text on Path curve guides
    for pg in &overlay.path_guides {
        if pg.points.len() < 2 {
            continue;
        }
        let p = poly_path(&pg.points, pg.closed);
        let halo_st = Stroke::new(2.5).with_caps(Cap::Round).with_join(Join::Round);
        scene.stroke(&halo_st, xf, Color::from_rgba8(9, 9, 11, 140), None, &p);
        let main_st = Stroke::new(1.25)
            .with_caps(Cap::Round)
            .with_join(Join::Round)
            .with_dashes(0.0, [4.0, 3.0]);
        scene.stroke(&main_st, xf, Color::from_rgba8(250, 250, 250, 224), None, &p);
    }

    // 7. Selection OBB double hairline
    let sel_rot_rad = overlay
        .selection_box
        .as_ref()
        .map(|b| (b.rotation_deg as f64).to_radians())
        .unwrap_or(0.0);

    if let Some(sb) = &overlay.selection_box {
        let p = box_path(sb);
        let halo_w = (style.selection_stroke_width * 2.0) as f64;
        let box_col = if sb.script_controlled {
            rgba(style.script_accent_rgba)
        } else {
            rgba(style.selection_box_rgba)
        };
        scene.stroke(
            &Stroke::new(halo_w),
            xf,
            rgba(style.selection_halo_rgba),
            None,
            &p,
        );
        scene.stroke(
            &Stroke::new(style.selection_stroke_width as f64),
            xf,
            box_col,
            None,
            &p,
        );
    }

    // 8. Gizmo handles (skipped when rendered via analytical SDF shader in SurfacePresenter)
    if include_handles {
    for h in &overlay.handles {
        let hx = h.screen_pos.x as f64;
        let hy = h.screen_pos.y as f64;
        let sh_xf = xf * Affine::translate((hx, hy + 1.0));
        let local_xf = xf * Affine::translate((hx, hy));
        let h_fill = if h.script_controlled {
            rgba(style.script_accent_rgba)
        } else {
            rgba(style.handle_fill_rgba)
        };

        match h.kind {
            GizmoHandleKind::Pivot => {
                let outer = Circle::new((0.0, 0.0), 5.0);
                let inner = Circle::new((0.0, 0.0), 1.8);
                scene.stroke(&Stroke::new(2.5), sh_xf, rgba(style.handle_shadow_rgba), None, &outer);
                scene.stroke(&Stroke::new(1.5), local_xf, h_fill, None, &outer);
                scene.fill(Fill::NonZero, local_xf, h_fill, None, &inner);
            }
            GizmoHandleKind::Rotate => {
                let disc = Circle::new((0.0, 0.0), 12.0);
                let rot_stroke = if h.script_controlled {
                    rgba(style.script_accent_rgba)
                } else {
                    rgba(style.rotate_stroke_rgba)
                };
                if style.rotate_fill_rgba[3] > 0 {
                    scene.fill(Fill::NonZero, sh_xf, rgba(style.handle_shadow_rgba), None, &disc);
                    scene.fill(Fill::NonZero, local_xf, rgba(style.rotate_fill_rgba), None, &disc);
                } else {
                    scene.stroke(&Stroke::new(2.0), sh_xf, rgba(style.handle_shadow_rgba), None, &disc);
                }
                scene.stroke(&Stroke::new(1.0), local_xf, rot_stroke, None, &disc);

                let icon_st = Stroke::new(1.4).with_caps(Cap::Round).with_join(Join::Round);
                let icon_col = if h.script_controlled {
                    rgba(style.script_accent_rgba)
                } else {
                    rgba(style.rotate_icon_rgba)
                };
                let arc = Arc {
                    center: Point::ZERO,
                    radii: KVec2::new(4.8, 4.8),
                    start_angle: -std::f64::consts::PI * 0.85,
                    sweep_angle: std::f64::consts::PI * 1.53,
                    x_rotation: 0.0,
                };
                scene.stroke(&icon_st, local_xf, icon_col, None, &arc);
                let mut arrow = BezPath::new();
                arrow.move_to((-4.5, -5.0));
                arrow.line_to((-4.5, -1.5));
                arrow.line_to((-1.0, -1.5));
                scene.stroke(&icon_st, local_xf, icon_col, None, &arrow);
            }
            GizmoHandleKind::North
            | GizmoHandleKind::South
            | GizmoHandleKind::East
            | GizmoHandleKind::West => {
                let vertical = matches!(h.kind, GizmoHandleKind::East | GizmoHandleKind::West);
                let rw = if vertical {
                    style.edge_handle_thickness as f64
                } else {
                    style.edge_handle_length as f64
                };
                let rh = if vertical {
                    style.edge_handle_length as f64
                } else {
                    style.edge_handle_thickness as f64
                };
                let rr = RoundedRect::new(-rw * 0.5, -rh * 0.5, rw * 0.5, rh * 0.5, 2.5);
                let rot_xf = local_xf * Affine::rotate(sel_rot_rad);
                let sh_rot_xf = sh_xf * Affine::rotate(sel_rot_rad);
                scene.fill(Fill::NonZero, sh_rot_xf, rgba(style.handle_shadow_rgba), None, &rr);
                scene.fill(Fill::NonZero, rot_xf, h_fill, None, &rr);
                scene.stroke(&Stroke::new(1.0), rot_xf, rgba(style.handle_stroke_rgba), None, &rr);
            }
            _ => {
                let r = style.corner_handle_radius as f64;
                match style.corner_handle_shape {
                    HandleShape::Circle => {
                        let c = Circle::new((0.0, 0.0), r);
                        scene.fill(Fill::NonZero, sh_xf, rgba(style.handle_shadow_rgba), None, &c);
                        scene.fill(Fill::NonZero, local_xf, h_fill, None, &c);
                        scene.stroke(&Stroke::new(1.0), local_xf, rgba(style.handle_stroke_rgba), None, &c);
                    }
                    HandleShape::Square => {
                        let sq = Rect::new(-r, -r, r, r);
                        let rot_xf = local_xf * Affine::rotate(sel_rot_rad);
                        let sh_rot_xf = sh_xf * Affine::rotate(sel_rot_rad);
                        scene.fill(Fill::NonZero, sh_rot_xf, rgba(style.handle_shadow_rgba), None, &sq);
                        scene.fill(Fill::NonZero, rot_xf, h_fill, None, &sq);
                        scene.stroke(&Stroke::new(1.0), rot_xf, rgba(style.handle_stroke_rgba), None, &sq);
                    }
                    HandleShape::RoundedSquare => {
                        let sq = RoundedRect::new(-r, -r, r, r, 2.0);
                        let rot_xf = local_xf * Affine::rotate(sel_rot_rad);
                        let sh_rot_xf = sh_xf * Affine::rotate(sel_rot_rad);
                        scene.fill(Fill::NonZero, sh_rot_xf, rgba(style.handle_shadow_rgba), None, &sq);
                        scene.fill(Fill::NonZero, rot_xf, h_fill, None, &sq);
                        scene.stroke(&Stroke::new(1.0), rot_xf, rgba(style.handle_stroke_rgba), None, &sq);
                    }
                }
            }
        }
    }

    }

    // 9. Vector Edit Mode overlay
    if let Some(ve) = &overlay.vector_edit {
        // 9a0. Planar Regions
        for reg in &ve.regions {
            if reg.polygon.len() < 3 {
                continue;
            }
            let p = poly_path(&reg.polygon, true);
            if reg.hovered {
                let fill_a = if reg.filled { 46 } else { 26 };
                scene.fill(Fill::NonZero, xf, Color::from_rgba8(255, 255, 255, fill_a), None, &p);
                scene.stroke(&Stroke::new(1.5), xf, Color::from_rgba8(255, 255, 255, 230), None, &p);
            } else if !reg.filled {
                let st = Stroke::new(1.0).with_dashes(0.0, [3.0, 3.0]);
                scene.stroke(&st, xf, Color::from_rgba8(161, 161, 170, 115), None, &p);
            }
        }

        // 9a. Segments
        for seg in &ve.segments {
            let mut p = BezPath::new();
            p.move_to((seg.p0.x as f64, seg.p0.y as f64));
            p.curve_to(
                (seg.c1.x as f64, seg.c1.y as f64),
                (seg.c2.x as f64, seg.c2.y as f64),
                (seg.p3.x as f64, seg.p3.y as f64),
            );
            scene.stroke(
                &Stroke::new(if seg.hovered { 4.5 } else { 3.0 }),
                xf,
                Color::from_rgba8(9, 9, 11, 192),
                None,
                &p,
            );
            scene.stroke(
                &Stroke::new(if seg.hovered { 2.2 } else { 1.35 }),
                xf,
                if seg.hovered {
                    Color::from_rgba8(255, 255, 255, 255)
                } else {
                    Color::from_rgba8(244, 244, 245, 230)
                },
                None,
                &p,
            );
        }

        // 9a2. Lasso freehand selection polygon
        if ve.lasso_polygon.len() >= 2 {
            let p = poly_path(&ve.lasso_polygon, true);
            scene.fill(Fill::NonZero, xf, Color::from_rgba8(255, 255, 255, 20), None, &p);
            let st = Stroke::new(1.25).with_dashes(0.0, [4.0, 3.0]);
            scene.stroke(&st, xf, Color::from_rgba8(250, 250, 250, 230), None, &p);
        }

        // 9a3. Shape Builder merge drag trail (in vector edit)
        if ve.shape_builder_trail.len() >= 2 {
            let p = poly_path(&ve.shape_builder_trail, false);
            scene.stroke(&Stroke::new(4.0), xf, Color::from_rgba8(9, 9, 11, 178), None, &p);
            let st = Stroke::new(1.8).with_dashes(0.0, [5.0, 3.0]);
            scene.stroke(&st, xf, Color::from_rgba8(255, 255, 255, 255), None, &p);
        }

        // 9a4. Variable Width profile handles
        for wh in &ve.width_handles {
            let line = Line::new(
                (wh.left_pos.x as f64, wh.left_pos.y as f64),
                (wh.right_pos.x as f64, wh.right_pos.y as f64),
            );
            scene.stroke(&Stroke::new(1.4), xf, Color::from_rgba8(250, 250, 250, 230), None, &line);
            for pt in [wh.left_pos, wh.right_pos] {
                let c = Circle::new((pt.x as f64, pt.y as f64), 4.0);
                scene.fill(Fill::NonZero, xf, Color::from_rgba8(255, 255, 255, 255), None, &c);
                scene.stroke(&Stroke::new(1.3), xf, Color::from_rgba8(24, 24, 27, 255), None, &c);
            }
            let cc = Circle::new((wh.center_pos.x as f64, wh.center_pos.y as f64), 3.0);
            scene.fill(Fill::NonZero, xf, Color::from_rgba8(24, 24, 27, 255), None, &cc);
            scene.stroke(&Stroke::new(1.3), xf, Color::from_rgba8(255, 255, 255, 255), None, &cc);
        }

        // 9b. Pen rubber-band preview
        if let Some(pp) = &ve.pen_preview {
            let mut p = BezPath::new();
            p.move_to((pp.p0.x as f64, pp.p0.y as f64));
            p.curve_to(
                (pp.c1.x as f64, pp.c1.y as f64),
                (pp.c2.x as f64, pp.c2.y as f64),
                (pp.p3.x as f64, pp.p3.y as f64),
            );
            let st = Stroke::new(1.25).with_dashes(0.0, [4.0, 4.0]);
            scene.stroke(&st, xf, Color::from_rgba8(250, 250, 250, 217), None, &p);
        }

        // 9c. Bezier tangent handle stems & diamond grips
        for h in &ve.handles {
            let stem = Line::new(
                (h.anchor_pos.x as f64, h.anchor_pos.y as f64),
                (h.handle_pos.x as f64, h.handle_pos.y as f64),
            );
            scene.stroke(&Stroke::new(1.0).with_caps(Cap::Round), xf, Color::from_rgba8(212, 212, 216, 192), None, &stem);

            let r = if h.hovered { 4.5 } else { 3.6 };
            let sq = Rect::new(-r, -r, r, r);
            let d_xf = xf
                * Affine::translate((h.handle_pos.x as f64, h.handle_pos.y as f64))
                * Affine::rotate(std::f64::consts::FRAC_PI_4);
            let fill = if h.hovered {
                Color::from_rgba8(255, 255, 255, 255)
            } else {
                Color::from_rgba8(24, 24, 27, 255)
            };
            scene.fill(Fill::NonZero, d_xf, fill, None, &sq);
            scene.stroke(&Stroke::new(1.35), d_xf, Color::from_rgba8(255, 255, 255, 255), None, &sq);
        }

        // 9d. Anchor vertices
        for v in &ve.vertices {
            let radius = if v.hovered {
                5.5
            } else if v.selected {
                5.0
            } else {
                4.2
            };
            let cx = v.screen_pos.x as f64;
            let cy = v.screen_pos.y as f64;
            let sh = Circle::new((cx, cy + 1.0), radius);
            scene.fill(Fill::NonZero, xf, rgba(style.handle_shadow_rgba), None, &sh);
            let c = Circle::new((cx, cy), radius);
            if v.selected {
                scene.fill(Fill::NonZero, xf, Color::from_rgba8(24, 24, 27, 255), None, &c);
                scene.stroke(&Stroke::new(2.0), xf, Color::from_rgba8(255, 255, 255, 255), None, &c);
            } else {
                scene.fill(Fill::NonZero, xf, Color::from_rgba8(255, 255, 255, 255), None, &c);
                scene.stroke(&Stroke::new(1.4), xf, Color::from_rgba8(24, 24, 27, 255), None, &c);
            }
        }
    }

    // 10. Multi-Layer Interactive Shape Builder overlay
    if let Some(sb) = &overlay.shape_builder {
        for reg in &sb.regions {
            if reg.polygon.len() < 3 {
                continue;
            }
            let p = poly_path(&reg.polygon, true);
            let fill_col = if reg.in_drag {
                if sb.is_erase_mode {
                    Color::from_rgba8(239, 68, 68, 82)
                } else {
                    Color::from_rgba8(255, 255, 255, 87)
                }
            } else if reg.hovered {
                if sb.is_erase_mode {
                    Color::from_rgba8(239, 68, 68, 61)
                } else {
                    Color::from_rgba8(255, 255, 255, 56)
                }
            } else {
                Color::from_rgba8(255, 255, 255, 15)
            };
            scene.fill(Fill::NonZero, xf, fill_col, None, &p);

            let stroke_col = if reg.in_drag || reg.hovered {
                if sb.is_erase_mode {
                    rgba(style.erase_accent_rgba)
                } else {
                    Color::from_rgba8(255, 255, 255, 242)
                }
            } else {
                Color::from_rgba8(212, 212, 216, 115)
            };
            let st = Stroke::new(if reg.in_drag || reg.hovered { 1.5 } else { 1.0 })
                .with_dashes(0.0, [4.0, 3.0]);
            scene.stroke(&st, xf, stroke_col, None, &p);
        }

        if sb.drag_trail.len() >= 2 {
            let p = poly_path(&sb.drag_trail, false);
            scene.stroke(&Stroke::new(4.0), xf, Color::from_rgba8(9, 9, 11, 192), None, &p);
            let st = Stroke::new(1.8).with_dashes(0.0, [5.0, 3.0]);
            let col = if sb.is_erase_mode {
                rgba(style.erase_accent_rgba)
            } else {
                Color::from_rgba8(255, 255, 255, 255)
            };
            scene.stroke(&st, xf, col, None, &p);
        }
    }

    // 9. Interactive Crop Edit overlay
    if let Some(ref ce) = overlay.crop_edit {
        let fc = &ce.full_corners;
        let cc = &ce.crop_corners;

        // 9a. Dimmed outside region (EvenOdd between full frame & active crop window)
        let mut dim_path = BezPath::new();
        dim_path.move_to(Point::new(fc[0].x as f64, fc[0].y as f64));
        for p in &fc[1..] {
            dim_path.line_to(Point::new(p.x as f64, p.y as f64));
        }
        dim_path.close_path();
        dim_path.move_to(Point::new(cc[0].x as f64, cc[0].y as f64));
        for p in &cc[1..] {
            dim_path.line_to(Point::new(p.x as f64, p.y as f64));
        }
        dim_path.close_path();
        scene.fill(Fill::EvenOdd, xf, Color::from_rgba8(9, 9, 11, 152), None, &dim_path);

        // 9b. Subtle dashed outline of full original uncropped frame
        let full_path = poly_path(fc, true);
        let full_st = Stroke::new(1.0).with_dashes(0.0, [4.0, 4.0]);
        scene.stroke(&full_st, xf, Color::from_rgba8(255, 255, 255, 96), None, &full_path);

        // 9c. Rule-of-thirds grid inside active crop window
        let lerp_pt = |a: rona_core::Vec2, b: rona_core::Vec2, t: f32| -> Point {
            Point::new((a.x + (b.x - a.x) * t) as f64, (a.y + (b.y - a.y) * t) as f64)
        };
        let grid_col = if ce.is_dragging {
            Color::from_rgba8(255, 255, 255, 115)
        } else {
            Color::from_rgba8(255, 255, 255, 68)
        };
        let grid_st = Stroke::new(0.75);
        for &t in &[1.0_f32 / 3.0, 2.0_f32 / 3.0] {
            let vline = Line::new(lerp_pt(cc[0], cc[1], t), lerp_pt(cc[3], cc[2], t));
            let hline = Line::new(lerp_pt(cc[0], cc[3], t), lerp_pt(cc[1], cc[2], t));
            scene.stroke(&grid_st, xf, grid_col, None, &vline);
            scene.stroke(&grid_st, xf, grid_col, None, &hline);
        }

        // 9d. Crisp active crop border with subtle dark halo
        let crop_path = poly_path(cc, true);
        scene.stroke(&Stroke::new(3.0), xf, Color::from_rgba8(9, 9, 11, 140), None, &crop_path);
        scene.stroke(&Stroke::new(1.25), xf, Color::from_rgba8(255, 255, 255, 255), None, &crop_path);

        // 9e. Rotated L-bracket corner handles & centered edge pill bars
        let unit = |a: rona_core::Vec2, b: rona_core::Vec2| -> (f64, f64) {
            let dx = (b.x - a.x) as f64;
            let dy = (b.y - a.y) as f64;
            let len = dx.hypot(dy).max(1e-4);
            (dx / len, dy / len)
        };
        let ux = unit(cc[0], cc[1]);
        let uy = unit(cc[0], cc[3]);
        let arm = 14.0_f64;
        let edge_half = 11.0_f64;

        for h in &ce.handles {
            let p = Point::new(h.screen_pos.x as f64, h.screen_pos.y as f64);
            let highlight = h.hovered || h.active;
            let halo_w = if highlight { 6.5 } else { 5.5 };
            let fg_w = if highlight { 4.0 } else { 3.25 };
            let halo_st = Stroke::new(halo_w).with_caps(Cap::Round).with_join(Join::Round);
            let fg_st = Stroke::new(fg_w).with_caps(Cap::Round).with_join(Join::Round);
            let halo_col = Color::from_rgba8(9, 9, 11, 200);
            let fg_col = Color::from_rgba8(255, 255, 255, 255);

            match h.kind {
                CropHandleKind::NorthWest
                | CropHandleKind::NorthEast
                | CropHandleKind::SouthEast
                | CropHandleKind::SouthWest => {
                    let (sx, sy) = match h.kind {
                        CropHandleKind::NorthWest => (1.0, 1.0),
                        CropHandleKind::NorthEast => (-1.0, 1.0),
                        CropHandleKind::SouthEast => (-1.0, -1.0),
                        _ => (1.0, -1.0),
                    };
                    let mut bp = BezPath::new();
                    bp.move_to(Point::new(p.x + ux.0 * sx * arm, p.y + ux.1 * sx * arm));
                    bp.line_to(p);
                    bp.line_to(Point::new(p.x + uy.0 * sy * arm, p.y + uy.1 * sy * arm));
                    scene.stroke(&halo_st, xf, halo_col, None, &bp);
                    scene.stroke(&fg_st, xf, fg_col, None, &bp);
                }
                CropHandleKind::North | CropHandleKind::South => {
                    let ln = Line::new(
                        Point::new(p.x - ux.0 * edge_half, p.y - ux.1 * edge_half),
                        Point::new(p.x + ux.0 * edge_half, p.y + ux.1 * edge_half),
                    );
                    scene.stroke(&halo_st, xf, halo_col, None, &ln);
                    scene.stroke(&fg_st, xf, fg_col, None, &ln);
                }
                CropHandleKind::East | CropHandleKind::West => {
                    let ln = Line::new(
                        Point::new(p.x - uy.0 * edge_half, p.y - uy.1 * edge_half),
                        Point::new(p.x + uy.0 * edge_half, p.y + uy.1 * edge_half),
                    );
                    scene.stroke(&halo_st, xf, halo_col, None, &ln);
                    scene.stroke(&fg_st, xf, fg_col, None, &ln);
                }
                CropHandleKind::Inside => {}
            }
        }
    }

    scene
}

#[cfg(test)]
mod tests {
    use super::*;
    use rona_core::{Rect2D, Vec2};
    use crate::gizmo::{CursorHint, GizmoHandle};
    use crate::snap::GuideLine;

    #[test]
    fn gizmo_style_roundtrips_json_and_builds_vello_scene() {
        let style = GizmoStyle {
            corner_handle_shape: HandleShape::RoundedSquare,
            selection_box_rgba: [59, 130, 246, 255],
            ..GizmoStyle::default()
        };
        let json = serde_json::to_string(&style).unwrap();
        let parsed: GizmoStyle = serde_json::from_str(&json).unwrap();
        assert_eq!(parsed, style);

        let overlay = OverlayFrame {
            scene_rect: Rect2D::new(40.0, 20.0, 840.0, 470.0),
            selection_box: Some(OverlayBox {
                node_id: None,
                screen_rect: Rect2D::new(100.0, 100.0, 300.0, 220.0),
                corners: [
                    Vec2::new(100.0, 100.0),
                    Vec2::new(300.0, 100.0),
                    Vec2::new(300.0, 220.0),
                    Vec2::new(100.0, 220.0),
                ],
                rotation_deg: 15.0,
                script_controlled: false,
            }),
            handles: vec![
                GizmoHandle {
                    kind: GizmoHandleKind::NorthWest,
                    screen_pos: Vec2::new(100.0, 100.0),
                    cursor: CursorHint::ResizeNwSe,
                    script_controlled: false,
                    script_locked: false,
                },
                GizmoHandle {
                    kind: GizmoHandleKind::North,
                    screen_pos: Vec2::new(200.0, 100.0),
                    cursor: CursorHint::ResizeNs,
                    script_controlled: false,
                    script_locked: false,
                },
                GizmoHandle {
                    kind: GizmoHandleKind::Rotate,
                    screen_pos: Vec2::new(200.0, 70.0),
                    cursor: CursorHint::Rotate,
                    script_controlled: false,
                    script_locked: false,
                },
                GizmoHandle {
                    kind: GizmoHandleKind::Pivot,
                    screen_pos: Vec2::new(200.0, 160.0),
                    cursor: CursorHint::Move,
                    script_controlled: false,
                    script_locked: false,
                },
            ],
            guides: vec![GuideLine {
                from: Vec2::new(200.0, 20.0),
                to: Vec2::new(200.0, 470.0),
                kind: GuideKind::SceneCenter,
                label: None,
            }],
            marquee_rect: Some(Rect2D::new(50.0, 50.0, 150.0, 150.0)),
            ..Default::default()
        };

        let scene = build_overlay_vello_scene(&overlay, 2.0, &parsed);
        assert!(!scene.encoding().is_empty(), "Vello overlay scene must contain encoded draw ops");
    }
}
