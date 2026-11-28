use rona_core::{
    evaluate_rona, page_spec, DropShadow, FillRule, FilterEffect, LineCap, LineJoin, Paint,
    RenderPlan, ResolvedNodeBody, Rona, RonaPackage, StrokeSpec, TextAlign, TextBackgroundMode,
};

/// Mengekspor `RenderPlan` hasil `evaluate_rona` menjadi string SVG standar.
pub fn render_plan_to_svg(
    width: u32,
    height: u32,
    bg_hex: Option<&str>,
    plan: &RenderPlan,
    elements: &[RonaPackage],
) -> String {
    let w = width.max(1);
    let h = height.max(1);
    let mut defs = String::new();
    let mut grad_idx = 0usize;
    let body_svg =
        render_plan_to_svg_inner(w, h, bg_hex, plan, elements, &mut defs, &mut grad_idx);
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

fn render_plan_to_svg_inner(
    w: u32,
    h: u32,
    bg_hex: Option<&str>,
    plan: &RenderPlan,
    elements: &[RonaPackage],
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

    for item in &plan.items {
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
        if item.anchor_x.abs() > 0.01 || item.anchor_y.abs() > 0.01 {
            transform.push_str(&format!(
                " translate({:.2},{:.2})",
                -item.anchor_x, -item.anchor_y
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
                fill,
                stroke,
                ..
            } => {
                let st_attr = format_stroke_spec(stroke.as_ref(), &mut defs, &mut grad_idx);
                let fill_val = paint_to_svg_fill(fill.as_ref(), &mut defs, &mut grad_idx);
                let count = (*sides).max(3);
                let pts = if let Some(ir) = inner_radius {
                    let total = count * 2;
                    (0..total)
                        .map(|i| {
                            let r = if i % 2 == 0 { *radius } else { *ir };
                            let a = -std::f32::consts::FRAC_PI_2
                                + (i as f32 / (total as f32)) * std::f32::consts::TAU;
                            format!("{:.2},{:.2}", r * a.cos(), r * a.sin())
                        })
                        .collect::<Vec<_>>()
                        .join(" ")
                } else {
                    (0..count)
                        .map(|i| {
                            let a = -std::f32::consts::FRAC_PI_2
                                + (i as f32 / (count as f32)) * std::f32::consts::TAU;
                            format!("{:.2},{:.2}", radius * a.cos(), radius * a.sin())
                        })
                        .collect::<Vec<_>>()
                        .join(" ")
                };
                body_svg.push_str(&format!(
                    "<g transform=\"{}\" opacity=\"{:.3}\"{}><polygon points=\"{}\" fill=\"{}\" {}/></g>",
                    transform, op, filter_attr, pts, fill_val, st_attr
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
                let trim_attr = if *trim_start > 0.001 || *trim_end < 0.999 {
                    let s = trim_start.clamp(0.0, 1.0);
                    let e = trim_end.clamp(s, 1.0);
                    let len = ((e - s) * 100.0).max(0.01);
                    let off = -((s + trim_offset) * 100.0);
                    format!(
                        " pathLength=\"100\" stroke-dasharray=\"{:.2} 100\" stroke-dashoffset=\"{:.2}\"",
                        len, off
                    )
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
                wrap_width,
                fill,
                stroke,
                background,
                shadow,
                ..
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
                let lines = wrap_text_lines(&shown, *font_size, *wrap_width);
                let line_h = font_size * line_height.max(0.8);
                let y0 =
                    -((lines.len().saturating_sub(1) as f32) * line_h) * 0.5 + font_size * 0.35;
                let fam = if font_family.trim().is_empty() {
                    "sans-serif"
                } else {
                    font_family.as_str()
                };
                body_svg.push_str(&format!(
                    "<g transform=\"{}\" opacity=\"{:.3}\"{}>",
                    transform, op, filter_attr
                ));
                if let Some(bg) = background {
                    let bg_fill = paint_to_svg_fill(Some(&bg.paint), &mut defs, &mut grad_idx);
                    let rx = bg.corner_radius.max(0.0);
                    let metrics = crate::measure_text_layout(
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
                        &[],
                    );
                    let max_chars = lines.iter().map(|l| l.chars().count()).max().unwrap_or(1);
                    let measured_w = if metrics.width > 1.0 {
                        metrics.width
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
                            body_svg.push_str(&format!(
                                "<rect x=\"{:.2}\" y=\"{:.2}\" width=\"{:.2}\" height=\"{:.2}\" rx=\"{:.2}\" fill=\"{}\"/>",
                                bx,
                                -total_h * 0.5,
                                est_block_w,
                                total_h,
                                rx,
                                bg_fill
                            ));
                        }
                        TextBackgroundMode::PerLine => {
                            for (li, line) in lines.iter().enumerate() {
                                let line_w = metrics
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
                    for (li, line) in lines.iter().enumerate() {
                        body_svg.push_str(&format!(
                            "<text x=\"{:.2}\" y=\"{:.2}\" text-anchor=\"{}\" font-family=\"{}, sans-serif\" font-size=\"{:.2}\" font-weight=\"{}\" font-style=\"{}\" letter-spacing=\"{:.2}\" fill=\"{}\" opacity=\"0.65\">{}</text>",
                            sh.offset_x,
                            y0 + li as f32 * line_h + sh.offset_y,
                            anchor,
                            xml_escape(fam),
                            font_size,
                            font_weight,
                            style,
                            letter_spacing,
                            xml_escape(&sh.color),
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
                align,
                ..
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
                body_svg.push_str(&format!(
                    "<g transform=\"{}\" opacity=\"{:.3}\"{}><text x=\"0\" y=\"{:.2}\" text-anchor=\"{}\" font-family=\"{}, sans-serif\" font-size=\"{:.2}\" letter-spacing=\"{:.2}\">",
                    transform,
                    op,
                    filter_attr,
                    font_size * 0.35,
                    anchor,
                    xml_escape(base_fam),
                    font_size,
                    letter_spacing
                ));
                for span in spans {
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
                        xml_escape(span.text.fallback())
                    ));
                }
                body_svg.push_str("</text></g>");
            }
            ResolvedNodeBody::ComponentRef {
                target_id,
                param_overrides,
                ..
            } => {
                if let Some(el) = elements.iter().find(|e| e.manifest.id == *target_id) {
                    let cw = el.manifest.canvas.width.max(1) as f32;
                    let ch = el.manifest.canvas.height.max(1) as f32;
                    let sub_plan = evaluate_rona(&el.root, item.local_time, param_overrides);
                    let sub_svg = render_plan_to_svg_inner(
                        cw as u32,
                        ch as u32,
                        None,
                        &sub_plan,
                        elements,
                        &mut defs,
                        &mut grad_idx,
                    );
                    body_svg.push_str(&format!(
                        "<g transform=\"{} translate({:.2},{:.2})\" opacity=\"{:.3}\"{}>{}</g>",
                        transform,
                        -cw * 0.5,
                        -ch * 0.5,
                        op,
                        filter_attr,
                        sub_svg
                    ));
                }
            }
            _ => {}
        }
    }

    body_svg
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
        Paint::ConicGradient { .. } => xml_escape(paint.primary_hex()),
    }
}

/// Mengekspor node `Page` (vektor, teks, & elemen `.rnf`) menjadi string SVG standar melalui `evaluate_rona`.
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
