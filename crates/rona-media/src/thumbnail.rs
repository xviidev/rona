use std::path::{Path, PathBuf};

use image::GenericImageView;

use crate::types::MediaError;

/// Helper murni untuk thumbnail gambar diam & pemuatan piksel RGBA.
/// Untuk thumbnail video, gunakan [`crate::MediaBackend::generate_thumbnail`].
pub struct ThumbnailGenerator;

impl ThumbnailGenerator {
    /// Menghasilkan thumbnail untuk berkas gambar diam dan menyimpannya di `cache_dir`.
    pub fn generate_image_thumbnail<P: AsRef<Path>>(
        image_path: P,
        cache_dir: P,
        asset_id: &str,
    ) -> Result<PathBuf, MediaError> {
        let media_ref = image_path.as_ref();
        let cache_ref = cache_dir.as_ref();

        if !cache_ref.exists() {
            std::fs::create_dir_all(cache_ref)?;
        }

        let output_path = cache_ref.join(format!("thumb_{}.png", asset_id));
        if output_path.exists() {
            return Ok(output_path);
        }

        let img = image::open(media_ref)?;
        let thumb = img.thumbnail(160, 160);
        thumb.save(&output_path)?;
        Ok(output_path)
    }

    /// Menghasilkan buffer RGBA8 berukuran `width x height` untuk berkas gambar diam.
    pub fn generate_image_thumbnail_rgba<P: AsRef<Path>>(
        image_path: P,
        width: u32,
        height: u32,
    ) -> Result<Vec<u8>, MediaError> {
        let img = image::open(image_path.as_ref())?;
        let resized = img.resize_exact(width, height, image::imageops::FilterType::Triangle);
        Ok(resized.to_rgba8().into_raw())
    }

    /// Memuat piksel RGBA dari berkas gambar.
    pub fn load_rgba_pixels<P: AsRef<Path>>(
        image_path: P,
    ) -> Result<(Vec<u8>, u32, u32), MediaError> {
        let img = image::open(image_path)?;
        let (w, h) = img.dimensions();
        Ok((img.to_rgba8().into_raw(), w, h))
    }
}
