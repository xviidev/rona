# Rona Mini DSL

Rona Mini DSL adalah bahasa skrip dan ekspresi ringan yang tertanam 100% pure Rust di dalam `rona-core` tanpa dependensi eksternal dan tanpa perubahan pada `rona-render`. Bahasa ini berjalan konsisten di Windows, Linux, macOS, Android, maupun WASM.

## 1. Di Mana DSL Bisa Dipakai

1. **Skrip Dokumen (`Rona.script`)**
   Dijalankan sekali setiap evaluasi/frame (`evaluate_rona`). Semua variabel top-level yang dideklarasikan dengan `var` otomatis digabungkan ke `inputs` sehingga bisa dipakai oleh seluruh node di bawahnya.
2. **Binding Properti Node (`node.bindings`)**
   Selain nama input polos (`"judul"`), binding properti (`x`, `y`, `opacity`, `visible`, `scale_x`, dll.) mendukung ekspresi langsung seperti `"540 + sin(t * 3) * 18"` atau `"stok > 0 && tampil_badge"`.
3. **Template Teks (`{{ ... }}`)**
   Node teks tetap menggunakan sintaks `{{ ... }}`. Placeholder polos (`{{nama}}`, `{{upper(nama)}}`) berjalan lewat fast-path, sementara ekspresi kompleks (`{{format_num(harga * qty)}}`, `{{if (stok > 0) { "Tersedia" } else { "Habis" }}}`) dievaluasi oleh DSL.

## 2. Sintaks Dasar

- **Blok**: menggunakan `{ ... }`.
- **Pemisah statement**: baris baru (newline) otomatis memisahkan statement; `;` bersifat opsional.
- **Komentar**: `// satu baris` dan `/* multi baris */`.
- **Kurung kondisi/loop**: `(...)` pada `if`, `while`, dan `for` bersifat opsional (`if (x > 0) { ... }` dan `if x > 0 { ... }` sama-sama valid).
- **Keyword (11 + literal)**: `var`, `fn`, `return`, `if`, `else`, `for`, `in`, `while`, `break`, `continue`, serta literal `true`, `false`, `null`. Operator logika mendukung `&&`/`and`, `||`/`or`, dan `!`/`not`.

### Variabel (`var`)
Semua variabel bersifat **dinamis** dan **mutable** dengan **value semantics** (assign `var b = a` menyalin nilai).

```text
var harga = 45000
var badge = null
if (harga > 40000) {
    badge = "Premium"
}
```

### Fungsi (`fn`)
```text
fn hitung_total(harga, qty) {
    var sub = harga * qty
    if (sub >= 100000) {
        return sub * 0.9
    }
    return sub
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
- Seluruh `inputs` dokumen dapat diakses langsung sebagai variabel global.

## 5. API Rona (`rona.*`)

Seluruh API `rona.*` bersifat **read-only snapshot** sehingga aman dipakai di sandbox dan tidak pernah memutasi dokumen asli.

- `rona.media()` — mengembalikan list seluruh media/aset (`{ id, name, kind, width, height, duration }`).
- `rona.media(kind)` — memfilter media berdasarkan jenis (`"image"`, `"video"`, `"audio"`, `"font"`).
- `rona.doc()` — mengembalikan info dokumen (`{ width, height, duration, fps, title }`).
- `rona.node(id_atau_nama)` — mengembalikan representasi skema penuh `Rona` (`placement`, `style`, `timing`, `anim`, `body`, `layout`, `repeat`, `children`, `extra`, plus alias datar `x`, `y`, `width`, `height`, `visible`, `opacity`) secara lazy.
- `rona.nodes(kind?)` — mengembalikan list seluruh node pada dokumen/halaman aktif (opsional filter `kind`, mis. `"text"`).
- `rona.set(id_atau_nama, { x, y, width, height, scale_x, scale_y, rotation, opacity, visible, text, fill, font_size, corner_radius })` — mengubah properti node secara dinamis & non-destruktif saat evaluasi (perubahan langsung terbaca oleh `rona.node()` berikutnya untuk layout relatif berantai).
- `rona.inputs(key?)` — mengembalikan seluruh map input dokumen, atau nilai satu input jika diberi nama `key`.

## 6. Fungsi Bawaan

- **Matematika & Motion**: `pi()`, `sin(x)`, `cos(x)`, `tan(x)`, `abs(x)`, `sqrt(x)`, `pow(a, b)`, `floor(x)`, `ceil(x)`, `round(x)`, `min(a, b)`, `max(a, b)`, `clamp(v, lo, hi)`, `lerp(a, b, t)`, `remap(v, in_min, in_max, out_min, out_max)`, `ease(t, kurva)` (`linear`, `ease_in`, `ease_out`, `ease_in_out`, `ease_in_cubic`, `ease_out_cubic`, `ease_in_out_cubic`, `ease_in_back`, `ease_out_back`, `ease_in_out_back`, `ease_out_bounce`, `ease_out_elastic`, `spring`, `hold`), `bezier(t, x1, y1, x2, y2)`, `spring(t, stiffness?, damping?, mass?)`, `steps(t, count, jump_start?)`, `ease_in(t)`, `ease_out(t)`, `ease_in_out(t)`.
- **String & Koleksi**: `len(x)`, `upper(s)`, `lower(s)`, `title(s)`, `trim(s)`, `replace(s, from, to)`, `contains(col, item)`, `join(list, sep)`, `push(list, item)`, `keys(map)`, `values(map)`, `format_num(n, decimals?, thousand_sep?, decimal_sep?)` (contoh: `format_num(10000, 1)` -> `"10.000,0"`, `format_num(10000, 2, ",", ".")` -> `"10,000.00"`, `format_num(10000, 2, ",", ",")` -> `"10,000,00"`).
- **Konversi, Inspeksi & Debug**: `str(x)`, `num(x)`, `bool(x)`, `type_of(x)`, `print(a, b, ...)` (tampil di konsol editor Skrip).
- **Warna**: `rgba(r, g, b, a)`, `mix_color(c1, c2, t)`.
- **Tanggal & Waktu**: `now()` (map: `year`, `month`, `day`, `hour`, `minute`, `second`, `weekday`, `iso`), `format_date(val, fmt?, names?)` (default Inggris; token: `YYYY`, `MMMM`, `MMM`, `MM`, `DDDD`, `DDD`, `DD`, `HH`, `mm`, `ss`; opsional map kustom `{ months: [...], days: [...], short: { months: [...], days: [...] } }`), `format_time(detik)` (`"MM:SS"` / `"HH:MM:SS"`).

## 7. Batas Keamanan Sandbox

Secara default, setiap evaluasi dibatasi oleh `ScriptLimits`:
- `max_steps`: `20_000`
- `max_loop_iters`: `2_000`
- `max_depth`: `32` (kedalaman ekspresi & rekursi `fn`)

Saat evaluasi dokumen berlangsung (`evaluate_rona`), error skrip ditangani secara **fail-soft** agar kanvas tetap dapat dirender tanpa crash saat pengguna mengedit skrip secara langsung.
