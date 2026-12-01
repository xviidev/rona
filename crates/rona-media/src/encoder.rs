use std::process::{Command, Stdio};
use std::sync::OnceLock;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum VideoQualityPreset {
    Draft,
    Medium,
    #[default]
    High,
    Ultra,
}

impl VideoQualityPreset {
    pub fn label(self) -> &'static str {
        match self {
            Self::Draft => "Draft",
            Self::Medium => "Sedang",
            Self::High => "Tinggi",
            Self::Ultra => "Ultra",
        }
    }

    pub fn bitrate_multiplier(self) -> f64 {
        match self {
            Self::Draft => 0.45,
            Self::Medium => 0.70,
            Self::High => 1.0,
            Self::Ultra => 1.50,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VideoEncoderCodec {
    AmdAmf,
    NvidiaNvenc,
    IntelQsv,
    MediaFoundation,
    VideoToolbox,
    CpuLibx264,
}

static BEST_CODEC: OnceLock<VideoEncoderCodec> = OnceLock::new();

impl VideoEncoderCodec {
    pub fn ffmpeg_name(&self) -> &'static str {
        match self {
            Self::AmdAmf => "h264_amf",
            Self::NvidiaNvenc => "h264_nvenc",
            Self::IntelQsv => "h264_qsv",
            Self::MediaFoundation => "h264_mf",
            Self::VideoToolbox => "h264_videotoolbox",
            Self::CpuLibx264 => "libx264",
        }
    }

    /// Pixel format output yang paling kompatibel dengan encoder FFmpeg target.
    pub fn output_pix_fmt(&self) -> &'static str {
        match self {
            Self::MediaFoundation | Self::IntelQsv => "nv12",
            _ => "yuv420p",
        }
    }

    pub fn display_name(&self) -> &'static str {
        match self {
            Self::AmdAmf => "AMD AMF GPU Acceleration",
            Self::NvidiaNvenc => "NVIDIA NVENC GPU Acceleration",
            Self::IntelQsv => "Intel QuickSync GPU Acceleration",
            Self::MediaFoundation => "Windows MediaFoundation Acceleration",
            Self::VideoToolbox => "Apple VideoToolbox GPU Acceleration",
            Self::CpuLibx264 => "CPU Multi-threaded x264",
        }
    }

    /// Tambahkan parameter kualitas & bitrate optimal sesuai encoder agar hasil export tajam
    /// (encoder hardware FFmpeg mengabaikan `-crf` dan memakai bitrate default sangat rendah bila tidak diset).
    pub fn add_quality_args(&self, cmd: &mut Command, width: u32, height: u32) {
        self.add_quality_args_with_preset(cmd, width, height, VideoQualityPreset::High);
    }

    /// Tambahkan parameter kualitas & bitrate sesuai `VideoQualityPreset` dan encoder terpilih.
    pub fn add_quality_args_with_preset(
        &self,
        cmd: &mut Command,
        width: u32,
        height: u32,
        preset: VideoQualityPreset,
    ) {
        let pixels = (width as u64) * (height as u64);
        // Target bitrate proporsional resolusi (720p ~10M, 1080p ~18M, 4K ~38M)
        let (base_target_mbps, base_max_mbps) = if pixels >= 3840 * 2160 {
            (38u32, 55u32)
        } else if pixels >= 2560 * 1440 {
            (26u32, 38u32)
        } else if pixels >= 1920 * 1080 {
            (18u32, 28u32)
        } else {
            (10u32, 16u32)
        };

        let (cq, crf, mf_quality, vt_quality, nvenc_preset, amf_quality, qsv_preset, x264_preset) =
            match preset {
                VideoQualityPreset::Draft => {
                    (26u32, 24u32, "65", "48", "p3", "speed", "veryfast", "veryfast")
                }
                VideoQualityPreset::Medium => {
                    (22u32, 20u32, "78", "60", "p4", "balanced", "fast", "fast")
                }
                VideoQualityPreset::High => {
                    (18u32, 17u32, "90", "72", "p4", "quality", "medium", "fast")
                }
                VideoQualityPreset::Ultra => {
                    (14u32, 14u32, "98", "85", "p5", "quality", "slow", "medium")
                }
            };

        let mult = preset.bitrate_multiplier();
        let target_mbps = ((base_target_mbps as f64) * mult).round().max(1.0) as u32;
        let max_mbps = ((base_max_mbps as f64) * mult)
            .round()
            .max(target_mbps as f64) as u32;
        let buf_mbps = max_mbps * 2;
        let cq_str = cq.to_string();
        let crf_str = crf.to_string();
        let qp_p_str = (cq + 2).to_string();
        let qp_b_str = (cq + 4).to_string();

        match self {
            Self::NvidiaNvenc => {
                cmd.args([
                    "-preset",
                    nvenc_preset,
                    "-rc",
                    "vbr",
                    "-cq",
                    &cq_str,
                    "-b:v",
                    "0",
                    "-maxrate",
                    &format!("{max_mbps}M"),
                    "-bufsize",
                    &format!("{buf_mbps}M"),
                ]);
            }
            Self::AmdAmf => {
                cmd.args([
                    "-quality",
                    amf_quality,
                    "-rc",
                    "cqp",
                    "-qp_i",
                    &cq_str,
                    "-qp_p",
                    &qp_p_str,
                    "-qp_b",
                    &qp_b_str,
                ]);
            }
            Self::IntelQsv => {
                cmd.args([
                    "-preset",
                    qsv_preset,
                    "-global_quality",
                    &cq_str,
                ]);
            }
            Self::MediaFoundation => {
                let _ = mf_quality;
                cmd.args([
                    "-b:v",
                    &format!("{target_mbps}M"),
                    "-maxrate",
                    &format!("{max_mbps}M"),
                ]);
            }
            Self::VideoToolbox => {
                cmd.args([
                    "-q:v",
                    vt_quality,
                    "-b:v",
                    &format!("{target_mbps}M"),
                ]);
            }
            Self::CpuLibx264 => {
                cmd.args([
                    "-preset",
                    x264_preset,
                    "-crf",
                    &crf_str,
                ]);
            }
        }
        cmd.args(["-movflags", "+faststart"]);
    }

    /// Uji cepat 1-frame ke null muxer dengan argumen kualitas asli untuk memastikan
    /// hardware encoder benar-benar mendukung opsi yang akan dipakai saat export.
    fn probe_encoder(codec: Self) -> bool {
        let mut cmd = Command::new("ffmpeg");
        cmd.args([
            "-hide_banner",
            "-loglevel",
            "error",
            "-f",
            "lavfi",
            "-i",
            "color=c=black:s=256x256:d=0.04",
            "-frames:v",
            "1",
            "-c:v",
            codec.ffmpeg_name(),
            "-pix_fmt",
            codec.output_pix_fmt(),
        ]);
        codec.add_quality_args(&mut cmd, 256, 256);
        cmd.args(["-f", "null", "-"])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .map(|s| s.success())
            .unwrap_or(false)
    }

    /// Deteksi encoder terbaik yang benar-benar didukung oleh GPU/OS pengguna saat ini (di-cache via `OnceLock`).
    pub fn detect_best() -> Self {
        *BEST_CODEC.get_or_init(|| {
            let candidates = [
                Self::NvidiaNvenc,
                Self::AmdAmf,
                Self::IntelQsv,
                Self::MediaFoundation,
                Self::VideoToolbox,
            ];

            for candidate in candidates {
                if Self::probe_encoder(candidate) {
                    tracing::info!(
                        "Hardware encoder terverifikasi: {} ({})",
                        candidate.display_name(),
                        candidate.ffmpeg_name()
                    );
                    return candidate;
                }
            }

            tracing::info!("Menggunakan encoder fallback: CPU libx264");
            Self::CpuLibx264
        })
    }
}
