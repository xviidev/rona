//! `rona-viewport` — runtime preview & interaksi universal yang 100% agnostik UI.
//!
//! Dirancang agar aplikasi desain grafis maupun editor video/motion dapat menempelkan
//! preview Rona di **HTML `<canvas>` (WASM/WebGPU/WebGL2)**, **egui**, **Slint**,
//! **Flutter**, maupun **headless/CLI** dengan logika kamera, playback clock, magnet
//! (*smart guides*), seleksi, dan gizmo transform yang 100% seragam.

pub mod camera;
pub mod clock;
pub mod config;
pub mod gizmo;
pub mod input;
pub mod overlay_render;
pub mod preview;
pub mod session;
pub mod snap;
pub mod boolean;
pub mod crop_edit;
pub mod shape_builder;
pub mod vector_edit;

#[cfg(test)]
mod tests;

pub use camera::Camera2D;
pub use clock::PlaybackClock;
pub use config::{CameraConfig, InteractionConfig, TextResizeBehavior, ViewportConfig};
pub use crop_edit::{CropEditState, CropHandleKind, OverlayCropEdit, OverlayCropHandle};
pub use gizmo::{
    CursorHint, DragMode, GizmoConfig, GizmoController, GizmoHandle, GizmoHandleKind, RotatePlacement, GizmoHud, GizmoHudPlacement, NodeDelta, OverlayBox,
    OverlayFrame, OverlayOutline,
};
pub use input::{Modifiers, PreviewQuality, ViewportEvent, ViewportInput};
pub use overlay_render::{build_overlay_vello_scene, build_overlay_vello_scene_ex, extract_sdf_gizmo_handles, GizmoStyle, HandleShape};
pub use session::{ViewportCropPlan, ViewportError, ViewportSession};
pub use snap::{GuideKind, GuideLine, ResizeSnapAxes, ResizeSnapResult, SnapConfig, SnapEngine, SnapResult};
pub use vector_edit::{
    OverlayPenPreview, OverlayVectorEdit, OverlayVectorHandle, OverlayVectorRegion,
    OverlayVectorSegment, OverlayVectorVertex, OverlayWidthHandle, VectorEditState, VectorEditTool,
};
