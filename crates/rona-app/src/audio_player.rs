use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{FromSample, SampleFormat, SizedSample, StreamConfig, I24};
use rona_core::{AnimProp, AudioEq, Rona};
use rona_media::RealMediaAsset;
use rona_reel::ReelWorkspace;
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use symphonia::core::codecs::audio::AudioDecoderOptions;
use symphonia::core::codecs::CodecParameters;
use symphonia::core::errors::Error as SymphoniaError;
use symphonia::core::formats::probe::Hint;
use symphonia::core::formats::{FormatOptions, TrackType};
use symphonia::core::io::MediaSourceStream;
use symphonia::core::meta::MetadataOptions;
use uuid::Uuid;

const SAMPLE_RATE: u32 = 44_100;
const PREBUFFER_LATENCY_SECS: f64 = 0.02;

const MAX_PCM_CACHE_ENTRIES: usize = 16;
const MAX_PCM_CACHE_BYTES: usize = 256 * 1024 * 1024; // 256 MB

/// Filter Biquad stereo tunggal (Direct Form II Transposed, zero-allocation).
#[derive(Clone, Copy)]
struct StereoBiquad {
    b0: f32,
    b1: f32,
    b2: f32,
    a1: f32,
    a2: f32,
    z1_l: f32,
    z2_l: f32,
    z1_r: f32,
    z2_r: f32,
}

impl StereoBiquad {
    fn bypass() -> Self {
        Self {
            b0: 1.0,
            b1: 0.0,
            b2: 0.0,
            a1: 0.0,
            a2: 0.0,
            z1_l: 0.0,
            z2_l: 0.0,
            z1_r: 0.0,
            z2_r: 0.0,
        }
    }

    fn low_shelf(sample_rate: f32, freq: f32, gain_db: f32) -> Self {
        if gain_db.abs() < 0.05 {
            return Self::bypass();
        }
        let a = 10.0_f32.powf(gain_db / 40.0);
        let w0 = 2.0 * std::f32::consts::PI * (freq / sample_rate);
        let cos_w0 = w0.cos();
        let sin_w0 = w0.sin();
        let alpha = sin_w0 / 2.0 * 2.0_f32.sqrt();
        let two_sqrt_a_alpha = 2.0 * a.sqrt() * alpha;

        let b0 = a * ((a + 1.0) - (a - 1.0) * cos_w0 + two_sqrt_a_alpha);
        let b1 = 2.0 * a * ((a - 1.0) - (a + 1.0) * cos_w0);
        let b2 = a * ((a + 1.0) - (a - 1.0) * cos_w0 - two_sqrt_a_alpha);
        let a0 = (a + 1.0) + (a - 1.0) * cos_w0 + two_sqrt_a_alpha;
        let a1 = -2.0 * ((a - 1.0) + (a + 1.0) * cos_w0);
        let a2 = (a + 1.0) + (a - 1.0) * cos_w0 - two_sqrt_a_alpha;
        Self::normalized(b0, b1, b2, a0, a1, a2)
    }

    fn peaking(sample_rate: f32, freq: f32, q: f32, gain_db: f32) -> Self {
        if gain_db.abs() < 0.05 {
            return Self::bypass();
        }
        let a = 10.0_f32.powf(gain_db / 40.0);
        let w0 = 2.0 * std::f32::consts::PI * (freq / sample_rate);
        let cos_w0 = w0.cos();
        let sin_w0 = w0.sin();
        let alpha = sin_w0 / (2.0 * q.max(0.1));

        let b0 = 1.0 + alpha * a;
        let b1 = -2.0 * cos_w0;
        let b2 = 1.0 - alpha * a;
        let a0 = 1.0 + alpha / a;
        let a1 = -2.0 * cos_w0;
        let a2 = 1.0 - alpha / a;
        Self::normalized(b0, b1, b2, a0, a1, a2)
    }

    fn high_shelf(sample_rate: f32, freq: f32, gain_db: f32) -> Self {
        if gain_db.abs() < 0.05 {
            return Self::bypass();
        }
        let a = 10.0_f32.powf(gain_db / 40.0);
        let w0 = 2.0 * std::f32::consts::PI * (freq / sample_rate);
        let cos_w0 = w0.cos();
        let sin_w0 = w0.sin();
        let alpha = sin_w0 / 2.0 * 2.0_f32.sqrt();
        let two_sqrt_a_alpha = 2.0 * a.sqrt() * alpha;

        let b0 = a * ((a + 1.0) + (a - 1.0) * cos_w0 + two_sqrt_a_alpha);
        let b1 = -2.0 * a * ((a - 1.0) + (a + 1.0) * cos_w0);
        let b2 = a * ((a + 1.0) + (a - 1.0) * cos_w0 - two_sqrt_a_alpha);
        let a0 = (a + 1.0) - (a - 1.0) * cos_w0 + two_sqrt_a_alpha;
        let a1 = 2.0 * ((a - 1.0) - (a + 1.0) * cos_w0);
        let a2 = (a + 1.0) - (a - 1.0) * cos_w0 - two_sqrt_a_alpha;
        Self::normalized(b0, b1, b2, a0, a1, a2)
    }

    fn normalized(b0: f32, b1: f32, b2: f32, a0: f32, a1: f32, a2: f32) -> Self {
        let inv = 1.0 / a0.max(1e-6);
        Self {
            b0: b0 * inv,
            b1: b1 * inv,
            b2: b2 * inv,
            a1: a1 * inv,
            a2: a2 * inv,
            z1_l: 0.0,
            z2_l: 0.0,
            z1_r: 0.0,
            z2_r: 0.0,
        }
    }

    #[inline]
    fn process(&mut self, l: f32, r: f32) -> (f32, f32) {
        let out_l = self.b0 * l + self.z1_l;
        self.z1_l = self.b1 * l - self.a1 * out_l + self.z2_l;
        self.z2_l = self.b2 * l - self.a2 * out_l;

        let out_r = self.b0 * r + self.z1_r;
        self.z1_r = self.b1 * r - self.a1 * out_r + self.z2_r;
        self.z2_r = self.b2 * r - self.a2 * out_r;
        (out_l, out_r)
    }
}

/// 3-Band Stereo Equalizer (Low Shelf 120Hz, Mid Peak 1kHz, High Shelf 8kHz) + Gain dB.
#[derive(Clone, Copy)]
struct StereoEqFilter {
    gain_linear: f32,
    low: StereoBiquad,
    mid: StereoBiquad,
    high: StereoBiquad,
}

impl StereoEqFilter {
    fn from_eq(eq: AudioEq, sample_rate: f32) -> Option<Self> {
        if eq.is_neutral() {
            return None;
        }
        Some(Self {
            gain_linear: eq.gain_linear(),
            low: StereoBiquad::low_shelf(sample_rate, 120.0, eq.low_db.clamp(-18.0, 18.0)),
            mid: StereoBiquad::peaking(sample_rate, 1000.0, 1.0, eq.mid_db.clamp(-18.0, 18.0)),
            high: StereoBiquad::high_shelf(sample_rate, 8000.0, eq.high_db.clamp(-18.0, 18.0)),
        })
    }

    #[inline]
    fn process(&mut self, l: f32, r: f32) -> (f32, f32) {
        let (l, r) = self.low.process(l, r);
        let (l, r) = self.mid.process(l, r);
        let (l, r) = self.high.process(l, r);
        (l * self.gain_linear, r * self.gain_linear)
    }
}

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
    /// Pre-baked `(local_t, integrated_src_offset)` LUT untuk kurva Speed Ramp dinamis.
    speed_lut: Vec<(f64, f64)>,
    volume: f32,
    volume_keyframes: Vec<(f64, f32)>,
    fade_in: f64,
    fade_out: f64,
    pan: f32,
    pan_keyframes: Vec<(f64, f32)>,
    reversed: bool,
    loop_media: bool,
    eq_filter: Option<StereoEqFilter>,
    samples: Arc<Vec<i16>>, // interleaved stereo s16le @ 44100 Hz
}

struct SharedAudioState {
    is_playing: bool,
    play_time: f64,
    segments: Vec<AudioSegment>,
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

        let any_track_solo = workspace.root.children.iter().any(|t| t.timing.solo);
        let mut segments = Vec::new();
        for track in &workspace.root.children {
            if !track.timing.visible || track.timing.muted {
                continue;
            }
            if any_track_solo && !track.timing.solo {
                continue;
            }
            let any_clip_solo = track.children.iter().any(|c| c.timing.solo);
            for clip in &track.children {
                if any_clip_solo && !clip.timing.solo {
                    continue;
                }
                self.collect_clip_segments(
                    clip,
                    0.0,
                    track.style.audio_eq,
                    assets,
                    &mut segments,
                );
            }
        }

        if let Ok(mut st) = self.state.lock() {
            let was_playing = st.is_playing;
            let audible_time = (st.play_time - PREBUFFER_LATENCY_SECS).max(0.0);
            let drift = (audible_time - current_time).abs();
            st.segments = segments;
            if !was_playing || drift > 0.045 {
                st.play_time = current_time;
            }
            st.is_playing = true;
        }
    }

    fn collect_clip_segments(
        &self,
        clip: &Rona,
        time_offset: f64,
        parent_eq: AudioEq,
        assets: &HashMap<Uuid, RealMediaAsset>,
        segments: &mut Vec<AudioSegment>,
    ) {
        if !clip.timing.visible || clip.timing.muted {
            return;
        }
        let combined_eq = parent_eq.combine(clip.style.audio_eq);

        // Telusuri Compound Clip (`RonaKind::Group`) secara rekursif agar audio anak tetap terdengar
        if rona_reel::is_compound_clip(clip) {
            let comp_start = time_offset + clip.timing.start.max(0.0);
            for child in &clip.children {
                self.collect_clip_segments(child, comp_start, combined_eq, assets, segments);
            }
            return;
        }

        let dur = rona_reel::clip_duration(clip);
        let vol = rona_reel::clip_volume(clip);
        let mut vol_kfs: Vec<(f64, f32)> = clip
            .anim
            .keyframes
            .iter()
            .filter_map(|kf| {
                kf.get_f32(&AnimProp::Volume)
                    .map(|v| (kf.resolved_time(dur).clamp(0.0, dur.max(0.0)), v.clamp(0.0, 2.0)))
            })
            .collect();
        vol_kfs.sort_by(|x, y| x.0.total_cmp(&y.0));
        if rona_reel::clip_muted(clip) || (vol <= 0.01 && vol_kfs.is_empty()) || dur <= 0.01 {
            return;
        }

        let Some(aid) = rona_reel::clip_asset_id(clip) else {
            return;
        };
        let Some(asset) = assets.get(&aid) else {
            return;
        };
        if matches!(asset.kind, rona_core::AssetKind::Image) {
            return;
        }

        let cached = self
            .pcm_cache
            .lock()
            .ok()
            .and_then(|mut c| c.get(&aid));

        if let Some(samples) = cached {
            if !samples.is_empty() {
                let (fade_in, fade_out, pan) = rona_reel::clip_audio_params(clip);
                let mut pan_kfs: Vec<(f64, f32)> = clip
                    .anim
                    .keyframes
                    .iter()
                    .filter_map(|kf| {
                        kf.get_f32(&AnimProp::Pan)
                            .map(|v| (kf.resolved_time(dur).clamp(0.0, dur.max(0.0)), v.clamp(-1.0, 1.0)))
                    })
                    .collect();
                pan_kfs.sort_by(|x, y| x.0.total_cmp(&y.0));

                let base_speed = rona_reel::clip_speed(clip).max(0.1);
                let speed_lut = if rona_core::has_speed_ramp(&clip.anim) {
                    bake_speed_ramp_lut(&clip.anim, dur, base_speed)
                } else {
                    Vec::new()
                };

                let loop_media = match &clip.body {
                    rona_core::RonaBody::Audio { loop_media, .. }
                    | rona_core::RonaBody::Video { loop_media, .. } => *loop_media,
                    _ => false,
                };
                let abs_start = (time_offset + clip.timing.start).max(0.0);
                segments.push(AudioSegment {
                    start_time: abs_start,
                    end_time: abs_start + dur,
                    in_point: rona_reel::clip_in_point(clip).max(0.0),
                    speed: base_speed,
                    speed_lut,
                    volume: vol,
                    volume_keyframes: vol_kfs,
                    fade_in: fade_in.max(0.0),
                    fade_out: fade_out.max(0.0),
                    pan: pan.clamp(-1.0, 1.0),
                    pan_keyframes: pan_kfs,
                    reversed: rona_reel::clip_reversed(clip),
                    loop_media,
                    eq_filter: StereoEqFilter::from_eq(combined_eq, SAMPLE_RATE as f32),
                    samples,
                });
            }
        } else {
            self.ensure_decoded(aid, asset.source_path.clone());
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

/// Membentuk tabel integral `(local_t, src_offset)` 65 titik agar audio thread
/// dapat mengevaluasi posisi sampel Speed Ramp dalam O(log N) tanpa alokasi.
fn bake_speed_ramp_lut(
    anim: &rona_core::RonaAnimation,
    dur: f64,
    base_speed: f64,
) -> Vec<(f64, f64)> {
    const STEPS: usize = 64;
    let mut lut = Vec::with_capacity(STEPS + 1);
    let safe_dur = dur.max(0.01);
    for i in 0..=STEPS {
        let lt = (i as f64 / STEPS as f64) * safe_dur;
        let offset = rona_core::integrate_speed_curve(anim, lt, base_speed);
        lut.push((lt, offset));
    }
    lut
}

fn sample_speed_lut(lut: &[(f64, f64)], local_t: f64) -> f64 {
    if lut.is_empty() {
        return local_t;
    }
    if local_t <= lut[0].0 {
        return lut[0].1;
    }
    if let Some(last) = lut.last() {
        if local_t >= last.0 {
            return last.1;
        }
    }
    let idx = lut.partition_point(|(t, _)| *t < local_t);
    let i0 = idx.saturating_sub(1);
    let i1 = idx.min(lut.len() - 1);
    if i0 == i1 {
        return lut[i0].1;
    }
    let (t0, s0) = lut[i0];
    let (t1, s1) = lut[i1];
    let frac = ((local_t - t0) / (t1 - t0).max(1e-9)).clamp(0.0, 1.0);
    s0 + (s1 - s0) * frac
}

fn eval_keyframed_f32(kfs: &[(f64, f32)], local_t: f64, fallback: f32) -> f32 {
    if kfs.is_empty() {
        fallback
    } else if kfs.len() == 1 || local_t <= kfs[0].0 {
        kfs[0].1
    } else if let Some(last) = kfs.last().filter(|(kt, _)| local_t >= *kt) {
        last.1
    } else {
        for w in kfs.windows(2) {
            if local_t >= w[0].0 && local_t <= w[1].0 {
                let frac = ((local_t - w[0].0) / (w[1].0 - w[0].0).max(1e-6)) as f32;
                return w[0].1 + (w[1].1 - w[0].1) * frac;
            }
        }
        fallback
    }
}

fn decode_pcm_44100_stereo(path: &Path) -> Vec<i16> {
    if let Some(samples) = decode_with_symphonia(path) {
        if !samples.is_empty() {
            return samples;
        }
    }
    decode_with_ffmpeg_fallback(path)
}

fn decode_with_symphonia(path: &Path) -> Option<Vec<i16>> {
    let file = std::fs::File::open(path).ok()?;
    let mss = MediaSourceStream::new(Box::new(file), Default::default());

    let mut hint = Hint::new();
    if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
        hint.with_extension(ext);
    }

    let mut format = symphonia::default::get_probe()
        .probe(
            &hint,
            mss,
            FormatOptions::default(),
            MetadataOptions::default(),
        )
        .ok()?;

    let track = format.default_track(TrackType::Audio)?;
    let track_id = track.id;
    let Some(CodecParameters::Audio(audio_params)) = &track.codec_params else {
        return None;
    };

    let mut decoder = symphonia::default::get_codecs()
        .make_audio_decoder(audio_params, &AudioDecoderOptions::default())
        .ok()?;

    let mut stereo_src: Vec<i16> = Vec::new();
    let mut raw_buf: Vec<i16> = Vec::new();
    let mut src_sample_rate: Option<u32> = None;

    while let Ok(Some(packet)) = format.next_packet() {
        if packet.track_id != track_id {
            continue;
        }
        match decoder.decode(&packet) {
            Ok(decoded) => {
                let channels = decoded.spec().channels().count();
                let rate = decoded.spec().rate();
                if channels == 0 || decoded.is_empty() {
                    continue;
                }
                if src_sample_rate.is_none() {
                    src_sample_rate = Some(rate);
                }

                raw_buf.clear();
                decoded.copy_to_vec_interleaved(&mut raw_buf);

                if channels == 1 {
                    stereo_src.reserve(raw_buf.len() * 2);
                    for &s in &raw_buf {
                        stereo_src.push(s);
                        stereo_src.push(s);
                    }
                } else if channels == 2 {
                    stereo_src.extend_from_slice(&raw_buf);
                } else {
                    let frames = raw_buf.len() / channels;
                    stereo_src.reserve(frames * 2);
                    for frame in raw_buf.chunks_exact(channels) {
                        stereo_src.push(frame[0]);
                        stereo_src.push(frame[1]);
                    }
                }
            }
            Err(SymphoniaError::DecodeError(_)) => continue,
            Err(_) => break,
        }
    }

    let src_rate = src_sample_rate?;
    if stereo_src.is_empty() {
        return None;
    }

    if src_rate == SAMPLE_RATE {
        Some(stereo_src)
    } else {
        Some(resample_stereo_i16(&stereo_src, src_rate, SAMPLE_RATE))
    }
}

fn resample_stereo_i16(src: &[i16], src_rate: u32, dst_rate: u32) -> Vec<i16> {
    let src_frames = src.len() / 2;
    if src_frames == 0 || src_rate == 0 || dst_rate == 0 {
        return Vec::new();
    }
    let dst_frames = ((src_frames as f64) * (dst_rate as f64) / (src_rate as f64)).round() as usize;
    let mut out = Vec::with_capacity(dst_frames * 2);
    let ratio = src_rate as f64 / dst_rate as f64;

    for i in 0..dst_frames {
        let pos = i as f64 * ratio;
        let idx0 = (pos.floor() as usize).min(src_frames - 1);
        let idx1 = (idx0 + 1).min(src_frames - 1);
        let frac = (pos - idx0 as f64) as f32;

        let l0 = src[idx0 * 2] as f32;
        let r0 = src[idx0 * 2 + 1] as f32;
        let l1 = src[idx1 * 2] as f32;
        let r1 = src[idx1 * 2 + 1] as f32;

        let l = (l0 + (l1 - l0) * frac).round().clamp(-32768.0, 32767.0) as i16;
        let r = (r0 + (r1 - r0) * frac).round().clamp(-32768.0, 32767.0) as i16;
        out.push(l);
        out.push(r);
    }
    out
}

fn decode_with_ffmpeg_fallback(path: &Path) -> Vec<i16> {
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

fn mix_frame(state: &mut SharedAudioState, t: f64) -> (f32, f32) {
    let mut acc_l = 0.0_f32;
    let mut acc_r = 0.0_f32;
    for seg in &mut state.segments {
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
        let p = eval_keyframed_f32(&seg.pan_keyframes, local_t, seg.pan).clamp(-1.0, 1.0);
        let (pan_l, pan_r) = if p < 0.0 {
            (1.0_f32, (1.0 + p).clamp(0.0, 1.0).sqrt())
        } else if p > 0.0 {
            ((1.0 - p).clamp(0.0, 1.0).sqrt(), 1.0_f32)
        } else {
            (1.0_f32, 1.0_f32)
        };
        let dyn_vol = eval_keyframed_f32(&seg.volume_keyframes, local_t, seg.volume);
        let total_frames = seg.samples.len() / 2;
        if total_frames == 0 {
            continue;
        }
        let src_offset = if !seg.speed_lut.is_empty() {
            if seg.reversed {
                let total_span = seg.speed_lut.last().map(|(_, s)| *s).unwrap_or(0.0);
                (total_span - sample_speed_lut(&seg.speed_lut, local_t)).max(0.0)
            } else {
                sample_speed_lut(&seg.speed_lut, local_t)
            }
        } else if seg.reversed {
            rem_t.max(0.0) * seg.speed
        } else {
            local_t * seg.speed
        };
        let mut src_t = seg.in_point + src_offset;
        let media_dur = total_frames as f64 / SAMPLE_RATE as f64;
        if seg.loop_media && media_dur > 1e-4 {
            src_t = src_t.rem_euclid(media_dur);
        }
        let f_pos = src_t * SAMPLE_RATE as f64;
        if f_pos >= 0.0 {
            let i0 = f_pos.floor() as usize;
            if i0 < total_frames {
                let i1 = (i0 + 1).min(total_frames - 1);
                let frac = (f_pos - i0 as f64) as f32;
                let l0 = seg.samples[i0 * 2] as f32;
                let r0 = seg.samples[i0 * 2 + 1] as f32;
                let l1 = seg.samples[i1 * 2] as f32;
                let r1 = seg.samples[i1 * 2 + 1] as f32;
                let mut sl = (l0 + (l1 - l0) * frac) / 32768.0;
                let mut sr = (r0 + (r1 - r0) * frac) / 32768.0;
                if let Some(eq) = seg.eq_filter.as_mut() {
                    (sl, sr) = eq.process(sl, sr);
                }
                let gain = dyn_vol * env;
                acc_l += sl * gain * pan_l;
                acc_r += sr * gain * pan_r;
            }
        }
    }
    (acc_l.clamp(-1.0, 1.0), acc_r.clamp(-1.0, 1.0))
}

fn write_output<T>(
    output: &mut [T],
    channels: usize,
    sample_rate: u32,
    state: &Arc<Mutex<SharedAudioState>>,
) where
    T: SizedSample + FromSample<f32>,
{
    let zero = T::from_sample(0.0_f32);
    if channels == 0 || sample_rate == 0 {
        output.fill(zero);
        return;
    }

    let mut guard = None;
    for _ in 0..4 {
        if let Ok(st) = state.try_lock() {
            guard = Some(st);
            break;
        }
        std::hint::spin_loop();
    }
    let Some(mut st) = guard else {
        output.fill(zero);
        return;
    };

    if !st.is_playing {
        output.fill(zero);
        return;
    }

    let dt_per_frame = 1.0 / sample_rate as f64;
    let frames = output.len() / channels;
    for (f, frame) in output.chunks_exact_mut(channels).enumerate() {
        let t = st.play_time + f as f64 * dt_per_frame;
        let (l, r) = mix_frame(&mut st, t);
        if channels == 1 {
            frame[0] = T::from_sample((l + r) * 0.5);
        } else {
            frame[0] = T::from_sample(l);
            frame[1] = T::from_sample(r);
            for extra in &mut frame[2..] {
                *extra = zero;
            }
        }
    }
    st.play_time += frames as f64 * dt_per_frame;
}

fn build_and_run_stream<T>(
    device: &cpal::Device,
    config: StreamConfig,
    state: Arc<Mutex<SharedAudioState>>,
) -> Result<cpal::Stream, cpal::Error>
where
    T: SizedSample + FromSample<f32>,
{
    let channels = config.channels as usize;
    let sample_rate = config.sample_rate;
    let stream = device.build_output_stream(
        config,
        move |data: &mut [T], _| write_output(data, channels, sample_rate, &state),
        |err| {
            tracing::warn!("Audio output stream error: {err}");
        },
        None,
    )?;
    if let Err(err) = stream.play() {
        tracing::warn!("Failed to start audio output stream: {err}");
    }
    Ok(stream)
}

fn audio_thread_loop(state: Arc<Mutex<SharedAudioState>>, shutdown: Arc<AtomicBool>) {
    let host = cpal::default_host();
    let Some(device) = host.default_output_device() else {
        tracing::warn!("No default audio output device available; audio preview disabled");
        return;
    };

    let supported_config = match device.default_output_config() {
        Ok(cfg) => cfg,
        Err(err) => {
            tracing::warn!("Failed to query default audio output config: {err}");
            return;
        }
    };

    let sample_format = supported_config.sample_format();
    let config: StreamConfig = supported_config.into();

    let stream_res = match sample_format {
        SampleFormat::F32 => build_and_run_stream::<f32>(&device, config, state),
        SampleFormat::I16 => build_and_run_stream::<i16>(&device, config, state),
        SampleFormat::U16 => build_and_run_stream::<u16>(&device, config, state),
        SampleFormat::I32 => build_and_run_stream::<i32>(&device, config, state),
        SampleFormat::U32 => build_and_run_stream::<u32>(&device, config, state),
        SampleFormat::F64 => build_and_run_stream::<f64>(&device, config, state),
        SampleFormat::I8 => build_and_run_stream::<i8>(&device, config, state),
        SampleFormat::U8 => build_and_run_stream::<u8>(&device, config, state),
        SampleFormat::I24 => build_and_run_stream::<I24>(&device, config, state),
        SampleFormat::I64 => build_and_run_stream::<i64>(&device, config, state),
        SampleFormat::U64 => build_and_run_stream::<u64>(&device, config, state),
        other => {
            tracing::warn!("Unsupported audio sample format: {other:?}");
            return;
        }
    };

    let _stream = match stream_res {
        Ok(s) => s,
        Err(err) => {
            tracing::warn!("Failed to build audio output stream: {err}");
            return;
        }
    };

    while !shutdown.load(Ordering::Relaxed) {
        std::thread::sleep(Duration::from_millis(25));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resample_stereo_preserves_duration_and_bounds() {
        let src: Vec<i16> = (0..480)
            .flat_map(|i| {
                let v = ((i as f32 / 48.0).sin() * 16000.0) as i16;
                [v, -v]
            })
            .collect();
        let dst = resample_stereo_i16(&src, 48_000, 44_100);
        // 480 frames @ 48kHz = 10ms -> ~441 frames @ 44.1kHz = 882 samples
        assert_eq!(dst.len(), 441 * 2);
        assert!(resample_stereo_i16(&[], 48_000, 44_100).is_empty());
    }

    #[test]
    fn mix_frame_applies_volume_and_pan() {
        let samples = Arc::new(vec![16384i16; 44_100 * 2]);
        let mut state = SharedAudioState {
            is_playing: true,
            play_time: 0.5,
            segments: vec![AudioSegment {
                start_time: 0.0,
                end_time: 1.0,
                in_point: 0.0,
                speed: 1.0,
                speed_lut: Vec::new(),
                volume: 1.0,
                fade_in: 0.0,
                fade_out: 0.0,
                pan: -1.0, // full left
                pan_keyframes: Vec::new(),
                reversed: false,
                loop_media: false,
                volume_keyframes: Vec::new(),
                eq_filter: None,
                samples,
            }],
        };
        let (l, r) = mix_frame(&mut state, 0.5);
        assert!((l - 0.5).abs() < 1e-4);
        assert!(r.abs() < 1e-6);
    }

    #[test]
    fn mix_frame_follows_dynamic_speed_ramp_lut_and_eq_gain() {
        // Sinyal ramp linear 0..32767 selama 2 detik agar posisi src_t terdeteksi langsung
        let total_frames = SAMPLE_RATE as usize * 2;
        let mut ramp = Vec::with_capacity(total_frames * 2);
        for i in 0..total_frames {
            let v = ((i as f32 / total_frames as f32) * 16384.0) as i16;
            ramp.push(v);
            ramp.push(v);
        }
        let mut anim = rona_core::RonaAnimation::default();
        anim.keyframes
            .push(rona_core::Keyframe::at(0.0).with_f32(AnimProp::Speed, 2.0));
        anim.keyframes
            .push(rona_core::Keyframe::at(1.0).with_f32(AnimProp::Speed, 2.0));
        let lut = bake_speed_ramp_lut(&anim, 1.0, 1.0);
        // Pada local_t = 0.5s dengan kecepatan konstan 2.0x -> src_offset = 1.0s (setengah dari 2s)
        assert!((sample_speed_lut(&lut, 0.5) - 1.0).abs() < 1e-3);

        let eq = AudioEq {
            gain_db: 6.0206, // ~2x gain
            low_db: 0.0,
            mid_db: 0.0,
            high_db: 0.0,
        };
        let mut state = SharedAudioState {
            is_playing: true,
            play_time: 0.5,
            segments: vec![AudioSegment {
                start_time: 0.0,
                end_time: 1.0,
                in_point: 0.0,
                speed: 1.0,
                speed_lut: lut,
                volume: 1.0,
                fade_in: 0.0,
                fade_out: 0.0,
                pan: 0.0,
                pan_keyframes: Vec::new(),
                reversed: false,
                loop_media: false,
                volume_keyframes: Vec::new(),
                eq_filter: StereoEqFilter::from_eq(eq, SAMPLE_RATE as f32),
                samples: Arc::new(ramp),
            }],
        };
        let (l, r) = mix_frame(&mut state, 0.5);
        // src_t = 1.0s -> sample ~8192/32768 = 0.25, dikali +6dB (~2.0) -> ~0.5
        assert!((l - 0.5).abs() < 0.02, "expected ~0.5, got {l}");
        assert!((r - 0.5).abs() < 0.02, "expected ~0.5, got {r}");
    }

    #[test]
    fn stereo_eq_filter_boosts_low_shelf_sine() {
        let eq = AudioEq {
            gain_db: 0.0,
            low_db: 9.0,
            mid_db: 0.0,
            high_db: 0.0,
        };
        let mut filt = StereoEqFilter::from_eq(eq, SAMPLE_RATE as f32).expect("non-neutral EQ");
        let mut peak_in = 0.0_f32;
        let mut peak_out = 0.0_f32;
        for i in 0..4410 {
            let t = i as f32 / SAMPLE_RATE as f32;
            let s = (2.0 * std::f32::consts::PI * 60.0 * t).sin() * 0.2;
            let (ol, _) = filt.process(s, s);
            if i > 2000 {
                peak_in = peak_in.max(s.abs());
                peak_out = peak_out.max(ol.abs());
            }
        }
        assert!(
            peak_out > peak_in * 1.8,
            "60Hz sine should be boosted by +9dB low shelf (in={peak_in}, out={peak_out})"
        );
    }

    #[test]
    fn symphonia_decodes_pcm_wav_file() {
        let mut wav = Vec::new();
        let sample_rate: u32 = 22_050;
        let num_frames: u32 = 2205; // 100ms mono 16-bit PCM
        let data_size = num_frames * 2;
        wav.extend_from_slice(b"RIFF");
        wav.extend_from_slice(&(36 + data_size).to_le_bytes());
        wav.extend_from_slice(b"WAVE");
        wav.extend_from_slice(b"fmt ");
        wav.extend_from_slice(&16u32.to_le_bytes());
        wav.extend_from_slice(&1u16.to_le_bytes()); // PCM
        wav.extend_from_slice(&1u16.to_le_bytes()); // mono
        wav.extend_from_slice(&sample_rate.to_le_bytes());
        wav.extend_from_slice(&(sample_rate * 2).to_le_bytes());
        wav.extend_from_slice(&2u16.to_le_bytes());
        wav.extend_from_slice(&16u16.to_le_bytes());
        wav.extend_from_slice(b"data");
        wav.extend_from_slice(&data_size.to_le_bytes());
        for i in 0..num_frames {
            let s = ((i as f32 * 0.1).sin() * 12000.0) as i16;
            wav.extend_from_slice(&s.to_le_bytes());
        }

        let tmp = std::env::temp_dir().join(format!("rona_audio_test_{}.wav", Uuid::new_v4()));
        std::fs::write(&tmp, &wav).expect("write temp wav");
        let decoded = decode_with_symphonia(&tmp);
        let _ = std::fs::remove_file(&tmp);

        let samples = decoded.expect("symphonia should decode PCM WAV");
        // Resampled from 22050Hz mono to 44100Hz stereo -> ~4410 frames = 8820 samples
        assert!(samples.len() >= 8800 && samples.len() <= 8840);
    }
}
