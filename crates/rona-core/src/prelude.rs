//! Impor ringkas API publik stabil `rona-core` (Schema v1).

pub use crate::anim::{
    apply_easing, eval_speed_at, has_speed_ramp, integrate_speed_curve, prop, AnimValue,
    Animation, EasingKind, EvalAnimation, LoopMode, LoopSpec, Track, TrackKeyframe,
};
pub use crate::content::{
    base_id, Content, EffectSpec, FillRule, MediaFit, ShaderSource, ShapeGeometry, SpanActiveStyle,
    SpanTiming, TextAlign, TextBackground, TextBackgroundMode, TextDoc, TextPathAlign, TextPathEffect, TextPathSide, TextPathSpec, TextOverflow, TextSpan,
    TextTransform, TransitionSpec, VerticalAlign,
};
pub use crate::morph::{
    evaluate_shape_morph, CubicSeg, CubicSubpath, MorphAlgorithm, MorphSubpathPolicy,
    MorphTarget, MorphWaveDirection, ShapeMorph,
};
pub use crate::ops::{
    apply_flat_patch, build_parent_index, insert_node, json_deep_merge, move_node, remove_node,
};
pub use crate::package::{
    load_package, load_package_bytes, save_package, save_package_bytes, Manifest, Package, Target,
    CURRENT_SCHEMA_VERSION, RONA_EXTENSION,
};
pub use crate::primitives::{
    format_rgba_hex, lerp_hex_color, parse_hex_rgba, Color, CornerSpec, Edges, FlexAlign, FlexItem,
    Length, ParamValue, PositionMode, SizeSpec, Vec2,
};
pub use crate::render::{
    evaluate_batch, evaluate_scene, evaluate_scene_simple, interpolate_template, AudioMixItem,
    EvalContext, TextMeasurer, Rect2D, RenderItem, RenderPlan, ResolvedContent, ResolvedEffect, ResolvedMask,
    ResolvedShadow, ResolvedShapeGeometry, ResolvedStroke, ResolvedStyle, ResolvedTextBackground,
    ResolvedTextDoc, ResolvedTextPath, ResolvedTextSpan, ResolvedTransition, ResolvedWarpMesh,
};
pub use crate::script_runtime::{
    ScriptAssetInfo, ScriptEvalContext, ScriptRuntime, ScriptRuntimeOutput,
};
pub use crate::scene::{PAGE_ROLE, 
    Audio, AudioFade, FontSpec, Frame, Layout, LayoutAlign, LayoutDirection, LayoutJustify,
    LayoutMode, Node, Scene, Timing, Transform,
};
pub use crate::style::{
    Bindable, BlendMode, DashSpec, GradientStop, InputDef, InputKind, LineCap, LineJoin,
    MaskCombineMode, MaskKind, MaskSpec, Paint, RichTextFeatures, ShadowSpec, StrokeAlign,
    StrokeSpec, Style, WarpMesh, eval_warp_surface,
};
pub use crate::validate::{ValidationCode, ValidationIssue, ValidationSeverity};
pub use crate::vector_network::{ContourEdge, HandleMirroring, VectorContour, VectorNetwork, VectorRegion, VectorSegment, VectorVertex};
pub use crate::{AssetKind, RonaError, SharedAsset};

pub use crate::catalog::{
    load_packages_from_dir, load_packages_from_files, AnimationPhase, AnimationPresetDescriptor,
    AudioDspNodeSpec, BrandDescriptor, EffectCatalog, PackageCatalog, EffectDescriptor, EffectDomain,
    ElementDescriptor, FontPackageDescriptor, FontPackageFile, PackageLoadReport,
    PaletteDescriptor, ParamSchema, PassInput, PassSampler, PassTargetFormat, ShaderPassSpec,
    ShapeDescriptor, SubtitlePresetDescriptor, TemplateDescriptor, TextPresetDescriptor,
    TransitionDescriptor,
};
