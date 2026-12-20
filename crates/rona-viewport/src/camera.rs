//! Kamera 2D untuk pan, zoom-ke-kursor, fit-to-viewport, dan konversi koordinat
//! layar (*screen-space*) ↔ dunia `Scene` (*world-space*).

use rona_core::{Rect2D, Vec2};
use serde::{Deserialize, Serialize};

/// Kamera viewport 2D yang bekerja konsisten untuk desain grafis maupun preview video.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Camera2D {
    /// Offset pan dalam koordinat layar logis (px) dari pojok kiri-atas viewport ke origin `(0, 0)` Scene.
    pub pan: Vec2,
    /// Faktor perbesaran (`1.0` = 100%, `0.25` = 25%, `4.0` = 400%).
    pub zoom: f32,
    /// Batas zoom minimum.
    pub min_zoom: f32,
    /// Batas zoom maksimum.
    pub max_zoom: f32,
    /// Ukuran viewport dalam piksel logis `(width, height)`.
    pub viewport_size: (u32, u32),
    /// Faktor DPI layar (`1.0` standar, `2.0` Retina/HiDPI).
    pub scale_factor: f32,
}


/// Geometri satu sumbu scrollbar viewport dalam ruang ternormalisasi (`0.0..=1.0`)
/// agar frontend (React/Tauri/WASM/egui) cukup memvisualisasikannya tanpa hitung ulang kamera.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub struct ScrollbarAxis {
    pub visible: bool,
    /// Posisi awal thumb (`0.0..=1.0 - thumb_size`).
    pub thumb_start: f32,
    /// Panjang proporsional thumb (`0.08..=1.0`).
    pub thumb_size: f32,
}

/// Data scrollbar horizontal & vertikal siap-gambar dari `Camera2D`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub struct ViewportScrollbars {
    pub x: ScrollbarAxis,
    pub y: ScrollbarAxis,
}

impl Default for Camera2D {
    fn default() -> Self {
        Self::new(1280, 720)
    }
}

impl Camera2D {
    pub fn new(viewport_w: u32, viewport_h: u32) -> Self {
        Self {
            pan: Vec2::ZERO,
            zoom: 1.0,
            min_zoom: 0.05,
            max_zoom: 32.0,
            viewport_size: (viewport_w.max(1), viewport_h.max(1)),
            scale_factor: 1.0,
        }
    }

    pub fn set_viewport(&mut self, width: u32, height: u32, scale_factor: f32) {
        self.viewport_size = (width.max(1), height.max(1));
        if scale_factor.is_finite() {
            self.scale_factor = scale_factor.clamp(0.5, 8.0);
        }
    }

    /// Ukuran fisik buffer render (px) dengan memperhitungkan `scale_factor`.
    pub fn physical_size(&self) -> (u32, u32) {
        let w = ((self.viewport_size.0 as f32) * self.scale_factor).round().max(1.0) as u32;
        let h = ((self.viewport_size.1 as f32) * self.scale_factor).round().max(1.0) as u32;
        (w, h)
    }

    /// Menyesuaikan zoom & pan agar seluruh kotak `Scene` pas di tengah viewport dengan padding (px).
    pub fn fit_scene(&mut self, scene_w: u32, scene_h: u32, padding_px: f32) {
        let sw = (scene_w.max(1)) as f32;
        let sh = (scene_h.max(1)) as f32;
        let vw = self.viewport_size.0 as f32;
        let vh = self.viewport_size.1 as f32;
        let avail_w = (vw - padding_px * 2.0).max(16.0);
        let avail_h = (vh - padding_px * 2.0).max(16.0);

        let fit_zoom = (avail_w / sw).min(avail_h / sh).clamp(self.min_zoom, self.max_zoom);
        self.zoom = fit_zoom;
        self.pan = Vec2::new((vw - sw * fit_zoom) * 0.5, (vh - sh * fit_zoom) * 0.5);
    }


    /// Menyesuaikan zoom & pan agar `rect` dunia (mis. objek terpilih) pas di tengah viewport.
    pub fn fit_rect(&mut self, rect: Rect2D, padding_px: f32) {
        let rw = rect.width().max(1.0);
        let rh = rect.height().max(1.0);
        let vw = self.viewport_size.0 as f32;
        let vh = self.viewport_size.1 as f32;
        let avail_w = (vw - padding_px * 2.0).max(16.0);
        let avail_h = (vh - padding_px * 2.0).max(16.0);

        let fit_zoom = (avail_w / rw).min(avail_h / rh).clamp(self.min_zoom, self.max_zoom);
        let rcx = (rect.min_x + rect.max_x) * 0.5;
        let rcy = (rect.min_y + rect.max_y) * 0.5;
        self.zoom = fit_zoom;
        self.pan = Vec2::new(vw * 0.5 - rcx * fit_zoom, vh * 0.5 - rcy * fit_zoom);
    }

    /// Mengatur zoom ke nilai absolut (`target_zoom`, mis. `1.0` = 100%) sambil menjaga titik tengah viewport tetap diam.
    pub fn set_zoom_centered(&mut self, target_zoom: f32) {
        if !target_zoom.is_finite() || target_zoom <= 0.0 {
            return;
        }
        let anchor = Vec2::new(
            self.viewport_size.0 as f32 * 0.5,
            self.viewport_size.1 as f32 * 0.5,
        );
        let world_center = self.screen_to_world(anchor);
        self.zoom = target_zoom.clamp(self.min_zoom, self.max_zoom);
        self.pan = Vec2::new(
            anchor.x - world_center.x * self.zoom,
            anchor.y - world_center.y * self.zoom,
        );
    }

    /// Menghitung rentang virtual ruang kerja untuk scrollbar (union `content_bounds` + overscroll + area terlihat).
    fn scroll_bounds(&self, content_bounds: Rect2D) -> (Rect2D, Rect2D) {
        let vis = self.visible_world_bounds();
        let pad_x = vis.width().max(1.0) * 0.35;
        let pad_y = vis.height().max(1.0) * 0.35;
        let total = Rect2D::new(
            (content_bounds.min_x - pad_x).min(vis.min_x),
            (content_bounds.min_y - pad_y).min(vis.min_y),
            (content_bounds.max_x + pad_x).max(vis.max_x),
            (content_bounds.max_y + pad_y).max(vis.max_y),
        );
        (vis, total)
    }

    /// Menghitung data scrollbar X/Y ternormalisasi untuk divisualisasikan oleh frontend.
    pub fn compute_scrollbars(&self, content_bounds: Rect2D) -> ViewportScrollbars {
        let (vis, total) = self.scroll_bounds(content_bounds);
        let calc_axis = |vis_min: f32, vis_max: f32, content_min: f32, content_max: f32, tot_min: f32, tot_max: f32| {
            let view_span = (vis_max - vis_min).max(1.0);
            let tot_span = (tot_max - tot_min).max(view_span);
            let overflows = content_min < vis_min - 1.0 || content_max > vis_max + 1.0;
            if !overflows || tot_span <= view_span + 1.0 {
                return ScrollbarAxis {
                    visible: false,
                    thumb_start: 0.0,
                    thumb_size: 1.0,
                };
            }
            let thumb_size = (view_span / tot_span).clamp(0.08, 1.0);
            let max_scroll = (tot_span - view_span).max(1e-4);
            let scroll_ratio = ((vis_min - tot_min) / max_scroll).clamp(0.0, 1.0);
            ScrollbarAxis {
                visible: true,
                thumb_start: scroll_ratio * (1.0 - thumb_size),
                thumb_size,
            }
        };

        ViewportScrollbars {
            x: calc_axis(
                vis.min_x,
                vis.max_x,
                content_bounds.min_x,
                content_bounds.max_x,
                total.min_x,
                total.max_x,
            ),
            y: calc_axis(
                vis.min_y,
                vis.max_y,
                content_bounds.min_y,
                content_bounds.max_y,
                total.min_y,
                total.max_y,
            ),
        }
    }

    /// Menggeser kamera ke posisi scroll ternormalisasi (`0.0..=1.0`, dari awal hingga akhir track).
    pub fn scroll_to_norm(
        &mut self,
        content_bounds: Rect2D,
        norm_x: Option<f32>,
        norm_y: Option<f32>,
    ) {
        let (vis, total) = self.scroll_bounds(content_bounds);
        if let Some(nx) = norm_x.filter(|v| v.is_finite()) {
            let view_w = vis.width().max(1.0);
            let max_scroll_x = (total.width() - view_w).max(0.0);
            let target_vis_min_x = total.min_x + nx.clamp(0.0, 1.0) * max_scroll_x;
            self.pan.x = -target_vis_min_x * self.zoom;
        }
        if let Some(ny) = norm_y.filter(|v| v.is_finite()) {
            let view_h = vis.height().max(1.0);
            let max_scroll_y = (total.height() - view_h).max(0.0);
            let target_vis_min_y = total.min_y + ny.clamp(0.0, 1.0) * max_scroll_y;
            self.pan.y = -target_vis_min_y * self.zoom;
        }
    }

    /// Menggeser kamera sebesar `delta_screen` (piksel layar logis).
    pub fn pan_by(&mut self, delta_screen: Vec2) {
        if delta_screen.x.is_finite() && delta_screen.y.is_finite() {
            self.pan.x += delta_screen.x;
            self.pan.y += delta_screen.y;
        }
    }

    /// Melakukan zoom relatif terhadap titik kursor `screen_anchor` agar titik di bawah kursor tetap diam.
    pub fn zoom_at(&mut self, screen_anchor: Vec2, zoom_factor: f32) {
        if !zoom_factor.is_finite()
            || zoom_factor <= 0.0
            || !screen_anchor.x.is_finite()
            || !screen_anchor.y.is_finite()
        {
            return;
        }
        let world_before = self.screen_to_world(screen_anchor);
        self.zoom = (self.zoom * zoom_factor).clamp(self.min_zoom, self.max_zoom);
        self.pan = Vec2::new(
            screen_anchor.x - world_before.x * self.zoom,
            screen_anchor.y - world_before.y * self.zoom,
        );
    }

    /// Mengonversi titik layar logis ke koordinat dunia `Scene`.
    #[inline]
    pub fn screen_to_world(&self, screen: Vec2) -> Vec2 {
        let inv = 1.0 / self.zoom.max(1e-5);
        Vec2::new((screen.x - self.pan.x) * inv, (screen.y - self.pan.y) * inv)
    }

    /// Mengonversi titik dunia `Scene` ke koordinat layar logis.
    #[inline]
    pub fn world_to_screen(&self, world: Vec2) -> Vec2 {
        Vec2::new(world.x * self.zoom + self.pan.x, world.y * self.zoom + self.pan.y)
    }

    /// Mengonversi `Rect2D` dunia ke `Rect2D` layar.
    pub fn world_rect_to_screen(&self, rect: Rect2D) -> Rect2D {
        let tl = self.world_to_screen(Vec2::new(rect.min_x, rect.min_y));
        let br = self.world_to_screen(Vec2::new(rect.max_x, rect.max_y));
        Rect2D::new(tl.x, tl.y, br.x, br.y)
    }

    /// Mengonversi jarak piksel layar (mis. threshold magnet 6px) menjadi jarak koordinat dunia.
    #[inline]
    pub fn screen_dist_to_world(&self, px: f32) -> f32 {
        px / self.zoom.max(1e-5)
    }

    /// Kotak dunia yang saat ini terlihat di dalam viewport (untuk culling/grid).
    pub fn visible_world_bounds(&self) -> Rect2D {
        let tl = self.screen_to_world(Vec2::ZERO);
        let br = self.screen_to_world(Vec2::new(
            self.viewport_size.0 as f32,
            self.viewport_size.1 as f32,
        ));
        Rect2D::new(tl.x, tl.y, br.x, br.y)
    }

    /// Irisan area layar yang terlihat dengan batas kotak `Scene` (`0..scene_w`, `0..scene_h`),
    /// berguna untuk viewport-clipped / tiled rendering pada zoom tinggi.
    pub fn visible_scene_crop(&self, scene_w: u32, scene_h: u32) -> Option<Rect2D> {
        let vis = self.visible_world_bounds();
        let min_x = vis.min_x.max(0.0);
        let min_y = vis.min_y.max(0.0);
        let max_x = vis.max_x.min(scene_w.max(1) as f32);
        let max_y = vis.max_y.min(scene_h.max(1) as f32);
        if max_x > min_x && max_y > min_y {
            Some(Rect2D::new(min_x, min_y, max_x, max_y))
        } else {
            None
        }
    }
}
