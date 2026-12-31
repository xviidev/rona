export interface Vec2 {
  x: number;
  y: number;
}

export interface Rect2D {
  min_x: number;
  min_y: number;
  max_x: number;
  max_y: number;
}

export interface Modifiers {
  additive_select: boolean;
  constrain: boolean;
  from_center: boolean;
  bypass_snap: boolean;
  scale_mode?: boolean;
  edit_pivot?: boolean;
}

export type ViewportInput =
  | { type: "resize"; width: number; height: number; scale_factor: number }
  | { type: "pointer_down"; pos: Vec2; pan: boolean; modifiers: Modifiers }
  | { type: "pointer_move"; pos: Vec2; modifiers: Modifiers }
  | { type: "pointer_up"; pos: Vec2; modifiers: Modifiers }
  | { type: "pan"; delta: Vec2 }
  | { type: "zoom_at"; pos: Vec2; factor: number }
  | { type: "fit_scene"; padding_px: number }
  | { type: "zoom_to_selection"; padding_px: number }
  | { type: "set_zoom"; zoom: number }
  | { type: "seek"; time: number }
  | { type: "set_playing"; playing: boolean }
  | { type: "tick"; dt_secs: number }
  | { type: "clear_selection" }
  | { type: "select_nodes"; ids: string[] }
  | { type: "cancel_drag" }
  | { type: "double_click"; pos: Vec2 }
  | { type: "set_edit_scope"; group_id: string | null }
  | { type: "set_auto_keyframe"; enabled: boolean }
  | { type: "set_preview_quality"; quality: "quarter" | "half" | "full" }
  | { type: "start_pen_drawing" }
  | { type: "start_direct_selection" }
  | { type: "start_multi_shape_builder" }
  | { type: "apply_multi_shape_builder" }
  | { type: "cancel_multi_shape_builder" }
  | { type: "enter_vector_edit"; node_id: string; tool?: VectorEditTool | null }
  | { type: "exit_vector_edit" }
  | { type: "set_vector_tool"; tool: VectorEditTool }
  | { type: "set_selected_vertex_radius"; radius: number }
  | { type: "set_selected_vertex_mirroring"; mirroring: HandleMirroring }
  | { type: "delete_selected_vertices" }
  | { type: "enter_crop_edit"; node_id: string }
  | { type: "apply_crop_edit" }
  | { type: "cancel_crop_edit" };

export interface OverlayBox {
  node_id?: string | null;
  screen_rect: Rect2D;
  corners: [Vec2, Vec2, Vec2, Vec2];
  rotation_deg: number;
  script_controlled?: boolean;
}

export interface GizmoHandle {
  kind: string;
  screen_pos: Vec2;
  rotation_deg: number;
  script_controlled?: boolean;
  script_locked?: boolean;
}

export interface ScriptControlMask {
  overwrite: number;
  relative: number;
}

export const SCRIPT_MASK = {
  POS_X: 1 << 0,
  POS_Y: 1 << 1,
  WIDTH: 1 << 2,
  HEIGHT: 1 << 3,
  Z: 1 << 4,
  ROTATION: 1 << 5,
  SCALE_X: 1 << 6,
  SCALE_Y: 1 << 7,
  SKEW: 1 << 8,
  STYLE: 1 << 9,
  TEXT: 1 << 10,
  AUDIO: 1 << 11,
  MEDIA: 1 << 12,
  PATH: 1 << 13,
  TIMING: 1 << 14,
} as const;

export interface GuideLine {
  from: Vec2;
  to: Vec2;
  kind: string;
  label?: string | null;
}

export interface GizmoHud {
  anchor: Vec2;
  placement: "below" | "above";
  text: string;
  snapped: boolean;
}

export interface OverlayPathGuide {
  node_id: string;
  points: Vec2[];
  closed: boolean;
}

export type VectorEditTool = "move" | "lasso" | "pen" | "paint" | "bend" | "cut" | "erase" | "shape_builder" | "variable_width";

export interface OverlayVectorVertex {
  index: number;
  screen_pos: Vec2;
  selected: boolean;
  hovered: boolean;
  corner_radius: number;
  mirroring: HandleMirroring;
}

export interface OverlayVectorSegment {
  index: number;
  p0: Vec2;
  c1: Vec2;
  c2: Vec2;
  p3: Vec2;
  hovered: boolean;
}

export interface OverlayVectorHandle {
  seg_index: number;
  is_start: boolean;
  anchor_pos: Vec2;
  handle_pos: Vec2;
  hovered: boolean;
}

export interface OverlayPenPreview {
  p0: Vec2;
  c1: Vec2;
  c2: Vec2;
  p3: Vec2;
}

export interface OverlayVectorRegion {
  polygon: Vec2[];
  filled: boolean;
  hovered: boolean;
}

export interface OverlayWidthHandle {
  seg_index: number;
  t: number;
  center_pos: Vec2;
  left_pos: Vec2;
  right_pos: Vec2;
  width: number;
}

export interface OverlayVectorEdit {
  node_id: string;
  tool: VectorEditTool;
  vertices: OverlayVectorVertex[];
  segments: OverlayVectorSegment[];
  handles: OverlayVectorHandle[];
  pen_preview?: OverlayPenPreview | null;
  lasso_polygon?: Vec2[];
  regions?: OverlayVectorRegion[];
  shape_builder_trail?: Vec2[];
  width_handles?: OverlayWidthHandle[];
  selected_vertices: number[];
}

export interface OverlayBuilderRegion {
  id: number;
  group_id: number;
  polygon: Vec2[];
  hovered: boolean;
  in_drag: boolean;
}

export interface OverlayShapeBuilder {
  source_node_ids: string[];
  regions: OverlayBuilderRegion[];
  drag_trail?: Vec2[];
  is_erase_mode: boolean;
}

export type CropHandleKind =
  | "north_west"
  | "north"
  | "north_east"
  | "east"
  | "south_east"
  | "south"
  | "south_west"
  | "west"
  | "inside";

export interface OverlayCropHandle {
  kind: CropHandleKind;
  screen_pos: Vec2;
  hovered: boolean;
  active: boolean;
}

export interface OverlayCropEdit {
  node_id: string;
  full_corners: [Vec2, Vec2, Vec2, Vec2];
  crop_corners: [Vec2, Vec2, Vec2, Vec2];
  rotation_deg: number;
  handles: OverlayCropHandle[];
  active_handle?: CropHandleKind | null;
  crop_edges: [number, number, number, number];
  is_dragging: boolean;
}

export interface OverlayOutline {
  node_id: string;
  paths?: OverlayPathGuide[];
  bounds: OverlayBox;
}

export interface OverlayFrame {
  scene_rect: Rect2D;
  hover_outline?: OverlayOutline | null;
  member_outlines: OverlayOutline[];
  selection_box?: OverlayBox | null;
  handles: GizmoHandle[];
  guides: GuideLine[];
  path_guides?: OverlayPathGuide[];
  marquee_rect?: Rect2D | null;
  vector_edit?: OverlayVectorEdit | null;
  shape_builder?: OverlayShapeBuilder | null;
  crop_edit?: OverlayCropEdit | null;
  pen_drawing_armed?: boolean;
  direct_selection_armed?: boolean;
  hud?: GizmoHud | null;
  cursor: string;
}

export type HandleMirroring = "none" | "angle" | "angle_and_length";

export type BooleanOp = "unite" | "subtract" | "intersect" | "exclude" | "divide";

export interface VectorVertex {
  x: number;
  y: number;
  corner_radius: number;
  mirroring: HandleMirroring;
}

export interface VectorSegment {
  start: number;
  end: number;
  tangent_start: Vec2;
  tangent_end: Vec2;
}

export interface VectorRegion {
  loops: number[][];
  fill_rule?: "non_zero" | "even_odd";
  filled?: boolean;
}

export interface WidthProfilePoint {
  seg_index: number;
  t: number;
  left_width: number;
  right_width: number;
}

export type MorphAlgorithm = "organic" | "linear" | "elastic";

export type MorphWaveDirection =
  | "none"
  | "left_to_right"
  | "right_to_left"
  | "top_to_bottom"
  | "radial_out"
  | "clockwise";

export type MorphSubpathPolicy = "centroid" | "nearest_edge" | "split";

export interface MorphTarget {
  id: string;
  label: string;
  d: string;
  view_box?: [number, number, number, number] | null;
  source_node_id?: string | null;
}

export interface ShapeMorph {
  enabled: boolean;
  targets: MorphTarget[];
  progress: number;
  algorithm: MorphAlgorithm;
  wave_direction: MorphWaveDirection;
  stagger: number;
  overshoot: number;
  phase_offset: number;
  reverse_winding: boolean;
  subpath_policy: MorphSubpathPolicy;
}

export interface VectorNetwork {
  vertices: VectorVertex[];
  segments: VectorSegment[];
  regions?: VectorRegion[];
  width_profile?: WidthProfilePoint[];
}

export interface LayerSummary {
  id: string;
  name: string;
  kind: string;
  role?: string | null;
  visible: boolean;
  locked: boolean;
  x: number;
  y: number;
  z?: number;
  w: number;
  h: number;
  rotation: number;
  scale_x?: number;
  scale_y?: number;
  skew_x?: number;
  skew_y?: number;
  anchor_x: number;
  anchor_y: number;
  opacity: number;
  blend_mode?: string;
  clip_content?: boolean;
  corner_radius: number;
  corner_radii?: [number, number, number, number];
  corner_smoothing?: number;
  shape_sides?: number | null;
  shape_inner_radius?: number | null;
  shape_corner_rounding?: number | null;
  line_from?: Vec2 | null;
  line_to?: Vec2 | null;
  path_d?: string | null;
  path_trim_start?: number | null;
  path_trim_end?: number | null;
  path_trim_offset?: number | null;
  path_fill_rule?: "non_zero" | "even_odd" | null;
  vector_network?: VectorNetwork | null;
  shape_morph?: ShapeMorph | null;
  morph_progress_kfs?: Array<{ time: number; value: number }>;
  fill_kind?: "solid" | "linear" | "radial" | "conic";
  fill_hex?: string | null;
  fill_hex_2?: string | null;
  fill_angle?: number;
  layout?: {
    mode: "flex" | "grid";
    direction: "row" | "column";
    gap: number;
    padding: number;
    align: "start" | "center" | "end" | "stretch";
    justify: "start" | "center" | "end" | "space_between" | "space_around" | "space_evenly";
    grid_columns: number;
  } | null;
  stroke_width?: number;
  stroke_hex?: string | null;
  stroke_align?: "inside" | "center" | "outside" | null;
  stroke_cap?: "butt" | "round" | "square" | null;
  stroke_join?: "miter" | "round" | "bevel" | null;
  stroke_dash?: "solid" | "dashed" | "dotted" | null;
  shadow_enabled?: boolean;
  shadow_blur?: number;
  shadow_offset_x?: number;
  shadow_offset_y?: number;
  shadow_hex?: string | null;
  inner_shadow_enabled?: boolean;
  inner_shadow_blur?: number;
  inner_shadow_spread?: number;
  inner_shadow_offset_x?: number;
  inner_shadow_offset_y?: number;
  inner_shadow_hex?: string | null;
  text?: string | null;
  text_spans?: TextSpanSummary[] | null;
  font_size?: number | null;
  font_family?: string | null;
  font_weight?: number | null;
  italic?: boolean | null;
  line_height?: number | null;
  letter_spacing?: number | null;
  text_align?: "left" | "center" | "right" | "justify" | null;
  vertical_align?: "top" | "middle" | "bottom" | null;
  text_transform?: "none" | "uppercase" | "lowercase" | "capitalize" | "title_case" | null;
  text_sizing?: "auto_width" | "auto_height" | "fixed" | null;
  text_overflow?: "wrap" | "ellipsis" | "shrink_to_fit" | null;
  text_bg_enabled?: boolean;
  text_bg_hex?: string | null;
  text_bg_mode?: "box" | "per_line" | null;
  text_bg_radius?: number | null;
  text_bg_padding_x?: number | null;
  text_bg_padding_y?: number | null;
  text_path_d?: string | null;
  text_path_offset?: number | null;
  text_path_baseline?: number | null;
  text_path_align?: "baseline" | "center" | "ascender" | "descender" | null;
  text_path_side?: "outside" | "inside" | null;
  text_path_effect?: "rainbow" | "stair_step" | "skew" | null;
  text_path_fit?: boolean | null;
  text_path_flip?: boolean | null;
  has_warp?: boolean | null;
  warp_intensity?: number | null;
  warp_preset?: string | null;
  warp_bend?: number | null;
  warp_h_distort?: number | null;
  warp_v_distort?: number | null;
  warp_cols?: number | null;
  warp_rows?: number | null;
  audio_pan?: number;
  audio_fade_in?: number;
  audio_fade_out?: number;
  video_speed?: number | null;
  video_reversed?: boolean | null;
  video_loop?: boolean | null;
  composition_element_id?: string | null;
  composition_in_point?: number | null;
  composition_speed?: number | null;
  composition_loop?: boolean | null;
  composition_inputs?: Record<string, unknown> | null;
  composition_input_defs?: SceneInputDef[] | null;
  start: number;
  duration?: number | null;
  child_count: number;
  effect_id?: string | null;
  script?: string | null;
  anim_in?: string | null;
  anim_loop?: string | null;
  anim_out?: string | null;
  audio_volume?: number;
  audio_muted?: boolean;
  asset_id?: string | null;
  asset_name?: string | null;
  in_point?: number | null;
  media_speed?: number | null;
  media_loop?: boolean | null;
  freeze_frame?: number | null;
  focal_x?: number | null;
  focal_y?: number | null;
  media_fit?: "contain" | "cover" | "fill" | "none" | null;
  effect_params?: Record<string, unknown> | null;
  attached_effects?: AttachedEffectSummary[];
  transition_id?: string | null;
  transition_easing?: string | null;
  transition_easing_points?: [number, number, number, number] | null;
  transition_direction?: number | null;
  transition_wgsl?: string | null;
  transition_target_a?: string | null;
  transition_target_b?: string | null;
  crop?: CropEdges | null;
  mask?: MaskSummary | null;
  keyframes?: KeyframeSummary[];
  prop_keyframes?: Record<string, number[]>;
  anim_loop_spec?: AnimLoopSpec | null;
  children?: LayerSummary[];
}

export interface AnimLoopSpec {
  mode: "clamp" | "repeat" | "ping_pong";
  count?: number | null;
  fit_to_duration?: boolean;
}

export interface AttachedEffectSummary {
  id: string;
  name: string;
  visible: boolean;
  effect_id: string;
  effect_params?: Record<string, unknown> | null;
}

export interface TextSpanSummary {
  text: string;
  font_weight?: number | null;
  italic?: boolean;
  underline?: boolean;
  strikethrough?: boolean;
  fill_hex?: string | null;
  font_size?: number | null;
  font_family?: string | null;
  start_sec?: number | null;
  end_sec?: number | null;
  active_fill_hex?: string | null;
  active_font_family?: string | null;
  active_font_weight?: number | null;
  active_italic?: boolean | null;
  active_underline?: boolean | null;
  active_strikethrough?: boolean | null;
  active_scale?: number | null;
  active_offset_x?: number | null;
  active_offset_y?: number | null;
  active_rotation?: number | null;
  active_stroke_hex?: string | null;
  active_stroke_width?: number | null;
  active_shadow_enabled?: boolean | null;
  active_shadow_hex?: string | null;
  active_shadow_blur?: number | null;
  active_shadow_offset_x?: number | null;
  active_shadow_offset_y?: number | null;
  active_bg_enabled?: boolean | null;
  active_bg_hex?: string | null;
  active_bg_radius?: number | null;
  active_bg_padding_x?: number | null;
  active_bg_padding_y?: number | null;
}

export interface KeyframeSummary {
  time: number;
  easing: string;
  points?: [number, number, number, number] | null;
}

export interface SceneInputDef {
  key: string;
  label: string;
  kind:
    | { type: "text" }
    | { type: "color" }
    | { type: "boolean" }
    | { type: "number"; min: number; max: number; step: number }
    | { type: string; [key: string]: unknown };
  default_value: unknown;
  group?: string | null;
  description?: string | null;
}

export type StudioLayer = LayerSummary;
export type StudioMedia = MediaItem;

export function findLayerById(layers: LayerSummary[], id: string): LayerSummary | undefined {
  for (const layer of layers) {
    if (layer.id === id) return layer;
    if (layer.children?.length) {
      const hit = findLayerById(layer.children, id);
      if (hit) return hit;
    }
  }
  return undefined;
}

export function findLayerWithAbsStart(
  layers: LayerSummary[],
  id: string,
  accStart = 0,
  parentId: string | null = null
): { layer: LayerSummary; absStart: number; parentId: string | null } | undefined {
  for (const layer of layers) {
    const absStart = accStart + Math.max(0, layer.start || 0);
    if (layer.id === id) return { layer, absStart, parentId };
    if (layer.children?.length) {
      const hit = findLayerWithAbsStart(layer.children, id, absStart, layer.id);
      if (hit) return hit;
    }
  }
  return undefined;
}

export interface BrandKit {
  brand_name: string;
  colors: string[];
  font_family: string;
}

export interface RecentProjectEntry {
  name: string;
  path: string;
  width: number;
  height: number;
  mode?: string;
  updated_at: number;
}

export interface TemplateEntry {
  id: string;
  name: string;
  category: string;
  description?: string;
  mode?: string;
  width: number;
  height: number;
  duration: number;
  thumbnail?: string | null;
}

/**
 * Returns true when `pkgMode` supports `activeMode`.
 * Empty/undefined `pkgMode` or `"all"` matches any mode.
 * Comma-separated tokens (e.g. `"forma,reel"`) match case-insensitively.
 */
export function packageSupportsMode(pkgMode: string | undefined, activeMode: string): boolean {
  const pkg = (pkgMode ?? "").trim().toLowerCase();
  if (!pkg || pkg === "all") return true;
  const active = activeMode.trim().toLowerCase();
  if (!active) return true;
  return pkg.split(",").some((tok) => {
    const t = tok.trim();
    return t === "all" || t === active;
  });
}

export type KeyChoice = "shift" | "alt" | "ctrl" | "meta";

export interface KeymapConfig {
  additive_select: KeyChoice;
  constrain: KeyChoice;
  from_center: KeyChoice;
  bypass_snap: KeyChoice;
  edit_pivot?: KeyChoice;
  scale_mode?: KeyChoice;
  pan_button: "middle" | "right";
}

export type TextResizeBehavior =
  | "hybrid"
  | "box_only"
  | "reflow_only"
  | "scale_font_always";

export interface InteractionConfig {
  read_only: boolean;
  allow_select: boolean;
  allow_multiselect: boolean;
  allow_marquee: boolean;
  allow_move: boolean;
  allow_resize: boolean;
  allow_rotate: boolean;
  allow_pivot: boolean;
  require_modifier_for_pivot?: boolean;
  allow_pan: boolean;
  allow_zoom: boolean;
  allow_double_click_scope: boolean;
  text_resize_behavior: TextResizeBehavior;
}

export interface GizmoConfig {
  show_selection_box?: boolean;
  show_hover_outline?: boolean;
  show_member_outlines?: boolean;
  show_corner_handles: boolean;
  show_edge_handles: boolean;
  show_rotate_handle: boolean;
  show_pivot_handle: boolean;
  show_hud?: boolean;
  show_guides?: boolean;
  show_path_guides?: boolean;
  rotate_placement: "top" | "bottom";
  lock_aspect_ratio: boolean;
  handle_hit_radius_px?: number;
  rotate_stem_px?: number;
}

export interface AiProviderEntry {
  id: string;
  name: string;
  base_url: string;
  models_url?: string;
  api_key: string;
  custom_headers?: string;
  models: string[];
}

export interface HttpKeyValue {
  enabled: boolean;
  key: string;
  value: string;
}

export type HttpBodyMode = "json" | "multipart" | "binary" | "none";

export interface HttpPreUploadSpec {
  enabled: boolean;
  method: string;
  endpoint_path: string;
  query_params: HttpKeyValue[];
  headers: HttpKeyValue[];
  body_mode: HttpBodyMode;
  multipart_fields: HttpKeyValue[];
  raw_body: string;
  body_json: string;
  response_mapping: string;
}

export interface HttpPollingSpec {
  enabled: boolean;
  method: string;
  endpoint_path: string;
  query_params: HttpKeyValue[];
  headers: HttpKeyValue[];
  body_mode: HttpBodyMode;
  multipart_fields: HttpKeyValue[];
  raw_body: string;
  body_json: string;
  response_mapping: string;
}

export interface HttpEndpointSpec {
  method: string;
  endpoint_path: string;
  query_params: HttpKeyValue[];
  headers: HttpKeyValue[];
  body_mode: HttpBodyMode;
  multipart_fields: HttpKeyValue[];
  raw_body: string;
  body_json: string;
  response_mapping: string;
  pre_upload: HttpPreUploadSpec;
  polling: HttpPollingSpec;
}

export interface AiTaskBinding {
  provider_id: string;
  model: string;
  endpoint?: HttpEndpointSpec;
}

export interface AiSettingsConfig {
  providers: AiProviderEntry[];
  chat: AiTaskBinding;
  image: AiTaskBinding;
  transcriber: AiTaskBinding;
  speech?: AiTaskBinding;
}

export interface AiTranscriptWord {
  word: string;
  start_sec: number;
  end_sec: number;
}

export interface AiTranscribeResult {
  words: AiTranscriptWord[];
  full_text: string;
  offset_sec: number;
}

export interface AppSettings {
  default_mode: "forma" | "reel";
  snap_threshold_px: number;
  angle_magnet_deg: number;
  gizmo?: GizmoConfig;
  interaction?: InteractionConfig;
  keymap: KeymapConfig;
  ai?: AiSettingsConfig;
}

export interface CropEdges {
  top: number;
  right: number;
  bottom: number;
  left: number;
}

export interface MaskSummary {
  mask_node_id: string | null;
  kind: "alpha" | "luminance" | "inverted_alpha" | "inverted_luminance";
  feather: number;
  keep_mask_visible: boolean;
}

export interface MediaImportProgress {
  job_id: string;
  name: string;
  kind: string;
  stage: string;
  percent: number;
  done: boolean;
  error?: string | null;
}

export interface ExportProgress {
  current: number;
  total: number;
  percent: number;
  fps?: number;
  stage: string;
  encoder?: string | null;
}

export interface ProjectIoProgress {
  op: "open" | "save";
  stage: string;
  percent: number;
  done: boolean;
  error?: string | null;
}

export interface WasmBootProgress {
  stage: string;
  percent: number;
  done: boolean;
  failed?: boolean;
  message?: string | null;
}

export interface MediaItem {
  id: string;
  name: string;
  kind: string;
  path: string;
  width?: number | null;
  height?: number | null;
  duration_secs?: number | null;
  waveform_peaks: number[];
  thumbnail_data_url?: string | null;
}

export interface EffectParamSchema {
  key: string;
  label: string;
  default?: unknown;
  min?: number | null;
  max?: number | null;
  step?: number | null;
  unit?: string | null;
  kind?: { type: string; min?: number; max?: number; step?: number };
}

export interface AnimationPresetDescriptor {
  id: string;
  label: string;
  category: string;
  mode?: string;
  phase: "in" | "loop" | "out";
  default_duration: number;
  params: EffectParamSchema[];
}

export interface EffectDescriptor {
  id: string;
  label: string;
  category: string;
  mode?: string;
  params: EffectParamSchema[];
}

export interface PlaybackTickResult {
  time: number;
  is_playing: boolean;
  duration: number;
  needs_render: boolean;
  is_buffering?: boolean;
  cached_ranges?: [number, number][];
  disk_cached_ranges?: [number, number][];
}

export interface PageSummary {
  id: string;
  name: string;
  width: number;
  height: number;
  bg_hex?: string | null;
  layer_count: number;
}

export interface MotionTrackQuad {
  tl: [number, number];
  tr: [number, number];
  br: [number, number];
  bl: [number, number];
}

export interface MotionTrackSummary {
  id: string;
  name: string;
  source_node_id: string;
  mode: "planar_quad" | "point2_d" | "point_2d";
  reference_time: number;
  reference_quad: MotionTrackQuad;
  sample_count: number;
  avg_confidence: number;
  attached_target_ids: string[];
}

export interface StudioState {
  pages?: PageSummary[];
  active_page_index?: number;
  tracks?: MotionTrackSummary[];
  scene: {
    name: string;
    width: number;
    height: number;
    fps: number;
    duration: number;
    bg_hex?: string;
    root_script?: string | null;
    inputs?: SceneInputDef[];
    proxy_quality?: "off" | "half" | "quarter";
  };
  clock: {
    time: number;
    duration?: number | null;
    fps: number;
    is_playing: boolean;
  };
  camera: {
    pan: Vec2;
    zoom: number;
    viewport_w: number;
    viewport_h: number;
  };
  snap_enabled: boolean;
  snap_threshold_px?: number;
  angle_magnet_deg?: number;
  gizmo_config?: GizmoConfig;
  templates?: TemplateEntry[];
  brand_kit?: BrandKit;
  recent_projects?: RecentProjectEntry[];
  needs_render: boolean;
  selected: string[];
  script_controlled_nodes?: Record<string, ScriptControlMask>;
  overlay: OverlayFrame;
  layers: LayerSummary[];
  media_count: number;
  media: MediaItem[];
  can_undo: boolean;
  can_redo: boolean;
  undo_count: number;
  redo_count: number;
  project_path?: string | null;
  project_mode?: string;
  catalog: EffectDescriptor[];
  audio_effects?: EffectDescriptor[];
  transitions?: EffectDescriptor[];
  animations?: AnimationPresetDescriptor[];
  shapes?: ShapeDescriptor[];
  elements?: ElementDescriptor[];
  text_presets?: TextPresetDescriptor[];
  subtitle_presets?: SubtitlePresetDescriptor[];
  palettes?: PaletteDescriptor[];
  fonts?: FontPackageDescriptor[];
  brands?: BrandDescriptor[];
}

export interface TextPresetDescriptor {
  id: string;
  label: string;
  category?: string;
  mode?: string;
  description?: string;
  sample_text: string;
  font_family: string;
  font_size: number;
  font_weight: number;
  italic?: boolean;
  letter_spacing?: number;
  line_height?: number;
  uppercase?: boolean;
  fill_hex: string;
  stroke_hex?: string | null;
  stroke_width?: number;
  shadow_hex?: string | null;
  shadow_blur?: number;
  shadow_offset_x?: number;
  shadow_offset_y?: number;
  bg_hex?: string | null;
  bg_padding_x?: number;
  bg_padding_y?: number;
  bg_radius?: number;
  anim_in?: string | null;
}

export interface SubtitlePresetDescriptor {
  id: string;
  label: string;
  category?: string;
  mode?: string;
  description?: string;
  font_family: string;
  font_size: number;
  font_weight: number;
  uppercase?: boolean;
  text_hex: string;
  active_hex: string;
  stroke_hex?: string | null;
  stroke_width?: number;
  shadow_hex?: string | null;
  shadow_blur?: number;
  bg_hex?: string | null;
  bg_radius?: number;
  y_ratio?: number;
  max_words_per_line?: number;
  active_scale?: number;
  anim_in?: string | null;
}

export interface PaletteDescriptor {
  id: string;
  label: string;
  category?: string;
  mode?: string;
  description?: string;
  colors: string[];
}

export interface FontPackageFile {
  weight?: number;
  italic?: boolean;
  src: string;
  format?: string | null;
}

export interface FontPackageDescriptor {
  id: string;
  family: string;
  label: string;
  category?: string;
  mode?: string;
  description?: string;
  weights: number[];
  italic?: boolean;
  files: FontPackageFile[];
  fallback?: string | null;
}

export interface BrandDescriptor {
  id: string;
  name: string;
  tagline?: string;
  mode?: string;
  description?: string;
  namespace?: string;
  palette_ids: string[];
  font_ids: string[];
  logo_ids: string[];
  text_preset_ids: string[];
  subtitle_preset_ids: string[];
  template_ids: string[];
}

export interface ElementDescriptor {
  id: string;
  label: string;
  category?: string;
  mode?: string;
  description?: string;
  width?: number;
  height?: number;
  duration?: number | null;
}

export interface ShapeDescriptor {
  id: string;
  label: string;
  category?: string;
  mode?: string;
  meta?: string;
  width?: number;
  height?: number;
  fill_hex?: string;
  corners?: number;
  stroke_width?: number;
  stroke_hex?: string;
  geometry: Record<string, unknown>;
  preview_svg?: string | null;
}

export type VideoExportFormat = "mp4" | "mov" | "webm" | "gif";
export type ImageExportFormat = "png" | "jpeg" | "webp" | "svg";
export type VideoQualityPreset = "draft" | "medium" | "high" | "ultra";
export type VideoEncoderPref = "auto" | "cpu";

export interface VideoExportOptions {
  format: VideoExportFormat;
  width?: number | null;
  height?: number | null;
  fps?: number | null;
  quality: VideoQualityPreset;
  encoder: VideoEncoderPref;
  include_audio: boolean;
  audio_bitrate_kbps: number;
}

export interface ImageExportOptions {
  format: ImageExportFormat;
  scale: number;
  quality: number;
}

export interface ViewportBackendInfo {
  native_gpu: boolean;
  adapter: string | null;
  backend: string;
  error: string | null;
}

export interface ScriptSymbolDoc {
  name: string;
  kind: string;
  detail: string;
  doc: string;
  insert_text?: string | null;
}

export interface ScriptParamDoc {
  key: string;
  label: string;
  kind: string;
  default_value: unknown;
  min?: number | null;
  max?: number | null;
  step?: number | null;
  unit?: string | null;
}

export interface ScriptEffectDoc {
  id: string;
  label: string;
  category: string;
  domain: string;
  params: ScriptParamDoc[];
}

export interface ScriptTransitionDoc {
  id: string;
  label: string;
  params: ScriptParamDoc[];
}

export interface ScriptCatalog {
  engine: string;
  globals: ScriptSymbolDoc[];
  scene_members: ScriptSymbolDoc[];
  node_members: ScriptSymbolDoc[];
  inputs_members: ScriptSymbolDoc[];
  ease_members: ScriptSymbolDoc[];
  sub_members: Record<string, ScriptSymbolDoc[]>;
  node_types: string[];
  effects: ScriptEffectDoc[];
  transitions: ScriptTransitionDoc[];
}

export interface ScriptValidationResult {
  ok: boolean;
  message?: string | null;
  line?: number | null;
  column?: number | null;
}

export type PackagePreviewKind =
  | "transition"
  | "effect"
  | "animation"
  | "shape"
  | "element"
  | "text"
  | "subtitle";

export interface ScriptRunResult {
  ok: boolean;
  error?: string | null;
  logs: string[];
  overrides: Record<string, unknown>;
  mutations_applied: number;
  engine?: string;
  state?: StudioState;
}


export interface AiAgentMessageInput {
  role: "user" | "assistant";
  content: string;
}

export interface AiAgentToolStep {
  id: string;
  name: string;
  arguments: Record<string, unknown>;
  output: unknown;
  ok: boolean;
  duration_ms: number;
}

export interface AiAgentChatResult {
  reply: string;
  steps: AiAgentToolStep[];
  mutated: boolean;
  model: string;
  state: StudioState;
}
