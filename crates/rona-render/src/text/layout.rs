pub(crate) use super::draw::{draw_gpu_glyph_runs, draw_text_doc_into_scene, try_draw_text_doc_glyph_atlas};
use super::fonts::{FontRegistry, GpuGlyphRun, TextStyleSpec, MAX_LINE_HEIGHT, MIN_LINE_HEIGHT};
use rona_core::{
    Paint, ResolvedStroke, ResolvedTextBackground, ResolvedTextDoc, ResolvedTextSpan,
    TextAlign, TextDoc, TextOverflow, Vec2, VerticalAlign,
};

pub(crate) struct TextDocSegment {
    pub(super) span_idx: usize,
    pub(super) font_size: f32,
    pub(super) width: f64,
    pub(super) height: f64,
    pub(super) runs: Vec<GpuGlyphRun>,
}

pub(crate) struct TextDocLine {
    pub(super) segments: Vec<TextDocSegment>,
    pub(super) width: f64,
    pub(super) height: f64,
    pub(super) max_font_size: f32,
}

pub(crate) struct CachedTextDocLayout {
    pub(super) lines: Vec<TextDocLine>,
    pub(crate) max_line_w: f64,
    pub(crate) block_w: f64,
    pub(crate) block_h: f64,
    pub(crate) vis_top: f64,
    pub(crate) vis_bot: f64,
    pub(crate) line_inks: Vec<LineInkSpan>,
}

#[derive(Clone, Copy)]
pub(crate) struct LineInkSpan {
    pub(super) idx: usize,
    pub(super) top: f64,
    pub(super) bot: f64,
}

fn text_doc_layout_hash(doc: &ResolvedTextDoc) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    doc.font_family.hash(&mut h);
    doc.font_size.to_bits().hash(&mut h);
    doc.font_weight.hash(&mut h);
    doc.italic.hash(&mut h);
    (doc.align as u8).hash(&mut h);
    doc.line_height.to_bits().hash(&mut h);
    doc.letter_spacing.to_bits().hash(&mut h);
    doc.max_width.map(f32::to_bits).hash(&mut h);
    doc.max_height.map(f32::to_bits).hash(&mut h);
    (doc.overflow as u8).hash(&mut h);
    doc.text_reveal.to_bits().hash(&mut h);
    doc.spans.len().hash(&mut h);
    for s in &doc.spans {
        s.text.hash(&mut h);
        s.font_family.hash(&mut h);
        s.font_size.to_bits().hash(&mut h);
        s.font_weight.hash(&mut h);
        s.italic.hash(&mut h);
    }
    h.finish()
}

pub(crate) fn cached_text_doc_bounds(doc: &ResolvedTextDoc, fonts: &mut FontRegistry) -> (f64, f64) {
    let key = text_doc_layout_hash(doc);
    if let Some(&(_, bw, bh)) = fonts.text_doc_meta_cache.get(&key) {
        return (bw, bh);
    }
    let layout = layout_text_doc_lines(doc, fonts);
    (layout.block_w, layout.block_h)
}

pub(crate) fn layout_text_doc_lines(
    doc: &ResolvedTextDoc,
    fonts: &mut FontRegistry,
) -> std::sync::Arc<CachedTextDocLayout> {
    let key = text_doc_layout_hash(doc);
    if let Some(cached) = fonts.text_doc_layout_cache.get(&key) {
        return std::sync::Arc::clone(cached);
    }

    let max_w = doc.max_width.filter(|w| *w > 1.0).map(|w| w as f64);
    let max_h = doc.max_height.filter(|h| *h > 1.0).map(|h| h as f64);

    let (resolved_scale, layout) = if doc.overflow == TextOverflow::ShrinkToFit {
        let min_scale = 1.0 / doc.font_size.max(1.0);
        match (max_w, max_h) {
            (Some(limit_w), None) => {
                if let Some(&(cached_scale, _, _)) = fonts.text_doc_meta_cache.get(&key) {
                    (cached_scale, layout_text_doc_lines_scaled(doc, fonts, cached_scale, None, None))
                } else {
                    let mut rs = 1.0_f32;
                    let mut l = layout_text_doc_lines_scaled(doc, fonts, 1.0, None, None);
                    if l.max_line_w > limit_w {
                        let scale1 = ((limit_w / l.max_line_w) as f32).clamp(min_scale, 1.0);
                        rs = scale1;
                        l = layout_text_doc_lines_scaled(doc, fonts, scale1, None, None);
                        if l.max_line_w > limit_w * 1.005 && scale1 > min_scale {
                            let scale2 = (scale1 * (limit_w / l.max_line_w) as f32 * 0.995)
                                .clamp(min_scale, 1.0);
                            rs = scale2;
                            l = layout_text_doc_lines_scaled(doc, fonts, scale2, None, None);
                        }
                    }
                    (rs, l)
                }
            }
            (opt_w, Some(limit_h)) => {
                if let Some(&(cached_scale, _, _)) = fonts.text_doc_meta_cache.get(&key) {
                    (cached_scale, layout_text_doc_lines_scaled(doc, fonts, cached_scale, opt_w, None))
                } else {
                    let initial = layout_text_doc_lines_scaled(doc, fonts, 1.0, opt_w, None);
                    let fits = |l: &CachedTextDocLayout| {
                        l.block_h <= limit_h + 0.5
                            && opt_w.is_none_or(|lw| l.max_line_w <= lw + 0.5)
                    };
                    if fits(&initial) {
                        (1.0, initial)
                    } else {
                        let mut lo = min_scale;
                        let mut hi = 1.0_f32;
                        let mut best_scale = lo;
                        let mut best = layout_text_doc_lines_scaled(doc, fonts, lo, opt_w, None);
                        for _ in 0..7 {
                            let mid = (lo + hi) * 0.5;
                            let cand = layout_text_doc_lines_scaled(doc, fonts, mid, opt_w, None);
                            if fits(&cand) {
                                lo = mid;
                                best_scale = mid;
                                best = cand;
                            } else {
                                hi = mid;
                            }
                        }
                        (best_scale, best)
                    }
                }
            }
            (None, None) => (1.0, layout_text_doc_lines_scaled(doc, fonts, 1.0, None, None)),
        }
    } else {
        let max_lines = if doc.overflow == TextOverflow::Ellipsis {
            max_h.map(|lh| {
                let base_line =
                    (doc.font_size.max(1.0) * doc.line_height.clamp(MIN_LINE_HEIGHT, MAX_LINE_HEIGHT))
                        as f64;
                ((lh / base_line.max(1.0)).floor() as usize).max(1)
            })
        } else {
            None
        };
        (1.0, layout_text_doc_lines_scaled(doc, fonts, 1.0, max_w, max_lines))
    };

    if fonts.text_doc_meta_cache.len() >= 256 {
        fonts.text_doc_meta_cache.clear();
    }
    fonts
        .text_doc_meta_cache
        .insert(key, (resolved_scale, layout.block_w, layout.block_h));

    let arc = std::sync::Arc::new(layout);
    if fonts.text_doc_layout_cache.len() >= 256 {
        fonts.text_doc_layout_cache.clear();
    }
    fonts.text_doc_layout_cache.insert(key, std::sync::Arc::clone(&arc));
    arc
}

fn layout_text_doc_lines_scaled(
    doc: &ResolvedTextDoc,
    fonts: &mut FontRegistry,
    size_scale: f32,
    max_w: Option<f64>,
    max_lines: Option<usize>,
) -> CachedTextDocLayout {
    let base_fam = if doc.font_family.trim().is_empty() {
        "sans-serif"
    } else {
        doc.font_family.as_str()
    };
    let base_size = (doc.font_size.max(1.0) * size_scale).max(1.0);
    let eff_letter_spacing = doc.letter_spacing * size_scale;
    let lh_mul = doc.line_height.clamp(MIN_LINE_HEIGHT, MAX_LINE_HEIGHT);
    let default_line_h = (base_size * lh_mul) as f64;
    let total_chars: usize = doc.spans.iter().map(|s| s.text.chars().count()).sum();
    let mut remaining_chars =
        ((total_chars as f32) * doc.text_reveal.clamp(0.0, 1.0)).round() as usize;

    let mut lines: Vec<TextDocLine> = vec![TextDocLine {
        segments: Vec::new(),
        width: 0.0,
        height: default_line_h,
        max_font_size: base_size,
    }];

    let mut shape_seg = |txt: &str, s_fam: &str, s_size: f32, s_wt: u16, italic: bool| {
        fonts.shape_for_gpu_with_spacing(
            &TextStyleSpec {
                text: txt,
                font_family: s_fam,
                font_size: s_size,
                line_height: doc.line_height,
                font_weight: s_wt,
                italic,
                align: TextAlign::Left,
                wrap_width: None,
                color_rgba: [255, 255, 255, 255],
            },
            eff_letter_spacing,
        )
    };

    for (span_idx, span) in doc.spans.iter().enumerate() {
        if remaining_chars == 0 {
            break;
        }
        if span.text.is_empty() {
            continue;
        }
        let shown_span: String = span.text.chars().take(remaining_chars).collect();
        remaining_chars = remaining_chars.saturating_sub(shown_span.chars().count());
        let s_fam = if span.font_family.trim().is_empty() {
            base_fam
        } else {
            span.font_family.as_str()
        };
        let s_size = (span.font_size.max(1.0) * size_scale).max(1.0);
        let s_wt = span.font_weight;

        for (part_idx, part) in shown_span.split('\n').enumerate() {
            if part_idx > 0 {
                if max_lines.is_some_and(|ml| lines.len() >= ml) {
                    remaining_chars = 0;
                    break;
                }
                lines.push(TextDocLine {
                    segments: Vec::new(),
                    width: 0.0,
                    height: (s_size * lh_mul) as f64,
                    max_font_size: s_size,
                });
            }
            if part.is_empty() {
                continue;
            }
            if let Some(limit_w) = max_w {
                let at_ellipsis_line = doc.overflow == TextOverflow::Ellipsis
                    && max_lines.is_none_or(|ml| lines.len() >= ml);
                if at_ellipsis_line {
                    let cur_line_w = lines.last().unwrap().width;
                    let (m_full, runs_full) = shape_seg(part, s_fam, s_size, s_wt, span.italic);
                    if cur_line_w + (m_full.width as f64) > limit_w {
                        let avail = (limit_w - cur_line_w).max(0.0);
                        let mut truncated = String::new();
                        for ch in part.chars() {
                            let test = format!("{truncated}{ch}...");
                            let (mt, _) = shape_seg(&test, s_fam, s_size, s_wt, span.italic);
                            if (mt.width as f64) > avail {
                                break;
                            }
                            truncated.push(ch);
                        }
                        let final_txt = if truncated.is_empty() {
                            "...".to_string()
                        } else {
                            format!("{truncated}...")
                        };
                        let (m_tr, runs_tr) =
                            shape_seg(&final_txt, s_fam, s_size, s_wt, span.italic);
                        let line = lines.last_mut().unwrap();
                        line.width += m_tr.width as f64;
                        line.height = line.height.max((s_size * lh_mul) as f64);
                        line.max_font_size = line.max_font_size.max(s_size);
                        line.segments.push(TextDocSegment {
                            span_idx,
                            font_size: s_size,
                            width: m_tr.width as f64,
                            height: m_tr.height.max(s_size) as f64,
                            runs: runs_tr,
                        });
                        remaining_chars = 0;
                        break;
                    } else {
                        let line = lines.last_mut().unwrap();
                        line.width += m_full.width as f64;
                        line.height = line.height.max((s_size * lh_mul) as f64);
                        line.max_font_size = line.max_font_size.max(s_size);
                        line.segments.push(TextDocSegment {
                            span_idx,
                            font_size: s_size,
                            width: m_full.width as f64,
                            height: m_full.height.max(s_size) as f64,
                            runs: runs_full,
                        });
                        continue;
                    }
                }

                let mut buf = String::new();
                let mut stop_lines = false;
                for word in part.split_inclusive(' ') {
                    if stop_lines {
                        break;
                    }
                    let candidate = if buf.is_empty() {
                        word.to_string()
                    } else {
                        format!("{buf}{word}")
                    };
                    let (m_cand, _) = shape_seg(&candidate, s_fam, s_size, s_wt, span.italic);
                    let cur_line_w = lines.last().unwrap().width;
                    if cur_line_w + (m_cand.width as f64) > limit_w
                        && (!buf.is_empty() || cur_line_w > 0.0)
                    {
                        if !buf.is_empty() {
                            let line = lines.last_mut().unwrap();
                            line.height = line.height.max((s_size * lh_mul) as f64);
                            line.max_font_size = line.max_font_size.max(s_size);
                            let trimmed = buf.trim_end();
                            if doc.align == TextAlign::Justify && trimmed.contains(' ') {
                                let words: Vec<&str> = trimmed.split(' ').filter(|w| !w.is_empty()).collect();
                                for (wi, w) in words.iter().enumerate() {
                                    let tok = if wi + 1 < words.len() { format!("{w} ") } else { (*w).to_string() };
                                    let (mw_seg, rw_seg) = shape_seg(&tok, s_fam, s_size, s_wt, span.italic);
                                    line.width += mw_seg.width as f64;
                                    line.segments.push(TextDocSegment {
                                        span_idx,
                                        font_size: s_size,
                                        width: mw_seg.width as f64,
                                        height: mw_seg.height.max(s_size) as f64,
                                        runs: rw_seg,
                                    });
                                }
                            } else {
                                let (m_buf, runs_buf) =
                                    shape_seg(&buf, s_fam, s_size, s_wt, span.italic);
                                line.width += m_buf.width as f64;
                                line.segments.push(TextDocSegment {
                                    span_idx,
                                    font_size: s_size,
                                    width: m_buf.width as f64,
                                    height: m_buf.height.max(s_size) as f64,
                                    runs: runs_buf,
                                });
                            }
                            buf.clear();
                        }
                        if max_lines.is_some_and(|ml| lines.len() >= ml) {
                            let line = lines.last_mut().unwrap();
                            let (m_el, runs_el) = shape_seg("...", s_fam, s_size, s_wt, span.italic);
                            line.width += m_el.width as f64;
                            line.segments.push(TextDocSegment {
                                span_idx,
                                font_size: s_size,
                                width: m_el.width as f64,
                                height: m_el.height.max(s_size) as f64,
                                runs: runs_el,
                            });
                            remaining_chars = 0;
                            buf.clear();
                            break;
                        }
                        lines.push(TextDocLine {
                            segments: Vec::new(),
                            width: 0.0,
                            height: (s_size * lh_mul) as f64,
                            max_font_size: s_size,
                        });
                        buf.push_str(word.trim_start());
                    } else {
                        buf = candidate;
                    }

                    // Break-word fallback (standar Figma/Illustrator Area Type):
                    // jika 1 kata tunggal masih melebihi `limit_w`, pecah per karakter agar teks
                    // tidak pernah keluar menembus batas kanan/kiri bounding box gizmo.
                    loop {
                        if buf.is_empty() {
                            break;
                        }
                        let cur_w = lines.last().unwrap().width;
                        let (m_cur, _) = shape_seg(&buf, s_fam, s_size, s_wt, span.italic);
                        if cur_w + (m_cur.width as f64) <= limit_w {
                            break;
                        }
                        // Cari prefix karakter terpanjang yang masih muat dalam `limit_w` (minimal 1 char)
                        let mut fit_len = 0usize;
                        let char_iter = buf.char_indices().peekable();
                        for (idx, ch) in char_iter {
                            let next_end = idx + ch.len_utf8();
                            let (mp, _) = shape_seg(&buf[..next_end], s_fam, s_size, s_wt, span.italic);
                            if cur_w + (mp.width as f64) <= limit_w {
                                fit_len = next_end;
                            } else {
                                if fit_len == 0 {
                                    fit_len = next_end;
                                }
                                break;
                            }
                        }
                        if fit_len == 0 || fit_len >= buf.len() {
                            break;
                        }
                        let head = buf[..fit_len].to_string();
                        let tail = buf[fit_len..].to_string();
                        let (m_head, runs_head) = shape_seg(&head, s_fam, s_size, s_wt, span.italic);
                        let line = lines.last_mut().unwrap();
                        line.width += m_head.width as f64;
                        line.height = line.height.max((s_size * lh_mul) as f64);
                        line.max_font_size = line.max_font_size.max(s_size);
                        line.segments.push(TextDocSegment {
                            span_idx,
                            font_size: s_size,
                            width: m_head.width as f64,
                            height: m_head.height.max(s_size) as f64,
                            runs: runs_head,
                        });
                        if max_lines.is_some_and(|ml| lines.len() >= ml) {
                            let line = lines.last_mut().unwrap();
                            let (m_el, runs_el) = shape_seg("...", s_fam, s_size, s_wt, span.italic);
                            line.width += m_el.width as f64;
                            line.segments.push(TextDocSegment {
                                span_idx,
                                font_size: s_size,
                                width: m_el.width as f64,
                                height: m_el.height.max(s_size) as f64,
                                runs: runs_el,
                            });
                            remaining_chars = 0;
                            buf.clear();
                            stop_lines = true;
                            break;
                        }
                        lines.push(TextDocLine {
                            segments: Vec::new(),
                            width: 0.0,
                            height: (s_size * lh_mul) as f64,
                            max_font_size: s_size,
                        });
                        buf = tail;
                    }
                }
                if !buf.is_empty() {
                    let line = lines.last_mut().unwrap();
                    line.height = line.height.max((s_size * lh_mul) as f64);
                    line.max_font_size = line.max_font_size.max(s_size);
                    let trimmed = buf.trim_end();
                    if doc.align == TextAlign::Justify && trimmed.contains(' ') {
                        let words: Vec<&str> = trimmed.split(' ').filter(|w| !w.is_empty()).collect();
                        for (wi, w) in words.iter().enumerate() {
                            let tok = if wi + 1 < words.len() { format!("{w} ") } else { (*w).to_string() };
                            let (mw_seg, rw_seg) = shape_seg(&tok, s_fam, s_size, s_wt, span.italic);
                            line.width += mw_seg.width as f64;
                            line.segments.push(TextDocSegment {
                                span_idx,
                                font_size: s_size,
                                width: mw_seg.width as f64,
                                height: mw_seg.height.max(s_size) as f64,
                                runs: rw_seg,
                            });
                        }
                    } else {
                        let (m_buf, runs_buf) = shape_seg(&buf, s_fam, s_size, s_wt, span.italic);
                        line.width += m_buf.width as f64;
                        line.segments.push(TextDocSegment {
                            span_idx,
                            font_size: s_size,
                            width: m_buf.width as f64,
                            height: m_buf.height.max(s_size) as f64,
                            runs: runs_buf,
                        });
                    }
                }
            } else {
                let (m, runs) = shape_seg(part, s_fam, s_size, s_wt, span.italic);
                let line = lines.last_mut().unwrap();
                line.width += m.width as f64;
                line.height = line.height.max((s_size * lh_mul) as f64);
                line.max_font_size = line.max_font_size.max(s_size);
                line.segments.push(TextDocSegment {
                    span_idx,
                    font_size: s_size,
                    width: m.width as f64,
                    height: m.height.max(s_size) as f64,
                    runs,
                });
            }
        }
    }

    let max_line_w = lines.iter().map(|l| l.width).fold(0.0_f64, f64::max);
    let block_w = max_w.unwrap_or(max_line_w).max(1.0);
    let block_h = lines
        .iter()
        .map(|l| l.height)
        .sum::<f64>()
        .max(default_line_h);
    let (vis_top, vis_bot, line_inks) = compute_lines_visual_metrics(&lines, block_h);
    CachedTextDocLayout {
        lines,
        max_line_w,
        block_w,
        block_h,
        vis_top,
        vis_bot,
        line_inks,
    }
}

pub(super) fn seg_vertical_extents(seg: &TextDocSegment) -> (f64, f64) {
    let fs = seg.font_size.max(1.0) as f64;
    let mut asc = 0.0_f64;
    let mut desc = 0.0_f64;
    for r in &seg.runs {
        if r.ascent > 0.0 {
            asc = asc.max(r.ascent as f64);
        }
        if r.descent > 0.0 {
            desc = desc.max(r.descent as f64);
        }
    }
    if asc <= 0.0 {
        asc = fs * 0.76;
    }
    if desc <= 0.0 {
        desc = fs * 0.24;
    }
    (asc, desc)
}

fn compute_lines_visual_metrics(
    lines: &[TextDocLine],
    block_h: f64,
) -> (f64, f64, Vec<LineInkSpan>) {
    let mut inks = Vec::new();
    let mut cur_y = 0.0_f64;
    for (idx, line) in lines.iter().enumerate() {
        if !line.segments.is_empty() {
            let mut l_top = f64::INFINITY;
            let mut l_bot = f64::NEG_INFINITY;
            for seg in &line.segments {
                let baseline_off = ((line.max_font_size - seg.font_size) as f64) * 0.80;
                let seg_baseline = seg
                    .runs
                    .first()
                    .and_then(|r| r.glyphs.first())
                    .map(|g| g.y as f64)
                    .unwrap_or(seg.font_size as f64 * 0.82);
                let base_y = cur_y + baseline_off + seg_baseline;
                let (asc, desc) = seg_vertical_extents(seg);
                l_top = l_top.min(base_y - asc);
                l_bot = l_bot.max(base_y + desc);
            }
            if l_top.is_finite() && l_bot.is_finite() {
                inks.push(LineInkSpan {
                    idx,
                    top: l_top,
                    bot: l_bot,
                });
            }
        }
        cur_y += line.height;
    }
    if inks.is_empty() {
        (0.0, block_h, inks)
    } else {
        let vis_top = inks.first().unwrap().top;
        let vis_bot = inks.last().unwrap().bot;
        (vis_top, vis_bot, inks)
    }
}

pub(crate) fn compute_text_doc_visual_metrics(
    layout: &CachedTextDocLayout,
) -> (f64, f64, &[LineInkSpan]) {
    (layout.vis_top, layout.vis_bot, &layout.line_inks)
}

/// Measures the exact visual bounding box `(width, height)` of a `TextDoc` using the same layout
/// engine as `draw_text_doc_into_scene`.
fn hash_text_doc_bounds_key(doc: &TextDoc, box_w: Option<f32>, box_h: Option<f32>) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    0x5444_424Eu32.hash(&mut h);
    box_w.map(f32::to_bits).hash(&mut h);
    box_h.map(f32::to_bits).hash(&mut h);
    doc.font_family.hash(&mut h);
    doc.font_size.to_bits().hash(&mut h);
    doc.font_weight.hash(&mut h);
    doc.italic.hash(&mut h);
    (doc.align as u8).hash(&mut h);
    (doc.vertical_align as u8).hash(&mut h);
    doc.line_height.to_bits().hash(&mut h);
    doc.letter_spacing.to_bits().hash(&mut h);
    (doc.overflow as u8).hash(&mut h);
    (doc.text_transform as u8).hash(&mut h);
    if let Some(ref bg) = doc.background {
        1u8.hash(&mut h);
        bg.padding.x.to_bits().hash(&mut h);
        bg.padding.y.to_bits().hash(&mut h);
        bg.corner_radius.to_bits().hash(&mut h);
        (bg.mode as u8).hash(&mut h);
    } else {
        0u8.hash(&mut h);
    }
    doc.spans.len().hash(&mut h);
    for sp in &doc.spans {
        match &sp.text {
            rona_core::Bindable::Static(v) | rona_core::Bindable::Input { fallback: v, .. } => {
                v.hash(&mut h);
            }
        }
        sp.font_family.hash(&mut h);
        sp.font_size.map(f32::to_bits).hash(&mut h);
        sp.font_weight.hash(&mut h);
        sp.italic.hash(&mut h);
    }
    h.finish()
}

pub fn measure_text_doc_bounds(
    doc: &TextDoc,
    box_w: Option<f32>,
    box_h: Option<f32>,
    fonts: &mut FontRegistry,
) -> (f32, f32) {
    let cache_key = hash_text_doc_bounds_key(doc, box_w, box_h);
    if let Some(&cached) = fonts.doc_bounds_cache.get(&cache_key) {
        return cached;
    }
    let default_fill = Paint::solid("#FFFFFF");
    let resolved = ResolvedTextDoc {
        spans: doc
            .spans
            .iter()
            .map(|sp| ResolvedTextSpan {
                text: match &sp.text {
                    rona_core::Bindable::Static(v)
                    | rona_core::Bindable::Input { fallback: v, .. } => doc.text_transform.apply(v),
                },
                font_family: sp
                    .font_family
                    .clone()
                    .unwrap_or_else(|| doc.font_family.clone()),
                font_size: sp.font_size.unwrap_or(doc.font_size),
                font_weight: sp.font_weight.unwrap_or(doc.font_weight),
                italic: sp.italic || doc.italic,
                fill: sp
                    .fill
                    .as_ref()
                    .map(|b| match b {
                        rona_core::Bindable::Static(v)
                        | rona_core::Bindable::Input { fallback: v, .. } => v.clone(),
                    })
                    .unwrap_or_else(|| default_fill.clone()),
                stroke: sp.stroke.as_ref().map(|st| ResolvedStroke {
                    paint: match &st.paint {
                        rona_core::Bindable::Static(v)
                        | rona_core::Bindable::Input { fallback: v, .. } => v.clone(),
                    },
                    width: st.width,
                    line_cap: st.line_cap,
                    line_join: st.line_join,
                    miter_limit: st.miter_limit,
                    dash: st.dash.clone(),
                    align: st.align,
                }),
                underline: sp.underline,
                strikethrough: sp.strikethrough,
                highlight: None,
                background: None,
                drop_shadow: None,
                scale: 1.0,
                offset: Vec2::ZERO,
                rotation: 0.0,
                opacity: 1.0,
                active_progress: 0.0,
            })
            .collect(),
        font_family: doc.font_family.clone(),
        font_size: doc.font_size,
        font_weight: doc.font_weight,
        italic: doc.italic,
        fill: default_fill,
        stroke: None,
        align: doc.align,
        vertical_align: doc.vertical_align,
        line_height: doc.line_height,
        letter_spacing: doc.letter_spacing,
        max_width: box_w,
        max_height: box_h,
        overflow: doc.overflow,
        background: doc.background.as_ref().map(|bg| ResolvedTextBackground {
            paint: match &bg.paint {
                rona_core::Bindable::Static(v)
                | rona_core::Bindable::Input { fallback: v, .. } => v.clone(),
            },
            padding: bg.padding,
            corner_radius: bg.corner_radius,
            mode: bg.mode,
        }),
        text_reveal: 1.0,
        path: None,
    };
    let layout = layout_text_doc_lines(&resolved, fonts);
    let (vis_top, vis_bot, _) = compute_text_doc_visual_metrics(&layout);
    let raw_vis_h = (vis_bot - vis_top).max(1.0);
    let vis_h = if doc.vertical_align != VerticalAlign::Middle {
        box_h
            .filter(|&h| h > 1.0)
            .map(|h| (h as f64).max(raw_vis_h))
            .unwrap_or(raw_vis_h)
    } else {
        raw_vis_h
    };
    let vis_w = if doc.align != TextAlign::Center {
        box_w
            .filter(|&w| w > 1.0)
            .map(|w| (w as f64).max(layout.max_line_w))
            .unwrap_or(layout.max_line_w.max(1.0))
    } else {
        layout.max_line_w.max(1.0)
    };
    let (bg_px, bg_py) = doc
        .background
        .as_ref()
        .map(|bg| ((bg.padding.x * 2.0) as f64, (bg.padding.y * 2.0) as f64))
        .unwrap_or((8.0, 6.0));
    let st_pad = 0.0_f64;
    let result = (
        ((vis_w + bg_px + st_pad) as f32).max(48.0),
        ((vis_h + bg_py + st_pad) as f32).max(24.0),
    );
    if fonts.doc_bounds_cache.len() >= 512 {
        fonts.doc_bounds_cache.clear();
    }
    fonts.doc_bounds_cache.insert(cache_key, result);
    result
}


/// Mengukur ukuran visual `TextDoc` untuk layout `SizeSpec::Auto` (termasuk `Text on Path`).
pub fn measure_text_doc_for_layout(
    doc: &TextDoc,
    max_width: Option<f32>,
    fonts: &mut FontRegistry,
) -> Vec2 {
    if let Some(ref p) = doc.path {
        if !p.d.trim().is_empty() {
            if let Some(geom) = super::draw::build_text_path_geometry(&p.d, p.flip, None) {
                return Vec2::new(
                    (geom.size.width as f32).max(24.0),
                    (geom.size.height as f32).max(24.0),
                );
            }
        }
    }
    let (w, h) = measure_text_doc_bounds(doc, max_width, None, fonts);
    let min_w = (doc.font_size * 0.6).max(16.0);
    let min_h = (doc.font_size * doc.line_height.max(1.0)).max(16.0);
    Vec2::new(w.max(min_w), h.max(min_h))

}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn layout_text_doc_lines_cache_hits_across_karaoke_scale_and_active_progress() {
        let mut fonts = FontRegistry::new();
        let mut doc = rona_core::ResolvedTextDoc {
            spans: vec![
                rona_core::ResolvedTextSpan {
                    text: "Halo ".to_string(),
                    font_family: "sans-serif".to_string(),
                    font_size: 48.0,
                    font_weight: 700,
                    italic: false,
                    fill: Paint::Solid(rona_core::Color::default()),
                    stroke: None,
                    underline: false,
                    strikethrough: false,
                    highlight: None,
                    background: None,
                    drop_shadow: None,
                    opacity: 1.0,
                    scale: 1.0,
                    offset: Vec2::ZERO,
                    rotation: 0.0,
                    active_progress: 0.0,
                },
                rona_core::ResolvedTextSpan {
                    text: "Dunia".to_string(),
                    font_family: "sans-serif".to_string(),
                    font_size: 48.0,
                    font_weight: 700,
                    italic: false,
                    fill: Paint::Solid(rona_core::Color::default()),
                    stroke: None,
                    underline: false,
                    strikethrough: false,
                    highlight: None,
                    background: None,
                    drop_shadow: None,
                    opacity: 1.0,
                    scale: 1.0,
                    offset: Vec2::ZERO,
                    rotation: 0.0,
                    active_progress: 0.0,
                },
            ],
            font_family: "sans-serif".to_string(),
            font_size: 48.0,
            font_weight: 700,
            italic: false,
            fill: Paint::Solid(rona_core::Color::default()),
            align: TextAlign::Center,
            vertical_align: VerticalAlign::Middle,
            line_height: 1.2,
            letter_spacing: 0.0,
            max_width: Some(600.0),
            max_height: None,
            overflow: TextOverflow::Wrap,
            stroke: None,
            background: None,
            path: None,
            text_reveal: 1.0,
        };
        let l1 = layout_text_doc_lines(&doc, &mut fonts);
        doc.spans[1].scale = 1.25;
        doc.spans[1].active_progress = 1.0;
        let l2 = layout_text_doc_lines(&doc, &mut fonts);
        assert!(std::sync::Arc::ptr_eq(&l1, &l2));
    }
}
