//! Tipe keluaran evaluator deterministik (`RenderPlan`, `RenderItem`, `AudioMixItem`) untuk Schema v1.

use std::collections::HashMap;

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::script_runtime::ScriptControlMask;

use crate::anim::{EasingKind, EvalAnimation};
use crate::content::{
    FillRule, MediaFit, ShaderSource, TextAlign, TextBackgroundMode, TextOverflow, TextPathAlign,
    TextPathEffect, TextPathSide, VerticalAlign,
};
use crate::primitives::{Color, CornerSpec, Edges, ParamValue, Vec2};
use crate::render::geometry::Rect2D;
use crate::style::{
    BlendMode, DashSpec, LineCap, LineJoin, MaskCombineMode, MaskKind, Paint, StrokeAlign,
    eval_warp_surface,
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

/// Permukaan warp hasil evaluasi untuk `ResolvedStyle.warp`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ResolvedWarpMesh {
    pub cols: u8,
    pub rows: u8,
    pub points: Vec<Vec2>,
    pub intensity: f32,
}

impl ResolvedWarpMesh {
    #[inline]
    pub fn is_valid(&self) -> bool {
        self.cols >= 2
            && self.rows >= 2
            && self.points.len() == (self.cols as usize) * (self.rows as usize)
            && self.intensity.abs() > 1e-5
    }

    #[inline]
    pub fn eval(&self, u: f32, v: f32) -> Vec2 {
        eval_warp_surface(self.cols, self.rows, &self.points, u, v, self.intensity)
    }

    /// Menghitung kotak batas ternormalisasi `(min_u, min_v, max_u, max_v)` hasil distorsi
    /// permukaan pada domain `[0, 1] × [0, 1]` agar `local_bounds` dan gizmo 1:1 dengan render.
    pub fn deformed_bounds(&self) -> (f32, f32, f32, f32) {
        if !self.is_valid() {
            return (0.0, 0.0, 1.0, 1.0);
        }
        let mut min_u = f32::INFINITY;
        let mut min_v = f32::INFINITY;
        let mut max_u = f32::NEG_INFINITY;
        let mut max_v = f32::NEG_INFINITY;
        const STEPS: usize = 8;
        for iy in 0..=STEPS {
            let v = iy as f32 / STEPS as f32;
            for ix in 0..=STEPS {
                let u = ix as f32 / STEPS as f32;
                let pt = self.eval(u, v);
                if pt.x.is_finite() {
                    min_u = min_u.min(pt.x);
                    max_u = max_u.max(pt.x);
                }
                if pt.y.is_finite() {
                    min_v = min_v.min(pt.y);
                    max_v = max_v.max(pt.y);
                }
            }
        }
        if !min_u.is_finite() || !max_u.is_finite() || !min_v.is_finite() || !max_v.is_finite() {
            return (0.0, 0.0, 1.0, 1.0);
        }
        if (max_u - min_u) < 0.05 {
            let mid = (min_u + max_u) * 0.5;
            min_u = mid - 0.025;
            max_u = mid + 0.025;
        }
        if (max_v - min_v) < 0.05 {
            let mid = (min_v + max_v) * 0.5;
            min_v = mid - 0.025;
            max_v = mid + 0.025;
        }
        (min_u, min_v, max_u, max_v)
    }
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
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub warp: Option<ResolvedWarpMesh>,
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
    /// Peta node -> `ScriptControlMask` yang aktif dimutasi oleh live script pada frame ini.
    #[serde(default, skip_serializing_if = "HashMap::is_empty")]
    pub script_controlled_nodes: HashMap<Uuid, ScriptControlMask>,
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
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub effects: Vec<ResolvedEffect>,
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
pub struct ResolvedTextPath {
    pub d: String,
    pub start_offset: f32,
    pub baseline_offset: f32,
    #[serde(default)]
    pub align: TextPathAlign,
    #[serde(default)]
    pub side: TextPathSide,
    #[serde(default)]
    pub effect: TextPathEffect,
    #[serde(default)]
    pub fit_to_path: bool,
    pub flip: bool,
}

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
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<ResolvedTextPath>,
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
        #[serde(default, skip_serializing_if = "Option::is_none")]
        view_box: Option<[f32; 4]>,
        trim_start: f32,
        trim_end: f32,
        trim_offset: f32,
        fill_rule: FillRule,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        network: Option<crate::vector_network::VectorNetwork>,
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
    Composition {
        element_id: Option<String>,
        source_width: u32,
        source_height: u32,
        plan: Box<RenderPlan>,
    },
}
