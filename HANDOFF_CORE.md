# Handoff: Penyempurnaan `rona-core` (skema v2)

Dokumen serah-terima untuk model/engineer lain. Baca `AGENTS.md` dulu (catatan: sebagian isinya **sudah usang**, lihat §6).

## 1. Tujuan
`rona-core` harus menjadi model dokumen + evaluator **murni dan netral-aplikasi** yang bisa dipakai aplikasi video maupun gambar apa pun. Core tidak boleh mengenal Reel, Forma, atau App. Keluarannya adalah `RenderPlan` yang deterministik; renderer (`rona-render`), media (`rona-media`), dan tool menyesuaikan diri dengan core, bukan sebaliknya.

## 2. Kondisi saat ini (diverifikasi 2026-12-18)
| Crate | Status |
|---|---|
| `rona-core` | `cargo test -p rona-core`: **43 lulus, 0 gagal** |
| `rona-files` | `cargo check`: 0 error |
| `rona-ai` | `cargo check`: 0 error |
| `rona-render` | **33 error** (belum mengikuti API baru) |
| `rona-forma`, `rona-reel`, `rona-mcp` | **34 error masing-masing**. Dugaan (belum dibuktikan): sebagian besar turunan dari error `rona-render` |
| `rona-app`, `rona-media` (FFmpeg) | **Belum bisa dicek** di mesin ini: FFmpeg tidak terpasang (`FFMPEG_DIR` tidak diset). Verifikasi di mesin yang punya FFmpeg atau CI |
| Golden test | **Belum dijalankan** |

Jangan menyatakan "selesai" sebelum seluruh §5 hijau.

## 3. Perubahan yang sudah dilakukan
Dikerjakan dalam dua gelombang: (a) oleh asisten pada sesi ini, (b) oleh pemilik repo setelahnya. Gelombang (b) tidak saya tulis ulang; ringkasan di bawah berdasarkan pembacaan file saat ini.

### 3a. Dikerjakan asisten
- `app.rs` (AppSpec, IPC) dan `presets.rs` dipindah dari core ke `rona-files`. `manifest.app` diganti ekstensi generik: `RonaManifest.extensions: HashMap<String, Value>` (`#[serde(flatten)]`) + `extension::<T>(key)` / `with_extension`.
- `RonaTarget` diubah dari enum (`Reel/Forma/App`) menjadi tag terbuka `RonaTarget(Cow<'static,str>)`, dengan `from_static` / `new`. Konstanta nama tool ada di `rona-files/src/targets.rs`. `supports_target` menerima `&RonaTarget`.
- `ops::insert_node` dibuat netral-tool lewat konsep *slot* (`extra["slot"]`, alias lama `extra["track_kind"]`, nilai `default`), bukan lagi mengenal "Reel/Forma".
- `RepeatSpec` (`columns`, builder), `LayoutSpec` (`justify`, `wrap`, builder), evaluasi flex/wrap/space-* di `render`, audio hierarkis (`volume`/`pan`/`eq` diwariskan dari induk; video menghasilkan `AudioMixItem`), `validate.rs`, `prelude.rs`, dan pemecahan `render`/`script` menjadi submodul + penghapusan dependensi `tracing` yang tak terpakai.

### 3b. Dikerjakan pemilik repo (terbaca dari kode)
- `primitives.rs`: `Vec2`, `Edges`, `Length`, `SizeSpec`, `PositionMode`, `FlexItem`, `FlexAlign`, `CornerSpec`.
- `RonaPlacement` dirombak (`position`, `x/y: Length`, `z`, `width/height: SizeSpec`, `scale/skew/anchor: Vec2`, `rotation`, `flex`).
- `RonaKind` dihapus dari struct `Rona`.
- `RonaBody` memakai `ShapeGeometry` (menggantikan `Rect/Circle/Ellipse/Polygon/Line/Path`); hasil evaluasi: `ResolvedNodeBody::Shape(ResolvedShapeGeometry)`.
- `RonaAudio` memakai `AudioFade { in_sec, out_sec }`; style memakai `ShadowSpec`, `DashSpec`.
- Interpreter skrip (~226 KB) **dihapus** dan diganti kontrak `script_runtime.rs` (`ScriptRuntime`, rencana Boa/ECMAScript). `dsl.md` dan test skrip ikut terhapus.
- `render/` dipecah: `geometry`, `matrix`, `template`, `types`, `tests`.

## 4. Pekerjaan tersisa (urut prioritas)

### P0 — Workspace harus build
1. **`rona-render`** (33 error). Kelompok:
   - `compositing.rs:316`: salah sintaks, `ResolvedShapeGeometry` terselip di daftar parameter fungsi (`body: ResolvedNodeBody, ResolvedShapeGeometry,`).
   - `ResolvedNodeBody::{Rect,Circle,Ellipse,Polygon,Path,Line}` tidak ada lagi → pakai `ResolvedNodeBody::Shape(ResolvedShapeGeometry::…)` (lokasi: `svg/mod.rs`, `pipeline/compositing.rs`, `vector/shapes.rs`).
   - `ResolvedShapeGeometry::Line` memakai `{from, to}`, bukan `x1,y1,x2,y2`.
   - `RonaStyle.drop_shadows` / `inner_shadows` → `ShadowSpec` (field `offset_x/offset_y` sudah berubah).
   - `StrokeSpec.dash_array` / `dash_offset` → `DashSpec`.
   - `ResolvedTextSpan.offset_x/offset_y` → `offset` (Vec2) (`text/layout.rs`).
   - `render_media_bg_item(...)` kini meminta 18 argumen, pemanggil memberi 17 (`compositing.rs` baris ~108, 143, 274).
2. Setelah `rona-render` hijau, jalankan ulang `cargo check` untuk `rona-forma`, `rona-reel`, `rona-mcp`; perbaiki sisa error. Lalu `rona-app` (butuh FFmpeg).
3. Perbaiki juga `crates/rona-render/tests/golden.rs` (sudah dimodifikasi; pastikan kompilasi) dan test yang memakai `LayoutSpec { .. }` / `RepeatSpec { .. }` literal (gunakan `..Default::default()`).

### P0 — Migrasi skema (risiko tertinggi bagi pengguna)
4. Naikkan `CURRENT_SCHEMA_VERSION` ke **2** bila belum. Lengkapi `migrate_rona_value` untuk semua bentuk v1: `kind` (hapus), `placement.x/y/x_ratio/y_ratio/width/width_ratio/scale_x/scale_y/rotation_deg/skew_x/skew_y/anchor_x/anchor_y/z_index`, `audio.fade_in/fade_out`, `style.drop_shadows/inner_shadows`, `dash_array/dash_offset`, body `rect/circle/ellipse/polygon/line/path`, span `offset_x/offset_y`, `extra.track_kind`.
5. Test wajib: muat semua `.rona` bawaan versi lama (elemen, template di `rona-files`) → migrasi → bandingkan hasil `evaluate_rona`/golden dengan sebelum migrasi.

### P1 — Mengembalikan yang hilang
6. Pulihkan test skrip lama dari git (`git show HEAD:crates/rona-core/src/script/tests.rs`, dan `dsl.md`) ke crate runtime yang baru (mis. `rona-script`), disesuaikan dengan API Boa. Jangan dibuang.
7. Tambah golden test untuk: layout `justify`/`wrap`, `repeat` grid (`columns`), audio hierarkis, ukuran berbasis rasio (`Length`).

### P1 — Arsitektur
8. Hilangkan state global di `script_runtime.rs` (`ACTIVE_RUNTIME`, `PROJECT_ASSETS` berbasis `OnceLock`). Kirim runtime dan aset lewat parameter konteks evaluasi. Global boleh tetap ada hanya sebagai lapisan kenyamanan.
9. Pindahkan sisa kosakata tool keluar dari core: `default_elements_dir`/`default_templates_dir`/`default_rona_dir` (jalur "Evetry"), `build_caption_clips_from_words` + `CaptionStyle` + `WordTimestamp` (→ `rona-reel`), `new_page`/`page_spec` (→ `rona-forma`). Hasil akhir: core tidak menyebut Reel/Forma/Page/Caption.
10. `ops::slot_of` masih memakai `RonaKind::Page` dan alias `track_kind` (dari tahap saya). Setelah `RonaKind` dihapus, pastikan `ops.rs`, `helpers.rs`, `validate.rs` tidak memakai tipe yang sudah tak ada; ganti ke penanda slot murni (`extra["slot"]`) dan migrasi `track_kind` di langkah 4.
11. Definisikan API publik stabil: `prelude` untuk konsumen; sisanya `pub(crate)`.

### P2 — Kebersihan & kualitas
12. Dokumentasi: perbarui `AGENTS.md` (§6); pindahkan `crates/rona-core/app.md` ke `rona-files`; perbaiki encoding header `lib.rs` (`â€”` → `—`, simpan UTF-8).
13. Bersihkan warning: impor tak terpakai di `render/mod.rs`, dependensi tak terpakai (`resvg` di `rona-reel`), `unused variable tr` di `rona-reel/src/lib.rs:1356`.
14. Tambah test inti: round-trip serde tiap varian `ShapeGeometry`; determinisme `evaluate_rona` dan tidak ada `NaN`; satu test per `ValidationCode`.
15. CI: jalankan seluruh perintah §5 + `cargo clippy --workspace -- -D warnings`.

## 5. Kriteria selesai (semua harus hijau)
```
cargo check --workspace
cargo test -p rona-core -p rona-ai -p rona-mcp -p rona-forma
cargo test -p rona-render --test golden        # UPDATE_GOLDEN=1 hanya untuk perubahan visual yang disengaja
cargo check -p rona-media --no-default-features && cargo check -p rona-reel --no-default-features
```
Tambahan: test migrasi v1→v2 lulus; `rona-core` tidak berisi kata Reel/Forma/App/Page/Caption di kode non-test (`rg -i "reel|forma|caption" crates/rona-core/src`).

## 6. `AGENTS.md` yang usang (wajib diperbarui)
Masih menyebut `RonaKind`, `script.rs`, `RonaBody::Rect/Circle/...`, `ParamDef`-era, dan `rona-core` mengandung interpreter skrip. Sesuaikan dengan: tanpa `RonaKind`, `ShapeGeometry`, kontrak `script_runtime`, primitif `primitives.rs`, `RonaTarget` terbuka, dan aturan "core tidak mengenal tool".

## 7. Jebakan lingkungan (dari pengalaman sesi ini)
- Windows + PowerShell. File sumber memakai **CRLF** di banyak tempat; `-replace`/`.Replace` dengan `` `n `` sering gagal diam-diam. Gunakan alat edit file, atau regex `\r?\n`.
- `cargo` menulis progres ke stderr, sehingga PowerShell melaporkan exit code 1 walau build sukses. Baca teks `Finished`, bukan hanya exit code.
- Jangan menjalankan dua `cargo` bersamaan pada `target/` yang sama saat mengedit file.
- FFmpeg tidak terpasang di mesin pengembangan ini → `cargo check --workspace` penuh dan `rona-app` tidak bisa diverifikasi di sini.
- Git working tree sangat kotor (±62 file). Buat commit/branch pengaman sebelum melanjutkan, agar bisa membandingkan dengan `git diff`.

## 8. Urutan kerja yang disarankan
`P0.1 → P0.2 → P0.3 → P0.4–5 → P1.6–7 → P1.8–11 → P2`. Verifikasi dengan `cargo check` setiap selesai satu kelompok, jangan menumpuk perubahan.
