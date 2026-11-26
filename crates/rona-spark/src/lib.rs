use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SparkWorkspace {
    pub storyboards: Vec<StoryboardItem>,
    pub product_attributes: Vec<ProductAttribute>,
    pub generated_prompts: Vec<GeneratedPrompt>,
}

impl Default for SparkWorkspace {
    fn default() -> Self {
        Self {
            storyboards: Vec::new(),
            product_attributes: Vec::new(),
            generated_prompts: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StoryboardItem {
    pub id: Uuid,
    pub frame_index: u32,
    pub visual_prompt: String,
    pub camera_motion: String,
    pub asset_id: Option<Uuid>, // Hasil generate atau referensi di rona-core
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProductAttribute {
    pub key: String,
    pub value: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GeneratedPrompt {
    pub id: Uuid,
    pub workflow: String, // "mix_match", "clean_photo", "storyboard"
    pub prompt_text: String,
    pub negative_prompt: Option<String>,
}

pub struct SparkEngine;

impl SparkEngine {
    pub fn compose_prompt(subject: &str, style: &str, lighting: &str) -> String {
        format!("{}, {}, {}", subject, style, lighting)
    }
}
