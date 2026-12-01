use crate::cache::LruCache;
use crate::shapes::{
    draw_blurred_glyph_shadow, draw_paint_fill, effective_crop_bounds, map_stroke_spec_with_width,
    paint_to_peniko_gradient,
};
use crate::{gpu, text, with_text_renderer, GpuGlyphRun, TextStyleSpec, MAX_LINE_HEIGHT, MIN_LINE_HEIGHT};
use rona_core::{
    parse_hex_rgba, DropShadow, Paint, RenderItem, ResolvedTextDoc, ResolvedTextSpan, StrokeAlign,
    TextAlign, TextBackgroundMode,
};
use std::sync::{Arc, Mutex, OnceLock};
use vello::kurbo::{self, Affine, BezPath, Rect, RoundedRect, Stroke};
use vello::peniko::{Blob, Color, Fill, FontData, Mix};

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

pub(crate) fn layout_text_doc_lines<'a>(
    doc: &'a ResolvedTextDoc,
    text_renderer: &mut Option<&mut text::TextRenderer>,
) -> TextDocLayout<'a> {
    let base_fam = if doc.font_family.trim().is_empty() {
        "sans-serif"
    } else {
        doc.font_family.as_str()
    };
    let base_size = doc.font_size.max(1.0);
    let lh_mul = doc.line_height.clamp(MIN_LINE_HEIGHT, MAX_LINE_HEIGHT);
    let default_line_h = (base_size * lh_mul) as f64;
    let total_chars: usize = doc.spans.iter().map(|s| s.text.chars().count()).sum();
    let mut remaining_chars =
        ((total_chars as f32) * doc.text_reveal.clamp(0.0, 1.0)).round() as usize;
    let max_w = doc.wrap_width.filter(|w| *w > 1.0).map(|w| w as f64);

    let mut lines: Vec<TextDocLine<'a>> = vec![TextDocLine {
        segments: Vec::new(),
        width: 0.0,
        height: default_line_h,
        max_font_size: base_size,
    }];

    let _ = with_text_renderer(text_renderer, |tr_lock| {
        let mut shape_seg = |txt: &str, s_fam: &str, s_size: f32, s_wt: u16, italic: bool| {
            tr_lock.shape_for_gpu_with_spacing(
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
                doc.letter_spacing,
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
            let s_size = span.font_size.max(1.0);
            let s_wt = span.font_weight;

            for (part_idx, part) in shown_span.split('\n').enumerate() {
                if part_idx > 0 {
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
                    if doc.ellipsis {
                        // Single-line ellipsis truncation when text exceeds wrap_width
                        let cur_line_w = lines.last().unwrap().width;
                        let (m_full, runs_full) =
                            shape_seg(part, s_fam, s_size, s_wt, span.italic);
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
    });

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

pub(crate) struct LineInkSpan {
    idx: usize,
    top: f64,
    bot: f64,
}

/// Menghitung batas tinta vertikal eksak `(vis_top, vis_bot, per_line_inks)` dari baseline glyph
/// yang sebenarnya, sehingga padding atas/bawah kotak latar & pusat rotasi sejajar dengan huruf.
pub(crate) fn compute_text_doc_visual_metrics(layout: &TextDocLayout<'_>) -> (f64, f64, Vec<LineInkSpan>) {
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
                let fs = seg.font_size.max(1.0) as f64;
                l_top = l_top.min(base_y - fs * 0.76);
                l_bot = l_bot.max(base_y + fs * 0.24);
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

#[allow(clippy::too_many_arguments)]
pub(crate) fn draw_text_doc_into_scene(
    scene: &mut vello::Scene,
    tr: Affine,
    item: &RenderItem,
    doc: &ResolvedTextDoc,
    runner: Option<&gpu::WgpuShaderRunner>,
    text_renderer: &mut Option<&mut text::TextRenderer>,
    sx_scale: f32,
    sy_scale: f32,
) {
    let layout = layout_text_doc_lines(doc, text_renderer);
    let has_any_segment = layout.lines.iter().any(|l| !l.segments.is_empty());
    if !has_any_segment {
        return;
    }

    let (vis_top, vis_bot, line_inks) = compute_text_doc_visual_metrics(&layout);
    let vis_h = (vis_bot - vis_top).max(1.0);
    let vis_mid_y = (vis_top + vis_bot) * 0.5;
    let mw = layout.max_line_w.max(1.0);
    // Pusat horizontal & vertikal selalu terkunci di (0, 0) agar poros rotasi & gizmo tidak bergeser saat rata kiri/kanan
    let x0 = -mw * 0.5;
    let y0 = -vis_mid_y;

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

    // Text background (Box or PerLine rounded box behind text)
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
                // Kumpulkan kotak tiap baris non-kosong memakai batas tinta eksak + sambungan titik tengah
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
                    };
                    boxes.push(LineBox {
                        idx: ink.idx,
                        x0: lx - px,
                        x1: lx + lw + px,
                        y0: y_top,
                        y1: y_bot,
                    });
                }
                if !boxes.is_empty() {

                    let mut union_rect = Rect::new(
                        boxes[0].x0,
                        boxes[0].y0,
                        boxes[0].x1,
                        boxes[0].y1,
                    );
                    for b in &boxes[1..] {
                        union_rect = union_rect.union(Rect::new(b.x0, b.y0, b.x1, b.y1));
                    }

                    // Untuk warna solid semi-transparan, bungkus dalam 1 layer opacity agar sambungan antar baris tidak menumpuk/gelap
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
                        scene.push_layer(Fill::NonZero, Mix::Normal, layer_a, tr, &union_rect.inflate(2.0, 2.0));
                        Paint::Solid(format!("#{r:02X}{g:02X}{b:02X}FF"))
                    } else {
                        bg.paint.clone()
                    };

                    const KAPPA: f64 = 0.5522847498;

                    // 1. Gambar tiap baris dengan radius sudut cembung hanya di sudut luar yang menonjol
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

                        // Overlap 0.5px ke baris bawah agar tidak ada garis rambut subpixel
                        let y1_draw = if next.is_some() { b.y1 + 0.5 } else { b.y1 };
                        let rect = Rect::new(b.x0, b.y0, b.x1, y1_draw);
                        let shape = RoundedRect::from_rect(
                            rect,
                            kurbo::RoundedRectRadii::new(r_tl, r_tr, r_br, r_bl),
                        );
                        draw_paint_fill(scene, &fill_paint, Fill::NonZero, tr, &shape, union_rect, 1.0);
                    }

                    // 2. Gambar fillet cekung (melengkung keluar) di setiap sudut pertemuan dua baris yang beda lebar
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

                            // Sisi kiri: fillet cekung
                            let dl = (a.x0 - b.x0).abs();
                            if dl > 1.0 {
                                let r = if a.x0 > b.x0 {
                                    // Atas lebih sempit -> lengkungan menghadap kiri-atas di (a.x0, y_seam)
                                    rx.min(dl * 0.5).min(ha * 0.5)
                                } else {
                                    // Bawah lebih sempit -> lengkungan menghadap kiri-bawah di (b.x0, y_seam)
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
                                    draw_paint_fill(scene, &fill_paint, Fill::NonZero, tr, &p, union_rect, 1.0);
                                }
                            }

                            // Sisi kanan: fillet cekung
                            let dr = (a.x1 - b.x1).abs();
                            if dr > 1.0 {
                                let r = if a.x1 < b.x1 {
                                    // Atas lebih sempit -> lengkungan menghadap kanan-atas di (a.x1, y_seam)
                                    rx.min(dr * 0.5).min(ha * 0.5)
                                } else {
                                    // Bawah lebih sempit -> lengkungan menghadap kanan-bawah di (b.x1, y_seam)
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
                                    draw_paint_fill(scene, &fill_paint, Fill::NonZero, tr, &p, union_rect, 1.0);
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
            let ink_top = seg_baseline - seg.font_size as f64 * 0.76;
            let ink_bot = seg_baseline + seg.font_size as f64 * 0.24;

            let base_span_tr = tr
                * Affine::translate((
                    cursor_x + seg.span.offset_x as f64,
                    cursor_y + baseline_off + seg.span.offset_y as f64,
                ));
            // Per-span karaoke scale pop & rotation around visual ink center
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
            let seg_bounds = Rect::new(0.0, 0.0, sw, sh);

            let span_opacity = seg.span.opacity.clamp(0.0, 1.0);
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

            // Per-span custom background (padding/radius penuh) atau fallback highlight pill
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

            // Drop shadows (pakai bayangan khusus kata aktif bila diset, kalau tidak pakai bayangan pasif)
            let active_sh_slice: &[DropShadow] = match seg.span.drop_shadow.as_ref() {
                Some(ash) => std::slice::from_ref(ash),
                None => item.style.drop_shadows.as_slice(),
            };
            for sh_spec in active_sh_slice {
                if let Some([r, g, b, a]) = parse_hex_rgba(&sh_spec.color) {
                    let sh_color = Color::from_rgba8(r, g, b, ((a as f32) * 0.65).round() as u8);
                    draw_blurred_glyph_shadow(
                        scene,
                        &seg.runs,
                        seg_bounds,
                        span_tr,
                        sh_spec,
                        sh_color,
                        runner,
                        sx_scale,
                        sy_scale,
                    );
                }
            }

            let eff_stroke = seg.span.stroke.as_ref().or(doc.stroke.as_ref()).or(item.style.strokes.first());
            if let Some(st) = eff_stroke {
                if st.width > 0.001 && st.align == StrokeAlign::Outside {
                    let vstroke = map_stroke_spec_with_width(st, st.width * 2.0);
                    draw_gpu_glyph_runs_paint(
                        scene,
                        &seg.runs,
                        span_tr,
                        &st.paint,
                        seg_bounds,
                        Some(&vstroke),
                    );
                }
            }

            draw_gpu_glyph_runs_paint(scene, &seg.runs, span_tr, &seg.span.fill, seg_bounds, None);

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
            cursor_x += seg.width;
        }
        cursor_y += line.height;
    }

    if text_cropped {
        scene.pop_layer();
    }
}

pub(crate) fn cached_font_blob(font_bytes: &Arc<Vec<u8>>) -> Blob<u8> {
    static BLOB_CACHE: OnceLock<Mutex<LruCache<Blob<u8>>>> = OnceLock::new();
    let cache = BLOB_CACHE.get_or_init(|| Mutex::new(LruCache::new(128, 128 * 1024 * 1024)));
    let key = Arc::as_ptr(font_bytes) as u64;
    if let Ok(mut guard) = cache.lock() {
        if let Some(hit) = guard.get(key) {
            return hit;
        }
        let blob = Blob::new(font_bytes.clone());
        guard.insert(key, font_bytes.len(), blob.clone());
        return blob;
    }
    Blob::new(font_bytes.clone())
}

pub(crate) fn draw_gpu_glyph_runs(
    scene: &mut vello::Scene,
    runs: &[GpuGlyphRun],
    tr: Affine,
    color: Color,
) {
    for run in runs {
        let blob = cached_font_blob(&run.font_bytes);
        let font = FontData::new(blob, run.face_index);
        let glyphs = run.glyphs.iter().map(|g| vello::Glyph {
            id: g.id,
            x: g.x,
            y: g.y,
        });
        scene
            .draw_glyphs(&font)
            .font_size(run.font_size)
            .brush(color)
            .transform(tr)
            .draw(Fill::NonZero, glyphs);
    }
}

pub(crate) fn draw_gpu_glyph_runs_paint(
    scene: &mut vello::Scene,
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
                    let blob = cached_font_blob(&run.font_bytes);
                    let font = FontData::new(blob, run.face_index);
                    let glyphs = run.glyphs.iter().map(|g| vello::Glyph {
                        id: g.id,
                        x: g.x,
                        y: g.y,
                    });
                    let builder = scene
                        .draw_glyphs(&font)
                        .font_size(run.font_size)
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
                    let blob = cached_font_blob(&run.font_bytes);
                    let font = FontData::new(blob, run.face_index);
                    let glyphs = run.glyphs.iter().map(|g| vello::Glyph {
                        id: g.id,
                        x: g.x,
                        y: g.y,
                    });
                    let builder = scene
                        .draw_glyphs(&font)
                        .font_size(run.font_size)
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

pub(crate) fn parse_svg_path_cached(d: &str) -> Option<Arc<BezPath>> {
    use std::hash::{Hash, Hasher};
    static CACHE: OnceLock<Mutex<LruCache<Arc<BezPath>>>> = OnceLock::new();
    let mut h = std::collections::hash_map::DefaultHasher::new();
    d.hash(&mut h);
    d.len().hash(&mut h);
    let key = h.finish();
    let cache = CACHE.get_or_init(|| Mutex::new(LruCache::new(512, 16 * 1024 * 1024)));
    if let Ok(mut guard) = cache.lock() {
        if let Some(p) = guard.get(key) {
            return Some(p);
        }
    }
    let parsed = Arc::new(BezPath::from_svg(d).ok()?);
    if let Ok(mut guard) = cache.lock() {
        guard.insert(key, d.len().max(64), Arc::clone(&parsed));
    }
    Some(parsed)
}
