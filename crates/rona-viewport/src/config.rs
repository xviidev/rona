//! Konfigurasi terpadu `rona-viewport` (`ViewportConfig`) yang menyatukan aturan interaksi,
//! visibilitas/geometri gizmo, snapping, dan batas kamera dalam satu struct serializable.

use serde::{Deserialize, Serialize};

use crate::gizmo::GizmoConfig;
use crate::snap::SnapConfig;

/// Perilaku saat pengguna menarik handle sudut pada node teks (`Auto Width` / `Auto Height`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TextResizeBehavior {
    /// Mode hybrid (default): drag sudut pada teks `Auto Width` / `Auto Height` menskalakan `font_size`,
    /// sementara drag sisi mengubah lebar/tinggi kotak teks.
    #[default]
    Hybrid,
    /// Mode murni kotak: drag sudut maupun sisi hanya mengubah ukuran kotak teks tanpa mengubah `font_size`.
    BoxOnly,
}

fn default_true() -> bool {
    true
}

fn default_min_zoom() -> f32 {
    0.05
}

fn default_max_zoom() -> f32 {
    32.0
}

fn default_fit_padding() -> f32 {
    32.0
}

/// Saklar izin & perilaku interaksi pointer/seleksi/transformasi di viewport.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct InteractionConfig {
    /// Kunci utama mode baca-saja: menonaktifkan seleksi, geser, resize, rotasi, pivot, dan double-click scope.
    pub read_only: bool,
    /// Izinkan memilih objek di kanvas dengan klik atau `SelectNodes`.
    #[serde(default = "default_true")]
    pub allow_select: bool,
    /// Izinkan memilih lebih dari satu objek sekaligus (`additive_select` / `SelectNodes` multi-ID).
    #[serde(default = "default_true")]
    pub allow_multiselect: bool,
    /// Izinkan kotak tarik *marquee* di area kosong kanvas untuk menyeleksi beberapa objek.
    #[serde(default = "default_true")]
    pub allow_marquee: bool,
    /// Izinkan menggeser posisi objek dengan drag.
    #[serde(default = "default_true")]
    pub allow_move: bool,
    /// Izinkan mengubah ukuran objek lewat handle sudut/sisi.
    #[serde(default = "default_true")]
    pub allow_resize: bool,
    /// Izinkan memutar objek lewat handle rotasi.
    #[serde(default = "default_true")]
    pub allow_rotate: bool,
    /// Izinkan menggeser titik pivot/anchor objek.
    #[serde(default = "default_true")]
    pub allow_pivot: bool,
    /// Wajib menahan tombol modifier (`edit_pivot`, default Alt) untuk menggeser titik anchor/pivot agar tidak terseret tak sengaja.
    #[serde(default = "default_true")]
    pub require_modifier_for_pivot: bool,
    /// Izinkan menggeser kamera (pan).
    #[serde(default = "default_true")]
    pub allow_pan: bool,
    /// Izinkan zoom kamera (`ZoomAt`).
    #[serde(default = "default_true")]
    pub allow_zoom: bool,
    /// Izinkan double-click untuk masuk/keluar isolasi grup (`edit_scope`).
    #[serde(default = "default_true")]
    pub allow_double_click_scope: bool,
    /// Perilaku drag handle sudut pada node teks (`hybrid` vs `box_only`).
    #[serde(default)]
    pub text_resize_behavior: TextResizeBehavior,
}

impl Default for InteractionConfig {
    fn default() -> Self {
        Self {
            read_only: false,
            allow_select: true,
            allow_multiselect: true,
            allow_marquee: true,
            allow_move: true,
            allow_resize: true,
            allow_rotate: true,
            allow_pivot: true,
            require_modifier_for_pivot: true,
            allow_pan: true,
            allow_zoom: true,
            allow_double_click_scope: true,
            text_resize_behavior: TextResizeBehavior::Hybrid,
        }
    }
}

impl InteractionConfig {
    #[inline]
    pub fn can_select(&self) -> bool {
        !self.read_only && self.allow_select
    }

    #[inline]
    pub fn can_multiselect(&self) -> bool {
        self.can_select() && self.allow_multiselect
    }

    #[inline]
    pub fn can_marquee(&self) -> bool {
        self.can_select() && self.allow_multiselect && self.allow_marquee
    }

    #[inline]
    pub fn can_move(&self) -> bool {
        self.can_select() && self.allow_move
    }

    #[inline]
    pub fn can_resize(&self) -> bool {
        self.can_select() && self.allow_resize
    }

    #[inline]
    pub fn can_rotate(&self) -> bool {
        self.can_select() && self.allow_rotate
    }

    #[inline]
    pub fn can_pivot(&self) -> bool {
        self.can_select() && self.allow_pivot
    }

    #[inline]
    pub fn can_double_click_scope(&self) -> bool {
        !self.read_only && self.allow_double_click_scope
    }
}

/// Konfigurasi batas zoom dan padding kamera viewport.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct CameraConfig {
    #[serde(default = "default_min_zoom")]
    pub min_zoom: f32,
    #[serde(default = "default_max_zoom")]
    pub max_zoom: f32,
    #[serde(default = "default_fit_padding")]
    pub fit_padding_px: f32,
}

impl Default for CameraConfig {
    fn default() -> Self {
        Self {
            min_zoom: default_min_zoom(),
            max_zoom: default_max_zoom(),
            fit_padding_px: default_fit_padding(),
        }
    }
}

/// Konfigurasi terpadu seluruh perilaku `rona-viewport` — mudah diserialisasi, disimpan sebagai preset,
/// atau diterapkan sekaligus lewat `ViewportSession::apply_config`.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct ViewportConfig {
    pub interaction: InteractionConfig,
    pub gizmo: GizmoConfig,
    pub snap: SnapConfig,
    pub camera: CameraConfig,
}

impl ViewportConfig {
    /// Preset lengkap untuk editor desain grafis (multiselect, marquee, semua handle, hybrid text resize).
    pub fn design() -> Self {
        Self::default()
    }

    /// Preset untuk editor video/motion (kunci aspek di sudut, safe area 5%, rotasi di atas, HUD aktif).
    pub fn video() -> Self {
        let mut cfg = Self::default();
        cfg.gizmo.lock_aspect_ratio = true;
        cfg.snap.safe_area_ratio = Some(0.05);
        cfg
    }

    /// Preset ringkas ala editor mobile/template (single-select only, tanpa marquee & pivot, hit target besar).
    pub fn simple() -> Self {
        let mut cfg = Self::default();
        cfg.interaction.allow_multiselect = false;
        cfg.interaction.allow_marquee = false;
        cfg.interaction.allow_pivot = false;
        cfg.interaction.allow_double_click_scope = false;
        cfg.gizmo.show_pivot_handle = false;
        cfg.gizmo.show_member_outlines = false;
        cfg.gizmo.lock_aspect_ratio = true;
        cfg.gizmo.handle_hit_radius_px = 18.0;
        cfg
    }

    /// Preset mode baca-saja (boleh pan & zoom untuk inspeksi, semua seleksi/gizmo/edit nonaktif).
    pub fn readonly() -> Self {
        let mut cfg = Self::default();
        cfg.interaction.read_only = true;
        cfg.gizmo.show_selection_box = false;
        cfg.gizmo.show_hover_outline = false;
        cfg.gizmo.show_member_outlines = false;
        cfg.gizmo.show_hud = false;
        cfg.gizmo.show_guides = false;
        cfg
    }

    /// Preset pemutar preview terkunci (tidak bisa seleksi, edit, pan, maupun zoom).
    pub fn locked_preview() -> Self {
        let mut cfg = Self::readonly();
        cfg.interaction.allow_pan = false;
        cfg.interaction.allow_zoom = false;
        cfg
    }
}
