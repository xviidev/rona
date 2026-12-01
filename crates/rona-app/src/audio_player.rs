use rona_audio::{
    decode_file_to_48k_stereo, AudioMeter, AudioSampleBuffer, AudioTrackClip, CrossfadeCurve,
    MasterClock, RealtimeAudioOutput,
};
use rona_core::RonaBody;
use rona_media::RealMediaAsset;
use rona_reel::ReelWorkspace;
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use uuid::Uuid;

const MAX_PCM_CACHE_ENTRIES: usize = 16;

/// Pure-Rust real-time audio preview player powered by `rona-audio`
/// (`symphonia` decode + `rubato` 48 kHz resample + `MultiTrackMixer` DSP + `cpal` + lock-free `ringbuf`).
pub struct AudioPreviewPlayer {
    output: Option<RealtimeAudioOutput>,
    cache: Arc<Mutex<HashMap<PathBuf, Arc<AudioSampleBuffer>>>>,
    cache_order: Arc<Mutex<VecDeque<PathBuf>>>,
    decoding: Arc<Mutex<HashSet<PathBuf>>>,
    failed: Arc<Mutex<HashSet<PathBuf>>>,
    pump_cursor_sec: f64,
    was_playing: bool,
}

impl AudioPreviewPlayer {
    pub fn new() -> Self {
        let output = RealtimeAudioOutput::open().ok();
        Self {
            output,
            cache: Arc::new(Mutex::new(HashMap::new())),
            cache_order: Arc::new(Mutex::new(VecDeque::new())),
            decoding: Arc::new(Mutex::new(HashSet::new())),
            failed: Arc::new(Mutex::new(HashSet::new())),
            pump_cursor_sec: 0.0,
            was_playing: false,
        }
    }

    pub fn stop_all(&mut self) {
        if let Some(ref out) = self.output {
            out.clock().set_playing(false);
        }
        self.was_playing = false;
    }

    pub fn clear_cache(&mut self) {
        self.stop_all();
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
        self.output
            .as_ref()
            .map(|o| o.meter())
            .unwrap_or_default()
    }

    #[allow(dead_code)]
    pub fn master_clock(&self) -> Option<&MasterClock> {
        self.output.as_ref().map(|o| o.clock())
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
                match decode_file_to_48k_stereo(&p) {
                    Ok(buf) => {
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
                    Err(_) => {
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
            self.pump_cursor_sec = current_time;
            return;
        }

        if !self.was_playing || (self.pump_cursor_sec - current_time).abs() > 0.35 {
            self.pump_cursor_sec = current_time;
            if let Some(ref out) = self.output {
                out.clock().seek(current_time);
                out.clock().set_playing(true);
            }
            self.was_playing = true;
        }

        let any_solo = workspace.root.children.iter().any(|t| t.timing.solo);
        let mut active_clips: Vec<AudioTrackClip> = Vec::new();
        for track in &workspace.root.children {
            if track.timing.muted || (any_solo && !track.timing.solo) {
                continue;
            }
            for node in &track.children {
                if !node.timing.visible || node.timing.muted {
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
                        } => (*asset_id, *in_point, *speed, *volume, *muted, *loop_media, 0.0, 0.0, 0.0),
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

        if let Some(ref mut out) = self.output {
            let sr = out.sample_rate().max(1) as f64;
            let pushed = out.pump_from_clips(&active_clips, self.pump_cursor_sec);
            if pushed > 0 {
                self.pump_cursor_sec += pushed as f64 / sr;
            }
        }
    }
}
