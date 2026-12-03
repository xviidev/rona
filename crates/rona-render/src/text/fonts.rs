/// Minimum/maximum `line_height` multiplier shared across GPU and SVG renderers.
pub const MIN_LINE_HEIGHT: f32 = 0.7;
pub const MAX_LINE_HEIGHT: f32 = 3.0;

/// Bundled open-source fallback font (DejaVu Sans) for deterministic text metrics across OSes & CI.
pub const BUNDLED_FALLBACK_FONT: &[u8] = include_bytes!("../../assets/fonts/DejaVuSans.ttf");

use cosmic_text::{
    Align, Attrs, Buffer, Color, Family, FontSystem, Metrics, Shaping, Style, SwashCache, Weight,
    Wrap,
};
use rona_core::{Rona, RonaPackage, TextAlign};
use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::sync::Arc;

/// A shaped glyph positioned for GPU rendering (`vello`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GpuGlyph {
    pub id: u32,
    pub x: f32,
    pub y: f32,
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

    // Prefer OS/2 typographic metrics (sTypoAscender / sTypoDescender) because winAscent/winDescent
    // often include oversized diacritic headroom that breaks tight PerLine backgrounds.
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

/// A run of glyphs sharing the same font face for GPU rendering.
#[derive(Debug, Clone)]
pub struct GpuGlyphRun {
    pub font_bytes: Arc<Vec<u8>>,
    pub face_index: u32,
    pub font_size: f32,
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

/// Isolated per-session font & shaping registry (`cosmic-text`).
/// Contains zero global `OnceLock` state.
pub struct FontRegistry {
    pub font_system: FontSystem,
    pub swash_cache: SwashCache,
    font_blob_cache: HashMap<cosmic_text::fontdb::ID, (Arc<Vec<u8>>, u32, FontVerticalMetrics)>,
    font_blob_cache_order: VecDeque<cosmic_text::fontdb::ID>,
    loaded_font_hashes: HashSet<u64>,
    font_family_index: HashMap<String, Vec<(u16, bool)>>,
    shape_cache: HashMap<u64, (TextLayoutMetrics, Vec<GpuGlyphRun>)>,
    shape_cache_order: VecDeque<u64>,
    pub(crate) text_doc_meta_cache: HashMap<u64, (f32, f64, f64)>,
    cached_system_families: Option<Vec<String>>,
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

impl Default for FontRegistry {
    fn default() -> Self {
        Self::new()
    }
}

impl FontRegistry {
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
            text_doc_meta_cache: HashMap::new(),
            cached_system_families: None,
        }
    }

    pub fn clear_caches(&mut self) {
        self.shape_cache.clear();
        self.shape_cache_order.clear();
        self.text_doc_meta_cache.clear();
        self.font_blob_cache.clear();
        self.font_blob_cache_order.clear();
    }

    /// Loads custom `.ttf`/`.otf` bytes into `FontSystem` idempotently (deduplicated by hash).
    pub fn load_font_bytes(&mut self, bytes: &[u8]) {
        use std::hash::{Hash, Hasher};
        if bytes.is_empty() {
            return;
        }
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
        if !self.loaded_font_hashes.insert(h.finish()) {
            return;
        }
        self.font_system.db_mut().load_font_data(bytes.to_vec());
        self.font_family_index = Self::build_font_family_index(&self.font_system);
        self.cached_system_families = None;
        self.shape_cache.clear();
        self.shape_cache_order.clear();
        self.text_doc_meta_cache.clear();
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
                    best.map(|(_, w)| w)
                        .unwrap_or(spec.font_weight.clamp(100, 900)),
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

    pub fn measure_text(&mut self, spec: &TextStyleSpec<'_>) -> TextLayoutMetrics {
        self.shape_for_gpu_with_spacing(spec, 0.0).0
    }

    pub fn system_font_families(&mut self) -> &[String] {
        if self.cached_system_families.is_none() {
            let mut set = BTreeMap::<String, String>::new();
            for face in self.font_system.db().faces() {
                if let Some((fam, _)) = face.families.first() {
                    if !fam.trim().is_empty() && !fam.starts_with('.') {
                        set.entry(fam.to_ascii_lowercase())
                            .or_insert_with(|| fam.clone());
                    }
                }
            }
            self.cached_system_families = Some(set.into_values().collect());
        }
        self.cached_system_families.as_deref().unwrap_or(&[])
    }

    /// Returns sorted unique font weights (`100..=900`) available in the font database for `family`.
    pub fn available_weights(&self, family: &str) -> Vec<u16> {
        let trimmed = family.trim();
        if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("Default") {
            return vec![300, 400, 500, 600, 700, 800, 900];
        }
        let mut weights: Vec<u16> = self
            .font_system
            .db()
            .faces()
            .filter(|face| {
                face.families
                    .iter()
                    .any(|(name, _)| name.eq_ignore_ascii_case(trimmed))
            })
            .map(|face| ((face.weight.0 + 50) / 100 * 100).clamp(100, 900))
            .collect();
        weights.sort_unstable();
        weights.dedup();
        if weights.is_empty() {
            vec![400, 700]
        } else {
            weights
        }
    }

    pub fn load_font_family_bytes(&self, family: &str, bold: bool, italic: bool) -> Option<Vec<u8>> {
        use cosmic_text::fontdb::{
            Family as DbFamily, Query as DbQuery, Style as DbStyle, Weight as DbWeight,
        };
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

    /// Bundles system font files referenced by `TextDoc` nodes into `pkg.assets` and `pkg.root.fonts`
    /// so `.rona` packages remain portable across OSes (Windows <-> Android).
    pub fn bundle_used_fonts(&self, pkg: &mut RonaPackage) {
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
        fn collect_faces(node: &Rona, out: &mut Vec<(String, bool, bool)>) {
            if let rona_core::RonaBody::Text(doc) = &node.body {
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
        collect_faces(&pkg.root, &mut faces);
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
                if let Some(existing) = pkg.root.fonts.iter_mut().find(|f| {
                    f.family == fam && (f.weight >= 600) == bold && f.italic == italic
                }) {
                    if existing.rel_path.is_empty() {
                        existing.rel_path = rel_path;
                    }
                } else {
                    pkg.root.fonts.push(rona_core::FontSpec {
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

    fn shape_for_gpu_uncached(
        &mut self,
        spec: &TextStyleSpec<'_>,
        letter_spacing: f32,
    ) -> (TextLayoutMetrics, Vec<GpuGlyphRun>) {
        let fallback_lh =
            spec.font_size.max(1.0) * spec.line_height.clamp(MIN_LINE_HEIGHT, MAX_LINE_HEIGHT);
        let mut buffer = self.build_buffer(spec);
        let mut metrics = Self::collect_metrics(&buffer, fallback_lh);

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
        let mut last_font: Option<(cosmic_text::fontdb::ID, Arc<Vec<u8>>, u32, FontVerticalMetrics)> = None;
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
                let (font_bytes, face_index, v_metrics) = if let Some((lid, ref lb, lidx, lvm)) = last_font {
                    if lid == font_id {
                        (Arc::clone(lb), lidx, lvm)
                    } else if let Some(cached) = self.font_blob_cache.get(&font_id) {
                        let entry = (Arc::clone(&cached.0), cached.1, cached.2);
                        if let Some(pos) = self
                            .font_blob_cache_order
                            .iter()
                            .position(|&id| id == font_id)
                        {
                            self.font_blob_cache_order.remove(pos);
                            self.font_blob_cache_order.push_back(font_id);
                        }
                        last_font = Some((font_id, Arc::clone(&entry.0), entry.1, entry.2));
                        entry
                    } else if let Some((bytes, idx, vm)) = self
                        .font_system
                        .db()
                        .with_face_data(font_id, |data, idx| {
                            let vm = parse_sfnt_vertical_metrics(data, idx);
                            (Arc::new(data.to_vec()), idx, vm)
                        })
                    {
                        if self.font_blob_cache.len() >= FONT_BLOB_CACHE_CAP {
                            if let Some(old_id) = self.font_blob_cache_order.pop_front() {
                                self.font_blob_cache.remove(&old_id);
                            }
                        }
                        self.font_blob_cache_order.push_back(font_id);
                        self.font_blob_cache
                            .insert(font_id, (Arc::clone(&bytes), idx, vm));
                        last_font = Some((font_id, Arc::clone(&bytes), idx, vm));
                        (bytes, idx, vm)
                    } else {
                        continue;
                    }
                } else if let Some(cached) = self.font_blob_cache.get(&font_id) {
                        let entry = (Arc::clone(&cached.0), cached.1, cached.2);
                        if let Some(pos) = self
                            .font_blob_cache_order
                            .iter()
                            .position(|&id| id == font_id)
                        {
                            self.font_blob_cache_order.remove(pos);
                            self.font_blob_cache_order.push_back(font_id);
                        }
                        entry
                    } else if let Some((bytes, idx, vm)) = self
                        .font_system
                        .db()
                        .with_face_data(font_id, |data, idx| {
                            let vm = parse_sfnt_vertical_metrics(data, idx);
                            (Arc::new(data.to_vec()), idx, vm)
                        })
                    {
                        if self.font_blob_cache.len() >= FONT_BLOB_CACHE_CAP {
                            if let Some(old_id) = self.font_blob_cache_order.pop_front() {
                                self.font_blob_cache.remove(&old_id);
                            }
                        }
                        self.font_blob_cache_order.push_back(font_id);
                        self.font_blob_cache
                            .insert(font_id, (Arc::clone(&bytes), idx, vm));
                        last_font = Some((font_id, Arc::clone(&bytes), idx, vm));
                        (bytes, idx, vm)
                    } else {
                        continue;
                    };
                if last_font.is_none() {
                    last_font = Some((font_id, Arc::clone(&font_bytes), face_index, v_metrics));
                }

                let ls_off = if apply_ls {
                    gi as f32 * letter_spacing
                } else {
                    0.0
                };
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
                    ascent: v_metrics.ascent_ratio * glyph.font_size,
                    descent: v_metrics.descent_ratio * glyph.font_size,
                    glyphs: vec![g],
                });
            }
        }
        (metrics, runs)
    }

    pub fn hit_test(&mut self, spec: &TextStyleSpec<'_>, x: f32, y: f32) -> Option<usize> {
        let buffer = self.build_buffer(spec);
        buffer.hit(x, y).map(|cursor| cursor.index)
    }

    pub fn render_text_rgba(
        &mut self,
        spec: &TextStyleSpec<'_>,
        pad_x: f32,
        pad_y: f32,
    ) -> (u32, u32, Vec<u8>, TextLayoutMetrics) {
        let fallback_lh =
            spec.font_size.max(1.0) * spec.line_height.clamp(MIN_LINE_HEIGHT, MAX_LINE_HEIGHT);
        let mut buffer = self.build_buffer(spec);
        let metrics = Self::collect_metrics(&buffer, fallback_lh);

        let content_w = metrics.width.max(1.0);
        let content_h = metrics.height.max(fallback_lh);
        let out_w = (content_w + pad_x * 2.0).ceil().max(1.0) as u32;
        let out_h = (content_h + pad_y * 2.0).ceil().max(1.0) as u32;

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
        let mut reg = FontRegistry::new();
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
        let (w, h, rgba, metrics) = reg.render_text_rgba(&spec, 8.0, 4.0);
        assert_eq!(metrics.lines.len(), 2);
        assert!(metrics.lines[1].width >= metrics.lines[0].width);
        assert!(w > 16 && h > 8);
        assert_eq!(rgba.len(), (w as usize) * (h as usize) * 4);
    }

    #[test]
    fn shape_for_gpu_switches_font_families() {
        let mut reg = FontRegistry::new();
        let families = reg.system_font_families().to_vec();
        if families.len() < 2 {
            return;
        }
        let fam_a = families[0].clone();
        let fam_b = families
            .iter()
            .find(|f| !f.eq_ignore_ascii_case(&fam_a))
            .cloned()
            .unwrap();
        let spec_a = TextStyleSpec {
            text: "Hello",
            font_family: &fam_a,
            font_size: 40.0,
            line_height: 1.2,
            font_weight: 400,
            italic: false,
            align: TextAlign::Left,
            wrap_width: None,
            color_rgba: [255, 255, 255, 255],
        };
        let spec_b = TextStyleSpec {
            font_family: &fam_b,
            ..spec_a
        };
        let (_, runs_a) = reg.shape_for_gpu(&spec_a);
        let (_, runs_b) = reg.shape_for_gpu(&spec_b);
        assert!(!runs_a.is_empty() && !runs_b.is_empty());
    }

    #[test]
    fn font_bytes_are_registered_once_and_shaping_is_cached() {
        let mut reg = FontRegistry::new();
        let bytes = reg
            .load_font_family_bytes("Arial", false, false)
            .or_else(|| reg.load_font_family_bytes("DejaVu Sans", false, false));
        if let Some(bytes) = bytes {
            let faces_before = reg.font_system.db().len();
            reg.load_font_bytes(&bytes);
            let faces_once = reg.font_system.db().len();
            reg.load_font_bytes(&bytes);
            reg.load_font_bytes(&bytes);
            assert_eq!(reg.font_system.db().len(), faces_once);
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
        let (m1, r1) = reg.shape_for_gpu(&spec);
        let (m2, r2) = reg.shape_for_gpu(&spec);
        assert_eq!(m1, m2);
        assert_eq!(r1.len(), r2.len());
        assert_eq!(reg.shape_cache.len(), 1);
        assert_eq!(reg.measure_text(&spec), m1);
    }
}
