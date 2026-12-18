# Panduan Arsitektur Rona (`AGENTS.md`)

Dokumen ini adalah acuan wajib bagi setiap agent dan engineer yang bekerja di repositori **Rona**. Untuk spesifikasi lengkap model data, baca **`SCHEMA_V1.md`**.

## 1. Filosofi Inti: **Minimal Core, Universal `Node`, `base:*` = Pola `vendor:*`**

Rona dirancang seperti arsitektur `core` + modul ekstensi:

- **`rona-core` adalah microkernel murni dan stateless:** Tidak mengenal nama aplikasi/tool (`Reel`, `Forma`, `App`, `Page`, `Caption`) dan tidak memiliki *global mutable state* (`OnceLock`).
- **Satu unit pohon universal (`Node`):** Semua entitas di dalam `Scene`—background, container, grup, bentuk vektor, teks, gambar, video, audio, efek visual/audio, maupun transisi—adalah `Node` yang semuanya boleh memiliki `children: Vec<Node>`.
- **`base:*` memakai kontrak yang sama dengan ekstensi `vendor:*`:** Efek visual/audio (`Content::Effect(EffectSpec)`), transisi (`Content::Transition(TransitionSpec)`), dan preset animasi memakai ID terbuka (`"base:*"`, `"vendor:*"`) + `params` + shader WGSL opsional. Menambah efek/transisi/preset baru tidak pernah memerlukan perubahan enum di `rona-core`.
- **Satu format paket portabel (`.rona`):** Arsip ZIP standar berisi `manifest.json` (`schema_version = 1`), `scene.json`, `assets/`, dan `thumbnail.png`.

## 2. Konvensi Wajib Schema v1

- **Istilah:**
  - Gunakan **`Scene`** untuk unit dokumen/komposisi di `rona-core` (`width`, `height`, `fps`, `fonts`, `inputs`, `root: Node`).
  - Cadangkan **`Canvas`** untuk viewport interaktif (pan/zoom, ruler, guides, gizmo) di `rona-workspace`.
- **Sumber kebenaran tunggal (dilarang membuat duplikasi):**
  - Ukuran kotak hanya di `Node.frame` (`width`, `height`), bukan di `Content` (`ShapeGeometry`, `Image`, `Video`).
  - Transformasi affine (`scale`, `rotation`, `skew`, `anchor`) terpisah di `Node.transform`.
  - Background hanyalah `Node` biasa (tidak ada `CanvasBackground` maupun `clear_color`).
  - Fill & stroke default teks hanya di `Node.style`, sementara `TextSpan` hanya menyimpan override per-span.
  - Efek visual & audio hanya lewat `Content::Effect(EffectSpec)` (tidak ada `style.filters`, `style.backdrop_filters`, `Adjustment`, `ShaderEffect`, atau `AudioEq` hardcoded).
  - Durasi transisi hanya di `Node.timing.duration`.
  - Binding hanya satu sistem *type-safe* via `Bindable<T>` (tidak ada `node.bindings` maupun `RepeatSpec`).
  - Animasi menggunakan **per-property `Track`** (`BTreeMap<String, Track>`) dengan property path terbuka.
- **Evaluasi murni:** Selalu gunakan `evaluate_scene(&scene, t, &eval_ctx)` dengan `EvalContext` eksplisit (nol state global).

## 3. Batas Tanggung Jawab Crate

1. **`rona-core`** *(Pure Rust, nol dependensi UI/GPU/FFmpeg/ML)*: Model data `Scene` & `Node`, primitif (`Color`, `Vec2`, `Length`, `SizeSpec`, `Bindable<T>`), kontrak `EffectSpec` / `TransitionSpec` / `ScriptRuntime`, validasi, paket `.rona`, dan evaluator deterministik → `RenderPlan` (mengekspos `world_matrix` & `bounds` untuk semua node demi gizmo/guides).
2. **`rona-base`** *(target)*: Definisi ID, builder, shader WGSL, transisi, dan generator preset animasi standar di atas kontrak terbuka `rona-core`.
3. **`rona-script`**: Implementasi `ScriptRuntime` (Boa/ECMAScript) yang disuntikkan melalui `EvalContext`.
4. **`rona-render`**: Renderer *stateless* `RenderPlan` → tekstur GPU (`wgpu`) / frame CPU.
5. **`rona-audio` & `rona-media`**: Mixer audio dan backend media lintas platform (FFmpeg terisolasi di balik feature flag).
6. **`rona-workspace`** *(target baru)*: Engine editor & viewer native Rust (selection, camera pan/zoom, hit-testing, gizmo, snapping/smart guides, undo/redo, command bus).
7. **Controller Eksternal (Tauri UI / CLI / MCP / AI)**: Berkomunikasi dengan `rona-workspace` melalui command/event; bebas memilih stack UI tanpa memengaruhi `rona-core`.

## 4. Verifikasi Wajib

Sebelum menyatakan perubahan selesai pada crate yang disentuh:
- `cargo test -p rona-core`
- `cargo clippy -p rona-core -- -D warnings`
- Setelah crate hilir disesuaikan: `cargo check --workspace` dan `cargo test -p rona-render --test golden`
