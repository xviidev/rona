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

const MAX_JSON_RESPONSE_BYTES: u64 = 32 * 1024 * 1024;
const MAX_MEDIA_RESPONSE_BYTES: u64 = 512 * 1024 * 1024;

/// Memastikan URL yang diberikan ke `curl` memakai skema `http://` atau `https://` tanpa karakter kontrol,
/// sehingga mencegah pembacaan berkas lokal (`file://`), SSRF skema asing, atau injeksi flag `-K`/`-o`.
fn validate_curl_http_url(url: &str) -> Result<(), AiError> {
    let trimmed = url.trim();
    if trimmed.is_empty() || trimmed.chars().any(char::is_control) {
        return Err(AiError::InvalidRequest(
            "URL endpoint AI tidak valid atau mengandung karakter kontrol".to_string(),
        ));
    }
    let rest = trimmed
        .strip_prefix("https://")
        .or_else(|| trimmed.strip_prefix("http://"))
        .ok_or_else(|| {
            AiError::InvalidRequest("URL endpoint AI wajib memakai skema http:// atau https://".to_string())
        })?;
    let host = rest.split(['/', '?', '#']).next().unwrap_or("");
    if host.is_empty() {
        return Err(AiError::InvalidRequest(
            "URL endpoint AI tidak memiliki host".to_string(),
        ));
    }
    Ok(())
}

/// Menyamarkan nilai parameter query sensitif (`key`, `api_key`, `token`, `secret`, `auth`)
/// agar tidak pernah bocor ke pesan error atau log aplikasi.
fn redact_url_for_log(url: &str) -> String {
    let Some((base, query_and_frag)) = url.split_once('?') else {
        return url.to_string();
    };
    let (query, frag) = match query_and_frag.split_once('#') {
        Some((q, f)) => (q, Some(f)),
        None => (query_and_frag, None),
    };
    let redacted_pairs: Vec<String> = query
        .split('&')
        .map(|pair| {
            if let Some((k, _v)) = pair.split_once('=') {
                let lk = k.trim().to_ascii_lowercase();
                if matches!(
                    lk.as_str(),
                    "key" | "api_key" | "apikey" | "token" | "access_token" | "secret" | "auth"
                ) {
                    return format!("{k}=[REDACTED]");
                }
            }
            pair.to_string()
        })
        .collect();
    let mut out = format!("{base}?{}", redacted_pairs.join("&"));
    if let Some(f) = frag {
        out.push('#');
        out.push_str(f);
    }
    out
}

/// Menyimpan header HTTP (termasuk `Authorization: Bearer ...`) ke berkas sementara acak (`curl -H @file`)
/// dan menghapusnya otomatis saat keluar dari scope agar API key tidak pernah bocor di `argv` proses OS.
struct TempHeaderFile(PathBuf);

impl TempHeaderFile {
    fn create(headers: &[(String, String)]) -> Result<Option<Self>, AiError> {
        let mut lines = String::new();
        for (k, v) in headers {
            let clean_k: String = k.trim().chars().filter(|c| !c.is_control() && *c != ':').collect();
            let clean_v: String = v.trim().chars().filter(|c| *c != '\r' && *c != '\n' && *c != '\0').collect();
            if !clean_k.is_empty() && !clean_v.is_empty() {
                lines.push_str(&clean_k);
                lines.push_str(": ");
                lines.push_str(&clean_v);
                lines.push('\n');
            }
        }
        if lines.is_empty() {
            return Ok(None);
        }
        let path = std::env::temp_dir().join(format!("rona_hdr_{}.tmp", uuid::Uuid::new_v4()));
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            let mut file = std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .mode(0o600)
                .open(&path)?;
            file.write_all(lines.as_bytes())?;
        }
        #[cfg(not(unix))]
        {
            std::fs::write(&path, lines.as_bytes())?;
        }
        Ok(Some(Self(path)))
    }

    fn arg_value(&self) -> String {
        format!("@{}", self.0.display())
    }
}

impl Drop for TempHeaderFile {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

fn build_curl_cmd() -> Command {
    #[allow(unused_mut)]
    let mut cmd = Command::new("curl");
    cmd.arg("--proto")
        .arg("=http,https")
        .arg("--proto-redir")
        .arg("=http,https")
        .arg("--connect-timeout")
        .arg("15")
        .arg("--max-redirs")
        .arg("5");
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
    validate_curl_http_url(url)?;
    let owned_headers: Vec<(String, String)> = headers
        .iter()
        .map(|(k, v)| ((*k).to_string(), v.clone()))
        .collect();
    let hdr_file = TempHeaderFile::create(&owned_headers)?;

    let mut cmd = build_curl_cmd();
    cmd.arg("-sS")
        .arg("--max-time")
        .arg(timeout_secs.to_string())
        .arg("--max-filesize")
        .arg(MAX_JSON_RESPONSE_BYTES.to_string())
        .arg("-X")
        .arg(method)
        .arg("-w")
        .arg("\n%{http_code}");

    if let Some(ref hf) = hdr_file {
        cmd.arg("-H").arg(hf.arg_value());
    }

    if body_json.is_some() {
        cmd.arg("-H")
            .arg("Content-Type: application/json")
            .arg("--data-binary")
            .arg("@-");
    }

    cmd.arg("--url")
        .arg(url)
        .stdin(if body_json.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    let safe_url = redact_url_for_log(url);
    let mut child = cmd.spawn().map_err(|e| {
        AiError::ProviderUnavailable(format!("Gagal menjalankan curl untuk {safe_url}: {e}"))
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
            "HTTP request ke {safe_url} gagal: {}",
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
    validate_curl_http_url(url)?;
    let owned_headers: Vec<(String, String)> = headers
        .iter()
        .map(|(k, v)| ((*k).to_string(), v.clone()))
        .collect();
    let hdr_file = TempHeaderFile::create(&owned_headers)?;

    let mut cmd = build_curl_cmd();
    cmd.arg("-sS")
        .arg("--max-time")
        .arg(timeout_secs.to_string())
        .arg("--max-filesize")
        .arg(MAX_JSON_RESPONSE_BYTES.to_string())
        .arg("-X")
        .arg("POST")
        .arg("-w")
        .arg("\n%{http_code}");

    if let Some(ref hf) = hdr_file {
        cmd.arg("-H").arg(hf.arg_value());
    }

    cmd.arg("-H")
        .arg("Content-Type: application/octet-stream")
        .arg("--data-binary")
        .arg(format!("@{}", file_path.display()))
        .arg("--url")
        .arg(url)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    let safe_url = redact_url_for_log(url);
    let output = cmd.output().map_err(|e| {
        AiError::ProviderUnavailable(format!("Gagal menjalankan curl upload ke {safe_url}: {e}"))
    })?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(AiError::ExecutionFailed(format!(
            "Upload binary ke {safe_url} gagal: {}",
            stderr.trim()
        )));
    }
    parse_curl_http_json(&output.stdout, url)
}

fn curl_download_bytes(url: &str, timeout_secs: u32) -> Result<Vec<u8>, AiError> {
    validate_curl_http_url(url)?;
    let mut cmd = build_curl_cmd();
    cmd.arg("-sS")
        .arg("-f")
        .arg("-L")
        .arg("--max-time")
        .arg(timeout_secs.to_string())
        .arg("--max-filesize")
        .arg(MAX_MEDIA_RESPONSE_BYTES.to_string())
        .arg("--url")
        .arg(url)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    let safe_url = redact_url_for_log(url);
    let output = cmd.output().map_err(|e| {
        AiError::ProviderUnavailable(format!("Gagal mengunduh media dari {safe_url}: {e}"))
    })?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(AiError::ExecutionFailed(format!(
            "Download dari {safe_url} gagal: {}",
            stderr.trim()
        )));
    }
    Ok(output.stdout)
}

fn parse_curl_http_json(raw_stdout: &[u8], url: &str) -> Result<Value, AiError> {
    let safe_url = redact_url_for_log(url);
    let text = String::from_utf8_lossy(raw_stdout);
    let (body_part, code_part) = match text.rfind('\n') {
        Some(idx) => (&text[..idx], text[idx + 1..].trim()),
        None => ("", text.trim()),
    };
    let status_code: u16 = code_part.parse().unwrap_or(0);
    if !(200..300).contains(&status_code) {
        let snippet: String = body_part.trim().chars().take(360).collect();
        return Err(AiError::ExecutionFailed(format!(
            "HTTP {status_code} dari {safe_url}: {snippet}"
        )));
    }
    serde_json::from_str::<Value>(body_part).map_err(|e| {
        let snippet: String = body_part.trim().chars().take(240).collect();
        AiError::ExecutionFailed(format!("Respon JSON tidak valid dari {safe_url}: {e} ({snippet})"))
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

pub fn merge_json_value(target: &mut Value, extra: &Value) {
    match (target, extra) {
        (Value::Object(t_map), Value::Object(e_map)) => {
            for (k, v) in e_map {
                if let Some(existing) = t_map.get_mut(k) {
                    merge_json_value(existing, v);
                } else {
                    t_map.insert(k.clone(), v.clone());
                }
            }
        }
        (slot, val) => *slot = val.clone(),
    }
}

pub fn parse_extra_json_object(raw: &str) -> Option<Value> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    serde_json::from_str::<Value>(trimmed)
        .ok()
        .filter(|v| v.is_object())
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct SttResponseMapping {
    pub words_path: String,
    pub word_field: String,
    pub start_field: String,
    pub end_field: String,
    /// "s" (detik) atau "ms" (milidetik)
    pub time_unit: String,
    pub text_path: String,
    pub segments_path: String,
}

impl Default for SttResponseMapping {
    fn default() -> Self {
        Self {
            words_path: "words".to_string(),
            word_field: "word".to_string(),
            start_field: "start".to_string(),
            end_field: "end".to_string(),
            time_unit: "s".to_string(),
            text_path: "text".to_string(),
            segments_path: "segments".to_string(),
        }
    }
}

impl SttResponseMapping {
    pub fn from_json_str(raw: &str) -> Self {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return Self::default();
        }
        serde_json::from_str::<Self>(trimmed).unwrap_or_default()
    }

    pub fn to_pretty_json(&self) -> String {
        serde_json::to_string_pretty(self).unwrap_or_default()
    }

    pub fn preset_deepgram() -> Self {
        Self {
            words_path: "results.channels.0.alternatives.0.words".to_string(),
            word_field: "punctuated_word".to_string(),
            start_field: "start".to_string(),
            end_field: "end".to_string(),
            time_unit: "s".to_string(),
            text_path: "results.channels.0.alternatives.0.transcript".to_string(),
            segments_path: "results.utterances".to_string(),
        }
    }

    pub fn preset_assemblyai() -> Self {
        Self {
            words_path: "words".to_string(),
            word_field: "text".to_string(),
            start_field: "start".to_string(),
            end_field: "end".to_string(),
            time_unit: "ms".to_string(),
            text_path: "text".to_string(),
            segments_path: "utterances".to_string(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct HttpKeyValue {
    pub enabled: bool,
    pub key: String,
    pub value: String,
}

impl Default for HttpKeyValue {
    fn default() -> Self {
        Self {
            enabled: true,
            key: String::new(),
            value: String::new(),
        }
    }
}

impl HttpKeyValue {
    pub fn new(key: impl Into<String>, value: impl Into<String>) -> Self {
        Self {
            enabled: true,
            key: key.into(),
            value: value.into(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum HttpBodyMode {
    #[default]
    Json,
    Multipart,
    Binary,
    None,
}

impl HttpBodyMode {
    pub fn label(&self) -> &'static str {
        match self {
            Self::Multipart => "Multipart Form",
            Self::Binary => "Binary / Raw",
            Self::Json => "JSON",
            Self::None => "None",
        }
    }
}

/// Tahap 1 opsional: unggah file mentah sebelum request utama (mis. AssemblyAI `/upload`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct HttpPreUploadSpec {
    pub enabled: bool,
    pub method: String,
    pub endpoint_path: String,
    pub query_params: Vec<HttpKeyValue>,
    pub headers: Vec<HttpKeyValue>,
    pub body_mode: HttpBodyMode,
    pub multipart_fields: Vec<HttpKeyValue>,
    pub raw_body: String,
    pub body_json: String,
    /// Mapping JSON `{ "nama_variabel": "dot.path.di.respons" }`, mis. `{ "upload_url": "upload_url" }`.
    pub response_mapping: String,
    // Legacy fallback
    #[serde(default, skip_serializing)]
    pub extract_path: String,
    #[serde(default, skip_serializing)]
    pub extract_var: String,
}

impl Default for HttpPreUploadSpec {
    fn default() -> Self {
        Self {
            enabled: false,
            method: "POST".to_string(),
            endpoint_path: "/upload".to_string(),
            query_params: Vec::new(),
            headers: Vec::new(),
            body_mode: HttpBodyMode::Binary,
            multipart_fields: Vec::new(),
            raw_body: "{{audio}}".to_string(),
            body_json: String::new(),
            response_mapping: "{\n  \"upload_url\": \"upload_url\"\n}".to_string(),
            extract_path: String::new(),
            extract_var: String::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct PollingResponseMapping {
    pub job_id_path: String,
    pub status_path: String,
    pub done_value: String,
    pub error_value: String,
    pub error_path: String,
    pub interval_ms: u64,
    pub max_attempts: u32,
}

impl Default for PollingResponseMapping {
    fn default() -> Self {
        Self {
            job_id_path: "id".to_string(),
            status_path: "status".to_string(),
            done_value: "completed".to_string(),
            error_value: "error".to_string(),
            error_path: "error".to_string(),
            interval_ms: 1500,
            max_attempts: 180,
        }
    }
}

impl PollingResponseMapping {
    pub fn from_json_str(raw: &str) -> Self {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return Self::default();
        }
        serde_json::from_str::<Self>(trimmed).unwrap_or_default()
    }

    pub fn to_pretty_json(&self) -> String {
        serde_json::to_string_pretty(self).unwrap_or_default()
    }
}

/// Tahap 3 opsional: polling asinkron sampai status selesai (mis. AssemblyAI, Replicate, Veo).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct HttpPollingSpec {
    pub enabled: bool,
    pub method: String,
    pub endpoint_path: String,
    pub query_params: Vec<HttpKeyValue>,
    pub headers: Vec<HttpKeyValue>,
    pub body_mode: HttpBodyMode,
    pub multipart_fields: Vec<HttpKeyValue>,
    pub raw_body: String,
    pub body_json: String,
    /// Mapping JSON `PollingResponseMapping` (job_id_path, status_path, done_value, error_value, interval_ms).
    pub response_mapping: String,
}

impl Default for HttpPollingSpec {
    fn default() -> Self {
        Self {
            enabled: false,
            method: "GET".to_string(),
            endpoint_path: "/transcript/{{job_id}}".to_string(),
            query_params: Vec::new(),
            headers: Vec::new(),
            body_mode: HttpBodyMode::None,
            multipart_fields: Vec::new(),
            raw_body: String::new(),
            body_json: String::new(),
            response_mapping: PollingResponseMapping::default().to_pretty_json(),
        }
    }
}

/// Spesifikasi transport HTTP deklaratif terpadu untuk semua kapabilitas AI
/// (Chat, Transcriber, Speech, Gambar) — mendukung variabel `{{...}}`, pre-upload, dan polling.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct HttpEndpointSpec {
    pub method: String,
    pub endpoint_path: String,
    pub query_params: Vec<HttpKeyValue>,
    pub headers: Vec<HttpKeyValue>,
    pub body_mode: HttpBodyMode,
    pub multipart_fields: Vec<HttpKeyValue>,
    pub raw_body: String,
    pub body_json: String,
    pub response_mapping: String,
    pub pre_upload: HttpPreUploadSpec,
    pub polling: HttpPollingSpec,
    // Legacy field agar settings lama tetap ter-deserialize tanpa error
    #[serde(default, skip_serializing)]
    pub file_field: String,
}

impl Default for HttpEndpointSpec {
    fn default() -> Self {
        Self {
            method: "POST".to_string(),
            endpoint_path: String::new(),
            query_params: Vec::new(),
            headers: Vec::new(),
            body_mode: HttpBodyMode::Json,
            multipart_fields: Vec::new(),
            raw_body: String::new(),
            body_json: String::new(),
            response_mapping: String::new(),
            pre_upload: HttpPreUploadSpec::default(),
            polling: HttpPollingSpec::default(),
            file_field: String::new(),
        }
    }
}

impl HttpEndpointSpec {
    pub fn default_chat() -> Self {
        Self {
            method: "POST".to_string(),
            endpoint_path: "/chat/completions".to_string(),
            query_params: Vec::new(),
            headers: Vec::new(),
            body_mode: HttpBodyMode::Json,
            multipart_fields: Vec::new(),
            raw_body: String::new(),
            body_json: "{\n  \"model\": \"{{model}}\",\n  \"messages\": \"{{messages}}\",\n  \"tools\": \"{{tools}}\",\n  \"tool_choice\": \"{{tool_choice}}\",\n  \"temperature\": 0.25\n}".to_string(),
            response_mapping: LlmResponseMapping::default().to_pretty_json(),
            pre_upload: HttpPreUploadSpec::default(),
            polling: HttpPollingSpec::default(),
            file_field: String::new(),
        }
    }

    pub fn default_stt_whisper() -> Self {
        Self {
            method: "POST".to_string(),
            endpoint_path: "/audio/transcriptions".to_string(),
            query_params: Vec::new(),
            headers: Vec::new(),
            body_mode: HttpBodyMode::Multipart,
            multipart_fields: vec![
                HttpKeyValue::new("file", "{{audio}}"),
                HttpKeyValue::new("model", "{{model}}"),
                HttpKeyValue::new("response_format", "verbose_json"),
                HttpKeyValue::new("timestamp_granularities[]", "word"),
                HttpKeyValue::new("language", "{{language}}"),
            ],
            raw_body: "{{audio}}".to_string(),
            body_json: String::new(),
            response_mapping: SttResponseMapping::default().to_pretty_json(),
            pre_upload: HttpPreUploadSpec::default(),
            polling: HttpPollingSpec::default(),
            file_field: String::new(),
        }
    }

    pub fn default_stt_deepgram() -> Self {
        Self {
            method: "POST".to_string(),
            endpoint_path: "/listen".to_string(),
            query_params: vec![
                HttpKeyValue::new("model", "{{model}}"),
                HttpKeyValue::new("smart_format", "true"),
                HttpKeyValue::new("punctuate", "true"),
            ],
            headers: vec![
                HttpKeyValue::new("Authorization", "Token {{api_key}}"),
                HttpKeyValue::new("Content-Type", "{{audio_mime}}"),
            ],
            body_mode: HttpBodyMode::Binary,
            multipart_fields: Vec::new(),
            raw_body: "{{audio}}".to_string(),
            body_json: String::new(),
            response_mapping: SttResponseMapping::preset_deepgram().to_pretty_json(),
            pre_upload: HttpPreUploadSpec::default(),
            polling: HttpPollingSpec::default(),
            file_field: String::new(),
        }
    }

    pub fn default_stt_assemblyai() -> Self {
        Self {
            method: "POST".to_string(),
            endpoint_path: "/transcript".to_string(),
            query_params: Vec::new(),
            headers: vec![HttpKeyValue::new("Authorization", "{{api_key}}")],
            body_mode: HttpBodyMode::Json,
            multipart_fields: Vec::new(),
            raw_body: "{{audio}}".to_string(),
            body_json: "{\n  \"audio_url\": \"{{upload_url}}\",\n  \"language_code\": \"{{language}}\"\n}".to_string(),
            response_mapping: SttResponseMapping::preset_assemblyai().to_pretty_json(),
            pre_upload: HttpPreUploadSpec {
                enabled: true,
                headers: vec![HttpKeyValue::new("Authorization", "{{api_key}}")],
                ..HttpPreUploadSpec::default()
            },
            polling: HttpPollingSpec {
                enabled: true,
                headers: vec![HttpKeyValue::new("Authorization", "{{api_key}}")],
                ..HttpPollingSpec::default()
            },
            file_field: String::new(),
        }
    }

    pub fn default_speech() -> Self {
        Self {
            method: "POST".to_string(),
            endpoint_path: "/audio/speech".to_string(),
            query_params: Vec::new(),
            headers: Vec::new(),
            body_mode: HttpBodyMode::Json,
            multipart_fields: Vec::new(),
            raw_body: String::new(),
            body_json: "{\n  \"model\": \"{{model}}\",\n  \"input\": \"{{input}}\",\n  \"voice\": \"{{voice}}\",\n  \"response_format\": \"wav\",\n  \"speed\": \"{{speed}}\"\n}".to_string(),
            response_mapping: SpeechResponseMapping::default().to_pretty_json(),
            pre_upload: HttpPreUploadSpec::default(),
            polling: HttpPollingSpec::default(),
            file_field: String::new(),
        }
    }

    pub fn default_speech_json() -> Self {
        let mut s = Self::default_speech();
        s.response_mapping = SpeechResponseMapping::preset_json().to_pretty_json();
        s
    }

    pub fn default_image() -> Self {
        Self {
            method: "POST".to_string(),
            endpoint_path: "/images/generations".to_string(),
            query_params: Vec::new(),
            headers: Vec::new(),
            body_mode: HttpBodyMode::Json,
            multipart_fields: Vec::new(),
            raw_body: String::new(),
            body_json: "{\n  \"model\": \"{{model}}\",\n  \"prompt\": \"{{prompt}}\",\n  \"n\": 1,\n  \"size\": \"{{size}}\",\n  \"response_format\": \"b64_json\"\n}".to_string(),
            response_mapping: ImageResponseMapping::default().to_pretty_json(),
            pre_upload: HttpPreUploadSpec::default(),
            polling: HttpPollingSpec::default(),
            file_field: String::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct LlmResponseMapping {
    pub content_path: String,
    pub tool_calls_path: String,
}

impl Default for LlmResponseMapping {
    fn default() -> Self {
        Self {
            content_path: "choices.0.message.content".to_string(),
            tool_calls_path: "choices.0.message.tool_calls".to_string(),
        }
    }
}

impl LlmResponseMapping {
    pub fn from_json_str(raw: &str) -> Self {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return Self::default();
        }
        serde_json::from_str::<Self>(trimmed).unwrap_or_default()
    }

    pub fn to_pretty_json(&self) -> String {
        serde_json::to_string_pretty(self).unwrap_or_default()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ImageResponseMapping {
    pub b64_path: String,
    pub url_path: String,
}

impl Default for ImageResponseMapping {
    fn default() -> Self {
        Self {
            b64_path: "data.0.b64_json".to_string(),
            url_path: "data.0.url".to_string(),
        }
    }
}

impl ImageResponseMapping {
    pub fn from_json_str(raw: &str) -> Self {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return Self::default();
        }
        serde_json::from_str::<Self>(trimmed).unwrap_or_default()
    }

    pub fn to_pretty_json(&self) -> String {
        serde_json::to_string_pretty(self).unwrap_or_default()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SpeechResponseMapping {
    /// "binary" (respons langsung berupa bytes audio) atau "json" (ekstrak dari b64_path / url_path)
    pub mode: String,
    pub b64_path: String,
    pub url_path: String,
}

impl Default for SpeechResponseMapping {
    fn default() -> Self {
        Self {
            mode: "binary".to_string(),
            b64_path: "audio_base64".to_string(),
            url_path: "audio_url".to_string(),
        }
    }
}

impl SpeechResponseMapping {
    pub fn preset_json() -> Self {
        Self {
            mode: "json".to_string(),
            b64_path: "audio_base64".to_string(),
            url_path: "audio_url".to_string(),
        }
    }

    pub fn from_json_str(raw: &str) -> Self {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return Self::default();
        }
        serde_json::from_str::<Self>(trimmed).unwrap_or_default()
    }

    pub fn to_pretty_json(&self) -> String {
        serde_json::to_string_pretty(self).unwrap_or_default()
    }
}

fn json_get_path<'a>(root: &'a Value, path: &str) -> Option<&'a Value> {
    let mut cur = root;
    for part in path.split('.').map(str::trim).filter(|p| !p.is_empty()) {
        if let Ok(idx) = part.parse::<usize>() {
            cur = cur.get(idx)?;
        } else {
            cur = cur.get(part)?;
        }
    }
    Some(cur)
}

pub fn map_stt_json_response(json_val: &Value, mapping: &SttResponseMapping) -> (Vec<AiTranscriptWord>, String) {
    let time_scale = if mapping.time_unit.trim().eq_ignore_ascii_case("ms") {
        0.001
    } else {
        1.0
    };

    let full_text = json_get_path(json_val, &mapping.text_path)
        .and_then(Value::as_str)
        .or_else(|| json_val.get("text").and_then(Value::as_str))
        .unwrap_or("")
        .trim()
        .to_string();

    let mut words = Vec::new();
    let words_arr = json_get_path(json_val, &mapping.words_path)
        .and_then(Value::as_array)
        .or_else(|| json_val.get("words").and_then(Value::as_array));

    if let Some(arr) = words_arr {
        for w in arr {
            let text = w
                .get(&mapping.word_field)
                .or_else(|| w.get("word"))
                .or_else(|| w.get("text"))
                .or_else(|| w.get("punctuated_word"))
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim();
            if text.is_empty() {
                continue;
            }
            let s = w
                .get(&mapping.start_field)
                .or_else(|| w.get("start"))
                .and_then(Value::as_f64)
                .unwrap_or(0.0)
                * time_scale;
            let e = w
                .get(&mapping.end_field)
                .or_else(|| w.get("end"))
                .and_then(Value::as_f64)
                .map(|v| v * time_scale)
                .unwrap_or(s + 0.15);
            words.push(AiTranscriptWord {
                word: text.to_string(),
                start_sec: s,
                end_sec: e.max(s + 0.05),
            });
        }
    } else if let Some(segs) = json_get_path(json_val, &mapping.segments_path)
        .and_then(Value::as_array)
        .or_else(|| json_val.get("segments").and_then(Value::as_array))
    {
        for seg in segs {
            let seg_text = seg.get("text").and_then(Value::as_str).unwrap_or("").trim();
            let s = seg.get("start").and_then(Value::as_f64).unwrap_or(0.0) * time_scale;
            let e = seg
                .get("end")
                .and_then(Value::as_f64)
                .map(|v| v * time_scale)
                .unwrap_or(s + 1.0);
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

    (words, full_text)
}

fn normalize_http_method(method: &str) -> &'static str {
    match method.trim().to_ascii_uppercase().as_str() {
        "GET" => "GET",
        "PUT" => "PUT",
        "PATCH" => "PATCH",
        "DELETE" => "DELETE",
        _ => "POST",
    }
}

fn percent_encode_query(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for b in input.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char);
            }
            b' ' => out.push_str("%20"),
            other => {
                out.push_str(&format!("%{:02X}", other));
            }
        }
    }
    out
}

pub fn resolve_endpoint_url_with_params(
    base_url: &str,
    endpoint_path: &str,
    default_path: &str,
    query_params: &[HttpKeyValue],
) -> String {
    let trimmed = endpoint_path.trim();
    let mut url = if trimmed.starts_with("http://") || trimmed.starts_with("https://") {
        trimmed.to_string()
    } else {
        let path = if trimmed.is_empty() {
            default_path
        } else {
            trimmed
        };
        let normalized = if path.starts_with('/') {
            path.to_string()
        } else {
            format!("/{path}")
        };
        format!("{}{}", base_url.trim_end_matches('/'), normalized)
    };

    let active_params: Vec<String> = query_params
        .iter()
        .filter(|kv| kv.enabled && !kv.key.trim().is_empty())
        .map(|kv| {
            format!(
                "{}={}",
                percent_encode_query(kv.key.trim()),
                percent_encode_query(kv.value.trim())
            )
        })
        .collect();
    if !active_params.is_empty() {
        let sep = if url.contains('?') { '&' } else { '?' };
        url.push(sep);
        url.push_str(&active_params.join("&"));
    }
    url
}

pub fn merge_http_headers(
    base: &[(String, String)],
    overrides: &[HttpKeyValue],
) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = base
        .iter()
        .filter(|(k, v)| !k.trim().is_empty() && !v.trim().is_empty())
        .map(|(k, v)| (k.trim().to_string(), v.trim().to_string()))
        .collect();
    for kv in overrides {
        if !kv.enabled || kv.key.trim().is_empty() {
            continue;
        }
        let k = kv.key.trim().to_string();
        let v = kv.value.trim().to_string();
        if let Some(slot) = out.iter_mut().find(|(ek, _)| ek.eq_ignore_ascii_case(&k)) {
            slot.1 = v;
        } else {
            out.push((k, v));
        }
    }
    out
}

fn has_header_ignore_case(headers: &[(String, String)], name: &str) -> bool {
    headers.iter().any(|(k, _)| k.eq_ignore_ascii_case(name))
}

pub fn encode_base64(input: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
    for chunk in input.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = if chunk.len() > 1 { chunk[1] as u32 } else { 0 };
        let b2 = if chunk.len() > 2 { chunk[2] as u32 } else { 0 };
        let n = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((n >> 18) & 63) as usize] as char);
        out.push(TABLE[((n >> 12) & 63) as usize] as char);
        if chunk.len() > 1 {
            out.push(TABLE[((n >> 6) & 63) as usize] as char);
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(TABLE[(n & 63) as usize] as char);
        } else {
            out.push('=');
        }
    }
    out
}

const OMIT_SENTINEL: &str = "__RONA_OMIT_FIELD__";

#[derive(Debug, Clone, Default)]
pub struct HttpTemplateContext {
    pub strings: std::collections::HashMap<String, String>,
    pub json_values: std::collections::HashMap<String, Value>,
    pub optional_empty: std::collections::HashSet<String>,
    pub audio_path: Option<PathBuf>,
    pub audio_mime: String,
    cached_audio_b64: std::cell::RefCell<Option<String>>,
}

impl HttpTemplateContext {
    pub fn new() -> Self {
        Self {
            audio_mime: "audio/wav".to_string(),
            ..Default::default()
        }
    }

    pub fn set_str(&mut self, key: impl Into<String>, val: impl Into<String>) {
        let k = key.into();
        self.optional_empty.remove(&k);
        self.strings.insert(k, val.into());
    }

    pub fn set_optional_str(&mut self, key: impl Into<String>, val: impl Into<String>) {
        let k = key.into();
        let v = val.into();
        if v.trim().is_empty() {
            self.strings.remove(&k);
            self.optional_empty.insert(k);
        } else {
            self.optional_empty.remove(&k);
            self.strings.insert(k, v);
        }
    }

    pub fn set_json(&mut self, key: impl Into<String>, val: Value) {
        let k = key.into();
        self.optional_empty.remove(&k);
        self.json_values.insert(k, val);
    }

    pub fn set_optional_json(&mut self, key: impl Into<String>, val: Option<Value>) {
        let k = key.into();
        match val {
            Some(v) => {
                self.optional_empty.remove(&k);
                self.json_values.insert(k, v);
            }
            None => {
                self.json_values.remove(&k);
                self.optional_empty.insert(k);
            }
        }
    }

    pub fn set_audio_path(&mut self, path: PathBuf) {
        self.audio_path = Some(path);
        self.set_str("audio_mime", self.audio_mime.clone());
    }

    fn audio_base64(&self) -> Result<String, AiError> {
        if let Some(ref cached) = *self.cached_audio_b64.borrow() {
            return Ok(cached.clone());
        }
        let path = self
            .audio_path
            .as_ref()
            .ok_or_else(|| AiError::InvalidRequest("Variabel {{audio_base64}} membutuhkan input audio.".into()))?;
        let bytes = std::fs::read(path)?;
        let b64 = encode_base64(&bytes);
        *self.cached_audio_b64.borrow_mut() = Some(b64.clone());
        Ok(b64)
    }

    fn resolve_string_var(&self, name: &str) -> Result<Option<String>, AiError> {
        if self.optional_empty.contains(name) {
            return Ok(None);
        }
        match name {
            "audio_base64" => Ok(Some(self.audio_base64()?)),
            "audio_data_uri" => {
                let b64 = self.audio_base64()?;
                Ok(Some(format!("data:{};base64,{}", self.audio_mime, b64)))
            }
            "audio_mime" => Ok(Some(self.audio_mime.clone())),
            "audio" => Ok(Some(self.audio_base64()?)),
            other => {
                if let Some(s) = self.strings.get(other) {
                    Ok(Some(s.clone()))
                } else if let Some(v) = self.json_values.get(other) {
                    match v {
                        Value::String(s) => Ok(Some(s.clone())),
                        other_v => Ok(Some(other_v.to_string())),
                    }
                } else {
                    Ok(None)
                }
            }
        }
    }

    fn resolve_json_var(&self, name: &str) -> Result<Option<Value>, AiError> {
        if self.optional_empty.contains(name) {
            return Ok(None);
        }
        if let Some(v) = self.json_values.get(name) {
            return Ok(Some(v.clone()));
        }
        if let Some(s) = self.resolve_string_var(name)? {
            return Ok(Some(Value::String(s)));
        }
        Ok(None)
    }

    pub fn is_known_var(&self, name: &str) -> bool {
        matches!(name, "audio" | "audio_base64" | "audio_data_uri" | "audio_mime")
            || self.strings.contains_key(name)
            || self.json_values.contains_key(name)
            || self.optional_empty.contains(name)
    }

    /// Render string biasa (URL, Header, Query Param, Multipart field text).
    /// Mengembalikan `None` bila seluruh string adalah satu variabel opsional yang kosong.
    pub fn render_string(&self, template: &str) -> Result<Option<String>, AiError> {
        let trimmed = template.trim();
        if trimmed.starts_with("{{") && trimmed.ends_with("}}") && trimmed.matches("{{").count() == 1 {
            let var_name = trimmed[2..trimmed.len() - 2].trim();
            if self.optional_empty.contains(var_name) {
                return Ok(None);
            }
        }
        let mut out = String::with_capacity(template.len());
        let mut rest = template;
        while let Some(start) = rest.find("{{") {
            out.push_str(&rest[..start]);
            let after = &rest[start + 2..];
            if let Some(end) = after.find("}}") {
                let var_name = after[..end].trim();
                if self.is_known_var(var_name) {
                    if let Some(val) = self.resolve_string_var(var_name)? {
                        out.push_str(&val);
                    }
                } else {
                    out.push_str("{{");
                    out.push_str(&after[..end]);
                    out.push_str("}}");
                }
                rest = &after[end + 2..];
            } else {
                out.push_str(&rest[start..]);
                rest = "";
                break;
            }
        }
        out.push_str(rest);
        Ok(Some(out))
    }

    /// Render template JSON transparan yang mendukung `"{{var}}"` maupun unquoted `{{var}}`.
    /// Field dengan variabel opsional kosong otomatis di-prune agar payload tetap bersih.
    pub fn render_json_template(&self, template: &str) -> Result<Value, AiError> {
        let mut out = String::with_capacity(template.len() + 64);
        let bytes = template.as_bytes();
        let mut i = 0usize;
        let mut in_string = false;

        while i < bytes.len() {
            if !in_string {
                if bytes[i] == b'"' {
                    // Cek apakah seluruh string literal ini persis `"{{var}}"`
                    let mut j = i + 1;
                    while j < bytes.len() {
                        if bytes[j] == b'\\' && j + 1 < bytes.len() {
                            j += 2;
                            continue;
                        }
                        if bytes[j] == b'"' {
                            break;
                        }
                        j += 1;
                    }
                    if j < bytes.len() {
                        let inner = &template[i + 1..j];
                        let t_inner = inner.trim();
                        if t_inner.starts_with("{{")
                            && t_inner.ends_with("}}")
                            && t_inner.matches("{{").count() == 1
                        {
                            let var_name = t_inner[2..t_inner.len() - 2].trim();
                            if self.is_known_var(var_name) {
                                match self.resolve_json_var(var_name)? {
                                    Some(v) => {
                                        out.push_str(&serde_json::to_string(&v)?);
                                    }
                                    None => {
                                        out.push_str(&serde_json::to_string(OMIT_SENTINEL)?);
                                    }
                                }
                                i = j + 1;
                                continue;
                            }
                        }
                    }
                    in_string = true;
                    out.push('"');
                    i += 1;
                    continue;
                }
                if template[i..].starts_with("{{") {
                    if let Some(end_rel) = template[i + 2..].find("}}") {
                        let var_name = template[i + 2..i + 2 + end_rel].trim();
                        if self.is_known_var(var_name) {
                            match self.resolve_json_var(var_name)? {
                                Some(v) => out.push_str(&serde_json::to_string(&v)?),
                                None => out.push_str(&serde_json::to_string(OMIT_SENTINEL)?),
                            }
                            i = i + 2 + end_rel + 2;
                            continue;
                        }
                    }
                }
                let Some(ch) = template[i..].chars().next() else {
                    break;
                };
                out.push(ch);
                i += ch.len_utf8();
            } else {
                if bytes[i] == b'\\' && i + 1 < bytes.len() {
                    out.push(bytes[i] as char);
                    out.push(bytes[i + 1] as char);
                    i += 2;
                    continue;
                }
                if bytes[i] == b'"' {
                    in_string = false;
                    out.push('"');
                    i += 1;
                    continue;
                }
                if template[i..].starts_with("{{") {
                    if let Some(end_rel) = template[i + 2..].find("}}") {
                        let var_name = template[i + 2..i + 2 + end_rel].trim();
                        if self.is_known_var(var_name) {
                            if let Some(val) = self.resolve_string_var(var_name)? {
                                // Escape isi string agar aman di dalam JSON string literal
                                let escaped = serde_json::to_string(&val)?;
                                out.push_str(&escaped[1..escaped.len() - 1]);
                            }
                            i = i + 2 + end_rel + 2;
                            continue;
                        }
                    }
                }
                let Some(ch) = template[i..].chars().next() else {
                    break;
                };
                out.push(ch);
                i += ch.len_utf8();
            }
        }

        let mut val: Value = serde_json::from_str(&out).map_err(|e| {
            AiError::InvalidRequest(format!("Template JSON Body tidak valid setelah substitusi: {e}"))
        })?;
        prune_omitted_json_fields(&mut val);
        Ok(val)
    }
}

fn prune_omitted_json_fields(val: &mut Value) {
    match val {
        Value::Object(map) => {
            map.retain(|_, v| v.as_str() != Some(OMIT_SENTINEL));
            for v in map.values_mut() {
                prune_omitted_json_fields(v);
            }
        }
        Value::Array(arr) => {
            arr.retain(|v| v.as_str() != Some(OMIT_SENTINEL));
            for v in arr.iter_mut() {
                prune_omitted_json_fields(v);
            }
        }
        _ => {}
    }
}

/// Eksekusi satu request HTTP berdasarkan mode body & `HttpTemplateContext`.
#[allow(clippy::too_many_arguments)]
fn execute_single_http_request(
    base_url: &str,
    api_key: &str,
    provider_headers: &[(String, String)],
    method: &str,
    endpoint_path: &str,
    default_path: &str,
    query_params: &[HttpKeyValue],
    override_headers: &[HttpKeyValue],
    body_mode: HttpBodyMode,
    multipart_fields: &[HttpKeyValue],
    raw_body: &str,
    body_json: &str,
    fallback_json: Option<&Value>,
    ctx: &HttpTemplateContext,
    timeout_secs: u64,
    expect_json: bool,
) -> Result<Vec<u8>, AiError> {
    let rendered_path = ctx.render_string(endpoint_path)?.unwrap_or_default();
    let mut rendered_params = Vec::new();
    for kv in query_params {
        if !kv.enabled || kv.key.trim().is_empty() {
            continue;
        }
        if let Some(val) = ctx.render_string(&kv.value)? {
            rendered_params.push(HttpKeyValue::new(kv.key.trim(), val));
        }
    }
    let url = resolve_endpoint_url_with_params(base_url, &rendered_path, default_path, &rendered_params);
    validate_curl_http_url(&url)?;
    let norm_method = normalize_http_method(method);

    let mut rendered_overrides = Vec::new();
    for kv in override_headers {
        if !kv.enabled || kv.key.trim().is_empty() {
            continue;
        }
        if let Some(val) = ctx.render_string(&kv.value)? {
            rendered_overrides.push(HttpKeyValue::new(kv.key.trim(), val));
        }
    }
    let mut merged_headers = merge_http_headers(provider_headers, &rendered_overrides);
    if !api_key.trim().is_empty() && !has_header_ignore_case(&merged_headers, "Authorization") {
        merged_headers.insert(
            0,
            (
                "Authorization".to_string(),
                format!("Bearer {}", api_key.trim()),
            ),
        );
    }
    let hdr_file = TempHeaderFile::create(&merged_headers)?;

    let max_resp_bytes = if expect_json {
        MAX_JSON_RESPONSE_BYTES
    } else {
        MAX_MEDIA_RESPONSE_BYTES
    };
    let mut cmd = build_curl_cmd();
    cmd.arg("-sS")
        .arg("--max-time")
        .arg(timeout_secs.to_string())
        .arg("--max-filesize")
        .arg(max_resp_bytes.to_string())
        .arg("-X")
        .arg(norm_method);
    if expect_json {
        cmd.arg("-w").arg("\n%{http_code}");
    }
    if let Some(ref hf) = hdr_file {
        cmd.arg("-H").arg(hf.arg_value());
    }

    let mut stdin_bytes: Option<Vec<u8>> = None;
    match body_mode {
        HttpBodyMode::Multipart => {
            for kv in multipart_fields {
                if !kv.enabled || kv.key.trim().is_empty() {
                    continue;
                }
                let k = kv.key.trim();
                let v_trim = kv.value.trim();
                if v_trim == "{{audio}}" {
                    if let Some(ref audio_path) = ctx.audio_path {
                        cmd.arg("-F")
                            .arg(format!("{k}=@\"{}\"", audio_path.display()));
                    }
                } else if let Some(rendered) = ctx.render_string(&kv.value)? {
                    // `--form-string` mencegah nilai teks berawalan `@` atau `<` dibaca curl sebagai berkas lokal.
                    cmd.arg("--form-string").arg(format!("{k}={rendered}"));
                }
            }
        }
        HttpBodyMode::Binary => {
            let raw_trim = raw_body.trim();
            if raw_trim.is_empty() || raw_trim == "{{audio}}" {
                if let Some(ref audio_path) = ctx.audio_path {
                    if !has_header_ignore_case(&merged_headers, "Content-Type") {
                        cmd.arg("-H")
                            .arg(format!("Content-Type: {}", ctx.audio_mime));
                    }
                    cmd.arg("--data-binary")
                        .arg(format!("@{}", audio_path.display()));
                }
            } else if let Some(rendered) = ctx.render_string(raw_body)? {
                stdin_bytes = Some(rendered.into_bytes());
                cmd.arg("--data-binary").arg("@-").stdin(Stdio::piped());
            }
        }
        HttpBodyMode::Json => {
            if !has_header_ignore_case(&merged_headers, "Content-Type") {
                cmd.arg("-H").arg("Content-Type: application/json");
            }
            let payload_val = if !body_json.trim().is_empty() {
                ctx.render_json_template(body_json)?
            } else if let Some(fb) = fallback_json {
                fb.clone()
            } else {
                json!({})
            };
            stdin_bytes = Some(serde_json::to_vec(&payload_val)?);
            cmd.arg("--data-binary").arg("@-").stdin(Stdio::piped());
        }
        HttpBodyMode::None => {}
    }

    cmd.arg("--url")
        .arg(&url)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let safe_url = redact_url_for_log(&url);
    let output = if let Some(bytes) = stdin_bytes {
        let mut child = cmd.spawn().map_err(|e| {
            AiError::ProviderUnavailable(format!("Gagal menjalankan curl ke {safe_url}: {e}"))
        })?;
        if let Some(mut stdin) = child.stdin.take() {
            stdin.write_all(&bytes)?;
        }
        child.wait_with_output()?
    } else {
        cmd.output().map_err(|e| {
            AiError::ProviderUnavailable(format!("Gagal menjalankan curl ke {safe_url}: {e}"))
        })?
    };

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(AiError::ExecutionFailed(format!(
            "HTTP request ke {safe_url} gagal: {}",
            stderr.trim()
        )));
    }
    Ok(output.stdout)
}

/// Eksekusi pipeline lengkap `HttpEndpointSpec` (Pre-Upload -> Request Utama -> Async Polling)
/// untuk respons JSON.
#[allow(clippy::too_many_arguments)]
fn execute_http_spec_pipeline_json(
    base_url: &str,
    api_key: &str,
    provider_headers: &[(String, String)],
    spec: &HttpEndpointSpec,
    default_path: &str,
    fallback_json: Option<&Value>,
    ctx: &mut HttpTemplateContext,
    timeout_secs: u64,
    cancel: Option<&AtomicBool>,
    on_progress: Option<ProgressCallback<'_>>,
) -> Result<Value, AiError> {
    // Stage 1: Pre-Upload (opsional)
    if spec.pre_upload.enabled {
        if let Some(cb) = on_progress {
            cb(AiProgress {
                fraction: 0.25,
                stage: "Mengunggah media (pre-upload)...".to_string(),
            });
        }
        let up_stdout = execute_single_http_request(
            base_url,
            api_key,
            provider_headers,
            &spec.pre_upload.method,
            &spec.pre_upload.endpoint_path,
            "/upload",
            &spec.pre_upload.query_params,
            &spec.pre_upload.headers,
            spec.pre_upload.body_mode,
            &spec.pre_upload.multipart_fields,
            &spec.pre_upload.raw_body,
            &spec.pre_upload.body_json,
            None,
            ctx,
            timeout_secs,
            true,
        )?;
        let up_json = parse_curl_http_json(&up_stdout, &spec.pre_upload.endpoint_path)?;
        if let Some(Value::Object(map)) = parse_extra_json_object(&spec.pre_upload.response_mapping) {
            for (var_name, path_val) in map {
                if let Some(path) = path_val.as_str() {
                    if let Some(v) = json_get_path(&up_json, path) {
                        let s = v.as_str().map(str::to_string).unwrap_or_else(|| v.to_string());
                        ctx.set_str(var_name, s);
                    }
                }
            }
        } else if !spec.pre_upload.extract_path.trim().is_empty() {
            if let Some(extracted) = json_get_path(&up_json, &spec.pre_upload.extract_path).and_then(Value::as_str) {
                let var_name = if spec.pre_upload.extract_var.trim().is_empty() {
                    "upload_url"
                } else {
                    spec.pre_upload.extract_var.trim()
                };
                ctx.set_str(var_name, extracted.to_string());
            }
        }
    }

    // Stage 2: Request Utama
    let main_stdout = execute_single_http_request(
        base_url,
        api_key,
        provider_headers,
        &spec.method,
        &spec.endpoint_path,
        default_path,
        &spec.query_params,
        &spec.headers,
        spec.body_mode,
        &spec.multipart_fields,
        &spec.raw_body,
        &spec.body_json,
        fallback_json,
        ctx,
        timeout_secs,
        true,
    )?;
    let main_json = parse_curl_http_json(&main_stdout, &spec.endpoint_path)?;

    // Stage 3: Async Polling (opsional)
    if !spec.polling.enabled {
        return Ok(main_json);
    }

    let poll_map = PollingResponseMapping::from_json_str(&spec.polling.response_mapping);
    let job_id = json_get_path(&main_json, &poll_map.job_id_path)
        .and_then(|v| v.as_str().map(str::to_string).or_else(|| Some(v.to_string())))
        .ok_or_else(|| {
            AiError::ExecutionFailed(format!(
                "Polling gagal menemukan job ID di '{}'",
                poll_map.job_id_path
            ))
        })?;
    ctx.set_str("job_id", job_id);

    let poll_headers = if spec.polling.headers.is_empty() {
        &spec.headers
    } else {
        &spec.polling.headers
    };
    let max_attempts = poll_map.max_attempts.max(1);
    let interval = Duration::from_millis(poll_map.interval_ms.clamp(250, 30_000));
    for attempt in 0..max_attempts {
        if let Some(c) = cancel {
            if c.load(Ordering::Relaxed) {
                return Err(AiError::Cancelled);
            }
        }
        let poll_stdout = execute_single_http_request(
            base_url,
            api_key,
            provider_headers,
            &spec.polling.method,
            &spec.polling.endpoint_path,
            "/transcript/{{job_id}}",
            &spec.polling.query_params,
            poll_headers,
            spec.polling.body_mode,
            &spec.polling.multipart_fields,
            &spec.polling.raw_body,
            &spec.polling.body_json,
            None,
            ctx,
            60,
            true,
        )?;
        let poll_json = parse_curl_http_json(&poll_stdout, &spec.polling.endpoint_path)?;
        let status = json_get_path(&poll_json, &poll_map.status_path)
            .and_then(Value::as_str)
            .unwrap_or("");

        if status.eq_ignore_ascii_case(poll_map.done_value.trim()) {
            return Ok(poll_json);
        }
        if !poll_map.error_value.trim().is_empty()
            && status.eq_ignore_ascii_case(poll_map.error_value.trim())
        {
            let err_msg = json_get_path(&poll_json, &poll_map.error_path)
                .and_then(Value::as_str)
                .unwrap_or("Proses async gagal di server AI");
            return Err(AiError::ExecutionFailed(err_msg.to_string()));
        }
        if let Some(cb) = on_progress {
            let frac = (0.45 + (attempt as f32 / max_attempts as f32) * 0.5).min(0.95);
            cb(AiProgress {
                fraction: frac,
                stage: format!("Menunggu hasil ({status})..."),
            });
        }
        std::thread::sleep(interval);
    }

    Err(AiError::ExecutionFailed(
        "Timeout menunggu hasil async polling.".to_string(),
    ))
}

pub struct OpenAiWhisperProvider {
    pub base_url: String,
    pub api_key: String,
    pub model: String,
    pub default_language: Option<String>,
    pub custom_headers: Vec<(String, String)>,
    pub http_spec: HttpEndpointSpec,
    pub response_mapping: SttResponseMapping,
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
            http_spec: HttpEndpointSpec::default_stt_whisper(),
            response_mapping: SttResponseMapping::default(),
        }
    }

    pub fn with_headers(mut self, headers: Vec<(String, String)>) -> Self {
        self.custom_headers = headers;
        self
    }

    pub fn with_http_spec(mut self, spec: &HttpEndpointSpec) -> Self {
        self.http_spec = spec.clone();
        if !spec.response_mapping.trim().is_empty() {
            self.response_mapping = SttResponseMapping::from_json_str(&spec.response_mapping);
        }
        self
    }
}

impl AiProvider for OpenAiWhisperProvider {
    fn info(&self) -> AiProviderInfo {
        AiProviderInfo {
            id: "openai_whisper".to_string(),
            name: "Transcriber (HTTP Configurable)".to_string(),
            description: "Transkripsi audio ke word-level timestamps via HTTP Endpoint Spec."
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
        let ep_trim = self.http_spec.endpoint_path.trim();
        if self.base_url.trim().is_empty()
            && !ep_trim.starts_with("http://")
            && !ep_trim.starts_with("https://")
        {
            return Err(AiError::ProviderUnavailable(
                "Base URL Transcriber belum diisi di Pengaturan.".to_string(),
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

        let lang = req
            .params
            .get("language")
            .and_then(Value::as_str)
            .map(str::to_string)
            .or_else(|| self.default_language.clone())
            .unwrap_or_default();

        let mut ctx = HttpTemplateContext::new();
        ctx.set_str("api_key", self.api_key.trim());
        ctx.set_optional_str("model", self.model.trim());
        let effective_lang = if lang.trim().eq_ignore_ascii_case("auto") {
            ""
        } else {
            lang.trim()
        };
        ctx.set_optional_str("language", effective_lang);
        ctx.set_audio_path(audio_path);

        on_progress(AiProgress {
            fraction: 0.4,
            stage: format!("Mengirim audio ke Transcriber ({})...", self.model),
        });

        let res = execute_http_spec_pipeline_json(
            &self.base_url,
            &self.api_key,
            &self.custom_headers,
            &self.http_spec,
            "/audio/transcriptions",
            None,
            &mut ctx,
            240,
            Some(cancel),
            Some(on_progress),
        );
        if let Some(tmp) = cleanup_tmp {
            let _ = std::fs::remove_file(tmp);
        }

        let json_val = res?;
        let (words, full_text) = map_stt_json_response(&json_val, &self.response_mapping);

        on_progress(AiProgress {
            fraction: 1.0,
            stage: "Transkripsi selesai".to_string(),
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
    pub http_spec: HttpEndpointSpec,
    pub response_mapping: ImageResponseMapping,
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
            http_spec: HttpEndpointSpec::default_image(),
            response_mapping: ImageResponseMapping::default(),
        }
    }

    pub fn with_headers(mut self, headers: Vec<(String, String)>) -> Self {
        self.custom_headers = headers;
        self
    }

    pub fn with_http_spec(mut self, spec: &HttpEndpointSpec) -> Self {
        self.http_spec = spec.clone();
        if !spec.response_mapping.trim().is_empty() {
            self.response_mapping = ImageResponseMapping::from_json_str(&spec.response_mapping);
        }
        self
    }
}

impl AiProvider for OpenAiImageProvider {
    fn info(&self) -> AiProviderInfo {
        AiProviderInfo {
            id: "openai_image".to_string(),
            name: "AI Image Generator".to_string(),
            description: "Menghasilkan aset gambar PNG/JPG dari prompt teks via HTTP Endpoint Spec."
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
        let ep_trim = self.http_spec.endpoint_path.trim();
        if self.base_url.trim().is_empty()
            && !ep_trim.starts_with("http://")
            && !ep_trim.starts_with("https://")
        {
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

        let mut ctx = HttpTemplateContext::new();
        ctx.set_str("api_key", self.api_key.trim());
        ctx.set_str("model", self.model.trim());
        ctx.set_str("prompt", prompt);
        ctx.set_str("size", size);

        let fallback = json!({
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

        let resp = execute_http_spec_pipeline_json(
            &self.base_url,
            &self.api_key,
            &self.custom_headers,
            &self.http_spec,
            "/images/generations",
            Some(&fallback),
            &mut ctx,
            180,
            Some(cancel),
            Some(on_progress),
        )?;

        let b64_opt = json_get_path(&resp, &self.response_mapping.b64_path)
            .and_then(Value::as_str)
            .or_else(|| json_get_path(&resp, "data.0.b64_json").and_then(Value::as_str));
        let url_opt = json_get_path(&resp, &self.response_mapping.url_path)
            .and_then(Value::as_str)
            .or_else(|| json_get_path(&resp, "data.0.url").and_then(Value::as_str));

        let bytes = if let Some(b64) = b64_opt {
            decode_base64(b64)?
        } else if let Some(img_url) = url_opt {
            on_progress(AiProgress {
                fraction: 0.75,
                stage: "Mengunduh hasil gambar...".to_string(),
            });
            curl_download_bytes(img_url, 120)?
        } else {
            return Err(AiError::ExecutionFailed(format!(
                "Respon Image Generator tidak berisi b64 ({}) maupun url ({})",
                self.response_mapping.b64_path, self.response_mapping.url_path
            )));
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
    pub temperature: Option<f32>,
    pub custom_headers: Vec<(String, String)>,
    pub http_spec: HttpEndpointSpec,
    pub response_mapping: LlmResponseMapping,
}

impl OpenAiCompatLlmClient {
    pub fn new(
        base_url: impl Into<String>,
        api_key: impl Into<String>,
        model: impl Into<String>,
        temperature: Option<f32>,
    ) -> Self {
        Self {
            base_url: base_url.into(),
            api_key: api_key.into(),
            model: model.into(),
            temperature,
            custom_headers: Vec::new(),
            http_spec: HttpEndpointSpec::default_chat(),
            response_mapping: LlmResponseMapping::default(),
        }
    }

    pub fn with_headers(mut self, headers: Vec<(String, String)>) -> Self {
        self.custom_headers = headers;
        self
    }

    pub fn with_http_spec(mut self, spec: &HttpEndpointSpec) -> Self {
        self.http_spec = spec.clone();
        if !spec.response_mapping.trim().is_empty() {
            self.response_mapping = LlmResponseMapping::from_json_str(&spec.response_mapping);
        }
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
        let ep_trim = self.http_spec.endpoint_path.trim();
        if self.base_url.trim().is_empty()
            && !ep_trim.starts_with("http://")
            && !ep_trim.starts_with("https://")
        {
            return Err(AiError::ProviderUnavailable(
                "Base URL LLM belum dikonfigurasi di Pengaturan > AI.".into(),
            ));
        }

        let messages_val = serde_json::to_value(messages)?;
        let mut ctx = HttpTemplateContext::new();
        ctx.set_str("api_key", self.api_key.trim());
        ctx.set_str("model", self.model.trim());
        ctx.set_json("messages", messages_val.clone());
        if tools.is_empty() {
            ctx.set_optional_json("tools", None);
            ctx.set_optional_str("tool_choice", "");
        } else {
            ctx.set_optional_json("tools", Some(Value::Array(tools.to_vec())));
            ctx.set_optional_str("tool_choice", "auto");
        }

        let mut fallback = json!({
            "model": self.model.trim(),
            "messages": messages_val,
        });
        if let Some(temp) = self.temperature {
            fallback["temperature"] = json!(temp);
        }
        if !tools.is_empty() {
            fallback["tools"] = Value::Array(tools.to_vec());
            fallback["tool_choice"] = json!("auto");
        }

        let mut last_err = None;
        let mut resp_opt = None;
        for attempt in 0..3u64 {
            match execute_http_spec_pipeline_json(
                &self.base_url,
                &self.api_key,
                &self.custom_headers,
                &self.http_spec,
                "/chat/completions",
                Some(&fallback),
                &mut ctx,
                120,
                None,
                None,
            ) {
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

        let content_val = json_get_path(&resp, &self.response_mapping.content_path)
            .or_else(|| json_get_path(&resp, "choices.0.message.content"));
        let content = match content_val {
            Some(Value::String(s)) if !s.trim().is_empty() => Some(s.clone()),
            Some(Value::Array(parts)) => {
                let joined: String = parts
                    .iter()
                    .filter_map(|p| p.get("text").and_then(Value::as_str).or_else(|| p.as_str()))
                    .collect::<Vec<_>>()
                    .join("");
                if joined.trim().is_empty() {
                    None
                } else {
                    Some(joined)
                }
            }
            _ => None,
        };

        let raw_tool_calls = json_get_path(&resp, &self.response_mapping.tool_calls_path)
            .or_else(|| json_get_path(&resp, "choices.0.message.tool_calls"))
            .and_then(Value::as_array)
            .filter(|a| !a.is_empty())
            .cloned();

        if content.is_none() && raw_tool_calls.is_none() {
            return Err(AiError::ExecutionFailed(format!(
                "Respon LLM tidak berisi teks ({}) maupun tool_calls ({})",
                self.response_mapping.content_path, self.response_mapping.tool_calls_path
            )));
        }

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
    pub http_spec: HttpEndpointSpec,
    pub response_mapping: SpeechResponseMapping,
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
            http_spec: HttpEndpointSpec::default_speech(),
            response_mapping: SpeechResponseMapping::default(),
        }
    }

    pub fn with_headers(mut self, headers: Vec<(String, String)>) -> Self {
        self.custom_headers = headers;
        self
    }

    pub fn with_http_spec(mut self, spec: &HttpEndpointSpec) -> Self {
        self.http_spec = spec.clone();
        if !spec.response_mapping.trim().is_empty() {
            self.response_mapping = SpeechResponseMapping::from_json_str(&spec.response_mapping);
        }
        self
    }
}

impl AiProvider for OpenAiSpeechProvider {
    fn info(&self) -> AiProviderInfo {
        AiProviderInfo {
            id: "openai_speech".to_string(),
            name: "Speech (HTTP Configurable)".to_string(),
            description: "Konversi teks ke suara melalui HTTP Endpoint Spec."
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

        let eff_model = if model.is_empty() { "tts-1" } else { model };
        let eff_voice = if voice.is_empty() { "alloy" } else { voice };

        let mut ctx = HttpTemplateContext::new();
        ctx.set_str("api_key", self.api_key.trim());
        ctx.set_str("model", eff_model);
        ctx.set_str("input", text);
        ctx.set_str("voice", eff_voice);
        ctx.set_json("speed", json!(speed));

        let fallback = json!({
            "model": eff_model,
            "input": text,
            "voice": eff_voice,
            "response_format": "wav",
            "speed": speed
        });

        on_progress(AiProgress {
            fraction: 0.2,
            stage: "Menghasilkan audio speech...".to_string(),
        });

        let audio_bytes = if self.response_mapping.mode.trim().eq_ignore_ascii_case("json")
            || self.http_spec.polling.enabled
        {
            let resp = execute_http_spec_pipeline_json(
                &self.base_url,
                &self.api_key,
                &self.custom_headers,
                &self.http_spec,
                "/audio/speech",
                Some(&fallback),
                &mut ctx,
                90,
                Some(cancel),
                Some(on_progress),
            )?;
            if let Some(b64) = json_get_path(&resp, &self.response_mapping.b64_path).and_then(Value::as_str) {
                decode_base64(b64)?
            } else if let Some(audio_url) = json_get_path(&resp, &self.response_mapping.url_path).and_then(Value::as_str) {
                curl_download_bytes(audio_url, 90)?
            } else {
                return Err(AiError::ExecutionFailed(format!(
                    "Respon Speech JSON tidak berisi b64 ({}) maupun url ({})",
                    self.response_mapping.b64_path, self.response_mapping.url_path
                )));
            }
        } else {
            let stdout = execute_single_http_request(
                &self.base_url,
                &self.api_key,
                &self.custom_headers,
                &self.http_spec.method,
                &self.http_spec.endpoint_path,
                "/audio/speech",
                &self.http_spec.query_params,
                &self.http_spec.headers,
                self.http_spec.body_mode,
                &self.http_spec.multipart_fields,
                &self.http_spec.raw_body,
                &self.http_spec.body_json,
                Some(&fallback),
                &ctx,
                60,
                false,
            )?;
            if stdout.is_empty() {
                return Err(AiError::ExecutionFailed(
                    "Endpoint speech mengembalikan respons kosong.".into(),
                ));
            }
            stdout
        };

        on_progress(AiProgress {
            fraction: 1.0,
            stage: "Selesai".to_string(),
        });

        Ok(AiOutput::MediaAsset {
            kind: rona_core::AssetKind::Audio,
            filename: "speech.wav".to_string(),
            bytes: audio_bytes,
            metadata: json!({
                "model": eff_model,
                "voice": eff_voice,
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

    #[test]
    fn http_endpoint_spec_url_query_and_header_merge() {
        let params = vec![
            HttpKeyValue::new("model", "nova-2"),
            HttpKeyValue {
                enabled: false,
                key: "disabled".to_string(),
                value: "1".to_string(),
            },
            HttpKeyValue::new("smart format", "true"),
        ];
        let url = resolve_endpoint_url_with_params(
            "https://api.deepgram.com/v1/",
            "/listen",
            "/audio/transcriptions",
            &params,
        );
        assert_eq!(
            url,
            "https://api.deepgram.com/v1/listen?model=nova-2&smart%20format=true"
        );

        let base = vec![
            ("Authorization".to_string(), "Bearer old".to_string()),
            ("X-App".to_string(), "Rona".to_string()),
        ];
        let overrides = vec![
            HttpKeyValue::new("authorization", "Token dg_123"),
            HttpKeyValue::new("Content-Type", "audio/wav"),
        ];
        let merged = merge_http_headers(&base, &overrides);
        assert_eq!(merged.len(), 3);
        assert_eq!(merged[0].1, "Token dg_123");
        assert_eq!(merged[2], ("Content-Type".to_string(), "audio/wav".to_string()));
    }

    #[test]
    fn capability_response_mappings_roundtrip() {
        let llm = LlmResponseMapping::from_json_str(&HttpEndpointSpec::default_chat().response_mapping);
        assert_eq!(llm.content_path, "choices.0.message.content");
        assert_eq!(llm.tool_calls_path, "choices.0.message.tool_calls");

        let img = ImageResponseMapping::from_json_str(&HttpEndpointSpec::default_image().response_mapping);
        assert_eq!(img.b64_path, "data.0.b64_json");
        assert_eq!(img.url_path, "data.0.url");

        let sp = SpeechResponseMapping::from_json_str(&HttpEndpointSpec::default_speech_json().response_mapping);
        assert_eq!(sp.mode, "json");
        assert_eq!(sp.b64_path, "audio_base64");
    }

    #[test]
    fn template_context_renders_json_and_prunes_empty_optionals() {
        let mut ctx = HttpTemplateContext::new();
        ctx.set_str("model", "gpt-4o");
        ctx.set_json("messages", json!([{"role": "user", "content": "hi"}]));
        ctx.set_optional_json("tools", None);
        ctx.set_optional_str("tool_choice", "");

        let spec = HttpEndpointSpec::default_chat();
        let rendered = ctx.render_json_template(&spec.body_json).expect("valid json");
        assert_eq!(rendered["model"], "gpt-4o");
        assert!(rendered["messages"].is_array());
        assert!(rendered.get("tools").is_none());
        assert!(rendered.get("tool_choice").is_none());
        assert_eq!(rendered["temperature"], 0.25);

        assert_eq!(encode_base64(b"Hello Rona!"), "SGVsbG8gUm9uYSE=");
    }

    #[test]
    fn assemblyai_preset_configures_pre_upload_and_polling() {
        let spec = HttpEndpointSpec::default_stt_assemblyai();
        assert!(spec.pre_upload.enabled);
        assert_eq!(spec.pre_upload.endpoint_path, "/upload");
        assert_eq!(spec.pre_upload.raw_body, "{{audio}}");
        assert!(spec.polling.enabled);
        assert_eq!(spec.polling.endpoint_path, "/transcript/{{job_id}}");
        let pm = PollingResponseMapping::from_json_str(&spec.polling.response_mapping);
        assert_eq!(pm.done_value, "completed");
    }

    #[test]
    fn http_url_validator_and_temp_header_file_protect_credentials_and_schemes() {
        assert!(validate_curl_http_url("https://api.openai.com/v1/chat/completions").is_ok());
        assert!(validate_curl_http_url("http://127.0.0.1:11434/v1/models").is_ok());
        assert!(validate_curl_http_url("file:///C:/Windows/win.ini").is_err());
        assert!(validate_curl_http_url("-K /tmp/evil").is_err());
        assert!(validate_curl_http_url("https://example.com/\r\nX-Injected: 1").is_err());

        let saved_path;
        {
            let hf = TempHeaderFile::create(&[(
                "Authorization".to_string(),
                "Bearer sk-secret\r\nX-Evil: 1".to_string(),
            )])
            .unwrap()
            .unwrap();
            saved_path = hf.0.clone();
            assert!(saved_path.exists());
            let content = std::fs::read_to_string(&saved_path).unwrap();
            assert!(!content.contains('\r'));
            assert_eq!(content.lines().count(), 1);
            assert!(hf.arg_value().starts_with('@'));
        }
        assert!(!saved_path.exists(), "TempHeaderFile must remove file on Drop");

        assert_eq!(
            redact_url_for_log("https://api.example.com/v1/gen?model=fast&api_key=sk-12345&token=abc#frag"),
            "https://api.example.com/v1/gen?model=fast&api_key=[REDACTED]&token=[REDACTED]#frag"
        );
        assert_eq!(
            redact_url_for_log("https://api.example.com/v1/models"),
            "https://api.example.com/v1/models"
        );
    }
}
