use rona_core::{Rona, RonaBody, RonaPackage};
use rona_media::{
    MediaBackend, VideoDecodeStream, VideoEncodeConfig, VideoEncodeSink, VideoPixelFormat,
    VideoQualityPreset,
};
#[cfg(feature = "ffmpeg-cli")]
use rona_media::VideoEncoderCodec;
use rona_render::{AssetStore, FrameProvider, RenderConfig, RenderContext, TransitionSource};
use std::collections::HashMap;
#[cfg(feature = "ffmpeg-cli")]
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
#[cfg(feature = "ffmpeg-cli")]
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

static EXPORT_CANCELLED: AtomicBool = AtomicBool::new(false);

/// Meminta proses ekspor yang sedang berjalan untuk berhenti secepat mungkin.
pub fn request_export_cancel() {
    EXPORT_CANCELLED.store(true, Ordering::SeqCst);
}

/// Mereset penanda pembatalan ekspor sebelum sesi ekspor baru dimulai.
pub fn reset_export_cancel() {
    EXPORT_CANCELLED.store(false, Ordering::SeqCst);
}

/// Mengembalikan `true` bila pengguna telah membatalkan sesi ekspor aktif.
pub fn is_export_cancelled() -> bool {
    EXPORT_CANCELLED.load(Ordering::Relaxed)
}
use std::time::Instant;

/// Stream dekoder video/gambar per klip (dapat diimplementasikan oleh Android `MediaCodec`,
/// Windows `MediaFoundation`, atau `ClipFrameReader` FFmpeg di desktop).
pub trait ClipDecoderStream: Send {
    /// Mengembalikan frame RGBA8 berikutnya berukuran `width * height * 4` byte, atau `None` jika EOF.
    fn next_frame(&mut self) -> Option<&[u8]>;

    /// Opsional: mengembalikan frame NV12 native (`(data, bt709, tv_range)`) tanpa swscale CPU.
    fn next_frame_nv12(&mut self) -> Option<(&[u8], bool, bool)> {
        None
    }
}

struct MediaDecodeStreamAdapter {
    inner: Box<dyn VideoDecodeStream>,
    last_rgba: Vec<u8>,
    last_nv12: Vec<u8>,
}

impl ClipDecoderStream for MediaDecodeStreamAdapter {
    fn next_frame(&mut self) -> Option<&[u8]> {
        let frame = self.inner.next_frame()?;
        let rgba = frame.into_rgba8()?;
        self.last_rgba.clear();
        self.last_rgba.extend_from_slice(&rgba);
        Some(&self.last_rgba)
    }

    fn next_frame_nv12(&mut self) -> Option<(&[u8], bool, bool)> {
        let frame = self.inner.next_frame()?;
        if let VideoPixelFormat::Nv12 { bt709, tv_range } = frame.format {
            self.last_nv12.clear();
            self.last_nv12.extend_from_slice(&frame.data);
            Some((&self.last_nv12, bt709, tv_range))
        } else {
            None
        }
    }
}

/// Adapter yang menjembatani implementasi [`rona_media::MediaBackend`] apa pun
/// (Windows Media Foundation, Android `MediaCodec`, WASM `WebCodecs`) ke [`ClipDecoderBackend`].
pub struct MediaBackendClipAdapter {
    backend: Arc<dyn MediaBackend>,
}

impl MediaBackendClipAdapter {
    pub fn new(backend: Arc<dyn MediaBackend>) -> Self {
        Self { backend }
    }
}

impl ClipDecoderBackend for MediaBackendClipAdapter {
    fn open_stream(
        &self,
        path: &Path,
        start_time_secs: f64,
        _is_image: bool,
        width: u32,
        height: u32,
        fps: u32,
        fit: rona_core::MediaFit,
    ) -> Option<Box<dyn ClipDecoderStream>> {
        let stream = self
            .backend
            .open_decode_stream(path, start_time_secs, width, height, fps, fit)
            .ok()?;
        Some(Box::new(MediaDecodeStreamAdapter {
            inner: stream,
            last_rgba: Vec::new(),
            last_nv12: Vec::new(),
        }))
    }

    fn decode_frame_at(
        &self,
        path: &Path,
        time_secs: f64,
        width: u32,
        height: u32,
    ) -> Option<Vec<u8>> {
        self.backend
            .decode_frame_at(path, time_secs, width, height)
            .ok()
    }
}

/// Adapter yang menjembatani [`rona_media::VideoEncodeSink`] ke [`VideoFrameSink`] di `rona-reel`.
pub struct MediaEncodeSinkAdapter {
    inner: Box<dyn VideoEncodeSink>,
    fps: u32,
    bt709: bool,
}

impl MediaEncodeSinkAdapter {
    pub fn new(inner: Box<dyn VideoEncodeSink>, fps: u32, bt709: bool) -> Self {
        Self {
            inner,
            fps: fps.max(1),
            bt709,
        }
    }
}

impl VideoFrameSink for MediaEncodeSinkAdapter {
    fn prefers_nv12(&self) -> bool {
        self.inner.prefers_nv12()
    }

    fn write_frame(
        &mut self,
        frame_index: u32,
        data: &[u8],
        is_nv12: bool,
    ) -> Result<(), ExportError> {
        let pts_secs = frame_index as f64 / self.fps as f64;
        let fmt = if is_nv12 {
            VideoPixelFormat::Nv12 {
                bt709: self.bt709,
                tv_range: true,
            }
        } else {
            VideoPixelFormat::Rgba8
        };
        self.inner
            .write_video_frame(frame_index, pts_secs, data, fmt)
            .map_err(|e| ExportError::ProcessFailed(e.to_string()))
    }

    fn finish(self: Box<Self>) -> Result<(), ExportError> {
        self.inner
            .finish()
            .map_err(|e| ExportError::ProcessFailed(e.to_string()))
    }
}

/// Pabrik dekoder native lintas-platform agar `ReelFrameProvider` tidak bergantung pada FFmpeg CLI.
pub trait ClipDecoderBackend: Send + Sync {
    #[allow(clippy::too_many_arguments)]
    fn open_stream(
        &self,
        path: &Path,
        start_time_secs: f64,
        is_image: bool,
        width: u32,
        height: u32,
        fps: u32,
        fit: rona_core::MediaFit,
    ) -> Option<Box<dyn ClipDecoderStream>>;

    fn decode_frame_at(
        &self,
        path: &Path,
        time_secs: f64,
        width: u32,
        height: u32,
    ) -> Option<Vec<u8>>;
}

/// Sink tujuan frame hasil render GPU untuk export tanpa FFmpeg CLI
/// (mis. Android `MediaCodec` + `MediaMuxer` atau Windows `MediaFoundation` `IMFSinkWriter`).
pub trait VideoFrameSink: Send {
    fn prefers_nv12(&self) -> bool {
        true
    }
    fn write_frame(
        &mut self,
        frame_index: u32,
        data: &[u8],
        is_nv12: bool,
    ) -> Result<(), ExportError>;
    fn finish(self: Box<Self>) -> Result<(), ExportError>;
}

struct StreamSlot {
    asset_id: uuid::Uuid,
    width: u32,
    height: u32,
    fit_tag: u8,
    start_mt: f64,
    frames_read: u64,
    last_mt: f64,
    last_frame: Arc<Vec<u8>>,
    eof: bool,
    is_image: bool,
    last_used: u64,
    reader: Box<dyn ClipDecoderStream>,
}

fn fit_tag_of(fit: rona_core::MediaFit) -> u8 {
    match fit {
        rona_core::MediaFit::Contain => 0,
        rona_core::MediaFit::Cover => 1,
        rona_core::MediaFit::Fill => 2,
        rona_core::MediaFit::None => 3,
    }
}

fn is_image_path(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .map(|ext| {
            matches!(
                ext.to_ascii_lowercase().as_str(),
                "png" | "jpg" | "jpeg" | "webp" | "bmp"
            )
        })
        .unwrap_or(false)
}

fn align_even_dim(dim: u32) -> u32 {
    (dim & !1).max(2)
}

fn is_hd_resolution(width: u32, height: u32) -> bool {
    width >= 1280 || height >= 720
}

#[cfg(feature = "ffmpeg-cli")]
fn add_hd_color_tags(cmd: &mut Command, width: u32, height: u32) {
    if is_hd_resolution(width, height) {
        cmd.args([
            "-colorspace",
            "bt709",
            "-color_primaries",
            "bt709",
            "-color_trc",
            "bt709",
            "-color_range",
            "tv",
        ]);
    } else {
        cmd.args(["-color_range", "tv"]);
    }
}

fn color_matrix_scale_filter(width: u32, height: u32) -> &'static str {
    if is_hd_resolution(width, height) {
        "scale=out_color_matrix=bt709:out_range=tv,format=yuv420p"
    } else {
        "scale=out_color_matrix=bt601:out_range=tv,format=yuv420p"
    }
}

/// Membangun filter `volume` FFmpeg yang mendukung keyframe `AnimProp::Volume` secara dinamis.
fn build_volume_filter_expr(clip: &rona_core::Rona, base_vol: f32, dur: f64) -> String {
    let mut kfs: Vec<(f64, f32)> = clip
        .anim
        .keyframes
        .iter()
        .filter_map(|kf| {
            kf.get_f32(&rona_core::AnimProp::Volume)
                .map(|v| (kf.resolved_time(dur).clamp(0.0, dur.max(0.0)), v.clamp(0.0, 2.0)))
        })
        .collect();
    if kfs.is_empty() {
        return format!(",volume={:.3}", base_vol.clamp(0.0, 2.0));
    }
    kfs.sort_by(|a, b| a.0.total_cmp(&b.0));
    kfs.dedup_by(|a, b| (a.0 - b.0).abs() < 1e-4);
    if kfs.len() == 1 {
        return format!(",volume={:.3}", kfs[0].1);
    }
    // Bangun ekspresi piecewise-linear bersarang `if(lt(t,t1), ..., ...)` yang valid di FFmpeg.
    let mut expr = format!("{:.4}", kfs.last().unwrap().1);
    for w in kfs.windows(2).rev() {
        let (t0, v0) = w[0];
        let (t1, v1) = w[1];
        let dt = (t1 - t0).max(1e-4);
        let seg_expr = if (v1 - v0).abs() < 1e-4 {
            format!("{:.4}", v0)
        } else {
            format!(
                "({:.4}+({:.4})*(t-{:.4})/{:.4})",
                v0,
                v1 - v0,
                t0,
                dt
            )
        };
        expr = format!("if(lt(t,{:.4}),{},{})", t1, seg_expr, expr);
    }
    if kfs[0].0 > 1e-4 {
        expr = format!("if(lt(t,{:.4}),{:.4},{})", kfs[0].0, kfs[0].1, expr);
    }
    format!(",volume='{}':eval=frame", expr)
}

/// Membangun rantai filter `atempo` FFmpeg yang mendukung kecepatan `[0.1, 10.0]`
/// dengan memecah setiap tahap ke rentang valid `[0.5, 2.0]`.
fn build_atempo_chain(speed: f64) -> String {
    let sp = speed.clamp(0.1, 10.0);
    if (sp - 1.0).abs() <= 0.01 {
        return String::new();
    }
    let mut chain = String::new();
    let mut rem = sp;
    while rem > 2.0 {
        chain.push_str(",atempo=2.0");
        rem *= 0.5;
    }
    while rem < 0.5 {
        chain.push_str(",atempo=0.5");
        rem *= 2.0;
    }
    if (rem - 1.0).abs() > 0.001 {
        chain.push_str(&format!(",atempo={:.4}", rem));
    }
    chain
}

fn load_workspace_fonts(workspace: &crate::ReelWorkspace) -> Vec<Vec<u8>> {
    let mut fallback_reg: Option<rona_render::FontRegistry> = None;
    workspace
        .root
        .fonts
        .iter()
        .filter_map(|f| {
            if !f.rel_path.is_empty() {
                if let Some(bytes) = workspace.bundled_assets.get(&f.rel_path) {
                    return Some(bytes.clone());
                }
                if let Ok(bytes) = std::fs::read(&f.rel_path) {
                    return Some(bytes);
                }
            }
            let reg = fallback_reg.get_or_insert_with(rona_render::FontRegistry::new);
            reg.load_font_family_bytes(&f.family, f.weight >= 600, f.italic)
        })
        .collect()
}

/// Downsample RGBA di memori dengan mode `Cover` (center-crop + bilinear) agar `BlurredSource`
/// tidak perlu membuka proses dekoder FFmpeg kedua.
fn downsample_rgba_cover(
    src: &[u8],
    src_w: u32,
    src_h: u32,
    dst_w: u32,
    dst_h: u32,
) -> Vec<u8> {
    let dst_len = (dst_w as usize)
        .saturating_mul(dst_h as usize)
        .saturating_mul(4);
    let mut out = vec![0u8; dst_len];
    if src_w == 0
        || src_h == 0
        || dst_w == 0
        || dst_h == 0
        || src.len() < (src_w as usize * src_h as usize * 4)
    {
        return out;
    }

    let src_aspect = src_w as f32 / src_h as f32;
    let dst_aspect = dst_w as f32 / dst_h as f32;
    let (crop_x, crop_y, crop_w, crop_h) = if src_aspect > dst_aspect {
        let cw = src_h as f32 * dst_aspect;
        ((src_w as f32 - cw) * 0.5, 0.0, cw, src_h as f32)
    } else {
        let ch = src_w as f32 / dst_aspect;
        (0.0, (src_h as f32 - ch) * 0.5, src_w as f32, ch)
    };

    let max_x = (src_w - 1) as f32;
    let max_y = (src_h - 1) as f32;
    let sw = src_w as usize;

    for dy in 0..dst_h {
        let v = (dy as f32 + 0.5) / dst_h as f32;
        let sy = (crop_y + v * crop_h - 0.5).clamp(0.0, max_y);
        let y0 = sy.floor() as usize;
        let y1 = (y0 + 1).min(src_h as usize - 1);
        let fy = sy - y0 as f32;
        let inv_fy = 1.0 - fy;

        for dx in 0..dst_w {
            let u = (dx as f32 + 0.5) / dst_w as f32;
            let sx = (crop_x + u * crop_w - 0.5).clamp(0.0, max_x);
            let x0 = sx.floor() as usize;
            let x1 = (x0 + 1).min(src_w as usize - 1);
            let fx = sx - x0 as f32;
            let inv_fx = 1.0 - fx;

            let i00 = (y0 * sw + x0) * 4;
            let i10 = (y0 * sw + x1) * 4;
            let i01 = (y1 * sw + x0) * 4;
            let i11 = (y1 * sw + x1) * 4;

            let w00 = inv_fx * inv_fy;
            let w10 = fx * inv_fy;
            let w01 = inv_fx * fy;
            let w11 = fx * fy;

            let dst_i = (dy as usize * dst_w as usize + dx as usize) * 4;
            for c in 0..4 {
                let val = src[i00 + c] as f32 * w00
                    + src[i10 + c] as f32 * w10
                    + src[i01 + c] as f32 * w01
                    + src[i11 + c] as f32 * w11;
                out[dst_i + c] = val.round().clamp(0.0, 255.0) as u8;
            }
        }
    }
    out
}

struct TempFileGuard {
    paths: Vec<PathBuf>,
}

impl TempFileGuard {
    fn new() -> Self {
        Self { paths: Vec::new() }
    }

    fn push(&mut self, path: PathBuf) {
        self.paths.push(path);
    }
}

impl Drop for TempFileGuard {
    fn drop(&mut self) {
        for p in &self.paths {
            let _ = std::fs::remove_file(p);
        }
    }
}

/// Penyedia frame video untuk `RenderEngine::render_rona` dengan multi-stream `ClipFrameReader` + cache frame + fallback seek.
pub struct ReelFrameProvider {
    pub asset_paths: HashMap<uuid::Uuid, PathBuf>,
    clip_meta: HashMap<uuid::Uuid, (uuid::Uuid, f64, f64, f64, f64, bool)>,
    clips_by_id: HashMap<uuid::Uuid, Rona>,
    ordered_video_clips: Vec<(uuid::Uuid, f64, f64)>,
    fps: u32,
    canvas_w: u32,
    canvas_h: u32,
    elements: Arc<Vec<RonaPackage>>,
    bundled_assets: Arc<HashMap<String, Vec<u8>>>,
    custom_fonts: Arc<Vec<Vec<u8>>>,
    decoder_backend: Option<Arc<dyn ClipDecoderBackend>>,
    streams: Vec<StreamSlot>,
    asset_dims: HashMap<uuid::Uuid, Option<(u32, u32)>>,
    recent_frames: Vec<((uuid::Uuid, u32, u32, u8, i64), Arc<Vec<u8>>)>,
    reverse_frames: HashMap<(uuid::Uuid, u32, u32, u8, i64), Arc<Vec<u8>>>,
    reverse_order: std::collections::VecDeque<(uuid::Uuid, u32, u32, u8, i64)>,
    free_nv12_bufs: Vec<Vec<u8>>,
    use_seq: u64,
    diag_nv12_reopens: u64,
    diag_rgba_reopens: u64,
    diag_fwd_hits: u64,
    diag_exact_hits: u64,
    diag_recent_hits: u64,
    diag_rev_hits: u64,
    diag_skip_scale_yes: u64,
    diag_skip_scale_no: u64,
    diag_open_us: u64,
    diag_read_us: u64,
}

impl ReelFrameProvider {
    pub fn new(asset_paths: HashMap<uuid::Uuid, PathBuf>) -> Self {
        Self {
            asset_paths,
            clip_meta: HashMap::new(),
            clips_by_id: HashMap::new(),
            ordered_video_clips: Vec::new(),
            fps: 30,
            canvas_w: 1080,
            canvas_h: 1920,
            elements: Arc::new(Vec::new()),
            bundled_assets: Arc::new(HashMap::new()),
            custom_fonts: Arc::new(Vec::new()),
            decoder_backend: None,
            streams: Vec::new(),
            asset_dims: HashMap::new(),
            recent_frames: Vec::new(),
            reverse_frames: HashMap::new(),
            reverse_order: std::collections::VecDeque::new(),
            free_nv12_bufs: Vec::new(),
            use_seq: 0,
            diag_nv12_reopens: 0,
            diag_rgba_reopens: 0,
            diag_fwd_hits: 0,
            diag_exact_hits: 0,
            diag_recent_hits: 0,
            diag_rev_hits: 0,
            diag_skip_scale_yes: 0,
            diag_skip_scale_no: 0,
            diag_open_us: 0,
            diag_read_us: 0,
        }
    }

    /// Mendaftarkan metadata klip timeline agar streaming & `sample_transition_pair` berjalan cepat dan akurat.
    pub fn with_workspace(mut self, workspace: &crate::ReelWorkspace) -> Self {
        if let Some(canvas) = workspace.root.canvas.as_ref() {
            self.fps = canvas.fps.max(1);
            self.canvas_w = canvas.width.max(1);
            self.canvas_h = canvas.height.max(1);
        } else {
            self.fps = 30;
        }
        self.bundled_assets = Arc::new(workspace.bundled_assets.clone());
        self.custom_fonts = Arc::new(load_workspace_fonts(workspace));
        for track in &workspace.root.children {
            for clip in &track.children {
                if let Some(aid) = crate::clip_asset_id(clip) {
                    let dur = crate::clip_duration(clip);
                    self.clip_meta.insert(
                        clip.id,
                        (
                            aid,
                            clip.timing.start,
                            dur,
                            crate::clip_in_point(clip).max(0.0),
                            crate::clip_speed(clip).max(0.05),
                            crate::clip_reversed(clip),
                        ),
                    );
                    if matches!(clip.body, RonaBody::Video { .. } | RonaBody::Image { .. }) {
                        self.clips_by_id.insert(clip.id, clip.clone());
                        self.ordered_video_clips
                            .push((clip.id, clip.timing.start, clip.timing.start + dur));
                    }
                }
            }
        }
        self.ordered_video_clips
            .sort_by(|a, b| a.1.total_cmp(&b.1));
        self
    }

    /// Menyelaraskan FPS decoding `ReelFrameProvider` dengan target FPS export (bukan hanya `canvas.fps`).
    pub fn with_fps(mut self, fps: u32) -> Self {
        self.fps = fps.max(1);
        self
    }

    /// Menyediakan paket komponen, aset bundel, dan font kustom untuk rendering transisi yang akurat.
    pub fn with_decoder_backend(mut self, backend: Arc<dyn ClipDecoderBackend>) -> Self {
        self.decoder_backend = Some(backend);
        self
    }

    pub fn with_context(
        mut self,
        elements: Vec<RonaPackage>,
        bundled_assets: HashMap<String, Vec<u8>>,
        custom_fonts: Vec<Vec<u8>>,
    ) -> Self {
        self.elements = Arc::new(elements);
        self.bundled_assets = Arc::new(bundled_assets);
        self.custom_fonts = Arc::new(custom_fonts);
        self
    }

    fn cache_recent(
        &mut self,
        key: (uuid::Uuid, u32, u32, u8, i64),
        buf: Arc<Vec<u8>>,
    ) {
        if let Some((_, existing)) = self.recent_frames.iter_mut().find(|(k, _)| *k == key) {
            *existing = buf;
            return;
        }
        if self.recent_frames.len() >= 6 {
            let (_, old_arc) = self.recent_frames.remove(0);
            if let Ok(old_vec) = Arc::try_unwrap(old_arc) {
                if self.free_nv12_bufs.len() < 4 {
                    self.free_nv12_bufs.push(old_vec);
                }
            }
        }
        self.recent_frames.push((key, buf));
    }

    fn cache_reverse(
        &mut self,
        key: (uuid::Uuid, u32, u32, u8, i64),
        buf: Arc<Vec<u8>>,
    ) {
        if let Some(existing) = self.reverse_frames.get_mut(&key) {
            *existing = buf;
            return;
        }
        const MAX_REVERSE_CACHE_FRAMES: usize = 64;
        while self.reverse_order.len() >= MAX_REVERSE_CACHE_FRAMES {
            if let Some(old_k) = self.reverse_order.pop_front() {
                self.reverse_frames.remove(&old_k);
            }
        }
        self.reverse_order.push_back(key);
        self.reverse_frames.insert(key, buf);
    }

    fn sample_clip_shared(
        &mut self,
        clip_id: uuid::Uuid,
        timeline_time: f64,
        width: u32,
        height: u32,
    ) -> Option<Arc<Vec<u8>>> {
        let (aid, start, dur, in_pt, speed, reversed) = *self.clip_meta.get(&clip_id)?;
        let (fit, is_image) = self
            .clips_by_id
            .get(&clip_id)
            .map(|c| match &c.body {
                RonaBody::Image { fit, .. } => (*fit, true),
                RonaBody::Video { fit, .. } => (*fit, false),
                _ => (rona_core::MediaFit::Contain, false),
            })
            .unwrap_or((rona_core::MediaFit::Contain, false));
        let local_t = (timeline_time - start).clamp(0.0, dur);
        let media_t = if is_image {
            0.0
        } else if reversed {
            (in_pt + (dur - local_t).max(0.0) * speed).max(0.0)
        } else {
            in_pt + local_t * speed
        };
        self.sample_shared_internal_ext(aid, media_t, width, height, fit, is_image, reversed)
    }

    fn sample_clip_nv12_shared(
        &mut self,
        clip_id: uuid::Uuid,
        timeline_time: f64,
        width: u32,
        height: u32,
    ) -> Option<(Arc<Vec<u8>>, bool, bool)> {
        if width % 4 != 0 || height % 2 != 0 {
            return None;
        }
        let (aid, start, dur, in_pt, speed, reversed) = *self.clip_meta.get(&clip_id)?;
        let (fit, is_image) = self
            .clips_by_id
            .get(&clip_id)
            .map(|c| match &c.body {
                RonaBody::Image { fit, .. } => (*fit, true),
                RonaBody::Video { fit, .. } => (*fit, false),
                _ => (rona_core::MediaFit::Contain, false),
            })
            .unwrap_or((rona_core::MediaFit::Contain, false));
        if is_image {
            return None;
        }
        let local_t = (timeline_time - start).clamp(0.0, dur);
        let media_t = if reversed {
            (in_pt + (dur - local_t).max(0.0) * speed).max(0.0)
        } else {
            in_pt + local_t * speed
        };
        self.sample_nv12_shared_internal(aid, media_t, width, height, fit, reversed)
    }

    fn sample_shared_internal(
        &mut self,
        asset_id: uuid::Uuid,
        media_time: f64,
        width: u32,
        height: u32,
        fit: rona_core::MediaFit,
    ) -> Option<Arc<Vec<u8>>> {
        let is_img = self
            .asset_paths
            .get(&asset_id)
            .map(|p| is_image_path(p))
            .unwrap_or(false);
        self.sample_shared_internal_ext(asset_id, media_time, width, height, fit, is_img, false)
    }

    fn sample_shared_internal_ext(
        &mut self,
        asset_id: uuid::Uuid,
        media_time: f64,
        width: u32,
        height: u32,
        fit: rona_core::MediaFit,
        is_image_hint: bool,
        is_reversed_hint: bool,
    ) -> Option<Arc<Vec<u8>>> {
        let mt = if is_image_hint { 0.0 } else { media_time.max(0.0) };
        let fps = self.fps.max(1) as f64;
        let frame_step = 1.0 / fps;
        let bucket = (mt * fps).round() as i64;
        let ftag = fit_tag_of(fit);
        let rkey = (asset_id, width, height, ftag, bucket);

        if let Some(cached) = self.reverse_frames.get(&rkey) {
            return Some(Arc::clone(cached));
        }
        if let Some((_, cached)) = self.recent_frames.iter().find(|(k, _)| *k == rkey) {
            return Some(Arc::clone(cached));
        }

        self.use_seq += 1;
        let seq = self.use_seq;

        let exact_idx = self.streams.iter().position(|s| {
            s.asset_id == asset_id
                && s.width == width
                && s.height == height
                && s.fit_tag == ftag
                && (s.is_image
                    || (mt - s.last_mt).abs() <= frame_step * 0.55
                    || (s.eof && mt >= s.last_mt - 0.002))
        });
        if let Some(idx) = exact_idx {
            self.streams[idx].last_used = seq;
            let frame = Arc::clone(&self.streams[idx].last_frame);
            self.cache_recent(rkey, Arc::clone(&frame));
            return Some(frame);
        }

        let forward_idx = self
            .streams
            .iter()
            .enumerate()
            .filter(|(_, s)| {
                s.asset_id == asset_id
                    && s.width == width
                    && s.height == height
                    && s.fit_tag == ftag
                    && !s.eof
                    && !s.is_image
                    && mt > s.last_mt
                    && (mt - s.last_mt) <= frame_step * 16.0
            })
            .min_by(|(_, a), (_, b)| (mt - a.last_mt).total_cmp(&(mt - b.last_mt)))
            .map(|(i, _)| i);

        if let Some(idx) = forward_idx {
            let slot = &mut self.streams[idx];
            slot.last_used = seq;
            let steps = (((mt - slot.last_mt) / frame_step).round() as usize).max(1);
            let mut updated: Option<Vec<u8>> = None;
            for _ in 0..steps {
                if let Some(frame) = slot.reader.next_frame() {
                    if let Some(ref mut buf) = updated {
                        buf.copy_from_slice(frame);
                    } else {
                        updated = Some(frame.to_vec());
                    }
                    slot.frames_read += 1;
                    slot.last_mt = slot.start_mt + slot.frames_read as f64 * frame_step;
                } else {
                    slot.eof = true;
                    break;
                }
            }
            if let Some(buf) = updated {
                slot.last_frame = Arc::new(buf);
            }
            let frame = Arc::clone(&slot.last_frame);
            self.cache_recent(rkey, Arc::clone(&frame));
            return Some(frame);
        }

        let path = self.asset_paths.get(&asset_id)?.clone();
        let is_image = is_image_hint || is_image_path(&path);

        if !is_image {
            let is_reverse_seek = is_reversed_hint
                || self.streams.iter().any(|s| {
                    s.asset_id == asset_id
                        && s.width == width
                        && s.height == height
                        && s.fit_tag == ftag
                        && mt < s.last_mt - frame_step * 0.95
                        && (s.last_mt - mt) <= frame_step * 16.0
                });
            if is_reverse_seek {
                let win_sec = (56.0 / fps).clamp(1.0, 2.0);
                let win_start = (mt - win_sec + frame_step).max(0.0);
                let win_dur = (mt - win_start + frame_step * 2.0).max(frame_step * 2.0);
                let rev_reader: Option<Box<dyn ClipDecoderStream>> =
                    if let Some(ref backend) = self.decoder_backend {
                        backend.open_stream(&path, win_start, false, width, height, self.fps, fit)
                    } else {
                        #[cfg(feature = "ffmpeg-cli")]
                        {
                            ClipFrameReader::open_with_fit(
                                &path,
                                win_start,
                                Some(win_dur),
                                1.0,
                                false,
                                false,
                                width,
                                height,
                                self.fps,
                                fit,
                            )
                            .map(|r| Box::new(r) as Box<dyn ClipDecoderStream>)
                        }
                        #[cfg(not(feature = "ffmpeg-cli"))]
                        {
                            None
                        }
                    };
                if let Some(mut reader) = rev_reader {
                    let max_frames = ((win_dur * fps).ceil() as usize).clamp(1, 62);
                    let mut target_frame: Option<Arc<Vec<u8>>> = None;
                    for i in 0..max_frames {
                        let ft = win_start + i as f64 * frame_step;
                        let Some(raw) = reader.next_frame() else {
                            break;
                        };
                        let arc = Arc::new(raw.to_vec());
                        let f_bucket = (ft * fps).round() as i64;
                        self.cache_reverse(
                            (asset_id, width, height, ftag, f_bucket),
                            Arc::clone(&arc),
                        );
                        if (ft - mt).abs() <= frame_step * 0.6 || f_bucket == bucket {
                            target_frame = Some(arc);
                        }
                    }
                    if let Some(found) = target_frame {
                        return Some(found);
                    }
                }
            }
        }

        if !is_image {
            self.diag_rgba_reopens += 1;
            if self.diag_rgba_reopens <= 8 {
                tracing::info!(
                    "[export-diag] RGBA open #{}: file={:?} mt={:.3}s req={}x{} rev_hint={}",
                    self.diag_rgba_reopens,
                    path.file_name().unwrap_or_default(),
                    mt,
                    width,
                    height,
                    is_reversed_hint
                );
            }
        }
        let opened_reader: Option<Box<dyn ClipDecoderStream>> = if let Some(ref backend) = self.decoder_backend {
            backend.open_stream(&path, mt, is_image, width, height, self.fps, fit)
        } else {
            #[cfg(feature = "ffmpeg-cli")]
            {
                ClipFrameReader::open_with_fit(
                    &path,
                    mt,
                    None,
                    1.0,
                    is_image,
                    false,
                    width,
                    height,
                    self.fps,
                    fit,
                )
                .map(|r| Box::new(r) as Box<dyn ClipDecoderStream>)
            }
            #[cfg(not(feature = "ffmpeg-cli"))]
            {
                None
            }
        };

        if let Some(mut reader) = opened_reader {
            if let Some(first) = reader.next_frame() {
                let frame = Arc::new(first.to_vec());
                if self.streams.len() >= 6 {
                    if let Some(lru_idx) = self
                        .streams
                        .iter()
                        .enumerate()
                        .min_by_key(|(_, s)| s.last_used)
                        .map(|(i, _)| i)
                    {
                        self.streams.remove(lru_idx);
                    }
                }
                self.streams.push(StreamSlot {
                    asset_id,
                    width,
                    height,
                    fit_tag: ftag,
                    start_mt: mt,
                    frames_read: 0,
                    last_mt: mt,
                    last_frame: Arc::clone(&frame),
                    eof: false,
                    is_image,
                    last_used: seq,
                    reader,
                });
                self.cache_recent(rkey, Arc::clone(&frame));
                return Some(frame);
            }
        }

        if let Some(ref backend) = self.decoder_backend {
            if let Some(decoded) = backend.decode_frame_at(&path, mt, width, height) {
                let arc = Arc::new(decoded);
                self.cache_recent(rkey, Arc::clone(&arc));
                return Some(arc);
            }
        } else {
            #[cfg(feature = "ffmpeg-cli")]
            if let Ok(decoded) = rona_media::VideoDecoder::decode_frame_at(&path, mt, width, height) {
                let arc = Arc::new(decoded);
                self.cache_recent(rkey, Arc::clone(&arc));
                return Some(arc);
            }
        }
        None
    }
    /// Membaca frame video langsung dalam format NV12 (3,11 MB untuk 1080p vs 8,29 MB RGBA)
    /// tanpa swscale CPU YUV->RGBA di dekoder FFmpeg.
    fn sample_nv12_shared_internal(
        &mut self,
        asset_id: uuid::Uuid,
        media_time: f64,
        width: u32,
        height: u32,
        fit: rona_core::MediaFit,
        is_reversed_hint: bool,
    ) -> Option<(Arc<Vec<u8>>, bool, bool)> {
        #[cfg(not(feature = "ffmpeg-cli"))]
        {
            let _ = (asset_id, media_time, width, height, fit, is_reversed_hint);
            return None;
        }
        #[cfg(feature = "ffmpeg-cli")]
        {
            if self.decoder_backend.is_some() || width % 4 != 0 || height % 2 != 0 {
                return None;
            }
            let path = self.asset_paths.get(&asset_id)?.clone();
            if is_image_path(&path) {
                return None;
            }
            let mt = media_time.max(0.0);
            let fps = self.fps.max(1) as f64;
            let frame_step = 1.0 / fps;
            let bucket = (mt * fps).round() as i64;
            let ftag = fit_tag_of(fit) + 10;
            let bt709 = is_hd_resolution(width, height);
            let rkey = (asset_id, width, height, ftag, bucket);

            if let Some(cached) = self.reverse_frames.get(&rkey) {
                self.diag_rev_hits += 1;
                return Some((Arc::clone(cached), bt709, true));
            }
            if let Some((_, cached)) = self.recent_frames.iter().find(|(k, _)| *k == rkey) {
                self.diag_recent_hits += 1;
                return Some((Arc::clone(cached), bt709, true));
            }

            self.use_seq += 1;
            let seq = self.use_seq;

            let exact_idx = self.streams.iter().position(|s| {
                s.asset_id == asset_id
                    && s.width == width
                    && s.height == height
                    && s.fit_tag == ftag
                    && ((mt - s.last_mt).abs() <= frame_step * 0.55
                        || (s.eof && mt >= s.last_mt - 0.002))
            });
            if let Some(idx) = exact_idx {
                self.diag_exact_hits += 1;
                self.streams[idx].last_used = seq;
                let frame = Arc::clone(&self.streams[idx].last_frame);
                self.cache_recent(rkey, Arc::clone(&frame));
                return Some((frame, bt709, true));
            }

            let forward_idx = self
                .streams
                .iter()
                .enumerate()
                .filter(|(_, s)| {
                    s.asset_id == asset_id
                        && s.width == width
                        && s.height == height
                        && s.fit_tag == ftag
                        && !s.eof
                        && mt > s.last_mt
                        && (mt - s.last_mt) <= frame_step * 16.0
                })
                .min_by(|(_, a), (_, b)| (mt - a.last_mt).total_cmp(&(mt - b.last_mt)))
                .map(|(i, _)| i);

            if let Some(idx) = forward_idx {
                self.diag_fwd_hits += 1;
                let t_rd0 = Instant::now();
                let slot = &mut self.streams[idx];
                slot.last_used = seq;
                let steps = (((mt - slot.last_mt) / frame_step).round() as usize).max(1);
                let mut updated: Option<Vec<u8>> = self
                    .free_nv12_bufs
                    .iter()
                    .position(|b| b.len() == ((width as usize) * (height as usize) * 3) / 2)
                    .map(|i| self.free_nv12_bufs.swap_remove(i));
                let mut got_new = false;
                for _ in 0..steps {
                    if let Some(frame) = slot.reader.next_frame() {
                        if let Some(ref mut buf) = updated {
                            if buf.len() == frame.len() {
                                buf.copy_from_slice(frame);
                            } else {
                                *buf = frame.to_vec();
                            }
                        } else {
                            updated = Some(frame.to_vec());
                        }
                        got_new = true;
                        slot.frames_read += 1;
                        slot.last_mt = slot.start_mt + slot.frames_read as f64 * frame_step;
                    } else {
                        slot.eof = true;
                        break;
                    }
                }
                if got_new {
                    if let Some(buf) = updated {
                        let old = std::mem::replace(&mut slot.last_frame, Arc::new(buf));
                        if let Ok(old_vec) = Arc::try_unwrap(old) {
                            if self.free_nv12_bufs.len() < 4 {
                                self.free_nv12_bufs.push(old_vec);
                            }
                        }
                    }
                } else if let Some(buf) = updated {
                    if self.free_nv12_bufs.len() < 4 {
                        self.free_nv12_bufs.push(buf);
                    }
                }
                let frame = Arc::clone(&slot.last_frame);
                self.diag_read_us += t_rd0.elapsed().as_micros() as u64;
                self.cache_recent(rkey, Arc::clone(&frame));
                return Some((frame, bt709, true));
            }

            let src_dims = *self.asset_dims.entry(asset_id).or_insert_with(|| {
                rona_media::VideoProbe::probe_video(&path)
                    .ok()
                    .map(|m| (m.width, m.height))
            });
            let skip_scale = src_dims == Some((width, height));
            if skip_scale {
                self.diag_skip_scale_yes += 1;
            } else {
                self.diag_skip_scale_no += 1;
            }
            let t_op0 = Instant::now();
            self.diag_nv12_reopens += 1;
            if self.diag_nv12_reopens <= 8 {
                let last_mt_opt = self
                    .streams
                    .iter()
                    .find(|s| s.asset_id == asset_id && s.width == width && s.height == height && s.fit_tag == ftag)
                    .map(|s| (s.last_mt, s.eof));
                tracing::info!(
                    "[export-diag] NV12 open #{}: file={:?} mt={:.3}s req={}x{} src={:?} skip_scale={} rev_hint={} prev_slot={:?}",
                    self.diag_nv12_reopens,
                    path.file_name().unwrap_or_default(),
                    mt,
                    width,
                    height,
                    src_dims,
                    skip_scale,
                    is_reversed_hint,
                    last_mt_opt
                );
            }
            let is_reverse_seek = is_reversed_hint
                || self.streams.iter().any(|s| {
                    s.asset_id == asset_id
                        && s.width == width
                        && s.height == height
                        && s.fit_tag == ftag
                        && mt < s.last_mt - frame_step * 0.95
                        && (s.last_mt - mt) <= frame_step * 16.0
                });
            if is_reverse_seek {
                let win_sec = (56.0 / fps).clamp(1.0, 2.0);
                let win_start = (mt - win_sec + frame_step).max(0.0);
                let win_dur = (mt - win_start + frame_step * 2.0).max(frame_step * 2.0);
                if let Some((mut reader, first_vec)) =
                    ClipFrameReader::open_with_fit_nv12_verified(
                        &path,
                        win_start,
                        Some(win_dur),
                        1.0,
                        false,
                        width,
                        height,
                        self.fps,
                        fit,
                        skip_scale,
                    )
                {
                    let max_frames = ((win_dur * fps).ceil() as usize).clamp(1, 62);
                    let mut target_frame: Option<Arc<Vec<u8>>> = None;
                    let mut first_opt = Some(first_vec);
                    for i in 0..max_frames {
                        let ft = win_start + i as f64 * frame_step;
                        let frame_vec = if let Some(fv) = first_opt.take() {
                            fv
                        } else if let Some(raw) = reader.next_frame() {
                            raw.to_vec()
                        } else {
                            break;
                        };
                        let arc = Arc::new(frame_vec);
                        let f_bucket = (ft * fps).round() as i64;
                        self.cache_reverse(
                            (asset_id, width, height, ftag, f_bucket),
                            Arc::clone(&arc),
                        );
                        if (ft - mt).abs() <= frame_step * 0.6 || f_bucket == bucket {
                            target_frame = Some(arc);
                        }
                    }
                    if let Some(found) = target_frame {
                        self.diag_open_us += t_op0.elapsed().as_micros() as u64;
                        return Some((found, bt709, true));
                    }
                }
            }
            if let Some((reader, first_vec)) =
                ClipFrameReader::open_with_fit_nv12_verified(&path, mt, None, 1.0, false, width, height, self.fps, fit, skip_scale)
            {
                {
                    let frame = Arc::new(first_vec);
                    if let Some(stale_idx) = self.streams.iter().position(|s| {
                        s.asset_id == asset_id
                            && s.width == width
                            && s.height == height
                            && s.fit_tag == ftag
                            && (s.eof || (s.last_mt - mt).abs() > frame_step * 16.0)
                    }) {
                        self.streams.remove(stale_idx);
                    } else if self.streams.len() >= 6 {
                        if let Some(lru_idx) = self
                            .streams
                            .iter()
                            .enumerate()
                            .min_by_key(|(_, s)| s.last_used)
                            .map(|(i, _)| i)
                        {
                            self.streams.remove(lru_idx);
                        }
                    }
                    self.streams.push(StreamSlot {
                        asset_id,
                        width,
                        height,
                        fit_tag: ftag,
                        start_mt: mt,
                        frames_read: 0,
                        last_mt: mt,
                        last_frame: Arc::clone(&frame),
                        eof: false,
                        is_image: false,
                        last_used: seq,
                        reader: Box::new(reader),
                    });
                    self.diag_open_us += t_op0.elapsed().as_micros() as u64;
                    self.cache_recent(rkey, Arc::clone(&frame));
                    return Some((frame, bt709, true));
                }
            }
            None
        }
    }
}

impl FrameProvider for ReelFrameProvider {
    fn sample_video_frame(
        &mut self,
        asset_id: uuid::Uuid,
        media_time: f64,
        width: u32,
        height: u32,
    ) -> Option<Arc<Vec<u8>>> {
        self.sample_shared_internal(
            asset_id,
            media_time,
            width,
            height,
            rona_core::MediaFit::Contain,
        )
    }

    fn sample_video_frame_fit(
        &mut self,
        asset_id: uuid::Uuid,
        media_time: f64,
        width: u32,
        height: u32,
        fit: rona_core::MediaFit,
    ) -> Option<Arc<Vec<u8>>> {
        self.sample_shared_internal(asset_id, media_time, width, height, fit)
    }

    fn sample_video_frame_nv12_fit(
        &mut self,
        asset_id: uuid::Uuid,
        media_time: f64,
        width: u32,
        height: u32,
        fit: rona_core::MediaFit,
    ) -> Option<(Arc<Vec<u8>>, bool, bool)> {
        self.sample_nv12_shared_internal(asset_id, media_time, width, height, fit, false)
    }

    fn sample_transition_sources(
        &mut self,
        target_a: Option<uuid::Uuid>,
        target_b: Option<uuid::Uuid>,
        timeline_time: f64,
        width: u32,
        height: u32,
    ) -> Option<(TransitionSource, TransitionSource)> {
        let cid_a = target_a.or_else(|| {
            self.ordered_video_clips
                .iter()
                .rev()
                .find(|(_, s, _)| *s <= timeline_time)
                .map(|(id, _, _)| *id)
        })?;
        let cid_b = target_b.or_else(|| {
            self.ordered_video_clips
                .iter()
                .find(|(id, _, e)| *id != cid_a && *e > timeline_time)
                .map(|(id, _, _)| *id)
        })?;

        let make_side =
            |fp: &mut Self, cid: uuid::Uuid| -> Option<TransitionSource> {
                if let Some(clip) = fp.clips_by_id.get(&cid).cloned() {
                    if clip_has_transition_xform(&clip) {
                        return Some(TransitionSource::Plan(Box::new(
                            eval_transition_clip_plan(&clip, timeline_time),
                        )));
                    }
                }
                if width % 4 == 0 && height % 2 == 0 {
                    if let Some((data, bt709, tv_range)) =
                        fp.sample_clip_nv12_shared(cid, timeline_time, width, height)
                    {
                        return Some(TransitionSource::RawNv12 {
                            data,
                            bt709,
                            tv_range,
                        });
                    }
                }
                fp.sample_clip_shared(cid, timeline_time, width, height)
                    .map(TransitionSource::RawRgba)
            };

        let in_a = make_side(self, cid_a)?;
        let in_b = make_side(self, cid_b)?;
        Some((in_a, in_b))
    }
}

fn clip_has_transition_xform(clip: &rona_core::Rona) -> bool {
    !clip.style.filters.is_empty()
        || !clip.style.masks.is_empty()
        || clip.style.color_adjust().as_ref().is_some_and(|a| !a.is_neutral())
        || clip.style.crop.is_some_and(|cr| {
            cr.left > 0.001 || cr.right > 0.001 || cr.top > 0.001 || cr.bottom > 0.001
        })
        || clip.style.corner_radius.iter().any(|&r| r > 0.01)
        || !clip.style.strokes.is_empty()
        || !clip.style.drop_shadows.is_empty()
        || !clip.style.inner_shadows.is_empty()
        || (clip.style.opacity - 1.0).abs() > 0.01
        || !clip.anim.is_empty()
        || (clip.placement.scale_x - 1.0).abs() > 1e-3
        || (clip.placement.scale_y - 1.0).abs() > 1e-3
        || clip.placement.x.abs() > 0.5
        || clip.placement.y.abs() > 0.5
        || clip.placement.rotation_deg.abs() > 0.05
        || clip.placement.skew_x.abs() > 0.01
        || clip.placement.skew_y.abs() > 0.01
        || (clip.placement.anchor_x - 0.5).abs() > 0.01
        || (clip.placement.anchor_y - 0.5).abs() > 0.01
}

fn eval_transition_clip_plan(clip: &rona_core::Rona, timeline_time: f64) -> rona_core::RenderPlan {
    let dur = crate::clip_duration(clip);
    let clamped_t = timeline_time.clamp(
        clip.timing.start,
        (clip.timing.start + dur - 1e-4).max(clip.timing.start),
    );
    let mut tmp_clip = clip.clone();
    tmp_clip.timing.start = 0.0;
    tmp_clip.timing.duration = Some(dur);
    let local_t = (clamped_t - clip.timing.start).clamp(0.0, (dur - 1e-4).max(0.0));
    rona_core::evaluate_rona_with_duration(&tmp_clip, local_t, Some(dur), &HashMap::new())
}

#[derive(Debug, thiserror::Error)]
pub enum ExportError {
    #[error("Gagal menjalankan FFmpeg: {0}")]
    ProcessSpawn(std::io::Error),
    #[error("Gagal menulis frame ke FFmpeg stdin: {0}")]
    PipeWrite(std::io::Error),
    #[error("Proses encoding FFmpeg gagal dengan status: {0}")]
    ProcessFailed(String),
    #[error("Ekspor dibatalkan")]
    Cancelled,
}

#[derive(Debug, Clone)]
pub struct ExportStats {
    pub total_frames: u32,
    pub elapsed_seconds: f64,
    pub fps: f64,
    pub encoder_used: &'static str,
}

pub type ExportQuality = VideoQualityPreset;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ExportFormat {
    #[default]
    Mp4,
    Mov,
    WebM,
    Gif,
}

impl ExportFormat {
    pub fn extension(self) -> &'static str {
        match self {
            Self::Mp4 => "mp4",
            Self::Mov => "mov",
            Self::WebM => "webm",
            Self::Gif => "gif",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Mp4 => "MP4",
            Self::Mov => "MOV",
            Self::WebM => "WebM",
            Self::Gif => "GIF",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ExportResolutionPreset {
    #[default]
    Canvas,
    P720,
    P1080,
    P1440,
    P4K,
}

impl ExportResolutionPreset {
    pub fn resolve(self, canvas_w: u32, canvas_h: u32) -> (u32, u32) {
        let cw = canvas_w.max(2);
        let ch = canvas_h.max(2);
        let target_short = match self {
            Self::Canvas => return (align_even_dim(cw), align_even_dim(ch)),
            Self::P720 => 720u32,
            Self::P1080 => 1080u32,
            Self::P1440 => 1440u32,
            Self::P4K => 2160u32,
        };
        let (w, h) = if cw <= ch {
            let scaled_h = ((ch as f64) * (target_short as f64) / (cw as f64)).round() as u32;
            (target_short, scaled_h.max(2))
        } else {
            let scaled_w = ((cw as f64) * (target_short as f64) / (ch as f64)).round() as u32;
            (scaled_w.max(2), target_short)
        };
        (align_even_dim(w), align_even_dim(h))
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Canvas => "Sesuai Kanvas",
            Self::P720 => "720p",
            Self::P1080 => "1080p",
            Self::P1440 => "1440p",
            Self::P4K => "4K",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ExportFpsPreset {
    #[default]
    Canvas,
    Fps24,
    Fps30,
    Fps60,
}

impl ExportFpsPreset {
    pub fn resolve(self, canvas_fps: u32) -> u32 {
        match self {
            Self::Canvas => canvas_fps.max(1),
            Self::Fps24 => 24,
            Self::Fps30 => 30,
            Self::Fps60 => 60,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Canvas => "Kanvas",
            Self::Fps24 => "24 FPS",
            Self::Fps30 => "30 FPS",
            Self::Fps60 => "60 FPS",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ExportEncoderPreference {
    #[default]
    AutoHardware,
    CpuLibx264,
}

impl ExportEncoderPreference {
    pub fn label(self) -> &'static str {
        match self {
            Self::AutoHardware => "Otomatis (GPU)",
            Self::CpuLibx264 => "CPU (x264)",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExportSettings {
    pub format: ExportFormat,
    pub resolution: ExportResolutionPreset,
    pub fps: ExportFpsPreset,
    pub quality: VideoQualityPreset,
    pub encoder: ExportEncoderPreference,
    pub include_audio: bool,
    pub audio_bitrate_kbps: u32,
}

impl Default for ExportSettings {
    fn default() -> Self {
        Self {
            format: ExportFormat::Mp4,
            resolution: ExportResolutionPreset::Canvas,
            fps: ExportFpsPreset::Canvas,
            quality: VideoQualityPreset::High,
            encoder: ExportEncoderPreference::AutoHardware,
            include_audio: true,
            audio_bitrate_kbps: 192,
        }
    }
}

impl ExportSettings {
    pub fn estimate_size_mb(&self, duration_secs: f64, canvas_w: u32, canvas_h: u32) -> f64 {
        let dur = duration_secs.max(0.0);
        let (w, h) = self.resolution.resolve(canvas_w, canvas_h);
        let pixels = (w as u64) * (h as u64);
        let base_video_mbps = if pixels >= 3840 * 2160 {
            38.0
        } else if pixels >= 2560 * 1440 {
            26.0
        } else if pixels >= 1920 * 1080 {
            18.0
        } else {
            10.0
        };
        let format_mult = match self.format {
            ExportFormat::Mp4 | ExportFormat::Mov => 1.0,
            ExportFormat::WebM => 0.75,
            ExportFormat::Gif => 0.85,
        };
        let video_mbps = base_video_mbps * self.quality.bitrate_multiplier() * format_mult;
        let audio_mbps = if self.include_audio && self.format != ExportFormat::Gif {
            (self.audio_bitrate_kbps.max(64) as f64) / 1000.0
        } else {
            0.0
        };
        ((video_mbps + audio_mbps) * dur) / 8.0
    }
}

fn vp9_crf_for_quality(quality: VideoQualityPreset) -> &'static str {
    match quality {
        VideoQualityPreset::Draft => "38",
        VideoQualityPreset::Medium => "32",
        VideoQualityPreset::High => "26",
        VideoQualityPreset::Ultra => "18",
    }
}

#[cfg(feature = "ffmpeg-cli")]
fn resolve_h264_encoder(pref: ExportEncoderPreference) -> VideoEncoderCodec {
    match pref {
        ExportEncoderPreference::AutoHardware => VideoEncoderCodec::detect_best(),
        ExportEncoderPreference::CpuLibx264 => VideoEncoderCodec::CpuLibx264,
    }
}

#[cfg(feature = "ffmpeg-cli")]
fn encoder_label_for_settings(settings: &ExportSettings) -> &'static str {
    match settings.format {
        ExportFormat::Mp4 | ExportFormat::Mov => resolve_h264_encoder(settings.encoder).display_name(),
        ExportFormat::WebM => "VP9 (WebM)",
        ExportFormat::Gif => "GIF Palette Encoder",
    }
}

/// Mengumpulkan semua klip audio (node `Audio` dan audio bawaan `Video`) di seluruh track workspace,
/// menghormati `visible`, `solo`, `muted`, `loop_media`, `speed`, `fade_in`, `fade_out`, `pan`, dan `reversed`.
/// Membangun segmen filter FFmpeg untuk 3-Band Audio EQ (Low 120Hz, Mid 1kHz, High 8kHz) + Gain dB.
pub(crate) fn build_audio_eq_filter(eq: rona_core::AudioEq) -> String {
    if eq.is_neutral() {
        return String::new();
    }
    let mut out = String::new();
    if eq.low_db.abs() >= 0.05 {
        out.push_str(&format!(",bass=g={:.2}:f=120:w=0.7", eq.low_db.clamp(-18.0, 18.0)));
    }
    if eq.mid_db.abs() >= 0.05 {
        out.push_str(&format!(
            ",equalizer=f=1000:t=q:w=1.0:g={:.2}",
            eq.mid_db.clamp(-18.0, 18.0)
        ));
    }
    if eq.high_db.abs() >= 0.05 {
        out.push_str(&format!(",treble=g={:.2}:f=8000:w=0.7", eq.high_db.clamp(-18.0, 18.0)));
    }
    if eq.gain_db.abs() >= 0.05 {
        out.push_str(&format!(",volume={:.2}dB", eq.gain_db.clamp(-24.0, 24.0)));
    }
    out
}

#[cfg(feature = "ffmpeg-cli")]
fn append_clip_audio_input(
    cmd: &mut Command,
    clip: &Rona,
    time_offset: f64,
    parent_eq: rona_core::AudioEq,
    asset_paths: &HashMap<uuid::Uuid, PathBuf>,
    input_idx: &mut usize,
    filter_parts: &mut Vec<String>,
    audio_labels: &mut Vec<String>,
) {
    if !clip.visible || clip.audio.muted {
        return;
    }

    let combined_eq = parent_eq.combine(clip.audio.eq);

    // Telusuri Compound Clip (`RonaKind::Group`) secara rekursif agar audio anak ikut diekspor
    if crate::is_compound_clip(clip) {
        let comp_start = time_offset + clip.timing.start.max(0.0);
        for child in &clip.children {
            append_clip_audio_input(
                cmd,
                child,
                comp_start,
                combined_eq,
                asset_paths,
                input_idx,
                filter_parts,
                audio_labels,
            );
        }
        return;
    }

    let dur = crate::clip_duration(clip);
    if dur <= 0.01 {
        return;
    }
    let abs_start = (time_offset + clip.timing.start).max(0.0);

    match &clip.body {
        RonaBody::Audio {
            asset_id,
            in_point,
            speed,
            loop_media,
            ..
        } => {
            let volume = &clip.audio.volume;
            let fade_in = &clip.audio.fade_in;
            let fade_out = &clip.audio.fade_out;
            let pan = &clip.audio.pan;
            let has_vol_kf = clip
                .anim
                .keyframes
                .iter()
                .any(|kf| kf.get_f32(&rona_core::AnimProp::Volume).is_some());
            if clip.audio.muted || (*volume <= 0.001 && !has_vol_kf) {
                return;
            }
            let Some(aid) = asset_id else {
                return;
            };
            let Some(path) = asset_paths.get(aid) else {
                return;
            };

            let base_sp = speed.clamp(0.1, 10.0);
            let src_dur = if rona_core::has_speed_ramp(&clip.anim) {
                rona_core::integrate_speed_curve(&clip.anim, dur, base_sp).max(0.05)
            } else {
                dur * base_sp
            };
            let eff_sp = (src_dur / dur).clamp(0.1, 10.0);
            if *loop_media {
                cmd.arg("-stream_loop").arg("-1");
            }
            cmd.arg("-ss")
                .arg(format!("{:.3}", in_point.max(0.0)))
                .arg("-t")
                .arg(format!("{:.3}", src_dur))
                .arg("-i")
                .arg(path);

            let a_label = format!("[a{}]", audio_labels.len());
            let delay_ms = (abs_start * 1000.0).round() as u64;
            let mut chain = format!("[{}:a]asetpts=PTS-STARTPTS", *input_idx);
            chain.push_str(&build_atempo_chain(eff_sp));
            if *fade_in > 0.01 {
                chain.push_str(&format!(",afade=t=in:st=0:d={:.3}", fade_in));
            }
            if *fade_out > 0.01 && dur > *fade_out {
                chain.push_str(&format!(
                    ",afade=t=out:st={:.3}:d={:.3}",
                    (dur - fade_out).max(0.0),
                    fade_out
                ));
            }
            if pan.abs() > 0.01 {
                let p = pan.clamp(-1.0, 1.0);
                let l_gain = (1.0 - p).clamp(0.0, 1.0);
                let r_gain = (1.0 + p).clamp(0.0, 1.0);
                chain.push_str(&format!(
                    ",pan=stereo|c0={:.3}*c0|c1={:.3}*c1",
                    l_gain, r_gain
                ));
            }
            chain.push_str(&build_audio_eq_filter(combined_eq));
            chain.push_str(&build_volume_filter_expr(clip, *volume, dur));
            chain.push_str(&format!(",adelay={}:all=1{}", delay_ms, a_label));
            filter_parts.push(chain);
            audio_labels.push(a_label);
            *input_idx += 1;
        }
        RonaBody::Video {
            asset_id,
            in_point,
            speed,
            reversed,
            loop_media,
            ..
        } => {
            let volume = &clip.audio.volume;
            let has_vol_kf = clip
                .anim
                .keyframes
                .iter()
                .any(|kf| kf.get_f32(&rona_core::AnimProp::Volume).is_some());
            if clip.audio.muted || (*volume <= 0.001 && !has_vol_kf) {
                return;
            }
            let Some(aid) = asset_id else {
                return;
            };
            let Some(path) = asset_paths.get(aid) else {
                return;
            };
            if is_image_path(path) || !has_audio_stream(path) {
                return;
            }

            let base_sp = speed.clamp(0.1, 10.0);
            let src_dur = if rona_core::has_speed_ramp(&clip.anim) {
                rona_core::integrate_speed_curve(&clip.anim, dur, base_sp).max(0.05)
            } else {
                dur * base_sp
            };
            let eff_sp = (src_dur / dur).clamp(0.1, 10.0);
            if *loop_media {
                cmd.arg("-stream_loop").arg("-1");
            }
            cmd.arg("-ss")
                .arg(format!("{:.3}", in_point.max(0.0)))
                .arg("-t")
                .arg(format!("{:.3}", src_dur))
                .arg("-i")
                .arg(path);

            let a_label = format!("[a{}]", audio_labels.len());
            let delay_ms = (abs_start * 1000.0).round() as u64;
            let mut chain = format!("[{}:a]asetpts=PTS-STARTPTS", *input_idx);
            if *reversed {
                chain.push_str(",areverse");
            }
            chain.push_str(&build_atempo_chain(eff_sp));
            chain.push_str(&build_audio_eq_filter(combined_eq));
            chain.push_str(&build_volume_filter_expr(clip, *volume, dur));
            chain.push_str(&format!(",adelay={}:all=1{}", delay_ms, a_label));
            filter_parts.push(chain);
            audio_labels.push(a_label);
            *input_idx += 1;
        }
        _ => {}
    }
}

#[cfg(feature = "ffmpeg-cli")]
fn append_workspace_audio_inputs(
    cmd: &mut Command,
    workspace: &crate::ReelWorkspace,
    asset_paths: &HashMap<uuid::Uuid, PathBuf>,
    input_idx: &mut usize,
    filter_parts: &mut Vec<String>,
) -> bool {
    let mut audio_labels: Vec<String> = Vec::new();

    for track in &workspace.root.children {
        if !track.visible || track.audio.muted {
            continue;
        }

        for clip in &track.children {
            append_clip_audio_input(
                cmd,
                clip,
                0.0,
                track.audio.eq,
                asset_paths,
                input_idx,
                filter_parts,
                &mut audio_labels,
            );
        }
    }

    let has_audio = !audio_labels.is_empty();
    if has_audio {
        if audio_labels.len() == 1 {
            filter_parts.push(format!("{}anull[outa]", audio_labels[0]));
        } else {
            filter_parts.push(format!(
                "{}amix=inputs={}:duration=longest:dropout_transition=0:normalize=0,alimiter=limit=0.98:attack=5:release=50[outa]",
                audio_labels.join(""),
                audio_labels.len(),
            ));
        }
    }
    has_audio
}

pub struct VideoExporter;

impl VideoExporter {
    /// Mengekspor `ReelWorkspace` secara penuh tanpa FFmpeg CLI menggunakan [`rona_media::MediaBackend`]
    /// native platform (Windows Media Foundation, Android `MediaCodec`, atau Browser `WebCodecs`).
    #[allow(clippy::too_many_arguments)]
    pub fn export_workspace_with_media_backend<P: AsRef<Path>, F: Fn(u32, u32, f64)>(
        workspace: &crate::ReelWorkspace,
        asset_paths: &HashMap<uuid::Uuid, PathBuf>,
        elements: &[RonaPackage],
        settings: &ExportSettings,
        output_path: P,
        backend: Arc<dyn MediaBackend>,
        progress_cb: F,
    ) -> Result<ExportStats, ExportError> {
        let canvas = workspace.root.canvas.clone().unwrap_or_default();
        let (width, height) = settings
            .resolution
            .resolve(canvas.width.max(2), canvas.height.max(2));
        let fps = settings.fps.resolve(canvas.fps.max(1));
        let bt709 = is_hd_resolution(width, height);

        let mut encode_cfg = VideoEncodeConfig::new(width, height, fps).with_quality(settings.quality);
        encode_cfg.bt709 = bt709;
        if settings.include_audio {
            encode_cfg = encode_cfg.with_audio(48_000, 2);
        }

        let raw_sink = backend
            .open_encode_sink(output_path.as_ref(), &encode_cfg)
            .map_err(|e| ExportError::ProcessFailed(e.to_string()))?;
        let encoder_name = raw_sink.encoder_name();
        let sink = Box::new(MediaEncodeSinkAdapter::new(raw_sink, fps, bt709));
        let dec_adapter: Arc<dyn ClipDecoderBackend> = Arc::new(MediaBackendClipAdapter::new(backend));

        let mut stats = Self::export_workspace_with_sink(
            workspace,
            asset_paths,
            elements,
            width,
            height,
            fps,
            Some(dec_adapter),
            sink,
            progress_cb,
        )?;
        stats.encoder_used = encoder_name;
        Ok(stats)
    }

    /// Mengekspor `ReelWorkspace` menggunakan pipeline 3-tahap konkuren (`Decode -> GPU Render -> VideoFrameSink`)
    /// tanpa bergantung pada FFmpeg CLI — siap dipakai di Android (`MediaCodec`), Windows (`MediaFoundation`), atau sink kustom.
    #[allow(clippy::too_many_arguments)]
    pub fn export_workspace_with_sink<F: Fn(u32, u32, f64)>(
        workspace: &crate::ReelWorkspace,
        asset_paths: &HashMap<uuid::Uuid, PathBuf>,
        elements: &[RonaPackage],
        width: u32,
        height: u32,
        fps: u32,
        decoder_backend: Option<Arc<dyn ClipDecoderBackend>>,
        mut sink: Box<dyn VideoFrameSink>,
        progress_cb: F,
    ) -> Result<ExportStats, ExportError> {
        reset_export_cancel();
        let width = align_even_dim(width);
        let height = align_even_dim(height);
        let fps = fps.max(1);
        let canvas_w = workspace
            .root
            .canvas
            .as_ref()
            .map(|c| c.width.max(1))
            .unwrap_or(width);
        let canvas_h = workspace
            .root
            .canvas
            .as_ref()
            .map(|c| c.height.max(1))
            .unwrap_or(height);
        let duration = workspace.duration().max(0.1);
        let total_frames = ((duration * fps as f64).ceil() as u32).max(1);
        let bt709_matrix = is_hd_resolution(width, height);
        let render_ctx_opt = RenderContext::new_headless(RenderConfig::scaled(canvas_w, canvas_h, width, height).with_bt709(is_hd_resolution(width, height))).ok();
        let use_gpu_nv12 =
            sink.prefers_nv12() && render_ctx_opt.is_some() && width % 4 == 0 && height % 2 == 0;
        let start_time = Instant::now();

        struct PreSampledFrames {
            fps: f64,
            videos: HashMap<(uuid::Uuid, i64, u32, u32, u8), Arc<Vec<u8>>>,
            transitions: HashMap<
                (Option<uuid::Uuid>, Option<uuid::Uuid>, i64),
                (TransitionSource, TransitionSource),
            >,
        }
        impl FrameProvider for PreSampledFrames {
            fn sample_video_frame(
                &mut self,
                asset_id: uuid::Uuid,
                media_time: f64,
                width: u32,
                height: u32,
            ) -> Option<Arc<Vec<u8>>> {
                self.sample_video_frame_fit(
                    asset_id,
                    media_time,
                    width,
                    height,
                    rona_core::MediaFit::Contain,
                )
            }
            fn sample_video_frame_fit(
                &mut self,
                asset_id: uuid::Uuid,
                media_time: f64,
                width: u32,
                height: u32,
                fit: rona_core::MediaFit,
            ) -> Option<Arc<Vec<u8>>> {
                let b = (media_time.max(0.0) * self.fps).round() as i64;
                self.videos
                    .get(&(asset_id, b, width, height, fit_tag_of(fit)))
                    .cloned()
            }
            fn sample_transition_sources(
                &mut self,
                target_a: Option<uuid::Uuid>,
                target_b: Option<uuid::Uuid>,
                timeline_time: f64,
                _width: u32,
                _height: u32,
            ) -> Option<(TransitionSource, TransitionSource)> {
                let b = (timeline_time.max(0.0) * self.fps).round() as i64;
                self.transitions.get(&(target_a, target_b, b)).cloned()
            }
        }

        let (render_tx, render_rx) =
            std::sync::mpsc::sync_channel::<(u32, rona_core::RenderPlan, PreSampledFrames)>(4);
        let (encode_tx, encode_rx) =
            std::sync::mpsc::sync_channel::<Result<(u32, Vec<u8>, bool), ExportError>>(4);

        let font_bufs_shared = Arc::new(load_workspace_fonts(workspace));
        let ws_decode = workspace.clone();
        let elements_decode = elements.to_vec();
        let assets_decode = asset_paths.clone();
        let fonts_decode = (*font_bufs_shared).clone();

        let decode_handle = std::thread::spawn(move || {
            let mut frame_provider = ReelFrameProvider::new(assets_decode)
                .with_workspace(&ws_decode)
                .with_fps(fps)
                .with_context(
                    elements_decode,
                    ws_decode.bundled_assets.clone(),
                    fonts_decode,
                );
            if let Some(backend) = decoder_backend {
                frame_provider = frame_provider.with_decoder_backend(backend);
            }
            let empty_params = HashMap::new();
            let sx_scale = width as f32 / canvas_w.max(1) as f32;
            let sy_scale = height as f32 / canvas_h.max(1) as f32;

            for fi in 0..total_frames {
                if is_export_cancelled() {
                    break;
                }
                let t = fi as f64 / fps as f64;
                let plan = rona_core::evaluate_rona(&ws_decode.root, t, &empty_params);
                let mut pre = PreSampledFrames {
                    fps: fps as f64,
                    videos: HashMap::new(),
                    transitions: HashMap::new(),
                };
                if let Some(rona_core::ResolvedCanvasBackground::Video {
                    asset_id: Some(aid),
                    fit,
                    media_time,
                    blur,
                    ..
                }) = &plan.background
                {
                    let (bg_w, bg_h) = if *blur > 0.5 {
                        rona_render::blurred_bg_dims(width, height)
                    } else {
                        (width, height)
                    };
                    if let Some(bg_buf) =
                        frame_provider.sample_video_frame_fit(*aid, *media_time, bg_w, bg_h, *fit)
                    {
                        let b = (media_time.max(0.0) * fps as f64).round() as i64;
                        pre.videos
                            .insert((*aid, b, bg_w, bg_h, fit_tag_of(*fit)), bg_buf);
                    }
                }
                let blurred_bg_blur = match &plan.background {
                    Some(rona_core::ResolvedCanvasBackground::BlurredSource { blur, .. }) => {
                        Some(*blur)
                    }
                    _ => None,
                };
                let mut blurred_bg_populated = false;
                for item in &plan.items {
                    match &item.body {
                        rona_core::ResolvedNodeBody::Video {
                            asset_id: Some(aid),
                            width: bw,
                            height: bh,
                            fit,
                            media_time,
                            ..
                        } => {
                            let base_w = (bw * sx_scale).round().max(1.0) as u32;
                            let base_h = (bh * sy_scale).round().max(1.0) as u32;
                            if let Some(buf) = frame_provider
                                .sample_video_frame_fit(*aid, *media_time, base_w, base_h, *fit)
                            {
                                let b = (media_time.max(0.0) * fps as f64).round() as i64;
                                pre.videos.insert(
                                    (*aid, b, base_w, base_h, fit_tag_of(*fit)),
                                    Arc::clone(&buf),
                                );
                                if let Some(blur_amt) = blurred_bg_blur {
                                    if !blurred_bg_populated {
                                        let (bg_w, bg_h) = if blur_amt > 0.5 {
                                            rona_render::blurred_bg_dims(width, height)
                                        } else {
                                            (width, height)
                                        };
                                        let bg_buf = if base_w == bg_w
                                            && base_h == bg_h
                                            && *fit == rona_core::MediaFit::Cover
                                        {
                                            Arc::clone(&buf)
                                        } else {
                                            Arc::new(downsample_rgba_cover(
                                                &buf, base_w, base_h, bg_w, bg_h,
                                            ))
                                        };
                                        pre.videos.insert(
                                            (
                                                *aid,
                                                b,
                                                bg_w,
                                                bg_h,
                                                fit_tag_of(rona_core::MediaFit::Cover),
                                            ),
                                            bg_buf,
                                        );
                                        blurred_bg_populated = true;
                                    }
                                }
                            }
                        }
                        rona_core::ResolvedNodeBody::Transition {
                            target_a, target_b, ..
                        } => {
                            if let Some((in_a, in_b)) = frame_provider.sample_transition_sources(
                                *target_a, *target_b, plan.time, width, height,
                            ) {
                                for side in [&in_a, &in_b] {
                                    if let TransitionSource::Plan(sub_plan) = side {
                                        for sub_it in &sub_plan.items {
                                            if let rona_core::ResolvedNodeBody::Video {
                                                asset_id: Some(aid),
                                                width: bw,
                                                height: bh,
                                                fit,
                                                media_time,
                                                ..
                                            } = &sub_it.body
                                            {
                                                let base_w = (bw * sx_scale).round().max(1.0) as u32;
                                                let base_h = (bh * sy_scale).round().max(1.0) as u32;
                                                let vb = (media_time.max(0.0) * fps as f64).round() as i64;
                                                let vkey = (*aid, vb, base_w, base_h, fit_tag_of(*fit));
                                                if !pre.videos.contains_key(&vkey) {
                                                    if let Some(vbuf) = frame_provider
                                                        .sample_video_frame_fit(
                                                            *aid, *media_time, base_w, base_h, *fit,
                                                        )
                                                    {
                                                        pre.videos.insert(vkey, vbuf);
                                                    }
                                                }
                                            }
                                        }
                                    }
                                }
                                let b = (plan.time.max(0.0) * fps as f64).round() as i64;
                                pre.transitions.insert((*target_a, *target_b, b), (in_a, in_b));
                            }
                        }
                        _ => {}
                    }
                }
                if render_tx.send((fi, plan, pre)).is_err() {
                    break;
                }
            }
        });

        let elements_render = elements.to_vec();
        let assets_render = asset_paths.clone();
        let bundled_render = workspace.bundled_assets.clone();
        let fonts_render = Arc::clone(&font_bufs_shared);
        let mut render_ctx = render_ctx_opt;
        let render_handle = std::thread::spawn(move || {
            let font_refs: Vec<&[u8]> = fonts_render.iter().map(|v| v.as_slice()).collect();
            let store = AssetStore::empty()
                .with_elements(&elements_render)
                .with_asset_paths(&assets_render)
                .with_bundled_assets(&bundled_render)
                .with_custom_fonts(&font_refs);
            let mut pending_nv12: Option<(u32, rona_render::AsyncExportTicket)> = None;
            for (fi, plan, mut pre) in render_rx {
                let bg_override = if plan.background.is_some() {
                    None
                } else {
                    Some("#000000".to_string())
                };
                let Some(ctx) = render_ctx.as_mut() else {
                    let _ = encode_tx.send(Err(ExportError::ProcessFailed(
                        "GPU RenderContext tidak tersedia".to_string(),
                    )));
                    break;
                };
                ctx.set_config(
                    RenderConfig::scaled(canvas_w, canvas_h, width, height)
                        .with_background_opt(bg_override)
                        .with_bt709(bt709_matrix),
                );
                if use_gpu_nv12 {
                    let ticket_res = ctx
                        .submit_export_frame(
                            &plan,
                            Some(&mut pre),
                            &store,
                            rona_render::ExportFormat::Nv12 { bt709: bt709_matrix },
                        )
                        .map_err(|err| {
                            ExportError::ProcessFailed(format!(
                                "Gagal submit async NV12 frame {}: {}",
                                fi, err
                            ))
                        });
                    if let Some((prev_fi, prev_ticket)) = pending_nv12.take() {
                        let prev_res = ctx
                            .collect_export_frame(prev_ticket)
                            .map(|bytes| (prev_fi, bytes, true))
                            .map_err(|err| {
                                ExportError::ProcessFailed(format!(
                                    "Gagal collect async NV12 frame {}: {}",
                                    prev_fi, err
                                ))
                            });
                        let prev_err = prev_res.is_err();
                        if encode_tx.send(prev_res).is_err() || prev_err {
                            break;
                        }
                    }
                    match ticket_res {
                        Ok(ticket) => pending_nv12 = Some((fi, ticket)),
                        Err(err) => {
                            let _ = encode_tx.send(Err(err));
                            break;
                        }
                    }
                    continue;
                }
                let res = ctx
                    .render_to_rgba(&plan, Some(&mut pre), &store)
                    .map(|bytes| (fi, bytes, false))
                    .map_err(|e| ExportError::ProcessFailed(format!("Gagal render frame {}: {}", fi, e)));
                let is_err = res.is_err();
                if encode_tx.send(res).is_err() || is_err {
                    break;
                }
            }
            if let (Some(ctx), Some((last_fi, last_ticket))) = (render_ctx.as_ref(), pending_nv12.take()) {
                let last_res = ctx
                    .collect_export_frame(last_ticket)
                    .map(|bytes| (last_fi, bytes, true))
                    .map_err(|err| {
                        ExportError::ProcessFailed(format!(
                            "Gagal collect async NV12 frame terakhir {}: {}",
                            last_fi, err
                        ))
                    });
                let _ = encode_tx.send(last_res);
            }
        });

        let mut sink_err: Option<ExportError> = None;
        for frame_res in encode_rx {
            match frame_res {
                Ok((fi, bytes, is_nv12)) => {
                    if let Err(err) = sink.write_frame(fi, &bytes, is_nv12) {
                        sink_err = Some(err);
                        break;
                    }
                    let elapsed = start_time.elapsed().as_secs_f64();
                    progress_cb(fi + 1, total_frames, elapsed);
                }
                Err(err) => {
                    sink_err = Some(err);
                    break;
                }
            }
        }
        let _ = render_handle.join();
        let _ = decode_handle.join();
        if let Some(err) = sink_err {
            return Err(err);
        }
        sink.finish()?;

        let total_elapsed = start_time.elapsed().as_secs_f64();
        let render_fps = total_frames as f64 / total_elapsed.max(0.001);
        progress_cb(total_frames, total_frames, total_elapsed);
        Ok(ExportStats {
            total_frames,
            elapsed_seconds: total_elapsed,
            fps: render_fps,
            encoder_used: "native-sink",
        })
    }
}

#[cfg(feature = "ffmpeg-cli")]
impl VideoExporter {
    /// Mengekspor dokumen `Rona` ke file MP4 dengan akselerasi hardware melalui `rona-render`.
    pub fn export_rona_mp4<P: AsRef<Path>, F: Fn(u32, u32, f64)>(
        root: &Rona,
        duration_seconds: f64,
        output_path: P,
        progress_cb: F,
    ) -> Result<ExportStats, ExportError> {
        if !duration_seconds.is_finite() || duration_seconds <= 0.0 {
            return Err(ExportError::ProcessFailed(
                "Durasi ekspor harus lebih besar dari 0 detik".to_string(),
            ));
        }

        let canvas = root.canvas.clone().unwrap_or_default();
        let width = align_even_dim(canvas.width.max(64));
        let height = align_even_dim(canvas.height.max(64));
        let fps = canvas.fps.max(1);
        let total_frames = ((duration_seconds * fps as f64).ceil() as u32).max(1);

        let encoder = VideoEncoderCodec::detect_best();
        let encoder_name = encoder.ffmpeg_name();
        tracing::info!(
            "Memulai ekspor video MP4 (Rona-Native): {}x{} @ {}fps, {} frame menggunakan {}",
            width,
            height,
            fps,
            total_frames,
            encoder.display_name()
        );

        let mut cmd = Command::new("ffmpeg");
        cmd.arg("-y")
            .arg("-f")
            .arg("rawvideo")
            .arg("-vcodec")
            .arg("rawvideo")
            .arg("-s")
            .arg(format!("{}x{}", width, height))
            .arg("-pix_fmt")
            .arg("rgba")
            .arg("-r")
            .arg(fps.to_string())
            .arg("-i")
            .arg("-")
            .arg("-vf")
            .arg(color_matrix_scale_filter(width, height))
            .arg("-c:v")
            .arg(encoder_name)
            .arg("-pix_fmt")
            .arg(encoder.output_pix_fmt());

        add_hd_color_tags(&mut cmd, width, height);

        encoder.add_quality_args(&mut cmd, width, height);

        cmd.arg(output_path.as_ref())
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::piped());

        let mut child = cmd.spawn().map_err(ExportError::ProcessSpawn)?;
        let mut stdin = child.stdin.take().ok_or_else(|| {
            ExportError::ProcessFailed("Gagal membuka stdin FFmpeg".to_string())
        })?;
        let stderr_handle = child.stderr.take().map(|mut stderr| {
            std::thread::spawn(move || {
                let mut buf = String::new();
                let _ = stderr.read_to_string(&mut buf);
                buf
            })
        });

        let mut render_ctx = RenderContext::new_headless(RenderConfig::new(width, height))
            .map_err(|e| ExportError::ProcessFailed(format!("Gagal inisialisasi GPU RenderContext: {e}")))?;
        let start_time = Instant::now();
        let empty_props = HashMap::new();
        let empty_store = AssetStore::empty();

        let mut pending: Option<(u32, rona_render::AsyncExportTicket)> = None;
        for frame_idx in 0..total_frames {
            let timestamp = frame_idx as f64 / fps as f64;
            let plan = rona_core::evaluate_rona(root, timestamp, &empty_props);
            let next_ticket = render_ctx
                .submit_export_frame(
                    &plan,
                    None,
                    &empty_store,
                    rona_render::ExportFormat::Rgba8,
                )
                .map_err(|e| {
                    ExportError::ProcessFailed(format!("Gagal render frame {}: {}", frame_idx, e))
                })?;

            if let Some((prev_idx, prev_ticket)) = pending.replace((frame_idx, next_ticket)) {
                let frame_buffer = render_ctx.collect_export_frame(prev_ticket).map_err(|e| {
                    ExportError::ProcessFailed(format!("Gagal readback frame {}: {}", prev_idx, e))
                })?;
                stdin
                    .write_all(&frame_buffer)
                    .map_err(ExportError::PipeWrite)?;
                let elapsed = start_time.elapsed().as_secs_f64();
                progress_cb(prev_idx + 1, total_frames, elapsed);
            }
        }
        if let Some((prev_idx, prev_ticket)) = pending {
            let frame_buffer = render_ctx.collect_export_frame(prev_ticket).map_err(|e| {
                ExportError::ProcessFailed(format!("Gagal readback frame {}: {}", prev_idx, e))
            })?;
            stdin
                .write_all(&frame_buffer)
                .map_err(ExportError::PipeWrite)?;
            let elapsed = start_time.elapsed().as_secs_f64();
            progress_cb(prev_idx + 1, total_frames, elapsed);
        }

        // Tutup pipe stdin agar FFmpeg melakukan finalisasi container MP4
        drop(stdin);

        let status = child.wait().map_err(ExportError::ProcessSpawn)?;
        let stderr = stderr_handle
            .and_then(|h| h.join().ok())
            .unwrap_or_default();
        if !status.success() {
            return Err(ExportError::ProcessFailed(format!(
                "{}: {}",
                status,
                stderr.lines().last().unwrap_or("")
            )));
        }

        let total_elapsed = start_time.elapsed().as_secs_f64();
        let render_fps = total_frames as f64 / total_elapsed.max(0.001);

        tracing::info!(
            "Ekspor video selesai dalam {:.2} detik ({:.1} fps render speed)!",
            total_elapsed,
            render_fps
        );

        Ok(ExportStats {
            total_frames,
            elapsed_seconds: total_elapsed,
            fps: render_fps,
            encoder_used: encoder.display_name(),
        })
    }

    /// Mengekspor hasil editing timeline nyata dari ReelWorkspace ke MP4
    /// dengan evaluasi transformasi, rotasi, keyframe, transisi, dan overlay
    /// yang konsisten dengan live preview.
    #[allow(clippy::too_many_arguments)]
    pub fn export_workspace_mp4<P: AsRef<Path>, F: Fn(u32, u32, f64)>(
        workspace: &crate::ReelWorkspace,
        asset_paths: &HashMap<uuid::Uuid, PathBuf>,
        elements: &[RonaPackage],
        width: u32,
        height: u32,
        fps: u32,
        output_path: P,
        progress_cb: F,
    ) -> Result<ExportStats, ExportError> {
        let width = align_even_dim(width);
        let height = align_even_dim(height);
        let fps = fps.max(1);
        let canvas_w = workspace
            .root
            .canvas
            .as_ref()
            .map(|c| c.width.max(1))
            .unwrap_or(width);
        let canvas_h = workspace
            .root
            .canvas
            .as_ref()
            .map(|c| c.height.max(1))
            .unwrap_or(height);
        let canvas_fps = workspace
            .root
            .canvas
            .as_ref()
            .map(|c| c.fps.max(1))
            .unwrap_or(fps);

        let settings = ExportSettings::default();
        if (width, height) == settings.resolution.resolve(canvas_w, canvas_h)
            && fps == settings.fps.resolve(canvas_fps)
        {
            return Self::export_workspace_with_settings(
                workspace,
                asset_paths,
                elements,
                &settings,
                output_path,
                progress_cb,
            );
        }
        Self::export_workspace_resolved(
            workspace,
            asset_paths,
            elements,
            width,
            height,
            fps,
            &settings,
            output_path.as_ref(),
            progress_cb,
        )
    }

    /// Mengekspor hasil editing timeline nyata dari ReelWorkspace sesuai `ExportSettings`
    /// (format MP4/MOV/WebM/GIF, resolusi, FPS, kualitas, encoder, serta audio).
    #[allow(clippy::too_many_arguments)]
    pub fn export_workspace_with_settings<P: AsRef<Path>, F: Fn(u32, u32, f64)>(
        workspace: &crate::ReelWorkspace,
        asset_paths: &HashMap<uuid::Uuid, PathBuf>,
        elements: &[RonaPackage],
        settings: &ExportSettings,
        output_path: P,
        progress_cb: F,
    ) -> Result<ExportStats, ExportError> {
        let canvas = workspace.root.canvas.clone().unwrap_or_default();
        let canvas_w = canvas.width.max(2);
        let canvas_h = canvas.height.max(2);
        let canvas_fps = canvas.fps.max(1);
        let (width, height) = settings.resolution.resolve(canvas_w, canvas_h);
        let fps = settings.fps.resolve(canvas_fps);
        Self::export_workspace_resolved(
            workspace,
            asset_paths,
            elements,
            width,
            height,
            fps,
            settings,
            output_path.as_ref(),
            progress_cb,
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn export_workspace_resolved<F: Fn(u32, u32, f64)>(
        workspace: &crate::ReelWorkspace,
        asset_paths: &HashMap<uuid::Uuid, PathBuf>,
        elements: &[RonaPackage],
        width: u32,
        height: u32,
        fps: u32,
        settings: &ExportSettings,
        output_path: &Path,
        progress_cb: F,
    ) -> Result<ExportStats, ExportError> {
        let width = align_even_dim(width);
        let height = align_even_dim(height);
        let fps = fps.max(1);
        let canvas_w = workspace
            .root
            .canvas
            .as_ref()
            .map(|c| c.width.max(1))
            .unwrap_or(width);
        let canvas_h = workspace
            .root
            .canvas
            .as_ref()
            .map(|c| c.height.max(1))
            .unwrap_or(height);

        reset_export_cancel();
        let duration = workspace.duration().max(0.1);
        let total_frames = ((duration * fps as f64).ceil() as u32).max(1);

        let encoder_used = encoder_label_for_settings(settings);
        tracing::info!(
            "Memulai ekspor {}: {}x{} (kanvas {}x{}) @ {}fps, {:.2}s ({} frame) via {}",
            settings.format.label(),
            width,
            height,
            canvas_w,
            canvas_h,
            fps,
            duration,
            total_frames,
            encoder_used
        );

        let mut raw_clips: Vec<&Rona> = workspace
            .primary_video_track_idx().and_then(|i| workspace.track(i))
            .map(|t| {
                t.children
                    .iter()
                    .filter(|c| matches!(c.body, RonaBody::Video { .. } | RonaBody::Image { .. }))
                    .collect()
            })
            .unwrap_or_default();
        raw_clips.sort_by(|a, b| a.timing.start.total_cmp(&b.timing.start));

        let mut video_clips = Vec::new();
        for clip in raw_clips {
            let dur = crate::clip_duration(clip);
            if dur <= 0.01 {
                continue;
            }
            let Some(asset_id) = crate::clip_asset_id(clip) else {
                continue;
            };
            let Some(path) = asset_paths.get(&asset_id) else {
                continue;
            };
            let is_image = matches!(clip.body, RonaBody::Image { .. }) || is_image_path(path);

            video_clips.push(ExportVideoClip {
                clip: clip.clone(),
                path: path.clone(),
                start: clip.timing.start,
                duration: dur,
                in_point: crate::clip_in_point(clip).max(0.0),
                speed: crate::clip_speed(clip).max(0.05),
                is_image,
                reversed: crate::clip_reversed(clip),
            });
        }

        let needs_cpu_video_compositor = needs_full_compositor(workspace);
        if needs_cpu_video_compositor {
            tracing::info!(
                "[export-diag] Routing ke Headless GPU Compositor | alasan: {}",
                describe_full_compositor_reasons(workspace)
            );
        } else {
            tracing::info!("[export-diag] Routing ke Jalur Cepat FFmpeg");
        }

        if !needs_cpu_video_compositor {
            return export_workspace_ffmpeg_fast(
                workspace,
                &video_clips,
                elements,
                asset_paths,
                canvas_w,
                canvas_h,
                width,
                height,
                fps,
                duration,
                total_frames,
                settings,
                output_path,
                progress_cb,
            );
        }

        let render_ctx_opt = RenderContext::new_headless(RenderConfig::scaled(canvas_w, canvas_h, width, height).with_bt709(is_hd_resolution(width, height))).ok();
        let use_gpu_nv12 = settings.format != ExportFormat::Gif
            && render_ctx_opt.is_some()
            && width % 4 == 0
            && height % 2 == 0;
        let bt709_matrix = is_hd_resolution(width, height);

        let mut cmd = Command::new("ffmpeg");
        cmd.arg("-y")
            .arg("-f")
            .arg("rawvideo")
            .arg("-pix_fmt")
            .arg(if use_gpu_nv12 { "nv12" } else { "rgba" });
        cmd.arg("-s")
            .arg(format!("{}x{}", width, height))
            .arg("-r")
            .arg(fps.to_string())
            .arg("-i")
            .arg("pipe:0");

        let mut input_idx = 1usize;
        let mut filter_parts = Vec::new();
        let has_audio = if settings.include_audio && settings.format != ExportFormat::Gif {
            append_workspace_audio_inputs(
                &mut cmd,
                workspace,
                asset_paths,
                &mut input_idx,
                &mut filter_parts,
            )
        } else {
            false
        };

        if settings.format == ExportFormat::Gif {
            filter_parts.push(
                "[0:v]split[s0][s1];[s0]palettegen=stats_mode=diff[p];[s1][p]paletteuse=dither=bayer:bayer_scale=3[gifout]"
                    .to_string(),
            );
            cmd.arg("-filter_complex")
                .arg(filter_parts.join(";"))
                .arg("-map")
                .arg("[gifout]")
                .arg("-t")
                .arg(format!("{:.3}", duration))
                .arg("-loop")
                .arg("0");
        } else {
            if use_gpu_nv12 {
                // Input sudah dalam format NV12 BT.709/BT.601 TV-range langsung dari GPU compute shader
                if has_audio {
                    cmd.arg("-filter_complex").arg(filter_parts.join(";"));
                }
                cmd.arg("-map").arg("0:v");
            } else {
                let color_vf = color_matrix_scale_filter(width, height);
                if has_audio {
                    filter_parts.push(format!("[0:v]{}[outv]", color_vf));
                    cmd.arg("-filter_complex")
                        .arg(filter_parts.join(";"))
                        .arg("-map")
                        .arg("[outv]");
                } else {
                    cmd.arg("-vf").arg(color_vf).arg("-map").arg("0:v");
                }
            }
            if has_audio {
                let audio_codec = match settings.format {
                    ExportFormat::WebM => "libopus",
                    _ => "aac",
                };
                let audio_bitrate = format!("{}k", settings.audio_bitrate_kbps.max(64));
                cmd.arg("-map")
                    .arg("[outa]")
                    .arg("-c:a")
                    .arg(audio_codec)
                    .arg("-ar")
                    .arg("48000")
                    .arg("-ac")
                    .arg("2")
                    .arg("-b:a")
                    .arg(audio_bitrate);
            }

            cmd.arg("-t").arg(format!("{:.3}", duration));
            match settings.format {
                ExportFormat::Mp4 | ExportFormat::Mov => {
                    let encoder = resolve_h264_encoder(settings.encoder);
                    cmd.arg("-c:v")
                        .arg(encoder.ffmpeg_name())
                        .arg("-pix_fmt")
                        .arg(encoder.output_pix_fmt());
                    add_hd_color_tags(&mut cmd, width, height);
                    encoder.add_quality_args_with_preset(&mut cmd, width, height, settings.quality);
                }
                ExportFormat::WebM => {
                    cmd.arg("-c:v")
                        .arg("libvpx-vp9")
                        .arg("-crf")
                        .arg(vp9_crf_for_quality(settings.quality))
                        .arg("-b:v")
                        .arg("0")
                        .arg("-deadline")
                        .arg("good")
                        .arg("-cpu-used")
                        .arg("4")
                        .arg("-row-mt")
                        .arg("1")
                        .arg("-pix_fmt")
                        .arg("yuv420p");
                    add_hd_color_tags(&mut cmd, width, height);
                }
                ExportFormat::Gif => unreachable!(),
            }
        }

        cmd.arg("-progress")
            .arg("pipe:1")
            .arg("-nostats")
            .arg(output_path)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());

        let start_time = Instant::now();
        let mut child = cmd.spawn().map_err(ExportError::ProcessSpawn)?;

        // Drain stderr di thread terpisah agar tidak pernah terjadi deadlock 3-arah pada pipe.
        let stderr_handle = child.stderr.take().map(|mut stderr| {
            std::thread::spawn(move || {
                let mut buf = String::new();
                let _ = stderr.read_to_string(&mut buf);
                buf
            })
        });

        struct PreSampledFrames {
            fps: f64,
            videos: HashMap<(uuid::Uuid, i64, u32, u32, u8), Arc<Vec<u8>>>,
            videos_nv12: HashMap<(uuid::Uuid, i64, u32, u32, u8), (Arc<Vec<u8>>, bool, bool)>,
            transitions: HashMap<
                (Option<uuid::Uuid>, Option<uuid::Uuid>, i64),
                (TransitionSource, TransitionSource),
            >,
        }
        impl FrameProvider for PreSampledFrames {
            fn sample_video_frame(
                &mut self,
                asset_id: uuid::Uuid,
                media_time: f64,
                width: u32,
                height: u32,
            ) -> Option<Arc<Vec<u8>>> {
                self.sample_video_frame_fit(
                    asset_id,
                    media_time,
                    width,
                    height,
                    rona_core::MediaFit::Contain,
                )
            }
            fn sample_video_frame_fit(
                &mut self,
                asset_id: uuid::Uuid,
                media_time: f64,
                width: u32,
                height: u32,
                fit: rona_core::MediaFit,
            ) -> Option<Arc<Vec<u8>>> {
                let b = (media_time.max(0.0) * self.fps).round() as i64;
                self.videos
                    .get(&(asset_id, b, width, height, fit_tag_of(fit)))
                    .cloned()
            }
            fn sample_video_frame_nv12_fit(
                &mut self,
                asset_id: uuid::Uuid,
                media_time: f64,
                width: u32,
                height: u32,
                fit: rona_core::MediaFit,
            ) -> Option<(Arc<Vec<u8>>, bool, bool)> {
                let b = (media_time.max(0.0) * self.fps).round() as i64;
                self.videos_nv12
                    .get(&(asset_id, b, width, height, fit_tag_of(fit)))
                    .cloned()
            }
            fn sample_transition_sources(
                &mut self,
                target_a: Option<uuid::Uuid>,
                target_b: Option<uuid::Uuid>,
                timeline_time: f64,
                _width: u32,
                _height: u32,
            ) -> Option<(TransitionSource, TransitionSource)> {
                let b = (timeline_time.max(0.0) * self.fps).round() as i64;
                self.transitions.get(&(target_a, target_b, b)).cloned()
            }
        }

        // Instrumentasi waktu per tahap (mikrodetik) agar bottleneck ekspor terukur pasti di log
        let prof_decode_us = Arc::new(std::sync::atomic::AtomicU64::new(0));
        let prof_eval_us = Arc::new(std::sync::atomic::AtomicU64::new(0));
        let prof_submit_us = Arc::new(std::sync::atomic::AtomicU64::new(0));
        let prof_collect_us = Arc::new(std::sync::atomic::AtomicU64::new(0));
        let prof_write_us = Arc::new(std::sync::atomic::AtomicU64::new(0));
        let prof_nv12_frames = Arc::new(std::sync::atomic::AtomicU64::new(0));
        let prof_ov_hits = Arc::new(std::sync::atomic::AtomicU64::new(0));
        let prof_ov_misses = Arc::new(std::sync::atomic::AtomicU64::new(0));

        // Pipeline 3-tahap konkuren (Decode -> Render -> Writer) via bounded sync_channel(4).
        let (render_tx, render_rx) =
            std::sync::mpsc::sync_channel::<(u32, rona_core::RenderPlan, PreSampledFrames)>(8);
        let (encode_tx, encode_rx) =
            std::sync::mpsc::sync_channel::<Result<Vec<u8>, ExportError>>(8);

        let font_bufs_shared = Arc::new(load_workspace_fonts(workspace));
        let ws_decode = workspace.clone();
        let elements_decode = elements.to_vec();
        let assets_decode = asset_paths.clone();
        let fonts_decode = (*font_bufs_shared).clone();

        // Tahap 1: Thread Decode (evaluasi timeline + pre-sampling frame video/transisi/background)
        let prof_decode_c = Arc::clone(&prof_decode_us);
        let prof_eval_c = Arc::clone(&prof_eval_us);
        let prof_nv12_c = Arc::clone(&prof_nv12_frames);
        let decode_handle = std::thread::spawn(move || {
            let mut frame_provider = ReelFrameProvider::new(assets_decode)
                .with_workspace(&ws_decode)
                .with_fps(fps)
                .with_context(
                    elements_decode.clone(),
                    ws_decode.bundled_assets.clone(),
                    fonts_decode,
                );
            let empty_params = HashMap::new();
            let sx_scale = width as f32 / canvas_w.max(1) as f32;
            let sy_scale = height as f32 / canvas_h.max(1) as f32;

            for fi in 0..total_frames {
                if is_export_cancelled() {
                    break;
                }
                let t_dec0 = Instant::now();
                let t = fi as f64 / fps as f64;
                // Evaluasi persis seperti Live Preview (`evaluate_rona`) agar `ComponentRef` tetap
                // dirender dengan centering `(-cw/2, -ch/2)`, clip/wipe ruang komponen, dan durasi aslinya.
                let t_ev0 = Instant::now();
                let plan = rona_core::evaluate_rona(&ws_decode.root, t, &empty_params);
                prof_eval_c.fetch_add(t_ev0.elapsed().as_micros() as u64, std::sync::atomic::Ordering::Relaxed);
                let mut pre = PreSampledFrames {
                    fps: fps as f64,
                    videos: HashMap::new(),
                    videos_nv12: HashMap::new(),
                    transitions: HashMap::new(),
                };

                // Pre-sample background video bila kanvas memakai ResolvedCanvasBackground::Video
                if let Some(rona_core::ResolvedCanvasBackground::Video {
                    asset_id: Some(aid),
                    fit,
                    media_time,
                    blur,
                    ..
                }) = &plan.background
                {
                    let (bg_w, bg_h) = if *blur > 0.5 {
                        rona_render::blurred_bg_dims(width, height)
                    } else {
                        (width, height)
                    };
                    if let Some(bg_buf) =
                        frame_provider.sample_video_frame_fit(*aid, *media_time, bg_w, bg_h, *fit)
                    {
                        let b = (media_time.max(0.0) * fps as f64).round() as i64;
                        pre.videos
                            .insert((*aid, b, bg_w, bg_h, fit_tag_of(*fit)), bg_buf);
                    }
                }

                let blurred_bg_blur = match &plan.background {
                    Some(rona_core::ResolvedCanvasBackground::BlurredSource { blur, .. }) => {
                        Some(*blur)
                    }
                    _ => None,
                };
                let mut blurred_bg_populated = false;

                for item in &plan.items {
                    match &item.body {
                        rona_core::ResolvedNodeBody::Video {
                            asset_id: Some(aid),
                            width: bw,
                            height: bh,
                            fit,
                            media_time,
                            ..
                        } => {
                            let base_w = (bw * sx_scale).round().max(1.0) as u32;
                            let base_h = (bh * sy_scale).round().max(1.0) as u32;
                            let can_use_nv12 = use_gpu_nv12
                                && base_w % 4 == 0
                                && base_h % 2 == 0
                                && item.style.strokes.is_empty()
                                && item.style.drop_shadows.is_empty()
                                && item.style.inner_shadows.is_empty();
                            if can_use_nv12 {
                                if let Some(nv12_tuple) = frame_provider
                                    .sample_video_frame_nv12_fit(*aid, *media_time, base_w, base_h, *fit)
                                {
                                    let b = (media_time.max(0.0) * fps as f64).round() as i64;
                                    pre.videos_nv12.insert(
                                        (*aid, b, base_w, base_h, fit_tag_of(*fit)),
                                        nv12_tuple,
                                    );
                                    if blurred_bg_blur.is_some() {
                                        blurred_bg_populated = true;
                                    }
                                    prof_nv12_c.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                                    continue;
                                }
                            }
                            if let Some(buf) = frame_provider
                                .sample_video_frame_fit(*aid, *media_time, base_w, base_h, *fit)
                            {
                                let b = (media_time.max(0.0) * fps as f64).round() as i64;
                                pre.videos.insert(
                                    (*aid, b, base_w, base_h, fit_tag_of(*fit)),
                                    Arc::clone(&buf),
                                );

                                // Untuk BlurredSource, lakukan downsample di memori dari frame yang sudah didekode
                                // tanpa membuka proses dekoder FFmpeg kedua.
                                if let Some(blur_amt) = blurred_bg_blur {
                                    if !blurred_bg_populated {
                                        let (bg_w, bg_h) = if blur_amt > 0.5 {
                                            rona_render::blurred_bg_dims(width, height)
                                        } else {
                                            (width, height)
                                        };
                                        let bg_buf = if base_w == bg_w
                                            && base_h == bg_h
                                            && *fit == rona_core::MediaFit::Cover
                                        {
                                            Arc::clone(&buf)
                                        } else {
                                            Arc::new(downsample_rgba_cover(
                                                &buf, base_w, base_h, bg_w, bg_h,
                                            ))
                                        };
                                        pre.videos.insert(
                                            (
                                                *aid,
                                                b,
                                                bg_w,
                                                bg_h,
                                                fit_tag_of(rona_core::MediaFit::Cover),
                                            ),
                                            bg_buf,
                                        );
                                        blurred_bg_populated = true;
                                    }
                                }
                            }
                        }
                        rona_core::ResolvedNodeBody::Transition {
                            target_a, target_b, ..
                        } => {
                            if let Some((in_a, in_b)) = frame_provider.sample_transition_sources(
                                *target_a, *target_b, plan.time, width, height,
                            ) {
                                for side in [&in_a, &in_b] {
                                    if let TransitionSource::Plan(sub_plan) = side {
                                        for sub_it in &sub_plan.items {
                                            if let rona_core::ResolvedNodeBody::Video {
                                                asset_id: Some(aid),
                                                width: bw,
                                                height: bh,
                                                fit,
                                                media_time,
                                                ..
                                            } = &sub_it.body
                                            {
                                                let base_w = (bw * sx_scale).round().max(1.0) as u32;
                                                let base_h = (bh * sy_scale).round().max(1.0) as u32;
                                                let vb = (media_time.max(0.0) * fps as f64).round() as i64;
                                                let vkey = (*aid, vb, base_w, base_h, fit_tag_of(*fit));
                                                let sub_can_nv12 = use_gpu_nv12
                                                    && base_w % 4 == 0
                                                    && base_h % 2 == 0
                                                    && sub_it.style.strokes.is_empty()
                                                    && sub_it.style.drop_shadows.is_empty()
                                                    && sub_it.style.inner_shadows.is_empty();
                                                if sub_can_nv12 && !pre.videos_nv12.contains_key(&vkey) {
                                                    if let Some(nv12_tuple) = frame_provider
                                                        .sample_video_frame_nv12_fit(
                                                            *aid, *media_time, base_w, base_h, *fit,
                                                        )
                                                    {
                                                        pre.videos_nv12.insert(vkey, nv12_tuple);
                                                        prof_nv12_c.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                                                        continue;
                                                    }
                                                }
                                                if !pre.videos.contains_key(&vkey) {
                                                    if let Some(vbuf) = frame_provider
                                                        .sample_video_frame_fit(
                                                            *aid, *media_time, base_w, base_h, *fit,
                                                        )
                                                    {
                                                        pre.videos.insert(vkey, vbuf);
                                                    }
                                                }
                                            }
                                        }
                                    }
                                }
                                let b = (plan.time.max(0.0) * fps as f64).round() as i64;
                                pre.transitions.insert((*target_a, *target_b, b), (in_a, in_b));
                            }
                        }
                        _ => {}
                    }
                }

                let frame_dec_us = t_dec0.elapsed().as_micros() as u64;
                prof_decode_c.fetch_add(
                    frame_dec_us,
                    std::sync::atomic::Ordering::Relaxed,
                );
                if render_tx.send((fi, plan, pre)).is_err() {
                    break;
                }
            }
            let nf_d = total_frames.max(1) as f64;
            let eval_ms = prof_eval_c.load(std::sync::atomic::Ordering::Relaxed) as f64 / 1000.0 / nf_d;
            let dec_ms = prof_decode_c.load(std::sync::atomic::Ordering::Relaxed) as f64 / 1000.0 / nf_d;
            tracing::info!(
                "[export-diag] Decode detail: eval={:.2}ms/f, video_sample={:.2}ms/f | reopens(nv12={}, rgba={}) | hits(fwd={}, exact={}, recent={}, rev_cache={}) | open_total={:.2}s, read_total={:.2}s | skip_scale(yes={}, no={})",
                eval_ms,
                (dec_ms - eval_ms).max(0.0),
                frame_provider.diag_nv12_reopens,
                frame_provider.diag_rgba_reopens,
                frame_provider.diag_fwd_hits,
                frame_provider.diag_exact_hits,
                frame_provider.diag_recent_hits,
                frame_provider.diag_rev_hits,
                frame_provider.diag_open_us as f64 / 1_000_000.0,
                frame_provider.diag_read_us as f64 / 1_000_000.0,
                frame_provider.diag_skip_scale_yes,
                frame_provider.diag_skip_scale_no
            );
        });

        // Tahap 2: Thread Render (GPU compositing via render_plan_rgba_scaled_with_custom)
        let elements_render = elements.to_vec();
        let assets_render = asset_paths.clone();
        let bundled_render = workspace.bundled_assets.clone();
        let fonts_render = Arc::clone(&font_bufs_shared);
        let mut render_ctx = render_ctx_opt;
        let prof_submit_c = Arc::clone(&prof_submit_us);
        let prof_collect_c = Arc::clone(&prof_collect_us);
        let prof_ov_hits_c = Arc::clone(&prof_ov_hits);
        let prof_ov_misses_c = Arc::clone(&prof_ov_misses);
        let render_handle = std::thread::spawn(move || {
            let font_refs: Vec<&[u8]> = fonts_render.iter().map(|v| v.as_slice()).collect();
            let store = AssetStore::empty()
                .with_elements(&elements_render)
                .with_asset_paths(&assets_render)
                .with_bundled_assets(&bundled_render)
                .with_custom_fonts(&font_refs);
            let mut pending_nv12: std::collections::VecDeque<(u32, rona_render::AsyncExportTicket)> = std::collections::VecDeque::with_capacity(3);
            for (fi, plan, mut pre) in render_rx {
                let bg_override = if plan.background.is_some() {
                    None
                } else {
                    Some("#000000".to_string())
                };
                let Some(ctx) = render_ctx.as_mut() else {
                    let _ = encode_tx.send(Err(ExportError::ProcessFailed(
                        "GPU RenderContext tidak tersedia".to_string(),
                    )));
                    break;
                };
                ctx.set_config(
                    RenderConfig::scaled(canvas_w, canvas_h, width, height)
                        .with_background_opt(bg_override)
                        .with_bt709(bt709_matrix),
                );
                if use_gpu_nv12 {
                    let t_sub0 = Instant::now();
                    let ticket_res = ctx
                        .submit_export_frame(
                            &plan,
                            Some(&mut pre),
                            &store,
                            rona_render::ExportFormat::Nv12 { bt709: bt709_matrix },
                        )
                        .map_err(|err| {
                            ExportError::ProcessFailed(format!(
                                "Gagal submit async NV12 frame {}: {}",
                                fi, err
                            ))
                        });
                    prof_submit_c.fetch_add(
                        t_sub0.elapsed().as_micros() as u64,
                        std::sync::atomic::Ordering::Relaxed,
                    );
                    match ticket_res {
                        Ok(ticket) => pending_nv12.push_back((fi, ticket)),
                        Err(err) => {
                            let _ = encode_tx.send(Err(err));
                            break;
                        }
                    }
                    while pending_nv12.len() >= 3 {
                        if let Some((prev_fi, prev_ticket)) = pending_nv12.pop_front() {
                            let t_col0 = Instant::now();
                            let prev_res = ctx.collect_export_frame(prev_ticket).map_err(|err| {
                                ExportError::ProcessFailed(format!(
                                    "Gagal collect async NV12 frame {}: {}",
                                    prev_fi, err
                                ))
                            });
                            prof_collect_c.fetch_add(
                                t_col0.elapsed().as_micros() as u64,
                                std::sync::atomic::Ordering::Relaxed,
                            );
                            let prev_err = prev_res.is_err();
                            if encode_tx.send(prev_res).is_err() || prev_err {
                                pending_nv12.clear();
                                break;
                            }
                        }
                    }
                    continue;
                }
                let res = ctx
                    .render_to_rgba(&plan, Some(&mut pre), &store)
                    .map_err(|e| {
                        ExportError::ProcessFailed(format!("Gagal render frame {}: {}", fi, e))
                    });
                let is_err = res.is_err();
                if encode_tx.send(res).is_err() || is_err {
                    break;
                }
            }
            // Drain semua tiket NV12 tersisa di akhir stream
            if let Some(ctx) = render_ctx.as_ref() {
                while let Some((last_fi, last_ticket)) = pending_nv12.pop_front() {
                    let t_col0 = Instant::now();
                    let last_res = ctx.collect_export_frame(last_ticket).map_err(|err| {
                        ExportError::ProcessFailed(format!(
                            "Gagal collect async NV12 frame terakhir {}: {}",
                            last_fi, err
                        ))
                    });
                    prof_collect_c.fetch_add(
                        t_col0.elapsed().as_micros() as u64,
                        std::sync::atomic::Ordering::Relaxed,
                    );
                    if encode_tx.send(last_res).is_err() {
                        break;
                    }
                }
            }
            if let Some(ctx) = render_ctx.as_ref() {
                let (h, m) = ctx.overlay_cache_stats();
                prof_ov_hits_c.store(h, std::sync::atomic::Ordering::Relaxed);
                prof_ov_misses_c.store(m, std::sync::atomic::Ordering::Relaxed);
            }
        });

        // Tahap 3: Thread Writer (menulis RGBA/NV12 hasil render ke stdin FFmpeg)
        let mut stdin = child.stdin.take();
        let prof_write_c = Arc::clone(&prof_write_us);
        let writer_handle = std::thread::spawn(move || -> Result<(), ExportError> {
            let Some(ref mut pipe) = stdin else {
                return Err(ExportError::ProcessFailed(
                    "Gagal membuka stdin FFmpeg".to_string(),
                ));
            };
            for frame_res in encode_rx {
                let rgba = frame_res?;
                let t_w0 = Instant::now();
                pipe.write_all(&rgba).map_err(ExportError::PipeWrite)?;
                prof_write_c.fetch_add(
                    t_w0.elapsed().as_micros() as u64,
                    std::sync::atomic::Ordering::Relaxed,
                );
            }
            pipe.flush().map_err(ExportError::PipeWrite)?;
            drop(stdin);
            Ok(())
        });

        if let Some(stdout) = child.stdout.take() {
            let reader = BufReader::new(stdout);
            for line in reader.lines().map_while(Result::ok) {
                if let Some(val) = line.strip_prefix("frame=") {
                    if let Ok(cur_frame) = val.trim().parse::<u32>() {
                        let elapsed = start_time.elapsed().as_secs_f64();
                        progress_cb(cur_frame.min(total_frames), total_frames, elapsed);
                    }
                }
            }
        }

        let writer_res = writer_handle.join().unwrap_or_else(|_| {
            Err(ExportError::ProcessFailed(
                "Thread penulis frame FFmpeg panic".to_string(),
            ))
        });
        let _ = render_handle.join();
        let _ = decode_handle.join();

        let status = child.wait().map_err(ExportError::ProcessSpawn)?;
        let stderr = stderr_handle
            .and_then(|h| h.join().ok())
            .unwrap_or_default();

        if !status.success() {
            return Err(ExportError::ProcessFailed(format!(
                "{}: {}",
                status,
                stderr.lines().last().unwrap_or("")
            )));
        }
        writer_res?;

        let total_elapsed = start_time.elapsed().as_secs_f64();
        let render_fps = total_frames as f64 / total_elapsed.max(0.001);
        progress_cb(total_frames, total_frames, total_elapsed);

        let nf = total_frames.max(1) as f64;
        let dec_ms = prof_decode_us.load(std::sync::atomic::Ordering::Relaxed) as f64 / 1000.0 / nf;
        let sub_ms = prof_submit_us.load(std::sync::atomic::Ordering::Relaxed) as f64 / 1000.0 / nf;
        let col_ms = prof_collect_us.load(std::sync::atomic::Ordering::Relaxed) as f64 / 1000.0 / nf;
        let wr_ms = prof_write_us.load(std::sync::atomic::Ordering::Relaxed) as f64 / 1000.0 / nf;
        let nv12_n = prof_nv12_frames.load(std::sync::atomic::Ordering::Relaxed);
        let ov_h = prof_ov_hits.load(std::sync::atomic::Ordering::Relaxed);
        let ov_m = prof_ov_misses.load(std::sync::atomic::Ordering::Relaxed);
        tracing::info!(
            "Ekspor headless selesai dalam {:.2} detik ({:.1} fps) via {} | avg/frame: decode={:.2}ms, gpu_submit={:.2}ms, gpu_collect={:.2}ms, pipe_write={:.2}ms | nv12_decode={} | overlay_cache={}/{}",
            total_elapsed,
            render_fps,
            encoder_used,
            dec_ms,
            sub_ms,
            col_ms,
            wr_ms,
            nv12_n,
            ov_h,
            ov_h + ov_m
        );

        Ok(ExportStats {
            total_frames,
            elapsed_seconds: total_elapsed,
            fps: render_fps,
            encoder_used,
        })
    }
}

struct ExportVideoClip {
    clip: Rona,
    path: PathBuf,
    start: f64,
    duration: f64,
    in_point: f64,
    speed: f64,
    is_image: bool,
    reversed: bool,
}

#[allow(clippy::too_many_arguments)]
#[cfg(feature = "ffmpeg-cli")]
fn export_workspace_ffmpeg_fast<F: Fn(u32, u32, f64)>(
    workspace: &crate::ReelWorkspace,
    video_clips: &[ExportVideoClip],
    elements: &[RonaPackage],
    asset_paths: &HashMap<uuid::Uuid, PathBuf>,
    canvas_w: u32,
    canvas_h: u32,
    width: u32,
    height: u32,
    fps: u32,
    duration: f64,
    total_frames: u32,
    settings: &ExportSettings,
    output_path: &Path,
    progress_cb: F,
) -> Result<ExportStats, ExportError> {
    let encoder_used = encoder_label_for_settings(settings);
    tracing::info!(
        "Memulai ekspor cepat FFmpeg native ({}): {}x{} (kanvas {}x{}) @ {}fps, {:.2}s ({} frame) via {}",
        settings.format.label(),
        width,
        height,
        canvas_w,
        canvas_h,
        fps,
        duration,
        total_frames,
        encoder_used
    );

    let mut cmd = Command::new("ffmpeg");
    cmd.arg("-y");

    let mut input_idx = 0usize;
    let mut filter_parts = Vec::new();
    let mut concat_labels = Vec::new();
    let mut cursor = 0.0_f64;

    for vc in video_clips {
        if vc.start > cursor + 0.01 {
            let gap_idx = concat_labels.len();
            let gap_label = format!("[v{}]", gap_idx);
            filter_parts.push(format!(
                "color=c=#000000:s={}x{}:r={}:d={:.3},setsar=1,settb=AVTB,format=yuv420p{}",
                width,
                height,
                fps,
                vc.start - cursor,
                gap_label
            ));
            concat_labels.push(gap_label);
        }

        if vc.is_image {
            cmd.arg("-loop")
                .arg("1")
                .arg("-t")
                .arg(format!("{:.3}", vc.duration))
                .arg("-i")
                .arg(&vc.path);
        } else {
            let src_dur = vc.duration * vc.speed;
            cmd.arg("-ss")
                .arg(format!("{:.3}", vc.in_point))
                .arg("-t")
                .arg(format!("{:.3}", src_dur))
                .arg("-i")
                .arg(&vc.path);
        }

        let tf = crate::eval_clip_anim(&vc.clip, vc.start);
        let pts_expr = if (vc.speed - 1.0).abs() > 0.01 && !vc.is_image {
            format!("setpts=(PTS-STARTPTS)/{:.4}", vc.speed)
        } else {
            "setpts=PTS-STARTPTS".to_string()
        };
        let rev_filter = if vc.reversed && !vc.is_image {
            ",reverse"
        } else {
            ""
        };
        let hflip = if tf.scale_x < 0.0 { ",hflip" } else { "" };
        let vflip = if tf.scale_y < 0.0 { ",vflip" } else { "" };

        let sx = tf.scale_x.abs();
        let sy = tf.scale_y.abs();
        let doc_w = canvas_w.max(1) as f32;
        let doc_h = canvas_h.max(1) as f32;
        let dx = tf.x * (width as f32 / doc_w);
        let dy = tf.y * (height as f32 / doc_h);
        let has_xform = (sx - 1.0).abs() > 0.01
            || (sy - 1.0).abs() > 0.01
            || dx.abs() > 0.5
            || dy.abs() > 0.5
            || tf.rotation_deg.abs() > 0.05;

        let out_label = format!("[v{}]", concat_labels.len());
        if !has_xform {
            filter_parts.push(format!(
                "[{}:v]{}{}{}{},scale={}:{}:force_original_aspect_ratio=decrease,pad={}:{}:(ow-iw)/2:(oh-ih)/2:color=#000000,setsar=1,fps={},settb=AVTB,format=yuv420p{}",
                input_idx, pts_expr, rev_filter, hflip, vflip, width, height, width, height, fps, out_label
            ));
        } else {
            let sw = ((width as f32 * sx).round() as i32).max(2) & !1;
            let sh = ((height as f32 * sy).round() as i32).max(2) & !1;
            let rot_filter = if tf.rotation_deg.abs() > 0.05 {
                let rad = tf.rotation_deg.to_radians();
                format!(
                    ",format=rgba,rotate={:.5}:ow='rotw({:.5})':oh='roth({:.5})':c=0x00000000",
                    rad, rad, rad
                )
            } else {
                String::new()
            };
            let fg_label = format!("[fg{}]", concat_labels.len());
            let bg_label = format!("[bg{}]", concat_labels.len());
            filter_parts.push(format!(
                "[{}:v]{}{}{}{},scale={}:{}:force_original_aspect_ratio=decrease,pad={}:{}:(ow-iw)/2:(oh-ih)/2:color=#000000,scale={}:{}{},setsar=1{}",
                input_idx,
                pts_expr,
                rev_filter,
                hflip,
                vflip,
                width,
                height,
                width,
                height,
                sw,
                sh,
                rot_filter,
                fg_label
            ));
            filter_parts.push(format!(
                "color=c=#000000:s={}x{}:r={}:d={:.3}{};{}{}overlay=x=(W-w)/2+({:.1}):y=(H-h)/2+({:.1}):shortest=1,fps={},settb=AVTB,format=yuv420p{}",
                width, height, fps, vc.duration, bg_label, bg_label, fg_label, dx, dy, fps, out_label
            ));
        }

        concat_labels.push(out_label);
        input_idx += 1;
        cursor = (vc.start + vc.duration).max(cursor);
    }

    if concat_labels.is_empty() || duration > cursor + 0.01 {
        let gap_label = format!("[v{}]", concat_labels.len());
        filter_parts.push(format!(
            "color=c=#000000:s={}x{}:r={}:d={:.3},setsar=1,settb=AVTB,format=yuv420p{}",
            width,
            height,
            fps,
            (duration - cursor).max(0.1),
            gap_label
        ));
        concat_labels.push(gap_label);
    }

    let overlay_clips: Vec<&Rona> = workspace
        .primary_overlay_track_idx().and_then(|i| workspace.track(i))
        .map(|t| {
            t.children
                .iter()
                .filter(|c| crate::clip_duration(c) > 0.01)
                .collect()
        })
        .unwrap_or_default();

    let has_overlay = !overlay_clips.is_empty();
    fn has_any_anim(node: &Rona) -> bool {
        !node.anim.is_empty() || node.children.iter().any(has_any_anim)
    }
    let all_overlays_static = has_overlay
        && overlay_clips.iter().all(|c| {
            if has_any_anim(c) {
                return false;
            }
            if let RonaBody::Text(doc) = &c.body {
                if doc
                    .spans
                    .iter()
                    .any(|sp| sp.active_style.is_some())
                {
                    return false;
                }
            }
            if let RonaBody::ComponentRef { target_id, .. } = &c.body {
                return elements
                    .iter()
                    .find(|e| e.manifest.id == *target_id)
                    .is_some_and(|el| !has_any_anim(&el.root));
            }
            true
        });

    let mut temp_pngs = TempFileGuard::new();
    let mut use_pipe_overlay = false;

    if all_overlays_static {
        filter_parts.push(format!(
            "{}concat=n={}:v=1:a=0[basev]",
            concat_labels.join(""),
            concat_labels.len()
        ));
        let font_bufs = load_workspace_fonts(workspace);
        let font_refs: Vec<&[u8]> = font_bufs.iter().map(|v| v.as_slice()).collect();
        let empty_params = HashMap::new();
        let mut sorted_overlays = overlay_clips.clone();
        sorted_overlays.sort_by_key(|c| c.placement.z_index);
        let mut ov_ctx = RenderContext::new_headless(RenderConfig::scaled(canvas_w, canvas_h, width, height))
            .map_err(|e| ExportError::ProcessFailed(format!("Gagal inisialisasi GPU RenderContext overlay: {e}")))?;
        let ov_store = AssetStore::empty()
            .with_elements(elements)
            .with_asset_paths(asset_paths)
            .with_bundled_assets(&workspace.bundled_assets)
            .with_custom_fonts(&font_refs);
        let mut cur_label = "[basev]".to_string();
        for (idx, clip) in sorted_overlays.iter().enumerate() {
            let mut single_track = workspace.primary_overlay_track_idx().and_then(|i| workspace.track(i)).unwrap().clone();
            single_track.children = vec![(*clip).clone()];
            let mid_t = clip.timing.start + crate::clip_duration(clip) * 0.5;
            let plan = rona_core::evaluate_rona(&single_track, mid_t, &empty_params);
            let rgba = ov_ctx
                .render_to_rgba(&plan, None, &ov_store)
                .map_err(|e| {
                    ExportError::ProcessFailed(format!("Gagal render overlay statis #{}: {}", idx, e))
                })?;
            let png_path = std::env::temp_dir()
                .join(format!("rona_ov_{}_{}.png", uuid::Uuid::new_v4(), idx));
            rona_render::save_rgba_png(&png_path, &rgba, width, height).map_err(|e| {
                ExportError::ProcessFailed(format!("Gagal menyimpan PNG overlay #{}: {}", idx, e))
            })?;
            temp_pngs.push(png_path.clone());
            cmd.arg("-i").arg(&png_path);
            let ov_idx = input_idx;
            input_idx += 1;
            let start_t = clip.timing.start.max(0.0);
            let end_t = start_t + crate::clip_duration(clip);
            let next_label = if idx + 1 == overlay_clips.len() {
                "[outv]".to_string()
            } else {
                format!("[ov_step_{idx}]")
            };
            filter_parts.push(format!(
                "{}[{}:v]overlay=0:0:eof_action=repeat:enable='between(t,{:.3},{:.3})'{}",
                cur_label, ov_idx, start_t, end_t, next_label
            ));
            cur_label = next_label;
        }
        if cur_label == "[basev]" {
            filter_parts.push("[basev]null[outv]".to_string());
        }
    } else if has_overlay {
        use_pipe_overlay = true;
        cmd.arg("-f")
            .arg("rawvideo")
            .arg("-pix_fmt")
            .arg("rgba")
            .arg("-s")
            .arg(format!("{}x{}", width, height))
            .arg("-r")
            .arg(fps.to_string())
            .arg("-i")
            .arg("pipe:0");
        let ov_idx = input_idx;
        input_idx += 1;
        filter_parts.push(format!(
            "{}concat=n={}:v=1:a=0[basev];[basev][{}:v]overlay=0:0:eof_action=pass[outv]",
            concat_labels.join(""),
            concat_labels.len(),
            ov_idx
        ));
    } else if concat_labels.len() == 1 {
        filter_parts.push(format!("{}null[outv]", concat_labels[0]));
    } else {
        filter_parts.push(format!(
            "{}concat=n={}:v=1:a=0[outv]",
            concat_labels.join(""),
            concat_labels.len()
        ));
    }

    let has_audio = if settings.include_audio && settings.format != ExportFormat::Gif {
        append_workspace_audio_inputs(
            &mut cmd,
            workspace,
            asset_paths,
            &mut input_idx,
            &mut filter_parts,
        )
    } else {
        false
    };

    if settings.format == ExportFormat::Gif {
        filter_parts.push(
            "[outv]split[s0][s1];[s0]palettegen=stats_mode=diff[p];[s1][p]paletteuse=dither=bayer:bayer_scale=3[gifout]"
                .to_string(),
        );
        cmd.arg("-filter_complex")
            .arg(filter_parts.join(";"))
            .arg("-map")
            .arg("[gifout]")
            .arg("-t")
            .arg(format!("{:.3}", duration))
            .arg("-loop")
            .arg("0");
    } else {
        filter_parts.push(format!(
            "[outv]{}[outv_color]",
            color_matrix_scale_filter(width, height)
        ));
        cmd.arg("-filter_complex")
            .arg(filter_parts.join(";"))
            .arg("-map")
            .arg("[outv_color]");

        if has_audio {
            let audio_codec = match settings.format {
                ExportFormat::WebM => "libopus",
                _ => "aac",
            };
            let audio_bitrate = format!("{}k", settings.audio_bitrate_kbps.max(64));
            cmd.arg("-map")
                .arg("[outa]")
                .arg("-c:a")
                .arg(audio_codec)
                .arg("-ar")
                .arg("48000")
                .arg("-ac")
                .arg("2")
                .arg("-b:a")
                .arg(audio_bitrate);
        }

        cmd.arg("-t").arg(format!("{:.3}", duration));
        match settings.format {
            ExportFormat::Mp4 | ExportFormat::Mov => {
                let encoder = resolve_h264_encoder(settings.encoder);
                cmd.arg("-c:v")
                    .arg(encoder.ffmpeg_name())
                    .arg("-pix_fmt")
                    .arg(encoder.output_pix_fmt());
                add_hd_color_tags(&mut cmd, width, height);
                encoder.add_quality_args_with_preset(&mut cmd, width, height, settings.quality);
            }
            ExportFormat::WebM => {
                cmd.arg("-c:v")
                    .arg("libvpx-vp9")
                    .arg("-crf")
                    .arg(vp9_crf_for_quality(settings.quality))
                    .arg("-b:v")
                    .arg("0")
                    .arg("-deadline")
                    .arg("good")
                    .arg("-cpu-used")
                    .arg("4")
                    .arg("-row-mt")
                    .arg("1")
                    .arg("-pix_fmt")
                    .arg("yuv420p");
                add_hd_color_tags(&mut cmd, width, height);
            }
            ExportFormat::Gif => unreachable!(),
        }
    }

    cmd.arg("-progress")
        .arg("pipe:1")
        .arg("-nostats")
        .arg(output_path)
        .stdin(if use_pipe_overlay {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    let start_time = Instant::now();
    let mut child = cmd.spawn().map_err(ExportError::ProcessSpawn)?;

    // Drain stderr di thread terpisah agar tidak pernah terjadi deadlock 3-arah pada pipe.
    let stderr_handle = child.stderr.take().map(|mut stderr| {
        std::thread::spawn(move || {
            let mut buf = String::new();
            let _ = stderr.read_to_string(&mut buf);
            buf
        })
    });

    let writer_handle = if use_pipe_overlay {
        let overlay_track = workspace.primary_overlay_track_idx().and_then(|i| workspace.track(i)).cloned();
        let font_bufs = load_workspace_fonts(workspace);
        let bundled_snap = workspace.bundled_assets.clone();
        let elements_snap = elements.to_vec();
        let assets_snap = asset_paths.clone();
        let mut stdin = child.stdin.take();
        Some(std::thread::spawn(move || -> Result<(), ExportError> {
            let (Some(ref mut pipe), Some(track)) = (stdin.as_mut(), overlay_track.as_ref()) else {
                return Err(ExportError::ProcessFailed(
                    "Gagal membuka stdin overlay FFmpeg".to_string(),
                ));
            };
            let frame_bytes = (width * height * 4) as usize;
            let empty_frame = vec![0u8; frame_bytes];
            let font_refs: Vec<&[u8]> = font_bufs.iter().map(|v| v.as_slice()).collect();
            let empty_params = HashMap::new();
            let mut overlay_ctx: Option<RenderContext> = None;
            let overlay_store = AssetStore::empty()
                .with_elements(&elements_snap)
                .with_asset_paths(&assets_snap)
                .with_bundled_assets(&bundled_snap)
                .with_custom_fonts(&font_refs);
            let mut pending: Option<(u32, rona_render::AsyncExportTicket)> = None;

            for fi in 0..total_frames {
                if is_export_cancelled() {
                    return Err(ExportError::Cancelled);
                }
                let t = fi as f64 / fps as f64;
                let active = track.children.iter().any(|c| crate::clip_contains_time(c, t));
                if !active {
                    if let (Some(ctx), Some((_, prev_ticket))) = (overlay_ctx.as_ref(), pending.take()) {
                        let prev_bytes = ctx.collect_export_frame(prev_ticket).map_err(|e| {
                            ExportError::ProcessFailed(format!("Gagal collect overlay frame: {e}"))
                        })?;
                        pipe.write_all(&prev_bytes).map_err(ExportError::PipeWrite)?;
                    }
                    pipe.write_all(&empty_frame)
                        .map_err(ExportError::PipeWrite)?;
                    continue;
                }

                let ctx = match overlay_ctx.as_mut() {
                    Some(c) => c,
                    None => {
                        let created = RenderContext::new_headless(RenderConfig::scaled(
                            canvas_w, canvas_h, width, height,
                        ))
                        .map_err(|e| {
                            ExportError::ProcessFailed(format!(
                                "Gagal inisialisasi GPU RenderContext overlay: {e}"
                            ))
                        })?;
                        overlay_ctx = Some(created);
                        overlay_ctx.as_mut().unwrap()
                    }
                };
                let plan = rona_core::evaluate_rona(track, t, &empty_params);
                let ticket = ctx
                    .submit_export_frame(&plan, None, &overlay_store, rona_render::ExportFormat::Rgba8)
                    .map_err(|e| {
                        ExportError::ProcessFailed(format!(
                            "Gagal submit overlay frame {}: {}",
                            fi, e
                        ))
                    })?;
                if let Some((prev_fi, prev_ticket)) = pending.take() {
                    let prev_bytes = ctx.collect_export_frame(prev_ticket).map_err(|e| {
                        ExportError::ProcessFailed(format!(
                            "Gagal collect overlay frame {}: {}",
                            prev_fi, e
                        ))
                    })?;
                    pipe.write_all(&prev_bytes).map_err(ExportError::PipeWrite)?;
                }
                pending = Some((fi, ticket));
            }
            if let (Some(ctx), Some((last_fi, last_ticket))) = (overlay_ctx.as_ref(), pending.take()) {
                let last_bytes = ctx.collect_export_frame(last_ticket).map_err(|e| {
                    ExportError::ProcessFailed(format!(
                        "Gagal collect overlay frame {}: {}",
                        last_fi, e
                    ))
                })?;
                pipe.write_all(&last_bytes).map_err(ExportError::PipeWrite)?;
            }
            pipe.flush().map_err(ExportError::PipeWrite)?;
            Ok(())
        }))
    } else {
        None
    };

    if let Some(stdout) = child.stdout.take() {
        let reader = BufReader::new(stdout);
        for line in reader.lines().map_while(Result::ok) {
            if is_export_cancelled() {
                let _ = child.kill();
                let _ = child.wait();
                let _ = std::fs::remove_file(output_path);
                return Err(ExportError::Cancelled);
            }
            if let Some(val) = line.strip_prefix("frame=") {
                if let Ok(cur_frame) = val.trim().parse::<u32>() {
                    let elapsed = start_time.elapsed().as_secs_f64();
                    progress_cb(cur_frame.min(total_frames), total_frames, elapsed);
                }
            }
        }
    }

    let writer_res = if let Some(handle) = writer_handle {
        handle.join().unwrap_or_else(|_| {
            Err(ExportError::ProcessFailed(
                "Thread penulis overlay FFmpeg panic".to_string(),
            ))
        })
    } else {
        Ok(())
    };

    let status = child.wait().map_err(ExportError::ProcessSpawn)?;
    let stderr = stderr_handle
        .and_then(|h| h.join().ok())
        .unwrap_or_default();
    drop(temp_pngs);

    if !status.success() {
        return Err(ExportError::ProcessFailed(format!(
            "{}: {}",
            status,
            stderr.lines().last().unwrap_or("")
        )));
    }
    writer_res?;

    let total_elapsed = start_time.elapsed().as_secs_f64();
    let render_fps = total_frames as f64 / total_elapsed.max(0.001);
    progress_cb(total_frames, total_frames, total_elapsed);

    Ok(ExportStats {
        total_frames,
        elapsed_seconds: total_elapsed,
        fps: render_fps,
        encoder_used,
    })
}

#[cfg(feature = "ffmpeg-cli")]
static AUDIO_STREAM_CACHE: OnceLock<Mutex<HashMap<String, bool>>> = OnceLock::new();

#[cfg(feature = "ffmpeg-cli")]
fn has_audio_stream(path: &Path) -> bool {
    let key = path.to_string_lossy().into_owned();
    let cache = AUDIO_STREAM_CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    if let Ok(guard) = cache.lock() {
        if let Some(&cached) = guard.get(&key) {
            return cached;
        }
    }
    let result = Command::new("ffprobe")
        .arg("-v")
        .arg("error")
        .arg("-select_streams")
        .arg("a:0")
        .arg("-show_entries")
        .arg("stream=codec_type")
        .arg("-of")
        .arg("csv=p=0")
        .arg(path)
        .output()
        .map(|out| out.status.success() && !String::from_utf8_lossy(&out.stdout).trim().is_empty())
        .unwrap_or(false);
    if let Ok(mut guard) = cache.lock() {
        guard.insert(key, result);
    }
    result
}

#[cfg(feature = "ffmpeg-cli")]
struct ClipFrameReader {
    is_image: bool,
    buf: Vec<u8>,
    child: Option<std::process::Child>,
    stdout: Option<BufReader<std::process::ChildStdout>>,
}

#[cfg(feature = "ffmpeg-cli")]
impl ClipFrameReader {
    #[allow(clippy::too_many_arguments)]
    fn open_with_fit(
        path: &Path,
        in_point: f64,
        clip_dur: Option<f64>,
        speed: f64,
        is_image: bool,
        reversed: bool,
        width: u32,
        height: u32,
        fps: u32,
        fit: rona_core::MediaFit,
    ) -> Option<Self> {
        let frame_bytes = (width * height * 4) as usize;
        let scale_pad = match fit {
            rona_core::MediaFit::Cover => format!(
                "scale={}:{}:force_original_aspect_ratio=increase,crop={}:{}",
                width, height, width, height
            ),
            rona_core::MediaFit::Fill => {
                format!("scale={}:{}", width, height)
            }
            rona_core::MediaFit::None => format!(
                "format=rgba,pad=max(iw\\,{0}):max(ih\\,{1}):(ow-iw)/2:(oh-ih)/2:color=0x00000000,crop={0}:{1}:(iw-{0})/2:(ih-{1})/2",
                width, height
            ),
            rona_core::MediaFit::Contain => format!(
                "scale={}:{}:force_original_aspect_ratio=decrease,format=rgba,pad={}:{}:(ow-iw)/2:(oh-ih)/2:color=0x00000000",
                width, height, width, height
            ),
        };

        if is_image {
            let mut child = Command::new("ffmpeg")
                .arg("-i")
                .arg(path)
                .arg("-vframes")
                .arg("1")
                .arg("-vf")
                .arg(&scale_pad)
                .arg("-f")
                .arg("rawvideo")
                .arg("-pix_fmt")
                .arg("rgba")
                .arg("-")
                .stdout(Stdio::piped())
                .stderr(Stdio::null())
                .spawn()
                .ok()?;
            let mut buf = vec![0u8; frame_bytes];
            let read_ok = if let Some(mut out) = child.stdout.take() {
                out.read_exact(&mut buf).is_ok()
            } else {
                false
            };
            if !read_ok {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
            let _ = child.wait();
            return Some(Self {
                is_image: true,
                buf,
                child: None,
                stdout: None,
            });
        }

        let pts_expr = if (speed - 1.0).abs() > 0.01 {
            format!("setpts=(PTS-STARTPTS)/{:.4}", speed)
        } else {
            "setpts=PTS-STARTPTS".to_string()
        };
        let rev_filter = if reversed { ",reverse" } else { "" };
        let vf = format!("{}{},{},fps={}", pts_expr, rev_filter, scale_pad, fps);

        let mut cmd = Command::new("ffmpeg");
        cmd.arg("-probesize")
            .arg("5000000")
            .arg("-analyzeduration")
            .arg("2000000")
            .arg("-fflags")
            .arg("+nobuffer")
            .arg("-ss")
            .arg(format!("{:.3}", in_point.max(0.0)));
        if let Some(dur) = clip_dur {
            let src_dur = (dur * speed).max(0.05);
            cmd.arg("-t").arg(format!("{:.3}", src_dur));
        }
        let mut child = cmd
            .arg("-threads")
            .arg("0")
            .arg("-i")
            .arg(path)
            .arg("-sws_flags")
            .arg("fast_bilinear")
            .arg("-vf")
            .arg(&vf)
            .arg("-f")
            .arg("rawvideo")
            .arg("-pix_fmt")
            .arg("rgba")
            .arg("-")
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .ok()?;

        let stdout = child.stdout.take().map(|s| BufReader::with_capacity(4 * 1024 * 1024, s));
        Some(Self {
            is_image: false,
            buf: vec![0u8; frame_bytes],
            child: Some(child),
            stdout,
        })
    }

    /// Deteksi akselerator dekode hardware yang aman untuk OS aktif (di-cache via `OnceLock`).
    fn detect_hwaccel_decode() -> Option<&'static str> {
        static HW_DEC: std::sync::OnceLock<Option<&'static str>> = std::sync::OnceLock::new();
        *HW_DEC.get_or_init(|| {
            // Di Windows iGPU (terutama AMD Radeon), d3d11va lewat pipe FFmpeg berebut blok VCN
            // dengan encoder AMF/NVENC dan bisa memperlambat decode hingga 150ms/frame saat ada mask/blur.
            // Aktifkan HW decode di Windows hanya jika diminta eksplisit lewat `RONA_HW_DECODE=1`.
            let preferred: &[&'static str] = if cfg!(target_os = "windows") {
                if std::env::var("RONA_HW_DECODE").ok().as_deref() == Some("1") {
                    &["d3d11va", "dxva2"]
                } else {
                    &[]
                }
            } else if cfg!(target_os = "macos") {
                &["videotoolbox"]
            } else {
                &[]
            };
            if preferred.is_empty() {
                return None;
            }
            let out = Command::new("ffmpeg")
                .args(["-hide_banner", "-hwaccels"])
                .stdout(Stdio::piped())
                .stderr(Stdio::null())
                .output()
                .ok()?;
            let text = String::from_utf8_lossy(&out.stdout);
            for &cand in preferred {
                if text.lines().any(|l| l.trim() == cand) {
                    tracing::info!("Hardware decoder terdeteksi untuk ClipFrameReader: {}", cand);
                    return Some(cand);
                }
            }
            None
        })
    }

    /// Membuka stream NV12 dengan mencoba hardware decode terlebih dahulu (`d3d11va` di Windows / `videotoolbox` di macOS)
    /// dan memverifikasi pembacaan frame pertama; bila codec/klip gagal di HW, otomatis fallback ke CPU decode.
    #[allow(clippy::too_many_arguments)]
    fn open_with_fit_nv12_verified(
        path: &Path,
        in_point: f64,
        clip_dur: Option<f64>,
        speed: f64,
        reversed: bool,
        width: u32,
        height: u32,
        fps: u32,
        fit: rona_core::MediaFit,
        skip_scale: bool,
    ) -> Option<(Self, Vec<u8>)> {
        if let Some(hw) = Self::detect_hwaccel_decode() {
            if let Some(mut r) = Self::open_with_fit_nv12(
                path, in_point, clip_dur, speed, reversed, width, height, fps, fit, skip_scale, Some(hw),
            ) {
                if let Some(first) = r.next_frame() {
                    let first_vec = first.to_vec();
                    return Some((r, first_vec));
                }
            }
            tracing::warn!(
                "HW decode ({}) gagal pada {:?}, fallback ke CPU decode",
                hw,
                path.file_name().unwrap_or_default()
            );
        }
        let mut r = Self::open_with_fit_nv12(
            path, in_point, clip_dur, speed, reversed, width, height, fps, fit, skip_scale, None,
        )?;
        let first_vec = r.next_frame()?.to_vec();
        Some((r, first_vec))
    }

    #[allow(clippy::too_many_arguments)]
    fn open_with_fit_nv12(
        path: &Path,
        in_point: f64,
        clip_dur: Option<f64>,
        speed: f64,
        reversed: bool,
        width: u32,
        height: u32,
        fps: u32,
        fit: rona_core::MediaFit,
        skip_scale: bool,
        hwaccel: Option<&str>,
    ) -> Option<Self> {
        if width % 4 != 0 || height % 2 != 0 {
            return None;
        }
        let frame_bytes = ((width as usize) * (height as usize) * 3) / 2;
        let pts_expr = if (speed - 1.0).abs() > 0.01 {
            format!("setpts=(PTS-STARTPTS)/{:.4}", speed)
        } else {
            "setpts=PTS-STARTPTS".to_string()
        };
        let rev_filter = if reversed { ",reverse" } else { "" };
        let vf = if skip_scale {
            format!("{}{},fps={}", pts_expr, rev_filter, fps)
        } else {
            let scale_pad = match fit {
                rona_core::MediaFit::Cover => format!(
                    "scale={}:{}:force_original_aspect_ratio=increase,crop={}:{}",
                    width, height, width, height
                ),
                rona_core::MediaFit::Fill => format!("scale={}:{}", width, height),
                rona_core::MediaFit::None => format!(
                    "pad=max(iw\\,{0}):max(ih\\,{1}):(ow-iw)/2:(oh-ih)/2:color=black,crop={0}:{1}:(iw-{0})/2:(ih-{1})/2",
                    width, height
                ),
                rona_core::MediaFit::Contain => format!(
                    "scale={}:{}:force_original_aspect_ratio=decrease,pad={}:{}:(ow-iw)/2:(oh-ih)/2:color=black",
                    width, height, width, height
                ),
            };
            format!("{}{},{},fps={}", pts_expr, rev_filter, scale_pad, fps)
        };

        let mut cmd = Command::new("ffmpeg");
        if let Some(hw) = hwaccel {
            cmd.arg("-hwaccel").arg(hw);
        }
        cmd.arg("-threads").arg("0").arg("-probesize")
            .arg("5000000")
            .arg("-analyzeduration")
            .arg("2000000")
            .arg("-fflags")
            .arg("+nobuffer")
            .arg("-ss")
            .arg(format!("{:.3}", in_point.max(0.0)));
        if let Some(dur) = clip_dur {
            let src_dur = (dur * speed).max(0.05);
            cmd.arg("-t").arg(format!("{:.3}", src_dur));
        }
        let mut child = cmd
            .arg("-i")
            .arg(path)
            .arg("-sws_flags")
            .arg("fast_bilinear")
            .arg("-vf")
            .arg(&vf)
            .arg("-f")
            .arg("rawvideo")
            .arg("-pix_fmt")
            .arg("nv12")
            .arg("-")
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .ok()?;

        let stdout = child.stdout.take().map(|s| BufReader::with_capacity(4 * 1024 * 1024, s));
        Some(Self {
            is_image: false,
            buf: vec![0u8; frame_bytes],
            child: Some(child),
            stdout,
        })
    }

    fn next_frame(&mut self) -> Option<&[u8]> {
        if self.is_image {
            return Some(&self.buf);
        }
        if let Some(ref mut out) = self.stdout {
            if out.read_exact(&mut self.buf).is_ok() {
                return Some(&self.buf);
            }
        }
        None
    }
}
#[cfg(feature = "ffmpeg-cli")]
impl ClipDecoderStream for ClipFrameReader {
    fn next_frame(&mut self) -> Option<&[u8]> {
        ClipFrameReader::next_frame(self)
    }
}

#[cfg(feature = "ffmpeg-cli")]
impl Drop for ClipFrameReader {
    fn drop(&mut self) {
        self.stdout.take();
        if let Some(mut child) = self.child.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

fn describe_full_compositor_reasons(workspace: &crate::ReelWorkspace) -> String {
    let mut reasons: Vec<&'static str> = Vec::new();
    if let Some(bg) = workspace.root.canvas.as_ref().and_then(|c| c.background.as_ref()) {
        match bg {
            rona_core::CanvasBackground::BlurredSource { .. } => reasons.push("bg_blur"),
            rona_core::CanvasBackground::Image { .. } => reasons.push("bg_image"),
            rona_core::CanvasBackground::Video { .. } => reasons.push("bg_video"),
            rona_core::CanvasBackground::Paint(p) => {
                if rona_core::parse_hex_rgba(&p.primary_hex())
                    .is_none_or(|c| c[0] != 0 || c[1] != 0 || c[2] != 0)
                {
                    reasons.push("bg_non_black");
                }
            }
        }
    }
    if workspace.root.children.iter().skip(3).any(|t| crate::track_kind(t) != crate::TrackKind::Audio && !t.children.is_empty()) {
        reasons.push("extra_tracks");
    }
    if workspace.root.children.iter().any(|t| !t.visible && !t.children.is_empty()) {
        reasons.push("hidden_track");
    }
    for c in workspace.root.children.iter().flat_map(|t| &t.children) {
        if matches!(c.body, RonaBody::ShaderEffect { .. } | RonaBody::Adjustment) {
            reasons.push("shader_or_adj");
        }
        if crate::is_compound_clip(c) {
            reasons.push("compound_clip");
        }
        if !c.style.filters.is_empty() {
            reasons.push("filters");
        }
        if !c.style.masks.is_empty() {
            reasons.push("masks");
        }
        if !c.style.drop_shadows.is_empty() || !c.style.inner_shadows.is_empty() {
            reasons.push("shadows");
        }
        if !c.style.strokes.is_empty() {
            reasons.push("strokes");
        }
        if c.style.corner_radius.iter().any(|&r| r > 0.01) {
            reasons.push("corner_radius");
        }
        if c.style.crop.is_some_and(|cr| cr.left > 0.001 || cr.right > 0.001 || cr.top > 0.001 || cr.bottom > 0.001) {
            reasons.push("crop");
        }
        if matches!(&c.body, RonaBody::Video { fit, freeze_frame, loop_media, .. } if *fit != rona_core::MediaFit::Contain || freeze_frame.is_some() || *loop_media) {
            reasons.push("video_fit_or_freeze_or_loop");
        }
        if matches!(c.body, RonaBody::Transition { .. }) {
            reasons.push("transition");
        }
    }
    if workspace.root.script.as_ref().is_some_and(|s| !s.trim().is_empty()) {
        reasons.push("has_root_script");
    }
    reasons.sort_unstable();
    reasons.dedup();
    if reasons.is_empty() {
        "other_clip_prop".to_string()
    } else {
        reasons.join(", ")
    }
}

/// Menentukan apakah workspace wajib memakai kompositor penuh `rona-render` (vs jalur cepat FFmpeg).
pub fn needs_full_compositor(workspace: &crate::ReelWorkspace) -> bool {
    let has_custom_canvas_bg = workspace.root.canvas.as_ref().is_some_and(|c| match &c.background {
        Some(rona_core::CanvasBackground::BlurredSource { .. })
        | Some(rona_core::CanvasBackground::Image { .. })
        | Some(rona_core::CanvasBackground::Video { .. }) => true,
        Some(rona_core::CanvasBackground::Paint(p)) => rona_core::parse_hex_rgba(&p.primary_hex())
            .is_none_or(|c| c[0] != 0 || c[1] != 0 || c[2] != 0),
        None => false,
    });
    let has_extra_tracks = workspace
        .root
        .children
        .iter()
        .skip(3)
        .any(|t| {
            crate::track_kind(t) != crate::TrackKind::Audio && !t.children.is_empty()
        })
        || workspace.tracks().iter().any(|t| {
            crate::track_kind(t) == crate::TrackKind::Audio
                && t.children.iter().any(|c| !matches!(c.body, RonaBody::Audio { .. }))
        });
    let has_track_visibility_override = workspace
        .root
        .children
        .iter()
        .any(|t| !t.visible && !t.children.is_empty());

    has_custom_canvas_bg
        || has_extra_tracks
        || has_track_visibility_override
        || workspace
            .root
            .children
            .iter()
            .flat_map(|t| &t.children)
            .any(|c| {
                matches!(c.body, RonaBody::ShaderEffect { .. } | RonaBody::Adjustment) || crate::is_compound_clip(c)
                    || c.style.blend_mode != rona_core::BlendMode::Normal
                    || !c.style.masks.is_empty()
                    || !c.style.filters.is_empty()
                    || c.style.crop.is_some_and(|cr| {
                        cr.left > 0.001 || cr.right > 0.001 || cr.top > 0.001 || cr.bottom > 0.001
                    })
                    || c.style.corner_radius.iter().any(|&r| r > 0.01)
                    || !c.style.strokes.is_empty()
                    || !c.style.drop_shadows.is_empty()
                    || !c.style.inner_shadows.is_empty()
                    || c.placement.skew_x.abs() > 0.01
                    || c.placement.skew_y.abs() > 0.01
                    || (c.placement.anchor_x - 0.5).abs() > 0.01
                    || (c.placement.anchor_y - 0.5).abs() > 0.01
                    || !c.visible
                    || matches!(
                        &c.body,
                        RonaBody::Video {
                            fit,
                            freeze_frame,
                            loop_media,
                            ..
                        } if *fit != rona_core::MediaFit::Contain
                            || freeze_frame.is_some()
                            || *loop_media
                    )
                    || matches!(
                        &c.body,
                        RonaBody::Image { fit, .. } if *fit != rona_core::MediaFit::Contain
                    )
            })
        || workspace.primary_video_track_idx().and_then(|i| workspace.track(i)).is_some_and(|t| {
            t.children.iter().any(|c| {
                !c.style.filters.is_empty()
                    || c.anim
                        .in_presets
                        .iter()
                        .any(|p| p.kind != rona_core::MotionPresetKind::None)
                    || c.anim
                        .out_presets
                        .iter()
                        .any(|p| p.kind != rona_core::MotionPresetKind::None)
                    || c.anim
                        .loop_presets
                        .iter()
                        .any(|p| p.kind != rona_core::MotionPresetKind::None)
                    || c.anim
                        .keyframes
                        .iter()
                        .any(|k| k.values.keys().any(|prop| !matches!(prop, rona_core::AnimProp::Volume)))
                    || (c.style.opacity - 1.0).abs() > 0.01
                    || matches!(c.body, RonaBody::Transition { .. })
            })
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use rona_core::{CropRect, MediaFit, Rona, RonaBody, RonaKind};

    #[test]
    fn chroma_key_filter_triggers_full_compositor() {
        let mut ws = crate::ReelWorkspace::default();
        let mut clip = rona_core::Rona::new(
            rona_core::RonaKind::Clip,
            "GreenScreen",
            rona_core::RonaBody::Video {
                src: rona_core::Bindable::Static(String::new()),
                asset_id: Some(uuid::Uuid::new_v4()),
                width: 1080.0,
                height: 1920.0,
                in_point: 0.0,
                speed: 1.0,
                reversed: false,
                fit: rona_core::MediaFit::Contain,
                freeze_frame: None,
                loop_media: false,
            },
        );
        clip.style.filters.push(rona_core::FilterEffect::ChromaKey {
            color: "#00B140".to_string(),
            similarity: 0.35,
            smoothness: 0.12,
            spill: 0.25,
        });
        ws.track_mut(1).unwrap().children.push(clip);
        assert!(needs_full_compositor(&ws));
    }

    #[test]
    fn fast_export_guard_allows_default_contain_and_zero_crop() {
        let mut ws = crate::ReelWorkspace::default();
        let mut clip = Rona::new(
            RonaKind::Clip,
            "PlainVideo",
            RonaBody::Video {
                asset_id: Some(uuid::Uuid::new_v4()),
                src: rona_core::Bindable::Static("clip.mp4".to_string()),
                width: 1080.0,
                height: 1920.0,
                fit: MediaFit::Contain,
                in_point: 0.0,
                speed: 1.0,
                loop_media: false,
                reversed: false,
                freeze_frame: None,
            },
        );
        clip.style.crop = Some(CropRect {
            left: 0.0,
            right: 0.0,
            top: 0.0,
            bottom: 0.0,
        });
        ws.track_mut(1).unwrap().children.push(clip);
        assert!(
            !needs_full_compositor(&ws),
            "Default Contain + zero crop video should stay on fast export"
        );

        ws.root.canvas.as_mut().unwrap().background = Some(rona_core::CanvasBackground::Paint(
            rona_core::Paint::Solid("#000000FF".to_string()),
        ));
        assert!(
            !needs_full_compositor(&ws),
            "Plain black #000000FF background must stay on fast export"
        );

        ws.track_mut(1).unwrap().children[0].style.corner_radius = [16.0; 4];
        assert!(
            needs_full_compositor(&ws),
            "Non-zero corner radius must route to full compositor"
        );
    }

    #[test]
    fn atempo_chain_covers_wide_speed_range() {
        assert_eq!(build_atempo_chain(1.0), "");
        assert_eq!(build_atempo_chain(2.0), ",atempo=2.0000");
        assert_eq!(build_atempo_chain(4.0), ",atempo=2.0,atempo=2.0000");
        assert_eq!(build_atempo_chain(0.25), ",atempo=0.5,atempo=0.5000");
    }

    #[test]
    fn export_settings_presets_and_estimates_work() {
        assert_eq!(ExportFormat::default(), ExportFormat::Mp4);
        assert_eq!(ExportFormat::Mp4.extension(), "mp4");
        assert_eq!(ExportFormat::Mov.extension(), "mov");
        assert_eq!(ExportFormat::WebM.extension(), "webm");
        assert_eq!(ExportFormat::Gif.extension(), "gif");

        // Portrait 9:16
        assert_eq!(ExportResolutionPreset::P720.resolve(1080, 1920), (720, 1280));
        assert_eq!(ExportResolutionPreset::P1080.resolve(1080, 1920), (1080, 1920));
        assert_eq!(ExportResolutionPreset::P4K.resolve(1080, 1920), (2160, 3840));
        // Landscape 16:9
        assert_eq!(ExportResolutionPreset::P720.resolve(1920, 1080), (1280, 720));
        assert_eq!(ExportResolutionPreset::P1440.resolve(1920, 1080), (2560, 1440));
        // Odd canvas aligned to even
        assert_eq!(ExportResolutionPreset::Canvas.resolve(1081, 1919), (1080, 1918));

        assert_eq!(ExportFpsPreset::Canvas.resolve(25), 25);
        assert_eq!(ExportFpsPreset::Fps60.resolve(30), 60);

        let mut settings = ExportSettings::default();
        assert_eq!(settings.audio_bitrate_kbps, 192);
        let high_mb = settings.estimate_size_mb(10.0, 1080, 1920);
        settings.quality = VideoQualityPreset::Draft;
        let draft_mb = settings.estimate_size_mb(10.0, 1080, 1920);
        settings.quality = VideoQualityPreset::Ultra;
        let ultra_mb = settings.estimate_size_mb(10.0, 1080, 1920);
        assert!(draft_mb < high_mb && high_mb < ultra_mb);
    }
}

#[cfg(test)]
mod audio_eq_export_tests {
    use super::build_audio_eq_filter;
    use rona_core::AudioEq;

    #[test]
    fn build_audio_eq_filter_neutral_is_empty() {
        assert!(build_audio_eq_filter(AudioEq::default()).is_empty());
    }

    #[test]
    fn build_audio_eq_filter_emits_bands_and_gain() {
        let eq = AudioEq {
            gain_db: 3.5,
            low_db: 4.0,
            mid_db: -2.0,
            high_db: 5.5,
        };
        let chain = build_audio_eq_filter(eq);
        assert!(chain.contains("bass=g=4.00:f=120"));
        assert!(chain.contains("equalizer=f=1000:t=q:w=1.0:g=-2.00"));
        assert!(chain.contains("treble=g=5.50:f=8000"));
        assert!(chain.contains("volume=3.50dB"));
    }
}

#[cfg(test)]
mod stage3_zero_ffmpeg_export_tests {
    use super::*;
    use rona_media::backends::wasm_webcodecs::{InMemoryEncodeSink, WebCodecsBackend, WebCodecsBridge};
    use rona_media::{MemoryVideoFrameQueue, VideoMetadata};
    use std::sync::Mutex;

    struct TestNativeBridge {
        sink_log: Arc<Mutex<Vec<(u32, f64, usize, VideoPixelFormat)>>>,
    }

    impl WebCodecsBridge for TestNativeBridge {
        fn probe_asset_key(&self, _key: &str) -> Result<VideoMetadata, String> {
            Ok(VideoMetadata {
                width: 320,
                height: 180,
                duration_seconds: 0.2,
                fps: 10.0,
                codec: "avc1".to_string(),
                file_size_bytes: 0,
            })
        }

        fn open_video_decoder(
            &self,
            _key: &str,
            _start_time_secs: f64,
            _width: u32,
            _height: u32,
            _fps: u32,
        ) -> Result<Box<dyn VideoDecodeStream>, String> {
            Ok(Box::new(MemoryVideoFrameQueue::new()))
        }

        fn open_video_encoder(
            &self,
            _output_key: &str,
            config: &VideoEncodeConfig,
        ) -> Result<Box<dyn VideoEncodeSink>, String> {
            let (_s, _) = InMemoryEncodeSink::new(config.prefers_nv12);
            Ok(Box::new(InMemoryEncodeSink {
                frames_written: Arc::clone(&self.sink_log),
                prefers_nv12: config.prefers_nv12,
            }))
        }
    }

    #[test]
    fn export_workspace_with_media_backend_streams_gpu_nv12_without_ffmpeg() {
        let mut ws = crate::ReelWorkspace::default();
        ws.root.canvas = Some(rona_core::CanvasSpec {
            width: 320,
            height: 180,
            fps: 10,
            background: None,
        });
        // Add a simple 0.2s vector/text clip so duration = 0.2s (2 frames @ 10fps)
        let mut rect = rona_core::Rona::new(
            rona_core::RonaKind::Element,
            "Card",
            rona_core::RonaBody::Rect {
                width: 120.0,
                height: 60.0,
                fill: Some(rona_core::Bindable::Static(rona_core::Paint::Solid(
                    "#ff3355".to_string(),
                ))),
                stroke: None,
                corner_radius: [8.0; 4],
            },
        );
        rect.timing.start = 0.0;
        rect.timing.duration = Some(0.2);
        if let Some(track) = ws.root.children.first_mut() {
            track.children.push(rect);
        }

        let log = Arc::new(Mutex::new(Vec::new()));
        let backend: Arc<dyn MediaBackend> = Arc::new(WebCodecsBackend::new(Arc::new(
            TestNativeBridge {
                sink_log: Arc::clone(&log),
            },
        )));
        let settings = ExportSettings::default();
        let stats = VideoExporter::export_workspace_with_media_backend(
            &ws,
            &HashMap::new(),
            &[],
            &settings,
            "virtual://stage3_test.mp4",
            backend,
            |_, _, _| {},
        )
        .expect("Zero-FFmpeg GPU export via MediaBackend failed");

        assert!(stats.total_frames >= 2);
        assert_eq!(stats.encoder_used, "WebCodecs / InMemory Sink");
        let written = log.lock().unwrap();
        assert_eq!(written.len(), stats.total_frames as usize);
        // Every frame must be GPU-converted NV12 (320 * 180 * 3 / 2 = 86400 bytes)
        assert_eq!(written[0].2, 320 * 180 * 3 / 2);
        assert!(matches!(written[0].3, VideoPixelFormat::Nv12 { .. }));
    }
}
