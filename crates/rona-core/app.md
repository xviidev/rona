# Rona App (`RonaTarget::App`)

**Rona App** adalah format paket `.rona` untuk menjalankan aplikasi mini berbasis web (HTML, CSS, JS) secara lintas platform—menggantikan modul terpisah seperti Spark, Utils, maupun Relay agar dapat dipasang dan diperbarui secara modular tanpa membebani `rona-core` atau `rona-render`.

## 1. Struktur Paket `.rona`

Tidak diperlukan format arsip baru. Rona App tetap menggunakan `RonaPackage` (`.rona`) dengan:
- `manifest.targets`: memuat `RonaTarget::App` (`"app"`).
- `manifest.app`: berisi `AppSpec`:
  - `entry`: path file HTML masuk di dalam `assets` (default `"app/index.html"`).
  - `permissions`: daftar `AppPermission` yang dibutuhkan aplikasi.
  - `icon`: path ikon opsional di dalam `assets`.
  - `window`: preferensi tampilan (`width`, `height`, `resizable`, `mode`: `"window" | "modal" | "panel"`).
  - `allowed_commands`: daftar putih opsional nama binary/perintah jika menggunakan `shell_exec`.
- `assets`: bundel file web (`app/index.html`, `app/style.css`, `app/main.js`, gambar/font, dll.).

## 2. Model Izin (`AppPermission`)

Seluruh akses ke sistem melewati **Host Capability API** berbasis izin eksplisit:

| Permission | Prefix Method IPC | Keterangan |
|---|---|---|
| `project_media` | `media.*`, `project.*` | Akses read-only daftar media & info proyek Rona aktif |
| `clipboard` | `clipboard.*` | Baca dan tulis clipboard sistem |
| `filesystem_read` | `fs.read`, `fs.pick_open` | Baca file pilihan pengguna (dialog OS / Android SAF) |
| `filesystem_write` | `fs.write`, `fs.pick_save` | Simpan/ekspor file (dialog OS / Android SAF) |
| `printer` | `printer.*` | Cetak dokumen melalui printer sistem / Android `PrintManager` |
| `local_network` | `network.*`, `relay.*` | Penemuan perangkat & transfer data jaringan lokal (Relay) |
| `shell_exec` | `shell.*` | Jalankan perintah/binary sistem (khusus desktop, wajib konfirmasi + whitelist `allowed_commands`) |

Method `app.info` dan `app.capabilities` selalu dapat dipanggil tanpa izin khusus.

## 3. Protokol Bridge IPC (`window.rona.*`)

Host menyuntikkan `RONA_BRIDGE_SHIM_JS` sebelum `index.html` berjalan sehingga kode aplikasi cukup memanggil:

```js
const caps = await window.rona.capabilities();
const foto = await window.rona.media("image");
await window.rona.invoke("printer.print", { html: "<h1>Struk</h1>" });
```

Setiap host native mengarahkan `window.rona.invoke` ke transport masing-masing dan memvalidasi izin menggunakan `validate_app_request` dari `rona-core`:
- **Desktop (`rona-app`)**: `wry` (`window.ipc.postMessage` + custom protocol `resolve_app_asset`).
- **Android (Jetpack Compose)**: `AndroidView` + `WebView` (`WebViewClient.shouldInterceptRequest` + `WebMessageListener` / `RonaAndroidBridge`).
- **iOS / macOS Native**: `WKWebView` (`window.webkit.messageHandlers.rona`).
- **Web / WASM**: sandboxed `iframe` (`window.parent.postMessage`).
