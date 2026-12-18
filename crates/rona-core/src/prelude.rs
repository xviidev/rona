//! Prelude ergonomis untuk konsumen `rona-core` (aplikasi video, editor grafis, renderer, maupun CLI).

pub use crate::anim::{
    AnimProp, AnimValue, EasingKind, EvalTransform, Keyframe, AnimationPresets, LoopMode, LoopSpec, MotionPreset,
    MotionPresetKind, RonaAnimation, SpeedRampPreset,
};
pub use crate::node::{
    FillRule, MediaFit, RonaBody, ShapeGeometry, ShaderRequirement, ShaderSource, ShaderUniform, SpanActiveStyle,
    SpanTiming, TextAlign, TextBackground, TextBackgroundMode, TextDoc, TextOverflow, TextSpan,
    TextTransform, TransitionKind, VerticalAlign,
};
pub use crate::primitives::{CornerSpec, Edges, FlexAlign, FlexItem, Length, PositionMode, SizeSpec, Vec2};
pub use crate::package::{
    load_rona, load_rona_bytes, save_rona, save_rona_bytes, RonaManifest, RonaPackage, RonaTarget,
    CURRENT_SCHEMA_VERSION,
};
pub use crate::render::{
    evaluate_batch, evaluate_rona, evaluate_rona_with_duration, evaluate_rona_with_packages,
    AudioMixItem, Rect2D, RenderItem, RenderPlan, ResolvedCanvasBackground, ResolvedMask,
    ResolvedNodeBody, ResolvedShapeGeometry, ResolvedTextDoc, ResolvedTextSpan,
};
pub use crate::script_runtime::{
    active_script_runtime, register_script_runtime, run_script_init, ScriptAssetInfo,
    ScriptEvalContext, ScriptInitResult, ScriptRuntime, ScriptRuntimeOutput,
};
pub use crate::style::{
    AudioEq, Bindable, BlendMode, ColorAdjust, DashSpec, ShadowSpec, FilterEffect, GradientStop,
    InputDef, InputKind, LineCap, LineJoin, MaskCombineMode, MaskKind, MaskSpec,
    Paint, RichTextFeatures, RonaStyle, StrokeAlign, StrokeSpec,
};
pub use crate::tree::{
    CanvasBackground, CanvasSpec, FontSpec, LayoutAlign, LayoutDirection, LayoutMode, LayoutJustify,
    LayoutSpec, RepeatSpec, Rona, AudioFade, RonaAudio, RonaPlacement, RonaTiming,
};
pub use crate::validate::{ValidationCode, ValidationIssue, ValidationSeverity};
pub use crate::{AssetKind, RonaError, SharedAsset};
