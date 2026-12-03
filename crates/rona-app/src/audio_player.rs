use rona_audio::{
    decode_file_to_48k_stereo, AudioMeter, AudioSampleBuffer, AudioTrackClip, CrossfadeCurve,
    RealtimeAudioOutput, TARGET_SAMPLE_RATE,
};
use rona_core::RonaBody;
use rona_media::RealMediaAsset;
use rona_reel::ReelWorkspace;
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use uuid::Uuid;

const MAX_PCM_CACHE_ENTRIES: usize = 16;

struct SharedPlaybackState {
    is_playing: bool,
    target_time_sec: f64,
    seek_seq: u64,
    clips: Vec<AudioTrackClip>,
    meter: AudioMeter,
}

/// Real-time audio preview player powered by `rona-audio` (`MultiTrackMixer` + `cpal` + lock-free `ringbuf`),
/// fed continuously from a dedicated background thread so UI frame dips never starve audio.
pub struct AudioPreviewPlayer {
    state: Arc<Mutex<SharedPlaybackState>>,
    cache: Arc<Mutex<HashMap<PathBuf, Arc<AudioSampleBuffer>>>>,
    cache_order: Arc<Mutex<VecDeque<PathBuf>>>,
    decoding: Arc<Mutex<HashSet<PathBuf>>>,
    failed: Arc<Mutex<HashSet<PathBuf>>>,
    shutdown: Arc<AtomicBool>,
    worker: Option<std::thread::JoinHandle<()>>,
    last_synced_time: f64,
    was_playing: bool,
}

impl AudioPreviewPlayer {
    pub fn new() -> Self {
        let state = Arc::new(Mutex::new(SharedPlaybackState {
            is_playing: false,
            target_time_sec: 0.0,
            seek_seq: 0,
            clips: Vec::new(),
            meter: AudioMeter::default(),
        }));
        let shutdown = Arc::new(AtomicBool::new(false));
        let st_clone = Arc::clone(&state);
        let sd_clone = Arc::clone(&shutdown);

        let worker = std::thread::Builder::new()
            .name("rona-audio-feeder".to_string())
            .spawn(move || audio_feeder_loop(st_clone, sd_clone))
            .ok();

        Self {
            state,
            cache: Arc::new(Mutex::new(HashMap::new())),
            cache_order: Arc::new(Mutex::new(VecDeque::new())),
            decoding: Arc::new(Mutex::new(HashSet::new())),
            failed: Arc::new(Mutex::new(HashSet::new())),
            shutdown,
            worker,
            last_synced_time: 0.0,
            was_playing: false,
        }
    }

    pub fn stop_all(&mut self) {
        self.was_playing = false;
        if let Ok(mut st) = self.state.lock() {
            st.is_playing = false;
        }
    }

    pub fn clear_cache(&mut self) {
        self.stop_all();
        if let Ok(mut st) = self.state.lock() {
            st.clips.clear();
        }
        if let Ok(mut g) = self.cache.lock() {
            g.clear();
        }
        if let Ok(mut g) = self.cache_order.lock() {
            g.clear();
        }
        if let Ok(mut g) = self.failed.lock() {
            g.clear();
        }
    }

    #[allow(dead_code)]
    pub fn meter(&self) -> AudioMeter {
        self.state
            .lock()
            .map(|st| st.meter)
            .unwrap_or_default()
    }

    fn ensure_decoded(&self, path: &PathBuf) -> Option<Arc<AudioSampleBuffer>> {
        if let Ok(guard) = self.cache.lock() {
            if let Some(hit) = guard.get(path) {
                return Some(Arc::clone(hit));
            }
        }
        if let Ok(failed) = self.failed.lock() {
            if failed.contains(path) {
                return None;
            }
        }
        let should_spawn = self
            .decoding
            .lock()
            .map(|mut d| d.insert(path.clone()))
            .unwrap_or(false);
        if should_spawn {
            let p = path.clone();
            let cache = Arc::clone(&self.cache);
            let order = Arc::clone(&self.cache_order);
            let decoding = Arc::clone(&self.decoding);
            let failed = Arc::clone(&self.failed);
            std::thread::spawn(move || {
                let decoded_opt = match decode_file_to_48k_stereo(&p) {
                    Ok(buf) if !buf.samples.is_empty() => Some(buf),
                    _ => decode_with_ffmpeg_fallback(&p),
                };
                match decoded_opt {
                    Some(buf) => {
                        let arc = Arc::new(buf);
                        if let (Ok(mut c), Ok(mut ord)) = (cache.lock(), order.lock()) {
                            while ord.len() >= MAX_PCM_CACHE_ENTRIES {
                                if let Some(evict) = ord.pop_front() {
                                    c.remove(&evict);
                                }
                            }
                            ord.push_back(p.clone());
                            c.insert(p.clone(), arc);
                        }
                    }
                    None => {
                        if let Ok(mut f) = failed.lock() {
                            f.insert(p.clone());
                        }
                    }
                }
                if let Ok(mut d) = decoding.lock() {
                    d.remove(&p);
                }
            });
        }
        None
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
            self.last_synced_time = current_time;
            return;
        }

        let any_solo = workspace.root.children.iter().any(|t| t.timing.solo);
        let mut active_clips: Vec<AudioTrackClip> = Vec::new();
        for track in &workspace.root.children {
            if !track.timing.visible || track.timing.muted || (any_solo && !track.timing.solo) {
                continue;
            }
            let any_clip_solo = track.children.iter().any(|c| c.timing.solo);
            for node in &track.children {
                if !node.timing.visible || node.timing.muted || (any_clip_solo && !node.timing.solo) {
                    continue;
                }
                let (aid_opt, in_pt, speed, vol, muted, loop_m, fade_in, fade_out, pan) =
                    match &node.body {
                        RonaBody::Audio {
                            asset_id,
                            in_point,
                            speed,
                            volume,
                            muted,
                            loop_media,
                            fade_in,
                            fade_out,
                            pan,
                            ..
                        } => (
                            *asset_id, *in_point, *speed, *volume, *muted, *loop_media, *fade_in,
                            *fade_out, *pan,
                        ),
                        RonaBody::Video {
                            asset_id,
                            in_point,
                            speed,
                            volume,
                            muted,
                            loop_media,
                            ..
                        } => (
                            *asset_id, *in_point, *speed, *volume, *muted, *loop_media, 0.0, 0.0,
                            0.0,
                        ),
                        _ => continue,
                    };
                if muted || vol <= 0.0001 {
                    continue;
                }
                let Some(aid) = aid_opt else { continue };
                let Some(asset) = assets.get(&aid) else { continue };
                let Some(buf) = self.ensure_decoded(&asset.source_path) else {
                    continue;
                };
                active_clips.push(AudioTrackClip {
                    id: node.id,
                    buffer: buf,
                    start_sec: node.timing.start,
                    duration_sec: rona_reel::clip_duration(node),
                    in_point_sec: in_pt,
                    speed: speed.max(0.01),
                    reversed: rona_reel::clip_reversed(node),
                    volume: vol,
                    pan,
                    muted: false,
                    loop_media: loop_m,
                    fade_in_sec: fade_in,
                    fade_out_sec: fade_out,
                    fade_curve: CrossfadeCurve::EqualPower,
                    eq: node.style.audio_eq,
                    volume_keyframes: AudioTrackClip::volume_keyframes_from_rona(node),
                });
            }
        }

        let jumped = !self.was_playing || (current_time - self.last_synced_time).abs() > 0.25;
        self.last_synced_time = current_time;
        self.was_playing = true;

        if let Ok(mut st) = self.state.lock() {
            st.is_playing = true;
            st.target_time_sec = current_time;
            if jumped {
                st.seek_seq = st.seek_seq.wrapping_add(1);
            }
            st.clips = active_clips;
        }
    }
}

impl Drop for AudioPreviewPlayer {
    fn drop(&mut self) {
        self.shutdown.store(true, Ordering::Relaxed);
        if let Some(handle) = self.worker.take() {
            let _ = handle.join();
        }
    }
}

fn audio_feeder_loop(state: Arc<Mutex<SharedPlaybackState>>, shutdown: Arc<AtomicBool>) {
    let mut output = match RealtimeAudioOutput::open() {
        Ok(out) => out,
        Err(err) => {
            tracing::warn!("Audio preview disabled (cpal init failed): {err}");
            return;
        }
    };

    let sr = output.sample_rate().max(1) as f64;
    let mut cursor_sec = 0.0_f64;
    let mut last_seek_seq = 0_u64;
    let mut was_playing = false;

    while !shutdown.load(Ordering::Relaxed) {
        let (is_playing, target_t, seek_seq, clips) = match state.lock() {
            Ok(st) => (st.is_playing, st.target_time_sec, st.seek_seq, st.clips.clone()),
            Err(_) => break,
        };

        if !is_playing {
            if was_playing {
                output.clock().set_playing(false);
                output.request_flush();
                was_playing = false;
            }
            std::thread::sleep(Duration::from_millis(12));
            continue;
        }

        if !was_playing || seek_seq != last_seek_seq || (cursor_sec - target_t).abs() > 0.35 {
            cursor_sec = target_t;
            last_seek_seq = seek_seq;
            output.request_flush();
            output.clock().seek(target_t);
            output.clock().set_playing(true);
            was_playing = true;
        }

        let pushed = output.pump_from_clips(&clips, cursor_sec);
        if pushed > 0 {
            cursor_sec += pushed as f64 / sr;
            if let Ok(mut st) = state.lock() {
                st.meter = output.meter();
            }
        } else {
            std::thread::sleep(Duration::from_millis(6));
        }
    }

    output.clock().set_playing(false);
}

fn decode_with_ffmpeg_fallback(path: &Path) -> Option<AudioSampleBuffer> {
    let mut cmd = std::process::Command::new("ffmpeg");
    cmd.arg("-v")
        .arg("error")
        .arg("-i")
        .arg(path)
        .arg("-vn")
        .arg("-f")
        .arg("f32le")
        .arg("-ac")
        .arg("2")
        .arg("-ar")
        .arg(TARGET_SAMPLE_RATE.to_string())
        .arg("pipe:1")
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    let output = cmd.output().ok()?;
    if output.stdout.len() < 8 {
        return None;
    }
    let samples: Vec<f32> = output
        .stdout
        .chunks_exact(4)
        .map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]]))
        .collect();
    Some(AudioSampleBuffer::from_stereo_f32(TARGET_SAMPLE_RATE, samples))
}
