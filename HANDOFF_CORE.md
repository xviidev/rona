# Handoff: Refaktor `rona-core` ke Schema v1 (Minimal Core)

Acuan spesifikasi lengkap ada di **`SCHEMA_V1.md`** dan **`AGENTS.md`**.

## 1. Arah Baru (Disepakati 2026-12-18)
- Skema saat ini direset menjadi **Schema v1** (`CURRENT_SCHEMA_VERSION = 1`; bentuk pra-rilis lama dianggap `v0`).
- Target produk bukan mempertahankan `rona-app` (egui) lama, melainkan membangun ekosistem **Tauri + `rona-workspace` (viewer Rust dengan gizmo, guides, controller bus) + controller luar bebas**.
- `rona-core` dimurnikan menjadi **microkernel minimal ala Rust**:
  - `Scene` (root dokumen: `width`, `height`, `fps`, `fonts`, `inputs`, `root: Node`) + pohon universal `Node` (semua `Node` punya `children: Vec<Node>`).
  - Tidak ada prefix `Rona*`, tidak ada `CanvasBackground` / `clear_color`, tidak ada `RepeatSpec`, `bindings`, `script_initialized`, `Adjustment`, `ShaderEffect`, `Custom`, `AudioEq`, `MotionPresetKind`, maupun `AnimProp` enum tertutup.
  - `Frame` (`position`, `x`, `y`, `width`, `height`, `z`, `flex`) dipisah dari `Transform` (`scale`, `rotation`, `skew`, `anchor`); ukuran kotak satu pintu di `Frame`.
  - Efek visual & audio memakai kontrak terbuka `Content::Effect(EffectSpec)` (`id`, `params`, `shader`, `requires`), dan transisi memakai `Content::Transition(TransitionSpec)`—fitur `base:*` memakai pola 100% sama dengan ekstensi eksternal.
  - Animasi memakai **per-property `Track`** (`BTreeMap<String, Track>`) dengan property path terbuka.
  - Evaluator 100% *stateless* melalui `EvalContext` (hapus `OnceLock` global di `script_runtime.rs`), dan `RenderItem` mengekspos `world_matrix` + `bounds` untuk seluruh node (termasuk container) demi gizmo & smart guides di `rona-workspace`.

## 2. Checklist Eksekusi Step 2 (`rona-core` v1)
- [x] **2.1 Primitif & Gaya:** Tambah `Color`, `ParamValue`; `Bindable<T>` seragam & untagged JSON; `Frame` & `Transform`; `Style` tanpa `filters`/`backdrop_filters`; `Audio` tanpa `AudioEq`.
- [x] **2.2 `Scene`, `Node`, `Content`:** Bangun `Scene` & `Node` baru, `Content` tanpa ukuran ganda / `TextDoc` tanpa fill/stroke ganda, `EffectSpec` & `TransitionSpec` terbuka.
- [x] **2.3 `Animation`:** Pindah ke `BTreeMap<String, Track>` + konstanta `prop::*`.
- [x] **2.4 Evaluator Stateless & `RenderPlan`:** Hapus global `OnceLock`, tambah `EvalContext`, hapus `ResolvedCanvasBackground`, ekspos `world_matrix` & `bounds` untuk semua node.
- [x] **2.5 Paket `.rona` v1, Ops & Validasi:** Set `CURRENT_SCHEMA_VERSION = 1`, bersihkan kosakata tool (`Reel`/`Forma`/`Caption`/`Page`), rapikan `prelude.rs` & `pub(crate)`.
- [x] **2.6 Verifikasi `rona-core`:** `cargo test -p rona-core` & `cargo clippy -p rona-core -- -D warnings` lulus penuh (round-trip serde, determinisme, zero `NaN`, validasi).

## 3. Tahap Lanjutan (Setelah `rona-core` v1 Hijau)
- Sesuaikan `rona-script`, `rona-render`, `rona-audio`, `rona-files`, dan `rona-mcp` ke API `rona-core` v1.
- Pisahkan pustaka standar (`rona-base`: efek, transisi, dan generator preset standar di atas kontrak terbuka `rona-core`).
- Bangun `rona-workspace` (viewer Rust + gizmo + guides + command bus) dan integrasi Tauri.
