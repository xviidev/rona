use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::{
    AiCapability, AiError, AiMediaInput, AiOutput, AiProgress, AiProvider, AiProviderInfo,
    AiRequest, AiTranscriptWord, ProgressCallback,
};

fn build_curl_cmd() -> Command {
    #[allow(unused_mut)]
    let mut cmd = Command::new("curl");
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd
}

fn curl_json_request(
    method: &str,
    url: &str,
    headers: &[(&str, String)],
    body_json: Option<&Value>,
    timeout_secs: u32,
) -> Result<Value, AiError> {
    let mut cmd = build_curl_cmd();
    cmd.arg("-sS")
        .arg("--max-time")
        .arg(timeout_secs.to_string())
        .arg("-X")
        .arg(method)
        .arg("-w")
        .arg("\n%{http_code}");

    for (k, v) in headers {
        cmd.arg("-H").arg(format!("{k}: {v}"));
    }

    if body_json.is_some() {
        cmd.arg("-H")
            .arg("Content-Type: application/json")
            .arg("--data-binary")
            .arg("@-");
    }

    cmd.arg(url)
        .stdin(if body_json.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    let mut child = cmd.spawn().map_err(|e| {
        AiError::ProviderUnavailable(format!("Gagal menjalankan curl untuk {url}: {e}"))
    })?;

    if let Some(body) = body_json {
        let bytes = serde_json::to_vec(body)?;
        if let Some(mut stdin) = child.stdin.take() {
            stdin.write_all(&bytes)?;
        }
    }

    let output = child.wait_with_output()?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(AiError::ExecutionFailed(format!(
            "HTTP request ke {url} gagal: {}",
            stderr.trim()
        )));
    }

    parse_curl_http_json(&output.stdout, url)
}

fn curl_upload_binary(
    url: &str,
    headers: &[(&str, String)],
    file_path: &Path,
    timeout_secs: u32,
) -> Result<Value, AiError> {
    let mut cmd = build_curl_cmd();
    cmd.arg("-sS")
        .arg("--max-time")
        .arg(timeout_secs.to_string())
        .arg("-X")
        .arg("POST")
        .arg("-w")
        .arg("\n%{http_code}");

    for (k, v) in headers {
        cmd.arg("-H").arg(format!("{k}: {v}"));
    }

    cmd.arg("-H")
        .arg("Content-Type: application/octet-stream")
        .arg("--data-binary")
        .arg(format!("@{}", file_path.display()))
        .arg(url)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    let output = cmd.output().map_err(|e| {
        AiError::ProviderUnavailable(format!("Gagal menjalankan curl upload ke {url}: {e}"))
    })?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(AiError::ExecutionFailed(format!(
            "Upload binary ke {url} gagal: {}",
            stderr.trim()
        )));
    }
    parse_curl_http_json(&output.stdout, url)
}

fn curl_download_bytes(url: &str, timeout_secs: u32) -> Result<Vec<u8>, AiError> {
    let mut cmd = build_curl_cmd();
    cmd.arg("-sS")
        .arg("-f")
        .arg("-L")
        .arg("--max-time")
        .arg(timeout_secs.to_string())
        .arg(url)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    let output = cmd.output().map_err(|e| {
        AiError::ProviderUnavailable(format!("Gagal mengunduh media dari {url}: {e}"))
    })?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(AiError::ExecutionFailed(format!(
            "Download dari {url} gagal: {}",
            stderr.trim()
        )));
    }
    Ok(output.stdout)
}

fn parse_curl_http_json(raw_stdout: &[u8], url: &str) -> Result<Value, AiError> {
    let text = String::from_utf8_lossy(raw_stdout);
    let (body_part, code_part) = match text.rfind('\n') {
        Some(idx) => (&text[..idx], text[idx + 1..].trim()),
        None => ("", text.trim()),
    };
    let status_code: u16 = code_part.parse().unwrap_or(0);
    if !(200..300).contains(&status_code) {
        let snippet: String = body_part.trim().chars().take(360).collect();
        return Err(AiError::ExecutionFailed(format!(
            "HTTP {status_code} dari {url}: {snippet}"
        )));
    }
    serde_json::from_str::<Value>(body_part).map_err(|e| {
        let snippet: String = body_part.trim().chars().take(240).collect();
        AiError::ExecutionFailed(format!("Respon JSON tidak valid dari {url}: {e} ({snippet})"))
    })
}

fn resolve_audio_input_path(req: &AiRequest) -> Result<(PathBuf, Option<PathBuf>), AiError> {
    let raw_path = req
        .inputs
        .iter()
        .find_map(|inp| match inp {
            AiMediaInput::FilePath(p) => Some(p.clone()),
            _ => None,
        })
        .or_else(|| {
            req.params
                .get("audio_path")
                .or_else(|| req.params.get("file_path"))
                .and_then(Value::as_str)
                .map(PathBuf::from)
        })
        .ok_or_else(|| {
            AiError::InvalidRequest("Membutuhkan AiMediaInput::FilePath atau params.audio_path".to_string())
        })?;

    if !raw_path.exists() {
        return Err(AiError::InvalidRequest(format!(
            "File media tidak ditemukan: {}",
            raw_path.display()
        )));
    }

    let ext = raw_path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();

    // Jika file video atau kontainer berat, ekstrak langsung menjadi WAV 16kHz mono pure-Rust (zero-FFmpeg!)
    if matches!(ext.as_str(), "mp4" | "mov" | "mkv" | "webm" | "avi" | "m4v" | "m4a" | "aac") {
        let tmp_wav = std::env::temp_dir().join(format!(
            "rona_stt_{}.wav",
            uuid::Uuid::new_v4()
        ));
        crate::audio_extract::extract_audio_to_wav_16k_mono(&raw_path, &tmp_wav)?;
        Ok((tmp_wav.clone(), Some(tmp_wav)))
    } else {
        Ok((raw_path, None))
    }
}

/// Pure-Rust Base64 decoder (RFC 4648) agar tidak perlu menambah crate eksternal.
pub fn decode_base64(input: &str) -> Result<Vec<u8>, AiError> {
    let mut out = Vec::with_capacity((input.len() * 3) / 4);
    let mut buf: u32 = 0;
    let mut bits: u8 = 0;
    for b in input.bytes() {
        let val = match b {
            b'A'..=b'Z' => b - b'A',
            b'a'..=b'z' => b - b'a' + 26,
            b'0'..=b'9' => b - b'0' + 52,
            b'+' | b'-' => 62,
            b'/' | b'_' => 63,
            b'=' | b'\r' | b'\n' | b' ' | b'\t' => continue,
            _ => {
                return Err(AiError::ExecutionFailed(format!(
                    "Karakter base64 tidak valid: 0x{b:02x}"
                )));
            }
        };
        buf = (buf << 6) | (val as u32);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push(((buf >> bits) & 0xFF) as u8);
        }
    }
    Ok(out)
}

// ============================================================================
// 1. AssemblyAI Speech-to-Text Provider (Word-Level Timestamps)
// ============================================================================

pub struct AssemblyAiProvider {
    pub api_key: String,
    pub base_url: String,
    pub default_language: Option<String>,
}

impl AssemblyAiProvider {
    pub fn new(api_key: impl Into<String>, default_language: Option<String>) -> Self {
        Self {
            api_key: api_key.into(),
            base_url: "https://api.assemblyai.com".to_string(),
            default_language,
        }
    }
}

impl AiProvider for AssemblyAiProvider {
    fn info(&self) -> AiProviderInfo {
        AiProviderInfo {
            id: "assemblyai".to_string(),
            name: "AssemblyAI (Auto Subtitle)".to_string(),
            description: "Cloud Speech-to-Text dengan word-level timestamps akurat via AssemblyAI API."
                .to_string(),
            capabilities: vec![AiCapability::SpeechToText],
            input_schema: json!({
                "type": "object",
                "properties": {
                    "audio_path": { "type": "string", "description": "Path file audio/video lokal" },
                    "language": { "type": "string", "description": "Kode bahasa ISO (mis. 'id', 'en', atau 'auto')" }
                }
            }),
            is_local: false,
        }
    }

    fn execute(
        &self,
        req: &AiRequest,
        cancel: &AtomicBool,
        on_progress: ProgressCallback<'_>,
    ) -> Result<AiOutput, AiError> {
        if self.api_key.trim().is_empty() {
            return Err(AiError::ProviderUnavailable(
                "API Key AssemblyAI belum diisi di Pengaturan > Auto Subtitle.".to_string(),
            ));
        }
        if cancel.load(Ordering::Relaxed) {
            return Err(AiError::Cancelled);
        }

        on_progress(AiProgress {
            fraction: 0.1,
            stage: "Menyiapkan audio 16kHz (pure-Rust)...".to_string(),
        });
        let (audio_path, cleanup_tmp) = resolve_audio_input_path(req)?;
        let res = self.run_assemblyai(&audio_path, req, cancel, on_progress);
        if let Some(tmp) = cleanup_tmp {
            let _ = std::fs::remove_file(tmp);
        }
        res
    }
}

impl AssemblyAiProvider {
    fn run_assemblyai(
        &self,
        audio_path: &Path,
        req: &AiRequest,
        cancel: &AtomicBool,
        on_progress: ProgressCallback<'_>,
    ) -> Result<AiOutput, AiError> {
        let base = self.base_url.trim_end_matches('/');
        let headers = [("Authorization", self.api_key.trim().to_string())];

        on_progress(AiProgress {
            fraction: 0.25,
            stage: "Mengunggah audio ke AssemblyAI...".to_string(),
        });
        let upload_resp =
            curl_upload_binary(&format!("{base}/v2/upload"), &headers, audio_path, 180)?;
        let audio_url = upload_resp
            .get("upload_url")
            .and_then(Value::as_str)
            .ok_or_else(|| {
                AiError::ExecutionFailed("AssemblyAI upload tidak mengembalikan upload_url".into())
            })?;

        if cancel.load(Ordering::Relaxed) {
            return Err(AiError::Cancelled);
        }

        let lang = req
            .params
            .get("language")
            .and_then(Value::as_str)
            .map(str::to_string)
            .or_else(|| self.default_language.clone())
            .unwrap_or_else(|| "auto".to_string());

        let mut payload = json!({
            "audio_url": audio_url,
            "punctuate": true,
            "format_text": true,
        });
        if lang.eq_ignore_ascii_case("auto") || lang.trim().is_empty() {
            payload["language_detection"] = json!(true);
        } else {
            payload["language_code"] = json!(lang);
        }

        on_progress(AiProgress {
            fraction: 0.45,
            stage: "Memulai transkripsi AssemblyAI...".to_string(),
        });
        let create_resp = curl_json_request(
            "POST",
            &format!("{base}/v2/transcript"),
            &headers,
            Some(&payload),
            60,
        )?;
        let tx_id = create_resp
            .get("id")
            .and_then(Value::as_str)
            .ok_or_else(|| {
                AiError::ExecutionFailed("AssemblyAI tidak mengembalikan transcript id".into())
            })?;

        let poll_url = format!("{base}/v2/transcript/{tx_id}");
        for attempt in 0..180 {
            if cancel.load(Ordering::Relaxed) {
                return Err(AiError::Cancelled);
            }
            let poll = curl_json_request("GET", &poll_url, &headers, None, 30)?;
            let status = poll.get("status").and_then(Value::as_str).unwrap_or("");
            match status {
                "completed" => {
                    on_progress(AiProgress {
                        fraction: 1.0,
                        stage: "Transkripsi AssemblyAI selesai".to_string(),
                    });
                    let full_text = poll
                        .get("text")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_string();
                    let mut words = Vec::new();
                    if let Some(arr) = poll.get("words").and_then(Value::as_array) {
                        for w in arr {
                            let text = w.get("text").and_then(Value::as_str).unwrap_or("").trim();
                            if text.is_empty() {
                                continue;
                            }
                            let start_ms = w.get("start").and_then(Value::as_f64).unwrap_or(0.0);
                            let end_ms = w.get("end").and_then(Value::as_f64).unwrap_or(start_ms + 150.0);
                            words.push(AiTranscriptWord {
                                word: text.to_string(),
                                start_sec: start_ms / 1000.0,
                                end_sec: (end_ms / 1000.0).max(start_ms / 1000.0 + 0.05),
                            });
                        }
                    }
                    return Ok(AiOutput::Transcript { words, full_text });
                }
                "error" => {
                    let msg = poll
                        .get("error")
                        .and_then(Value::as_str)
                        .unwrap_or("Transkripsi gagal");
                    return Err(AiError::ExecutionFailed(format!("AssemblyAI error: {msg}")));
                }
                _ => {
                    let frac = (0.50 + (attempt as f32 * 0.005)).min(0.95);
                    on_progress(AiProgress {
                        fraction: frac,
                        stage: format!("Memproses transkripsi ({status})..."),
                    });
                    std::thread::sleep(Duration::from_millis(1500));
                }
            }
        }

        Err(AiError::ExecutionFailed(
            "Timeout menunggu hasil transkripsi AssemblyAI.".to_string(),
        ))
    }
}

// ============================================================================
// 2. OpenAI / Groq Compatible Whisper API Provider
// ============================================================================

pub struct OpenAiWhisperProvider {
    pub base_url: String,
    pub api_key: String,
    pub model: String,
    pub default_language: Option<String>,
    pub custom_headers: Vec<(String, String)>,
}

impl OpenAiWhisperProvider {
    pub fn new(
        base_url: impl Into<String>,
        api_key: impl Into<String>,
        model: impl Into<String>,
        default_language: Option<String>,
    ) -> Self {
        Self {
            base_url: base_url.into(),
            api_key: api_key.into(),
            model: model.into(),
            default_language,
            custom_headers: Vec::new(),
        }
    }

    pub fn with_headers(mut self, headers: Vec<(String, String)>) -> Self {
        self.custom_headers = headers;
        self
    }
}

impl AiProvider for OpenAiWhisperProvider {
    fn info(&self) -> AiProviderInfo {
        AiProviderInfo {
            id: "openai_whisper".to_string(),
            name: "Whisper API (OpenAI / Groq Compatible)".to_string(),
            description: "Transkripsi audio ke word-level timestamps via endpoint /audio/transcriptions."
                .to_string(),
            capabilities: vec![AiCapability::SpeechToText],
            input_schema: json!({
                "type": "object",
                "properties": {
                    "audio_path": { "type": "string" },
                    "language": { "type": "string" }
                }
            }),
            is_local: false,
        }
    }

    fn execute(
        &self,
        req: &AiRequest,
        cancel: &AtomicBool,
        on_progress: ProgressCallback<'_>,
    ) -> Result<AiOutput, AiError> {
        if self.base_url.trim().is_empty() {
            return Err(AiError::ProviderUnavailable(
                "Base URL Whisper API belum diisi di Pengaturan.".to_string(),
            ));
        }
        if cancel.load(Ordering::Relaxed) {
            return Err(AiError::Cancelled);
        }

        on_progress(AiProgress {
            fraction: 0.15,
            stage: "Menyiapkan audio 16kHz (pure-Rust)...".to_string(),
        });
        let (audio_path, cleanup_tmp) = resolve_audio_input_path(req)?;

        let url = format!("{}/audio/transcriptions", self.base_url.trim_end_matches('/'));
        let lang = req
            .params
            .get("language")
            .and_then(Value::as_str)
            .map(str::to_string)
            .or_else(|| self.default_language.clone())
            .unwrap_or_default();

        on_progress(AiProgress {
            fraction: 0.45,
            stage: format!("Mengirim audio ke Whisper ({})...", self.model),
        });

        let mut cmd = build_curl_cmd();
        cmd.arg("-sS")
            .arg("--max-time")
            .arg("240")
            .arg("-X")
            .arg("POST")
            .arg("-w")
            .arg("\n%{http_code}");

        if !self.api_key.trim().is_empty() {
            cmd.arg("-H")
                .arg(format!("Authorization: Bearer {}", self.api_key.trim()));
        }
        for (k, v) in &self.custom_headers {
            if !k.trim().is_empty() && !v.trim().is_empty() {
                cmd.arg("-H").arg(format!("{}: {}", k.trim(), v.trim()));
            }
        }

        cmd.arg("-F")
            .arg(format!("file=@{}", audio_path.display()))
            .arg("-F")
            .arg(format!("model={}", self.model.trim()))
            .arg("-F")
            .arg("response_format=verbose_json")
            .arg("-F")
            .arg("timestamp_granularities[]=word");

        if !lang.trim().is_empty() && !lang.eq_ignore_ascii_case("auto") {
            cmd.arg("-F").arg(format!("language={}", lang.trim()));
        }

        cmd.arg(&url).stdout(Stdio::piped()).stderr(Stdio::piped());

        let output = cmd.output();
        if let Some(tmp) = cleanup_tmp {
            let _ = std::fs::remove_file(tmp);
        }
        let output = output.map_err(|e| {
            AiError::ProviderUnavailable(format!("Gagal menjalankan curl ke {url}: {e}"))
        })?;
        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            return Err(AiError::ExecutionFailed(format!(
                "Whisper API gagal: {}",
                stderr.trim()
            )));
        }

        let json_val = parse_curl_http_json(&output.stdout, &url)?;
        let full_text = json_val
            .get("text")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
            .to_string();

        let mut words = Vec::new();
        if let Some(arr) = json_val.get("words").and_then(Value::as_array) {
            for w in arr {
                let text = w
                    .get("word")
                    .or_else(|| w.get("text"))
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .trim();
                if text.is_empty() {
                    continue;
                }
                let s = w.get("start").and_then(Value::as_f64).unwrap_or(0.0);
                let e = w.get("end").and_then(Value::as_f64).unwrap_or(s + 0.15);
                words.push(AiTranscriptWord {
                    word: text.to_string(),
                    start_sec: s,
                    end_sec: e.max(s + 0.05),
                });
            }
        } else if let Some(segs) = json_val.get("segments").and_then(Value::as_array) {
            for seg in segs {
                let seg_text = seg.get("text").and_then(Value::as_str).unwrap_or("").trim();
                let s = seg.get("start").and_then(Value::as_f64).unwrap_or(0.0);
                let e = seg.get("end").and_then(Value::as_f64).unwrap_or(s + 1.0);
                let toks: Vec<&str> = seg_text.split_whitespace().collect();
                if toks.is_empty() {
                    continue;
                }
                let step = ((e - s).max(0.1)) / toks.len() as f64;
                for (i, tok) in toks.iter().enumerate() {
                    let ws = s + i as f64 * step;
                    words.push(AiTranscriptWord {
                        word: (*tok).to_string(),
                        start_sec: ws,
                        end_sec: ws + step,
                    });
                }
            }
        }

        on_progress(AiProgress {
            fraction: 1.0,
            stage: "Transkripsi Whisper selesai".to_string(),
        });

        Ok(AiOutput::Transcript { words, full_text })
    }
}

// ============================================================================
// 3. OpenAI-Compatible Image Generator Provider (/images/generations)
// ============================================================================

pub struct OpenAiImageProvider {
    pub base_url: String,
    pub api_key: String,
    pub model: String,
    pub default_size: String,
    pub custom_headers: Vec<(String, String)>,
}

impl OpenAiImageProvider {
    pub fn new(
        base_url: impl Into<String>,
        api_key: impl Into<String>,
        model: impl Into<String>,
        default_size: impl Into<String>,
    ) -> Self {
        Self {
            base_url: base_url.into(),
            api_key: api_key.into(),
            model: model.into(),
            default_size: default_size.into(),
            custom_headers: Vec::new(),
        }
    }

    pub fn with_headers(mut self, headers: Vec<(String, String)>) -> Self {
        self.custom_headers = headers;
        self
    }
}

impl AiProvider for OpenAiImageProvider {
    fn info(&self) -> AiProviderInfo {
        AiProviderInfo {
            id: "openai_image".to_string(),
            name: "AI Image Generator (OpenAI Compatible)".to_string(),
            description: "Menghasilkan aset gambar PNG/JPG dari prompt teks via /images/generations."
                .to_string(),
            capabilities: vec![AiCapability::TextToImage],
            input_schema: json!({
                "type": "object",
                "properties": {
                    "prompt": { "type": "string" },
                    "size": { "type": "string", "description": "Ukuran mis. '1024x1024', '1024x1792', '1792x1024'" }
                },
                "required": ["prompt"]
            }),
            is_local: false,
        }
    }

    fn execute(
        &self,
        req: &AiRequest,
        cancel: &AtomicBool,
        on_progress: ProgressCallback<'_>,
    ) -> Result<AiOutput, AiError> {
        if self.base_url.trim().is_empty() {
            return Err(AiError::ProviderUnavailable(
                "Base URL Image Generator belum diisi di Pengaturan.".to_string(),
            ));
        }
        if cancel.load(Ordering::Relaxed) {
            return Err(AiError::Cancelled);
        }

        let prompt = req
            .prompt
            .as_deref()
            .or_else(|| req.params.get("prompt").and_then(Value::as_str))
            .unwrap_or("")
            .trim();
        if prompt.is_empty() {
            return Err(AiError::InvalidRequest("Prompt gambar tidak boleh kosong".into()));
        }

        let size = req
            .params
            .get("size")
            .and_then(Value::as_str)
            .filter(|s| !s.trim().is_empty())
            .unwrap_or(self.default_size.as_str());

        let url = format!("{}/images/generations", self.base_url.trim_end_matches('/'));
        let mut headers: Vec<(&str, String)> = Vec::new();
        if !self.api_key.trim().is_empty() {
            headers.push(("Authorization", format!("Bearer {}", self.api_key.trim())));
        }
        for (k, v) in &self.custom_headers {
            if !k.trim().is_empty() && !v.trim().is_empty() {
                headers.push((k.trim(), v.trim().to_string()));
            }
        }

        let body = json!({
            "model": self.model.trim(),
            "prompt": prompt,
            "n": 1,
            "size": size,
            "response_format": "b64_json",
        });

        on_progress(AiProgress {
            fraction: 0.3,
            stage: format!("Menghasilkan gambar AI ({})...", self.model),
        });

        let resp = curl_json_request("POST", &url, &headers, Some(&body), 180)?;
        let first = resp
            .get("data")
            .and_then(Value::as_array)
            .and_then(|arr| arr.first())
            .ok_or_else(|| {
                AiError::ExecutionFailed("Respon Image Generator tidak memiliki array data".into())
            })?;

        let bytes = if let Some(b64) = first.get("b64_json").and_then(Value::as_str) {
            decode_base64(b64)?
        } else if let Some(img_url) = first.get("url").and_then(Value::as_str) {
            on_progress(AiProgress {
                fraction: 0.75,
                stage: "Mengunduh hasil gambar...".to_string(),
            });
            curl_download_bytes(img_url, 120)?
        } else {
            return Err(AiError::ExecutionFailed(
                "Respon Image Generator tidak berisi b64_json maupun url".into(),
            ));
        };

        on_progress(AiProgress {
            fraction: 1.0,
            stage: "Gambar AI siap digunakan".to_string(),
        });

        let short_id = &uuid::Uuid::new_v4().to_string()[..8];
        Ok(AiOutput::MediaAsset {
            kind: rona_core::AssetKind::Image,
            filename: format!("rona_ai_{short_id}.png"),
            bytes,
            metadata: json!({
                "prompt": prompt,
                "model": self.model,
                "size": size,
            }),
        })
    }
}

// ============================================================================
// 4. OpenAI-Compatible LLM Client (Rona Assistant Tool-Calling Agent)
// ============================================================================

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LlmToolCall {
    pub id: String,
    pub name: String,
    pub arguments: Value,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LlmMessage {
    pub role: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub content: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tool_call_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tool_calls: Option<Vec<Value>>,
}

impl LlmMessage {
    pub fn system(content: impl Into<String>) -> Self {
        Self {
            role: "system".to_string(),
            content: Some(content.into()),
            tool_call_id: None,
            tool_calls: None,
        }
    }

    pub fn user(content: impl Into<String>) -> Self {
        Self {
            role: "user".to_string(),
            content: Some(content.into()),
            tool_call_id: None,
            tool_calls: None,
        }
    }

    pub fn assistant(content: Option<String>, tool_calls: Option<Vec<Value>>) -> Self {
        Self {
            role: "assistant".to_string(),
            content,
            tool_call_id: None,
            tool_calls,
        }
    }

    pub fn tool_result(tool_call_id: impl Into<String>, content: impl Into<String>) -> Self {
        Self {
            role: "tool".to_string(),
            content: Some(content.into()),
            tool_call_id: Some(tool_call_id.into()),
            tool_calls: None,
        }
    }
}

#[derive(Debug, Clone)]
pub struct LlmTurnResponse {
    pub content: Option<String>,
    pub tool_calls: Vec<LlmToolCall>,
    pub raw_tool_calls: Option<Vec<Value>>,
}

#[derive(Debug, Clone)]
pub struct OpenAiCompatLlmClient {
    pub base_url: String,
    pub api_key: String,
    pub model: String,
    pub temperature: f32,
    pub custom_headers: Vec<(String, String)>,
}

impl OpenAiCompatLlmClient {
    pub fn new(
        base_url: impl Into<String>,
        api_key: impl Into<String>,
        model: impl Into<String>,
        temperature: f32,
    ) -> Self {
        Self {
            base_url: base_url.into(),
            api_key: api_key.into(),
            model: model.into(),
            temperature,
            custom_headers: Vec::new(),
        }
    }

    pub fn with_headers(mut self, headers: Vec<(String, String)>) -> Self {
        self.custom_headers = headers;
        self
    }

    pub fn test_connection(&self) -> Result<String, AiError> {
        if self.base_url.trim().is_empty() {
            return Err(AiError::InvalidRequest("Base URL LLM belum diisi.".into()));
        }
        let url = format!("{}/models", self.base_url.trim_end_matches('/'));
        let mut headers: Vec<(&str, String)> = Vec::new();
        if !self.api_key.trim().is_empty() {
            headers.push(("Authorization", format!("Bearer {}", self.api_key.trim())));
        }
        for (k, v) in &self.custom_headers {
            if !k.trim().is_empty() && !v.trim().is_empty() {
                headers.push((k.trim(), v.trim().to_string()));
            }
        }
        match curl_json_request("GET", &url, &headers, None, 20) {
            Ok(val) => {
                let count = val
                    .get("data")
                    .and_then(Value::as_array)
                    .map(|a| a.len())
                    .unwrap_or(0);
                Ok(format!(
                    "Terhubung ke {} ({} model tersedia, target: {})",
                    self.base_url.trim(),
                    count,
                    self.model.trim()
                ))
            }
            Err(_) => {
                // Fallback ke ping ringan /chat/completions jika endpoint tidak menyediakan /models
                let resp = self.chat_with_tools(
                    &[LlmMessage::user("Balas hanya dengan kata: OK")],
                    &[],
                )?;
                let reply = resp.content.unwrap_or_else(|| "OK".to_string());
                Ok(format!("Terhubung ({}): {}", self.model.trim(), reply.trim()))
            }
        }
    }

    pub fn chat_with_tools(
        &self,
        messages: &[LlmMessage],
        tools: &[Value],
    ) -> Result<LlmTurnResponse, AiError> {
        if self.base_url.trim().is_empty() {
            return Err(AiError::ProviderUnavailable(
                "Base URL LLM belum dikonfigurasi di Pengaturan > LLM.".into(),
            ));
        }
        let url = format!("{}/chat/completions", self.base_url.trim_end_matches('/'));
        let mut headers: Vec<(&str, String)> = Vec::new();
        if !self.api_key.trim().is_empty() {
            headers.push(("Authorization", format!("Bearer {}", self.api_key.trim())));
        }
        for (k, v) in &self.custom_headers {
            if !k.trim().is_empty() && !v.trim().is_empty() {
                headers.push((k.trim(), v.trim().to_string()));
            }
        }

        let mut body = json!({
            "model": self.model.trim(),
            "messages": messages,
            "temperature": self.temperature,
        });
        if !tools.is_empty() {
            body["tools"] = Value::Array(tools.to_vec());
            body["tool_choice"] = json!("auto");
        }

        let mut last_err = None;
        let mut resp_opt = None;
        for attempt in 0..3u64 {
            match curl_json_request("POST", &url, &headers, Some(&body), 120) {
                Ok(r) => {
                    resp_opt = Some(r);
                    break;
                }
                Err(e) => {
                    let msg = e.to_string();
                    if (msg.contains("429") || msg.contains("rate_limit") || msg.contains("Rate limit")) && attempt < 2 {
                        std::thread::sleep(std::time::Duration::from_secs(3 * (attempt + 1)));
                        last_err = Some(e);
                        continue;
                    }
                    return Err(e);
                }
            }
        }
        let resp = match resp_opt {
            Some(r) => r,
            None => return Err(last_err.unwrap_or_else(|| AiError::ExecutionFailed("LLM request failed".into()))),
        };
        let msg = resp
            .get("choices")
            .and_then(Value::as_array)
            .and_then(|arr| arr.first())
            .and_then(|c| c.get("message"))
            .ok_or_else(|| {
                AiError::ExecutionFailed("Respon LLM tidak berisi choices[0].message".into())
            })?;

        let content = msg
            .get("content")
            .and_then(Value::as_str)
            .map(str::to_string)
            .filter(|s| !s.trim().is_empty());

        let raw_tool_calls = msg
            .get("tool_calls")
            .and_then(Value::as_array)
            .filter(|a| !a.is_empty())
            .cloned();

        let mut tool_calls = Vec::new();
        if let Some(ref arr) = raw_tool_calls {
            for tc in arr {
                let id = tc
                    .get("id")
                    .and_then(Value::as_str)
                    .unwrap_or("call_0")
                    .to_string();
                let func = tc.get("function").unwrap_or(&Value::Null);
                let name = func
                    .get("name")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string();
                let args_val = match func.get("arguments") {
                    Some(Value::String(s)) => {
                        serde_json::from_str::<Value>(s).unwrap_or_else(|_| json!({}))
                    }
                    Some(v) => v.clone(),
                    None => json!({}),
                };
                if !name.is_empty() {
                    tool_calls.push(LlmToolCall {
                        id,
                        name,
                        arguments: args_val,
                    });
                }
            }
        }

        Ok(LlmTurnResponse {
            content,
            tool_calls,
            raw_tool_calls,
        })
    }
}


/// Mengambil daftar model dari endpoint `/models` OpenAI-compatible
/// (mendukung format `{ "data": [{ "id": "..." }] }` maupun array JSON langsung).
/// Mem-parse string custom headers (format `Nama-Header: nilai`, satu per baris).
pub fn parse_custom_headers(raw: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    for line in raw.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        if let Some((k, v)) = trimmed.split_once(':') {
            let key = k.trim();
            let val = v.trim();
            if !key.is_empty() && !val.is_empty() {
                out.push((key.to_string(), val.to_string()));
            }
        }
    }
    out
}

pub fn fetch_models_list(
    base_url: &str,
    models_url: Option<&str>,
    api_key: &str,
    custom_headers: &[(String, String)],
) -> Result<Vec<String>, AiError> {
    let custom = models_url.map(str::trim).unwrap_or("");
    let url = if !custom.is_empty() {
        custom.to_string()
    } else {
        let base = base_url.trim().trim_end_matches('/');
        if base.is_empty() {
            return Err(AiError::InvalidRequest("Base URL belum diisi.".into()));
        }
        format!("{base}/models")
    };
    let mut headers: Vec<(&str, String)> = Vec::new();
    if !api_key.trim().is_empty() {
        headers.push(("Authorization", format!("Bearer {}", api_key.trim())));
    }
    for (k, v) in custom_headers {
        if !k.trim().is_empty() && !v.trim().is_empty() {
            headers.push((k.trim(), v.trim().to_string()));
        }
    }
    let val = curl_json_request("GET", &url, &headers, None, 20)?;
    let arr = val
        .get("data")
        .and_then(Value::as_array)
        .or_else(|| val.get("models").and_then(Value::as_array))
        .or_else(|| val.as_array())
        .ok_or_else(|| AiError::ExecutionFailed("Format respons /models tidak dikenali.".into()))?;

    let mut out = Vec::new();
    for item in arr {
        if let Some(id) = item.as_str() {
            let t = id.trim();
            if !t.is_empty() && !out.iter().any(|x| x == t) {
                out.push(t.to_string());
            }
        } else if let Some(id) = item
            .get("id")
            .or_else(|| item.get("name"))
            .and_then(Value::as_str)
        {
            let t = id.trim().trim_start_matches("models/");
            if !t.is_empty() && !out.iter().any(|x| x == t) {
                out.push(t.to_string());
            }
        }
    }
    Ok(out)
}

// ============================================================================
// 5. OpenAI-Compatible Speech Provider (/audio/speech)
// ============================================================================

pub struct OpenAiSpeechProvider {
    pub base_url: String,
    pub api_key: String,
    pub model: String,
    pub voice: String,
    pub speed: f32,
    pub custom_headers: Vec<(String, String)>,
}

impl OpenAiSpeechProvider {
    pub fn new(
        base_url: impl Into<String>,
        api_key: impl Into<String>,
        model: impl Into<String>,
        voice: impl Into<String>,
        speed: f32,
    ) -> Self {
        Self {
            base_url: base_url.into(),
            api_key: api_key.into(),
            model: model.into(),
            voice: voice.into(),
            speed,
            custom_headers: Vec::new(),
        }
    }

    pub fn with_headers(mut self, headers: Vec<(String, String)>) -> Self {
        self.custom_headers = headers;
        self
    }
}

impl AiProvider for OpenAiSpeechProvider {
    fn info(&self) -> AiProviderInfo {
        AiProviderInfo {
            id: "openai_speech".to_string(),
            name: "Speech (OpenAI-Compatible)".to_string(),
            description: "Konversi teks ke suara melalui endpoint /audio/speech OpenAI-compatible."
                .to_string(),
            capabilities: vec![AiCapability::TextToSpeech],
            input_schema: json!({
                "type": "object",
                "properties": {
                    "prompt": { "type": "string" },
                    "voice": { "type": "string" },
                    "model": { "type": "string" },
                    "speed": { "type": "number" }
                },
                "required": ["prompt"]
            }),
            is_local: false,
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
        let text = req
            .prompt
            .as_deref()
            .or_else(|| req.params.get("text").and_then(Value::as_str))
            .map(str::trim)
            .filter(|t| !t.is_empty())
            .ok_or_else(|| AiError::InvalidRequest("Teks untuk Speech tidak boleh kosong.".into()))?;

        let model = req
            .params
            .get("model")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|m| !m.is_empty())
            .unwrap_or_else(|| self.model.trim());
        let voice = req
            .params
            .get("voice")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|v| !v.is_empty())
            .unwrap_or_else(|| self.voice.trim());
        let speed = req
            .params
            .get("speed")
            .and_then(Value::as_f64)
            .map(|s| s as f32)
            .unwrap_or(self.speed)
            .clamp(0.25, 4.0);

        on_progress(AiProgress {
            fraction: 0.2,
            stage: "Menghasilkan audio speech...".to_string(),
        });

        let url = format!("{}/audio/speech", self.base_url.trim_end_matches('/'));
        let body = json!({
            "model": if model.is_empty() { "tts-1" } else { model },
            "input": text,
            "voice": if voice.is_empty() { "alloy" } else { voice },
            "response_format": "wav",
            "speed": speed
        });
        let bytes_body = serde_json::to_vec(&body)?;

        let mut cmd = build_curl_cmd();
        cmd.arg("-sS")
            .arg("--max-time")
            .arg("60")
            .arg("-X")
            .arg("POST")
            .arg("-H")
            .arg("Content-Type: application/json");
        if !self.api_key.trim().is_empty() {
            cmd.arg("-H")
                .arg(format!("Authorization: Bearer {}", self.api_key.trim()));
        }
        for (k, v) in &self.custom_headers {
            if !k.trim().is_empty() && !v.trim().is_empty() {
                cmd.arg("-H").arg(format!("{}: {}", k.trim(), v.trim()));
            }
        }
        cmd.arg("--data-binary")
            .arg("@-")
            .arg(&url)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());

        let mut child = cmd.spawn().map_err(|e| {
            AiError::ProviderUnavailable(format!("Gagal menjalankan curl untuk {url}: {e}"))
        })?;
        if let Some(mut stdin) = child.stdin.take() {
            stdin.write_all(&bytes_body)?;
        }
        let output = child.wait_with_output()?;
        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            return Err(AiError::ExecutionFailed(format!(
                "Speech request ke {url} gagal: {}",
                stderr.trim()
            )));
        }
        if output.stdout.is_empty() {
            return Err(AiError::ExecutionFailed(
                "Endpoint speech mengembalikan respons kosong.".into(),
            ));
        }

        on_progress(AiProgress {
            fraction: 1.0,
            stage: "Selesai".to_string(),
        });

        Ok(AiOutput::MediaAsset {
            kind: rona_core::AssetKind::Audio,
            filename: "speech.wav".to_string(),
            bytes: output.stdout,
            metadata: json!({
                "model": model,
                "voice": voice,
                "speed": speed,
            }),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decode_base64_decodes_standard_payload() {
        let decoded = decode_base64("SGVsbG8gUm9uYSE=").expect("valid base64");
        assert_eq!(decoded, b"Hello Rona!");
    }
}
