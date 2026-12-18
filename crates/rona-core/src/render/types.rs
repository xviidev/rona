//! Tipe keluaran evaluator deterministik (`RenderPlan`, `RenderItem`, `AudioMixItem`) untuk Schema v1.

use std::collections::HashMap;

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::anim::{EasingKind, EvalAnimation};
use crate::content::{
    FillRule, MediaFit, ShaderSource, TextAlign, TextBackgroundMode, TextOverflow, VerticalAlign,
};
use crate::primitives::{Color, CornerSpec, Edges, ParamValue, Vec2};
use crate::render::geometry::Rect2D;
use crate::style::{
    BlendMode, DashSpec, LineCap, LineJoin, MaskCombineMode, MaskKind, Paint, StrokeAlign,
};

/// Stroke yang sudah dievaluasi (seluruh `Bindable` sudah diselesaikan).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ResolvedStroke {
    pub paint: Paint,
    pub width: f32,
    pub line_cap: LineCap,
    pub line_join: LineJoin,
    pub miter_limit: f32,
    pub dash: Option<DashSpec>,
    pub align: StrokeAlign,
}

/// Shadow yang sudah dievaluasi.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ResolvedShadow {
    pub inset: bool,
    pub color: Color,
    pub offset: Vec2,
    pub blur: f32,
    pub spread: f32,
}

/// Latar belakang teks yang sudah dievaluasi.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ResolvedTextBackground {
    pub paint: Paint,
    pub padding: Vec2,
    pub corner_radius: f32,
    pub mode: TextBackgroundMode,
}

/// Gaya visual akhir yang sudah dievaluasi.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ResolvedStyle {
    pub opacity: f32,
    pub blend_mode: BlendMode,
    pub fills: Vec<Paint>,
    pub strokes: Vec<ResolvedStroke>,
    pub shadows: Vec<ResolvedShadow>,
    pub corners: CornerSpec,
    pub clip_content: bool,
    pub crop: Option<Edges>,
}

/// Hasil evaluasi masking yang terhubung ke item maskernya.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ResolvedMask {
    pub kind: MaskKind,
    pub mode: MaskCombineMode,
    pub feather: f32,
    pub keep_mask_visible: bool,
    pub item: Box<RenderItem>,
}

/// Hasil evaluasi akhir yang siap dirender oleh backend (`rona-render`, `rona-workspace`, `rona-audio`).
///
/// Tidak ada `background` terpisah: buffer awal selalu transparan, dan latar belakang adalah `RenderItem` biasa.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RenderPlan {
    pub time: f64,
    pub width: u32,
    pub height: u32,
    pub items: Vec<RenderItem>,
    pub audio_items: Vec<AudioMixItem>,
}

/// Satu node aktif hasil evaluasi pada waktu tertentu (termasuk container `Empty` untuk gizmo/seleksi).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RenderItem {
    pub node_id: Uuid,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent_id: Option<Uuid>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub role: Option<String>,
    pub name: String,
    pub locked: bool,
    pub local_time: f64,
    pub duration: f64,
    pub z_index: i32,
    /// Matriks affine 2D `[a, b, c, d, tx, ty]` dari ruang lokal node ke ruang world `Scene`.
    pub world_matrix: [f32; 6],
    /// Kotak batas lokal node (`0..width`, `0..height` dari `Frame`).
    pub local_bounds: Rect2D,
    /// AABB node di ruang world `Scene` (siap untuk gizmo, culling, marquee, smart guides).
    pub world_bounds: Rect2D,
    pub world_pos: Vec2,
    pub scale: Vec2,
    pub rotation: f32,
    pub skew: Vec2,
    pub anchor: Vec2,
    pub opacity: f32,
    pub style: ResolvedStyle,
    pub masks: Vec<ResolvedMask>,
    pub anim: EvalAnimation,
    pub content: ResolvedContent,
}

/// Efek visual maupun audio yang sudah dievaluasi (`base:*` & `vendor:*`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ResolvedEffect {
    pub id: String,
    pub params: HashMap<String, ParamValue>,
    pub shader: Option<ShaderSource>,
    pub requires: Vec<String>,
}

/// Transisi dua-target yang sudah dievaluasi (`base:*` & `vendor:*`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ResolvedTransition {
    pub id: String,
    pub progress: f32,
    pub easing: EasingKind,
    pub target_a: Option<Uuid>,
    pub target_b: Option<Uuid>,
    pub params: HashMap<String, ParamValue>,
    pub shader: Option<ShaderSource>,
}

/// Satu item audio aktif pada waktu tertentu beserta rantai efek audio (`base:audio/*` / `vendor:audio/*`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AudioMixItem {
    pub node_id: Uuid,
    pub name: String,
    pub asset_id: Option<Uuid>,
    pub src: String,
    pub media_time: f64,
    pub speed: f64,
    pub volume: f32,
    pub pan: f32,
    pub muted: bool,
    pub loop_media: bool,
    pub reversed: bool,
    pub from_video: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub effects: Vec<ResolvedEffect>,
}

/// Satu span teks hasil evaluasi.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ResolvedTextSpan {
    pub text: String,
    pub fill: Paint,
    pub font_family: String,
    pub font_size: f32,
    pub font_weight: u16,
    pub italic: bool,
    pub underline: bool,
    pub strikethrough: bool,
    pub highlight: Option<Paint>,
    pub background: Option<ResolvedTextBackground>,
    pub stroke: Option<ResolvedStroke>,
    pub drop_shadow: Option<ResolvedShadow>,
    pub scale: f32,
    pub offset: Vec2,
    pub rotation: f32,
    pub opacity: f32,
    pub active_progress: f32,
}

/// Dokumen teks hasil evaluasi.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ResolvedTextDoc {
    pub spans: Vec<ResolvedTextSpan>,
    pub font_family: String,
    pub font_size: f32,
    pub font_weight: u16,
    pub italic: bool,
    pub fill: Paint,
    pub stroke: Option<ResolvedStroke>,
    pub align: TextAlign,
    pub vertical_align: VerticalAlign,
    pub line_height: f32,
    pub letter_spacing: f32,
    pub max_width: Option<f32>,
    pub max_height: Option<f32>,
    pub overflow: TextOverflow,
    pub background: Option<ResolvedTextBackground>,
    pub text_reveal: f32,
}

impl ResolvedTextDoc {
    pub fn plain_text(&self) -> String {
        self.spans.iter().map(|s| s.text.as_str()).collect()
    }
}

/// Geometri vektor hasil evaluasi (ukuran kotak mengikuti `RenderItem.local_bounds`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "shape", rename_all = "snake_case")]
pub enum ResolvedShapeGeometry {
    Rect,
    Ellipse,
    Polygon {
        sides: u32,
        inner_radius: Option<f32>,
        corner_rounding: f32,
    },
    Line {
        from: Vec2,
        to: Vec2,
    },
    Path {
        d: String,
        trim_start: f32,
        trim_end: f32,
        trim_offset: f32,
        fill_rule: FillRule,
    },
}

/// Muatan akhir sebuah `RenderItem`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ResolvedContent {
    Empty,
    Shape(ResolvedShapeGeometry),
    Text(ResolvedTextDoc),
    Image {
        asset_id: Option<Uuid>,
        src: String,
        fit: MediaFit,
        focal: Vec2,
    },
    Video {
        asset_id: Option<Uuid>,
        src: String,
        fit: MediaFit,
        media_time: f64,
        speed: f64,
        reversed: bool,
        loop_media: bool,
        freeze_frame: Option<f64>,
    },
    Effect(ResolvedEffect),
    Transition(ResolvedTransition),
}
