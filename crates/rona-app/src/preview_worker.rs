use eframe::egui;
use rona_media::VideoDecoder;
use std::collections::{HashMap, VecDeque};
use std::io::Read;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicI64, Ordering};
use std::sync::mpsc::{self, Receiver};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};
use uuid::Uuid;

const PREVIEW_CACHE_CAP: usize = 320;
pub(crate) const PLAYBACK_STALE_BUCKETS: i64 = 8;

/// Menghitung dimensi preview `(pw, ph, fps)` proporsional terhadap rasio aspek kanvas (sisi terpanjang <= 720px, genap).
pub(crate) fn preview_dims_for_canvas(canvas: Option<&rona_core::CanvasSpec>) -> (u32, u32, u32) {
    let (dw, dh, fps) = canvas
        .map(|c| (c.width.max(2), c.height.max(2), c.fps.clamp(1, 120)))
        .unwrap_or((1080, 1920, 30));
    let longest = dw.max(dh) as f32;
    let scale = (720.0 / longest).min(1.0);
    let pw = (((dw as f32 * scale).round() as u32) & !1).max(2);
    let ph = (((dh as f32 * scale).round() as u32) & !1).max(2);
    (pw, ph, fps)
}

pub(crate) type FrameCacheKey = (PathBuf, i64, u32, u32);
pub(crate) type DecodeReq = (PathBuf, i64, f64, u32, u32);
pub(crate) type DecodeResp = (PathBuf, i64, u32, u32, Option<Arc<Vec<u8>>>);

pub(crate) struct PreviewFrameCache {
    map: HashMap<PathBuf, HashMap<(i64, u32, u32), (Arc<Vec<u8>>, std::sync::atomic::AtomicU64)>>,
    len: usize,
    clock: std::sync::atomic::AtomicU64,
}

impl PreviewFrameCache {
    pub(crate) fn new() -> Self {
        Self {
            map: HashMap::new(),
            len: 0,
            clock: std::sync::atomic::AtomicU64::new(1),
        }
    }

    fn next_stamp(&self) -> u64 {
        self.clock.fetch_add(1, Ordering::Relaxed)
    }

    pub(crate) fn get(&self, path: &PathBuf, bucket: i64, pw: u32, ph: u32) -> Option<(i64, Arc<Vec<u8>>)> {
        self.map
            .get(path)
            .and_then(|inner| inner.get(&(bucket, pw, ph)))
            .map(|(b, used)| {
                used.store(self.next_stamp(), Ordering::Relaxed);
                (bucket, Arc::clone(b))
            })
    }

    pub(crate) fn get_nearest(
        &self,
        path: &PathBuf,
        bucket: i64,
        pw: u32,
        ph: u32,
    ) -> Option<(i64, Arc<Vec<u8>>)> {
        self.get_nearest_within(path, bucket, pw, ph, PLAYBACK_STALE_BUCKETS)
    }

    pub(crate) fn get_nearest_within(
        &self,
        path: &PathBuf,
        bucket: i64,
        pw: u32,
        ph: u32,
        max_delta: i64,
    ) -> Option<(i64, Arc<Vec<u8>>)> {
        if let Some(hit) = self.get(path, bucket, pw, ph) {
            return Some(hit);
        }
        for delta in 1..=max_delta {
            if let Some(hit) = self.get(path, bucket - delta, pw, ph) {
                return Some(hit);
            }
            if let Some(hit) = self.get(path, bucket + delta, pw, ph) {
                return Some(hit);
            }
        }
        None
    }

    pub(crate) fn insert(&mut self, path: PathBuf, bucket: i64, pw: u32, ph: u32, bytes: Arc<Vec<u8>>) {
        let sub = (bucket, pw, ph);
        let stamp = self.next_stamp();
        if let Some(inner) = self.map.get_mut(&path) {
            if let Some(entry) = inner.get_mut(&sub) {
                entry.0 = bytes;
                entry.1.store(stamp, Ordering::Relaxed);
                return;
            }
        }
        if self.len >= PREVIEW_CACHE_CAP {
            // Evict least-recently-used frame so active playhead & read-ahead frames stay hot
            let mut lru_key: Option<(PathBuf, (i64, u32, u32))> = None;
            let mut lru_stamp = u64::MAX;
            for (p, inner) in &self.map {
                for (&k, (_, used)) in inner {
                    let s = used.load(Ordering::Relaxed);
                    if s < lru_stamp {
                        lru_stamp = s;
                        lru_key = Some((p.clone(), k));
                    }
                }
            }
            if let Some((op, osub)) = lru_key {
                if let Some(inner) = self.map.get_mut(&op) {
                    if inner.remove(&osub).is_some() {
                        self.len = self.len.saturating_sub(1);
                    }
                    if inner.is_empty() {
                        self.map.remove(&op);
                    }
                }
            }
        }
        self.map
            .entry(path)
            .or_default()
            .insert(sub, (bytes, std::sync::atomic::AtomicU64::new(stamp)));
        self.len += 1;
    }

    pub(crate) fn clear(&mut self) {
        self.map.clear();
        self.len = 0;
    }
}

pub(crate) struct PreviewStreamSlot {
    path: PathBuf,
    pw: u32,
    ph: u32,
    fps: u32,
    speed: f64,
    stop: Arc<AtomicBool>,
    paused: Arc<AtomicBool>,
    pause_cv: Arc<(Mutex<()>, Condvar)>,
    last_bucket: Arc<AtomicI64>,
    target_bucket: Arc<AtomicI64>,
    paused_since: Option<Instant>,
}

pub(crate) struct PreviewWorker {
    req_queue: Arc<(Mutex<VecDeque<DecodeReq>>, Condvar)>,
    frame_tx: mpsc::Sender<DecodeResp>,
    pub(crate) frame_rx: Receiver<DecodeResp>,
    pub(crate) in_flight: Vec<FrameCacheKey>,
    pub(crate) streams: HashMap<Uuid, PreviewStreamSlot>,
    pub(crate) cache: PreviewFrameCache,
}

impl PreviewWorker {
    pub(crate) fn spawn(ctx: egui::Context) -> Self {
        let req_queue = Arc::new((Mutex::new(VecDeque::<DecodeReq>::new()), Condvar::new()));
        let (frame_tx, frame_rx) = mpsc::channel();

        // 2 worker paralel dengan antrean LIFO (pop_back) agar frame scrubbing terbaru & pasangan 2 klip transisi
        // didekode serentak tanpa tertunda frame lama.
        for _ in 0..2 {
            let worker_req = req_queue.clone();
            let tx = frame_tx.clone();
            let ctx_w = ctx.clone();
            std::thread::spawn(move || loop {
                let req = {
                    let (lock, cvar) = &*worker_req;
                    let mut guard = lock.lock().unwrap();
                    while guard.is_empty() {
                        guard = cvar.wait(guard).unwrap();
                    }
                    guard.pop_back()
                };

                if let Some((path, bucket, src_time, pw, ph)) = req {
                    let decoded = VideoDecoder::decode_frame_at(&path, src_time, pw, ph)
                        .ok()
                        .map(Arc::new);
                    let ok = decoded.is_some();
                    // Selalu kirim sinyal selesai agar in_flight tidak pernah bocor meski decode gagal
                    let _ = tx.send((path, bucket, pw, ph, decoded));
                    if ok {
                        ctx_w.request_repaint();
                    }
                }
            });
        }

        Self {
            req_queue,
            frame_tx,
            frame_rx,
            in_flight: Vec::new(),
            streams: HashMap::new(),
            cache: PreviewFrameCache::new(),
        }
    }

    /// Mengambil frame dari cache (`exact` atau terdekat) dan menjadwalkan decode async tanpa menimpa klip lain.
    pub(crate) fn request_for_slot(
        &mut self,
        path: &PathBuf,
        src_time: f64,
        fps: u32,
        pw: u32,
        ph: u32,
        allow_nearest: bool,
    ) -> Option<(i64, Arc<Vec<u8>>)> {
        let bucket = (src_time * fps.max(1) as f64).round() as i64;
        if let Some(hit) = self.cache.get(path, bucket, pw, ph) {
            return Some(hit);
        }

        let key = (path.clone(), bucket, pw, ph);
        if !self.in_flight.iter().any(|k| k == &key) {
            if self.in_flight.len() >= 12 {
                self.in_flight.remove(0);
            }
            self.in_flight.push(key);
            let (lock, cvar) = &*self.req_queue;
            let mut q = lock.lock().unwrap();
            if !q
                .iter()
                .any(|(p, b, _, w, h)| p == path && *b == bucket && *w == pw && *h == ph)
            {
                while q.len() >= 6 {
                    if let Some((dp, db, _, dw, dh)) = q.pop_front() {
                        self.in_flight.retain(|k| !(k.0 == dp && k.1 == db && k.2 == dw && k.3 == dh));
                    }
                }
                q.push_back((path.clone(), bucket, src_time, pw, ph));
                cvar.notify_one();
            }
        }

        if allow_nearest {
            self.cache.get_nearest(path, bucket, pw, ph)
        } else {
            None
        }
    }

    pub(crate) fn sync_streams(
        &mut self,
        ctx: &egui::Context,
        wanted: &[(Uuid, PathBuf, f64, f64)],
        fps: u32,
        pw: u32,
        ph: u32,
    ) {
        let max_resume_drift = (fps.max(15) as i64).min(45);
        self.streams.retain(|cid, slot| {
            let matched = wanted.iter().find(|(id, p, _, spd)| {
                id == cid && p == &slot.path && (slot.speed - *spd).abs() < 0.005
            });
            let keep = match matched {
                Some((_, _, src_time, _))
                    if slot.pw == pw && slot.ph == ph && slot.fps == fps =>
                {
                    let target_bucket = (*src_time * fps.max(1) as f64).round() as i64;
                    slot.target_bucket.store(target_bucket, Ordering::Relaxed);
                    let cur_bucket = slot.last_bucket.load(Ordering::Relaxed);
                    if slot.paused.load(Ordering::Relaxed) {
                        // Keep warm stream if user resumed near the paused position (instant 0ms resume)
                        (cur_bucket - target_bucket).abs() <= max_resume_drift
                    } else {
                        // Active playing stream: allow healthy read-ahead (+3s) and cold-start catch-up (-2s)
                        let diff = cur_bucket - target_bucket;
                        diff >= -(fps.max(1) as i64 * 2) && diff <= (fps.max(1) as i64 * 3)
                    }
                }
                _ => false,
            };
            if keep {
                slot.paused.store(false, Ordering::Relaxed);
                slot.paused_since = None;
                slot.pause_cv.1.notify_all();
            } else {
                slot.stop.store(true, Ordering::Relaxed);
                slot.paused.store(false, Ordering::Relaxed);
                slot.pause_cv.1.notify_all();
            }
            keep
        });
        for (clip_id, path, src_time, speed) in wanted {
            if !self.streams.contains_key(clip_id) {
                self.spawn_stream_slot(
                    ctx.clone(),
                    *clip_id,
                    path.clone(),
                    *src_time,
                    *speed,
                    fps,
                    pw,
                    ph,
                );
            }
        }
    }

    /// Pauses active FFmpeg preview streams in-place instead of killing them so Pause -> Play
    /// resumes instantaneously without a 1-3s FFmpeg cold-start/seek delay.
    /// Streams left paused for > 15s are reaped automatically.
    pub(crate) fn pause_streams(&mut self) {
        let now = Instant::now();
        self.streams.retain(|_, slot| {
            if !slot.paused.swap(true, Ordering::Relaxed) {
                slot.paused_since = Some(now);
            }
            let expired = slot
                .paused_since
                .is_some_and(|t0| now.duration_since(t0) > Duration::from_secs(15));
            if expired {
                slot.stop.store(true, Ordering::Relaxed);
                slot.paused.store(false, Ordering::Relaxed);
                slot.pause_cv.1.notify_all();
            }
            !expired
        });
    }

    #[allow(clippy::too_many_arguments)]
    fn spawn_stream_slot(
        &mut self,
        ctx: egui::Context,
        clip_id: Uuid,
        path: PathBuf,
        src_time: f64,
        speed: f64,
        fps: u32,
        pw: u32,
        ph: u32,
    ) {
        let stop = Arc::new(AtomicBool::new(false));
        let paused = Arc::new(AtomicBool::new(false));
        let pause_cv = Arc::new((Mutex::new(()), Condvar::new()));
        let fps = fps.clamp(1, 120);
        let start_bucket = (src_time * fps as f64).round() as i64;
        let last_bucket = Arc::new(AtomicI64::new(start_bucket));
        let target_bucket = Arc::new(AtomicI64::new(start_bucket));
        self.streams.insert(
            clip_id,
            PreviewStreamSlot {
                path: path.clone(),
                pw,
                ph,
                fps,
                speed: speed.clamp(0.1, 8.0),
                stop: stop.clone(),
                paused: paused.clone(),
                pause_cv: pause_cv.clone(),
                last_bucket: last_bucket.clone(),
                target_bucket: target_bucket.clone(),
                paused_since: None,
            },
        );

        let tx = self.frame_tx.clone();
        let spd = speed.clamp(0.1, 8.0);

        std::thread::spawn(move || {
            let vf = if (spd - 1.0).abs() > 0.01 {
                format!(
                    "setpts=(PTS-STARTPTS)/{spd:.4},scale={pw}:{ph}:force_original_aspect_ratio=decrease,format=rgba,pad={pw}:{ph}:(ow-iw)/2:(oh-ih)/2:color=0x00000000,fps={fps}"
                )
            } else {
                format!(
                    "scale={pw}:{ph}:force_original_aspect_ratio=decrease,format=rgba,pad={pw}:{ph}:(ow-iw)/2:(oh-ih)/2:color=0x00000000,fps={fps}"
                )
            };
            let mut cmd = Command::new("ffmpeg");
            cmd.arg("-probesize")
                .arg("32768")
                .arg("-analyzeduration")
                .arg("0")
                .arg("-fflags")
                .arg("+nobuffer")
                .arg("-threads")
                .arg("2")
                .arg("-ss")
                .arg(format!("{:.3}", src_time.max(0.0)))
                .arg("-i")
                .arg(&path)
                .arg("-an")
                .arg("-sn")
                .arg("-dn")
                .arg("-vf")
                .arg(&vf)
                .arg("-f")
                .arg("rawvideo")
                .arg("-pix_fmt")
                .arg("rgba")
                .arg("-")
                .stdin(Stdio::null())
                .stdout(Stdio::piped())
                .stderr(Stdio::null());
            #[cfg(windows)]
            {
                use std::os::windows::process::CommandExt;
                cmd.creation_flags(0x0800_0000);
            }
            let mut child: Child = match cmd.spawn() {
                Ok(c) => c,
                Err(_) => return,
            };

            let Some(mut stdout) = child.stdout.take() else {
                let _ = child.kill();
                let _ = child.wait();
                return;
            };

            let frame_size = (pw as usize) * (ph as usize) * 4;
            let mut frame_idx: i64 = 0;
            // Playhead-driven read-ahead buffer (~0.6–1.0s ahead of playhead) so cold-start
            // lag never causes permanent drift or repeated FFmpeg restarts.
            let readahead_frames = ((fps as f64 * spd).round() as i64).clamp(18, 45);
            let mut sent_any = false;
            while !stop.load(Ordering::Relaxed) {
                if paused.load(Ordering::Relaxed) {
                    let (ref lock, ref cv) = *pause_cv;
                    let mut g = lock.lock().unwrap();
                    while paused.load(Ordering::Relaxed) && !stop.load(Ordering::Relaxed) {
                        g = cv.wait_timeout(g, Duration::from_millis(100)).unwrap().0;
                    }
                    drop(g);
                    if stop.load(Ordering::Relaxed) {
                        break;
                    }
                }
                let mut buf = vec![0u8; frame_size];
                if stdout.read_exact(&mut buf).is_err() {
                    break;
                }
                let out_bucket = start_bucket + (frame_idx as f64 * spd).round() as i64;
                last_bucket.store(out_bucket, Ordering::Relaxed);
                frame_idx += 1;

                let tgt = target_bucket.load(Ordering::Relaxed);
                // Fast catch-up: if behind playhead during cold-start, emit first frame immediately
                // and otherwise fast-forward without sleeping until within 2 frames of playhead.
                if out_bucket < tgt - 2 && sent_any {
                    continue;
                }

                if tx
                    .send((path.clone(), out_bucket, pw, ph, Some(Arc::new(buf))))
                    .is_err()
                {
                    break;
                }
                sent_any = true;
                if out_bucket <= tgt + 3 {
                    ctx.request_repaint();
                }

                // Only throttle once we have built a healthy read-ahead buffer ahead of playhead.
                while !stop.load(Ordering::Relaxed) && !paused.load(Ordering::Relaxed) {
                    let cur_tgt = target_bucket.load(Ordering::Relaxed);
                    if out_bucket < cur_tgt + readahead_frames {
                        break;
                    }
                    std::thread::sleep(Duration::from_millis(4));
                }
            }

            let _ = child.kill();
            let _ = child.wait();
        });
    }

    pub(crate) fn stop_stream(&mut self) {
        for (_, slot) in self.streams.drain() {
            slot.stop.store(true, Ordering::Relaxed);
            slot.pause_cv.1.notify_all();
        }
    }

    pub(crate) fn clear_all(&mut self) {
        self.stop_stream();
        self.cache.clear();
        self.in_flight.clear();
        let (lock, _) = &*self.req_queue;
        if let Ok(mut q) = lock.lock() {
            q.clear();
        }
        while self.frame_rx.try_recv().is_ok() {}
    }
}



struct SingleFrameProvider {
    asset_id: uuid::Uuid,
    rgba: std::sync::Arc<Vec<u8>>,
    doc_w: u32,
    doc_h: u32,
    src_w: u32,
    src_h: u32,
    content_w: u32,
    content_h: u32,
}

impl rona_render::FrameProvider for SingleFrameProvider {
    fn sample_video_frame(
        &mut self,
        asset_id: uuid::Uuid,
        _media_time: f64,
        _width: u32,
        _height: u32,
    ) -> Option<std::sync::Arc<Vec<u8>>> {
        if asset_id == self.asset_id {
            Some(self.rgba.clone())
        } else {
            None
        }
    }

    fn sample_video_frame_fit(
        &mut self,
        asset_id: uuid::Uuid,
        _media_time: f64,
        width: u32,
        height: u32,
        fit: rona_core::MediaFit,
    ) -> Option<std::sync::Arc<Vec<u8>>> {
        if asset_id != self.asset_id {
            return None;
        }
        let sw_u = self.src_w.max(1) as usize;
        let sh_u = self.src_h.max(1) as usize;
        if self.rgba.len() < sw_u * sh_u * 4 {
            return None;
        }
        if width == self.src_w
            && height == self.src_h
            && matches!(fit, rona_core::MediaFit::Contain)
        {
            return Some(self.rgba.clone());
        }

        // Ambil sub-area aktif (tanpa letterbox padding dari decoder) agar Cover/Fill akurat
        let (act_x, act_y, act_w, act_h) = if self.content_w > 0 && self.content_h > 0 {
            let mw = self.content_w as f32;
            let mh = self.content_h as f32;
            let fit_s = (sw_u as f32 / mw).min(sh_u as f32 / mh);
            let aw = (mw * fit_s).round().clamp(2.0, sw_u as f32) as usize;
            let ah = (mh * fit_s).round().clamp(2.0, sh_u as f32) as usize;
            ((sw_u - aw) / 2, (sh_u - ah) / 2, aw, ah)
        } else {
            (0, 0, sw_u, sh_u)
        };

        let w = width.max(1) as usize;
        let h = height.max(1) as usize;
        let mut out = vec![0u8; w * h * 4];
        let src_w = act_w as f32;
        let src_h = act_h as f32;
        let (scale_x, scale_y, ox, oy) = match fit {
            rona_core::MediaFit::Fill => (w as f32 / src_w, h as f32 / src_h, 0.0, 0.0),
            rona_core::MediaFit::Cover => {
                let s = (w as f32 / src_w).max(h as f32 / src_h);
                (
                    s,
                    s,
                    (w as f32 - src_w * s) * 0.5,
                    (h as f32 - src_h * s) * 0.5,
                )
            }
            rona_core::MediaFit::None => {
                let nat_w = if self.content_w > 0 {
                    self.content_w as f32
                } else {
                    src_w
                };
                let nat_h = if self.content_h > 0 {
                    self.content_h as f32
                } else {
                    src_h
                };
                let dw = self.doc_w.max(1) as f32;
                let dh = self.doc_h.max(1) as f32;
                let target_w = nat_w * (w as f32 / dw);
                let target_h = nat_h * (h as f32 / dh);
                (
                    target_w / src_w,
                    target_h / src_h,
                    (w as f32 - target_w) * 0.5,
                    (h as f32 - target_h) * 0.5,
                )
            }
            rona_core::MediaFit::Contain => {
                let s = (w as f32 / src_w).min(h as f32 / src_h);
                (
                    s,
                    s,
                    (w as f32 - src_w * s) * 0.5,
                    (h as f32 - src_h * s) * 0.5,
                )
            }
        };
        if act_x == 0
            && act_y == 0
            && act_w == sw_u
            && act_h == sh_u
            && w == sw_u
            && h == sh_u
            && !matches!(fit, rona_core::MediaFit::None)
        {
            return Some(self.rgba.clone());
        }
        let inv_sx = 1.0 / scale_x;
        let inv_sy = 1.0 / scale_y;
        let sx_lut: Vec<i32> = (0..w)
            .map(|x| {
                let sx = ((x as f32 - ox) * inv_sx).round() as i32;
                if sx >= 0 && sx < act_w as i32 {
                    (act_x + sx as usize) as i32
                } else {
                    -1
                }
            })
            .collect();
        for y in 0..h {
            let sy = ((y as f32 - oy) * inv_sy).round() as i32;
            if sy < 0 || sy >= act_h as i32 {
                continue;
            }
            let row_off = (act_y + sy as usize) * sw_u;
            let dst_row = y * w;
            for (x, &src_col) in sx_lut.iter().enumerate() {
                if src_col < 0 {
                    continue;
                }
                let si = (row_off + src_col as usize) * 4;
                let di = (dst_row + x) * 4;
                out[di..di + 4].copy_from_slice(&self.rgba[si..si + 4]);
            }
        }
        Some(std::sync::Arc::new(out))
    }
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn render_masked_or_blurred_preview(
    clip: &rona_core::Rona,
    asset_id: uuid::Uuid,
    doc_w: u32,
    doc_h: u32,
    src_w: u32,
    src_h: u32,
    content_w: u32,
    content_h: u32,
    timeline_time: f64,
    force_render: bool,
    cached_rgba: &[u8],
) -> Option<(u32, u32, Vec<u8>)> {
    let tf = rona_reel::eval_clip_anim(clip, timeline_time);
    let has_mask = !clip.style.masks.is_empty();
    let has_blur = tf.blur > 0.5
        || clip.style.filters.iter().any(|f| {
            matches!(f, rona_core::FilterEffect::Blur { radius } if *radius > 0.5)
        });
    let has_filters = !clip.style.filters.is_empty()
        || clip.style.color_adjust().as_ref().is_some_and(|a| !a.is_neutral());
    let has_corner = clip.style.corner_radius.iter().any(|&r| r > 0.01);
    if !has_mask && !has_blur && !has_filters && !has_corner && !force_render {
        return None;
    }

    let mut tmp = clip.clone();
    tmp.timing.start = 0.0;
    tmp.placement = rona_core::RonaPlacement::default();
    tmp.style.opacity = 1.0;
    tmp.style.blend_mode = rona_core::BlendMode::Normal;
    tmp.style.crop = None;
    tmp.anim.keyframes.clear();
    if tf.blur > 0.5 {
        tmp.style
            .filters
            .retain(|f| !matches!(f, rona_core::FilterEffect::Blur { .. }));
        tmp.style
            .filters
            .push(rona_core::FilterEffect::Blur { radius: tf.blur });
    }
    let dur = rona_reel::clip_duration(clip);
    let local_t = (timeline_time - clip.timing.start).clamp(0.0, dur);
    let plan = rona_core::evaluate_rona(&tmp, local_t, &HashMap::new());
    let mut provider = SingleFrameProvider {
        asset_id,
        rgba: std::sync::Arc::new(cached_rgba.to_vec()),
        doc_w,
        doc_h,
        src_w,
        src_h,
        content_w,
        content_h,
    };
    let prev_w = src_w.max(2);
    let prev_h = src_h.max(2);
    with_worker_render_ctx(
        rona_render::RenderConfig::scaled(doc_w, doc_h, prev_w, prev_h),
        |ctx| ctx.render_to_rgba(&plan, Some(&mut provider), &rona_render::AssetStore::empty()),
    )
    .ok()
    .map(|bytes| (prev_w, prev_h, bytes))
}

pub(crate) fn preview_bg_size(doc_w: u32, doc_h: u32) -> (u32, u32) {
    let dw = doc_w.max(1) as f32;
    let dh = doc_h.max(1) as f32;
    let scale = (360.0 / dw.max(dh)).min(1.0);
    (
        (dw * scale).round().max(32.0) as u32,
        (dh * scale).round().max(32.0) as u32,
    )
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn render_blurred_bg_preview(
    asset_id: Uuid,
    doc_w: u32,
    doc_h: u32,
    src_w: u32,
    src_h: u32,
    src_meta_w: u32,
    src_meta_h: u32,
    blur: f32,
    opacity: f32,
    tint: Option<&str>,
    cached_rgba: &[u8],
) -> Option<(u32, u32, Vec<u8>)> {
    let sw_u = src_w.max(1) as usize;
    let sh_u = src_h.max(1) as usize;
    // Potong area letterbox hitam dari buffer preview agar Cover fill penuh tanpa bar hitam
    let (cropped_rgba, active_w, active_h) = if src_meta_w > 0
        && src_meta_h > 0
        && cached_rgba.len() == sw_u * sh_u * 4
    {
        let mw = src_meta_w as f32;
        let mh = src_meta_h as f32;
        let fit_s = (sw_u as f32 / mw).min(sh_u as f32 / mh);
        let aw = (mw * fit_s).round().clamp(16.0, sw_u as f32) as usize;
        let ah = (mh * fit_s).round().clamp(16.0, sh_u as f32) as usize;
        let ox = (sw_u - aw) / 2;
        let oy = (sh_u - ah) / 2;
        let mut buf = vec![0u8; aw * ah * 4];
        for y in 0..ah {
            let src_start = ((oy + y) * sw_u + ox) * 4;
            let dst_start = y * aw * 4;
            buf[dst_start..dst_start + aw * 4]
                .copy_from_slice(&cached_rgba[src_start..src_start + aw * 4]);
        }
        (buf, aw, ah)
    } else {
        (cached_rgba.to_vec(), sw_u, sh_u)
    };

    let (out_w, out_h) = preview_bg_size(doc_w, doc_h);
    let mut cover_rgba = vec![0u8; (out_w as usize) * (out_h as usize) * 4];
    let sw = active_w as f32;
    let sh = active_h as f32;
    let dw = out_w as f32;
    let dh = out_h as f32;
    let scale = (dw / sw).max(dh / sh);
    let cx = (dw - sw * scale) * 0.5;
    let cy = (dh - sh * scale) * 0.5;
    for y in 0..out_h as usize {
        let sy = ((y as f32 - cy) / scale).clamp(0.0, sh - 1.0) as usize;
        for x in 0..out_w as usize {
            let sx = ((x as f32 - cx) / scale).clamp(0.0, sw - 1.0) as usize;
            let si = (sy * active_w + sx) * 4;
            let di = (y * (out_w as usize) + x) * 4;
            cover_rgba[di..di + 4].copy_from_slice(&cropped_rgba[si..si + 4]);
        }
    }

    let mut source_node = rona_core::Rona::new(
        rona_core::RonaKind::Element,
        "__bg_ref",
        rona_core::RonaBody::Video {
            asset_id: Some(asset_id),
            src: rona_core::Bindable::Static(String::new()),
            width: doc_w as f32,
            height: doc_h as f32,
            fit: rona_core::MediaFit::Cover,
            in_point: 0.0,
            freeze_frame: None,
            speed: 1.0,
            loop_media: false,
            reversed: false,
        },
    )
    .with_timing(rona_core::RonaTiming {
        start: 0.0,
        duration: Some(1.0),
        ..Default::default()
    });
    source_node.style.opacity = 0.0;

    let root = rona_core::Rona::new(
        rona_core::RonaKind::Project,
        "__bg_preview",
        rona_core::RonaBody::Empty,
    )
    .with_canvas(rona_core::CanvasSpec {
        width: doc_w,
        height: doc_h,
        fps: 30,
        background: Some(rona_core::CanvasBackground::BlurredSource {
            blur,
            opacity,
            tint: tint.map(str::to_string),
        }),
    })
    .with_child(source_node);

    let plan = rona_core::evaluate_rona(&root, 0.0, &HashMap::new());
    let mut provider = BgCoverFrameProvider {
        asset_id,
        rgba: std::sync::Arc::new(cover_rgba),
        w: out_w,
        h: out_h,
    };
    with_worker_render_ctx(
        rona_render::RenderConfig::scaled(doc_w, doc_h, out_w, out_h),
        |ctx| ctx.render_to_rgba(&plan, Some(&mut provider), &rona_render::AssetStore::empty()),
    )
    .ok()
    .map(|bytes| (out_w, out_h, bytes))
}

pub(crate) fn resize_rgba_nearest(src: &[u8], sw: u32, sh: u32, dw: u32, dh: u32) -> Vec<u8> {
    let dw = dw.max(1);
    let dh = dh.max(1);
    let mut out = vec![0u8; (dw as usize) * (dh as usize) * 4];
    if sw == 0 || sh == 0 || src.len() < (sw as usize) * (sh as usize) * 4 {
        return out;
    }
    for y in 0..dh {
        let sy = ((y as u64 * sh as u64) / dh as u64).min(sh as u64 - 1) as usize;
        for x in 0..dw {
            let sx = ((x as u64 * sw as u64) / dw as u64).min(sw as u64 - 1) as usize;
            let si = (sy * sw as usize + sx) * 4;
            let di = (y as usize * dw as usize + x as usize) * 4;
            out[di..di + 4].copy_from_slice(&src[si..si + 4]);
        }
    }
    out
}

struct BgCoverFrameProvider {
    asset_id: Uuid,
    rgba: std::sync::Arc<Vec<u8>>,
    w: u32,
    h: u32,
}

impl rona_render::FrameProvider for BgCoverFrameProvider {
    fn sample_video_frame(
        &mut self,
        asset_id: Uuid,
        _media_time: f64,
        _width: u32,
        _height: u32,
    ) -> Option<std::sync::Arc<Vec<u8>>> {
        (asset_id == self.asset_id).then(|| self.rgba.clone())
    }

    fn sample_video_frame_fit(
        &mut self,
        asset_id: Uuid,
        _media_time: f64,
        width: u32,
        height: u32,
        _fit: rona_core::MediaFit,
    ) -> Option<std::sync::Arc<Vec<u8>>> {
        if asset_id != self.asset_id {
            return None;
        }
        if width == self.w && height == self.h {
            Some(self.rgba.clone())
        } else {
            Some(std::sync::Arc::new(resize_rgba_nearest(
                &self.rgba,
                self.w,
                self.h,
                width,
                height,
            )))
        }
    }
}


fn with_worker_render_ctx<T>(
    cfg: rona_render::RenderConfig,
    f: impl FnOnce(&mut rona_render::RenderContext) -> Result<T, rona_render::RenderError>,
) -> Result<T, rona_render::RenderError> {
    thread_local! {
        static WORKER_RENDER_CTX: std::cell::RefCell<Option<rona_render::RenderContext>> =
            const { std::cell::RefCell::new(None) };
    }
    WORKER_RENDER_CTX.with(|cell| {
        let mut slot = cell.borrow_mut();
        if let Some(ctx) = slot.as_mut() {
            ctx.set_config(cfg);
            f(ctx)
        } else {
            let mut ctx = rona_render::RenderContext::new_headless(cfg)?;
            let res = f(&mut ctx);
            *slot = Some(ctx);
            res
        }
    })
}


#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preview_frame_cache_lru_preserves_hot_playhead_frames() {
        let mut cache = PreviewFrameCache::new();
        let path = PathBuf::from("clip.mp4");
        let hot_bytes = Arc::new(vec![42u8; 16]);
        cache.insert(path.clone(), 0, 2, 2, Arc::clone(&hot_bytes));
        for b in 1..PREVIEW_CACHE_CAP as i64 {
            cache.insert(path.clone(), b, 2, 2, Arc::new(vec![b as u8; 16]));
        }
        // Touch bucket 0 so it becomes most-recently-used before triggering eviction
        assert!(cache.get(&path, 0, 2, 2).is_some());
        cache.insert(path.clone(), 999, 2, 2, Arc::new(vec![99u8; 16]));
        // Bucket 0 must survive while untouched bucket 1 is evicted
        assert!(cache.get(&path, 0, 2, 2).is_some());
        assert!(cache.get(&path, 1, 2, 2).is_none());
        assert!(cache.get(&path, 999, 2, 2).is_some());
    }

    #[test]
    fn preview_frame_cache_get_nearest_finds_close_bucket() {
        let mut cache = PreviewFrameCache::new();
        let path = PathBuf::from("clip.mp4");
        cache.insert(path.clone(), 10, 2, 2, Arc::new(vec![7u8; 16]));
        let hit = cache.get_nearest(&path, 14, 2, 2).expect("nearest within stale window");
        assert_eq!(hit.0, 10);
        assert!(cache.get_nearest_within(&path, 25, 2, 2, 5).is_none());
    }
}
