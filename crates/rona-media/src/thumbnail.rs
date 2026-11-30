use std::path::{Path, PathBuf};
use image::GenericImageView;
#[cfg(feature = "ffmpeg-cli")]
use crate::decoder::VideoDecoder;
#[cfg(feature = "ffmpeg-cli")]
use crate::probe::VideoProbe;

pub struct ThumbnailGenerator;

impl ThumbnailGenerator {
    /// Menghasilkan thumbnail untuk video atau foto dan menyimpannya di cache path
    pub fn generate_thumbnail<P: AsRef<Path>>(
        media_path: P,
        is_video: bool,
        cache_dir: P,
        asset_id: &str,
    ) -> Result<PathBuf, std::io::Error> {
        let media_ref = media_path.as_ref();
        let cache_ref = cache_dir.as_ref();

        if !cache_ref.exists() {
            std::fs::create_dir_all(cache_ref)?;
        }

        let thumb_filename = format!("thumb_{}.png", asset_id);
        let output_path = cache_ref.join(thumb_filename);

        if output_path.exists() {
            return Ok(output_path);
        }

        if is_video {
            #[cfg(feature = "ffmpeg-cli")]
            {
                // Ekstrak frame pada 0.5s (atau 0.0s jika video sangat pendek)
                VideoProbe::extract_frame(media_ref, 0.5, &output_path)
                    .or_else(|_| VideoProbe::extract_frame(media_ref, 0.0, &output_path))?;
            }
            #[cfg(not(feature = "ffmpeg-cli"))]
            {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::Unsupported,
                    "Video thumbnail extraction requires the ffmpeg-cli feature or a custom MediaBackend",
                ));
            }
        } else {
            // Muat dan resize gambar untuk efisiensi thumbnail
            if let Ok(img) = image::open(media_ref) {
                let thumb = img.thumbnail(160, 160);
                thumb.save(&output_path).map_err(|e| {
                    std::io::Error::new(std::io::ErrorKind::Other, e.to_string())
                })?;
            } else {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::InvalidData,
                    "Gagal memuat gambar untuk pembuatan thumbnail",
                ));
            }
        }

        Ok(output_path)
    }

    /// Menghasilkan buffer RGBA mentah berukuran `width x height` untuk thumbnail video atau gambar
    #[cfg(feature = "ffmpeg-cli")]
    pub fn generate_thumbnail_rgba<P: AsRef<Path>>(
        media_path: P,
        time_secs: f64,
        width: u32,
        height: u32,
    ) -> Result<Vec<u8>, std::io::Error> {
        let path_ref = media_path.as_ref();
        let ext = path_ref
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .to_lowercase();

        match ext.as_str() {
            "png" | "jpg" | "jpeg" | "webp" | "bmp" => {
                let img = image::open(path_ref)
                    .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
                let resized = img.resize_exact(width, height, image::imageops::FilterType::Triangle);
                Ok(resized.to_rgba8().into_raw())
            }
            _ => VideoDecoder::decode_frame_at(path_ref, time_secs, width, height).or_else(|e| {
                if time_secs > 0.0 {
                    VideoDecoder::decode_frame_at(path_ref, 0.0, width, height)
                } else {
                    Err(e)
                }
            }),
        }
    }

    /// Memuat pixel RGBA dari thumbnail untuk diumpankan ke Slint SharedPixelBuffer
    pub fn load_rgba_pixels<P: AsRef<Path>>(
        image_path: P,
    ) -> Result<(Vec<u8>, u32, u32), std::io::Error> {
        let img = image::open(image_path)
            .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
        let (w, h) = img.dimensions();
        let rgba = img.to_rgba8();
        Ok((rgba.into_raw(), w, h))
    }
}
