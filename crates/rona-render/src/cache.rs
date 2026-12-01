use rona_core::{BlendMode, MediaFit, RonaPackage};
use std::sync::{Arc, Mutex, OnceLock};
use uuid::Uuid;
use vello::kurbo::Affine;
use vello::peniko::{Blob, ImageAlphaType, ImageBrush, ImageData, ImageFormat, Mix};

pub(crate) fn load_rona_cached(path: &std::path::Path) -> Option<Arc<RonaPackage>> {
    use std::hash::{Hash, Hasher};
    use std::time::{Duration, Instant};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    path.hash(&mut h);
    let key = h.finish();
    let now = Instant::now();
    let cache = rona_pkg_cache();
    if let Ok(mut guard) = cache.lock() {
        if let Some((checked_at, cached_mtime, pkg)) = guard.get(key) {
            if now.duration_since(checked_at) < Duration::from_secs(2) {
                return Some(pkg);
            }
            let mtime = std::fs::metadata(path).ok().and_then(|m| m.modified().ok());
            if cached_mtime == mtime {
                let bytes = pkg.assets.values().map(|v| v.len()).sum::<usize>().saturating_add(4096);
                guard.insert(key, bytes, (now, cached_mtime, Arc::clone(&pkg)));
                return Some(pkg);
            }
        }
    }
    let mtime = std::fs::metadata(path).ok().and_then(|m| m.modified().ok());
    if !path.exists() {
        return None;
    }
    let pkg = Arc::new(rona_core::load_rona(path).ok()?);
    let bytes = pkg.assets.values().map(|v| v.len()).sum::<usize>().saturating_add(4096);
    if let Ok(mut guard) = cache.lock() {
        guard.insert(key, bytes, (now, mtime, Arc::clone(&pkg)));
    }
    Some(pkg)
}

pub(crate) fn cached_rgba_blob(rgba: Arc<Vec<u8>>) -> Blob<u8> {
    use std::hash::{Hash, Hasher};
    // Because Blob<u8> retains an Arc reference to `rgba` while in the LRU cache,
    // its pointer cannot be freed/reused until evicted, preventing ABA collisions.
    let cache = rgba_blob_cache();
    let mut h = std::collections::hash_map::DefaultHasher::new();
    (Arc::as_ptr(&rgba) as usize).hash(&mut h);
    rgba.len().hash(&mut h);
    let key = h.finish();
    let bytes = rgba.len();
    if let Ok(mut guard) = cache.lock() {
        if let Some(hit) = guard.get(key) {
            return hit;
        }
        let blob = Blob::new(rgba);
        guard.insert(key, bytes, blob.clone());
        return blob;
    }
    Blob::new(rgba)
}

pub(crate) fn draw_rgba_arc_into_scene(
    scene: &mut vello::Scene,
    rgba: Arc<Vec<u8>>,
    width: u32,
    height: u32,
    tr: Affine,
    alpha: f32,
) {
    if width == 0 || height == 0 || rgba.len() < (width as usize) * (height as usize) * 4 {
        return;
    }
    let img_data = ImageData {
        data: cached_rgba_blob(rgba),
        format: ImageFormat::Rgba8,
        alpha_type: ImageAlphaType::Alpha,
        width,
        height,
    };
    let brush = ImageBrush::new(img_data).with_alpha(alpha.clamp(0.0, 1.0));
    scene.draw_image(&brush, tr);
}

/// Varian tanpa `RGBA_BLOB_CACHE` untuk frame video dinamis yang berubah setiap frame
/// agar tidak menggusur gambar statis/elemen dari cache 512 MB.
pub(crate) fn draw_rgba_arc_uncached_into_scene(
    scene: &mut vello::Scene,
    rgba: Arc<Vec<u8>>,
    width: u32,
    height: u32,
    tr: Affine,
    alpha: f32,
) {
    if width == 0 || height == 0 || rgba.len() < (width as usize) * (height as usize) * 4 {
        return;
    }
    let img_data = ImageData {
        data: Blob::new(rgba),
        format: ImageFormat::Rgba8,
        alpha_type: ImageAlphaType::Alpha,
        width,
        height,
    };
    let brush = ImageBrush::new(img_data).with_alpha(alpha.clamp(0.0, 1.0));
    scene.draw_image(&brush, tr);
}

pub(crate) fn draw_rgba_image_into_scene(
    scene: &mut vello::Scene,
    rgba: Vec<u8>,
    width: u32,
    height: u32,
    tr: Affine,
    alpha: f32,
) {
    if width == 0 || height == 0 || rgba.len() < (width as usize) * (height as usize) * 4 {
        return;
    }
    // Buffer `Vec<u8>` bersifat transien (hasil readback filter/transisi/mask/shadow),
    // sehingga tidak dimasukkan ke `RGBA_BLOB_CACHE` agar tidak menggusur aset statis.
    let img_data = ImageData {
        data: Blob::new(Arc::new(rgba)),
        format: ImageFormat::Rgba8,
        alpha_type: ImageAlphaType::Alpha,
        width,
        height,
    };
    let brush = ImageBrush::new(img_data).with_alpha(alpha.clamp(0.0, 1.0));
    scene.draw_image(&brush, tr);
}

pub(crate) fn map_blend_mode(mode: BlendMode) -> vello::peniko::BlendMode {
    match mode {
        BlendMode::Normal => Mix::Normal.into(),
        BlendMode::Multiply => Mix::Multiply.into(),
        BlendMode::Screen => Mix::Screen.into(),
        BlendMode::Overlay => Mix::Overlay.into(),
        BlendMode::Darken => Mix::Darken.into(),
        BlendMode::Lighten => Mix::Lighten.into(),
        BlendMode::ColorDodge => Mix::ColorDodge.into(),
        BlendMode::ColorBurn => Mix::ColorBurn.into(),
        BlendMode::HardLight => Mix::HardLight.into(),
        BlendMode::SoftLight => Mix::SoftLight.into(),
        BlendMode::Difference => Mix::Difference.into(),
        BlendMode::Exclusion => Mix::Exclusion.into(),
        BlendMode::Hue => Mix::Hue.into(),
        BlendMode::Saturation => Mix::Saturation.into(),
        BlendMode::Color => Mix::Color.into(),
        BlendMode::Luminosity => Mix::Luminosity.into(),
        BlendMode::PlusLighter => vello::peniko::BlendMode::new(Mix::Normal, vello::peniko::Compose::Plus),
    }
}

// =============================================================================
// Asset & Image LRU Caches
// =============================================================================

pub(crate) struct LruCache<V> {
    max_entries: usize,
    max_bytes: usize,
    pub(crate) total_bytes: usize,
    entries: Vec<(u64, usize, V)>,
}

impl<V: Clone> LruCache<V> {
    pub(crate) fn new(max_entries: usize, max_bytes: usize) -> Self {
        Self {
            max_entries: max_entries.max(1),
            max_bytes,
            total_bytes: 0,
            entries: Vec::new(),
        }
    }

    pub(crate) fn get(&mut self, key: u64) -> Option<V> {
        let pos = self.entries.iter().position(|(k, _, _)| *k == key)?;
        if pos + 1 < self.entries.len() {
            let entry = self.entries.remove(pos);
            self.entries.push(entry);
        }
        self.entries.last().map(|(_, _, v)| v.clone())
    }

    pub(crate) fn insert(&mut self, key: u64, bytes: usize, value: V) {
        if let Some(pos) = self.entries.iter().position(|(k, _, _)| *k == key) {
            let (_, old_bytes, _) = self.entries.remove(pos);
            self.total_bytes = self.total_bytes.saturating_sub(old_bytes);
        }
        while !self.entries.is_empty()
            && (self.entries.len() >= self.max_entries
                || (self.max_bytes > 0 && self.total_bytes + bytes > self.max_bytes))
        {
            let (_, evicted_bytes, _) = self.entries.remove(0);
            self.total_bytes = self.total_bytes.saturating_sub(evicted_bytes);
        }
        self.total_bytes += bytes;
        self.entries.push((key, bytes, value));
    }

    pub(crate) fn clear(&mut self) {
        self.entries.clear();
        self.total_bytes = 0;
    }
}

pub(crate) fn load_image_cached(asset_id: Uuid, path: &std::path::Path) -> Option<Arc<image::DynamicImage>> {
    use std::hash::{Hash, Hasher};
    use std::time::{Duration, Instant};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    asset_id.hash(&mut hasher);
    path.hash(&mut hasher);
    let key = hasher.finish();
    let now = Instant::now();

    let cache = img_cache();
    if let Ok(mut guard) = cache.lock() {
        if let Some((checked_at, cached_len, cached_mtime, hit)) = guard.get(key) {
            if now.duration_since(checked_at) < Duration::from_secs(2) {
                return Some(hit);
            }
            let meta = std::fs::metadata(path).ok();
            let file_len = meta.as_ref().map(|m| m.len()).unwrap_or(0);
            let mtime = meta.and_then(|m| m.modified().ok());
            if cached_len == file_len && cached_mtime == mtime {
                let bytes = (hit.width() as usize) * (hit.height() as usize) * 4;
                guard.insert(key, bytes, (now, cached_len, cached_mtime, Arc::clone(&hit)));
                return Some(hit);
            }
        }
    }
    let meta = std::fs::metadata(path).ok();
    let file_len = meta.as_ref().map(|m| m.len()).unwrap_or(0);
    let mtime = meta.and_then(|m| m.modified().ok());
    let img = image::open(path).ok()?;
    let bytes = (img.width() as usize) * (img.height() as usize) * 4;
    let arc = Arc::new(img);
    if let Ok(mut guard) = cache.lock() {
        guard.insert(key, bytes, (now, file_len, mtime, arc.clone()));
    }
    Some(arc)
}

pub(crate) fn load_image_from_bytes_cached(asset_id: Uuid, raw: &[u8]) -> Option<Arc<image::DynamicImage>> {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    asset_id.hash(&mut hasher);
    raw.len().hash(&mut hasher);
    // O(1) content fingerprint (head/mid/tail 64 bytes) alih-alih hash seluruh megabyte tiap frame.
    let n = raw.len();
    raw[..n.min(64)].hash(&mut hasher);
    if n > 128 {
        let mid = n / 2;
        raw[mid..n.min(mid + 64)].hash(&mut hasher);
    }
    if n > 64 {
        raw[n - 64..].hash(&mut hasher);
    }
    let key = hasher.finish();

    let cache = bytes_img_cache();
    if let Ok(mut guard) = cache.lock() {
        if let Some(hit) = guard.get(key) {
            return Some(hit);
        }
    }
    let img = image::load_from_memory(raw).ok()?;
    let bytes = (img.width() as usize) * (img.height() as usize) * 4;
    let arc = Arc::new(img);
    if let Ok(mut guard) = cache.lock() {
        guard.insert(key, bytes, arc.clone());
    }
    Some(arc)
}

pub(crate) fn fit_resize_rgba_cached(
    asset_id: Uuid,
    img: &image::DynamicImage,
    tw: u32,
    th: u32,
    fit: MediaFit,
    focal_point: [f32; 2],
) -> Arc<Vec<u8>> {
    use std::hash::{Hash, Hasher};

    let sw = img.width().max(1);
    let sh = img.height().max(1);
    let fit_tag: u8 = match fit {
        MediaFit::Contain => 0,
        MediaFit::Cover => 1,
        MediaFit::Fill => 2,
        MediaFit::None => 3,
    };
    let fx = focal_point[0].clamp(0.0, 1.0);
    let fy = focal_point[1].clamp(0.0, 1.0);
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    asset_id.hash(&mut hasher);
    sw.hash(&mut hasher);
    sh.hash(&mut hasher);
    tw.hash(&mut hasher);
    th.hash(&mut hasher);
    fit_tag.hash(&mut hasher);
    ((fx * 1000.0).round() as i32).hash(&mut hasher);
    ((fy * 1000.0).round() as i32).hash(&mut hasher);
    let key = hasher.finish();

    let cache = resized_img_cache();
    if let Ok(mut guard) = cache.lock() {
        if let Some(hit) = guard.get(key) {
            return hit;
        }
    }

    let (rw, rh, ox, oy) = match fit {
        MediaFit::Fill => (tw, th, 0i32, 0i32),
        MediaFit::Contain => {
            let s = (tw as f32 / sw as f32).min(th as f32 / sh as f32);
            let rw = ((sw as f32 * s).round() as u32).max(1);
            let rh = ((sh as f32 * s).round() as u32).max(1);
            (rw, rh, (tw as i32 - rw as i32) / 2, (th as i32 - rh as i32) / 2)
        }
        MediaFit::Cover => {
            let s = (tw as f32 / sw as f32).max(th as f32 / sh as f32);
            let rw = ((sw as f32 * s).round() as u32).max(1);
            let rh = ((sh as f32 * s).round() as u32).max(1);
            let ox = ((tw as f32 - rw as f32) * fx).round() as i32;
            let oy = ((th as f32 - rh as f32) * fy).round() as i32;
            (rw, rh, ox, oy)
        }
        MediaFit::None => (sw, sh, (tw as i32 - sw as i32) / 2, (th as i32 - sh as i32) / 2),
    };

    let resized = if rw == sw && rh == sh {
        img.to_rgba8()
    } else {
        image::imageops::resize(img, rw, rh, image::imageops::FilterType::Triangle)
    };
    let out = if rw == tw && rh == th && ox == 0 && oy == 0 {
        resized.into_raw()
    } else {
        let mut out = vec![0u8; (tw as usize) * (th as usize) * 4];
        let src_raw = resized.as_raw();
        let x_start = (-ox).max(0) as u32;
        let x_end = (tw as i32 - ox).min(rw as i32).max(0) as u32;
        let y_start = (-oy).max(0) as u32;
        let y_end = (th as i32 - oy).min(rh as i32).max(0) as u32;
        if x_start < x_end && y_start < y_end {
            let copy_bytes = (x_end - x_start) as usize * 4;
            let dst_x = (x_start as i32 + ox) as usize;
            let src_x = x_start as usize;
            for y in y_start..y_end {
                let dy = (y as i32 + oy) as usize;
                let src_off = (y as usize * rw as usize + src_x) * 4;
                let dst_off = (dy * tw as usize + dst_x) * 4;
                out[dst_off..dst_off + copy_bytes]
                    .copy_from_slice(&src_raw[src_off..src_off + copy_bytes]);
            }
        }
        out
    };

    let bytes = out.len();
    let arc = Arc::new(out);
    if let Ok(mut guard) = cache.lock() {
        guard.insert(key, bytes, arc.clone());
    }
    arc
}

// =============================================================================
// RenderEngine
// =============================================================================

#[cfg(any(target_os = "android", target_os = "ios"))]
const MOBILE_CACHE_DIVISOR: usize = 4;
#[cfg(not(any(target_os = "android", target_os = "ios")))]
const MOBILE_CACHE_DIVISOR: usize = 1;

fn rona_pkg_cache() -> &'static Mutex<LruCache<(std::time::Instant, Option<std::time::SystemTime>, Arc<RonaPackage>)>> {
    static CACHE: OnceLock<Mutex<LruCache<(std::time::Instant, Option<std::time::SystemTime>, Arc<RonaPackage>)>>> =
        OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(LruCache::new(64, (256 * 1024 * 1024) / MOBILE_CACHE_DIVISOR)))
}

fn rgba_blob_cache() -> &'static Mutex<LruCache<Blob<u8>>> {
    static CACHE: OnceLock<Mutex<LruCache<Blob<u8>>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(LruCache::new(64, (512 * 1024 * 1024) / MOBILE_CACHE_DIVISOR)))
}

fn img_cache() -> &'static Mutex<LruCache<(std::time::Instant, u64, Option<std::time::SystemTime>, Arc<image::DynamicImage>)>> {
    static CACHE: OnceLock<Mutex<LruCache<(std::time::Instant, u64, Option<std::time::SystemTime>, Arc<image::DynamicImage>)>>> =
        OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(LruCache::new(32, (128 * 1024 * 1024) / MOBILE_CACHE_DIVISOR)))
}

fn bytes_img_cache() -> &'static Mutex<LruCache<Arc<image::DynamicImage>>> {
    static CACHE: OnceLock<Mutex<LruCache<Arc<image::DynamicImage>>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(LruCache::new(32, (128 * 1024 * 1024) / MOBILE_CACHE_DIVISOR)))
}

fn resized_img_cache() -> &'static Mutex<LruCache<Arc<Vec<u8>>>> {
    static CACHE: OnceLock<Mutex<LruCache<Arc<Vec<u8>>>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(LruCache::new(48, (256 * 1024 * 1024) / MOBILE_CACHE_DIVISOR)))
}

pub(crate) fn clear_all_caches() {
    if let Ok(mut g) = rona_pkg_cache().lock() {
        g.clear();
    }
    if let Ok(mut g) = rgba_blob_cache().lock() {
        g.clear();
    }
    if let Ok(mut g) = img_cache().lock() {
        g.clear();
    }
    if let Ok(mut g) = bytes_img_cache().lock() {
        g.clear();
    }
    if let Ok(mut g) = resized_img_cache().lock() {
        g.clear();
    }
}
