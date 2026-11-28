use rona_core::{eval_animation, EvalTransform, ParamKind, Rona, RonaBody, RonaPackage};
use rona_media::VideoEncoderCodec;
use rona_render::RenderEngine;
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

        let element_clips = prepare_element_clips(workspace, elements, width);
        let text_clips = prepare_text_clips(workspace, width);

        let needs_cpu_compositor = video_clips.iter().any(|vc| {
            !vc.clip.anim.keyframes.is_empty()
                || vc.clip.anim.in_preset.is_some()
                || vc.clip.anim.out_preset.is_some()
                || vc.clip.anim.loop_preset.is_some()
                || (vc.clip.style.opacity - 1.0).abs() > 0.01
        }) || workspace.track(1).is_some_and(|t| {
            t.children
                .iter()
                .any(|c| matches!(c.body, RonaBody::Transition { .. }))
        });

        if !needs_cpu_compositor {
            return export_workspace_ffmpeg_fast(
                workspace,
                &video_clips,
                element_clips,
                text_clips,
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
                filter_parts.push(format!(
                    "[{}:a]asetpts=PTS-STARTPTS,volume={:.3},adelay={}|{}{}",
                    input_idx, vol, delay_ms, delay_ms, a_label
                ));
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
        let start_time = Instant::now();
        let mut child = cmd.spawn().map_err(ExportError::ProcessSpawn)?;

        let mut stdin = child.stdin.take();
        let writer_handle = std::thread::spawn(move || {
            let Some(ref mut pipe) = stdin else {
                return;
            };
            let frame_bytes = (width * height * 4) as usize;
            let mut frame_buf = vec![0u8; frame_bytes];
            let mut active_reader: Option<(usize, ClipFrameReader)> = None;
            let mut prev_clip_last: Option<(usize, Vec<u8>)> = None;
            let mut tr_b_reader: Option<(usize, ClipFrameReader)> = None;

            for f in 0..total_frames {
                let t = f as f64 / fps as f64;

                if let Some(tr) = crate::active_transition_info_at(&ws_snapshot, t) {
                    let mid = (tr.start + tr.end) * 0.5;
                    let a_idx = tr
                        .clip_a_id
                        .and_then(|id| video_clips.iter().position(|vc| vc.clip.id == id))
                        .or_else(|| {
                            video_clips
                                .iter()
                                .enumerate()
                                .min_by_key(|(_, vc)| ((vc.start + vc.duration - mid).abs() * 1000.0) as i64)
                                .map(|(i, _)| i)
                        });
                    let b_idx = tr
                        .clip_b_id
                        .and_then(|id| video_clips.iter().position(|vc| vc.clip.id == id))
                        .or_else(|| {
                            video_clips
                                .iter()
                                .enumerate()
                                .min_by_key(|(_, vc)| ((vc.start - mid).abs() * 1000.0) as i64)
                                .map(|(i, _)| i)
                        });

                    if let (Some(ai), Some(bi)) = (a_idx, b_idx) {
                        if ai != bi {
                            clear_black_rgba(&mut frame_buf);

                            // Ambil frame klip A (keluar)
                            let vc_a = &video_clips[ai];
                            if t < vc_a.start + vc_a.duration {
                                if active_reader.as_ref().is_none_or(|(idx, _)| *idx != ai) {
                                    active_reader = ClipFrameReader::open(
                                        &vc_a.path,
                                        vc_a.in_point,
                                        vc_a.duration,
                                        vc_a.speed,
                                        vc_a.is_image,
                                        vc_a.reversed,
                                        width,
                                        height,
                                        fps,
                                    )
                                    .map(|r| (ai, r));
                                }
                                if let Some((_, ref mut reader)) = active_reader {
                                    if let Some(src_a) = reader.next_frame() {
                                        prev_clip_last = Some((ai, src_a.to_vec()));
                                    }
                                }
                            }

                            // Ambil frame klip B (masuk)
                            let vc_b = &video_clips[bi];
                            let src_b_owned: Option<Vec<u8>> = if t >= vc_b.start {
                                if let Some((tb_idx, tb_reader)) = tr_b_reader.take() {
                                    if tb_idx == bi {
                                        active_reader = Some((bi, tb_reader));
                                    }
                                }
                                if active_reader.as_ref().is_none_or(|(idx, _)| *idx != bi) {
                                    active_reader = ClipFrameReader::open(
                                        &vc_b.path,
                                        vc_b.in_point,
                                        vc_b.duration,
                                        vc_b.speed,
                                        vc_b.is_image,
                                        vc_b.reversed,
                                        width,
                                        height,
                                        fps,
                                    )
                                    .map(|r| (bi, r));
                                }
                                active_reader
                                    .as_mut()
                                    .and_then(|(_, r)| r.next_frame().map(|s| s.to_vec()))
                            } else {
                                if tr_b_reader.as_ref().is_none_or(|(idx, _)| *idx != bi) {
                                    tr_b_reader = ClipFrameReader::open(
                                        &vc_b.path,
                                        vc_b.in_point,
                                        vc_b.duration,
                                        vc_b.speed,
                                        vc_b.is_image,
                                        vc_b.reversed,
                                        width,
                                        height,
                                        fps,
                                    )
                                    .map(|mut r| {
                                        let _ = r.next_frame();
                                        (bi, r)
                                    });
                                }
                                tr_b_reader.as_ref().map(|(_, r)| r.buf.clone())
                            };

                            use rona_core::TransitionKind;
                            let p = tr.progress;
                            let dir_deg = tr.direction_deg;
                            let tri = 1.0 - (p * 2.0 - 1.0).abs();
                            let mut tr_scale = 1.0_f32;
                            let mut tr_dx = 0.0_f32;
                            let mut tr_alpha = 1.0_f32;
                            let mut clip_x0 = 0.0_f32;
                            let mut clip_x1 = width as f32;
                            let mut dip_white_alpha = 0.0_f32;
                            let mut out_scale = 1.0_f32;
                            let mut out_dx = 0.0_f32;
                            let mut out_alpha = 1.0_f32;

                            match tr.kind {
                                TransitionKind::Crossfade | TransitionKind::Blur => {
                                    tr_alpha = p;
                                    out_alpha = 1.0;
                                }
                                TransitionKind::DipToBlack => {
                                    if p < 0.5 {
                                        out_alpha = 1.0 - p * 2.0;
                                        tr_alpha = 0.0;
                                    } else {
                                        out_alpha = 0.0;
                                        tr_alpha = (p - 0.5) * 2.0;
                                    }
                                }
                                TransitionKind::DipToWhite => {
                                    if p < 0.5 {
                                        out_alpha = 1.0 - p * 2.0;
                                        tr_alpha = 0.0;
                                    } else {
                                        out_alpha = 0.0;
                                        tr_alpha = (p - 0.5) * 2.0;
                                    }
                                    dip_white_alpha = tri;
                                }
                                TransitionKind::Wipe => {
                                    let frac = p.clamp(0.01, 1.0);
                                    if dir_deg > 90.0 && dir_deg < 270.0 {
                                        clip_x0 = width as f32 * (1.0 - frac);
                                    } else {
                                        clip_x1 = width as f32 * frac;
                                    }
                                }
                                TransitionKind::Slide => {
                                    let sign = if dir_deg > 90.0 && dir_deg < 270.0 { 1.0 } else { -1.0 };
                                    tr_dx = width as f32 * (1.0 - p) * sign;
                                }
                                TransitionKind::Push => {
                                    let sign = if dir_deg > 90.0 && dir_deg < 270.0 { 1.0 } else { -1.0 };
                                    tr_dx = width as f32 * (1.0 - p) * sign;
                                    out_dx = -(width as f32) * p * sign;
                                }
                                TransitionKind::ZoomIn => {
                                    tr_scale = 0.65 + 0.35 * p;
                                    tr_alpha = p;
                                    out_scale = 1.0 + 0.35 * p;
                                    out_alpha = 1.0 - p;
                                }
                                TransitionKind::ZoomOut => {
                                    tr_scale = 1.35 - 0.35 * p;
                                    tr_alpha = p;
                                    out_scale = 1.0 - 0.35 * p;
                                    out_alpha = 1.0 - p;
                                }
                                TransitionKind::Glitch => {
                                    tr_dx = ((p * 28.0).sin() * 18.0) * (1.0 - p);
                                    out_alpha = 1.0 - p;
                                    tr_alpha = p;
                                }
                                TransitionKind::CustomWgsl => {}
                            }

                            let scale_ratio = width as f32 / 1080.0;
                            let h_ratio = height as f32 / 1920.0;

                            if let Some((saved_ai, ref src_a)) = prev_clip_last {
                                if saved_ai == ai && out_alpha > 0.005 {
                                    let tf_a = crate::eval_clip_anim(&vc_a.clip, t.min(vc_a.start + vc_a.duration));
                                    composite_transformed_rgba(
                                        src_a,
                                        width,
                                        height,
                                        &mut frame_buf,
                                        tf_a.scale_x * out_scale,
                                        tf_a.scale_y * out_scale,
                                        tf_a.x * scale_ratio + out_dx,
                                        tf_a.y * h_ratio,
                                        tf_a.rotation_deg,
                                        (tf_a.opacity * out_alpha).clamp(0.0, 1.0),
                                        0.0,
                                        width as f32,
                                    );
                                }
                            }

                            if let Some(ref src_b) = src_b_owned {
                                if tr_alpha > 0.005 {
                                    let tf_b = crate::eval_clip_anim(&vc_b.clip, t.max(vc_b.start));
                                    composite_transformed_rgba(
                                        src_b,
                                        width,
                                        height,
                                        &mut frame_buf,
                                        tf_b.scale_x * tr_scale,
                                        tf_b.scale_y * tr_scale,
                                        tf_b.x * scale_ratio + tr_dx,
                                        tf_b.y * h_ratio,
                                        tf_b.rotation_deg,
                                        (tf_b.opacity * tr_alpha).clamp(0.0, 1.0),
                                        clip_x0,
                                        clip_x1,
                                    );
                                }
                            }

                            if dip_white_alpha > 0.01 {
                                let wa = dip_white_alpha.clamp(0.0, 1.0);
                                let inv = 1.0 - wa;
                                let add = 255.0 * wa;
                                for px in frame_buf.chunks_exact_mut(4) {
                                    px[0] = (px[0] as f32 * inv + add).min(255.0) as u8;
                                    px[1] = (px[1] as f32 * inv + add).min(255.0) as u8;
                                    px[2] = (px[2] as f32 * inv + add).min(255.0) as u8;
                                }
                            }

                            if !element_clips.is_empty() || !text_clips.is_empty() {
                                render_element_overlay_frame(
                                    &element_clips,
                                    &text_clips,
                                    width,
                                    height,
                                    t,
                                    false,
                                    &mut frame_buf,
                                );
                            }
                            if pipe.write_all(&frame_buf).is_err() {
                                break;
                            }
                            continue;
                        }
                    }
                }

                // Cari klip Track 1 yang aktif pada waktu `t`
                let active_idx = video_clips
                    .iter()
                    .position(|vc| t >= vc.start && t < vc.start + vc.duration);

                let mut cleared = false;
                if let Some(c_idx) = active_idx {
                    let vc = &video_clips[c_idx];
                    let need_new = active_reader.as_ref().is_none_or(|(idx, _)| *idx != c_idx);
                    if need_new {
                        if let Some((tb_idx, tb_reader)) = tr_b_reader.take() {
                            if tb_idx == c_idx {
                                active_reader = Some((c_idx, tb_reader));
                            } else {
                                active_reader = ClipFrameReader::open(
                                    &vc.path,
                                    vc.in_point,
                                    vc.duration,
                                    vc.speed,
                                    vc.is_image,
                                    vc.reversed,
                                    width,
                                    height,
                                    fps,
                                )
                                .map(|r| (c_idx, r));
                            }
                        } else {
                            active_reader = ClipFrameReader::open(
                                &vc.path,
                                vc.in_point,
                                vc.duration,
                                vc.speed,
                                vc.is_image,
                                vc.reversed,
                                width,
                                height,
                                fps,
                            )
                            .map(|r| (c_idx, r));
                        }
                    }

                    if let Some((_, ref mut reader)) = active_reader {
                        if let Some(src_rgba) = reader.next_frame() {
                            prev_clip_last = Some((c_idx, src_rgba.to_vec()));
                            let tf = crate::eval_clip_anim(&vc.clip, t);
                            let mut tr_scale = 1.0_f32;
                            let mut tr_dx = 0.0_f32;
                            let mut tr_alpha = 1.0_f32;
                            let mut clip_x0 = 0.0_f32;
                            let mut clip_x1 = width as f32;
                            let mut dip_white_alpha = 0.0_f32;

                            if let Some((kind, p, dir_deg)) =
                                crate::active_transition_at(&ws_snapshot, t)
                            {
                                use rona_core::TransitionKind;
                                let tri = 1.0 - (p * 2.0 - 1.0).abs();
                                match kind {
                                    TransitionKind::Crossfade | TransitionKind::Blur => {
                                        tr_alpha = p;
                                    }
                                    TransitionKind::DipToBlack => {
                                        tr_alpha = 1.0 - tri;
                                    }
                                    TransitionKind::DipToWhite => {
                                        tr_alpha = 1.0 - tri;
                                        dip_white_alpha = tri;
                                    }
                                    TransitionKind::Wipe => {
                                        let frac = p.clamp(0.01, 1.0);
                                        if dir_deg > 90.0 && dir_deg < 270.0 {
                                            clip_x0 = width as f32 * (1.0 - frac);
                                        } else {
                                            clip_x1 = width as f32 * frac;
                                        }
                                    }
                                    TransitionKind::Slide | TransitionKind::Push => {
                                        let sign = if dir_deg > 90.0 && dir_deg < 270.0 {
                                            1.0
                                        } else {
                                            -1.0
                                        };
                                        tr_dx = width as f32 * (1.0 - p) * sign;
                                    }
                                    TransitionKind::ZoomIn => {
                                        tr_scale = 0.55 + 0.45 * p;
                                        tr_alpha = p;
                                    }
                                    TransitionKind::ZoomOut => {
                                        tr_scale = 1.45 - 0.45 * p;
                                        tr_alpha = p;
                                    }
                                    TransitionKind::Glitch => {
                                        tr_dx = ((p * 28.0).sin() * 18.0) * (1.0 - p);
                                    }
                                    TransitionKind::CustomWgsl => {}
                                }
                            }

                            let scale_ratio = width as f32 / 1080.0;
                            let eff_sx = tf.scale_x * tr_scale;
                            let eff_sy = tf.scale_y * tr_scale;
                            let eff_dx = tf.x * scale_ratio + tr_dx;
                            let eff_dy = tf.y * (height as f32 / 1920.0);
                            let eff_alpha = (tf.opacity * tr_alpha).clamp(0.0, 1.0);

                            let is_full_copy = tf.rotation_deg.abs() <= 0.01
                                && (eff_sx - 1.0).abs() <= 1e-3
                                && (eff_sy - 1.0).abs() <= 1e-3
                                && eff_dx.abs() <= 0.5
                                && eff_dy.abs() <= 0.5
                                && (eff_alpha - 1.0).abs() <= 1e-3
                                && clip_x0 <= 0.5
                                && clip_x1 >= width as f32 - 0.5;

                            if !is_full_copy {
                                clear_black_rgba(&mut frame_buf);
                            }
                            cleared = true;

                            composite_transformed_rgba(
                                src_rgba,
                                width,
                                height,
                                &mut frame_buf,
                                eff_sx,
                                eff_sy,
                                eff_dx,
                                eff_dy,
                                tf.rotation_deg,
                                eff_alpha,
                                clip_x0,
                                clip_x1,
                            );

                            if dip_white_alpha > 0.01 {
                                let wa = dip_white_alpha.clamp(0.0, 1.0);
                                let inv = 1.0 - wa;
                                let add = 255.0 * wa;
                                for px in frame_buf.chunks_exact_mut(4) {
                                    px[0] = (px[0] as f32 * inv + add).min(255.0) as u8;
                                    px[1] = (px[1] as f32 * inv + add).min(255.0) as u8;
                                    px[2] = (px[2] as f32 * inv + add).min(255.0) as u8;
                                }
                            }
                        }
                    }
                } else {
                    active_reader = None;
                }

                if !cleared {
                    clear_black_rgba(&mut frame_buf);
                }

                // Gabungkan overlay elemen .rnf & teks dari Track 0 di atas video
                if !element_clips.is_empty() || !text_clips.is_empty() {
                    render_element_overlay_frame(
                        &element_clips,
                        &text_clips,
                        width,
                        height,
                        t,
                        false,
                        &mut frame_buf,
                    );
                }

                if pipe.write_all(&frame_buf).is_err() {
                    break;
                }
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
    element_clips: Vec<PreparedElementClip>,
    text_clips: Vec<PreparedTextClip>,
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
        let dx = tf.x * (width as f32 / 1080.0);
        let dy = tf.y * (height as f32 / 1920.0);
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

    let has_overlay = !element_clips.is_empty() || !text_clips.is_empty();
    if has_overlay {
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
        let elem_input_idx = input_idx;
        input_idx += 1;

        filter_parts.push(format!(
            "{}concat=n={}:v=1:a=0[basev];[basev][{}:v]overlay=0:0:eof_action=pass[outv]",
            concat_labels.join(""),
            concat_labels.len(),
            elem_input_idx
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
        .stdin(if has_overlay {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    let start_time = Instant::now();
    let mut child = cmd.spawn().map_err(ExportError::ProcessSpawn)?;

    let writer_handle = if has_overlay {
        let mut stdin = child.stdin.take();
        Some(std::thread::spawn(move || {
            if let Some(ref mut pipe) = stdin {
                let mut frame_buf = vec![0u8; (width * height * 4) as usize];
                for f in 0..total_frames {
                    let t = f as f64 / fps as f64;
                    render_element_overlay_frame(
                        &element_clips,
                        &text_clips,
                        width,
                        height,
                        t,
                        true,
                        &mut frame_buf,
                    );
                    if pipe.write_all(&frame_buf).is_err() {
                        break;
                    }
                }
                let _ = pipe.flush();
            }
            drop(stdin);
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

fn clear_black_rgba(buf: &mut [u8]) {
    for px in buf.chunks_exact_mut(4) {
        px[0] = 0;
        px[1] = 0;
        px[2] = 0;
        px[3] = 255;
    }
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
    frame_bytes: usize,
    buf: Vec<u8>,
    child: Option<std::process::Child>,
    stdout: Option<std::process::ChildStdout>,
}

impl ClipFrameReader {
    #[allow(clippy::too_many_arguments)]
    fn open(
        path: &Path,
        in_point: f64,
        clip_dur: f64,
        speed: f64,
        is_image: bool,
        reversed: bool,
        width: u32,
        height: u32,
        fps: u32,
    ) -> Option<Self> {
        let frame_bytes = (width * height * 4) as usize;
        let scale_pad = format!(
            "scale={}:{}:force_original_aspect_ratio=decrease,pad={}:{}:(ow-iw)/2:(oh-ih)/2:color=#000000",
            width, height, width, height
        );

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
                frame_bytes,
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
            frame_bytes,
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
        if self.buf.len() == self.frame_bytes {
            Some(&self.buf)
        } else {
            None
        }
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

#[allow(clippy::too_many_arguments)]
fn composite_transformed_rgba(
    src: &[u8],
    w: u32,
    h: u32,
    dst: &mut [u8],
    scale_x: f32,
    scale_y: f32,
    dx: f32,
    dy: f32,
    rot_deg: f32,
    alpha: f32,
    clip_x0: f32,
    clip_x1: f32,
) {
    if alpha <= 0.005 || scale_x.abs() < 1e-4 || scale_y.abs() < 1e-4 {
        return;
    }

    let is_identity = rot_deg.abs() <= 0.01
        && (scale_x - 1.0).abs() <= 1e-3
        && (scale_y - 1.0).abs() <= 1e-3
        && dx.abs() <= 0.5
        && dy.abs() <= 0.5
        && (alpha - 1.0).abs() <= 1e-3
        && clip_x0 <= 0.5
        && clip_x1 >= w as f32 - 0.5;

    if is_identity {
        if dst.len() == src.len() {
            dst.copy_from_slice(src);
        }
        return;
    }

    let wi = w as i32;
    let hi = h as i32;
    let cx = w as f32 * 0.5 + dx;
    let cy = h as f32 * 0.5 + dy;
    let half_w = w as f32 * 0.5;
    let half_h = h as f32 * 0.5;
    let (sin_f, cos_f) = rot_deg.to_radians().sin_cos();

    // Bounding-box culling: hitung AABB proyeksi agar tidak memproses area kosong di luar klip
    let ext_x = (half_w * scale_x.abs() * cos_f.abs() + half_h * scale_y.abs() * sin_f.abs()) + 1.0;
    let ext_y = (half_w * scale_x.abs() * sin_f.abs() + half_h * scale_y.abs() * cos_f.abs()) + 1.0;
    let x_start = ((cx - ext_x).floor() as i32).max(clip_x0.floor() as i32).clamp(0, wi);
    let x_end = ((cx + ext_x).ceil() as i32).min(clip_x1.ceil() as i32).clamp(0, wi);
    let y_start = ((cy - ext_y).floor() as i32).clamp(0, hi);
    let y_end = ((cy + ext_y).ceil() as i32).clamp(0, hi);
    if x_start >= x_end || y_start >= y_end {
        return;
    }

    // Fixed-point 16.16 untuk loop piksel cepat tanpa operasi float per piksel
    const FP: f32 = 65536.0;
    let inv_sx = 1.0 / scale_x;
    let inv_sy = 1.0 / scale_y;
    let (sin_inv, cos_inv) = (-rot_deg.to_radians()).sin_cos();
    let dux = (cos_inv * inv_sx * FP) as i64;
    let duy = (-sin_inv * inv_sx * FP) as i64;
    let dvx = (sin_inv * inv_sy * FP) as i64;
    let dvy = (cos_inv * inv_sy * FP) as i64;
    let half_w_fp = (half_w * FP) as i64 + 32768;
    let half_h_fp = (half_h * FP) as i64 + 32768;
    let alpha_i = (alpha.clamp(0.0, 1.0) * 256.0).round() as u32;
    let wu = w as usize;

    for py in y_start..y_end {
        let ry_fp = ((py as f32 - cy) * FP) as i64;
        let rx0_fp = ((x_start as f32 - cx) * FP) as i64;
        let mut sx_fp = (rx0_fp * dux + ry_fp * duy) / 65536 + half_w_fp;
        let mut sy_fp = (rx0_fp * dvx + ry_fp * dvy) / 65536 + half_h_fp;
        let row_off = (py as usize) * wu;
        for px in x_start..x_end {
            let ix = (sx_fp >> 16) as i32;
            let iy = (sy_fp >> 16) as i32;
            sx_fp += dux;
            sy_fp += dvx;
            if ix >= 0 && ix < wi && iy >= 0 && iy < hi {
                let s_idx = ((iy as usize) * wu + (ix as usize)) * 4;
                let d_idx = (row_off + (px as usize)) * 4;
                let sa = (src[s_idx + 3] as u32 * alpha_i) >> 8;
                if sa >= 254 {
                    dst[d_idx..d_idx + 4].copy_from_slice(&src[s_idx..s_idx + 4]);
                } else if sa > 0 {
                    let inv = 255 - sa;
                    dst[d_idx] = ((src[s_idx] as u32 * sa + dst[d_idx] as u32 * inv) / 255) as u8;
                    dst[d_idx + 1] =
                        ((src[s_idx + 1] as u32 * sa + dst[d_idx + 1] as u32 * inv) / 255) as u8;
                    dst[d_idx + 2] =
                        ((src[s_idx + 2] as u32 * sa + dst[d_idx + 2] as u32 * inv) / 255) as u8;
                    dst[d_idx + 3] = 255;
                }
            }
        }
    }
}

struct RasterizedNode {
    width: u32,
    height: u32,
    rgba: Vec<u8>, // Straight RGBA
}

struct PreparedLayer {
    layer: Rona,
    nodes: Vec<RasterizedNode>,
}

struct PreparedElementClip {
    clip: Rona,
    element: RonaPackage,
    layers: Vec<PreparedLayer>,
}

fn prepare_element_clips(
    workspace: &crate::ReelWorkspace,
    elements: &[RonaPackage],
    frame_width: u32,
) -> Vec<PreparedElementClip> {
    let Some(el_track) = workspace.track(0) else {
        return Vec::new();
    };

    let mut prepared = Vec::new();
    for clip in &el_track.children {
        if crate::clip_duration(clip) <= 0.01 {
            continue;
        }
        let Some(el_id) = crate::clip_asset_id(clip) else {
            continue;
        };
        let Some(el) = elements.iter().find(|e| e.manifest.id == el_id) else {
            continue;
        };

        let cw = el.manifest.canvas.width.max(1) as f32;
        let ch = el.manifest.canvas.height.max(1) as f32;
        let width_ratio = el.root.placement.width_ratio.unwrap_or(0.4);
        let raster_w =
            ((frame_width as f32 * width_ratio * clip.placement.scale_x * 2.0).round() as u32)
                .max(256);

        let mut layers = Vec::new();
        for layer in &el.root.children {
            if !layer.timing.visible {
                continue;
            }
            let mut nodes = Vec::new();
            for node in &layer.children {
                if let RonaBody::Path { d, .. } = &node.body {
                    let vb_w = cw / node.placement.scale_x.max(0.01);
                    let vb_h = ch / node.placement.scale_y.max(0.01);
                    let raster_h =
                        ((raster_w as f32 * (vb_h / vb_w.max(0.01))).round() as u32).max(1);
                    if let Some(rast) =
                        rasterize_svg_path(d.fallback(), vb_w, vb_h, raster_w, raster_h)
                    {
                        nodes.push(rast);
                    }
                }
            }
            if !nodes.is_empty() {
                layers.push(PreparedLayer {
                    layer: layer.clone(),
                    nodes,
                });
            }
        }

        if !layers.is_empty() {
            prepared.push(PreparedElementClip {
                clip: clip.clone(),
                element: el.clone(),
                layers,
            });
        }
    }
    prepared
}

/// Merasterisasi SVG path menjadi straight RGBA (`px_w x px_h`) untuk preview & export.
pub fn rasterize_svg_path_rgba(
    d: &str,
    vb_w: f32,
    vb_h: f32,
    px_w: u32,
    px_h: u32,
) -> Option<Vec<u8>> {
    use resvg::usvg::TreeParsing;
    let svg = format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{}\" height=\"{}\" viewBox=\"0 0 {:.2} {:.2}\"><path fill=\"#ffffff\" d=\"{}\"/></svg>",
        px_w, px_h, vb_w, vb_h, d
    );
    let utree = resvg::usvg::Tree::from_str(&svg, &resvg::usvg::Options::default()).ok()?;
    let rtree = resvg::Tree::from_usvg(&utree);
    let mut pixmap = resvg::tiny_skia::Pixmap::new(px_w, px_h)?;
    rtree.render(resvg::tiny_skia::Transform::default(), &mut pixmap.as_mut());

    // Konversi premultiplied RGBA -> straight RGBA agar tepi antialias bersih
    let mut rgba = pixmap.take();
    for px in rgba.chunks_exact_mut(4) {
        let a = px[3] as u32;
        if a > 0 && a < 255 {
            px[0] = ((px[0] as u32 * 255 + a / 2) / a).min(255) as u8;
            px[1] = ((px[1] as u32 * 255 + a / 2) / a).min(255) as u8;
            px[2] = ((px[2] as u32 * 255 + a / 2) / a).min(255) as u8;
        }
    }
    Some(rgba)
}

fn rasterize_svg_path(
    d: &str,
    vb_w: f32,
    vb_h: f32,
    px_w: u32,
    px_h: u32,
) -> Option<RasterizedNode> {
    let rgba = rasterize_svg_path_rgba(d, vb_w, vb_h, px_w, px_h)?;
    Some(RasterizedNode {
        width: px_w,
        height: px_h,
        rgba,
    })
}

struct PreparedTextClip {
    clip: rona_core::Rona,
    node: RasterizedNode,
}

fn prepare_text_clips(workspace: &crate::ReelWorkspace, frame_width: u32) -> Vec<PreparedTextClip> {
    let Some(text_track) = workspace.track(0) else {
        return Vec::new();
    };
    let mut fontdb = resvg::usvg::fontdb::Database::new();
    fontdb.load_system_fonts();
    let mut out = Vec::new();

    for clip in &text_track.children {
        if crate::clip_duration(clip) <= 0.01 {
            continue;
        }
        if let rona_core::RonaBody::Text { .. } = &clip.body {
            if let Some(node) = rasterize_text_node(&clip.body, frame_width, &fontdb) {
                out.push(PreparedTextClip {
                    clip: clip.clone(),
                    node,
                });
            }
        }
    }
    out
}

fn rasterize_text_node(
    body: &rona_core::RonaBody,
    frame_width: u32,
    fontdb: &resvg::usvg::fontdb::Database,
) -> Option<RasterizedNode> {
    use rona_core::{RonaBody, TextAlign};
    use resvg::usvg::{TreeParsing, TreeTextToPath};
    let RonaBody::Text {
        text,
        font_family,
        font_size,
        font_weight,
        italic,
        letter_spacing,
        line_height,
        align,
        fill,
        stroke,
        background,
        ..
    } = body
    else {
        return None;
    };
    let raw_text = text.fallback().trim();
    if raw_text.is_empty() {
        return None;
    }

    let scale_ref = frame_width as f32 / 1080.0;
    let font_px = (*font_size * scale_ref).max(10.0);
    let lines: Vec<&str> = raw_text.lines().collect();
    let line_count = lines.len().max(1);
    let max_chars = lines.iter().map(|l| l.chars().count()).max().unwrap_or(1);
    let stroke_w = stroke.as_ref().map_or(0.0, |s| s.width);
    let pad_x = if background.is_some() { 24.0 * scale_ref } else { 12.0 };
    let pad_y = if background.is_some() { 14.0 * scale_ref } else { 10.0 };
    let est_w = ((max_chars as f32 * font_px * 0.65) + pad_x * 2.0 + stroke_w * 2.0)
        .clamp(80.0, frame_width as f32 * 0.94);
    let line_h = font_px * line_height.clamp(0.7, 2.5);
    let est_h = (line_count as f32 * line_h + pad_y * 2.0 + stroke_w * 2.0)
        .max(font_px + pad_y * 2.0);
    let px_w = est_w.ceil() as u32;
    let px_h = est_h.ceil() as u32;

    let bg_rect = if let Some(bg) = background {
        let rx = (bg.corner_radius * scale_ref).max(0.0);
        let bg_hex = bg.paint.primary_hex();
        match bg.mode {
            rona_core::TextBackgroundMode::Box => format!(
                "<rect x=\"0\" y=\"0\" width=\"{}\" height=\"{}\" rx=\"{:.1}\" fill=\"{}\"/>",
                px_w, px_h, rx, bg_hex
            ),
            rona_core::TextBackgroundMode::PerLine => {
                let mut rects = String::new();
                for (i, line) in lines.iter().enumerate() {
                    let lw = ((line.chars().count().max(1) as f32 * font_px * 0.65)
                        + pad_x * 2.0)
                        .min(px_w as f32);
                    let lx = match align {
                        TextAlign::Left | TextAlign::Justify => 0.0,
                        TextAlign::Center => (px_w as f32 - lw) * 0.5,
                        TextAlign::Right => px_w as f32 - lw,
                    };
                    let ly = pad_y * 0.3 + i as f32 * line_h;
                    let lh = line_h + pad_y * 1.1;
                    rects.push_str(&format!(
                        "<rect x=\"{:.1}\" y=\"{:.1}\" width=\"{:.1}\" height=\"{:.1}\" rx=\"{:.1}\" fill=\"{}\"/>",
                        lx, ly, lw, lh, rx, bg_hex
                    ));
                }
                rects
            }
        }
    } else {
        String::new()
    };

    let weight = (*font_weight).max(100);
    let fstyle = if *italic { "italic" } else { "normal" };
    let (anchor, text_x) = match align {
        TextAlign::Left | TextAlign::Justify => ("start", pad_x),
        TextAlign::Center => ("middle", px_w as f32 * 0.5),
        TextAlign::Right => ("end", px_w as f32 - pad_x),
    };
    let stroke_attr = if let Some(sc) = stroke {
        format!(
            " stroke=\"{}\" stroke-width=\"{:.1}\" paint-order=\"stroke fill\"",
            sc.paint.primary_hex(),
            sc.width * scale_ref
        )
    } else {
        String::new()
    };
    let fill_hex = fill.fallback().primary_hex();
    let family = font_family.fallback();
    let mut text_elems = String::new();
    let start_y = pad_y + font_px * 0.85;
    for (i, line) in lines.iter().enumerate() {
        let escaped = line
            .replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;");
        let y = start_y + i as f32 * line_h;
        text_elems.push_str(&format!(
            "<text x=\"{:.1}\" y=\"{:.1}\" text-anchor=\"{}\" font-family=\"{}, Segoe UI, Arial, sans-serif\" font-size=\"{:.1}\" font-weight=\"{}\" font-style=\"{}\" letter-spacing=\"{:.1}\" fill=\"{}\"{}>{}</text>",
            text_x, y, anchor, family, font_px, weight, fstyle, *letter_spacing * scale_ref, fill_hex, stroke_attr, escaped
        ));
    }

    let svg = format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{}\" height=\"{}\" viewBox=\"0 0 {} {}\">{}{}</svg>",
        px_w, px_h, px_w, px_h, bg_rect, text_elems
    );
    let mut utree = resvg::usvg::Tree::from_str(&svg, &resvg::usvg::Options::default()).ok()?;
    utree.convert_text(fontdb);
    let rtree = resvg::Tree::from_usvg(&utree);
    let mut pixmap = resvg::tiny_skia::Pixmap::new(px_w, px_h)?;
    rtree.render(resvg::tiny_skia::Transform::default(), &mut pixmap.as_mut());

    let mut rgba = pixmap.take();
    for px in rgba.chunks_exact_mut(4) {
        let a = px[3] as u32;
        if a > 0 && a < 255 {
            px[0] = ((px[0] as u32 * 255 + a / 2) / a).min(255) as u8;
            px[1] = ((px[1] as u32 * 255 + a / 2) / a).min(255) as u8;
            px[2] = ((px[2] as u32 * 255 + a / 2) / a).min(255) as u8;
        }
    }
    Some(RasterizedNode {
        width: px_w,
        height: px_h,
        rgba,
    })
}

fn render_element_overlay_frame(
    clips: &[PreparedElementClip],
    text_clips: &[PreparedTextClip],
    frame_w: u32,
    frame_h: u32,
    t: f64,
    clear_first: bool,
    out_rgba: &mut [u8],
) {
    if clear_first {
        out_rgba.fill(0);
    }
    for tclip in text_clips {
        let clip = &tclip.clip;
        let dur = crate::clip_duration(clip);
        if t < clip.timing.start || t > clip.timing.start + dur {
            continue;
        }
        let tf = crate::eval_clip_anim(clip, t);
        if tf.opacity <= 0.01 {
            continue;
        }
        let dst_w = tclip.node.width as f32 * tf.scale_x;
        let dst_h = tclip.node.height as f32 * tf.scale_y;
        let cx = frame_w as f32 * 0.5 + tf.x * (frame_w as f32 / 1080.0);
        let cy = frame_h as f32 * 0.5 + tf.y * (frame_h as f32 / 1920.0);
        blit_straight_rgba(
            &tclip.node,
            0.0,
            0.0,
            1.0,
            1.0,
            cx - dst_w * 0.5,
            cy - dst_h * 0.5,
            dst_w,
            dst_h,
            tf.rotation_deg,
            [1.0, 1.0, 1.0],
            tf.opacity,
            frame_w,
            frame_h,
            out_rgba,
        );
    }
    for prep_clip in clips {
        let clip = &prep_clip.clip;
        let dur = crate::clip_duration(clip);
        if t < clip.timing.start || t > clip.timing.start + dur {
            continue;
        }
        let local_t = (t - clip.timing.start).max(0.0);
        let clip_tf = crate::eval_clip_anim(clip, t);
        let (k_scale, k_px, k_py, k_op) =
            (clip_tf.scale_x, clip_tf.x, clip_tf.y, clip_tf.opacity);
        let el = &prep_clip.element;
        let cw = el.manifest.canvas.width.max(1) as f32;
        let ch = el.manifest.canvas.height.max(1) as f32;

        let root_tf =
            eval_animation(&el.root.anim, local_t, dur, &EvalTransform::default());
        let placement = &el.root.placement;
        let width_ratio = placement.width_ratio.unwrap_or(0.4);
        let x_ratio = placement.x_ratio.unwrap_or(0.5);
        let y_ratio = placement.y_ratio.unwrap_or(0.5);

        let target_w = (frame_w as f32 * width_ratio * root_tf.scale_x * k_scale).max(4.0);
        let target_h = target_w * (ch / cw) * (root_tf.scale_y / root_tf.scale_x.max(0.001));
        let px_per_unit = target_w / cw;

        let center_x = frame_w as f32 * x_ratio
            + k_px * (frame_w as f32 / 1080.0)
            + root_tf.x * px_per_unit;
        let center_y = frame_h as f32 * y_ratio
            + k_py * (frame_h as f32 / 1920.0)
            + root_tf.y * px_per_unit;
        let base_x = center_x - target_w * 0.5;
        let base_y = center_y - target_h * 0.5;

        for prep_layer in &prep_clip.layers {
            let layer_tf =
                eval_animation(&prep_layer.layer.anim, local_t, dur, &EvalTransform::default());
            let alpha = (root_tf.opacity * layer_tf.opacity * k_op).clamp(0.0, 1.0);
            if alpha <= 0.01 {
                continue;
            }
            let tint_rgb = crate::eval_clip_color(clip, t)
                .map(|c| [c[0] as f32 / 255.0, c[1] as f32 / 255.0, c[2] as f32 / 255.0])
                .unwrap_or_else(|| {
                    let pv = crate::clip_param_values(clip);
                    resolve_export_color_rgb(&prep_clip.element, &pv)
                });

            let u0 = layer_tf.clip_left.clamp(0.0, 1.0);
            let u1 = layer_tf.clip_right.clamp(u0, 1.0);
            let v0 = layer_tf.clip_top.clamp(0.0, 1.0);
            let v1 = layer_tf.clip_bottom.clamp(v0, 1.0);
            if u1 - u0 <= 0.002 || v1 - v0 <= 0.002 {
                continue;
            }

            let dst_w = (u1 - u0) * target_w * layer_tf.scale_x;
            let dst_h = (v1 - v0) * target_h * layer_tf.scale_y;
            let seg_cx = base_x + ((u0 + u1) * 0.5) * target_w + layer_tf.x * px_per_unit;
            let seg_cy = base_y + ((v0 + v1) * 0.5) * target_h + layer_tf.y * px_per_unit;
            let dst_x0 = seg_cx - dst_w * 0.5;
            let dst_y0 = seg_cy - dst_h * 0.5;
            let rot_deg = clip_tf.rotation_deg + root_tf.rotation_deg + layer_tf.rotation_deg;

            for node in &prep_layer.nodes {
                blit_straight_rgba(
                    node,
                    u0,
                    v0,
                    u1,
                    v1,
                    dst_x0,
                    dst_y0,
                    dst_w,
                    dst_h,
                    rot_deg,
                    tint_rgb,
                    alpha,
                    frame_w,
                    frame_h,
                    out_rgba,
                );
            }
        }
    }
}

fn resolve_export_color_rgb(
    el: &RonaPackage,
    param_values: &std::collections::HashMap<String, serde_json::Value>,
) -> [f32; 3] {
    let hex = param_values
        .get("color")
        .and_then(|v| v.as_str())
        .or_else(|| {
            el.root.params.iter().find_map(|p| {
                if p.key == "color" && p.kind == ParamKind::Color {
                    p.default_value.as_str()
                } else {
                    None
                }
            })
        })
        .unwrap_or("#ffffff");
    let s = hex.trim().trim_start_matches('#');
    if s.len() >= 6 {
        let r = u8::from_str_radix(&s[0..2], 16).unwrap_or(255) as f32 / 255.0;
        let g = u8::from_str_radix(&s[2..4], 16).unwrap_or(255) as f32 / 255.0;
        let b = u8::from_str_radix(&s[4..6], 16).unwrap_or(255) as f32 / 255.0;
        [r, g, b]
    } else {
        [1.0, 1.0, 1.0]
    }
}

#[allow(clippy::too_many_arguments)]
fn blit_straight_rgba(
    src: &RasterizedNode,
    u0: f32,
    v0: f32,
    u1: f32,
    v1: f32,
    dst_x0: f32,
    dst_y0: f32,
    dst_w: f32,
    dst_h: f32,
    rot_deg: f32,
    tint_rgb: [f32; 3],
    alpha: f32,
    frame_w: u32,
    frame_h: u32,
    out_rgba: &mut [u8],
) {
    if dst_w <= 0.5 || dst_h <= 0.5 {
        return;
    }
    let rot_rad = rot_deg.to_radians();
    let (sin_r, cos_r) = rot_rad.sin_cos();
    let cx = dst_x0 + dst_w * 0.5;
    let cy = dst_y0 + dst_h * 0.5;
    let pad = if rot_rad.abs() > 1e-4 {
        (dst_w.hypot(dst_h) * 0.5).ceil() as i32
    } else {
        0
    };
    let x_start = if pad > 0 {
        (cx as i32 - pad).max(0)
    } else {
        (dst_x0.floor() as i32).max(0)
    };
    let y_start = if pad > 0 {
        (cy as i32 - pad).max(0)
    } else {
        (dst_y0.floor() as i32).max(0)
    };
    let x_end = if pad > 0 {
        (cx as i32 + pad).min(frame_w as i32)
    } else {
        ((dst_x0 + dst_w).ceil() as i32).min(frame_w as i32)
    };
    let y_end = if pad > 0 {
        (cy as i32 + pad).min(frame_h as i32)
    } else {
        ((dst_y0 + dst_h).ceil() as i32).min(frame_h as i32)
    };
    if x_start >= x_end || y_start >= y_end {
        return;
    }

    let sw = src.width as f32;
    let sh = src.height as f32;
    let max_sx = src.width.saturating_sub(1) as i32;
    let max_sy = src.height.saturating_sub(1) as i32;

    for dy in y_start..y_end {
        for dx in x_start..x_end {
            let (px, py) = if rot_rad.abs() > 1e-4 {
                let rx = dx as f32 + 0.5 - cx;
                let ry = dy as f32 + 0.5 - cy;
                (cx + rx * cos_r + ry * sin_r, cy - rx * sin_r + ry * cos_r)
            } else {
                (dx as f32 + 0.5, dy as f32 + 0.5)
            };
            if px < dst_x0 || px > dst_x0 + dst_w || py < dst_y0 || py > dst_y0 + dst_h {
                continue;
            }
            let nx = ((px - dst_x0) / dst_w).clamp(0.0, 1.0);
            let ny = ((py - dst_y0) / dst_h).clamp(0.0, 1.0);
            let sx_f = (u0 + (u1 - u0) * nx) * (sw - 1.0);
            let sy_f = (v0 + (v1 - v0) * ny) * (sh - 1.0);
            let sx0 = (sx_f.floor() as i32).clamp(0, max_sx);
            let sx1 = (sx0 + 1).min(max_sx);
            let sy0 = (sy_f.floor() as i32).clamp(0, max_sy);
            let sy1 = (sy0 + 1).min(max_sy);
            let fx = sx_f - sx0 as f32;
            let fy = sy_f - sy0 as f32;

            let idx00 = ((sy0 as u32 * src.width + sx0 as u32) * 4) as usize;
            let idx10 = ((sy0 as u32 * src.width + sx1 as u32) * 4) as usize;
            let idx01 = ((sy1 as u32 * src.width + sx0 as u32) * 4) as usize;
            let idx11 = ((sy1 as u32 * src.width + sx1 as u32) * 4) as usize;

            let bilerp = |c: usize| -> f32 {
                let c00 = src.rgba[idx00 + c] as f32;
                let c10 = src.rgba[idx10 + c] as f32;
                let c01 = src.rgba[idx01 + c] as f32;
                let c11 = src.rgba[idx11 + c] as f32;
                let top = c00 + (c10 - c00) * fx;
                let bot = c01 + (c11 - c01) * fx;
                top + (bot - top) * fy
            };

            let sa = (bilerp(3) / 255.0) * alpha;
            if sa <= 0.002 {
                continue;
            }
            let sr = bilerp(0) * tint_rgb[0];
            let sg = bilerp(1) * tint_rgb[1];
            let sb = bilerp(2) * tint_rgb[2];

            let out_idx = ((dy as u32 * frame_w + dx as u32) * 4) as usize;
            let da = out_rgba[out_idx + 3] as f32 / 255.0;
            let out_a = sa + da * (1.0 - sa);
            if out_a > 0.0 {
                let dr = out_rgba[out_idx] as f32;
                let dg = out_rgba[out_idx + 1] as f32;
                let db = out_rgba[out_idx + 2] as f32;
                out_rgba[out_idx] = ((sr * sa + dr * da * (1.0 - sa)) / out_a).round().clamp(0.0, 255.0) as u8;
                out_rgba[out_idx + 1] = ((sg * sa + dg * da * (1.0 - sa)) / out_a).round().clamp(0.0, 255.0) as u8;
                out_rgba[out_idx + 2] = ((sb * sa + db * da * (1.0 - sa)) / out_a).round().clamp(0.0, 255.0) as u8;
                out_rgba[out_idx + 3] = (out_a * 255.0).round().clamp(0.0, 255.0) as u8;
            }
        }
    }
}
