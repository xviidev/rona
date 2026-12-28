//! Mesin ekspor inti Schema v1 (`Scene` → `rona-render` GPU → `rona-media` EncodeSink / Image / SVG / WAV).
//!
//! Seluruh teknis ekspor (evaluasi timeline, pipelined GPU NV12/RGBA render, hardware/software
//! encoding in-process MP4/MOV/WebM/GIF, gambar PNG/JPEG/WebP/SVG, audio mixdown, serta perhitungan
//! `frame/total` dan `fps` real-time) terisolasi di crate inti ini agar host aplikasi (Tauri,
//! Android, Web/WASM, CLI) cukup meneruskan progres ke tampilan UI tanpa membawa logika teknis export.

use std::fs::File;
use std::io::BufWriter;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;

use image::codecs::jpeg::JpegEncoder;
use image::{DynamicImage, RgbaImage};
use rona_audio::{render_mixdown_f32, write_wav_stereo_i16, AudioTrackClip, TARGET_SAMPLE_RATE};
use rona_core::{evaluate_scene, EvalContext, MediaFit, Scene, ScriptRuntime};
use rona_media::{
    active_backend, HardwareAccelPreference, VideoCodecKind, VideoEncodeConfig, VideoPixelFormat,
    VideoQualityPreset,
};
use rona_render::{
    AssetStore, ExportFormat, FrameProvider, RenderConfig, RenderContext, SceneTransitionProvider,
    TransitionSource,
};
use serde::{Deserialize, Serialize};
use thiserror::Error;
use uuid::Uuid;

/// Pembungkus zero-cost agar `&mut dyn FrameProvider` dapat di-reborrow tiap iterasi loop
/// tanpa terkena invariance lifetime (`E0499`) pada `Option<&mut dyn FrameProvider>`.
struct ReborrowProvider<'a, 'b>(&'a Scene, &'a mut (dyn FrameProvider + 'b));

impl FrameProvider for ReborrowProvider<'_, '_> {
    fn sample_video_frame(
        &mut self,
        asset_id: Uuid,
        media_time: f64,
        width: u32,
        height: u32,
    ) -> Option<Arc<Vec<u8>>> {
        self.1.sample_video_frame(asset_id, media_time, width, height)
    }

    fn sample_video_frame_fit(
        &mut self,
        asset_id: Uuid,
        media_time: f64,
        width: u32,
        height: u32,
        fit: MediaFit,
    ) -> Option<Arc<Vec<u8>>> {
        self.1
            .sample_video_frame_fit(asset_id, media_time, width, height, fit)
    }

    fn sample_video_frame_native(
        &mut self,
        asset_id: Uuid,
        media_time: f64,
    ) -> Option<(u32, u32, Arc<Vec<u8>>)> {
        self.1.sample_video_frame_native(asset_id, media_time)
    }

    fn sample_video_frame_nv12_fit(
        &mut self,
        asset_id: Uuid,
        media_time: f64,
        width: u32,
        height: u32,
        fit: MediaFit,
    ) -> Option<(Arc<Vec<u8>>, bool, bool)> {
        self.1
            .sample_video_frame_nv12_fit(asset_id, media_time, width, height, fit)
    }

    fn sample_video_frame_nv12_native(
        &mut self,
        asset_id: Uuid,
        media_time: f64,
    ) -> Option<(u32, u32, Arc<Vec<u8>>, bool, bool)> {
        self.1.sample_video_frame_nv12_native(asset_id, media_time)
    }

    fn sample_video_texture_fit(
        &mut self,
        asset_id: Uuid,
        media_time: f64,
        width: u32,
        height: u32,
        fit: MediaFit,
    ) -> Option<(rona_render::wgpu::TextureView, u32, u32)> {
        self.1
            .sample_video_texture_fit(asset_id, media_time, width, height, fit)
    }

    fn sample_transition_sources(
        &mut self,
        target_a: Option<Uuid>,
        target_b: Option<Uuid>,
        timeline_time: f64,
        width: u32,
        height: u32,
    ) -> Option<(TransitionSource, TransitionSource)> {
        self.1
            .sample_transition_sources(target_a, target_b, timeline_time, width, height)
            .or_else(|| SceneTransitionProvider::sample_from_scene(self.0, target_a, target_b, timeline_time))
    }
}

/// Error ekspor lintas-format dari `rona-export`.
#[derive(Debug, Error)]
pub enum ExportError {
    #[error("Path output tidak boleh kosong")]
    EmptyPath,
    #[error("Tidak ada layer audio di dalam scene untuk diekspor")]
    NoAudioClips,
    #[error("Gagal I/O berkas: {0}")]
    Io(String),
    #[error("Gagal render GPU: {0}")]
    Render(String),
    #[error("Gagal encode media: {0}")]
    Media(String),
    #[error("Gagal mixdown audio: {0}")]
    Audio(String),
}

/// Progres ekspor real-time yang dikirim ke host UI (murni data tampilan).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExportProgress {
    pub current: usize,
    pub total: usize,
    pub percent: u32,
    pub fps: f64,
    pub stage: String,
    pub encoder: Option<String>,
}

/// Statistik akhir setelah ekspor video/sequence selesai.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExportStats {
    pub output_path: String,
    pub total_frames: usize,
    pub fps: f64,
    pub elapsed_secs: f64,
    pub encoder_used: String,
}

/// Format kontainer video untuk mode Reel.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum VideoFormat {
    #[default]
    Mp4,
    Mov,
    Webm,
    Gif,
}

impl VideoFormat {
    pub fn codec(self) -> VideoCodecKind {
        match self {
            Self::Mp4 | Self::Mov => VideoCodecKind::H264,
            Self::Webm => VideoCodecKind::Vp9,
            Self::Gif => VideoCodecKind::Gif,
        }
    }

    pub fn supports_audio(self) -> bool {
        !matches!(self, Self::Gif)
    }
}

/// Format berkas gambar untuk mode Forma.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum ImageFormat {
    #[default]
    Png,
    Jpeg,
    Webp,
    Svg,
}

/// Opsi konfigurasi ekspor video (Reel).
#[derive(Debug, Clone)]
pub struct VideoExportOptions {
    pub format: VideoFormat,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub fps: Option<u32>,
    pub quality: VideoQualityPreset,
    pub hardware_accel: HardwareAccelPreference,
    pub include_audio: bool,
    pub audio_bitrate_bps: u32,
    pub background_hex: Option<String>,
}

impl Default for VideoExportOptions {
    fn default() -> Self {
        Self {
            format: VideoFormat::Mp4,
            width: None,
            height: None,
            fps: None,
            quality: VideoQualityPreset::High,
            hardware_accel: HardwareAccelPreference::Auto,
            include_audio: true,
            audio_bitrate_bps: 192_000,
            background_hex: None,
        }
    }
}

/// Opsi konfigurasi ekspor gambar (Forma).
#[derive(Debug, Clone)]
pub struct ImageExportOptions {
    pub format: ImageFormat,
    pub scale: f32,
    pub quality: u8,
    pub background_hex: Option<String>,
}

impl Default for ImageExportOptions {
    fn default() -> Self {
        Self {
            format: ImageFormat::Png,
            scale: 1.0,
            quality: 92,
            background_hex: None,
        }
    }
}

fn eval_scene_at(
    scene: &Scene,
    t: f64,
    script_runtime: Option<&dyn ScriptRuntime>,
) -> rona_core::RenderPlan {
    let mut ctx = EvalContext::new();
    if let Some(rt) = script_runtime {
        ctx = ctx.with_script_runtime(rt);
    }
    evaluate_scene(scene, t, &ctx)
}

fn ensure_parent_dir(path: &Path) -> Result<(), ExportError> {
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent).map_err(|e| ExportError::Io(e.to_string()))?;
        }
    }
    Ok(())
}

fn save_rgba_png(path: &Path, rgba: &[u8], w: u32, h: u32) -> Result<(), ExportError> {
    ensure_parent_dir(path)?;
    rona_render::save_rgba_png(path, rgba, w, h).map_err(|e| ExportError::Io(e.to_string()))
}

fn save_rgba_jpeg(path: &Path, rgba: &[u8], w: u32, h: u32, quality: u8) -> Result<(), ExportError> {
    ensure_parent_dir(path)?;
    // Composite alpha di atas latar gelap/hitam sebelum konversi ke RGB8 agar JPEG bebas artefak alpha
    let mut rgb = Vec::with_capacity((w as usize) * (h as usize) * 3);
    for px in rgba.as_chunks::<4>().0 {
        let a = px[3] as u16;
        rgb.push(((px[0] as u16 * a) / 255) as u8);
        rgb.push(((px[1] as u16 * a) / 255) as u8);
        rgb.push(((px[2] as u16 * a) / 255) as u8);
    }
    let file = File::create(path).map_err(|e| ExportError::Io(e.to_string()))?;
    let mut writer = BufWriter::new(file);
    let mut enc = JpegEncoder::new_with_quality(&mut writer, quality.clamp(60, 100));
    enc.encode(&rgb, w, h, image::ExtendedColorType::Rgb8)
        .map_err(|e| ExportError::Io(e.to_string()))
}

fn save_rgba_webp(path: &Path, rgba: &[u8], w: u32, h: u32) -> Result<(), ExportError> {
    ensure_parent_dir(path)?;
    let img = RgbaImage::from_raw(w, h, rgba.to_vec())
        .ok_or_else(|| ExportError::Render("Ukuran buffer RGBA tidak cocok dengan dimensi".into()))?;
    DynamicImage::ImageRgba8(img)
        .save_with_format(path, image::ImageFormat::WebP)
        .map_err(|e| ExportError::Io(e.to_string()))
}

/// Mengekspor satu frame gambar (PNG, JPEG, WebP, atau SVG) untuk mode Forma.
#[allow(clippy::too_many_arguments)]
pub fn export_image(
    scene: &Scene,
    time_secs: f64,
    options: ImageExportOptions,
    output_path: &Path,
    assets: &AssetStore<'_>,
    video_provider: Option<&mut dyn FrameProvider>,
    script_runtime: Option<&dyn ScriptRuntime>,
) -> Result<String, ExportError> {
    if output_path.as_os_str().is_empty() {
        return Err(ExportError::EmptyPath);
    }

    if options.format == ImageFormat::Svg {
        ensure_parent_dir(output_path)?;
        let svg = rona_render::scene_to_svg(scene, &[]);
        std::fs::write(output_path, svg.as_bytes()).map_err(|e| ExportError::Io(e.to_string()))?;
        return Ok(output_path.to_string_lossy().to_string());
    }

    let raw_w = scene.width.max(1);
    let raw_h = scene.height.max(1);
    let scale = options.scale.clamp(0.25, 4.0);
    let out_w = ((raw_w as f32 * scale).round() as u32).clamp(1, 8192);
    let out_h = ((raw_h as f32 * scale).round() as u32).clamp(1, 8192);

    let cfg = RenderConfig::scaled(raw_w, raw_h, out_w, out_h)
        .with_background_opt(options.background_hex);
    let mut ctx = RenderContext::new_headless(cfg).map_err(|e| ExportError::Render(e.to_string()))?;
    let plan = eval_scene_at(scene, time_secs, script_runtime);
    let mut tr_provider = SceneTransitionProvider::new(scene, video_provider);
    let rgba = ctx
        .render_to_rgba(&plan, Some(&mut tr_provider), assets)
        .map_err(|e| ExportError::Render(e.to_string()))?;

    match options.format {
        ImageFormat::Png => save_rgba_png(output_path, &rgba, out_w, out_h)?,
        ImageFormat::Jpeg => save_rgba_jpeg(output_path, &rgba, out_w, out_h, options.quality)?,
        ImageFormat::Webp => save_rgba_webp(output_path, &rgba, out_w, out_h)?,
        ImageFormat::Svg => unreachable!(),
    }
    Ok(output_path.to_string_lossy().to_string())
}

/// Wrapper kompatibilitas untuk ekspor satu frame PNG pada `time_secs`.
pub fn export_png(
    scene: &Scene,
    time_secs: f64,
    bg_hex: Option<String>,
    output_path: &Path,
    assets: &AssetStore<'_>,
    video_provider: Option<&mut dyn FrameProvider>,
    script_runtime: Option<&dyn ScriptRuntime>,
) -> Result<String, ExportError> {
    export_image(
        scene,
        time_secs,
        ImageExportOptions {
            format: ImageFormat::Png,
            scale: 1.0,
            quality: 100,
            background_hex: bg_hex,
        },
        output_path,
        assets,
        video_provider,
        script_runtime,
    )
}

/// Mengekspor mixdown audio WAV 48kHz stereo.
pub fn export_wav(
    scene: &Scene,
    audio_clips: &[AudioTrackClip],
    output_path: &Path,
) -> Result<String, ExportError> {
    if output_path.as_os_str().is_empty() {
        return Err(ExportError::EmptyPath);
    }
    if audio_clips.is_empty() {
        return Err(ExportError::NoAudioClips);
    }
    ensure_parent_dir(output_path)?;
    let dur = scene.effective_duration().unwrap_or(6.0).max(0.1);
    let (mixed, _meter) = render_mixdown_f32(audio_clips, dur, TARGET_SAMPLE_RATE);
    write_wav_stereo_i16(output_path, &mixed, TARGET_SAMPLE_RATE)
        .map_err(|e| ExportError::Audio(e.to_string()))?;
    Ok(output_path.to_string_lossy().to_string())
}

/// Mengekspor urutan PNG seluruh scene dengan progres real-time (`current`, `total`, `fps`).
#[allow(clippy::too_many_arguments)]
pub fn export_image_sequence<F>(
    scene: &Scene,
    bg_hex: Option<String>,
    dir_path: &Path,
    assets: &AssetStore<'_>,
    video_provider: Option<&mut dyn FrameProvider>,
    script_runtime: Option<&dyn ScriptRuntime>,
    on_progress: F,
) -> Result<ExportStats, ExportError>
where
    F: FnMut(ExportProgress),
{
    let w = scene.width.max(1);
    let h = scene.height.max(1);
    let cfg = RenderConfig::new(w, h).with_background_opt(bg_hex.clone());
    let mut ctx = RenderContext::new_headless(cfg).map_err(|e| ExportError::Render(e.to_string()))?;
    export_image_sequence_with_ctx(
        scene,
        bg_hex,
        dir_path,
        assets,
        video_provider,
        script_runtime,
        &mut ctx,
        on_progress,
    )
}

/// Varian [`export_image_sequence`] yang menggunakan kembali `RenderContext` headless yang sudah
/// hangat agar tidak menginisialisasi ulang `wgpu::Device` dan shader WGSL antar-export.
#[allow(clippy::too_many_arguments)]
pub fn export_image_sequence_with_ctx<F>(
    scene: &Scene,
    bg_hex: Option<String>,
    dir_path: &Path,
    assets: &AssetStore<'_>,
    mut video_provider: Option<&mut dyn FrameProvider>,
    script_runtime: Option<&dyn ScriptRuntime>,
    ctx: &mut RenderContext,
    mut on_progress: F,
) -> Result<ExportStats, ExportError>
where
    F: FnMut(ExportProgress),
{
    if dir_path.as_os_str().is_empty() {
        return Err(ExportError::EmptyPath);
    }
    std::fs::create_dir_all(dir_path).map_err(|e| ExportError::Io(e.to_string()))?;

    let fps_target = scene.fps.max(1);
    let dur = scene
        .effective_duration()
        .unwrap_or(1.0)
        .max(1.0 / fps_target as f64);
    let total_frames = ((dur * fps_target as f64).ceil() as usize).max(1);
    let w = scene.width.max(1);
    let h = scene.height.max(1);

    let cfg = RenderConfig::new(w, h).with_background_opt(bg_hex);
    ctx.set_config(cfg);
    let started = Instant::now();

    on_progress(ExportProgress {
        current: 0,
        total: total_frames,
        percent: 0,
        fps: 0.0,
        stage: "Menyiapkan render PNG...".to_string(),
        encoder: Some("png".to_string()),
    });

    for idx in 0..total_frames {
        let t = (idx as f64) / (fps_target as f64);
        let plan = eval_scene_at(scene, t, script_runtime);
        let mut reb = video_provider.as_deref_mut().map(|vp| ReborrowProvider(scene, vp));
        let fp = reb.as_mut().map(|r| r as &mut dyn FrameProvider);
        let rgba = ctx
            .render_to_rgba(&plan, fp, assets)
            .map_err(|e| ExportError::Render(e.to_string()))?;
        let frame_path = dir_path.join(format!("frame_{:05}.png", idx + 1));
        save_rgba_png(&frame_path, &rgba, w, h)?;

        let done = idx + 1;
        let elapsed = started.elapsed().as_secs_f64().max(0.001);
        let cur_fps = done as f64 / elapsed;
        let pct = ((done * 100) / total_frames).min(100) as u32;
        on_progress(ExportProgress {
            current: done,
            total: total_frames,
            percent: pct,
            fps: cur_fps,
            stage: "Merender PNG sequence...".to_string(),
            encoder: Some("png".to_string()),
        });
    }

    let elapsed_secs = started.elapsed().as_secs_f64().max(0.001);
    Ok(ExportStats {
        output_path: dir_path.to_string_lossy().to_string(),
        total_frames,
        fps: total_frames as f64 / elapsed_secs,
        elapsed_secs,
        encoder_used: "png".to_string(),
    })
}

/// Mengekspor video (MP4 / MOV / WebM / GIF) menggunakan pipeline langsung GPU NV12/RGBA ->
/// `rona-media::VideoEncodeSink` (in-process, tanpa PNG temp, hardware encoder otomatis)
/// dengan progres `frame/total` & `fps` real-time.
///
/// Jika tidak ada `MediaBackend` native yang aktif, otomatis jatuh ke jalur fallback CLI `ffmpeg`.
#[allow(clippy::too_many_arguments)]
pub fn export_video<F>(
    scene: &Scene,
    audio_clips: &[AudioTrackClip],
    output_path: &Path,
    options: VideoExportOptions,
    assets: &AssetStore<'_>,
    video_provider: Option<&mut dyn FrameProvider>,
    script_runtime: Option<&dyn ScriptRuntime>,
    on_progress: F,
) -> Result<ExportStats, ExportError>
where
    F: FnMut(ExportProgress),
{
    export_video_inner(
        scene,
        audio_clips,
        output_path,
        options,
        assets,
        video_provider,
        script_runtime,
        None,
        on_progress,
    )
}

/// Varian [`export_video`] yang menggunakan kembali `RenderContext` headless yang sudah hangat
/// (menghindari inisialisasi ulang `wgpu::Device`, `vello::Renderer`, dan kompilasi shader WGSL).
#[allow(clippy::too_many_arguments)]
pub fn export_video_with_ctx<F>(
    scene: &Scene,
    audio_clips: &[AudioTrackClip],
    output_path: &Path,
    options: VideoExportOptions,
    assets: &AssetStore<'_>,
    video_provider: Option<&mut dyn FrameProvider>,
    script_runtime: Option<&dyn ScriptRuntime>,
    render_ctx: &mut RenderContext,
    on_progress: F,
) -> Result<ExportStats, ExportError>
where
    F: FnMut(ExportProgress),
{
    export_video_inner(
        scene,
        audio_clips,
        output_path,
        options,
        assets,
        video_provider,
        script_runtime,
        Some(render_ctx),
        on_progress,
    )
}

#[allow(clippy::too_many_arguments)]
fn export_video_inner<F>(
    scene: &Scene,
    audio_clips: &[AudioTrackClip],
    output_path: &Path,
    options: VideoExportOptions,
    assets: &AssetStore<'_>,
    mut video_provider: Option<&mut dyn FrameProvider>,
    script_runtime: Option<&dyn ScriptRuntime>,
    mut external_ctx: Option<&mut RenderContext>,
    mut on_progress: F,
) -> Result<ExportStats, ExportError>
where
    F: FnMut(ExportProgress),
{
    if output_path.as_os_str().is_empty() {
        return Err(ExportError::EmptyPath);
    }
    ensure_parent_dir(output_path)?;

    let fps_target = options.fps.unwrap_or(scene.fps).clamp(1, 120);
    let dur = scene
        .effective_duration()
        .unwrap_or(1.0)
        .max(1.0 / fps_target as f64);
    let total_frames = ((dur * fps_target as f64).ceil() as usize).max(1);
    let raw_w = scene.width.max(2);
    let raw_h = scene.height.max(2);
    let req_w = options.width.unwrap_or(raw_w).max(2);
    let req_h = options.height.unwrap_or(raw_h).max(2);
    let out_w = (req_w & !1).max(2);
    let out_h = (req_h & !1).max(2);
    let bt709 = out_w >= 1280 || out_h >= 720;
    let codec = options.format.codec();
    let has_audio = options.include_audio && options.format.supports_audio() && !audio_clips.is_empty();

    // Jalur utama: streaming in-process via active MediaBackend (0 file PNG temp!)
    if let Some(backend) = active_backend() {
        let mut enc_cfg = VideoEncodeConfig::new(out_w, out_h, fps_target)
            .with_codec(codec)
            .with_quality(options.quality)
            .with_hardware_accel(options.hardware_accel);
        if has_audio {
            enc_cfg = enc_cfg
                .with_audio(TARGET_SAMPLE_RATE, 2)
                .with_audio_bitrate(options.audio_bitrate_bps.max(64_000));
        }

        let mut sink = backend
            .open_encode_sink(output_path, &enc_cfg)
            .map_err(|e| ExportError::Media(e.to_string()))?;
        let encoder_name = sink.encoder_name().to_string();
        let use_nv12 = sink.prefers_nv12() && out_w.is_multiple_of(4) && out_h.is_multiple_of(2);
        let export_fmt = if use_nv12 {
            ExportFormat::Nv12 { bt709 }
        } else {
            ExportFormat::Rgba8
        };
        let pixel_fmt = if use_nv12 {
            VideoPixelFormat::Nv12 {
                bt709,
                tv_range: true,
            }
        } else {
            VideoPixelFormat::Rgba8
        };

        let render_cfg = RenderConfig::scaled(raw_w, raw_h, out_w, out_h)
            .with_background_opt(options.background_hex.clone())
            .with_bt709(bt709);
        let mut owned_ctx: Option<RenderContext> = None;
        let render_ctx: &mut RenderContext = match external_ctx.as_deref_mut() {
            Some(ctx) => {
                ctx.set_config(render_cfg);
                ctx
            }
            None => {
                let ctx = RenderContext::new_headless(render_cfg)
                    .map_err(|e| ExportError::Render(e.to_string()))?;
                owned_ctx.insert(ctx)
            }
        };

        let started = Instant::now();
        on_progress(ExportProgress {
            current: 0,
            total: total_frames,
            percent: 0,
            fps: 0.0,
            stage: format!("Menyiapkan encoder ({encoder_name})..."),
            encoder: Some(encoder_name.clone()),
        });

        // Recycled frame buffer pool: 4 pre-sized Vec<u8> (2 in enc_tx queue + 1 encoding + 1 readback)
        // eliminates per-frame multi-megabyte heap allocations and page faults during export.
        const EXPORT_POOL_SIZE: usize = 4;
        let frame_bytes = if use_nv12 {
            (out_w as usize) * (out_h as usize) * 3 / 2
        } else {
            (out_w as usize) * (out_h as usize) * 4
        };
        let (recycle_tx, recycle_rx) = std::sync::mpsc::sync_channel::<Vec<u8>>(EXPORT_POOL_SIZE);
        for _ in 0..EXPORT_POOL_SIZE {
            let _ = recycle_tx.send(Vec::with_capacity(frame_bytes));
        }

        // Triple-stage async pipeline + parallel audio mixdown via `std::thread::scope`:
        // - Thread A (this thread): eval + decode (prefetched) + GPU submit frame N + readback N-2
        // - Thread B (encoder): FFmpeg encode + mux + recycle frame buffer back to pool
        // - Thread C (audio, if has_audio): concurrent f32 mixdown while video renders & encodes
        let (enc_tx, enc_rx) = std::sync::mpsc::sync_channel::<(u32, f64, Vec<u8>)>(2);
        let (enc_res, audio_res, render_err) = std::thread::scope(|scope| {
            let audio_handle = if has_audio {
                Some(scope.spawn(move || {
                    let (mixed, _meter) = render_mixdown_f32(audio_clips, dur, TARGET_SAMPLE_RATE);
                    mixed
                }))
            } else {
                None
            };
            let enc_handle = scope.spawn(move || -> Result<Box<dyn rona_media::VideoEncodeSink>, ExportError> {
                for (frame_idx, pts, bytes) in enc_rx {
                    sink.write_video_frame(frame_idx, pts, &bytes, pixel_fmt)
                        .map_err(|e| ExportError::Media(e.to_string()))?;
                    let _ = recycle_tx.try_send(bytes);
                }
                Ok(sink)
            });

            // Use depth-2 in-flight queue across the 3-slot GPU `readback_ring`:
            // Frame N submits into slot N%3 while N-1 executes on GPU and N-2 is already mapped
            // for zero-wait readback -> dedicated encoder thread (`sync_channel(2)`).
            const EXPORT_IN_FLIGHT_DEPTH: usize = 2;
            let mut render_err: Option<ExportError> = None;
            let mut pending: std::collections::VecDeque<(usize, rona_render::AsyncExportTicket)> =
                std::collections::VecDeque::with_capacity(EXPORT_IN_FLIGHT_DEPTH + 1);
            for idx in 0..total_frames {
                let t = (idx as f64) / (fps_target as f64);
                let plan = eval_scene_at(scene, t, script_runtime);
                let mut reb = video_provider.as_deref_mut().map(|vp| ReborrowProvider(scene, vp));
                let fp = reb.as_mut().map(|r| r as &mut dyn FrameProvider);
                let next_ticket = match render_ctx.submit_export_frame(&plan, fp, assets, export_fmt) {
                    Ok(t) => t,
                    Err(e) => {
                        render_err = Some(ExportError::Render(e.to_string()));
                        break;
                    }
                };
                pending.push_back((idx, next_ticket));

                if pending.len() > EXPORT_IN_FLIGHT_DEPTH {
                    if let Some((prev_idx, prev_ticket)) = pending.pop_front() {
                        let mut bytes = recycle_rx
                            .recv()
                            .unwrap_or_else(|_| Vec::with_capacity(frame_bytes));
                        if let Err(e) = render_ctx.collect_export_frame_into(prev_ticket, &mut bytes) {
                            render_err = Some(ExportError::Render(e.to_string()));
                            break;
                        }
                        let pts = (prev_idx as f64) / (fps_target as f64);
                        if enc_tx.send((prev_idx as u32, pts, bytes)).is_err() {
                            break;
                        }

                        let done = prev_idx + 1;
                        let elapsed = started.elapsed().as_secs_f64().max(0.001);
                        let cur_fps = done as f64 / elapsed;
                        let pct = ((done * 100) / total_frames).min(99) as u32;
                        on_progress(ExportProgress {
                            current: done,
                            total: total_frames,
                            percent: pct,
                            fps: cur_fps,
                            stage: format!("Mengekspor ({encoder_name})..."),
                            encoder: Some(encoder_name.clone()),
                        });
                    }
                }
            }

            if render_err.is_none() {
                while let Some((last_idx, last_ticket)) = pending.pop_front() {
                    let mut bytes = recycle_rx
                        .recv()
                        .unwrap_or_else(|_| Vec::with_capacity(frame_bytes));
                    if let Err(e) = render_ctx.collect_export_frame_into(last_ticket, &mut bytes) {
                        render_err = Some(ExportError::Render(e.to_string()));
                        break;
                    }
                    let pts = (last_idx as f64) / (fps_target as f64);
                    if enc_tx.send((last_idx as u32, pts, bytes)).is_err() {
                        break;
                    }
                    let done = last_idx + 1;
                    let elapsed = started.elapsed().as_secs_f64().max(0.001);
                    let cur_fps = done as f64 / elapsed;
                    let pct = ((done * 100) / total_frames).min(99) as u32;
                    on_progress(ExportProgress {
                        current: done,
                        total: total_frames,
                        percent: pct,
                        fps: cur_fps,
                        stage: format!("Mengekspor ({encoder_name})..."),
                        encoder: Some(encoder_name.clone()),
                    });
                }
            }
            drop(enc_tx);

            let enc_res = enc_handle.join().map_err(|_| {
                ExportError::Media("Thread encoder video berhenti tak terduga".to_string())
            });
            let audio_res = audio_handle.map(|h| {
                h.join().map_err(|_| {
                    ExportError::Audio("Thread audio mixdown berhenti tak terduga".to_string())
                })
            });
            (enc_res, audio_res, render_err)
        });

        if let Some(err) = render_err {
            return Err(err);
        }
        let mut sink = enc_res??;

        if let Some(audio_join) = audio_res {
            on_progress(ExportProgress {
                current: total_frames,
                total: total_frames,
                percent: 99,
                fps: total_frames as f64 / started.elapsed().as_secs_f64().max(0.001),
                stage: "Menulis audio mixdown...".to_string(),
                encoder: Some(encoder_name.clone()),
            });
            let mixed = audio_join?;
            sink.write_audio_pcm(0.0, &mixed)
                .map_err(|e| ExportError::Media(e.to_string()))?;
        }

        sink.finish().map_err(|e| ExportError::Media(e.to_string()))?;
        let elapsed_secs = started.elapsed().as_secs_f64().max(0.001);
        let avg_fps = total_frames as f64 / elapsed_secs;
        on_progress(ExportProgress {
            current: total_frames,
            total: total_frames,
            percent: 100,
            fps: avg_fps,
            stage: format!("Selesai ({encoder_name})"),
            encoder: Some(encoder_name.clone()),
        });

        return Ok(ExportStats {
            output_path: output_path.to_string_lossy().to_string(),
            total_frames,
            fps: avg_fps,
            elapsed_secs,
            encoder_used: encoder_name,
        });
    }

    // Fallback CLI bila build tanpa feature native MediaBackend
    let tmp_dir = std::env::temp_dir().join(format!(
        "rona_vid_{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0)
    ));
    let seq_dir: PathBuf = tmp_dir.join("frames");
    let started = Instant::now();
    let mut cli_progress = |p: ExportProgress| {
        let pct = ((p.current * 90) / p.total.max(1)).min(90) as u32;
        on_progress(ExportProgress {
            current: p.current,
            total: p.total,
            percent: pct,
            fps: p.fps,
            stage: "Merender frame GPU (CLI fallback)...".to_string(),
            encoder: Some("ffmpeg-cli".to_string()),
        });
    };
    if let Some(ctx) = external_ctx {
        export_image_sequence_with_ctx(
            scene,
            options.background_hex,
            &seq_dir,
            assets,
            video_provider,
            script_runtime,
            ctx,
            &mut cli_progress,
        )?;
    } else {
        export_image_sequence(
            scene,
            options.background_hex,
            &seq_dir,
            assets,
            video_provider,
            script_runtime,
            &mut cli_progress,
        )?;
    }

    on_progress(ExportProgress {
        current: total_frames,
        total: total_frames,
        percent: 92,
        fps: total_frames as f64 / started.elapsed().as_secs_f64().max(0.001),
        stage: "Mengenkode video (FFmpeg CLI)...".to_string(),
        encoder: Some("ffmpeg-cli".to_string()),
    });

    let mut cmd = std::process::Command::new("ffmpeg");
    cmd.stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::piped())
        .arg("-y")
        .arg("-framerate")
        .arg(fps_target.to_string())
        .arg("-i")
        .arg(seq_dir.join("frame_%05d.png"));

    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }

    if has_audio {
        let wav_path = tmp_dir.join("audio.wav");
        if export_wav(scene, audio_clips, &wav_path).is_ok() {
            cmd.arg("-i").arg(&wav_path);
        }
    }

    if out_w != raw_w || out_h != raw_h {
        cmd.arg("-vf").arg(format!("scale={out_w}:{out_h}"));
    }

    match options.format {
        VideoFormat::Mp4 | VideoFormat::Mov => {
            cmd.arg("-c:v").arg("libx264").arg("-pix_fmt").arg("yuv420p");
        }
        VideoFormat::Webm => {
            cmd.arg("-c:v").arg("libvpx-vp9").arg("-b:v").arg("0").arg("-crf").arg("30");
            if has_audio {
                cmd.arg("-c:a").arg("libopus");
            }
        }
        VideoFormat::Gif => {}
    }
    cmd.arg(output_path);

    let out = cmd.output().map_err(|_| {
        let _ = std::fs::remove_dir_all(&tmp_dir);
        ExportError::Media(
            "Perintah 'ffmpeg' tidak ditemukan di PATH dan tidak ada MediaBackend aktif.".to_string(),
        )
    })?;
    let _ = std::fs::remove_dir_all(&tmp_dir);
    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr);
        let tail = stderr.lines().last().unwrap_or("").trim();
        return Err(ExportError::Media(if tail.is_empty() {
            format!("ffmpeg gagal dengan kode keluar {:?}", out.status.code())
        } else {
            format!("ffmpeg gagal: {tail}")
        }));
    }

    let elapsed_secs = started.elapsed().as_secs_f64().max(0.001);
    let avg_fps = total_frames as f64 / elapsed_secs;
    on_progress(ExportProgress {
        current: total_frames,
        total: total_frames,
        percent: 100,
        fps: avg_fps,
        stage: "Selesai (ffmpeg-cli)".to_string(),
        encoder: Some("ffmpeg-cli".to_string()),
    });

    Ok(ExportStats {
        output_path: output_path.to_string_lossy().to_string(),
        total_frames,
        fps: avg_fps,
        elapsed_secs,
        encoder_used: "ffmpeg-cli".to_string(),
    })
}

/// Wrapper kompatibilitas untuk ekspor MP4.
#[allow(clippy::too_many_arguments)]
pub fn export_mp4<F>(
    scene: &Scene,
    audio_clips: &[AudioTrackClip],
    output_path: &Path,
    options: VideoExportOptions,
    assets: &AssetStore<'_>,
    video_provider: Option<&mut dyn FrameProvider>,
    script_runtime: Option<&dyn ScriptRuntime>,
    on_progress: F,
) -> Result<ExportStats, ExportError>
where
    F: FnMut(ExportProgress),
{
    export_video(
        scene,
        audio_clips,
        output_path,
        options,
        assets,
        video_provider,
        script_runtime,
        on_progress,
    )
}
