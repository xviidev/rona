use std::process::Command;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VideoEncoderCodec {
    AmdAmf,
    NvidiaNvenc,
    MediaFoundation,
    CpuLibx264,
}

impl VideoEncoderCodec {
    pub fn ffmpeg_name(&self) -> &'static str {
        match self {
            Self::AmdAmf => "h264_amf",
            Self::NvidiaNvenc => "h264_nvenc",
            Self::MediaFoundation => "h264_mf",
            Self::CpuLibx264 => "libx264",
        }
    }

    pub fn display_name(&self) -> &'static str {
        match self {
            Self::AmdAmf => "AMD AMF GPU Acceleration",
            Self::NvidiaNvenc => "NVIDIA NVENC GPU Acceleration",
            Self::MediaFoundation => "Windows MediaFoundation Acceleration",
            Self::CpuLibx264 => "CPU Multi-threaded x264",
        }
    }

    /// Deteksi encoder terbaik yang didukung oleh GPU/OS pengguna saat ini
    pub fn detect_best() -> Self {
        if let Ok(output) = Command::new("ffmpeg").arg("-encoders").output() {
            let stdout = String::from_utf8_lossy(&output.stdout);
            
            // Prioritas 1: AMD AMF (karena terdeteksi AMD Radeon)
            if stdout.contains("h264_amf") {
                tracing::info!("Hardware encoder terdeteksi: AMD AMF");
                return Self::AmdAmf;
            }
            
            // Prioritas 2: NVIDIA NVENC
            if stdout.contains("h264_nvenc") {
                tracing::info!("Hardware encoder terdeteksi: NVIDIA NVENC");
                return Self::NvidiaNvenc;
            }
            
            // Prioritas 3: Windows MediaFoundation
            if stdout.contains("h264_mf") {
                tracing::info!("Hardware encoder terdeteksi: MediaFoundation");
                return Self::MediaFoundation;
            }
        }

        tracing::info!("Menggunakan encoder fallback: CPU libx264");
        Self::CpuLibx264
    }
}
