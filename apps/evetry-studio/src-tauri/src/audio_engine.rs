//! Real-time audio preview engine untuk Tauri Studio (`rona-audio` + dedicated feeder thread).
//!
//! Arsitektur single-stream lock-free:
//! - Satu thread latar belakang khusus (`rona-audio-feeder`) memiliki `RealtimeAudioOutput` (`cpal` + SPSC `ringbuf`).
//! - Memelihara `cursor_sec` monoton berbasis jumlah sampel yang benar-benar didorong ke ring buffer (`pushed / sr`).
//! - Membandingkan drift terhadap posisi putar aktual (`output.clock().current_time_secs()`), bukan write-head ring buffer,
//!   serta menunggu drain flush selesai sebelum mendorong sampel baru agar tidak pernah terjadi overlap/gema.

use rona_audio::AudioTrackClip;

#[cfg(feature = "audio-output")]
mod imp {
    use rona_audio::{AudioTrackClip, RealtimeAudioOutput};
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{Arc, Mutex};
    use std::time::Duration;

    struct SharedAudioState {
        is_playing: bool,
        target_time_sec: f64,
        seek_seq: u64,
        clips_seq: u64,
        clips: Arc<Vec<AudioTrackClip>>,
    }

    pub struct AudioPreviewEngine {
        state: Arc<Mutex<SharedAudioState>>,
        shutdown: Arc<AtomicBool>,
        worker: Option<std::thread::JoinHandle<()>>,
        last_synced_time: f64,
        was_playing: bool,
    }

    impl AudioPreviewEngine {
        pub fn new() -> Self {
            let state = Arc::new(Mutex::new(SharedAudioState {
                is_playing: false,
                target_time_sec: 0.0,
                seek_seq: 0,
                clips_seq: 0,
                clips: Arc::new(Vec::new()),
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
                shutdown,
                worker,
                last_synced_time: 0.0,
                was_playing: false,
            }
        }

        pub fn stop(&mut self) {
            self.was_playing = false;
            if let Ok(mut st) = self.state.lock() {
                st.is_playing = false;
            }
        }

        /// Sinkronisasi penuh (status play, posisi waktu, dan daftar klip audio).
        pub fn sync(
            &mut self,
            is_playing: bool,
            current_time: f64,
            explicit_seek: bool,
            clips: Vec<AudioTrackClip>,
        ) {
            self.sync_inner(is_playing, current_time, explicit_seek, Some(Arc::new(clips)));
        }

        /// Sinkronisasi ringan khusus `Tick` (hanya memperbarui posisi waktu tanpa membangun ulang daftar klip).
        pub fn sync_time(&mut self, is_playing: bool, current_time: f64, explicit_seek: bool) {
            self.sync_inner(is_playing, current_time, explicit_seek, None);
        }

        fn sync_inner(
            &mut self,
            is_playing: bool,
            current_time: f64,
            explicit_seek: bool,
            clips: Option<Arc<Vec<AudioTrackClip>>>,
        ) {
            if !is_playing {
                self.stop();
                self.last_synced_time = current_time;
                if let Ok(mut st) = self.state.lock() {
                    st.target_time_sec = current_time;
                    if let Some(c) = clips {
                        st.clips = c;
                    }
                }
                return;
            }

            let jumped = !self.was_playing
                || explicit_seek
                || current_time < self.last_synced_time - 0.001
                || (current_time - self.last_synced_time).abs() > 0.55;
            self.last_synced_time = current_time;
            self.was_playing = true;

            if let Ok(mut st) = self.state.lock() {
                st.is_playing = true;
                st.target_time_sec = current_time;
                if jumped {
                    st.seek_seq = st.seek_seq.wrapping_add(1);
                }
                if let Some(c) = clips {
                    st.clips = c;
                    st.clips_seq = st.clips_seq.wrapping_add(1);
                }
            }
        }
    }

    impl Drop for AudioPreviewEngine {
        fn drop(&mut self) {
            self.shutdown.store(true, Ordering::Relaxed);
            if let Ok(mut st) = self.state.lock() {
                st.is_playing = false;
            }
            if let Some(handle) = self.worker.take() {
                let _ = handle.join();
            }
        }
    }

    fn audio_feeder_loop(state: Arc<Mutex<SharedAudioState>>, shutdown: Arc<AtomicBool>) {
        let mut output_opt: Option<RealtimeAudioOutput> = None;
        let mut init_failed = false;
        let mut cursor_sec = 0.0_f64;
        let mut last_seek_seq = 0_u64;
        let mut last_clips_seq = 0_u64;
        let mut was_playing = false;

        while !shutdown.load(Ordering::Relaxed) {
            let (is_playing, target_t, seek_seq, clips_seq, clips) = match state.lock() {
                Ok(st) => (
                    st.is_playing,
                    st.target_time_sec,
                    st.seek_seq,
                    st.clips_seq,
                    Arc::clone(&st.clips),
                ),
                Err(_) => break,
            };

            if !is_playing {
                if was_playing {
                    if let Some(ref mut output) = output_opt {
                        output.clock().set_playing(false);
                        output.request_flush();
                        output.reset_dsp_states();
                    }
                    was_playing = false;
                }
                std::thread::sleep(Duration::from_millis(12));
                continue;
            }

            if output_opt.is_none() && !init_failed {
                match RealtimeAudioOutput::open() {
                    Ok(out) => output_opt = Some(out),
                    Err(_) => {
                        init_failed = true;
                    }
                }
            }

            let Some(ref mut output) = output_opt else {
                std::thread::sleep(Duration::from_millis(50));
                continue;
            };

            let sr = output.sample_rate().max(1) as f64;
            let audible_t = output.clock().current_time_secs();
            let drift_exceeded = was_playing
                && !output.is_flush_pending()
                && (audible_t - target_t).abs() > 0.50;

            if !was_playing || seek_seq != last_seek_seq || drift_exceeded {
                cursor_sec = target_t;
                last_seek_seq = seek_seq;
                last_clips_seq = clips_seq;
                output.request_flush();
                output.reset_dsp_states();
                output.clock().seek(target_t);
                output.clock().set_playing(true);
                was_playing = true;
                // Tunggu callback cpal menguras buffer lama sebelum mendorong sampel baru.
                std::thread::sleep(Duration::from_millis(4));
                continue;
            }

            if clips_seq != last_clips_seq {
                last_clips_seq = clips_seq;
                // Flush stale dry samples immediately when audio effects/params change live
                cursor_sec = audible_t;
                output.request_flush();
                output.clock().seek(audible_t);
                std::thread::sleep(Duration::from_millis(3));
                continue;
            }

            if output.is_flush_pending() {
                std::thread::sleep(Duration::from_millis(3));
                continue;
            }

            let pushed = output.pump_from_clips(&clips, cursor_sec);
            if pushed > 0 {
                cursor_sec += pushed as f64 / sr;
            } else {
                std::thread::sleep(Duration::from_millis(6));
            }
        }

        if let Some(ref mut output) = output_opt {
            output.clock().set_playing(false);
            output.request_flush();
        }
    }
}

#[cfg(not(feature = "audio-output"))]
mod imp {
    use rona_audio::AudioTrackClip;

    pub struct AudioPreviewEngine;

    impl AudioPreviewEngine {
        pub fn new() -> Self {
            Self
        }

        pub fn stop(&mut self) {}

        pub fn sync(
            &mut self,
            _is_playing: bool,
            _current_time: f64,
            _explicit_seek: bool,
            _clips: Vec<AudioTrackClip>,
        ) {
        }

        pub fn sync_time(&mut self, _is_playing: bool, _current_time: f64, _explicit_seek: bool) {}
    }
}

pub use imp::AudioPreviewEngine;

#[allow(dead_code)]
fn _assert_clip_type(_: &AudioTrackClip) {}
