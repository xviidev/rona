//! Native Windows Media Foundation (`IMFSourceReader` + `IMFSinkWriter`) backend.
//!
//! Aktif secara native di Windows saat fitur `windows-mf` dinyalakan (`--features windows-mf`)
//! tanpa memerlukan biner `ffmpeg.exe` eksternal.

use crate::{MediaBackend, MediaError, VideoMetadata};
#[cfg(all(target_os = "windows", feature = "windows-mf"))]
use crate::{VideoDecodeStream, VideoEncodeConfig, VideoEncodeSink};
#[cfg(all(target_os = "windows", feature = "windows-mf"))]
use rona_core::MediaFit;
use std::path::Path;

/// Mengembalikan `true` bila biner dikompilasi di Windows dengan fitur `windows-mf` aktif.
pub const fn is_windows_mf_compiled() -> bool {
    cfg!(all(target_os = "windows", feature = "windows-mf"))
}

/// Backend media native Windows berbasis Microsoft Media Foundation.
#[derive(Debug, Default, Clone, Copy)]
pub struct WindowsMediaFoundationBackend;

#[cfg(not(all(target_os = "windows", feature = "windows-mf")))]
impl MediaBackend for WindowsMediaFoundationBackend {
    fn name(&self) -> &str {
        "windows-mf-unavailable"
    }

    fn probe_video(&self, _path: &Path) -> Result<VideoMetadata, MediaError> {
        Err(MediaError::BackendUnavailable(
            "Windows Media Foundation hanya tersedia pada target Windows dengan fitur `windows-mf`"
                .to_string(),
        ))
    }

    fn decode_frame_at(
        &self,
        _path: &Path,
        _time_secs: f64,
        _width: u32,
        _height: u32,
    ) -> Result<Vec<u8>, MediaError> {
        Err(MediaError::BackendUnavailable(
            "Windows Media Foundation hanya tersedia pada target Windows dengan fitur `windows-mf`"
                .to_string(),
        ))
    }

    fn generate_thumbnail(
        &self,
        _path: &Path,
        _time_secs: f64,
        _width: u32,
        _height: u32,
    ) -> Result<Vec<u8>, MediaError> {
        Err(MediaError::BackendUnavailable(
            "Windows Media Foundation hanya tersedia pada target Windows dengan fitur `windows-mf`"
                .to_string(),
        ))
    }
}

#[cfg(all(target_os = "windows", feature = "windows-mf"))]
mod imp {
    use super::*;
    use crate::{DecodedVideoFrame, VideoPixelFormat};
    use std::sync::{Arc, Once};
    use windows::core::{HSTRING, Interface};
    use windows::Win32::Media::MediaFoundation::{
        IMFAttributes, IMFMediaBuffer, IMFMediaType, IMFSample, IMFSinkWriter, IMFSourceReader,
        MFCreateAttributes, MFCreateMediaType, MFCreateMemoryBuffer, MFCreateSample,
        MFCreateSinkWriterFromURL, MFCreateSourceReaderFromURL, MFStartup, MFVideoFormat_H264,
        MFVideoFormat_NV12, MFVideoFormat_RGB32, MFVideoInterlace_Progressive, MFMediaType_Video,
        MF_MT_AVG_BITRATE, MF_MT_FRAME_RATE, MF_MT_FRAME_SIZE, MF_MT_INTERLACE_MODE,
        MF_MT_MAJOR_TYPE, MF_MT_PIXEL_ASPECT_RATIO, MF_MT_SUBTYPE, MF_PD_DURATION,
        MF_READWRITE_ENABLE_HARDWARE_TRANSFORMS, MF_SOURCE_READERF_ENDOFSTREAM,
        MF_SOURCE_READER_FIRST_VIDEO_STREAM, MF_SOURCE_READER_MEDIASOURCE, MF_VERSION,
        MFSTARTUP_LITE,
    };
    use windows::Win32::System::Com::{CoInitializeEx, COINIT_MULTITHREADED};

    static MF_INIT: Once = Once::new();

    fn ensure_mf_started() -> Result<(), MediaError> {
        let mut init_err: Option<String> = None;
        MF_INIT.call_once(|| unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            if let Err(e) = MFStartup(MF_VERSION, MFSTARTUP_LITE) {
                init_err = Some(format!("MFStartup gagal: {e}"));
            }
        });
        if let Some(err) = init_err {
            return Err(MediaError::BackendUnavailable(err));
        }
        Ok(())
    }

    fn mf_err(ctx: &str, err: windows::core::Error) -> MediaError {
        MediaError::BackendUnavailable(format!("{ctx}: {err}"))
    }

    fn pack_u32_pair(hi: u32, lo: u32) -> u64 {
        ((hi as u64) << 32) | (lo as u64)
    }

    fn unpack_u32_pair(v: u64) -> (u32, u32) {
        ((v >> 32) as u32, (v & 0xFFFF_FFFF) as u32)
    }

    fn create_hw_attributes() -> Result<IMFAttributes, MediaError> {
        unsafe {
            let mut attrs: Option<IMFAttributes> = None;
            MFCreateAttributes(&mut attrs, 2).map_err(|e| mf_err("MFCreateAttributes", e))?;
            let attrs = attrs.ok_or_else(|| {
                MediaError::BackendUnavailable("MFCreateAttributes mengembalikan None".to_string())
            })?;
            let _ = attrs.SetUINT32(&MF_READWRITE_ENABLE_HARDWARE_TRANSFORMS, 1);
            Ok(attrs)
        }
    }

    fn open_reader(path: &Path, prefer_nv12: bool) -> Result<(IMFSourceReader, u32, u32, f64), MediaError> {
        ensure_mf_started()?;
        if !path.exists() {
            return Err(MediaError::NotFound(path.to_string_lossy().to_string()));
        }
        let hpath = HSTRING::from(path.as_os_str());
        let attrs = create_hw_attributes()?;
        unsafe {
            let reader = MFCreateSourceReaderFromURL(&hpath, &attrs)
                .map_err(|e| mf_err("MFCreateSourceReaderFromURL", e))?;

            let out_type: IMFMediaType =
                MFCreateMediaType().map_err(|e| mf_err("MFCreateMediaType", e))?;
            out_type
                .SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)
                .map_err(|e| mf_err("SetGUID(MAJOR_TYPE)", e))?;
            let subtype = if prefer_nv12 {
                MFVideoFormat_NV12
            } else {
                MFVideoFormat_RGB32
            };
            out_type
                .SetGUID(&MF_MT_SUBTYPE, &subtype)
                .map_err(|e| mf_err("SetGUID(SUBTYPE)", e))?;
            reader
                .SetCurrentMediaType(MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32, None, &out_type)
                .map_err(|e| mf_err("SetCurrentMediaType", e))?;

            let actual = reader
                .GetCurrentMediaType(MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32)
                .map_err(|e| mf_err("GetCurrentMediaType", e))?;
            let (w, h) = unpack_u32_pair(actual.GetUINT64(&MF_MT_FRAME_SIZE).unwrap_or(0));
            let (fps_num, fps_den) =
                unpack_u32_pair(actual.GetUINT64(&MF_MT_FRAME_RATE).unwrap_or(pack_u32_pair(30, 1)));
            let fps = if fps_den > 0 {
                fps_num as f64 / fps_den as f64
            } else {
                30.0
            };
            Ok((reader, w.max(2), h.max(2), fps))
        }
    }

    pub struct MfDecodeStream {
        reader: IMFSourceReader,
        width: u32,
        height: u32,
        is_nv12: bool,
        bt709: bool,
    }

    // IMFSourceReader is agile/MTA-safe under COINIT_MULTITHREADED when owned exclusively by one stream.
    unsafe impl Send for MfDecodeStream {}

    impl VideoDecodeStream for MfDecodeStream {
        fn next_frame(&mut self) -> Option<DecodedVideoFrame> {
            unsafe {
                loop {
                    let mut flags = 0u32;
                    let mut timestamp_100ns = 0i64;
                    let mut sample_opt: Option<IMFSample> = None;
                    self.reader
                        .ReadSample(
                            MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32,
                            0,
                            None,
                            Some(&mut flags),
                            Some(&mut timestamp_100ns),
                            Some(&mut sample_opt),
                        )
                        .ok()?;
                    if (flags & MF_SOURCE_READERF_ENDOFSTREAM.0 as u32) != 0 {
                        return None;
                    }
                    let Some(sample) = sample_opt else {
                        continue;
                    };
                    let buf: IMFMediaBuffer = sample.ConvertToContiguousBuffer().ok()?;
                    let mut ptr: *mut u8 = std::ptr::null_mut();
                    let mut cur_len = 0u32;
                    buf.Lock(&mut ptr, None, Some(&mut cur_len)).ok()?;
                    let slice = std::slice::from_raw_parts(ptr, cur_len as usize);
                    let format = if self.is_nv12 {
                        VideoPixelFormat::Nv12 {
                            bt709: self.bt709,
                            tv_range: true,
                        }
                    } else {
                        VideoPixelFormat::Bgra8
                    };
                    let expected = format.expected_byte_len(self.width, self.height);
                    let mut out = vec![0u8; expected];
                    let copy_len = expected.min(slice.len());
                    out[..copy_len].copy_from_slice(&slice[..copy_len]);
                    let _ = buf.Unlock();
                    return Some(DecodedVideoFrame {
                        data: Arc::new(out),
                        width: self.width,
                        height: self.height,
                        pts_secs: (timestamp_100ns.max(0) as f64) / 10_000_000.0,
                        format,
                    });
                }
            }
        }
    }

    pub struct MfEncodeSink {
        writer: IMFSinkWriter,
        stream_index: u32,
        width: u32,
        height: u32,
        fps: u32,
    }

    unsafe impl Send for MfEncodeSink {}

    impl MfEncodeSink {
        fn open(output: &Path, cfg: &VideoEncodeConfig) -> Result<Self, MediaError> {
            ensure_mf_started()?;
            if let Some(parent) = output.parent() {
                let _ = std::fs::create_dir_all(parent);
            }
            let hpath = HSTRING::from(output.as_os_str());
            let attrs = create_hw_attributes()?;
            unsafe {
                let writer = MFCreateSinkWriterFromURL(&hpath, None, &attrs)
                    .map_err(|e| mf_err("MFCreateSinkWriterFromURL", e))?;

                let out_type: IMFMediaType =
                    MFCreateMediaType().map_err(|e| mf_err("MFCreateMediaType(out)", e))?;
                out_type
                    .SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)
                    .map_err(|e| mf_err("out.MAJOR_TYPE", e))?;
                out_type
                    .SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_H264)
                    .map_err(|e| mf_err("out.SUBTYPE", e))?;
                out_type
                    .SetUINT32(&MF_MT_AVG_BITRATE, cfg.resolved_bitrate_bps())
                    .map_err(|e| mf_err("out.AVG_BITRATE", e))?;
                out_type
                    .SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32)
                    .map_err(|e| mf_err("out.INTERLACE", e))?;
                out_type
                    .SetUINT64(&MF_MT_FRAME_SIZE, pack_u32_pair(cfg.width, cfg.height))
                    .map_err(|e| mf_err("out.FRAME_SIZE", e))?;
                out_type
                    .SetUINT64(&MF_MT_FRAME_RATE, pack_u32_pair(cfg.fps, 1))
                    .map_err(|e| mf_err("out.FRAME_RATE", e))?;
                out_type
                    .SetUINT64(&MF_MT_PIXEL_ASPECT_RATIO, pack_u32_pair(1, 1))
                    .map_err(|e| mf_err("out.PAR", e))?;

                let stream_index = writer
                    .AddStream(&out_type)
                    .map_err(|e| mf_err("IMFSinkWriter::AddStream", e))?;

                let in_type: IMFMediaType =
                    MFCreateMediaType().map_err(|e| mf_err("MFCreateMediaType(in)", e))?;
                in_type
                    .SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)
                    .map_err(|e| mf_err("in.MAJOR_TYPE", e))?;
                in_type
                    .SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_NV12)
                    .map_err(|e| mf_err("in.SUBTYPE", e))?;
                in_type
                    .SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32)
                    .map_err(|e| mf_err("in.INTERLACE", e))?;
                in_type
                    .SetUINT64(&MF_MT_FRAME_SIZE, pack_u32_pair(cfg.width, cfg.height))
                    .map_err(|e| mf_err("in.FRAME_SIZE", e))?;
                in_type
                    .SetUINT64(&MF_MT_FRAME_RATE, pack_u32_pair(cfg.fps, 1))
                    .map_err(|e| mf_err("in.FRAME_RATE", e))?;
                in_type
                    .SetUINT64(&MF_MT_PIXEL_ASPECT_RATIO, pack_u32_pair(1, 1))
                    .map_err(|e| mf_err("in.PAR", e))?;

                writer
                    .SetInputMediaType(stream_index, &in_type, None)
                    .map_err(|e| mf_err("IMFSinkWriter::SetInputMediaType", e))?;
                writer
                    .BeginWriting()
                    .map_err(|e| mf_err("IMFSinkWriter::BeginWriting", e))?;

                Ok(Self {
                    writer,
                    stream_index,
                    width: cfg.width,
                    height: cfg.height,
                    fps: cfg.fps.max(1),
                })
            }
        }
    }

    impl VideoEncodeSink for MfEncodeSink {
        fn encoder_name(&self) -> &'static str {
            "Windows Media Foundation (Hardware H.264 NV12)"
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
            if !matches!(format, VideoPixelFormat::Nv12 { .. }) {
                return Err(MediaError::UnsupportedFormat(
                    "Windows Media Foundation sink mengharapkan input NV12".to_string(),
                ));
            }
            let expected = VideoPixelFormat::Nv12 {
                bt709: true,
                tv_range: true,
            }
            .expected_byte_len(self.width, self.height);
            if data.len() < expected {
                return Err(MediaError::BackendUnavailable(format!(
                    "Buffer NV12 terlalu kecil: {} < {}",
                    data.len(),
                    expected
                )));
            }
            unsafe {
                let sample: IMFSample =
                    MFCreateSample().map_err(|e| mf_err("MFCreateSample", e))?;
                let buf: IMFMediaBuffer = MFCreateMemoryBuffer(expected as u32)
                    .map_err(|e| mf_err("MFCreateMemoryBuffer", e))?;
                let mut dst_ptr: *mut u8 = std::ptr::null_mut();
                buf.Lock(&mut dst_ptr, None, None)
                    .map_err(|e| mf_err("IMFMediaBuffer::Lock", e))?;
                std::ptr::copy_nonoverlapping(data.as_ptr(), dst_ptr, expected);
                buf.Unlock().map_err(|e| mf_err("IMFMediaBuffer::Unlock", e))?;
                buf.SetCurrentLength(expected as u32)
                    .map_err(|e| mf_err("IMFMediaBuffer::SetCurrentLength", e))?;
                sample
                    .AddBuffer(&buf)
                    .map_err(|e| mf_err("IMFSample::AddBuffer", e))?;
                let frame_dur = 10_000_000i64 / self.fps as i64;
                let pts = frame_index as i64 * frame_dur;
                sample
                    .SetSampleTime(pts)
                    .map_err(|e| mf_err("IMFSample::SetSampleTime", e))?;
                sample
                    .SetSampleDuration(frame_dur)
                    .map_err(|e| mf_err("IMFSample::SetSampleDuration", e))?;
                self.writer
                    .WriteSample(self.stream_index, &sample)
                    .map_err(|e| mf_err("IMFSinkWriter::WriteSample", e))?;
            }
            Ok(())
        }

        fn finish(self: Box<Self>) -> Result<(), MediaError> {
            unsafe {
                self.writer
                    .Finalize()
                    .map_err(|e| mf_err("IMFSinkWriter::Finalize", e))?;
            }
            Ok(())
        }
    }

    impl MediaBackend for WindowsMediaFoundationBackend {
        fn name(&self) -> &str {
            "windows-mf"
        }

        fn supports_hardware_decode(&self) -> bool {
            true
        }

        fn supports_hardware_encode(&self) -> bool {
            true
        }

        fn probe_video(&self, path: &Path) -> Result<VideoMetadata, MediaError> {
            let (reader, width, height, fps) = open_reader(path, true)?;
            let duration_seconds = unsafe {
                reader
                    .GetPresentationAttribute(MF_SOURCE_READER_MEDIASOURCE.0 as u32, &MF_PD_DURATION)
                    .ok()
                    .and_then(|pv| u64::try_from(&pv).ok())
                    .map(|d100ns| d100ns as f64 / 10_000_000.0)
                    .unwrap_or(0.0)
            };
            let file_size_bytes = std::fs::metadata(path).map(|m| m.len()).unwrap_or(0);
            Ok(VideoMetadata {
                width,
                height,
                duration_seconds,
                fps,
                codec: "mf-native".to_string(),
                file_size_bytes,
            })
        }

        fn decode_frame_at(
            &self,
            path: &Path,
            _time_secs: f64,
            width: u32,
            height: u32,
        ) -> Result<Vec<u8>, MediaError> {
            let mut stream = self.open_decode_stream(path, 0.0, width, height, 30, MediaFit::Contain)?;
            let frame = stream.next_frame().ok_or_else(|| {
                MediaError::BackendUnavailable("Tidak ada frame yang berhasil didekode MF".to_string())
            })?;
            let rgba = frame.into_rgba8().ok_or_else(|| {
                MediaError::UnsupportedFormat("Frame MF bukan RGBA/BGRA".to_string())
            })?;
            if frame.width == width && frame.height == height {
                return Ok((*rgba).clone());
            }
            let img = image::RgbaImage::from_raw(frame.width, frame.height, (*rgba).clone())
                .ok_or_else(|| MediaError::UnsupportedFormat("Ukuran buffer frame MF tidak valid".to_string()))?;
            let resized = image::imageops::resize(
                &img,
                width.max(1),
                height.max(1),
                image::imageops::FilterType::Triangle,
            );
            Ok(resized.into_raw())
        }

        fn generate_thumbnail(
            &self,
            path: &Path,
            time_secs: f64,
            width: u32,
            height: u32,
        ) -> Result<Vec<u8>, MediaError> {
            self.decode_frame_at(path, time_secs, width, height)
        }

        fn open_decode_stream(
            &self,
            path: &Path,
            _start_time_secs: f64,
            _width: u32,
            _height: u32,
            _fps: u32,
            _fit: MediaFit,
        ) -> Result<Box<dyn VideoDecodeStream>, MediaError> {
            let (reader, w, h, _fps) = open_reader(path, true)?;
            Ok(Box::new(MfDecodeStream {
                reader,
                width: w,
                height: h,
                is_nv12: true,
                bt709: w >= 1280 || h >= 720,
            }))
        }

        fn open_encode_sink(
            &self,
            output: &Path,
            config: &VideoEncodeConfig,
        ) -> Result<Box<dyn VideoEncodeSink>, MediaError> {
            Ok(Box::new(MfEncodeSink::open(output, config)?))
        }
    }
}
