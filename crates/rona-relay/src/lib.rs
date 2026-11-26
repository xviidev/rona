use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RelayWorkspace {
    pub snippets: Vec<TextSnippet>,
    pub paired_devices: Vec<PairedDevice>,
}

impl Default for RelayWorkspace {
    fn default() -> Self {
        Self {
            snippets: Vec::new(),
            paired_devices: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TextSnippet {
    pub id: Uuid,
    pub title: String,
    pub content: String,
    pub created_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PairedDevice {
    pub id: String,
    pub name: String,
    pub last_seen: i64,
}

pub struct RelayEngine;

impl RelayEngine {
    pub fn new_snippet(title: &str, content: &str) -> TextSnippet {
        TextSnippet {
            id: Uuid::new_v4(),
            title: title.to_string(),
            content: content.to_string(),
            created_at: chrono::Utc::now().timestamp(),
        }
    }
}
