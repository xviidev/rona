# Rona — Native Creative Studio

Rona adalah **Creative Studio** native berbasis **Rust**, **`eframe`/`egui 0.37`**, dan **GPU rendering (`wgpu 30` + `vello`)** untuk menyunting video/reel, desain & templating berbasis data (Forma), motion graphics, teks narator/karaoke, efek shader WGSL, serta otomasi AI/MCP secara cepat dan lintas platform.

## Filosofi: Everything is Rona (`.rona`)

Project, Page, Layer, Group, Clip, Text (`TextDoc`), Element, Template, Transition, ShaderEffect, dan Audio semuanya direpresentasikan oleh satu pohon komposabel `Rona` di `rona-core` dan dikemas dalam satu format portabel **`.rona`** (berversi `schema_version` dengan migrasi otomatis).

## Arsitektur Modular

```text
rona/
├── AGENTS.md            # Panduan arsitektur wajib (Rona-Core First & Skema v1)
├── .github/workflows/   # CI lintas OS (Linux/macOS/Windows + Golden Visual Tests)
└── crates/
    ├── rona-core/       # Pure Rust: pohon Rona, TextDoc, inputs, style, animasi, evaluator, paket .rona
    ├── rona-render/     # Engine GPU (wgpu/vello/WGSL), tipografi terpadu (text.rs), RenderContext zero-copy
    ├── rona-media/      # Trait MediaBackend + implementasi FFmpeg CLI (feature-gated untuk Android/desktop)
    ├── rona-ai/         # Universal AI Provider Registry (Whisper STT, Voice/Video Gen, Enhance, Auto-Edit, Custom)
    ├── rona-mcp/        # MCP Server (co-editor .rona, pembuat shader/filter/transisi, orkestrasi AI, preview PNG)
    ├── rona-reel/       # Editor timeline video & reel + pipeline export 3-tahap paralel
    ├── rona-forma/      # Desain grafis & templating berbasis data (InputDef + batch PNG)
    ├── rona-still/      # Tool desain gambar & grafis statis
    ├── rona-spark/      # Tool efek & preset gerak
    ├── rona-relay/      # Tool integrasi & orkestrasi
    └── rona-app/        # Aplikasi desktop utama (eframe 0.37, zero-copy GPU preview, audio cpal+symphonia)
```

## Prasyarat & Menjalankan

- **Rust toolchain** (1.95+ sesuai kebutuhan `eframe 0.37.0`)
- **FFmpeg / FFprobe** di `PATH` (khusus fitur export/decode video desktop `ffmpeg-cli`)

Menjalankan aplikasi desktop:
```bash
cargo run -p rona-app
```

Memeriksa workspace, unit test, kesiapan non-FFmpeg (Android), dan *golden visual test*:
```bash
cargo check --workspace
cargo test -p rona-core -p rona-ai -p rona-mcp -p rona-forma
cargo check -p rona-media --no-default-features
cargo check -p rona-reel --no-default-features
cargo test -p rona-render --test golden
```
