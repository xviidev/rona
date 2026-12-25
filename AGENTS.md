# Panduan Arsitektur Rona (`AGENTS.md`)

Dokumen ini adalah acuan wajib bagi setiap agent dan engineer yang bekerja di repositori **Rona**.
Dokumen pendamping:

| Dokumen | Isi |
|---|---|
| **`SCHEMA_V1.md`** | Spesifikasi lengkap model data Schema v1 (sumber kebenaran format) |
| **`HANDOFF_CORE.md`** | Riwayat refaktor `rona-core` ke Schema v1 (arsip; tahap 2.1–2.6 selesai) |
| **`README.md`** | Pengantar proyek (*sebagian usang*: masih menyebut egui/`Rona` tree; jika bentrok, `AGENTS.md` & `SCHEMA_V1.md` yang berlaku) |

> Jika kode dan dokumen bertentangan, anggap itu bug: perbaiki salah satunya dalam perubahan yang sama dan jangan biarkan keduanya menyimpang.

## 1. Filosofi Inti: **Minimal Core, Universal `Node`, `base:*` = Pola `vendor:*`**

Rona dirancang seperti arsitektur `core` + modul ekstensi:

- **`rona-core` adalah microkernel murni dan stateless:** tidak mengenal nama aplikasi/tool (`Reel`, `Forma`, `App`, `Page`, `Caption`, `Studio`) dan tidak memiliki *global mutable state* (`OnceLock`, `lazy_static`, `static mut`, `thread_local`).
- **Satu unit pohon universal (`Node`):** semua entitas di dalam `Scene` (background, container, grup, bentuk vektor, teks, gambar, video, audio, efek visual/audio, transisi) adalah `Node` yang semuanya boleh memiliki `children: Vec<Node>`.
- **`base:*` memakai kontrak yang sama dengan ekstensi `vendor:*`:** efek (`Content::Effect(EffectSpec)`), transisi (`Content::Transition(TransitionSpec)`), dan preset animasi memakai ID terbuka (`"base:*"`, `"vendor:*"`) + `params` + shader WGSL opsional. Menambah efek/transisi/preset baru **tidak pernah** memerlukan perubahan enum di `rona-core`. Tes `vendor_effect_uses_exact_same_catalog_contract` (`rona-base`) menjaga kesetaraan ini.
- **Satu format paket portabel (`.rona`):** arsip ZIP berisi `manifest.json` (`schema_version = 1`), `scene.json`, `assets/`, dan `thumbnail.png`.
- **Satu mesin, banyak host:** logika editor, preview, ekspor, skrip, dan MCP hidup di crate Rust; Tauri, Web/WASM, CLI, dan agen AI hanyalah *controller* yang berbicara lewat command/event.

## 2. Konvensi Wajib Schema v1

- **Istilah:**
  - **`Scene`** = unit dokumen/komposisi di `rona-core` (`width`, `height`, `fps`, `fonts`, `inputs`, `root: Node`).
  - **`Canvas`** = viewport interaktif (pan/zoom, ruler, guides, gizmo) di lapisan viewport/studio, bukan di core.
- **Sumber kebenaran tunggal (dilarang duplikasi):**
  - Ukuran kotak hanya di `Node.frame` (`width`, `height`), bukan di `Content`.
  - Transformasi affine (`scale`, `rotation`, `skew`, `anchor`) hanya di `Node.transform`.
  - Background hanyalah `Node` biasa (tidak ada `CanvasBackground` / `clear_color`).
  - Fill & stroke default teks hanya di `Node.style`; `TextSpan` hanya menyimpan override per-span.
  - Efek visual & audio hanya lewat `Content::Effect(EffectSpec)` (tidak ada `style.filters`, `backdrop_filters`, `Adjustment`, `ShaderEffect`, atau `AudioEq` hardcoded).
  - Durasi transisi hanya di `Node.timing.duration`.
  - Binding hanya lewat `Bindable<T>` (tidak ada `node.bindings` / `RepeatSpec`).
  - Animasi memakai **per-property `Track`** (`BTreeMap<String, Track>`) dengan property path terbuka. Hindari enum/bitmask tertutup untuk properti (mis. `ScriptControlMask` adalah utang teknis yang harus dimigrasikan ke path terbuka).
- **Evaluasi murni & deterministik:** selalu gunakan `evaluate_scene(&scene, t, &eval_ctx)` dengan `EvalContext` eksplisit. Hasil untuk `(scene, t, inputs)` yang sama **harus identik** di preview, scrubbing, dan ekspor. Sumber nondeterminisme (jam dinding, RNG tak ber-seed, urutan `HashMap`) dilarang di jalur evaluasi.
- **Versi skema:** `CURRENT_SCHEMA_VERSION = 1`. Memuat paket dengan `schema_version` lebih baru harus ditolak dengan pesan jelas, bukan dibaca sebagian. Perubahan format yang tidak kompatibel wajib menaikkan versi dan menyediakan migrasi.

## 3. Peta Crate dan Batas Tanggung Jawab

Workspace utama (`Cargo.toml` root) berisi **11 crate**. Aplikasi desktop `apps/evetry-studio/src-tauri` adalah workspace Cargo **terpisah** (`[workspace]` kosong di manifest-nya) yang menautkan crate-crate di bawah lewat `path`.

| Crate | Peran | Boleh bergantung pada |
|---|---|---|
| **`rona-core`** | Microkernel murni: `Scene`/`Node`, primitif (`Color`, `Vec2`, `Length`, `Bindable<T>`), kontrak `EffectSpec`/`TransitionSpec`/`ScriptRuntime`, `PackageCatalog`, validasi, paket `.rona`, vector network, evaluator → `RenderPlan` (`world_matrix` & `bounds` untuk semua node) | hanya pustaka data (`serde`, `serde_json`, `uuid`, `chrono`, `zip`, `thiserror`). **Nol** UI/GPU/FFmpeg/ML/jaringan |
| **`rona-base`** | Katalog `base:*`: deskriptor efek/transisi/template, shader WGSL, preset animasi (`presets`), `packages` bawaan (`default_catalog()`) | `rona-core` |
| **`rona-script`** | Implementasi `ScriptRuntime` (Boa/ECMAScript) dengan API `scene` DOM Tree, helper deterministik (`rand`, `noise`, `ease`, …), manifest/selector | `rona-core`, `rona-base` |
| **`rona-render`** | Renderer *stateless* `RenderPlan` → tekstur GPU (`wgpu`/`vello`) / frame CPU, tipografi (`parley`) | `rona-core`, `rona-base` |
| **`rona-audio`** | Mixer audio, DSP chain dari `Content::Effect` audio; output `cpal` di balik feature `cpal-output` | `rona-core`, `rona-base` |
| **`rona-media`** | Decode/encode media; FFmpeg **terisolasi** di balik feature `ffmpeg` | `rona-core` |
| **`rona-export`** | Mesin ekspor: `Scene` → `rona-render` → encoder (video, gambar, SVG, WAV), progres/FPS | `rona-core`, `rona-render`, `rona-audio`, `rona-media` |
| **`rona-viewport`** | Runtime preview & interaksi agnostik-UI: kamera, playback clock, seleksi, hit-testing, gizmo, smart guides | `rona-core`, `rona-base`, `rona-render` |
| **`rona-studio`** | `StudioCore`: engine editor bersama Desktop & Web (mutasi scene, undo/redo, command bus, patching node) | `rona-core`, `rona-base`, `rona-viewport`, `rona-script` |
| **`rona-ai`** | Registry provider AI terbuka (STT, image/video/voice gen, enhance), kontrak `AiRequest`/`AiOutput` | `rona-core` |
| **`rona-mcp`** | Server MCP (JSON-RPC 2.0 via stdio) + binary `rona-mcp-server`; tool penyuntingan scene, efek, skrip, AI | `rona-core`, `rona-base`, `rona-script`, `rona-render`, `rona-ai` |

Di luar workspace utama:

- **`crates/rona-wasm`**: runtime WebGPU untuk Evetry Studio Web (dibangun dengan `wasm-pack`, target `wasm32`). Memakai `rona-studio`, `rona-viewport`, `rona-render`. Bagian dari produk, tapi dibangun terpisah.
- **`apps/evetry-studio`**: UI utama (React 19 + Vite + Tailwind 4 + Tauri v2, paket manager **bun**). `src-tauri/` adalah host Rust-nya.
- **Legacy (diarsipkan ke `legacy/`, dibekukan, jangan dikembangkan, jangan dijadikan acuan):** `legacy/crates/{rona-app,rona-reel,rona-forma}`, `legacy/apps/rona-app`, dan `legacy/rona-core-v0/{tree.rs,node.rs,helpers.rs}`. Memakai model pra-v1 (`Rona` tree, `CanvasBackground`, `AudioEq`, `ShaderEffect`) dan tidak termasuk workspace. Jangan menambah dependensi baru ke sana.

**Arah dependensi (tidak boleh terbalik):**

```text
rona-core  ←  rona-base  ←  rona-script / rona-render / rona-audio
rona-core  ←  rona-media / rona-ai
rona-render ← rona-viewport ← rona-studio (+ rona-script) ← rona-wasm / evetry-studio
rona-render + rona-audio + rona-media ← rona-export
rona-core + rona-base + rona-script + rona-render + rona-ai ← rona-mcp
```

Aturan turunan: crate di kiri tidak boleh mengimpor crate di kanannya; tidak ada dependensi siklik; `rona-core` tidak boleh mengimpor `rona-base`.

**Controller eksternal** (Tauri UI, Web/WASM, CLI, MCP, agen AI) berkomunikasi dengan `rona-studio` lewat command/event dan bebas memilih stack UI tanpa memengaruhi `rona-core`.

## 4. Aturan Keamanan & Ketahanan (wajib)

1. **Input tak tepercaya** meliputi: berkas `.rona`, `scene.json`, nama/`src` aset, skrip, argumen tool MCP, dan output provider AI. Semuanya harus divalidasi.
2. **Paket `.rona`:** nama entri ZIP harus relatif tanpa `..`, `.`, `\`, `:`, atau path absolut; batasi ukuran entri, total ukuran, dan jumlah entri (konstanta `MAX_*` di `package.rs`); tolak `schema_version` yang tidak dikenal. Penulisan berkas bersifat atomik (tulis `.tmp` lalu rename).
3. **Path berkas:** path dari scene/agen tidak boleh membaca atau menulis di luar root yang diizinkan. Gunakan satu resolver terpusat (kanonisasi + cek prefix). Nama berkas dari sumber luar dinormalisasi hanya ke satu komponen nama (`sanitize_filename`).
4. **MCP:** tool bersifat *aman secara default*: masukan berkas hanya dari `input_roots`/`asset_output_dir`; kegagalan tool dilaporkan sebagai hasil `isError: true` (bukan crash); panic di dalam tool tidak boleh mematikan server; stdout dipakai **hanya** untuk protokol, log ke stderr; skema tool memakai `inputSchema`; tool read-only diberi `annotations.readOnlyHint`.
5. **Skrip:** sandbox tanpa I/O, jaringan, atau akses berkas; batas iterasi/rekursi/stack aktif; skrip yang gagal tidak boleh meninggalkan `Scene` termutasi sebagian (jalankan pada salinan kerja atau pastikan swap-back); `Math.random` dan `Date.now` deterministik; tidak ada kebocoran global JS antar evaluasi (target).
6. **Tauri:** CSP ketat (tidak boleh `null`); izin capability minimal; setiap `#[tauri::command]` yang menerima path/URL wajib memvalidasi masukan.
7. **Tanpa panic di jalur produksi:** `rona-core` tidak boleh memakai `unwrap()`/`expect()`/`panic!` pada input eksternal; kembalikan `Result`. `unwrap`/`expect` hanya untuk invarian yang terbukti dan diberi alasan di komentar. Jangan memakai `panic = "abort"` di profil (MCP mengandalkan `catch_unwind`).
8. **`unsafe`:** wajib komentar `// SAFETY:` yang menyatakan invarian; sedapat mungkin gunakan alternatif aman (`bytemuck`, API FFmpeg aman).
9. **Rahasia:** API key tidak boleh masuk log, scene, atau paket `.rona`.

## 5. Konvensi Kode

- Bahasa dokumentasi dan komentar: **Bahasa Indonesia**; identifier, pesan commit teknis, dan nama API: Inggris.
- Satu file ≈ satu tanggung jawab. File di atas ±1500 baris dipecah (`host.rs` di `rona-script`, `studio.rs`/`lib.rs` di `src-tauri` adalah utang teknis yang diketahui).
- Penamaan ID terbuka: `base:<nama>`, `base:audio/<nama>`, `vendor:<nama>`; ID tidak boleh dipakai ulang dengan semantik berbeda.
- Tambah fitur lewat kontrak terbuka (`EffectDescriptor`/`PackageCatalog`/preset) sebelum mempertimbangkan perubahan enum di core. Jika enum core memang harus berubah, catat alasannya di `SCHEMA_V1.md`.
- Pesan error untuk pengguna/agen harus actionable (apa yang salah dan cara memperbaikinya).
- Setiap bug yang diperbaiki wajib disertai tes regresi di crate terkait.

## 6. Verifikasi Wajib

**Sebelum menyatakan perubahan selesai pada crate yang disentuh:**

```text
cargo test -p <crate>
cargo clippy -p <crate> --all-targets -- -D warnings
```

Khusus `rona-core` (selalu, bahkan bila hanya menyentuh crate hilir yang memengaruhi kontraknya):

```text
cargo test -p rona-core
cargo clippy -p rona-core --all-targets -- -D warnings
```

**Setelah crate hilir disesuaikan:**

```text
cargo check --workspace --all-targets
cargo test --workspace
cargo test -p rona-render --test golden
```

**Aplikasi desktop (workspace terpisah):**

```text
cargo check --manifest-path apps/evetry-studio/src-tauri/Cargo.toml
cd apps/evetry-studio && bun install --frozen-lockfile && bun run build
```

**Khusus perubahan MCP/skrip:** jalankan `cargo test -p rona-mcp -p rona-script`; untuk perubahan protokol, uji manual `rona-mcp-server` dengan `tools/list` dan `tools/call`.

**Prasyarat lingkungan (Windows):** `rona-media` (feature `ffmpeg`) membutuhkan FFmpeg SDK (`FFMPEG_DIR`, DLL di `PATH`) dan LLVM/libclang. Tanpa itu `cargo check --workspace` gagal di `ffmpeg-sys-next`. Itu masalah lingkungan, bukan bug kode; panduan instalasi mengikuti langkah di `.github/workflows/ci.yml`. Crate yang tidak membutuhkan FFmpeg (`rona-core`, `rona-base`, `rona-script`, `rona-mcp`, `rona-ai`) tetap harus diuji tersendiri.

## 7. Checklist Perubahan

- [ ] Tidak menambah sumber kebenaran ganda (bagian 2).
- [ ] Arah dependensi crate tetap benar (bagian 3); `rona-core` tetap tanpa kosakata aplikasi.
- [ ] Input tak tepercaya divalidasi dan ada tes kasus berbahaya (bagian 4).
- [ ] Evaluasi tetap deterministik.
- [ ] Verifikasi bagian 6 lulus untuk semua crate yang disentuh.
- [ ] `SCHEMA_V1.md` / `AGENTS.md` diperbarui jika kontrak atau struktur crate berubah.
