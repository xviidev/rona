use std::collections::HashMap;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use uuid::Uuid;
use crate::anim::EvalTransform;
use crate::node::{FillRule, MediaFit, ShaderUniform, TextAlign, TextBackground, TextOverflow, TransitionKind, VerticalAlign};
use crate::style::{FilterEffect, MaskCombineMode, MaskKind, Paint, RonaStyle, StrokeSpec};

/// Latar belakang kanvas yang sudah dievaluasi untuk `RenderPlan`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum ResolvedCanvasBackground {
    Paint(Paint),
    Image {
        asset_id: Option<Uuid>,
        src: String,
        fit: MediaFit,
        blur: f32,
        opacity: f32,
    },
    Video {
        asset_id: Option<Uuid>,
        src: String,
        fit: MediaFit,
        media_time: f64,
        blur: f32,
        opacity: f32,
    },
    BlurredSource {
        blur: f32,
        opacity: f32,
        tint: Option<String>,
    },
}

/// Hasil evaluasi masking yang sudah terhubung ke item masker-nya.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ResolvedMask {
    pub kind: MaskKind,
    pub mode: MaskCombineMode,
    pub feather: f32,
    pub item: Box<RenderItem>,
}

/// Hasil evaluasi akhir yang siap dirender oleh backend (egui canvas, resvg, wgpu, ffmpeg).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RenderPlan {
    pub time: f64,
    pub background: Option<ResolvedCanvasBackground>,
    pub items: Vec<RenderItem>,
    pub audio_items: Vec<AudioMixItem>,
}

/// Satu item visual hasil evaluasi pada waktu tertentu.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RenderItem {
    pub node_id: Uuid,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub role: Option<String>,
    pub name: String,
    pub local_time: f64,
    pub duration: f64,
    pub z_index: i32,
    pub world_x: f32,
    pub world_y: f32,
    pub scale_x: f32,
    pub scale_y: f32,
    pub rotation_deg: f32,
    pub skew_x: f32,
    pub skew_y: f32,
    pub anchor_x: f32,
    pub anchor_y: f32,
    pub opacity: f32,
    pub filters: Vec<FilterEffect>,
    pub transform: EvalTransform,
    pub style: RonaStyle,
    pub masks: Vec<ResolvedMask>,
    pub body: ResolvedNodeBody,
}

/// Satu item audio aktif pada waktu tertentu untuk mixer/playback lintas aplikasi.
///
/// Mencakup node `RonaBody::Audio` maupun trek suara dari `RonaBody::Video` aktif,
/// lengkap dengan akumulasi volume, fade, pan, mute, dan equalizer dari seluruh kontainer induknya.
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
    pub eq: crate::AudioEq,
    pub muted: bool,
    pub loop_media: bool,
    pub reversed: bool,
    pub from_video: bool,
}

/// Satu span teks hasil evaluasi (termasuk template interpolation dan karaoke timing).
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
    pub background: Option<TextBackground>,
    pub stroke: Option<StrokeSpec>,
    pub drop_shadow: Option<crate::ShadowSpec>,
    pub scale: f32,
    pub offset: crate::Vec2,
    pub rotation_deg: f32,
    pub opacity: f32,
    pub active_progress: f32,
}

impl Default for ResolvedTextSpan {
    fn default() -> Self {
        Self {
            text: String::new(),
            fill: Paint::Solid("#FFFFFF".to_string()),
            font_family: "sans-serif".to_string(),
            font_size: 48.0,
            font_weight: 400,
            italic: false,
            underline: false,
            strikethrough: false,
            highlight: None,
            background: None,
            stroke: None,
            drop_shadow: None,
            scale: 1.0,
            offset: crate::Vec2::ZERO,
            rotation_deg: 0.0,
            opacity: 1.0,
            active_progress: 0.0,
        }
    }
}

/// Dokumen teks terpadu yang sudah dievaluasi untuk rendering.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ResolvedTextDoc {
    pub spans: Vec<ResolvedTextSpan>,
    pub font_family: String,
    pub font_size: f32,
    pub font_weight: u16,
    pub italic: bool,
    pub fill: Paint,
    pub stroke: Option<StrokeSpec>,
    pub align: TextAlign,
    pub vertical_align: VerticalAlign,
    pub line_height: f32,
    pub letter_spacing: f32,
    pub max_width: Option<f32>,
    pub max_height: Option<f32>,
    pub overflow: TextOverflow,
    pub background: Option<TextBackground>,
    pub text_reveal: f32,
}

impl ResolvedTextDoc {
    pub fn plain_text(&self) -> String {
        self.spans.iter().map(|s| s.text.as_str()).collect()
    }
}

/// Geometri vektor yang sudah dievaluasi (warna, stroke, dan sudut ada di `item.style`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "shape", rename_all = "snake_case")]
pub enum ResolvedShapeGeometry {
    Rect {
        width: f32,
        height: f32,
    },
    Circle {
        radius: f32,
    },
    Ellipse {
        rx: f32,
        ry: f32,
    },
    Polygon {
        sides: u32,
        radius: f32,
        inner_radius: Option<f32>,
        corner_rounding: f32,
    },
    Line {
        from: crate::Vec2,
        to: crate::Vec2,
    },
    Path {
        d: String,
        trim_start: f32,
        trim_end: f32,
        trim_offset: f32,
        fill_rule: FillRule,
    },
}

/// Varian body yang sudah menyelesaikan seluruh `Bindable<T>` dan animasi properti.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum ResolvedNodeBody {
    Empty,
    Shape(ResolvedShapeGeometry),
    Text(ResolvedTextDoc),
    Image {
        asset_id: Option<Uuid>,
        src: String,
        width: f32,
        height: f32,
        fit: MediaFit,
        focal: crate::Vec2,
    },
    Video {
        asset_id: Option<Uuid>,
        src: String,
        width: f32,
        height: f32,
        fit: MediaFit,
        media_time: f64,
        speed: f64,
        volume: f32,
        muted: bool,
    },
    Transition {
        kind: TransitionKind,
        progress: f32,
        direction_deg: f32,
        target_a: Option<Uuid>,
        target_b: Option<Uuid>,
        custom_wgsl: Option<String>,
        uniforms: HashMap<String, f32>,
    },
    Adjustment,
    ShaderEffect {
        name: String,
        source: crate::node::ShaderSource,
        uniforms: HashMap<String, ShaderUniform>,
        mix: f32,
        requires: Vec<crate::node::ShaderRequirement>,
    },
    ComponentRef {
        target_id: Uuid,
        package_rel_path: Option<String>,
        input_overrides: HashMap<String, Value>,
    },
    Custom {
        kind: String,
        data: HashMap<String, Value>,
    },
}
