import type {
  HttpEndpointSpec,
  HttpPollingSpec,
  HttpPreUploadSpec,
} from "./rona-types";

export type AiCapabilitySlot = "chat" | "transcriber" | "speech" | "image";

export interface AiEndpointPreset {
  id: string;
  label: string;
  build: () => HttpEndpointSpec;
}

export interface AiTemplateVarDoc {
  token: string;
  description: string;
}

export function defaultPreUploadSpec(): HttpPreUploadSpec {
  return {
    enabled: false,
    method: "POST",
    endpoint_path: "/upload",
    query_params: [],
    headers: [],
    body_mode: "binary",
    multipart_fields: [],
    raw_body: "{{audio}}",
    body_json: "",
    response_mapping: JSON.stringify({ upload_url: "upload_url" }, null, 2),
  };
}

export function defaultPollingSpec(): HttpPollingSpec {
  return {
    enabled: false,
    method: "GET",
    endpoint_path: "/transcript/{{job_id}}",
    query_params: [],
    headers: [],
    body_mode: "none",
    multipart_fields: [],
    raw_body: "",
    body_json: "",
    response_mapping: JSON.stringify(
      {
        job_id_path: "id",
        status_path: "status",
        done_value: "completed",
        error_value: "error",
        error_path: "error",
        interval_ms: 1500,
        max_attempts: 180,
      },
      null,
      2
    ),
  };
}

export function defaultChatEndpoint(): HttpEndpointSpec {
  return {
    method: "POST",
    endpoint_path: "/chat/completions",
    query_params: [],
    headers: [],
    body_mode: "json",
    multipart_fields: [],
    raw_body: "",
    body_json: JSON.stringify(
      {
        model: "{{model}}",
        messages: "{{messages}}",
        tools: "{{tools}}",
        tool_choice: "{{tool_choice}}",
        temperature: 0.25,
      },
      null,
      2
    ),
    response_mapping: JSON.stringify(
      {
        content_path: "choices.0.message.content",
        tool_calls_path: "choices.0.message.tool_calls",
      },
      null,
      2
    ),
    pre_upload: defaultPreUploadSpec(),
    polling: defaultPollingSpec(),
  };
}

export function defaultSttWhisperEndpoint(): HttpEndpointSpec {
  return {
    method: "POST",
    endpoint_path: "/audio/transcriptions",
    query_params: [],
    headers: [],
    body_mode: "multipart",
    multipart_fields: [
      { enabled: true, key: "file", value: "{{audio}}" },
      { enabled: true, key: "model", value: "{{model}}" },
      { enabled: true, key: "response_format", value: "verbose_json" },
      { enabled: true, key: "timestamp_granularities[]", value: "word" },
      { enabled: true, key: "language", value: "{{language}}" },
    ],
    raw_body: "{{audio}}",
    body_json: "",
    response_mapping: JSON.stringify(
      {
        text_path: "text",
        words_path: "words",
        word_text_field: "word",
        word_start_field: "start",
        word_end_field: "end",
        time_unit: "seconds",
      },
      null,
      2
    ),
    pre_upload: defaultPreUploadSpec(),
    polling: defaultPollingSpec(),
  };
}

export function defaultSttDeepgramEndpoint(): HttpEndpointSpec {
  return {
    method: "POST",
    endpoint_path: "/listen",
    query_params: [
      { enabled: true, key: "model", value: "{{model}}" },
      { enabled: true, key: "smart_format", value: "true" },
      { enabled: true, key: "punctuate", value: "true" },
    ],
    headers: [
      { enabled: true, key: "Authorization", value: "Token {{api_key}}" },
      { enabled: true, key: "Content-Type", value: "{{audio_mime}}" },
    ],
    body_mode: "binary",
    multipart_fields: [],
    raw_body: "{{audio}}",
    body_json: "",
    response_mapping: JSON.stringify(
      {
        text_path: "results.channels.0.alternatives.0.transcript",
        words_path: "results.channels.0.alternatives.0.words",
        word_text_field: "punctuated_word",
        word_start_field: "start",
        word_end_field: "end",
        time_unit: "seconds",
      },
      null,
      2
    ),
    pre_upload: defaultPreUploadSpec(),
    polling: defaultPollingSpec(),
  };
}

export function defaultSttAssemblyAiEndpoint(): HttpEndpointSpec {
  return {
    method: "POST",
    endpoint_path: "/transcript",
    query_params: [],
    headers: [{ enabled: true, key: "Authorization", value: "{{api_key}}" }],
    body_mode: "json",
    multipart_fields: [],
    raw_body: "{{audio}}",
    body_json: JSON.stringify(
      {
        audio_url: "{{upload_url}}",
        language_code: "{{language}}",
      },
      null,
      2
    ),
    response_mapping: JSON.stringify(
      {
        text_path: "text",
        words_path: "words",
        word_text_field: "text",
        word_start_field: "start",
        word_end_field: "end",
        time_unit: "milliseconds",
      },
      null,
      2
    ),
    pre_upload: {
      ...defaultPreUploadSpec(),
      enabled: true,
      headers: [{ enabled: true, key: "Authorization", value: "{{api_key}}" }],
    },
    polling: {
      ...defaultPollingSpec(),
      enabled: true,
      headers: [{ enabled: true, key: "Authorization", value: "{{api_key}}" }],
    },
  };
}

export function defaultSpeechEndpoint(): HttpEndpointSpec {
  return {
    method: "POST",
    endpoint_path: "/audio/speech",
    query_params: [],
    headers: [],
    body_mode: "json",
    multipart_fields: [],
    raw_body: "",
    body_json: JSON.stringify(
      {
        model: "{{model}}",
        input: "{{input}}",
        voice: "{{voice}}",
        response_format: "wav",
        speed: "{{speed}}",
      },
      null,
      2
    ),
    response_mapping: JSON.stringify(
      {
        response_mode: "binary",
        audio_b64_path: "",
        audio_url_path: "",
      },
      null,
      2
    ),
    pre_upload: defaultPreUploadSpec(),
    polling: defaultPollingSpec(),
  };
}

export function defaultSpeechJsonEndpoint(): HttpEndpointSpec {
  return {
    ...defaultSpeechEndpoint(),
    response_mapping: JSON.stringify(
      {
        response_mode: "json",
        audio_b64_path: "audio",
        audio_url_path: "audio_url",
      },
      null,
      2
    ),
  };
}

export function defaultImageEndpoint(): HttpEndpointSpec {
  return {
    method: "POST",
    endpoint_path: "/images/generations",
    query_params: [],
    headers: [],
    body_mode: "json",
    multipart_fields: [],
    raw_body: "",
    body_json: JSON.stringify(
      {
        model: "{{model}}",
        prompt: "{{prompt}}",
        n: 1,
        size: "{{size}}",
        response_format: "b64_json",
      },
      null,
      2
    ),
    response_mapping: JSON.stringify(
      {
        b64_path: "data.0.b64_json",
        url_path: "data.0.url",
      },
      null,
      2
    ),
    pre_upload: defaultPreUploadSpec(),
    polling: defaultPollingSpec(),
  };
}

export const AI_ENDPOINT_PRESETS: Record<AiCapabilitySlot, AiEndpointPreset[]> = {
  chat: [{ id: "openai", label: "OpenAI", build: defaultChatEndpoint }],
  transcriber: [
    { id: "whisper", label: "Whisper", build: defaultSttWhisperEndpoint },
    { id: "deepgram", label: "Deepgram", build: defaultSttDeepgramEndpoint },
    { id: "assemblyai", label: "AssemblyAI", build: defaultSttAssemblyAiEndpoint },
  ],
  speech: [
    { id: "openai_binary", label: "OpenAI (Binary)", build: defaultSpeechEndpoint },
    { id: "json_audio", label: "JSON Audio", build: defaultSpeechJsonEndpoint },
  ],
  image: [{ id: "openai", label: "OpenAI", build: defaultImageEndpoint }],
};

export function defaultEndpointForSlot(slot: AiCapabilitySlot): HttpEndpointSpec {
  return AI_ENDPOINT_PRESETS[slot][0].build();
}

export const AI_TEMPLATE_VARS: Record<AiCapabilitySlot, AiTemplateVarDoc[]> = {
  chat: [
    { token: "{{api_key}}", description: "API Key dari provider" },
    { token: "{{model}}", description: "Nama model terpilih" },
    { token: "{{messages}}", description: "Array riwayat pesan chat" },
    { token: "{{tools}}", description: "Daftar tool schema Rona" },
    { token: "{{tool_choice}}", description: "Strategi pemanggilan tool" },
  ],
  transcriber: [
    { token: "{{api_key}}", description: "API Key dari provider" },
    { token: "{{model}}", description: "Model transkripsi (mis. whisper-1)" },
    { token: "{{audio}}", description: "File audio WAV 16kHz mono hasil ekstrak" },
    { token: "{{audio_mime}}", description: "MIME type audio (audio/wav)" },
    { token: "{{language}}", description: "Kode bahasa (id, en, dll.)" },
    { token: "{{upload_url}}", description: "Hasil URL dari tahap Pre-Upload" },
    { token: "{{job_id}}", description: "ID job untuk tahap Async Polling" },
  ],
  speech: [
    { token: "{{api_key}}", description: "API Key dari provider" },
    { token: "{{model}}", description: "Nama model TTS" },
    { token: "{{input}}", description: "Teks naskah yang akan dibacakan" },
    { token: "{{voice}}", description: "Nama/ID suara narator" },
    { token: "{{speed}}", description: "Kecepatan bicara (0.5–2.0)" },
    { token: "{{job_id}}", description: "ID job untuk tahap Async Polling" },
  ],
  image: [
    { token: "{{api_key}}", description: "API Key dari provider" },
    { token: "{{model}}", description: "Nama model generator gambar" },
    { token: "{{prompt}}", description: "Deskripsi gambar dari pengguna" },
    { token: "{{size}}", description: "Dimensi output (mis. 1024x1024)" },
    { token: "{{upload_url}}", description: "Hasil URL referensi dari Pre-Upload" },
    { token: "{{job_id}}", description: "ID job untuk tahap Async Polling" },
  ],
};

/**
 * Validasi JSON yang toleran terhadap placeholder `{{...}}` di luar tanda kutip.
 */
export function validateJsonTemplate(raw: string): { valid: boolean; error?: string } {
  const trimmed = raw.trim();
  if (!trimmed) return { valid: true };
  // Ganti unquoted {{var}} menjadi 0 agar JSON.parse dapat memvalidasi struktur
  const sanitized = trimmed.replace(/(?<!")\{\{[a-zA-Z0-9_.-]+\}\}(?!")/g, "0");
  try {
    JSON.parse(sanitized);
    return { valid: true };
  } catch (err) {
    return { valid: false, error: err instanceof Error ? err.message : "JSON tidak valid" };
  }
}

export function formatJsonTemplate(raw: string): string | null {
  const trimmed = raw.trim();
  if (!trimmed) return "";
  try {
    const parsed = JSON.parse(trimmed);
    return JSON.stringify(parsed, null, 2);
  } catch {
    return null;
  }
}
