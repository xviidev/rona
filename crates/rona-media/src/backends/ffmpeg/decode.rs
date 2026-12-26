use std::path::Path;
use std::sync::Arc;

use ffmpeg_next as ffmpeg;
use ffmpeg_next::format::Pixel;
use ffmpeg_next::media::Type;
use ffmpeg_next::software::scaling::{Context as ScaleContext, Flags};
use ffmpeg_next::util::frame::video::Video as VideoFrame;
use rona_core::MediaFit;

use crate::{DecodedVideoFrame, MediaError, VideoDecodeRequest, VideoDecodeStream, VideoPixelFormat};

pub fn decode_frame_at(
    path: &Path,
    time_secs: f64,
    width: u32,
    height: u32,
    decode_threads: usize,
) -> Result<Vec<u8>, MediaError> {
    super::ensure_initialized()?;
    let req = VideoDecodeRequest::new(path, width, height, 30)
        .with_start_time(time_secs.max(0.0))
        .with_fit(MediaFit::Contain);
    let mut stream = FfmpegDecodeStream::open(&req, decode_threads)?;
    if let Some(frame) = stream.next_frame() {
        if let Some(rgba) = frame.into_rgba8() {
            return Ok((*rgba).clone());
        }
    }
    if time_secs > 0.0 {
        let req0 = VideoDecodeRequest::new(path, width, height, 30)
            .with_start_time(0.0)
            .with_fit(MediaFit::Contain);
        let mut stream0 = FfmpegDecodeStream::open(&req0, decode_threads)?;
        if let Some(frame) = stream0.next_frame() {
            if let Some(rgba) = frame.into_rgba8() {
                return Ok((*rgba).clone());
            }
        }
    }
    Err(MediaError::DecodeFailed(format!(
        "Tidak ada frame video yang dapat didekode dari '{}'",
        path.display()
    )))
}

/// Mendekode satu frame video pada `time_secs` langsung ke format 2-plane NV12 (`w % 4 == 0`, `h % 2 == 0`)
/// agar konversi YUV->RGBA dan scaling berjalan 100% di GPU (`video_quad.wgsl`).
pub fn decode_frame_nv12_at(
    path: &Path,
    time_secs: f64,
    width: u32,
    height: u32,
    decode_threads: usize,
) -> Result<(u32, u32, Vec<u8>, bool, bool), MediaError> {
    super::ensure_initialized()?;
    let aligned_w = (width & !3).max(4);
    let aligned_h = (height & !1).max(2);
    let req = VideoDecodeRequest::new(path, aligned_w, aligned_h, 30)
        .with_start_time(time_secs.max(0.0))
        .with_fit(MediaFit::Fill)
        .with_prefer_nv12(true);
    let mut stream = FfmpegDecodeStream::open(&req, decode_threads)?;
    if let Some(frame) = stream.next_frame() {
        if let VideoPixelFormat::Nv12 { bt709, tv_range } = frame.format {
            return Ok((frame.width, frame.height, (*frame.data).clone(), bt709, tv_range));
        }
    }
    if time_secs > 0.0 {
        let req0 = VideoDecodeRequest::new(path, aligned_w, aligned_h, 30)
            .with_start_time(0.0)
            .with_fit(MediaFit::Fill)
            .with_prefer_nv12(true);
        let mut stream0 = FfmpegDecodeStream::open(&req0, decode_threads)?;
        if let Some(frame) = stream0.next_frame() {
            if let VideoPixelFormat::Nv12 { bt709, tv_range } = frame.format {
                return Ok((frame.width, frame.height, (*frame.data).clone(), bt709, tv_range));
            }
        }
    }
    Err(MediaError::DecodeFailed(format!(
        "Tidak ada frame NV12 yang dapat didekode dari '{}'",
        path.display()
    )))
}

pub struct FfmpegDecodeStream {
    ictx: ffmpeg::format::context::Input,
    stream_index: usize,
    decoder: ffmpeg::decoder::Video,
    scaler: Option<ScaleContext>,
    scaler_key: Option<(Pixel, u32, u32, u32, u32, Pixel)>,
    time_base: f64,
    target_w: u32,
    target_h: u32,
    fit: MediaFit,
    fps: u32,
    speed: f64,
    prefer_nv12: bool,
    start_time_secs: f64,
    out_frame_idx: u64,
    eof_packets: bool,
    eof_decoder: bool,
    pending_frame: Option<DecodedVideoFrame>,
    last_frame: Option<DecodedVideoFrame>,
    decoded_buf: VideoFrame,
    sw_buf: VideoFrame,
    scaled_buf: VideoFrame,
    hw_device_ctx: *mut ffmpeg::ffi::AVBufferRef,
}

impl FfmpegDecodeStream {
    pub fn open(req: &VideoDecodeRequest, decode_threads: usize) -> Result<Self, MediaError> {
        if !req.path.exists() {
            return Err(MediaError::NotFound(req.path.to_string_lossy().to_string()));
        }

        let mut ictx = ffmpeg::format::input(&req.path).map_err(|e| {
            MediaError::DecodeFailed(format!("Gagal membuka video '{}': {e}", req.path.display()))
        })?;

        let stream = ictx.streams().best(Type::Video).ok_or_else(|| {
            MediaError::DecodeFailed(format!(
                "Berkas '{}' tidak memiliki stream video",
                req.path.display()
            ))
        })?;
        let stream_index = stream.index();
        let tb = stream.time_base();
        let time_base = if tb.denominator() > 0 {
            tb.numerator() as f64 / tb.denominator() as f64
        } else {
            1.0 / 30.0
        };

        let params = stream.parameters();
        let (decoder, hw_device_ctx) = open_video_decoder_with_hw_fallback(&params, decode_threads)?;

        let start = req.start_time_secs.max(0.0);
        if start > 0.05 {
            let seek_ts = (start * f64::from(ffmpeg::ffi::AV_TIME_BASE)) as i64;
            let _ = ictx.seek(seek_ts, ..seek_ts);
        }

        Ok(Self {
            ictx,
            stream_index,
            decoder,
            scaler: None,
            scaler_key: None,
            time_base,
            target_w: req.width.max(2),
            target_h: req.height.max(2),
            fit: req.fit,
            fps: req.fps.max(1),
            speed: req.speed.clamp(0.1, 16.0),
            prefer_nv12: req.prefer_nv12,
            start_time_secs: start,
            out_frame_idx: 0,
            eof_packets: false,
            eof_decoder: false,
            pending_frame: None,
            last_frame: None,
            decoded_buf: VideoFrame::empty(),
            sw_buf: VideoFrame::empty(),
            scaled_buf: VideoFrame::empty(),
            hw_device_ctx,
        })
    }

    fn pull_raw_decoded(&mut self) -> Option<DecodedVideoFrame> {
        loop {
            if self.decoder.receive_frame(&mut self.decoded_buf).is_ok() {
                if let Some(frame) = self.convert_current_frame() {
                    return Some(frame);
                }
                continue;
            }

            if self.eof_decoder {
                return None;
            }

            if self.eof_packets {
                self.eof_decoder = true;
                return None;
            }

            let mut sent_packet = false;
            for (stream, packet) in self.ictx.packets() {
                if stream.index() != self.stream_index {
                    continue;
                }
                if self.decoder.send_packet(&packet).is_ok() {
                    sent_packet = true;
                    break;
                }
            }

            if !sent_packet {
                self.eof_packets = true;
                let _ = self.decoder.send_eof();
            }
        }
    }

    fn convert_current_frame(&mut self) -> Option<DecodedVideoFrame> {
        let is_hw_frame = unsafe { !(*self.decoded_buf.as_ptr()).hw_frames_ctx.is_null() };
        if is_hw_frame {
            unsafe {
                ffmpeg::ffi::av_frame_unref(self.sw_buf.as_mut_ptr());
                if ffmpeg::ffi::av_hwframe_transfer_data(
                    self.sw_buf.as_mut_ptr(),
                    self.decoded_buf.as_ptr(),
                    0,
                ) < 0
                {
                    return None;
                }
                let _ = ffmpeg::ffi::av_frame_copy_props(
                    self.sw_buf.as_mut_ptr(),
                    self.decoded_buf.as_ptr(),
                );
            }
        }
        let active_frame = if is_hw_frame {
            &self.sw_buf
        } else {
            &self.decoded_buf
        };

        let src_w = active_frame.width();
        let src_h = active_frame.height();
        if src_w == 0 || src_h == 0 {
            return None;
        }
        let src_fmt = active_frame.format();
        let raw_ts = active_frame
            .timestamp()
            .or_else(|| active_frame.pts())
            .unwrap_or(0);
        let pts_secs = (raw_ts as f64 * self.time_base).max(0.0);
        let tv_range = src_fmt != Pixel::YUVJ420P
            && active_frame.color_range() != ffmpeg::color::Range::JPEG;

        let use_nv12 = self.prefer_nv12 && self.fit == MediaFit::Fill;
        if use_nv12 {
            let dst_w = (self.target_w & !1).max(2);
            let dst_h = (self.target_h & !1).max(2);
            let nv12 = if src_fmt == Pixel::NV12 && src_w == dst_w && src_h == dst_h {
                pack_nv12(active_frame, dst_w, dst_h)
            } else if matches!(src_fmt, Pixel::YUV420P | Pixel::YUVJ420P)
                && src_w == dst_w
                && src_h == dst_h
            {
                // Zero-swscale bit-exact YUV420P -> NV12 interleave fast path
                pack_yuv420p_to_nv12(active_frame, dst_w, dst_h)
            } else {
                self.ensure_scaler(src_fmt, src_w, src_h, dst_w, dst_h, Pixel::NV12)?;
                let scaler = self.scaler.as_mut()?;
                let src_ref = if is_hw_frame {
                    &self.sw_buf
                } else {
                    &self.decoded_buf
                };
                scaler.run(src_ref, &mut self.scaled_buf).ok()?;
                pack_nv12(&self.scaled_buf, dst_w, dst_h)
            };
            return Some(DecodedVideoFrame {
                data: Arc::new(nv12),
                width: dst_w,
                height: dst_h,
                pts_secs,
                format: VideoPixelFormat::Nv12 {
                    bt709: dst_w >= 1280 || dst_h >= 720,
                    tv_range,
                },
            });
        }

        let (scaled_w, scaled_h) = compute_scaled_dims(src_w, src_h, self.target_w, self.target_h, self.fit);
        self.ensure_scaler(src_fmt, src_w, src_h, scaled_w, scaled_h, Pixel::RGBA)?;
        let scaler = self.scaler.as_mut()?;
        let src_ref = if is_hw_frame {
            &self.sw_buf
        } else {
            &self.decoded_buf
        };
        scaler.run(src_ref, &mut self.scaled_buf).ok()?;

        let rgba = compose_rgba_with_fit(
            &self.scaled_buf,
            scaled_w,
            scaled_h,
            self.target_w,
            self.target_h,
        );

        Some(DecodedVideoFrame {
            data: Arc::new(rgba),
            width: self.target_w,
            height: self.target_h,
            pts_secs,
            format: VideoPixelFormat::Rgba8,
        })
    }

    fn ensure_scaler(
        &mut self,
        src_fmt: Pixel,
        src_w: u32,
        src_h: u32,
        dst_w: u32,
        dst_h: u32,
        dst_fmt: Pixel,
    ) -> Option<()> {
        let key = (src_fmt, src_w, src_h, dst_w, dst_h, dst_fmt);
        if self.scaler_key != Some(key) {
            let ctx = ScaleContext::get(src_fmt, src_w, src_h, dst_fmt, dst_w, dst_h, Flags::BILINEAR).ok()?;
            self.scaler = Some(ctx);
            self.scaler_key = Some(key);
        }
        Some(())
    }
}

impl Drop for FfmpegDecodeStream {
    fn drop(&mut self) {
        if !self.hw_device_ctx.is_null() {
            unsafe {
                ffmpeg::ffi::av_buffer_unref(&mut self.hw_device_ctx);
            }
        }
    }
}

// SAFETY: FfmpegDecodeStream owns its FFmpeg contexts exclusively and is only accessed via `&mut self`.
unsafe impl Send for FfmpegDecodeStream {}

fn open_video_decoder_with_hw_fallback(
    params: &ffmpeg::codec::Parameters,
    decode_threads: usize,
) -> Result<(ffmpeg::decoder::Video, *mut ffmpeg::ffi::AVBufferRef), MediaError> {
    let allow_hw = std::env::var("RONA_HW_DECODE").ok().as_deref() != Some("0");
    if allow_hw {
        #[cfg(target_os = "windows")]
        let hw_candidates: &[ffmpeg::ffi::AVHWDeviceType] = &[
            ffmpeg::ffi::AVHWDeviceType::AV_HWDEVICE_TYPE_D3D11VA,
            ffmpeg::ffi::AVHWDeviceType::AV_HWDEVICE_TYPE_DXVA2,
            ffmpeg::ffi::AVHWDeviceType::AV_HWDEVICE_TYPE_CUDA,
        ];
        #[cfg(target_os = "macos")]
        let hw_candidates: &[ffmpeg::ffi::AVHWDeviceType] = &[
            ffmpeg::ffi::AVHWDeviceType::AV_HWDEVICE_TYPE_VIDEOTOOLBOX,
        ];
        #[cfg(all(not(target_os = "windows"), not(target_os = "macos")))]
        let hw_candidates: &[ffmpeg::ffi::AVHWDeviceType] = &[
            ffmpeg::ffi::AVHWDeviceType::AV_HWDEVICE_TYPE_VAAPI,
            ffmpeg::ffi::AVHWDeviceType::AV_HWDEVICE_TYPE_CUDA,
        ];

        for &hw_type in hw_candidates {
            let mut hw_ctx: *mut ffmpeg::ffi::AVBufferRef = std::ptr::null_mut();
            let rc = unsafe {
                ffmpeg::ffi::av_hwdevice_ctx_create(
                    &mut hw_ctx,
                    hw_type,
                    std::ptr::null(),
                    std::ptr::null_mut(),
                    0,
                )
            };
            if rc != 0 || hw_ctx.is_null() {
                continue;
            }
            if let Ok(mut dec_ctx) = ffmpeg::codec::context::Context::from_parameters(params.clone()) {
                unsafe {
                    (*dec_ctx.as_mut_ptr()).hw_device_ctx = ffmpeg::ffi::av_buffer_ref(hw_ctx);
                }
                if let Ok(decoder) = dec_ctx.decoder().video() {
                    return Ok((decoder, hw_ctx));
                }
            }
            unsafe {
                ffmpeg::ffi::av_buffer_unref(&mut hw_ctx);
            }
        }
    }

    let mut dec_ctx = ffmpeg::codec::context::Context::from_parameters(params.clone())
        .map_err(|e| MediaError::DecodeFailed(format!("Parameter video invalid: {e}")))?;
    dec_ctx.set_threading(ffmpeg::threading::Config {
        kind: ffmpeg::threading::Type::Frame,
        count: decode_threads,
    });
    let decoder = dec_ctx
        .decoder()
        .video()
        .map_err(|e| MediaError::DecodeFailed(format!("Gagal membuka dekoder video: {e}")))?;
    Ok((decoder, std::ptr::null_mut()))
}

impl VideoDecodeStream for FfmpegDecodeStream {
    fn next_frame(&mut self) -> Option<DecodedVideoFrame> {
        let target_pts = self.start_time_secs + (self.out_frame_idx as f64 / self.fps as f64) * self.speed;
        let frame_step = (1.0 / self.fps as f64) * self.speed;
        self.out_frame_idx += 1;

        // Jika pending frame sudah jauh di depan target_pts, ulangi last_frame agar pacing FPS tepat
        if let Some(pending) = self.pending_frame.take() {
            if pending.pts_secs > target_pts + frame_step * 0.5 {
                if let Some(ref prev) = self.last_frame {
                    self.pending_frame = Some(pending);
                    return Some(prev.clone());
                }
            }
            self.last_frame = Some(pending.clone());
            return Some(pending);
        }

        // Majukan dekoder sampai mencapai >= target_pts (atau EOF)
        let mut best: Option<DecodedVideoFrame> = None;
        while let Some(frame) = self.pull_raw_decoded() {
            if frame.pts_secs + frame_step * 0.5 < target_pts {
                best = Some(frame);
                continue;
            }
            if frame.pts_secs > target_pts + frame_step * 0.5 {
                if let Some(prev) = best.or_else(|| self.last_frame.clone()) {
                    self.pending_frame = Some(frame);
                    self.last_frame = Some(prev.clone());
                    return Some(prev);
                }
            }
            self.last_frame = Some(frame.clone());
            return Some(frame);
        }

        if let Some(frame) = best {
            self.last_frame = Some(frame.clone());
            return Some(frame);
        }

        None
    }

    fn seek(&mut self, time_secs: f64) -> Result<(), MediaError> {
        let t = time_secs.max(0.0);
        let seek_ts = (t * f64::from(ffmpeg::ffi::AV_TIME_BASE)) as i64;
        self.ictx
            .seek(seek_ts, ..seek_ts)
            .map_err(|e| MediaError::DecodeFailed(format!("Gagal seek ke {t:.3}s: {e}")))?;
        self.decoder.flush();
        self.start_time_secs = t;
        self.out_frame_idx = 0;
        self.eof_packets = false;
        self.eof_decoder = false;
        self.pending_frame = None;
        self.last_frame = None;
        Ok(())
    }
}

fn compute_scaled_dims(src_w: u32, src_h: u32, dst_w: u32, dst_h: u32, fit: MediaFit) -> (u32, u32) {
    let sw = src_w.max(1) as f64;
    let sh = src_h.max(1) as f64;
    let dw = dst_w.max(1) as f64;
    let dh = dst_h.max(1) as f64;

    match fit {
        MediaFit::Fill => (dst_w.max(1), dst_h.max(1)),
        MediaFit::None => (src_w.max(1), src_h.max(1)),
        MediaFit::Contain => {
            let scale = (dw / sw).min(dh / sh);
            (
                ((sw * scale).round() as u32).clamp(1, dst_w),
                ((sh * scale).round() as u32).clamp(1, dst_h),
            )
        }
        MediaFit::Cover => {
            let scale = (dw / sw).max(dh / sh);
            (
                ((sw * scale).round() as u32).max(dst_w),
                ((sh * scale).round() as u32).max(dst_h),
            )
        }
    }
}

fn compose_rgba_with_fit(
    frame: &VideoFrame,
    scaled_w: u32,
    scaled_h: u32,
    target_w: u32,
    target_h: u32,
) -> Vec<u8> {
    let stride = frame.stride(0);
    let src = frame.data(0);
    let tw = target_w as usize;
    let th = target_h as usize;
    let sw = scaled_w as usize;
    let sh = scaled_h as usize;

    if sw == tw && sh == th {
        let mut out = vec![0u8; tw * th * 4];
        let row_bytes = tw * 4;
        for y in 0..th {
            let s_off = y * stride;
            let d_off = y * row_bytes;
            if s_off + row_bytes <= src.len() {
                out[d_off..d_off + row_bytes].copy_from_slice(&src[s_off..s_off + row_bytes]);
            }
        }
        return out;
    }

    let mut out = vec![0u8; tw * th * 4];
    let copy_w = sw.min(tw);
    let copy_h = sh.min(th);
    let src_x0 = sw.saturating_sub(tw) / 2;
    let src_y0 = sh.saturating_sub(th) / 2;
    let dst_x0 = tw.saturating_sub(sw) / 2;
    let dst_y0 = th.saturating_sub(sh) / 2;
    let row_bytes = copy_w * 4;

    for y in 0..copy_h {
        let s_off = (src_y0 + y) * stride + src_x0 * 4;
        let d_off = ((dst_y0 + y) * tw + dst_x0) * 4;
        if s_off + row_bytes <= src.len() && d_off + row_bytes <= out.len() {
            out[d_off..d_off + row_bytes].copy_from_slice(&src[s_off..s_off + row_bytes]);
        }
    }
    out
}

fn pack_nv12(frame: &VideoFrame, w: u32, h: u32) -> Vec<u8> {
    let w = w as usize;
    let h = h as usize;
    let mut out = vec![0u8; w * h * 3 / 2];

    let y_stride = frame.stride(0);
    let y_data = frame.data(0);
    for row in 0..h {
        let s_off = row * y_stride;
        let d_off = row * w;
        if s_off + w <= y_data.len() {
            out[d_off..d_off + w].copy_from_slice(&y_data[s_off..s_off + w]);
        }
    }

    let uv_stride = frame.stride(1);
    let uv_data = frame.data(1);
    let uv_base = w * h;
    for row in 0..(h / 2) {
        let s_off = row * uv_stride;
        let d_off = uv_base + row * w;
        if s_off + w <= uv_data.len() {
            out[d_off..d_off + w].copy_from_slice(&uv_data[s_off..s_off + w]);
        }
    }
    out
}

fn pack_yuv420p_to_nv12(frame: &VideoFrame, w: u32, h: u32) -> Vec<u8> {
    let w = w as usize;
    let h = h as usize;
    let mut out = vec![0u8; w * h * 3 / 2];

    let y_stride = frame.stride(0);
    let y_data = frame.data(0);
    for row in 0..h {
        let s_off = row * y_stride;
        let d_off = row * w;
        if s_off + w <= y_data.len() {
            out[d_off..d_off + w].copy_from_slice(&y_data[s_off..s_off + w]);
        }
    }

    let u_stride = frame.stride(1);
    let u_data = frame.data(1);
    let v_stride = frame.stride(2);
    let v_data = frame.data(2);
    let half_w = w / 2;
    let half_h = h / 2;
    let uv_base = w * h;
    for row in 0..half_h {
        let u_off = row * u_stride;
        let v_off = row * v_stride;
        let d_off = uv_base + row * w;
        if u_off + half_w <= u_data.len() && v_off + half_w <= v_data.len() {
            let u_row = &u_data[u_off..u_off + half_w];
            let v_row = &v_data[v_off..v_off + half_w];
            let dst_row = &mut out[d_off..d_off + w];
            for x in 0..half_w {
                dst_row[x * 2] = u_row[x];
                dst_row[x * 2 + 1] = v_row[x];
            }
        }
    }
    out
}
