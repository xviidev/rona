use rona_ai::{
    AiRegistry, AssemblyAiProvider, OnnxExecutionProvider, OnnxSpeechProvider,
    OnnxTranscriberProvider, OpenAiCompatLlmClient, OpenAiImageProvider, OpenAiSpeechProvider,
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
    pub prefer_native_media_backend: bool,
    pub ffmpeg_path: String,
}

impl Default for StorageSettings {
    fn default() -> Self {
        let root = default_data_root();
        Self {
            projects_dir: root.join("Projects").to_string_lossy().to_string(),
            exports_dir: root.join("Exports").to_string_lossy().to_string(),
            cache_dir: root.join("Cache").to_string_lossy().to_string(),
            packages_dir: root.join("Packages").to_string_lossy().to_string(),
            prefer_native_media_backend: true,
            ffmpeg_path: String::new(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ProviderKind {
    Cloud,
    #[serde(alias = "onnx")]
    Local,
}

impl Default for ProviderKind {
    fn default() -> Self {
        Self::Cloud
    }
}

impl ProviderKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::Cloud => "Cloud",
            Self::Local => "Lokal (ONNX)",
        }
    }
}

/// Satu entri provider AI di Daftar Provider (disimpan sekali, dipakai bersama oleh semua fitur).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct ProviderEntry {
    pub id: String,
    pub name: String,
    pub kind: ProviderKind,
    #[serde(rename = "baseUrl", alias = "base_url")]
    pub base_url: String,
    #[serde(rename = "modelsUrl", alias = "models_url")]
    pub models_url: String,
    #[serde(rename = "apiKey", alias = "api_key")]
    pub api_key: String,
    #[serde(rename = "customHeaders", alias = "custom_headers")]
    pub custom_headers: String,
    #[serde(rename = "modelPath", alias = "model_path")]
    pub model_path: String,
    #[serde(rename = "onnxEp", alias = "onnx_ep")]
    pub onnx_ep: OnnxExecutionProvider,
    #[serde(rename = "runnerPath", alias = "runner_path")]
    pub runner_path: String,
    pub models: Vec<String>,
}

impl Default for ProviderEntry {
    fn default() -> Self {
        Self {
            id: String::new(),
            name: String::new(),
            kind: ProviderKind::Cloud,
            base_url: String::new(),
            models_url: String::new(),
            api_key: String::new(),
            custom_headers: String::new(),
            model_path: String::new(),
            onnx_ep: OnnxExecutionProvider::Auto,
            runner_path: String::new(),
            models: Vec::new(),
        }
    }
}

impl ProviderEntry {
    pub fn effective_base_url(&self) -> String {
        let b = self.base_url.trim();
        if !b.is_empty() {
            return b.to_string();
        }
        default_base_url_for_provider(&self.name).to_string()
    }

    pub fn is_assembly_ai(&self) -> bool {
        self.name.trim().to_ascii_lowercase().contains("assembly")
    }

    /// Provider aktif bila:
    /// - Lokal (ONNX): path folder/file model `.onnx` terisi dan ada di disk
    /// - Cloud: API Key wajib terisi (atau endpoint lokal) dan Base URL tersedia
    pub fn is_active(&self) -> bool {
        if self.name.trim().is_empty() {
            return false;
        }
        if self.kind == ProviderKind::Local {
            let mp = self.model_path.trim();
            return !mp.is_empty() && Path::new(mp).exists();
        }
        let key_ok = !self.api_key.trim().is_empty();
        if self.is_assembly_ai() {
            return key_ok;
        }
        let base = self.effective_base_url();
        !base.is_empty() && (key_ok || is_local_url(&base))
    }
}

pub fn default_base_url_for_provider(provider: &str) -> &'static str {
    match provider.trim().to_ascii_lowercase().as_str() {
        "openai" => "https://api.openai.com/v1",
        "gemini" | "google" | "google ai studio" => {
            "https://generativelanguage.googleapis.com/v1beta/openai"
        }
        "groq" => "https://api.groq.com/openai/v1",
        "openrouter" => "https://openrouter.ai/api/v1",
        "deepseek" => "https://api.deepseek.com/v1",
        "ollama" | "ollama lokal" => "http://127.0.0.1:11434/v1",
        "lm studio" | "lmstudio" => "http://127.0.0.1:1234/v1",
        _ => "",
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct LlmSettings {
    #[serde(rename = "providerId", alias = "provider_id")]
    pub provider_id: String,
    pub model: String,
    pub temperature: f32,
    pub max_steps: usize,
    pub system_prompt_extra: String,
    // Legacy fields untuk migrasi otomatis
    #[serde(default, skip_serializing)]
    pub preset: String,
    #[serde(default, skip_serializing)]
    pub base_url: String,
    #[serde(default, skip_serializing)]
    pub api_key: String,
    #[serde(default, skip_serializing)]
    pub custom_headers: String,
}

impl Default for LlmSettings {
    fn default() -> Self {
        Self {
            provider_id: String::new(),
            model: String::new(),
            temperature: 0.25,
            max_steps: 10,
            system_prompt_extra: String::new(),
            preset: String::new(),
            base_url: String::new(),
            api_key: String::new(),
            custom_headers: String::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct SttSettings {
    #[serde(rename = "providerId", alias = "provider_id")]
    pub provider_id: String,
    pub model: String,
    pub language: String,
    // Legacy fields untuk migrasi otomatis
    #[serde(default, skip_serializing)]
    pub assemblyai_api_key: String,
    #[serde(default, skip_serializing)]
    pub whisper_base_url: String,
    #[serde(default, skip_serializing)]
    pub whisper_api_key: String,
    #[serde(default, skip_serializing)]
    pub whisper_model: String,
    #[serde(default, skip_serializing)]
    pub custom_headers: String,
}

impl Default for SttSettings {
    fn default() -> Self {
        Self {
            provider_id: String::new(),
            model: String::new(),
            language: "id".to_string(),
            assemblyai_api_key: String::new(),
            whisper_base_url: String::new(),
            whisper_api_key: String::new(),
            whisper_model: String::new(),
            custom_headers: String::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct SpeechSettings {
    #[serde(rename = "providerId", alias = "provider_id")]
    pub provider_id: String,
    pub model: String,
    pub voice: String,
    pub speed: f32,
    // Legacy fields untuk migrasi otomatis
    #[serde(default, skip_serializing)]
    pub base_url: String,
    #[serde(default, skip_serializing)]
    pub api_key: String,
    #[serde(default, skip_serializing)]
    pub custom_headers: String,
}

impl Default for SpeechSettings {
    fn default() -> Self {
        Self {
            provider_id: String::new(),
            model: String::new(),
            voice: String::new(),
            speed: 1.0,
            base_url: String::new(),
            api_key: String::new(),
            custom_headers: String::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct ImageGenSettings {
    #[serde(rename = "providerId", alias = "provider_id")]
    pub provider_id: String,
    pub model: String,
    // Legacy fields untuk migrasi otomatis
    #[serde(default, skip_serializing)]
    pub base_url: String,
    #[serde(default, skip_serializing)]
    pub api_key: String,
    #[serde(default, skip_serializing)]
    pub custom_headers: String,
}

impl Default for ImageGenSettings {
    fn default() -> Self {
        Self {
            provider_id: String::new(),
            model: String::new(),
            base_url: String::new(),
            api_key: String::new(),
            custom_headers: String::new(),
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
            log_tool_calls: false,
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct AppSettings {
    pub storage: StorageSettings,
    /// Daftar Provider AI terpusat (Cloud maupun Lokal).
    pub providers: Vec<ProviderEntry>,
    /// Pengaturan per fitur (hanya menyimpan `providerId` + `model` + preferensi fitur).
    pub llm: LlmSettings,
    pub stt: SttSettings,
    pub speech: SpeechSettings,
    pub image_gen: ImageGenSettings,
    pub mcp: McpSettings,
}

impl AppSettings {
    pub fn config_path() -> PathBuf {
        #[cfg(windows)]
        {
            if let Ok(appdata) = std::env::var("APPDATA") {
                return PathBuf::from(appdata).join("Rona").join("settings.json");
            }
        }
        #[cfg(target_os = "macos")]
        {
            if let Ok(home) = std::env::var("HOME") {
                return PathBuf::from(home)
                    .join("Library")
                    .join("Application Support")
                    .join("Rona")
                    .join("settings.json");
            }
        }
        if let Ok(xdg) = std::env::var("XDG_CONFIG_HOME") {
            return PathBuf::from(xdg).join("rona").join("settings.json");
        }
        if let Ok(home) = std::env::var("HOME") {
            return PathBuf::from(home).join(".config").join("rona").join("settings.json");
        }
        PathBuf::from("rona_settings.json")
    }

    pub fn load() -> Self {
        let path = Self::config_path();
        if let Ok(raw) = std::fs::read_to_string(&path) {
            if let Ok(mut parsed) = serde_json::from_str::<Self>(&raw) {
                parsed.migrate_legacy_if_needed();
                return parsed;
            }
        }
        Self::default()
    }

    /// Migrasi otomatis konfigurasi lama ke `providers` bila daftar provider masih kosong.
    fn migrate_legacy_if_needed(&mut self) {
        if !self.providers.is_empty() {
            return;
        }
        if !self.llm.api_key.trim().is_empty() || is_local_url(&self.llm.base_url) {
            let id = "provider-llm".to_string();
            let is_loc = is_local_url(&self.llm.base_url);
            let name = if self.llm.preset.trim().is_empty() {
                if is_loc { "Lokal".to_string() } else { "OpenAI".to_string() }
            } else {
                self.llm.preset.clone()
            };
            let models = if self.llm.model.trim().is_empty() {
                Vec::new()
            } else {
                vec![self.llm.model.trim().to_string()]
            };
            self.providers.push(ProviderEntry {
                id: id.clone(),
                name,
                kind: ProviderKind::Cloud,
                base_url: self.llm.base_url.clone(),
                models_url: String::new(),
                api_key: self.llm.api_key.clone(),
                custom_headers: self.llm.custom_headers.clone(),
                models,
                ..Default::default()
            });
            if self.llm.provider_id.trim().is_empty() {
                self.llm.provider_id = id;
            }
        }
        if !self.stt.whisper_api_key.trim().is_empty() || is_local_url(&self.stt.whisper_base_url) {
            let id = "provider-stt".to_string();
            let is_loc = is_local_url(&self.stt.whisper_base_url);
            let model = self.stt.whisper_model.trim().to_string();
            self.providers.push(ProviderEntry {
                id: id.clone(),
                name: if is_loc { "Lokal".to_string() } else { "Transcriber".to_string() },
                kind: ProviderKind::Cloud,
                base_url: self.stt.whisper_base_url.clone(),
                models_url: String::new(),
                api_key: self.stt.whisper_api_key.clone(),
                custom_headers: self.stt.custom_headers.clone(),
                models: if model.is_empty() { Vec::new() } else { vec![model.clone()] },
                ..Default::default()
            });
            if self.stt.provider_id.trim().is_empty() {
                self.stt.provider_id = id;
                if self.stt.model.trim().is_empty() {
                    self.stt.model = model;
                }
            }
        } else if !self.stt.assemblyai_api_key.trim().is_empty() {
            let id = "provider-assemblyai".to_string();
            self.providers.push(ProviderEntry {
                id: id.clone(),
                name: "AssemblyAI".to_string(),
                kind: ProviderKind::Cloud,
                base_url: String::new(),
                models_url: String::new(),
                api_key: self.stt.assemblyai_api_key.clone(),
                custom_headers: String::new(),
                models: vec!["universal".to_string()],
                ..Default::default()
            });
            if self.stt.provider_id.trim().is_empty() {
                self.stt.provider_id = id;
                self.stt.model = "universal".to_string();
            }
        }
    }

    pub fn save(&self) -> Result<PathBuf, String> {
        let path = Self::config_path();
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|e| format!("Gagal membuat folder pengaturan: {e}"))?;
        }
        let json = serde_json::to_string_pretty(self)
            .map_err(|e| format!("Gagal serialisasi pengaturan: {e}"))?;
        std::fs::write(&path, json).map_err(|e| format!("Gagal menyimpan pengaturan: {e}"))?;
        Ok(path)
    }

    pub fn apply_runtime_preferences(&self) {
        let cache = self.cache_dir_path();
        let _ = std::fs::create_dir_all(&cache);
        let assets = self.generated_assets_dir();
        let _ = std::fs::create_dir_all(&assets);
        std::env::set_var("RONA_CACHE_DIR", &cache);
        std::env::set_var(
            "RONA_MEDIA_NATIVE",
            if self.storage.prefer_native_media_backend { "1" } else { "0" },
        );
        if !self.storage.ffmpeg_path.trim().is_empty() {
            std::env::set_var("RONA_FFMPEG_PATH", self.storage.ffmpeg_path.trim());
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

    pub fn find_provider(&self, id: &str) -> Option<&ProviderEntry> {
        let target = id.trim();
        if target.is_empty() {
            return None;
        }
        self.providers.iter().find(|p| p.id.trim() == target)
    }

    pub fn active_providers(&self) -> Vec<&ProviderEntry> {
        self.providers.iter().filter(|p| p.is_active()).collect()
    }

    pub fn active_chat_model_label(&self) -> String {
        if !self.is_llm_active() {
            return "Nonaktif".to_string();
        }
        let m = self.llm.model.trim();
        if !m.is_empty() {
            m.to_string()
        } else {
            self.find_provider(&self.llm.provider_id)
                .map(|p| p.name.clone())
                .unwrap_or_else(|| "Nonaktif".to_string())
        }
    }

    pub fn is_llm_active(&self) -> bool {
        let Some(p) = self.find_provider(&self.llm.provider_id) else {
            return false;
        };
        p.is_active() && !p.effective_base_url().is_empty() && !self.llm.model.trim().is_empty()
    }

    pub fn is_stt_active(&self) -> bool {
        let Some(p) = self.find_provider(&self.stt.provider_id) else {
            return false;
        };
        if !p.is_active() {
            return false;
        }
        if p.kind == ProviderKind::Local {
            return !self.stt.model.trim().is_empty()
                || Path::new(p.model_path.trim()).is_file();
        }
        if p.is_assembly_ai() {
            return true;
        }
        !p.effective_base_url().is_empty() && !self.stt.model.trim().is_empty()
    }

    pub fn is_speech_active(&self) -> bool {
        let Some(p) = self.find_provider(&self.speech.provider_id) else {
            return false;
        };
        if !p.is_active() {
            return false;
        }
        if p.kind == ProviderKind::Local {
            return !self.speech.model.trim().is_empty()
                || Path::new(p.model_path.trim()).is_file();
        }
        !p.effective_base_url().is_empty() && !self.speech.model.trim().is_empty()
    }

    pub fn is_image_active(&self) -> bool {
        let Some(p) = self.find_provider(&self.image_gen.provider_id) else {
            return false;
        };
        p.is_active()
            && !p.effective_base_url().is_empty()
            && !self.image_gen.model.trim().is_empty()
    }

    pub fn preferred_stt_provider_id(&self) -> &'static str {
        if let Some(p) = self.find_provider(&self.stt.provider_id) {
            if p.kind == ProviderKind::Local {
                return "onnx_transcriber";
            }
            if p.is_assembly_ai() {
                return "assemblyai";
            }
        }
        "openai_whisper"
    }

    pub fn build_ai_registry(&self) -> AiRegistry {
        let mut reg = AiRegistry::with_defaults();

        let lang_opt = {
            let l = self.stt.language.trim();
            if l.is_empty() { None } else { Some(l.to_string()) }
        };

        if self.is_stt_active() {
            if let Some(p) = self.find_provider(&self.stt.provider_id) {
                if p.kind == ProviderKind::Local {
                    let runner = (!p.runner_path.trim().is_empty())
                        .then(|| PathBuf::from(p.runner_path.trim()));
                    reg.register(Arc::new(OnnxTranscriberProvider::new(
                        p.model_path.trim(),
                        self.stt.model.trim(),
                        lang_opt.clone(),
                        p.onnx_ep,
                        runner,
                    )));
                } else if p.is_assembly_ai() {
                    reg.register(Arc::new(AssemblyAiProvider::new(
                        p.api_key.trim().to_string(),
                        lang_opt.clone(),
                    )));
                } else {
                    reg.register(Arc::new(
                        OpenAiWhisperProvider::new(
                            p.effective_base_url(),
                            p.api_key.trim().to_string(),
                            self.stt.model.trim().to_string(),
                            lang_opt,
                        )
                        .with_headers(rona_ai::parse_custom_headers(&p.custom_headers)),
                    ));
                }
            }
        }

        if self.is_image_active() {
            if let Some(p) = self.find_provider(&self.image_gen.provider_id) {
                reg.register(Arc::new(
                    OpenAiImageProvider::new(
                        p.effective_base_url(),
                        p.api_key.trim().to_string(),
                        self.image_gen.model.trim().to_string(),
                        "1024x1024".to_string(),
                    )
                    .with_headers(rona_ai::parse_custom_headers(&p.custom_headers)),
                ));
            }
        }

        if self.is_speech_active() {
            if let Some(p) = self.find_provider(&self.speech.provider_id) {
                if p.kind == ProviderKind::Local {
                    let runner = (!p.runner_path.trim().is_empty())
                        .then(|| PathBuf::from(p.runner_path.trim()));
                    reg.register(Arc::new(OnnxSpeechProvider::new(
                        p.model_path.trim(),
                        self.speech.model.trim(),
                        self.speech.speed,
                        p.onnx_ep,
                        runner,
                    )));
                } else {
                    let voice = if self.speech.voice.trim().is_empty() {
                        "alloy"
                    } else {
                        self.speech.voice.trim()
                    };
                    reg.register(Arc::new(
                        OpenAiSpeechProvider::new(
                            p.effective_base_url(),
                            p.api_key.trim().to_string(),
                            self.speech.model.trim().to_string(),
                            voice.to_string(),
                            self.speech.speed,
                        )
                        .with_headers(rona_ai::parse_custom_headers(&p.custom_headers)),
                    ));
                }
            }
        }

        reg
    }

    pub fn build_llm_client(&self) -> Result<OpenAiCompatLlmClient, String> {
        let Some(p) = self.find_provider(&self.llm.provider_id) else {
            return Err("Provider Chat belum dipilih di Pengaturan > AI.".to_string());
        };
        if !p.is_active() {
            return Err(format!(
                "Provider \"{}\" belum aktif — isi API Key di Pengaturan > AI.",
                p.name
            ));
        }
        let base = p.effective_base_url();
        if base.is_empty() {
            return Err("Base URL provider Chat belum diisi.".to_string());
        }
        let model = self.llm.model.trim();
        if model.is_empty() {
            return Err("Model Chat belum dipilih di Pengaturan > AI.".to_string());
        }
        Ok(OpenAiCompatLlmClient::new(
            base,
            p.api_key.trim().to_string(),
            model.to_string(),
            self.llm.temperature,
        )
        .with_headers(rona_ai::parse_custom_headers(&p.custom_headers)))
    }
}

pub fn is_local_url(url: &str) -> bool {
    let u = url.trim().to_ascii_lowercase();
    u.contains("127.0.0.1")
        || u.contains("localhost")
        || u.contains("0.0.0.0")
        || u.contains("[::1]")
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
    PathBuf::from("rona_data")
}

pub fn dir_size_stats(dir: &Path) -> (u64, usize) {
    let mut total_bytes = 0u64;
    let mut total_files = 0usize;
    let Ok(entries) = std::fs::read_dir(dir) else {
        return (0, 0);
    };
    for entry in entries.flatten() {
        let p = entry.path();
        if p.is_dir() {
            let (b, c) = dir_size_stats(&p);
            total_bytes = total_bytes.saturating_add(b);
            total_files += c;
        } else if let Ok(meta) = entry.metadata() {
            total_bytes = total_bytes.saturating_add(meta.len());
            total_files += 1;
        }
    }
    (total_bytes, total_files)
}

pub fn clear_cache_dir(dir: &Path) -> Result<usize, String> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Ok(0);
    };
    let mut removed = 0usize;
    for entry in entries.flatten() {
        let p = entry.path();
        if p.is_dir() {
            removed += clear_cache_dir(&p)?;
            let _ = std::fs::remove_dir(&p);
        } else if std::fs::remove_file(&p).is_ok() {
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
        format!("{:.0} KB", b / KB)
    } else {
        format!("{bytes} B")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_provider_registry_and_feature_sections() {
        let mut s = AppSettings::default();
        s.providers.push(ProviderEntry {
            id: "openai".to_string(),
            name: "OpenAI".to_string(),
            kind: ProviderKind::Cloud,
            base_url: "https://api.openai.com/v1".to_string(),
            models_url: String::new(),
            api_key: "sk-test-123".to_string(),
            custom_headers: "X-Title: Rona".to_string(),
            models: vec!["gpt-4o".to_string(), "whisper-1".to_string()],
            ..Default::default()
        });
        s.providers.push(ProviderEntry {
            id: "ollama".to_string(),
            name: "Ollama Lokal".to_string(),
            kind: ProviderKind::Cloud,
            base_url: "http://127.0.0.1:11434/v1".to_string(),
            models_url: String::new(),
            api_key: String::new(),
            custom_headers: String::new(),
            models: vec!["qwen2.5:14b".to_string()],
            ..Default::default()
        });
        s.llm.provider_id = "openai".to_string();
        s.llm.model = "gpt-4o".to_string();
        s.stt.provider_id = "openai".to_string();
        s.stt.model = "whisper-1".to_string();

        let json = serde_json::to_string(&s).expect("serialize");
        let back: AppSettings = serde_json::from_str(&json).expect("deserialize");
        assert_eq!(back.providers.len(), 2);
        assert!(back.is_llm_active());
        assert!(back.is_stt_active());
        assert!(!back.is_speech_active());
        assert!(!back.is_image_active());
        assert!(back.build_llm_client().is_ok());
    }

    #[test]
    fn onnx_provider_activates_and_registers() {
        let dir = std::env::temp_dir().join(format!("rona_settings_onnx_{}", std::process::id()));
        let sub = dir.join("moonshine-tiny");
        std::fs::create_dir_all(&sub).expect("create onnx temp dir");
        std::fs::write(sub.join("encoder.onnx"), b"onnx").expect("write dummy onnx");

        let mut s = AppSettings::default();
        s.providers.push(ProviderEntry {
            id: "onnx-local".to_string(),
            name: "ONNX Lokal".to_string(),
            kind: ProviderKind::Local,
            model_path: dir.to_string_lossy().to_string(),
            onnx_ep: OnnxExecutionProvider::Auto,
            models: vec!["moonshine-tiny".to_string()],
            ..Default::default()
        });
        s.stt.provider_id = "onnx-local".to_string();
        s.stt.model = "moonshine-tiny".to_string();
        s.speech.provider_id = "onnx-local".to_string();
        s.speech.model = "moonshine-tiny".to_string();

        assert!(s.providers[0].is_active());
        assert!(s.is_stt_active());
        assert!(s.is_speech_active());
        assert_eq!(s.preferred_stt_provider_id(), "onnx_transcriber");

        let reg = s.build_ai_registry();
        assert!(reg.get("onnx_transcriber").is_some());
        assert!(reg.get("onnx_speech").is_some());

        let json = serde_json::to_string(&s).expect("serialize onnx");
        let back: AppSettings = serde_json::from_str(&json).expect("deserialize onnx");
        assert_eq!(back.providers[0].kind, ProviderKind::Local);

        let _ = std::fs::remove_dir_all(&dir);
    }
}
