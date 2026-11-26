pub mod export;
pub use export::{ExportError, ExportStats, VideoExporter};

use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReelWorkspace {
    pub timeline: Timeline,
    pub current_time: f64,
    pub is_playing: bool,
    pub is_looping: bool,
    pub selected_track: usize,
    pub selected_clip_id: Option<Uuid>,
}

impl Default for ReelWorkspace {
    fn default() -> Self {
        Self {
            timeline: Timeline::default(),
            current_time: 0.0,
            is_playing: false,
            is_looping: false,
            selected_track: 1, // Track video utama default
            selected_clip_id: None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Timeline {
    pub duration: f64,
    pub fps: u32,
    pub tracks: Vec<TimelineTrack>,
}

impl Default for Timeline {
    fn default() -> Self {
        Self {
            duration: 15.0,
            fps: 30,
            tracks: vec![
                TimelineTrack {
                    id: Uuid::new_v4(),
                    name: "Teks / Subtitle".to_string(),
                    kind: TrackKind::Text,
                    clips: Vec::new(),
                },
                TimelineTrack {
                    id: Uuid::new_v4(),
                    name: "Video Utama".to_string(),
                    kind: TrackKind::Video,
                    clips: Vec::new(),
                },
                TimelineTrack {
                    id: Uuid::new_v4(),
                    name: "Audio / Musik".to_string(),
                    kind: TrackKind::Audio,
                    clips: Vec::new(),
                },
            ],
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TrackKind {
    Video,
    Audio,
    Text,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TimelineTrack {
    pub id: Uuid,
    pub name: String,
    pub kind: TrackKind,
    pub clips: Vec<TimelineClip>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TimelineClip {
    pub id: Uuid,
    pub asset_id: Option<Uuid>, // Merujuk ke SharedAsset / RealMediaAsset
    pub name: String,
    pub start_time: f64,        // Posisi mulai pada timeline (detik)
    pub duration: f64,          // Durasi pada timeline (detik)
    pub in_point: f64,          // Titik mulai dari file sumber asli (detik)
    pub speed: f64,             // Kecepatan putar (default 1.0)
    pub volume: f32,            // 0.0 - 1.0
    #[serde(default)]
    pub muted: bool,
    #[serde(default)]
    pub reversed: bool,
    pub scale: f32,             // 0.1 - 5.0 (default 1.0)
    pub position_x: f32,        // Offset posisi horizontal
    pub position_y: f32,        // Offset posisi vertikal
    pub opacity: f32,           // 0.0 - 1.0 (default 1.0)
    pub text_content: Option<String>,
    #[serde(default)]
    pub keyframes: Vec<rona_core::scene::Keyframe>,
    #[serde(default)]
    pub param_values: std::collections::HashMap<String, serde_json::Value>,
}

impl TimelineClip {
    pub fn new_video(name: String, asset_id: Option<Uuid>, duration: f64) -> Self {
        Self {
            id: Uuid::new_v4(),
            asset_id,
            name,
            start_time: 0.0,
            duration,
            in_point: 0.0,
            speed: 1.0,
            volume: 1.0,
            muted: false,
            reversed: false,
            scale: 1.0,
            position_x: 0.0,
            position_y: 0.0,
            opacity: 1.0,
            text_content: None,
            keyframes: Vec::new(),
            param_values: std::collections::HashMap::new(),
        }
    }

    /// Mengevaluasi `(scale, position_x, position_y, opacity)` pada waktu timeline tertentu.
    pub fn eval_transform(&self, timeline_time: f64) -> (f32, f32, f32, f32) {
        if self.keyframes.is_empty() {
            return (self.scale, self.position_x, self.position_y, self.opacity);
        }
        let local_t = (timeline_time - self.start_time).clamp(0.0, self.duration);
        let tf = rona_core::scene::eval_keyframes(&self.keyframes, local_t, self.duration);
        (tf.scale_x, tf.x, tf.y, tf.opacity)
    }

    /// Mengecek apakah ada keyframe di sekitar `local_t` (toleransi 0.05 detik).
    pub fn has_keyframe_near(&self, local_t: f64) -> bool {
        self.keyframes.iter().any(|k| (k.time - local_t).abs() <= 0.05)
    }

    /// Menambah atau memperbarui keyframe pada waktu lokal klip `local_t`.
    pub fn upsert_keyframe_at(
        &mut self,
        local_t: f64,
        scale: f32,
        pos_x: f32,
        pos_y: f32,
        opacity: f32,
    ) {
        let clamped_t = local_t.clamp(0.0, self.duration);
        if let Some(existing) = self
            .keyframes
            .iter_mut()
            .find(|k| (k.time - clamped_t).abs() <= 0.05)
        {
            existing.scale_x = Some(scale);
            existing.scale_y = Some(scale);
            existing.x = Some(pos_x);
            existing.y = Some(pos_y);
            existing.opacity = Some(opacity);
            return;
        }
        self.keyframes.push(rona_core::scene::Keyframe {
            time: clamped_t,
            from_end: false,
            x: Some(pos_x),
            y: Some(pos_y),
            scale_x: Some(scale),
            scale_y: Some(scale),
            rotation_deg: None,
            skew_x: None,
            skew_y: None,
            opacity: Some(opacity),
            trim_start: None,
            trim_end: None,
            clip_left: None,
            clip_right: None,
            clip_top: None,
            clip_bottom: None,
            easing: rona_core::scene::EasingKind::EaseInOut,
        });
        self.keyframes.sort_by(|a, b| a.time.total_cmp(&b.time));
    }

    /// Menghapus keyframe di sekitar `local_t` (toleransi 0.05 detik).
    pub fn remove_keyframe_near(&mut self, local_t: f64) -> bool {
        let before = self.keyframes.len();
        self.keyframes.retain(|k| (k.time - local_t).abs() > 0.05);
        self.keyframes.len() != before
    }

    /// Menghitung timestamp sumber video untuk waktu timeline tertentu
    pub fn source_timestamp_at(&self, timeline_time: f64) -> f64 {
        let offset = (timeline_time - self.start_time).clamp(0.0, self.duration);
        if self.reversed {
            self.in_point + ((self.duration - offset).max(0.0) * self.speed)
        } else {
            self.in_point + (offset * self.speed)
        }
    }

    /// Apakah klip mencakup titik waktu timeline tertentu
    pub fn contains_time(&self, timeline_time: f64) -> bool {
        timeline_time >= self.start_time && timeline_time < (self.start_time + self.duration)
    }
}

impl Timeline {
    /// Menghitung ulang total durasi dari semua klip di seluruh track
    pub fn recalculate_duration(&mut self) -> f64 {
        let max_end = self
            .tracks
            .iter()
            .flat_map(|t| t.clips.iter())
            .map(|c| c.start_time + c.duration)
            .fold(0.0, f64::max);
        self.duration = max_end.max(5.0); // Minimal 5 detik
        self.duration
    }

    /// Menambahkan klip ke track tertentu
    pub fn add_clip(&mut self, track_idx: usize, mut clip: TimelineClip) -> Uuid {
        if let Some(track) = self.tracks.get_mut(track_idx) {
            // Tempatkan di ujung klip terakhir atau start_time yang ditentukan
            if track.clips.is_empty() {
                clip.start_time = 0.0;
            } else {
                let last_end = track.clips.iter().map(|c| c.start_time + c.duration).fold(0.0, f64::max);
                clip.start_time = last_end;
            }
            let clip_id = clip.id;
            track.clips.push(clip);
            self.recalculate_duration();
            clip_id
        } else {
            Uuid::nil()
        }
    }

    /// Membagi klip (Split / Pisah Klip) di titik waktu `split_time`
    pub fn split_clip(&mut self, track_idx: usize, clip_id: Uuid, split_time: f64) -> Result<(Uuid, Uuid), String> {
        let track = self.tracks.get_mut(track_idx).ok_or_else(|| "Track tidak ditemukan".to_string())?;
        
        let clip_pos = track.clips.iter().position(|c| c.id == clip_id)
            .ok_or_else(|| "Klip tidak ditemukan".to_string())?;
        
        let original = &track.clips[clip_pos];
        if split_time <= original.start_time || split_time >= (original.start_time + original.duration) {
            return Err("Titik pisah berada di luar durasi klip".to_string());
        }

        let left_duration = split_time - original.start_time;
        let right_duration = original.duration - left_duration;
        let right_in_point = original.in_point + (left_duration * original.speed);

        let mut left_clip = original.clone();
        left_clip.duration = left_duration;

        let right_clip = TimelineClip {
            id: Uuid::new_v4(),
            asset_id: original.asset_id,
            name: format!("{}_part2", original.name),
            start_time: split_time,
            duration: right_duration,
            in_point: right_in_point,
            speed: original.speed,
            volume: original.volume,
            muted: original.muted,
            reversed: original.reversed,
            scale: original.scale,
            position_x: original.position_x,
            position_y: original.position_y,
            opacity: original.opacity,
            text_content: original.text_content.clone(),
            keyframes: Vec::new(),
            param_values: original.param_values.clone(),
        };

        let left_id = left_clip.id;
        let right_id = right_clip.id;

        track.clips[clip_pos] = left_clip;
        track.clips.insert(clip_pos + 1, right_clip);
        self.recalculate_duration();

        Ok((left_id, right_id))
    }

    /// Menghapus klip berdasarkan ID
    pub fn delete_clip(&mut self, track_idx: usize, clip_id: Uuid) -> bool {
        if let Some(track) = self.tracks.get_mut(track_idx) {
            let initial_len = track.clips.len();
            track.clips.retain(|c| c.id != clip_id);
            if track.clips.len() != initial_len {
                self.recalculate_duration();
                return true;
            }
        }
        false
    }

    /// Menggandakan klip (Duplicate)
    pub fn duplicate_clip(&mut self, track_idx: usize, clip_id: Uuid) -> Option<Uuid> {
        let track = self.tracks.get_mut(track_idx)?;
        let clip_pos = track.clips.iter().position(|c| c.id == clip_id)?;
        let original = track.clips[clip_pos].clone();
        
        let new_id = Uuid::new_v4();
        let dup_clip = TimelineClip {
            id: new_id,
            asset_id: original.asset_id,
            name: format!("{}_copy", original.name),
            start_time: original.start_time + original.duration,
            duration: original.duration,
            in_point: original.in_point,
            speed: original.speed,
            volume: original.volume,
            muted: original.muted,
            reversed: original.reversed,
            scale: original.scale,
            position_x: original.position_x,
            position_y: original.position_y,
            opacity: original.opacity,
            text_content: original.text_content.clone(),
            keyframes: Vec::new(),
            param_values: original.param_values.clone(),
        };

        track.clips.insert(clip_pos + 1, dup_clip);
        self.recalculate_duration();
        Some(new_id)
    }

    /// Menggeser posisi awal klip pada track
    pub fn move_clip(&mut self, track_idx: usize, clip_id: Uuid, new_start_time: f64) -> bool {
        if let Some(track) = self.tracks.get_mut(track_idx) {
            if let Some(clip) = track.clips.iter_mut().find(|c| c.id == clip_id) {
                clip.start_time = new_start_time.max(0.0);
                self.recalculate_duration();
                return true;
            }
        }
        false
    }

    /// Mengatur trim kiri/kanan klip pada track
    pub fn trim_clip(
        &mut self,
        track_idx: usize,
        clip_id: Uuid,
        new_start_time: f64,
        new_duration: f64,
        new_in_point: f64,
    ) -> bool {
        if let Some(track) = self.tracks.get_mut(track_idx) {
            if let Some(clip) = track.clips.iter_mut().find(|c| c.id == clip_id) {
                clip.start_time = new_start_time.max(0.0);
                clip.duration = new_duration.max(0.2);
                clip.in_point = new_in_point.max(0.0);
                self.recalculate_duration();
                return true;
            }
        }
        false
    }

    /// Mencari klip video aktif pada titik waktu tertentu
    pub fn find_active_video_clip(&self, time: f64) -> Option<(&TimelineClip, f64)> {
        // Track 1 adalah Track Video Utama
        let video_track = self.tracks.iter().find(|t| t.kind == TrackKind::Video)?;
        for clip in &video_track.clips {
            if clip.contains_time(time) {
                let src_time = clip.source_timestamp_at(time);
                return Some((clip, src_time));
            }
        }
        None
    }
}

pub struct ReelEngine;

impl ReelEngine {
    pub fn calculate_total_duration(timeline: &Timeline) -> f64 {
        timeline
            .tracks
            .iter()
            .flat_map(|t| t.clips.iter())
            .map(|c| c.start_time + c.duration)
            .fold(0.0, f64::max)
    }
}
