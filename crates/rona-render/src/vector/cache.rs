use rona_core::{BlendMode, MediaFit, RonaPackage};
use std::hash::{Hash, Hasher};
use std::path::Path;
use std::sync::Arc;
#[cfg(not(target_arch = "wasm32"))]
use std::time::{Duration, Instant, SystemTime};
use uuid::Uuid;
use vello::kurbo::{Affine, BezPath};
use vello::peniko::{Blob, ImageAlphaType, ImageBrush, ImageData, ImageFormat, Mix};

#[cfg(any(target_os = "android", target_os = "ios"))]
const MOBILE_CACHE_DIVISOR: usize = 4;
#[cfg(not(any(target_os = "android", target_os = "ios")))]
const MOBILE_CACHE_DIVISOR: usize = 1;

struct LruNode<V> {
    bytes: usize,
    value: V,
    prev: Option<u64>,
    next: Option<u64>,
}

pub(crate) struct LruCache<V> {
    max_entries: usize,
    max_bytes: usize,
    pub(crate) total_bytes: usize,
    map: std::collections::HashMap<u64, LruNode<V>>,
    head: Option<u64>, // least recently used
    tail: Option<u64>, // most recently used
}

impl<V: Clone> LruCache<V> {
    pub(crate) fn new(max_entries: usize, max_bytes: usize) -> Self {
        Self {
            max_entries: max_entries.max(1),
            max_bytes,
            total_bytes: 0,
            map: std::collections::HashMap::new(),
            head: None,
            tail: None,
        }
    }

    fn detach(&mut self, key: u64) -> Option<LruNode<V>> {
        let node = self.map.remove(&key)?;
        match node.prev {
            Some(p) => {
                if let Some(pn) = self.map.get_mut(&p) {
                    pn.next = node.next;
                }
            }
            None => self.head = node.next,
        }
        match node.next {
            Some(n) => {
                if let Some(nn) = self.map.get_mut(&n) {
                    nn.prev = node.prev;
                }
            }
            None => self.tail = node.prev,
        }
        Some(node)
    }

    fn push_tail(&mut self, key: u64, mut node: LruNode<V>) {
        node.prev = self.tail;
        node.next = None;
        match self.tail {
            Some(t) => {
                if let Some(tn) = self.map.get_mut(&t) {
                    tn.next = Some(key);
                }
            }
            None => self.head = Some(key),
        }
        self.tail = Some(key);
        self.map.insert(key, node);
    }

    pub(crate) fn get(&mut self, key: u64) -> Option<V> {
        if self.tail == Some(key) {
            return self.map.get(&key).map(|n| n.value.clone());
        }
        let node = self.detach(key)?;
        let val = node.value.clone();
        self.push_tail(key, node);
        Some(val)
    }

    pub(crate) fn insert(&mut self, key: u64, bytes: usize, value: V) {
        if let Some(old) = self.detach(key) {
            self.total_bytes = self.total_bytes.saturating_sub(old.bytes);
        }
        while !self.map.is_empty()
            && (self.map.len() >= self.max_entries
                || (self.max_bytes > 0 && self.total_bytes + bytes > self.max_bytes))
        {
            if let Some(h) = self.head {
                if let Some(evicted) = self.detach(h) {
                    self.total_bytes = self.total_bytes.saturating_sub(evicted.bytes);
                }
            } else {
                break;
            }
        }
        self.total_bytes += bytes;
        self.push_tail(
            key,
            LruNode {
                bytes,
                value,
                prev: None,
                next: None,
            },
        );
    }

    pub(crate) fn clear(&mut self) {
        self.map.clear();
        self.head = None;
        self.tail = None;
        self.total_bytes = 0;
    }
}

/// Per-session cache for static assets (images, resized images, static RGBA blobs, font blobs,
/// parsed SVG paths, and external `.rona` packages). Owned by `RenderContext` — zero `OnceLock`!
///
/// Transient video frames NEVER enter `static_rgba_blobs`, keeping static images/elements hot.
pub(crate) struct VectorCache {
    #[cfg(not(target_arch = "wasm32"))]
    rona_pkgs: LruCache<(Instant, Option<SystemTime>, Arc<RonaPackage>)>,
    static_rgba_blobs: LruCache<Blob<u8>>,
    font_blobs: LruCache<Blob<u8>>,
    #[cfg(not(target_arch = "wasm32"))]
    disk_images: LruCache<(Instant, u64, Option<SystemTime>, Arc<image::DynamicImage>)>,
    bytes_images: LruCache<Arc<image::DynamicImage>>,
    resized_images: LruCache<Arc<Vec<u8>>>,
    svg_paths: LruCache<Arc<BezPath>>,
}

impl VectorCache {
    pub(crate) fn new(budget_bytes: usize) -> Self {
        let scale = if budget_bytes == 0 {
            1.0
        } else {
            (budget_bytes as f64 / (512.0 * 1024.0 * 1024.0)).clamp(0.1, 4.0)
        };
        let mb = |m: usize| -> usize {
            (((m * 1024 * 1024) as f64 * scale) as usize / MOBILE_CACHE_DIVISOR).max(4 * 1024 * 1024)
        };
        Self {
            #[cfg(not(target_arch = "wasm32"))]
            rona_pkgs: LruCache::new(64, mb(128)),
            static_rgba_blobs: LruCache::new(64, mb(256)),
            font_blobs: LruCache::new(128, mb(64)),
            #[cfg(not(target_arch = "wasm32"))]
            disk_images: LruCache::new(32, mb(128)),
            bytes_images: LruCache::new(32, mb(128)),
            resized_images: LruCache::new(48, mb(192)),
            svg_paths: LruCache::new(512, mb(16)),
        }
    }

    pub(crate) fn clear(&mut self) {
        #[cfg(not(target_arch = "wasm32"))]
        self.rona_pkgs.clear();
        self.static_rgba_blobs.clear();
        self.font_blobs.clear();
        #[cfg(not(target_arch = "wasm32"))]
        self.disk_images.clear();
        self.bytes_images.clear();
        self.resized_images.clear();
        self.svg_paths.clear();
    }

    #[cfg(target_arch = "wasm32")]
    pub(crate) fn load_rona(&mut self, _path: &Path) -> Option<Arc<RonaPackage>> {
        None
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn load_rona(&mut self, path: &Path) -> Option<Arc<RonaPackage>> {
        let mut h = std::collections::hash_map::DefaultHasher::new();
        path.hash(&mut h);
        let key = h.finish();
        let now = Instant::now();
        if let Some((checked_at, cached_mtime, pkg)) = self.rona_pkgs.get(key) {
            if now.duration_since(checked_at) < Duration::from_secs(2) {
                return Some(pkg);
            }
            let mtime = std::fs::metadata(path).ok().and_then(|m| m.modified().ok());
            if cached_mtime == mtime {
                let bytes = pkg
                    .assets
                    .values()
                    .map(|v| v.len())
                    .sum::<usize>()
                    .saturating_add(4096);
                self.rona_pkgs
                    .insert(key, bytes, (now, cached_mtime, Arc::clone(&pkg)));
                return Some(pkg);
            }
        }
        let mtime = std::fs::metadata(path).ok().and_then(|m| m.modified().ok());
        if !path.exists() {
            return None;
        }
        let pkg = Arc::new(rona_core::load_rona(path).ok()?);
        let bytes = pkg
            .assets
            .values()
            .map(|v| v.len())
            .sum::<usize>()
            .saturating_add(4096);
        self.rona_pkgs
            .insert(key, bytes, (now, mtime, Arc::clone(&pkg)));
        Some(pkg)
    }

    pub(crate) fn cached_static_rgba_blob(&mut self, rgba: Arc<Vec<u8>>) -> Blob<u8> {
        let mut h = std::collections::hash_map::DefaultHasher::new();
        (Arc::as_ptr(&rgba) as usize).hash(&mut h);
        rgba.len().hash(&mut h);
        let key = h.finish();
        if let Some(hit) = self.static_rgba_blobs.get(key) {
            return hit;
        }
        let bytes = rgba.len();
        let blob = Blob::new(rgba);
        self.static_rgba_blobs.insert(key, bytes, blob.clone());
        blob
    }

    pub(crate) fn cached_font_blob(&mut self, font_bytes: &Arc<Vec<u8>>) -> Blob<u8> {
        let key = Arc::as_ptr(font_bytes) as u64;
        if let Some(hit) = self.font_blobs.get(key) {
            return hit;
        }
        let blob = Blob::new(font_bytes.clone());
        self.font_blobs.insert(key, font_bytes.len(), blob.clone());
        blob
    }

    pub(crate) fn parse_svg_path(&mut self, d: &str) -> Option<Arc<BezPath>> {
        let mut h = std::collections::hash_map::DefaultHasher::new();
        d.hash(&mut h);
        d.len().hash(&mut h);
        let key = h.finish();
        if let Some(hit) = self.svg_paths.get(key) {
            return Some(hit);
        }
        let parsed = Arc::new(BezPath::from_svg(d).ok()?);
        self.svg_paths
            .insert(key, d.len().max(64), Arc::clone(&parsed));
        Some(parsed)
    }

    #[cfg(target_arch = "wasm32")]
    pub(crate) fn load_image(&mut self, _asset_id: Uuid, _path: &Path) -> Option<Arc<image::DynamicImage>> {
        None
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn load_image(&mut self, asset_id: Uuid, path: &Path) -> Option<Arc<image::DynamicImage>> {
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        asset_id.hash(&mut hasher);
        path.hash(&mut hasher);
        let key = hasher.finish();
        let now = Instant::now();

        if let Some((checked_at, cached_len, cached_mtime, hit)) = self.disk_images.get(key) {
            if now.duration_since(checked_at) < Duration::from_secs(2) {
                return Some(hit);
            }
            let meta = std::fs::metadata(path).ok();
            let file_len = meta.as_ref().map(|m| m.len()).unwrap_or(0);
            let mtime = meta.and_then(|m| m.modified().ok());
            if cached_len == file_len && cached_mtime == mtime {
                let bytes = (hit.width() as usize) * (hit.height() as usize) * 4;
                self.disk_images
                    .insert(key, bytes, (now, cached_len, cached_mtime, Arc::clone(&hit)));
                return Some(hit);
            }
        }
        let meta = std::fs::metadata(path).ok();
        let file_len = meta.as_ref().map(|m| m.len()).unwrap_or(0);
        let mtime = meta.and_then(|m| m.modified().ok());
        let img = image::open(path).ok()?;
        let bytes = (img.width() as usize) * (img.height() as usize) * 4;
        let arc = Arc::new(img);
        self.disk_images
            .insert(key, bytes, (now, file_len, mtime, arc.clone()));
        Some(arc)
    }

    pub(crate) fn load_image_from_bytes(
        &mut self,
        asset_id: Uuid,
        raw: &[u8],
    ) -> Option<Arc<image::DynamicImage>> {
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        asset_id.hash(&mut hasher);
        raw.len().hash(&mut hasher);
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

        if let Some(hit) = self.bytes_images.get(key) {
            return Some(hit);
        }
        let img = image::load_from_memory(raw).ok()?;
        let bytes = (img.width() as usize) * (img.height() as usize) * 4;
        let arc = Arc::new(img);
        self.bytes_images.insert(key, bytes, arc.clone());
        Some(arc)
    }

    pub(crate) fn fit_resize_rgba(
        &mut self,
        asset_id: Uuid,
        img: &image::DynamicImage,
        tw: u32,
        th: u32,
        fit: MediaFit,
        focal_point: [f32; 2],
    ) -> Arc<Vec<u8>> {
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

        if let Some(hit) = self.resized_images.get(key) {
            return hit;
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
        } else if sw > rw.saturating_mul(2) && sh > rh.saturating_mul(2) {
            let mid_w = (rw.saturating_mul(2)).min(sw);
            let mid_h = (rh.saturating_mul(2)).min(sh);
            let pre = image::imageops::resize(img, mid_w, mid_h, image::imageops::FilterType::Nearest);
            image::imageops::resize(&pre, rw, rh, image::imageops::FilterType::Triangle)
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
        self.resized_images.insert(key, bytes, arc.clone());
        arc
    }
}

/// Draws a static RGBA image into a Vello scene using the static blob cache.
pub(crate) fn draw_static_rgba_into_scene(
    scene: &mut vello::Scene,
    cache: &mut VectorCache,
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
        data: cache.cached_static_rgba_blob(rgba),
        format: ImageFormat::Rgba8,
        alpha_type: ImageAlphaType::Alpha,
        width,
        height,
    };
    let brush = ImageBrush::new(img_data).with_alpha(alpha.clamp(0.0, 1.0));
    scene.draw_image(&brush, tr);
}

/// Draws a transient video frame into a Vello scene WITHOUT polluting `static_rgba_blobs`.
pub(crate) fn draw_transient_video_into_scene(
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
        BlendMode::PlusLighter => {
            vello::peniko::BlendMode::new(Mix::Normal, vello::peniko::Compose::Plus)
        }
    }
}
