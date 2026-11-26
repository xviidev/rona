use rona_core::element::LoadedElement;
use rona_core::scene::{eval_keyframes, eval_layer_keyframes, SceneNode};
use rona_core::RonaProject;
use rona_media::VideoEncoderCodec;
use rona_render::RenderEngine;
use std::io::{BufRead, BufReader, Write};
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
    /// Mengekspor proyek video ke file MP4 dengan akselerasi hardware
    pub fn export_mp4<P: AsRef<Path>, F: Fn(u32, u32, f64)>(
        project: &RonaProject,
        duration_seconds: f64,
        output_path: P,
        progress_cb: F,
    ) -> Result<ExportStats, ExportError> {
        let width = project.settings.width;
        let height = project.settings.height;
        let fps = project.settings.fps;
        let total_frames = (duration_seconds * fps as f64).ceil() as u32;

        let encoder = VideoEncoderCodec::detect_best();
        let encoder_name = encoder.ffmpeg_name();
        tracing::info!(
            "Memulai ekspor video MP4: {}x{} @ {}fps, {} frame menggunakan {}",
            width, height, fps, total_frames, encoder.display_name()
        );

        let mut cmd = Command::new("ffmpeg");
        cmd.arg("-y")
            .arg("-f").arg("rawvideo")
            .arg("-vcodec").arg("rawvideo")
            .arg("-s").arg(format!("{}x{}", width, height))
            .arg("-pix_fmt").arg("rgba")
            .arg("-r").arg(fps.to_string())
            .arg("-i").arg("-") // baca dari pipe stdin
            .arg("-c:v").arg(encoder_name)
            .arg("-pix_fmt").arg("yuv420p");

        // Jika menggunakan CPU libx264, pasang preset cepat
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
        let mut frame_buffer = vec![0u8; (width * height * 4) as usize];

        for frame_idx in 0..total_frames {
            let timestamp = frame_idx as f64 / fps as f64;
            render_engine.render_frame_into(&mut frame_buffer, project, timestamp);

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
    /// menggunakan single-pass hardware-accelerated FFmpeg pipeline.
    #[allow(clippy::too_many_arguments)]
    pub fn export_workspace_mp4<P: AsRef<Path>, F: Fn(u32, u32, f64)>(
        workspace: &crate::ReelWorkspace,
        asset_paths: &std::collections::HashMap<uuid::Uuid, PathBuf>,
        elements: &[LoadedElement],
        width: u32,
        height: u32,
        fps: u32,
        output_path: P,
        progress_cb: F,
    ) -> Result<ExportStats, ExportError> {
        let duration = workspace.timeline.duration.max(0.1);
        let total_frames = (duration * fps as f64).ceil() as u32;

        let encoder = VideoEncoderCodec::detect_best();
        let encoder_name = encoder.ffmpeg_name();
        tracing::info!(
            "Memulai ekspor cepat (single-pass): {}x{} @ {}fps, {:.2}s ({} frame) via {}",
            width,
            height,
            fps,
            duration,
            total_frames,
            encoder.display_name()
        );

        enum Segment {
            Gap {
                duration: f64,
            },
            Clip {
                path: PathBuf,
                in_point: f64,
                duration: f64,
                speed: f64,
                is_image: bool,
                reversed: bool,
            },
        }

        let mut clips: Vec<&crate::TimelineClip> = workspace
            .timeline
            .tracks
            .get(1)
            .map(|t| t.clips.iter().collect())
            .unwrap_or_default();
        clips.sort_by(|a, b| {
            a.start_time
                .partial_cmp(&b.start_time)
                .unwrap_or(std::cmp::Ordering::Equal)
        });

        let mut segments = Vec::new();
        let mut cursor = 0.0_f64;

        for clip in clips {
            if clip.duration <= 0.01 {
                continue;
            }
            let Some(asset_id) = clip.asset_id else {
                continue;
            };
            let Some(path) = asset_paths.get(&asset_id) else {
                continue;
            };

            if clip.start_time > cursor + 0.01 {
                segments.push(Segment::Gap {
                    duration: clip.start_time - cursor,
                });
            }

            let is_image = path
                .extension()
                .and_then(|e| e.to_str())
                .map(|ext| {
                    matches!(
                        ext.to_ascii_lowercase().as_str(),
                        "png" | "jpg" | "jpeg" | "webp" | "bmp"
                    )
                })
                .unwrap_or(false);

            segments.push(Segment::Clip {
                path: path.clone(),
                in_point: clip.in_point.max(0.0),
                duration: clip.duration,
                speed: clip.speed.max(0.05),
                is_image,
                reversed: clip.reversed,
            });
            cursor = (clip.start_time + clip.duration).max(cursor);
        }

        if segments.is_empty() || duration > cursor + 0.01 {
            segments.push(Segment::Gap {
                duration: (duration - cursor).max(0.1),
            });
        }

        let mut cmd = Command::new("ffmpeg");
        cmd.arg("-y");

        let mut input_idx = 0usize;
        let mut filter_parts = Vec::with_capacity(segments.len() + 1);
        let mut concat_labels = Vec::with_capacity(segments.len());

        for (seg_idx, seg) in segments.iter().enumerate() {
            let out_label = format!("[v{}]", seg_idx);
            match seg {
                Segment::Gap { duration: gap_dur } => {
                    filter_parts.push(format!(
                        "color=c=#0e0e12:s={}x{}:r={}:d={:.3},format=yuv420p{}",
                        width, height, fps, gap_dur, out_label
                    ));
                }
                Segment::Clip {
                    path,
                    in_point,
                    duration: clip_dur,
                    speed,
                    is_image,
                    reversed,
                } => {
                    if *is_image {
                        cmd.arg("-loop")
                            .arg("1")
                            .arg("-t")
                            .arg(format!("{:.3}", clip_dur))
                            .arg("-i")
                            .arg(path);
                    } else {
                        let src_dur = clip_dur * speed;
                        cmd.arg("-hwaccel")
                            .arg("auto")
                            .arg("-ss")
                            .arg(format!("{:.3}", in_point))
                            .arg("-t")
                            .arg(format!("{:.3}", src_dur))
                            .arg("-i")
                            .arg(path);
                    }

                    let pts_expr = if (*speed - 1.0).abs() > 0.01 {
                        format!("setpts=(PTS-STARTPTS)/{:.4}", speed)
                    } else {
                        "setpts=PTS-STARTPTS".to_string()
                    };

                    let rev_filter = if *reversed && !*is_image { ",reverse" } else { "" };
                    filter_parts.push(format!(
                        "[{}:v]{}{},scale={}:{}:force_original_aspect_ratio=decrease,pad={}:{}:(ow-iw)/2:(oh-ih)/2:color=#0e0e12,setsar=1,fps={},format=yuv420p{}",
                        input_idx, pts_expr, rev_filter, width, height, width, height, fps, out_label
                    ));
                    input_idx += 1;
                }
            }
            concat_labels.push(out_label);
        }

        // Kumpulkan klip elemen `.rnef` dari Track 0 (Elemen)
        let element_clips = prepare_element_clips(workspace, elements, width);
        let has_elements = !element_clips.is_empty();

        if has_elements {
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
                segments.len(),
                elem_input_idx
            ));
        } else {
            filter_parts.push(format!(
                "{}concat=n={}:v=1:a=0[outv]",
                concat_labels.join(""),
                segments.len()
            ));
        }

        // Kumpulkan klip audio dari Track 2 (Audio) serta audio dari klip Video (Track 1)
        let mut audio_labels = Vec::new();
        if let Some(audio_track) = workspace.timeline.tracks.get(2) {
            for clip in &audio_track.clips {
                if clip.muted || clip.duration <= 0.01 || clip.volume <= 0.001 {
                    continue;
                }
                let Some(asset_id) = clip.asset_id else {
                    continue;
                };
                let Some(path) = asset_paths.get(&asset_id) else {
                    continue;
                };
                let src_dur = clip.duration * clip.speed.max(0.05);
                cmd.arg("-ss")
                    .arg(format!("{:.3}", clip.in_point.max(0.0)))
                    .arg("-t")
                    .arg(format!("{:.3}", src_dur))
                    .arg("-i")
                    .arg(path);

                let a_label = format!("[a{}]", audio_labels.len());
                let delay_ms = (clip.start_time.max(0.0) * 1000.0).round() as u64;
                filter_parts.push(format!(
                    "[{}:a]asetpts=PTS-STARTPTS,volume={:.3},adelay={}|{}{}",
                    input_idx, clip.volume, delay_ms, delay_ms, a_label
                ));
                audio_labels.push(a_label);
                input_idx += 1;
            }
        }

        // Ikutkan juga audio bawaan dari klip Video di Track 1 jika file memiliki stream audio
        for seg in &segments {
            if let Segment::Clip {
                path,
                in_point,
                duration: clip_dur,
                speed,
                is_image,
                reversed,
            } = seg
            {
                if *is_image || !has_audio_stream(path) {
                    continue;
                }
                // Cari start_time & volume klip terkait
                let clip_meta = workspace
                    .timeline
                    .tracks
                    .get(1)
                    .and_then(|t| {
                        t.clips
                            .iter()
                            .find(|c| (c.in_point - *in_point).abs() < 0.01 && (c.duration - *clip_dur).abs() < 0.01)
                    });
                let start_t = clip_meta.map(|c| c.start_time).unwrap_or(0.0);
                let is_muted = clip_meta.is_some_and(|c| c.muted);
                let vol = clip_meta.map(|c| c.volume).unwrap_or(1.0);
                if is_muted || vol <= 0.001 {
                    continue;
                }

                let src_dur = clip_dur * speed;
                cmd.arg("-ss")
                    .arg(format!("{:.3}", in_point))
                    .arg("-t")
                    .arg(format!("{:.3}", src_dur))
                    .arg("-i")
                    .arg(path);

                let a_label = format!("[a{}]", audio_labels.len());
                let delay_ms = (start_t.max(0.0) * 1000.0).round() as u64;
                let arev = if *reversed { ",areverse" } else { "" };
                filter_parts.push(format!(
                    "[{}:a]asetpts=PTS-STARTPTS{},volume={:.3},adelay={}|{}{}",
                    input_idx, arev, vol, delay_ms, delay_ms, a_label
                ));
                audio_labels.push(a_label);
                input_idx += 1;
            }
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
                .arg("192k")
                .arg("-shortest");
        }

        cmd.arg("-c:v")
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
            .stdin(if has_elements {
                Stdio::piped()
            } else {
                Stdio::null()
            })
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());

        let start_time = Instant::now();
        let mut child = cmd.spawn().map_err(ExportError::ProcessSpawn)?;

        let writer_handle = if has_elements {
            let mut stdin = child.stdin.take();
            Some(std::thread::spawn(move || {
                if let Some(ref mut pipe) = stdin {
                    let mut frame_buf = vec![0u8; (width * height * 4) as usize];
                    for f in 0..total_frames {
                        let t = f as f64 / fps as f64;
                        render_element_overlay_frame(&element_clips, width, height, t, &mut frame_buf);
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

struct RasterizedNode {
    width: u32,
    height: u32,
    rgba: Vec<u8>, // Straight RGBA
}

struct PreparedLayer {
    layer: rona_core::scene::SceneLayer,
    nodes: Vec<RasterizedNode>,
}

struct PreparedElementClip {
    clip: crate::TimelineClip,
    element: LoadedElement,
    layers: Vec<PreparedLayer>,
}

fn prepare_element_clips(
    workspace: &crate::ReelWorkspace,
    elements: &[LoadedElement],
    frame_width: u32,
) -> Vec<PreparedElementClip> {
    let Some(el_track) = workspace.timeline.tracks.first() else {
        return Vec::new();
    };

    let mut prepared = Vec::new();
    for clip in &el_track.clips {
        if clip.duration <= 0.01 {
            continue;
        }
        let Some(el_id) = clip.asset_id else {
            continue;
        };
        let Some(el) = elements.iter().find(|e| e.manifest.id == el_id) else {
            continue;
        };

        let cw = el.definition.canvas.width.max(1) as f32;
        let ch = el.definition.canvas.height.max(1) as f32;
        let width_ratio = el.definition.placement.width_ratio.unwrap_or(0.4);
        let raster_w = ((frame_width as f32 * width_ratio * clip.scale * 2.0).round() as u32).max(256);

        let mut layers = Vec::new();
        for layer in &el.definition.layers {
            if !layer.visible {
                continue;
            }
            let mut nodes = Vec::new();
            for node in &layer.nodes {
                if let SceneNode::Path { d, scale, .. } = node {
                    let vb_w = cw / (*scale).max(0.01);
                    let vb_h = ch / (*scale).max(0.01);
                    let raster_h = ((raster_w as f32 * (vb_h / vb_w.max(0.01))).round() as u32).max(1);
                    if let Some(rast) = rasterize_svg_path(d, vb_w, vb_h, raster_w, raster_h) {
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

fn render_element_overlay_frame(
    clips: &[PreparedElementClip],
    frame_w: u32,
    frame_h: u32,
    t: f64,
    out_rgba: &mut [u8],
) {
    out_rgba.fill(0);
    for prep_clip in clips {
        let clip = &prep_clip.clip;
        if t < clip.start_time || t > clip.start_time + clip.duration {
            continue;
        }
        let local_t = (t - clip.start_time).max(0.0);
        let (k_scale, k_px, k_py, k_op) = clip.eval_transform(t);
        let def = &prep_clip.element.definition;
        let cw = def.canvas.width.max(1) as f32;
        let ch = def.canvas.height.max(1) as f32;

        let root_tf = eval_keyframes(&def.keyframes, local_t, clip.duration);
        let placement = &def.placement;
        let width_ratio = placement.width_ratio.unwrap_or(0.4);

        let target_w = (frame_w as f32 * width_ratio * root_tf.scale_x * k_scale).max(4.0);
        let target_h = target_w * (ch / cw) * (root_tf.scale_y / root_tf.scale_x.max(0.001));
        let px_per_unit = target_w / cw;

        let center_x = frame_w as f32 * placement.x_ratio
            + k_px * (frame_w as f32 / 1080.0)
            + root_tf.x * px_per_unit;
        let center_y = frame_h as f32 * placement.y_ratio
            + k_py * (frame_h as f32 / 1920.0)
            + root_tf.y * px_per_unit;
        let base_x = center_x - target_w * 0.5;
        let base_y = center_y - target_h * 0.5;

        for prep_layer in &prep_clip.layers {
            let layer_tf = eval_layer_keyframes(&prep_layer.layer, local_t, clip.duration);
            let alpha = (root_tf.opacity * layer_tf.opacity * placement.opacity * k_op)
                .clamp(0.0, 1.0);
            if alpha <= 0.01 {
                continue;
            }
            let tint_rgb = resolve_export_color_rgb(&prep_clip.element, &clip.param_values);

            let u0 = layer_tf.clip_left.clamp(0.0, 1.0);
            let u1 = layer_tf.clip_right.clamp(u0, 1.0);
            let v0 = layer_tf.clip_top.clamp(0.0, 1.0);
            let v1 = layer_tf.clip_bottom.clamp(v0, 1.0);
            if u1 - u0 <= 0.002 || v1 - v0 <= 0.002 {
                continue;
            }

            let dst_x0 = base_x + u0 * target_w + layer_tf.x * px_per_unit;
            let dst_y0 = base_y + v0 * target_h + layer_tf.y * px_per_unit;
            let dst_w = (u1 - u0) * target_w * layer_tf.scale_x;
            let dst_h = (v1 - v0) * target_h * layer_tf.scale_y;
            let rot_deg = root_tf.rotation_deg + layer_tf.rotation_deg;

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
    el: &LoadedElement,
    param_values: &std::collections::HashMap<String, serde_json::Value>,
) -> [f32; 3] {
    let hex = param_values
        .get("color")
        .and_then(|v| v.as_str())
        .or_else(|| {
            el.manifest.params.iter().find_map(|p| {
                if p.key == "color" {
                    if let rona_core::element::ElementParamKind::Color { default_hex } = &p.kind {
                        Some(default_hex.as_str())
                    } else {
                        None
                    }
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
