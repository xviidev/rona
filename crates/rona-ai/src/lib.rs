pub mod audio_extract;
pub mod cloud;
pub mod providers;

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use uuid::Uuid;

pub use audio_extract::{extract_audio_to_wav_16k_mono, write_wav_16bit_mono};
pub use cloud::{
    decode_base64, encode_base64, fetch_models_list, map_stt_json_response, merge_http_headers,
    merge_json_value, parse_custom_headers, parse_extra_json_object,
    resolve_endpoint_url_with_params, AssemblyAiProvider, HttpBodyMode, HttpEndpointSpec,
    HttpKeyValue, HttpPollingSpec, HttpPreUploadSpec, HttpTemplateContext, ImageResponseMapping,
    LlmMessage, LlmResponseMapping, LlmToolCall, LlmTurnResponse, OpenAiCompatLlmClient,
    OpenAiImageProvider, OpenAiSpeechProvider, OpenAiWhisperProvider, SpeechResponseMapping,
    SttResponseMapping,
};
pub use providers::{
    analyze_pcm_speech_ranges, parse_whisper_json, SilenceCutProvider, WebhookAiProvider,
    WhisperCliProvider,
};

#[derive(Debug, thiserror::Error)]
pub enum AiError {
    #[error("AI provider not found: {0}")]
    ProviderNotFound(String),
    #[error("No registered AI provider supports capability: {0:?}")]
    NoProviderForCapability(AiCapability),
    #[error("AI provider unavailable: {0}")]
    ProviderUnavailable(String),
    #[error("Invalid AI request: {0}")]
    InvalidRequest(String),
    #[error("AI execution cancelled")]
    Cancelled,
    #[error("AI execution failed: {0}")]
    ExecutionFailed(String),
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("JSON error: {0}")]
    Json(#[from] serde_json::Error),
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum AiCapability {
    SpeechToText,
    TextToSpeech,
    VoiceClone,
    MusicGeneration,
    TextToVideo,
    ImageToVideo,
    TextToImage,
    VideoEnhance,
    BackgroundRemoval,
    ShaderSynthesis,
    TransitionSynthesis,
    AutoEdit,
    Custom(String),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AiProviderInfo {
    pub id: String,
    pub name: String,
    pub description: String,
    pub capabilities: Vec<AiCapability>,
    /// JSON Schema object describing provider-specific `params` (directly usable by `rona-mcp`).
    pub input_schema: serde_json::Value,
    pub is_local: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum AiMediaInput {
    FilePath(PathBuf),
    Bytes { mime: String, data: Vec<u8> },
    NodeRef(Uuid),
    TimeRange { start_sec: f64, end_sec: f64 },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AiRequest {
    pub capability: AiCapability,
    pub provider_id: Option<String>,
    pub prompt: Option<String>,
    pub params: serde_json::Value,
    pub inputs: Vec<AiMediaInput>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AiTranscriptWord {
    pub word: String,
    pub start_sec: f64,
    pub end_sec: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum RonaPatch {
    SetProperty {
        node_id: Uuid,
        property: String,
        value: serde_json::Value,
    },
    AddFilter {
        node_id: Uuid,
        filter: rona_core::FilterEffect,
    },
    AddKeyframes {
        node_id: Uuid,
        property: rona_core::AnimProp,
        keyframes: Vec<rona_core::Keyframe>,
    },
    SplitAndKeepRanges {
        node_id: Option<Uuid>,
        keep_ranges: Vec<(f64, f64)>,
    },
}

#[derive(Debug, Clone)]
pub enum AiOutput {
    MediaAsset {
        kind: rona_core::AssetKind,
        filename: String,
        bytes: Vec<u8>,
        metadata: serde_json::Value,
    },
    RonaNodes(Vec<rona_core::Rona>),
    NodeMutations(Vec<RonaPatch>),
    RonaPackage(Box<rona_core::RonaPackage>),
    Transcript {
        words: Vec<AiTranscriptWord>,
        full_text: String,
    },
    WgslShader {
        name: String,
        wgsl_code: String,
        uniforms: Vec<(String, f32)>,
        is_transition: bool,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AiProgress {
    pub fraction: f32,
    pub stage: String,
}

pub type ProgressCallback<'a> = &'a dyn Fn(AiProgress);

pub trait AiProvider: Send + Sync {
    fn info(&self) -> AiProviderInfo;

    fn supports(&self, cap: &AiCapability) -> bool {
        self.info().capabilities.contains(cap)
    }

    fn execute(
        &self,
        req: &AiRequest,
        cancel: &AtomicBool,
        on_progress: ProgressCallback<'_>,
    ) -> Result<AiOutput, AiError>;
}

/// Universal registry for local, CLI, and remote HTTP/webhook AI providers.
#[derive(Default)]
pub struct AiRegistry {
    providers: HashMap<String, Arc<dyn AiProvider>>,
}

impl AiRegistry {
    pub fn new() -> Self {
        Self {
            providers: HashMap::new(),
        }
    }

    /// Creates a registry pre-populated with Rona's built-in local providers.
    pub fn with_defaults() -> Self {
        let mut registry = Self::new();
        registry.register(Arc::new(WhisperCliProvider::default()));
        registry.register(Arc::new(SilenceCutProvider::default()));
        registry
    }

    /// Registers (or replaces) a provider keyed by `provider.info().id`.
    pub fn register(&mut self, provider: Arc<dyn AiProvider>) -> Option<Arc<dyn AiProvider>> {
        let info = provider.info();
        tracing::debug!(provider_id = %info.id, provider_name = %info.name, "Registering AI provider");
        self.providers.insert(info.id, provider)
    }

    /// Removes a provider by ID, returning it if it was registered.
    pub fn unregister(&mut self, provider_id: &str) -> Option<Arc<dyn AiProvider>> {
        self.providers.remove(provider_id)
    }

    /// Looks up a registered provider by ID.
    pub fn get(&self, provider_id: &str) -> Option<Arc<dyn AiProvider>> {
        self.providers.get(provider_id).cloned()
    }

    /// Lists metadata for all registered providers, sorted deterministically by ID.
    pub fn list_providers(&self) -> Vec<AiProviderInfo> {
        let mut list: Vec<AiProviderInfo> = self.providers.values().map(|p| p.info()).collect();
        list.sort_by(|a, b| a.id.cmp(&b.id));
        list
    }

    /// Lists metadata for all providers that support the requested capability.
    pub fn providers_for(&self, cap: &AiCapability) -> Vec<AiProviderInfo> {
        let mut list: Vec<AiProviderInfo> = self
            .providers
            .values()
            .filter(|p| p.supports(cap))
            .map(|p| p.info())
            .collect();
        list.sort_by(|a, b| b.is_local.cmp(&a.is_local).then_with(|| a.id.cmp(&b.id)));
        list
    }

    /// Dispatches an [`AiRequest`] to either the explicitly requested `provider_id`
    /// or the highest-priority registered provider supporting `req.capability`
    /// (preferring local providers before remote webhooks).
    pub fn execute(
        &self,
        req: &AiRequest,
        cancel: &AtomicBool,
        on_progress: ProgressCallback<'_>,
    ) -> Result<AiOutput, AiError> {
        if cancel.load(Ordering::Relaxed) {
            return Err(AiError::Cancelled);
        }

        let provider = if let Some(ref provider_id) = req.provider_id {
            let p = self
                .providers
                .get(provider_id)
                .cloned()
                .ok_or_else(|| AiError::ProviderNotFound(provider_id.clone()))?;
            if !p.supports(&req.capability) {
                return Err(AiError::InvalidRequest(format!(
                    "Provider '{}' does not support capability {:?}",
                    provider_id, req.capability
                )));
            }
            p
        } else {
            let mut candidates: Vec<(bool, String, Arc<dyn AiProvider>)> = self
                .providers
                .values()
                .filter(|p| p.supports(&req.capability))
                .map(|p| {
                    let info = p.info();
                    (info.is_local, info.id, Arc::clone(p))
                })
                .collect();
            candidates.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
            candidates
                .into_iter()
                .next()
                .map(|(_, _, p)| p)
                .ok_or_else(|| AiError::NoProviderForCapability(req.capability.clone()))?
        };

        provider.execute(req, cancel, on_progress)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    struct DummyCustomProvider {
        id: String,
        capability: AiCapability,
    }

    impl AiProvider for DummyCustomProvider {
        fn info(&self) -> AiProviderInfo {
            AiProviderInfo {
                id: self.id.clone(),
                name: "Dummy Custom".to_string(),
                description: "Unit test custom capability provider".to_string(),
                capabilities: vec![self.capability.clone()],
                input_schema: json!({
                    "type": "object",
                    "properties": {
                        "intensity": { "type": "number" }
                    }
                }),
                is_local: true,
            }
        }

        fn execute(
            &self,
            req: &AiRequest,
            cancel: &AtomicBool,
            on_progress: ProgressCallback<'_>,
        ) -> Result<AiOutput, AiError> {
            if cancel.load(Ordering::Relaxed) {
                return Err(AiError::Cancelled);
            }
            on_progress(AiProgress {
                fraction: 1.0,
                stage: "done".to_string(),
            });
            Ok(AiOutput::WgslShader {
                name: req
                    .prompt
                    .clone()
                    .unwrap_or_else(|| "custom_shader".to_string()),
                wgsl_code: "@fragment fn fs_main() -> @location(0) vec4<f32> { return vec4<f32>(1.0); }"
                    .to_string(),
                uniforms: vec![("u_intensity".to_string(), 1.0)],
                is_transition: false,
            })
        }
    }

    #[test]
    fn registry_defaults_and_unregister() {
        let mut registry = AiRegistry::with_defaults();
        let all = registry.list_providers();
        assert!(all.iter().any(|p| p.id == "whisper-cli"));
        assert!(all.iter().any(|p| p.id == "silence-cut"));

        let auto_edit = registry.providers_for(&AiCapability::AutoEdit);
        assert_eq!(auto_edit.len(), 1);
        assert_eq!(auto_edit[0].id, "silence-cut");

        assert!(registry.unregister("whisper-cli").is_some());
        assert!(registry.providers_for(&AiCapability::SpeechToText).is_empty());
    }

    #[test]
    fn registry_dispatches_custom_capability() {
        let mut registry = AiRegistry::new();
        let cap = AiCapability::Custom("lip-sync-v2".to_string());
        registry.register(Arc::new(DummyCustomProvider {
            id: "local-lipsync".to_string(),
            capability: cap.clone(),
        }));

        let req = AiRequest {
            capability: cap,
            provider_id: None,
            prompt: Some("sync_avatar".to_string()),
            params: json!({ "intensity": 0.8 }),
            inputs: vec![],
        };
        let cancel = AtomicBool::new(false);
        let output = registry
            .execute(&req, &cancel, &|_progress| {})
            .expect("custom capability dispatch should succeed");

        match output {
            AiOutput::WgslShader { name, uniforms, .. } => {
                assert_eq!(name, "sync_avatar");
                assert_eq!(uniforms, vec![("u_intensity".to_string(), 1.0)]);
            }
            other => panic!("unexpected output variant: {:?}", other),
        }
    }

    #[test]
    fn registry_respects_cancellation_and_missing_provider() {
        let registry = AiRegistry::with_defaults();
        let cancel = AtomicBool::new(true);
        let req = AiRequest {
            capability: AiCapability::AutoEdit,
            provider_id: None,
            prompt: None,
            params: json!({}),
            inputs: vec![],
        };
        assert!(matches!(
            registry.execute(&req, &cancel, &|_| {}),
            Err(AiError::Cancelled)
        ));

        let cancel = AtomicBool::new(false);
        let missing_req = AiRequest {
            capability: AiCapability::TextToVideo,
            provider_id: Some("nonexistent-veo".to_string()),
            prompt: Some("sunset".to_string()),
            params: json!({}),
            inputs: vec![],
        };
        assert!(matches!(
            registry.execute(&missing_req, &cancel, &|_| {}),
            Err(AiError::ProviderNotFound(_))
        ));
    }
}
