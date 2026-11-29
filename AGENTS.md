# Panduan Arsitektur Rona (`AGENTS.md`)

Dokumen ini adalah acuan wajib bagi setiap agent yang bekerja di repositori **Rona**.

---

## 1. Filosofi Inti: **Everything is Rona (`.rona`)**

Di ekosistem Rona, **Project, Page, Layer, Group, Clip, Text, Element, Template, Transition, ShaderEffect, dan Audio semuanya adalah node `Rona`** yang komposabel (`crates/rona-core/src/`).

- **Satu pohon universal:** `Rona` (`tree.rs`) memiliki `RonaKind`, `RonaTiming`, `RonaPlacement`, `RonaStyle`, `RonaAnimation`, `RonaBody`, `params`, `fonts`, `canvas`, dan `children: Vec<Rona>`.
- **Satu format paket portabel:** `.rona` (`package.rs`) adalah arsip ZIP standar berisi `manifest.json`, `rona.json`, `assets/`, dan `thumbnail.png`.
- Satu file `.rona` dapat berfungsi sebagai template teks animasi ala CapCut, elemen vektor parametrik, transisi, maupun proyek penuh.

---

## 2. Aturan Utama: **Rona-Core First (Kaya & Reusable)**

> **JANGAN menulis fitur inti sebagai kode tunggal hanya untuk satu tool.**

Setiap kali ada kebutuhan fitur baru, tanyakan terlebih dahulu: *"Apakah fitur ini berkaitan dengan struktur node, gaya visual, animasi, tipografi, parameter, atau evaluasi render?"* Jika **YA**, implementasikan di `crates/rona-core/src/`, bukan di `rona-reel`, `rona-app`, `rona-still`, `rona-forma`, atau tool lainnya.

### Pembagian Tanggung Jawab Crate
1. **`crates/rona-core/src/`** *(Sumber Kebenaran Tunggal / Single Source of Truth)*
   - `tree.rs` — Pohon `Rona`, `RonaKind`, `RonaTiming`, `RonaPlacement`, `CanvasSpec`, `FontSpec`.
   - `node.rs` — Semua tipe primitive & media (`RonaBody`: `Empty`, `Rect`, `Circle`, `Ellipse`, `Polygon`, `Line`, `Path`, `Text`, `RichText`, `Image`, `Video`, `Audio`, `Transition`, `ShaderEffect`, `ComponentRef`).
   - `style.rs` — `Bindable<T>`, `Paint` (Solid & Gradient), `StrokeSpec`, `DropShadow`, `InnerShadow`, `BlendMode`, `FilterEffect`, `MaskSpec`, `CropRect`, `ParamDef`.
   - `anim.rs` — `EasingKind` (Bezier, SpringPhysics, Steps, Hold, dll.), `LoopMode`, `Keyframe`, `MotionPreset` (`In`/`Out`/`Loop`), `eval_animation`.
   - `render.rs` — `evaluate_rona(root, time, params) -> RenderPlan` (`RenderItem` + `AudioMixItem`).
   - `package.rs` — Baca/tulis `.rona` (`save_rona`, `load_rona`, `scan_rona_dir`).
   - `rona-core` **harus tetap murni** (tanpa dependensi UI seperti `egui` atau CLI seperti `ffmpeg`).
2. **Crate Tool (`rona-reel`, `rona-still`, `rona-forma`, `rona-spark`, `rona-relay`, `rona-text`, `rona-media`)**
   - Gunakan tipe `Rona` langsung sebagai model data (Rona-Native), bukan membuat struct `Clip`/`Style`/`Keyframe` duplikat per tool.
   - Tool hanya boleh menyimpan **logika alur kerja spesifik tool** dan **state sesi/UI sementara** (`current_time`, `selected_node_id`, `zoom`, `snap_enabled`, `is_playing`, `undo_stack`).
3. **`rona-render` & `rona-app`**
   - Baik **Live Preview** maupun **Video/Image Export** harus mengevaluasi dokumen lewat `evaluate_rona` -> `RenderPlan` yang sama agar hasil preview dan hasil export 100% konsisten.

---

## 3. Aturan Fitur Baru & Legacy Code

- **Fitur baru wajib masuk ke `rona_core::rona` terlebih dahulu** sebelum diekspos ke UI (`rona-app`) atau tool (`rona-reel`, dll.).
- Modul lama di `rona-core` (`scene.rs`, `element.rs`, `template.rs`) hanya dipertahankan sementara demi kompatibilitas mundur selama migrasi. **Jangan** menambah fitur baru ke modul lama tersebut dan **jangan** membuat format file baru di luar `.rona`.
- Setiap perubahan pada `rona-core` atau workspace wajib diverifikasi dengan:
  - `cargo test -p rona-core`
  - `cargo check --workspace`
