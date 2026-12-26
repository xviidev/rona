/// Minimum/maximum `line_height` multiplier shared across GPU and SVG renderers.
pub const MIN_LINE_HEIGHT: f32 = 0.7;
pub const MAX_LINE_HEIGHT: f32 = 3.0;

/// Bundled open-source fallback font (DejaVu Sans) for deterministic text metrics across OSes & CI.
pub const BUNDLED_FALLBACK_FONT: &[u8] = include_bytes!("../../assets/fonts/DejaVuSans.ttf");

use parley::fontique::{Attributes, Blob, QueryFamily};
use parley::{
    Alignment, AlignmentOptions, Cursor, FontContext, FontFamily, FontFamilyName, FontStyle,
    FontWeight, GenericFamily, Layout, LayoutContext, LineHeight, PositionedLayoutItem,
    StyleProperty,
};
use rona_core::{Content, Node, Package, TextAlign};
use std::borrow::Cow;
use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::sync::Arc;

/// A shaped glyph positioned for GPU rendering (`vello` or GPU Glyph Atlas).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GpuGlyph {
    pub id: u32,
    pub x: f32,
    pub y: f32,
}

/// CPU-rasterized single glyph alpha coverage bitmap (used by GPU Glyph Atlas & UI font previews).
#[derive(Debug, Clone)]
pub struct RasterizedGlyph {
    pub width: u32,
    pub height: u32,
    /// Horizontal offset from glyph origin to left edge of bitmap (pixels).
    pub offset_x: i32,
    /// Vertical offset from glyph baseline to top edge of bitmap (pixels, usually negative).
    pub offset_y: i32,
    /// Row-major `width * height` alpha coverage bytes (`0..=255`).
    pub coverage: Vec<u8>,
}

/// Normalized vertical metrics extracted once per font face (`OS/2` typo metrics with `hhea` fallback).
#[derive(Debug, Clone, Copy)]
pub(crate) struct FontVerticalMetrics {
    /// Positive distance above baseline divided by `unitsPerEm`.
    pub ascent_ratio: f32,
    /// Positive distance below baseline divided by `unitsPerEm`.
    pub descent_ratio: f32,
}

impl Default for FontVerticalMetrics {
    fn default() -> Self {
        Self {
            ascent_ratio: 0.76,
            descent_ratio: 0.24,
        }
    }
}

/// Parses `head`, `hhea`, and `OS/2` SFNT tables (including `.ttc` collections) directly from
/// font bytes so vertical background/gizmo extents match each font face accurately with zero
/// extra crate dependencies.
pub(crate) fn parse_sfnt_vertical_metrics(data: &[u8], face_index: u32) -> FontVerticalMetrics {
    let read_u16 = |off: usize| -> Option<u16> {
        let b = data.get(off..off + 2)?;
        Some(u16::from_be_bytes([b[0], b[1]]))
    };
    let read_i16 = |off: usize| -> Option<i16> {
        let b = data.get(off..off + 2)?;
        Some(i16::from_be_bytes([b[0], b[1]]))
    };
    let read_u32 = |off: usize| -> Option<u32> {
        let b = data.get(off..off + 4)?;
        Some(u32::from_be_bytes([b[0], b[1], b[2], b[3]]))
    };

    let sfnt_off = if data.get(0..4) == Some(b"ttcf") {
        let num_fonts = read_u32(8).unwrap_or(0);
        if face_index >= num_fonts {
            return FontVerticalMetrics::default();
        }
        match read_u32(12 + (face_index as usize) * 4) {
            Some(off) => off as usize,
            None => return FontVerticalMetrics::default(),
        }
    } else {
        0
    };

    let Some(num_tables) = read_u16(sfnt_off + 4) else {
        return FontVerticalMetrics::default();
    };

    let mut head_tbl: Option<(usize, usize)> = None;
    let mut hhea_tbl: Option<(usize, usize)> = None;
    let mut os2_tbl: Option<(usize, usize)> = None;

    for i in 0..(num_tables as usize) {
        let rec = sfnt_off + 12 + i * 16;
        let Some(tag) = data.get(rec..rec + 4) else {
            break;
        };
        let (Some(off), Some(len)) = (read_u32(rec + 8), read_u32(rec + 12)) else {
            break;
        };
        let pair = (off as usize, len as usize);
        match tag {
            b"head" => head_tbl = Some(pair),
            b"hhea" => hhea_tbl = Some(pair),
            b"OS/2" => os2_tbl = Some(pair),
            _ => {}
        }
    }

    let upm = head_tbl
        .filter(|&(_, len)| len >= 20)
        .and_then(|(off, _)| read_u16(off + 18))
        .unwrap_or(0) as f32;
    if upm <= 0.0 {
        return FontVerticalMetrics::default();
    }

    if let Some((off, len)) = os2_tbl {
        if len >= 72 {
            if let (Some(typo_asc), Some(typo_desc)) = (read_i16(off + 68), read_i16(off + 70)) {
                if typo_asc > 0 && typo_desc <= 0 {
                    return FontVerticalMetrics {
                        ascent_ratio: (typo_asc as f32 / upm).clamp(0.35, 1.25),
                        descent_ratio: ((-typo_desc) as f32 / upm).clamp(0.05, 0.60),
                    };
                }
            }
        }
    }

    if let Some((off, len)) = hhea_tbl {
        if len >= 8 {
            if let (Some(h_asc), Some(h_desc)) = (read_i16(off + 4), read_i16(off + 6)) {
                if h_asc > 0 {
                    return FontVerticalMetrics {
                        ascent_ratio: (h_asc as f32 / upm).clamp(0.35, 1.25),
                        descent_ratio: ((-h_desc).max(0) as f32 / upm).clamp(0.05, 0.60),
                    };
                }
            }
        }
    }

    FontVerticalMetrics::default()
}

/// Returns `true` if the glyph uses a color table (`COLR`) or embedded bitmap strike
/// without a standard monochrome outline, so callers can route color emoji to Vello.
pub fn is_color_or_bitmap_glyph(font_bytes: &[u8], face_index: u32, glyph_id: u32) -> bool {
    use skrifa::{FontRef, GlyphId, MetadataProvider};

    let Ok(font) = FontRef::from_index(font_bytes, face_index) else {
        return false;
    };
    let gid = GlyphId::new(glyph_id);
    if font.color_glyphs().get(gid).is_some() {
        return true;
    }
    if font.outline_glyphs().get(gid).is_none() && !font.bitmap_strikes().is_empty() {
        return true;
    }
    false
}

/// Pure-Rust `skrifa` outline extractor + 4x4 supersampled non-zero winding scanline rasterizer.
/// Zero external rasterizer crate dependencies; feeds both GPU Glyph Atlas and CPU UI font previews.
pub fn rasterize_glyph_coverage(
    font_bytes: &[u8],
    face_index: u32,
    glyph_id: u32,
    font_size: f32,
) -> Option<RasterizedGlyph> {
    rasterize_glyph_coverage_ext(font_bytes, face_index, glyph_id, font_size, &[], 0.0, false)
}

/// Extended `skrifa` glyph rasterizer with variable font coordinates (`normalized_coords`),
/// horizontal subpixel offset (`subpixel_x`), and smooth hinting for small text sizes (`<= 24px`).
pub fn rasterize_glyph_coverage_ext(
    font_bytes: &[u8],
    face_index: u32,
    glyph_id: u32,
    font_size: f32,
    normalized_coords: &[i16],
    subpixel_x: f32,
    hint: bool,
) -> Option<RasterizedGlyph> {
    use skrifa::instance::{LocationRef, NormalizedCoord, Size};
    use skrifa::outline::{DrawSettings, HintingInstance, HintingMode, OutlinePen};
    use skrifa::{FontRef, GlyphId, MetadataProvider};

    let font = FontRef::from_index(font_bytes, face_index).ok()?;
    let outlines = font.outline_glyphs();
    let outline = outlines.get(GlyphId::new(glyph_id))?;

    struct EdgePen {
        edges: Vec<(f32, f32, f32, f32)>,
        cur: (f32, f32),
        start: (f32, f32),
        has_start: bool,
        subpixel_x: f32,
        min_x: f32,
        min_y: f32,
        max_x: f32,
        max_y: f32,
    }
    impl EdgePen {
        fn new(subpixel_x: f32) -> Self {
            Self {
                edges: Vec::with_capacity(64),
                cur: (0.0, 0.0),
                start: (0.0, 0.0),
                has_start: false,
                subpixel_x,
                min_x: f32::INFINITY,
                min_y: f32::INFINITY,
                max_x: f32::NEG_INFINITY,
                max_y: f32::NEG_INFINITY,
            }
        }
        fn include(&mut self, x: f32, y: f32) {
            self.min_x = self.min_x.min(x);
            self.min_y = self.min_y.min(y);
            self.max_x = self.max_x.max(x);
            self.max_y = self.max_y.max(y);
        }
        fn push_seg(&mut self, x0: f32, y0: f32, x1: f32, y1: f32) {
            self.include(x0, y0);
            self.include(x1, y1);
            if (y1 - y0).abs() > 1e-6 {
                self.edges.push((x0, y0, x1, y1));
            }
        }
    }
    impl OutlinePen for EdgePen {
        fn move_to(&mut self, x: f32, y: f32) {
            let x = x + self.subpixel_x;
            let y = -y; // skrifa Y-up -> screen Y-down
            self.cur = (x, y);
            self.start = (x, y);
            self.has_start = true;
            self.include(x, y);
        }
        fn line_to(&mut self, x: f32, y: f32) {
            let x = x + self.subpixel_x;
            let y = -y;
            let (x0, y0) = self.cur;
            self.push_seg(x0, y0, x, y);
            self.cur = (x, y);
        }
        fn quad_to(&mut self, cx0: f32, cy0: f32, x: f32, y: f32) {
            let cx0 = cx0 + self.subpixel_x;
            let x = x + self.subpixel_x;
            let cy0 = -cy0;
            let y = -y;
            let (x0, y0) = self.cur;
            let dist = ((cx0 - x0).hypot(cy0 - y0) + (x - cx0).hypot(y - cy0)).max(1.0);
            let steps = (dist * 0.75).ceil().clamp(2.0, 16.0) as usize;
            let mut px = x0;
            let mut py = y0;
            for i in 1..=steps {
                let t = i as f32 / steps as f32;
                let mt = 1.0 - t;
                let nx = mt * mt * x0 + 2.0 * mt * t * cx0 + t * t * x;
                let ny = mt * mt * y0 + 2.0 * mt * t * cy0 + t * t * y;
                self.push_seg(px, py, nx, ny);
                px = nx;
                py = ny;
            }
            self.cur = (x, y);
        }
        fn curve_to(&mut self, cx0: f32, cy0: f32, cx1: f32, cy1: f32, x: f32, y: f32) {
            let cx0 = cx0 + self.subpixel_x;
            let cx1 = cx1 + self.subpixel_x;
            let x = x + self.subpixel_x;
            let cy0 = -cy0;
            let cy1 = -cy1;
            let y = -y;
            let (x0, y0) = self.cur;
            let dist = ((cx0 - x0).hypot(cy0 - y0)
                + (cx1 - cx0).hypot(cy1 - cy0)
                + (x - cx1).hypot(y - cy1))
            .max(1.0);
            let steps = (dist * 0.75).ceil().clamp(3.0, 20.0) as usize;
            let mut px = x0;
            let mut py = y0;
            for i in 1..=steps {
                let t = i as f32 / steps as f32;
                let mt = 1.0 - t;
                let nx = mt * mt * mt * x0
                    + 3.0 * mt * mt * t * cx0
                    + 3.0 * mt * t * t * cx1
                    + t * t * t * x;
                let ny = mt * mt * mt * y0
                    + 3.0 * mt * mt * t * cy0
                    + 3.0 * mt * t * t * cy1
                    + t * t * t * y;
                self.push_seg(px, py, nx, ny);
                px = nx;
                py = ny;
            }
            self.cur = (x, y);
        }
        fn close(&mut self) {
            if self.has_start {
                let (x0, y0) = self.cur;
                let (x1, y1) = self.start;
                self.push_seg(x0, y0, x1, y1);
                self.cur = self.start;
                self.has_start = false;
            }
        }
    }

    let coords_buf: Vec<NormalizedCoord> = normalized_coords
        .iter()
        .map(|&c| NormalizedCoord::from_bits(c))
        .collect();
    let location = if coords_buf.is_empty() {
        LocationRef::default()
    } else {
        LocationRef::new(&coords_buf)
    };
    let eff_size = Size::new(font_size.max(1.0));
    let mut pen = EdgePen::new(subpixel_x);
    if hint && font_size <= 24.0 {
        if let Ok(hint_inst) = HintingInstance::new(
            &outlines,
            eff_size,
            location,
            HintingMode::Smooth {
                lcd_subpixel: None,
                preserve_linear_metrics: true,
            },
        ) {
            outline.draw(DrawSettings::hinted(&hint_inst, false), &mut pen).ok()?;
        } else {
            outline.draw(DrawSettings::unhinted(eff_size, location), &mut pen).ok()?;
        }
    } else {
        outline.draw(DrawSettings::unhinted(eff_size, location), &mut pen).ok()?;
    }
    if pen.edges.is_empty() || !pen.min_x.is_finite() {
        return None;
    }

    let x0 = pen.min_x.floor() as i32 - 1;
    let y0 = pen.min_y.floor() as i32 - 1;
    let x1 = pen.max_x.ceil() as i32 + 1;
    let y1 = pen.max_y.ceil() as i32 + 1;
    let w = (x1 - x0).max(0) as u32;
    let h = (y1 - y0).max(0) as u32;
    if w == 0 || h == 0 || w > 512 || h > 512 {
        return None;
    }

    let mut coverage = vec![0u8; (w as usize) * (h as usize)];
    const SUB_Y: usize = 4;
    let mut xs: Vec<(f32, i32)> = Vec::with_capacity(32);
    let mut row_accum = vec![0.0_f32; w as usize];

    for py in 0..h {
        row_accum.fill(0.0);
        for sy in 0..SUB_Y {
            let sample_y = (y0 as f32) + (py as f32) + (sy as f32 + 0.5) / (SUB_Y as f32);
            xs.clear();
            for &(ax, ay, bx, by) in &pen.edges {
                let (lo_y, hi_y, dir) = if ay < by {
                    (ay, by, 1i32)
                } else {
                    (by, ay, -1i32)
                };
                if sample_y >= lo_y && sample_y < hi_y {
                    let t = (sample_y - ay) / (by - ay);
                    let ix = ax + t * (bx - ax);
                    xs.push((ix, dir));
                }
            }
            if xs.is_empty() {
                continue;
            }
            xs.sort_by(|a, b| a.0.total_cmp(&b.0));
            let mut winding = 0i32;
            let mut span_start = 0.0_f32;
            for &(ix, dir) in &xs {
                let prev_w = winding;
                winding += dir;
                if prev_w == 0 && winding != 0 {
                    span_start = ix - x0 as f32;
                } else if prev_w != 0 && winding == 0 {
                    let span_end = ix - x0 as f32;
                    let c0 = (span_start.floor() as i32).clamp(0, w as i32) as usize;
                    let c1 = (span_end.ceil() as i32).clamp(0, w as i32) as usize;
                    for (px, cell) in row_accum.iter_mut().enumerate().take(c1).skip(c0) {
                        let lo = span_start.max(px as f32);
                        let hi = span_end.min((px + 1) as f32);
                        if hi > lo {
                            *cell += (hi - lo) / (SUB_Y as f32);
                        }
                    }
                }
            }
        }
        let row_off = (py as usize) * (w as usize);
        for px in 0..(w as usize) {
            coverage[row_off + px] = (row_accum[px].clamp(0.0, 1.0) * 255.0).round() as u8;
        }
    }

    Some(RasterizedGlyph {
        width: w,
        height: h,
        offset_x: x0,
        offset_y: y0,
        coverage,
    })
}

/// A run of glyphs sharing the same font face for GPU rendering.
#[derive(Debug, Clone)]
pub struct GpuGlyphRun {
    pub font_bytes: Arc<Vec<u8>>,
    pub face_index: u32,
    pub font_size: f32,
    /// Normalized variation axis coordinates (e.g. variable font `wght` axis) for Vello GPU rendering.
    pub normalized_coords: Vec<i16>,
    /// Positive pixel ascent above baseline for this face at `font_size`.
    pub ascent: f32,
    /// Positive pixel descent below baseline for this face at `font_size`.
    pub descent: f32,
    pub glyphs: Vec<GpuGlyph>,
}

/// Metrics for a single shaped text line.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TextLineMetrics {
    pub width: f32,
    pub height: f32,
    pub line_top: f32,
}

/// Overall metrics for a shaped text block.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct TextLayoutMetrics {
    pub width: f32,
    pub height: f32,
    pub lines: Vec<TextLineMetrics>,
    pub line_texts: Vec<String>,
}

/// Style specification for text measurement, hit-testing, and rasterization.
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

/// Isolated per-session font & shaping registry powered by Linebender `parley` (`fontique` + `harfrust` + `skrifa`).
/// Contains zero global `OnceLock` state and shares the exact `FontData` stack with `vello`.
type FontBlobCache = HashMap<(u64, u32), (Arc<Vec<u8>>, FontVerticalMetrics)>;

pub struct FontRegistry {
    pub font_cx: FontContext,
    pub layout_cx: LayoutContext<[u8; 4]>,
    font_blob_cache: FontBlobCache,
    font_blob_cache_order: VecDeque<(u64, u32)>,
    loaded_font_hashes: HashSet<u64>,
    shape_cache: HashMap<u64, (TextLayoutMetrics, Vec<GpuGlyphRun>)>,
    shape_cache_order: VecDeque<u64>,
    pub(crate) text_doc_meta_cache: HashMap<u64, (f32, f64, f64)>,
    pub(crate) text_doc_layout_cache: HashMap<u64, Arc<super::layout::CachedTextDocLayout>>,
    pub(crate) doc_bounds_cache: HashMap<u64, (f32, f32)>,
    cached_system_families: Option<Vec<String>>,
    registered_font_count: usize,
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

fn fast_bytes_hash(bytes: &[u8]) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    let len = bytes.len();
    len.hash(&mut h);
    if len <= 1024 {
        bytes.hash(&mut h);
    } else {
        bytes[..256].hash(&mut h);
        let mid = len / 2;
        bytes[mid - 128..mid + 128].hash(&mut h);
        bytes[len - 256..].hash(&mut h);
    }
    h.finish()
}

impl Default for FontRegistry {
    fn default() -> Self {
        Self::new()
    }
}

impl FontRegistry {
    pub fn new() -> Self {
        let mut font_cx = FontContext::new();
        #[cfg(target_os = "android")]
        Self::register_font_dirs(
            &mut font_cx,
            &["/system/fonts", "/product/fonts", "/data/fonts"],
        );
        #[cfg(target_os = "ios")]
        Self::register_font_dirs(
            &mut font_cx,
            &["/System/Library/Fonts", "/System/Library/Fonts/Core"],
        );
        #[cfg(target_os = "linux")]
        Self::register_font_dirs(
            &mut font_cx,
            &["/usr/share/fonts/truetype/dejavu", "/usr/share/fonts/truetype/liberation", "/usr/share/fonts/TTF"],
        );
        let bundled_families = font_cx
            .collection
            .register_fonts(Blob::new(Arc::new(BUNDLED_FALLBACK_FONT.to_vec())), None);
        let fallback_ids: Vec<_> = bundled_families.into_iter().map(|(id, _)| id).collect();
        if !fallback_ids.is_empty() {
            for generic in [
                GenericFamily::SansSerif,
                GenericFamily::Serif,
                GenericFamily::Monospace,
                GenericFamily::Cursive,
                GenericFamily::Fantasy,
                GenericFamily::SystemUi,
            ] {
                font_cx
                    .collection
                    .append_generic_families(generic, fallback_ids.iter().copied());
            }
        }
        Self {
            font_cx,
            layout_cx: LayoutContext::new(),
            font_blob_cache: HashMap::new(),
            font_blob_cache_order: VecDeque::new(),
            loaded_font_hashes: HashSet::new(),
            shape_cache: HashMap::new(),
            shape_cache_order: VecDeque::new(),
            text_doc_meta_cache: HashMap::new(),
            text_doc_layout_cache: HashMap::new(),
            doc_bounds_cache: HashMap::new(),
            cached_system_families: None,
            registered_font_count: 1,
        }
    }

    #[cfg(any(target_os = "android", target_os = "ios", target_os = "linux"))]
    fn register_font_dirs(font_cx: &mut FontContext, dirs: &[&str]) {
        for dir in dirs {
            let Ok(entries) = std::fs::read_dir(dir) else {
                continue;
            };
            for entry in entries.flatten() {
                let path = entry.path();
                let ext = path
                    .extension()
                    .and_then(|e| e.to_str())
                    .map(|e| e.to_ascii_lowercase());
                if matches!(ext.as_deref(), Some("ttf" | "otf" | "ttc" | "otc")) {
                    if let Ok(bytes) = std::fs::read(&path) {
                        font_cx
                            .collection
                            .register_fonts(Blob::new(Arc::new(bytes)), None);
                    }
                }
            }
        }
    }

    pub fn clear_caches(&mut self) {
        self.shape_cache.clear();
        self.shape_cache_order.clear();
        self.text_doc_meta_cache.clear();
        self.text_doc_layout_cache.clear();
        self.doc_bounds_cache.clear();
        self.font_blob_cache.clear();
        self.font_blob_cache_order.clear();
    }

    /// Loads custom `.ttf`/`.otf` bytes into `FontContext` idempotently (deduplicated by hash).
    pub fn load_font_bytes(&mut self, bytes: &[u8]) {
        if bytes.is_empty() {
            return;
        }
        if !self.loaded_font_hashes.insert(fast_bytes_hash(bytes)) {
            return;
        }
        self.font_cx
            .collection
            .register_fonts(Blob::new(Arc::new(bytes.to_vec())), None);
        self.registered_font_count += 1;
        self.cached_system_families = None;
        self.shape_cache.clear();
        self.shape_cache_order.clear();
        self.text_doc_meta_cache.clear();
        self.text_doc_layout_cache.clear();
        self.doc_bounds_cache.clear();
    }

    fn build_layout(
        &mut self,
        spec: &TextStyleSpec<'_>,
        letter_spacing: f32,
        align_override_width: Option<f32>,
    ) -> Layout<[u8; 4]> {
        let fs = spec.font_size.max(1.0);
        let lh_mult = spec.line_height.clamp(MIN_LINE_HEIGHT, MAX_LINE_HEIGHT);
        let trimmed = spec.font_family.trim();

        let family: FontFamily<'_> = if trimmed.is_empty()
            || trimmed.eq_ignore_ascii_case("Default")
            || trimmed.eq_ignore_ascii_case("sans-serif")
        {
            FontFamily::Single(FontFamilyName::Generic(GenericFamily::SansSerif))
        } else if trimmed.eq_ignore_ascii_case("serif") {
            FontFamily::Single(FontFamilyName::Generic(GenericFamily::Serif))
        } else if trimmed.eq_ignore_ascii_case("monospace") {
            FontFamily::Single(FontFamilyName::Generic(GenericFamily::Monospace))
        } else if trimmed.eq_ignore_ascii_case("cursive") {
            FontFamily::Single(FontFamilyName::Generic(GenericFamily::Cursive))
        } else if trimmed.eq_ignore_ascii_case("fantasy") {
            FontFamily::Single(FontFamilyName::Generic(GenericFamily::Fantasy))
        } else {
            FontFamily::List(Cow::Owned(vec![
                FontFamilyName::Named(Cow::Borrowed(trimmed)),
                FontFamilyName::Generic(GenericFamily::SansSerif),
            ]))
        };

        let mut builder = self
            .layout_cx
            .ranged_builder(&mut self.font_cx, spec.text, 1.0, false);
        builder.push_default(StyleProperty::FontFamily(family));
        builder.push_default(StyleProperty::FontSize(fs));
        builder.push_default(StyleProperty::FontWeight(FontWeight::new(
            spec.font_weight.clamp(100, 900) as f32,
        )));
        builder.push_default(StyleProperty::FontStyle(if spec.italic {
            FontStyle::Italic
        } else {
            FontStyle::Normal
        }));
        builder.push_default(StyleProperty::LineHeight(LineHeight::FontSizeRelative(
            lh_mult,
        )));
        if letter_spacing.abs() > 0.01 {
            builder.push_default(StyleProperty::LetterSpacing(letter_spacing));
        }
        builder.push_default(StyleProperty::Brush(spec.color_rgba));

        let mut layout = builder.build(spec.text);
        let alignment = match spec.align {
            TextAlign::Left => Alignment::Left,
            TextAlign::Center => Alignment::Center,
            TextAlign::Right => Alignment::Right,
            TextAlign::Justify => Alignment::Justify,
        };
        layout.set_alignment(alignment, AlignmentOptions::default());
        layout.break_all_lines(align_override_width.or(spec.wrap_width));
        layout
    }

    fn collect_metrics(layout: &Layout<[u8; 4]>, text: &str, fallback_lh: f32) -> TextLayoutMetrics {
        let mut lines = Vec::new();
        let mut line_texts = Vec::new();
        let mut max_w = 0.0_f32;
        let mut max_h = 0.0_f32;
        let mut cur_top = 0.0_f32;
        for line in layout.lines() {
            let m = line.metrics();
            let line_top = cur_top;
            let lh = m.line_height.max(fallback_lh * 0.5);
            cur_top += lh;
            max_w = max_w.max(m.advance);
            max_h = max_h.max(line_top + lh);
            lines.push(TextLineMetrics {
                width: m.advance,
                height: lh,
                line_top,
            });
            let range = line.text_range();
            let slice = text
                .get(range.start..range.end)
                .unwrap_or("")
                .trim_end_matches(['\r', '\n']);
            line_texts.push(slice.to_string());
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

    pub fn measure_text(&mut self, spec: &TextStyleSpec<'_>) -> TextLayoutMetrics {
        self.shape_for_gpu_with_spacing(spec, 0.0).0
    }

    pub fn system_font_families(&mut self) -> &[String] {
        if self.cached_system_families.is_none() {
            let mut set = BTreeMap::<String, String>::new();
            for fam in self.font_cx.collection.family_names() {
                if !fam.trim().is_empty() && !fam.starts_with('.') {
                    set.entry(fam.to_ascii_lowercase())
                        .or_insert_with(|| fam.to_string());
                }
            }
            self.cached_system_families = Some(set.into_values().collect());
        }
        self.cached_system_families.as_deref().unwrap_or(&[])
    }

    /// Returns sorted unique font weights (`100..=900`) available in the font database for `family`.
    pub fn available_weights(&mut self, family: &str) -> Vec<u16> {
        let trimmed = family.trim();
        if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("Default") {
            return vec![300, 400, 500, 600, 700, 800, 900];
        }
        let mut weights: Vec<u16> = Vec::new();
        if let Some(info) = self
            .font_cx
            .collection
            .family_id(trimmed)
            .and_then(|id| self.font_cx.collection.family(id))
        {
            for f in info.fonts() {
                let mut added_var = false;
                if let Some(blob) = f.load(Some(&mut self.font_cx.source_cache)) {
                    if let Ok(fref) = skrifa::FontRef::from_index(blob.data(), f.index()) {
                        use skrifa::MetadataProvider;
                        if let Some(axis) = fref.axes().get_by_tag(skrifa::Tag::new(b"wght")) {
                            let lo = ((axis.min_value().round() as i32 + 50) / 100 * 100).clamp(100, 900) as u16;
                            let hi = ((axis.max_value().round() as i32 + 50) / 100 * 100).clamp(100, 900) as u16;
                            let mut w = lo;
                            while w <= hi {
                                weights.push(w);
                                w += 100;
                            }
                            added_var = true;
                        }
                    }
                }
                if !added_var {
                    let w = f.weight().value().round() as u16;
                    weights.push(((w + 50) / 100 * 100).clamp(100, 900));
                }
            }
        }
        weights.sort_unstable();
        weights.dedup();
        if weights.is_empty() {
            vec![400, 700]
        } else {
            weights
        }
    }

    pub fn load_font_family_bytes(&mut self, family: &str, bold: bool, italic: bool) -> Option<Vec<u8>> {
        let mut query = self.font_cx.collection.query(&mut self.font_cx.source_cache);
        query.set_families([QueryFamily::from(family)]);
        let attrs = Attributes::new(
            parley::fontique::FontWidth::NORMAL,
            if italic {
                parley::fontique::FontStyle::Italic
            } else {
                parley::fontique::FontStyle::Normal
            },
            if bold {
                parley::fontique::FontWeight::BOLD
            } else {
                parley::fontique::FontWeight::NORMAL
            },
        );
        query.set_attributes(attrs);
        let mut found: Option<Vec<u8>> = None;
        query.matches_with(|font| {
            found = Some(font.blob.as_ref().to_vec());
            parley::fontique::QueryStatus::Stop
        });
        found
    }

    /// Bundles system font files referenced by `TextDoc` nodes into `pkg.assets` and `pkg.scene.fonts`
    /// so `.rona` packages remain portable across OSes (Windows <-> Android).
    pub fn bundle_used_fonts(&mut self, pkg: &mut Package) {
        fn push_face(out: &mut Vec<(String, bool, bool)>, fam: &str, bold: bool, italic: bool) {
            let fam = fam.trim();
            if !fam.is_empty()
                && !fam.eq_ignore_ascii_case("Default")
                && !out
                    .iter()
                    .any(|(f, b, i)| f == fam && *b == bold && *i == italic)
            {
                out.push((fam.to_string(), bold, italic));
            }
        }
        fn collect_faces(node: &Node, out: &mut Vec<(String, bool, bool)>) {
            if let Content::Text(doc) = &node.content {
                let base_fam = doc.font_family.trim();
                push_face(out, base_fam, doc.font_weight >= 600, doc.italic);
                for sp in &doc.spans {
                    let fam = sp.font_family.as_deref().unwrap_or(base_fam);
                    let bold = sp.font_weight.unwrap_or(doc.font_weight) >= 600;
                    let italic = sp.italic || doc.italic;
                    push_face(out, fam, bold, italic);
                }
            }
            for child in &node.children {
                collect_faces(child, out);
            }
        }

        let mut faces = Vec::new();
        collect_faces(&pkg.scene.root, &mut faces);
        for (fam, bold, italic) in faces {
            let slug: String = fam
                .chars()
                .map(|c| {
                    if c.is_ascii_alphanumeric() {
                        c.to_ascii_lowercase()
                    } else {
                        '_'
                    }
                })
                .collect();
            let suffix = match (bold, italic) {
                (false, false) => "",
                (true, false) => "_bold",
                (false, true) => "_italic",
                (true, true) => "_bold_italic",
            };
            let rel_path = format!("fonts/{slug}{suffix}.ttf");
            let weight = if bold { 700 } else { 400 };
            if pkg.assets.contains_key(&rel_path) {
                continue;
            }
            if let Some(bytes) = self.load_font_family_bytes(&fam, bold, italic) {
                pkg.assets.insert(rel_path.clone(), bytes);
                if let Some(existing) = pkg.scene.fonts.iter_mut().find(|f| {
                    f.family == fam && (f.weight >= 600) == bold && f.italic == italic
                }) {
                    if existing.rel_path.is_empty() {
                        existing.rel_path = rel_path;
                    }
                } else {
                    pkg.scene.fonts.push(rona_core::FontSpec {
                        family: fam,
                        rel_path,
                        weight,
                        italic,
                    });
                }
            }
        }
    }

    pub fn shape_for_gpu(&mut self, spec: &TextStyleSpec<'_>) -> (TextLayoutMetrics, Vec<GpuGlyphRun>) {
        self.shape_for_gpu_with_spacing(spec, 0.0)
    }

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

    fn cached_font_bytes_and_metrics(
        &mut self,
        blob_id: u64,
        data: &[u8],
        face_index: u32,
    ) -> (Arc<Vec<u8>>, FontVerticalMetrics) {
        let key = (blob_id, face_index);
        if let Some(cached) = self.font_blob_cache.get(&key) {
            return (Arc::clone(&cached.0), cached.1);
        }
        let vm = parse_sfnt_vertical_metrics(data, face_index);
        let bytes = Arc::new(data.to_vec());
        if self.font_blob_cache.len() >= FONT_BLOB_CACHE_CAP {
            if let Some(old_k) = self.font_blob_cache_order.pop_front() {
                self.font_blob_cache.remove(&old_k);
            }
        }
        self.font_blob_cache_order.push_back(key);
        self.font_blob_cache.insert(key, (Arc::clone(&bytes), vm));
        (bytes, vm)
    }

    fn shape_for_gpu_uncached(
        &mut self,
        spec: &TextStyleSpec<'_>,
        letter_spacing: f32,
    ) -> (TextLayoutMetrics, Vec<GpuGlyphRun>) {
        let fallback_lh =
            spec.font_size.max(1.0) * spec.line_height.clamp(MIN_LINE_HEIGHT, MAX_LINE_HEIGHT);
        let mut layout = self.build_layout(spec, letter_spacing, None);
        let mut metrics = Self::collect_metrics(&layout, spec.text, fallback_lh);

        if spec.wrap_width.is_none() && spec.align != TextAlign::Left && metrics.width > 1.0 {
            layout = self.build_layout(spec, letter_spacing, Some(metrics.width.ceil()));
            metrics = Self::collect_metrics(&layout, spec.text, fallback_lh);
        }

        let mut runs: Vec<GpuGlyphRun> = Vec::new();
        for line in layout.lines() {
            for item in line.items() {
                let PositionedLayoutItem::GlyphRun(glyph_run) = item else {
                    continue;
                };
                let run = glyph_run.run();
                let font_data = run.font();
                let face_index = font_data.index;
                let font_size = run.font_size();
                let normalized_coords: Vec<i16> = run.normalized_coords().iter().map(|c| c.to_bits()).collect();
                let (font_bytes, v_metrics) = self.cached_font_bytes_and_metrics(
                    font_data.data.id(),
                    font_data.data.as_ref(),
                    face_index,
                );
                let mut glyphs = Vec::new();
                for g in glyph_run.positioned_glyphs() {
                    glyphs.push(GpuGlyph {
                        id: g.id,
                        x: g.x,
                        y: g.y,
                    });
                }
                if glyphs.is_empty() {
                    continue;
                }
                if let Some(last) = runs.last_mut() {
                    if Arc::ptr_eq(&last.font_bytes, &font_bytes)
                        && last.face_index == face_index
                        && (last.font_size - font_size).abs() < 0.01
                        && last.normalized_coords == normalized_coords
                    {
                        last.glyphs.extend(glyphs);
                        continue;
                    }
                }
                runs.push(GpuGlyphRun {
                    font_bytes,
                    face_index,
                    font_size,
                    normalized_coords,
                    ascent: v_metrics.ascent_ratio * font_size,
                    descent: v_metrics.descent_ratio * font_size,
                    glyphs,
                });
            }
        }
        (metrics, runs)
    }

    pub fn hit_test(&mut self, spec: &TextStyleSpec<'_>, x: f32, y: f32) -> Option<usize> {
        let layout = self.build_layout(spec, 0.0, None);
        Some(Cursor::from_point(&layout, x, y).index())
    }

    pub fn render_text_rgba(
        &mut self,
        spec: &TextStyleSpec<'_>,
        pad_x: f32,
        pad_y: f32,
    ) -> (u32, u32, Vec<u8>, TextLayoutMetrics) {
        let fallback_lh =
            spec.font_size.max(1.0) * spec.line_height.clamp(MIN_LINE_HEIGHT, MAX_LINE_HEIGHT);
        let (metrics, runs) = self.shape_for_gpu_with_spacing(spec, 0.0);
        let content_w = metrics.width.max(1.0);
        let content_h = metrics.height.max(fallback_lh);
        let out_w = (content_w + pad_x * 2.0).ceil().max(1.0) as u32;
        let out_h = (content_h + pad_y * 2.0).ceil().max(1.0) as u32;

        let mut rgba = vec![0u8; (out_w as usize) * (out_h as usize) * 4];
        let [cr, cg, cb, ca] = spec.color_rgba;
        let base_a = ca as f32 / 255.0;
        let ox = pad_x.round() as i32;
        let oy = pad_y.round() as i32;

        for run in &runs {
            for g in &run.glyphs {
                let Some(bm) = rasterize_glyph_coverage_ext(
                    &run.font_bytes,
                    run.face_index,
                    g.id,
                    run.font_size,
                    &run.normalized_coords,
                    0.0,
                    run.font_size <= 24.0,
                )
                else {
                    continue;
                };
                let gx0 = ox + g.x.round() as i32 + bm.offset_x;
                let gy0 = oy + g.y.round() as i32 + bm.offset_y;
                for dy in 0..bm.height as i32 {
                    let py = gy0 + dy;
                    if py < 0 || py >= out_h as i32 {
                        continue;
                    }
                    for dx in 0..bm.width as i32 {
                        let px = gx0 + dx;
                        if px < 0 || px >= out_w as i32 {
                            continue;
                        }
                        let cov = bm.coverage[(dy as usize) * (bm.width as usize) + (dx as usize)];
                        if cov == 0 {
                            continue;
                        }
                        let a = (cov as f32 / 255.0) * base_a;
                        if a <= 0.002 {
                            continue;
                        }
                        let idx = ((py as usize) * (out_w as usize) + (px as usize)) * 4;
                        let da = rgba[idx + 3] as f32 / 255.0;
                        let inv_a = 1.0 - a;
                        let out_a = a + da * inv_a;
                        if out_a > 1e-5 {
                            let da_inv = da * inv_a;
                            rgba[idx] =
                                (((cr as f32) * a + rgba[idx] as f32 * da_inv) / out_a).round() as u8;
                            rgba[idx + 1] =
                                (((cg as f32) * a + rgba[idx + 1] as f32 * da_inv) / out_a).round() as u8;
                            rgba[idx + 2] =
                                (((cb as f32) * a + rgba[idx + 2] as f32 * da_inv) / out_a).round() as u8;
                            rgba[idx + 3] = (out_a * 255.0).round() as u8;
                        }
                    }
                }
            }
        }

        (out_w, out_h, rgba, metrics)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn measure_and_rasterize_text_works() {
        let mut reg = FontRegistry::new();
        let spec = TextStyleSpec {
            text: "Rona Studio\nLine 2",
            font_family: "Default",
            font_size: 32.0,
            line_height: 1.25,
            font_weight: 700,
            italic: false,
            align: TextAlign::Center,
            wrap_width: Some(320.0),
            color_rgba: [255, 255, 255, 255],
        };
        let (w, h, rgba, metrics) = reg.render_text_rgba(&spec, 8.0, 4.0);
        assert!(w > 16 && h > 16);
        assert_eq!(rgba.len(), (w * h * 4) as usize);
        assert!(metrics.lines.len() >= 2);
        assert!(rgba.as_chunks::<4>().0.iter().any(|px| px[3] > 10));
    }

    #[test]
    fn shape_for_gpu_switches_font_families() {
        let mut reg = FontRegistry::new();
        let s1 = TextStyleSpec {
            text: "Hello World",
            font_family: "sans-serif",
            font_size: 36.0,
            line_height: 1.2,
            font_weight: 400,
            italic: false,
            align: TextAlign::Left,
            wrap_width: None,
            color_rgba: [255, 255, 255, 255],
        };
        let s2 = TextStyleSpec {
            font_family: "monospace",
            ..s1.clone()
        };
        let (m1, r1) = reg.shape_for_gpu(&s1);
        let (m2, r2) = reg.shape_for_gpu(&s2);
        assert!(!r1.is_empty() && !r2.is_empty());
        assert!(m1.width > 10.0 && m2.width > 10.0);
    }

    #[test]
    fn font_bytes_are_registered_once_and_shaping_is_cached() {
        let mut reg = FontRegistry::new();
        let spec = TextStyleSpec {
            text: "Cache Test",
            font_family: "Default",
            font_size: 28.0,
            line_height: 1.2,
            font_weight: 400,
            italic: false,
            align: TextAlign::Left,
            wrap_width: None,
            color_rgba: [255, 255, 255, 255],
        };
        let (m1, r1) = reg.shape_for_gpu(&spec);
        let (m2, r2) = reg.shape_for_gpu(&spec);
        assert_eq!(m1.width, m2.width);
        assert_eq!(r1.len(), r2.len());
        if let Some(first_run) = r1.first() {
            let before = reg.registered_font_count;
            reg.load_font_bytes(&first_run.font_bytes);
            let once = reg.registered_font_count;
            assert_eq!(once, before + 1);
            reg.load_font_bytes(&first_run.font_bytes);
            assert_eq!(reg.registered_font_count, once);
        }
    }
}
