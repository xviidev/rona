//! `rona-core` — Microkernel dokumen `Scene` & pohon universal `Node` (Schema v1),
//! paket `.rona`, validator, dan evaluator deterministik *stateless* (`evaluate_scene` -> `RenderPlan`).
//!
//! 100% murni, tanpa global state, tanpa kosakata tool/aplikasi, dan tanpa dependensi GPU/UI/FFmpeg.

pub mod anim;
pub mod content;
pub mod catalog;
pub mod morph;
pub mod ops;
pub mod package;
pub mod prelude;
pub mod primitives;
pub mod render;
pub mod scene;
pub mod script_runtime;
pub use script_runtime::ScriptControlMask;
pub mod style;
pub mod tracker;
pub use tracker::{
    apply_homography, apply_track_to_node, build_pyramid, estimate_homography_ransac,
    estimate_similarity_ransac, sample_feature_points, track_frame_pair, track_point_lk,
    track_sequence, LumaFrame, MotionTrack, PlanarQuad, TrackApplyMode, TrackMode, TrackSample,
};
pub mod validate;
pub mod vector_network;

pub use crate::prelude::*;
pub use serde_json;

use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Debug, thiserror::Error)]
pub enum RonaError {
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("Serialization error: {0}")]
    Json(#[from] serde_json::Error),
    #[error("Zip package error: {0}")]
    Zip(#[from] zip::result::ZipError),
    #[error("Aset tidak ditemukan: {0}")]
    AssetNotFound(Uuid),
    #[error("Format file .rona tidak valid: {0}")]
    InvalidPackage(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AssetKind {
    Image,
    Video,
    Audio,
    Font,
}

/// Deskriptor aset media terbundel di dalam paket `.rona`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SharedAsset {
    pub id: Uuid,
    pub name: String,
    pub kind: AssetKind,
    pub rel_path: String,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub duration_seconds: Option<f64>,
    pub tags: Vec<String>,
}
