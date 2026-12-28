//! Pool & background read-ahead worker lintas-platform berbasis [`MediaBackend`] dan [`VideoDecodeStream`].
//!
//! Mengadopsi arsitektur `PreviewWorker` (read-ahead thread + 2 LIFO scrub worker + 320-frame LRU cache
//! dengan fallback `get_nearest`) agar `render_frame` tidak pernah terblokir oleh decode FFmpeg.

use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use rona_core::MediaFit;
use uuid::Uuid;

use crate::registry::active_backend;
use crate::types::{DecodedVideoFrame, VideoDecodeRequest, VideoDecodeStream};

const PREVIEW_CACHE_CAP: usize = 320;
const PLAYBACK_STALE_BUCKETS: i64 = 12;
const DEFAULT_STREAM_FPS: u32 = 30;
const MAX_PREVIEW_LONGEST_EDGE: f32 = 720.0;

type CacheSubKey = (i64, u32, u32, bool);
type StreamKey = (Uuid, bool);
type ScrubReq = (Uuid, PathBuf, i64, f64, u32, u32, bool);

/// Menghitung dimensi preview proporsional dengan sisi terpanjang <= 720px (selaras `w % 4 == 0`, `h % 2 == 0`).
pub fn preview_video_dims(src_w: u32, src_h: u32) -> (u32, u32) {
    let sw = src_w.max(4) as f32;
    let sh = src_h.max(2) as f32;
    let longest = sw.max(sh);
    let scale = (MAX_PREVIEW_LONGEST_EDGE / longest).min(1.0);
    let pw = (((sw * scale).round() as u32) & !3).max(4);
    let ph = (((sh * scale).round() as u32) & !1).max(2);
    (pw, ph)
}

struct SharedFrameCache {
    map: HashMap<Uuid, HashMap<CacheSubKey, (DecodedVideoFrame, u64)>>,
    last_any: HashMap<(Uuid, bool), DecodedVideoFrame>,
    len: usize,
    clock: AtomicU64,
}

impl SharedFrameCache {
    fn new() -> Self {
        Self {
            map: HashMap::new(),
            last_any: HashMap::new(),
            len: 0,
            clock: AtomicU64::new(1),
        }
    }

    fn next_stamp(&self) -> u64 {
        self.clock.fetch_add(1, Ordering::Relaxed)
    }

    fn get(
        &mut self,
        asset_id: Uuid,
        bucket: i64,
        w: u32,
        h: u32,
        prefer_nv12: bool,
    ) -> Option<DecodedVideoFrame> {
        let stamp = self.next_stamp();
        let entry = self
            .map
            .get_mut(&asset_id)?
            .get_mut(&(bucket, w, h, prefer_nv12))?;
        entry.1 = stamp;
        Some(entry.0.clone())
    }

    fn get_nearest(
        &mut self,
        asset_id: Uuid,
        bucket: i64,
        w: u32,
        h: u32,
        prefer_nv12: bool,
        max_delta: i64,
    ) -> Option<DecodedVideoFrame> {
        if let Some(hit) = self.get(asset_id, bucket, w, h, prefer_nv12) {
            return Some(hit);
        }
        for delta in 1..=max_delta {
            if let Some(hit) = self.get(asset_id, bucket - delta, w, h, prefer_nv12) {
                return Some(hit);
            }
            if let Some(hit) = self.get(asset_id, bucket + delta, w, h, prefer_nv12) {
                return Some(hit);
            }
        }
        self.last_any.get(&(asset_id, prefer_nv12)).cloned()
    }

    fn insert(
        &mut self,
        asset_id: Uuid,
        bucket: i64,
        w: u32,
        h: u32,
        prefer_nv12: bool,
        frame: DecodedVideoFrame,
    ) {
        let stamp = self.next_stamp();
        self.last_any.insert((asset_id, prefer_nv12), frame.clone());
        let sub = (bucket, w, h, prefer_nv12);
        if let Some(inner) = self.map.get_mut(&asset_id) {
            if let Some(entry) = inner.get_mut(&sub) {
                entry.0 = frame;
                entry.1 = stamp;
                return;
            }
        }
        if self.len >= PREVIEW_CACHE_CAP {
            let mut lru_key: Option<(Uuid, CacheSubKey)> = None;
            let mut lru_stamp = u64::MAX;
            for (&aid, inner) in &self.map {
                for (&k, (_, used)) in inner {
                    if *used < lru_stamp {
                        lru_stamp = *used;
                        lru_key = Some((aid, k));
                    }
                }
            }
            if let Some((oaid, osub)) = lru_key {
                if let Some(inner) = self.map.get_mut(&oaid) {
                    if inner.remove(&osub).is_some() {
                        self.len = self.len.saturating_sub(1);
                    }
                    if inner.is_empty() {
                        self.map.remove(&oaid);
                    }
                }
            }
        }
        self.map
            .entry(asset_id)
            .or_default()
            .insert(sub, (frame, stamp));
        self.len += 1;
    }

    fn clear(&mut self) {
        self.map.clear();
        self.last_any.clear();
        self.len = 0;
    }
}

struct BackgroundStreamSlot {
    path: PathBuf,
    width: u32,
    height: u32,
    prefer_nv12: bool,
    stop: Arc<AtomicBool>,
    paused: Arc<AtomicBool>,
    pause_cv: Arc<(Mutex<()>, Condvar)>,
    last_bucket: Arc<AtomicI64>,
    target_bucket: Arc<AtomicI64>,
    paused_since: Option<Instant>,
}

struct ExportPrefetchControl {
    seek_req: Option<(u64, f64)>,
    stop: bool,
}

/// Slot ekspor persisten dengan thread prefetch 2-frame berurutan agar decode frame N+1/N+2
/// berjalan paralel di belakang render GPU & encode frame N.
struct SyncExportSlot {
    path: PathBuf,
    width: u32,
    height: u32,
    prefer_nv12: bool,
    cur_gen: u64,
    ctrl: Arc<(Mutex<ExportPrefetchControl>, Condvar)>,
    frame_rx: Option<std::sync::mpsc::Receiver<(u64, Option<DecodedVideoFrame>)>>,
    worker: Option<std::thread::JoinHandle<()>>,
    eof: bool,
    last_pts: f64,
    last_frame: Option<DecodedVideoFrame>,
}

impl SyncExportSlot {
    fn spawn(
        path: PathBuf,
        width: u32,
        height: u32,
        prefer_nv12: bool,
        mut stream: Box<dyn VideoDecodeStream>,
        first: DecodedVideoFrame,
    ) -> Self {
        let pts = first.pts_secs;
        let ctrl = Arc::new((
            Mutex::new(ExportPrefetchControl {
                seek_req: None,
                stop: false,
            }),
            Condvar::new(),
        ));
        let (tx, rx) = std::sync::mpsc::sync_channel::<(u64, Option<DecodedVideoFrame>)>(2);
        let ctrl_w = Arc::clone(&ctrl);
        let worker = std::thread::Builder::new()
            .name("rona-export-decode".to_string())
            .spawn(move || {
                let mut active_gen = 0u64;
                loop {
                    let pending_seek = {
                        let Ok(mut st) = ctrl_w.0.lock() else {
                            break;
                        };
                        if st.stop {
                            break;
                        }
                        st.seek_req.take()
                    };
                    if let Some((new_gen, target_t)) = pending_seek {
                        active_gen = new_gen;
                        if stream.seek(target_t).is_err() {
                            if tx.send((active_gen, None)).is_err() {
                                break;
                            }
                            continue;
                        }
                    }
                    match stream.next_frame() {
                        Some(frame) => {
                            if tx.send((active_gen, Some(frame))).is_err() {
                                break;
                            }
                        }
                        None => {
                            if tx.send((active_gen, None)).is_err() {
                                break;
                            }
                            // Wait at EOF until either stopped or a seek request arrives.
                            let Ok(mut st) = ctrl_w.0.lock() else {
                                break;
                            };
                            while !st.stop && st.seek_req.is_none() {
                                match ctrl_w.1.wait(st) {
                                    Ok(guard) => st = guard,
                                    Err(_) => return,
                                }
                            }
                            if st.stop {
                                break;
                            }
                        }
                    }
                }
            })
            .ok();

        Self {
            path,
            width,
            height,
            prefer_nv12,
            cur_gen: 0,
            ctrl,
            frame_rx: Some(rx),
            worker,
            eof: false,
            last_pts: pts,
            last_frame: Some(first),
        }
    }

    fn recv_next(&mut self) -> Option<DecodedVideoFrame> {
        if self.eof {
            return None;
        }
        let rx = self.frame_rx.as_ref()?;
        loop {
            match rx.recv() {
                Ok((gen, Some(frame))) if gen == self.cur_gen => return Some(frame),
                Ok((gen, None)) if gen == self.cur_gen => {
                    self.eof = true;
                    return None;
                }
                Ok(_) => continue,
                Err(_) => {
                    self.eof = true;
                    return None;
                }
            }
        }
    }

    fn seek_and_next(&mut self, target_t: f64) -> Option<DecodedVideoFrame> {
        self.cur_gen = self.cur_gen.wrapping_add(1);
        self.eof = false;
        let target_gen = self.cur_gen;
        if let Ok(mut st) = self.ctrl.0.lock() {
            st.seek_req = Some((target_gen, target_t));
            self.ctrl.1.notify_all();
        }
        self.recv_next()
    }
}

impl Drop for SyncExportSlot {
    fn drop(&mut self) {
        if let Ok(mut st) = self.ctrl.0.lock() {
            st.stop = true;
            self.ctrl.1.notify_all();
        }
        // Drop receiver first so any blocked `tx.send` in the worker exits immediately.
        self.frame_rx.take();
        if let Some(handle) = self.worker.take() {
            let _ = handle.join();
        }
    }
}

pub struct VideoStreamPool {
    cache: Arc<Mutex<SharedFrameCache>>,
    streams: HashMap<StreamKey, BackgroundStreamSlot>,
    export_streams: HashMap<StreamKey, SyncExportSlot>,
    scrub_queue: Arc<(Mutex<VecDeque<ScrubReq>>, Condvar)>,
    #[allow(clippy::type_complexity)]
    in_flight: Arc<Mutex<Vec<(Uuid, i64, u32, u32, bool)>>>,
    scrub_completed_gen: Arc<AtomicU64>,
    workers_started: bool,
}

impl Default for VideoStreamPool {
    fn default() -> Self {
        Self::new(6)
    }
}

impl Drop for VideoStreamPool {
    fn drop(&mut self) {
        self.stop_streams();
    }
}

impl VideoStreamPool {
    pub fn new(_max_streams: usize) -> Self {
        Self {
            cache: Arc::new(Mutex::new(SharedFrameCache::new())),
            streams: HashMap::new(),
            export_streams: HashMap::new(),
            scrub_queue: Arc::new((Mutex::new(VecDeque::new()), Condvar::new())),
            in_flight: Arc::new(Mutex::new(Vec::new())),
            scrub_completed_gen: Arc::new(AtomicU64::new(0)),
            workers_started: false,
        }
    }

    pub fn scrub_generation(&self) -> u64 {
        self.scrub_completed_gen.load(Ordering::Relaxed)
    }

    fn ensure_scrub_workers(&mut self) {
        if self.workers_started {
            return;
        }
        self.workers_started = true;
        for _ in 0..2 {
            let queue = Arc::clone(&self.scrub_queue);
            let cache = Arc::clone(&self.cache);
            let in_flight = Arc::clone(&self.in_flight);
            let scrub_gen = Arc::clone(&self.scrub_completed_gen);
            std::thread::spawn(move || loop {
                let req = {
                    let (lock, cvar) = &*queue;
                    let mut guard = match lock.lock() {
                        Ok(g) => g,
                        Err(_) => return,
                    };
                    while guard.is_empty() {
                        guard = match cvar.wait(guard) {
                            Ok(g) => g,
                            Err(_) => return,
                        };
                    }
                    guard.pop_back()
                };

                if let Some((asset_id, path, bucket, t, w, h, prefer_nv12)) = req {
                    if let Some(backend) = active_backend() {
                        let dec_req = VideoDecodeRequest::new(&path, w, h, DEFAULT_STREAM_FPS)
                            .with_start_time(t.max(0.0))
                            .with_fit(MediaFit::Fill)
                            .with_prefer_nv12(prefer_nv12);
                        if let Ok(mut stream) = backend.open_decode_stream(&dec_req) {
                            let frame = stream.next_frame().or_else(|| {
                                if t > 0.0 {
                                    stream.seek(0.0).ok()?;
                                    stream.next_frame()
                                } else {
                                    None
                                }
                            });
                            if let Some(f) = frame {
                                if let Ok(mut c) = cache.lock() {
                                    c.insert(asset_id, bucket, w, h, prefer_nv12, f);
                                }
                                scrub_gen.fetch_add(1, Ordering::Relaxed);
                            }
                        }
                    }
                    if let Ok(mut fl) = in_flight.lock() {
                        fl.retain(|k| *k != (asset_id, bucket, w, h, prefer_nv12));
                    }
                }
            });
        }
    }

    pub fn pause_streams(&mut self) {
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

    pub fn stop_streams(&mut self) {
        for (_, slot) in self.streams.drain() {
            slot.stop.store(true, Ordering::Relaxed);
            slot.paused.store(false, Ordering::Relaxed);
            slot.pause_cv.1.notify_all();
        }
    }

    pub fn clear(&mut self) {
        self.stop_streams();
        self.export_streams.clear();
        if let Ok(mut c) = self.cache.lock() {
            c.clear();
        }
        if let Ok(mut fl) = self.in_flight.lock() {
            fl.clear();
        }
        let (lock, _) = &*self.scrub_queue;
        if let Ok(mut q) = lock.lock() {
            q.clear();
        }
    }

    pub fn remove(&mut self, asset_id: Uuid) {
        self.streams.retain(|(aid, _), slot| {
            if *aid == asset_id {
                slot.stop.store(true, Ordering::Relaxed);
                slot.paused.store(false, Ordering::Relaxed);
                slot.pause_cv.1.notify_all();
                false
            } else {
                true
            }
        });
    }

    #[allow(clippy::too_many_arguments)]
    fn sync_playback_stream(
        &mut self,
        asset_id: Uuid,
        path: &Path,
        t: f64,
        bucket: i64,
        w: u32,
        h: u32,
        prefer_nv12: bool,
    ) {
        let key = (asset_id, prefer_nv12);
        let keep_existing = if let Some(slot) = self.streams.get_mut(&key) {
            let same_spec = slot.path == path
                && slot.width == w
                && slot.height == h
                && slot.prefer_nv12 == prefer_nv12;
            if same_spec {
                slot.target_bucket.store(bucket, Ordering::Relaxed);
                let cur = slot.last_bucket.load(Ordering::Relaxed);
                let diff = cur - bucket;
                let in_window = if slot.paused.load(Ordering::Relaxed) {
                    diff.abs() <= 45
                } else {
                    (-60..=120).contains(&diff)
                };
                if in_window {
                    slot.paused.store(false, Ordering::Relaxed);
                    slot.paused_since = None;
                    slot.pause_cv.1.notify_all();
                    true
                } else {
                    false
                }
            } else {
                false
            }
        } else {
            false
        };

        if keep_existing {
            return;
        }

        if let Some(old) = self.streams.remove(&key) {
            old.stop.store(true, Ordering::Relaxed);
            old.paused.store(false, Ordering::Relaxed);
            old.pause_cv.1.notify_all();
        }

        let stop = Arc::new(AtomicBool::new(false));
        let paused = Arc::new(AtomicBool::new(false));
        let pause_cv = Arc::new((Mutex::new(()), Condvar::new()));
        let last_bucket = Arc::new(AtomicI64::new(bucket));
        let target_bucket = Arc::new(AtomicI64::new(bucket));

        self.streams.insert(
            key,
            BackgroundStreamSlot {
                path: path.to_path_buf(),
                width: w,
                height: h,
                prefer_nv12,
                stop: Arc::clone(&stop),
                paused: Arc::clone(&paused),
                pause_cv: Arc::clone(&pause_cv),
                last_bucket: Arc::clone(&last_bucket),
                target_bucket: Arc::clone(&target_bucket),
                paused_since: None,
            },
        );

        let cache = Arc::clone(&self.cache);
        let path_owned = path.to_path_buf();
        std::thread::spawn(move || {
            let Some(backend) = active_backend() else {
                return;
            };
            let req = VideoDecodeRequest::new(&path_owned, w, h, DEFAULT_STREAM_FPS)
                .with_start_time(t.max(0.0))
                .with_fit(MediaFit::Fill)
                .with_prefer_nv12(prefer_nv12);
            let Ok(mut stream) = backend.open_decode_stream(&req) else {
                return;
            };

            let mut frame_idx: i64 = 0;
            let readahead_frames: i64 = 36;
            let mut sent_any = false;

            while !stop.load(Ordering::Relaxed) {
                if paused.load(Ordering::Relaxed) {
                    let (ref lock, ref cv) = *pause_cv;
                    let Ok(mut g) = lock.lock() else { break };
                    while paused.load(Ordering::Relaxed) && !stop.load(Ordering::Relaxed) {
                        g = match cv.wait_timeout(g, Duration::from_millis(80)) {
                            Ok((guard, _)) => guard,
                            Err(_) => return,
                        };
                    }
                    drop(g);
                    if stop.load(Ordering::Relaxed) {
                        break;
                    }
                }

                let Some(decoded) = stream.next_frame() else {
                    break;
                };
                let out_bucket = if decoded.pts_secs.is_finite() && decoded.pts_secs >= 0.0 {
                    (decoded.pts_secs * DEFAULT_STREAM_FPS as f64).round() as i64
                } else {
                    bucket + frame_idx
                };
                last_bucket.store(out_bucket, Ordering::Relaxed);
                frame_idx += 1;

                let tgt = target_bucket.load(Ordering::Relaxed);
                if out_bucket < tgt - 2 && sent_any {
                    continue;
                }

                if let Ok(mut c) = cache.lock() {
                    c.insert(asset_id, out_bucket, w, h, prefer_nv12, decoded);
                }
                sent_any = true;

                while !stop.load(Ordering::Relaxed) && !paused.load(Ordering::Relaxed) {
                    let cur_tgt = target_bucket.load(Ordering::Relaxed);
                    if out_bucket < cur_tgt + readahead_frames {
                        break;
                    }
                    std::thread::sleep(Duration::from_millis(4));
                }
            }
        });
    }

    #[allow(clippy::too_many_arguments)]
    fn enqueue_scrub(
        &mut self,
        asset_id: Uuid,
        path: &Path,
        bucket: i64,
        t: f64,
        w: u32,
        h: u32,
        prefer_nv12: bool,
    ) {
        self.ensure_scrub_workers();
        let key = (asset_id, bucket, w, h, prefer_nv12);
        let already = self
            .in_flight
            .lock()
            .map(|fl| fl.contains(&key))
            .unwrap_or(false);
        if already {
            return;
        }
        if let Ok(mut fl) = self.in_flight.lock() {
            if fl.len() >= 12 {
                fl.remove(0);
            }
            fl.push(key);
        }
        let (lock, cvar) = &*self.scrub_queue;
        if let Ok(mut q) = lock.lock() {
            while q.len() >= 6 {
                if let Some((daid, _, db, _, dw, dh, dnv)) = q.pop_front() {
                    if let Ok(mut fl) = self.in_flight.lock() {
                        fl.retain(|k| *k != (daid, db, dw, dh, dnv));
                    }
                }
            }
            q.push_back((asset_id, path.to_path_buf(), bucket, t, w, h, prefer_nv12));
            cvar.notify_one();
        }
    }

    /// Pengambilan frame non-blocking (gaya `PreviewWorker` egui):
    /// - Cek cache LRU 320-frame secara instan (`0ms`).
    /// - Saat `is_playing == true`, nyalakan/sinkronkan thread read-ahead di latar belakang.
    /// - Saat cache belum berisi frame exact, langsung kembalikan frame terdekat tanpa memblokir render.
    #[allow(clippy::too_many_arguments)]
    pub fn sample_frame_nonblocking(
        &mut self,
        asset_id: Uuid,
        path: &Path,
        time_secs: f64,
        width: u32,
        height: u32,
        prefer_nv12: bool,
        is_playing: bool,
    ) -> Option<DecodedVideoFrame> {
        self.sample_frame_nonblocking_ex(
            asset_id,
            path,
            time_secs,
            width,
            height,
            prefer_nv12,
            is_playing,
        )
        .map(|(frame, _)| frame)
    }

    /// Sama seperti `sample_frame_nonblocking`, namun turut mengembalikan `is_exact` agar
    /// pemanggil tidak menyimpan frame fallback (`near_hit`) ke cache lokal untuk `bucket` target.
    #[allow(clippy::too_many_arguments)]
    pub fn sample_frame_nonblocking_ex(
        &mut self,
        asset_id: Uuid,
        path: &Path,
        time_secs: f64,
        width: u32,
        height: u32,
        prefer_nv12: bool,
        is_playing: bool,
    ) -> Option<(DecodedVideoFrame, bool)> {
        let _ = active_backend()?;
        let (target_w, target_h) = if prefer_nv12 {
            ((width & !3).max(4), (height & !1).max(2))
        } else {
            (width.max(2), height.max(2))
        };
        let t = time_secs.max(0.0);
        let bucket = (t * DEFAULT_STREAM_FPS as f64).round() as i64;

        if is_playing {
            self.sync_playback_stream(asset_id, path, t, bucket, target_w, target_h, prefer_nv12);
        }

        let (exact_hit, near_hit) = if let Ok(mut c) = self.cache.lock() {
            if let Some(hit) = c.get(asset_id, bucket, target_w, target_h, prefer_nv12) {
                (Some(hit), None)
            } else if is_playing {
                if let Some(adj) = c.get_nearest(asset_id, bucket, target_w, target_h, prefer_nv12, 1) {
                    (Some(adj), None)
                } else {
                    let near = c.get_nearest(
                        asset_id,
                        bucket,
                        target_w,
                        target_h,
                        prefer_nv12,
                        PLAYBACK_STALE_BUCKETS,
                    );
                    (None, near)
                }
            } else {
                let near = c.get_nearest(
                    asset_id,
                    bucket,
                    target_w,
                    target_h,
                    prefer_nv12,
                    PLAYBACK_STALE_BUCKETS,
                );
                (None, near)
            }
        } else {
            (None, None)
        };

        if let Some(hit) = exact_hit {
            return Some((hit, true));
        }
        if let Some(near) = near_hit {
            if !is_playing {
                self.enqueue_scrub(asset_id, path, bucket, t, target_w, target_h, prefer_nv12);
            }
            return Some((near, false));
        }

        // Cold start pertama (belum ada frame sama sekali di cache):
        if !is_playing {
            // Decode 1 frame awal secara langsung agar video baru diimpor langsung tampil di viewport
            let backend = active_backend()?;
            let req = VideoDecodeRequest::new(path, target_w, target_h, DEFAULT_STREAM_FPS)
                .with_start_time(t)
                .with_fit(MediaFit::Fill)
                .with_prefer_nv12(prefer_nv12);
            if let Ok(mut stream) = backend.open_decode_stream(&req) {
                let frame = stream.next_frame().or_else(|| {
                    if t > 0.0 {
                        stream.seek(0.0).ok()?;
                        stream.next_frame()
                    } else {
                        None
                    }
                });
                if let Some(f) = frame {
                    if let Ok(mut c) = self.cache.lock() {
                        c.insert(asset_id, bucket, target_w, target_h, prefer_nv12, f.clone());
                    }
                    return Some((f, true));
                }
            }
        }
        None
    }

    /// Pengambilan frame sinkron persisten khusus ekspor (resolusi penuh, akurat per frame, tanpa stale fallback).
    pub fn sample_frame_exact(
        &mut self,
        asset_id: Uuid,
        path: &Path,
        time_secs: f64,
        width: u32,
        height: u32,
        prefer_nv12: bool,
    ) -> Option<DecodedVideoFrame> {
        let backend = active_backend()?;
        let (target_w, target_h) = if prefer_nv12 {
            ((width & !3).max(4), (height & !1).max(2))
        } else {
            (width.max(2), height.max(2))
        };
        let t = time_secs.max(0.0);
        let key = (asset_id, prefer_nv12);

        let needs_open = match self.export_streams.get(&key) {
            Some(slot) => {
                slot.path != path
                    || slot.width != target_w
                    || slot.height != target_h
                    || slot.prefer_nv12 != prefer_nv12
            }
            None => true,
        };

        if needs_open {
            let req = VideoDecodeRequest::new(path, target_w, target_h, DEFAULT_STREAM_FPS)
                .with_start_time(t)
                .with_fit(MediaFit::Fill)
                .with_prefer_nv12(prefer_nv12);
            let mut stream = backend.open_decode_stream(&req).ok()?;
            let first = stream.next_frame().or_else(|| {
                if t > 0.0 {
                    stream.seek(0.0).ok()?;
                    stream.next_frame()
                } else {
                    None
                }
            })?;
            let slot = SyncExportSlot::spawn(
                path.to_path_buf(),
                target_w,
                target_h,
                prefer_nv12,
                stream,
                first.clone(),
            );
            self.export_streams.insert(key, slot);
            return Some(first);
        }

        let slot = self.export_streams.get_mut(&key)?;
        if let Some(ref cached) = slot.last_frame {
            if (t - slot.last_pts).abs() <= 0.004 || (slot.eof && t >= slot.last_pts) {
                return Some(cached.clone());
            }
        }

        if t + 0.04 < slot.last_pts || t > slot.last_pts + 1.5 {
            slot.last_frame = None;
            slot.last_pts = t;
            if let Some(frame) = slot.seek_and_next(t) {
                slot.last_pts = frame.pts_secs;
                slot.last_frame = Some(frame.clone());
                return Some(frame);
            }
            return slot.last_frame.clone();
        }

        let mut latest = slot.last_frame.clone();
        for _ in 0..64 {
            match slot.recv_next() {
                Some(frame) => {
                    let pts = frame.pts_secs;
                    slot.last_pts = pts;
                    slot.last_frame = Some(frame.clone());
                    latest = Some(frame);
                    if pts + 0.004 >= t {
                        break;
                    }
                }
                None => break,
            }
        }
        latest
    }

    /// Wrapper kompatibilitas untuk pemanggil sinkron/default.
    pub fn sample_frame(
        &mut self,
        asset_id: Uuid,
        path: &Path,
        time_secs: f64,
        width: u32,
        height: u32,
        prefer_nv12: bool,
    ) -> Option<DecodedVideoFrame> {
        self.sample_frame_nonblocking(asset_id, path, time_secs, width, height, prefer_nv12, false)
    }
}
