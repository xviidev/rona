use crate::text::fonts::FontRegistry;
use vello::kurbo::Shape;
use rona_core::{
    evaluate_scene, parse_hex_rgba, BlendMode, EvalContext, FillRule, LineCap, LineJoin, Paint,
    RenderItem, RenderPlan, ResolvedContent, ResolvedShadow, ResolvedShapeGeometry, ResolvedStroke,
    Package, Scene, TextAlign, TextBackgroundMode, TextOverflow,
};

/// Mengekspor `RenderPlan` hasil `evaluate_rona` menjadi string SVG standar.
pub fn render_plan_to_svg(
    width: u32,
    height: u32,
    bg_hex: Option<&str>,
    plan: &RenderPlan,
    elements: &[Package],
) -> String {
    render_items_to_svg(width, height, bg_hex, &plan.items, elements)
}

/// Mengekspor slice `RenderItem` menjadi string SVG standar.
pub fn render_items_to_svg(
    width: u32,
    height: u32,
    bg_hex: Option<&str>,
    items: &[RenderItem],
    elements: &[Package],
) -> String {
    render_items_to_svg_with_fonts(width, height, bg_hex, items, elements, &[])
}

/// Mengekspor slice `RenderItem` menjadi string SVG standar dengan dukungan custom font untuk pengukuran teks.
pub fn render_items_to_svg_with_fonts(
    width: u32,
    height: u32,
    bg_hex: Option<&str>,
    items: &[RenderItem],
    elements: &[Package],
    custom_fonts: &[&[u8]],
) -> String {
    render_items_to_svg_with_fonts_inner(width, height, bg_hex, items, elements, custom_fonts)
}

/// Sama seperti `render_items_to_svg_with_fonts`, dengan dukungan `CustomNodeRenderer` untuk `ResolvedNodeBody::Custom`.
pub fn render_plan_to_svg_with_registry(
    plan: &RenderPlan,
    width: u32,
    height: u32,
    bg_hex: Option<&str>,
    elements: &[Package],
    fonts: &mut FontRegistry,
) -> String {
    let w = width.max(1);
    let h = height.max(1);
    let mut defs = String::new();
    let mut grad_idx = 0usize;
    let body_svg = render_items_to_svg_inner(
        w,
        h,
        bg_hex,
        &plan.items,
        elements,
        fonts,
        &mut defs,
        &mut grad_idx,
    );
    let defs_tag = if defs.is_empty() {
        String::new()
    } else {
        format!("<defs>{}</defs>", defs)
    };
    format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{}\" height=\"{}\" viewBox=\"0 0 {} {}\">{}{}</svg>",
        w, h, w, h, defs_tag, body_svg
    )
}

fn render_items_to_svg_with_fonts_inner(
    width: u32,
    height: u32,
    bg_hex: Option<&str>,
    items: &[RenderItem],
    elements: &[Package],
    custom_fonts: &[&[u8]],
) -> String {
    let mut fonts = FontRegistry::new();
    for &bytes in custom_fonts {
        fonts.load_font_bytes(bytes);
    }
    let w = width.max(1);
    let h = height.max(1);
    let mut defs = String::new();
    let mut grad_idx = 0usize;
    let body_svg = render_items_to_svg_inner(
        w,
        h,
        bg_hex,
        items,
        elements,
        &mut fonts,
        &mut defs,
        &mut grad_idx,
    );
    let defs_tag = if defs.is_empty() {
        String::new()
    } else {
        format!("<defs>{}</defs>", defs)
    };
    format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{}\" height=\"{}\" viewBox=\"0 0 {} {}\">{}{}</svg>",
        w, h, w, h, defs_tag, body_svg
    )
}

fn svg_blend_mode_attr(mode: BlendMode) -> &'static str {
    match mode {
        BlendMode::Normal => "",
        BlendMode::Multiply => " style=\"mix-blend-mode:multiply\"",
        BlendMode::Screen => " style=\"mix-blend-mode:screen\"",
        BlendMode::Overlay => " style=\"mix-blend-mode:overlay\"",
        BlendMode::Darken => " style=\"mix-blend-mode:darken\"",
        BlendMode::Lighten => " style=\"mix-blend-mode:lighten\"",
        BlendMode::ColorDodge => " style=\"mix-blend-mode:color-dodge\"",
        BlendMode::ColorBurn => " style=\"mix-blend-mode:color-burn\"",
        BlendMode::HardLight => " style=\"mix-blend-mode:hard-light\"",
        BlendMode::SoftLight => " style=\"mix-blend-mode:soft-light\"",
        BlendMode::Difference => " style=\"mix-blend-mode:difference\"",
        BlendMode::Exclusion => " style=\"mix-blend-mode:exclusion\"",
        BlendMode::Hue => " style=\"mix-blend-mode:hue\"",
        BlendMode::Saturation => " style=\"mix-blend-mode:saturation\"",
        BlendMode::Color => " style=\"mix-blend-mode:color\"",
        BlendMode::Luminosity => " style=\"mix-blend-mode:luminosity\"",
        BlendMode::PlusLighter => " style=\"mix-blend-mode:plus-lighter\"",
    }
}

fn svg_item_bounds_size(
    item: &RenderItem,
    _canvas_w: u32,
    _elements: &[Package],
    fonts: &mut FontRegistry,
) -> (f32, f32) {
    let lbw = item.local_bounds.width();
    let lbh = item.local_bounds.height();
    match &item.content {
        ResolvedContent::Shape(ResolvedShapeGeometry::Rect)
        | ResolvedContent::Shape(ResolvedShapeGeometry::Ellipse)
        | ResolvedContent::Shape(ResolvedShapeGeometry::Polygon { .. })
        | ResolvedContent::Image { .. }
        | ResolvedContent::Video { .. } => (lbw, lbh),
        ResolvedContent::Shape(ResolvedShapeGeometry::Line { from, to }) => {
            ((to.x - from.x).abs(), (to.y - from.y).abs())
        }
        ResolvedContent::Shape(ResolvedShapeGeometry::Path { d, view_box, .. }) => {
            if view_box.is_some() {
                (lbw, lbh)
            } else {
                vello::kurbo::BezPath::from_svg(d)
                    .ok()
                    .map(|p| {
                        let bb = p.bounding_box();
                        (bb.width() as f32, bb.height() as f32)
                    })
                    .unwrap_or((lbw, lbh))
            }
        }
        ResolvedContent::Text(doc) => {
            let (w, h) = crate::text::layout::cached_text_doc_bounds(doc, fonts);
            (w as f32, h as f32)
        }
        _ => (lbw, lbh),
    }
}

#[allow(clippy::too_many_arguments)]
fn render_items_to_svg_inner(
    w: u32,
    h: u32,
    bg_hex: Option<&str>,
    items: &[RenderItem],
    elements: &[Package],
    fonts: &mut FontRegistry,
    mut defs: &mut String,
    mut grad_idx: &mut usize,
) -> String {
    let cx = w as f32 * 0.5;
    let cy = h as f32 * 0.5;

    let mut body_svg = if let Some(bg) = bg_hex {
        let (bg_rgb, bg_op) = split_hex_color_opacity(bg);
        let op_attr = bg_op
            .map(|a| format!(" fill-opacity=\"{:.3}\"", a))
            .unwrap_or_default();
        format!(
            "<rect x=\"0\" y=\"0\" width=\"{}\" height=\"{}\" fill=\"{}\"{}/>",
            w, h, bg_rgb, op_attr
        )
    } else {
        String::new()
    };

    for item in items {
        let op = item.opacity.clamp(0.0, 1.0);
        if op <= 0.005 {
            continue;
        }
        let lx = cx + item.world_pos.x;
        let ly = cy + item.world_pos.y;
        let sx = item.scale.x;
        let sy = item.scale.y;
        let rot = item.rotation;
        let mut transform = format!("translate({:.2},{:.2}) rotate({:.2})", lx, ly, rot);
        if item.skew.x.abs() > 0.01 {
            transform.push_str(&format!(" skewX({:.2})", item.skew.x));
        }
        if item.skew.y.abs() > 0.01 {
            transform.push_str(&format!(" skewY({:.2})", item.skew.y));
        }
        transform.push_str(&format!(" scale({:.4},{:.4})", sx, sy));
        if (item.anchor.x - 0.5).abs() > 0.01 || (item.anchor.y - 0.5).abs() > 0.01 {
            let (bw, bh) = svg_item_bounds_size(item, w, elements, fonts);
            transform.push_str(&format!(
                " translate({:.2},{:.2})",
                -(item.anchor.x - 0.5) * bw,
                -(item.anchor.y - 0.5) * bh
            ));
        }

        let filter_attr = build_svg_filter_attr(
            &item.style.shadows,
            &mut defs,
            &mut grad_idx,
        );
        let blend_attr = svg_blend_mode_attr(item.style.blend_mode);

        let primary_fill: Option<&Paint> = item.style.fills.first().map(|b| b);
        let primary_stroke: Option<&ResolvedStroke> = item.style.strokes.first();
        match &item.content {
            ResolvedContent::Shape(ResolvedShapeGeometry::Rect) => {
                let width = &item.local_bounds.width();
                let height = &item.local_bounds.height();
                let st_attr = format_stroke_spec(primary_stroke, &mut defs, &mut grad_idx);
                let fill_attr = format_fill_attr(primary_fill, &mut defs, &mut grad_idx);
                let eff_cr = item.style.corners.radius;
                let [r_tl, r_tr, r_br, r_bl] = eff_cr;
                let smoothing = item.style.corners.smoothing;
                let shape_el = if smoothing < 0.005
                    && (r_tl - r_tr).abs() < 0.05
                    && (r_tl - r_br).abs() < 0.05
                    && (r_tl - r_bl).abs() < 0.05
                {
                    format!(
                        "<rect x=\"{:.2}\" y=\"{:.2}\" width=\"{:.2}\" height=\"{:.2}\" rx=\"{:.2}\" {} {}/>",
                        -width * 0.5, -height * 0.5, width, height, r_tl.max(0.0), fill_attr, st_attr
                    )
                } else {
                    let d = rounded_rect_path(*width, *height, eff_cr, smoothing);
                    format!("<path d=\"{}\" {} {}/>", d, fill_attr, st_attr)
                };
                body_svg.push_str(&format!(
                    "<g transform=\"{}\" opacity=\"{:.3}\"{}{}>{}</g>",
                    transform, op, filter_attr, blend_attr, shape_el
                ));
            }
            ResolvedContent::Shape(ResolvedShapeGeometry::Ellipse) => {
                let rx_v = (item.local_bounds.width() * 0.5).max(0.0);
                let ry_v = (item.local_bounds.height() * 0.5).max(0.0);
                let rx = &rx_v;
                let ry = &ry_v;
                let st_attr = format_stroke_spec(primary_stroke, &mut defs, &mut grad_idx);
                let fill_attr = format_fill_attr(primary_fill, &mut defs, &mut grad_idx);
                body_svg.push_str(&format!(
                    "<g transform=\"{}\" opacity=\"{:.3}\"{}{}><ellipse cx=\"0\" cy=\"0\" rx=\"{:.2}\" ry=\"{:.2}\" {} {}/></g>",
                    transform, op, filter_attr, blend_attr, rx, ry, fill_attr, st_attr
                ));
            }
            ResolvedContent::Shape(ResolvedShapeGeometry::Polygon {
                sides,
                inner_radius,
                corner_rounding,
            }) => {
                let radius_v = (item.local_bounds.width().min(item.local_bounds.height()) * 0.5).max(0.0);
                let radius = &radius_v;
                let st_attr = format_stroke_spec(primary_stroke, &mut defs, &mut grad_idx);
                let fill_attr = format_fill_attr(primary_fill, &mut defs, &mut grad_idx);
                let count = (*sides).max(3);
                let raw_pts: Vec<[f32; 2]> = if let Some(ir) = inner_radius {
                    let total = count * 2;
                    (0..total)
                        .map(|i| {
                            let r = if i % 2 == 0 { *radius } else { *ir };
                            let a = -std::f32::consts::FRAC_PI_2
                                + (i as f32 / (total as f32)) * std::f32::consts::TAU;
                            [r * a.cos(), r * a.sin()]
                        })
                        .collect()
                } else {
                    (0..count)
                        .map(|i| {
                            let a = -std::f32::consts::FRAC_PI_2
                                + (i as f32 / (count as f32)) * std::f32::consts::TAU;
                            [radius * a.cos(), radius * a.sin()]
                        })
                        .collect()
                };
                let shape_el = if *corner_rounding > 0.01 && raw_pts.len() >= 3 {
                    let d = rounded_polygon_path(&raw_pts, *corner_rounding);
                    format!("<path d=\"{}\" {} {}/>", d, fill_attr, st_attr)
                } else {
                    let pts = raw_pts
                        .iter()
                        .map(|p| format!("{:.2},{:.2}", p[0], p[1]))
                        .collect::<Vec<_>>()
                        .join(" ");
                    format!(
                        "<polygon points=\"{}\" {} {}/>",
                        pts, fill_attr, st_attr
                    )
                };
                body_svg.push_str(&format!(
                    "<g transform=\"{}\" opacity=\"{:.3}\"{}{}>{}</g>",
                    transform, op, filter_attr, blend_attr, shape_el
                ));
            }
            ResolvedContent::Shape(ResolvedShapeGeometry::Line { from, to }) => {

                let st_attr = format_stroke_spec(primary_stroke, &mut defs, &mut grad_idx);
                body_svg.push_str(&format!(
                    "<g transform=\"{}\" opacity=\"{:.3}\"{}{}><line x1=\"{:.2}\" y1=\"{:.2}\" x2=\"{:.2}\" y2=\"{:.2}\" {}/></g>",
                    transform, op, filter_attr, blend_attr, from.x, from.y, to.x, to.y, st_attr
                ));
            }
            ResolvedContent::Shape(ResolvedShapeGeometry::Path {
                d,
                view_box,
                trim_start,
                trim_end,
                trim_offset,
                fill_rule,
                ..
            }) => {
                let is_trimmed = *trim_start > 0.001 || *trim_end < 0.999;
                let st_attr = format_stroke_spec_ex(
                    primary_stroke,
                    &mut defs,
                    &mut grad_idx,
                    !is_trimmed,
                );
                let fill_attr = format_fill_attr(primary_fill, &mut defs, &mut grad_idx);
                let rule = match fill_rule {
                    FillRule::EvenOdd => "evenodd",
                    FillRule::NonZero => "nonzero",
                };
                let trim_attr = if is_trimmed {
                    let s = trim_start.clamp(0.0, 1.0);
                    let e = trim_end.clamp(s, 1.0);
                    let span = e - s;
                    if span <= 1e-4 {
                        " pathLength=\"100\" stroke-dasharray=\"0 100\"".to_string()
                    } else {
                        let len = span * 100.0;
                        let off = -((s + trim_offset) * 100.0);
                        format!(
                            " pathLength=\"100\" stroke-dasharray=\"{:.2} 100\" stroke-dashoffset=\"{:.2}\"",
                            len, off
                        )
                    }
                } else {
                    String::new()
                };
                let path_center_attr = if let Some([vx, vy, vw, vh]) = view_box {
                    if *vw > 1e-3 && *vh > 1e-3 {
                        let sx = item.local_bounds.width() / *vw;
                        let sy = item.local_bounds.height() / *vh;
                        format!(
                            " transform=\"scale({:.4} {:.4}) translate({:.3} {:.3})\"",
                            sx,
                            sy,
                            -(*vx + *vw * 0.5),
                            -(*vy + *vh * 0.5)
                        )
                    } else {
                        String::new()
                    }
                } else {
                    vello::kurbo::BezPath::from_svg(d)
                        .ok()
                        .map(|p| {
                            let c = p.bounding_box().center();
                            if c.x.abs() > 1e-3 || c.y.abs() > 1e-3 {
                                format!(" transform=\"translate({:.3} {:.3})\"", -c.x, -c.y)
                            } else {
                                String::new()
                            }
                        })
                        .unwrap_or_default()
                };
                body_svg.push_str(&format!(
                    "<g transform=\"{}\" opacity=\"{:.3}\"{}{}>\
<path{} d=\"{}\" {} fill-rule=\"{}\" {}{}/></g>",
                    transform, op, filter_attr, blend_attr, path_center_attr, xml_escape(d), fill_attr, rule, st_attr, trim_attr
                ));
            }
            ResolvedContent::Text(doc) => {
                let base_fam = if doc.font_family.trim().is_empty() {
                    "sans-serif"
                } else {
                    doc.font_family.as_str()
                };
                let raw_base_size = doc.font_size.max(1.0);
                let lh_mul = doc
                    .line_height
                    .clamp(crate::MIN_LINE_HEIGHT, crate::MAX_LINE_HEIGHT);
                let total_chars: usize = doc.spans.iter().map(|s| s.text.chars().count()).sum();
                let mut remaining_chars =
                    ((total_chars as f32) * doc.text_reveal.clamp(0.0, 1.0)).round() as usize;
                let max_chars = if doc.overflow == TextOverflow::ShrinkToFit
                    && doc.max_height.is_none()
                {
                    None
                } else {
                    doc.max_width
                        .filter(|w| *w > raw_base_size)
                        .map(|w| ((w / (raw_base_size * 0.56)).floor() as usize).max(1))
                };

                // Split revealed spans into lines respecting \n, max_width, and overflow
                let mut wrapped_lines: Vec<Vec<(usize, String)>> = vec![Vec::new()];
                let mut cur_line_chars = 0usize;
                for (si, span) in doc.spans.iter().enumerate() {
                    if remaining_chars == 0 {
                        break;
                    }
                    let shown_span: String = span.text.chars().take(remaining_chars).collect();
                    remaining_chars = remaining_chars.saturating_sub(shown_span.chars().count());
                    for (part_i, part) in shown_span.split('\n').enumerate() {
                        if part_i > 0 {
                            wrapped_lines.push(Vec::new());
                            cur_line_chars = 0;
                        }
                        if part.is_empty() {
                            continue;
                        }
                        if let Some(limit) = max_chars {
                            if doc.overflow == TextOverflow::Ellipsis {
                                let pc = part.chars().count();
                                if cur_line_chars + pc > limit {
                                    let avail = limit.saturating_sub(cur_line_chars);
                                    let trunc: String =
                                        part.chars().take(avail.saturating_sub(3)).collect();
                                    wrapped_lines
                                        .last_mut()
                                        .unwrap()
                                        .push((si, format!("{trunc}...")));
                                    remaining_chars = 0;
                                    break;
                                }
                                wrapped_lines
                                    .last_mut()
                                    .unwrap()
                                    .push((si, part.to_string()));
                                cur_line_chars += pc;
                                continue;
                            }
                            let mut buf = String::new();
                            for word in part.split_inclusive(' ') {
                                let wc = word.chars().count();
                                if cur_line_chars > 0 && cur_line_chars + wc > limit {
                                    if !buf.is_empty() {
                                        wrapped_lines
                                            .last_mut()
                                            .unwrap()
                                            .push((si, std::mem::take(&mut buf)));
                                    }
                                    wrapped_lines.push(Vec::new());
                                    cur_line_chars = 0;
                                }
                                buf.push_str(word);
                                cur_line_chars += wc;
                            }
                            if !buf.is_empty() {
                                wrapped_lines.last_mut().unwrap().push((si, buf));
                            }
                        } else {
                            wrapped_lines
                                .last_mut()
                                .unwrap()
                                .push((si, part.to_string()));
                        }
                    }
                }

                let has_text = wrapped_lines.iter().any(|l| !l.is_empty());
                if !has_text {
                    continue;
                }

                // Compute per-segment and per-line widths using cosmic-text measurement
                let mut line_seg_widths: Vec<Vec<f32>> = Vec::with_capacity(wrapped_lines.len());
                let mut line_widths: Vec<f32> = Vec::with_capacity(wrapped_lines.len());
                for line_parts in &wrapped_lines {
                    let mut seg_ws = Vec::with_capacity(line_parts.len());
                    let mut lw = 0.0_f32;
                    for (si, seg_text) in line_parts {
                        let span = &doc.spans[*si];
                        let s_fam = if span.font_family.trim().is_empty() {
                            base_fam
                        } else {
                            span.font_family.as_str()
                        };
                        let s_size = span.font_size.max(1.0);
                        let m = fonts.measure_text(&crate::TextStyleSpec {
                            text: seg_text,
                            font_family: s_fam,
                            font_size: s_size,
                            line_height: doc.line_height,
                            font_weight: span.font_weight,
                            italic: span.italic,
                            align: TextAlign::Left,
                            wrap_width: None,
                            color_rgba: [255, 255, 255, 255],
                        });
                        let sw = if m.width > 0.5 {
                            m.width + (seg_text.chars().count().saturating_sub(1) as f32) * doc.letter_spacing
                        } else {
                            seg_text.chars().count() as f32 * s_size * 0.56
                        };
                        seg_ws.push(sw.max(0.0));
                        lw += sw.max(0.0);
                    }
                    line_widths.push(lw);
                    line_seg_widths.push(seg_ws);
                }

                let raw_max_line_w = line_widths.iter().copied().fold(0.0_f32, f32::max).max(1.0);
                let shrink_scale = if doc.overflow == TextOverflow::ShrinkToFit {
                    let mut sc = 1.0_f32;
                    if let Some(mw) = doc.max_width.filter(|&w| w > 1.0) {
                        if raw_max_line_w > mw {
                            sc = sc.min(mw / raw_max_line_w);
                        }
                    }
                    if let Some(mh) = doc.max_height.filter(|&h| h > 1.0) {
                        let raw_h = (wrapped_lines.len().max(1) as f32) * raw_base_size * lh_mul;
                        if raw_h > mh {
                            sc = sc.min(mh / raw_h);
                        }
                    }
                    sc.clamp(1.0 / raw_base_size, 1.0)
                } else {
                    1.0
                };
                if (shrink_scale - 1.0).abs() > 1e-4 {
                    for lw in &mut line_widths {
                        *lw *= shrink_scale;
                    }
                    for seg_ws in &mut line_seg_widths {
                        for sw in seg_ws {
                            *sw *= shrink_scale;
                        }
                    }
                }
                let base_size = (raw_base_size * shrink_scale).max(1.0);
                let line_h = base_size * lh_mul;
                let eff_letter_spacing = doc.letter_spacing * shrink_scale;
                let max_line_w = line_widths.iter().copied().fold(0.0_f32, f32::max).max(1.0);
                let block_w = if doc.overflow == TextOverflow::ShrinkToFit {
                    max_line_w
                } else {
                    doc.max_width.map(|w| w.max(1.0)).unwrap_or(max_line_w)
                };
                let total_h = (wrapped_lines.len().max(1) as f32) * line_h;
                let block_span = (wrapped_lines.len().saturating_sub(1) as f32) * line_h;
                let y0 = -block_span * 0.5 + base_size * 0.35;

                body_svg.push_str(&format!(
                    "<g transform=\"{}\" opacity=\"{:.3}\"{}{}>",
                    transform, op, filter_attr, blend_attr
                ));

                // Optional rounded text background (Box or PerLine)
                if let Some(bg) = doc.background.as_ref() {
                    let bg_fill_attr = format_fill_attr(Some(&bg.paint), &mut defs, &mut grad_idx);
                    let rx = bg.corner_radius.max(0.0);
                    match bg.mode {
                        TextBackgroundMode::Box => {
                            let est_block_w = max_line_w + bg.padding.x * 2.0;
                            let bx = match doc.align {
                                TextAlign::Left | TextAlign::Justify => -bg.padding.x,
                                TextAlign::Center => -est_block_w * 0.5,
                                TextAlign::Right => -est_block_w + bg.padding.x,
                            };
                            let by = y0 - base_size * 0.78 - bg.padding.y;
                            body_svg.push_str(&format!(
                                "<rect x=\"{:.2}\" y=\"{:.2}\" width=\"{:.2}\" height=\"{:.2}\" rx=\"{:.2}\" {}/>",
                                bx,
                                by,
                                est_block_w,
                                total_h + bg.padding.y * 2.0,
                                rx,
                                bg_fill_attr
                            ));
                        }
                        TextBackgroundMode::PerLine => {
                            for (li, &raw_lw) in line_widths.iter().enumerate() {
                                if wrapped_lines[li].is_empty() {
                                    continue;
                                }
                                let lw = raw_lw.max(1.0) + bg.padding.x * 2.0;
                                let lh = line_h + bg.padding.y * 1.1;
                                let lx = match doc.align {
                                    TextAlign::Left | TextAlign::Justify => -bg.padding.x,
                                    TextAlign::Center => -lw * 0.5,
                                    TextAlign::Right => -lw + bg.padding.x,
                                };
                                let ly =
                                    y0 + li as f32 * line_h - base_size * 0.78 - bg.padding.y * 0.55;
                                body_svg.push_str(&format!(
                                    "<rect x=\"{:.2}\" y=\"{:.2}\" width=\"{:.2}\" height=\"{:.2}\" rx=\"{:.2}\" {}/>",
                                    lx, ly, lw, lh, rx, bg_fill_attr
                                ));
                            }
                        }
                    }
                }

                // Render each line's spans with per-span highlight pill, stroke, and karaoke scale pop
                for (li, line_parts) in wrapped_lines.iter().enumerate() {
                    if line_parts.is_empty() {
                        continue;
                    }
                    let lw = line_widths[li];
                    let line_x0 = match doc.align {
                        TextAlign::Left | TextAlign::Justify => 0.0,
                        TextAlign::Center => -lw * 0.5,
                        TextAlign::Right => -lw,
                    };
                    let base_y = y0 + li as f32 * line_h;
                    let mut cursor_x = line_x0;
                    for (seg_idx, (si, seg_text)) in line_parts.iter().enumerate() {
                        let span = &doc.spans[*si];
                        let sw = line_seg_widths[li][seg_idx].max(1.0);
                        let s_fam = if span.font_family.trim().is_empty() {
                            base_fam
                        } else {
                            span.font_family.as_str()
                        };
                        let s_size = (span.font_size.max(1.0) * shrink_scale).max(1.0);
                        let s_style = if span.italic { "italic" } else { "normal" };
                        let s_fill_attr =
                            format_fill_attr(Some(&span.fill), &mut defs, &mut grad_idx);
                        let eff_stroke = span.stroke.as_ref().or(doc.stroke.as_ref());
                        let s_st = format_stroke_spec(eff_stroke, &mut defs, &mut grad_idx);
                        let s_deco = match (span.underline, span.strikethrough) {
                            (true, true) => " text-decoration=\"underline line-through\"",
                            (true, false) => " text-decoration=\"underline\"",
                            (false, true) => " text-decoration=\"line-through\"",
                            (false, false) => "",
                        };
                        let pop_scale = span.scale.max(0.1);
                        let has_pop = (pop_scale - 1.0).abs() > 0.001;
                        if has_pop {
                            let scx = cursor_x + sw * 0.5;
                            let scy = base_y - s_size * 0.30;
                            body_svg.push_str(&format!(
                                "<g transform=\"translate({:.2},{:.2}) scale({:.4}) translate({:.2},{:.2})\">",
                                scx, scy, pop_scale, -scx, -scy
                            ));
                        }
                        if let Some(hl_paint) = span.highlight.as_ref() {
                            let hl_fill =
                                format_fill_attr(Some(hl_paint), &mut defs, &mut grad_idx);
                            let pad_x = (s_size * 0.16).clamp(3.0, 10.0);
                            let pad_y = (s_size * 0.10).clamp(2.0, 6.0);
                            let pill_r = (s_size * 0.28).clamp(4.0, 14.0);
                            body_svg.push_str(&format!(
                                "<rect x=\"{:.2}\" y=\"{:.2}\" width=\"{:.2}\" height=\"{:.2}\" rx=\"{:.2}\" {}/>",
                                cursor_x - pad_x,
                                base_y - s_size * 0.82 - pad_y,
                                sw + pad_x * 2.0,
                                s_size * 1.10 + pad_y * 2.0,
                                pill_r,
                                hl_fill
                            ));
                        }
                        body_svg.push_str(&format!(
                            "<text x=\"{:.2}\" y=\"{:.2}\" text-anchor=\"start\" font-family=\"{}, sans-serif\" font-size=\"{:.2}\" font-weight=\"{}\" font-style=\"{}\" letter-spacing=\"{:.2}\" {} {}{}>{}</text>",
                            cursor_x,
                            base_y,
                            xml_escape(s_fam),
                            s_size,
                            span.font_weight,
                            s_style,
                            eff_letter_spacing,
                            s_fill_attr,
                            s_st,
                            s_deco,
                            xml_escape(seg_text)
                        ));
                        if has_pop {
                            body_svg.push_str("</g>");
                        }
                        cursor_x += sw;
                    }
                }
                let _ = block_w;
                body_svg.push_str("</g>");
            }
            ResolvedContent::Composition {
                source_width,
                source_height,
                plan,
                ..
            } => {
                let sw = (*source_width).max(1) as f32;
                let sh = (*source_height).max(1) as f32;
                let sx = item.local_bounds.width() / sw;
                let sy = item.local_bounds.height() / sh;
                let inner = render_items_to_svg_inner(
                    *source_width,
                    *source_height,
                    None,
                    &plan.items,
                    elements,
                    fonts,
                    defs,
                    grad_idx,
                );
                body_svg.push_str(&format!(
                    "<g transform=\"{} scale({:.4} {:.4}) translate({:.3} {:.3})\" opacity=\"{:.3}\"{}{}>{}</g>",
                    transform,
                    sx,
                    sy,
                    -sw * 0.5,
                    -sh * 0.5,
                    op,
                    filter_attr,
                    blend_attr,
                    inner
                ));
            }
            _ => {}
        }
    }

    body_svg
}

fn split_hex_color_opacity(hex: &str) -> (String, Option<f32>) {
    if let Some([r, g, b, a]) = parse_hex_rgba(hex) {
        let rgb = format!("#{:02x}{:02x}{:02x}", r, g, b);
        if a < 255 {
            (rgb, Some(a as f32 / 255.0))
        } else {
            (rgb, None)
        }
    } else {
        (xml_escape(hex), None)
    }
}

fn rounded_polygon_path(pts: &[[f32; 2]], rounding: f32) -> String {
    let n = pts.len();
    if n < 3 {
        return String::new();
    }
    let t = rounding.clamp(0.0, 0.48);
    let mut d = String::new();
    for i in 0..n {
        let prev = pts[(i + n - 1) % n];
        let curr = pts[i];
        let next = pts[(i + 1) % n];
        let p_in = [curr[0] + (prev[0] - curr[0]) * t, curr[1] + (prev[1] - curr[1]) * t];
        let p_out = [curr[0] + (next[0] - curr[0]) * t, curr[1] + (next[1] - curr[1]) * t];
        if i == 0 {
            d.push_str(&format!("M {:.2},{:.2} ", p_in[0], p_in[1]));
        } else {
            d.push_str(&format!("L {:.2},{:.2} ", p_in[0], p_in[1]));
        }
        d.push_str(&format!(
            "Q {:.2},{:.2} {:.2},{:.2} ",
            curr[0], curr[1], p_out[0], p_out[1]
        ));
    }
    d.push('Z');
    d
}

fn rounded_rect_path(w: f32, h: f32, radii: [f32; 4], smoothing: f32) -> String {
    let hw = w * 0.5;
    let hh = h * 0.5;
    let max_r = hw.min(hh).max(0.0);
    let s = smoothing.clamp(0.0, 1.0);
    let ext = |rad: f32| -> (f32, f32) {
        let r = rad.clamp(0.0, max_r);
        let p = (r * (1.0 + 0.5 * s)).min(hw).min(hh);
        let k = r * (1.0 - 0.552_284_8) * (1.0 - 0.65 * s);
        (p, k)
    };
    let (ptl, ktl) = ext(radii[0]);
    let (ptr, ktr) = ext(radii[1]);
    let (pbr, kbr) = ext(radii[2]);
    let (pbl, kbl) = ext(radii[3]);
    format!(
        "M {:.2},{:.2} L {:.2},{:.2} C {:.2},{:.2} {:.2},{:.2} {:.2},{:.2} L {:.2},{:.2} C {:.2},{:.2} {:.2},{:.2} {:.2},{:.2} L {:.2},{:.2} C {:.2},{:.2} {:.2},{:.2} {:.2},{:.2} L {:.2},{:.2} C {:.2},{:.2} {:.2},{:.2} {:.2},{:.2} Z",
        -hw + ptl, -hh,
        hw - ptr, -hh,
        hw - ktr, -hh, hw, -hh + ktr, hw, -hh + ptr,
        hw, hh - pbr,
        hw, hh - kbr, hw - kbr, hh, hw - pbr, hh,
        -hw + pbl, hh,
        -hw + kbl, hh, -hw, hh - kbl, -hw, hh - pbl,
        -hw, -hh + ptl,
        -hw, -hh + ktl, -hw + ktl, -hh, -hw + ptl, -hh
    )
}

fn format_stroke_spec(
    stroke: Option<&ResolvedStroke>,
    defs: &mut String,
    grad_idx: &mut usize,
) -> String {
    format_stroke_spec_ex(stroke, defs, grad_idx, true)
}

fn format_stroke_spec_ex(
    stroke: Option<&ResolvedStroke>,
    defs: &mut String,
    grad_idx: &mut usize,
    include_dash: bool,
) -> String {
    let Some(s) = stroke else {
        return "stroke=\"none\"".to_string();
    };
    if s.width <= 0.01 {
        return "stroke=\"none\"".to_string();
    }
    let (paint_val, stroke_op) = paint_to_svg_fill_with_opacity(Some(&s.paint), defs, grad_idx);
    let cap = match s.line_cap {
        LineCap::Butt => "butt",
        LineCap::Round => "round",
        LineCap::Square => "square",
    };
    let join = match s.line_join {
        LineJoin::Miter => "miter",
        LineJoin::Round => "round",
        LineJoin::Bevel => "bevel",
    };
    let op_attr = stroke_op
        .map(|a| format!(" stroke-opacity=\"{:.3}\"", a))
        .unwrap_or_default();
    let mut out = format!(
        "stroke=\"{}\"{} stroke-width=\"{:.2}\" stroke-linecap=\"{}\" stroke-linejoin=\"{}\" stroke-miterlimit=\"{:.2}\"",
        paint_val, op_attr, s.width, cap, join, s.miter_limit
    );
    if let Some(ref dash) = s.dash {
        if include_dash && !dash.pattern.is_empty() {
            let arr = dash
                .pattern
                .iter()
                .map(|d| format!("{:.2}", d))
                .collect::<Vec<_>>()
                .join(",");
            out.push_str(&format!(
                " stroke-dasharray=\"{}\" stroke-dashoffset=\"{:.2}\"",
                arr, dash.offset
            ));
        }
    }
    out
}

fn build_svg_filter_attr(
    shadows: &[ResolvedShadow],
    defs: &mut String,
    grad_idx: &mut usize,
) -> String {
    let drop_shadows: Vec<&ResolvedShadow> = shadows.iter().filter(|s| !s.inset).collect();
    if drop_shadows.is_empty() {
        return String::new();
    }
    *grad_idx += 1;
    let id = format!("f{}", *grad_idx);
    let mut inner = String::new();
    for sh in drop_shadows {
        let (col, op) = split_hex_color_opacity(sh.color.as_str());
        let op_str = op
            .map(|a| format!(r#" flood-opacity="{a:.3}""#))
            .unwrap_or_default();
        inner.push_str(&format!(
            r#"<feDropShadow dx="{:.2}" dy="{:.2}" stdDeviation="{:.2}" flood-color="{}"{}/>"#,
            sh.offset.x,
            sh.offset.y,
            (sh.blur * 0.5).max(0.0),
            col,
            op_str
        ));
    }
    defs.push_str(&format!(
        r#"<filter id="{}" x="-30%" y="-30%" width="160%" height="160%">{}</filter>"#,
        id, inner
    ));
    format!(r#" filter="url(#{})""#, id)
}

fn format_fill_attr(paint: Option<&Paint>, defs: &mut String, grad_idx: &mut usize) -> String {
    let (val, op) = paint_to_svg_fill_with_opacity(paint, defs, grad_idx);
    if let Some(a) = op {
        format!("fill=\"{}\" fill-opacity=\"{:.3}\"", val, a)
    } else {
        format!("fill=\"{}\"", val)
    }
}

fn format_gradient_stop(offset: f32, color: &str) -> String {
    let (rgb, alpha) = split_hex_color_opacity(color);
    let op_attr = alpha
        .map(|a| format!(" stop-opacity=\"{:.3}\"", a))
        .unwrap_or_default();
    format!(
        "<stop offset=\"{:.1}%\" stop-color=\"{}\"{}/>",
        offset.clamp(0.0, 1.0) * 100.0,
        rgb,
        op_attr
    )
}

fn paint_to_svg_fill_with_opacity(
    paint: Option<&Paint>,
    defs: &mut String,
    grad_idx: &mut usize,
) -> (String, Option<f32>) {
    let Some(paint) = paint else {
        return ("none".to_string(), None);
    };
    match paint {
        Paint::Solid(col) => split_hex_color_opacity(col.as_str()),
        Paint::LinearGradient { start, end, stops } => {
            let id = format!("rona_grad_{}", *grad_idx);
            *grad_idx += 1;
            let mut s = format!(
                "<linearGradient id=\"{}\" x1=\"{:.1}%\" y1=\"{:.1}%\" x2=\"{:.1}%\" y2=\"{:.1}%\">",
                id,
                start.x * 100.0,
                start.y * 100.0,
                end.x * 100.0,
                end.y * 100.0
            );
            for st in stops {
                s.push_str(&format_gradient_stop(st.offset, st.color.as_str()));
            }
            s.push_str("</linearGradient>");
            defs.push_str(&s);
            (format!("url(#{})", id), None)
        }
        Paint::RadialGradient {
            center,
            radius,
            focal,
            stops,
        } => {
            let id = format!("rona_grad_{}", *grad_idx);
            *grad_idx += 1;
            let focal_attr = focal
                .map(|f| format!(" fx=\"{:.1}%\" fy=\"{:.1}%\"", f.x * 100.0, f.y * 100.0))
                .unwrap_or_default();
            let mut s = format!(
                "<radialGradient id=\"{}\" cx=\"{:.1}%\" cy=\"{:.1}%\" r=\"{:.1}%\"{}>",
                id,
                center.x * 100.0,
                center.y * 100.0,
                radius * 100.0,
                focal_attr
            );
            for st in stops {
                s.push_str(&format_gradient_stop(st.offset, st.color.as_str()));
            }
            s.push_str("</radialGradient>");
            defs.push_str(&s);
            (format!("url(#{})", id), None)
        }
        Paint::ConicGradient {
            center,
            start_angle_deg,
            stops,
        } => {
            if stops.is_empty() {
                return ("none".to_string(), None);
            }
            let id = format!("rona_grad_{}", *grad_idx);
            *grad_idx += 1;
            let rad = start_angle_deg.to_radians();
            let (dx, dy) = (rad.cos() * 0.5, rad.sin() * 0.5);
            let mut s = format!(
                "<linearGradient id=\"{}\" x1=\"{:.1}%\" y1=\"{:.1}%\" x2=\"{:.1}%\" y2=\"{:.1}%\">",
                id,
                (center.x - dx).clamp(0.0, 1.0) * 100.0,
                (center.y - dy).clamp(0.0, 1.0) * 100.0,
                (center.x + dx).clamp(0.0, 1.0) * 100.0,
                (center.y + dy).clamp(0.0, 1.0) * 100.0
            );
            for st in stops {
                s.push_str(&format_gradient_stop(st.offset, st.color.as_str()));
            }
            s.push_str("</linearGradient>");
            defs.push_str(&s);
            (format!("url(#{})", id), None)
        }
    }
}

/// Mengekspor `Scene` (Schema v1) menjadi string SVG standar melalui `evaluate_scene`.
pub fn scene_to_svg(scene: &Scene, elements: &[Package]) -> String {
    let plan = evaluate_scene(scene, 0.0, &EvalContext::default());
    render_plan_to_svg(scene.width, scene.height, None, &plan, elements)
}

fn xml_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}
