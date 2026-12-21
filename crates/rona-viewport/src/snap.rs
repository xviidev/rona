//! Mesin magnet (*snapping*) dan *smart guides* untuk perataan objek presisi
//! (tepi/tengah Scene, *safe area*, tepi/tengah objek lain, *equal spacing*, dan sudut rotasi).

use rona_core::{Rect2D, Vec2};
use serde::{Deserialize, Serialize};

/// Konfigurasi perilaku magnet & garis petunjuk.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct SnapConfig {
    pub enabled: bool,
    /// Ambang tarikan magnet dalam piksel layar logis (otomatis diskalakan oleh `camera.zoom`).
    pub threshold_px: f32,
    pub snap_scene_edges: bool,
    pub snap_scene_center: bool,
    pub snap_objects: bool,
    pub snap_equal_spacing: bool,
    /// Margin *safe area* proporsional terhadap ukuran Scene (mis. `Some(0.05)` = 5% dari tepi).
    pub safe_area_ratio: Option<f32>,
    /// Ambang magnet halus untuk sudut kelipatan `45°` (`0°, 45°, 90°, ..., 315°`) dalam derajat.
    pub angle_magnet_deg: f32,
    /// Langkah sudut saat intent `constrain` aktif (default `15.0°`).
    pub angle_step_deg: f32,
    /// Interval grid kustom (px dunia) untuk snap ke grid (mis. `Some(16.0)` atau `Some(32.0)`).
    #[serde(default)]
    pub grid_step_px: Option<f32>,
}

impl Default for SnapConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            threshold_px: 5.5,
            snap_scene_edges: true,
            snap_scene_center: true,
            snap_objects: true,
            snap_equal_spacing: true,
            safe_area_ratio: None,
            angle_magnet_deg: 3.5,
            angle_step_deg: 15.0,
            grid_step_px: None,
        }
    }
}

/// Jenis garis petunjuk agar UI host bisa memberi warna berbeda (mis. magenta untuk center, cyan untuk spacing).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GuideKind {
    SceneEdge,
    SceneCenter,
    SafeArea,
    ObjectEdge,
    ObjectCenter,
    EqualSpacing,
    EqualSize,
    AngleSnap,
    Grid,
}

/// Satu garis petunjuk di koordinat dunia `Scene` (dikonversi ke koordinat layar di `OverlayFrame`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GuideLine {
    pub from: Vec2,
    pub to: Vec2,
    pub kind: GuideKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
}

/// Hasil perhitungan magnet saat menggeser sebuah bounding box.
#[derive(Debug, Clone, PartialEq)]
pub struct SnapResult {
    /// Koreksi `(dx, dy)` dalam koordinat dunia yang harus ditambahkan ke posisi target.
    pub adjustment: Vec2,
    /// Garis petunjuk aktif dalam koordinat dunia.
    pub guides: Vec<GuideLine>,
}

/// Sisi kotak seleksi mana yang sedang digerakkan saat resize melalui gizmo.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ResizeSnapAxes {
    pub left: bool,
    pub right: bool,
    pub top: bool,
    pub bottom: bool,
    pub from_center: bool,
}

/// Hasil perhitungan magnet saat mengubah ukuran (resize) melalui gizmo.
#[derive(Debug, Clone, PartialEq)]
pub struct ResizeSnapResult {
    pub rect: Rect2D,
    pub snapped_x: bool,
    pub snapped_y: bool,
    pub guides: Vec<GuideLine>,
}

/// Mesin magnet *stateless* yang dapat dipakai ulang oleh `GizmoController` maupun host.
#[derive(Debug, Clone, Default)]
pub struct SnapEngine {
    pub config: SnapConfig,
}

impl SnapEngine {
    pub fn new(config: SnapConfig) -> Self {
        Self { config }
    }

    /// Menghitung tarikan magnet untuk `moving_rect` (posisi kandidat setelah drag) terhadap
    /// kotak `Scene` dan daftar `other_rects` (sibling/objek lain yang tidak sedang dipilih).
    ///
    /// Aturan desain ala Illustrator/Figma:
    /// - Edge hanya cocok dengan Edge, Center hanya cocok dengan Center (membuang noise Center↔Edge).
    /// - Prioritas kedekatan tetangga saat tie-break; garis alignment hanya merentang antar objek terkait.
    /// - Equal Spacing penuh 3+ objek untuk Horizontal maupun Vertikal (posisi tengah, ujung kanan/bawah, ujung kiri/atas).
    pub fn snap_move(
        &self,
        moving_rect: Rect2D,
        scene_size: (u32, u32),
        other_rects: &[Rect2D],
        zoom: f32,
        bypass: bool,
    ) -> SnapResult {
        if !self.config.enabled || bypass {
            return SnapResult {
                adjustment: Vec2::ZERO,
                guides: Vec::new(),
            };
        }

        let thresh = self.config.threshold_px / zoom.max(1e-4);
        let sw = scene_size.0.max(1) as f32;
        let sh = scene_size.1.max(1) as f32;

        let mv_cx = (moving_rect.min_x + moving_rect.max_x) * 0.5;
        let mv_cy = (moving_rect.min_y + moving_rect.max_y) * 0.5;

        // (target_coord, kind, span_start, span_end, is_center_only, perp_dist)
        let mut x_targets: Vec<(f32, GuideKind, f32, f32, bool, f32)> = Vec::new();
        let mut y_targets: Vec<(f32, GuideKind, f32, f32, bool, f32)> = Vec::new();

        if self.config.snap_scene_edges {
            x_targets.push((0.0, GuideKind::SceneEdge, 0.0, sh, false, 0.0));
            x_targets.push((sw, GuideKind::SceneEdge, 0.0, sh, false, 0.0));
            y_targets.push((0.0, GuideKind::SceneEdge, 0.0, sw, false, 0.0));
            y_targets.push((sh, GuideKind::SceneEdge, 0.0, sw, false, 0.0));
        }
        if self.config.snap_scene_center {
            x_targets.push((sw * 0.5, GuideKind::SceneCenter, 0.0, sh, true, 0.0));
            y_targets.push((sh * 0.5, GuideKind::SceneCenter, 0.0, sw, true, 0.0));
        }
        if let Some(ratio) = self.config.safe_area_ratio {
            let r = ratio.clamp(0.01, 0.4);
            let sx = sw * r;
            let sy = sh * r;
            x_targets.push((sx, GuideKind::SafeArea, sy, sh - sy, false, 0.0));
            x_targets.push((sw - sx, GuideKind::SafeArea, sy, sh - sy, false, 0.0));
            y_targets.push((sy, GuideKind::SafeArea, sx, sw - sx, false, 0.0));
            y_targets.push((sh - sy, GuideKind::SafeArea, sx, sw - sx, false, 0.0));
        }
        if self.config.snap_objects {
            for r in other_rects {
                let ocx = (r.min_x + r.max_x) * 0.5;
                let ocy = (r.min_y + r.max_y) * 0.5;
                let y0 = r.min_y.min(moving_rect.min_y);
                let y1 = r.max_y.max(moving_rect.max_y);
                let x0 = r.min_x.min(moving_rect.min_x);
                let x1 = r.max_x.max(moving_rect.max_x);
                let perp_y = (ocy - mv_cy).abs();
                let perp_x = (ocx - mv_cx).abs();
                x_targets.push((r.min_x, GuideKind::ObjectEdge, y0, y1, false, perp_y));
                x_targets.push((r.max_x, GuideKind::ObjectEdge, y0, y1, false, perp_y));
                x_targets.push((ocx, GuideKind::ObjectCenter, y0, y1, true, perp_y));
                y_targets.push((r.min_y, GuideKind::ObjectEdge, x0, x1, false, perp_x));
                y_targets.push((r.max_y, GuideKind::ObjectEdge, x0, x1, false, perp_x));
                y_targets.push((ocy, GuideKind::ObjectCenter, x0, x1, true, perp_x));
            }
        }

        // Edge cocok dengan Edge, Center cocok dengan Center (membuang noise Center↔Edge)
        let mut best_dx: Option<(f32, f32, GuideLine)> = None; // (diff, score, guide)
        for &(tx, kind, y0, y1, is_center, perp_dist) in &x_targets {
            let cands: &[f32] = if is_center {
                &[mv_cx]
            } else {
                &[moving_rect.min_x, moving_rect.max_x]
            };
            for &cand in cands {
                let diff = tx - cand;
                if diff.abs() <= thresh {
                    let score = diff.abs() + perp_dist * 0.0005;
                    if best_dx.as_ref().is_none_or(|(_, bs, _)| score < *bs) {
                        best_dx = Some((
                            diff,
                            score,
                            GuideLine {
                                from: Vec2::new(tx, y0),
                                to: Vec2::new(tx, y1),
                                kind,
                                label: None,
                            },
                        ));
                    }
                }
            }
        }

        let mut best_dy: Option<(f32, f32, GuideLine)> = None;
        for &(ty, kind, x0, x1, is_center, perp_dist) in &y_targets {
            let cands: &[f32] = if is_center {
                &[mv_cy]
            } else {
                &[moving_rect.min_y, moving_rect.max_y]
            };
            for &cand in cands {
                let diff = ty - cand;
                if diff.abs() <= thresh {
                    let score = diff.abs() + perp_dist * 0.0005;
                    if best_dy.as_ref().is_none_or(|(_, bs, _)| score < *bs) {
                        best_dy = Some((
                            diff,
                            score,
                            GuideLine {
                                from: Vec2::new(x0, ty),
                                to: Vec2::new(x1, ty),
                                kind,
                                label: None,
                            },
                        ));
                    }
                }
            }
        }

        // Equal Spacing 3+ objek (Horizontal & Vertikal — tengah, ujung kanan/bawah, ujung kiri/atas).
        // Diprioritaskan di atas ObjectEdge/ObjectCenter agar jarak seragam antar 3 objek selalu mudah ditangkap.
        let mut eq_x: Option<(f32, Vec<GuideLine>)> = None;
        let mut eq_y: Option<(f32, Vec<GuideLine>)> = None;
        if self.config.snap_equal_spacing && other_rects.len() >= 2 {
            let allow_eq_x = best_dx
                .as_ref()
                .is_none_or(|(_, _, g)| !matches!(g.kind, GuideKind::SceneCenter | GuideKind::SceneEdge));
            if allow_eq_x {
                eq_x = detect_horizontal_equal_spacing(moving_rect, other_rects, thresh);
            }
            let allow_eq_y = best_dy
                .as_ref()
                .is_none_or(|(_, _, g)| !matches!(g.kind, GuideKind::SceneCenter | GuideKind::SceneEdge));
            if allow_eq_y {
                eq_y = detect_vertical_equal_spacing(moving_rect, other_rects, thresh);
            }
        }

        // Snap ke grid kustom bila diaktifkan dan belum tertarik objek/scene/equal-spacing
        if let Some(step) = self.config.grid_step_px.filter(|v| v.is_finite() && *v >= 1.0) {
            if best_dx.is_none() && eq_x.is_none() {
                let gx = (moving_rect.min_x / step).round() * step;
                let diff = gx - moving_rect.min_x;
                if diff.abs() <= thresh {
                    best_dx = Some((
                        diff,
                        diff.abs(),
                        GuideLine {
                            from: Vec2::new(gx, 0.0),
                            to: Vec2::new(gx, sh),
                            kind: GuideKind::Grid,
                            label: None,
                        },
                    ));
                }
            }
            if best_dy.is_none() && eq_y.is_none() {
                let gy = (moving_rect.min_y / step).round() * step;
                let diff = gy - moving_rect.min_y;
                if diff.abs() <= thresh {
                    best_dy = Some((
                        diff,
                        diff.abs(),
                        GuideLine {
                            from: Vec2::new(0.0, gy),
                            to: Vec2::new(sw, gy),
                            kind: GuideKind::Grid,
                            label: None,
                        },
                    ));
                }
            }
        }

        let mut guides = Vec::new();
        let mut adj_x = 0.0_f32;
        let mut adj_y = 0.0_f32;

        if let Some((dx, sp_guides)) = eq_x {
            adj_x = dx;
            guides.extend(sp_guides);
        } else if let Some((dx, _, g)) = best_dx {
            adj_x = dx;
            guides.push(g);
        }

        if let Some((dy, sp_guides)) = eq_y {
            adj_y = dy;
            guides.extend(sp_guides);
        } else if let Some((dy, _, g)) = best_dy {
            adj_y = dy;
            guides.push(g);
        }

        SnapResult {
            adjustment: Vec2::new(adj_x, adj_y),
            guides,
        }
    }

    /// Menghitung tarikan magnet saat mengubah ukuran `candidate` via gizmo:
    /// - Menyelaraskan tepi yang sedang ditarik ke tepi/tengah Scene, safe area, grid, dan tepi/tengah objek lain.
    /// - Menyelaraskan lebar atau tinggi (`EqualSize`) ketika pas dengan dimensi objek di sekitarnya.
    pub fn snap_resize(
        &self,
        candidate: Rect2D,
        axes: ResizeSnapAxes,
        scene_size: (u32, u32),
        other_rects: &[Rect2D],
        zoom: f32,
        bypass: bool,
    ) -> ResizeSnapResult {
        if !self.config.enabled || bypass || (!axes.left && !axes.right && !axes.top && !axes.bottom) {
            return ResizeSnapResult {
                rect: candidate,
                snapped_x: false,
                snapped_y: false,
                guides: Vec::new(),
            };
        }

        let thresh = self.config.threshold_px / zoom.max(1e-4);
        let sw = scene_size.0.max(1) as f32;
        let sh = scene_size.1.max(1) as f32;
        let mut rect = candidate;
        let mut guides = Vec::new();
        let mut snapped_x = false;
        let mut snapped_y = false;

        // Kumpulkan target garis vertikal (X) & horizontal (Y)
        let mut x_targets: Vec<(f32, GuideKind, f32, f32)> = Vec::new();
        let mut y_targets: Vec<(f32, GuideKind, f32, f32)> = Vec::new();

        if self.config.snap_scene_edges {
            x_targets.push((0.0, GuideKind::SceneEdge, 0.0, sh));
            x_targets.push((sw, GuideKind::SceneEdge, 0.0, sh));
            y_targets.push((0.0, GuideKind::SceneEdge, 0.0, sw));
            y_targets.push((sh, GuideKind::SceneEdge, 0.0, sw));
        }
        if self.config.snap_scene_center {
            x_targets.push((sw * 0.5, GuideKind::SceneCenter, 0.0, sh));
            y_targets.push((sh * 0.5, GuideKind::SceneCenter, 0.0, sw));
        }
        if let Some(ratio) = self.config.safe_area_ratio {
            let r = ratio.clamp(0.01, 0.4);
            let sx = sw * r;
            let sy = sh * r;
            x_targets.push((sx, GuideKind::SafeArea, sy, sh - sy));
            x_targets.push((sw - sx, GuideKind::SafeArea, sy, sh - sy));
            y_targets.push((sy, GuideKind::SafeArea, sx, sw - sx));
            y_targets.push((sh - sy, GuideKind::SafeArea, sx, sw - sx));
        }
        if self.config.snap_objects {
            for r in other_rects {
                let y0 = r.min_y.min(candidate.min_y);
                let y1 = r.max_y.max(candidate.max_y);
                let x0 = r.min_x.min(candidate.min_x);
                let x1 = r.max_x.max(candidate.max_x);
                x_targets.push((r.min_x, GuideKind::ObjectEdge, y0, y1));
                x_targets.push((r.max_x, GuideKind::ObjectEdge, y0, y1));
                y_targets.push((r.min_y, GuideKind::ObjectEdge, x0, x1));
                y_targets.push((r.max_y, GuideKind::ObjectEdge, x0, x1));
            }
        }

        // --- SUMBU X (Lebar / Tepi Kiri-Kanan) ---
        if axes.left || axes.right {
            let moving_x = if axes.right { candidate.max_x } else { candidate.min_x };
            let mut best_edge_x: Option<(f32, f32, GuideLine)> = None; // (abs_err, target_x, guide)
            for &(tx, kind, y0, y1) in &x_targets {
                let err = (tx - moving_x).abs();
                if err <= thresh && best_edge_x.as_ref().is_none_or(|(b, _, _)| err < *b) {
                    best_edge_x = Some((
                        err,
                        tx,
                        GuideLine {
                            from: Vec2::new(tx, y0),
                            to: Vec2::new(tx, y1),
                            kind,
                            label: None,
                        },
                    ));
                }
            }
            if best_edge_x.is_none() {
                if let Some(step) = self.config.grid_step_px.filter(|v| v.is_finite() && *v >= 1.0) {
                    let gx = (moving_x / step).round() * step;
                    let err = (gx - moving_x).abs();
                    if err <= thresh {
                        best_edge_x = Some((
                            err,
                            gx,
                            GuideLine {
                                from: Vec2::new(gx, 0.0),
                                to: Vec2::new(gx, sh),
                                kind: GuideKind::Grid,
                                label: None,
                            },
                        ));
                    }
                }
            }

            // Cek kecocokan lebar (Equal Width) dengan objek sekitar
            let cand_w = candidate.width();
            let mut best_eq_w: Option<(f32, Rect2D)> = None;
            if self.config.snap_objects {
                for &other in other_rects {
                    let ow = other.width();
                    if ow < 4.0 {
                        continue;
                    }
                    let err = (ow - cand_w).abs();
                    if err <= thresh * 0.8 && best_eq_w.as_ref().is_none_or(|(b, _)| err < *b) {
                        best_eq_w = Some((err, other));
                    }
                }
            }

            let use_eq_w = match (&best_edge_x, &best_eq_w) {
                (Some((e_edge, _, _)), Some((e_eq, _))) => *e_eq <= *e_edge,
                (None, Some(_)) => true,
                _ => false,
            };

            if use_eq_w {
                if let Some((_, matched)) = best_eq_w {
                    let target_w = matched.width().max(4.0);
                    if axes.from_center {
                        let cx = (candidate.min_x + candidate.max_x) * 0.5;
                        rect.min_x = cx - target_w * 0.5;
                        rect.max_x = cx + target_w * 0.5;
                    } else if axes.right {
                        rect.max_x = rect.min_x + target_w;
                    } else {
                        rect.min_x = rect.max_x - target_w;
                    }
                    snapped_x = true;
                    let lbl = Some(format!("{:.0} px", target_w.round()));
                    let cy_cur = (rect.min_y + rect.max_y) * 0.5;
                    let cy_other = (matched.min_y + matched.max_y) * 0.5;
                    guides.push(GuideLine {
                        from: Vec2::new(rect.min_x, cy_cur),
                        to: Vec2::new(rect.max_x, cy_cur),
                        kind: GuideKind::EqualSize,
                        label: lbl.clone(),
                    });
                    guides.push(GuideLine {
                        from: Vec2::new(matched.min_x, cy_other),
                        to: Vec2::new(matched.max_x, cy_other),
                        kind: GuideKind::EqualSize,
                        label: lbl,
                    });
                }
            } else if let Some((_, tx, guide)) = best_edge_x {
                if axes.from_center {
                    let cx = (candidate.min_x + candidate.max_x) * 0.5;
                    let half = (tx - cx).abs().max(2.0);
                    rect.min_x = cx - half;
                    rect.max_x = cx + half;
                    snapped_x = true;
                    guides.push(guide);
                } else if axes.right {
                    if tx - rect.min_x >= 4.0 {
                        rect.max_x = tx;
                        snapped_x = true;
                        guides.push(guide);
                    }
                } else if rect.max_x - tx >= 4.0 {
                    rect.min_x = tx;
                    snapped_x = true;
                    guides.push(guide);
                }
            }
        }

        // --- SUMBU Y (Tinggi / Tepi Atas-Bawah) ---
        if axes.top || axes.bottom {
            let moving_y = if axes.bottom { candidate.max_y } else { candidate.min_y };
            let mut best_edge_y: Option<(f32, f32, GuideLine)> = None;
            for &(ty, kind, x0, x1) in &y_targets {
                let err = (ty - moving_y).abs();
                if err <= thresh && best_edge_y.as_ref().is_none_or(|(b, _, _)| err < *b) {
                    best_edge_y = Some((
                        err,
                        ty,
                        GuideLine {
                            from: Vec2::new(x0, ty),
                            to: Vec2::new(x1, ty),
                            kind,
                            label: None,
                        },
                    ));
                }
            }
            if best_edge_y.is_none() {
                if let Some(step) = self.config.grid_step_px.filter(|v| v.is_finite() && *v >= 1.0) {
                    let gy = (moving_y / step).round() * step;
                    let err = (gy - moving_y).abs();
                    if err <= thresh {
                        best_edge_y = Some((
                            err,
                            gy,
                            GuideLine {
                                from: Vec2::new(0.0, gy),
                                to: Vec2::new(sw, gy),
                                kind: GuideKind::Grid,
                                label: None,
                            },
                        ));
                    }
                }
            }

            // Cek kecocokan tinggi (Equal Height) dengan objek sekitar
            let cand_h = candidate.height();
            let mut best_eq_h: Option<(f32, Rect2D)> = None;
            if self.config.snap_objects {
                for &other in other_rects {
                    let oh = other.height();
                    if oh < 4.0 {
                        continue;
                    }
                    let err = (oh - cand_h).abs();
                    if err <= thresh * 0.8 && best_eq_h.as_ref().is_none_or(|(b, _)| err < *b) {
                        best_eq_h = Some((err, other));
                    }
                }
            }

            let use_eq_h = match (&best_edge_y, &best_eq_h) {
                (Some((e_edge, _, _)), Some((e_eq, _))) => *e_eq <= *e_edge,
                (None, Some(_)) => true,
                _ => false,
            };

            if use_eq_h {
                if let Some((_, matched)) = best_eq_h {
                    let target_h = matched.height().max(4.0);
                    if axes.from_center {
                        let cy = (candidate.min_y + candidate.max_y) * 0.5;
                        rect.min_y = cy - target_h * 0.5;
                        rect.max_y = cy + target_h * 0.5;
                    } else if axes.bottom {
                        rect.max_y = rect.min_y + target_h;
                    } else {
                        rect.min_y = rect.max_y - target_h;
                    }
                    snapped_y = true;
                    let lbl = Some(format!("{:.0} px", target_h.round()));
                    let cx_cur = (rect.min_x + rect.max_x) * 0.5;
                    let cx_other = (matched.min_x + matched.max_x) * 0.5;
                    guides.push(GuideLine {
                        from: Vec2::new(cx_cur, rect.min_y),
                        to: Vec2::new(cx_cur, rect.max_y),
                        kind: GuideKind::EqualSize,
                        label: lbl.clone(),
                    });
                    guides.push(GuideLine {
                        from: Vec2::new(cx_other, matched.min_y),
                        to: Vec2::new(cx_other, matched.max_y),
                        kind: GuideKind::EqualSize,
                        label: lbl,
                    });
                }
            } else if let Some((_, ty, guide)) = best_edge_y {
                if axes.from_center {
                    let cy = (candidate.min_y + candidate.max_y) * 0.5;
                    let half = (ty - cy).abs().max(2.0);
                    rect.min_y = cy - half;
                    rect.max_y = cy + half;
                    snapped_y = true;
                    guides.push(guide);
                } else if axes.bottom {
                    if ty - rect.min_y >= 4.0 {
                        rect.max_y = ty;
                        snapped_y = true;
                        guides.push(guide);
                    }
                } else if rect.max_y - ty >= 4.0 {
                    rect.min_y = ty;
                    snapped_y = true;
                    guides.push(guide);
                }
            }
        }

        ResizeSnapResult {
            rect,
            snapped_x,
            snapped_y,
            guides,
        }
    }

    /// Menyelaraskan sudut rotasi absolut (derajat) dan mengembalikan `(sudut_hasil, apakah_snap)`.
    pub fn snap_angle_deg_with_flag(&self, raw_deg: f32, shift: bool, bypass: bool) -> (f32, bool) {
        if !self.config.enabled || bypass {
            return (raw_deg, false);
        }
        if shift && self.config.angle_step_deg > 0.0 {
            let step = self.config.angle_step_deg;
            return ((raw_deg / step).round() * step, true);
        }
        // Pertahankan jumlah putaran penuh (winding) agar rotasi >360° / <0° tidak melompat balik ke 0°
        let turns = (raw_deg / 360.0).floor() * 360.0;
        let norm = raw_deg - turns;
        for cardinal in [0.0_f32, 45.0, 90.0, 135.0, 180.0, 225.0, 270.0, 315.0, 360.0] {
            if (norm - cardinal).abs() <= self.config.angle_magnet_deg {
                return (turns + cardinal, true);
            }
        }
        (raw_deg, false)
    }

    /// Menyelaraskan sudut rotasi (derajat): kelipatan `angle_step_deg` jika `shift == true`,
    /// atau magnet halus ke `0°/45°/90°/.../315°` jika tidak di-bypass.
    pub fn snap_angle_deg(&self, raw_deg: f32, shift: bool, bypass: bool) -> f32 {
        self.snap_angle_deg_with_flag(raw_deg, shift, bypass).0
    }
}

fn detect_horizontal_equal_spacing(
    moving: Rect2D,
    others: &[Rect2D],
    thresh: f32,
) -> Option<(f32, Vec<GuideLine>)> {
    let mv_cy = (moving.min_y + moving.max_y) * 0.5;
    let mut row: Vec<Rect2D> = others
        .iter()
        .copied()
        .filter(|r| r.max_y >= moving.min_y && r.min_y <= moving.max_y)
        .collect();
    if row.len() < 2 {
        return None;
    }
    row.sort_by(|a, b| a.min_x.total_cmp(&b.min_x));

    let mut best: Option<(f32, f32, Vec<GuideLine>)> = None; // (abs_diff, diff, guides)
    let mut consider = |diff: f32, gap: f32, spans: [(f32, f32); 2]| {
        if diff.abs() <= thresh && gap >= 0.5 && best.as_ref().is_none_or(|(b, _, _)| diff.abs() < *b) {
            let label = Some(format!("{:.0} px", gap.round()));
            best = Some((
                diff.abs(),
                diff,
                vec![
                    GuideLine {
                        from: Vec2::new(spans[0].0, mv_cy),
                        to: Vec2::new(spans[0].1, mv_cy),
                        kind: GuideKind::EqualSpacing,
                        label: label.clone(),
                    },
                    GuideLine {
                        from: Vec2::new(spans[1].0, mv_cy),
                        to: Vec2::new(spans[1].1, mv_cy),
                        kind: GuideKind::EqualSpacing,
                        label,
                    },
                ],
            ));
        }
    };

    // 1. Pola Tengah: A — [M] — B
    let left_neighbor = row.iter().copied().filter(|r| r.max_x <= moving.min_x + thresh).max_by(|a, b| a.max_x.total_cmp(&b.max_x));
    let right_neighbor = row.iter().copied().find(|r| r.min_x >= moving.max_x - thresh);
    if let (Some(l), Some(r)) = (left_neighbor, right_neighbor) {
        let gap_l = moving.min_x - l.max_x;
        let gap_r = r.min_x - moving.max_x;
        let diff = (gap_r - gap_l) * 0.5;
        let equal_gap = (gap_l + gap_r) * 0.5;
        consider(diff, equal_gap, [(l.max_x, moving.min_x + diff), (moving.max_x + diff, r.min_x)]);
    }

    // 2. Pola Ujung Kanan: A — B — [M]
    let left_items: Vec<Rect2D> = row.iter().copied().filter(|r| r.max_x <= moving.min_x + thresh).collect();
    if left_items.len() >= 2 {
        let a = left_items[left_items.len() - 2];
        let b = left_items[left_items.len() - 1];
        let gap_ab = b.min_x - a.max_x;
        if gap_ab >= 0.5 {
            let target_min_x = b.max_x + gap_ab;
            let diff = target_min_x - moving.min_x;
            consider(diff, gap_ab, [(a.max_x, b.min_x), (b.max_x, target_min_x)]);
        }
    }

    // 3. Pola Ujung Kiri: [M] — A — B
    let right_items: Vec<Rect2D> = row.iter().copied().filter(|r| r.min_x >= moving.max_x - thresh).collect();
    if right_items.len() >= 2 {
        let a = right_items[0];
        let b = right_items[1];
        let gap_ab = b.min_x - a.max_x;
        if gap_ab >= 0.5 {
            let target_max_x = a.min_x - gap_ab;
            let diff = target_max_x - moving.max_x;
            consider(diff, gap_ab, [(target_max_x, a.min_x), (a.max_x, b.min_x)]);
        }
    }

    best.map(|(_, diff, guides)| (diff, guides))
}

fn detect_vertical_equal_spacing(
    moving: Rect2D,
    others: &[Rect2D],
    thresh: f32,
) -> Option<(f32, Vec<GuideLine>)> {
    let mv_cx = (moving.min_x + moving.max_x) * 0.5;
    let mut col: Vec<Rect2D> = others
        .iter()
        .copied()
        .filter(|r| r.max_x >= moving.min_x && r.min_x <= moving.max_x)
        .collect();
    if col.len() < 2 {
        return None;
    }
    col.sort_by(|a, b| a.min_y.total_cmp(&b.min_y));

    let mut best: Option<(f32, f32, Vec<GuideLine>)> = None;
    let mut consider = |diff: f32, gap: f32, spans: [(f32, f32); 2]| {
        if diff.abs() <= thresh && gap >= 0.5 && best.as_ref().is_none_or(|(b, _, _)| diff.abs() < *b) {
            let label = Some(format!("{:.0} px", gap.round()));
            best = Some((
                diff.abs(),
                diff,
                vec![
                    GuideLine {
                        from: Vec2::new(mv_cx, spans[0].0),
                        to: Vec2::new(mv_cx, spans[0].1),
                        kind: GuideKind::EqualSpacing,
                        label: label.clone(),
                    },
                    GuideLine {
                        from: Vec2::new(mv_cx, spans[1].0),
                        to: Vec2::new(mv_cx, spans[1].1),
                        kind: GuideKind::EqualSpacing,
                        label,
                    },
                ],
            ));
        }
    };

    // 1. Pola Tengah: Top — [M] — Bottom
    let top_neighbor = col.iter().copied().filter(|r| r.max_y <= moving.min_y + thresh).max_by(|a, b| a.max_y.total_cmp(&b.max_y));
    let bot_neighbor = col.iter().copied().find(|r| r.min_y >= moving.max_y - thresh);
    if let (Some(t), Some(b)) = (top_neighbor, bot_neighbor) {
        let gap_t = moving.min_y - t.max_y;
        let gap_b = b.min_y - moving.max_y;
        let diff = (gap_b - gap_t) * 0.5;
        let equal_gap = (gap_t + gap_b) * 0.5;
        consider(diff, equal_gap, [(t.max_y, moving.min_y + diff), (moving.max_y + diff, b.min_y)]);
    }

    // 2. Pola Ujung Bawah: A — B — [M]
    let top_items: Vec<Rect2D> = col.iter().copied().filter(|r| r.max_y <= moving.min_y + thresh).collect();
    if top_items.len() >= 2 {
        let a = top_items[top_items.len() - 2];
        let b = top_items[top_items.len() - 1];
        let gap_ab = b.min_y - a.max_y;
        if gap_ab >= 0.5 {
            let target_min_y = b.max_y + gap_ab;
            let diff = target_min_y - moving.min_y;
            consider(diff, gap_ab, [(a.max_y, b.min_y), (b.max_y, target_min_y)]);
        }
    }

    // 3. Pola Ujung Atas: [M] — A — B
    let bot_items: Vec<Rect2D> = col.iter().copied().filter(|r| r.min_y >= moving.max_y - thresh).collect();
    if bot_items.len() >= 2 {
        let a = bot_items[0];
        let b = bot_items[1];
        let gap_ab = b.min_y - a.max_y;
        if gap_ab >= 0.5 {
            let target_max_y = a.min_y - gap_ab;
            let diff = target_max_y - moving.max_y;
            consider(diff, gap_ab, [(target_max_y, a.min_y), (a.max_y, b.min_y)]);
        }
    }

    best.map(|(_, diff, guides)| (diff, guides))
}
