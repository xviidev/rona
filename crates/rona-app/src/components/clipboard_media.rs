use std::path::{Path, PathBuf};
use uuid::Uuid;

#[derive(Debug, Clone)]
pub enum ClipboardMediaPayload {
    /// File gambar hasil tempel dari clipboard (atau path gambar lokal).
    ImageFile(PathBuf),
    /// Path file media lokal (video/audio) dari clipboard.
    MediaFile(PathBuf),
    /// Markup SVG (termasuk *Copy as SVG* dari Figma).
    Svg(String),
}

fn is_image_ext(ext: &str) -> bool {
    matches!(ext, "png" | "jpg" | "jpeg" | "webp" | "bmp" | "gif")
}

fn is_media_ext(ext: &str) -> bool {
    matches!(
        ext,
        "mp4" | "mov" | "mkv" | "webm" | "avi" | "mp3" | "wav" | "ogg" | "m4a" | "flac"
    )
}

fn clean_clipboard_path(raw: &str) -> Option<PathBuf> {
    let trimmed = raw.trim().trim_matches('"').trim_matches('\'');
    let stripped = trimmed
        .strip_prefix("file:///")
        .or_else(|| trimmed.strip_prefix("file://"))
        .unwrap_or(trimmed);
    let path = PathBuf::from(stripped);
    if path.is_file() {
        return Some(path);
    }
    None
}

fn save_rgba_to_temp_png(width: usize, height: usize, bytes: &[u8]) -> Result<PathBuf, String> {
    let dir = std::env::temp_dir().join("rona_clipboard");
    std::fs::create_dir_all(&dir)
        .map_err(|e| format!("Gagal membuat folder clipboard sementara: {e}"))?;
    let path = dir.join(format!("paste_{}.png", Uuid::new_v4().simple()));
    let img = image::RgbaImage::from_raw(width as u32, height as u32, bytes.to_vec())
        .ok_or_else(|| "Buffer gambar clipboard tidak valid.".to_string())?;
    img.save(&path)
        .map_err(|e| format!("Gagal menyimpan gambar clipboard ke PNG: {e}"))?;
    Ok(path)
}

/// Membaca clipboard sistem untuk gambar raster, path media lokal, SVG (*Copy as SVG* Figma),
/// atau JSON Figma.
pub fn read_clipboard_media() -> Result<ClipboardMediaPayload, String> {
    let mut cb = arboard::Clipboard::new()
        .map_err(|e| format!("Gagal membuka clipboard sistem: {e}"))?;

    if let Ok(img) = cb.get_image() {
        let path = save_rgba_to_temp_png(img.width, img.height, &img.bytes)?;
        return Ok(ClipboardMediaPayload::ImageFile(path));
    }

    if let Ok(txt) = cb.get_text() {
        let trimmed = txt.trim();
        if trimmed.contains("<svg") && trimmed.contains("</svg>") {
            return Ok(ClipboardMediaPayload::Svg(trimmed.to_string()));
        }
        // Cek apakah baris pertama adalah path file lokal yang valid
        if let Some(first_line) = trimmed.lines().next() {
            if let Some(path) = clean_clipboard_path(first_line) {
                let ext = path
                    .extension()
                    .and_then(|e| e.to_str())
                    .map(|e| e.to_ascii_lowercase())
                    .unwrap_or_default();
                if ext == "svg" {
                    if let Ok(svg_txt) = std::fs::read_to_string(&path) {
                        return Ok(ClipboardMediaPayload::Svg(svg_txt));
                    }
                } else if is_image_ext(&ext) {
                    return Ok(ClipboardMediaPayload::ImageFile(path));
                } else if is_media_ext(&ext) {
                    return Ok(ClipboardMediaPayload::MediaFile(path));
                }
            }
        }
    }

    Err("Clipboard tidak berisi gambar, path media, atau SVG.".to_string())
}

pub fn clipboard_file_stem(path: &Path) -> String {
    path.file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("Tempelan")
        .to_string()
}
