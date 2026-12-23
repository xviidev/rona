//! Kontrak input & event netral UI (`ViewportInput` / `ViewportEvent`) yang dapat
//! dikirim dari HTML/WASM, egui, Slint, Flutter, maupun aplikasi native lainnya.

use rona_core::Vec2;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::gizmo::{CursorHint, NodeDelta};
use crate::vector_edit::VectorEditTool;

/// Semantic interaction intents mapped by the host UI from user-configurable shortcuts.
///
/// Keeping physical keys (`Shift`, `Alt`, `Ctrl`, `Meta`) out of `rona-viewport`
/// lets users and host applications freely customize keybindings.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Modifiers {
    /// Add or toggle items in the current selection instead of replacing it.
    #[serde(default)]
    pub additive_select: bool,
    /// Constrain the active drag (axis-lock move, toggle aspect lock on resize, or angle-step rotate).
    #[serde(default)]
    pub constrain: bool,
    /// Resize symmetrically from the center instead of pinning the opposite edge.
    #[serde(default)]
    pub from_center: bool,
    /// Temporarily bypass magnetic snapping during move or rotate.
    #[serde(default)]
    pub bypass_snap: bool,
    /// Figma-style Scale tool (`K`): uniform proportional scaling of bounds, font size, stroke, corner radius, and shadows.
    #[serde(default)]
    pub scale_mode: bool,
    /// Allow grabbing and dragging the anchor/pivot handle (prevents accidental pivot drags).
    #[serde(default)]
    pub edit_pivot: bool,
}

/// Tingkat kualitas preview untuk menyeimbangkan ketajaman vs kecepatan pada scene kompleks.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PreviewQuality {
    Quarter,
    Half,
    #[default]
    Full,
}

impl PreviewQuality {
    pub fn factor(self) -> f32 {
        match self {
            Self::Quarter => 0.25,
            Self::Half => 0.5,
            Self::Full => 1.0,
        }
    }
}

/// Input netral dari host UI ke `ViewportSession`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ViewportInput {
    Resize {
        width: u32,
        height: u32,
        scale_factor: f32,
    },
    PointerDown {
        pos: Vec2,
        /// `true` when the host binding requests camera panning (e.g., middle click,
        /// Space+drag, Hand tool, or two-finger drag).
        #[serde(default)]
        pan: bool,
        modifiers: Modifiers,
    },
    PointerMove {
        pos: Vec2,
        modifiers: Modifiers,
    },
    PointerUp {
        pos: Vec2,
        modifiers: Modifiers,
    },
    /// Pan the camera by a screen-space delta (pixels).
    Pan {
        delta: Vec2,
    },
    /// Zoom the camera around a screen-space anchor point by a multiplicative factor.
    ZoomAt {
        pos: Vec2,
        factor: f32,
    },
    FitScene {
        padding_px: f32,
    },
    /// Fokus & pas-kan kamera pada objek yang sedang dipilih (mis. `Shift+2`).
    ZoomToSelection {
        padding_px: f32,
    },
    /// Mengatur zoom absolut (mis. `1.0` = 100%) dengan pusat layar tetap diam (`Shift+0` / `Ctrl+0`).
    SetZoom {
        zoom: f32,
    },
    Seek {
        time: f64,
    },
    SetPlaying {
        playing: bool,
    },
    Tick {
        dt_secs: f64,
    },
    SyncAudioClock {
        audio_time_secs: f64,
    },
    ClearSelection,
    SelectNodes {
        ids: Vec<Uuid>,
    },
    /// Membatalkan drag/resize/rotate aktif dan mengembalikan transformasi ke posisi awal.
    /// Tombol pemicunya sepenuhnya diatur oleh host/user (mis. `Esc` atau klik kanan).
    CancelDrag,
    /// Double-click pada posisi layar (mis. masuk ke grup/compound clip atau keluar scope).
    DoubleClick {
        pos: Vec2,
    },
    /// Mengatur ruang lingkup edit (isolasi grup) secara eksplisit.
    SetEditScope {
        group_id: Option<Uuid>,
    },
    /// Mengaktifkan/mematikan auto-keyframing saat transformasi objek di viewport.
    SetAutoKeyframe {
        enabled: bool,
    },
    /// Mengatur resolusi kualitas preview (`quarter`, `half`, `full`).
    SetPreviewQuality {
        quality: PreviewQuality,
    },
    /// Masuk ke Vector Edit Mode (ala Figma) pada node shape tertentu.
    EnterVectorEdit {
        node_id: Uuid,
        #[serde(default)]
        tool: Option<VectorEditTool>,
    },
    /// Memulai mode Pen Tool untuk menggambar node Path baru langsung di kanvas.
    StartPenDrawing,
    /// Aktifkan Direct Selection Tool (`A`): klik shape/path langsung masuk edit vertex tanpa tombol Edit Path.
    StartDirectSelection,
    /// Masuk mode Multi-Layer Shape Builder (`Shift+M`) pada >= 2 shape terpilih.
    StartMultiShapeBuilder,
    /// Terapkan hasil merge/erase Multi-Layer Shape Builder menjadi node Path permanen.
    ApplyMultiShapeBuilder,
    /// Batalkan sesi Multi-Layer Shape Builder tanpa mengubah scene.
    CancelMultiShapeBuilder,
    /// Keluar dari Vector Edit Mode kembali ke mode seleksi/transform biasa.
    ExitVectorEdit,
    /// Mengganti tool aktif di dalam Vector Edit Mode (`move`, `pen`, `bend`, `cut`, `erase`).
    SetVectorTool {
        tool: VectorEditTool,
    },
    /// Mengatur `corner_radius` pada semua vertex yang sedang terpilih di Vector Edit Mode.
    SetSelectedVertexRadius {
        radius: f32,
    },
    /// Mengatur mode mirroring handle (`none`, `angle`, `angle_and_length`) pada vertex terpilih.
    SetSelectedVertexMirroring {
        mirroring: rona_core::HandleMirroring,
    },
    /// Menghapus seluruh vertex yang sedang terpilih di Vector Edit Mode.
    DeleteSelectedVertices,
    /// Masuk ke mode Interactive Crop langsung di viewport pada node tertentu.
    EnterCropEdit {
        node_id: Uuid,
    },
    /// Menerapkan perubahan crop aktif dan keluar dari mode Interactive Crop.
    ApplyCropEdit,
    /// Membatalkan sesi Interactive Crop aktif dan mengembalikan crop & posisi awal.
    CancelCropEdit,
}

/// Umpan balik terstruktur dari `ViewportSession` ke host UI.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ViewportEvent {
    SelectionChanged { ids: Vec<Uuid> },
    HoverChanged { node_id: Option<Uuid> },
    CursorChanged { cursor: CursorHint },
    NodesTransformed { deltas: Vec<NodeDelta> },
    TransformCommitted { deltas: Vec<NodeDelta> },
    CameraChanged { pan: Vec2, zoom: f32 },
    TimeChanged { time: f64 },
    DragCancelled,
    EditScopeChanged { group_id: Option<Uuid> },
    VectorEditChanged {
        node_id: Option<Uuid>,
        tool: Option<VectorEditTool>,
    },
    VectorNetworkCommitted {
        node_id: Uuid,
    },
    CropEditChanged {
        node_id: Option<Uuid>,
    },
    CropCommitted {
        node_id: Uuid,
    },
}
