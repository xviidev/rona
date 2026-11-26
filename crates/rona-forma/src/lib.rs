use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FormaWorkspace {
    pub pages: Vec<BannerPage>,
    pub active_page_index: usize,
}

impl Default for FormaWorkspace {
    fn default() -> Self {
        Self {
            pages: vec![BannerPage::default()],
            active_page_index: 0,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BannerPage {
    pub id: Uuid,
    pub name: String,
    pub width: u32,
    pub height: u32,
    pub background_color: String,
    pub layers: Vec<BannerLayer>,
}

impl Default for BannerPage {
    fn default() -> Self {
        Self {
            id: Uuid::new_v4(),
            name: "Halaman #1".to_string(),
            width: 1080,
            height: 1080, // 1:1 default banner
            background_color: "#18181c".to_string(),
            layers: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum BannerLayer {
    Text {
        id: Uuid,
        x: f32,
        y: f32,
        content: String,
        font_size: f32,
        color: String,
    },
    Image {
        id: Uuid,
        x: f32,
        y: f32,
        width: f32,
        height: f32,
        asset_id: Uuid, // Merujuk ke SharedAsset di rona-core
    },
}

pub struct FormaEngine;

impl FormaEngine {
    pub fn create_page(width: u32, height: u32) -> BannerPage {
        BannerPage {
            id: Uuid::new_v4(),
            name: "Halaman Baru".to_string(),
            width,
            height,
            background_color: "#ffffff".to_string(),
            layers: Vec::new(),
        }
    }
}
