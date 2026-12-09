use crate::audio_extract::extract_audio_to_wav_16k_mono;
use crate::{
    AiCapability, AiError, AiMediaInput, AiOutput, AiProgress, AiProvider, AiProviderInfo,
    AiRequest, AiTranscriptWord, ProgressCallback,
};
use rona_core::AssetKind;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use uuid::Uuid;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OnnxExecutionProvider {
    Auto,
    Cpu,
    DirectMl,
}

impl Default for OnnxExecutionProvider {
    fn default() -> Self {
        Self::Auto
    }
}

impl OnnxExecutionProvider {
    pub fn label(self) -> &'static str {
        match self {
            Self::Auto => "Otomatis",
            Self::Cpu => "CPU",
            Self::DirectMl => "DirectML (GPU)",
        }
    }

    pub fn sherpa_provider_arg(self) -> &'static str {
        match self {
            Self::Auto => {
                if cfg!(target_os = "windows") {
                    "directml"
                } else {
                    "cpu"
                }
            }
            Self::Cpu => "cpu",
            Self::DirectMl => "directml",
        }
    }
}

/// Memindai file `.onnx` atau subdirektori model di path yang diberikan.
pub fn scan_onnx_models(path: &Path) -> Vec<String> {
    let mut out = Vec::new();
    if path.is_file() {
        if path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("onnx"))
        {
            if let Some(name) = path.file_name().and_then(|n| n.to_str()) {
                out.push(name.to_string());
            }
        }
        return out;
    }
    let Ok(entries) = std::fs::read_dir(path) else {
        return out;
    };
    for entry in entries.flatten() {
        let p = entry.path();
        if p.is_file()
            && p.extension()
                .and_then(|e| e.to_str())
                .is_some_and(|e| e.eq_ignore_ascii_case("onnx"))
        {
            if let Some(name) = p.file_name().and_then(|n| n.to_str()) {
                if !out.iter().any(|x| x == name) {
                    out.push(name.to_string());
                }
            }
        } else if p.is_dir() {
            let has_onnx = std::fs::read_dir(&p).ok().is_some_and(|mut sub| {
                sub.any(|e| {
                    e.ok().is_some_and(|f| {
                        f.path()
                            .extension()
                            .and_then(|ext| ext.to_str())
                            .is_some_and(|ext| ext.eq_ignore_ascii_case("onnx"))
                    })
                })
            });
            if has_onnx {
                if let Some(name) = p.file_name().and_then(|n| n.to_str()) {
                    if !out.iter().any(|x| x == name) {
                        out.push(name.to_string());
                    }
                }
            }
        }
    }
    out.sort();
    out
}

fn find_onnx_file_by_hint(dir: &Path, hints: &[&str]) -> Option<PathBuf> {
    let entries = std::fs::read_dir(dir).ok()?;
    let mut candidates = Vec::new();
    for entry in entries.flatten() {
        let p = entry.path();
        if p.is_file()
            && p.extension()
                .and_then(|e| e.to_str())
                .is_some_and(|e| e.eq_ignore_ascii_case("onnx"))
        {
            candidates.push(p);
        }
    }
    for hint in hints {
        if let Some(found) = candidates.iter().find(|p| {
            p.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.to_ascii_lowercase().contains(hint))
        }) {
            return Some(found.clone());
        }
    }
    None
}

fn resolve_runner_binary(custom_runner: Option<&Path>, default_names: &[&str]) -> PathBuf {
    if let Some(p) = custom_runner {
        if !p.as_os_str().is_empty() {
            return p.to_path_buf();
        }
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            for name in default_names {
                let candidate = dir.join(name);
                if candidate.is_file() {
                    return candidate;
                }
                let bin_candidate = dir.join("bin").join(name);
                if bin_candidate.is_file() {
                    return bin_candidate;
                }
            }
        }
    }
    PathBuf::from(default_names[0])
}

/// Provider Transcriber lokal berbasis file/folder model ONNX.
pub struct OnnxTranscriberProvider {
    pub model_dir: PathBuf,
    pub model_name: String,
    pub language: Option<String>,
    pub execution_provider: OnnxExecutionProvider,
    pub runner_path: Option<PathBuf>,
}

impl OnnxTranscriberProvider {
    pub fn new(
        model_dir: impl Into<PathBuf>,
        model_name: impl Into<String>,
        language: Option<String>,
        execution_provider: OnnxExecutionProvider,
        runner_path: Option<PathBuf>,
    ) -> Self {
        Self {
            model_dir: model_dir.into(),
            model_name: model_name.into(),
            language,
            execution_provider,
            runner_path,
        }
    }

    fn resolve_model_root(&self) -> PathBuf {
        let sub = self.model_dir.join(self.model_name.trim());
        if sub.is_dir() {
            sub
        } else if self.model_dir.is_file() {
            self.model_dir
                .parent()
                .map(Path::to_path_buf)
                .unwrap_or_else(|| self.model_dir.clone())
        } else {
            self.model_dir.clone()
        }
    }
}

impl AiProvider for OnnxTranscriberProvider {
    fn info(&self) -> AiProviderInfo {
        AiProviderInfo {
            id: "onnx_transcriber".to_string(),
            name: "ONNX Transcriber (Lokal)".to_string(),
            description: "Transkripsi audio lokal menggunakan model ONNX.".to_string(),
            capabilities: vec![AiCapability::SpeechToText],
            is_local: true,
            input_schema: serde_json::json!({
                "type": "object",
                "properties": {
                    "language": { "type": "string", "description": "Kode bahasa (opsional)" }
                }
            }),
        }
    }

    fn execute(
        &self,
        req: &AiRequest,
        cancel_flag: &AtomicBool,
        on_progress: ProgressCallback<'_>,
    ) -> Result<AiOutput, AiError> {
        if cancel_flag.load(Ordering::Relaxed) {
            return Err(AiError::Cancelled);
        }
        let media_path = req
            .inputs
            .iter()
            .find_map(|inp| match inp {
                AiMediaInput::FilePath(p) => Some(p.clone()),
                _ => None,
            })
            .or_else(|| {
                req.params
                    .get("audio_path")
                    .and_then(|v| v.as_str())
                    .map(PathBuf::from)
            })
            .ok_or_else(|| AiError::InvalidRequest("Path file audio/video tidak ditemukan.".into()))?;

        let root = self.resolve_model_root();
        if !root.exists() {
            return Err(AiError::ProviderUnavailable(format!(
                "Folder model ONNX tidak ditemukan: {}",
                root.display()
            )));
        }

        on_progress(AiProgress {
            fraction: 0.15,
            stage: "Menyiapkan audio 16kHz untuk ONNX Transcriber...".to_string(),
        });

        let temp_dir = std::env::temp_dir().join(format!("rona_onnx_stt_{}", Uuid::new_v4()));
        std::fs::create_dir_all(&temp_dir)?;
        let wav_path = temp_dir.join("input_16k.wav");
        extract_audio_to_wav_16k_mono(&media_path, &wav_path)?;

        if cancel_flag.load(Ordering::Relaxed) {
            let _ = std::fs::remove_dir_all(&temp_dir);
            return Err(AiError::Cancelled);
        }

        let runner = resolve_runner_binary(
            self.runner_path.as_deref(),
            if cfg!(target_os = "windows") {
                &["sherpa-onnx-offline.exe", "sherpa-onnx-offline"]
            } else {
                &["sherpa-onnx-offline"]
            },
        );

        let tokens = root.join("tokens.txt");
        let mut cmd = Command::new(&runner);
        cmd.arg(format!(
            "--provider={}",
            self.execution_provider.sherpa_provider_arg()
        ));
        if tokens.is_file() {
            cmd.arg(format!("--tokens={}", tokens.display()));
        }

        // Deteksi arsitektur model di folder ONNX (Whisper / Moonshine / Transducer / Paraformer)
        if let (Some(enc), Some(dec)) = (
            find_onnx_file_by_hint(&root, &["encoder"]),
            find_onnx_file_by_hint(&root, &["decoder"]),
        ) {
            let lower_name = self.model_name.to_ascii_lowercase();
            if lower_name.contains("moonshine") {
                if let Some(prep) = find_onnx_file_by_hint(&root, &["preprocess"]) {
                    cmd.arg(format!("--moonshine-preprocessor={}", prep.display()));
                }
                cmd.arg(format!("--moonshine-encoder={}", enc.display()));
                if let Some(uncached) = find_onnx_file_by_hint(&root, &["uncached"]) {
                    cmd.arg(format!("--moonshine-uncached-decoder={}", uncached.display()));
                }
                if let Some(cached) = find_onnx_file_by_hint(&root, &["cached"]) {
                    cmd.arg(format!("--moonshine-cached-decoder={}", cached.display()));
                } else {
                    cmd.arg(format!("--moonshine-uncached-decoder={}", dec.display()));
                }
            } else {
                cmd.arg(format!("--whisper-encoder={}", enc.display()));
                cmd.arg(format!("--whisper-decoder={}", dec.display()));
                let lang = req
                    .params
                    .get("language")
                    .and_then(|v| v.as_str())
                    .or(self.language.as_deref())
                    .unwrap_or("id");
                if !lang.trim().is_empty() && !lang.eq_ignore_ascii_case("auto") {
                    cmd.arg(format!("--whisper-language={}", lang.trim()));
                }
            }
        } else if let (Some(enc), Some(dec), Some(joiner)) = (
            find_onnx_file_by_hint(&root, &["encoder"]),
            find_onnx_file_by_hint(&root, &["decoder"]),
            find_onnx_file_by_hint(&root, &["joiner"]),
        ) {
            cmd.arg(format!("--encoder={}", enc.display()));
            cmd.arg(format!("--decoder={}", dec.display()));
            cmd.arg(format!("--joiner={}", joiner.display()));
        } else if let Some(single) = find_onnx_file_by_hint(&root, &[""]) {
            cmd.arg(format!("--sense-voice-model={}", single.display()));
        } else {
            let _ = std::fs::remove_dir_all(&temp_dir);
            return Err(AiError::ExecutionFailed(format!(
                "Tidak ditemukan file .onnx yang valid di {}",
                root.display()
            )));
        }

        cmd.arg(&wav_path);

        on_progress(AiProgress {
            fraction: 0.4,
            stage: format!("Menjalankan ONNX Transcriber ({})...", self.model_name),
        });

        let output = cmd.output().map_err(|e| {
            let _ = std::fs::remove_dir_all(&temp_dir);
            if e.kind() == std::io::ErrorKind::NotFound {
                AiError::ProviderUnavailable(format!(
                    "Runner ONNX '{}' tidak ditemukan. Pastikan binary runner tersedia di PATH atau isi Path Runner di Pengaturan.",
                    runner.display()
                ))
            } else {
                AiError::Io(e)
            }
        })?;

        let _ = std::fs::remove_dir_all(&temp_dir);
        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            return Err(AiError::ExecutionFailed(format!(
                "ONNX Transcriber gagal: {}",
                stderr.trim()
            )));
        }

        let raw_out = String::from_utf8_lossy(&output.stdout);
        let text = parse_sherpa_stdout(&raw_out);
        let words = text
            .split_whitespace()
            .enumerate()
            .map(|(i, w)| AiTranscriptWord {
                word: w.to_string(),
                start_sec: i as f64 * 0.35,
                end_sec: (i as f64 + 1.0) * 0.35,
            })
            .collect();

        on_progress(AiProgress {
            fraction: 1.0,
            stage: "Transkripsi ONNX selesai.".to_string(),
        });

        Ok(AiOutput::Transcript {
            words,
            full_text: text,
        })
    }
}

fn parse_sherpa_stdout(stdout: &str) -> String {
    // sherpa-onnx-offline mencetak JSON atau baris teks hasil transkripsi di akhir output
    let mut best_text = String::new();
    for line in stdout.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with('{') && trimmed.ends_with('}') {
            if let Ok(val) = serde_json::from_str::<serde_json::Value>(trimmed) {
                if let Some(t) = val.get("text").and_then(|v| v.as_str()) {
                    best_text = t.trim().to_string();
                }
            }
        }
    }
    if !best_text.is_empty() {
        return best_text;
    }
    stdout
        .lines()
        .rev()
        .map(str::trim)
        .find(|l| !l.is_empty() && !l.starts_with("----") && !l.ends_with(".wav"))
        .unwrap_or("")
        .to_string()
}

/// Provider Speech (TTS) lokal berbasis file/folder model ONNX.
pub struct OnnxSpeechProvider {
    pub model_dir: PathBuf,
    pub model_name: String,
    pub speed: f32,
    pub execution_provider: OnnxExecutionProvider,
    pub runner_path: Option<PathBuf>,
}

impl OnnxSpeechProvider {
    pub fn new(
        model_dir: impl Into<PathBuf>,
        model_name: impl Into<String>,
        speed: f32,
        execution_provider: OnnxExecutionProvider,
        runner_path: Option<PathBuf>,
    ) -> Self {
        Self {
            model_dir: model_dir.into(),
            model_name: model_name.into(),
            speed,
            execution_provider,
            runner_path,
        }
    }

    fn resolve_model_root(&self) -> PathBuf {
        let sub = self.model_dir.join(self.model_name.trim());
        if sub.is_dir() {
            sub
        } else if self.model_dir.is_file() {
            self.model_dir
                .parent()
                .map(Path::to_path_buf)
                .unwrap_or_else(|| self.model_dir.clone())
        } else {
            self.model_dir.clone()
        }
    }
}

impl AiProvider for OnnxSpeechProvider {
    fn info(&self) -> AiProviderInfo {
        AiProviderInfo {
            id: "onnx_speech".to_string(),
            name: "ONNX Speech (Lokal)".to_string(),
            description: "Sintesis suara lokal menggunakan model ONNX.".to_string(),
            capabilities: vec![AiCapability::TextToSpeech],
            is_local: true,
            input_schema: serde_json::json!({
                "type": "object",
                "properties": {
                    "text": { "type": "string" },
                    "speed": { "type": "number" }
                }
            }),
        }
    }

    fn execute(
        &self,
        req: &AiRequest,
        cancel_flag: &AtomicBool,
        on_progress: ProgressCallback<'_>,
    ) -> Result<AiOutput, AiError> {
        if cancel_flag.load(Ordering::Relaxed) {
            return Err(AiError::Cancelled);
        }
        let text = req
            .prompt
            .as_deref()
            .or_else(|| req.params.get("text").and_then(|v| v.as_str()))
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| AiError::InvalidRequest("Teks untuk ONNX Speech tidak boleh kosong.".into()))?;

        let root = self.resolve_model_root();
        let onnx_file = if self.model_dir.is_file() {
            self.model_dir.clone()
        } else {
            find_onnx_file_by_hint(&root, &["kokoro", "model", ""])
                .ok_or_else(|| AiError::ProviderUnavailable(format!("File .onnx tidak ditemukan di {}", root.display())))?
        };

        let runner = resolve_runner_binary(
            self.runner_path.as_deref(),
            if cfg!(target_os = "windows") {
                &["sherpa-onnx-offline-tts.exe", "sherpa-onnx-offline-tts"]
            } else {
                &["sherpa-onnx-offline-tts"]
            },
        );

        let temp_dir = std::env::temp_dir().join(format!("rona_onnx_tts_{}", Uuid::new_v4()));
        std::fs::create_dir_all(&temp_dir)?;
        let out_wav = temp_dir.join("speech.wav");

        let mut cmd = Command::new(&runner);
        cmd.arg(format!(
            "--provider={}",
            self.execution_provider.sherpa_provider_arg()
        ));
        let tokens = root.join("tokens.txt");
        let voices = root.join("voices.bin");
        let espeak = root.join("espeak-ng-data");
        if voices.is_file() {
            cmd.arg(format!("--kokoro-model={}", onnx_file.display()));
            cmd.arg(format!("--kokoro-voices={}", voices.display()));
            if tokens.is_file() {
                cmd.arg(format!("--kokoro-tokens={}", tokens.display()));
            }
            if espeak.is_dir() {
                cmd.arg(format!("--kokoro-data-dir={}", espeak.display()));
            }
        } else {
            cmd.arg(format!("--vits-model={}", onnx_file.display()));
            if tokens.is_file() {
                cmd.arg(format!("--vits-tokens={}", tokens.display()));
            }
            if espeak.is_dir() {
                cmd.arg(format!("--vits-data-dir={}", espeak.display()));
            }
        }
        cmd.arg(format!("--tts-speed={:.2}", self.speed.clamp(0.25, 4.0)));
        cmd.arg(format!("--output-filename={}", out_wav.display()));
        cmd.arg(text);

        on_progress(AiProgress {
            fraction: 0.4,
            stage: format!("Menghasilkan suara ONNX ({})...", self.model_name),
        });

        let output = cmd.output().map_err(|e| {
            let _ = std::fs::remove_dir_all(&temp_dir);
            if e.kind() == std::io::ErrorKind::NotFound {
                AiError::ProviderUnavailable(format!(
                    "Runner ONNX '{}' tidak ditemukan. Pastikan binary runner tersedia di PATH atau isi Path Runner di Pengaturan.",
                    runner.display()
                ))
            } else {
                AiError::Io(e)
            }
        })?;

        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            let _ = std::fs::remove_dir_all(&temp_dir);
            return Err(AiError::ExecutionFailed(format!(
                "ONNX Speech gagal: {}",
                stderr.trim()
            )));
        }

        let bytes = std::fs::read(&out_wav)?;
        let _ = std::fs::remove_dir_all(&temp_dir);

        on_progress(AiProgress {
            fraction: 1.0,
            stage: "Sintesis suara ONNX selesai.".to_string(),
        });

        let short_id = &Uuid::new_v4().to_string()[..8];
        Ok(AiOutput::MediaAsset {
            kind: AssetKind::Audio,
            filename: format!("rona_onnx_speech_{short_id}.wav"),
            bytes,
            metadata: serde_json::json!({
                "mime_type": "audio/wav",
                "provider": "onnx_speech",
                "model": self.model_name,
            }),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scan_onnx_models_finds_files_and_model_subdirs() {
        let dir = std::env::temp_dir().join(format!("rona_onnx_scan_{}", Uuid::new_v4()));
        std::fs::create_dir_all(dir.join("kokoro-v1")).unwrap();
        std::fs::write(dir.join("kokoro-v1").join("model.onnx"), b"onnx").unwrap();
        std::fs::write(dir.join("whisper-tiny.onnx"), b"onnx").unwrap();
        std::fs::write(dir.join("notes.txt"), b"ignore").unwrap();

        let found = scan_onnx_models(&dir);
        let _ = std::fs::remove_dir_all(&dir);

        assert_eq!(found, vec!["kokoro-v1".to_string(), "whisper-tiny.onnx".to_string()]);
    }

    #[test]
    fn parse_sherpa_stdout_extracts_json_or_last_line() {
        let out = r#"
Some log line
{"text": "Halo dunia dari ONNX"}
"#;
        assert_eq!(parse_sherpa_stdout(out), "Halo dunia dari ONNX");
    }
}
