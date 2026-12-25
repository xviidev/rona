# Rona Schema v1 & Spesifikasi Model Data (`rona-core`)

Dokumen ini adalah **sumber kebenaran resmi** untuk format dokumen dan kontrak tipe **Rona Schema v1** (`CURRENT_SCHEMA_VERSION = 1`; format pra-rilis lama dianggap `v0`).
Untuk peta crate, aturan keamanan, dan alur kerja verifikasi, lihat **`AGENTS.md`**.

---

## 1. Filosofi Desain

Rona dirancang mengikuti prinsip **microkernel ala Rust** (`rona-core` minimal, pustaka bawaan `rona-base` hanyalah konsumen pertama dari kontrak ekstensi terbuka):

1. **Minimal, Murni, dan Stateless (`rona-core`)**
   - `rona-core` tidak mengenal nama aplikasi atau tool (`Reel`, `Forma`, `App`, `Page`, `Caption`, `Studio`).
   - Nol *global mutable state* (`OnceLock`, `lazy_static`, `static mut`, `thread_local` dilarang di core). Seluruh dependensi runtime (`inputs`, `assets`, `script_runtime`, `text_measurer`) dikirim eksplisit lewat `EvalContext`.
   - Evaluator bersifat murni dan deterministik: `(Scene, time, EvalContext) -> RenderPlan`.
2. **Satu Kontrak untuk `base:*` dan `vendor:*`**
   - Efek visual, efek audio, transisi, dan preset animasi **tidak** ditanam sebagai enum tertutup di `rona-core`.
   - Fitur bawaan (`base:*` di `rona-base`) memakai struktur data dan loader `PackageCatalog` yang **100% identik** dengan paket/ekstensi pihak ketiga (`vendor:*`, `user:*`).
3. **Semua adalah `Node` (Pohon Komposisi Universal)**
   - Tidak ada `CanvasBackground`, `clear_color`, `Adjustment`, `ShaderEffect`, atau `AudioEq` terpisah.
   - Setiap `Node` boleh memiliki `children: Vec<Node>`. Background hanyalah `Node` di urutan bawah (`z: 0`, `width: 100%`, `height: 100%`). Buffer render awal selalu transparan (`#00000000`).
4. **Satu Sumber Kebenaran (Zero Redundancy)**
   - Ukuran kotak hanya di `Node.frame` (`width`, `height`), bukan di `Content`.
   - Transformasi affine hanya di `Node.transform` (`scale`, `rotation`, `skew`, `anchor`).
   - Warna pengisi & garis tepi default teks hanya di `Node.style` (`fills`, `strokes`), bukan di `TextDoc`; `TextSpan` hanya menyimpan override per-span.
   - Durasi transisi hanya di `Node.timing.duration`, bukan di `TransitionSpec`.
   - Binding ke `Scene.inputs` hanya satu pintu dan *type-safe* melalui `Bindable<T>`.
   - Pengulangan data prosedural ditangani oleh `script` (`scene` DOM Tree), bukan `RepeatSpec`.

---

## 2. Pemisahan Istilah & Lapisan Ekosistem

- **`Scene` (`rona-core`)**: Unit dokumen/komposisi ruang-waktu yang berisi dimensi (`width`, `height`), laju bingkai (`fps`), daftar font (`fonts`), definisi input parametrik (`inputs`), dan pohon `root: Node`.
- **`Canvas` (`rona-viewport` / `rona-studio`)**: Viewport interaktif tempat `Scene` ditampilkan dan diedit (kamera pan/zoom, playback clock, ruler, grid, smart guides, seleksi, hit-testing, gizmo transform/warp/vector).
- **Peta Crate Aktif**:
  - `rona-core`: Model data `Scene` & `Node`, primitif, `VectorNetwork`, `PackageCatalog`, validator, paket `.rona`, dan evaluator `evaluate_scene` → `RenderPlan`.
  - `rona-base`: Katalog bawaan `base:*` (efek WGSL single/multi-pass, DSP audio, transisi, template kanvas, preset animasi & warp).
  - `rona-script`: Runtime ECMAScript (`boa_engine`) berbasis `scene` DOM Tree (`ScriptRuntime`).
  - `rona-render`: Renderer *stateless* `RenderPlan` → tekstur GPU (`wgpu`/`vello`) & tipografi (`parley`).
  - `rona-audio` & `rona-media`: Mixer/DSP audio serta decode/encode media (FFmpeg terisolasi di balik feature `ffmpeg`).
  - `rona-export`: Pipeline ekspor video/gambar/SVG/WAV lintas host.
  - `rona-viewport` & `rona-studio`: Runtime preview interaktif agnostik-UI dan engine editor (`StudioCore`) bersama Desktop (Tauri v2) & Web (`rona-wasm`).
  - `rona-ai` & `rona-mcp`: Registry provider AI terbuka dan server Model Context Protocol (`rona-mcp-server`).

---

## 3. Spesifikasi Model Data (Schema v1)

`CURRENT_SCHEMA_VERSION = 1`. Seluruh tipe inti berada langsung di bawah namespace `rona_core::*` (tanpa prefix `Rona*`). Field bernilai default umumnya dihilangkan saat serialisasi JSON (`skip_serializing_if`) agar `scene.json` tetap ringkas dan bersih.

### 3.1 `Scene` (Root Dokumen)

```rust
pub struct Scene {
    pub width: u32,              // default: 1080
    pub height: u32,             // default: 1920
    pub fps: u32,                // default: 30
    pub fonts: Vec<FontSpec>,    // family, rel_path, weight, italic
    pub inputs: Vec<InputDef>,   // parameter publik dokumen (key, label, kind, default_value)
    pub root: Node,              // root container (default: frame = width×height, clip_content = true)
}
```

- `InputKind` mendukung: `Text`, `RichText { features }`, `Color`, `Number { min, max, step }`, `Boolean`, `Select { options }`, `Asset { kinds }`, `Font`, `Vec2`, `Duration`, dan `List { item_fields }`.

### 3.2 `Node` (Unit Pohon Universal)

```rust
pub struct Node {
    pub id: Uuid,
    pub name: String,
    pub role: Option<String>,                // penanda semantik bebas; core tidak mengunci nilainya
    pub visible: bool,                       // default: true
    pub locked: bool,                        // default: false
    pub timing: Timing,                      // start: f64, duration: Option<f64> (relatif thd parent)
    pub frame: Frame,                        // position, x, y, width, height, z, flex
    pub transform: Transform,                // scale, rotation, skew, anchor
    pub layout: Option<Layout>,              // None (Free) | Some(Flex | Grid) untuk menyusun children
    pub style: Style,                        // tampilan visual, mask, & warp mesh
    pub audio: Audio,                        // kontrol audio dasar
    pub anim: Animation,                     // per-property tracks
    pub content: Content,                    // muatan node
    pub script: Option<String>,              // skrip ECMAScript per-node/root opsional
    pub children: Vec<Node>,                 // semua node boleh memiliki children
    pub extras: HashMap<String, Value>,      // metadata ekstensi terbuka
}
```

### 3.3 `Frame`, `Transform`, & Layout Hybrid

Pemisahan tegas antara **kotak tata letak (`Frame`)** dan **transformasi affine 2D (`Transform`)**:

```rust
pub struct Frame {
    pub position: PositionMode,      // Absolute (default) | Flow
    pub x: Length,                   // Px(f32) | Percent(f32) | Auto
    pub y: Length,
    pub width: SizeSpec,             // value: Length, min: Option<f32>, max: Option<f32>
    pub height: SizeSpec,
    pub z: i32,
    pub flex: FlexItem,              // grow, shrink, basis, align_self
}

pub struct Transform {
    pub scale: Vec2,                 // default (1.0, 1.0)
    pub rotation: f32,               // derajat, default 0.0
    pub skew: Vec2,                  // derajat (x, y), default (0.0, 0.0)
    pub anchor: Vec2,                // ternormalisasi, default (0.5, 0.5)
}

pub struct Layout {
    pub mode: LayoutMode,            // Flex (default) | Grid
    pub direction: LayoutDirection,  // Row (default) | Column
    pub align: LayoutAlign,          // Start | Center | End | Stretch
    pub justify: LayoutJustify,      // Start | Center | End | SpaceBetween | SpaceAround | SpaceEvenly
    pub gap: Vec2,
    pub padding: Edges,              // top, right, bottom, left
    pub wrap: bool,
    pub columns: Option<u32>,        // untuk Grid
    pub rows: Option<u32>,           // untuk Grid
}
```

- Container dengan `layout: None` berjalan dalam mode **bebas (`Free`)**—semua anak ditempatkan berdasarkan `frame.x` / `frame.y`.
- Container dengan `layout: Some(Layout)` menyusun semua anak ber-`position: Flow`, sedangkan anak ber-`position: Absolute` keluar dari arus layout dan bebas diposisikan di atas container.

### 3.4 `Style`, `Paint`, `MaskSpec`, & `WarpMesh`

```rust
pub struct Style {
    pub opacity: f32,                        // default: 1.0
    pub blend_mode: BlendMode,               // Normal, Multiply, Screen, Overlay, ..., PlusLighter
    pub fills: Vec<Bindable<Paint>>,
    pub strokes: Vec<StrokeSpec>,            // paint: Bindable<Paint>, width, line_cap, line_join, miter_limit, dash, align
    pub shadows: Vec<ShadowSpec>,            // inset (drop vs inner shadow), color: Bindable<Color>, offset, blur, spread
    pub corners: CornerSpec,                 // radius per-sudut [tl, tr, br, bl]
    pub clip_content: bool,                  // memotong children mengikuti frame + corners induk
    pub crop: Option<Edges>,
    pub masks: Vec<MaskSpec>,                // mask_node_id, kind (Alpha/Luminance/Inverted*), mode (Add/Subtract/Intersect/Exclude), feather, keep_mask_visible
    pub warp: Option<WarpMesh>,              // distorsi permukaan 2D non-destruktif
}
```

- **`Paint`** mendukung `Solid(Color)`, `LinearGradient { start, end, stops }`, `RadialGradient { center, radius, focal, stops }`, dan `ConicGradient { center, start_angle_deg, stops }`.
- **`WarpMesh`** (`cols: u8`, `rows: u8`, `points: Vec<Vec2>`, `intensity: Bindable<f32>`) menyediakan evaluasi permukaan universal (`eval_warp_surface`):
  - `2×2`: Bilinear Quad / Perspective.
  - `(cols - 1) % 3 == 0 && (rows - 1) % 3 == 0` (mis. `4×4`, `7×4`): Piecewise Bicubic Bezier Patch.
  - Ukuran `N×M` lainnya (mis. `3×3`, `5×4`): Bicubic Catmull-Rom halus.
  - Preset bentuk (*Arc, Flag, Bulge, Wave, Perspective*, dll.) dibangun sebagai generator grid di `rona-base`, tanpa enum tertutup di `rona-core`.

### 3.5 `Audio`

```rust
pub struct Audio {
    pub muted: bool,
    pub volume: f32,                 // default: 1.0
    pub pan: f32,                    // -1.0 (kiri) .. 1.0 (kanan), default: 0.0
    pub fade: AudioFade,             // in_sec: f64, out_sec: f64
}
```

- Efek audio lanjutan (EQ, Reverb, Compressor, dll.) direpresentasikan sebagai `Node` ber-`Content::Effect(EffectSpec)` dengan konvensi ID `"*:audio/*"` (mis. `"base:audio/eq"`).

### 3.6 `Content`, `VectorNetwork`, `TextDoc`, & `Composition`

```rust
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Content {
    /// Kontainer murni / group / track / node kustom (via `role` + `extras`).
    Empty,
    /// Bentuk vektor (ukuran kotak mengikuti `Node.frame`).
    Shape(ShapeGeometry),
    /// Dokumen teks kaya terpadu (fill & stroke default mengikuti `Node.style`).
    Text(TextDoc),
    /// Gambar raster atau SVG (ukuran mengikuti `Node.frame`).
    Image {
        asset_id: Option<Uuid>,
        src: Bindable<String>,
        fit: MediaFit,               // Contain (default) | Cover | Fill | None
        focal: Vec2,                 // default (0.5, 0.5)
    },
    /// Klip video (ukuran mengikuti `Node.frame`; suara mengikuti `Node.audio`).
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
    /// Efek visual maupun audio berbasis kontrak terbuka (`base:*` & `vendor:*`).
    Effect(EffectSpec),
    /// Transisi dua-target berbasis kontrak terbuka (durasi mengikuti `Node.timing.duration`).
    Transition(TransitionSpec),
    /// Pre-Comp / nested scene terisolasi untuk komponen multi-layer atau elemen beranimasi.
    Composition {
        element_id: Option<String>,
        scene: Option<Box<Scene>>,
        in_point: f64,
        speed: f64,
        loop_media: bool,
        inputs: HashMap<String, Value>,
    },
}
```

> **Catatan Arsitektur (`Content`):** Enum `Content` sengaja dijaga tertutup pada primitif media/komposisi universal di atas agar renderer, mixer audio, dan layout evaluator memiliki kontrak geometris/temporal yang pasti. Ekstensi fitur baru dilakukan lewat `Content::Effect`, `Content::Transition`, `Content::Composition` (`element_id` di `PackageCatalog`), atau `Content::Empty` dengan `role` + `extras` + `script`.

**Detail Geometri & Teks:**

- **`ShapeGeometry`** (`#[serde(tag = "shape", rename_all = "snake_case")]`):
  - `Rect` dan `Ellipse`: ukuran murni dari `Node.frame`.
  - `Polygon { sides, inner_radius, corner_rounding }`: poligon beraturan atau bintang.
  - `Line { from, to }`: segmen garis di ruang lokal.
  - `Path { d: Bindable<String>, view_box: Option<[f32; 4]>, trim_start, trim_end, trim_offset, fill_rule, network: Option<VectorNetwork> }`: mendukung path SVG sekaligus graf vektor non-destruktif (`VectorNetwork` dengan vertex ber-radius sudut individual, segmen kubik Bezier, operasi boolean/split/weld, dan multi-region face).
- **`TextDoc`**:
  - Menyimpan `spans: Vec<TextSpan>`, tipografi blok (`font_family`, `font_size`, `font_weight`, `italic`, `align`, `vertical_align`, `line_height`, `letter_spacing`, `overflow`, `text_transform`), `background: Option<TextBackground>` (`Box` atau `PerLine`), serta `path: Option<TextPathSpec>` (*Text on Path* di atas kurva SVG `d` dengan `start_offset`, `baseline_offset`, `align`, `side`, `effect`, `fit_to_path`, `flip`).
  - Setiap `TextSpan` mendukung `text: Bindable<String>` (termasuk interpolasi `${...}`), override gaya per-span, serta `timing: Option<SpanTiming>` + `active_style: Option<SpanActiveStyle>` untuk animasi highlight per-kata/per-frasa yang generik.

### 3.7 Kontrak Terbuka `EffectSpec`, `TransitionSpec`, & `PackageCatalog`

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
    pub id: String,                                  // "base:blur", "base:audio/eq", "vendor:crt"
    pub params: HashMap<String, Bindable<ParamValue>>,
    pub shader: Option<ShaderSource>,                // Wgsl { code } | File { path }
    pub requires: Vec<String>,                       // tag kapabilitas: "prev_frame", "depth_map", dll.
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

**Aturan Lingkup `Content::Effect`:**
- **Visual (`!spec.is_audio()`)**:
  - Sebagai *child* dari satu node visual → menempel pada `RenderItem.effects` milik node induknya saja.
  - Sebagai *sibling* di dalam container/`Scene` → memproses piksel layer di bawahnya dalam ruang induk, dibatasi `frame` / `corners` / `masks` miliknya sendiri (*Adjustment Layer* atau *Backdrop Region*), dengan kekuatan `style.opacity` dan `style.blend_mode`.
- **Audio (`spec.is_audio()`, ID mengandung `":audio/"`)**: dirangkai ke `AudioMixItem.effects` untuk dieksekusi oleh DSP chain di `rona-audio`.
- **`PackageCatalog` (`catalog.rs`)**: memuat deskriptor deklaratif (`EffectDescriptor` dengan single/multi-pass `ShaderPassSpec` atau `AudioDspNodeSpec`, `TransitionDescriptor`, `AnimationPresetDescriptor`, `ShapeDescriptor`, `ElementDescriptor`, `TemplateDescriptor`) dengan skema parameter `ParamSchema` yang sama untuk `rona-base` maupun paket eksternal.

### 3.8 `Animation` (Per-Property Track)

```rust
pub struct Animation {
    /// Keyframe terkelompok per property path terbuka.
    /// Contoh: "frame.x", "frame.width", "transform.rotation", "style.opacity",
    /// "audio.volume", "content.trim_end", "effect.radius".
    pub tracks: BTreeMap<String, Track>,
}

pub struct Track {
    pub keyframes: Vec<TrackKeyframe>,
    pub looping: LoopSpec,           // mode: Clamp | Repeat | PingPong, duration, count, fit_to_duration
}

pub struct TrackKeyframe {
    pub time: f64,
    pub from_end: bool,              // bila true, dihitung mundur dari akhir durasi efektif node
    pub value: AnimValue,            // untagged: Float(f32) | Vec2(Vec2) | Color(Color)
    pub easing: EasingKind,          // Linear | Hold | CubicBezier([f32; 4]) | Steps { count, jump_start } | Spring { stiffness, damping, mass }
}
```

- Modul `rona_core::anim::prop` menyediakan konstanta path standar (`FRAME_X`, `TRANSFORM_ROTATION`, `STYLE_OPACITY`, `effect_param("...")`, dst.), sementara kurva/preset bernama dibangun di `rona-base::presets`.

### 3.9 `Bindable<T>` (Satu Sistem Binding Type-Safe)

- Nilai statis diserialisasi langsung sebagai nilai polos (`"#FFFFFF"`, `1.0`), sedangkan nilai terikat ke `Scene.inputs` diserialisasi sebagai objek `{ "$input": "primary_color", "fallback": "#FFFFFF" }`.
- Bila kunci input belum diisi atau tipenya tidak cocok saat evaluasi, resolver selalu jatuh kembali dengan aman ke `fallback` (tanpa panic).

### 3.10 Evaluasi Stateless & `RenderPlan`

```rust
pub struct EvalContext<'a> {
    pub inputs: HashMap<String, Value>,              // dioverlay di atas default Scene.inputs
    pub assets: &'a [ScriptAssetInfo],
    pub script_runtime: Option<&'a dyn ScriptRuntime>,
    pub text_measurer: Option<&'a dyn TextMeasurer>, // hook opsional pengukuran teks presisi (mis. parley)
}

pub fn evaluate_scene(scene: &Scene, time: f64, ctx: &EvalContext<'_>) -> RenderPlan;
pub fn evaluate_scene_simple(scene: &Scene, time: f64) -> RenderPlan;
```

```rust
pub struct RenderPlan {
    pub time: f64,
    pub width: u32,
    pub height: u32,
    pub items: Vec<RenderItem>,
    pub audio_items: Vec<AudioMixItem>,
    pub script_controlled_nodes: HashMap<Uuid, ScriptControlMask>,
}
```

- Setiap `RenderItem` (termasuk container `Content::Empty` agar tetap bisa dipilih/diinspeksi di viewport) memuat `node_id`, `parent_id`, `world_matrix: [f32; 6]`, `local_bounds: Rect2D`, dan `world_bounds: Rect2D` (sudah memperhitungkan deformasi `ResolvedWarpMesh`), sehingga `rona-viewport` dapat menggambar gizmo, hit-testing, dan smart guides 1:1 tanpa menghitung ulang layout.
- Jika `Scene` memiliki `script` aktif dan `script_runtime` disuntikkan, evaluator menjalankannya pada salinan kerja `Scene` sehingga dokumen asli tidak pernah termutasi oleh evaluasi frame.
- *Catatan evolusi:* `ScriptControlMask` saat ini masih berupa bitmask `u32` per-domain untuk mengunci handle gizmo pada sumbu yang ditimpa skrip; migrasinya ke himpunan property path terbuka dijadwalkan agar selaras penuh dengan `Animation.tracks`.

---

## 4. Format Paket Portabel (`.rona`)

Berkas `.rona` adalah arsip ZIP standar (kompresi Deflate) dengan struktur berikut:

| Entri | Wajib | Keterangan |
|---|---|---|
| `manifest.json` | Disarankan (dibuat otomatis saat simpan) | Metadata `Manifest` (`schema_version = 1`, `id`, `name`, `role`, `description`, `author`, `tags`, `category`, `targets`, `width`, `height`, `fps`, `duration`, `created_at`, `updated_at`, `extensions`) |
| `scene.json` | **Wajib** | Dokumen `Scene` Schema v1 dalam UTF-8 JSON |
| `thumbnail.png` | Opsional | Pratinjau PNG paket/proyek |
| `assets/<rel_path>` | Opsional | Byte mentah aset terbundel yang dirujuk oleh `Scene` / `FontSpec` |

**Invarian Keamanan & Kompatibilitas Paket (`package.rs`):**
- Seluruh nama entri ZIP wajib relatif dengan pemisah `/`, tanpa komponen kosong, `.`, `..`, `\`, `:`, atau karakter kontrol.
- Dekompresi dibatasi oleh `MAX_PACKAGE_ENTRIES` (`100_000`), `MAX_JSON_ENTRY_BYTES` (`256 MiB`), `MAX_ASSET_ENTRY_BYTES` (`1 GiB`), dan `MAX_PACKAGE_TOTAL_BYTES` (`4 GiB`) untuk mencegah *zip-bomb*.
- Memuat paket dengan `manifest.schema_version > CURRENT_SCHEMA_VERSION` wajib ditolak dengan `RonaError::InvalidPackage`.
- Penyimpanan ke disk (`save_package`) dilakukan secara atomik melalui berkas sementara `.rona.tmp` + `sync_all` + `rename` (dan membersihkan `.rona.tmp` bila gagal).
