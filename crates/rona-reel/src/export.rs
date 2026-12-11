use rona_core::{Rona, RonaBody, RonaPackage};
use rona_media::{
    HardwareAccelPreference, MediaBackend, VideoCodecKind, VideoDecodeRequest, VideoDecodeStream,
    VideoEncodeConfig, VideoEncodeSink, VideoPixelFormat, VideoQualityPreset,
};
use rona_render::{AssetStore, FrameProvider, RenderConfig, RenderContext, TransitionSource};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Instant;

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

/// Stream dekoder video/gambar per klip lintas-platform.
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

/// Adapter yang menjembatani implementasi [`rona_media::MediaBackend`] apa pun ke [`ClipDecoderBackend`].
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
        let req = VideoDecodeRequest::new(path, width, height, fps)
            .with_start_time(start_time_secs)
            .with_fit(fit);
        let stream = self.backend.open_decode_stream(&req).ok()?;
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

    fn write_audio_pcm(
        &mut self,
        pts_secs: f64,
        interleaved_f32: &[f32],
    ) -> Result<(), ExportError> {
        self.inner
            .write_audio_pcm(pts_secs, interleaved_f32)
            .map_err(|e| ExportError::ProcessFailed(e.to_string()))
    }

    fn finish(self: Box<Self>) -> Result<(), ExportError> {
        self.inner
            .finish()
            .map_err(|e| ExportError::ProcessFailed(e.to_string()))
    }
}

/// Pabrik dekoder lintas-platform untuk `ReelFrameProvider`.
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

/// Sink tujuan frame hasil render GPU untuk ekspor lintas-platform.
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
    fn write_audio_pcm(
        &mut self,
        _pts_secs: f64,
        _interleaved_f32: &[f32],
    ) -> Result<(), ExportError> {
        Ok(())
    }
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
/// tidak perlu membuka stream dekoder kedua.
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

/// Penyedia frame video lintas-platform untuk `RenderEngine::render_rona` dengan multi-stream dekoder + cache frame.
#[allow(dead_code)]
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
                let rev_reader: Option<Box<dyn ClipDecoderStream>> = self
                    .decoder_backend
                    .as_ref()
                    .and_then(|backend| {
                        backend.open_stream(&path, win_start, false, width, height, self.fps, fit)
                    });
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
        let opened_reader: Option<Box<dyn ClipDecoderStream>> = self
            .decoder_backend
            .as_ref()
            .and_then(|backend| backend.open_stream(&path, mt, is_image, width, height, self.fps, fit));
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
        }
        None
    }

    fn sample_nv12_shared_internal(
        &mut self,
        _asset_id: uuid::Uuid,
        _media_time: f64,
        _width: u32,
        _height: u32,
        _fit: rona_core::MediaFit,
        _is_reversed_hint: bool,
    ) -> Option<(Arc<Vec<u8>>, bool, bool)> {
        None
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
    #[error("Backend media tidak tersedia: {0}")]
    BackendUnavailable(String),
    #[error("Proses encoding media gagal: {0}")]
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
            Self::CpuLibx264 => "CPU (Software)",
        }
    }

    pub fn to_hardware_accel(self) -> HardwareAccelPreference {
        match self {
            Self::AutoHardware => HardwareAccelPreference::Auto,
            Self::CpuLibx264 => HardwareAccelPreference::SoftwareOnly,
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

/// Mencampur seluruh track audio aktif pada `workspace` menjadi PCM stereo 48 kHz interleaved
/// menggunakan `MediaBackend::decode_audio_pcm` (100% agnostik backend).
fn mix_workspace_audio_pcm(
    workspace: &crate::ReelWorkspace,
    asset_paths: &HashMap<uuid::Uuid, PathBuf>,
    backend: &dyn MediaBackend,
    sample_rate: u32,
    channels: u16,
) -> Vec<f32> {
    let duration = workspace.duration().max(0.1);
    let total_frames = (duration * sample_rate as f64).ceil() as usize;
    let ch = channels.clamp(1, 2) as usize;
    let mut mixed = vec![0.0_f32; total_frames * ch];
    let mut decoded_cache: HashMap<PathBuf, Vec<f32>> = HashMap::new();
    let mut has_any = false;

    for track in &workspace.root.children {
        if !track.visible || track.audio.muted {
            continue;
        }
        let track_gain = track.audio.volume.clamp(0.0, 2.0);
        for clip in &track.children {
            if !clip.visible || clip.audio.muted {
                continue;
            }
            let (asset_id, in_point, speed, reversed, loop_media, base_vol) = match &clip.body {
                RonaBody::Audio {
                    asset_id,
                    in_point,
                    speed,
                    loop_media,
                    ..
                } => (*asset_id, *in_point, *speed, false, *loop_media, clip.audio.volume),
                RonaBody::Video {
                    asset_id,
                    in_point,
                    speed,
                    reversed,
                    loop_media,
                    ..
                } => (*asset_id, *in_point, *speed, *reversed, *loop_media, clip.audio.volume),
                _ => continue,
            };

            let Some(aid) = asset_id else { continue };
            let Some(path) = asset_paths.get(&aid) else { continue };
            if is_image_path(path) {
                continue;
            }

            let src_pcm = decoded_cache.entry(path.clone()).or_insert_with(|| {
                backend
                    .decode_audio_pcm(path, sample_rate, channels)
                    .map(|p| p.samples)
                    .unwrap_or_default()
            });
            if src_pcm.is_empty() {
                continue;
            }
            let src_frames = src_pcm.len() / ch;
            if src_frames == 0 {
                continue;
            }

            let clip_start = clip.timing.start.max(0.0);
            let clip_dur = crate::clip_duration(clip).max(0.0);
            if clip_dur <= 0.001 {
                continue;
            }
            let spd = if speed.is_finite() && speed > 0.0 {
                speed.clamp(0.1, 10.0)
            } else {
                1.0
            };
            let clip_gain = (base_vol * track_gain).clamp(0.0, 2.0);
            if clip_gain <= 1e-4 {
                continue;
            }
            let fade_in = clip.audio.fade_in.max(0.0);
            let fade_out = clip.audio.fade_out.max(0.0);
            let pan = clip.audio.pan.clamp(-1.0, 1.0);
            let gain_l = clip_gain * ((1.0 - pan).min(1.0));
            let gain_r = clip_gain * ((1.0 + pan).min(1.0));

            let dst_start_idx = (clip_start * sample_rate as f64).round() as usize;
            let dst_count = (clip_dur * sample_rate as f64).round() as usize;
            let dst_end_idx = (dst_start_idx + dst_count).min(total_frames);
            if dst_start_idx >= dst_end_idx {
                continue;
            }

            has_any = true;
            for df in dst_start_idx..dst_end_idx {
                let local_t = (df - dst_start_idx) as f64 / sample_rate as f64;
                let mut env = 1.0_f32;
                if fade_in > 1e-4 && local_t < fade_in {
                    env *= (local_t / fade_in) as f32;
                }
                let rem = clip_dur - local_t;
                if fade_out > 1e-4 && rem < fade_out {
                    env *= (rem / fade_out).max(0.0) as f32;
                }

                let media_t = if reversed {
                    (in_point + (clip_dur - local_t) * spd).max(0.0)
                } else {
                    (in_point + local_t * spd).max(0.0)
                };
                let raw_sf = (media_t * sample_rate as f64).floor() as usize;
                let sf = if loop_media {
                    raw_sf % src_frames
                } else if raw_sf < src_frames {
                    raw_sf
                } else {
                    continue;
                };

                if ch == 2 {
                    mixed[df * 2] += src_pcm[sf * 2] * gain_l * env;
                    mixed[df * 2 + 1] += src_pcm[sf * 2 + 1] * gain_r * env;
                } else {
                    mixed[df] += src_pcm[sf] * clip_gain * env;
                }
            }
        }
    }

    if !has_any {
        return Vec::new();
    }
    for s in &mut mixed {
        *s = s.clamp(-0.98, 0.98);
    }
    mixed
}

pub struct VideoExporter;

impl VideoExporter {
    /// Mengekspor dokumen `Rona` ke file video menggunakan [`rona_media::active_backend`].
    pub fn export_rona_mp4<P: AsRef<Path>, F: Fn(u32, u32, f64)>(
        root: &Rona,
        duration_seconds: f64,
        output_path: P,
        progress_cb: F,
    ) -> Result<ExportStats, ExportError> {
        let backend = rona_media::active_backend().ok_or_else(|| {
            ExportError::BackendUnavailable("Tidak ada MediaBackend aktif untuk ekspor".to_string())
        })?;
        Self::export_rona_with_backend(root, duration_seconds, output_path, backend, progress_cb)
    }

    /// Mengekspor dokumen `Rona` ke file video menggunakan [`MediaBackend`] eksplisit.
    pub fn export_rona_with_backend<P: AsRef<Path>, F: Fn(u32, u32, f64)>(
        root: &Rona,
        duration_seconds: f64,
        output_path: P,
        backend: Arc<dyn MediaBackend>,
        progress_cb: F,
    ) -> Result<ExportStats, ExportError> {
        if !duration_seconds.is_finite() || duration_seconds <= 0.0 {
            return Err(ExportError::ProcessFailed(
                "Durasi ekspor harus lebih besar dari 0 detik".to_string(),
            ));
        }
        reset_export_cancel();
        let canvas = root.canvas.clone().unwrap_or_default();
        let width = align_even_dim(canvas.width.max(64));
        let height = align_even_dim(canvas.height.max(64));
        let fps = canvas.fps.max(1);
        let total_frames = ((duration_seconds * fps as f64).ceil() as u32).max(1);
        let bt709 = is_hd_resolution(width, height);

        let mut encode_cfg = VideoEncodeConfig::new(width, height, fps);
        encode_cfg.bt709 = bt709;
        let mut sink = backend
            .open_encode_sink(output_path.as_ref(), &encode_cfg)
            .map_err(|e| ExportError::ProcessFailed(e.to_string()))?;
        let encoder_name = sink.encoder_name();

        let mut render_ctx = RenderContext::new_headless(RenderConfig::new(width, height).with_bt709(bt709))
            .map_err(|e| ExportError::ProcessFailed(format!("Gagal inisialisasi GPU RenderContext: {e}")))?;
        let use_nv12 = sink.prefers_nv12() && width % 4 == 0 && height % 2 == 0;
        let export_fmt = if use_nv12 {
            rona_render::ExportFormat::Nv12 { bt709 }
        } else {
            rona_render::ExportFormat::Rgba8
        };
        let pix_fmt = if use_nv12 {
            VideoPixelFormat::Nv12 { bt709, tv_range: true }
        } else {
            VideoPixelFormat::Rgba8
        };

        let start_time = Instant::now();
        let empty_props = HashMap::new();
        let empty_store = AssetStore::empty();

        for frame_idx in 0..total_frames {
            if is_export_cancelled() {
                return Err(ExportError::Cancelled);
            }
            let timestamp = frame_idx as f64 / fps as f64;
            let plan = rona_core::evaluate_rona(root, timestamp, &empty_props);
            let ticket = render_ctx
                .submit_export_frame(&plan, None, &empty_store, export_fmt)
                .map_err(|e| ExportError::ProcessFailed(format!("Gagal render frame {frame_idx}: {e}")))?;
            let frame_buffer = render_ctx
                .collect_export_frame(ticket)
                .map_err(|e| ExportError::ProcessFailed(format!("Gagal readback frame {frame_idx}: {e}")))?;
            sink.write_video_frame(frame_idx, timestamp, &frame_buffer, pix_fmt)
                .map_err(|e| ExportError::ProcessFailed(e.to_string()))?;
            progress_cb(frame_idx + 1, total_frames, start_time.elapsed().as_secs_f64());
        }

        sink.finish().map_err(|e| ExportError::ProcessFailed(e.to_string()))?;
        let total_elapsed = start_time.elapsed().as_secs_f64();
        let render_fps = total_frames as f64 / total_elapsed.max(0.001);
        Ok(ExportStats {
            total_frames,
            elapsed_seconds: total_elapsed,
            fps: render_fps,
            encoder_used: encoder_name,
        })
    }

    /// Mengekspor `ReelWorkspace` ke MP4 menggunakan [`rona_media::active_backend`].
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
        let backend = rona_media::active_backend().ok_or_else(|| {
            ExportError::BackendUnavailable("Tidak ada MediaBackend aktif untuk ekspor".to_string())
        })?;
        let settings = ExportSettings::default();
        Self::export_workspace_resolved_with_backend(
            workspace,
            asset_paths,
            elements,
            width,
            height,
            fps,
            &settings,
            output_path.as_ref(),
            backend,
            progress_cb,
        )
    }

    /// Mengekspor `ReelWorkspace` sesuai `ExportSettings` menggunakan [`rona_media::active_backend`].
    #[allow(clippy::too_many_arguments)]
    pub fn export_workspace_with_settings<P: AsRef<Path>, F: Fn(u32, u32, f64)>(
        workspace: &crate::ReelWorkspace,
        asset_paths: &HashMap<uuid::Uuid, PathBuf>,
        elements: &[RonaPackage],
        settings: &ExportSettings,
        output_path: P,
        progress_cb: F,
    ) -> Result<ExportStats, ExportError> {
        let backend = rona_media::active_backend().ok_or_else(|| {
            ExportError::BackendUnavailable("Tidak ada MediaBackend aktif untuk ekspor".to_string())
        })?;
        Self::export_workspace_with_media_backend(
            workspace,
            asset_paths,
            elements,
            settings,
            output_path,
            backend,
            progress_cb,
        )
    }

    /// Mengekspor `ReelWorkspace` secara penuh menggunakan [`rona_media::MediaBackend`] apa pun.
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
        let workspace_eval = workspace.with_script_evaluated(0.0);
        let workspace = workspace_eval.as_ref();
        let canvas = workspace.root.canvas.clone().unwrap_or_default();
        let (width, height) = settings
            .resolution
            .resolve(canvas.width.max(2), canvas.height.max(2));
        let fps = settings.fps.resolve(canvas.fps.max(1));
        Self::export_workspace_resolved_with_backend(
            workspace,
            asset_paths,
            elements,
            width,
            height,
            fps,
            settings,
            output_path.as_ref(),
            backend,
            progress_cb,
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn export_workspace_resolved_with_backend<F: Fn(u32, u32, f64)>(
        workspace: &crate::ReelWorkspace,
        asset_paths: &HashMap<uuid::Uuid, PathBuf>,
        elements: &[RonaPackage],
        width: u32,
        height: u32,
        fps: u32,
        settings: &ExportSettings,
        output_path: &Path,
        backend: Arc<dyn MediaBackend>,
        progress_cb: F,
    ) -> Result<ExportStats, ExportError> {
        let width = align_even_dim(width);
        let height = align_even_dim(height);
        let fps = fps.max(1);
        let bt709 = is_hd_resolution(width, height);

        let codec = match settings.format {
            ExportFormat::Mp4 | ExportFormat::Mov => VideoCodecKind::H264,
            ExportFormat::WebM => VideoCodecKind::Vp9,
            ExportFormat::Gif => VideoCodecKind::Gif,
        };
        let mut encode_cfg = VideoEncodeConfig::new(width, height, fps)
            .with_codec(codec)
            .with_quality(settings.quality)
            .with_hardware_accel(settings.encoder.to_hardware_accel());
        encode_cfg.bt709 = bt709;

        let mixed_audio = if settings.include_audio && settings.format != ExportFormat::Gif {
            let pcm = mix_workspace_audio_pcm(workspace, asset_paths, backend.as_ref(), 48_000, 2);
            if !pcm.is_empty() {
                encode_cfg = encode_cfg
                    .with_audio(48_000, 2)
                    .with_audio_bitrate(settings.audio_bitrate_kbps.max(64) * 1000);
            }
            pcm
        } else {
            Vec::new()
        };

        let raw_sink = backend
            .open_encode_sink(output_path, &encode_cfg)
            .map_err(|e| ExportError::ProcessFailed(e.to_string()))?;
        let encoder_name = raw_sink.encoder_name();
        let mut sink = Box::new(MediaEncodeSinkAdapter::new(raw_sink, fps, bt709));
        if !mixed_audio.is_empty() {
            sink.write_audio_pcm(0.0, &mixed_audio)?;
        }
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
    /// yang 100% agnostik backend — siap dipakai di Desktop, Android, Web, maupun sink kustom.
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
        let workspace_eval = workspace.with_script_evaluated(0.0);
        let workspace = workspace_eval.as_ref();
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

/// Menentukan apakah workspace wajib memakai kompositor penuh `rona-render` (kompositor GPU penuh).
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
