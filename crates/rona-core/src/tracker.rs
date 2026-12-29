//! Pure-Rust Mocha-style Planar & 2D Object Tracker engine.
//!
//! Zero external crate dependencies beyond `rona-core`'s existing `serde`/`uuid`
//! so it compiles identically on Desktop and Web/WASM.
//!
//! Pipeline:
//! 1. 3-level Gaussian image pyramid (`build_pyramid`).
//! 2. Shi-Tomasi corner-weighted interior feature sampling (`sample_feature_points`).
//! 3. Coarse-to-fine pyramidal Lucas-Kanade optical flow (`track_point_lk`)
//!    with forward-backward consistency checking.
//! 4. Normalized DLT + RANSAC 3×3 homography solver (`estimate_homography_ransac`)
//!    for `TrackMode::PlanarQuad`, and similarity solver (`estimate_similarity_ransac`)
//!    for `TrackMode::Point2D`.
//! 5. Baking tracked motion into a Rona `Node` via `apply_track_to_node`
//!    (`TrackApplyMode::Transform` or `TrackApplyMode::CornerPin` using a 2×2 `WarpMesh`).

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::anim::{prop, Track, TrackKeyframe};
use crate::primitives::{Length, SizeSpec, Vec2};
use crate::scene::Node;
use crate::style::{Bindable, WarpMesh};

const DEFAULT_PYRAMID_LEVELS: usize = 4;
const DEFAULT_LK_WINDOW_RADIUS: i32 = 5;
const DEFAULT_LK_ITERS: usize = 14;
const DEFAULT_FB_MAX_ERR_PX: f32 = 1.5;
const DEFAULT_GRID_SAMPLES: usize = 11;
const MAX_FEATURE_POINTS: usize = 48;

/// Planar 4-corner quad in normalized `[0..1] × [0..1]` image coordinates.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct PlanarQuad {
    pub tl: [f32; 2],
    pub tr: [f32; 2],
    pub br: [f32; 2],
    pub bl: [f32; 2],
}

impl Default for PlanarQuad {
    fn default() -> Self {
        Self::default_centered()
    }
}

impl PlanarQuad {
    /// Default centered quad covering `[0.3, 0.3]`..`[0.7, 0.7]`.
    pub fn default_centered() -> Self {
        Self {
            tl: [0.3, 0.3],
            tr: [0.7, 0.3],
            br: [0.7, 0.7],
            bl: [0.3, 0.7],
        }
    }

    /// Returns corners in clockwise order: `[tl, tr, br, bl]`.
    #[inline]
    pub fn corners(&self) -> [[f32; 2]; 4] {
        [self.tl, self.tr, self.br, self.bl]
    }

    /// Constructs a quad from corners in clockwise order: `[tl, tr, br, bl]`.
    #[inline]
    pub fn from_corners(c: [[f32; 2]; 4]) -> Self {
        Self {
            tl: c[0],
            tr: c[1],
            br: c[2],
            bl: c[3],
        }
    }

    /// Geometric centroid of the 4 corners.
    #[inline]
    pub fn center(&self) -> [f32; 2] {
        [
            0.25 * (self.tl[0] + self.tr[0] + self.br[0] + self.bl[0]),
            0.25 * (self.tl[1] + self.tr[1] + self.br[1] + self.bl[1]),
        ]
    }

    /// Axis-aligned bounding box returning `(min_xy, max_xy)`.
    pub fn bounding_box(&self) -> ([f32; 2], [f32; 2]) {
        let cs = self.corners();
        let mut min_x = cs[0][0];
        let mut min_y = cs[0][1];
        let mut max_x = cs[0][0];
        let mut max_y = cs[0][1];
        for p in &cs[1..] {
            if p[0] < min_x {
                min_x = p[0];
            }
            if p[1] < min_y {
                min_y = p[1];
            }
            if p[0] > max_x {
                max_x = p[0];
            }
            if p[1] > max_y {
                max_y = p[1];
            }
        }
        ([min_x, min_y], [max_x, max_y])
    }

    /// Returns `true` if `pt` lies inside (or on the boundary of) this convex quad.
    /// Works regardless of CW or CCW corner winding.
    pub fn contains_point(&self, pt: [f32; 2]) -> bool {
        let cs = self.corners();
        let mut pos = 0u8;
        let mut neg = 0u8;
        for i in 0..4 {
            let a = cs[i];
            let b = cs[(i + 1) % 4];
            let cross = (b[0] - a[0]) * (pt[1] - a[1]) - (b[1] - a[1]) * (pt[0] - a[0]);
            if cross > 1e-7 {
                pos += 1;
            } else if cross < -1e-7 {
                neg += 1;
            }
            if pos > 0 && neg > 0 {
                return false;
            }
        }
        true
    }

    pub fn avg_width(&self) -> f32 {
        0.5 * (dist2(self.tl, self.tr) + dist2(self.bl, self.br))
    }

    pub fn avg_height(&self) -> f32 {
        0.5 * (dist2(self.tl, self.bl) + dist2(self.tr, self.br))
    }

    pub fn top_angle_deg(&self) -> f32 {
        let dx = self.tr[0] - self.tl[0];
        let dy = self.tr[1] - self.tl[1];
        dy.atan2(dx).to_degrees()
    }

    fn to_pixels(self, w: f32, h: f32) -> [[f32; 2]; 4] {
        [
            [self.tl[0] * w, self.tl[1] * h],
            [self.tr[0] * w, self.tr[1] * h],
            [self.br[0] * w, self.br[1] * h],
            [self.bl[0] * w, self.bl[1] * h],
        ]
    }

    fn from_pixels(c: [[f32; 2]; 4], w: f32, h: f32) -> Self {
        let iw = if w > 1e-6 { 1.0 / w } else { 0.0 };
        let ih = if h > 1e-6 { 1.0 / h } else { 0.0 };
        Self::from_corners([
            [c[0][0] * iw, c[0][1] * ih],
            [c[1][0] * iw, c[1][1] * ih],
            [c[2][0] * iw, c[2][1] * ih],
            [c[3][0] * iw, c[3][1] * ih],
        ])
    }
}

/// Tracking solver model.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum TrackMode {
    /// 4-corner perspective homography (Mocha-style planar tracking).
    #[default]
    PlanarQuad,
    /// 2D similarity transform (translation + uniform scale + rotation).
    Point2D,
}

/// How a solved `MotionTrack` is baked onto a target `Node`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum TrackApplyMode {
    /// 2D position keyframes plus optional scale and rotation keyframes.
    #[default]
    Transform,
    /// Planar 4-corner 2×2 `WarpMesh` plus bounding-frame keyframes.
    CornerPin,
}

/// One solved sample on a motion track timeline.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct TrackSample {
    pub time: f64,
    pub quad: PlanarQuad,
    pub center: [f32; 2],
    pub scale: [f32; 2],
    pub rotation_deg: f32,
    pub confidence: f32,
}

/// Persisted motion track definition and solved samples.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MotionTrack {
    pub id: Uuid,
    pub name: String,
    pub source_node_id: Uuid,
    pub mode: TrackMode,
    pub reference_time: f64,
    pub reference_quad: PlanarQuad,
    pub samples: Vec<TrackSample>,
    pub attached_target_ids: Vec<Uuid>,
}

/// Grayscale luminance frame normalized to `[0..1]`, row-major.
#[derive(Debug, Clone, PartialEq)]
pub struct LumaFrame {
    pub width: u32,
    pub height: u32,
    pub data: Vec<f32>,
}

impl LumaFrame {
    /// Builds a `LumaFrame` from an existing normalized luminance buffer.
    pub fn new(width: u32, height: u32, data: Vec<f32>) -> Self {
        debug_assert_eq!(data.len(), (width as usize) * (height as usize));
        Self {
            width,
            height,
            data,
        }
    }

    /// Converts an RGBA8 pixel buffer into normalized Rec.709 luminance (`[0..1]`).
    pub fn from_rgba8(width: u32, height: u32, rgba: &[u8]) -> Self {
        let count = (width as usize) * (height as usize);
        let mut data = Vec::with_capacity(count);
        let inv255 = 1.0 / 255.0;
        for i in 0..count {
            let base = i * 4;
            if base + 2 < rgba.len() {
                let r = rgba[base] as f32 * inv255;
                let g = rgba[base + 1] as f32 * inv255;
                let b = rgba[base + 2] as f32 * inv255;
                data.push(0.2126 * r + 0.7152 * g + 0.0722 * b);
            } else {
                data.push(0.0);
            }
        }
        Self {
            width,
            height,
            data,
        }
    }

    #[inline]
    fn get_clamped(&self, x: i32, y: i32) -> f32 {
        if self.width == 0 || self.height == 0 {
            return 0.0;
        }
        let cx = x.clamp(0, self.width as i32 - 1) as usize;
        let cy = y.clamp(0, self.height as i32 - 1) as usize;
        self.data[cy * (self.width as usize) + cx]
    }

    /// Bilinear intensity lookup with edge clamping.
    #[inline]
    pub fn sample_bilinear(&self, x: f32, y: f32) -> f32 {
        if self.width == 0 || self.height == 0 {
            return 0.0;
        }
        let max_x = (self.width - 1) as f32;
        let max_y = (self.height - 1) as f32;
        let cx = x.clamp(0.0, max_x);
        let cy = y.clamp(0.0, max_y);
        let x0 = cx.floor() as i32;
        let y0 = cy.floor() as i32;
        let x1 = (x0 + 1).min(self.width as i32 - 1);
        let y1 = (y0 + 1).min(self.height as i32 - 1);
        let fx = cx - x0 as f32;
        let fy = cy - y0 as f32;

        let v00 = self.get_clamped(x0, y0);
        let v10 = self.get_clamped(x1, y0);
        let v01 = self.get_clamped(x0, y1);
        let v11 = self.get_clamped(x1, y1);

        let top = v00 + (v10 - v00) * fx;
        let bot = v01 + (v11 - v01) * fx;
        top + (bot - top) * fy
    }

    /// Spatial image gradient `(gx, gy)` using central differences at bilinear position `(x, y)`.
    #[inline]
    fn grad_bilinear(&self, x: f32, y: f32) -> (f32, f32) {
        let gx = 0.5 * (self.sample_bilinear(x + 1.0, y) - self.sample_bilinear(x - 1.0, y));
        let gy = 0.5 * (self.sample_bilinear(x, y + 1.0) - self.sample_bilinear(x, y - 1.0));
        (gx, gy)
    }
}

#[inline]
fn dist2(a: [f32; 2], b: [f32; 2]) -> f32 {
    let dx = b[0] - a[0];
    let dy = b[1] - a[1];
    (dx * dx + dy * dy).sqrt()
}

#[inline]
fn bilinear_quad(quad_px: [[f32; 2]; 4], u: f32, v: f32) -> [f32; 2] {
    let [tl, tr, br, bl] = quad_px;
    let top_x = tl[0] + (tr[0] - tl[0]) * u;
    let top_y = tl[1] + (tr[1] - tl[1]) * u;
    let bot_x = bl[0] + (br[0] - bl[0]) * u;
    let bot_y = bl[1] + (br[1] - bl[1]) * u;
    [top_x + (bot_x - top_x) * v, top_y + (bot_y - top_y) * v]
}

/// Builds a Gaussian downsampled image pyramid with `levels` levels (level 0 = full res).
pub fn build_pyramid(frame: &LumaFrame, levels: usize) -> Vec<LumaFrame> {
    let count = levels.max(1);
    let mut pyr = Vec::with_capacity(count);
    pyr.push(frame.clone());
    for _ in 1..count {
        let prev = pyr.last().unwrap();
        if prev.width < 8 || prev.height < 8 {
            break;
        }
        pyr.push(downsample_gaussian_2x(prev));
    }
    pyr
}

fn downsample_gaussian_2x(src: &LumaFrame) -> LumaFrame {
    const K: [f32; 5] = [1.0 / 16.0, 4.0 / 16.0, 6.0 / 16.0, 4.0 / 16.0, 1.0 / 16.0];
    let sw = src.width as usize;
    let sh = src.height as usize;

    // Horizontal pass.
    let mut tmp = vec![0.0f32; sw * sh];
    for y in 0..sh {
        let yi = y as i32;
        for x in 0..sw {
            let xi = x as i32;
            let mut acc = 0.0f32;
            for (ki, &kv) in K.iter().enumerate() {
                acc += src.get_clamped(xi + ki as i32 - 2, yi) * kv;
            }
            tmp[y * sw + x] = acc;
        }
    }

    // Vertical pass + 2× subsampling.
    let dw = (src.width / 2).max(1);
    let dh = (src.height / 2).max(1);
    let mut dst = vec![0.0f32; (dw as usize) * (dh as usize)];
    for dy in 0..dh {
        let sy = (dy * 2) as i32;
        for dx in 0..dw {
            let sx = (dx * 2).min(src.width - 1) as usize;
            let mut acc = 0.0f32;
            for (ki, &kv) in K.iter().enumerate() {
                let cy = (sy + ki as i32 - 2).clamp(0, sh as i32 - 1) as usize;
                acc += tmp[cy * sw + sx] * kv;
            }
            dst[(dy as usize) * (dw as usize) + (dx as usize)] = acc;
        }
    }
    LumaFrame {
        width: dw,
        height: dh,
        data: dst,
    }
}

/// Computes the Shi-Tomasi minimum eigenvalue (cornerness) around `(px, py)`.
fn shi_tomasi_score(frame: &LumaFrame, px: f32, py: f32, radius: i32) -> f32 {
    let mut gxx = 0.0f32;
    let mut gyy = 0.0f32;
    let mut gxy = 0.0f32;
    for dy in -radius..=radius {
        for dx in -radius..=radius {
            let (gx, gy) = frame.grad_bilinear(px + dx as f32, py + dy as f32);
            gxx += gx * gx;
            gyy += gy * gy;
            gxy += gx * gy;
        }
    }
    let trace = gxx + gyy;
    let diff = gxx - gyy;
    let disc = (diff * diff + 4.0 * gxy * gxy).sqrt();
    0.5 * (trace - disc)
}

/// Samples feature points inside `quad` (in pixel coordinates of `frame`),
/// filtering by Shi-Tomasi cornerness with fallback to a uniform interior grid.
pub fn sample_feature_points(frame: &LumaFrame, quad: &PlanarQuad, grid_n: usize) -> Vec<[f32; 2]> {
    let n = grid_n.max(3);
    let quad_px = quad.to_pixels(frame.width as f32, frame.height as f32);
    let margin = 0.08f32;
    let span = 1.0 - 2.0 * margin;

    let mut uniform = Vec::with_capacity(n * n);
    let mut scored = Vec::with_capacity(n * n);
    let max_x = (frame.width.saturating_sub(3)) as f32;
    let max_y = (frame.height.saturating_sub(3)) as f32;

    for j in 0..n {
        let v = margin + span * (j as f32 / (n - 1) as f32);
        for i in 0..n {
            let u = margin + span * (i as f32 / (n - 1) as f32);
            let p = bilinear_quad(quad_px, u, v);
            if p[0] < 2.0 || p[1] < 2.0 || p[0] > max_x || p[1] > max_y {
                continue;
            }
            uniform.push(p);
            let score = shi_tomasi_score(frame, p[0], p[1], 2);
            if score > 1e-4 {
                scored.push((score, p));
            }
        }
    }

    if scored.len() >= 8 {
        // Keep the strongest corners so flat/low-texture pixels do not pollute the solver.
        scored.sort_by(|a, b| b.0.total_cmp(&a.0));
        let keep = scored.len().min(MAX_FEATURE_POINTS);
        scored.truncate(keep);
        scored.into_iter().map(|(_, p)| p).collect()
    } else {
        if uniform.len() > MAX_FEATURE_POINTS {
            let step = (uniform.len() / MAX_FEATURE_POINTS).max(1);
            uniform.into_iter().step_by(step).take(MAX_FEATURE_POINTS).collect()
        } else {
            uniform
        }
    }
}

/// Coarse-to-fine pyramidal Lucas-Kanade tracker for a single pixel point `pt` (level-0 coords).
pub fn track_point_lk(
    prev_pyr: &[LumaFrame],
    next_pyr: &[LumaFrame],
    pt: [f32; 2],
    win_radius: i32,
    iters: usize,
) -> Option<[f32; 2]> {
    let levels = prev_pyr.len().min(next_pyr.len());
    if levels == 0 {
        return None;
    }

    let mut cur_x = pt[0];
    let mut cur_y = pt[1];
    let r = win_radius.max(2);

    for lvl in (0..levels).rev() {
        let scale = (1u32 << lvl) as f32;
        let inv_scale = 1.0 / scale;
        let p_img = &prev_pyr[lvl];
        let n_img = &next_pyr[lvl];

        let px = pt[0] * inv_scale;
        let py = pt[1] * inv_scale;
        let mut nx = cur_x * inv_scale;
        let mut ny = cur_y * inv_scale;

        let border = (r + 1) as f32;
        if px < border
            || py < border
            || px >= p_img.width as f32 - border
            || py >= p_img.height as f32 - border
        {
            if lvl == 0 {
                return None;
            }
            continue;
        }

        // Precompute template patch intensities, gradients, and structure tensor at `prev`.
        let side = (2 * r + 1) as usize;
        let patch_len = side * side;
        let mut tpl = Vec::with_capacity(patch_len);
        let mut gx_buf = Vec::with_capacity(patch_len);
        let mut gy_buf = Vec::with_capacity(patch_len);
        let mut gxx = 0.0f64;
        let mut gyy = 0.0f64;
        let mut gxy = 0.0f64;
        let mut tpl_sum = 0.0f64;

        for dy in -r..=r {
            for dx in -r..=r {
                let sx = px + dx as f32;
                let sy = py + dy as f32;
                let val = p_img.sample_bilinear(sx, sy);
                let (gx, gy) = p_img.grad_bilinear(sx, sy);
                tpl.push(val);
                tpl_sum += val as f64;
                gx_buf.push(gx);
                gy_buf.push(gy);
                let gxf = gx as f64;
                let gyf = gy as f64;
                gxx += gxf * gxf;
                gyy += gyf * gyf;
                gxy += gxf * gyf;
            }
        }
        let tpl_mean = tpl_sum / (patch_len as f64);

        let det = gxx * gyy - gxy * gxy;
        if det < 1e-6 {
            // Flat / aperture region at this level; keep guess for finer levels or fail at lvl 0.
            if lvl == 0 {
                return None;
            }
            continue;
        }
        let inv_det = 1.0 / det;
        let mut next_buf = vec![0.0f32; patch_len];

        for _ in 0..iters {
            if nx < 1.0
                || ny < 1.0
                || nx >= (n_img.width as f32 - 2.0)
                || ny >= (n_img.height as f32 - 2.0)
            {
                return None;
            }

            let mut next_sum = 0.0f64;
            let mut idx = 0usize;
            for dy in -r..=r {
                for dx in -r..=r {
                    let next_val = n_img.sample_bilinear(nx + dx as f32, ny + dy as f32);
                    next_buf[idx] = next_val;
                    next_sum += next_val as f64;
                    idx += 1;
                }
            }
            let next_mean = next_sum / (patch_len as f64);

            // Zero-mean brightness-normalized residual for illumination robustness.
            let mut bx = 0.0f64;
            let mut by = 0.0f64;
            for i in 0..patch_len {
                let diff = (tpl[i] as f64 - tpl_mean) - (next_buf[i] as f64 - next_mean);
                bx += diff * gx_buf[i] as f64;
                by += diff * gy_buf[i] as f64;
            }

            let step_x = (gyy * bx - gxy * by) * inv_det;
            let step_y = (-gxy * bx + gxx * by) * inv_det;
            if !step_x.is_finite() || !step_y.is_finite() {
                return None;
            }

            nx += step_x as f32;
            ny += step_y as f32;

            if step_x * step_x + step_y * step_y < 1e-4 {
                break;
            }
        }

        cur_x = nx * scale;
        cur_y = ny * scale;
    }

    if cur_x.is_finite()
        && cur_y.is_finite()
        && cur_x >= 0.0
        && cur_y >= 0.0
        && cur_x < next_pyr[0].width as f32
        && cur_y < next_pyr[0].height as f32
    {
        Some([cur_x, cur_y])
    } else {
        None
    }
}

/// Deterministic xorshift64 PRNG so RANSAC is reproducible on Desktop and WASM.
struct XorShift64(u64);

impl XorShift64 {
    fn next_u64(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }

    fn next_usize(&mut self, upper: usize) -> usize {
        (self.next_u64() as usize) % upper
    }
}

/// Hartley isotropic normalization returning `([scale, tx, ty], normalized_pts)`.
fn hartley_normalize(pts: &[[f32; 2]]) -> ([f64; 3], Vec<[f64; 2]>) {
    let n = pts.len() as f64;
    let mut mx = 0.0f64;
    let mut my = 0.0f64;
    for p in pts {
        mx += p[0] as f64;
        my += p[1] as f64;
    }
    mx /= n;
    my /= n;

    let mut mean_dist = 0.0f64;
    for p in pts {
        let dx = p[0] as f64 - mx;
        let dy = p[1] as f64 - my;
        mean_dist += (dx * dx + dy * dy).sqrt();
    }
    mean_dist /= n;

    let s = if mean_dist > 1e-9 {
        std::f64::consts::SQRT_2 / mean_dist
    } else {
        1.0
    };
    let tx = -s * mx;
    let ty = -s * my;
    let norm = pts
        .iter()
        .map(|p| [s * p[0] as f64 + tx, s * p[1] as f64 + ty])
        .collect();
    ([s, tx, ty], norm)
}

#[inline]
fn mul3x3(a: &[f64; 9], b: &[f64; 9]) -> [f64; 9] {
    let mut out = [0.0f64; 9];
    for r in 0..3 {
        for c in 0..3 {
            out[r * 3 + c] = a[r * 3] * b[c] + a[r * 3 + 1] * b[3 + c] + a[r * 3 + 2] * b[6 + c];
        }
    }
    out
}

/// Solves an `8 × 8` linear system `A x = b` via Gaussian elimination with partial pivoting.
fn solve_linear_8x8(mut a: [[f64; 8]; 8], mut b: [f64; 8]) -> Option<[f64; 8]> {
    for col in 0..8 {
        let mut pivot_row = col;
        let mut max_abs = a[col][col].abs();
        for row in (col + 1)..8 {
            let v = a[row][col].abs();
            if v > max_abs {
                max_abs = v;
                pivot_row = row;
            }
        }
        if max_abs < 1e-12 {
            return None;
        }
        if pivot_row != col {
            a.swap(col, pivot_row);
            b.swap(col, pivot_row);
        }

        let pivot = a[col][col];
        for row in (col + 1)..8 {
            let factor = a[row][col] / pivot;
            if factor == 0.0 {
                continue;
            }
            for k in col..8 {
                a[row][k] -= factor * a[col][k];
            }
            b[row] -= factor * b[col];
        }
    }

    let mut x = [0.0f64; 8];
    for row in (0..8).rev() {
        let mut sum = b[row];
        for k in (row + 1)..8 {
            sum -= a[row][k] * x[k];
        }
        x[row] = sum / a[row][row];
        if !x[row].is_finite() {
            return None;
        }
    }
    Some(x)
}

/// Fits a 3×3 homography `H` (`H[8] = 1.0`) mapping `src -> dst` via normalized DLT.
/// Uses exact 8×8 solve for 4 points or normal equations `(A^T A) h = A^T b` for `>= 4` points.
fn fit_homography_dlt(src: &[[f32; 2]], dst: &[[f32; 2]]) -> Option<[f64; 9]> {
    let n = src.len();
    if n < 4 || n != dst.len() {
        return None;
    }

    let (ts, ns) = hartley_normalize(src);
    let (td, nd) = hartley_normalize(dst);

    let h8 = if n == 4 {
        let mut a = [[0.0f64; 8]; 8];
        let mut b = [0.0f64; 8];
        for i in 0..4 {
            let [x, y] = ns[i];
            let [u, v] = nd[i];
            let r0 = i * 2;
            a[r0] = [x, y, 1.0, 0.0, 0.0, 0.0, -u * x, -u * y];
            b[r0] = u;
            let r1 = r0 + 1;
            a[r1] = [0.0, 0.0, 0.0, x, y, 1.0, -v * x, -v * y];
            b[r1] = v;
        }
        solve_linear_8x8(a, b)?
    } else {
        // Accumulate normal equations (A^T A) h = A^T b.
        let mut ata = [[0.0f64; 8]; 8];
        let mut atb = [0.0f64; 8];
        for i in 0..n {
            let [x, y] = ns[i];
            let [u, v] = nd[i];
            let rows = [
                ([x, y, 1.0, 0.0, 0.0, 0.0, -u * x, -u * y], u),
                ([0.0, 0.0, 0.0, x, y, 1.0, -v * x, -v * y], v),
            ];
            for (row, rhs) in rows {
                for r in 0..8 {
                    atb[r] += row[r] * rhs;
                    for c in 0..8 {
                        ata[r][c] += row[r] * row[c];
                    }
                }
            }
        }
        for i in 0..8 {
            ata[i][i] += 1e-12;
        }
        solve_linear_8x8(ata, atb)?
    };

    let h_norm = [h8[0], h8[1], h8[2], h8[3], h8[4], h8[5], h8[6], h8[7], 1.0];
    let t_src = [ts[0], 0.0, ts[1], 0.0, ts[0], ts[2], 0.0, 0.0, 1.0];
    let inv_sd = 1.0 / td[0];
    let t_dst_inv = [
        inv_sd,
        0.0,
        -td[1] * inv_sd,
        0.0,
        inv_sd,
        -td[2] * inv_sd,
        0.0,
        0.0,
        1.0,
    ];
    let mut h = mul3x3(&t_dst_inv, &mul3x3(&h_norm, &t_src));
    if h[8].abs() < 1e-12 {
        return None;
    }
    let inv_h8 = 1.0 / h[8];
    for v in &mut h {
        *v *= inv_h8;
        if !v.is_finite() {
            return None;
        }
    }
    Some(h)
}

/// Applies a 3×3 homography `h` (row-major) to a 2D point `p`.
#[inline]
pub fn apply_homography(h: &[f64; 9], p: [f32; 2]) -> Option<[f32; 2]> {
    let x = p[0] as f64;
    let y = p[1] as f64;
    let w = h[6] * x + h[7] * y + h[8];
    if w.abs() < 1e-10 {
        return None;
    }
    let u = (h[0] * x + h[1] * y + h[2]) / w;
    let v = (h[3] * x + h[4] * y + h[5]) / w;
    if u.is_finite() && v.is_finite() {
        Some([u as f32, v as f32])
    } else {
        None
    }
}

fn has_collinear_triple(pts: &[[f32; 2]; 4]) -> bool {
    const TRIPLES: [[usize; 3]; 4] = [[0, 1, 2], [0, 1, 3], [0, 2, 3], [1, 2, 3]];
    for [i, j, k] in TRIPLES {
        let a = pts[i];
        let b = pts[j];
        let c = pts[k];
        let area2 = ((b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])).abs();
        if area2 < 1e-2 {
            return true;
        }
    }
    false
}

/// Estimates a 3×3 homography (`src -> dst`) using normalized DLT + RANSAC.
/// Returns `(homography, inlier_indices)`.
pub fn estimate_homography_ransac(
    src: &[[f32; 2]],
    dst: &[[f32; 2]],
    max_iters: usize,
    threshold_px: f32,
) -> Option<([f64; 9], Vec<usize>)> {
    let n = src.len();
    if n < 4 || n != dst.len() {
        return None;
    }

    let thresh_sq = (threshold_px * threshold_px) as f64;
    let mut best_inliers: Vec<usize> = Vec::new();
    let mut best_err_sum = f64::MAX;

    if n == 4 {
        let h = fit_homography_dlt(src, dst)?;
        let mut inliers = Vec::with_capacity(4);
        for i in 0..4 {
            if let Some(p) = apply_homography(&h, src[i]) {
                let dx = (p[0] - dst[i][0]) as f64;
                let dy = (p[1] - dst[i][1]) as f64;
                if dx * dx + dy * dy <= thresh_sq {
                    inliers.push(i);
                }
            }
        }
        return Some((h, inliers));
    }

    let mut rng = XorShift64(0x9E37_79B9_7F4A_7C15 ^ (n as u64));
    let mut chosen = [0usize; 4];

    for _ in 0..max_iters.max(1) {
        let mut count = 0usize;
        while count < 4 {
            let idx = rng.next_usize(n);
            if !chosen[..count].contains(&idx) {
                chosen[count] = idx;
                count += 1;
            }
        }
        let s_sub = [
            src[chosen[0]],
            src[chosen[1]],
            src[chosen[2]],
            src[chosen[3]],
        ];
        if has_collinear_triple(&s_sub) {
            continue;
        }
        let d_sub = [
            dst[chosen[0]],
            dst[chosen[1]],
            dst[chosen[2]],
            dst[chosen[3]],
        ];
        let Some(h) = fit_homography_dlt(&s_sub, &d_sub) else {
            continue;
        };

        let mut inliers = Vec::with_capacity(n);
        let mut err_sum = 0.0f64;
        for i in 0..n {
            if let Some(p) = apply_homography(&h, src[i]) {
                let dx = (p[0] - dst[i][0]) as f64;
                let dy = (p[1] - dst[i][1]) as f64;
                let e2 = dx * dx + dy * dy;
                if e2 <= thresh_sq {
                    inliers.push(i);
                    err_sum += e2;
                }
            }
        }

        if inliers.len() > best_inliers.len()
            || (inliers.len() == best_inliers.len() && err_sum < best_err_sum)
        {
            best_inliers = inliers;
            best_err_sum = err_sum;
            if best_inliers.len() == n && err_sum < 1e-4 {
                break;
            }
        }
    }

    if best_inliers.len() < 4 {
        return None;
    }

    // Refit on all inliers.
    let in_src: Vec<[f32; 2]> = best_inliers.iter().map(|&i| src[i]).collect();
    let in_dst: Vec<[f32; 2]> = best_inliers.iter().map(|&i| dst[i]).collect();
    let refined = fit_homography_dlt(&in_src, &in_dst)?;
    Some((refined, best_inliers))
}

/// Fits a 2D similarity transform `[a, -b, tx, b, a, ty]` (scale + rotation + translation)
/// in closed-form least squares from `src -> dst`.
fn fit_similarity_ls(src: &[[f32; 2]], dst: &[[f32; 2]]) -> Option<[f64; 6]> {
    let n = src.len();
    if n < 2 || n != dst.len() {
        return None;
    }
    let nf = n as f64;
    let mut sx = 0.0;
    let mut sy = 0.0;
    let mut dx = 0.0;
    let mut dy = 0.0;
    for i in 0..n {
        sx += src[i][0] as f64;
        sy += src[i][1] as f64;
        dx += dst[i][0] as f64;
        dy += dst[i][1] as f64;
    }
    sx /= nf;
    sy /= nf;
    dx /= nf;
    dy /= nf;

    let mut denom = 0.0;
    let mut num_a = 0.0;
    let mut num_b = 0.0;
    for i in 0..n {
        let px = src[i][0] as f64 - sx;
        let py = src[i][1] as f64 - sy;
        let qx = dst[i][0] as f64 - dx;
        let qy = dst[i][1] as f64 - dy;
        denom += px * px + py * py;
        num_a += px * qx + py * qy;
        num_b += px * qy - py * qx;
    }

    if denom < 1e-9 {
        return None;
    }
    let a = num_a / denom;
    let b = num_b / denom;
    let tx = dx - (a * sx - b * sy);
    let ty = dy - (b * sx + a * sy);
    if !a.is_finite() || !b.is_finite() || !tx.is_finite() || !ty.is_finite() {
        return None;
    }
    Some([a, -b, tx, b, a, ty])
}

#[inline]
fn apply_similarity(s: &[f64; 6], p: [f32; 2]) -> [f32; 2] {
    let x = p[0] as f64;
    let y = p[1] as f64;
    [
        (s[0] * x + s[1] * y + s[2]) as f32,
        (s[3] * x + s[4] * y + s[5]) as f32,
    ]
}

/// Estimates a 2D similarity transform (`[a, -b, tx, b, a, ty]`) with RANSAC.
/// Falls back to pure translation if there are too few correspondences/inliers.
pub fn estimate_similarity_ransac(
    src: &[[f32; 2]],
    dst: &[[f32; 2]],
    max_iters: usize,
    threshold_px: f32,
) -> Option<([f64; 6], Vec<usize>)> {
    let n = src.len();
    if n == 0 || n != dst.len() {
        return None;
    }
    if n == 1 {
        let tx = (dst[0][0] - src[0][0]) as f64;
        let ty = (dst[0][1] - src[0][1]) as f64;
        return Some(([1.0, 0.0, tx, 0.0, 1.0, ty], vec![0]));
    }

    let thresh_sq = (threshold_px * threshold_px) as f64;
    let mut best_inliers: Vec<usize> = Vec::new();
    let mut best_err_sum = f64::MAX;
    let mut rng = XorShift64(0xD1B5_4A32_D192_ED03 ^ (n as u64));

    for _ in 0..max_iters.max(1) {
        let i0 = rng.next_usize(n);
        let mut i1 = rng.next_usize(n - 1);
        if i1 >= i0 {
            i1 += 1;
        }
        let Some(sim) = fit_similarity_ls(&[src[i0], src[i1]], &[dst[i0], dst[i1]]) else {
            continue;
        };
        let mut inliers = Vec::with_capacity(n);
        let mut err_sum = 0.0f64;
        for i in 0..n {
            let p = apply_similarity(&sim, src[i]);
            let ex = (p[0] - dst[i][0]) as f64;
            let ey = (p[1] - dst[i][1]) as f64;
            let e2 = ex * ex + ey * ey;
            if e2 <= thresh_sq {
                inliers.push(i);
                err_sum += e2;
            }
        }
        if inliers.len() > best_inliers.len()
            || (inliers.len() == best_inliers.len() && err_sum < best_err_sum)
        {
            best_inliers = inliers;
            best_err_sum = err_sum;
            if best_inliers.len() == n && err_sum < 1e-4 {
                break;
            }
        }
    }

    if best_inliers.len() < 2 {
        // Pure median-like mean translation fallback.
        let mut tx = 0.0f64;
        let mut ty = 0.0f64;
        for i in 0..n {
            tx += (dst[i][0] - src[i][0]) as f64;
            ty += (dst[i][1] - src[i][1]) as f64;
        }
        tx /= n as f64;
        ty /= n as f64;
        let inliers: Vec<usize> = (0..n).collect();
        return Some(([1.0, 0.0, tx, 0.0, 1.0, ty], inliers));
    }

    let in_src: Vec<[f32; 2]> = best_inliers.iter().map(|&i| src[i]).collect();
    let in_dst: Vec<[f32; 2]> = best_inliers.iter().map(|&i| dst[i]).collect();
    let refined = fit_similarity_ls(&in_src, &in_dst)?;
    Some((refined, best_inliers))
}

/// Tracks `prev_quad` from `prev` to `next` using pyramidal Lucas-Kanade optical flow
/// with forward-backward consistency check and RANSAC geometric fitting.
/// Returns `(next_quad, confidence)` where `confidence ∈ [0..1]`.
pub fn track_frame_pair(
    prev: &LumaFrame,
    next: &LumaFrame,
    prev_quad: &PlanarQuad,
    mode: TrackMode,
) -> (PlanarQuad, f32) {
    if prev.width < 8 || prev.height < 8 || next.width != prev.width || next.height != prev.height {
        return (*prev_quad, 0.0);
    }

    let prev_pyr = build_pyramid(prev, DEFAULT_PYRAMID_LEVELS);
    let next_pyr = build_pyramid(next, DEFAULT_PYRAMID_LEVELS);
    let pts = sample_feature_points(prev, prev_quad, DEFAULT_GRID_SAMPLES);
    if pts.is_empty() {
        return (*prev_quad, 0.0);
    }

    let attempted = pts.len() as f32;
    let mut src_ok = Vec::with_capacity(pts.len());
    let mut dst_ok = Vec::with_capacity(pts.len());

    for pt in pts {
        let Some(fwd) = track_point_lk(&prev_pyr, &next_pyr, pt, DEFAULT_LK_WINDOW_RADIUS, DEFAULT_LK_ITERS)
        else {
            continue;
        };
        let Some(bwd) = track_point_lk(&next_pyr, &prev_pyr, fwd, DEFAULT_LK_WINDOW_RADIUS, DEFAULT_LK_ITERS)
        else {
            continue;
        };
        if dist2(pt, bwd) <= DEFAULT_FB_MAX_ERR_PX {
            src_ok.push(pt);
            dst_ok.push(fwd);
        }
    }

    if src_ok.is_empty() {
        return (*prev_quad, 0.0);
    }

    let w = prev.width as f32;
    let h = prev.height as f32;
    let corners_px = prev_quad.to_pixels(w, h);

    let median_translate = |pts_src: &[[f32; 2]], pts_dst: &[[f32; 2]]| -> [[f32; 2]; 4] {
        let mut dxs: Vec<f32> = pts_src.iter().zip(pts_dst.iter()).map(|(s, d)| d[0] - s[0]).collect();
        let mut dys: Vec<f32> = pts_src.iter().zip(pts_dst.iter()).map(|(s, d)| d[1] - s[1]).collect();
        dxs.sort_by(|a, b| a.total_cmp(b));
        dys.sort_by(|a, b| a.total_cmp(b));
        let mdx = dxs[dxs.len() / 2];
        let mdy = dys[dys.len() / 2];
        [
            [corners_px[0][0] + mdx, corners_px[0][1] + mdy],
            [corners_px[1][0] + mdx, corners_px[1][1] + mdy],
            [corners_px[2][0] + mdx, corners_px[2][1] + mdy],
            [corners_px[3][0] + mdx, corners_px[3][1] + mdy],
        ]
    };

    match mode {
        TrackMode::PlanarQuad => {
            if let Some((hom, inliers)) = estimate_homography_ransac(&src_ok, &dst_ok, 180, 1.5) {
                if inliers.len() >= 6 {
                    let mut next_px = [[0.0f32; 2]; 4];
                    let mut ok = true;
                    for i in 0..4 {
                        match apply_homography(&hom, corners_px[i]) {
                            Some(p) => next_px[i] = p,
                            None => {
                                ok = false;
                                break;
                            }
                        }
                    }
                    if ok && is_valid_quad_step(&corners_px, &next_px, w, h) {
                        let confidence = (inliers.len() as f32 / attempted).clamp(0.0, 1.0);
                        return (PlanarQuad::from_pixels(next_px, w, h), confidence);
                    }
                }
            }
            if let Some((sim, inliers)) = estimate_similarity_ransac(&src_ok, &dst_ok, 140, 1.5) {
                // Graceful fallback when homography is noisy/degenerate: rigid similarity cannot shear or collapse.
                let next_px = [
                    apply_similarity(&sim, corners_px[0]),
                    apply_similarity(&sim, corners_px[1]),
                    apply_similarity(&sim, corners_px[2]),
                    apply_similarity(&sim, corners_px[3]),
                ];
                if is_valid_quad_step(&corners_px, &next_px, w, h) {
                    let confidence = (inliers.len() as f32 / attempted).clamp(0.0, 1.0) * 0.85;
                    return (PlanarQuad::from_pixels(next_px, w, h), confidence);
                }
            }
            let next_px = median_translate(&src_ok, &dst_ok);
            let confidence = (src_ok.len() as f32 / attempted).clamp(0.0, 1.0) * 0.5;
            (PlanarQuad::from_pixels(next_px, w, h), confidence)
        }
        TrackMode::Point2D => {
            if let Some((sim, inliers)) = estimate_similarity_ransac(&src_ok, &dst_ok, 150, 1.5) {
                let next_px = [
                    apply_similarity(&sim, corners_px[0]),
                    apply_similarity(&sim, corners_px[1]),
                    apply_similarity(&sim, corners_px[2]),
                    apply_similarity(&sim, corners_px[3]),
                ];
                if is_valid_quad_step(&corners_px, &next_px, w, h) {
                    let confidence = (inliers.len() as f32 / attempted).clamp(0.0, 1.0);
                    return (PlanarQuad::from_pixels(next_px, w, h), confidence);
                }
            }
            let next_px = median_translate(&src_ok, &dst_ok);
            let confidence = (src_ok.len() as f32 / attempted).clamp(0.0, 1.0) * 0.6;
            (PlanarQuad::from_pixels(next_px, w, h), confidence)
        }
    }
}

fn quad_area_px(q: &[[f32; 2]; 4]) -> f32 {
    let mut sum = 0.0f32;
    for i in 0..4 {
        let a = q[i];
        let b = q[(i + 1) % 4];
        sum += a[0] * b[1] - b[0] * a[1];
    }
    0.5 * sum.abs()
}

fn is_convex_quad_px(q: &[[f32; 2]; 4]) -> bool {
    let mut sign = 0.0f32;
    for i in 0..4 {
        let a = q[i];
        let b = q[(i + 1) % 4];
        let c = q[(i + 2) % 4];
        let cross = (b[0] - a[0]) * (c[1] - b[1]) - (b[1] - a[1]) * (c[0] - b[0]);
        if cross.abs() < 1e-3 {
            return false;
        }
        if sign == 0.0 {
            sign = cross;
        } else if (cross > 0.0) != (sign > 0.0) {
            return false;
        }
    }
    true
}

/// Rejects physically implausible single-frame quad explosions, flips, or collapses.
fn is_valid_quad_step(prev: &[[f32; 2]; 4], next: &[[f32; 2]; 4], w: f32, h: f32) -> bool {
    if !is_convex_quad_px(next) {
        return false;
    }
    let prev_area = quad_area_px(prev).max(1.0);
    let next_area = quad_area_px(next);
    let ratio = next_area / prev_area;
    if !(0.75..=1.35).contains(&ratio) {
        return false;
    }
    let max_step = (w * w + h * h).sqrt() * 0.25;
    for i in 0..4 {
        if !next[i][0].is_finite() || !next[i][1].is_finite() {
            return false;
        }
        if dist2(prev[i], next[i]) > max_step {
            return false;
        }
    }
    true
}


const NCC_GRID: usize = 20;
const NCC_COARSE_STRIDE: i32 = 3;

struct NccTemplate {
    /// Zero-mean, unit-norm template samples (`NCC_GRID * NCC_GRID`).
    norm_vals: Vec<f32>,
    /// Box width and height in pixels.
    box_w: f32,
    box_h: f32,
    valid: bool,
}

fn extract_ncc_template(frame: &LumaFrame, quad: &PlanarQuad) -> NccTemplate {
    let w = frame.width as f32;
    let h = frame.height as f32;
    let (min_n, max_n) = quad.bounding_box();
    let x0 = min_n[0] * w;
    let y0 = min_n[1] * h;
    let box_w = ((max_n[0] - min_n[0]) * w).max(4.0);
    let box_h = ((max_n[1] - min_n[1]) * h).max(4.0);

    let count = NCC_GRID * NCC_GRID;
    let mut vals = Vec::with_capacity(count);
    let mut sum = 0.0f64;
    let denom = (NCC_GRID - 1) as f32;
    for j in 0..NCC_GRID {
        let v = j as f32 / denom;
        let py = y0 + v * box_h;
        for i in 0..NCC_GRID {
            let u = i as f32 / denom;
            let px = x0 + u * box_w;
            let val = frame.sample_bilinear(px, py);
            vals.push(val);
            sum += val as f64;
        }
    }
    let mean = (sum / count as f64) as f32;
    let mut sq_sum = 0.0f64;
    for v in &mut vals {
        *v -= mean;
        sq_sum += (*v as f64) * (*v as f64);
    }
    let norm = sq_sum.sqrt();
    if norm < 1e-4 {
        return NccTemplate {
            norm_vals: vec![0.0; count],
            box_w,
            box_h,
            valid: false,
        };
    }
    let inv_norm = (1.0 / norm) as f32;
    for v in &mut vals {
        *v *= inv_norm;
    }
    NccTemplate {
        norm_vals: vals,
        box_w,
        box_h,
        valid: true,
    }
}

fn eval_ncc_at(
    frame: &LumaFrame,
    tpl: &NccTemplate,
    x0: f32,
    y0: f32,
    grid_step: usize,
) -> f32 {
    let denom = (NCC_GRID - 1) as f32;
    let mut sum_i = 0.0f64;
    let mut sum_i2 = 0.0f64;
    let mut sum_ti = 0.0f64;
    let mut sum_t = 0.0f64;
    let mut sum_t2 = 0.0f64;
    let mut n = 0usize;

    let mut j = 0usize;
    while j < NCC_GRID {
        let py = y0 + (j as f32 / denom) * tpl.box_h;
        let row = j * NCC_GRID;
        let mut i = 0usize;
        while i < NCC_GRID {
            let px = x0 + (i as f32 / denom) * tpl.box_w;
            let iv = frame.sample_bilinear(px, py) as f64;
            let tv = tpl.norm_vals[row + i] as f64;
            sum_i += iv;
            sum_i2 += iv * iv;
            sum_ti += tv * iv;
            sum_t += tv;
            sum_t2 += tv * tv;
            n += 1;
            i += grid_step;
        }
        j += grid_step;
    }
    if n < 4 {
        return -1.0;
    }
    let nf = n as f64;
    let num = sum_ti - (sum_t * sum_i) / nf;
    let var_i = (sum_i2 - (sum_i * sum_i) / nf).max(0.0);
    let var_t = (sum_t2 - (sum_t * sum_t) / nf).max(0.0);
    let den = (var_i * var_t).sqrt();
    if den < 1e-6 {
        return -1.0;
    }
    (num / den).clamp(-1.0, 1.0) as f32
}

/// CapCut / After Effects-style 2D template tracker using coarse-to-fine Zero-Mean NCC
/// with sub-pixel parabolic refinement. Pure rigid translation: never twists or collapses.
fn track_box_ncc(
    next: &LumaFrame,
    prev_quad: &PlanarQuad,
    tpl: &NccTemplate,
) -> (PlanarQuad, f32) {
    if !tpl.valid || next.width < 8 || next.height < 8 {
        return (*prev_quad, 0.0);
    }
    let w = next.width as f32;
    let h = next.height as f32;
    let (min_n, _) = prev_quad.bounding_box();
    let base_x0 = min_n[0] * w;
    let base_y0 = min_n[1] * h;

    let search_r = ((w.min(h) * 0.14).round() as i32).clamp(16, 44);
    let min_dx = (-base_x0).ceil() as i32;
    let max_dx = (w - tpl.box_w - base_x0).floor() as i32;
    let min_dy = (-base_y0).ceil() as i32;
    let max_dy = (h - tpl.box_h - base_y0).floor() as i32;

    let lo_x = (-search_r).max(min_dx);
    let hi_x = search_r.min(max_dx);
    let lo_y = (-search_r).max(min_dy);
    let hi_y = search_r.min(max_dy);
    if lo_x > hi_x || lo_y > hi_y {
        return (*prev_quad, 0.0);
    }

    // Pass 1: coarse search (stride 3px, 10x10 sub-grid).
    let mut best_cx = 0i32;
    let mut best_cy = 0i32;
    let mut best_coarse = -2.0f32;
    let mut dy = lo_y;
    while dy <= hi_y {
        let mut dx = lo_x;
        while dx <= hi_x {
            let score = eval_ncc_at(next, tpl, base_x0 + dx as f32, base_y0 + dy as f32, 2);
            if score > best_coarse {
                best_coarse = score;
                best_cx = dx;
                best_cy = dy;
            }
            dx += NCC_COARSE_STRIDE;
        }
        dy += NCC_COARSE_STRIDE;
    }

    // Pass 2: fine 1px search around coarse peak using full 20x20 template.
    let f_lo_x = (best_cx - NCC_COARSE_STRIDE).max(lo_x);
    let f_hi_x = (best_cx + NCC_COARSE_STRIDE).min(hi_x);
    let f_lo_y = (best_cy - NCC_COARSE_STRIDE).max(lo_y);
    let f_hi_y = (best_cy + NCC_COARSE_STRIDE).min(hi_y);

    let mut best_fx = best_cx;
    let mut best_fy = best_cy;
    let mut best_score = -2.0f32;
    for y in f_lo_y..=f_hi_y {
        for x in f_lo_x..=f_hi_x {
            let score = eval_ncc_at(next, tpl, base_x0 + x as f32, base_y0 + y as f32, 1);
            if score > best_score {
                best_score = score;
                best_fx = x;
                best_fy = y;
            }
        }
    }

    // Hold position if correlation is too low (occlusion / severe motion blur).
    if best_score < 0.30 {
        return (*prev_quad, best_score.max(0.0));
    }

    // Sub-pixel parabolic refinement in X and Y.
    let s_xm = eval_ncc_at(next, tpl, base_x0 + (best_fx - 1) as f32, base_y0 + best_fy as f32, 1);
    let s_xp = eval_ncc_at(next, tpl, base_x0 + (best_fx + 1) as f32, base_y0 + best_fy as f32, 1);
    let s_ym = eval_ncc_at(next, tpl, base_x0 + best_fx as f32, base_y0 + (best_fy - 1) as f32, 1);
    let s_yp = eval_ncc_at(next, tpl, base_x0 + best_fx as f32, base_y0 + (best_fy + 1) as f32, 1);

    let denom_x = 2.0 * (s_xm - 2.0 * best_score + s_xp);
    let sub_x = if denom_x.abs() > 1e-5 {
        ((s_xm - s_xp) / denom_x).clamp(-0.5, 0.5)
    } else {
        0.0
    };
    let denom_y = 2.0 * (s_ym - 2.0 * best_score + s_yp);
    let sub_y = if denom_y.abs() > 1e-5 {
        ((s_ym - s_yp) / denom_y).clamp(-0.5, 0.5)
    } else {
        0.0
    };

    let dnx = (best_fx as f32 + sub_x) / w;
    let dny = (best_fy as f32 + sub_y) / h;
    let next_quad = PlanarQuad {
        tl: [prev_quad.tl[0] + dnx, prev_quad.tl[1] + dny],
        tr: [prev_quad.tr[0] + dnx, prev_quad.tr[1] + dny],
        br: [prev_quad.br[0] + dnx, prev_quad.br[1] + dny],
        bl: [prev_quad.bl[0] + dnx, prev_quad.bl[1] + dny],
    };
    let confidence = ((best_score - 0.25) / 0.75).clamp(0.0, 1.0);
    (next_quad, confidence)
}

/// Tracks a sequence of `(time, LumaFrame)` frames starting from `reference_quad`.
/// Each returned `TrackSample` decomposes the tracked quad into `center`,
/// `scale` (relative to `reference_quad` edge lengths), `rotation_deg` (delta from
/// `reference_quad`), and `confidence`.
pub fn track_sequence(
    frames: &[(f64, LumaFrame)],
    reference_quad: PlanarQuad,
    mode: TrackMode,
) -> Vec<TrackSample> {
    if frames.is_empty() {
        return Vec::new();
    }

    let mut samples = Vec::with_capacity(frames.len());
    let mut cur_quad = reference_quad;

    samples.push(TrackSample {
        time: frames[0].0,
        quad: cur_quad,
        center: cur_quad.center(),
        scale: [1.0, 1.0],
        rotation_deg: 0.0,
        confidence: 1.0,
    });

    {
        // CapCut / AE-style 2D template tracking: anchor on reference template to prevent drift,
        // with gentle adaptive blend so gradual appearance/lighting changes stay locked.
        let ref_tpl = extract_ncc_template(&frames[0].1, &reference_quad);
        let mut active_tpl = NccTemplate {
            norm_vals: ref_tpl.norm_vals.clone(),
            box_w: ref_tpl.box_w,
            box_h: ref_tpl.box_h,
            valid: ref_tpl.valid,
        };
        for idx in 1..frames.len() {
            let (next_quad, conf) = if active_tpl.valid {
                track_box_ncc(&frames[idx].1, &cur_quad, &active_tpl)
            } else {
                track_frame_pair(&frames[idx - 1].1, &frames[idx].1, &cur_quad, mode)
            };
            cur_quad = next_quad;
            // Gently blend current frame into active template when lock is strong, anchored to ref_tpl.
            if active_tpl.valid && conf >= 0.72 {
                let cur_tpl = extract_ncc_template(&frames[idx].1, &cur_quad);
                if cur_tpl.valid && cur_tpl.norm_vals.len() == ref_tpl.norm_vals.len() {
                    let mut sq = 0.0f64;
                    for i in 0..active_tpl.norm_vals.len() {
                        let blended = 0.75 * ref_tpl.norm_vals[i] + 0.25 * cur_tpl.norm_vals[i];
                        active_tpl.norm_vals[i] = blended;
                        sq += (blended as f64) * (blended as f64);
                    }
                    let norm = sq.sqrt();
                    if norm > 1e-4 {
                        let inv = (1.0 / norm) as f32;
                        for v in &mut active_tpl.norm_vals {
                            *v *= inv;
                        }
                    }
                }
            }
            samples.push(TrackSample {
                time: frames[idx].0,
                quad: cur_quad,
                center: cur_quad.center(),
                scale: [1.0, 1.0],
                rotation_deg: 0.0,
                confidence: conf,
            });
        }
        return samples;
    }
}

fn find_reference_sample(samples: &[TrackSample], reference_time: f64) -> &TrackSample {
    samples
        .iter()
        .min_by(|a, b| {
            (a.time - reference_time)
                .abs()
                .total_cmp(&(b.time - reference_time).abs())
        })
        .expect("samples checked non-empty")
}

/// Applies a solved `MotionTrack` to a target `Node`.
///
/// - `TrackApplyMode::Transform`: writes keyframed `frame.x`, `frame.y`, and optionally
///   `transform.scale.x`, `transform.scale.y`, and `transform.rotation` preserving the
///   target node's offset at `track.reference_time`.
/// - `TrackApplyMode::CornerPin`: attaches a 2×2 `WarpMesh` (`target.style.warp`) relative
///   to the tracked quad's bounding box at `track.reference_time`, plus keyframed
///   `frame.x`, `frame.y`, `frame.width`, `frame.height`, and optional `transform.rotation`.
pub fn apply_track_to_node(
    track: &MotionTrack,
    target: &mut Node,
    scene_width: f32,
    scene_height: f32,
    apply_mode: TrackApplyMode,
    include_scale: bool,
    include_rotation: bool,
) -> Result<(), String> {
    if track.samples.is_empty() {
        return Err("MotionTrack has no samples to apply".to_string());
    }
    if scene_width <= 0.0 || scene_height <= 0.0 {
        return Err("Scene dimensions must be positive".to_string());
    }

    let mut samples = track.samples.clone();
    samples.sort_by(|a, b| a.time.total_cmp(&b.time));
    let ref_sample = find_reference_sample(&samples, track.reference_time);
    let node_start = target.timing.start;

    match apply_mode {
        TrackApplyMode::Transform => {
            let base_x = target.frame.x.resolve_or(scene_width, 0.0);
            let base_y = target.frame.y.resolve_or(scene_height, 0.0);
            let base_sx = target.transform.scale.x;
            let base_sy = target.transform.scale.y;
            let base_rot = target.transform.rotation;

            let ref_cx = ref_sample.center[0] * scene_width;
            let ref_cy = ref_sample.center[1] * scene_height;
            let offset_x = base_x - ref_cx;
            let offset_y = base_y - ref_cy;

            let mut tx = Track::new();
            let mut ty = Track::new();
            let mut tsx = Track::new();
            let mut tsy = Track::new();
            let mut trot = Track::new();

            for s in &samples {
                let local_t = (s.time - node_start).max(0.0);
                let x = s.center[0] * scene_width + offset_x;
                let y = s.center[1] * scene_height + offset_y;
                tx.keyframes.push(TrackKeyframe::new(local_t, x));
                ty.keyframes.push(TrackKeyframe::new(local_t, y));
                if include_scale {
                    tsx.keyframes
                        .push(TrackKeyframe::new(local_t, base_sx * s.scale[0]));
                    tsy.keyframes
                        .push(TrackKeyframe::new(local_t, base_sy * s.scale[1]));
                }
                if include_rotation {
                    trot.keyframes
                        .push(TrackKeyframe::new(local_t, base_rot + s.rotation_deg));
                }
            }

            target.anim.tracks.insert(prop::FRAME_X.to_string(), tx);
            target.anim.tracks.insert(prop::FRAME_Y.to_string(), ty);
            if include_scale {
                target
                    .anim
                    .tracks
                    .insert(prop::TRANSFORM_SCALE_X.to_string(), tsx);
                target
                    .anim
                    .tracks
                    .insert(prop::TRANSFORM_SCALE_Y.to_string(), tsy);
            }
            if include_rotation {
                target
                    .anim
                    .tracks
                    .insert(prop::TRANSFORM_ROTATION.to_string(), trot);
            }
        }
        TrackApplyMode::CornerPin => {
            let (ref_min, ref_max) = ref_sample.quad.bounding_box();
            let ref_min_x = ref_min[0] * scene_width;
            let ref_min_y = ref_min[1] * scene_height;
            let ref_w = ((ref_max[0] - ref_min[0]) * scene_width).max(1.0);
            let ref_h = ((ref_max[1] - ref_min[1]) * scene_height).max(1.0);

            let to_local = |p: [f32; 2]| -> Vec2 {
                Vec2::new(
                    (p[0] * scene_width - ref_min_x) / ref_w,
                    (p[1] * scene_height - ref_min_y) / ref_h,
                )
            };

            // WarpMesh 2×2 row-major order: [tl, tr, bl, br].
            let warp = WarpMesh {
                cols: 2,
                rows: 2,
                points: vec![
                    to_local(ref_sample.quad.tl),
                    to_local(ref_sample.quad.tr),
                    to_local(ref_sample.quad.bl),
                    to_local(ref_sample.quad.br),
                ],
                intensity: Bindable::Static(1.0),
            };
            target.style.warp = Some(warp);
            target.frame.x = Length::Px(ref_min_x);
            target.frame.y = Length::Px(ref_min_y);
            target.frame.width = SizeSpec::px(ref_w);
            target.frame.height = SizeSpec::px(ref_h);

            let base_rot = target.transform.rotation;
            let mut tx = Track::new();
            let mut ty = Track::new();
            let mut tw = Track::new();
            let mut th = Track::new();
            let mut trot = Track::new();

            for s in &samples {
                let local_t = (s.time - node_start).max(0.0);
                let (bmin, bmax) = s.quad.bounding_box();
                let x = bmin[0] * scene_width;
                let y = bmin[1] * scene_height;
                let w = ((bmax[0] - bmin[0]) * scene_width).max(1.0);
                let h = ((bmax[1] - bmin[1]) * scene_height).max(1.0);
                tx.keyframes.push(TrackKeyframe::new(local_t, x));
                ty.keyframes.push(TrackKeyframe::new(local_t, y));
                if include_scale {
                    tw.keyframes.push(TrackKeyframe::new(local_t, w));
                    th.keyframes.push(TrackKeyframe::new(local_t, h));
                }
                if include_rotation {
                    trot.keyframes
                        .push(TrackKeyframe::new(local_t, base_rot + s.rotation_deg));
                }
            }

            target.anim.tracks.insert(prop::FRAME_X.to_string(), tx);
            target.anim.tracks.insert(prop::FRAME_Y.to_string(), ty);
            if include_scale {
                target.anim.tracks.insert(prop::FRAME_WIDTH.to_string(), tw);
                target
                    .anim
                    .tracks
                    .insert(prop::FRAME_HEIGHT.to_string(), th);
            }
            if include_rotation {
                target
                    .anim
                    .tracks
                    .insert(prop::TRANSFORM_ROTATION.to_string(), trot);
            }
        }
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::content::{Content, ShapeGeometry};

    /// Generates a smooth, rich multi-frequency synthetic textured frame.
    fn make_textured_frame(w: u32, h: u32, warp_fn: impl Fn(f32, f32) -> (f32, f32)) -> LumaFrame {
        let mut data = Vec::with_capacity((w as usize) * (h as usize));
        for y in 0..h {
            for x in 0..w {
                let (sx, sy) = warp_fn(x as f32, y as f32);
                let v1 = (sx * 0.14).sin() * (sy * 0.14).cos();
                let v2 = (sx * 0.31 + sy * 0.19).cos() * 0.6;
                let v3 = ((sx - 80.0).powi(2) + (sy - 60.0).powi(2))
                    .sqrt()
                    .mul_add(0.22, 0.0)
                    .sin()
                    * 0.5;
                let v = (0.5 + 0.25 * (v1 + v2 + v3)).clamp(0.0, 1.0);
                data.push(v);
            }
        }
        LumaFrame::new(w, h, data)
    }

    #[test]
    fn planar_quad_geometry_helpers() {
        let q = PlanarQuad::default_centered();
        assert!((q.center()[0] - 0.5).abs() < 1e-5);
        assert!((q.center()[1] - 0.5).abs() < 1e-5);
        assert_eq!(q.bounding_box(), ([0.3, 0.3], [0.7, 0.7]));
        assert!(q.contains_point([0.5, 0.5]));
        assert!(!q.contains_point([0.1, 0.5]));
    }

    #[test]
    fn luma_from_rgba8_rec709() {
        let rgba = [255, 0, 0, 255, 0, 255, 0, 255, 0, 0, 255, 255, 255, 255, 255, 255];
        let luma = LumaFrame::from_rgba8(2, 2, &rgba);
        assert!((luma.data[0] - 0.2126).abs() < 1e-4);
        assert!((luma.data[1] - 0.7152).abs() < 1e-4);
        assert!((luma.data[2] - 0.0722).abs() < 1e-4);
        assert!((luma.data[3] - 1.0).abs() < 1e-4);
    }

    #[test]
    fn track_frame_pair_recovers_translation() {
        let w = 160u32;
        let h = 120u32;
        let dx = 5.5f32;
        let dy = -3.5f32;

        // Next frame has texture shifted by (+dx, +dy), so sampling inverse maps (x, y) -> (x - dx, y - dy).
        let prev = make_textured_frame(w, h, |x, y| (x, y));
        let next = make_textured_frame(w, h, |x, y| (x - dx, y - dy));
        let q = PlanarQuad::default_centered();

        for mode in [TrackMode::Point2D, TrackMode::PlanarQuad] {
            let (out, conf) = track_frame_pair(&prev, &next, &q, mode);
            let err_x = (out.center()[0] - q.center()[0]) * w as f32 - dx;
            let err_y = (out.center()[1] - q.center()[1]) * h as f32 - dy;
            assert!(
                conf > 0.5,
                "mode {mode:?} expected high confidence, got {conf}"
            );
            assert!(
                err_x.abs() < 1.5 && err_y.abs() < 1.5,
                "mode {mode:?} translation error too large: ({err_x}, {err_y})"
            );
        }
    }

    #[test]
    fn track_frame_pair_recovers_rotation_and_scale() {
        let w = 160u32;
        let h = 120u32;
        let cx = 80.0f32;
        let cy = 60.0f32;
        let scale = 1.06f32;
        let angle = 6.0f32.to_radians();
        let cos_a = angle.cos();
        let sin_a = angle.sin();

        let prev = make_textured_frame(w, h, |x, y| (x, y));
        // Inverse map from destination pixel back to source pixel.
        let next = make_textured_frame(w, h, |x, y| {
            let tx = (x - cx) / scale;
            let ty = (y - cy) / scale;
            (cx + cos_a * tx + sin_a * ty, cy - sin_a * tx + cos_a * ty)
        });

        let q = PlanarQuad::default_centered();
        for mode in [TrackMode::Point2D, TrackMode::PlanarQuad] {
            let (out, conf) = track_frame_pair(&prev, &next, &q, mode);
            assert!(conf > 0.4, "mode {mode:?} confidence too low: {conf}");
            let orig_px = q.to_pixels(w as f32, h as f32);
            let out_px = out.to_pixels(w as f32, h as f32);
            for i in 0..4 {
                let tx = orig_px[i][0] - cx;
                let ty = orig_px[i][1] - cy;
                let exp = [
                    cx + scale * (cos_a * tx - sin_a * ty),
                    cy + scale * (sin_a * tx + cos_a * ty),
                ];
                let err = dist2(out_px[i], exp);
                assert!(
                    err < 2.0,
                    "mode {mode:?} corner {i} error {err:.2} px (got {:?}, expected {:?})",
                    out_px[i],
                    exp
                );
            }
        }
    }

    #[test]
    fn estimate_homography_ransac_recovers_perspective_warp() {
        // Known projective homography with perspective terms.
        let h_true: [f64; 9] = [
            1.08, -0.06, 12.0, 0.05, 0.94, -8.0, 0.0007, -0.0004, 1.0,
        ];
        let mut src = Vec::new();
        let mut dst = Vec::new();
        for j in 0..5 {
            for i in 0..5 {
                let p = [20.0 + i as f32 * 30.0, 15.0 + j as f32 * 25.0];
                let q = apply_homography(&h_true, p).unwrap();
                src.push(p);
                dst.push(q);
            }
        }
        // Inject 20% gross outliers to verify RANSAC robustness.
        for k in [2usize, 7, 13, 19, 23] {
            dst[k] = [dst[k][0] + 45.0, dst[k][1] - 35.0];
        }

        let (h_est, inliers) =
            estimate_homography_ransac(&src, &dst, 200, 1.5).expect("RANSAC should succeed");
        assert!(inliers.len() >= 18, "expected >=18 inliers, got {}", inliers.len());

        let corners = [[20.0, 15.0], [140.0, 15.0], [140.0, 115.0], [20.0, 115.0]];
        for c in corners {
            let exp = apply_homography(&h_true, c).unwrap();
            let got = apply_homography(&h_est, c).unwrap();
            let err = dist2(got, exp);
            assert!(err < 1.5, "corner error {err:.3} px (got {got:?}, expected {exp:?})");
        }
    }

    #[test]
    fn apply_track_to_node_transform_and_corner_pin() {
        let q0 = PlanarQuad::default_centered();
        let q1 = PlanarQuad {
            tl: [0.35, 0.32],
            tr: [0.75, 0.30],
            br: [0.78, 0.72],
            bl: [0.32, 0.70],
        };
        let track = MotionTrack {
            id: Uuid::new_v4(),
            name: "LogoTrack".to_string(),
            source_node_id: Uuid::new_v4(),
            mode: TrackMode::PlanarQuad,
            reference_time: 0.0,
            reference_quad: q0,
            samples: vec![
                TrackSample {
                    time: 0.0,
                    quad: q0,
                    center: q0.center(),
                    scale: [1.0, 1.0],
                    rotation_deg: 0.0,
                    confidence: 1.0,
                },
                TrackSample {
                    time: 1.0,
                    quad: q1,
                    center: q1.center(),
                    scale: [1.1, 1.05],
                    rotation_deg: 4.5,
                    confidence: 0.9,
                },
            ],
            attached_target_ids: Vec::new(),
        };

        // Transform mode
        let mut node_t = Node::new("Sticker", Content::Shape(ShapeGeometry::Rect))
            .with_frame(crate::scene::Frame::rect(520.0, 480.0, 100.0, 100.0));
        apply_track_to_node(
            &track,
            &mut node_t,
            1000.0,
            1000.0,
            TrackApplyMode::Transform,
            true,
            true,
        )
        .unwrap();
        assert!(node_t.anim.tracks.contains_key(prop::FRAME_X));
        assert!(node_t.anim.tracks.contains_key(prop::FRAME_Y));
        assert!(node_t.anim.tracks.contains_key(prop::TRANSFORM_SCALE_X));
        assert!(node_t.anim.tracks.contains_key(prop::TRANSFORM_SCALE_Y));
        assert!(node_t.anim.tracks.contains_key(prop::TRANSFORM_ROTATION));
        // Preserves offset at reference_time = 0.0 (frame.x == 520.0).
        let x0 = node_t.anim.tracks[prop::FRAME_X].evaluate(0.0, 2.0).unwrap().as_f32().unwrap();
        assert!((x0 - 520.0).abs() < 1e-3);

        // CornerPin mode
        let mut node_cp = Node::new("Screen", Content::Shape(ShapeGeometry::Rect))
            .with_frame(crate::scene::Frame::rect(0.0, 0.0, 200.0, 200.0));
        apply_track_to_node(
            &track,
            &mut node_cp,
            1000.0,
            1000.0,
            TrackApplyMode::CornerPin,
            true,
            true,
        )
        .unwrap();
        let warp = node_cp.style.warp.as_ref().expect("CornerPin must attach WarpMesh");
        assert_eq!(warp.cols, 2);
        assert_eq!(warp.rows, 2);
        assert_eq!(warp.points.len(), 4);
        assert!(warp.is_valid());
        assert!(node_cp.anim.tracks.contains_key(prop::FRAME_X));
        assert!(node_cp.anim.tracks.contains_key(prop::FRAME_Y));
        assert!(node_cp.anim.tracks.contains_key(prop::FRAME_WIDTH));
        assert!(node_cp.anim.tracks.contains_key(prop::FRAME_HEIGHT));
        assert!(node_cp.anim.tracks.contains_key(prop::TRANSFORM_ROTATION));
    }
}
