use rona_core::{
    evaluate_rona, evaluate_rona_with_duration, page_spec, DropShadow, FillRule, FilterEffect,
    LineCap, LineJoin, Paint, RenderItem, RenderPlan, ResolvedNodeBody, Rona, RonaPackage,
    StrokeSpec, TextAlign, TextBackgroundMode,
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
        format!(
            "<rect x=\"0\" y=\"0\" width=\"{}\" height=\"{}\" fill=\"{}\"/>",
            w,
            h,
            xml_escape(bg)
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
        let mut transform = format!(
            "translate({:.2},{:.2}) rotate({:.2})",
            lx, ly, rot
        );
        if item.skew_x.abs() > 0.01 {
            transform.push_str(&format!(" skewX({:.2})", item.skew_x));
        }
        if item.skew_y.abs() > 0.01 {
            transform.push_str(&format!(" skewY({:.2})", item.skew_y));
        }
        transform.push_str(&format!(" scale({:.4},{:.4})", sx, sy));
        if (item.anchor_x - 0.5).abs() > 0.01 || (item.anchor_y - 0.5).abs() > 0.01 {
            transform.push_str(&format!(
                " translate({:.2},{:.2})",
                -(item.anchor_x - 0.5),
                -(item.anchor_y - 0.5)
            ));
        }

        let filter_attr = build_svg_filter_attr(
            &item.style.drop_shadows,
            &item.filters,
            &mut defs,
            &mut grad_idx,
        );

        match &item.body {
            ResolvedNodeBody::Rect {
                width,
                height,
                corner_radius,
                fill,
                stroke,
            } => {
                let st_attr = format_stroke_spec(stroke.as_ref(), &mut defs, &mut grad_idx);
                let fill_val = paint_to_svg_fill(fill.as_ref(), &mut defs, &mut grad_idx);
                let [r_tl, r_tr, r_br, r_bl] = *corner_radius;
                let shape_el = if (r_tl - r_tr).abs() < 0.05
                    && (r_tl - r_br).abs() < 0.05
                    && (r_tl - r_bl).abs() < 0.05
                {
                    format!(
                        "<rect x=\"{:.2}\" y=\"{:.2}\" width=\"{:.2}\" height=\"{:.2}\" rx=\"{:.2}\" fill=\"{}\" {}/>",
                        -width * 0.5, -height * 0.5, width, height, r_tl.max(0.0), fill_val, st_attr
                    )
                } else {
                    let d = rounded_rect_path(*width, *height, *corner_radius);
                    format!("<path d=\"{}\" fill=\"{}\" {}/>", d, fill_val, st_attr)
                };
                body_svg.push_str(&format!(
                    "<g transform=\"{}\" opacity=\"{:.3}\"{}>{}</g>",
                    transform, op, filter_attr, shape_el
                ));
            }
            ResolvedNodeBody::Circle {
                radius,
                fill,
                stroke,
            } => {
                let st_attr = format_stroke_spec(stroke.as_ref(), &mut defs, &mut grad_idx);
                let fill_val = paint_to_svg_fill(fill.as_ref(), &mut defs, &mut grad_idx);
                body_svg.push_str(&format!(
                    "<g transform=\"{}\" opacity=\"{:.3}\"{}><circle cx=\"0\" cy=\"0\" r=\"{:.2}\" fill=\"{}\" {}/></g>",
                    transform, op, filter_attr, radius, fill_val, st_attr
                ));
            }
            ResolvedNodeBody::Ellipse {
                rx,
                ry,
                fill,
                stroke,
            } => {
                let st_attr = format_stroke_spec(stroke.as_ref(), &mut defs, &mut grad_idx);
                let fill_val = paint_to_svg_fill(fill.as_ref(), &mut defs, &mut grad_idx);
                body_svg.push_str(&format!(
                    "<g transform=\"{}\" opacity=\"{:.3}\"{}><ellipse cx=\"0\" cy=\"0\" rx=\"{:.2}\" ry=\"{:.2}\" fill=\"{}\" {}/></g>",
                    transform, op, filter_attr, rx, ry, fill_val, st_attr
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
                let fill_val = paint_to_svg_fill(fill.as_ref(), &mut defs, &mut grad_idx);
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
                    format!("<path d=\"{}\" fill=\"{}\" {}/>", d, fill_val, st_attr)
                } else {
                    let pts = raw_pts
                        .iter()
                        .map(|p| format!("{:.2},{:.2}", p[0], p[1]))
                        .collect::<Vec<_>>()
                        .join(" ");
                    format!(
                        "<polygon points=\"{}\" fill=\"{}\" {}/>",
                        pts, fill_val, st_attr
                    )
                };
                body_svg.push_str(&format!(
                    "<g transform=\"{}\" opacity=\"{:.3}\"{}>{}</g>",
                    transform, op, filter_attr, shape_el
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
                    "<g transform=\"{}\" opacity=\"{:.3}\"{}><line x1=\"{:.2}\" y1=\"{:.2}\" x2=\"{:.2}\" y2=\"{:.2}\" {}/></g>",
                    transform, op, filter_attr, x1, y1, x2, y2, st_attr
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
                let st_attr = format_stroke_spec(stroke.as_ref(), &mut defs, &mut grad_idx);
                let fill_val = paint_to_svg_fill(fill.as_ref(), &mut defs, &mut grad_idx);
                let rule = match fill_rule {
                    FillRule::EvenOdd => "evenodd",
                    FillRule::NonZero => "nonzero",
                };
                let trim_attr = if *trim_start > 0.001
                    || *trim_end < 0.999
                    || trim_offset.abs() > 0.001
                {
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
                    "<g transform=\"{}\" opacity=\"{:.3}\"{}><path d=\"{}\" fill=\"{}\" fill-rule=\"{}\" {}{}/></g>",
                    transform, op, filter_attr, xml_escape(d), fill_val, rule, st_attr, trim_attr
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
                let fill_val = paint_to_svg_fill(Some(fill), &mut defs, &mut grad_idx);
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
                let line_h = font_size * line_height.max(0.8);
                let block_span = (lines.len().saturating_sub(1) as f32) * line_h;
                let y0 = match vertical_align {
                    rona_core::VerticalAlign::Top => font_size * 0.85,
                    rona_core::VerticalAlign::Middle => -block_span * 0.5 + font_size * 0.35,
                    rona_core::VerticalAlign::Bottom => -block_span - font_size * 0.15,
                };
                body_svg.push_str(&format!(
                    "<g transform=\"{}\" opacity=\"{:.3}\"{}>",
                    transform, op, filter_attr
                ));
                if let Some(bg) = background {
                    let bg_fill = paint_to_svg_fill(Some(&bg.paint), &mut defs, &mut grad_idx);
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
                                "<rect x=\"{:.2}\" y=\"{:.2}\" width=\"{:.2}\" height=\"{:.2}\" rx=\"{:.2}\" fill=\"{}\"/>",
                                bx,
                                by,
                                est_block_w,
                                total_h,
                                rx,
                                bg_fill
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
                                let ly = y0 + li as f32 * line_h - font_size * 0.78 - bg.padding_y * 0.55;
                                body_svg.push_str(&format!(
                                    "<rect x=\"{:.2}\" y=\"{:.2}\" width=\"{:.2}\" height=\"{:.2}\" rx=\"{:.2}\" fill=\"{}\"/>",
                                    lx, ly, lw, lh, rx, bg_fill
                                ));
                            }
                        }
                    }
                }
                if let Some(sh) = shadow {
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
                            "<text x=\"{:.2}\" y=\"{:.2}\" text-anchor=\"{}\" font-family=\"{}, sans-serif\" font-size=\"{:.2}\" font-weight=\"{}\" font-style=\"{}\" letter-spacing=\"{:.2}\" fill=\"{}\" opacity=\"0.65\"{}>{}</text>",
                            sh.offset_x,
                            y0 + li as f32 * line_h + sh.offset_y,
                            anchor,
                            xml_escape(fam),
                            font_size,
                            font_weight,
                            style,
                            letter_spacing,
                            xml_escape(&sh.color),
                            sh_flt,
                            xml_escape(line)
                        ));
                    }
                }
                for (li, line) in lines.iter().enumerate() {
                    body_svg.push_str(&format!(
                        "<text x=\"0\" y=\"{:.2}\" text-anchor=\"{}\" font-family=\"{}, sans-serif\" font-size=\"{:.2}\" font-weight=\"{}\" font-style=\"{}\" letter-spacing=\"{:.2}\" fill=\"{}\" {}{}>{}</text>",
                        y0 + li as f32 * line_h,
                        anchor,
                        xml_escape(fam),
                        font_size,
                        font_weight,
                        style,
                        letter_spacing,
                        fill_val,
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
                let line_h = font_size * line_height.max(0.8);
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
                                        wrapped_lines.last_mut().unwrap().push((si, std::mem::take(&mut buf)));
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
                    "<g transform=\"{}\" opacity=\"{:.3}\"{}>",
                    transform, op, filter_attr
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
                        let s_fill = span
                            .fill
                            .as_ref()
                            .map(|f| paint_to_svg_fill(Some(f.fallback()), &mut defs, &mut grad_idx))
                            .unwrap_or_else(|| "#ffffff".to_string());
                        let s_deco = match (span.underline, span.strikethrough) {
                            (true, true) => " text-decoration=\"underline line-through\"",
                            (true, false) => " text-decoration=\"underline\"",
                            (false, true) => " text-decoration=\"line-through\"",
                            (false, false) => "",
                        };
                        let s_st = format_stroke_spec(span.stroke.as_ref(), &mut defs, &mut grad_idx);
                        body_svg.push_str(&format!(
                            "<tspan font-family=\"{}, sans-serif\" font-size=\"{:.2}\" font-weight=\"{}\" font-style=\"{}\" fill=\"{}\" {}{}>{}</tspan>",
                            xml_escape(s_fam),
                            s_size,
                            s_wt,
                            s_style,
                            s_fill,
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
                                let fill_val =
                                    paint_to_svg_fill(fill.as_ref(), &mut defs, &mut grad_idx);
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
                                sub_svg.push_str(&format!(
                                    "<g transform=\"translate({:.2},{:.2}) rotate({:.2}) translate({:.2},{:.2}) scale({:.4},{:.4}) translate({:.2},{:.2})\" opacity=\"{:.3}\"{}><path d=\"{}\" fill=\"{}\" fill-rule=\"{}\" {}/></g>",
                                    cw * 0.5,
                                    ch * 0.5,
                                    sub_item.rotation_deg,
                                    sub_item.world_x,
                                    sub_item.world_y,
                                    sub_item.scale_x,
                                    sub_item.scale_y,
                                    -cw * 0.5,
                                    -ch * 0.5,
                                    sop,
                                    clip_attr,
                                    xml_escape(d),
                                    fill_val,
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
                        "<g transform=\"translate({:.2},{:.2}) {} scale({:.4},{:.4}) translate({:.2},{:.2})\" opacity=\"{:.3}\"{}>{}</g>",
                        rx_off,
                        ry_off,
                        transform,
                        ratio_scale,
                        ratio_scale,
                        -cw * 0.5,
                        -ch * 0.5,
                        op,
                        filter_attr,
                        sub_svg
                    ));
                }
            }
            ResolvedNodeBody::Custom { kind, data } => {
                if let Some(cr) = custom_renderer {
                    if let Some(frag) = cr.render_svg(item, kind, data) {
                        body_svg.push_str(&format!(
                            "<g transform=\"{}\" opacity=\"{:.3}\"{}>{}</g>",
                            transform, op, filter_attr, frag
                        ));
                    }
                }
            }
            _ => {}
        }
    }

    body_svg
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
    let Some(s) = stroke else {
        return "stroke=\"none\"".to_string();
    };
    if s.width <= 0.01 {
        return "stroke=\"none\"".to_string();
    }
    let paint_val = paint_to_svg_fill(Some(&s.paint), defs, grad_idx);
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
    let mut out = format!(
        "stroke=\"{}\" stroke-width=\"{:.2}\" stroke-linecap=\"{}\" stroke-linejoin=\"{}\" stroke-miterlimit=\"{:.2}\"",
        paint_val, s.width, cap, join, s.miter_limit
    );
    if !s.dash_array.is_empty() {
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
    for sh in shadows {
        ops.push_str(&format!(
            "<feDropShadow dx=\"{:.2}\" dy=\"{:.2}\" stdDeviation=\"{:.2}\" flood-color=\"{}\"/>",
            sh.offset_x,
            sh.offset_y,
            (sh.blur * 0.5).max(0.0),
            xml_escape(&sh.color)
        ));
    }
    for f in filters {
        match f {
            FilterEffect::Blur { radius } if *radius > 0.05 => {
                ops.push_str(&format!(
                    "<feGaussianBlur stdDeviation=\"{:.2}\"/>",
                    radius * 0.5
                ));
            }
            FilterEffect::Glow { color, radius, .. } if *radius > 0.05 => {
                ops.push_str(&format!(
                    "<feDropShadow dx=\"0\" dy=\"0\" stdDeviation=\"{:.2}\" flood-color=\"{}\"/>",
                    radius * 0.5,
                    xml_escape(color)
                ));
            }
            _ => {}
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

fn paint_to_svg_fill(paint: Option<&Paint>, defs: &mut String, grad_idx: &mut usize) -> String {
    let Some(paint) = paint else {
        return "none".to_string();
    };
    match paint {
        Paint::Solid(hex) => xml_escape(hex),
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
                s.push_str(&format!(
                    "<stop offset=\"{:.1}%\" stop-color=\"{}\"/>",
                    st.offset.clamp(0.0, 1.0) * 100.0,
                    xml_escape(&st.color)
                ));
            }
            s.push_str("</linearGradient>");
            defs.push_str(&s);
            format!("url(#{})", id)
        }
        Paint::RadialGradient {
            center,
            radius,
            stops,
            ..
        } => {
            let id = format!("rona_grad_{}", *grad_idx);
            *grad_idx += 1;
            let mut s = format!(
                "<radialGradient id=\"{}\" cx=\"{:.1}%\" cy=\"{:.1}%\" r=\"{:.1}%\">",
                id,
                center[0] * 100.0,
                center[1] * 100.0,
                radius * 100.0
            );
            for st in stops {
                s.push_str(&format!(
                    "<stop offset=\"{:.1}%\" stop-color=\"{}\"/>",
                    st.offset.clamp(0.0, 1.0) * 100.0,
                    xml_escape(&st.color)
                ));
            }
            s.push_str("</radialGradient>");
            defs.push_str(&s);
            format!("url(#{})", id)
        }
        Paint::ConicGradient {
            center,
            start_angle_deg,
            stops,
        } => {
            if stops.is_empty() {
                return "none".to_string();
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
                s.push_str(&format!(
                    "<stop offset=\"{:.1}%\" stop-color=\"{}\"/>",
                    st.offset.clamp(0.0, 1.0) * 100.0,
                    xml_escape(&st.color)
                ));
            }
            s.push_str("</linearGradient>");
            defs.push_str(&s);
            format!("url(#{})", id)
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
