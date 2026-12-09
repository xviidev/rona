use rona_ai::{
    AiRegistry, AssemblyAiProvider, OpenAiCompatLlmClient, OpenAiImageProvider,
    OpenAiWhisperProvider,
};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::Arc;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct StorageSettings {
    pub projects_dir: String,
    pub exports_dir: String,
    pub cache_dir: String,
    pub packages_dir: String,
    pub ffmpeg_path: String,
    /// Utamakan backend media native OS (Media Foundation di Windows / symphonia pure-Rust untuk audio)
    /// sehingga aplikasi dapat berjalan minim/tanpa FFmpeg.
    pub prefer_native_media_backend: bool,
}

impl Default for StorageSettings {
    fn default() -> Self {
        let base = default_data_root();
        Self {
            projects_dir: rona_core::default_rona_dir().to_string_lossy().to_string(),
            exports_dir: base.join("Exports").to_string_lossy().to_string(),
            cache_dir: base.join("Cache").to_string_lossy().to_string(),
            packages_dir: base.join("Packages").to_string_lossy().to_string(),
            ffmpeg_path: String::new(),
            prefer_native_media_backend: true,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct LlmSettings {
    pub preset: String,
    pub base_url: String,
    pub api_key: String,
    pub model: String,
    pub temperature: f32,
    pub max_steps: usize,
    pub system_prompt_extra: String,
}

impl Default for LlmSettings {
    fn default() -> Self {
        Self {
            preset: "OpenAI".to_string(),
            base_url: "https://api.openai.com/v1".to_string(),
            api_key: String::new(),
            model: "gpt-4o-mini".to_string(),
            temperature: 0.25,
            max_steps: 10,
            system_prompt_extra: String::new(),
        }
    }
}

impl LlmSettings {
    pub fn apply_preset(&mut self, preset: &str) {
        self.preset = preset.to_string();
        match preset {
            "OpenAI" => {
                self.base_url = "https://api.openai.com/v1".to_string();
                self.model = "gpt-4o-mini".to_string();
            }
            "OpenRouter" => {
                self.base_url = "https://openrouter.ai/api/v1".to_string();
                self.model = "openai/gpt-4o-mini".to_string();
            }
            "Groq" => {
                self.base_url = "https://api.groq.com/openai/v1".to_string();
                self.model = "llama-3.3-70b-versatile".to_string();
            }
            "DeepSeek" => {
                self.base_url = "https://api.deepseek.com/v1".to_string();
                self.model = "deepseek-chat".to_string();
            }
            "Ollama Lokal" => {
                self.base_url = "http://127.0.0.1:11434/v1".to_string();
                self.model = "qwen2.5:14b".to_string();
            }
            "LM Studio" => {
                self.base_url = "http://127.0.0.1:1234/v1".to_string();
                self.model = "local-model".to_string();
            }
            _ => {}
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SttProviderKind {
    AssemblyAi,
    OpenAiWhisper,
    LocalWhisper,
}

impl Default for SttProviderKind {
    fn default() -> Self {
        Self::AssemblyAi
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct SttSettings {
    pub provider: SttProviderKind,
    pub assemblyai_api_key: String,
    pub whisper_base_url: String,
    pub whisper_api_key: String,
    pub whisper_model: String,
    pub language: String,
}

impl Default for SttSettings {
    fn default() -> Self {
        Self {
            provider: SttProviderKind::AssemblyAi,
            assemblyai_api_key: String::new(),
            whisper_base_url: "https://api.openai.com/v1".to_string(),
            whisper_api_key: String::new(),
            whisper_model: "whisper-1".to_string(),
            language: "id".to_string(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct ImageGenSettings {
    pub base_url: String,
    pub api_key: String,
    pub model: String,
    pub default_size: String,
}

impl Default for ImageGenSettings {
    fn default() -> Self {
        Self {
            base_url: "https://api.openai.com/v1".to_string(),
            api_key: String::new(),
            model: "gpt-image-1".to_string(),
            default_size: "1024x1024".to_string(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct McpSettings {
    pub allow_destructive_tools: bool,
    pub auto_attach_generated_assets: bool,
    pub log_tool_calls: bool,
}

impl Default for McpSettings {
    fn default() -> Self {
        Self {
            allow_destructive_tools: true,
            auto_attach_generated_assets: true,
            log_tool_calls: true,
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct AppSettings {
    pub storage: StorageSettings,
    pub llm: LlmSettings,
    pub stt: SttSettings,
    pub image_gen: ImageGenSettings,
    pub mcp: McpSettings,
}

impl AppSettings {
    pub fn config_path() -> PathBuf {
        #[cfg(windows)]
        {
            if let Ok(appdata) = std::env::var("APPDATA") {
                return PathBuf::from(appdata)
                    .join("Evetry")
                    .join("Rona")
                    .join("settings.json");
            }
        }
        if let Ok(xdg) = std::env::var("XDG_CONFIG_HOME") {
            return PathBuf::from(xdg).join("rona").join("settings.json");
        }
        if let Ok(home) = std::env::var("HOME") {
            return PathBuf::from(home)
                .join(".config")
                .join("rona")
                .join("settings.json");
        }
        PathBuf::from("rona_settings.json")
    }

    pub fn load() -> Self {
        let path = Self::config_path();
        if let Ok(raw) = std::fs::read_to_string(&path) {
            if let Ok(parsed) = serde_json::from_str::<Self>(&raw) {
                return parsed;
            }
        }
        Self::default()
    }

    pub fn save(&self) -> Result<PathBuf, String> {
        let path = Self::config_path();
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|e| format!("Gagal membuat folder konfigurasi: {e}"))?;
        }
        let body = serde_json::to_string_pretty(self)
            .map_err(|e| format!("Gagal serialisasi pengaturan: {e}"))?;
        std::fs::write(&path, body)
            .map_err(|e| format!("Gagal menyimpan pengaturan: {e}"))?;
        Ok(path)
    }

    /// Menerapkan override environment opsional (seperti `RONA_FFMPEG_PATH` / backend native).
    pub fn apply_runtime_preferences(&self) {
        if !self.storage.ffmpeg_path.trim().is_empty() {
            unsafe {
                std::env::set_var("RONA_FFMPEG_PATH", self.storage.ffmpeg_path.trim());
            }
        }
        unsafe {
            std::env::set_var(
                "RONA_PREFER_NATIVE_MEDIA",
                if self.storage.prefer_native_media_backend {
                    "1"
                } else {
                    "0"
                },
            );
        }
    }

    pub fn cache_dir_path(&self) -> PathBuf {
        if self.storage.cache_dir.trim().is_empty() {
            default_data_root().join("Cache")
        } else {
            PathBuf::from(self.storage.cache_dir.trim())
        }
    }

    pub fn generated_assets_dir(&self) -> PathBuf {
        self.cache_dir_path().join("ai_assets")
    }

    pub fn preferred_stt_provider_id(&self) -> &'static str {
        match self.stt.provider {
            SttProviderKind::AssemblyAi => "assemblyai",
            SttProviderKind::OpenAiWhisper => "openai_whisper",
            SttProviderKind::LocalWhisper => "whisper_local",
        }
    }

    pub fn build_ai_registry(&self) -> AiRegistry {
        let mut reg = AiRegistry::with_defaults();

        let lang_opt = {
            let l = self.stt.language.trim();
            if l.is_empty() { None } else { Some(l.to_string()) }
        };

        if !self.stt.assemblyai_api_key.trim().is_empty() {
            reg.register(Arc::new(AssemblyAiProvider::new(
                self.stt.assemblyai_api_key.trim().to_string(),
                lang_opt.clone(),
            )));
        }

        if !self.stt.whisper_api_key.trim().is_empty() {
            let base = if self.stt.whisper_base_url.trim().is_empty() {
                "https://api.openai.com/v1"
            } else {
                self.stt.whisper_base_url.trim()
            };
            let model = if self.stt.whisper_model.trim().is_empty() {
                "whisper-1"
            } else {
                self.stt.whisper_model.trim()
            };
            reg.register(Arc::new(OpenAiWhisperProvider::new(
                base.to_string(),
                self.stt.whisper_api_key.trim().to_string(),
                model.to_string(),
                lang_opt,
            )));
        }

        let img_key = if !self.image_gen.api_key.trim().is_empty() {
            self.image_gen.api_key.trim()
        } else {
            self.llm.api_key.trim()
        };
        if !img_key.is_empty() {
            let base = if self.image_gen.base_url.trim().is_empty() {
                "https://api.openai.com/v1"
            } else {
                self.image_gen.base_url.trim()
            };
            let model = if self.image_gen.model.trim().is_empty() {
                "gpt-image-1"
            } else {
                self.image_gen.model.trim()
            };
            let size = if self.image_gen.default_size.trim().is_empty() {
                "1024x1024"
            } else {
                self.image_gen.default_size.trim()
            };
            reg.register(Arc::new(OpenAiImageProvider::new(
                base.to_string(),
                img_key.to_string(),
                model.to_string(),
                size.to_string(),
            )));
        }

        reg
    }

    pub fn build_llm_client(&self) -> Result<OpenAiCompatLlmClient, String> {
        let base = self.llm.base_url.trim();
        let model = self.llm.model.trim();
        if base.is_empty() {
            return Err("Base URL LLM belum diisi di Pengaturan.".to_string());
        }
        if model.is_empty() {
            return Err("Nama model LLM belum diisi di Pengaturan.".to_string());
        }
        let is_local = base.contains("127.0.0.1") || base.contains("localhost");
        if self.llm.api_key.trim().is_empty() && !is_local {
            return Err(
                "API Key LLM belum diisi di Pengaturan (tab LLM Rona Make).".to_string(),
            );
        }
        Ok(OpenAiCompatLlmClient::new(
            base.to_string(),
            self.llm.api_key.trim().to_string(),
            model.to_string(),
            self.llm.temperature,
        ))
    }
}

pub fn default_data_root() -> PathBuf {
    #[cfg(windows)]
    {
        if let Ok(profile) = std::env::var("USERPROFILE") {
            return PathBuf::from(profile).join("Documents").join("Rona");
        }
    }
    if let Ok(home) = std::env::var("HOME") {
        return PathBuf::from(home).join("Rona");
    }
    PathBuf::from("Rona")
}

/// Menghitung total ukuran (byte) & jumlah file di dalam folder cache.
pub fn dir_size_stats(dir: &Path) -> (u64, usize) {
    if !dir.exists() {
        return (0, 0);
    }
    let mut bytes = 0u64;
    let mut files = 0usize;
    let mut stack = vec![dir.to_path_buf()];
    while let Some(cur) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(cur) else {
            continue;
        };
        for entry in entries.flatten() {
            let p = entry.path();
            if p.is_dir() {
                stack.push(p);
            } else if let Ok(meta) = entry.metadata() {
                bytes = bytes.saturating_add(meta.len());
                files += 1;
            }
        }
    }
    (bytes, files)
}

/// Menghapus seluruh isi folder cache tanpa menghapus direktori induknya.
pub fn clear_cache_dir(dir: &Path) -> Result<usize, String> {
    if !dir.exists() {
        return Ok(0);
    }
    let mut removed = 0usize;
    let entries = std::fs::read_dir(dir).map_err(|e| format!("Gagal membaca cache: {e}"))?;
    for entry in entries.flatten() {
        let p = entry.path();
        if p.is_dir() {
            std::fs::remove_dir_all(&p).map_err(|e| format!("Gagal hapus folder cache: {e}"))?;
            removed += 1;
        } else {
            std::fs::remove_file(&p).map_err(|e| format!("Gagal hapus file cache: {e}"))?;
            removed += 1;
        }
    }
    Ok(removed)
}

pub fn format_bytes(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = KB * 1024.0;
    const GB: f64 = MB * 1024.0;
    let b = bytes as f64;
    if b >= GB {
        format!("{:.2} GB", b / GB)
    } else if b >= MB {
        format!("{:.1} MB", b / MB)
    } else if b >= KB {
        format!("{:.1} KB", b / KB)
    } else {
        format!("{bytes} B")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_json_roundtrip_and_presets() {
        let mut s = AppSettings::default();
        s.llm.apply_preset("OpenRouter");
        assert_eq!(s.llm.base_url, "https://openrouter.ai/api/v1");
        s.stt.provider = SttProviderKind::OpenAiWhisper;
        s.stt.assemblyai_api_key = "aai-test".into();
        s.stt.whisper_api_key = "sk-test".into();
        s.image_gen.api_key = "img-test".into();

        let json = serde_json::to_string(&s).expect("serialize");
        let back: AppSettings = serde_json::from_str(&json).expect("deserialize");
        assert_eq!(back.llm.preset, "OpenRouter");
        assert_eq!(back.stt.provider, SttProviderKind::OpenAiWhisper);
        assert_eq!(back.preferred_stt_provider_id(), "openai_whisper");

        let reg = back.build_ai_registry();
        let ids: Vec<String> = reg.list_providers().into_iter().map(|p| p.id).collect();
        assert!(ids.iter().any(|s| s == "assemblyai"));
        assert!(ids.iter().any(|s| s == "openai_whisper"));
        assert!(ids.iter().any(|s| s == "openai_image"));
    }
}
