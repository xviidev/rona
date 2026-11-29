use rona_core::{Rona, RonaBody, RonaPackage};
use rona_media::VideoEncoderCodec;
use rona_render::{FrameProvider, RenderEngine};

struct StreamSlot {
    asset_id: uuid::Uuid,
    width: u32,
    height: u32,
    fit_tag: u8,
    last_mt: f64,
    last_frame: std::sync::Arc<Vec<u8>>,
    eof: bool,
    last_used: u64,
    reader: ClipFrameReader,
}

fn fit_tag_of(fit: rona_core::MediaFit) -> u8 {
    match fit {
        rona_core::MediaFit::Contain => 0,
        rona_core::MediaFit::Cover => 1,
        rona_core::MediaFit::Fill | rona_core::MediaFit::None => 2,
    }
}

/// Penyedia frame video untuk `RenderEngine::render_rona` dengan multi-stream `ClipFrameReader` + cache frame + fallback seek.
pub struct ReelFrameProvider {
    pub asset_paths: std::collections::HashMap<uuid::Uuid, PathBuf>,
    clip_meta: std::collections::HashMap<uuid::Uuid, (uuid::Uuid, f64, f64, f64, f64, bool)>,
    clips_by_id: std::collections::HashMap<uuid::Uuid, Rona>,
    ordered_video_clips: Vec<(uuid::Uuid, f64, f64)>,
    fps: u32,
    streams: Vec<StreamSlot>,
    recent_frames: Vec<((uuid::Uuid, u32, u32, u8, i64), std::sync::Arc<Vec<u8>>)>,
    use_seq: u64,
}

impl ReelFrameProvider {
    pub fn new(asset_paths: std::collections::HashMap<uuid::Uuid, PathBuf>) -> Self {
        Self {
            asset_paths,
            clip_meta: std::collections::HashMap::new(),
            clips_by_id: std::collections::HashMap::new(),
            ordered_video_clips: Vec::new(),
            fps: 30,
            streams: Vec::new(),
            recent_frames: Vec::new(),
            use_seq: 0,
        }
    }

    /// Mendaftarkan metadata klip timeline agar streaming & `sample_transition_pair` berjalan cepat dan akurat.
    pub fn with_workspace(mut self, workspace: &crate::ReelWorkspace) -> Self {
        self.fps = workspace
            .root
            .canvas
            .as_ref()
            .map(|c| c.fps.max(1))
            .unwrap_or(30);
        for track in &workspace.root.children {
            for clip in &track.children {
                if let Some(aid) = crate::clip_asset_id(clip) {
                    let dur = crate::clip_duration(clip);
                    self.clip_meta.insert(
                        clip.id,
                        (
                            aid,
                            clip.timing.start,
                            dur,
                            crate::clip_in_point(clip).max(0.0),
                            crate::clip_speed(clip).max(0.05),
                            crate::clip_reversed(clip),
                        ),
                    );
                    if matches!(clip.body, RonaBody::Video { .. } | RonaBody::Image { .. }) {
                        self.clips_by_id.insert(clip.id, clip.clone());
                        self.ordered_video_clips
                            .push((clip.id, clip.timing.start, clip.timing.start + dur));
                    }
                }
            }
        }
        self.ordered_video_clips
            .sort_by(|a, b| a.1.total_cmp(&b.1));
        self
    }

    fn cache_recent(
        &mut self,
        key: (uuid::Uuid, u32, u32, u8, i64),
        buf: std::sync::Arc<Vec<u8>>,
    ) {
        if let Some((_, existing)) = self.recent_frames.iter_mut().find(|(k, _)| *k == key) {
            *existing = buf;
            return;
        }
        if self.recent_frames.len() >= 48 {
            self.recent_frames.remove(0);
        }
        self.recent_frames.push((key, buf));
    }

    fn sample_clip_shared(
        &mut self,
        clip_id: uuid::Uuid,
        timeline_time: f64,
        width: u32,
        height: u32,
    ) -> Option<std::sync::Arc<Vec<u8>>> {
        let (aid, start, dur, in_pt, speed, reversed) = *self.clip_meta.get(&clip_id)?;
        let local_t = (timeline_time - start).clamp(0.0, dur);
        let media_t = if reversed {
            (in_pt + (dur - local_t).max(0.0) * speed).max(0.0)
        } else {
            in_pt + local_t * speed
        };
        self.sample_video_frame_shared(aid, media_t, width, height)
    }

    fn sample_shared_internal(
        &mut self,
        asset_id: uuid::Uuid,
        media_time: f64,
        width: u32,
        height: u32,
        fit: rona_core::MediaFit,
    ) -> Option<std::sync::Arc<Vec<u8>>> {
        let mt = media_time.max(0.0);
        let fps = self.fps.max(1) as f64;
        let frame_step = 1.0 / fps;
        let bucket = (mt * fps).round() as i64;
        let ftag = fit_tag_of(fit);
        let rkey = (asset_id, width, height, ftag, bucket);

        if let Some((_, cached)) = self.recent_frames.iter().find(|(k, _)| *k == rkey) {
            return Some(std::sync::Arc::clone(cached));
        }

        self.use_seq += 1;
        let seq = self.use_seq;

        let exact_idx = self.streams.iter().position(|s| {
            s.asset_id == asset_id
                && s.width == width
                && s.height == height
                && s.fit_tag == ftag
                && ((mt - s.last_mt).abs() <= frame_step * 0.45
                    || (s.eof && mt >= s.last_mt - 0.002))
        });
        if let Some(idx) = exact_idx {
            self.streams[idx].last_used = seq;
            let frame = std::sync::Arc::clone(&self.streams[idx].last_frame);
            self.cache_recent(rkey, std::sync::Arc::clone(&frame));
            return Some(frame);
        }

        let forward_idx = self
            .streams
            .iter()
            .enumerate()
            .filter(|(_, s)| {
                s.asset_id == asset_id
                    && s.width == width
                    && s.height == height
                    && s.fit_tag == ftag
                    && !s.eof
                    && mt > s.last_mt
                    && (mt - s.last_mt) <= frame_step * 16.0
            })
            .min_by(|(_, a), (_, b)| (mt - a.last_mt).total_cmp(&(mt - b.last_mt)))
            .map(|(i, _)| i);

        if let Some(idx) = forward_idx {
            let slot = &mut self.streams[idx];
            slot.last_used = seq;
            let steps = (((mt - slot.last_mt) / frame_step).round() as usize).max(1);
            let mut updated: Option<Vec<u8>> = None;
            for _ in 0..steps {
                if let Some(frame) = slot.reader.next_frame() {
                    if let Some(ref mut buf) = updated {
                        buf.copy_from_slice(frame);
                    } else {
                        updated = Some(frame.to_vec());
                    }
                    slot.last_mt += frame_step;
                } else {
                    slot.eof = true;
                    break;
                }
            }
            if let Some(buf) = updated {
                slot.last_frame = std::sync::Arc::new(buf);
            }
            let frame = std::sync::Arc::clone(&slot.last_frame);
            self.cache_recent(rkey, std::sync::Arc::clone(&frame));
            return Some(frame);
        }

        let path = self.asset_paths.get(&asset_id)?.clone();
        let is_reverse_seek = self.streams.iter().any(|s| {
            s.asset_id == asset_id
                && s.width == width
                && s.height == height
                && s.fit_tag == ftag
                && mt < s.last_mt - frame_step * 0.45
        });
        if is_reverse_seek {
            let win_start = (mt - 1.0 + frame_step).max(0.0);
            let win_dur = (mt - win_start + frame_step * 2.0).max(frame_step * 2.0);
            if let Some(mut reader) = ClipFrameReader::open_with_fit(
                &path,
                win_start,
                win_dur,
                1.0,
                false,
                false,
                width,
                height,
                self.fps,
                fit,
            ) {
                let max_frames = ((win_dur * fps).ceil() as usize).clamp(1, 40);
                let mut target_frame: Option<std::sync::Arc<Vec<u8>>> = None;
                for i in 0..max_frames {
                    let ft = win_start + i as f64 * frame_step;
                    let Some(raw) = reader.next_frame() else {
                        break;
                    };
                    let arc = std::sync::Arc::new(raw.to_vec());
                    let f_bucket = (ft * fps).round() as i64;
                    self.cache_recent((asset_id, width, height, ftag, f_bucket), std::sync::Arc::clone(&arc));
                    if (ft - mt).abs() <= frame_step * 0.6 || f_bucket == bucket {
                        target_frame = Some(arc);
                    }
                }
                if let Some(found) = target_frame {
                    return Some(found);
                }
            }
        }
        if let Some(mut reader) = ClipFrameReader::open_with_fit(
            &path,
            mt,
            300.0,
            1.0,
            false,
            false,
            width,
            height,
            self.fps,
            fit,
        ) {
            if let Some(first) = reader.next_frame() {
                let frame = std::sync::Arc::new(first.to_vec());
                if self.streams.len() >= 6 {
                    if let Some(lru_idx) = self
                        .streams
                        .iter()
                        .enumerate()
                        .min_by_key(|(_, s)| s.last_used)
                        .map(|(i, _)| i)
                    {
                        self.streams.remove(lru_idx);
                    }
                }
                self.streams.push(StreamSlot {
                    asset_id,
                    width,
                    height,
                    fit_tag: ftag,
                    last_mt: mt,
                    last_frame: std::sync::Arc::clone(&frame),
                    eof: false,
                    last_used: seq,
                    reader,
                });
                self.cache_recent(rkey, std::sync::Arc::clone(&frame));
                return Some(frame);
            }
        }

        if let Ok(decoded) = rona_media::VideoDecoder::decode_frame_at(&path, mt, width, height) {
            let arc = std::sync::Arc::new(decoded);
            self.cache_recent(rkey, std::sync::Arc::clone(&arc));
            return Some(arc);
        }
        None
    }
}

impl FrameProvider for ReelFrameProvider {
    fn sample_video_frame(
        &mut self,
        asset_id: uuid::Uuid,
        media_time: f64,
        width: u32,
        height: u32,
    ) -> Option<Vec<u8>> {
        self.sample_shared_internal(
            asset_id,
            media_time,
            width,
            height,
            rona_core::MediaFit::Contain,
        )
        .map(|a| (*a).clone())
    }

    fn sample_video_frame_shared(
        &mut self,
        asset_id: uuid::Uuid,
        media_time: f64,
        width: u32,
        height: u32,
    ) -> Option<std::sync::Arc<Vec<u8>>> {
        self.sample_shared_internal(
            asset_id,
            media_time,
            width,
            height,
            rona_core::MediaFit::Contain,
        )
    }

    fn sample_video_frame_fit(
        &mut self,
        asset_id: uuid::Uuid,
        media_time: f64,
        width: u32,
        height: u32,
        fit: rona_core::MediaFit,
    ) -> Option<std::sync::Arc<Vec<u8>>> {
        self.sample_shared_internal(asset_id, media_time, width, height, fit)
    }

    fn sample_transition_pair(
        &mut self,
        target_a: Option<uuid::Uuid>,
        target_b: Option<uuid::Uuid>,
        timeline_time: f64,
        width: u32,
        height: u32,
    ) -> Option<(Vec<u8>, Vec<u8>)> {
        self.sample_transition_pair_shared(target_a, target_b, timeline_time, width, height)
            .map(|(a, b)| ((*a).clone(), (*b).clone()))
    }

    fn sample_transition_pair_shared(
        &mut self,
        target_a: Option<uuid::Uuid>,
        target_b: Option<uuid::Uuid>,
        timeline_time: f64,
        width: u32,
        height: u32,
    ) -> Option<(std::sync::Arc<Vec<u8>>, std::sync::Arc<Vec<u8>>)> {
        let cid_a = target_a.or_else(|| {
            self.ordered_video_clips
                .iter()
                .rev()
                .find(|(_, s, _)| *s <= timeline_time)
                .map(|(id, _, _)| *id)
        })?;
        let cid_b = target_b.or_else(|| {
            self.ordered_video_clips
                .iter()
                .find(|(id, _, e)| *id != cid_a && *e > timeline_time)
                .map(|(id, _, _)| *id)
        })?;
        let mut buf_a = self.sample_clip_shared(cid_a, timeline_time, width, height)?;
        let mut buf_b = self.sample_clip_shared(cid_b, timeline_time, width, height)?;

        let render_transformed = |fp: &mut Self, cid: uuid::Uuid, raw: std::sync::Arc<Vec<u8>>| -> std::sync::Arc<Vec<u8>> {
            let Some(clip) = fp.clips_by_id.get(&cid).cloned() else {
                return raw;
            };
            let has_xform = !clip.style.filters.is_empty()
                || !clip.style.masks.is_empty()
                || !clip.anim.is_empty()
                || (clip.placement.scale_x - 1.0).abs() > 1e-3
                || (clip.placement.scale_y - 1.0).abs() > 1e-3
                || clip.placement.x.abs() > 0.5
                || clip.placement.y.abs() > 0.5
                || clip.placement.rotation_deg.abs() > 0.05;
            if !has_xform {
                return raw;
            }
            let dur = crate::clip_duration(&clip);
            let clamped_t = timeline_time.clamp(clip.timing.start, (clip.timing.start + dur - 1e-4).max(clip.timing.start));
            let mut tmp_clip = clip.clone();
            tmp_clip.timing.start = 0.0;
            tmp_clip.timing.duration = Some(dur);
            let local_t = (clamped_t - clip.timing.start).clamp(0.0, (dur - 1e-4).max(0.0));
            let plan = rona_core::evaluate_rona(&tmp_clip, local_t, &std::collections::HashMap::new());
            if let Ok(rendered) = rona_render::render_plan_rgba_scaled_with_frames(
                &plan,
                width,
                height,
                width,
                height,
                Some("#000000"),
                &[],
                &fp.asset_paths.clone(),
                &[],
                Some(fp),
            ) {
                std::sync::Arc::new(rendered)
            } else {
                raw
            }
        };

        buf_a = render_transformed(self, cid_a, buf_a);
        buf_b = render_transformed(self, cid_b, buf_b);
        Some((buf_a, buf_b))
    }
}
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Instant;

#[derive(Debug, thiserror::Error)]
pub enum ExportError {
    #[error("Gagal menjalankan FFmpeg: {0}")]
    ProcessSpawn(std::io::Error),
    #[error("Gagal menulis frame ke FFmpeg stdin: {0}")]
    PipeWrite(std::io::Error),
    #[error("Proses encoding FFmpeg gagal dengan status: {0}")]
    ProcessFailed(String),
}

#[derive(Debug, Clone)]
pub struct ExportStats {
    pub total_frames: u32,
    pub elapsed_seconds: f64,
    pub fps: f64,
    pub encoder_used: &'static str,
}

pub struct VideoExporter;

impl VideoExporter {
    /// Mengekspor dokumen `Rona` ke file MP4 dengan akselerasi hardware melalui `rona-render`.
    pub fn export_rona_mp4<P: AsRef<Path>, F: Fn(u32, u32, f64)>(
        root: &Rona,
        duration_seconds: f64,
        output_path: P,
        progress_cb: F,
    ) -> Result<ExportStats, ExportError> {
        let canvas = root.canvas.clone().unwrap_or_default();
        let width = canvas.width.max(64);
        let height = canvas.height.max(64);
        let fps = canvas.fps.max(1);
        let total_frames = (duration_seconds * fps as f64).ceil() as u32;

        let encoder = VideoEncoderCodec::detect_best();
        let encoder_name = encoder.ffmpeg_name();
        tracing::info!(
            "Memulai ekspor video MP4 (Rona-Native): {}x{} @ {}fps, {} frame menggunakan {}",
            width, height, fps, total_frames, encoder.display_name()
        );

        let mut cmd = Command::new("ffmpeg");
        cmd.arg("-y")
            .arg("-f").arg("rawvideo")
            .arg("-vcodec").arg("rawvideo")
            .arg("-s").arg(format!("{}x{}", width, height))
            .arg("-pix_fmt").arg("rgba")
            .arg("-r").arg(fps.to_string())
            .arg("-i").arg("-")
            .arg("-c:v").arg(encoder_name)
            .arg("-pix_fmt").arg("yuv420p");

        if encoder == VideoEncoderCodec::CpuLibx264 {
            cmd.arg("-preset").arg("veryfast");
        }

        cmd.arg(output_path.as_ref())
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null());

        let mut child = cmd.spawn().map_err(ExportError::ProcessSpawn)?;
        let mut stdin = child.stdin.take().expect("Gagal membuka stdin FFmpeg");

        let render_engine = RenderEngine::new(width, height);
        let start_time = Instant::now();
        let empty_assets = std::collections::HashMap::new();

        for frame_idx in 0..total_frames {
            let timestamp = frame_idx as f64 / fps as f64;
            let frame_buffer = render_engine
                .render_rona(root, timestamp, Some("#121214"), &[], &empty_assets, &[], None)
                .unwrap_or_else(|_| vec![0u8; (width * height * 4) as usize]);

            stdin.write_all(&frame_buffer).map_err(ExportError::PipeWrite)?;

            let elapsed = start_time.elapsed().as_secs_f64();
            progress_cb(frame_idx + 1, total_frames, elapsed);
        }

        // Tutup pipe stdin agar FFmpeg melakukan finalisasi container MP4
        drop(stdin);

        let status = child.wait().map_err(ExportError::ProcessSpawn)?;
        if !status.success() {
            return Err(ExportError::ProcessFailed(status.to_string()));
        }

        let total_elapsed = start_time.elapsed().as_secs_f64();
        let render_fps = total_frames as f64 / total_elapsed.max(0.001);

        tracing::info!(
            "Ekspor video selesai dalam {:.2} detik ({:.1} fps render speed)!",
            total_elapsed, render_fps
        );

        Ok(ExportStats {
            total_frames,
            elapsed_seconds: total_elapsed,
            fps: render_fps,
            encoder_used: encoder.display_name(),
        })
    }

    /// Mengekspor hasil editing timeline nyata dari ReelWorkspace ke MP4
    /// dengan evaluasi transformasi, rotasi, keyframe, transisi, dan overlay
    /// yang konsisten dengan live preview.
    #[allow(clippy::too_many_arguments)]
    pub fn export_workspace_mp4<P: AsRef<Path>, F: Fn(u32, u32, f64)>(
        workspace: &crate::ReelWorkspace,
        asset_paths: &std::collections::HashMap<uuid::Uuid, PathBuf>,
        elements: &[RonaPackage],
        width: u32,
        height: u32,
        fps: u32,
        output_path: P,
        progress_cb: F,
    ) -> Result<ExportStats, ExportError> {
        let duration = workspace.duration().max(0.1);
        let total_frames = (duration * fps as f64).ceil() as u32;

        let encoder = VideoEncoderCodec::detect_best();
        let encoder_name = encoder.ffmpeg_name();
        tracing::info!(
            "Memulai ekspor MP4: {}x{} @ {}fps, {:.2}s ({} frame) via {}",
            width,
            height,
            fps,
            duration,
            total_frames,
            encoder.display_name()
        );

        let mut raw_clips: Vec<&Rona> = workspace
            .track(1)
            .map(|t| {
                t.children
                    .iter()
                    .filter(|c| matches!(c.body, RonaBody::Video { .. } | RonaBody::Image { .. }))
                    .collect()
            })
            .unwrap_or_default();
        raw_clips.sort_by(|a, b| a.timing.start.total_cmp(&b.timing.start));

        let mut video_clips = Vec::new();
        for clip in raw_clips {
            let dur = crate::clip_duration(clip);
            if dur <= 0.01 {
                continue;
            }
            let Some(asset_id) = crate::clip_asset_id(clip) else {
                continue;
            };
            let Some(path) = asset_paths.get(&asset_id) else {
                continue;
            };
            let is_image = matches!(clip.body, RonaBody::Image { .. })
                || path
                    .extension()
                    .and_then(|e| e.to_str())
                    .map(|ext| {
                        matches!(
                            ext.to_ascii_lowercase().as_str(),
                            "png" | "jpg" | "jpeg" | "webp" | "bmp"
                        )
                    })
                    .unwrap_or(false);

            video_clips.push(ExportVideoClip {
                clip: clip.clone(),
                path: path.clone(),
                start: clip.timing.start,
                duration: dur,
                in_point: crate::clip_in_point(clip).max(0.0),
                speed: crate::clip_speed(clip).max(0.05),
                is_image,
                reversed: crate::clip_reversed(clip),
            });
        }

        let needs_cpu_video_compositor = needs_full_compositor(workspace);

        if !needs_cpu_video_compositor {
            return export_workspace_ffmpeg_fast(
                workspace,
                &video_clips,
                elements,
                asset_paths,
                width,
                height,
                fps,
                duration,
                total_frames,
                encoder,
                output_path.as_ref(),
                progress_cb,
            );
        }

        let mut cmd = Command::new("ffmpeg");
        cmd.arg("-y")
            .arg("-f")
            .arg("rawvideo")
            .arg("-pix_fmt")
            .arg("rgba")
            .arg("-s")
            .arg(format!("{}x{}", width, height))
            .arg("-r")
            .arg(fps.to_string())
            .arg("-i")
            .arg("pipe:0");

        let mut input_idx = 1usize;
        let mut filter_parts = Vec::new();
        let mut audio_labels = Vec::new();

        // Audio dari Track 2 (Audio)
        if let Some(audio_track) = workspace.track(2) {
            for clip in &audio_track.children {
                let dur = crate::clip_duration(clip);
                let vol = crate::clip_volume(clip);
                if crate::clip_muted(clip) || dur <= 0.01 || vol <= 0.001 {
                    continue;
                }
                let Some(asset_id) = crate::clip_asset_id(clip) else {
                    continue;
                };
                let Some(path) = asset_paths.get(&asset_id) else {
                    continue;
                };
                let src_dur = dur * crate::clip_speed(clip).max(0.05);
                cmd.arg("-ss")
                    .arg(format!("{:.3}", crate::clip_in_point(clip).max(0.0)))
                    .arg("-t")
                    .arg(format!("{:.3}", src_dur))
                    .arg("-i")
                    .arg(path);

                let a_label = format!("[a{}]", audio_labels.len());
                let delay_ms = (clip.timing.start.max(0.0) * 1000.0).round() as u64;
                let mut chain = format!("[{}:a]asetpts=PTS-STARTPTS", input_idx);
                if let RonaBody::Audio {
                    speed,
                    fade_in,
                    fade_out,
                    pan,
                    ..
                } = &clip.body
                {
                    let sp = speed.clamp(0.25, 4.0);
                    if (sp - 1.0).abs() > 0.01 {
                        let mut rem = sp;
                        while rem > 2.0 {
                            chain.push_str(",atempo=2.0");
                            rem *= 0.5;
                        }
                        while rem < 0.5 {
                            chain.push_str(",atempo=0.5");
                            rem *= 2.0;
                        }
                        chain.push_str(&format!(",atempo={:.4}", rem));
                    }
                    if *fade_in > 0.01 {
                        chain.push_str(&format!(",afade=t=in:st=0:d={:.3}", fade_in));
                    }
                    if *fade_out > 0.01 && dur > *fade_out {
                        chain.push_str(&format!(
                            ",afade=t=out:st={:.3}:d={:.3}",
                            (dur - fade_out).max(0.0),
                            fade_out
                        ));
                    }
                    if pan.abs() > 0.01 {
                        let p = pan.clamp(-1.0, 1.0);
                        let l_gain = (1.0 - p).clamp(0.0, 1.0);
                        let r_gain = (1.0 + p).clamp(0.0, 1.0);
                        chain.push_str(&format!(
                            ",pan=stereo|c0={:.3}*c0|c1={:.3}*c1",
                            l_gain, r_gain
                        ));
                    }
                }
                chain.push_str(&format!(
                    ",volume={:.3},adelay={}|{}{}",
                    vol, delay_ms, delay_ms, a_label
                ));
                filter_parts.push(chain);
                audio_labels.push(a_label);
                input_idx += 1;
            }
        }

        // Audio bawaan dari klip Video di Track 1
        for vc in &video_clips {
            if vc.is_image || !has_audio_stream(&vc.path) {
                continue;
            }
            let is_muted = crate::clip_muted(&vc.clip);
            let vol = crate::clip_volume(&vc.clip);
            if is_muted || vol <= 0.001 {
                continue;
            }
            let src_dur = vc.duration * vc.speed;
            cmd.arg("-ss")
                .arg(format!("{:.3}", vc.in_point))
                .arg("-t")
                .arg(format!("{:.3}", src_dur))
                .arg("-i")
                .arg(&vc.path);

            let a_label = format!("[a{}]", audio_labels.len());
            let delay_ms = (vc.start.max(0.0) * 1000.0).round() as u64;
            let arev = if vc.reversed { ",areverse" } else { "" };
            filter_parts.push(format!(
                "[{}:a]asetpts=PTS-STARTPTS{},volume={:.3},adelay={}|{}{}",
                input_idx, arev, vol, delay_ms, delay_ms, a_label
            ));
            audio_labels.push(a_label);
            input_idx += 1;
        }

        let has_audio = !audio_labels.is_empty();
        if has_audio {
            if audio_labels.len() == 1 {
                filter_parts.push(format!("{}anull[outa]", audio_labels[0]));
            } else {
                filter_parts.push(format!(
                    "{}amix=inputs={}:duration=longest:dropout_transition=0,volume={}[outa]",
                    audio_labels.join(""),
                    audio_labels.len(),
                    audio_labels.len()
                ));
            }
            cmd.arg("-filter_complex").arg(filter_parts.join(";"));
        }

        cmd.arg("-map").arg("0:v");
        if has_audio {
            cmd.arg("-map")
                .arg("[outa]")
                .arg("-c:a")
                .arg("aac")
                .arg("-b:a")
                .arg("192k");
        }

        cmd.arg("-t")
            .arg(format!("{:.3}", duration))
            .arg("-c:v")
            .arg(encoder_name)
            .arg("-pix_fmt")
            .arg("yuv420p");

        if encoder == VideoEncoderCodec::CpuLibx264 {
            cmd.arg("-preset").arg("veryfast");
        }

        cmd.arg("-progress")
            .arg("pipe:1")
            .arg("-nostats")
            .arg(output_path.as_ref())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());

        let ws_snapshot = workspace.clone();
        let elements_snapshot = elements.to_vec();
        let assets_snapshot = asset_paths.clone();
        let start_time = Instant::now();
        let mut child = cmd.spawn().map_err(ExportError::ProcessSpawn)?;

        let mut stdin = child.stdin.take();
        let writer_handle = std::thread::spawn(move || {
            let Some(ref mut pipe) = stdin else {
                return;
            };
            let frame_bytes = (width * height * 4) as usize;
            let render_engine = RenderEngine::new(width, height);
            let mut frame_provider =
                ReelFrameProvider::new(assets_snapshot.clone()).with_workspace(&ws_snapshot);
            let font_bufs: Vec<Vec<u8>> = ws_snapshot
                .root
                .fonts
                .iter()
                .filter_map(|f| {
                    if !f.rel_path.is_empty() {
                        if let Some(bytes) = ws_snapshot.bundled_assets.get(&f.rel_path) {
                            return Some(bytes.clone());
                        }
                        if let Ok(bytes) = std::fs::read(&f.rel_path) {
                            return Some(bytes);
                        }
                    }
                    rona_render::load_font_family_bytes(&f.family, f.weight >= 600, f.italic)
                })
                .collect();
            let font_refs: Vec<&[u8]> = font_bufs.iter().map(|v| v.as_slice()).collect();

            struct PreSampledFrames {
                fps: f64,
                videos: std::collections::HashMap<(uuid::Uuid, i64, u32, u32, u8), std::sync::Arc<Vec<u8>>>,
                transitions: std::collections::HashMap<(Option<uuid::Uuid>, Option<uuid::Uuid>, i64), (std::sync::Arc<Vec<u8>>, std::sync::Arc<Vec<u8>>)>,
            }
            impl FrameProvider for PreSampledFrames {
                fn sample_video_frame(
                    &mut self,
                    asset_id: uuid::Uuid,
                    media_time: f64,
                    width: u32,
                    height: u32,
                ) -> Option<Vec<u8>> {
                    self.sample_video_frame_shared(asset_id, media_time, width, height)
                        .map(|a| (*a).clone())
                }
                fn sample_video_frame_shared(
                    &mut self,
                    asset_id: uuid::Uuid,
                    media_time: f64,
                    width: u32,
                    height: u32,
                ) -> Option<std::sync::Arc<Vec<u8>>> {
                    self.sample_video_frame_fit(
                        asset_id,
                        media_time,
                        width,
                        height,
                        rona_core::MediaFit::Contain,
                    )
                }
                fn sample_video_frame_fit(
                    &mut self,
                    asset_id: uuid::Uuid,
                    media_time: f64,
                    width: u32,
                    height: u32,
                    fit: rona_core::MediaFit,
                ) -> Option<std::sync::Arc<Vec<u8>>> {
                    let b = (media_time.max(0.0) * self.fps).round() as i64;
                    self.videos.get(&(asset_id, b, width, height, fit_tag_of(fit))).cloned()
                }
                fn sample_transition_pair(
                    &mut self,
                    target_a: Option<uuid::Uuid>,
                    target_b: Option<uuid::Uuid>,
                    timeline_time: f64,
                    _width: u32,
                    _height: u32,
                ) -> Option<(Vec<u8>, Vec<u8>)> {
                    self.sample_transition_pair_shared(target_a, target_b, timeline_time, _width, _height)
                        .map(|(a, b)| ((*a).clone(), (*b).clone()))
                }
                fn sample_transition_pair_shared(
                    &mut self,
                    target_a: Option<uuid::Uuid>,
                    target_b: Option<uuid::Uuid>,
                    timeline_time: f64,
                    _width: u32,
                    _height: u32,
                ) -> Option<(std::sync::Arc<Vec<u8>>, std::sync::Arc<Vec<u8>>)> {
                    let b = (timeline_time.max(0.0) * self.fps).round() as i64;
                    self.transitions.get(&(target_a, target_b, b)).cloned()
                }
            }

            let batch_size = std::thread::available_parallelism()
                .map(|n| n.get())
                .unwrap_or(4)
                .clamp(2, 4) as u32;
            let empty_params = std::collections::HashMap::new();
            let mut f = 0u32;
            while f < total_frames {
                let end_f = (f + batch_size).min(total_frames);
                let mut jobs: Vec<(rona_core::RenderPlan, PreSampledFrames)> =
                    Vec::with_capacity((end_f - f) as usize);
                for fi in f..end_f {
                    let t = fi as f64 / fps as f64;
                    let plan = rona_core::evaluate_rona(&ws_snapshot.root, t, &empty_params);
                    let mut pre = PreSampledFrames {
                        fps: fps as f64,
                        videos: std::collections::HashMap::new(),
                        transitions: std::collections::HashMap::new(),
                    };
                    for item in &plan.items {
                        match &item.body {
                            rona_core::ResolvedNodeBody::Video {
                                asset_id: Some(aid),
                                width: bw,
                                height: bh,
                                fit,
                                media_time,
                                ..
                            } => {
                                let base_w = bw.round().max(1.0) as u32;
                                let base_h = bh.round().max(1.0) as u32;
                                if let Some(buf) = frame_provider
                                    .sample_video_frame_fit(*aid, *media_time, base_w, base_h, *fit)
                                {
                                    let b = (media_time.max(0.0) * fps as f64).round() as i64;
                                    pre.videos.insert((*aid, b, base_w, base_h, fit_tag_of(*fit)), buf);
                                }
                                if matches!(
                                    plan.background,
                                    Some(rona_core::ResolvedCanvasBackground::BlurredSource { .. })
                                ) {
                                    let (bg_w, bg_h) = rona_render::blurred_bg_dims(width, height);
                                    if let Some(bg_buf) = frame_provider.sample_video_frame_fit(
                                        *aid,
                                        *media_time,
                                        bg_w,
                                        bg_h,
                                        rona_core::MediaFit::Cover,
                                    ) {
                                        let b = (media_time.max(0.0) * fps as f64).round() as i64;
                                        pre.videos.insert(
                                            (
                                                *aid,
                                                b,
                                                bg_w,
                                                bg_h,
                                                fit_tag_of(rona_core::MediaFit::Cover),
                                            ),
                                            bg_buf,
                                        );
                                    }
                                }
                            }
                            rona_core::ResolvedNodeBody::Transition {
                                target_a,
                                target_b,
                                ..
                            } => {
                                if let Some(pair) = frame_provider.sample_transition_pair_shared(
                                    *target_a,
                                    *target_b,
                                    plan.time,
                                    width,
                                    height,
                                ) {
                                    let b = (plan.time.max(0.0) * fps as f64).round() as i64;
                                    pre.transitions.insert((*target_a, *target_b, b), pair);
                                }
                            }
                            _ => {}
                        }
                    }
                    jobs.push((plan, pre));
                }

                let rendered_batch: Vec<Vec<u8>> = std::thread::scope(|s| {
                    let handles: Vec<_> = jobs
                        .into_iter()
                        .map(|(plan, mut pre)| {
                            let elems = &elements_snapshot;
                            let assets = &assets_snapshot;
                            let bundled = &ws_snapshot.bundled_assets;
                            let frefs = &font_refs;
                            let _ = &render_engine;
                            let bg_override = if plan.background.is_some() {
                                None
                            } else {
                                Some("#000000")
                            };
                            s.spawn(move || {
                                rona_render::render_plan_rgba_scaled_with_assets(
                                    &plan,
                                    width,
                                    height,
                                    width,
                                    height,
                                    bg_override,
                                    elems,
                                    assets,
                                    bundled,
                                    frefs,
                                    Some(&mut pre),
                                )
                                .unwrap_or_else(|_| vec![0u8; frame_bytes])
                            })
                        })
                        .collect();
                    handles
                        .into_iter()
                        .map(|h| h.join().unwrap_or_else(|_| vec![0u8; frame_bytes]))
                        .collect()
                });

                let mut broken = false;
                for rgba in rendered_batch {
                    if pipe.write_all(&rgba).is_err() {
                        broken = true;
                        break;
                    }
                }
                if broken {
                    break;
                }
                f = end_f;
            }
            let _ = pipe.flush();
            drop(stdin);
        });

        if let Some(stdout) = child.stdout.take() {
            let reader = BufReader::new(stdout);
            for line in reader.lines().map_while(Result::ok) {
                if let Some(val) = line.strip_prefix("frame=") {
                    if let Ok(cur_frame) = val.trim().parse::<u32>() {
                        let elapsed = start_time.elapsed().as_secs_f64();
                        progress_cb(cur_frame.min(total_frames), total_frames, elapsed);
                    }
                }
            }
        }

        let _ = writer_handle.join();

        let output = child.wait_with_output().map_err(ExportError::ProcessSpawn)?;
        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            return Err(ExportError::ProcessFailed(format!(
                "{}: {}",
                output.status,
                stderr.lines().last().unwrap_or("")
            )));
        }

        let total_elapsed = start_time.elapsed().as_secs_f64();
        let render_fps = total_frames as f64 / total_elapsed.max(0.001);
        progress_cb(total_frames, total_frames, total_elapsed);

        tracing::info!(
            "Ekspor cepat selesai dalam {:.2} detik ({:.1} fps) via {}!",
            total_elapsed,
            render_fps,
            encoder.display_name()
        );

        Ok(ExportStats {
            total_frames,
            elapsed_seconds: total_elapsed,
            fps: render_fps,
            encoder_used: encoder.display_name(),
        })
    }
}

struct ExportVideoClip {
    clip: Rona,
    path: PathBuf,
    start: f64,
    duration: f64,
    in_point: f64,
    speed: f64,
    is_image: bool,
    reversed: bool,
}

#[allow(clippy::too_many_arguments)]
fn export_workspace_ffmpeg_fast<F: Fn(u32, u32, f64)>(
    workspace: &crate::ReelWorkspace,
    video_clips: &[ExportVideoClip],
    elements: &[RonaPackage],
    asset_paths: &std::collections::HashMap<uuid::Uuid, PathBuf>,
    width: u32,
    height: u32,
    fps: u32,
    duration: f64,
    total_frames: u32,
    encoder: VideoEncoderCodec,
    output_path: &Path,
    progress_cb: F,
) -> Result<ExportStats, ExportError> {
    let encoder_name = encoder.ffmpeg_name();
    tracing::info!(
        "Memulai ekspor cepat FFmpeg native: {}x{} @ {}fps, {:.2}s ({} frame) via {}",
        width,
        height,
        fps,
        duration,
        total_frames,
        encoder.display_name()
    );

    let mut cmd = Command::new("ffmpeg");
    cmd.arg("-y");

    let mut input_idx = 0usize;
    let mut filter_parts = Vec::new();
    let mut concat_labels = Vec::new();
    let mut cursor = 0.0_f64;

    for vc in video_clips {
        if vc.start > cursor + 0.01 {
            let gap_idx = concat_labels.len();
            let gap_label = format!("[v{}]", gap_idx);
            filter_parts.push(format!(
                "color=c=#000000:s={}x{}:r={}:d={:.3},setsar=1,settb=AVTB,format=yuv420p{}",
                width,
                height,
                fps,
                vc.start - cursor,
                gap_label
            ));
            concat_labels.push(gap_label);
        }

        if vc.is_image {
            cmd.arg("-loop")
                .arg("1")
                .arg("-t")
                .arg(format!("{:.3}", vc.duration))
                .arg("-i")
                .arg(&vc.path);
        } else {
            let src_dur = vc.duration * vc.speed;
            cmd.arg("-ss")
                .arg(format!("{:.3}", vc.in_point))
                .arg("-t")
                .arg(format!("{:.3}", src_dur))
                .arg("-i")
                .arg(&vc.path);
        }

        let tf = crate::eval_clip_anim(&vc.clip, vc.start);
        let pts_expr = if (vc.speed - 1.0).abs() > 0.01 && !vc.is_image {
            format!("setpts=(PTS-STARTPTS)/{:.4}", vc.speed)
        } else {
            "setpts=PTS-STARTPTS".to_string()
        };
        let rev_filter = if vc.reversed && !vc.is_image {
            ",reverse"
        } else {
            ""
        };
        let hflip = if tf.scale_x < 0.0 { ",hflip" } else { "" };
        let vflip = if tf.scale_y < 0.0 { ",vflip" } else { "" };

        let sx = tf.scale_x.abs();
        let sy = tf.scale_y.abs();
        let doc_canvas = workspace.root.canvas.as_ref();
        let doc_w = doc_canvas.map(|c| c.width.max(1) as f32).unwrap_or(1080.0);
        let doc_h = doc_canvas.map(|c| c.height.max(1) as f32).unwrap_or(1920.0);
        let dx = tf.x * (width as f32 / doc_w);
        let dy = tf.y * (height as f32 / doc_h);
        let has_xform = (sx - 1.0).abs() > 0.01
            || (sy - 1.0).abs() > 0.01
            || dx.abs() > 0.5
            || dy.abs() > 0.5
            || tf.rotation_deg.abs() > 0.05;

        let out_label = format!("[v{}]", concat_labels.len());
        if !has_xform {
            filter_parts.push(format!(
                "[{}:v]{}{}{}{},scale={}:{}:force_original_aspect_ratio=decrease,pad={}:{}:(ow-iw)/2:(oh-ih)/2:color=#000000,setsar=1,fps={},settb=AVTB,format=yuv420p{}",
                input_idx, pts_expr, rev_filter, hflip, vflip, width, height, width, height, fps, out_label
            ));
        } else {
            let sw = ((width as f32 * sx).round() as i32).max(2) & !1;
            let sh = ((height as f32 * sy).round() as i32).max(2) & !1;
            let rot_filter = if tf.rotation_deg.abs() > 0.05 {
                let rad = tf.rotation_deg.to_radians();
                format!(
                    ",format=rgba,rotate={:.5}:ow='rotw({:.5})':oh='roth({:.5})':c=0x00000000",
                    rad, rad, rad
                )
            } else {
                String::new()
            };
            let fg_label = format!("[fg{}]", concat_labels.len());
            let bg_label = format!("[bg{}]", concat_labels.len());
            filter_parts.push(format!(
                "[{}:v]{}{}{}{},scale={}:{}:force_original_aspect_ratio=decrease,pad={}:{}:(ow-iw)/2:(oh-ih)/2:color=#000000,scale={}:{}{},setsar=1{}",
                input_idx,
                pts_expr,
                rev_filter,
                hflip,
                vflip,
                width,
                height,
                width,
                height,
                sw,
                sh,
                rot_filter,
                fg_label
            ));
            filter_parts.push(format!(
                "color=c=#000000:s={}x{}:r={}:d={:.3}{};{}{}overlay=x=(W-w)/2+({:.1}):y=(H-h)/2+({:.1}):shortest=1,fps={},settb=AVTB,format=yuv420p{}",
                width, height, fps, vc.duration, bg_label, bg_label, fg_label, dx, dy, fps, out_label
            ));
        }

        concat_labels.push(out_label);
        input_idx += 1;
        cursor = (vc.start + vc.duration).max(cursor);
    }

    if concat_labels.is_empty() || duration > cursor + 0.01 {
        let gap_label = format!("[v{}]", concat_labels.len());
        filter_parts.push(format!(
            "color=c=#000000:s={}x{}:r={}:d={:.3},setsar=1,settb=AVTB,format=yuv420p{}",
            width,
            height,
            fps,
            (duration - cursor).max(0.1),
            gap_label
        ));
        concat_labels.push(gap_label);
    }

    let overlay_clips: Vec<&Rona> = workspace
        .track(0)
        .map(|t| {
            t.children
                .iter()
                .filter(|c| crate::clip_duration(c) > 0.01)
                .collect()
        })
        .unwrap_or_default();

    let has_overlay = !overlay_clips.is_empty();
    fn has_any_anim(node: &Rona) -> bool {
        !node.anim.is_empty() || node.children.iter().any(has_any_anim)
    }
    let all_overlays_static = has_overlay
        && overlay_clips.iter().all(|c| {
            if has_any_anim(c) {
                return false;
            }
            if let RonaBody::ComponentRef { target_id, .. } = &c.body {
                return elements
                    .iter()
                    .find(|e| e.manifest.id == *target_id)
                    .is_some_and(|el| !has_any_anim(&el.root));
            }
            true
        });

    let mut temp_pngs: Vec<PathBuf> = Vec::new();
    let mut use_pipe_overlay = false;

    if all_overlays_static {
        filter_parts.push(format!(
            "{}concat=n={}:v=1:a=0[basev]",
            concat_labels.join(""),
            concat_labels.len()
        ));
        let render_engine = RenderEngine::new(width, height);
        let font_bufs: Vec<Vec<u8>> = workspace
            .root
            .fonts
            .iter()
            .filter(|f| !f.rel_path.is_empty())
            .filter_map(|f| std::fs::read(&f.rel_path).ok())
            .collect();
        let font_refs: Vec<&[u8]> = font_bufs.iter().map(|v| v.as_slice()).collect();
        let mut cur_label = "[basev]".to_string();
        for (idx, clip) in overlay_clips.iter().enumerate() {
            let mut single_track = workspace.track(0).unwrap().clone();
            single_track.children = vec![(*clip).clone()];
            let mid_t = clip.timing.start + crate::clip_duration(clip) * 0.5;
            if let Ok(rgba) = render_engine.render_rona(
                &single_track,
                mid_t,
                None,
                elements,
                asset_paths,
                &font_refs,
                None,
            ) {
                let png_path = std::env::temp_dir()
                    .join(format!("rona_ov_{}_{}.png", uuid::Uuid::new_v4(), idx));
                if rona_render::save_rgba_png(&png_path, &rgba, width, height).is_ok() {
                    cmd.arg("-i").arg(&png_path);
                    let ov_idx = input_idx;
                    input_idx += 1;
                    let start_t = clip.timing.start.max(0.0);
                    let end_t = start_t + crate::clip_duration(clip);
                    let next_label = if idx + 1 == overlay_clips.len() {
                        "[outv]".to_string()
                    } else {
                        format!("[ov_step_{idx}]")
                    };
                    filter_parts.push(format!(
                        "{}[{}:v]overlay=0:0:eof_action=repeat:enable='between(t,{:.3},{:.3})'{}",
                        cur_label, ov_idx, start_t, end_t, next_label
                    ));
                    cur_label = next_label;
                    temp_pngs.push(png_path);
                }
            }
        }
        if cur_label == "[basev]" {
            filter_parts.push("[basev]null[outv]".to_string());
        }
    } else if has_overlay {
        use_pipe_overlay = true;
        cmd.arg("-f")
            .arg("rawvideo")
            .arg("-pix_fmt")
            .arg("rgba")
            .arg("-s")
            .arg(format!("{}x{}", width, height))
            .arg("-r")
            .arg(fps.to_string())
            .arg("-i")
            .arg("pipe:0");
        let ov_idx = input_idx;
        input_idx += 1;
        filter_parts.push(format!(
            "{}concat=n={}:v=1:a=0[basev];[basev][{}:v]overlay=0:0:eof_action=pass[outv]",
            concat_labels.join(""),
            concat_labels.len(),
            ov_idx
        ));
    } else if concat_labels.len() == 1 {
        filter_parts.push(format!("{}null[outv]", concat_labels[0]));
    } else {
        filter_parts.push(format!(
            "{}concat=n={}:v=1:a=0[outv]",
            concat_labels.join(""),
            concat_labels.len()
        ));
    }

    let mut audio_labels = Vec::new();
    if let Some(audio_track) = workspace.track(2) {
        for clip in &audio_track.children {
            let dur = crate::clip_duration(clip);
            let vol = crate::clip_volume(clip);
            if crate::clip_muted(clip) || dur <= 0.01 || vol <= 0.001 {
                continue;
            }
            let Some(asset_id) = crate::clip_asset_id(clip) else {
                continue;
            };
            let Some(path) = asset_paths.get(&asset_id) else {
                continue;
            };
            let src_dur = dur * crate::clip_speed(clip).max(0.05);
            cmd.arg("-ss")
                .arg(format!("{:.3}", crate::clip_in_point(clip).max(0.0)))
                .arg("-t")
                .arg(format!("{:.3}", src_dur))
                .arg("-i")
                .arg(path);

            let a_label = format!("[a{}]", audio_labels.len());
            let delay_ms = (clip.timing.start.max(0.0) * 1000.0).round() as u64;
            filter_parts.push(format!(
                "[{}:a]asetpts=PTS-STARTPTS,volume={:.3},adelay={}|{}{}",
                input_idx, vol, delay_ms, delay_ms, a_label
            ));
            audio_labels.push(a_label);
            input_idx += 1;
        }
    }

    for vc in video_clips {
        if vc.is_image || !has_audio_stream(&vc.path) {
            continue;
        }
        let vol = crate::clip_volume(&vc.clip);
        if crate::clip_muted(&vc.clip) || vol <= 0.001 {
            continue;
        }
        let src_dur = vc.duration * vc.speed;
        cmd.arg("-ss")
            .arg(format!("{:.3}", vc.in_point))
            .arg("-t")
            .arg(format!("{:.3}", src_dur))
            .arg("-i")
            .arg(&vc.path);

        let a_label = format!("[a{}]", audio_labels.len());
        let delay_ms = (vc.start.max(0.0) * 1000.0).round() as u64;
        let arev = if vc.reversed { ",areverse" } else { "" };
        filter_parts.push(format!(
            "[{}:a]asetpts=PTS-STARTPTS{},volume={:.3},adelay={}|{}{}",
            input_idx, arev, vol, delay_ms, delay_ms, a_label
        ));
        audio_labels.push(a_label);
        input_idx += 1;
    }

    let has_audio = !audio_labels.is_empty();
    if has_audio {
        if audio_labels.len() == 1 {
            filter_parts.push(format!("{}anull[outa]", audio_labels[0]));
        } else {
            filter_parts.push(format!(
                "{}amix=inputs={}:duration=longest:dropout_transition=0,volume={}[outa]",
                audio_labels.join(""),
                audio_labels.len(),
                audio_labels.len()
            ));
        }
    }

    cmd.arg("-filter_complex")
        .arg(filter_parts.join(";"))
        .arg("-map")
        .arg("[outv]");

    if has_audio {
        cmd.arg("-map")
            .arg("[outa]")
            .arg("-c:a")
            .arg("aac")
            .arg("-b:a")
            .arg("192k");
    }

    cmd.arg("-t")
        .arg(format!("{:.3}", duration))
        .arg("-c:v")
        .arg(encoder_name)
        .arg("-pix_fmt")
        .arg("yuv420p");

    if encoder == VideoEncoderCodec::CpuLibx264 {
        cmd.arg("-preset").arg("veryfast");
    }

    cmd.arg("-progress")
        .arg("pipe:1")
        .arg("-nostats")
        .arg(output_path)
        .stdin(if use_pipe_overlay {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    let start_time = Instant::now();
    let mut child = cmd.spawn().map_err(ExportError::ProcessSpawn)?;

    let writer_handle = if use_pipe_overlay {
        let overlay_track = workspace.track(0).cloned();
        let fonts = workspace.root.fonts.clone();
        let bundled_snap = workspace.bundled_assets.clone();
        let elements_snap = elements.to_vec();
        let assets_snap = asset_paths.clone();
        let mut stdin = child.stdin.take();
        Some(std::thread::spawn(move || {
            let (Some(ref mut pipe), Some(track)) = (stdin.as_mut(), overlay_track.as_ref()) else {
                return;
            };
            let frame_bytes = (width * height * 4) as usize;
            let empty_frame = vec![0u8; frame_bytes];
            let font_bufs: Vec<Vec<u8>> = fonts
                .iter()
                .filter_map(|f| {
                    if !f.rel_path.is_empty() {
                        if let Some(bytes) = bundled_snap.get(&f.rel_path) {
                            return Some(bytes.clone());
                        }
                        if let Ok(bytes) = std::fs::read(&f.rel_path) {
                            return Some(bytes);
                        }
                    }
                    rona_render::load_font_family_bytes(&f.family, f.weight >= 600, f.italic)
                })
                .collect();
            let font_refs: Vec<&[u8]> = font_bufs.iter().map(|v| v.as_slice()).collect();
            let batch_size = std::thread::available_parallelism()
                .map(|n| n.get())
                .unwrap_or(4)
                .clamp(2, 4) as u32;
            let empty_params = std::collections::HashMap::new();
            let mut f = 0u32;
            while f < total_frames {
                let end_f = (f + batch_size).min(total_frames);
                let active_flags: Vec<bool> = (f..end_f)
                    .map(|fi| {
                        let t = fi as f64 / fps as f64;
                        track.children.iter().any(|c| crate::clip_contains_time(c, t))
                    })
                    .collect();
                if active_flags.iter().all(|&a| !a) {
                    let mut broken = false;
                    for _ in f..end_f {
                        if pipe.write_all(&empty_frame).is_err() {
                            broken = true;
                            break;
                        }
                    }
                    if broken {
                        break;
                    }
                    f = end_f;
                    continue;
                }
                let rendered_batch: Vec<Option<Vec<u8>>> = std::thread::scope(|s| {
                    let handles: Vec<_> = (f..end_f)
                        .zip(active_flags.iter())
                        .map(|(fi, &active)| {
                            let elems = &elements_snap;
                            let assets = &assets_snap;
                            let bundled = &bundled_snap;
                            let frefs = &font_refs;
                            let params = &empty_params;
                            s.spawn(move || {
                                if !active {
                                    return None;
                                }
                                let t = fi as f64 / fps as f64;
                                let plan = rona_core::evaluate_rona(track, t, params);
                                rona_render::render_plan_rgba_scaled_with_assets(
                                    &plan,
                                    width,
                                    height,
                                    width,
                                    height,
                                    None,
                                    elems,
                                    assets,
                                    bundled,
                                    frefs,
                                    None,
                                )
                                .ok()
                            })
                        })
                        .collect();
                    handles.into_iter().map(|h| h.join().ok().flatten()).collect()
                });
                let mut broken = false;
                for opt_buf in rendered_batch {
                    let slice = opt_buf.as_deref().unwrap_or(&empty_frame);
                    if pipe.write_all(slice).is_err() {
                        broken = true;
                        break;
                    }
                }
                if broken {
                    break;
                }
                f = end_f;
            }
            let _ = pipe.flush();
        }))
    } else {
        None
    };

    if let Some(stdout) = child.stdout.take() {
        let reader = BufReader::new(stdout);
        for line in reader.lines().map_while(Result::ok) {
            if let Some(val) = line.strip_prefix("frame=") {
                if let Ok(cur_frame) = val.trim().parse::<u32>() {
                    let elapsed = start_time.elapsed().as_secs_f64();
                    progress_cb(cur_frame.min(total_frames), total_frames, elapsed);
                }
            }
        }
    }

    if let Some(handle) = writer_handle {
        let _ = handle.join();
    }

    let output = child.wait_with_output().map_err(ExportError::ProcessSpawn)?;
    for p in temp_pngs {
        let _ = std::fs::remove_file(p);
    }
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(ExportError::ProcessFailed(format!(
            "{}: {}",
            output.status,
            stderr.lines().last().unwrap_or("")
        )));
    }

    let total_elapsed = start_time.elapsed().as_secs_f64();
    let render_fps = total_frames as f64 / total_elapsed.max(0.001);
    progress_cb(total_frames, total_frames, total_elapsed);

    Ok(ExportStats {
        total_frames,
        elapsed_seconds: total_elapsed,
        fps: render_fps,
        encoder_used: encoder.display_name(),
    })
}


fn has_audio_stream(path: &Path) -> bool {
    Command::new("ffprobe")
        .arg("-v")
        .arg("error")
        .arg("-select_streams")
        .arg("a:0")
        .arg("-show_entries")
        .arg("stream=codec_type")
        .arg("-of")
        .arg("csv=p=0")
        .arg(path)
        .output()
        .map(|out| out.status.success() && !String::from_utf8_lossy(&out.stdout).trim().is_empty())
        .unwrap_or(false)
}

struct ClipFrameReader {
    is_image: bool,
    buf: Vec<u8>,
    child: Option<std::process::Child>,
    stdout: Option<std::process::ChildStdout>,
}

impl ClipFrameReader {
    #[allow(clippy::too_many_arguments)]
    fn open_with_fit(
        path: &Path,
        in_point: f64,
        clip_dur: f64,
        speed: f64,
        is_image: bool,
        reversed: bool,
        width: u32,
        height: u32,
        fps: u32,
        fit: rona_core::MediaFit,
    ) -> Option<Self> {
        let frame_bytes = (width * height * 4) as usize;
        let scale_pad = match fit {
            rona_core::MediaFit::Cover => format!(
                "scale={}:{}:force_original_aspect_ratio=increase,crop={}:{}",
                width, height, width, height
            ),
            rona_core::MediaFit::Fill | rona_core::MediaFit::None => {
                format!("scale={}:{}", width, height)
            }
            rona_core::MediaFit::Contain => format!(
                "scale={}:{}:force_original_aspect_ratio=decrease,format=rgba,pad={}:{}:(ow-iw)/2:(oh-ih)/2:color=0x00000000",
                width, height, width, height
            ),
        };

        if is_image {
            let mut child = Command::new("ffmpeg")
                .arg("-i")
                .arg(path)
                .arg("-vframes")
                .arg("1")
                .arg("-vf")
                .arg(&scale_pad)
                .arg("-f")
                .arg("rawvideo")
                .arg("-pix_fmt")
                .arg("rgba")
                .arg("-")
                .stdout(Stdio::piped())
                .stderr(Stdio::null())
                .spawn()
                .ok()?;
            let mut buf = vec![0u8; frame_bytes];
            if let Some(mut out) = child.stdout.take() {
                let _ = out.read_exact(&mut buf);
            }
            let _ = child.wait();
            return Some(Self {
                is_image: true,
                buf,
                child: None,
                stdout: None,
            });
        }

        let src_dur = (clip_dur * speed).max(0.05);
        let pts_expr = if (speed - 1.0).abs() > 0.01 {
            format!("setpts=(PTS-STARTPTS)/{:.4}", speed)
        } else {
            "setpts=PTS-STARTPTS".to_string()
        };
        let rev_filter = if reversed { ",reverse" } else { "" };
        let vf = format!("{}{},{},fps={}", pts_expr, rev_filter, scale_pad, fps);

        let mut child = Command::new("ffmpeg")
            .arg("-probesize")
            .arg("32768")
            .arg("-analyzeduration")
            .arg("0")
            .arg("-fflags")
            .arg("+nobuffer")
            .arg("-ss")
            .arg(format!("{:.3}", in_point))
            .arg("-t")
            .arg(format!("{:.3}", src_dur))
            .arg("-i")
            .arg(path)
            .arg("-vf")
            .arg(&vf)
            .arg("-f")
            .arg("rawvideo")
            .arg("-pix_fmt")
            .arg("rgba")
            .arg("-")
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .ok()?;

        let stdout = child.stdout.take();
        Some(Self {
            is_image: false,
            buf: vec![0u8; frame_bytes],
            child: Some(child),
            stdout,
        })
    }

    fn next_frame(&mut self) -> Option<&[u8]> {
        if self.is_image {
            return Some(&self.buf);
        }
        if let Some(ref mut out) = self.stdout {
            if out.read_exact(&mut self.buf).is_ok() {
                return Some(&self.buf);
            }
        }
        None
    }
}

impl Drop for ClipFrameReader {
    fn drop(&mut self) {
        self.stdout.take();
        if let Some(mut child) = self.child.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

/// Menentukan apakah workspace wajib memakai kompositor penuh `rona-render` (vs jalur cepat FFmpeg).
pub fn needs_full_compositor(workspace: &crate::ReelWorkspace) -> bool {
    let has_custom_canvas_bg = workspace.root.canvas.as_ref().is_some_and(|c| match &c.background {
        Some(rona_core::CanvasBackground::BlurredSource { .. })
        | Some(rona_core::CanvasBackground::Image { .. })
        | Some(rona_core::CanvasBackground::Video { .. }) => true,
        Some(rona_core::CanvasBackground::Paint(p)) => p.primary_hex() != "#000000",
        None => false,
    });
    has_custom_canvas_bg
        || workspace.root.children.iter().flat_map(|t| &t.children).any(|c| {
            matches!(c.body, RonaBody::ShaderEffect { .. })
                || c.style.blend_mode != rona_core::BlendMode::Normal
                || !c.style.masks.is_empty()
                || c.style.crop.is_some_and(|cr| {
                    cr.left > 0.001 || cr.right > 0.001 || cr.top > 0.001 || cr.bottom > 0.001
                })
                || c.style.corner_radius.iter().any(|&r| r > 0.01)
                || !c.style.strokes.is_empty()
                || !c.style.drop_shadows.is_empty()
                || !c.style.inner_shadows.is_empty()
                || matches!(
                    &c.body,
                    RonaBody::Video { fit, .. } if *fit != rona_core::MediaFit::Contain
                )
        })
        || workspace
            .track(1)
            .is_some_and(|t| t.children.iter().any(|c| {
                !c.style.filters.is_empty()
                    || !c.anim.is_empty()
                    || (c.style.opacity - 1.0).abs() > 0.01
                    || matches!(c.body, RonaBody::Transition { .. })
            }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use rona_core::{CropRect, MediaFit, Rona, RonaBody, RonaKind};

    #[test]
    fn fast_export_guard_allows_default_contain_and_zero_crop() {
        let mut ws = crate::ReelWorkspace::default();
        let mut clip = Rona::new(
            RonaKind::Clip,
            "PlainVideo",
            RonaBody::Video {
                asset_id: Some(uuid::Uuid::new_v4()),
                src: rona_core::Bindable::Static("clip.mp4".to_string()),
                width: 1080.0,
                height: 1920.0,
                fit: MediaFit::Contain,
                in_point: 0.0,
                speed: 1.0,
                volume: 1.0,
                muted: false,
                loop_media: false,
                reversed: false,
                freeze_frame: None,
            },
        );
        clip.style.crop = Some(CropRect {
            left: 0.0,
            right: 0.0,
            top: 0.0,
            bottom: 0.0,
        });
        ws.track_mut(1).unwrap().children.push(clip);
        assert!(
            !needs_full_compositor(&ws),
            "Default Contain + zero crop video should stay on fast export"
        );

        ws.track_mut(1).unwrap().children[0].style.corner_radius = [16.0; 4];
        assert!(
            needs_full_compositor(&ws),
            "Non-zero corner radius must route to full compositor"
        );
    }
}

