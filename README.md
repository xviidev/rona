# Rona & Evetry Studio (Schema v1)

**Rona** adalah mesin komposisi grafis, vektor, tipografi, motion graphics, audio, dan video berbasis **Rust**, **GPU (`wgpu` + `vello`)**, **ECMAScript (`boa_engine`)**, dan **Model Context Protocol (MCP)**.
**Evetry Studio** (`apps/evetry-studio`) adalah antarmuka kreatif utamanya untuk Desktop (**Tauri v2** dengan *zero-copy native `wgpu::Surface`*) dan Web (**WebAssembly + WebGPU**).

Dokumentasi arsitektur wajib:
- [**`AGENTS.md`**](AGENTS.md) — Panduan arsitektur, batas tanggung jawab crate, aturan keamanan, dan verifikasi wajib.
- [**`SCHEMA_V1.md`**](SCHEMA_V1.md) — Spesifikasi resmi model data **Rona Schema v1** (`Scene`, `Node`, `Content`, `EffectSpec`, paket `.rona`).

---

## Peta Workspace

```text
rona/
├── AGENTS.md                       # Panduan arsitektur & aturan rekayasa wajib
├── SCHEMA_V1.md                    # Spesifikasi lengkap model data Schema v1 (.rona)
├── rust-toolchain.toml             # Versi Rust toolchain terkunci untuk build deterministik
├── crates/
│   ├── rona-core/                  # Microkernel murni & stateless: Scene/Node, VectorNetwork, evaluator -> RenderPlan, paket .rona
│   ├── rona-base/                  # Pustaka bawaan base:* (efek WGSL, DSP audio, transisi, preset animasi & warp)
│   ├── rona-script/                # Runtime ECMAScript deterministik (scene DOM Tree)
│   ├── rona-render/                # Renderer GPU (wgpu + vello) & tipografi (parley)
│   ├── rona-audio/                 # Mixer audio & DSP chain (cpal-output opsional)
│   ├── rona-media/                 # Decode/encode video & thumbnail (FFmpeg di balik feature ffmpeg)
│   ├── rona-export/                # Pipeline ekspor MP4/MOV/WebM/GIF/PNG/JPEG/WebP/SVG/WAV
│   ├── rona-viewport/              # Runtime kamera, playback clock, hit-test, smart guides, & gizmo agnostik-UI
│   ├── rona-studio/                # StudioCore: mutasi scene, undo/redo, node patching bersama Desktop & Web
│   ├── rona-ai/                    # Registry terbuka provider AI (STT, Text-to-Image, LLM, custom HTTP)
│   ├── rona-mcp/                   # Server MCP JSON-RPC 2.0 via stdio (binary: rona-mcp-server)
│   └── rona-wasm/                  # Runtime WebAssembly + WebGPU untuk Evetry Studio Web
└── apps/
    └── evetry-studio/              # Aplikasi utama (React 19 + Vite + Tailwind 4 + Tauri v2)
```

---

## Prasyarat Pengembangan

- **Rust** sesuai `rust-toolchain.toml` (`clippy`, `rustfmt`).
- **Bun** (`1.2+`) untuk frontend `apps/evetry-studio`.
- **FFmpeg Shared SDK (`FFMPEG_DIR`) + LLVM (`LIBCLANG_PATH`)** di Windows hanya bila mengaktifkan feature `ffmpeg` pada `rona-media` / Tauri desktop penuh (lihat langkah instalasi otomatis di `.github/workflows/ci.yml`).

---

## Menjalankan & Memverifikasi

### 1. Crate Inti & Server MCP (tanpa prasyarat FFmpeg)
```bash
cargo clippy -p rona-core --all-targets -- -D warnings
cargo test -p rona-core -p rona-base -p rona-script -p rona-mcp -p rona-ai
cargo test -p rona-render --test golden
cargo run -p rona-mcp --bin rona-mcp-server -- --help
```

### 2. Frontend & Aplikasi Desktop (`Evetry Studio`)
```bash
cd apps/evetry-studio
bun install --frozen-lockfile
bun run build
bun run tauri:dev
```

### 3. Paket Rilis Portabel Windows
```powershell
.\scripts\build-windows.ps1
```
