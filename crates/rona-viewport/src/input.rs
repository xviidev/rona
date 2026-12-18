//! Kontrak input & event netral UI (`ViewportInput` / `ViewportEvent`) yang dapat
//! dikirim dari HTML/WASM, egui, Slint, Flutter, maupun aplikasi native lainnya.

use rona_core::Vec2;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::gizmo::{CursorHint, NodeDelta};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Modifiers {
    pub shift: bool,
    pub alt: bool,
    pub ctrl: bool,
    pub meta: bool,
}

impl Modifiers {
    /// Mengembalikan `true` jika pengguna menahan tombol *override* magnet (`Alt` atau `Ctrl`/`Cmd`).
    #[inline]
    pub fn bypass_snap(&self) -> bool {
        self.alt || self.ctrl || self.meta
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PointerButton {
    #[default]
    Primary,
    Secondary,
    Middle,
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
        button: PointerButton,
        modifiers: Modifiers,
    },
    PointerMove {
        pos: Vec2,
        modifiers: Modifiers,
    },
    PointerUp {
        pos: Vec2,
        button: PointerButton,
        modifiers: Modifiers,
    },
    Wheel {
        pos: Vec2,
        delta: Vec2,
        /// `true` untuk zoom (pinch atau Ctrl+Wheel), `false` untuk pan.
        zoom: bool,
    },
    FitScene {
        padding_px: f32,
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
}
