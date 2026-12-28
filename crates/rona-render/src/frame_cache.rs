//! Hybrid Tier-2 Compressed RAM + Tier-3 Disk Cache for long-duration After Effects-style
//! playback caching on native desktop targets (non-blocking background worker).

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::{mpsc, Arc, Mutex};

const MAX_COMPRESSED_RAM_BYTES: usize = 512 * 1024 * 1024; // 512 MB compressed RAM (~3,000-5,000 720p frames)
const MAX_DISK_CACHE_BYTES: usize = 4 * 1024 * 1024 * 1024; // 4 GB SSD spill cache

struct CompressedEntry {
    bytes: Vec<u8>,
    last_used: u64,
}

struct DiskEntry {
    path: PathBuf,
    byte_size: usize,
    last_used: u64,
}

struct CacheState {
    revision: u64,
    width: u32,
    height: u32,
    ram_entries: BTreeMap<u64, CompressedEntry>,
    ram_bytes: usize,
    disk_entries: BTreeMap<u64, DiskEntry>,
    disk_bytes: usize,
    use_counter: u64,
    cache_dir: PathBuf,
}

impl CacheState {
    fn new(cache_dir: PathBuf) -> Self {
        Self {
            revision: 0,
            width: 0,
            height: 0,
            ram_entries: BTreeMap::new(),
            ram_bytes: 0,
            disk_entries: BTreeMap::new(),
            disk_bytes: 0,
            use_counter: 0,
            cache_dir,
        }
    }

    fn clear_all(&mut self) {
        self.ram_entries.clear();
        self.ram_bytes = 0;
        for (_, entry) in std::mem::take(&mut self.disk_entries) {
            let _ = std::fs::remove_file(&entry.path);
        }
        self.disk_bytes = 0;
    }

    fn ensure_key(&mut self, revision: u64, width: u32, height: u32) {
        if self.revision != revision || self.width != width || self.height != height {
            self.clear_all();
            self.revision = revision;
            self.width = width;
            self.height = height;
        }
    }

    fn insert_compressed(&mut self, frame_idx: u64, revision: u64, width: u32, height: u32, bytes: Vec<u8>) {
        if self.revision != revision || self.width != width || self.height != height {
            return;
        }
        self.use_counter = self.use_counter.wrapping_add(1);
        let touch = self.use_counter;
        let byte_len = bytes.len();

        if let Some(old_disk) = self.disk_entries.remove(&frame_idx) {
            self.disk_bytes = self.disk_bytes.saturating_sub(old_disk.byte_size);
            let _ = std::fs::remove_file(&old_disk.path);
        }
        if let Some(prev) = self.ram_entries.insert(
            frame_idx,
            CompressedEntry {
                bytes,
                last_used: touch,
            },
        ) {
            self.ram_bytes = self.ram_bytes.saturating_sub(prev.bytes.len());
        }
        self.ram_bytes = self.ram_bytes.saturating_add(byte_len);

        // Spill oldest LRU frames from Tier-2 Compressed RAM -> Tier-3 SSD Disk Cache
        while self.ram_bytes > MAX_COMPRESSED_RAM_BYTES && self.ram_entries.len() > 1 {
            let oldest = self
                .ram_entries
                .iter()
                .filter(|(&k, _)| k != frame_idx)
                .min_by_key(|(_, v)| v.last_used)
                .map(|(&k, _)| k);
            let Some(k) = oldest else { break };
            if let Some(evicted) = self.ram_entries.remove(&k) {
                self.ram_bytes = self.ram_bytes.saturating_sub(evicted.bytes.len());
                self.spill_to_disk(k, evicted.bytes, evicted.last_used);
            }
        }
    }

    fn spill_to_disk(&mut self, frame_idx: u64, bytes: Vec<u8>, last_used: u64) {
        if std::fs::create_dir_all(&self.cache_dir).is_err() {
            return;
        }
        let path = self
            .cache_dir
            .join(format!("r{}_f{}.jpg", self.revision, frame_idx));
        let len = bytes.len();
        if std::fs::write(&path, &bytes).is_ok() {
            if let Some(prev) = self.disk_entries.insert(
                frame_idx,
                DiskEntry {
                    path,
                    byte_size: len,
                    last_used,
                },
            ) {
                self.disk_bytes = self.disk_bytes.saturating_sub(prev.byte_size);
            }
            self.disk_bytes = self.disk_bytes.saturating_add(len);
            while self.disk_bytes > MAX_DISK_CACHE_BYTES && self.disk_entries.len() > 1 {
                let oldest = self
                    .disk_entries
                    .iter()
                    .filter(|(&k, _)| k != frame_idx)
                    .min_by_key(|(_, v)| v.last_used)
                    .map(|(&k, _)| k);
                let Some(k) = oldest else { break };
                if let Some(removed) = self.disk_entries.remove(&k) {
                    self.disk_bytes = self.disk_bytes.saturating_sub(removed.byte_size);
                    let _ = std::fs::remove_file(&removed.path);
                }
            }
        }
    }
}

struct CompressJob {
    frame_idx: u64,
    revision: u64,
    width: u32,
    height: u32,
    rgba: Vec<u8>,
}

/// Non-blocking Hybrid Tier-2 (Compressed RAM) + Tier-3 (Disk SSD) frame cache.
pub struct HybridFrameCache {
    state: Arc<Mutex<CacheState>>,
    tx: mpsc::SyncSender<CompressJob>,
    cache_dir: PathBuf,
}

impl HybridFrameCache {
    pub fn new() -> Self {
        let root_dir = std::env::var_os("LOCALAPPDATA")
            .map(PathBuf::from)
            .unwrap_or_else(std::env::temp_dir)
            .join("EvetryStudio")
            .join("frame_cache");
        let cur_pid_name = format!("pid_{}", std::process::id());
        // Bersihkan folder cache yatim dari sesi lama / crash agar tidak menumpuk di SSD.
        if let Ok(entries) = std::fs::read_dir(&root_dir) {
            for entry in entries.flatten() {
                let name = entry.file_name();
                let name_str = name.to_string_lossy();
                if name_str.starts_with("pid_") && name_str != cur_pid_name {
                    let _ = std::fs::remove_dir_all(entry.path());
                }
            }
        }
        let base_dir = root_dir.join(cur_pid_name);
        let state = Arc::new(Mutex::new(CacheState::new(base_dir.clone())));
        let worker_state = Arc::clone(&state);
        let (tx, rx) = mpsc::sync_channel::<CompressJob>(4);

        let _ = std::thread::Builder::new()
            .name("rona-frame-cache-worker".to_string())
            .spawn(move || {
                while let Ok(job) = rx.recv() {
                    if let Some(jpeg_bytes) = encode_rgba_to_jpeg(job.width, job.height, &job.rgba) {
                        if let Ok(mut st) = worker_state.lock() {
                            st.insert_compressed(
                                job.frame_idx,
                                job.revision,
                                job.width,
                                job.height,
                                jpeg_bytes,
                            );
                        }
                    }
                }
            });

        Self {
            state,
            tx,
            cache_dir: base_dir,
        }
    }

    pub fn clear(&self) {
        if let Ok(mut st) = self.state.lock() {
            st.clear_all();
        }
    }

    pub fn sync_key(&self, revision: u64, width: u32, height: u32) {
        if let Ok(mut st) = self.state.lock() {
            st.ensure_key(revision, width, height);
        }
    }

    /// Enqueues an RGBA8 frame for background JPEG compression without ever blocking playback.
    pub fn enqueue_frame(
        &self,
        frame_idx: u64,
        revision: u64,
        width: u32,
        height: u32,
        rgba: Vec<u8>,
    ) {
        if let Ok(mut st) = self.state.lock() {
            st.ensure_key(revision, width, height);
            if st.ram_entries.contains_key(&frame_idx) || st.disk_entries.contains_key(&frame_idx) {
                return;
            }
        }
        let _ = self.tx.try_send(CompressJob {
            frame_idx,
            revision,
            width,
            height,
            rgba,
        });
    }

    /// Attempts to decode a cached frame from Tier-2 Compressed RAM or Tier-3 SSD Disk Cache.
    pub fn try_decode_frame(
        &self,
        frame_idx: u64,
        revision: u64,
        width: u32,
        height: u32,
    ) -> Option<Vec<u8>> {
        let compressed: Option<Vec<u8>> = {
            let mut st = self.state.lock().ok()?;
            if st.revision != revision || st.width != width || st.height != height {
                return None;
            }
            st.use_counter = st.use_counter.wrapping_add(1);
            let touch = st.use_counter;
            if let Some(entry) = st.ram_entries.get_mut(&frame_idx) {
                entry.last_used = touch;
                Some(entry.bytes.clone())
            } else if let Some(disk_entry) = st.disk_entries.get_mut(&frame_idx) {
                disk_entry.last_used = touch;
                let path = disk_entry.path.clone();
                drop(st);
                std::fs::read(&path).ok()
            } else {
                None
            }
        };
        let bytes = compressed?;
        decode_jpeg_to_rgba(&bytes, width, height)
    }

    pub fn ram_ranges(&self, fps: u32, revision: u64) -> Vec<[f64; 2]> {
        let Ok(st) = self.state.lock() else {
            return Vec::new();
        };
        if st.revision != revision || st.ram_entries.is_empty() {
            return Vec::new();
        }
        coalesce_frame_indices(st.ram_entries.keys().copied(), fps)
    }

    pub fn disk_ranges(&self, fps: u32, revision: u64) -> Vec<[f64; 2]> {
        let Ok(st) = self.state.lock() else {
            return Vec::new();
        };
        if st.revision != revision || st.disk_entries.is_empty() {
            return Vec::new();
        }
        coalesce_frame_indices(st.disk_entries.keys().copied(), fps)
    }
}

impl Default for HybridFrameCache {
    fn default() -> Self {
        Self::new()
    }
}

impl Drop for HybridFrameCache {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.cache_dir);
    }
}

/// Coalesces sorted frame indices into contiguous `[start_sec, end_sec]` intervals.
pub fn coalesce_frame_indices<I: Iterator<Item = u64>>(indices: I, fps: u32) -> Vec<[f64; 2]> {
    let fps_f = fps.max(1) as f64;
    let mut ranges: Vec<[f64; 2]> = Vec::new();
    let mut run_start: Option<u64> = None;
    let mut run_end: u64 = 0;
    for idx in indices {
        match run_start {
            None => {
                run_start = Some(idx);
                run_end = idx;
            }
            Some(_) if idx <= run_end + 1 => {
                run_end = idx;
            }
            Some(start) => {
                ranges.push([start as f64 / fps_f, (run_end + 1) as f64 / fps_f]);
                run_start = Some(idx);
                run_end = idx;
            }
        }
    }
    if let Some(start) = run_start {
        ranges.push([start as f64 / fps_f, (run_end + 1) as f64 / fps_f]);
    }
    ranges
}

/// Merges two sets of `[start_sec, end_sec]` intervals into sorted, non-overlapping ranges.
pub fn merge_time_ranges(mut a: Vec<[f64; 2]>, mut b: Vec<[f64; 2]>) -> Vec<[f64; 2]> {
    a.append(&mut b);
    if a.is_empty() {
        return a;
    }
    a.sort_by(|x, y| x[0].total_cmp(&y[0]));
    let mut merged: Vec<[f64; 2]> = Vec::with_capacity(a.len());
    for seg in a {
        if let Some(last) = merged.last_mut() {
            if seg[0] <= last[1] + 0.002 {
                last[1] = last[1].max(seg[1]);
                continue;
            }
        }
        merged.push(seg);
    }
    merged
}

fn encode_rgba_to_jpeg(width: u32, height: u32, rgba: &[u8]) -> Option<Vec<u8>> {
    let expected = (width as usize).checked_mul(height as usize)?.checked_mul(4)?;
    if rgba.len() < expected {
        return None;
    }
    // Strip alpha channel cleanly into RGB8 for fast JPEG encoding (~80-180 KB per 720p frame)
    let mut rgb = Vec::with_capacity((width as usize) * (height as usize) * 3);
    for px in rgba[..expected].as_chunks::<4>().0 {
        rgb.push(px[0]);
        rgb.push(px[1]);
        rgb.push(px[2]);
    }
    let mut out = Vec::with_capacity(64 * 1024);
    let mut enc = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 88);
    enc.encode(&rgb, width, height, image::ExtendedColorType::Rgb8)
        .ok()?;
    Some(out)
}

fn decode_jpeg_to_rgba(bytes: &[u8], expected_w: u32, expected_h: u32) -> Option<Vec<u8>> {
    let img = image::load_from_memory_with_format(bytes, image::ImageFormat::Jpeg).ok()?;
    let rgba = img.to_rgba8();
    if rgba.width() != expected_w || rgba.height() != expected_h {
        return None;
    }
    Some(rgba.into_raw())
}
