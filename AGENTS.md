# Panduan Arsitektur Rona (`AGENTS.md`)

Dokumen ini adalah acuan wajib bagi setiap agent yang bekerja di repositori **Rona**.

---

## 1. Filosofi Inti: **Everything is Rona (`.rona`)**

Di ekosistem Rona, **Project, Page, Layer, Group, Clip, Text, Element, Template, Transition, ShaderEffect, dan Audio semuanya adalah node `Rona`** yang komposabel (`crates/rona-core/src/`).

- **Satu pohon universal:** `Rona` (`tree.rs`) memiliki `RonaKind`, `RonaTiming`, `RonaPlacement`, `RonaStyle`, `RonaAnimation`, `RonaBody`, `inputs: Vec<InputDef>`, `bindings`, `fonts`, `canvas`, dan `children: Vec<Rona>`.
- **Satu format paket portabel:** `.rona` (`package.rs`) adalah arsip ZIP standar berisi `manifest.json` (dengan `schema_version = CURRENT_SCHEMA_VERSION`), `rona.json`, `assets/`, dan `thumbnail.png`. Mendukung `save_rona`, `save_rona_bytes`, `load_rona`, `load_rona_bytes` (+ `migrate_rona_value`), dan `scan_rona_dir`.
- Satu file `.rona` dapat berfungsi sebagai template desain berbasis data (Forma), template teks narator/karaoke, elemen vektor parametrik, efek shader WGSL, transisi, mini-tool deklaratif (`inputs`), maupun proyek penuh.

---

## 2. Aturan Utama: **Rona-Core First (Skema v1 Bersih, Tanpa Duplikasi)**

> **JANGAN menulis fitur inti sebagai kode tunggal hanya untuk satu tool, dan JANGAN membuat field atau pola duplikat.**

Setiap kali ada kebutuhan fitur baru, tanyakan terlebih dahulu: *"Apakah fitur ini berkaitan dengan struktur node, gaya visual, animasi, tipografi, input data, atau evaluasi render?"* Jika **YA**, implementasikan di `crates/rona-core/src/`, bukan di `rona-reel`, `rona-forma`, atau `rona-app`.

### Konvensi Wajib Skema v1 (Jangan Kembalikan Pola Lama)
- **Satu model teks terpadu:** Gunakan `RonaBody::Text(TextDoc)` (`ResolvedNodeBody::Text(ResolvedTextDoc)`). **Jangan** membuat ulang `RonaBody::RichText`—teks polos, multi-gaya, interpolasi `{{key}}`, dan karaoke/narator per-kata (`SpanTiming` + `SpanActiveStyle`) semuanya memakai `TextDoc` + `TextSpan`.
- **Gunakan `inputs` (`InputDef` / `InputKind` / `input_overrides`):** **Jangan** gunakan istilah lama `params` / `ParamDef` / `ParamKind` / `param_overrides`. Mendukung interpolasi `{{key}}` (`upper`/`lower`/`title`), binding `"visible"`, dan `evaluate_batch`.
- **Sumber kebenaran tunggal untuk style:**
  - Color grading hanya lewat `FilterEffect::Adjust` di `style.filters` (gunakan helper `style.color_adjust()` / `style.set_color_adjust(...)`; **jangan** tambah field `style.adjust`).
  - Blend mode hanya di `item.style.blend_mode` (**jangan** duplikasi ke `RenderItem.blend_mode`).
  - Versi paket hanya `RonaManifest::schema_version` (`CURRENT_SCHEMA_VERSION`).

### Pembagian Tanggung Jawab Crate
1. **`crates/rona-core/src/`** *(Sumber Kebenaran Tunggal — Pure Rust, nol dependensi UI/GPU/FFmpeg/ML)*
   - `tree.rs` — Pohon `Rona`, `RonaKind`, `RonaTiming`, `RonaPlacement`, `LayoutSpec`, `CanvasSpec`, `FontSpec`.
   - `node.rs` — `RonaBody` (`Empty`, `Rect`, `Circle`, `Ellipse`, `Polygon`, `Line`, `Path`, `Text(TextDoc)`, `Image`, `Video`, `Audio`, `Transition`, `ShaderEffect`, `ComponentRef`, `Custom`), `TextSpan`, `SpanTiming`, `SpanActiveStyle`.
   - `style.rs` — `Bindable<T>`, `Paint`, `StrokeSpec`, `DropShadow`, `InnerShadow`, `BlendMode`, `FilterEffect` (termasuk `ChromaKey`, `Lut3D`, `Adjust`), `MaskSpec`, `CropRect`, `InputDef`, `InputKind`.
   - `anim.rs` — `EasingKind`, `LoopMode`, `Keyframe`, `MotionPreset`, `eval_animation`.
   - `render.rs` — `evaluate_rona`, `evaluate_batch`, `interpolate_template` → `RenderPlan` (`RenderItem` + `AudioMixItem`).
   - `helpers.rs` — Helper konstruksi node & `build_caption_clips_from_words` (`WordTimestamp`, `CaptionStyle`).
   - `package.rs` — Baca/tulis `.rona` atomik & in-memory (`save_rona_bytes` / `load_rona_bytes` + migrasi skema).
2. **`crates/rona-render/src/`** *(Engine Render GPU + Tipografi Terpadu)*
   - `lib.rs`, `gpu.rs`, `svg.rs`, `text.rs` (tipografi `cosmic-text` + font fallback bawaan `DejaVuSans.ttf` sudah menyatu di sini; **tidak ada lagi crate `rona-text`**).
   - Gunakan **`RenderContext`** terisolasi per sesi: `RenderContext::from_wgpu` + `render_plan_to_texture` (zero-copy GPU untuk Live Preview di `eframe 0.37` / `wgpu 30`) dan `RenderContext::new_headless()` untuk Export & *Golden-Frame Visual Tests* (`tests/golden.rs`).
3. **`crates/rona-media/src/`** *(Abstraksi Media Lintas OS)*
   - Trait `MediaBackend` + `BackendInfo`/`BackendCapabilities` yang 100% agnostik di kode inti; implementasi desktop `FfmpegBackend` (`ffmpeg-next` in-process) berada terisolasi di `backends/ffmpeg/` di belakang feature `ffmpeg` (default aktif di PC; nonaktif untuk Android yang memakai `AndroidMediaCodecBackend`).
4. **`crates/rona-ai/src/`** *(Universal AI Provider Registry)*
   - Trait `AiProvider` + `AiRegistry` dengan `AiCapability` terbuka (Whisper STT, Voice Gen/TTS, Video/Image Gen, Upscale/Enhance, WGSL Shader/Transition Synthesis, Auto-Edit, serta `Custom(String)`).
5. **`crates/rona-mcp/src/`** *(MCP Server untuk Co-Editor, Shader Creator & AI Orchestration)*
   - `RonaMcpServer` & `RonaMcpSession` untuk CRUD `.rona`, membuat `ShaderEffect`/`Transition` WGSL, memasang filter (`ChromaKey`, `Lut3D`, dll.), menjalankan `rona-ai`, dan `render_preview_frame` headless untuk verifikasi visual agent.
6. **Crate Tool (`rona-reel`, `rona-forma`, `rona-still`, `rona-spark`, `rona-relay`)**
   - Gunakan tipe `Rona` langsung (Rona-Native). `rona-reel` 100% agnostik backend (tanpa ketergantungan FFmpeg) dan mengekspor lewat trait `rona_media::MediaBackend`.
7. **`crates/rona-app/src/`** *(Aplikasi Desktop `eframe 0.37` + `wgpu 30` + `cpal`/`symphonia`)*
   - Live Preview memakai *zero-copy* GPU (`gpu_preview.rs` → `egui_wgpu::Renderer::register_native_texture`) dan mengevaluasi dokumen lewat `evaluate_rona` yang sama dengan Export.
   - Di Android, UI dibangun native dengan Jetpack Compose sementara crate non-`rona-app` dipakai ulang lewat FFI.

---

## 3. Verifikasi Wajib

Setiap perubahan pada workspace wajib diverifikasi dengan:
- `cargo check --workspace`
- `cargo test -p rona-core -p rona-ai -p rona-mcp -p rona-forma`
- `cargo test -p rona-render --test golden` (gunakan `UPDATE_GOLDEN=1` hanya saat pembaruan visual disengaja)
- `cargo check -p rona-media --no-default-features && cargo check -p rona-reel --no-default-features` (memastikan kesiapan lintas platform / Android)
