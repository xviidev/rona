use crate::dsp::{AudioMeter, AudioTrackClip, MultiTrackMixer};
use crate::{AudioError, TARGET_SAMPLE_RATE};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{FromSample, SampleFormat, SizedSample, StreamConfig, I24};
use ringbuf::traits::{Consumer, Observer, Producer, Split};
use ringbuf::HeapRb;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

/// Lock-free hardware-driven A/V master clock tracking exact stereo frames consumed by `cpal`.
#[derive(Clone)]
pub struct MasterClock {
    sample_rate: u32,
    base_time_bits: Arc<AtomicU64>,
    frames_played: Arc<AtomicU64>,
    playing: Arc<AtomicBool>,
}

impl MasterClock {
    pub fn new(sample_rate: u32) -> Self {
        Self {
            sample_rate: sample_rate.max(1),
            base_time_bits: Arc::new(AtomicU64::new(0.0_f64.to_bits())),
            frames_played: Arc::new(AtomicU64::new(0)),
            playing: Arc::new(AtomicBool::new(false)),
        }
    }

    pub fn seek(&self, timeline_secs: f64) {
        self.base_time_bits
            .store(timeline_secs.max(0.0).to_bits(), Ordering::Release);
        self.frames_played.store(0, Ordering::Release);
    }

    pub fn set_playing(&self, playing: bool) {
        self.playing.store(playing, Ordering::Release);
    }

    pub fn is_playing(&self) -> bool {
        self.playing.load(Ordering::Acquire)
    }

    /// Current A/V synchronized timeline time in seconds.
    pub fn current_time_secs(&self) -> f64 {
        let base = f64::from_bits(self.base_time_bits.load(Ordering::Acquire));
        let played = self.frames_played.load(Ordering::Acquire);
        base + (played as f64 / self.sample_rate as f64)
    }

    #[inline]
    pub(crate) fn advance_frames(&self, frames: u64) {
        self.frames_played.fetch_add(frames, Ordering::AcqRel);
    }
}

/// Real-time `cpal` audio output backed by a lock-free `ringbuf::HeapRb<f32>` SPSC ring buffer
/// and a `MasterClock` for tight A/V synchronization.
pub struct RealtimeAudioOutput {
    _stream: cpal::Stream,
    producer: ringbuf::HeapProd<f32>,
    mixer: MultiTrackMixer,
    clock: MasterClock,
    meter: Arc<Mutex<AudioMeter>>,
    device_sample_rate: u32,
    flush_requested: Arc<AtomicBool>,
}

impl RealtimeAudioOutput {
    /// Opens the default OS audio output device (`cpal`) with a lock-free stereo ring buffer.
    pub fn open() -> Result<Self, AudioError> {
        let host = cpal::default_host();
        let device = host
            .default_output_device()
            .ok_or_else(|| AudioError::Device("No default audio output device".to_string()))?;
        let supported = device
            .default_output_config()
            .map_err(|e| AudioError::Device(format!("Default output config error: {e}")))?;

        let sample_format = supported.sample_format();
        let channels = supported.channels().max(1) as usize;
        let device_sr = supported.sample_rate();
        let config: StreamConfig = supported.into();

        // ~75ms stereo ring buffer for responsive live DSP/EQ/effect tweaking
        let rb_cap = ((device_sr as usize) * 2 * 75 / 1000).max(4096) & !1;
        let rb = HeapRb::<f32>::new(rb_cap);
        let (producer, consumer) = rb.split();

        let clock = MasterClock::new(device_sr);
        let cb_clock = clock.clone();
        let flush_requested = Arc::new(AtomicBool::new(false));
        let cb_flush = Arc::clone(&flush_requested);

        fn build_stream<T>(
            device: &cpal::Device,
            config: &StreamConfig,
            channels: usize,
            mut consumer: ringbuf::HeapCons<f32>,
            clock: MasterClock,
            flush_requested: Arc<AtomicBool>,
        ) -> Result<cpal::Stream, AudioError>
        where
            T: SizedSample + FromSample<f32>,
        {
            device
                .build_output_stream(
                    config.clone(),
                    move |data: &mut [T], _| {
                        if flush_requested.swap(false, Ordering::AcqRel) {
                            while consumer.try_pop().is_some() {}
                            for s in data.iter_mut() {
                                *s = T::from_sample(0.0_f32);
                            }
                            return;
                        }
                        let playing = clock.is_playing();
                        let frames = data.len() / channels;
                        if !playing {
                            // Drain stale samples while paused so resume is instant.
                            while consumer.try_pop().is_some() {}
                            for s in data.iter_mut() {
                                *s = T::from_sample(0.0_f32);
                            }
                            return;
                        }
                        let mut played_frames = 0u64;
                        for f in 0..frames {
                            let l = consumer.try_pop().unwrap_or(0.0);
                            let r = consumer.try_pop().unwrap_or(l);
                            let base = f * channels;
                            if channels == 1 {
                                data[base] = T::from_sample((l + r) * 0.5);
                            } else {
                                data[base] = T::from_sample(l);
                                data[base + 1] = T::from_sample(r);
                                for c in 2..channels {
                                    data[base + c] = T::from_sample(0.0_f32);
                                }
                            }
                            played_frames += 1;
                        }
                        clock.advance_frames(played_frames);
                    },
                    |err| {
                        tracing::warn!("cpal output stream error: {err}");
                    },
                    None,
                )
                .map_err(|e| AudioError::Device(format!("Failed to build output stream: {e}")))
        }

        let stream = match sample_format {
            SampleFormat::F32 => {
                build_stream::<f32>(&device, &config, channels, consumer, cb_clock, cb_flush)?
            }
            SampleFormat::I16 => {
                build_stream::<i16>(&device, &config, channels, consumer, cb_clock, cb_flush)?
            }
            SampleFormat::U16 => {
                build_stream::<u16>(&device, &config, channels, consumer, cb_clock, cb_flush)?
            }
            SampleFormat::I32 => {
                build_stream::<i32>(&device, &config, channels, consumer, cb_clock, cb_flush)?
            }
            SampleFormat::U32 => {
                build_stream::<u32>(&device, &config, channels, consumer, cb_clock, cb_flush)?
            }
            SampleFormat::F64 => {
                build_stream::<f64>(&device, &config, channels, consumer, cb_clock, cb_flush)?
            }
            SampleFormat::I8 => {
                build_stream::<i8>(&device, &config, channels, consumer, cb_clock, cb_flush)?
            }
            SampleFormat::U8 => {
                build_stream::<u8>(&device, &config, channels, consumer, cb_clock, cb_flush)?
            }
            SampleFormat::I24 => {
                build_stream::<I24>(&device, &config, channels, consumer, cb_clock, cb_flush)?
            }
            SampleFormat::I64 => {
                build_stream::<i64>(&device, &config, channels, consumer, cb_clock, cb_flush)?
            }
            SampleFormat::U64 => {
                build_stream::<u64>(&device, &config, channels, consumer, cb_clock, cb_flush)?
            }
            other => {
                return Err(AudioError::Device(format!(
                    "Unsupported cpal sample format: {other:?}"
                )));
            }
        };
        stream
            .play()
            .map_err(|e| AudioError::Device(format!("Failed to start audio stream: {e}")))?;

        Ok(Self {
            _stream: stream,
            producer,
            mixer: MultiTrackMixer::new(device_sr.max(TARGET_SAMPLE_RATE / 2)),
            clock,
            meter: Arc::new(Mutex::new(AudioMeter::default())),
            device_sample_rate: device_sr,
            flush_requested,
        })
    }

    pub fn clock(&self) -> &MasterClock {
        &self.clock
    }

    pub fn sample_rate(&self) -> u32 {
        self.device_sample_rate
    }

    pub fn meter(&self) -> AudioMeter {
        self.meter.lock().map(|g| *g).unwrap_or_default()
    }

    /// Requests the audio callback to drain buffered samples immediately (e.g. on seek).
    pub fn request_flush(&self) {
        self.flush_requested.store(true, Ordering::Release);
    }

    /// Returns `true` while a flush request is still waiting for the audio callback to drain.
    pub fn is_flush_pending(&self) -> bool {
        self.flush_requested.load(Ordering::Acquire)
    }

    /// Resets stateful per-clip DSP filter histories (call on seek/flush).
    pub fn reset_dsp_states(&mut self) {
        self.mixer.reset_dsp_states();
    }

    /// Mixes and pushes stereo samples into the lock-free ring buffer up to available capacity.
    /// Returns the number of stereo frames pushed.
    /// Returns `0` while a flush is pending so new samples never interleave with stale buffered audio.
    pub fn pump_from_clips(&mut self, clips: &[AudioTrackClip], timeline_cursor_sec: f64) -> usize {
        if self.flush_requested.load(Ordering::Acquire) {
            return 0;
        }
        let free_samples = self.producer.vacant_len() & !1;
        if free_samples < 256 {
            return 0;
        }
        let max_chunk_samples = free_samples.min(4096);
        let mut scratch = vec![0.0_f32; max_chunk_samples];
        let m = self.mixer.mix_block(clips, timeline_cursor_sec, &mut scratch);
        if let Ok(mut g) = self.meter.lock() {
            *g = m;
        }
        let pushed = self.producer.push_slice(&scratch);
        pushed / 2
    }
}
