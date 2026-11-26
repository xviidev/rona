use uuid::Uuid;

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
    Media,
    Clip,
    Transition,
    Elements,
    Text,
    Audio,
    Document,
    Projects,
}

impl DockSection {
    pub fn label(self) -> &'static str {
        match self {
            Self::Media => "Media",
            Self::Clip => "Klip",
            Self::Transition => "Transisi",
            Self::Elements => "Elemen",
            Self::Text => "Teks",
            Self::Audio => "Audio",
            Self::Document => "Dokumen",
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
}

pub struct ReelUiState {
    pub active_section: DockSection,
    pub tool_panel_open: bool,
    pub media_items: Vec<MediaItemUi>,
    pub selected_media_id: Option<Uuid>,
    pub media_search: String,
    pub media_filter: MediaFilter,
    pub elements: Vec<rona_core::element::LoadedElement>,
    pub timeline_px_per_sec: f32,
    pub preview_zoom: f32,
    pub preview_fullscreen: bool,
}

impl Default for ReelUiState {
    fn default() -> Self {
        Self {
            active_section: DockSection::Media,
            tool_panel_open: true,
            media_items: Vec::new(),
            selected_media_id: None,
            media_search: String::new(),
            media_filter: MediaFilter::All,
            elements: Vec::new(),
            timeline_px_per_sec: 56.0,
            preview_zoom: 1.0,
            preview_fullscreen: false,
        }
    }
}

#[derive(Default)]
pub struct ReelActions {
    pub go_home: bool,
    pub export_video: bool,
    pub import_media: bool,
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
    pub trim_clip: Option<(usize, Uuid, f64, f64, f64)>,
    /// `(track_idx, clip_id, scale, position_x, position_y)`
    pub transform_clip: Option<(usize, Uuid, f32, f32, f32)>,
    /// `(track_idx, clip_id, scale, pos_x, pos_y, opacity, volume, speed)`
    pub update_clip_props: Option<(usize, Uuid, f32, f32, f32, f32, f32, f64)>,
    pub set_clip_param: Option<(usize, Uuid, String, serde_json::Value)>,
    pub toggle_keyframe: bool,
    /// `(track_idx, clip_id, kf_idx, new_local_time)`
    pub move_keyframe: Option<(usize, Uuid, usize, f64)>,
    /// `(track_idx, clip_id, muted, reversed)`
    pub toggle_clip_flags: Option<(usize, Uuid, bool, bool)>,
}
