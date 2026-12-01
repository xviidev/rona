/// Batas minimum/maksimum pengali `line_height` yang dipakai bersama oleh GPU, CPU, dan SVG.
pub const MIN_LINE_HEIGHT: f32 = 0.7;
pub const MAX_LINE_HEIGHT: f32 = 3.0;

/// Font fallback open-source bawaan (DejaVu Sans) agar metrik teks konsisten di Windows, macOS, Linux, dan CI headless.
pub const BUNDLED_FALLBACK_FONT: &[u8] = include_bytes!("../assets/fonts/DejaVuSans.ttf");

use cosmic_text::{
    Align, Attrs, Buffer, Color, Family, FontSystem, Metrics, Shaping, Style, SwashCache, Weight,
    Wrap,
};
use rona_core::TextAlign;
use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::sync::{Arc, Mutex, OnceLock};

/// Satu glyph ter-shaping siap dikirim ke GPU renderer (`vello`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GpuGlyph {
    pub id: u32,
    pub x: f32,
    pub y: f32,
}

/// Satu run glyph yang berbagi font face yang sama untuk rendering GPU.
#[derive(Debug, Clone)]
pub struct GpuGlyphRun {
    pub font_bytes: Arc<Vec<u8>>,
    pub face_index: u32,
    pub font_size: f32,
    pub glyphs: Vec<GpuGlyph>,
}

/// Metrik satu baris teks hasil shaping `cosmic-text`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TextLineMetrics {
    pub width: f32,
    pub height: f32,
    pub line_top: f32,
}

/// Metrik keseluruhan blok teks hasil shaping `cosmic-text`.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct TextLayoutMetrics {
    pub width: f32,
    pub height: f32,
    pub lines: Vec<TextLineMetrics>,
    pub line_texts: Vec<String>,
}

/// Spesifikasi gaya teks untuk pengukuran, hit-testing, dan rasterisasi RGBA8.
#[derive(Debug, Clone)]
pub struct TextStyleSpec<'a> {
    pub text: &'a str,
    pub font_family: &'a str,
    pub font_size: f32,
    pub line_height: f32,
    pub font_weight: u16,
    pub italic: bool,
    pub align: TextAlign,
    pub wrap_width: Option<f32>,
    pub color_rgba: [u8; 4],
}

pub struct TextRenderer {
    pub font_system: FontSystem,
    pub swash_cache: SwashCache,
    font_blob_cache: HashMap<cosmic_text::fontdb::ID, (Arc<Vec<u8>>, u32)>,
    font_blob_cache_order: VecDeque<cosmic_text::fontdb::ID>,
    /// Hash byte font kustom yang sudah terdaftar agar tidak dimuat ulang tiap frame.
    loaded_font_hashes: HashSet<u64>,
    /// Indeks cepat `(family_lowercase -> Vec<(weight, is_italic)>)` agar `build_buffer` tidak memindai
    /// seluruh `fontdb::faces()` secara linier pada setiap cache miss.
    font_family_index: HashMap<String, Vec<(u16, bool)>>,
    /// Cache hasil shaping GPU per spesifikasi teks (dikosongkan saat font baru dimuat).
    shape_cache: HashMap<u64, (TextLayoutMetrics, Vec<GpuGlyphRun>)>,
    shape_cache_order: VecDeque<u64>,
}

const SHAPE_CACHE_CAP: usize = 1024;
const FONT_BLOB_CACHE_CAP: usize = 128;

fn spec_hash(spec: &TextStyleSpec<'_>, letter_spacing: f32) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    spec.text.hash(&mut h);
    spec.font_family.hash(&mut h);
    spec.font_size.to_bits().hash(&mut h);
    spec.line_height.to_bits().hash(&mut h);
    spec.font_weight.hash(&mut h);
    spec.italic.hash(&mut h);
    (spec.align as u8).hash(&mut h);
    spec.wrap_width.map(f32::to_bits).hash(&mut h);
    letter_spacing.to_bits().hash(&mut h);
    h.finish()
}

impl Default for TextRenderer {
    fn default() -> Self {
        Self::new()
    }
}

impl TextRenderer {
    pub fn new() -> Self {
        let mut font_system = FontSystem::new();
        #[cfg(target_os = "android")]
        for dir in ["/system/fonts", "/product/fonts", "/data/fonts"] {
            let p = std::path::Path::new(dir);
            if p.is_dir() {
                font_system.db_mut().load_fonts_dir(p);
            }
        }
        #[cfg(target_os = "ios")]
        for dir in ["/System/Library/Fonts", "/System/Library/Fonts/Core"] {
            let p = std::path::Path::new(dir);
            if p.is_dir() {
                font_system.db_mut().load_fonts_dir(p);
            }
        }
        // Daftarkan font fallback bawaan agar render teks tetap konsisten lintas OS / headless CI.
        font_system
            .db_mut()
            .load_font_data(BUNDLED_FALLBACK_FONT.to_vec());
        let font_family_index = Self::build_font_family_index(&font_system);
        Self {
            font_system,
            swash_cache: SwashCache::new(),
            font_blob_cache: HashMap::new(),
            font_blob_cache_order: VecDeque::new(),
            loaded_font_hashes: HashSet::new(),
            font_family_index,
            shape_cache: HashMap::new(),
            shape_cache_order: VecDeque::new(),
        }
    }

    /// Instance global `TextRenderer` bersama untuk `rona-render` dan UI.
    pub fn shared() -> &'static Mutex<Self> {
        static INSTANCE: OnceLock<Mutex<TextRenderer>> = OnceLock::new();
        INSTANCE.get_or_init(|| Mutex::new(Self::new()))
    }

    pub fn clear_caches(&mut self) {
        self.shape_cache.clear();
        self.shape_cache_order.clear();
        self.font_blob_cache.clear();
        self.font_blob_cache_order.clear();
    }

    /// Memuat byte file font kustom (`.ttf` / `.otf`) ke `FontSystem`.
    ///
    /// Idempoten: byte yang sama (berdasarkan hash) hanya didaftarkan sekali.
    pub fn load_font_bytes(&mut self, bytes: &[u8]) {
        use std::hash::{Hash, Hasher};
        if bytes.is_empty() {
            return;
        }
        let mut h = std::collections::hash_map::DefaultHasher::new();
        bytes.len().hash(&mut h);
        bytes.hash(&mut h);
        if !self.loaded_font_hashes.insert(h.finish()) {
            return;
        }
        self.font_system.db_mut().load_font_data(bytes.to_vec());
        self.font_family_index = Self::build_font_family_index(&self.font_system);
        self.shape_cache.clear();
        self.shape_cache_order.clear();
    }

    fn build_font_family_index(font_system: &FontSystem) -> HashMap<String, Vec<(u16, bool)>> {
        let mut idx: HashMap<String, Vec<(u16, bool)>> = HashMap::new();
        for face in font_system.db().faces() {
            let is_italic = face.style != cosmic_text::fontdb::Style::Normal;
            for (fam, _) in &face.families {
                idx.entry(fam.to_ascii_lowercase())
                    .or_default()
                    .push((face.weight.0, is_italic));
            }
        }
        idx
    }

    fn build_buffer(&mut self, spec: &TextStyleSpec<'_>) -> Buffer {
        let fs = spec.font_size.max(1.0);
        let lh = fs * spec.line_height.clamp(MIN_LINE_HEIGHT, MAX_LINE_HEIGHT);
        let mut buffer = Buffer::new(&mut self.font_system, Metrics::new(fs, lh));

        let wrap = if spec.wrap_width.is_some() {
            Wrap::WordOrGlyph
        } else {
            Wrap::None
        };
        buffer.set_wrap(&mut self.font_system, wrap);
        buffer.set_size(&mut self.font_system, spec.wrap_width, None);

        let (family, resolved_weight) = {
            let trimmed = spec.font_family.trim();
            if trimmed.is_empty()
                || trimmed.eq_ignore_ascii_case("Default")
                || trimmed.eq_ignore_ascii_case("sans-serif")
            {
                (Family::SansSerif, spec.font_weight.clamp(100, 900))
            } else if trimmed.eq_ignore_ascii_case("serif") {
                (Family::Serif, spec.font_weight.clamp(100, 900))
            } else if trimmed.eq_ignore_ascii_case("monospace") {
                (Family::Monospace, spec.font_weight.clamp(100, 900))
            } else if trimmed.eq_ignore_ascii_case("cursive") {
                (Family::Cursive, spec.font_weight.clamp(100, 900))
            } else if trimmed.eq_ignore_ascii_case("fantasy") {
                (Family::Fantasy, spec.font_weight.clamp(100, 900))
            } else {
                let target_w = spec.font_weight.clamp(100, 900) as i32;
                let target_italic = spec.italic;
                let mut best: Option<(i32, u16)> = None;
                if let Some(entries) = self.font_family_index.get(&trimmed.to_ascii_lowercase()) {
                    for &(face_weight, face_italic) in entries {
                        let style_pen = if face_italic == target_italic { 0 } else { 10000 };
                        let diff = (face_weight as i32 - target_w).abs() + style_pen;
                        if best.is_none_or(|(bd, _)| diff < bd) {
                            best = Some((diff, face_weight));
                        }
                    }
                }
                (
                    Family::Name(trimmed),
                    best.map(|(_, w)| w).unwrap_or(spec.font_weight.clamp(100, 900)),
                )
            }
        };
        let attrs = Attrs::new()
            .family(family)
            .weight(Weight(resolved_weight))
            .style(if spec.italic {
                Style::Italic
            } else {
                Style::Normal
            });

        let align = match spec.align {
            TextAlign::Left => Some(Align::Left),
            TextAlign::Center => Some(Align::Center),
            TextAlign::Right => Some(Align::Right),
            TextAlign::Justify => Some(Align::Justified),
        };

        buffer.set_rich_text(
            &mut self.font_system,
            [(spec.text, attrs)],
            attrs,
            Shaping::Advanced,
        );
        for line in &mut buffer.lines {
            line.set_align(align);
        }
        buffer.shape_until_scroll(&mut self.font_system, true);
        buffer
    }

    fn collect_metrics(buffer: &Buffer, fallback_lh: f32) -> TextLayoutMetrics {
        let mut lines = Vec::new();
        let mut line_texts = Vec::new();
        let mut max_w = 0.0_f32;
        let mut max_h = 0.0_f32;
        for run in buffer.layout_runs() {
            max_w = max_w.max(run.line_w);
            max_h = max_h.max(run.line_top + run.line_height);
            lines.push(TextLineMetrics {
                width: run.line_w,
                height: run.line_height,
                line_top: run.line_top,
            });
            line_texts.push(run.text.to_string());
        }
        if lines.is_empty() {
            max_h = fallback_lh;
        }
        TextLayoutMetrics {
            width: max_w,
            height: max_h,
            lines,
            line_texts,
        }
    }

    /// Mengukur dimensi blok teks dan lebar/tinggi tiap baris secara eksak (memakai cache shaping).
    pub fn measure_text(&mut self, spec: &TextStyleSpec<'_>) -> TextLayoutMetrics {
        self.shape_for_gpu_with_spacing(spec, 0.0).0
    }

    /// Mengembalikan daftar unik nama keluarga font sistem.
    pub fn system_font_families(&self) -> Vec<String> {
        let mut set = BTreeMap::<String, String>::new();
        for face in self.font_system.db().faces() {
            if let Some((fam, _)) = face.families.first() {
                if !fam.trim().is_empty() && !fam.starts_with('.') {
                    set.entry(fam.to_ascii_lowercase())
                        .or_insert_with(|| fam.clone());
                }
            }
        }
        set.into_values().collect()
    }

    /// Mengambil byte file font dari database `fontdb` untuk `family` tertentu.
    pub fn load_font_family_bytes(&self, family: &str, bold: bool, italic: bool) -> Option<Vec<u8>> {
        use cosmic_text::fontdb::{Family as DbFamily, Query as DbQuery, Style as DbStyle, Weight as DbWeight};
        let db = self.font_system.db();
        let query_weight = if bold { DbWeight::BOLD } else { DbWeight::NORMAL };
        let query_style = if italic { DbStyle::Italic } else { DbStyle::Normal };
        let id = db
            .query(&DbQuery {
                families: &[DbFamily::Name(family)],
                weight: query_weight,
                style: query_style,
                ..Default::default()
            })
            .or_else(|| {
                db.query(&DbQuery {
                    families: &[DbFamily::Name(family)],
                    weight: DbWeight::NORMAL,
                    style: DbStyle::Normal,
                    ..Default::default()
                })
            })?;
        db.with_face_data(id, |data, _| data.to_vec())
    }

    /// Men-shape teks dan mengembalikan glyph terposisi beserta font blob untuk rendering GPU (`vello`).
    pub fn shape_for_gpu(&mut self, spec: &TextStyleSpec<'_>) -> (TextLayoutMetrics, Vec<GpuGlyphRun>) {
        self.shape_for_gpu_with_spacing(spec, 0.0)
    }

    /// Men-shape teks dengan `letter_spacing` tambahan antar-glyph untuk rendering GPU (`vello`).
    ///
    /// Hasil di-cache per spesifikasi sehingga teks statis tidak di-shape ulang tiap frame.
    pub fn shape_for_gpu_with_spacing(
        &mut self,
        spec: &TextStyleSpec<'_>,
        letter_spacing: f32,
    ) -> (TextLayoutMetrics, Vec<GpuGlyphRun>) {
        let key = spec_hash(spec, letter_spacing);
        if let Some(hit) = self.shape_cache.get(&key) {
            let res = hit.clone();
            if let Some(pos) = self.shape_cache_order.iter().position(|&k| k == key) {
                self.shape_cache_order.remove(pos);
                self.shape_cache_order.push_back(key);
            }
            return res;
        }
        let out = self.shape_for_gpu_uncached(spec, letter_spacing);
        if self.shape_cache.len() >= SHAPE_CACHE_CAP {
            if let Some(old) = self.shape_cache_order.pop_front() {
                self.shape_cache.remove(&old);
            }
        }
        self.shape_cache_order.push_back(key);
        self.shape_cache.insert(key, out.clone());
        out
    }

    fn shape_for_gpu_uncached(
        &mut self,
        spec: &TextStyleSpec<'_>,
        letter_spacing: f32,
    ) -> (TextLayoutMetrics, Vec<GpuGlyphRun>) {
        let fallback_lh = spec.font_size.max(1.0) * spec.line_height.clamp(MIN_LINE_HEIGHT, MAX_LINE_HEIGHT);
        let mut buffer = self.build_buffer(spec);
        let mut metrics = Self::collect_metrics(&buffer, fallback_lh);

        // Pastikan alignment Center/Right/Justify bekerja ketika `wrap_width` adalah `None`.
        if spec.wrap_width.is_none() && spec.align != TextAlign::Left {
            let content_w = metrics.width.max(1.0);
            buffer.set_size(&mut self.font_system, Some(content_w), None);
            buffer.shape_until_scroll(&mut self.font_system, true);
            metrics = Self::collect_metrics(&buffer, fallback_lh);
        }

        let apply_ls = letter_spacing.abs() > 0.01;
        let orig_box_w = spec.wrap_width.unwrap_or(metrics.width.max(1.0));
        let mut line_extras: Vec<f32> = Vec::with_capacity(metrics.lines.len());
        if apply_ls {
            let mut max_w = 0.0_f32;
            for (line_idx, run) in buffer.layout_runs().enumerate() {
                let count = run.glyphs.len();
                let extra_w = if count > 1 {
                    (count.saturating_sub(1) as f32) * letter_spacing
                } else {
                    0.0
                };
                line_extras.push(extra_w);
                if let Some(lm) = metrics.lines.get_mut(line_idx) {
                    lm.width = (lm.width + extra_w).max(0.0);
                    max_w = max_w.max(lm.width);
                }
            }
            metrics.width = max_w;
        }
        let target_box_w = spec
            .wrap_width
            .map(|ww| ww.max(metrics.width))
            .unwrap_or(metrics.width.max(1.0));

        let mut runs: Vec<GpuGlyphRun> = Vec::new();
        for (line_idx, run) in buffer.layout_runs().enumerate() {
            let extra_w = line_extras.get(line_idx).copied().unwrap_or(0.0);
            let align_dx = if apply_ls {
                match spec.align {
                    TextAlign::Center => ((target_box_w - orig_box_w) - extra_w) * 0.5,
                    TextAlign::Right => (target_box_w - orig_box_w) - extra_w,
                    TextAlign::Left | TextAlign::Justify => 0.0,
                }
            } else {
                0.0
            };
            for (gi, glyph) in run.glyphs.iter().enumerate() {
                let font_id = glyph.font_id;
                let (font_bytes, face_index) = if let Some(cached) = self.font_blob_cache.get(&font_id) {
                    let pair = (Arc::clone(&cached.0), cached.1);
                    if let Some(pos) = self
                        .font_blob_cache_order
                        .iter()
                        .position(|&id| id == font_id)
                    {
                        self.font_blob_cache_order.remove(pos);
                        self.font_blob_cache_order.push_back(font_id);
                    }
                    pair
                } else if let Some((bytes, idx)) = self
                    .font_system
                    .db()
                    .with_face_data(font_id, |data, idx| (Arc::new(data.to_vec()), idx))
                {
                    if self.font_blob_cache.len() >= FONT_BLOB_CACHE_CAP {
                        if let Some(old_id) = self.font_blob_cache_order.pop_front() {
                            self.font_blob_cache.remove(&old_id);
                        }
                    }
                    self.font_blob_cache_order.push_back(font_id);
                    self.font_blob_cache
                        .insert(font_id, (Arc::clone(&bytes), idx));
                    (bytes, idx)
                } else {
                    continue;
                };

                let ls_off = if apply_ls { gi as f32 * letter_spacing } else { 0.0 };
                let gx = glyph.x + glyph.x_offset + align_dx + ls_off;
                let gy = run.line_y + glyph.y + glyph.y_offset;
                let g = GpuGlyph {
                    id: glyph.glyph_id as u32,
                    x: gx,
                    y: gy,
                };
                if let Some(last) = runs.last_mut() {
                    if Arc::ptr_eq(&last.font_bytes, &font_bytes)
                        && last.face_index == face_index
                        && (last.font_size - glyph.font_size).abs() < 0.01
                    {
                        last.glyphs.push(g);
                        continue;
                    }
                }
                runs.push(GpuGlyphRun {
                    font_bytes,
                    face_index,
                    font_size: glyph.font_size,
                    glyphs: vec![g],
                });
            }
        }
        (metrics, runs)
    }

    /// Memetakan posisi lokal `(x, y)` ke byte index karakter untuk inline text editing.
    pub fn hit_test(&mut self, spec: &TextStyleSpec<'_>, x: f32, y: f32) -> Option<usize> {
        let buffer = self.build_buffer(spec);
        buffer.hit(x, y).map(|cursor| cursor.index)
    }

    /// Merasterisasi teks ke buffer RGBA8 berukuran `(out_w, out_h)` dengan padding `(pad_x, pad_y)`.
    pub fn render_text_rgba(
        &mut self,
        spec: &TextStyleSpec<'_>,
        pad_x: f32,
        pad_y: f32,
    ) -> (u32, u32, Vec<u8>, TextLayoutMetrics) {
        let fallback_lh = spec.font_size.max(1.0) * spec.line_height.clamp(MIN_LINE_HEIGHT, MAX_LINE_HEIGHT);
        let mut buffer = self.build_buffer(spec);
        let metrics = Self::collect_metrics(&buffer, fallback_lh);

        let content_w = metrics.width.max(1.0);
        let content_h = metrics.height.max(fallback_lh);
        let out_w = (content_w + pad_x * 2.0).ceil().max(1.0) as u32;
        let out_h = (content_h + pad_y * 2.0).ceil().max(1.0) as u32;

        // Pastikan buffer width cocok agar alignment Center/Right terpusat di dalam `content_w`
        if spec.wrap_width.is_none() {
            buffer.set_size(&mut self.font_system, Some(content_w), None);
            buffer.shape_until_scroll(&mut self.font_system, true);
        }

        let mut rgba = vec![0u8; (out_w as usize) * (out_h as usize) * 4];
        let [cr, cg, cb, ca] = spec.color_rgba;
        let base_color = Color::rgba(cr, cg, cb, ca);
        let ox = pad_x.round() as i32;
        let oy = pad_y.round() as i32;

        buffer.draw(
            &mut self.font_system,
            &mut self.swash_cache,
            base_color,
            |gx, gy, gw, gh, color| {
                let a = color.a() as f32 / 255.0;
                if a <= 0.002 {
                    return;
                }
                let (sr, sg, sb) = (color.r() as f32, color.g() as f32, color.b() as f32);
                for dy in 0..gh as i32 {
                    let py = oy + gy + dy;
                    if py < 0 || py >= out_h as i32 {
                        continue;
                    }
                    for dx in 0..gw as i32 {
                        let px = ox + gx + dx;
                        if px < 0 || px >= out_w as i32 {
                            continue;
                        }
                        let idx = ((py as usize) * (out_w as usize) + (px as usize)) * 4;
                        let da = rgba[idx + 3] as f32 / 255.0;
                        let inv_a = 1.0 - a;
                        let out_a = a + da * inv_a;
                        if out_a > 1e-5 {
                            let da_inv = da * inv_a;
                            rgba[idx] = ((sr * a + rgba[idx] as f32 * da_inv) / out_a)
                                .round()
                                .clamp(0.0, 255.0) as u8;
                            rgba[idx + 1] = ((sg * a + rgba[idx + 1] as f32 * da_inv) / out_a)
                                .round()
                                .clamp(0.0, 255.0) as u8;
                            rgba[idx + 2] = ((sb * a + rgba[idx + 2] as f32 * da_inv) / out_a)
                                .round()
                                .clamp(0.0, 255.0) as u8;
                            rgba[idx + 3] = (out_a * 255.0).round().clamp(0.0, 255.0) as u8;
                        }
                    }
                }
            },
        );

        (out_w, out_h, rgba, metrics)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn measure_and_rasterize_text_works() {
        let mut tr = TextRenderer::new();
        let spec = TextStyleSpec {
            text: "AB\nABCDE",
            font_family: "Default",
            font_size: 32.0,
            line_height: 1.2,
            font_weight: 700,
            italic: false,
            align: TextAlign::Center,
            wrap_width: None,
            color_rgba: [255, 255, 255, 255],
        };
        let (w, h, rgba, metrics) = tr.render_text_rgba(&spec, 8.0, 4.0);
        assert_eq!(metrics.lines.len(), 2);
        assert!(metrics.lines[1].width >= metrics.lines[0].width);
        assert!(w > 16 && h > 8);
        assert_eq!(rgba.len(), (w as usize) * (h as usize) * 4);
    }

    #[test]
    fn shape_for_gpu_switches_font_families() {
        let mut tr = TextRenderer::shared().lock().unwrap();
        let spec_a = TextStyleSpec {
            text: "Hello",
            font_family: "Consolas",
            font_size: 40.0,
            line_height: 1.2,
            font_weight: 400,
            italic: false,
            align: TextAlign::Left,
            wrap_width: None,
            color_rgba: [255, 255, 255, 255],
        };
        let spec_b = TextStyleSpec {
            font_family: "Times New Roman",
            ..spec_a
        };
        let (_, runs_a) = tr.shape_for_gpu(&spec_a);
        let (_, runs_b) = tr.shape_for_gpu(&spec_b);
        assert!(!runs_a.is_empty() && !runs_b.is_empty());
        assert!(
            !Arc::ptr_eq(&runs_a[0].font_bytes, &runs_b[0].font_bytes),
            "Expected different font blobs for Consolas vs Times New Roman"
        );
    }

    #[test]
    fn font_bytes_are_registered_once_and_shaping_is_cached() {
        let mut tr = TextRenderer::new();
        let bytes = tr
            .load_font_family_bytes("Arial", false, false)
            .or_else(|| tr.load_font_family_bytes("DejaVu Sans", false, false));
        if let Some(bytes) = bytes {
            let faces_before = tr.font_system.db().len();
            tr.load_font_bytes(&bytes);
            let faces_once = tr.font_system.db().len();
            tr.load_font_bytes(&bytes);
            tr.load_font_bytes(&bytes);
            assert_eq!(tr.font_system.db().len(), faces_once);
            assert!(faces_once >= faces_before);
        }
        let spec = TextStyleSpec {
            text: "Cache",
            font_family: "Default",
            font_size: 24.0,
            line_height: 1.2,
            font_weight: 400,
            italic: false,
            align: TextAlign::Left,
            wrap_width: None,
            color_rgba: [255, 255, 255, 255],
        };
        let (m1, r1) = tr.shape_for_gpu(&spec);
        let (m2, r2) = tr.shape_for_gpu(&spec);
        assert_eq!(m1, m2);
        assert_eq!(r1.len(), r2.len());
        assert_eq!(tr.shape_cache.len(), 1);
        assert_eq!(tr.measure_text(&spec), m1);
    }
}
