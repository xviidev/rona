# Ringkasan Perbaikan Menyeluruh Rona (Fase 1–4)

Dokumen ini merangkum seluruh perbaikan yang diterapkan di 18 file Rust lintas 7 crate (`rona-core`, `rona-text`, `rona-render`, `rona-media`, `rona-reel`, `rona-forma`, `rona-app`). Semua file telah diperiksa keseimbangan delimiter/sintaks Rust dan kecocokan simbol lintas crate. Jalankan perintah berikut di lingkungan lokal untuk verifikasi kompilasi dan pengujian:

```bash
cargo check --workspace
cargo test -p rona-core
cargo test -p rona-text -p rona-render -p rona-media -p rona-reel -p rona-forma
```

---

## Fase 1 — Stabilitas & Bug Kritis (P0)

* **`crates/rona-render/src/gpu.rs`**: Memisahkan buffer input `src_a_buf` (`@binding(4)`) dari `out_pixels` (`@binding(0)`) di `TRANSITION_COMPUTE_WGSL` untuk menghilangkan *data race* pada `Slide`/`Push`/`ZoomIn`/`ZoomOut`; memperbaiki alpha blending transisi (`mix_straight_rgba`, tidak lagi memaksa `alpha = 1.0`); menyamakan ambang unpremultiply (`0.002`); memperbaiki *double-premultiplication* pada `Glow`; membobot konvolusi `Sharpen` dan `ChromaticAberration` dengan alpha.
* **`crates/rona-media/src/encoder.rs`**: Menambahkan cache `OnceLock` dan probe 1-frame aktual (`probe_encoder`) untuk `h264_nvenc`, `h264_amf`, `h264_qsv`, `h264_mf`, dan `h264_videotoolbox` dengan fallback bersih ke `CpuLibx264` (`libx264`).
* **`crates/rona-media/src/decoder.rs` & `probe.rs`**: Memastikan proses child FFmpeg di-`kill()`/`wait()` saat gagal baca; memilih `avg_frame_rate` di atas `r_frame_rate`; membaca metadata rotasi 90°/270° untuk menukar `width`/`height`.
* **`crates/rona-reel/src/export.rs`**:
  * Menambahkan thread pembaca `stderr` di `export_rona_mp4`, `export_workspace_mp4`, dan `export_workspace_ffmpeg_fast` untuk mencegah deadlock pipe 3-arah.
  * Mempropagasikan error render/write alih-alih menulis frame hitam diam-diam.
  * Menghapus batas beku hardcoded `clip_dur = 300.0` dan drift `slot.last_mt += frame_step`.
  * Meneruskan `(canvas_w, canvas_h, width, height)` yang benar, meratakan dimensi ganjil ke genap (`align_even_dim`), dan menambahkan tag warna BT.709 untuk HD.
  * Memperbaiki clipping audio (`amix=...:normalize=0`, hapus `,volume=N`), `adelay={ms}:all=1`, dan rantai `build_atempo_chain` `[0.1, 10.0]` untuk audio Track 1 maupun Track 2 di semua jalur export.
  * Menambahkan `TempFileGuard` (RAII) agar file PNG sementara tidak bocor saat error.

## Fase 2 — Optimasi Performa Render & Export (P1)

* **`crates/rona-render/src/gpu.rs`**: Mengganti satu `vello_target` dengan `VelloTargetPool` LRU (kapasitas 8) berdasar `(width, height)` agar tekstur GPU tidak dihancurkan/dialokasi ulang 2× per frame; mengganti `pipeline_cache` menjadi `PipelineLruCache` (kapasitas 64); mengoptimalkan `GAUSS_BLUR_WGSL` dengan pasangan tap simetris `+d`/`-d`; menambahkan metode GPU-chained (`render_vello_scene_with_filters_rgba`, `render_vello_scene_with_compute_rgba`, `run_filters_rgba_to_vec`, `run_transition_with_filters_rgba`) untuk memotong readback GPU→CPU perantara.
* **`crates/rona-render/src/lib.rs`**: Deduplikasi pemuatan font kustom (`ensure_custom_fonts_loaded`); cache `Blob<u8>` Vello (`RGBA_BLOB_CACHE`) + membatasi `BLOB_CACHE`; mengganti salinan per-piksel `get_pixel` di `fit_resize_rgba_cached` dengan salinan baris `as_raw()`; melengkapi kunci cache gambar dengan `mtime` + ukuran/hash konten dan menaikkan anggaran `RESIZED_CACHE` ke 256 MB.
* **`crates/rona-reel/src/export.rs`**: Merefaktor `export_workspace_mp4` menjadi pipeline paralel 3-tahap (`Decode Thread -> Render Thread -> FFmpeg Stdin Writer Thread`) lewat `sync_channel(4)`; meng-cache `has_audio_stream`; mengganti decoder FFmpeg kedua untuk `BlurredSource` dengan `downsample_rgba_cover` di memori; menghapus `RenderEngine::new` yang tidak terpakai; menutup celah guard pada `needs_full_compositor`.

## Fase 3 — Penyatuan Live Preview vs Export & Bug UI (P1)

* **`crates/rona-app/src/main.rs` & `views/reel/monitor.rs`**:
  * Mengganti resolusi preview hardcoded `360×640` & `30 fps` dengan `preview_dims_for_canvas` (proporsional aspek kanvas, sisi terpanjang ≤ 720 px) dan `canvas.fps`, `setpts=(PTS-STARTPTS)/{spd}`, batas toleransi stale frame `±3` bucket, serta pembersihan `in_flight` saat decode gagal.
  * Memastikan filter, `ColorAdjust`, `corner_radius`, `MediaFit`, `CanvasBackground` (gradien/gambar/video), `ComponentRef`, blend mode Track 0 terhadap Track 1, dan transisi GPU (`Blur`/`CustomWgsl`/`Glitch`/sudut bebas) dirender lewat `rona-render`.
  * Menghilangkan render ganda tiap frame selama playback, membatasi `tick_playback` hanya di `ActiveTool::Reel`, mengisi ulang aset saat membuka proyek `.rona`, memasang dialog simpan export & tombol "Impor Proyek", serta memperbaiki gizmo resize sisi (skala X/Y independen), rotasi teranimasi, dan gizmo mask terrotasi.
* **`crates/rona-app/src/views/forma/canvas.rs` & `crates/rona-forma/src/lib.rs`**: Menyatukan kanvas Forma ke komposit penuh `rona-render` (paritas dengan `export_active_page_png`), menambahkan fallback `load_font_family_bytes` saat `rel_path` kosong, meng-cache buffer font, dan menambahkan `push_undo()` pada seluruh aksi sunting Forma.
* **`crates/rona-app/src/audio_player.rs` & `views/reel/timeline.rs`**: Menambahkan `fade_in`, `fade_out`, `pan`, `PcmCache` LRU (maks 16 track / 256 MB), kompensasi latensi pre-buffer pada deteksi drift, `join()` worker saat `Drop`; memindahkan perhitungan `snap_points` ke luar loop klip (O(N²)), menyertakan `RonaBody::Image` di mode reorder Track 1, menghormati `muted`/`reversed` di waveform, dan mengurutkan ulang keyframe setelah drag.

## Fase 4 — Penutupan Celah `rona-core` & `rona-text` (P2)

* **`crates/rona-core/src/{render,anim,tree,style,package}.rs`**: Mempertahankan `skew_y` dan flip X bersih pada `Mat2D::decompose`; memperbaiki snapback filter animasi netral & duplikasi `FilterEffect::Adjust`; membatasi cakupan `AnimProp::Color` & menjaga gradien; menambahkan deteksi siklus `ComponentRef` + re-sort `z_index`; mendukung `loop_media`, `AnimProp::CornerRadius` pada `Video`, padding kanan/bawah `LayoutSpec`, serta binding penuh; memperbaiki rumus overdamped `eval_spring`, endpoint `eval_cubic_bezier`, `LoopMode::PingPong` + `apply_loop_preset`; memperbaiki `collect_asset_ids_inner` (latar kanvas), `clone_with_new_ids` (remap UUID mask/transisi/komponen), keamanan UTF-8 `parse_hex_rgba`, simpan atomik & prefix `assets/` di `package.rs`, serta `scan_rona_dir` yang hanya membaca `manifest.json`.
* **`crates/rona-text/src/lib.rs`**: Memperbaiki alignment `Center`/`Right` GPU saat `wrap_width: None`, kompensasi `letter_spacing`, pemetaan family generik (`serif`/`monospace`), output straight-alpha `render_text_rgba`, hash font penuh, serta LRU pada `shape_cache` dan `font_blob_cache`.
* **`crates/rona-render/src/{lib,svg}.rs` & `crates/rona-reel/src/{export,lib}.rs`**: Menyambungkan `effective_blend_mode` (termasuk pada layer bermask), `MaskKind::Luminance`, `clip_content`, `item_local_bounds_size` & `anchor` (GPU & SVG), origin gradien eksplisit + `RadialGradient.focal`, `DropShadow` ber-radius/spread & blur teks, `StrokeSpec.miter_limit`, layout multi-baris `RichText`, `ComponentRef` transform & aset terbundel, `bundle_used_fonts` bold/italic, perbaikan filter chain & opacity hex SVG, `evaluate_rona_with_packages` + pre-sampling latar video + audio lintas track di export, serta penanganan `RonaBody::Image` & transisi yatim saat pack/delete/reorder di `rona-reel`.
