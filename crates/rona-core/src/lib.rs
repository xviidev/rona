pub mod anim;
pub mod app;
pub mod helpers;
pub mod node;
pub mod ops;
pub mod package;
pub mod presets;
pub mod render;
pub mod script;
pub mod style;
pub mod tree;

pub use anim::{
    apply_easing, eval_speed_at, has_speed_ramp, integrate_speed_curve, SpeedRampPreset, eval_animation, eval_keyframes, resolve_loop_time, AnimProp, AnimValue,
    EasingKind, EvalTransform, Keyframe, LoopMode, MotionPreset, MotionPresetKind, RonaAnimation,
};
pub use app::{
    resolve_app_asset, validate_app_package, validate_app_request, AppDisplayMode, AppIpcError,
    AppIpcRequest, AppIpcResponse, AppPermission, AppSpec, AppWindowSpec, DEFAULT_APP_ENTRY,
    RONA_BRIDGE_SHIM_JS,
};
pub use helpers::{
    build_caption_clips_from_words, new_circle_layer, new_element_layer, new_image_layer, new_page,
    group_local_bounds, new_polygon_layer, new_rect_layer, new_text_layer, node_bounds, node_fill_hex, node_stroke,
    page_spec, set_node_fill_hex, set_node_stroke, CaptionStyle, WordTimestamp,
};
pub use node::{
    has_rich_text_markup, parse_rich_text_markup, text_doc_to_markup, FillRule, MediaFit, RonaBody,
    ShaderRequirement, ShaderSource, ShaderUniform, SpanActiveStyle, SpanTiming, TextAlign,
    TextBackground, TextBackgroundMode, TextDoc, TextOverflow, TextSpan, TextTransform, TransitionKind,
    VerticalAlign,
};
pub use package::{
    default_elements_dir, default_rona_dir, default_templates_dir, load_rona, load_rona_bytes, save_rona, save_rona_bytes,
    scan_rona_dir, RonaManifest, RonaPackage, RonaTarget, CURRENT_SCHEMA_VERSION, RONA_EXTENSION,
};
pub use presets::{ColorPaletteSpec, CANVAS_PRESETS, COLOR_PALETTES, DEFAULT_FONT_FAMILIES};
pub use render::{
    evaluate_batch, evaluate_rona, evaluate_rona_with_duration, evaluate_rona_with_context, resolve_rona_script_state, resolve_rona_script_tree, ScriptTransformLocks, evaluate_rona_with_input_defs, evaluate_rona_with_packages,
    expand_text_span_templates, interpolate_template, AudioMixItem, RenderItem, RenderPlan, ResolvedCanvasBackground,
    ResolvedMask, ResolvedNodeBody, ResolvedTextDoc, ResolvedTextSpan,
};
pub use script::{
    eval_expr, eval_expr_with_host, eval_script, eval_script_entry_with_host, eval_script_with_host, execute_rona_script_json, run_script_init, run_script_init_force, ScriptInitResult, extract_script_declared_inputs, extract_script_declared_inputs_with_values, script_completion_catalog, script_schema_fields_at, ScriptCompletionSpec, DocumentScriptHost,
    EmptyScriptHost, ScriptAssetInfo, ScriptDocInfo, ScriptError, ScriptHost, ScriptLimits, ScriptPackageInfo, get_project_assets, set_project_assets,
    ScriptNodeInfo, ScriptOutput, ScriptProgram, ScriptValue,
};
pub use serde_json;
pub use style::{
    format_rgba_hex, lerp_hex_color, parse_hex_rgba, AudioEq, Bindable, BlendMode, ColorAdjust, CropRect,
    DropShadow, FilterEffect, GradientStop, InnerShadow, InputDef, InputKind, RichTextFeatures, LineCap, LineJoin,
    MaskCombineMode, MaskKind, MaskSpec, Paint, RonaStyle, StrokeAlign, StrokeSpec,
};
pub use tree::{
    CanvasBackground, CanvasSpec, FontSpec, LayoutAlign, LayoutDirection, LayoutSpec, RepeatSpec,
    Rona, RonaAudio, RonaKind, RonaPlacement, RonaTiming,
};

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

/// Aset media bersama yang bisa diakses dan digunakan oleh Forma, Reel, Still, maupun Spark.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SharedAsset {
    pub id: Uuid,
    pub name: String,
    pub kind: AssetKind,
    /// Path relatif di dalam arsip `.rona`, misalnya `assets/8f3b2a.mp4`
    pub rel_path: String,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub duration_seconds: Option<f64>,
    pub tags: Vec<String>,
}
