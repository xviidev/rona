use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StillWorkspace {
    pub selected_video_asset: Option<Uuid>,
    pub current_timestamp: f64,
    pub bookmarks: Vec<FrameBookmark>,
}

impl Default for StillWorkspace {
    fn default() -> Self {
        Self {
            selected_video_asset: None,
            current_timestamp: 0.0,
            bookmarks: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FrameBookmark {
    pub id: Uuid,
    pub timestamp: f64,
    pub label: String,
    pub extracted_asset_id: Option<Uuid>, // Hasil frame yang didaftarkan ke SharedAsset
}

pub struct StillEngine;

impl StillEngine {
    pub fn create_bookmark(timestamp: f64, label: &str) -> FrameBookmark {
        FrameBookmark {
            id: Uuid::new_v4(),
            timestamp,
            label: label.to_string(),
            extracted_asset_id: None,
        }
    }
}
