use vello::kurbo::Shape;
use rona_core::{
    evaluate_rona, evaluate_rona_with_duration, page_spec, parse_hex_rgba, BlendMode, DropShadow,
    FillRule, FilterEffect, LineCap, LineJoin, Paint, RenderItem, RenderPlan, ResolvedNodeBody,
    Rona, RonaPackage, StrokeSpec, TextAlign, TextBackgroundMode,
};

/// Mengekspor `RenderPlan` hasil `evaluate_rona` menjadi string SVG standar.
pub fn render_plan_to_svg(
    width: u32,
    height: u32,
    bg_hex: Option<&str>,
    plan: &RenderPlan,
    elements: &[RonaPackage],
) -> String {
    render_items_to_svg(width, height, bg_hex, &plan.items, elements)
}

/// Mengekspor slice `RenderItem` menjadi string SVG standar.
pub fn render_items_to_svg(
    width: u32,
    height: u32,
    bg_hex: Option<&str>,
    items: &[RenderItem],
    elements: &[RonaPackage],
) -> String {
    render_items_to_svg_with_fonts(width, height, bg_hex, items, elements, &[])
}

/// Mengekspor slice `RenderItem` menjadi string SVG standar dengan dukungan custom font untuk pengukuran teks.
pub fn render_items_to_svg_with_fonts(
    width: u32,
    height: u32,
    bg_hex: Option<&str>,
    items: &[RenderItem],
    elements: &[RonaPackage],
    custom_fonts: &[&[u8]],
) -> String {
    render_items_to_svg_with_custom(width, height, bg_hex, items, elements, custom_fonts, None)
}

/// Sama seperti `render_items_to_svg_with_fonts`, dengan dukungan `CustomNodeRenderer` untuk `ResolvedNodeBody::Custom`.
pub fn render_items_to_svg_with_custom(
    width: u32,
    height: u32,
    bg_hex: Option<&str>,
    items: &[RenderItem],
    elements: &[RonaPackage],
    custom_fonts: &[&[u8]],
    custom_renderer: Option<&dyn crate::CustomNodeRenderer>,
) -> String {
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
        custom_fonts,
        custom_renderer,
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

fn effective_blend_mode(item: &RenderItem) -> BlendMode {
    if item.blend_mode != BlendMode::Normal {
        item.blend_mode
    } else {
        item.style.blend_mode
    }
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
    canvas_w: u32,
    elements: &[RonaPackage],
    custom_fonts: &[&[u8]],
) -> (f32, f32) {
    match &item.body {
        ResolvedNodeBody::Rect { width, height, .. }
        | ResolvedNodeBody::Image { width, height, .. }
        | ResolvedNodeBody::Video { width, height, .. } => (*width, *height),
        ResolvedNodeBody::Circle { radius, .. } => (*radius * 2.0, *radius * 2.0),
        ResolvedNodeBody::Ellipse { rx, ry, .. } => (*rx * 2.0, *ry * 2.0),
        ResolvedNodeBody::Polygon { radius, .. } => (*radius * 2.0, *radius * 2.0),
        ResolvedNodeBody::Line { x1, y1, x2, y2, .. } => ((x2 - x1).abs(), (y2 - y1).abs()),
        ResolvedNodeBody::Path { d, .. } => vello::kurbo::BezPath::from_svg(d)
            .ok()
            .map(|p| {
                let bb = p.bounding_box();
                (bb.width() as f32, bb.height() as f32)
            })
            .unwrap_or((0.0, 0.0)),
        ResolvedNodeBody::Text {
            text,
            visible_chars,
            font_family,
            font_size,
            font_weight,
            italic,
            line_height,
            align,
            wrap_width,
            ..
        } => {
            let shown: String = text.chars().take(*visible_chars).collect();
            if shown.is_empty() {
                return (0.0, *font_size);
            }
            let fam = if font_family.trim().is_empty() {
                "sans-serif"
            } else {
                font_family.as_str()
            };
            let m = crate::measure_text_layout(
                &crate::TextStyleSpec {
                    text: &shown,
                    font_family: fam,
                    font_size: *font_size,
                    line_height: *line_height,
                    font_weight: *font_weight,
                    italic: *italic,
                    align: *align,
                    wrap_width: *wrap_width,
                    color_rgba: [255, 255, 255, 255],
                },
                custom_fonts,
            );
            (
                wrap_width.map(|w| w.max(1.0)).unwrap_or(m.width.max(1.0)),
                m.height.max(*font_size),
            )
        }
        ResolvedNodeBody::RichText {
            spans,
            font_size,
            line_height,
            wrap_width,
            ..
        } => {
            let total_chars: usize = spans.iter().map(|s| s.text.fallback().chars().count()).sum();
            let est_w = wrap_width
                .filter(|w| *w > *font_size)
                .unwrap_or((total_chars as f32 * font_size * 0.56).max(1.0));
            let line_count = spans
                .iter()
                .map(|s| s.text.fallback().matches('\n').count())
                .sum::<usize>()
                + 1;
            let est_h = line_count as f32 * font_size * line_height.clamp(crate::MIN_LINE_HEIGHT, crate::MAX_LINE_HEIGHT);
            (est_w, est_h)
        }
        ResolvedNodeBody::ComponentRef { target_id, .. } => {
            if let Some(el) = elements.iter().find(|e| e.manifest.id == *target_id) {
                let cw = el.manifest.canvas.width.max(1) as f32;
                let ch = el.manifest.canvas.height.max(1) as f32;
                let ratio_scale = el.root.placement.resolve_scale_in(cw, canvas_w.max(1) as f32);
                (cw * ratio_scale, ch * ratio_scale)
            } else {
                (0.0, 0.0)
            }
        }
        _ => (0.0, 0.0),
    }
}

#[allow(clippy::too_many_arguments)]
fn render_items_to_svg_inner(
    w: u32,
    h: u32,
    bg_hex: Option<&str>,
    items: &[RenderItem],
    elements: &[RonaPackage],
    custom_fonts: &[&[u8]],
    custom_renderer: Option<&dyn crate::CustomNodeRenderer>,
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
        let lx = cx + item.world_x;
        let ly = cy + item.world_y;
        let sx = item.scale_x;
        let sy = item.scale_y;
        let rot = item.rotation_deg;
        let mut transform = format!("translate({:.2},{:.2}) rotate({:.2})", lx, ly, rot);
        if item.skew_x.abs() > 0.01 {
            transform.push_str(&format!(" skewX({:.2})", item.skew_x));
        }
        if item.skew_y.abs() > 0.01 {
            transform.push_str(&format!(" skewY({:.2})", item.skew_y));
        }
        transform.push_str(&format!(" scale({:.4},{:.4})", sx, sy));
        if (item.anchor_x - 0.5).abs() > 0.01 || (item.anchor_y - 0.5).abs() > 0.01 {
            let (bw, bh) = svg_item_bounds_size(item, w, elements, custom_fonts);
            transform.push_str(&format!(
                " translate({:.2},{:.2})",
                -(item.anchor_x - 0.5) * bw,
                -(item.anchor_y - 0.5) * bh
            ));
        }

        let filter_attr = build_svg_filter_attr(
            &item.style.drop_shadows,
            &item.filters,
            &mut defs,
            &mut grad_idx,
        );
        let blend_attr = svg_blend_mode_attr(effective_blend_mode(item));

        match &item.body {
            ResolvedNodeBody::Rect {
                width,
                height,
                corner_radius,
                fill,
                stroke,
            } => {
                let st_attr = format_stroke_spec(stroke.as_ref(), &mut defs, &mut grad_idx);
                let fill_attr = format_fill_attr(fill.as_ref(), &mut defs, &mut grad_idx);
                let eff_cr = if corner_radius.iter().any(|&v| v > 0.01) {
                    *corner_radius
                } else {
                    item.style.corner_radius
                };
                let [r_tl, r_tr, r_br, r_bl] = eff_cr;
                let shape_el = if (r_tl - r_tr).abs() < 0.05
                    && (r_tl - r_br).abs() < 0.05
                    && (r_tl - r_bl).abs() < 0.05
                {
                    format!(
                        "<rect x=\"{:.2}\" y=\"{:.2}\" width=\"{:.2}\" height=\"{:.2}\" rx=\"{:.2}\" {} {}/>",
                        -width * 0.5, -height * 0.5, width, height, r_tl.max(0.0), fill_attr, st_attr
                    )
                } else {
                    let d = rounded_rect_path(*width, *height, eff_cr);
                    format!("<path d=\"{}\" {} {}/>", d, fill_attr, st_attr)
                };
                body_svg.push_str(&format!(
                    "<g transform=\"{}\" opacity=\"{:.3}\"{}{}>{}</g>",
                    transform, op, filter_attr, blend_attr, shape_el
                ));
            }
            ResolvedNodeBody::Circle {
                radius,
                fill,
                stroke,
            } => {
                let st_attr = format_stroke_spec(stroke.as_ref(), &mut defs, &mut grad_idx);
                let fill_attr = format_fill_attr(fill.as_ref(), &mut defs, &mut grad_idx);
                body_svg.push_str(&format!(
                    "<g transform=\"{}\" opacity=\"{:.3}\"{}{}><circle cx=\"0\" cy=\"0\" r=\"{:.2}\" {} {}/></g>",
                    transform, op, filter_attr, blend_attr, radius, fill_attr, st_attr
                ));
            }
            ResolvedNodeBody::Ellipse {
                rx,
                ry,
                fill,
                stroke,
            } => {
                let st_attr = format_stroke_spec(stroke.as_ref(), &mut defs, &mut grad_idx);
                let fill_attr = format_fill_attr(fill.as_ref(), &mut defs, &mut grad_idx);
                body_svg.push_str(&format!(
                    "<g transform=\"{}\" opacity=\"{:.3}\"{}{}><ellipse cx=\"0\" cy=\"0\" rx=\"{:.2}\" ry=\"{:.2}\" {} {}/></g>",
                    transform, op, filter_attr, blend_attr, rx, ry, fill_attr, st_attr
                ));
            }
            ResolvedNodeBody::Polygon {
                sides,
                radius,
                inner_radius,
                corner_rounding,
                fill,
                stroke,
            } => {
                let st_attr = format_stroke_spec(stroke.as_ref(), &mut defs, &mut grad_idx);
                let fill_attr = format_fill_attr(fill.as_ref(), &mut defs, &mut grad_idx);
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
            ResolvedNodeBody::Line {
                x1,
                y1,
                x2,
                y2,
                stroke,
            } => {
                let st_attr = format_stroke_spec(Some(stroke), &mut defs, &mut grad_idx);
                body_svg.push_str(&format!(
                    "<g transform=\"{}\" opacity=\"{:.3}\"{}{}><line x1=\"{:.2}\" y1=\"{:.2}\" x2=\"{:.2}\" y2=\"{:.2}\" {}/></g>",
                    transform, op, filter_attr, blend_attr, x1, y1, x2, y2, st_attr
                ));
            }
            ResolvedNodeBody::Path {
                d,
                fill,
                stroke,
                trim_start,
                trim_end,
                trim_offset,
                fill_rule,
            } => {
                let is_trimmed = *trim_start > 0.001 || *trim_end < 0.999;
                let st_attr = format_stroke_spec_ex(
                    stroke.as_ref(),
                    &mut defs,
                    &mut grad_idx,
                    !is_trimmed,
                );
                let fill_attr = format_fill_attr(fill.as_ref(), &mut defs, &mut grad_idx);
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
                body_svg.push_str(&format!(
                    "<g transform=\"{}\" opacity=\"{:.3}\"{}{}><path d=\"{}\" {} fill-rule=\"{}\" {}{}/></g>",
                    transform, op, filter_attr, blend_attr, xml_escape(d), fill_attr, rule, st_attr, trim_attr
                ));
            }
            ResolvedNodeBody::Text {
                text,
                visible_chars,
                font_family,
                font_size,
                font_weight,
                italic,
                underline,
                strikethrough,
                letter_spacing,
                line_height,
                align,
                vertical_align,
                wrap_width,
                ellipsis,
                fill,
                stroke,
                background,
                shadow,
            } => {
                let anchor = match align {
                    TextAlign::Left | TextAlign::Justify => "start",
                    TextAlign::Center => "middle",
                    TextAlign::Right => "end",
                };
                let style = if *italic { "italic" } else { "normal" };
                let deco = match (*underline, *strikethrough) {
                    (true, true) => " text-decoration=\"underline line-through\"",
                    (true, false) => " text-decoration=\"underline\"",
                    (false, true) => " text-decoration=\"line-through\"",
                    (false, false) => "",
                };
                let st_attr = format_stroke_spec(stroke.as_ref(), &mut defs, &mut grad_idx);
                let fill_attr = format_fill_attr(Some(fill), &mut defs, &mut grad_idx);
                let shown: String = text.chars().take(*visible_chars).collect();
                let fam = if font_family.trim().is_empty() {
                    "sans-serif"
                } else {
                    font_family.as_str()
                };
                let metrics = if background.is_some() || wrap_width.is_some() {
                    Some(crate::measure_text_layout(
                        &crate::TextStyleSpec {
                            text: &shown,
                            font_family: fam,
                            font_size: *font_size,
                            line_height: *line_height,
                            font_weight: *font_weight,
                            italic: *italic,
                            align: *align,
                            wrap_width: *wrap_width,
                            color_rgba: [255, 255, 255, 255],
                        },
                        custom_fonts,
                    ))
                } else {
                    None
                };
                let mut lines = if let Some(ref m) = metrics {
                    if !m.line_texts.is_empty() {
                        m.line_texts.clone()
                    } else {
                        wrap_text_lines(&shown, *font_size, *wrap_width)
                    }
                } else {
                    wrap_text_lines(&shown, *font_size, *wrap_width)
                };
                if *ellipsis {
                    if let Some(max_w) = wrap_width.filter(|w| *w > *font_size) {
                        let max_chars = ((max_w / (*font_size * 0.56)).floor() as usize).max(4);
                        for line in &mut lines {
                            if line.chars().count() > max_chars {
                                let truncated: String =
                                    line.chars().take(max_chars.saturating_sub(3)).collect();
                                *line = format!("{truncated}...");
                            }
                        }
                    }
                }
                let line_h = font_size * line_height.clamp(crate::MIN_LINE_HEIGHT, crate::MAX_LINE_HEIGHT);
                let block_span = (lines.len().saturating_sub(1) as f32) * line_h;
                let y0 = match vertical_align {
                    rona_core::VerticalAlign::Top => font_size * 0.85,
                    rona_core::VerticalAlign::Middle => -block_span * 0.5 + font_size * 0.35,
                    rona_core::VerticalAlign::Bottom => -block_span - font_size * 0.15,
                };
                body_svg.push_str(&format!(
                    "<g transform=\"{}\" opacity=\"{:.3}\"{}{}>",
                    transform, op, filter_attr, blend_attr
                ));
                if let Some(bg) = background {
                    let bg_fill_attr = format_fill_attr(Some(&bg.paint), &mut defs, &mut grad_idx);
                    let rx = bg.corner_radius.max(0.0);
                    let metrics_ref = metrics.as_ref().unwrap();
                    let max_chars = lines.iter().map(|l| l.chars().count()).max().unwrap_or(1);
                    let measured_w = if metrics_ref.width > 1.0 {
                        metrics_ref.width
                    } else {
                        max_chars as f32 * font_size * 0.62
                    };
                    let est_block_w = measured_w + bg.padding_x * 2.0;
                    let total_h = (lines.len().max(1) as f32 * line_h) + bg.padding_y * 2.0;
                    match bg.mode {
                        TextBackgroundMode::Box => {
                            let bx = match align {
                                TextAlign::Left | TextAlign::Justify => -bg.padding_x,
                                TextAlign::Center => -est_block_w * 0.5,
                                TextAlign::Right => -est_block_w + bg.padding_x,
                            };
                            let by = y0 - font_size * 0.78 - bg.padding_y;
                            body_svg.push_str(&format!(
                                "<rect x=\"{:.2}\" y=\"{:.2}\" width=\"{:.2}\" height=\"{:.2}\" rx=\"{:.2}\" {}/>",
                                bx, by, est_block_w, total_h, rx, bg_fill_attr
                            ));
                        }
                        TextBackgroundMode::PerLine => {
                            for (li, line) in lines.iter().enumerate() {
                                let line_w = metrics_ref
                                    .lines
                                    .get(li)
                                    .map(|m| m.width)
                                    .filter(|w| *w > 0.5)
                                    .unwrap_or_else(|| {
                                        line.chars().count().max(1) as f32 * font_size * 0.62
                                    });
                                let lw = line_w + bg.padding_x * 2.0;
                                let lh = line_h + bg.padding_y * 1.1;
                                let lx = match align {
                                    TextAlign::Left | TextAlign::Justify => -bg.padding_x,
                                    TextAlign::Center => -lw * 0.5,
                                    TextAlign::Right => -lw + bg.padding_x,
                                };
                                let ly =
                                    y0 + li as f32 * line_h - font_size * 0.78 - bg.padding_y * 0.55;
                                body_svg.push_str(&format!(
                                    "<rect x=\"{:.2}\" y=\"{:.2}\" width=\"{:.2}\" height=\"{:.2}\" rx=\"{:.2}\" {}/>",
                                    lx, ly, lw, lh, rx, bg_fill_attr
                                ));
                            }
                        }
                    }
                }
                if let Some(sh) = shadow {
                    let (sh_rgb, sh_alpha) = split_hex_color_opacity(&sh.color);
                    let sh_op = sh_alpha.unwrap_or(1.0) * 0.65;
                    let sh_flt = if sh.blur > 0.2 {
                        let fid = format!("rona_sh_blur_{}", *grad_idx);
                        *grad_idx += 1;
                        defs.push_str(&format!(
                            "<filter id=\"{}\" x=\"-40%\" y=\"-40%\" width=\"180%\" height=\"180%\"><feGaussianBlur stdDeviation=\"{:.2}\"/></filter>",
                            fid,
                            sh.blur * 0.5
                        ));
                        format!(" filter=\"url(#{})\"", fid)
                    } else {
                        String::new()
                    };
                    for (li, line) in lines.iter().enumerate() {
                        body_svg.push_str(&format!(
                            "<text x=\"{:.2}\" y=\"{:.2}\" text-anchor=\"{}\" font-family=\"{}, sans-serif\" font-size=\"{:.2}\" font-weight=\"{}\" font-style=\"{}\" letter-spacing=\"{:.2}\" fill=\"{}\" opacity=\"{:.3}\"{}>{}</text>",
                            sh.offset_x,
                            y0 + li as f32 * line_h + sh.offset_y,
                            anchor,
                            xml_escape(fam),
                            font_size,
                            font_weight,
                            style,
                            letter_spacing,
                            sh_rgb,
                            sh_op,
                            sh_flt,
                            xml_escape(line)
                        ));
                    }
                }
                for (li, line) in lines.iter().enumerate() {
                    body_svg.push_str(&format!(
                        "<text x=\"0\" y=\"{:.2}\" text-anchor=\"{}\" font-family=\"{}, sans-serif\" font-size=\"{:.2}\" font-weight=\"{}\" font-style=\"{}\" letter-spacing=\"{:.2}\" {} {}{}>{}</text>",
                        y0 + li as f32 * line_h,
                        anchor,
                        xml_escape(fam),
                        font_size,
                        font_weight,
                        style,
                        letter_spacing,
                        fill_attr,
                        st_attr,
                        deco,
                        xml_escape(line)
                    ));
                }
                body_svg.push_str("</g>");
            }
            ResolvedNodeBody::RichText {
                spans,
                font_family,
                font_size,
                letter_spacing,
                line_height,
                align,
                vertical_align,
                wrap_width,
            } => {
                let anchor = match align {
                    TextAlign::Left | TextAlign::Justify => "start",
                    TextAlign::Center => "middle",
                    TextAlign::Right => "end",
                };
                let base_fam = if font_family.trim().is_empty() {
                    "sans-serif"
                } else {
                    font_family.as_str()
                };
                let line_h = font_size * line_height.clamp(crate::MIN_LINE_HEIGHT, crate::MAX_LINE_HEIGHT);
                let max_chars = wrap_width
                    .filter(|w| *w > *font_size)
                    .map(|w| ((w / (*font_size * 0.56)).floor() as usize).max(1));

                // Split spans into wrapped lines
                let mut wrapped_lines: Vec<Vec<(usize, String)>> = vec![Vec::new()];
                let mut cur_line_chars = 0usize;
                for (si, span) in spans.iter().enumerate() {
                    let raw = span.text.fallback();
                    for (part_i, part) in raw.split('\n').enumerate() {
                        if part_i > 0 {
                            wrapped_lines.push(Vec::new());
                            cur_line_chars = 0;
                        }
                        if let Some(limit) = max_chars {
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
                        } else if !part.is_empty() {
                            wrapped_lines.last_mut().unwrap().push((si, part.to_string()));
                        }
                    }
                }

                let block_span = (wrapped_lines.len().saturating_sub(1) as f32) * line_h;
                let y0 = match vertical_align {
                    rona_core::VerticalAlign::Top => font_size * 0.85,
                    rona_core::VerticalAlign::Middle => -block_span * 0.5 + font_size * 0.35,
                    rona_core::VerticalAlign::Bottom => -block_span - font_size * 0.15,
                };
                body_svg.push_str(&format!(
                    "<g transform=\"{}\" opacity=\"{:.3}\"{}{}>",
                    transform, op, filter_attr, blend_attr
                ));
                for (li, line_parts) in wrapped_lines.iter().enumerate() {
                    body_svg.push_str(&format!(
                        "<text x=\"0\" y=\"{:.2}\" text-anchor=\"{}\" font-family=\"{}, sans-serif\" font-size=\"{:.2}\" letter-spacing=\"{:.2}\">",
                        y0 + li as f32 * line_h,
                        anchor,
                        xml_escape(base_fam),
                        font_size,
                        letter_spacing
                    ));
                    for (si, seg_text) in line_parts {
                        let span = &spans[*si];
                        let s_fam = span.font_family.as_deref().unwrap_or(base_fam);
                        let s_size = span.font_size.unwrap_or(*font_size);
                        let s_wt = span.font_weight.unwrap_or(400);
                        let s_style = if span.italic { "italic" } else { "normal" };
                        let s_fill_attr = span
                            .fill
                            .as_ref()
                            .map(|f| format_fill_attr(Some(f.fallback()), &mut defs, &mut grad_idx))
                            .unwrap_or_else(|| "fill=\"#ffffff\"".to_string());
                        let s_deco = match (span.underline, span.strikethrough) {
                            (true, true) => " text-decoration=\"underline line-through\"",
                            (true, false) => " text-decoration=\"underline\"",
                            (false, true) => " text-decoration=\"line-through\"",
                            (false, false) => "",
                        };
                        let s_st =
                            format_stroke_spec(span.stroke.as_ref(), &mut defs, &mut grad_idx);
                        body_svg.push_str(&format!(
                            "<tspan font-family=\"{}, sans-serif\" font-size=\"{:.2}\" font-weight=\"{}\" font-style=\"{}\" {} {}{}>{}</tspan>",
                            xml_escape(s_fam),
                            s_size,
                            s_wt,
                            s_style,
                            s_fill_attr,
                            s_st,
                            s_deco,
                            xml_escape(seg_text)
                        ));
                    }
                    body_svg.push_str("</text>");
                }
                body_svg.push_str("</g>");
            }
            ResolvedNodeBody::ComponentRef {
                target_id,
                param_overrides,
                ..
            } => {
                if let Some(el) = elements.iter().find(|e| e.manifest.id == *target_id) {
                    let cw = el.manifest.canvas.width.max(1) as f32;
                    let ch = el.manifest.canvas.height.max(1) as f32;
                    let ratio_scale = el.root.placement.resolve_scale_in(cw, w as f32);
                    let (rx_off, ry_off) = el.root.placement.resolve_offset_in(w as f32, h as f32);
                    let sub_plan = evaluate_rona_with_duration(
                        &el.root,
                        item.local_time,
                        Some(item.duration),
                        param_overrides,
                    );
                    let mut sub_svg = String::new();
                    let all_paths = sub_plan.items.iter().all(|s| {
                        matches!(s.body, ResolvedNodeBody::Empty | ResolvedNodeBody::Path { .. })
                    });
                    if all_paths {
                        for sub_item in &sub_plan.items {
                            let sop = sub_item.opacity.clamp(0.0, 1.0);
                            if sop <= 0.005 {
                                continue;
                            }
                            if let ResolvedNodeBody::Path {
                                d,
                                fill,
                                stroke,
                                fill_rule,
                                ..
                            } = &sub_item.body
                            {
                                let st_attr =
                                    format_stroke_spec(stroke.as_ref(), &mut defs, &mut grad_idx);
                                let fill_attr =
                                    format_fill_attr(fill.as_ref(), &mut defs, &mut grad_idx);
                                let rule = match fill_rule {
                                    FillRule::EvenOdd => "evenodd",
                                    FillRule::NonZero => "nonzero",
                                };
                                let cl = sub_item.transform.clip_left.clamp(0.0, 1.0);
                                let cr = sub_item.transform.clip_right.clamp(cl, 1.0);
                                let ct = sub_item.transform.clip_top.clamp(0.0, 1.0);
                                let cb = sub_item.transform.clip_bottom.clamp(ct, 1.0);
                                let clip_attr =
                                    if cl > 0.001 || cr < 0.999 || ct > 0.001 || cb < 0.999 {
                                        let clip_id = format!("rona_clip_{}", *grad_idx);
                                        *grad_idx += 1;
                                        let rx = cl * cw;
                                        let ry = ct * ch;
                                        let rw = ((cr - cl) * cw).max(0.0);
                                        let rh = ((cb - ct) * ch).max(0.0);
                                        defs.push_str(&format!(
                                            "<clipPath id=\"{}\"><rect x=\"{:.2}\" y=\"{:.2}\" width=\"{:.2}\" height=\"{:.2}\"/></clipPath>",
                                            clip_id, rx, ry, rw, rh
                                        ));
                                        format!(" clip-path=\"url(#{})\"", clip_id)
                                    } else {
                                        String::new()
                                    };
                                let mut sub_tr = format!(
                                    "translate({:.2},{:.2}) rotate({:.2})",
                                    cw * 0.5 + sub_item.world_x,
                                    ch * 0.5 + sub_item.world_y,
                                    sub_item.rotation_deg
                                );
                                if sub_item.skew_x.abs() > 0.01 {
                                    sub_tr.push_str(&format!(" skewX({:.2})", sub_item.skew_x));
                                }
                                if sub_item.skew_y.abs() > 0.01 {
                                    sub_tr.push_str(&format!(" skewY({:.2})", sub_item.skew_y));
                                }
                                sub_tr.push_str(&format!(
                                    " scale({:.4},{:.4})",
                                    sub_item.scale_x, sub_item.scale_y
                                ));
                                if (sub_item.anchor_x - 0.5).abs() > 0.01
                                    || (sub_item.anchor_y - 0.5).abs() > 0.01
                                {
                                    let (sbw, sbh) = svg_item_bounds_size(
                                        sub_item,
                                        cw as u32,
                                        elements,
                                        custom_fonts,
                                    );
                                    sub_tr.push_str(&format!(
                                        " translate({:.2},{:.2})",
                                        -(sub_item.anchor_x - 0.5) * sbw,
                                        -(sub_item.anchor_y - 0.5) * sbh
                                    ));
                                }
                                sub_tr.push_str(&format!(
                                    " translate({:.2},{:.2})",
                                    -cw * 0.5,
                                    -ch * 0.5
                                ));
                                let sub_blend = svg_blend_mode_attr(effective_blend_mode(sub_item));
                                sub_svg.push_str(&format!(
                                    "<g transform=\"{}\" opacity=\"{:.3}\"{}{}><path d=\"{}\" {} fill-rule=\"{}\" {}/></g>",
                                    sub_tr,
                                    sop,
                                    clip_attr,
                                    sub_blend,
                                    xml_escape(d),
                                    fill_attr,
                                    rule,
                                    st_attr
                                ));
                            }
                        }
                    } else {
                        sub_svg = render_items_to_svg_inner(
                            cw as u32,
                            ch as u32,
                            None,
                            &sub_plan.items,
                            elements,
                            custom_fonts,
                            custom_renderer,
                            &mut defs,
                            &mut grad_idx,
                        );
                    }
                    body_svg.push_str(&format!(
                        "<g transform=\"translate({:.2},{:.2}) {} scale({:.4},{:.4}) translate({:.2},{:.2})\" opacity=\"{:.3}\"{}{}>{}</g>",
                        rx_off,
                        ry_off,
                        transform,
                        ratio_scale,
                        ratio_scale,
                        -cw * 0.5,
                        -ch * 0.5,
                        op,
                        filter_attr,
                        blend_attr,
                        sub_svg
                    ));
                }
            }
            ResolvedNodeBody::Custom { kind, data } => {
                if let Some(cr) = custom_renderer {
                    if let Some(frag) = cr.render_svg(item, kind, data) {
                        body_svg.push_str(&format!(
                            "<g transform=\"{}\" opacity=\"{:.3}\"{}{}>{}</g>",
                            transform, op, filter_attr, blend_attr, frag
                        ));
                    }
                }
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

fn rounded_rect_path(w: f32, h: f32, radii: [f32; 4]) -> String {
    let hw = w * 0.5;
    let hh = h * 0.5;
    let max_r = hw.min(hh).max(0.0);
    let [tl, tr, br, bl] = [
        radii[0].clamp(0.0, max_r),
        radii[1].clamp(0.0, max_r),
        radii[2].clamp(0.0, max_r),
        radii[3].clamp(0.0, max_r),
    ];
    format!(
        "M {:.2},{:.2} L {:.2},{:.2} Q {:.2},{:.2} {:.2},{:.2} L {:.2},{:.2} Q {:.2},{:.2} {:.2},{:.2} L {:.2},{:.2} Q {:.2},{:.2} {:.2},{:.2} L {:.2},{:.2} Q {:.2},{:.2} {:.2},{:.2} Z",
        -hw + tl, -hh,
        hw - tr, -hh,
        hw, -hh, hw, -hh + tr,
        hw, hh - br,
        hw, hh, hw - br, hh,
        -hw + bl, hh,
        -hw, hh, -hw, hh - bl,
        -hw, -hh + tl,
        -hw, -hh, -hw + tl, -hh
    )
}

fn wrap_text_lines(text: &str, font_size: f32, wrap_width: Option<f32>) -> Vec<String> {
    let Some(max_w) = wrap_width.filter(|w| *w > font_size) else {
        return text.lines().map(|l| l.to_string()).collect();
    };
    let max_chars = ((max_w / (font_size * 0.56)).floor() as usize).max(1);
    let mut out = Vec::new();
    for raw_line in text.lines() {
        let mut cur = String::new();
        for word in raw_line.split_whitespace() {
            if cur.is_empty() {
                cur.push_str(word);
            } else if cur.chars().count() + 1 + word.chars().count() <= max_chars {
                cur.push(' ');
                cur.push_str(word);
            } else {
                out.push(std::mem::take(&mut cur));
                cur.push_str(word);
            }
        }
        if !cur.is_empty() || out.is_empty() {
            out.push(cur);
        }
    }
    out
}

fn format_stroke_spec(
    stroke: Option<&StrokeSpec>,
    defs: &mut String,
    grad_idx: &mut usize,
) -> String {
    format_stroke_spec_ex(stroke, defs, grad_idx, true)
}

fn format_stroke_spec_ex(
    stroke: Option<&StrokeSpec>,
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
    if include_dash && !s.dash_array.is_empty() {
        let arr = s
            .dash_array
            .iter()
            .map(|d| format!("{:.2}", d))
            .collect::<Vec<_>>()
            .join(",");
        out.push_str(&format!(
            " stroke-dasharray=\"{}\" stroke-dashoffset=\"{:.2}\"",
            arr, s.dash_offset
        ));
    }
    out
}

fn build_svg_filter_attr(
    shadows: &[DropShadow],
    filters: &[FilterEffect],
    defs: &mut String,
    grad_idx: &mut usize,
) -> String {
    let mut ops = String::new();
    let mut current = "SourceGraphic".to_string();
    let mut step = 0usize;

    // Collect shadow/glow primitives and merge them cleanly underneath `current`
    let mut shadow_results: Vec<String> = Vec::new();
    for sh in shadows {
        let (rgb, alpha) = split_hex_color_opacity(&sh.color);
        let flood_op = alpha
            .map(|a| format!(" flood-opacity=\"{:.3}\"", a))
            .unwrap_or_default();
        let res = format!("f_{}", step);
        step += 1;
        ops.push_str(&format!(
            "<feDropShadow in=\"{}\" dx=\"{:.2}\" dy=\"{:.2}\" stdDeviation=\"{:.2}\" flood-color=\"{}\"{} result=\"{}\"/>",
            current,
            sh.offset_x,
            sh.offset_y,
            (sh.blur * 0.5).max(0.0),
            rgb,
            flood_op,
            res
        ));
        shadow_results.push(res);
    }
    for f in filters {
        if let FilterEffect::Glow {
            color,
            radius,
            intensity,
        } = f
        {
            if *radius > 0.05 && *intensity > 0.01 {
                let (rgb, alpha) = split_hex_color_opacity(color);
                let eff_a = (alpha.unwrap_or(1.0) * intensity.clamp(0.0, 1.0)).clamp(0.0, 1.0);
                let res = format!("f_{}", step);
                step += 1;
                ops.push_str(&format!(
                    "<feDropShadow in=\"{}\" dx=\"0\" dy=\"0\" stdDeviation=\"{:.2}\" flood-color=\"{}\" flood-opacity=\"{:.3}\" result=\"{}\"/>",
                    current,
                    radius * 0.5,
                    rgb,
                    eff_a,
                    res
                ));
                shadow_results.push(res);
            }
        }
    }
    if shadow_results.len() == 1 {
        current = shadow_results.pop().unwrap();
    } else if shadow_results.len() > 1 {
        let merged = format!("f_{}", step);
        step += 1;
        ops.push_str(&format!("<feMerge result=\"{}\">", merged));
        for sr in &shadow_results {
            ops.push_str(&format!("<feMergeNode in=\"{}\"/>", sr));
        }
        ops.push_str(&format!("<feMergeNode in=\"{}\"/>", current));
        ops.push_str("</feMerge>");
        current = merged;
    }

    for f in filters {
        if let FilterEffect::Blur { radius } = f {
            if *radius > 0.05 {
                let res = format!("f_{}", step);
                step += 1;
                ops.push_str(&format!(
                    "<feGaussianBlur in=\"{}\" stdDeviation=\"{:.2}\" result=\"{}\"/>",
                    current,
                    radius * 0.5,
                    res
                ));
                current = res;
            }
        }
    }

    if ops.is_empty() {
        return String::new();
    }
    let id = format!("rona_flt_{}", *grad_idx);
    *grad_idx += 1;
    defs.push_str(&format!(
        "<filter id=\"{}\" x=\"-30%\" y=\"-30%\" width=\"160%\" height=\"160%\">{}</filter>",
        id, ops
    ));
    format!(" filter=\"url(#{})\"", id)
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
        Paint::Solid(hex) => split_hex_color_opacity(hex),
        Paint::LinearGradient { start, end, stops } => {
            let id = format!("rona_grad_{}", *grad_idx);
            *grad_idx += 1;
            let mut s = format!(
                "<linearGradient id=\"{}\" x1=\"{:.1}%\" y1=\"{:.1}%\" x2=\"{:.1}%\" y2=\"{:.1}%\">",
                id,
                start[0] * 100.0,
                start[1] * 100.0,
                end[0] * 100.0,
                end[1] * 100.0
            );
            for st in stops {
                s.push_str(&format_gradient_stop(st.offset, &st.color));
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
                .map(|f| format!(" fx=\"{:.1}%\" fy=\"{:.1}%\"", f[0] * 100.0, f[1] * 100.0))
                .unwrap_or_default();
            let mut s = format!(
                "<radialGradient id=\"{}\" cx=\"{:.1}%\" cy=\"{:.1}%\" r=\"{:.1}%\"{}>",
                id,
                center[0] * 100.0,
                center[1] * 100.0,
                radius * 100.0,
                focal_attr
            );
            for st in stops {
                s.push_str(&format_gradient_stop(st.offset, &st.color));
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
                (center[0] - dx).clamp(0.0, 1.0) * 100.0,
                (center[1] - dy).clamp(0.0, 1.0) * 100.0,
                (center[0] + dx).clamp(0.0, 1.0) * 100.0,
                (center[1] + dy).clamp(0.0, 1.0) * 100.0
            );
            for st in stops {
                s.push_str(&format_gradient_stop(st.offset, &st.color));
            }
            s.push_str("</linearGradient>");
            defs.push_str(&s);
            (format!("url(#{})", id), None)
        }
    }
}

/// Mengekspor node `Page` (vektor, teks, & elemen `.rona`) menjadi string SVG standar melalui `evaluate_rona`.
pub fn page_to_svg(page: &Rona, elements: &[RonaPackage]) -> String {
    let (w, h, bg_hex) = page_spec(page);
    let plan = evaluate_rona(page, 0.0, &std::collections::HashMap::new());
    render_plan_to_svg(w, h, Some(bg_hex), &plan, elements)
}

fn xml_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}
