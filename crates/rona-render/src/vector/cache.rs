use rona_core::BlendMode;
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

/// Pre-filtered half-resolution mip level for alias-free downscaling across both Vello and GPU quads.
#[derive(Clone)]
pub(crate) struct RgbaMipLevel {
    pub(crate) width: u32,
    pub(crate) height: u32,
    pub(crate) rgba: Arc<Vec<u8>>,
}

/// Converts straight RGBA8 into premultiplied RGBA8 for halo-free Lanczos3 filtering.
fn straight_to_premul_rgba(src: &[u8]) -> Vec<u8> {
    let mut out = vec![0u8; src.len()];
    for (dst_px, src_px) in out.as_chunks_mut::<4>().0.iter_mut().zip(src.as_chunks::<4>().0.iter()) {
        let a = src_px[3] as u32;
        if a == 255 {
            dst_px.copy_from_slice(src_px);
        } else if a > 0 {
            dst_px[0] = ((src_px[0] as u32 * a + 127) / 255) as u8;
            dst_px[1] = ((src_px[1] as u32 * a + 127) / 255) as u8;
            dst_px[2] = ((src_px[2] as u32 * a + 127) / 255) as u8;
            dst_px[3] = a as u8;
        }
    }
    out
}

/// Converts premultiplied RGBA8 back into straight RGBA8 in place.
fn premul_to_straight_rgba_in_place(buf: &mut [u8]) {
    for px in buf.as_chunks_mut::<4>().0 {
        let a = px[3] as u32;
        if a > 0 && a < 255 {
            let half = a / 2;
            px[0] = (((px[0] as u32) * 255 + half) / a).min(255) as u8;
            px[1] = (((px[1] as u32) * 255 + half) / a).min(255) as u8;
            px[2] = (((px[2] as u32) * 255 + half) / a).min(255) as u8;
        } else if a == 0 {
            px[0] = 0;
            px[1] = 0;
            px[2] = 0;
        }
    }
}

/// Fast integer 2x2 box downsampler operating directly in premultiplied RGBA8 space.
fn downsample_premul_2x(src: &[u8], sw: u32, sh: u32) -> (u32, u32, Vec<u8>) {
    let dw = (sw / 2).max(1);
    let dh = (sh / 2).max(1);
    let mut dst = vec![0u8; (dw as usize) * (dh as usize) * 4];
    let sw_u = sw as usize;
    let max_x = sw.saturating_sub(1) as usize;
    let max_y = sh.saturating_sub(1) as usize;
    for dy in 0..dh as usize {
        let sy0 = (dy * 2).min(max_y);
        let sy1 = (sy0 + 1).min(max_y);
        let row0 = sy0 * sw_u;
        let row1 = sy1 * sw_u;
        let out_row = dy * (dw as usize);
        for dx in 0..dw as usize {
            let sx0 = (dx * 2).min(max_x);
            let sx1 = (sx0 + 1).min(max_x);
            let i0 = (row0 + sx0) * 4;
            let i1 = (row0 + sx1) * 4;
            let i2 = (row1 + sx0) * 4;
            let i3 = (row1 + sx1) * 4;
            let o = (out_row + dx) * 4;
            for c in 0..4 {
                let sum = src[i0 + c] as u32
                    + src[i1 + c] as u32
                    + src[i2 + c] as u32
                    + src[i3 + c] as u32;
                dst[o + c] = ((sum + 2) >> 2) as u8;
            }
        }
    }
    (dw, dh, dst)
}

/// Builds a single halo-free premultiplied mip level: fast 2x2 box pre-shrinks until `< 2x`
/// of `(target_w, target_h)`, then finishes with a single `CatmullRom` resize.
fn build_mip_level(src: &[u8], src_w: u32, src_h: u32, target_w: u32, target_h: u32) -> RgbaMipLevel {
    let mut cur_buf = straight_to_premul_rgba(src);
    let mut cur_w = src_w;
    let mut cur_h = src_h;
    while cur_w >= target_w.saturating_mul(2) && cur_h >= target_h.saturating_mul(2) {
        let (nw, nh, next_buf) = downsample_premul_2x(&cur_buf, cur_w, cur_h);
        cur_w = nw;
        cur_h = nh;
        cur_buf = next_buf;
    }
    if cur_w != target_w || cur_h != target_h {
        if let Some(img) = image::RgbaImage::from_raw(cur_w, cur_h, cur_buf) {
            cur_buf = image::imageops::resize(
                &img,
                target_w,
                target_h,
                image::imageops::FilterType::CatmullRom,
            )
            .into_raw();
        } else {
            cur_buf = vec![0u8; (target_w as usize) * (target_h as usize) * 4];
        }
    }
    premul_to_straight_rgba_in_place(&mut cur_buf);
    RgbaMipLevel {
        width: target_w,
        height: target_h,
        rgba: Arc::new(cur_buf),
    }
}

/// Decoded static RGBA8 image cached once per asset with lazy on-demand sqrt(2) mip slots
/// so initial decode/export startup is 0 ms while extreme downscales stay sharp and halo-free
/// with permanently stable `Arc<Vec<u8>>` pointers for Vello & GPU texture caches.
type LazyMipSlot = ((u32, u32), std::sync::OnceLock<RgbaMipLevel>);

#[derive(Clone)]
pub(crate) struct CachedRgbaImage {
    pub(crate) width: u32,
    pub(crate) height: u32,
    pub(crate) rgba: Arc<Vec<u8>>,
    pub(crate) mips: Arc<Vec<LazyMipSlot>>,
}

impl CachedRgbaImage {
    pub(crate) fn from_rgba(width: u32, height: u32, raw: Vec<u8>) -> (Self, usize) {
        let base_bytes = raw.len();
        let mut mips = Vec::new();
        if width >= 48 && height >= 48 {
            const SQRT2_INV: f64 = std::f64::consts::FRAC_1_SQRT_2;
            let mut scale = SQRT2_INV;
            let mut prev_w = width;
            let mut prev_h = height;
            for _ in 0..10 {
                let nw = ((width as f64) * scale).round() as u32;
                let nh = ((height as f64) * scale).round() as u32;
                if nw < 32 || nh < 32 {
                    break;
                }
                if nw < prev_w && nh < prev_h {
                    mips.push(((nw, nh), std::sync::OnceLock::new()));
                    prev_w = nw;
                    prev_h = nh;
                }
                scale *= SQRT2_INV;
            }
        }
        let base = Arc::new(raw);
        (
            Self {
                width,
                height,
                rgba: base,
                mips: Arc::new(mips),
            },
            base_bytes,
        )
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn estimated_bytes(&self) -> usize {
        let mut total = self.rgba.len();
        for (_, slot) in self.mips.iter() {
            if let Some(mip) = slot.get() {
                total += mip.rgba.len();
            }
        }
        total
    }

    /// Lazily selects (and builds once on demand) the smallest sqrt(2) mip level that still
    /// covers at least `1.0x` the rendered pixel size `(target_w, target_h)`, keeping GPU
    /// bilinear downscale strictly inside `[1.0x .. 1.41x]`.
    pub(crate) fn select_mip(&self, target_w: f64, target_h: f64) -> (u32, u32, Arc<Vec<u8>>) {
        if !target_w.is_finite() || !target_h.is_finite() || target_w <= 0.0 || target_h <= 0.0 {
            return (self.width, self.height, Arc::clone(&self.rgba));
        }
        let mut best_idx: Option<usize> = None;
        for (idx, ((mw, mh), _)) in self.mips.iter().enumerate() {
            if (*mw as f64) >= target_w && (*mh as f64) >= target_h {
                best_idx = Some(idx);
            } else {
                break;
            }
        }
        if let Some(idx) = best_idx {
            let ((mw, mh), slot) = &self.mips[idx];
            let mip = slot.get_or_init(|| build_mip_level(&self.rgba, self.width, self.height, *mw, *mh));
            return (mip.width, mip.height, Arc::clone(&mip.rgba));
        }
        (self.width, self.height, Arc::clone(&self.rgba))
    }
}

/// Per-session cache for static assets (decoded RGBA8 images, static RGBA blobs, font blobs,
/// parsed SVG paths, and external `.rona` packages). Owned by `RenderContext` — zero `OnceLock`!
///
/// Transient video frames NEVER enter `static_rgba_blobs`, keeping static images/elements hot.
pub(crate) struct VectorCache {
    static_rgba_blobs: LruCache<Blob<u8>>,
    font_blobs: LruCache<Blob<u8>>,
    #[cfg(not(target_arch = "wasm32"))]
    disk_images: LruCache<(Instant, u64, Option<SystemTime>, CachedRgbaImage)>,
    bytes_images: LruCache<CachedRgbaImage>,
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
            static_rgba_blobs: LruCache::new(64, mb(256)),
            font_blobs: LruCache::new(128, mb(64)),
            #[cfg(not(target_arch = "wasm32"))]
            disk_images: LruCache::new(48, mb(256)),
            bytes_images: LruCache::new(48, mb(256)),
            svg_paths: LruCache::new(512, mb(16)),
        }
    }

    pub(crate) fn clear(&mut self) {
        self.static_rgba_blobs.clear();
        self.font_blobs.clear();
        #[cfg(not(target_arch = "wasm32"))]
        self.disk_images.clear();
        self.bytes_images.clear();
        self.svg_paths.clear();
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
    pub(crate) fn load_image(&mut self, _asset_id: Uuid, _path: &Path) -> Option<CachedRgbaImage> {
        None
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn load_image(&mut self, asset_id: Uuid, path: &Path) -> Option<CachedRgbaImage> {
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
                let bytes = hit.estimated_bytes();
                self.disk_images
                    .insert(key, bytes, (now, cached_len, cached_mtime, hit.clone()));
                return Some(hit);
            }
        }
        let meta = std::fs::metadata(path).ok();
        let file_len = meta.as_ref().map(|m| m.len()).unwrap_or(0);
        let mtime = meta.and_then(|m| m.modified().ok());
        let rgba_img = image::open(path).ok()?.to_rgba8();
        let width = rgba_img.width();
        let height = rgba_img.height();
        let raw = rgba_img.into_raw();
        let (cached, bytes) = CachedRgbaImage::from_rgba(width, height, raw);
        self.disk_images
            .insert(key, bytes, (now, file_len, mtime, cached.clone()));
        Some(cached)
    }

    pub(crate) fn load_image_from_bytes(
        &mut self,
        asset_id: Uuid,
        raw: &[u8],
    ) -> Option<CachedRgbaImage> {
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
        let rgba_img = image::load_from_memory(raw).ok()?.to_rgba8();
        let width = rgba_img.width();
        let height = rgba_img.height();
        let raw_rgba = rgba_img.into_raw();
        let (cached, bytes) = CachedRgbaImage::from_rgba(width, height, raw_rgba);
        self.bytes_images.insert(key, bytes, cached.clone());
        Some(cached)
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
