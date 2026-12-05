use uuid::Uuid;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum EditorMode {
    Normal,
    #[default]
    Advanced,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActiveTool {
    Launcher,
    Forma,
    Spark,
    Reel,
    Still,
    Relay,
}

impl ActiveTool {
    pub fn studio_title(self) -> &'static str {
        match self {
            Self::Launcher => "Beranda",
            Self::Forma => "Forma Studio",
            Self::Spark => "Spark Studio",
            Self::Reel => "Editor",
            Self::Still => "Still Studio",
            Self::Relay => "Relay Hub",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DockSection {
    Templates,
    Media,
    Transition,
    Elements,
    Text,
    Document,
    Effects,
    Script,
    Projects,
}

impl DockSection {
    pub fn label(self) -> &'static str {
        match self {
            Self::Templates => "Templat",
            Self::Media => "Media",
            Self::Transition => "Transisi",
            Self::Elements => "Elemen",
            Self::Text => "Teks",
            Self::Document => "Dokumen",
            Self::Effects => "Efek",
            Self::Script => "Skrip",
            Self::Projects => "Proyek",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MediaFilter {
    All,
    Video,
    Image,
    Audio,
}

pub struct MediaItemUi {
    pub id: Uuid,
    pub title: String,
    pub meta: String,
    pub kind: rona_core::AssetKind,
    pub thumbnail: Option<egui::TextureHandle>,
    pub peaks: Vec<f32>,
    pub duration_secs: f64,
    pub loading_bg: bool,
}

pub struct ReelUiState {
    pub editor_mode: EditorMode,
    pub active_section: DockSection,
    pub tool_panel_open: bool,
    pub media_items: Vec<MediaItemUi>,
    pub selected_media_id: Option<Uuid>,
    pub media_search: String,
    pub media_filter: MediaFilter,
    pub add_media_as_overlay: bool,
    pub elements: Vec<rona_core::RonaPackage>,
    pub user_templates: Vec<rona_files::UserTemplateEntry>,
    pub timeline_px_per_sec: f32,
    pub timeline_clip_lanes: std::collections::HashMap<Uuid, usize>,
    pub selected_clip_ids: Vec<Uuid>,
    pub active_compound_id: Option<Uuid>,
    pub preview_zoom: f32,
    pub preview_pan: egui::Vec2,
    pub preview_fullscreen: bool,
    pub monitor_gizmo_active: bool,
    pub mask_gizmo_active: bool,
    pub selected_mask_id: Option<Uuid>,
    pub keyframe_curve_mode: bool,
    pub transition_boundary: Option<(Uuid, Uuid, f64)>,
    pub export_settings: rona_reel::ExportSettings,
    pub export_modal_open: bool,
    pub export_in_progress: bool,
    pub export_progress_pct: f32,
    pub export_status: String,
    pub script_docs_open: bool,
}

impl Default for ReelUiState {
    fn default() -> Self {
        Self {
            editor_mode: EditorMode::Advanced,
            active_section: DockSection::Templates,
            tool_panel_open: true,
            media_items: Vec::new(),
            selected_media_id: None,
            media_search: String::new(),
            media_filter: MediaFilter::All,
            add_media_as_overlay: false,
            elements: Vec::new(),
            user_templates: Vec::new(),
            timeline_px_per_sec: 56.0,
            timeline_clip_lanes: std::collections::HashMap::new(),
            selected_clip_ids: Vec::new(),
            active_compound_id: None,
            preview_zoom: 1.0,
            preview_pan: egui::Vec2::ZERO,
            preview_fullscreen: false,
            monitor_gizmo_active: false,
            mask_gizmo_active: false,
            selected_mask_id: None,
            keyframe_curve_mode: false,
            transition_boundary: None,
            export_settings: rona_reel::ExportSettings::default(),
            export_modal_open: false,
            export_in_progress: false,
            export_progress_pct: 0.0,
            export_status: String::new(),
            script_docs_open: false,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MaskShapeKind {
    None,
    Linear,
    Mirror,
    Circle,
    Rect,
    Capsule,
    Triangle,
    Star,
    Heart,
}

#[derive(Debug, Clone, Copy)]
pub struct ClipMaskParams {
    pub track_idx: usize,
    pub clip_id: Uuid,
    pub mask_id: Option<Uuid>,
    pub shape: MaskShapeKind,
    pub mode: rona_core::MaskCombineMode,
    pub kind: rona_core::MaskKind,
    pub feather: f32,
    pub x: f32,
    pub y: f32,
    pub width_pct: f32,
    pub height_pct: f32,
    pub rotation_deg: f32,
    pub opacity: f32,
}

#[derive(Default)]
pub struct ReelActions {
    pub go_home: bool,
    pub undo: bool,
    pub redo: bool,
    /// Antrean perintah terstruktur `ReelCommand` (Command Pattern) untuk dieksekusi berurutan.
    pub commands: Vec<crate::reel_command::ReelCommand>,
    pub export_video: bool,
    pub cancel_export: bool,
    pub import_media: bool,
    pub paste_media: bool,
    pub add_clip_asset_id: Option<Uuid>,
    pub remove_media_asset_id: Option<Uuid>,
    pub import_element_rnef: bool,
    pub refresh_elements: bool,
    pub add_element_id: Option<Uuid>,
    pub split_clip: bool,
    pub duplicate_clip: bool,
    pub remove_clip: bool,
    pub toggle_play: bool,
    pub skip_start: bool,
    pub skip_end: bool,
    pub toggle_loop: bool,
    pub seek_to: Option<f64>,
    pub select_clip: Option<(usize, usize, Uuid)>,
    pub deselect_clip: bool,
    pub move_clip: Option<(usize, Uuid, f64)>,
    pub reorder_video_clip: Option<(Uuid, usize)>,
    pub trim_clip: Option<(usize, Uuid, f64, f64, f64)>,
    /// `(track_idx, clip_id, scale, position_x, position_y)`
    pub transform_clip: Option<(usize, Uuid, f32, f32, f32)>,
    /// `(track_idx, clip_id, scale, pos_x, pos_y, opacity, volume, speed)`
    pub update_clip_props: Option<(usize, Uuid, f32, f32, f32, f32, f32, f64)>,
    pub set_clip_input: Option<(usize, Uuid, String, serde_json::Value)>,
    pub toggle_keyframe: bool,
    /// `(track_idx, clip_id, prop, value)`
    pub toggle_prop_keyframe: Option<(usize, Uuid, rona_core::AnimProp, f32)>,
    /// `(track_idx, clip_id, mask_node_id, prop, value)`
    pub toggle_mask_prop_keyframe: Option<(usize, Uuid, Uuid, rona_core::AnimProp, f32)>,
    /// `(track_idx, clip_id, kf_idx, new_local_time)`
    pub move_keyframe: Option<(usize, Uuid, usize, f64)>,
    /// `(track_idx, clip_id, muted, reversed)`
    pub toggle_clip_flags: Option<(usize, Uuid, bool, bool)>,
    pub set_clip_rotation: Option<(usize, Uuid, f32)>,
    pub set_clip_placement: Option<(usize, Uuid, rona_core::RonaPlacement)>,
    pub set_clip_style_props: Option<(
        usize,
        Uuid,
        f32,
        rona_core::BlendMode,
        [f32; 4],
        Option<rona_core::CropRect>,
    )>,
    pub set_clip_color_adjust: Option<(usize, Uuid, rona_core::ColorAdjust)>,
    pub set_clip_chroma_key: Option<(usize, Uuid, Option<(String, f32, f32, f32)>)>,
    /// Mengganti daftar FilterEffect GPU kreatif (Vignette, Glow, ChromaticAberration, MotionBlur, HueRotate, Pixelate, Noise, ColorTint).
    pub set_clip_fx_filters: Option<(usize, Uuid, Vec<rona_core::FilterEffect>)>,
    pub set_clip_drop_shadow: Option<(usize, Uuid, bool)>,
    /// Mengatur DropShadow, InnerShadow, dan StrokeSpec pada klip secara lengkap.
    pub set_clip_shadows_stroke: Option<(
        usize,
        Uuid,
        Option<rona_core::DropShadow>,
        Option<rona_core::InnerShadow>,
        Option<rona_core::StrokeSpec>,
    )>,
    pub set_clip_blur: Option<(usize, Uuid, f32)>,
    pub set_clip_mask: Option<ClipMaskParams>,
    pub add_clip_mask: Option<(usize, Uuid, MaskShapeKind)>,
    pub remove_clip_mask: Option<(usize, Uuid, Uuid)>,
    pub set_canvas_background: Option<Option<rona_core::CanvasBackground>>,
    pub set_clip_meta: Option<(
        usize,
        Uuid,
        String,
        bool,
        bool,
        bool,
        Option<rona_core::MediaFit>,
        Option<bool>,
    )>,
    pub set_keyframe_easing: Option<(usize, Uuid, f64, rona_core::EasingKind)>,
    pub set_clip_motion: Option<(
        usize,
        Uuid,
        Option<rona_core::MotionPreset>,
        Option<rona_core::MotionPreset>,
        Option<rona_core::MotionPreset>,
    )>,
    pub add_text_preset: Option<rona_core::RonaPackage>,
    pub apply_text_template: Option<(usize, Uuid, rona_core::RonaPackage)>,
    pub update_text_clip: Option<(usize, Uuid, String, rona_core::RonaBody)>,
    /// Membuat klip subtitle karaoke dari teks/SRT/VTT/ASS: (input, start_sec, dur_sec, max_words, style, replace_existing)
    pub generate_subtitles: Option<(String, f64, f64, usize, rona_core::CaptionStyle, bool)>,
    /// Membuka dialog impor berkas .srt / .vtt / .ass: (max_words, style, replace_existing)
    pub import_srt_file: Option<(usize, rona_core::CaptionStyle, bool)>,
    /// Mengekspor subtitle aktif di Track 0 ke berkas .srt
    pub export_srt_file: bool,
    pub set_project_script: Option<Option<String>>,
    pub set_project_input: Option<(String, serde_json::Value)>,
    /// Menerapkan gaya karaoke baru ke seluruh klip subtitle yang ada di Track 0
    pub restyle_all_subtitles: Option<rona_core::CaptionStyle>,
    pub add_transition_clip: Option<(
        String,
        rona_core::TransitionKind,
        f64,
        f32,
        rona_core::EasingKind,
    )>,
    /// Memperbarui parameter klip transisi terpilih (kind, duration, direction_deg, easing, custom_wgsl).
    pub update_transition_clip: Option<(
        usize,
        Uuid,
        rona_core::TransitionKind,
        f64,
        f32,
        rona_core::EasingKind,
        Option<String>,
    )>,
    pub open_transition_boundary: Option<(Uuid, Uuid, f64, Option<Uuid>)>,
    pub set_audio_fade_pan: Option<(usize, Uuid, f64, f64, f32)>,
    pub update_document_settings: Option<(String, u32, u32, u32, Option<String>)>,
    pub save_project_rona: bool,
    pub save_project_rona_as: bool,
    pub save_project_rona_universal: bool,
    pub open_project_rona_dialog: bool,
    pub open_project_rona: Option<std::path::PathBuf>,
    pub rename_project: Option<String>,
    pub refresh_projects: bool,
    pub new_project: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FormaSection {
    Templates,
    Content,
    Assets,
    Text,
    Shapes,
    Layers,
    Projects,
    Script,
    Export,
}

impl FormaSection {
    pub fn label(self) -> &'static str {
        match self {
            Self::Templates => "Templat",
            Self::Content => "Konten",
            Self::Assets => "Aset",
            Self::Text => "Teks",
            Self::Shapes => "Bentuk",
            Self::Layers => "Lapisan",
            Self::Projects => "Proyek",
            Self::Script => "Skrip",
            Self::Export => "Ekspor",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum FormaCanvasTool {
    #[default]
    Select,
    Pen,
    NodeEdit,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FormaPenNode {
    /// Koordinat titik jangkar relatif terhadap pusat kanvas (px).
    pub pos: [f32; 2],
    /// Handle masuk (cubic Bezier) relatif terhadap `pos` — independen agar sudut lancip tidak meluruskan kurva sebelumnya.
    pub handle_in: Option<[f32; 2]>,
    /// Handle keluar (cubic Bezier) relatif terhadap `pos`.
    pub handle_out: Option<[f32; 2]>,
    /// Radius sudut per titik (ala Live Corners Illustrator) untuk titik sudut tajam.
    pub corner_radius: f32,
    /// Jika `true`, handle masuk dan handle keluar bergerak independen (sudut terpisah/asimetris).
    pub broken_handles: bool,
}

pub struct FormaUiState {
    pub editor_mode: EditorMode,
    pub active_section: FormaSection,
    pub panel_open: bool,
    pub canvas_zoom: f32,
    pub canvas_pan: egui::Vec2,
    pub show_grid: bool,
    pub active_tool: FormaCanvasTool,
    pub pen_nodes: Vec<FormaPenNode>,
    pub pen_redo_nodes: Vec<FormaPenNode>,
    pub pen_sharp_mode: bool,
    /// Sedang menahan drag pada titik awal untuk mengatur kurva penutup path sebelum dilepas.
    pub pen_closing_drag: bool,
    /// ID layer yang sedang diedit titik/kurvanya dalam mode `NodeEdit`.
    pub node_edit_layer_id: Option<Uuid>,
    pub node_edit_nodes: Vec<FormaPenNode>,
    pub node_edit_closed: bool,
    pub node_edit_selected: Vec<usize>,
    pub export_settings: rona_forma::FormaExportSettings,
    pub script_docs_open: bool,
}

impl Default for FormaUiState {
    fn default() -> Self {
        Self {
            editor_mode: EditorMode::Advanced,
            active_section: FormaSection::Templates,
            panel_open: true,
            canvas_zoom: 1.0,
            canvas_pan: egui::Vec2::ZERO,
            show_grid: false,
            active_tool: FormaCanvasTool::Select,
            pen_nodes: Vec::new(),
            pen_redo_nodes: Vec::new(),
            pen_sharp_mode: false,
            pen_closing_drag: false,
            node_edit_layer_id: None,
            node_edit_nodes: Vec::new(),
            node_edit_closed: true,
            node_edit_selected: Vec::new(),
            export_settings: rona_forma::FormaExportSettings::default(),
            script_docs_open: false,
        }
    }
}

#[derive(Default)]
pub struct FormaActions {
    pub go_home: bool,
    pub undo: bool,
    pub redo: bool,
    pub export_png: bool,
    pub run_export: bool,
    pub save_rona: bool,
    pub save_rona_as: bool,
    pub save_rona_universal: bool,
    pub open_rona: bool,
    pub open_rona_path: Option<std::path::PathBuf>,
    pub rename_project: Option<String>,
    pub refresh_projects: bool,
    pub new_project: bool,
    pub import_media: bool,
    pub paste_media: bool,
    pub pick_input_image: Option<String>,
    pub paste_input_image: Option<String>,
    pub import_vector_file: bool,
    pub paste_vector_clipboard: bool,
    pub apply_template: Option<String>,
    pub apply_palette: Option<&'static str>,
    pub add_rect: Option<(String, f32, f32, &'static str, f32)>,
    pub add_circle: Option<(String, f32, &'static str)>,
    pub add_polygon: Option<(String, u32, f32, &'static str)>,
    /// `(name, svg_d, cx, cy, width, height, fill_hex_opt, stroke_hex, stroke_width)`
    pub add_path: Option<(String, String, f32, f32, f32, f32, Option<String>, String, f32)>,
    pub add_text: Option<(String, String, f32, &'static str, u16)>,
    pub add_image: Option<Uuid>,
    pub add_element: Option<Uuid>,
    pub select_layer: Option<Uuid>,
    pub deselect_layer: bool,
    pub move_layer_pos: Option<(Uuid, f32, f32)>,
    pub resize_layer: Option<(Uuid, f32, f32)>,
    pub duplicate_layer: Option<Uuid>,
    pub ungroup_layer: Option<Uuid>,
    pub delete_layer: Option<Uuid>,
    pub reorder_layer: Option<(Uuid, isize)>,
    pub toggle_layer_visible: Option<Uuid>,
    /// `(layer_id, fill_hex, opacity, rot_deg, corner_radius, stroke_opt)`
    pub update_layer_style: Option<(
        Uuid,
        Option<String>,
        Option<f32>,
        Option<f32>,
        Option<f32>,
        Option<Option<(String, f32)>>,
    )>,
    /// `(layer_id, text, font_family, font_size, font_weight, italic, align)`
    pub update_text_layer: Option<(Uuid, String, String, f32, u16, bool, rona_core::TextAlign)>,
    /// Memperbarui seluruh dokumen teks (tipografi, gradien, latar, garis tepi, wrap).
    pub update_text_doc: Option<(Uuid, rona_core::TextDoc)>,
    /// Memperbarui seluruh transformasi placement layer (posisi, skala, rotasi, skew, anchor, flip, align).
    pub set_layer_placement: Option<(Uuid, rona_core::RonaPlacement)>,
    /// `(layer_id, fill_paint, opacity, blend_mode, corner_radius, crop)`
    pub set_layer_appearance: Option<(
        Uuid,
        Option<rona_core::Paint>,
        f32,
        rona_core::BlendMode,
        [f32; 4],
        Option<rona_core::CropRect>,
    )>,
    /// `(layer_id, drop_shadow, inner_shadow, stroke)`
    pub set_layer_shadows_stroke: Option<(
        Uuid,
        Option<rona_core::DropShadow>,
        Option<rona_core::InnerShadow>,
        Option<rona_core::StrokeSpec>,
    )>,
    /// `(layer_id, clip_content, masks)`
    pub set_layer_masks: Option<(Uuid, bool, Vec<rona_core::MaskSpec>)>,
    /// Toggle Clipping Mask 1-klik dengan layer tepat di bawahnya.
    pub toggle_clipping_mask: Option<Uuid>,
    /// `(layer_id, width_opt, height_opt)` — mengubah dimensi geometri nyata layer.
    pub set_layer_geometry_size: Option<(Uuid, Option<f32>, Option<f32>)>,
    /// `(layer_id, svg_d, cx, cy, w, h)` — memperbarui path hasil edit titik/kurva (atau konversi shape -> path).
    pub update_path_layer: Option<(Uuid, String, f32, f32, f32, f32)>,
    /// `(layer_id, blur_radius)`
    pub set_layer_blur: Option<(Uuid, f32)>,
    /// `(layer_id, color_adjust)`
    pub set_layer_color_adjust: Option<(Uuid, rona_core::ColorAdjust)>,
    /// `(layer_id, name, visible, locked)`
    pub set_layer_meta: Option<(Uuid, String, bool, bool)>,
    pub set_page_name: Option<String>,
    pub set_page_spec: Option<(u32, u32, String)>,
    pub select_page: Option<usize>,
    pub add_page: bool,
    pub duplicate_page: bool,
    pub delete_page: Option<usize>,
    pub set_forma_input: Option<(String, serde_json::Value)>,
    pub toggle_snap: bool,
    pub set_project_script: Option<Option<String>>,
}
