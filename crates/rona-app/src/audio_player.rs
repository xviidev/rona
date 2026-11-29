use rona_media::RealMediaAsset;
use rona_reel::ReelWorkspace;
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use uuid::Uuid;

const SAMPLE_RATE: u32 = 44_100;
const CHANNELS: u16 = 2;
const CHUNK_FRAMES: usize = 1764; // 40ms @ 44100 Hz
const BUF_COUNT: usize = 3;
const PREBUFFER_LATENCY_SECS: f64 = (BUF_COUNT * CHUNK_FRAMES) as f64 / SAMPLE_RATE as f64;

const MAX_PCM_CACHE_ENTRIES: usize = 16;
const MAX_PCM_CACHE_BYTES: usize = 256 * 1024 * 1024; // 256 MB

#[derive(Default)]
struct PcmCache {
    entries: HashMap<Uuid, Arc<Vec<i16>>>,
    lru: VecDeque<Uuid>,
    total_bytes: usize,
}

impl PcmCache {
    fn get(&mut self, id: &Uuid) -> Option<Arc<Vec<i16>>> {
        let samples = self.entries.get(id).cloned()?;
        if let Some(pos) = self.lru.iter().position(|k| k == id) {
            self.lru.remove(pos);
        }
        self.lru.push_back(*id);
        Some(samples)
    }

    fn insert(&mut self, id: Uuid, samples: Arc<Vec<i16>>) {
        let new_bytes = samples.len() * std::mem::size_of::<i16>();
        if let Some(old) = self.entries.remove(&id) {
            self.total_bytes = self
                .total_bytes
                .saturating_sub(old.len() * std::mem::size_of::<i16>());
            if let Some(pos) = self.lru.iter().position(|k| *k == id) {
                self.lru.remove(pos);
            }
        }
        while !self.lru.is_empty()
            && (self.entries.len() >= MAX_PCM_CACHE_ENTRIES
                || self.total_bytes + new_bytes > MAX_PCM_CACHE_BYTES)
        {
            if let Some(evict_id) = self.lru.pop_front() {
                if let Some(evicted) = self.entries.remove(&evict_id) {
                    self.total_bytes = self
                        .total_bytes
                        .saturating_sub(evicted.len() * std::mem::size_of::<i16>());
                }
            }
        }
        self.total_bytes += new_bytes;
        self.entries.insert(id, samples);
        self.lru.push_back(id);
    }

    fn clear(&mut self) {
        self.entries.clear();
        self.lru.clear();
        self.total_bytes = 0;
    }
}

#[derive(Clone)]
struct AudioSegment {
    start_time: f64,
    end_time: f64,
    in_point: f64,
    speed: f64,
    volume: f32,
    fade_in: f64,
    fade_out: f64,
    pan: f32,
    reversed: bool,
    samples: Arc<Vec<i16>>, // interleaved stereo s16le @ 44100 Hz
}

struct SharedAudioState {
    is_playing: bool,
    play_time: f64,
    segments: Vec<AudioSegment>,
    reset_requested: bool,
}

pub struct AudioPreviewPlayer {
    state: Arc<Mutex<SharedAudioState>>,
    pcm_cache: Arc<Mutex<PcmCache>>,
    decoding: Arc<Mutex<HashSet<Uuid>>>,
    shutdown: Arc<AtomicBool>,
    worker: Option<std::thread::JoinHandle<()>>,
}

impl AudioPreviewPlayer {
    pub fn new() -> Self {
        let state = Arc::new(Mutex::new(SharedAudioState {
            is_playing: false,
            play_time: 0.0,
            segments: Vec::new(),
            reset_requested: false,
        }));
        let shutdown = Arc::new(AtomicBool::new(false));
        let st_clone = Arc::clone(&state);
        let sd_clone = Arc::clone(&shutdown);

        let worker = std::thread::spawn(move || {
            audio_thread_loop(st_clone, sd_clone);
        });

        Self {
            state,
            pcm_cache: Arc::new(Mutex::new(PcmCache::default())),
            decoding: Arc::new(Mutex::new(HashSet::new())),
            shutdown,
            worker: Some(worker),
        }
    }

    pub fn stop_all(&mut self) {
        if let Ok(mut st) = self.state.lock() {
            st.is_playing = false;
            st.reset_requested = true;
        }
    }

    pub fn clear_cache(&mut self) {
        self.stop_all();
        if let Ok(mut st) = self.state.lock() {
            st.segments.clear();
        }
        if let Ok(mut cache) = self.pcm_cache.lock() {
            cache.clear();
        }
    }

    pub fn sync(
        &mut self,
        is_playing: bool,
        current_time: f64,
        workspace: &ReelWorkspace,
        assets: &HashMap<Uuid, RealMediaAsset>,
    ) {
        if !is_playing {
            self.stop_all();
            return;
        }

        let mut segments = Vec::new();
        for track_idx in [1usize, 2usize] {
            if let Some(track) = workspace.track(track_idx) {
                for clip in &track.children {
                    let dur = rona_reel::clip_duration(clip);
                    let vol = rona_reel::clip_volume(clip);
                    if rona_reel::clip_muted(clip) || vol <= 0.01 || dur <= 0.01 {
                        continue;
                    }
                    let Some(aid) = rona_reel::clip_asset_id(clip) else {
                        continue;
                    };
                    let Some(asset) = assets.get(&aid) else {
                        continue;
                    };
                    if matches!(asset.kind, rona_core::AssetKind::Image) {
                        continue;
                    }

                    let cached = self
                        .pcm_cache
                        .lock()
                        .ok()
                        .and_then(|mut c| c.get(&aid));

                    if let Some(samples) = cached {
                        if !samples.is_empty() {
                            let (fade_in, fade_out, pan) = rona_reel::clip_audio_params(clip);
                            segments.push(AudioSegment {
                                start_time: clip.timing.start,
                                end_time: clip.timing.start + dur,
                                in_point: rona_reel::clip_in_point(clip).max(0.0),
                                speed: rona_reel::clip_speed(clip).max(0.1),
                                volume: vol,
                                fade_in: fade_in.max(0.0),
                                fade_out: fade_out.max(0.0),
                                pan: pan.clamp(-1.0, 1.0),
                                reversed: rona_reel::clip_reversed(clip),
                                samples,
                            });
                        }
                    } else {
                        self.ensure_decoded(aid, asset.source_path.clone());
                    }
                }
            }
        }

        if let Ok(mut st) = self.state.lock() {
            let was_playing = st.is_playing;
            // `st.play_time` is the mix write-ahead cursor, ahead of audible output by queued pre-buffers.
            let audible_time = (st.play_time - PREBUFFER_LATENCY_SECS).max(0.0);
            let drift = (audible_time - current_time).abs();
            st.segments = segments;
            if !was_playing || drift > 0.25 {
                st.play_time = current_time;
                st.reset_requested = true;
            }
            st.is_playing = true;
        }
    }

    fn ensure_decoded(&self, asset_id: Uuid, path: PathBuf) {
        let already = self
            .decoding
            .lock()
            .map(|mut d| !d.insert(asset_id))
            .unwrap_or(true);
        if already {
            return;
        }
        let cache = Arc::clone(&self.pcm_cache);
        let decoding = Arc::clone(&self.decoding);
        std::thread::spawn(move || {
            let samples = decode_pcm_44100_stereo(&path);
            if let Ok(mut c) = cache.lock() {
                c.insert(asset_id, Arc::new(samples));
            }
            if let Ok(mut d) = decoding.lock() {
                d.remove(&asset_id);
            }
        });
    }
}

impl Drop for AudioPreviewPlayer {
    fn drop(&mut self) {
        self.shutdown.store(true, Ordering::Relaxed);
        self.stop_all();
        if let Some(handle) = self.worker.take() {
            let _ = handle.join();
        }
    }
}

fn decode_pcm_44100_stereo(path: &Path) -> Vec<i16> {
    let mut cmd = std::process::Command::new("ffmpeg");
    cmd.arg("-v")
        .arg("error")
        .arg("-i")
        .arg(path)
        .arg("-vn")
        .arg("-f")
        .arg("s16le")
        .arg("-ac")
        .arg("2")
        .arg("-ar")
        .arg("44100")
        .arg("pipe:1")
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    let Ok(output) = cmd.output() else {
        return Vec::new();
    };
    if output.stdout.len() < 4 {
        return Vec::new();
    }
    output
        .stdout
        .chunks_exact(2)
        .map(|b| i16::from_le_bytes([b[0], b[1]]))
        .collect()
}

fn mix_chunk(state: &mut SharedAudioState, out: &mut [i16], frames: usize) {
    out.fill(0);
    if !state.is_playing {
        return;
    }
    let dt_per_frame = 1.0 / SAMPLE_RATE as f64;
    for f in 0..frames {
        let t = state.play_time + f as f64 * dt_per_frame;
        let mut acc_l = 0.0_f32;
        let mut acc_r = 0.0_f32;
        for seg in &state.segments {
            if t < seg.start_time || t >= seg.end_time {
                continue;
            }
            let local_t = t - seg.start_time;
            let rem_t = seg.end_time - t;
            let mut env = 1.0_f32;
            if seg.fade_in > 0.001 && local_t < seg.fade_in {
                env *= (local_t / seg.fade_in).clamp(0.0, 1.0) as f32;
            }
            if seg.fade_out > 0.001 && rem_t < seg.fade_out {
                env *= (rem_t / seg.fade_out).clamp(0.0, 1.0) as f32;
            }
            let p = seg.pan.clamp(-1.0, 1.0);
            let (pan_l, pan_r) = if p < 0.0 {
                (1.0_f32, (1.0 + p).clamp(0.0, 1.0).sqrt())
            } else if p > 0.0 {
                ((1.0 - p).clamp(0.0, 1.0).sqrt(), 1.0_f32)
            } else {
                (1.0_f32, 1.0_f32)
            };
            let src_t = if seg.reversed {
                seg.in_point + rem_t.max(0.0) * seg.speed
            } else {
                seg.in_point + local_t * seg.speed
            };
            let s_idx = (src_t * SAMPLE_RATE as f64) as usize * 2;
            if s_idx + 1 < seg.samples.len() {
                let gain = seg.volume * env;
                acc_l += seg.samples[s_idx] as f32 * gain * pan_l;
                acc_r += seg.samples[s_idx + 1] as f32 * gain * pan_r;
            }
        }
        out[f * 2] = acc_l.round().clamp(-32767.0, 32767.0) as i16;
        out[f * 2 + 1] = acc_r.round().clamp(-32767.0, 32767.0) as i16;
    }
    state.play_time += frames as f64 * dt_per_frame;
}

#[cfg(windows)]
fn audio_thread_loop(state: Arc<Mutex<SharedAudioState>>, shutdown: Arc<AtomicBool>) {
    use std::ffi::c_void;
    use std::ptr::null_mut;

    #[repr(C)]
    struct WaveFormatEx {
        w_format_tag: u16,
        n_channels: u16,
        n_samples_per_sec: u32,
        n_avg_bytes_per_sec: u32,
        n_block_align: u16,
        w_bits_per_sample: u16,
        cb_size: u16,
    }

    #[repr(C)]
    struct WaveHdr {
        lp_data: *mut u8,
        dw_buffer_length: u32,
        dw_bytes_recorded: u32,
        dw_user: usize,
        dw_flags: u32,
        dw_loops: u32,
        lp_next: *mut WaveHdr,
        reserved: usize,
    }

    const WAVE_FORMAT_PCM: u16 = 1;
    const WAVE_MAPPER: u32 = u32::MAX;
    const WHDR_DONE: u32 = 0x0000_0001;

    #[link(name = "winmm")]
    extern "system" {
        fn waveOutOpen(
            phwo: *mut *mut c_void,
            u_device_id: u32,
            pwfx: *const WaveFormatEx,
            dw_callback: usize,
            dw_instance: usize,
            fdw_open: u32,
        ) -> u32;
        fn waveOutPrepareHeader(hwo: *mut c_void, pwh: *mut WaveHdr, cbwh: u32) -> u32;
        fn waveOutUnprepareHeader(hwo: *mut c_void, pwh: *mut WaveHdr, cbwh: u32) -> u32;
        fn waveOutWrite(hwo: *mut c_void, pwh: *mut WaveHdr, cbwh: u32) -> u32;
        fn waveOutReset(hwo: *mut c_void) -> u32;
        fn waveOutClose(hwo: *mut c_void) -> u32;
    }

    let wfx = WaveFormatEx {
        w_format_tag: WAVE_FORMAT_PCM,
        n_channels: CHANNELS,
        n_samples_per_sec: SAMPLE_RATE,
        n_avg_bytes_per_sec: SAMPLE_RATE * CHANNELS as u32 * 2,
        n_block_align: CHANNELS * 2,
        w_bits_per_sample: 16,
        cb_size: 0,
    };

    let mut hwo: *mut c_void = null_mut();
    let res = unsafe { waveOutOpen(&mut hwo, WAVE_MAPPER, &wfx, 0, 0, 0) };
    if res != 0 || hwo.is_null() {
        return;
    }

    let mut bufs: Vec<Vec<i16>> = (0..BUF_COUNT)
        .map(|_| vec![0i16; CHUNK_FRAMES * 2])
        .collect();
    let mut hdrs: Vec<WaveHdr> = bufs
        .iter_mut()
        .map(|b| WaveHdr {
            lp_data: b.as_mut_ptr() as *mut u8,
            dw_buffer_length: (b.len() * 2) as u32,
            dw_bytes_recorded: 0,
            dw_user: 0,
            dw_flags: WHDR_DONE,
            dw_loops: 0,
            lp_next: null_mut(),
            reserved: 0,
        })
        .collect();

    let hdr_size = std::mem::size_of::<WaveHdr>() as u32;
    let mut was_playing = false;

    while !shutdown.load(Ordering::Relaxed) {
        let (is_playing, need_reset) = {
            let mut st = state.lock().unwrap();
            let r = st.reset_requested;
            st.reset_requested = false;
            (st.is_playing, r)
        };

        if need_reset || (was_playing && !is_playing) {
            unsafe {
                waveOutReset(hwo);
            }
            for h in &mut hdrs {
                h.dw_flags |= WHDR_DONE;
            }
        }
        was_playing = is_playing;

        if !is_playing {
            std::thread::sleep(Duration::from_millis(12));
            continue;
        }

        let mut submitted = false;
        for i in 0..BUF_COUNT {
            if (hdrs[i].dw_flags & WHDR_DONE) != 0 {
                unsafe {
                    waveOutUnprepareHeader(hwo, &mut hdrs[i], hdr_size);
                }
                {
                    let mut st = state.lock().unwrap();
                    mix_chunk(&mut st, &mut bufs[i], CHUNK_FRAMES);
                }
                hdrs[i].dw_flags = 0;
                unsafe {
                    if waveOutPrepareHeader(hwo, &mut hdrs[i], hdr_size) == 0 {
                        waveOutWrite(hwo, &mut hdrs[i], hdr_size);
                    }
                }
                submitted = true;
            }
        }

        if !submitted {
            std::thread::sleep(Duration::from_millis(8));
        }
    }

    unsafe {
        waveOutReset(hwo);
        for h in &mut hdrs {
            waveOutUnprepareHeader(hwo, h, hdr_size);
        }
        waveOutClose(hwo);
    }
}

#[cfg(not(windows))]
fn audio_thread_loop(_state: Arc<Mutex<SharedAudioState>>, _shutdown: Arc<AtomicBool>) {}
