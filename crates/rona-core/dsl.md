# Rona Mini DSL

Rona Mini DSL adalah bahasa skrip dan ekspresi ringan yang tertanam 100% pure Rust di dalam `rona-core` tanpa dependensi eksternal dan tanpa perubahan pada `rona-render`. Bahasa ini berjalan konsisten di Windows, Linux, macOS, Android, maupun WASM.

## 1. Di Mana DSL Bisa Dipakai

1. **Skrip Dokumen (`Rona.script`) — Siklus Hidup `fn init()` & `fn render()`**
   - `fn init()` berjalan **sekali** saat dokumen dibuka (atau saat tombol **Jalankan** ditekan). Cocok untuk mengatur metadata paket (`rona.package.set`), ukuran/pengaturan kanvas (`rona.doc.set`), inisialisasi node permanen (`rona.node`), dan mendaftarkan skema input (`rona.input.add("key", { ... })`).
   - `fn render()` berjalan otomatis setiap evaluasi/frame (`evaluate_rona`) secara dinamis dan non-destruktif untuk layout relatif, animasi, dan pemetaan nilai `rona.input("key").value`. Semua variabel yang dideklarasikan di dalam `fn render()` tetap tersedia untuk binding `{{var}}`.
   - Kode top-level di luar `fn init()` / `fn render()` tidak dijalankan otomatis saat render sistem, tetapi tetap dieksekusi di konsol editor saat menekan tombol **Jalankan** untuk eksperimen cepat.
2. **Binding Properti Node (`node.bindings`)**
   Selain nama input polos (`"judul"`), binding properti (`x`, `y`, `opacity`, `visible`, `scale_x`, dll.) mendukung ekspresi langsung seperti `"540 + sin(t * 3) * 18"` atau `"stok > 0 && tampil_badge"`.
3. **Template Teks & Rich Text (`{{ ... }}`)**
   Node teks menggunakan sintaks `{{ ... }}`. Placeholder polos (`{{nama}}`, `{{upper(nama)}}`) berjalan lewat fast-path, sementara ekspresi kompleks (`{{format_num(harga * qty)}}`, `{{bold("Promo")}}`, `{{text_color("Rona", "#f5b33d")}}`, `{{if (stok > 0) { "Tersedia" } else { "Habis" }}}`) dievaluasi oleh DSL.

## 2. Sintaks Dasar

- **Blok**: menggunakan `{ ... }`.
- **Pemisah statement**: baris baru (newline) otomatis memisahkan statement; `;` bersifat opsional.
- **Komentar**: `// satu baris` dan `/* multi baris */`.
- **Kurung kondisi/loop**: `(...)` pada `if`, `while`, dan `for` bersifat opsional (`if (x > 0) { ... }` dan `if x > 0 { ... }` sama-sama valid).
- **Keyword (11 + literal)**: `var`, `fn`, `return`, `if`, `else`, `for`, `in`, `while`, `break`, `continue`, serta literal `true`, `false`, `null`. Operator logika mendukung `&&`/`and`, `||`/`or`, dan `!`/`not`.
- **Editor**: tekan `Ctrl+Space` kapan saja untuk memicu autocomplete secara manual.

### Variabel (`var`)
Semua variabel bersifat **dinamis** dan **mutable** dengan **value semantics** (assign `var b = a` menyalin nilai).

```text
var harga = 45000
var badge = null
if (harga > 40000) {
    badge = "Premium"
}
```

### Contoh Lengkap (`fn init()` & `fn render()`)
```text
fn init() {
    rona.package.set({
        name: "Template Promo",
        author: "Rona",
        category: "Social",
        tags: ["promo", "vertical"],
        targets: ["forma", "reel"]
    })

    rona.doc.set({
        width: 1080,
        height: 1920,
        fps: 30,
        background: "#0f1117"
    })

    rona.input.add("title", {
        label: "Judul Utama",
        type: "text",
        default: "Halo Rona",
        group: "Konten"
    })
}

fn render() {
    var judul = rona.input("title").value
    var hero = rona.node("hero")
    if (hero != null) {
        rona.node("sub").set({ x: hero.x, y: hero.y + 80, text: upper(judul) })
    }
}
```

### Percabangan (`if / else`)
`if` dapat dipakai sebagai statement maupun ekspresi yang mengembalikan nilai:

```text
var status = if (stok > 0) { "Tersedia" } else { "Habis" }
```

### Perulangan (`for ... in` & `while`)
Satu bentuk `for ... in` menangani list, map, dan rentang angka:

```text
// Iterasi isi list
for (var item in daftar) { ... }

// Iterasi key map
for (var key in peta) {
    var val = peta[key]
}

// Iterasi rentang angka (0..5 = 0..4, 0..=5 = 0..5)
for (var i in 0..5) { ... }

// While dengan break / continue
while (x < 10) {
    x += 1
}
```

## 3. Tipe Data & Aturan Operasi

Tersedia **6 tipe data**:
- `number` (`f64`)
- `string` (`"..."` atau `'...'`)
- `boolean` (`true`, `false`)
- `null`
- `list` (`[1, "dua", true]`)
- `map` (`{ nama: "Kopi", harga: 25000 }`)

### Aturan Ketat (Strict) + Concat `+`
- Operator aritmetika (`-`, `*`, `/`, `%`) dan perbandingan (`<`, `<=`, `>`, `>=`) bersifat **strict** (tidak ada konversi diam-diam dari string ke angka; `"10" - 2` menghasilkan error).
- Kesetaraan (`==`, `!=`) bersifat **strict** terhadap tipe (`"10" == 10` menghasilkan `false`).
- Khusus operator `+`:
  - `number + number` -> penjumlahan angka.
  - Jika salah satu sisi adalah `string`, sisi lain otomatis diformat ke string (`"Total: " + 5` -> `"Total: 5"`).
  - `list + list` -> menggabungkan dua list.

## 4. Variabel Konteks Bawaan

Saat dijalankan melalui `evaluate_rona`, variabel berikut otomatis tersedia:
- `t` — waktu evaluasi saat ini dalam detik (`number`).
- `duration` — durasi efektif dokumen dalam detik (`number`).
- `progress` — progres animasi ternormalisasi `0.0..=1.0` (`number`).
- `pi` — konstanta matematika $\pi$ (`3.141592653589793`).
- Seluruh `inputs` dokumen dapat diakses via `rona.input("key").value` maupun langsung sebagai variabel global.

## 5. API 5 Namespace (`rona.*`)

Seluruh API proyek terorganisasi rapi dalam 5 namespace seragam tanpa alias warisan:

### `rona.package` — Metadata Paket & Template (`.ronapkg`)
- Properti baca langsung: `rona.package.id`, `.name`, `.description`, `.author`, `.category`, `.tags`, `.targets`, `.kind`, `.schema_version`.
- `rona.package.set({ name, description, author, category, tags, targets, kind })` — mengatur metadata paket (otomatis terbaca oleh `RonaManifest::from_root` saat ekspor `.ronapkg`).

### `rona.doc` — Dokumen & Kanvas
- Properti baca langsung: `rona.doc.width`, `.height`, `.fps`, `.duration`, `.title`, `.background`.
- `rona.doc.set({ width, height, fps, duration, title, background })` — mengubah pengaturan kanvas secara permanen di `fn init()`, atau dinamis per-frame di `fn render()`.

### `rona.node` — Node & Hierarki
- `rona.node("id_atau_nama")` — mengembalikan **Node Handle** dengan seluruh properti skema `Rona` (`x`, `y`, `width`, `height`, `opacity`, `visible`, `placement`, `style`, `body`, `timing`, `anim`, `children`, dll.) serta method:
  - `.set({ ... })` — mengubah properti node (**chainable**; permanen di `fn init()`, dinamis di `fn render()`).
  - `.add(kind, props)` — menambahkan node anak langsung ke dalam node tersebut (mengembalikan Node Handle anak).
  - `.remove()` — menghapus node (permanen di `fn init()`, menyembunyikan di `fn render()`).
- `rona.node.add(kind, props)` — membuat node baru di root dokumen (mendukung `"rect"`, `"circle"`, `"ellipse"`, `"text"`, `"image"`, `"path"`, `"polygon"`, `"group"`, `"video"`, `"audio"`, `"shader_effect"`, `"adjustment"`, `"component_ref"`).
- `rona.node.list(kind?)` — mengembalikan list seluruh node dokumen (opsional filter `kind`, mis. `"text"`).

### `rona.input` — Skema & Nilai Input
- `rona.input.add("key", { label, type, default, group, description, min, max, step, options })` — menambahkan/mendaftarkan skema input baru di dalam `fn init()` (simetris dengan `rona.node.add`).
  - Tipe input yang didukung: `"text"`, `"rich_text"`, `"number"`, `"boolean"`, `"color"`, `"select"`, `"duration"`, `"asset"`, `"font"`, `"vec2"`, `"list"`.
- `rona.input("key")` — mengembalikan **Input Handle** dengan:
  - `.value`, `.default`, `.label`, `.type` — membaca nilai aktif dan metadata input.
  - `.set({ ... })` — mengubah spesifikasi/metadata input.
  - `.remove()` — menghapus input dari dokumen.
- `rona.input.list()` — mengembalikan daftar seluruh input yang tersedia pada dokumen.

### `rona.asset` — Aset Media Proyek
- Terhubung langsung ke seluruh aset yang sudah diimpor ke proyek Rona — **termasuk aset yang belum diletakkan sebagai node di kanvas/timeline**.
- `rona.asset("id_atau_nama")` — mengembalikan objek `{ id, name, kind, width, height, duration }` atau `null`.
- `rona.asset.list(kind?)` — mengembalikan list seluruh aset proyek (opsional filter `"image"`, `"video"`, `"audio"`, `"font"`, `"element"`).

## 6. Fungsi Bawaan

- **Matematika & Motion**: `pi`, `sin(x)`, `cos(x)`, `tan(x)`, `abs(x)`, `sqrt(x)`, `pow(a, b)`, `floor(x)`, `ceil(x)`, `round(x)`, `min(a, b)`, `max(a, b)`, `clamp(v, lo, hi)`, `lerp(a, b, t)`, `remap(v, in_min, in_max, out_min, out_max)`, `ease(t, kurva)` (`linear`, `ease_in`, `ease_out`, `ease_in_out`, `ease_in_cubic`, `ease_out_cubic`, `ease_in_out_cubic`, `ease_in_back`, `ease_out_back`, `ease_in_out_back`, `ease_out_bounce`, `ease_out_elastic`, `spring`, `hold`), `bezier(t, x1, y1, x2, y2)`, `spring(t, stiffness?, damping?, mass?)`, `steps(t, count, jump_start?)`, `ease_in(t)`, `ease_out(t)`, `ease_in_out(t)`.
- **String & Koleksi**: `len(x)`, `upper(s)`, `lower(s)`, `title(s)`, `trim(s)`, `replace(s, from, to)`, `contains(col, item)`, `join(list, sep)`, `push(list, item)`, `keys(map)`, `values(map)`, `format_num(n, decimals?, thousand_sep?, decimal_sep?)` (contoh: `format_num(10000, 1)` -> `"10.000,0"`, `format_num(10000, 2, ",", ".")` -> `"10,000.00"`).
- **Rich Text (Template `{{...}}` & Skrip)**: `bold(s)`, `italic(s)`, `underline(s)`, `strike(s)`, `text_color(s, hex)`, `highlight(s, hex)`, `span(s, { bold, italic, underline, strike, color, highlight, size, weight })`.
- **Konversi, Inspeksi & Debug**: `str(x)`, `num(x)`, `bool(x)`, `type_of(x)`, `print(a, b, ...)` (tampil di konsol editor Skrip).
- **Warna**: `rgba(r, g, b, a)`, `mix_color(c1, c2, t)`.
- **Tanggal & Waktu**: `now()` (map: `year`, `month`, `day`, `hour`, `minute`, `second`, `weekday`, `iso`), `format_date(val, fmt?, names?)` (default Inggris; token: `YYYY`, `MMMM`, `MMM`, `MM`, `DDDD`, `DDD`, `DD`, `HH`, `mm`, `ss`; opsional map kustom `{ months: [...], days: [...], short: { months: [...], days: [...] } }`), `format_time(detik)` (`"MM:SS"` / `"HH:MM:SS"`).

## 7. Batas Keamanan Sandbox

Secara default, setiap evaluasi dibatasi oleh `ScriptLimits`:
- `max_steps`: `20_000`
- `max_loop_iters`: `2_000`
- `max_depth`: `32` (kedalaman ekspresi & rekursi `fn`)

Saat evaluasi dokumen berlangsung (`evaluate_rona`), error skrip ditangani secara **fail-soft** agar kanvas tetap dapat dirender tanpa crash saat pengguna mengedit skrip secara langsung.
