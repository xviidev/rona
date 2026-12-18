# Rona Scripting (ECMAScript / Boa Engine)

Dokumen ini menjelaskan runtime skrip resmi Rona (`rona-script`) berbasis ECMAScript (Boa Engine) yang mengimplementasikan trait `rona_core::ScriptRuntime`.

## 1. Siklus Hidup Skrip (`init()` & `render()`)

1. **`function init()`**: Berjalan **sekali** (`root.script_initialized == false`) saat dokumen dibuka atau diinisialisasi ulang via `run_script_init(&mut root)`. Cocok untuk mengatur metadata paket (`rona.package.set`), kanvas (`rona.doc.set`), mendaftarkan input (`rona.input.add`), dan membuat node permanen (`rona.node.add`).
2. **`function render()`**: Berjalan tiap evaluasi frame (`evaluate_rona`) secara non-destruktif untuk animasi, layout relatif, pembacaan input (`rona.input("key").value`), mutasi properti frame (`rona.node("...").set({...})`), dan pengembalian nilai/override (`return { ... }` atau `rona.export(key, value)`).
3. Kode top-level di luar `init()` / `render()` tidak memutasi dokumen saat `run_init` / `run_eval` (menghindari efek samping tak disengaja saat definisi fungsi).

## 2. Variabel Konteks Bawaan

- `t`: waktu evaluasi saat ini (detik).
- `duration`: durasi efektif dokumen (detik).
- `progress`: `duration > 0 ? clamp(t / duration, 0, 1) : 0`.
- `fps`, `width`, `height`: properti kanvas dokumen.
- `pi`: `Math.PI`.
- Seluruh `inputs` aktif otomatis tersedia sebagai global serta dapat dibaca via `rona.input("key").value`.

## 3. API 5 Namespace (`rona.*`)

- **`rona.package`**: `.id`, `.name`, `.description`, `.author`, `.category`, `.tags`, `.targets`, `.role`, `.schema_version`, `.set({ name, description, author, category, tags, targets, role })`.
- **`rona.doc`**: `.width`, `.height`, `.fps`, `.duration`, `.title`, `.background`, `.set({ width, height, fps, duration, title, background })`.
- **`rona.node`**:
  - `rona.node(id_or_name)` -> Handle node (`.set(patch)`, `.add(kind, props)`, `.remove()`).
  - `rona.node.add(kind_or_spec, props?)` -> membuat node v2 (`ShapeGeometry`, `Text`, `Image`, `Video`, `Audio`, `Empty`, dll.) dan menyisipkannya lewat `rona_core::ops`.
  - `rona.node.list(filter?)` -> daftar seluruh node dokumen.
- **`rona.input`**:
  - `rona.input.add(key, spec_or_default)` -> mendaftarkan `InputDef`.
  - `rona.input(key)` -> Handle input (`.value`, `.default`, `.label`, `.type`, `.set(patch)`, `.remove()`).
  - `rona.input.list()` -> peta seluruh input dokumen.
- **`rona.asset`**:
  - `rona.asset(id_or_name)` / `rona.asset.list(kind?)` -> membaca aset proyek dari `ScriptEvalContext.assets`.
- **`rona.export(key, value)`**: menyimpan override variabel untuk dipakai template `{{key}}` dan binding node.

## 4. Fungsi Bawaan & Keamanan Sandbox

- Matematika & Motion: `sin`, `cos`, `tan`, `abs`, `sqrt`, `pow`, `floor`, `ceil`, `round`, `min`, `max`, `clamp`, `lerp`, `remap`, `ease`, `bezier`, `spring`, `steps`, `ease_in`, `ease_out`, `ease_in_out`.
- String & Koleksi: `len`, `upper`, `lower`, `title`, `trim`, `replace`, `contains`, `join`, `keys`, `values`, `format_num`, `str`, `num`, `bool`, `type_of`, `print`.
- Rich Text: `bold`, `italic`, `underline`, `strike`, `text_color`, `highlight`, `span`.
- Warna & Waktu: `rgb`, `rgba`, `mix_color`, `now`, `format_date`, `format_time`.
- Batas sandbox (`ScriptLimits`): `max_loop_iters` (default `50_000`), `max_recursion` (`64`), `max_stack` (`10_240`).
