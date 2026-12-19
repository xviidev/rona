//! Jam pemutaran (*PlaybackClock*) untuk preview video/motion dengan dukungan
//! scrubbing presisi, step per frame, loop range, dan sinkronisasi clock audio.

use serde::{Deserialize, Serialize};

/// Pengatur waktu pemutaran yang netral terhadap platform/UI.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PlaybackClock {
    /// Posisi waktu aktif (detik).
    pub time: f64,
    /// Durasi total scene (detik); `None` berarti tidak dibatasi (mis. kanvas desain statis).
    pub duration: Option<f64>,
    /// Laju frame target untuk `step_frame` dan kuantisasi frame.
    pub fps: u32,
    /// Status sedang diputar atau dijeda.
    pub is_playing: bool,
    /// Kecepatan putar (`1.0` normal, `0.5` slow-mo, `2.0` cepat, `-1.0` mundur).
    pub rate: f64,
    /// Rentang pengulangan opsional `(start_sec, end_sec)`.
    pub loop_range: Option<(f64, f64)>,
    /// Mengulang otomatis ke awal saat mencapai akhir durasi.
    pub loop_playback: bool,
}

impl Default for PlaybackClock {
    fn default() -> Self {
        Self::new(30, None)
    }
}

impl PlaybackClock {
    pub fn new(fps: u32, duration: Option<f64>) -> Self {
        Self {
            time: 0.0,
            duration: duration.map(|d| d.max(0.0)),
            fps: fps.max(1),
            is_playing: false,
            rate: 1.0,
            loop_range: None,
            loop_playback: true,
        }
    }

    pub fn play(&mut self) {
        self.is_playing = true;
    }

    pub fn pause(&mut self) {
        self.is_playing = false;
    }

    pub fn toggle(&mut self) -> bool {
        self.is_playing = !self.is_playing;
        self.is_playing
    }

    pub fn set_rate(&mut self, rate: f64) {
        if rate.is_finite() && rate.abs() >= 0.05 {
            self.rate = rate.clamp(-16.0, 16.0);
        }
    }

    pub fn seek(&mut self, time_sec: f64) {
        if !time_sec.is_finite() {
            return;
        }
        let max_t = self.duration.unwrap_or(f64::INFINITY);
        self.time = time_sec.clamp(0.0, max_t);
    }

    /// Maju atau mundur tepat `delta_frames` frame berdasarkan `fps`.
    pub fn step_frame(&mut self, delta_frames: i64) {
        let frame_dur = 1.0 / (self.fps.max(1) as f64);
        let next = self.time + (delta_frames as f64) * frame_dur;
        self.seek(next);
    }

    /// Indeks frame bulat saat ini (`0, 1, 2, ...`).
    pub fn current_frame_index(&self) -> u64 {
        (self.time.max(0.0) * (self.fps.max(1) as f64)).round() as u64
    }

    /// Memajukan clock sebesar `dt_secs` saat `is_playing == true`.
    /// Mengembalikan `true` jika waktu berubah.
    pub fn tick(&mut self, dt_secs: f64) -> bool {
        if !self.is_playing || !dt_secs.is_finite() || dt_secs <= 0.0 {
            return false;
        }
        let prev = self.time;
        let mut next = self.time + dt_secs * self.rate;

        if let Some((lo, hi)) = self.loop_range {
            let (lo, hi) = (lo.max(0.0), hi.max(lo + 1e-4));
            if next >= hi {
                if self.loop_playback {
                    let span = hi - lo;
                    next = lo + ((next - lo) % span);
                } else {
                    next = hi;
                    self.is_playing = false;
                }
            } else if next < lo {
                if self.loop_playback {
                    let span = hi - lo;
                    next = hi - ((lo - next) % span);
                } else {
                    next = lo;
                    self.is_playing = false;
                }
            }
        } else if let Some(dur) = self.duration {
            if dur > 0.0 {
                if next >= dur {
                    if self.loop_playback {
                        next %= dur;
                    } else {
                        next = dur;
                        self.is_playing = false;
                    }
                } else if next < 0.0 {
                    if self.loop_playback {
                        next = dur + (next % dur);
                    } else {
                        next = 0.0;
                        self.is_playing = false;
                    }
                }
            } else {
                next = 0.0;
            }
        } else {
            next = next.max(0.0);
        }

        self.time = next;
        (self.time - prev).abs() > 1e-9
    }

    /// Menyelaraskan clock viewport ke master clock audio (`rona-audio`) agar A/V tetap sinkron.
    pub fn sync_audio_time(&mut self, audio_time_secs: f64) -> bool {
        if !audio_time_secs.is_finite() {
            return false;
        }
        let prev = self.time;
        self.seek(audio_time_secs);
        (self.time - prev).abs() > 1e-6
    }
}
