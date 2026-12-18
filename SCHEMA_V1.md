# Rona Schema v1 & Arsitektur Inti (`rona-core`)

Dokumen ini adalah kontrak resmi untuk **Rona Schema v1** (skema pra-rilis lama dianggap `v0`). Seluruh pengembangan `rona-core`, `rona-render`, `rona-script`, `rona-workspace`, dan controller eksternal (Tauri, CLI, MCP, AI) wajib mengacu pada spesifikasi ini.

---

## 1. Filosofi Desain

Rona dirancang mengikuti prinsip **microkernel ala Rust (`core` minimal, paket bawaan `base:*` hanyalah konsumen pertama dari pola ekstensi)**:

1. **Minimal, Murni, dan Stateless (`rona-core`)**
   - `rona-core` tidak mengenal nama aplikasi atau tool (`Reel`, `Forma`, `App`, `Page`, `Caption`).
   - Nol *global mutable state* (`OnceLock` dihapus). Seluruh dependensi runtime (`inputs`, `assets`, `script_runtime`) dikirim eksplisit lewat `EvalContext`.
   - Evaluator bersifat deterministik: `(Scene, time, EvalContext) -> RenderPlan`.
2. **Satu Kontrak untuk `base:*` dan `vendor:*`**
   - Efek visual, efek audio, transisi, dan preset animasi **tidak** ditanam sebagai enum tertutup berukuran besar di `rona-core`.
   - Fitur bawaan (`base:*`) memakai struktur data dan mekanisme yang **100% identik** dengan plugin/ekstensi pihak ketiga (`vendor:*`).
3. **Semua adalah `Node` (Komposisi Universal)**
   - Tidak ada `CanvasBackground`, tidak ada `clear_color`, tidak ada `Adjustment`, `ShaderEffect`, atau `Custom` terpisah.
   - Setiap `Node` boleh memiliki `children: Vec<Node>`. Background hanyalah `Node` di urutan bawah (`z: 0`, `width: 100%`, `height: 100%`). Buffer render default adalah transparan.
4. **Satu Sumber Kebenaran (Zero Redundancy)**
   - Ukuran kotak hanya di `Node.frame` (`width`, `height`), bukan di `Content`.
   - Warna/stroke default teks hanya di `Node.style`, bukan di `TextDoc`.
   - Durasi transisi hanya di `Node.timing.duration`, bukan di `Content::Transition`.
   - Binding hanya satu pintu dan *type-safe* via `Bindable<T>`.
   - Pengulangan data ditangani `script` (`for` loop), bukan `RepeatSpec`.

---

## 2. Pemisahan Istilah & Batas Crate

### `Scene` vs `Canvas`
- **`Scene` (`rona-core`)**: Unit dokumen/komposisi ruang-waktu yang berisi dimensi (`width`, `height`), laju bingkai (`fps`), daftar font, definisi input, dan pohon `root: Node`.
- **`Canvas` (`rona-workspace`)**: Ruang kerja/viewport interaktif tak terbatas di viewer Rust (kamera pan/zoom, ruler, grid, smart guides, gizmo, selection overlay) tempat satu atau beberapa `Scene` ditampilkan dan diedit.

### Peta Arsitektur Crate
| Crate | Tanggung Jawab |
|---|---|
| `rona-core` | Model data `Scene` & `Node` (Schema v1), primitif (`Color`, `Vec2`, `Length`, `SizeSpec`, `Bindable<T>`), kontrak `EffectSpec` / `TransitionSpec` / `ScriptRuntime`, validasi, paket `.rona`, dan evaluator deterministik → `RenderPlan`. |
| `rona-base` *(direncanakan)* | Pustaka standar berbasis kontrak terbuka `rona-core`: definisi ID, builder, shader WGSL, transisi standar, dan generator preset animasi (`base:blur`, `base:color_adjust`, `base:crossfade`, `base:fade_in`, dll.). |
| `rona-script` | Implementasi `ScriptRuntime` berbasis ECMAScript (Boa Engine), disuntikkan via `EvalContext`. |
| `rona-render` | Renderer *stateless* dari `RenderPlan` ke tekstur GPU (`wgpu`) atau frame CPU/ekspor. |
| `rona-audio` / `rona-media` | Mixer audio dan backend decode/encode media lintas platform. |
| `rona-workspace` *(target baru)* | Engine editor & viewer native Rust: manajemen state interaksi (selection, hover, camera pan/zoom, hit-testing, gizmo transform/resize/rotate, snapping & smart guides, undo/redo, indeks `NodeId -> ParentId`, command bus). |
| **Controller Eksternal (Tauri / CLI / MCP)** | Bebas memakai framework UI apa saja (React, Svelte, Solid, Vue, dsb.). Mengirim command mutasi ke `rona-workspace` dan menerima event state, sementara viewport + gizmo + guides tetap berjalan native di Rust. |

---

## 3. Spesifikasi Model Data (Schema v1)

`CURRENT_SCHEMA_VERSION = 1` (skema lama dianggap `v0`). Seluruh prefix `Rona*` pada tipe inti dihapus karena sudah berada di dalam namespace crate `rona_core::*`.

### 3.1 `Scene` (Root Dokumen)
```rust
pub struct Scene {
    pub width: u32,
    pub height: u32,
    pub fps: u32,
    pub fonts: Vec<FontSpec>,
    pub inputs: Vec<InputDef>,
    pub root: Node,
}
```
- Buffer awal selalu transparan (`#00000000`).
- Untuk latar solid, gradien, gambar, atau video, tambahkan `Node` sebagai anak `root` (misalnya `role: Some("background")`, `z: 0`, `width: 100%`, `height: 100%`).

### 3.2 `Node` (Unit Pohon Universal)
```rust
pub struct Node {
    pub id: Uuid,
    pub name: String,
    pub role: Option<String>,        // penanda semantik bebas; core tidak memaknainya
    pub visible: bool,
    pub locked: bool,
    pub timing: Timing,              // start, duration (relatif terhadap parent)
    pub frame: Frame,                // position, x, y, width, height, z, flex
    pub transform: Transform,        // scale, rotation, skew, anchor
    pub layout: Option<Layout>,      // None (Free) | Flex | Grid untuk mengatur children
    pub style: Style,                // tampilan visual dasar
    pub audio: Audio,                // kontrol audio dasar
    pub anim: Animation,             // per-property tracks
    pub content: Content,            // muatan node
    pub script: Option<String>,      // skrip ECMAScript opsional (tanpa runtime flag di skema)
    pub children: Vec<Node>,         // semua node boleh punya children
    pub extras: HashMap<String, Value>,
}
```
Field yang **dihapus** dari `Node`: `canvas`, `fonts`, `bindings`, `repeat`, `script_initialized`.

### 3.3 `Frame` vs `Transform` & Layout Hybrid
Pemisahan tegas antara **kotak tata letak (`Frame`)** dan **transformasi affine (`Transform`)**:

```rust
pub struct Frame {
    pub position: PositionMode,      // Flow | Absolute
    pub x: Length,                   // Px | Percent | Auto
    pub y: Length,
    pub width: SizeSpec,             // value + min + max (satu-satunya sumber ukuran kotak)
    pub height: SizeSpec,
    pub z: i32,
    pub flex: FlexItem,              // grow, shrink, basis, align_self
}

pub struct Transform {
    pub scale: Vec2,                 // default (1.0, 1.0)
    pub rotation: f32,               // derajat
    pub skew: Vec2,
    pub anchor: Vec2,                // default (0.5, 0.5)
}
```

**Model Layout Hybrid:**
- Container dengan `layout: None` berjalan dalam mode **bebas (`Free`)**—semua anak ditempatkan berdasarkan `frame.x` / `frame.y`.
- Container dengan `layout: Some(Layout { mode: Flex | Grid, .. })` menyusun semua anak ber-`position: Flow`, sedangkan anak ber-`position: Absolute` keluar dari arus layout dan bebas diposisikan di atas container.

### 3.4 `Style` & `Color`
```rust
pub struct Style {
    pub opacity: f32,
    pub blend_mode: BlendMode,
    pub fills: Vec<Bindable<Paint>>,
    pub strokes: Vec<StrokeSpec>,    // StrokeSpec.paint bertipe Bindable<Paint>
    pub shadows: Vec<ShadowSpec>,    // ShadowSpec.color bertipe Bindable<Color>
    pub corners: CornerSpec,
    pub clip_content: bool,          // memotong children mengikuti frame + corners induk
    pub crop: Option<Edges>,
    pub masks: Vec<MaskSpec>,
}
```
- `style.filters` dan `style.backdrop_filters` **dihapus**—seluruh efek dikelola melalui `Content::Effect`.
- Warna diseragamkan menggunakan satu tipe primitif `Color` (bukan `String` mentah yang tersebar), agar siap untuk interpolasi warna yang akurat dan ruang warna modern.

### 3.5 `Audio`
```rust
pub struct Audio {
    pub muted: bool,
    pub volume: f32,
    pub pan: f32,
    pub fade: AudioFade,             // in_sec, out_sec
}
```
- `AudioEq` hardcoded dihapus dari `Audio`. Efek audio seperti EQ, Reverb, Compressor, atau Noise Reduction menggunakan `Content::Effect` (mis. `"base:audio/eq"`, `"base:audio/reverb"`).

### 3.6 `Content`
```rust
pub enum Content {
    /// Kontainer murni / group / node kustom (via `role` + `extras`).
    Empty,
    /// Bentuk vektor (ukuran kotak mengikuti `Node.frame`).
    Shape(ShapeGeometry),
    /// Teks terpadu (fill & stroke default mengikuti `Node.style`; span hanya override).
    Text(TextDoc),
    /// Gambar raster/SVG (ukuran mengikuti `Node.frame`).
    Image {
        asset_id: Option<Uuid>,
        src: Bindable<String>,
        fit: MediaFit,
        focal: Vec2,
    },
    /// Video (ukuran mengikuti `Node.frame`; suara mengikuti `Node.audio`).
    Video {
        asset_id: Option<Uuid>,
        src: Bindable<String>,
        fit: MediaFit,
        in_point: f64,
        speed: f64,
        reversed: bool,
        loop_media: bool,
        freeze_frame: Option<f64>,
    },
    /// Klip audio murni (volume/pan/fade mengikuti `Node.audio`).
    Audio {
        asset_id: Option<Uuid>,
        src: Bindable<String>,
        in_point: f64,
        speed: f64,
        loop_media: bool,
    },
    /// Efek visual maupun audio berbasis kontrak terbuka (`base:*` = eksternal).
    Effect(EffectSpec),
    /// Transisi dua-target berbasis kontrak terbuka (durasi mengikuti `Node.timing.duration`).
    Transition(TransitionSpec),
}
```

`ShapeGeometry` tidak lagi menyimpan `width`/`height` terpisah untuk `Rect`/`Ellipse`/`Circle`:
- `Rect` (mengikuti `frame.width × frame.height`)
- `Ellipse` (mengikuti `frame.width × frame.height`; lingkaran = rasio 1:1)
- `Polygon { sides, inner_radius, corner_rounding }`
- `Line { from: Vec2, to: Vec2 }`
- `Path { d: Bindable<String>, trim_start, trim_end, trim_offset, fill_rule }`

### 3.7 Kontrak Terbuka `EffectSpec` & `TransitionSpec`
```rust
pub enum ParamValue {
    Float(f32),
    Int(i64),
    Bool(bool),
    Vec2(Vec2),
    Vec3([f32; 3]),
    Vec4([f32; 4]),
    Color(Color),
    String(String),
    Asset(Uuid),
}

pub struct EffectSpec {
    pub id: String,                                  // "base:blur", "base:color_adjust", "base:audio/eq", "vendor:crt"
    pub params: HashMap<String, Bindable<ParamValue>>,
    pub shader: Option<ShaderSource>,                // opsional: WGSL inline/file untuk efek kustom
    pub requires: Vec<String>,                       // tag terbuka: "prev_frame", "depth_map", "audio_spectrum"
}

pub struct TransitionSpec {
    pub id: String,                                  // "base:crossfade", "base:wipe", "vendor:film_burn"
    pub easing: EasingKind,
    pub target_a: Option<Uuid>,
    pub target_b: Option<Uuid>,
    pub params: HashMap<String, Bindable<ParamValue>>,
    pub shader: Option<ShaderSource>,
}
```

**Aturan Eksekusi Tunggal `Content::Effect`:**
- Untuk **efek visual**: memproses piksel yang sudah tergambar sebelumnya di dalam ruang induknya (`parent`), dibatasi oleh `frame` / `corners` / `masks` miliknya sendiri, dengan kekuatan mengikuti `node.style.opacity` dan pencampuran mengikuti `node.style.blend_mode`.
  - Sebagai *child* dari satu node visual → memfilter node induknya saja.
  - Sebagai *sibling* di `Scene`/`Group` (`width: 100%`, `height: 100%`) → berfungsi sebagai *Adjustment Layer*.
  - Dengan `frame` & `corners` tertentu → berfungsi sebagai *Backdrop Blur / Glassmorphism / Censor Box* yang dapat diatur lewat gizmo.
- Untuk **efek audio**: memproses aliran audio milik induknya (atau bus audio dalam container yang sama) sesuai urutan `z`.

### 3.8 `Animation` (Per-Property Track)
```rust
pub struct Animation {
    /// Keyframe terkelompok per property path agar easing & looping independen per channel.
    /// Contoh path: "frame.x", "frame.width", "transform.rotation", "style.opacity",
    /// "audio.volume", "effect.radius", "effect.exposure".
    pub tracks: BTreeMap<String, Track>,
}

pub struct Track {
    pub keyframes: Vec<TrackKeyframe>,
    pub looping: LoopSpec,
}

pub struct TrackKeyframe {
    pub time: f64,
    pub from_end: bool,
    pub value: AnimValue,            // Float(f32) | Color(Color) | Vec2(Vec2)
    pub easing: EasingKind,
}
```
- `MotionPresetKind` (28 enum hardcoded) dan `AnimProp` (39 enum hardcoded) dikeluarkan dari `rona-core`.
- `rona-core` menyediakan konstanta `pub mod prop` (mis. `prop::FRAME_X`, `prop::FRAME_WIDTH`, `prop::TRANSFORM_ROTATION`, `prop::STYLE_OPACITY`) sebagai petunjuk standar, sementara preset animasi hidup di `rona-base` / `rona-workspace` / `rona-script` sebagai generator `Track`.

### 3.9 `Bindable<T>` (Satu Sistem Binding Type-Safe)
- Nilai statis diserialisasi ringkas sebagai nilai polos (`"#FFFFFF"`), sedangkan nilai terikat ke `Scene.inputs` diserialisasi sebagai objek (`{ "$input": "primary_color", "fallback": "#FFFFFF" }`).
- Menjamin keamanan tipe saat kompilasi di Rust sekaligus tetap bersih dan terbaca di JSON.

### 3.10 Evaluasi Stateless & Output untuk Rust Viewer (`RenderPlan`)
```rust
pub struct EvalContext<'a> {
    pub inputs: &'a HashMap<String, Value>,
    pub assets: &'a [ScriptAssetInfo],
    pub script_runtime: Option<&'a dyn ScriptRuntime>,
}

pub fn evaluate_scene(scene: &Scene, time: f64, ctx: &EvalContext<'_>) -> RenderPlan;
```
- `RenderPlan` menghapus `background: Option<ResolvedCanvasBackground>`—hanya memuat `time`, `scene_size`, `items: Vec<RenderItem>`, dan `audio_items: Vec<AudioMixItem>`.
- Setiap `RenderItem` (termasuk node container `Content::Empty` agar dapat dipilih di viewer) mengekspos **`world_matrix`** (`[f32; 6]` affine 2D) dan **`local_bounds` / `world_bounds`** (`Rect2D`), sehingga `rona-workspace` dapat langsung menggambar gizmo, selection box, hit-testing, dan smart guides tanpa menghitung ulang layout.

---

## 4. Rencana Eksekusi Refaktor (Step 2)

1. **Tahap 2.1 — Primitif & Tipe Dasar (`rona-core`):** Tambah `Color`, `ParamValue`, perbarui `Bindable<T>` (untagged JSON), `Frame`, `Transform`, `Layout`, `Style` (hapus `filters`/`backdrop_filters`), `Audio` (hapus `AudioEq`).
2. **Tahap 2.2 — `Scene`, `Node`, `Content`, `EffectSpec`, `TransitionSpec`:** Pisahkan `Scene` dari `Node`, hapus `Rona*` prefix, `CanvasBackground`, `RepeatSpec`, `bindings`, `script_initialized`, `Adjustment`/`ShaderEffect`/`Custom`, dan ukuran ganda di `Content`/`ShapeGeometry`.
3. **Tahap 2.3 — `Animation` (Per-Property `Track`):** Ganti `Keyframe`/`AnimProp`/`MotionPresetKind` menjadi `BTreeMap<String, Track>` + konstanta `prop::*`.
4. **Tahap 2.4 — Evaluator Stateless & `RenderPlan`:** Hapus global `OnceLock` di `script_runtime.rs`, perkenalkan `EvalContext`, ekspos `world_matrix` & `bounds` untuk semua node (termasuk container), dan hapus jalur `ResolvedCanvasBackground`.
5. **Tahap 2.5 — Paket `.rona` v1 & Validasi:** Set `CURRENT_SCHEMA_VERSION = 1`, sesuaikan `Manifest`, `validate.rs`, `ops.rs`, dan `prelude.rs` tanpa kosakata tool (`Reel`/`Forma`/`Caption`/`Page`).
6. **Tahap 2.6 — Unit Test & Invarian Inti:** Verifikasi `cargo test -p rona-core` & `cargo clippy -p rona-core -- -D warnings` hijau penuh (round-trip serde, determinisme, zero `NaN`, validasi, efek visual/audio, layout hybrid, dan track animasi).
