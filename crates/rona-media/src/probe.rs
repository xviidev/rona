use std::path::Path;
use std::process::Command;
use serde::Deserialize;

#[derive(Debug, Clone, Deserialize)]
pub struct VideoMetadata {
    pub width: u32,
    pub height: u32,
    pub duration_seconds: f64,
    pub fps: f64,
    pub codec: String,
    pub file_size_bytes: u64,
}

impl VideoMetadata {
    pub fn formatted_meta(&self) -> String {
        format!("{}×{} • {:.0} fps", self.width, self.height, self.fps)
    }

    pub fn formatted_duration(&self) -> String {
        let total_secs = self.duration_seconds.round() as u64;
        let mins = total_secs / 60;
        let secs = total_secs % 60;
        format!("{}:{:02}", mins, secs)
    }

    pub fn formatted_filesize(&self) -> String {
        let bytes = self.file_size_bytes as f64;
        if bytes >= 1024.0 * 1024.0 * 1024.0 {
            format!("{:.1} GB", bytes / (1024.0 * 1024.0 * 1024.0))
        } else if bytes >= 1024.0 * 1024.0 {
            format!("{:.1} MB", bytes / (1024.0 * 1024.0))
        } else if bytes >= 1024.0 {
            format!("{:.0} KB", bytes / 1024.0)
        } else {
            format!("{} B", bytes)
        }
    }
}

#[derive(Deserialize)]
struct FfprobeOutput {
    streams: Option<Vec<FfprobeStream>>,
    format: Option<FfprobeFormat>,
}

#[derive(Deserialize)]
struct FfprobeStream {
    codec_type: Option<String>,
    codec_name: Option<String>,
    width: Option<u32>,
    height: Option<u32>,
    duration: Option<String>,
    r_frame_rate: Option<String>,
}

#[derive(Deserialize)]
#[allow(dead_code)]
struct FfprobeFormat {
    duration: Option<String>,
    size: Option<String>,
}

pub struct VideoProbe;

impl VideoProbe {
    /// Mengekstrak metadata lengkap video menggunakan ffprobe
    pub fn probe_video<P: AsRef<Path>>(path: P) -> Result<VideoMetadata, std::io::Error> {
        let path_ref = path.as_ref();
        let file_size_bytes = std::fs::metadata(path_ref)
            .map(|m| m.len())
            .unwrap_or(0);

        let output = Command::new("ffprobe")
            .arg("-v").arg("quiet")
            .arg("-print_format").arg("json")
            .arg("-show_format")
            .arg("-show_streams")
            .arg(path_ref)
            .output()?;

        if !output.status.success() {
            return Err(std::io::Error::new(
                std::io::ErrorKind::Other,
                "Eksekusi ffprobe gagal mengekstrak metadata",
            ));
        }

        let parsed: FfprobeOutput = serde_json::from_slice(&output.stdout)
            .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;

        let video_stream = parsed
            .streams
            .as_ref()
            .and_then(|streams| streams.iter().find(|s| s.codec_type.as_deref() == Some("video")));

        let width = video_stream.and_then(|s| s.width).unwrap_or(1080);
        let height = video_stream.and_then(|s| s.height).unwrap_or(1920);
        let codec = video_stream
            .and_then(|s| s.codec_name.clone())
            .unwrap_or_else(|| "h264".to_string());

        let fps = video_stream
            .and_then(|s| s.r_frame_rate.as_deref())
            .and_then(parse_fps)
            .unwrap_or(30.0);

        let duration_seconds = video_stream
            .and_then(|s| s.duration.as_deref())
            .and_then(|d| d.parse::<f64>().ok())
            .or_else(|| {
                parsed
                    .format
                    .as_ref()
                    .and_then(|f| f.duration.as_deref())
                    .and_then(|d| d.parse::<f64>().ok())
            })
            .unwrap_or(10.0);

        Ok(VideoMetadata {
            width,
            height,
            duration_seconds,
            fps,
            codec,
            file_size_bytes,
        })
    }

    /// Mengekstrak metadata gambar (cepat menggunakan crate image)
    pub fn probe_image<P: AsRef<Path>>(path: P) -> Result<VideoMetadata, std::io::Error> {
        let path_ref = path.as_ref();
        let file_size_bytes = std::fs::metadata(path_ref)
            .map(|m| m.len())
            .unwrap_or(0);

        let (width, height) = image::image_dimensions(path_ref)
            .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;

        let ext = path_ref
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("png")
            .to_lowercase();

        Ok(VideoMetadata {
            width,
            height,
            duration_seconds: 5.0, // Durasi standar untuk gambar diam di timeline
            fps: 30.0,
            codec: ext,
            file_size_bytes,
        })
    }

    /// Mengekstrak frame tunggal dari video pada detik tertentu ke berkas gambar PNG
    pub fn extract_frame<P1: AsRef<Path>, P2: AsRef<Path>>(
        video_path: P1,
        timestamp_sec: f64,
        output_png_path: P2,
    ) -> Result<(), std::io::Error> {
        let status = Command::new("ffmpeg")
            .arg("-y")
            .arg("-ss")
            .arg(format!("{:.3}", timestamp_sec))
            .arg("-i")
            .arg(video_path.as_ref())
            .arg("-vframes")
            .arg("1")
            .arg("-q:v")
            .arg("2")
            .arg(output_png_path.as_ref())
            .status()?;

        if status.success() {
            Ok(())
        } else {
            Err(std::io::Error::new(
                std::io::ErrorKind::Other,
                "FFmpeg gagal mengekstrak frame",
            ))
        }
    }
}

fn parse_fps(rate_str: &str) -> Option<f64> {
    if let Some((num_str, den_str)) = rate_str.split_once('/') {
        let num: f64 = num_str.parse().ok()?;
        let den: f64 = den_str.parse().ok()?;
        if den > 0.0 {
            Some(num / den)
        } else {
            None
        }
    } else {
        rate_str.parse().ok()
    }
}
