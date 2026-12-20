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
            threshold_px: 9.0,
            snap_scene_edges: true,
            snap_scene_center: true,
            snap_objects: true,
            snap_equal_spacing: true,
            safe_area_ratio: None,
            angle_magnet_deg: 6.5,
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

        let mx = [
            moving_rect.min_x,
            (moving_rect.min_x + moving_rect.max_x) * 0.5,
            moving_rect.max_x,
        ];
        let my = [
            moving_rect.min_y,
            (moving_rect.min_y + moving_rect.max_y) * 0.5,
            moving_rect.max_y,
        ];

        // Kandidat garis vertikal (sumbu X): (x_target, kind, y_min, y_max)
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
                let ocx = (r.min_x + r.max_x) * 0.5;
                let ocy = (r.min_y + r.max_y) * 0.5;
                let y0 = r.min_y.min(moving_rect.min_y);
                let y1 = r.max_y.max(moving_rect.max_y);
                let x0 = r.min_x.min(moving_rect.min_x);
                let x1 = r.max_x.max(moving_rect.max_x);
                x_targets.push((r.min_x, GuideKind::ObjectEdge, y0, y1));
                x_targets.push((r.max_x, GuideKind::ObjectEdge, y0, y1));
                x_targets.push((ocx, GuideKind::ObjectCenter, y0, y1));
                y_targets.push((r.min_y, GuideKind::ObjectEdge, x0, x1));
                y_targets.push((r.max_y, GuideKind::ObjectEdge, x0, x1));
                y_targets.push((ocy, GuideKind::ObjectCenter, x0, x1));
            }
        }

        let mut best_dx: Option<(f32, GuideLine)> = None;
        for &cand in &mx {
            for &(tx, kind, y0, y1) in &x_targets {
                let diff = tx - cand;
                if diff.abs() <= thresh
                    && best_dx
                        .as_ref()
                        .is_none_or(|(best, _)| diff.abs() < best.abs())
                {
                    best_dx = Some((
                        diff,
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

        let mut best_dy: Option<(f32, GuideLine)> = None;
        for &cand in &my {
            for &(ty, kind, x0, x1) in &y_targets {
                let diff = ty - cand;
                if diff.abs() <= thresh
                    && best_dy
                        .as_ref()
                        .is_none_or(|(best, _)| diff.abs() < best.abs())
                {
                    best_dy = Some((
                        diff,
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

        // Snap ke grid kustom bila diaktifkan dan belum tertarik objek/scene yang lebih dekat
        if let Some(step) = self.config.grid_step_px.filter(|v| v.is_finite() && *v >= 1.0) {
            if best_dx.is_none() {
                let gx = (moving_rect.min_x / step).round() * step;
                let diff = gx - moving_rect.min_x;
                if diff.abs() <= thresh {
                    best_dx = Some((
                        diff,
                        GuideLine {
                            from: Vec2::new(gx, 0.0),
                            to: Vec2::new(gx, sh),
                            kind: GuideKind::Grid,
                            label: None,
                        },
                    ));
                }
            }
            if best_dy.is_none() {
                let gy = (moving_rect.min_y / step).round() * step;
                let diff = gy - moving_rect.min_y;
                if diff.abs() <= thresh {
                    best_dy = Some((
                        diff,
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

        let had_x_snap = best_dx.is_some();
        if let Some((dx, g)) = best_dx {
            adj_x = dx;
            guides.push(g);
        }
        if let Some((dy, g)) = best_dy {
            adj_y = dy;
            guides.push(g);
        }

        // Equal spacing horizontal sederhana: cek apakah moving_rect diapit 2 objek sejajar
        if self.config.snap_equal_spacing && other_rects.len() >= 2 && !had_x_snap {
            if let Some((dx, spacing_guides)) =
                detect_horizontal_equal_spacing(moving_rect, other_rects, thresh)
            {
                adj_x = dx;
                guides.extend(spacing_guides);
            }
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
                let ocx = (r.min_x + r.max_x) * 0.5;
                let ocy = (r.min_y + r.max_y) * 0.5;
                let y0 = r.min_y.min(candidate.min_y);
                let y1 = r.max_y.max(candidate.max_y);
                let x0 = r.min_x.min(candidate.min_x);
                let x1 = r.max_x.max(candidate.max_x);
                x_targets.push((r.min_x, GuideKind::ObjectEdge, y0, y1));
                x_targets.push((r.max_x, GuideKind::ObjectEdge, y0, y1));
                x_targets.push((ocx, GuideKind::ObjectCenter, y0, y1));
                y_targets.push((r.min_y, GuideKind::ObjectEdge, x0, x1));
                y_targets.push((r.max_y, GuideKind::ObjectEdge, x0, x1));
                y_targets.push((ocy, GuideKind::ObjectCenter, x0, x1));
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
                    if err <= thresh && best_eq_w.as_ref().is_none_or(|(b, _)| err < *b) {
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
                    if err <= thresh && best_eq_h.as_ref().is_none_or(|(b, _)| err < *b) {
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

    /// Menyelaraskan sudut rotasi (derajat): kelipatan `angle_step_deg` jika `shift == true`,
    /// atau magnet halus ke `0°/90°/180°/270°` jika tidak di-bypass.
    pub fn snap_angle_deg(&self, raw_deg: f32, shift: bool, bypass: bool) -> f32 {
        if !self.config.enabled || bypass {
            return raw_deg;
        }
        if shift && self.config.angle_step_deg > 0.0 {
            let step = self.config.angle_step_deg;
            return (raw_deg / step).round() * step;
        }
        // Pertahankan jumlah putaran penuh (winding) agar rotasi >360° / <0° tidak melompat balik ke 0°
        let turns = (raw_deg / 360.0).floor() * 360.0;
        let norm = raw_deg - turns;
        for cardinal in [0.0_f32, 45.0, 90.0, 135.0, 180.0, 225.0, 270.0, 315.0, 360.0] {
            if (norm - cardinal).abs() <= self.config.angle_magnet_deg {
                return turns + cardinal;
            }
        }
        raw_deg
    }
}

fn detect_horizontal_equal_spacing(
    moving: Rect2D,
    others: &[Rect2D],
    thresh: f32,
) -> Option<(f32, Vec<GuideLine>)> {
    let mv_cy = (moving.min_y + moving.max_y) * 0.5;
    let mut left_neighbor: Option<Rect2D> = None;
    let mut right_neighbor: Option<Rect2D> = None;

    for &r in others {
        // Harus tumpang tindih secara vertikal agar relevan sebagai baris yang sama
        if r.max_y < moving.min_y || r.min_y > moving.max_y {
            continue;
        }
        if r.max_x <= moving.min_x
            && left_neighbor.is_none_or(|prev| r.max_x > prev.max_x)
        {
            left_neighbor = Some(r);
        } else if r.min_x >= moving.max_x
            && right_neighbor.is_none_or(|prev| r.min_x < prev.min_x)
        {
            right_neighbor = Some(r);
        }
    }

    let (l, r) = (left_neighbor?, right_neighbor?);
    let gap_l = moving.min_x - l.max_x;
    let gap_r = r.min_x - moving.max_x;
    let diff = (gap_r - gap_l) * 0.5;
    if diff.abs() > thresh {
        return None;
    }

    let equal_gap = (gap_l + gap_r) * 0.5;
    let label = Some(format!("{:.0} px", equal_gap.round()));
    let new_min_x = moving.min_x + diff;
    let new_max_x = moving.max_x + diff;
    Some((
        diff,
        vec![
            GuideLine {
                from: Vec2::new(l.max_x, mv_cy),
                to: Vec2::new(new_min_x, mv_cy),
                kind: GuideKind::EqualSpacing,
                label: label.clone(),
            },
            GuideLine {
                from: Vec2::new(new_max_x, mv_cy),
                to: Vec2::new(r.min_x, mv_cy),
                kind: GuideKind::EqualSpacing,
                label,
            },
        ],
    ))
}
