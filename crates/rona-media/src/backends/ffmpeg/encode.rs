use std::fs::File;
use std::io::BufWriter;
use std::path::Path;
use std::sync::OnceLock;

use ffmpeg_next as ffmpeg;
use ffmpeg_next::codec;
use ffmpeg_next::format::{Pixel, Sample};
use ffmpeg_next::software::resampling::Context as ResampleContext;
use ffmpeg_next::software::scaling::{Context as ScaleContext, Flags};
use ffmpeg_next::util::frame::audio::Audio as AudioFrame;
use ffmpeg_next::util::frame::video::Video as VideoFrame;
use ffmpeg_next::{ChannelLayout, Dictionary, Packet, Rational};

use crate::{
    HardwareAccelPreference, MediaError, VideoCodecKind, VideoEncodeConfig, VideoEncodeSink,
    VideoPixelFormat, VideoQualityPreset,
};

#[derive(Debug, Clone, Copy)]
struct ResolvedEncoder {
    ffmpeg_name: &'static str,
    display_name: &'static str,
    is_hardware: bool,
    pix_fmt: Pixel,
}

static BEST_H264_ENCODER: OnceLock<ResolvedEncoder> = OnceLock::new();

pub fn has_hardware_h264_encoder() -> bool {
    detect_best_h264_encoder().is_hardware
}

fn detect_best_h264_encoder() -> ResolvedEncoder {
    *BEST_H264_ENCODER.get_or_init(|| {
        let candidates = [
            ResolvedEncoder {
                ffmpeg_name: "h264_nvenc",
                display_name: "NVIDIA NVENC (FFmpeg)",
                is_hardware: true,
                pix_fmt: Pixel::NV12,
            },
            ResolvedEncoder {
                ffmpeg_name: "h264_amf",
                display_name: "AMD AMF (FFmpeg)",
                is_hardware: true,
                pix_fmt: Pixel::NV12,
            },
            ResolvedEncoder {
                ffmpeg_name: "h264_qsv",
                display_name: "Intel QuickSync (FFmpeg)",
                is_hardware: true,
                pix_fmt: Pixel::NV12,
            },
            ResolvedEncoder {
                ffmpeg_name: "h264_videotoolbox",
                display_name: "Apple VideoToolbox (FFmpeg)",
                is_hardware: true,
                pix_fmt: Pixel::NV12,
            },
            ResolvedEncoder {
                ffmpeg_name: "libx264",
                display_name: "CPU x264 (FFmpeg)",
                is_hardware: false,
                pix_fmt: Pixel::YUV420P,
            },
            ResolvedEncoder {
                ffmpeg_name: "libopenh264",
                display_name: "CPU OpenH264 (FFmpeg)",
                is_hardware: false,
                pix_fmt: Pixel::YUV420P,
            },
            ResolvedEncoder {
                ffmpeg_name: "mpeg4",
                display_name: "CPU MPEG-4 (FFmpeg)",
                is_hardware: false,
                pix_fmt: Pixel::YUV420P,
            },
        ];

        for cand in candidates {
            if probe_encoder_opens(cand) {
                return cand;
            }
        }

        ResolvedEncoder {
            ffmpeg_name: "libx264",
            display_name: "CPU x264 (FFmpeg)",
            is_hardware: false,
            pix_fmt: Pixel::YUV420P,
        }
    })
}

fn probe_encoder_opens(cand: ResolvedEncoder) -> bool {
    let Some(codec) = ffmpeg::encoder::find_by_name(cand.ffmpeg_name) else {
        return false;
    };
    let ctx = codec::context::Context::new_with_codec(codec);
    let Ok(mut video) = ctx.encoder().video() else {
        return false;
    };
    video.set_width(256);
    video.set_height(256);
    video.set_format(cand.pix_fmt);
    video.set_time_base(Rational::new(1, 30));
    video.set_frame_rate(Some(Rational::new(30, 1)));
    video.set_bit_rate(1_000_000);
    let prev_level = ffmpeg::log::get_level();
    ffmpeg::log::set_level(ffmpeg::log::Level::Quiet);
    let ok = video.open().is_ok();
    if let Ok(lvl) = prev_level {
        ffmpeg::log::set_level(lvl);
    }
    ok
}

fn resolve_encoder(config: &VideoEncodeConfig) -> ResolvedEncoder {
    match config.codec {
        VideoCodecKind::H264 => {
            if config.hardware_accel == HardwareAccelPreference::SoftwareOnly {
                for cand in [
                    ResolvedEncoder {
                        ffmpeg_name: "libx264",
                        display_name: "CPU x264 (FFmpeg)",
                        is_hardware: false,
                        pix_fmt: Pixel::YUV420P,
                    },
                    ResolvedEncoder {
                        ffmpeg_name: "libopenh264",
                        display_name: "CPU OpenH264 (FFmpeg)",
                        is_hardware: false,
                        pix_fmt: Pixel::YUV420P,
                    },
                    ResolvedEncoder {
                        ffmpeg_name: "mpeg4",
                        display_name: "CPU MPEG-4 (FFmpeg)",
                        is_hardware: false,
                        pix_fmt: Pixel::YUV420P,
                    },
                ] {
                    if probe_encoder_opens(cand) {
                        return cand;
                    }
                }
            }
            detect_best_h264_encoder()
        }
        VideoCodecKind::Hevc => {
            let mut list: Vec<ResolvedEncoder> = Vec::new();
            if config.hardware_accel != HardwareAccelPreference::SoftwareOnly {
                list.extend([
                    ResolvedEncoder {
                        ffmpeg_name: "hevc_nvenc",
                        display_name: "NVIDIA HEVC NVENC (FFmpeg)",
                        is_hardware: true,
                        pix_fmt: Pixel::NV12,
                    },
                    ResolvedEncoder {
                        ffmpeg_name: "hevc_amf",
                        display_name: "AMD HEVC AMF (FFmpeg)",
                        is_hardware: true,
                        pix_fmt: Pixel::NV12,
                    },
                    ResolvedEncoder {
                        ffmpeg_name: "hevc_qsv",
                        display_name: "Intel HEVC QuickSync (FFmpeg)",
                        is_hardware: true,
                        pix_fmt: Pixel::NV12,
                    },
                    ResolvedEncoder {
                        ffmpeg_name: "hevc_videotoolbox",
                        display_name: "Apple HEVC VideoToolbox (FFmpeg)",
                        is_hardware: true,
                        pix_fmt: Pixel::NV12,
                    },
                ]);
            }
            list.push(ResolvedEncoder {
                ffmpeg_name: "libx265",
                display_name: "CPU x265 (FFmpeg)",
                is_hardware: false,
                pix_fmt: Pixel::YUV420P,
            });
            for cand in list {
                if probe_encoder_opens(cand) {
                    return cand;
                }
            }
            detect_best_h264_encoder()
        }
        VideoCodecKind::Vp9 => {
            for cand in [
                ResolvedEncoder {
                    ffmpeg_name: "libvpx-vp9",
                    display_name: "VP9 (FFmpeg)",
                    is_hardware: false,
                    pix_fmt: Pixel::YUV420P,
                },
                ResolvedEncoder {
                    ffmpeg_name: "libvpx",
                    display_name: "VP8 (FFmpeg)",
                    is_hardware: false,
                    pix_fmt: Pixel::YUV420P,
                },
            ] {
                if probe_encoder_opens(cand) {
                    return cand;
                }
            }
            detect_best_h264_encoder()
        }
        VideoCodecKind::Av1 => {
            for cand in [
                ResolvedEncoder {
                    ffmpeg_name: "libsvtav1",
                    display_name: "SVT-AV1 (FFmpeg)",
                    is_hardware: false,
                    pix_fmt: Pixel::YUV420P,
                },
                ResolvedEncoder {
                    ffmpeg_name: "libaom-av1",
                    display_name: "AOM-AV1 (FFmpeg)",
                    is_hardware: false,
                    pix_fmt: Pixel::YUV420P,
                },
            ] {
                if probe_encoder_opens(cand) {
                    return cand;
                }
            }
            detect_best_h264_encoder()
        }
        VideoCodecKind::Gif => ResolvedEncoder {
            ffmpeg_name: "gif",
            display_name: "GIF Encoder",
            is_hardware: false,
            pix_fmt: Pixel::RGBA,
        },
    }
}

pub fn open_sink(
    output: &Path,
    config: &VideoEncodeConfig,
) -> Result<Box<dyn VideoEncodeSink>, MediaError> {
    if let Some(parent) = output.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent)?;
        }
    }

    let is_gif = config.codec == VideoCodecKind::Gif
        || output
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("gif"));
    if is_gif {
        return Ok(Box::new(GifEncodeSink::open(output, config)?));
    }

    Ok(Box::new(FfmpegVideoEncodeSink::open(output, config)?))
}

struct GifEncodeSink {
    encoder: image::codecs::gif::GifEncoder<BufWriter<File>>,
    width: u32,
    height: u32,
    delay_ms: u32,
}

impl GifEncodeSink {
    fn open(output: &Path, config: &VideoEncodeConfig) -> Result<Self, MediaError> {
        let file = File::create(output)?;
        let mut encoder = image::codecs::gif::GifEncoder::new_with_speed(BufWriter::new(file), 10);
        encoder
            .set_repeat(image::codecs::gif::Repeat::Infinite)
            .map_err(|e| MediaError::EncodeFailed(format!("Gagal mengatur loop GIF: {e}")))?;
        let delay_ms = (1000.0 / config.fps.max(1) as f64).round().max(10.0) as u32;
        Ok(Self {
            encoder,
            width: config.width,
            height: config.height,
            delay_ms,
        })
    }
}

impl VideoEncodeSink for GifEncodeSink {
    fn encoder_name(&self) -> &'static str {
        "GIF Encoder"
    }

    fn prefers_nv12(&self) -> bool {
        false
    }

    fn write_video_frame(
        &mut self,
        _frame_index: u32,
        _pts_secs: f64,
        data: &[u8],
        format: VideoPixelFormat,
    ) -> Result<(), MediaError> {
        let rgba: Vec<u8> = match format {
            VideoPixelFormat::Rgba8 => data.to_vec(),
            VideoPixelFormat::Bgra8 => {
                let mut out = data.to_vec();
                for px in out.as_chunks_mut::<4>().0 {
                    px.swap(0, 2);
                }
                out
            }
            VideoPixelFormat::Nv12 { .. } => {
                return Err(MediaError::EncodeFailed(
                    "GIF encoder membutuhkan frame RGBA8".to_string(),
                ));
            }
        };
        let img = image::RgbaImage::from_raw(self.width, self.height, rgba).ok_or_else(|| {
            MediaError::EncodeFailed("Ukuran buffer frame RGBA tidak sesuai dimensi GIF".to_string())
        })?;
        let frame = image::Frame::from_parts(
            img,
            0,
            0,
            image::Delay::from_numer_denom_ms(self.delay_ms, 1),
        );
        self.encoder
            .encode_frame(frame)
            .map_err(|e| MediaError::EncodeFailed(format!("Gagal encode frame GIF: {e}")))
    }

    fn finish(self: Box<Self>) -> Result<(), MediaError> {
        drop(self.encoder);
        Ok(())
    }
}

struct AudioEncodeState {
    stream_index: usize,
    encoder: ffmpeg::encoder::Audio,
    resampler: ResampleContext,
    input_rate: u32,
    input_channels: u16,
    input_layout: ChannelLayout,
    frame_size: usize,
    pending_interleaved: Vec<f32>,
    next_pts: i64,
}

struct FfmpegVideoEncodeSink {
    octx: ffmpeg::format::context::Output,
    video_stream_index: usize,
    video_encoder: ffmpeg::encoder::Video,
    video_time_base: Rational,
    resolved: ResolvedEncoder,
    width: u32,
    height: u32,
    scaler: Option<ScaleContext>,
    scaler_src_fmt: Option<Pixel>,
    audio: Option<AudioEncodeState>,
    finished: bool,
}

impl FfmpegVideoEncodeSink {
    fn open(output: &Path, config: &VideoEncodeConfig) -> Result<Self, MediaError> {
        let mut octx = ffmpeg::format::output(output).map_err(|e| {
            MediaError::EncodeFailed(format!(
                "Gagal membuat kontainer output '{}': {e}",
                output.display()
            ))
        })?;

        let global_header = octx
            .format()
            .flags()
            .contains(ffmpeg::format::Flags::GLOBAL_HEADER);

        let resolved = resolve_encoder(config);
        let codec = ffmpeg::encoder::find_by_name(resolved.ffmpeg_name)
            .or_else(|| ffmpeg::encoder::find(codec::Id::H264))
            .ok_or_else(|| {
                MediaError::EncodeFailed(format!(
                    "Encoder '{}' tidak ditemukan di FFmpeg",
                    resolved.ffmpeg_name
                ))
            })?;

        let mut ost = octx
            .add_stream(codec)
            .map_err(|e| MediaError::EncodeFailed(format!("Gagal menambah stream video: {e}")))?;
        let video_stream_index = ost.index();

        let video_tb = Rational::new(1, config.fps.max(1) as i32);
        let ctx = codec::context::Context::new_with_codec(codec);
        let mut enc = ctx
            .encoder()
            .video()
            .map_err(|e| MediaError::EncodeFailed(format!("Gagal menyiapkan encoder video: {e}")))?;

        enc.set_width(config.width);
        enc.set_height(config.height);
        enc.set_format(resolved.pix_fmt);
        enc.set_time_base(video_tb);
        enc.set_frame_rate(Some(Rational::new(config.fps.max(1) as i32, 1)));

        let target_bps = config.resolved_bitrate_bps();
        let use_constrained_cq =
            config.bitrate_bps.is_none() && encoder_supports_constrained_cq(resolved.ffmpeg_name);
        if use_constrained_cq {
            enc.set_bit_rate(0);
            enc.set_max_bit_rate(target_bps as usize);
        } else {
            enc.set_bit_rate(target_bps as usize);
        }
        enc.set_gop((config.fps.max(1) * 2).clamp(15, 120));

        if config.bt709 {
            enc.set_colorspace(ffmpeg::color::Space::BT709);
            enc.set_color_range(ffmpeg::color::Range::MPEG);
        }
        if global_header {
            enc.set_flags(codec::Flags::GLOBAL_HEADER);
        }

        let opts = build_encoder_options(
            resolved.ffmpeg_name,
            config.quality,
            use_constrained_cq.then_some(target_bps),
        );
        let video_encoder = enc
            .open_with(opts)
            .map_err(|e| {
                MediaError::EncodeFailed(format!(
                    "Gagal membuka encoder video '{}': {e}",
                    resolved.ffmpeg_name
                ))
            })?;
        ost.set_parameters(&video_encoder);
        ost.set_time_base(video_tb);

        let audio = if let (Some(sr), Some(ch)) = (config.audio_sample_rate, config.audio_channels) {
            let is_webm = output
                .extension()
                .and_then(|e| e.to_str())
                .is_some_and(|e| e.eq_ignore_ascii_case("webm"));
            open_audio_stream(
                &mut octx,
                sr.max(8_000),
                ch.clamp(1, 2),
                config.audio_bitrate_bps.unwrap_or(192_000),
                is_webm,
                global_header,
            )
            .ok()
        } else {
            None
        };

        let mut header_opts = Dictionary::new();
        let is_mp4_mov = output
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("mp4") || e.eq_ignore_ascii_case("mov"));
        if is_mp4_mov {
            header_opts.set("movflags", "+faststart");
        }

        octx.write_header_with(header_opts).map_err(|e| {
            MediaError::EncodeFailed(format!("Gagal menulis header kontainer: {e}"))
        })?;

        Ok(Self {
            octx,
            video_stream_index,
            video_encoder,
            video_time_base: video_tb,
            resolved,
            width: config.width,
            height: config.height,
            scaler: None,
            scaler_src_fmt: None,
            audio,
            finished: false,
        })
    }

    fn drain_video_packets(&mut self) -> Result<(), MediaError> {
        let mut packet = Packet::empty();
        let ost_tb = self
            .octx
            .stream(self.video_stream_index)
            .ok_or_else(|| MediaError::EncodeFailed("Stream video output tidak ditemukan".to_string()))?
            .time_base();
        while self.video_encoder.receive_packet(&mut packet).is_ok() {
            packet.set_stream(self.video_stream_index);
            packet.rescale_ts(self.video_time_base, ost_tb);
            packet.write_interleaved(&mut self.octx).map_err(|e| {
                MediaError::EncodeFailed(format!("Gagal menulis paket video: {e}"))
            })?;
        }
        Ok(())
    }

    fn drain_audio_packets(&mut self) -> Result<(), MediaError> {
        let Some(ref mut audio) = self.audio else {
            return Ok(());
        };
        let mut packet = Packet::empty();
        let enc_tb = audio.encoder.time_base();
        let ost_tb = self
            .octx
            .stream(audio.stream_index)
            .ok_or_else(|| MediaError::EncodeFailed("Stream audio output tidak ditemukan".to_string()))?
            .time_base();
        while audio.encoder.receive_packet(&mut packet).is_ok() {
            packet.set_stream(audio.stream_index);
            packet.rescale_ts(enc_tb, ost_tb);
            packet.write_interleaved(&mut self.octx).map_err(|e| {
                MediaError::EncodeFailed(format!("Gagal menulis paket audio: {e}"))
            })?;
        }
        Ok(())
    }

    fn encode_pending_audio(&mut self, flush_partial: bool) -> Result<(), MediaError> {
        let Some(ref mut audio) = self.audio else {
            return Ok(());
        };
        let ch = audio.input_channels as usize;
        let frame_samples = audio.frame_size.max(1024);
        let chunk_floats = frame_samples * ch;

        while audio.pending_interleaved.len() >= chunk_floats
            || (flush_partial && !audio.pending_interleaved.is_empty())
        {
            let take = audio.pending_interleaved.len().min(chunk_floats);
            let mut slice: Vec<f32> = audio.pending_interleaved.drain(..take).collect();
            let actual_samples = slice.len() / ch;
            if actual_samples == 0 {
                break;
            }
            if flush_partial && slice.len() < chunk_floats {
                slice.resize(chunk_floats, 0.0);
            }
            let n_samples = slice.len() / ch;

            let mut src_frame = AudioFrame::new(
                Sample::F32(ffmpeg::format::sample::Type::Packed),
                n_samples,
                audio.input_layout,
            );
            src_frame.set_rate(audio.input_rate);
            let dst_bytes = src_frame.data_mut(0);
            let max_floats = slice.len().min(dst_bytes.len() / 4);
            for (chunk, &sample) in dst_bytes
                .chunks_exact_mut(4)
                .take(max_floats)
                .zip(slice.iter())
            {
                chunk.copy_from_slice(&sample.to_le_bytes());
            }

            let mut dst_frame = AudioFrame::empty();
            audio
                .resampler
                .run(&src_frame, &mut dst_frame)
                .map_err(|e| MediaError::EncodeFailed(format!("Gagal resample audio: {e}")))?;
            dst_frame.set_pts(Some(audio.next_pts));
            audio.next_pts += dst_frame.samples() as i64;

            audio
                .encoder
                .send_frame(&dst_frame)
                .map_err(|e| MediaError::EncodeFailed(format!("Gagal kirim frame audio: {e}")))?;
            {
                let mut packet = Packet::empty();
                let enc_tb = audio.encoder.time_base();
                let ost_tb = self
                    .octx
                    .stream(audio.stream_index)
                    .ok_or_else(|| MediaError::EncodeFailed("Stream audio output tidak ditemukan".to_string()))?
                    .time_base();
                while audio.encoder.receive_packet(&mut packet).is_ok() {
                    packet.set_stream(audio.stream_index);
                    packet.rescale_ts(enc_tb, ost_tb);
                    packet.write_interleaved(&mut self.octx).map_err(|e| {
                        MediaError::EncodeFailed(format!("Gagal menulis paket audio: {e}"))
                    })?;
                }
            }
        }
        Ok(())
    }
}

// SAFETY: FfmpegVideoEncodeSink owns its FFmpeg contexts exclusively and is only accessed via `&mut self`.
unsafe impl Send for FfmpegVideoEncodeSink {}

impl VideoEncodeSink for FfmpegVideoEncodeSink {
    fn encoder_name(&self) -> &'static str {
        self.resolved.display_name
    }

    fn prefers_nv12(&self) -> bool {
        true
    }

    fn write_video_frame(
        &mut self,
        frame_index: u32,
        _pts_secs: f64,
        data: &[u8],
        format: VideoPixelFormat,
    ) -> Result<(), MediaError> {
        let w = self.width;
        let h = self.height;
        let expected = format.expected_byte_len(w, h);
        if data.len() < expected {
            return Err(MediaError::EncodeFailed(format!(
                "Buffer frame terlalu kecil: {} < {} byte",
                data.len(),
                expected
            )));
        }

        // Fast path: NV12 -> YUV420P (CPU x264/x265/VP9/AV1) via direct UV de-interleave
        // (eliminates intermediate NV12 VideoFrame allocation + full-frame swscale pass, bit-exact!).
        if matches!(format, VideoPixelFormat::Nv12 { .. }) && self.resolved.pix_fmt == Pixel::YUV420P {
            let mut yuv = VideoFrame::new(Pixel::YUV420P, w, h);
            let w_us = w as usize;
            let h_us = h as usize;
            let y_len = w_us * h_us;
            let s0 = yuv.stride(0);
            copy_packed_rows(&data[..y_len], w_us, h_us, yuv.data_mut(0), s0);
            let uv_src = &data[y_len..y_len + y_len / 2];
            let half_w = w_us / 2;
            let half_h = h_us / 2;
            let u_stride = yuv.stride(1);
            let v_stride = yuv.stride(2);
            let mut u_buf = vec![0u8; half_w];
            let mut v_buf = vec![0u8; half_w];
            for r in 0..half_h {
                let src_row = &uv_src[r * w_us..r * w_us + w_us];
                for (i, pair) in src_row.chunks_exact(2).take(half_w).enumerate() {
                    u_buf[i] = pair[0];
                    v_buf[i] = pair[1];
                }
                yuv.data_mut(1)[r * u_stride..r * u_stride + half_w].copy_from_slice(&u_buf);
                yuv.data_mut(2)[r * v_stride..r * v_stride + half_w].copy_from_slice(&v_buf);
            }
            yuv.set_pts(Some(frame_index as i64));
            self.video_encoder
                .send_frame(&yuv)
                .map_err(|e| MediaError::EncodeFailed(format!("Gagal kirim frame video: {e}")))?;
            return self.drain_video_packets();
        }

        let (src_pix, mut src_frame) = match format {
            VideoPixelFormat::Rgba8 => {
                let mut f = VideoFrame::new(Pixel::RGBA, w, h);
                let s0 = f.stride(0);
                copy_packed_rows(data, (w * 4) as usize, h as usize, f.data_mut(0), s0);
                (Pixel::RGBA, f)
            }
            VideoPixelFormat::Bgra8 => {
                let mut f = VideoFrame::new(Pixel::BGRA, w, h);
                let s0 = f.stride(0);
                copy_packed_rows(data, (w * 4) as usize, h as usize, f.data_mut(0), s0);
                (Pixel::BGRA, f)
            }
            VideoPixelFormat::Nv12 { .. } => {
                let mut f = VideoFrame::new(Pixel::NV12, w, h);
                let y_len = (w * h) as usize;
                let s0 = f.stride(0);
                copy_packed_rows(&data[..y_len], w as usize, h as usize, f.data_mut(0), s0);
                let s1 = f.stride(1);
                copy_packed_rows(
                    &data[y_len..y_len + y_len / 2],
                    w as usize,
                    (h / 2) as usize,
                    f.data_mut(1),
                    s1,
                );
                (Pixel::NV12, f)
            }
        };

        let mut frame_to_encode = if src_pix == self.resolved.pix_fmt {
            src_frame.set_pts(Some(frame_index as i64));
            src_frame
        } else {
            if self.scaler_src_fmt != Some(src_pix) {
                let ctx = ScaleContext::get(
                    src_pix,
                    w,
                    h,
                    self.resolved.pix_fmt,
                    w,
                    h,
                    Flags::BILINEAR,
                )
                .map_err(|e| MediaError::EncodeFailed(format!("Gagal buat scaler encode: {e}")))?;
                self.scaler = Some(ctx);
                self.scaler_src_fmt = Some(src_pix);
            }
            let mut converted = VideoFrame::empty();
            self.scaler
                .as_mut()
                .ok_or_else(|| MediaError::EncodeFailed("Scaler encode belum diinisialisasi".to_string()))?
                .run(&src_frame, &mut converted)
                .map_err(|e| MediaError::EncodeFailed(format!("Gagal konversi format piksel: {e}")))?;
            converted.set_pts(Some(frame_index as i64));
            converted
        };

        frame_to_encode.set_pts(Some(frame_index as i64));
        self.video_encoder
            .send_frame(&frame_to_encode)
            .map_err(|e| MediaError::EncodeFailed(format!("Gagal kirim frame video: {e}")))?;
        self.drain_video_packets()
    }

    fn write_audio_pcm(
        &mut self,
        _pts_secs: f64,
        interleaved_f32: &[f32],
    ) -> Result<(), MediaError> {
        if let Some(ref mut audio) = self.audio {
            audio.pending_interleaved.extend_from_slice(interleaved_f32);
        }
        self.encode_pending_audio(false)
    }

    fn finish(mut self: Box<Self>) -> Result<(), MediaError> {
        if self.finished {
            return Ok(());
        }
        self.finished = true;

        self.video_encoder
            .send_eof()
            .map_err(|e| MediaError::EncodeFailed(format!("Gagal flush encoder video: {e}")))?;
        self.drain_video_packets()?;

        if self.audio.is_some() {
            self.encode_pending_audio(true)?;
            if let Some(ref mut audio) = self.audio {
                let _ = audio.encoder.send_eof();
            }
            self.drain_audio_packets()?;
        }

        self.octx
            .write_trailer()
            .map_err(|e| MediaError::EncodeFailed(format!("Gagal menulis trailer kontainer: {e}")))?;
        Ok(())
    }
}

fn open_audio_stream(
    octx: &mut ffmpeg::format::context::Output,
    sample_rate: u32,
    channels: u16,
    bitrate_bps: u32,
    is_webm: bool,
    global_header: bool,
) -> Result<AudioEncodeState, MediaError> {
    let codec = if is_webm {
        ffmpeg::encoder::find_by_name("libopus")
            .or_else(|| ffmpeg::encoder::find(codec::Id::OPUS))
            .or_else(|| ffmpeg::encoder::find_by_name("libvorbis"))
    } else {
        ffmpeg::encoder::find(codec::Id::AAC).or_else(|| ffmpeg::encoder::find_by_name("aac"))
    }
    .ok_or_else(|| MediaError::EncodeFailed("Encoder audio tidak ditemukan".to_string()))?;

    let mut ost = octx
        .add_stream(codec)
        .map_err(|e| MediaError::EncodeFailed(format!("Gagal tambah stream audio: {e}")))?;
    let stream_index = ost.index();

    let ctx = codec::context::Context::new_with_codec(codec);
    let mut enc = ctx
        .encoder()
        .audio()
        .map_err(|e| MediaError::EncodeFailed(format!("Gagal buat konteks encoder audio: {e}")))?;

    let target_fmt = codec
        .audio()
        .ok()
        .and_then(|a| a.formats().and_then(|mut f| f.next()))
        .unwrap_or(Sample::F32(ffmpeg::format::sample::Type::Planar));

    let layout = if channels == 1 {
        ChannelLayout::MONO
    } else {
        ChannelLayout::STEREO
    };

    enc.set_rate(sample_rate as i32);
    enc.set_channel_layout(layout);
    enc.set_format(target_fmt);
    enc.set_bit_rate(bitrate_bps as usize);
    enc.set_time_base(Rational::new(1, sample_rate as i32));
    if global_header {
        enc.set_flags(codec::Flags::GLOBAL_HEADER);
    }

    let encoder = enc
        .open()
        .map_err(|e| MediaError::EncodeFailed(format!("Gagal membuka encoder audio: {e}")))?;
    let frame_size = encoder.frame_size() as usize;
    ost.set_parameters(&encoder);
    ost.set_time_base(Rational::new(1, sample_rate as i32));

    let resampler = ResampleContext::get(
        Sample::F32(ffmpeg::format::sample::Type::Packed),
        layout,
        sample_rate,
        target_fmt,
        layout,
        sample_rate,
    )
    .map_err(|e| MediaError::EncodeFailed(format!("Gagal buat resampler encode audio: {e}")))?;

    Ok(AudioEncodeState {
        stream_index,
        encoder,
        resampler,
        input_rate: sample_rate,
        input_channels: channels,
        input_layout: layout,
        frame_size: if frame_size > 0 { frame_size } else { 1024 },
        pending_interleaved: Vec::new(),
        next_pts: 0,
    })
}

fn encoder_supports_constrained_cq(ffmpeg_name: &str) -> bool {
    matches!(
        ffmpeg_name,
        "libx264"
            | "libx265"
            | "h264_nvenc"
            | "hevc_nvenc"
            | "h264_amf"
            | "hevc_amf"
            | "h264_qsv"
            | "hevc_qsv"
            | "libvpx-vp9"
            | "libsvtav1"
            | "libaom-av1"
    )
}

fn build_encoder_options(
    ffmpeg_name: &str,
    quality: VideoQualityPreset,
    maxrate_bps: Option<u32>,
) -> Dictionary<'static> {
    let mut opts = Dictionary::new();
    match ffmpeg_name {
        "libx264" | "libx265" => {
            let (preset, crf) = match quality {
                VideoQualityPreset::Draft => ("ultrafast", "24"),
                VideoQualityPreset::Medium => ("veryfast", "20"),
                VideoQualityPreset::High => ("fast", "17"),
                VideoQualityPreset::Ultra => ("medium", "14"),
            };
            opts.set("preset", preset);
            opts.set("crf", crf);
        }
        "h264_nvenc" | "hevc_nvenc" => {
            let (preset, cq) = match quality {
                VideoQualityPreset::Draft => ("p3", "26"),
                VideoQualityPreset::Medium => ("p4", "22"),
                VideoQualityPreset::High => ("p4", "18"),
                VideoQualityPreset::Ultra => ("p5", "14"),
            };
            opts.set("preset", preset);
            opts.set("rc", "vbr");
            opts.set("cq", cq);
        }
        "h264_amf" | "hevc_amf" => {
            let (q, qp) = match quality {
                VideoQualityPreset::Draft => ("speed", "26"),
                VideoQualityPreset::Medium => ("balanced", "22"),
                VideoQualityPreset::High => ("quality", "18"),
                VideoQualityPreset::Ultra => ("quality", "15"),
            };
            opts.set("quality", q);
            if maxrate_bps.is_some() {
                opts.set("rc", "cqp");
                opts.set("qp_i", qp);
                opts.set("qp_p", qp);
            }
        }
        "h264_qsv" | "hevc_qsv" => {
            let (preset, gq) = match quality {
                VideoQualityPreset::Draft => ("veryfast", "26"),
                VideoQualityPreset::Medium => ("faster", "22"),
                VideoQualityPreset::High => ("medium", "18"),
                VideoQualityPreset::Ultra => ("slow", "15"),
            };
            opts.set("preset", preset);
            opts.set("global_quality", gq);
        }
        "libvpx-vp9" => {
            let crf = match quality {
                VideoQualityPreset::Draft => "38",
                VideoQualityPreset::Medium => "32",
                VideoQualityPreset::High => "26",
                VideoQualityPreset::Ultra => "18",
            };
            opts.set("crf", crf);
            opts.set("deadline", "good");
            opts.set("cpu-used", "4");
        }
        "libsvtav1" | "libaom-av1" => {
            let crf = match quality {
                VideoQualityPreset::Draft => "36",
                VideoQualityPreset::Medium => "30",
                VideoQualityPreset::High => "24",
                VideoQualityPreset::Ultra => "18",
            };
            opts.set("crf", crf);
        }
        _ => {}
    }
    if let Some(maxrate) = maxrate_bps {
        if !matches!(ffmpeg_name, "h264_amf" | "hevc_amf") {
            let maxrate_str = maxrate.to_string();
            let bufsize_str = (u64::from(maxrate) * 2).to_string();
            opts.set("maxrate", &maxrate_str);
            opts.set("bufsize", &bufsize_str);
        }
    }
    opts
}

fn copy_packed_rows(src: &[u8], row_bytes: usize, rows: usize, dst: &mut [u8], dst_stride: usize) {
    let total = row_bytes.saturating_mul(rows);
    if row_bytes == dst_stride && total <= src.len() && total <= dst.len() {
        dst[..total].copy_from_slice(&src[..total]);
        return;
    }
    for r in 0..rows {
        let s_off = r * row_bytes;
        let d_off = r * dst_stride;
        if s_off + row_bytes <= src.len() && d_off + row_bytes <= dst.len() {
            dst[d_off..d_off + row_bytes].copy_from_slice(&src[s_off..s_off + row_bytes]);
        }
    }
}
