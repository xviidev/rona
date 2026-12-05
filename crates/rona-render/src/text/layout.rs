use super::fonts::{FontRegistry, GpuGlyphRun, TextStyleSpec, MAX_LINE_HEIGHT, MIN_LINE_HEIGHT};
use crate::gpu::GpuEngine;
use crate::pipeline::compositing::GpuAccumState;
use crate::vector::cache::VectorCache;
use crate::vector::effects::draw_blurred_glyph_shadow;
use crate::vector::shapes::{
    draw_paint_fill, effective_crop_bounds, map_stroke_spec_with_width, paint_to_peniko_gradient,
};
use rona_core::{
    parse_hex_rgba, DropShadow, Paint, RenderItem, ResolvedTextDoc, ResolvedTextSpan, StrokeAlign,
    TextAlign, TextBackgroundMode, TextDoc, TextOverflow, VerticalAlign,
};
use vello::kurbo::{self, Affine, BezPath, Rect, RoundedRect, Stroke};
use vello::peniko::{Color, Fill, FontData, Mix};

pub(crate) struct TextDocSegment<'a> {
    span: &'a ResolvedTextSpan,
    font_size: f32,
    width: f64,
    height: f64,
    runs: Vec<GpuGlyphRun>,
}

pub(crate) struct TextDocLine<'a> {
    segments: Vec<TextDocSegment<'a>>,
    width: f64,
    height: f64,
    max_font_size: f32,
}

pub(crate) struct TextDocLayout<'a> {
    lines: Vec<TextDocLine<'a>>,
    pub(crate) max_line_w: f64,
    pub(crate) block_w: f64,
    pub(crate) block_h: f64,
}

pub(crate) struct LineInkSpan {
    idx: usize,
    top: f64,
    bot: f64,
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
        s.scale.to_bits().hash(&mut h);
        s.active_progress.to_bits().hash(&mut h);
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

pub(crate) fn layout_text_doc_lines<'a>(
    doc: &'a ResolvedTextDoc,
    fonts: &mut FontRegistry,
) -> TextDocLayout<'a> {
    let key = text_doc_layout_hash(doc);
    let max_w = doc.max_width.filter(|w| *w > 1.0).map(|w| w as f64);
    let max_h = doc.max_height.filter(|h| *h > 1.0).map(|h| h as f64);

    if doc.overflow == TextOverflow::ShrinkToFit {
        let min_scale = 1.0 / doc.font_size.max(1.0);
        match (max_w, max_h) {
            // Single-line / explicit-newline shrink to fit max_width (no word wrap)
            (Some(limit_w), None) => {
                if let Some(&(cached_scale, _, _)) = fonts.text_doc_meta_cache.get(&key) {
                    return layout_text_doc_lines_scaled(doc, fonts, cached_scale, None, None);
                }
                let mut resolved_scale = 1.0_f32;
                let mut layout = layout_text_doc_lines_scaled(doc, fonts, 1.0, None, None);
                if layout.max_line_w > limit_w {
                    let scale1 = ((limit_w / layout.max_line_w) as f32).clamp(min_scale, 1.0);
                    resolved_scale = scale1;
                    layout = layout_text_doc_lines_scaled(doc, fonts, scale1, None, None);
                    if layout.max_line_w > limit_w * 1.005 && scale1 > min_scale {
                        let scale2 = (scale1 * (limit_w / layout.max_line_w) as f32 * 0.995)
                            .clamp(min_scale, 1.0);
                        resolved_scale = scale2;
                        layout = layout_text_doc_lines_scaled(doc, fonts, scale2, None, None);
                    }
                }
                if fonts.text_doc_meta_cache.len() >= 256 {
                    fonts.text_doc_meta_cache.clear();
                }
                fonts
                    .text_doc_meta_cache
                    .insert(key, (resolved_scale, layout.block_w, layout.block_h));
                return layout;
            }
            // Box shrink: wrap to max_width (if set) and binary-search font scale so height <= max_height
            (opt_w, Some(limit_h)) => {
                if let Some(&(cached_scale, _, _)) = fonts.text_doc_meta_cache.get(&key) {
                    return layout_text_doc_lines_scaled(doc, fonts, cached_scale, opt_w, None);
                }
                let initial = layout_text_doc_lines_scaled(doc, fonts, 1.0, opt_w, None);
                let fits = |l: &TextDocLayout<'_>| {
                    l.block_h <= limit_h + 0.5
                        && opt_w.map_or(true, |lw| l.max_line_w <= lw + 0.5)
                };
                if fits(&initial) {
                    if fonts.text_doc_meta_cache.len() >= 256 {
                        fonts.text_doc_meta_cache.clear();
                    }
                    fonts
                        .text_doc_meta_cache
                        .insert(key, (1.0, initial.block_w, initial.block_h));
                    return initial;
                }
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
                if fonts.text_doc_meta_cache.len() >= 256 {
                    fonts.text_doc_meta_cache.clear();
                }
                fonts
                    .text_doc_meta_cache
                    .insert(key, (best_scale, best.block_w, best.block_h));
                return best;
            }
            (None, None) => {}
        }
    }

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

    let layout = layout_text_doc_lines_scaled(doc, fonts, 1.0, max_w, max_lines);
    if fonts.text_doc_meta_cache.len() >= 256 {
        fonts.text_doc_meta_cache.clear();
    }
    fonts
        .text_doc_meta_cache
        .insert(key, (1.0, layout.block_w, layout.block_h));
    layout
}

fn layout_text_doc_lines_scaled<'a>(
    doc: &'a ResolvedTextDoc,
    fonts: &mut FontRegistry,
    size_scale: f32,
    max_w: Option<f64>,
    max_lines: Option<usize>,
) -> TextDocLayout<'a> {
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

    let mut lines: Vec<TextDocLine<'a>> = vec![TextDocLine {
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

    for span in &doc.spans {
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
                    && max_lines.map_or(true, |ml| lines.len() >= ml);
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
                            span,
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
                            span,
                            font_size: s_size,
                            width: m_full.width as f64,
                            height: m_full.height.max(s_size) as f64,
                            runs: runs_full,
                        });
                        continue;
                    }
                }

                let mut buf = String::new();
                for word in part.split_inclusive(' ') {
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
                            let (m_buf, runs_buf) =
                                shape_seg(&buf, s_fam, s_size, s_wt, span.italic);
                            let line = lines.last_mut().unwrap();
                            line.width += m_buf.width as f64;
                            line.height = line.height.max((s_size * lh_mul) as f64);
                            line.max_font_size = line.max_font_size.max(s_size);
                            line.segments.push(TextDocSegment {
                                span,
                                font_size: s_size,
                                width: m_buf.width as f64,
                                height: m_buf.height.max(s_size) as f64,
                                runs: runs_buf,
                            });
                            buf.clear();
                        }
                        if max_lines.is_some_and(|ml| lines.len() >= ml) {
                            // Baris terakhir mencapai batas max_height: tambahkan "..." lalu hentikan
                            let line = lines.last_mut().unwrap();
                            let (m_el, runs_el) = shape_seg("...", s_fam, s_size, s_wt, span.italic);
                            line.width += m_el.width as f64;
                            line.segments.push(TextDocSegment {
                                span,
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
                }
                if !buf.is_empty() {
                    let (m_buf, runs_buf) = shape_seg(&buf, s_fam, s_size, s_wt, span.italic);
                    let line = lines.last_mut().unwrap();
                    line.width += m_buf.width as f64;
                    line.height = line.height.max((s_size * lh_mul) as f64);
                    line.max_font_size = line.max_font_size.max(s_size);
                    line.segments.push(TextDocSegment {
                        span,
                        font_size: s_size,
                        width: m_buf.width as f64,
                        height: m_buf.height.max(s_size) as f64,
                        runs: runs_buf,
                    });
                }
            } else {
                let (m, runs) = shape_seg(part, s_fam, s_size, s_wt, span.italic);
                let line = lines.last_mut().unwrap();
                line.width += m.width as f64;
                line.height = line.height.max((s_size * lh_mul) as f64);
                line.max_font_size = line.max_font_size.max(s_size);
                line.segments.push(TextDocSegment {
                    span,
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
    TextDocLayout {
        lines,
        max_line_w,
        block_w,
        block_h,
    }
}

fn seg_vertical_extents(seg: &TextDocSegment<'_>) -> (f64, f64) {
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

pub(crate) fn compute_text_doc_visual_metrics(
    layout: &TextDocLayout<'_>,
) -> (f64, f64, Vec<LineInkSpan>) {
    let mut inks = Vec::new();
    let mut cur_y = 0.0_f64;
    for (idx, line) in layout.lines.iter().enumerate() {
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
        (0.0, layout.block_h, inks)
    } else {
        let vis_top = inks.first().unwrap().top;
        let vis_bot = inks.last().unwrap().bot;
        (vis_top, vis_bot, inks)
    }
}

/// Measures the exact visual bounding box `(width, height)` of a `TextDoc` using the same layout
/// engine as `draw_text_doc_into_scene`.
pub fn measure_text_doc_bounds(
    doc: &TextDoc,
    box_w: Option<f32>,
    box_h: Option<f32>,
    fonts: &mut FontRegistry,
) -> (f32, f32) {
    let resolved = ResolvedTextDoc {
        spans: doc
            .spans
            .iter()
            .map(|sp| ResolvedTextSpan {
                text: match &sp.text {
                    rona_core::Bindable::Static(v)
                    | rona_core::Bindable::Input { fallback: v, .. } => v.clone(),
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
                    .unwrap_or_else(|| doc.fill.clone()),
                stroke: sp.stroke.clone(),
                underline: sp.underline,
                strikethrough: sp.strikethrough,
                highlight: None,
                scale: 1.0,
                active_progress: 0.0,
                ..Default::default()
            })
            .collect(),
        font_family: doc.font_family.clone(),
        font_size: doc.font_size,
        font_weight: doc.font_weight,
        italic: doc.italic,
        fill: doc.fill.clone(),
        stroke: doc.stroke.clone(),
        align: doc.align,
        vertical_align: doc.vertical_align,
        line_height: doc.line_height,
        letter_spacing: doc.letter_spacing,
        max_width: box_w,
        max_height: box_h,
        overflow: doc.overflow,
        background: doc.background.clone(),
        text_reveal: 1.0,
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
        .map(|bg| ((bg.padding_x * 2.0) as f64, (bg.padding_y * 2.0) as f64))
        .unwrap_or((8.0, 6.0));
    let st_pad = doc
        .stroke
        .as_ref()
        .map(|s| (s.width * 2.0) as f64)
        .unwrap_or(0.0);
    (
        ((vis_w + bg_px + st_pad) as f32).max(48.0),
        ((vis_h + bg_py + st_pad) as f32).max(24.0),
    )
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn draw_text_doc_into_scene(
    scene: &mut vello::Scene,
    tr: Affine,
    item: &RenderItem,
    doc: &ResolvedTextDoc,
    engine: &GpuEngine,
    fonts: &mut FontRegistry,
    cache: &mut VectorCache,
    out_w: u32,
    out_h: u32,
    sx_scale: f32,
    sy_scale: f32,
    item_opacity: f32,
    gpu_accum: &mut Option<&mut GpuAccumState<'_>>,
) {
    let layout = layout_text_doc_lines(doc, fonts);
    let has_any_segment = layout.lines.iter().any(|l| !l.segments.is_empty());
    if !has_any_segment {
        return;
    }

    let (vis_top, vis_bot, line_inks) = compute_text_doc_visual_metrics(&layout);
    let vis_h = (vis_bot - vis_top).max(1.0);
    let vis_mid_y = (vis_top + vis_bot) * 0.5;
    let mw = if doc.align != TextAlign::Center {
        doc.max_width
            .filter(|&w| w > 1.0)
            .map(|w| (w as f64).max(layout.max_line_w))
            .unwrap_or(layout.max_line_w.max(1.0))
    } else {
        layout.max_line_w.max(1.0)
    };
    let x0 = -mw * 0.5;
    let y0 = if let Some(mh) = doc.max_height.filter(|&h| h > 1.0) {
        let box_h = (mh as f64).max(vis_h);
        match doc.vertical_align {
            VerticalAlign::Top => -box_h * 0.5 - vis_top,
            VerticalAlign::Middle => -vis_mid_y,
            VerticalAlign::Bottom => box_h * 0.5 - vis_bot,
        }
    } else {
        -vis_mid_y
    };

    let (cl, cr, ct, cb) = effective_crop_bounds(item);
    let text_cropped = cl > 0.001 || cr < 0.999 || ct > 0.001 || cb < 0.999;
    if text_cropped {
        if cr - cl <= 1e-4 || cb - ct <= 1e-4 {
            return;
        }
        let (pad_x, pad_y) = doc
            .background
            .as_ref()
            .map(|b| (b.padding_x as f64, b.padding_y as f64))
            .unwrap_or((0.0, 0.0));
        let full_w = mw + pad_x * 2.0;
        let full_h = vis_h + pad_y * 2.0;
        let clip_rect = Rect::new(
            -full_w * 0.5 + full_w * cl,
            -full_h * 0.5 + full_h * ct,
            -full_w * 0.5 + full_w * cr,
            -full_h * 0.5 + full_h * cb,
        );
        scene.push_layer(Fill::NonZero, Mix::Normal, 1.0, tr, &clip_rect);
    }

    if let Some(bg) = doc.background.as_ref() {
        let rx = bg.corner_radius.max(0.0) as f64;
        let px = bg.padding_x as f64;
        let py = bg.padding_y as f64;
        match bg.mode {
            TextBackgroundMode::Box => {
                let rect = Rect::new(
                    x0 - px,
                    -vis_h * 0.5 - py,
                    x0 + mw + px,
                    vis_h * 0.5 + py,
                );
                let shape = RoundedRect::from_rect(rect, rx);
                draw_paint_fill(scene, &bg.paint, Fill::NonZero, tr, &shape, rect, 1.0);
            }
            TextBackgroundMode::PerLine => {
                struct LineBox {
                    idx: usize,
                    x0: f64,
                    x1: f64,
                    y0: f64,
                    y1: f64,
                }
                let mut boxes: Vec<LineBox> = Vec::with_capacity(line_inks.len());
                for (i, ink) in line_inks.iter().enumerate() {
                    let line = &layout.lines[ink.idx];
                    let lw = line.width.max(1.0);
                    let lx = match doc.align {
                        TextAlign::Left | TextAlign::Justify => x0,
                        TextAlign::Center => x0 + (mw - lw) * 0.5,
                        TextAlign::Right => x0 + (mw - lw),
                    };
                    let has_prev = i > 0 && line_inks[i - 1].idx + 1 == ink.idx;
                    let has_next =
                        i + 1 < line_inks.len() && line_inks[i + 1].idx == ink.idx + 1;
                    let y_top = if has_prev {
                        let prev = &line_inks[i - 1];
                        y0 + (prev.bot + ink.top) * 0.5
                    } else {
                        y0 + ink.top - py
                    };
                    let y_bot = if has_next {
                        let next = &line_inks[i + 1];
                        y0 + (ink.bot + next.top) * 0.5
                    } else {
                        y0 + ink.bot + py
                    }
                    .max(y_top + 1.0);
                    boxes.push(LineBox {
                        idx: ink.idx,
                        x0: lx - px,
                        x1: lx + lw + px,
                        y0: y_top,
                        y1: y_bot,
                    });
                }
                if !boxes.is_empty() {
                    let mut union_rect =
                        Rect::new(boxes[0].x0, boxes[0].y0, boxes[0].x1, boxes[0].y1);
                    for b in &boxes[1..] {
                        union_rect = union_rect.union(Rect::new(b.x0, b.y0, b.x1, b.y1));
                    }

                    let semi_transparent_solid = match &bg.paint {
                        Paint::Solid(hex) => parse_hex_rgba(hex).and_then(|[r, g, b, a]| {
                            if a < 255 {
                                Some((r, g, b, a as f32 / 255.0))
                            } else {
                                None
                            }
                        }),
                        _ => None,
                    };
                    let fill_paint = if let Some((r, g, b, layer_a)) = semi_transparent_solid {
                        scene.push_layer(
                            Fill::NonZero,
                            Mix::Normal,
                            layer_a,
                            tr,
                            &union_rect.inflate(2.0, 2.0),
                        );
                        Paint::Solid(format!("#{r:02X}{g:02X}{b:02X}FF"))
                    } else {
                        bg.paint.clone()
                    };

                    const KAPPA: f64 = 0.5522847498;
                    for i in 0..boxes.len() {
                        let b = &boxes[i];
                        let prev = if i > 0 && boxes[i - 1].idx + 1 == b.idx {
                            Some(&boxes[i - 1])
                        } else {
                            None
                        };
                        let next = if i + 1 < boxes.len() && boxes[i + 1].idx == b.idx + 1 {
                            Some(&boxes[i + 1])
                        } else {
                            None
                        };
                        let h = (b.y1 - b.y0).max(1.0);
                        let w = (b.x1 - b.x0).max(1.0);
                        let max_r = rx.min(h * 0.5).min(w * 0.5);

                        let r_tl = match prev {
                            None => max_r,
                            Some(p) if b.x0 < p.x0 - 0.5 => max_r.min((p.x0 - b.x0) * 0.5),
                            _ => 0.0,
                        };
                        let r_tr = match prev {
                            None => max_r,
                            Some(p) if b.x1 > p.x1 + 0.5 => max_r.min((b.x1 - p.x1) * 0.5),
                            _ => 0.0,
                        };
                        let r_bl = match next {
                            None => max_r,
                            Some(n) if b.x0 < n.x0 - 0.5 => max_r.min((n.x0 - b.x0) * 0.5),
                            _ => 0.0,
                        };
                        let r_br = match next {
                            None => max_r,
                            Some(n) if b.x1 > n.x1 + 0.5 => max_r.min((b.x1 - n.x1) * 0.5),
                            _ => 0.0,
                        };

                        let y1_draw = if next.is_some() { b.y1 + 0.5 } else { b.y1 };
                        let rect = Rect::new(b.x0, b.y0, b.x1, y1_draw);
                        let shape = RoundedRect::from_rect(
                            rect,
                            kurbo::RoundedRectRadii::new(r_tl, r_tr, r_br, r_bl),
                        );
                        draw_paint_fill(scene, &fill_paint, Fill::NonZero, tr, &shape, union_rect, 1.0);
                    }

                    if rx > 0.5 {
                        for i in 0..boxes.len().saturating_sub(1) {
                            let a = &boxes[i];
                            let b = &boxes[i + 1];
                            if b.idx != a.idx + 1 {
                                continue;
                            }
                            let y_seam = a.y1;
                            let ha = (a.y1 - a.y0).max(1.0);
                            let hb = (b.y1 - b.y0).max(1.0);

                            let dl = (a.x0 - b.x0).abs();
                            if dl > 1.0 {
                                let r = if a.x0 > b.x0 {
                                    rx.min(dl * 0.5).min(ha * 0.5)
                                } else {
                                    rx.min(dl * 0.5).min(hb * 0.5)
                                };
                                if r > 0.5 {
                                    let mut p = BezPath::new();
                                    let c = r * (1.0 - KAPPA);
                                    if a.x0 > b.x0 {
                                        let cx = a.x0;
                                        p.move_to((cx + 0.5, y_seam + 0.5));
                                        p.line_to((cx + 0.5, y_seam - r));
                                        p.line_to((cx, y_seam - r));
                                        p.curve_to(
                                            (cx, y_seam - c),
                                            (cx - c, y_seam),
                                            (cx - r, y_seam),
                                        );
                                        p.line_to((cx - r, y_seam + 0.5));
                                        p.close_path();
                                    } else {
                                        let cx = b.x0;
                                        p.move_to((cx + 0.5, y_seam - 0.5));
                                        p.line_to((cx + 0.5, y_seam + r));
                                        p.line_to((cx, y_seam + r));
                                        p.curve_to(
                                            (cx, y_seam + c),
                                            (cx - c, y_seam),
                                            (cx - r, y_seam),
                                        );
                                        p.line_to((cx - r, y_seam - 0.5));
                                        p.close_path();
                                    }
                                    draw_paint_fill(
                                        scene,
                                        &fill_paint,
                                        Fill::NonZero,
                                        tr,
                                        &p,
                                        union_rect,
                                        1.0,
                                    );
                                }
                            }

                            let dr = (a.x1 - b.x1).abs();
                            if dr > 1.0 {
                                let r = if a.x1 < b.x1 {
                                    rx.min(dr * 0.5).min(ha * 0.5)
                                } else {
                                    rx.min(dr * 0.5).min(hb * 0.5)
                                };
                                if r > 0.5 {
                                    let mut p = BezPath::new();
                                    let c = r * (1.0 - KAPPA);
                                    if a.x1 < b.x1 {
                                        let cx = a.x1;
                                        p.move_to((cx - 0.5, y_seam + 0.5));
                                        p.line_to((cx - 0.5, y_seam - r));
                                        p.line_to((cx, y_seam - r));
                                        p.curve_to(
                                            (cx, y_seam - c),
                                            (cx + c, y_seam),
                                            (cx + r, y_seam),
                                        );
                                        p.line_to((cx + r, y_seam + 0.5));
                                        p.close_path();
                                    } else {
                                        let cx = b.x1;
                                        p.move_to((cx - 0.5, y_seam - 0.5));
                                        p.line_to((cx - 0.5, y_seam + r));
                                        p.line_to((cx, y_seam + r));
                                        p.curve_to(
                                            (cx, y_seam + c),
                                            (cx + c, y_seam),
                                            (cx + r, y_seam),
                                        );
                                        p.line_to((cx + r, y_seam - 0.5));
                                        p.close_path();
                                    }
                                    draw_paint_fill(
                                        scene,
                                        &fill_paint,
                                        Fill::NonZero,
                                        tr,
                                        &p,
                                        union_rect,
                                        1.0,
                                    );
                                }
                            }
                        }
                    }

                    if semi_transparent_solid.is_some() {
                        scene.pop_layer();
                    }
                }
            }
        }
    }

    struct PositionedSeg<'a> {
        seg: &'a TextDocSegment<'a>,
        span_tr: Affine,
        seg_bounds: Rect,
        sw: f64,
        ink_top: f64,
        ink_bot: f64,
        is_active: bool,
    }

    let mut positioned: Vec<PositionedSeg<'_>> = Vec::new();
    let mut cursor_y = y0;
    for line in &layout.lines {
        let line_x0 = match doc.align {
            TextAlign::Left | TextAlign::Justify => x0,
            TextAlign::Center => x0 + (mw - line.width) * 0.5,
            TextAlign::Right => x0 + (mw - line.width),
        };
        let mut cursor_x = line_x0;
        for seg in &line.segments {
            let baseline_off = ((line.max_font_size - seg.font_size) as f64) * 0.80;
            let sw = seg.width.max(1.0);
            let sh = seg.height.max(seg.font_size as f64);
            let seg_baseline = seg
                .runs
                .first()
                .and_then(|r| r.glyphs.first())
                .map(|g| g.y as f64)
                .unwrap_or(seg.font_size as f64 * 0.82);
            let (seg_asc, seg_desc) = seg_vertical_extents(seg);
            let ink_top = seg_baseline - seg_asc;
            let ink_bot = seg_baseline + seg_desc;

            let base_span_tr = tr
                * Affine::translate((
                    cursor_x + seg.span.offset_x as f64,
                    cursor_y + baseline_off + seg.span.offset_y as f64,
                ));
            let pop_scale = seg.span.scale.max(0.1) as f64;
            let rot_rad = (seg.span.rotation_deg as f64).to_radians();
            let span_tr = if (pop_scale - 1.0).abs() > 0.001 || rot_rad.abs() > 1e-4 {
                let cx = sw * 0.5;
                let cy = (ink_top + ink_bot) * 0.5;
                base_span_tr
                    * Affine::translate((cx, cy))
                    * Affine::rotate(rot_rad)
                    * Affine::scale(pop_scale)
                    * Affine::translate((-cx, -cy))
            } else {
                base_span_tr
            };
            positioned.push(PositionedSeg {
                seg,
                span_tr,
                seg_bounds: Rect::new(0.0, 0.0, sw, sh),
                sw,
                ink_top,
                ink_bot,
                is_active: seg.span.active_progress > 0.001,
            });
            cursor_x += seg.width;
        }
        cursor_y += line.height;
    }

    // Pass 1 (batched blurred shadows): render ALL blurred text shadows across all words into
    // a single ROI-bounded (or full-canvas) Vello scene + ONE GPU Gaussian blur pass!
    let item_op = item_opacity.clamp(0.0, 1.0);
    let can_gpu_blur_batch = !text_cropped && gpu_accum.is_some();
    let mut max_blur_r = 0.0_f32;
    let mut sh_min_x = f64::INFINITY;
    let mut sh_min_y = f64::INFINITY;
    let mut sh_max_x = f64::NEG_INFINITY;
    let mut sh_max_y = f64::NEG_INFINITY;
    let mut has_batched_shadows = false;
    if can_gpu_blur_batch {
        for ps in &positioned {
            let active_sh_slice: &[DropShadow] = match ps.seg.span.drop_shadow.as_ref() {
                Some(ash) => std::slice::from_ref(ash),
                None => item.style.drop_shadows.as_slice(),
            };
            for sh_spec in active_sh_slice {
                if sh_spec.blur > 0.5 && parse_hex_rgba(&sh_spec.color).is_some() {
                    let sh_tr = ps.span_tr
                        * Affine::translate((sh_spec.offset_x as f64, sh_spec.offset_y as f64));
                    let blur_r =
                        (sh_spec.blur * ((sx_scale + sy_scale) * 0.5).max(0.25)).max(0.5);
                    max_blur_r = max_blur_r.max(blur_r);
                    has_batched_shadows = true;
                    let b = ps.seg_bounds;
                    for (px, py) in [(b.x0, b.y0), (b.x1, b.y0), (b.x0, b.y1), (b.x1, b.y1)] {
                        let pt = sh_tr * vello::kurbo::Point::new(px, py);
                        sh_min_x = sh_min_x.min(pt.x);
                        sh_min_y = sh_min_y.min(pt.y);
                        sh_max_x = sh_max_x.max(pt.x);
                        sh_max_y = sh_max_y.max(pt.y);
                    }
                }
            }
        }
    }
    let mut blurred_shadows_drawn = false;
    if has_batched_shadows {
        if let Some(ga) = gpu_accum.as_deref_mut() {
            let pad = (max_blur_r as f64 * 3.25 + 16.0).ceil();
            let rx0 = ((sh_min_x - pad).floor() as i64).clamp(0, out_w as i64) as u32;
            let ry0 = ((sh_min_y - pad).floor() as i64).clamp(0, out_h as i64) as u32;
            let rx1 = ((sh_max_x + pad).ceil() as i64).clamp(0, out_w as i64) as u32;
            let ry1 = ((sh_max_y + pad).ceil() as i64).clamp(0, out_h as i64) as u32;
            let rw = rx1.saturating_sub(rx0);
            let rh = ry1.saturating_sub(ry0);
            let use_roi = sh_min_x.is_finite()
                && rw >= 4
                && rh >= 4
                && (rw as u64) * (rh as u64) * 2 < (out_w as u64) * (out_h as u64);
            let roi_shift = if use_roi {
                Affine::translate((-(rx0 as f64), -(ry0 as f64)))
            } else {
                Affine::IDENTITY
            };

            let mut sh_scene = vello::Scene::new();
            for ps in &positioned {
                let span_opacity = ps.seg.span.opacity.clamp(0.0, 1.0);
                let active_sh_slice: &[DropShadow] = match ps.seg.span.drop_shadow.as_ref() {
                    Some(ash) => std::slice::from_ref(ash),
                    None => item.style.drop_shadows.as_slice(),
                };
                for sh_spec in active_sh_slice {
                    if sh_spec.blur > 0.5 {
                        if let Some([r, g, b, a]) = parse_hex_rgba(&sh_spec.color) {
                            let sh_color = Color::from_rgba8(
                                r,
                                g,
                                b,
                                ((a as f32) * 0.65 * span_opacity).round() as u8,
                            );
                            let sh_tr = roi_shift
                                * ps.span_tr
                                * Affine::translate((
                                    sh_spec.offset_x as f64,
                                    sh_spec.offset_y as f64,
                                ));
                            draw_gpu_glyph_runs(&mut sh_scene, cache, &ps.seg.runs, sh_tr, sh_color);
                        }
                    }
                }
            }
            if ga.flush_scene(engine, scene, out_w, out_h).is_ok() {
                let ok = if use_roi {
                    engine
                        .gpu_accum_composite_vello_scene_roi(
                            &sh_scene,
                            out_w,
                            out_h,
                            rx0,
                            ry0,
                            rw,
                            rh,
                            &[rona_core::FilterEffect::Blur { radius: max_blur_r }],
                            item_op,
                        )
                        .is_ok()
                } else {
                    engine
                        .gpu_accum_composite_vello_scene(
                            &sh_scene,
                            out_w,
                            out_h,
                            &[rona_core::FilterEffect::Blur { radius: max_blur_r }],
                            rona_core::BlendMode::Normal,
                            item_op,
                        )
                        .is_ok()
                };
                if ok {
                    blurred_shadows_drawn = true;
                }
            }
        }
    }

    // Pass 2 & 3 (z-ordered): draw inactive words first, then active karaoke words ON TOP
    // so scaled/highlighted active captions never get covered by subsequent words.
    for pass_active in [false, true] {
        for ps in &positioned {
            if ps.is_active != pass_active {
                continue;
            }
            let seg = ps.seg;
            let span_tr = ps.span_tr;
            let seg_bounds = ps.seg_bounds;
            let sw = ps.sw;
            let ink_top = ps.ink_top;
            let ink_bot = ps.ink_bot;

            let span_opacity = (seg.span.opacity * item_op).clamp(0.0, 1.0);
            let pushed_span_layer = span_opacity < 0.999;
            if pushed_span_layer {
                scene.push_layer(
                    Fill::NonZero,
                    Mix::Normal,
                    span_opacity,
                    span_tr,
                    &seg_bounds.inflate(80.0, 80.0),
                );
            }

            if let Some(sp_bg) = seg.span.background.as_ref() {
                let pad_x = sp_bg.padding_x.max(0.0) as f64;
                let pad_y = sp_bg.padding_y.max(0.0) as f64;
                let pill_r = sp_bg.corner_radius.max(0.0) as f64;
                let hl_rect = Rect::new(-pad_x, ink_top - pad_y, sw + pad_x, ink_bot + pad_y);
                let hl_shape = RoundedRect::from_rect(hl_rect, pill_r);
                draw_paint_fill(scene, &sp_bg.paint, Fill::NonZero, span_tr, &hl_shape, hl_rect, 1.0);
            } else if let Some(hl_paint) = seg.span.highlight.as_ref() {
                let pad_x = (seg.font_size as f64 * 0.16).clamp(3.0, 10.0);
                let pad_y = (seg.font_size as f64 * 0.08).clamp(1.5, 6.0);
                let pill_r = (seg.font_size as f64 * 0.28).clamp(4.0, 14.0);
                let hl_rect = Rect::new(-pad_x, ink_top - pad_y, sw + pad_x, ink_bot + pad_y);
                let hl_shape = RoundedRect::from_rect(hl_rect, pill_r);
                draw_paint_fill(scene, hl_paint, Fill::NonZero, span_tr, &hl_shape, hl_rect, 1.0);
            }

            let active_sh_slice: &[DropShadow] = match seg.span.drop_shadow.as_ref() {
                Some(ash) => std::slice::from_ref(ash),
                None => item.style.drop_shadows.as_slice(),
            };
            for sh_spec in active_sh_slice {
                if sh_spec.blur > 0.5 && blurred_shadows_drawn {
                    continue;
                }
                if let Some([r, g, b, a]) = parse_hex_rgba(&sh_spec.color) {
                    let sh_color = Color::from_rgba8(r, g, b, ((a as f32) * 0.65).round() as u8);
                    let mut eff_accum_opt: Option<&mut GpuAccumState<'_>> =
                        if !text_cropped && !pushed_span_layer {
                            gpu_accum.as_deref_mut()
                        } else {
                            None
                        };
                    let eff_accum = &mut eff_accum_opt;
                    draw_blurred_glyph_shadow(
                        scene,
                        &seg.runs,
                        span_tr,
                        sh_spec,
                        sh_color,
                        engine,
                        cache,
                        out_w,
                        out_h,
                        sx_scale,
                        sy_scale,
                        eff_accum,
                    );
                }
            }

            let eff_stroke = seg
                .span
                .stroke
                .as_ref()
                .or(doc.stroke.as_ref())
                .or(item.style.strokes.first());
            if let Some(st) = eff_stroke {
                if st.width > 0.001 && st.align == StrokeAlign::Outside {
                    let vstroke = map_stroke_spec_with_width(st, st.width * 2.0);
                    draw_gpu_glyph_runs_paint(
                        scene,
                        cache,
                        &seg.runs,
                        span_tr,
                        &st.paint,
                        seg_bounds,
                        Some(&vstroke),
                    );
                }
            }

            draw_gpu_glyph_runs_paint(
                scene,
                cache,
                &seg.runs,
                span_tr,
                &seg.span.fill,
                seg_bounds,
                None,
            );

            if let Some(st) = eff_stroke {
                if st.width > 0.001 && st.align != StrokeAlign::Outside {
                    let w = if st.align == StrokeAlign::Inside {
                        st.width * 0.65
                    } else {
                        st.width
                    };
                    let vstroke = map_stroke_spec_with_width(st, w);
                    draw_gpu_glyph_runs_paint(
                        scene,
                        cache,
                        &seg.runs,
                        span_tr,
                        &st.paint,
                        seg_bounds,
                        Some(&vstroke),
                    );
                }
            }

            if seg.span.underline || seg.span.strikethrough {
                let deco_color = match &seg.span.fill {
                    Paint::Solid(hex) => parse_hex_rgba(hex)
                        .map(|[r, g, b, a]| Color::from_rgba8(r, g, b, a))
                        .unwrap_or(Color::WHITE),
                    Paint::LinearGradient { stops, .. }
                    | Paint::RadialGradient { stops, .. }
                    | Paint::ConicGradient { stops, .. } => stops
                        .first()
                        .and_then(|s| parse_hex_rgba(&s.color))
                        .map(|[r, g, b, a]| Color::from_rgba8(r, g, b, a))
                        .unwrap_or(Color::WHITE),
                };
                let thick = (seg.font_size as f64 * 0.07).max(1.5);
                let base_y = seg.font_size as f64 * 0.92;
                if seg.span.underline {
                    let u_rect = Rect::new(0.0, base_y + thick, sw, base_y + thick * 2.0);
                    scene.fill(Fill::NonZero, span_tr, deco_color, None, &u_rect);
                }
                if seg.span.strikethrough {
                    let sy = base_y - seg.font_size as f64 * 0.32;
                    let s_rect = Rect::new(0.0, sy, sw, sy + thick);
                    scene.fill(Fill::NonZero, span_tr, deco_color, None, &s_rect);
                }
            }
            if pushed_span_layer {
                scene.pop_layer();
            }
        }
    }

    if text_cropped {
        scene.pop_layer();
    }
}

pub(crate) fn draw_gpu_glyph_runs(
    scene: &mut vello::Scene,
    cache: &mut VectorCache,
    runs: &[GpuGlyphRun],
    tr: Affine,
    color: Color,
) {
    for run in runs {
        let blob = cache.cached_font_blob(&run.font_bytes);
        let font = FontData::new(blob, run.face_index);
        let glyphs = run.glyphs.iter().map(|g| vello::Glyph {
            id: g.id,
            x: g.x,
            y: g.y,
        });
        scene
            .draw_glyphs(&font)
            .font_size(run.font_size)
            .normalized_coords(&run.normalized_coords)
            .brush(color)
            .transform(tr)
            .draw(Fill::NonZero, glyphs);
    }
}

pub(crate) fn draw_gpu_glyph_runs_paint(
    scene: &mut vello::Scene,
    cache: &mut VectorCache,
    runs: &[GpuGlyphRun],
    tr: Affine,
    paint: &Paint,
    bounds: Rect,
    stroke: Option<&Stroke>,
) {
    match paint {
        Paint::Solid(hex) => {
            if let Some([r, g, b, a]) = parse_hex_rgba(hex) {
                let color = Color::from_rgba8(r, g, b, a);
                for run in runs {
                    let blob = cache.cached_font_blob(&run.font_bytes);
                    let font = FontData::new(blob, run.face_index);
                    let glyphs = run.glyphs.iter().map(|g| vello::Glyph {
                        id: g.id,
                        x: g.x,
                        y: g.y,
                    });
                    let builder = scene
                        .draw_glyphs(&font)
                        .font_size(run.font_size)
                        .normalized_coords(&run.normalized_coords)
                        .brush(color)
                        .transform(tr);
                    if let Some(st) = stroke {
                        builder.draw(st, glyphs);
                    } else {
                        builder.draw(Fill::NonZero, glyphs);
                    }
                }
            }
        }
        _ => {
            if let Some(grad) = paint_to_peniko_gradient(paint, bounds, 1.0) {
                for run in runs {
                    let blob = cache.cached_font_blob(&run.font_bytes);
                    let font = FontData::new(blob, run.face_index);
                    let glyphs = run.glyphs.iter().map(|g| vello::Glyph {
                        id: g.id,
                        x: g.x,
                        y: g.y,
                    });
                    let builder = scene
                        .draw_glyphs(&font)
                        .font_size(run.font_size)
                        .normalized_coords(&run.normalized_coords)
                        .brush(&grad)
                        .transform(tr);
                    if let Some(st) = stroke {
                        builder.draw(st, glyphs);
                    } else {
                        builder.draw(Fill::NonZero, glyphs);
                    }
                }
            }
        }
    }
}

/// Attempts to render a `TextDoc` (including animated karaoke spans) directly via the
/// 100% GPU-resident `GpuGlyphAtlas` (`R8Unorm` shelf-packed texture + 1 instanced draw call),
/// bypassing Vello completely when the text is axis-aligned, solid-filled, unstroked, and unshadowed.
#[allow(clippy::too_many_arguments)]
pub(crate) fn try_draw_text_doc_glyph_atlas(
    item: &RenderItem,
    doc: &ResolvedTextDoc,
    tr: Affine,
    out_w: u32,
    out_h: u32,
    opacity: f32,
    fonts: &mut FontRegistry,
    engine: &GpuEngine,
) -> Result<bool, String> {
    if out_w < 512
        || !item.masks.is_empty()
        || !item.filters.is_empty()
        || item.style.blend_mode != rona_core::BlendMode::Normal
        || item.style.crop.is_some()
        || !item.style.strokes.is_empty()
        || !item.style.drop_shadows.is_empty()
        || !item.style.inner_shadows.is_empty()
        || doc.stroke.is_some()
        || doc.background.is_some()
    {
        return Ok(false);
    }
    let coeffs = tr.as_coeffs();
    // Require axis-aligned (no rotation/skew) and positive uniform/near-uniform scale
    if coeffs[1].abs() > 1e-4 || coeffs[2].abs() > 1e-4 || coeffs[0] <= 1e-3 || coeffs[3] <= 1e-3 {
        return Ok(false);
    }
    if ((coeffs[0] - coeffs[3]).abs() / coeffs[0].max(coeffs[3])) > 0.02 {
        return Ok(false);
    }
    let Paint::Solid(ref base_hex) = doc.fill else {
        return Ok(false);
    };
    let Some(base_rgba) = parse_hex_rgba(base_hex) else {
        return Ok(false);
    };
    for sp in &doc.spans {
        if sp.stroke.is_some()
            || sp.drop_shadow.is_some()
            || sp.background.is_some()
            || sp.rotation_deg.abs() > 0.05
        {
            return Ok(false);
        }
        if !matches!(sp.fill, Paint::Solid(_)) {
            return Ok(false);
        }
    }

    let layout = layout_text_doc_lines(doc, fonts);
    if layout.lines.is_empty() {
        return Ok(true);
    }
    let mw = doc
        .max_width
        .filter(|w| *w > 1.0)
        .map(|w| w as f64)
        .unwrap_or(layout.max_line_w)
        .max(1.0);
    let total_h = layout.block_h.max(1.0);
    let x0 = -mw * 0.5;
    let y0 = match doc.vertical_align {
        VerticalAlign::Top => -total_h * 0.5,
        VerticalAlign::Middle => -total_h * 0.5,
        VerticalAlign::Bottom => -total_h * 0.5,
    };

    let mut cmds: Vec<crate::gpu::glyph_atlas::GlyphAtlasDrawCmd<'_>> = Vec::new();
    let mut cursor_y = y0;
    for line in &layout.lines {
        let line_x0 = match doc.align {
            TextAlign::Left | TextAlign::Justify => x0,
            TextAlign::Center => x0 + (mw - line.width) * 0.5,
            TextAlign::Right => x0 + (mw - line.width),
        };
        let mut cursor_x = line_x0;
        for seg in &line.segments {
            let baseline_off = ((line.max_font_size - seg.font_size) as f64) * 0.80;
            let sw = seg.width.max(1.0);
            let seg_baseline = seg
                .runs
                .first()
                .and_then(|r| r.glyphs.first())
                .map(|g| g.y as f64)
                .unwrap_or(seg.font_size as f64 * 0.82);
            let (seg_asc, seg_desc) = seg_vertical_extents(seg);
            let ink_top = seg_baseline - seg_asc;
            let ink_bot = seg_baseline + seg_desc;

            let base_span_tr = tr
                * Affine::translate((
                    cursor_x + seg.span.offset_x as f64,
                    cursor_y + baseline_off + seg.span.offset_y as f64,
                ));
            let pop_scale = seg.span.scale.max(0.1) as f64;
            let span_tr = if (pop_scale - 1.0).abs() > 0.001 {
                let cx = sw * 0.5;
                let cy = (ink_top + ink_bot) * 0.5;
                base_span_tr
                    * Affine::translate((cx, cy))
                    * Affine::scale(pop_scale)
                    * Affine::translate((-cx, -cy))
            } else {
                base_span_tr
            };

            let sc = span_tr.as_coeffs();
            let eff_scale = ((sc[0].abs() + sc[3].abs()) * 0.5) as f32;
            let rgba = match &seg.span.fill {
                Paint::Solid(hex) => parse_hex_rgba(hex).unwrap_or(base_rgba),
                _ => base_rgba,
            };
            let span_op = (opacity * seg.span.opacity).clamp(0.0, 1.0);
            let color = [
                rgba[0] as f32 / 255.0,
                rgba[1] as f32 / 255.0,
                rgba[2] as f32 / 255.0,
                (rgba[3] as f32 / 255.0) * span_op,
            ];
            for run in &seg.runs {
                let scaled_fs = run.font_size * eff_scale;
                for g in &run.glyphs {
                    let pt = span_tr * vello::kurbo::Point::new(g.x as f64, g.y as f64);
                    cmds.push(crate::gpu::glyph_atlas::GlyphAtlasDrawCmd {
                        font_bytes: run.font_bytes.as_slice(),
                        face_index: run.face_index,
                        glyph_id: g.id,
                        font_size: scaled_fs,
                        x: pt.x as f32,
                        y: pt.y as f32,
                        color,
                    });
                }
            }
            cursor_x += seg.width;
        }
        cursor_y += line.height;
    }

    engine.gpu_accum_draw_glyph_atlas(out_w, out_h, &cmds)?;
    Ok(true)
}
