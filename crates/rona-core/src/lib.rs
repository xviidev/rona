//! `rona-core` — Model dokumen universal, skema paket `.rona`, validator, mesin skrip,
//! dan evaluator deterministik (`evaluate_rona` -> `RenderPlan`) yang 100% murni & netral-aplikasi.
//!
//! Tidak bergantung pada GPU, FFmpeg, UI framework, maupun asumsi aplikasi/tool tertentu.

pub mod anim;
pub mod helpers;
pub mod node;
pub mod ops;
pub mod package;
pub mod prelude;
pub mod render;
pub mod script;
pub mod style;
pub mod tree;
pub mod validate;

pub use anim::{
    apply_easing, eval_animation, eval_keyframes, eval_speed_at, has_speed_ramp,
    integrate_speed_curve, resolve_loop_time, AnimProp, AnimValue, EasingKind, EvalTransform,
    Keyframe, LoopMode, MotionPreset, MotionPresetKind, RonaAnimation, SpeedRampPreset,
};
pub use helpers::{
    build_caption_clips_from_words, group_local_bounds, new_circle_layer, new_element_layer,
    new_image_layer, new_page, new_polygon_layer, new_rect_layer, new_text_layer, node_bounds,
    node_fill_hex, node_stroke, page_spec, set_node_fill_hex, set_node_stroke, CaptionStyle,
    WordTimestamp,
};
pub use node::{
    has_rich_text_markup, parse_rich_text_markup, text_doc_to_markup, FillRule, MediaFit,
    RonaBody, ShaderRequirement, ShaderSource, ShaderUniform, SpanActiveStyle, SpanTiming,
    TextAlign, TextBackground, TextBackgroundMode, TextDoc, TextOverflow, TextSpan, TextTransform,
    TransitionKind, VerticalAlign,
};
pub use package::{
    default_elements_dir, default_rona_dir, default_templates_dir, load_rona, load_rona_bytes,
    migrate_rona_value, save_rona, save_rona_bytes, scan_rona_dir, RonaManifest, RonaPackage,
    RonaTarget, CURRENT_SCHEMA_VERSION, RONA_EXTENSION,
};
pub use render::{
    evaluate_batch, evaluate_rona, evaluate_rona_with_context, evaluate_rona_with_duration,
    evaluate_rona_with_input_defs, evaluate_rona_with_packages, expand_text_span_templates,
    interpolate_template, resolve_rona_script_state, resolve_rona_script_tree, AudioMixItem,
    RenderItem, RenderPlan, ResolvedCanvasBackground, ResolvedMask, ResolvedNodeBody,
    ResolvedTextDoc, ResolvedTextSpan, ScriptTransformLocks,
};
pub use script::{
    eval_expr, eval_expr_with_host, eval_script, eval_script_entry_with_host,
    eval_script_with_host, execute_rona_script_json, extract_script_declared_inputs,
    extract_script_declared_inputs_with_values, get_project_assets, run_script_init,
    run_script_init_force, script_completion_catalog, script_schema_fields_at, set_project_assets,
    DocumentScriptHost, EmptyScriptHost, ScriptAssetInfo, ScriptCompletionSpec, ScriptDocInfo,
    ScriptError, ScriptHost, ScriptInitResult, ScriptLimits, ScriptNodeInfo, ScriptOutput,
    ScriptPackageInfo, ScriptProgram, ScriptValue,
};
pub use serde_json;
pub use style::{
    format_rgba_hex, lerp_hex_color, parse_hex_rgba, AudioEq, Bindable, BlendMode, ColorAdjust,
    CropRect, DropShadow, FilterEffect, GradientStop, InnerShadow, InputDef, InputKind, LineCap,
    LineJoin, MaskCombineMode, MaskKind, MaskSpec, Paint, RichTextFeatures, RonaStyle,
    StrokeAlign, StrokeSpec,
};
pub use tree::{
    CanvasBackground, CanvasSpec, FontSpec, LayoutAlign, LayoutDirection, LayoutJustify,
    LayoutSpec, RepeatSpec, Rona, RonaAudio, RonaKind, RonaPlacement, RonaTiming,
};
pub use validate::{ValidationCode, ValidationIssue, ValidationSeverity};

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

/// Deskriptor aset media terbundel di dalam paket `.rona` untuk aplikasi gambar maupun video apa pun.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SharedAsset {
    pub id: Uuid,
    pub name: String,
    pub kind: AssetKind,
    /// Path relatif di dalam arsip `.rona`, misalnya `assets/8f3b2a.mp4`.
    pub rel_path: String,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub duration_seconds: Option<f64>,
    pub tags: Vec<String>,
}
