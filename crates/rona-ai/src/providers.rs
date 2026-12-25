use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};

use serde_json::{json, Value};
use uuid::Uuid;

use crate::{
    AiCapability, AiError, AiMediaInput, AiOutput, AiProgress, AiProvider, AiProviderInfo,
    AiRequest, AiTranscriptWord, ProgressCallback, RonaPatch,
};

// ---------------------------------------------------------------------------
// 1. WhisperCliProvider (Local Speech-to-Text)
// ---------------------------------------------------------------------------

/// Local Speech-to-Text provider wrapping a configurable `whisper` or `whisper-cli` binary.
#[derive(Debug, Clone)]
pub struct WhisperCliProvider {
    pub id: String,
    pub binary: PathBuf,
    pub model_path: Option<PathBuf>,
    pub language: Option<String>,
}

impl Default for WhisperCliProvider {
    fn default() -> Self {
        Self {
            id: "whisper-cli".to_string(),
            binary: PathBuf::from("whisper-cli"),
            model_path: None,
            language: None,
        }
    }
}

impl WhisperCliProvider {
    pub fn new<P: Into<PathBuf>>(binary: P, model_path: Option<PathBuf>) -> Self {
        Self {
            id: "whisper-cli".to_string(),
            binary: binary.into(),
            model_path,
            language: None,
        }
    }

    pub fn with_language(mut self, language: impl Into<String>) -> Self {
        self.language = Some(language.into());
        self
    }
}

impl AiProvider for WhisperCliProvider {
    fn info(&self) -> AiProviderInfo {
        AiProviderInfo {
            id: self.id.clone(),
            name: "Whisper CLI (Local)".to_string(),
            description: "Transcribes audio or video files locally with word-level timestamps using whisper-cli / whisper.".to_string(),
            capabilities: vec![AiCapability::SpeechToText],
            input_schema: json!({
                "type": "object",
                "properties": {
                    "binary": { "type": "string", "description": "Optional override path to whisper-cli or whisper binary" },
                    "model_path": { "type": "string", "description": "Path to GGML/GGUF Whisper model file (for whisper.cpp)" },
                    "language": { "type": "string", "description": "Optional ISO language code (e.g. 'en', 'id', 'auto')" }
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

        let input_path = req
            .inputs
            .iter()
            .find_map(|item| match item {
                AiMediaInput::FilePath(p) => Some(p.clone()),
                _ => None,
            })
            .ok_or_else(|| {
                AiError::InvalidRequest(
                    "WhisperCliProvider requires an AiMediaInput::FilePath input".to_string(),
                )
            })?;

        if !input_path.exists() {
            return Err(AiError::InvalidRequest(format!(
                "Input media file does not exist: {}",
                input_path.display()
            )));
        }

        let binary = req
            .params
            .get("binary")
            .and_then(Value::as_str)
            .map(PathBuf::from)
            .unwrap_or_else(|| self.binary.clone());

        let model_path = req
            .params
            .get("model_path")
            .and_then(Value::as_str)
            .map(PathBuf::from)
            .or_else(|| self.model_path.clone());

        let language = req
            .params
            .get("language")
            .and_then(Value::as_str)
            .map(ToString::to_string)
            .or_else(|| self.language.clone());

        on_progress(AiProgress {
            fraction: 0.1,
            stage: "Starting local Whisper transcription".to_string(),
        });

        let temp_dir = std::env::temp_dir().join(format!("rona_whisper_{}", Uuid::new_v4()));
        std::fs::create_dir_all(&temp_dir)?;
        let out_prefix = temp_dir.join("transcript");

        let bin_name = binary
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_lowercase();

        let mut cmd = Command::new(&binary);
        let is_python_whisper = bin_name == "whisper" || bin_name == "whisper.exe";

        if is_python_whisper {
            cmd.arg(&input_path)
                .arg("--output_format")
                .arg("json")
                .arg("--word_timestamps")
                .arg("True")
                .arg("--output_dir")
                .arg(&temp_dir);
            if let Some(ref lang) = language {
                cmd.arg("--language").arg(lang);
            }
        } else {
            // whisper.cpp CLI (`whisper-cli` / `main`)
            if let Some(ref model) = model_path {
                cmd.arg("-m").arg(model);
            }
            if let Some(ref lang) = language {
                cmd.arg("-l").arg(lang);
            }
            cmd.arg("-f")
                .arg(&input_path)
                .arg("-oj")
                .arg("-ojf")
                .arg("-of")
                .arg(&out_prefix);
        }

        let output = cmd.output().map_err(|e| {
            let _ = std::fs::remove_dir_all(&temp_dir);
            if e.kind() == std::io::ErrorKind::NotFound {
                AiError::ProviderUnavailable(format!(
                    "Whisper CLI binary '{}' is not installed or not in PATH. Install whisper.cpp (whisper-cli) or OpenAI Whisper CLI and configure its path.",
                    binary.display()
                ))
            } else {
                AiError::Io(e)
            }
        })?;

        if cancel.load(Ordering::Relaxed) {
            let _ = std::fs::remove_dir_all(&temp_dir);
            return Err(AiError::Cancelled);
        }

        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
            let _ = std::fs::remove_dir_all(&temp_dir);
            return Err(AiError::ExecutionFailed(format!(
                "Whisper CLI exited with status {}: {}",
                output.status, stderr
            )));
        }

        on_progress(AiProgress {
            fraction: 0.85,
            stage: "Parsing Whisper JSON transcript".to_string(),
        });

        let expected_json = if is_python_whisper {
            let stem = input_path
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("transcript");
            temp_dir.join(format!("{}.json", stem))
        } else {
            temp_dir.join("transcript.json")
        };

        let json_text = if expected_json.exists() {
            std::fs::read_to_string(&expected_json)?
        } else {
            String::from_utf8_lossy(&output.stdout).to_string()
        };

        let _ = std::fs::remove_dir_all(&temp_dir);

        let (words, full_text) = parse_whisper_json(&json_text)?;

        on_progress(AiProgress {
            fraction: 1.0,
            stage: "Transcription complete".to_string(),
        });

        Ok(AiOutput::Transcript { words, full_text })
    }
}

/// Parses either `whisper.cpp` JSON (`transcription`) or OpenAI Whisper JSON (`segments`)
/// into word-level [`AiTranscriptWord`] entries and full transcript text.
pub fn parse_whisper_json(json_str: &str) -> Result<(Vec<AiTranscriptWord>, String), AiError> {
    let val: Value = serde_json::from_str(json_str)?;
    let mut words = Vec::new();
    let mut full_parts = Vec::new();

    // Format A: OpenAI Whisper JSON { "text": "...", "segments": [{ "start", "end", "text", "words": [...] }] }
    if let Some(segments) = val.get("segments").and_then(Value::as_array) {
        for seg in segments {
            if let Some(seg_words) = seg.get("words").and_then(Value::as_array) {
                for w in seg_words {
                    let text = w
                        .get("word")
                        .or_else(|| w.get("text"))
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .trim();
                    if text.is_empty() {
                        continue;
                    }
                    let start = w.get("start").and_then(Value::as_f64).unwrap_or(0.0);
                    let end = w.get("end").and_then(Value::as_f64).unwrap_or(start);
                    words.push(AiTranscriptWord {
                        word: text.to_string(),
                        start_sec: start,
                        end_sec: end,
                    });
                }
            } else if let Some(text) = seg.get("text").and_then(Value::as_str) {
                let trimmed = text.trim();
                if !trimmed.is_empty() {
                    let start = seg.get("start").and_then(Value::as_f64).unwrap_or(0.0);
                    let end = seg.get("end").and_then(Value::as_f64).unwrap_or(start);
                    words.push(AiTranscriptWord {
                        word: trimmed.to_string(),
                        start_sec: start,
                        end_sec: end,
                    });
                }
            }
            if let Some(text) = seg.get("text").and_then(Value::as_str) {
                let trimmed = text.trim();
                if !trimmed.is_empty() {
                    full_parts.push(trimmed.to_string());
                }
            }
        }
    }

    // Format B: whisper.cpp JSON { "transcription": [{ "offsets": { "from": ms, "to": ms }, "text": "...", "tokens": [...] }] }
    if words.is_empty() {
        if let Some(items) = val.get("transcription").and_then(Value::as_array) {
            for item in items {
                if let Some(tokens) = item.get("tokens").and_then(Value::as_array) {
                    for tok in tokens {
                        let raw = tok.get("text").and_then(Value::as_str).unwrap_or("").trim();
                        if raw.is_empty() || (raw.starts_with('[') && raw.ends_with(']')) {
                            continue;
                        }
                        let start_ms = tok
                            .get("offsets")
                            .and_then(|o| o.get("from"))
                            .and_then(Value::as_f64)
                            .unwrap_or(0.0);
                        let end_ms = tok
                            .get("offsets")
                            .and_then(|o| o.get("to"))
                            .and_then(Value::as_f64)
                            .unwrap_or(start_ms);
                        words.push(AiTranscriptWord {
                            word: raw.to_string(),
                            start_sec: start_ms / 1000.0,
                            end_sec: end_ms / 1000.0,
                        });
                    }
                } else if let Some(text) = item.get("text").and_then(Value::as_str) {
                    let trimmed = text.trim();
                    if !trimmed.is_empty() {
                        let start_ms = item
                            .get("offsets")
                            .and_then(|o| o.get("from"))
                            .and_then(Value::as_f64)
                            .unwrap_or(0.0);
                        let end_ms = item
                            .get("offsets")
                            .and_then(|o| o.get("to"))
                            .and_then(Value::as_f64)
                            .unwrap_or(start_ms);
                        words.push(AiTranscriptWord {
                            word: trimmed.to_string(),
                            start_sec: start_ms / 1000.0,
                            end_sec: end_ms / 1000.0,
                        });
                    }
                }

                if let Some(text) = item.get("text").and_then(Value::as_str) {
                    let trimmed = text.trim();
                    if !trimmed.is_empty() {
                        full_parts.push(trimmed.to_string());
                    }
                }
            }
        }
    }

    let full_text = val
        .get("text")
        .and_then(Value::as_str)
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| {
            if !full_parts.is_empty() {
                full_parts.join(" ")
            } else {
                words
                    .iter()
                    .map(|w| w.word.as_str())
                    .collect::<Vec<_>>()
                    .join(" ")
            }
        });

    Ok((words, full_text))
}

// ---------------------------------------------------------------------------
// 2. SilenceCutProvider (Pure-Rust PCM RMS Auto-Edit)
// ---------------------------------------------------------------------------

/// Analyzes mono `f32` PCM audio samples (`[-1.0, 1.0]`) using 20ms RMS energy windows
/// and returns contiguous `(start_sec, end_sec)` speech ranges to keep.
///
/// Silent gaps shorter than `min_silence_secs` are bridged so natural word pauses
/// are preserved without choppy jump-cuts.
pub fn analyze_pcm_speech_ranges(
    samples: &[f32],
    sample_rate: u32,
    threshold_db: f32,
    min_silence_secs: f64,
) -> Vec<(f64, f64)> {
    if samples.is_empty() || sample_rate == 0 {
        return Vec::new();
    }

    let sr = sample_rate as f64;
    let total_secs = samples.len() as f64 / sr;
    let window_samples = ((sr * 0.02).round() as usize).max(1);
    let min_silence = min_silence_secs.max(0.0);

    // Step 1: Collect raw active (speech) windows.
    let mut raw_ranges: Vec<(f64, f64)> = Vec::new();
    let mut current_start: Option<f64> = None;

    for (idx, chunk) in samples.chunks(window_samples).enumerate() {
        let sum_sq: f64 = chunk.iter().map(|&s| (s as f64) * (s as f64)).sum();
        let rms = (sum_sq / chunk.len() as f64).sqrt();
        let db = if rms <= 1e-10 {
            -120.0_f32
        } else {
            (20.0 * rms.log10()) as f32
        };

        let win_start = (idx * window_samples) as f64 / sr;
        let win_end = (((idx + 1) * window_samples).min(samples.len())) as f64 / sr;

        if db >= threshold_db {
            if current_start.is_none() {
                current_start = Some(win_start);
            }
        } else if let Some(start) = current_start.take() {
            raw_ranges.push((start, win_start.min(total_secs)));
        }

        if idx * window_samples + chunk.len() >= samples.len() {
            if let Some(start) = current_start.take() {
                raw_ranges.push((start, win_end.min(total_secs)));
            }
        }
    }

    if raw_ranges.is_empty() {
        return raw_ranges;
    }

    // Step 2: Merge adjacent speech spans whose intervening silence is shorter than `min_silence_secs`.
    let mut merged: Vec<(f64, f64)> = Vec::with_capacity(raw_ranges.len());
    for (start, end) in raw_ranges {
        if let Some(last) = merged.last_mut() {
            if start - last.1 < min_silence {
                last.1 = end.max(last.1);
                continue;
            }
        }
        merged.push((start, end));
    }

    merged
}

/// Pure-Rust auto-edit provider that detects non-silent speech ranges from PCM audio
/// and emits [`RonaPatch::SplitAndKeepRanges`].
#[derive(Debug, Clone)]
pub struct SilenceCutProvider {
    pub id: String,
    pub default_threshold_db: f32,
    pub default_min_silence_secs: f64,
}

impl Default for SilenceCutProvider {
    fn default() -> Self {
        Self {
            id: "silence-cut".to_string(),
            default_threshold_db: -35.0,
            default_min_silence_secs: 0.4,
        }
    }
}

impl AiProvider for SilenceCutProvider {
    fn info(&self) -> AiProviderInfo {
        AiProviderInfo {
            id: self.id.clone(),
            name: "Silence Cut (Pure Rust)".to_string(),
            description: "Detects speech segments from PCM audio via RMS energy thresholding and emits SplitAndKeepRanges timeline mutations.".to_string(),
            capabilities: vec![AiCapability::AutoEdit],
            input_schema: json!({
                "type": "object",
                "properties": {
                    "sample_rate": { "type": "integer", "default": 16000, "description": "PCM sample rate in Hz" },
                    "threshold_db": { "type": "number", "default": -35.0, "description": "RMS speech threshold in dBFS" },
                    "min_silence_secs": { "type": "number", "default": 0.4, "description": "Minimum silence gap (seconds) to cut" },
                    "samples": {
                        "type": "array",
                        "items": { "type": "number" },
                        "description": "Optional inline mono f32 PCM samples if not passed via AiMediaInput::Bytes"
                    }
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

        let sample_rate = req
            .params
            .get("sample_rate")
            .and_then(Value::as_u64)
            .unwrap_or(16_000) as u32;
        let threshold_db = req
            .params
            .get("threshold_db")
            .and_then(Value::as_f64)
            .map(|v| v as f32)
            .unwrap_or(self.default_threshold_db);
        let min_silence_secs = req
            .params
            .get("min_silence_secs")
            .and_then(Value::as_f64)
            .unwrap_or(self.default_min_silence_secs);

        let node_id = req.inputs.iter().find_map(|item| match item {
            AiMediaInput::NodeRef(id) => Some(*id),
            _ => None,
        });

        on_progress(AiProgress {
            fraction: 0.2,
            stage: "Decoding PCM audio buffer".to_string(),
        });

        let samples: Vec<f32> = if let Some(bytes) = req.inputs.iter().find_map(|item| match item {
            AiMediaInput::Bytes { data, .. } => Some(data),
            _ => None,
        }) {
            if bytes.len() % 4 != 0 {
                return Err(AiError::InvalidRequest(
                    "PCM f32 byte buffer length must be a multiple of 4 bytes".to_string(),
                ));
            }
            bytes
                .as_chunks::<4>().0.iter()
                .map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]]))
                .collect()
        } else if let Some(arr) = req.params.get("samples").and_then(Value::as_array) {
            arr.iter()
                .filter_map(|v| v.as_f64().map(|f| f as f32))
                .collect()
        } else {
            return Err(AiError::InvalidRequest(
                "SilenceCutProvider requires little-endian f32 PCM audio via AiMediaInput::Bytes or params.samples".to_string(),
            ));
        };

        if cancel.load(Ordering::Relaxed) {
            return Err(AiError::Cancelled);
        }

        on_progress(AiProgress {
            fraction: 0.6,
            stage: "Analyzing RMS energy windows".to_string(),
        });

        let keep_ranges =
            analyze_pcm_speech_ranges(&samples, sample_rate, threshold_db, min_silence_secs);

        on_progress(AiProgress {
            fraction: 1.0,
            stage: "Silence analysis complete".to_string(),
        });

        Ok(AiOutput::NodeMutations(vec![
            RonaPatch::SplitAndKeepRanges {
                node_id,
                keep_ranges,
            },
        ]))
    }
}

// ---------------------------------------------------------------------------
// 3. WebhookAiProvider (Universal HTTP/Cloud/Local AI Server Adapter)
// ---------------------------------------------------------------------------

/// Universal future-proof provider for any cloud or local HTTP AI endpoint
/// (Whisper API, ElevenLabs/OpenAI TTS, Veo/Runway/Kling Video Gen, Flux Image Gen,
/// Upscalers, or `AiCapability::Custom(String)` endpoints).
#[derive(Debug, Clone)]
pub struct WebhookAiProvider {
    pub id: String,
    pub name: String,
    pub description: String,
    pub capabilities: Vec<AiCapability>,
    pub endpoint_url: String,
    pub auth_header: Option<(String, String)>,
    pub input_schema: Value,
    pub is_local: bool,
}

impl WebhookAiProvider {
    pub fn new(
        id: impl Into<String>,
        name: impl Into<String>,
        capabilities: Vec<AiCapability>,
        endpoint_url: impl Into<String>,
    ) -> Self {
        let endpoint = endpoint_url.into();
        let is_local = endpoint.starts_with("http://127.0.0.1")
            || endpoint.starts_with("http://localhost")
            || endpoint.starts_with("http://[::1]");
        Self {
            id: id.into(),
            name: name.into(),
            description: format!("HTTP webhook AI provider at {}", endpoint),
            capabilities,
            endpoint_url: endpoint,
            auth_header: None,
            input_schema: json!({
                "type": "object",
                "additionalProperties": true
            }),
            is_local,
        }
    }

    pub fn with_description(mut self, description: impl Into<String>) -> Self {
        self.description = description.into();
        self
    }

    pub fn with_auth_header(
        mut self,
        header_name: impl Into<String>,
        header_value: impl Into<String>,
    ) -> Self {
        self.auth_header = Some((header_name.into(), header_value.into()));
        self
    }

    pub fn with_bearer_token(self, token: impl AsRef<str>) -> Self {
        self.with_auth_header("Authorization", format!("Bearer {}", token.as_ref()))
    }

    pub fn with_input_schema(mut self, schema: Value) -> Self {
        self.input_schema = schema;
        self
    }

    pub fn with_local(mut self, is_local: bool) -> Self {
        self.is_local = is_local;
        self
    }
}

impl AiProvider for WebhookAiProvider {
    fn info(&self) -> AiProviderInfo {
        AiProviderInfo {
            id: self.id.clone(),
            name: self.name.clone(),
            description: self.description.clone(),
            capabilities: self.capabilities.clone(),
            input_schema: self.input_schema.clone(),
            is_local: self.is_local,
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

        if self.endpoint_url.trim().is_empty() {
            return Err(AiError::InvalidRequest(
                "WebhookAiProvider endpoint_url cannot be empty".to_string(),
            ));
        }

        on_progress(AiProgress {
            fraction: 0.15,
            stage: format!("Sending request to {}", self.endpoint_url),
        });

        let payload = serde_json::to_vec(&json!({
            "provider_id": self.id,
            "capability": req.capability,
            "prompt": req.prompt,
            "params": req.params,
            "inputs": req.inputs,
        }))?;

        let mut cmd = Command::new("curl");
        cmd.arg("-sS")
            .arg("-f")
            .arg("-X")
            .arg("POST")
            .arg("-H")
            .arg("Content-Type: application/json");

        if let Some((ref header_name, ref header_val)) = self.auth_header {
            cmd.arg("-H")
                .arg(format!("{}: {}", header_name, header_val));
        }

        cmd.arg("--data-binary")
            .arg("@-")
            .arg(&self.endpoint_url)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());

        let mut child = cmd.spawn().map_err(|e| {
            if e.kind() == std::io::ErrorKind::NotFound {
                AiError::ProviderUnavailable(
                    "curl binary is not installed or not in PATH for WebhookAiProvider".to_string(),
                )
            } else {
                AiError::Io(e)
            }
        })?;

        if let Some(mut stdin) = child.stdin.take() {
            stdin.write_all(&payload)?;
        }

        let output = child.wait_with_output()?;

        if cancel.load(Ordering::Relaxed) {
            return Err(AiError::Cancelled);
        }

        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
            return Err(AiError::ExecutionFailed(format!(
                "Webhook request to '{}' failed ({}): {}",
                self.endpoint_url, output.status, stderr
            )));
        }

        on_progress(AiProgress {
            fraction: 0.85,
            stage: "Decoding webhook response".to_string(),
        });

        let parsed: Value = serde_json::from_slice(&output.stdout)?;
        let result = decode_webhook_output(&parsed)?;

        on_progress(AiProgress {
            fraction: 1.0,
            stage: "Webhook execution complete".to_string(),
        });

        Ok(result)
    }
}

fn decode_webhook_output(val: &Value) -> Result<AiOutput, AiError> {
    let kind = val.get("type").and_then(Value::as_str).unwrap_or("");
    match kind {
        "transcript" => {
            let words: Vec<AiTranscriptWord> = val
                .get("words")
                .cloned()
                .map(serde_json::from_value)
                .transpose()?
                .unwrap_or_default();
            let full_text = val
                .get("full_text")
                .or_else(|| val.get("text"))
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            Ok(AiOutput::Transcript { words, full_text })
        }
        "wgsl_shader" => {
            let name = val
                .get("name")
                .and_then(Value::as_str)
                .unwrap_or("ai_shader")
                .to_string();
            let wgsl_code = val
                .get("wgsl_code")
                .and_then(Value::as_str)
                .ok_or_else(|| {
                    AiError::ExecutionFailed("Webhook wgsl_shader response missing wgsl_code".into())
                })?
                .to_string();
            let uniforms: Vec<(String, f32)> = val
                .get("uniforms")
                .cloned()
                .map(serde_json::from_value)
                .transpose()?
                .unwrap_or_default();
            let is_transition = val
                .get("is_transition")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            Ok(AiOutput::WgslShader {
                name,
                wgsl_code,
                uniforms,
                is_transition,
            })
        }
        "node_mutations" => {
            let patches: Vec<RonaPatch> = val
                .get("patches")
                .cloned()
                .map(serde_json::from_value)
                .transpose()?
                .unwrap_or_default();
            Ok(AiOutput::NodeMutations(patches))
        }
        "rona_nodes" => {
            let nodes: Vec<rona_core::Node> = val
                .get("nodes")
                .cloned()
                .map(serde_json::from_value)
                .transpose()?
                .unwrap_or_default();
            Ok(AiOutput::RonaNodes(nodes))
        }
        // "media_asset" and any fallback kind
        _ => {
            let asset_kind: rona_core::AssetKind = val
                .get("kind")
                .cloned()
                .map(serde_json::from_value)
                .transpose()?
                .unwrap_or(rona_core::AssetKind::Video);
            let filename = val
                .get("filename")
                .and_then(Value::as_str)
                .unwrap_or("ai_output.bin")
                .to_string();
            let bytes: Vec<u8> = val
                .get("bytes")
                .cloned()
                .map(serde_json::from_value)
                .transpose()?
                .unwrap_or_default();
            let metadata = val.get("metadata").cloned().unwrap_or_else(|| val.clone());
            Ok(AiOutput::MediaAsset {
                kind: asset_kind,
                filename,
                bytes,
                metadata,
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::AiRegistry;
    use std::sync::Arc;

    #[test]
    fn silence_cut_detects_speech_and_bridges_short_pauses() {
        let sr = 1000u32; // 1000 samples per second -> 20ms window = 20 samples
        let mut samples = Vec::new();

        // 0.0s - 0.5s: silence
        samples.extend(vec![0.0_f32; 500]);
        // 0.5s - 1.5s: loud speech (~ -6 dBFS)
        samples.extend(vec![0.5_f32; 1000]);
        // 1.5s - 1.7s: short 0.2s pause (< min_silence_secs 0.4s -> should be bridged)
        samples.extend(vec![0.0_f32; 200]);
        // 1.7s - 2.3s: loud speech
        samples.extend(vec![0.4_f32; 600]);
        // 2.3s - 3.3s: long 1.0s silence (>= 0.4s -> should split)
        samples.extend(vec![0.0_f32; 1000]);
        // 3.3s - 4.0s: loud speech
        samples.extend(vec![0.5_f32; 700]);

        let ranges = analyze_pcm_speech_ranges(&samples, sr, -35.0, 0.4);
        assert_eq!(ranges.len(), 2, "expected 2 speech ranges, got {:?}", ranges);
        assert!((ranges[0].0 - 0.5).abs() < 0.03);
        assert!((ranges[0].1 - 2.3).abs() < 0.03);
        assert!((ranges[1].0 - 3.3).abs() < 0.03);
        assert!((ranges[1].1 - 4.0).abs() < 0.03);
    }

    #[test]
    fn silence_cut_provider_executes_via_registry() {
        let registry = AiRegistry::with_defaults();
        let sr = 1000u32;
        let mut samples = vec![0.0_f32; 600];
        samples.extend(vec![0.5_f32; 500]);
        samples.extend(vec![0.0_f32; 600]);

        let mut pcm_bytes = Vec::with_capacity(samples.len() * 4);
        for s in samples {
            pcm_bytes.extend_from_slice(&s.to_le_bytes());
        }

        let target_node = Uuid::new_v4();
        let req = AiRequest {
            capability: AiCapability::AutoEdit,
            provider_id: None,
            prompt: None,
            params: json!({
                "sample_rate": sr,
                "threshold_db": -30.0,
                "min_silence_secs": 0.3
            }),
            inputs: vec![
                AiMediaInput::NodeRef(target_node),
                AiMediaInput::Bytes {
                    mime: "audio/pcm".to_string(),
                    data: pcm_bytes,
                },
            ],
        };

        let cancel = AtomicBool::new(false);
        let out = registry
            .execute(&req, &cancel, &|_| {})
            .expect("silence-cut should succeed");

        match out {
            AiOutput::NodeMutations(patches) => {
                assert_eq!(patches.len(), 1);
                match &patches[0] {
                    RonaPatch::SplitAndKeepRanges {
                        node_id,
                        keep_ranges,
                    } => {
                        assert_eq!(*node_id, Some(target_node));
                        assert_eq!(keep_ranges.len(), 1);
                        assert!((keep_ranges[0].0 - 0.6).abs() < 0.03);
                        assert!((keep_ranges[0].1 - 1.1).abs() < 0.03);
                    }
                    other => panic!("unexpected patch: {:?}", other),
                }
            }
            other => panic!("unexpected output: {:?}", other),
        }
    }

    #[test]
    fn parse_whisper_json_supports_both_formats() {
        let openai_json = r#"{
            "text": "Hello Rona",
            "segments": [{
                "start": 0.0,
                "end": 1.2,
                "text": "Hello Rona",
                "words": [
                    { "word": "Hello", "start": 0.0, "end": 0.5 },
                    { "word": "Rona", "start": 0.6, "end": 1.2 }
                ]
            }]
        }"#;
        let (words, full) = parse_whisper_json(openai_json).expect("openai whisper json");
        assert_eq!(full, "Hello Rona");
        assert_eq!(words.len(), 2);
        assert_eq!(words[1].word, "Rona");

        let cpp_json = r#"{
            "transcription": [{
                "offsets": { "from": 0, "to": 1000 },
                "text": "Halo dunia",
                "tokens": [
                    { "text": "Halo", "offsets": { "from": 0, "to": 450 } },
                    { "text": "dunia", "offsets": { "from": 500, "to": 1000 } }
                ]
            }]
        }"#;
        let (words2, full2) = parse_whisper_json(cpp_json).expect("whisper.cpp json");
        assert_eq!(full2, "Halo dunia");
        assert_eq!(words2.len(), 2);
        assert!((words2[1].start_sec - 0.5).abs() < 1e-6);
    }

    #[test]
    fn webhook_provider_registers_custom_capabilities() {
        let mut registry = AiRegistry::new();
        let provider = WebhookAiProvider::new(
            "veo-cloud",
            "Veo Video Generator",
            vec![
                AiCapability::TextToVideo,
                AiCapability::ImageToVideo,
                AiCapability::Custom("camera-control".to_string()),
            ],
            "https://api.example.com/v1/veo",
        )
        .with_bearer_token("test-token");

        registry.register(Arc::new(provider));
        let matches = registry.providers_for(&AiCapability::Custom("camera-control".to_string()));
        assert_eq!(matches.len(), 1);
        assert_eq!(matches[0].id, "veo-cloud");
        assert!(!matches[0].is_local);
    }
}
