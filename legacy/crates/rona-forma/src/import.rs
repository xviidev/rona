use rona_core::{
    Bindable, CornerSpec, DashSpec, FillRule, GradientStop, Length, LineCap, LineJoin, Paint, Rona,
    RonaBody, ShapeGeometry, SizeSpec, StrokeSpec, TextAlign, TextDoc, TextSpan, Vec2,
};
use std::collections::HashMap;
use std::fmt::Write as _;

#[derive(Debug, Clone, Copy)]
struct Affine2D {
    a: f32,
    b: f32,
    c: f32,
    d: f32,
    e: f32,
    f: f32,
}

impl Affine2D {
    fn identity() -> Self {
        Self {
            a: 1.0,
            b: 0.0,
            c: 0.0,
            d: 1.0,
            e: 0.0,
            f: 0.0,
        }
    }

    fn mul(self, rhs: Self) -> Self {
        Self {
            a: self.a * rhs.a + self.c * rhs.b,
            b: self.b * rhs.a + self.d * rhs.b,
            c: self.a * rhs.c + self.c * rhs.d,
            d: self.b * rhs.c + self.d * rhs.d,
            e: self.a * rhs.e + self.c * rhs.f + self.e,
            f: self.b * rhs.e + self.d * rhs.f + self.f,
        }
    }

    fn map_point(self, x: f32, y: f32) -> (f32, f32) {
        (self.a * x + self.c * y + self.e, self.b * x + self.d * y + self.f)
    }

    fn is_axis_aligned_positive(self) -> bool {
        self.b.abs() < 1e-4 && self.c.abs() < 1e-4 && self.a > 1e-4 && self.d > 1e-4
    }

    fn uniform_scale(self) -> f32 {
        let sx = (self.a * self.a + self.b * self.b).sqrt();
        let sy = (self.c * self.c + self.d * self.d).sqrt();
        ((sx + sy) * 0.5).max(0.01)
    }

    fn to_svg_matrix_attr(self) -> String {
        format!(
            "matrix({:.6} {:.6} {:.6} {:.6} {:.6} {:.6})",
            self.a, self.b, self.c, self.d, self.e, self.f
        )
    }
}

fn parse_numbers(s: &str) -> Vec<f32> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let bytes = s.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        let ch = bytes[i] as char;
        let is_sign = (ch == '+' || ch == '-')
            && (cur.is_empty() || cur.ends_with('e') || cur.ends_with('E'));
        if ch.is_ascii_digit() || ch == '.' || ch == 'e' || ch == 'E' || is_sign {
            cur.push(ch);
        } else if !cur.is_empty() {
            if let Ok(v) = cur.parse::<f32>() {
                out.push(v);
            }
            cur.clear();
            if ch == '+' || ch == '-' {
                cur.push(ch);
            }
        }
        i += 1;
    }
    if !cur.is_empty() {
        if let Ok(v) = cur.parse::<f32>() {
            out.push(v);
        }
    }
    out
}

fn parse_transform(attr: &str) -> Affine2D {
    let mut tf = Affine2D::identity();
    let mut rest = attr.trim();
    while let Some(open) = rest.find('(') {
        let name = rest[..open].trim().trim_start_matches(',').trim();
        let after = &rest[open + 1..];
        let Some(close) = after.find(')') else {
            break;
        };
        let nums = parse_numbers(&after[..close]);
        let step = match name {
            "translate" => {
                let tx = nums.first().copied().unwrap_or(0.0);
                let ty = nums.get(1).copied().unwrap_or(0.0);
                Affine2D {
                    a: 1.0,
                    b: 0.0,
                    c: 0.0,
                    d: 1.0,
                    e: tx,
                    f: ty,
                }
            }
            "scale" => {
                let sx = nums.first().copied().unwrap_or(1.0);
                let sy = nums.get(1).copied().unwrap_or(sx);
                Affine2D {
                    a: sx,
                    b: 0.0,
                    c: 0.0,
                    d: sy,
                    e: 0.0,
                    f: 0.0,
                }
            }
            "rotate" => {
                let deg = nums.first().copied().unwrap_or(0.0);
                let rad = deg.to_radians();
                let (sin, cos) = rad.sin_cos();
                let rot = Affine2D {
                    a: cos,
                    b: sin,
                    c: -sin,
                    d: cos,
                    e: 0.0,
                    f: 0.0,
                };
                if nums.len() >= 3 {
                    let cx = nums[1];
                    let cy = nums[2];
                    let t1 = Affine2D {
                        a: 1.0,
                        b: 0.0,
                        c: 0.0,
                        d: 1.0,
                        e: cx,
                        f: cy,
                    };
                    let t2 = Affine2D {
                        a: 1.0,
                        b: 0.0,
                        c: 0.0,
                        d: 1.0,
                        e: -cx,
                        f: -cy,
                    };
                    t1.mul(rot).mul(t2)
                } else {
                    rot
                }
            }
            "matrix" if nums.len() >= 6 => Affine2D {
                a: nums[0],
                b: nums[1],
                c: nums[2],
                d: nums[3],
                e: nums[4],
                f: nums[5],
            },
            _ => Affine2D::identity(),
        };
        tf = tf.mul(step);
        rest = &after[close + 1..];
    }
    tf
}

fn parse_length(raw: &str) -> Option<f32> {
    let t = raw.trim().trim_end_matches("px").trim();
    t.parse::<f32>().ok()
}

fn parse_pct_or_unit(raw: &str, default_val: f32) -> f32 {
    let t = raw.trim();
    if let Some(pct) = t.strip_suffix('%') {
        pct.trim()
            .parse::<f32>()
            .map(|v| (v / 100.0).clamp(0.0, 1.0))
            .unwrap_or(default_val)
    } else {
        t.parse::<f32>().unwrap_or(default_val).clamp(0.0, 1.0)
    }
}

fn parse_style_map<'a>(node: &roxmltree::Node<'a, 'a>) -> HashMap<String, String> {
    let mut map = HashMap::new();
    for attr in node.attributes() {
        if attr.name() != "style" {
            map.insert(attr.name().to_string(), attr.value().trim().to_string());
        }
    }
    if let Some(style) = node.attribute("style") {
        for decl in style.split(';') {
            if let Some((k, v)) = decl.split_once(':') {
                let key = k.trim().to_ascii_lowercase();
                let val = v.trim().to_string();
                if !key.is_empty() && !val.is_empty() {
                    map.insert(key, val);
                }
            }
        }
    }
    map
}

fn rgba_to_hex(r: u8, g: u8, b: u8, a: u8) -> String {
    if a == 255 {
        format!("#{r:02X}{g:02X}{b:02X}")
    } else {
        format!("#{r:02X}{g:02X}{b:02X}{a:02X}")
    }
}

fn parse_svg_color(raw: &str, alpha_mul: f32) -> Option<String> {
    let s = raw.trim();
    if s.is_empty() || s.eq_ignore_ascii_case("none") || s.eq_ignore_ascii_case("transparent") {
        return None;
    }
    let mul_a = |r: u8, g: u8, b: u8, a: u8| -> String {
        let fa = ((a as f32 / 255.0) * alpha_mul.clamp(0.0, 1.0) * 255.0).round() as u8;
        rgba_to_hex(r, g, b, fa)
    };
    if let Some(hex) = s.strip_prefix('#') {
        let bytes: Vec<u8> = match hex.len() {
            3 => hex
                .chars()
                .filter_map(|c| c.to_digit(16).map(|d| (d * 17) as u8))
                .collect(),
            4 => hex
                .chars()
                .filter_map(|c| c.to_digit(16).map(|d| (d * 17) as u8))
                .collect(),
            6 | 8 => (0..hex.len())
                .step_by(2)
                .filter_map(|i| u8::from_str_radix(&hex[i..i + 2], 16).ok())
                .collect(),
            _ => Vec::new(),
        };
        return match bytes.len() {
            3 => Some(mul_a(bytes[0], bytes[1], bytes[2], 255)),
            4 => Some(mul_a(bytes[0], bytes[1], bytes[2], bytes[3])),
            _ => None,
        };
    }
    let low = s.to_ascii_lowercase();
    if let Some(inner) = low
        .strip_prefix("rgba(")
        .or_else(|| low.strip_prefix("rgb("))
        .and_then(|x| x.strip_suffix(')'))
    {
        let nums = parse_numbers(inner);
        if nums.len() >= 3 {
            let r = nums[0].clamp(0.0, 255.0).round() as u8;
            let g = nums[1].clamp(0.0, 255.0).round() as u8;
            let b = nums[2].clamp(0.0, 255.0).round() as u8;
            let a = nums
                .get(3)
                .map(|v| (v.clamp(0.0, 1.0) * 255.0).round() as u8)
                .unwrap_or(255);
            return Some(mul_a(r, g, b, a));
        }
    }
    let named = match low.as_str() {
        "white" => Some((255, 255, 255)),
        "black" => Some((0, 0, 0)),
        "red" => Some((255, 0, 0)),
        "green" => Some((0, 128, 0)),
        "blue" => Some((0, 0, 255)),
        "yellow" => Some((255, 255, 0)),
        "cyan" | "aqua" => Some((0, 255, 255)),
        "magenta" | "fuchsia" => Some((255, 0, 255)),
        "orange" => Some((255, 165, 0)),
        "purple" => Some((128, 0, 128)),
        "gray" | "grey" => Some((128, 128, 128)),
        "currentcolor" => Some((255, 255, 255)),
        _ => None,
    };
    named.map(|(r, g, b)| mul_a(r, g, b, 255))
}

#[derive(Debug, Clone)]
struct InheritedStyle {
    fill: Option<String>,
    fill_opacity: f32,
    fill_rule: FillRule,
    stroke: Option<String>,
    stroke_width: f32,
    stroke_opacity: f32,
    line_cap: LineCap,
    line_join: LineJoin,
    dash_array: Vec<f32>,
    opacity: f32,
    font_family: String,
    font_size: f32,
    font_weight: u16,
    italic: bool,
    text_align: TextAlign,
}

impl Default for InheritedStyle {
    fn default() -> Self {
        Self {
            fill: Some("#000000".to_string()),
            fill_opacity: 1.0,
            fill_rule: FillRule::NonZero,
            stroke: None,
            stroke_width: 1.0,
            stroke_opacity: 1.0,
            line_cap: LineCap::Butt,
            line_join: LineJoin::Miter,
            dash_array: Vec::new(),
            opacity: 1.0,
            font_family: "Inter".to_string(),
            font_size: 24.0,
            font_weight: 400,
            italic: false,
            text_align: TextAlign::Left,
        }
    }
}

impl InheritedStyle {
    fn apply(&self, attrs: &HashMap<String, String>) -> Self {
        let mut s = self.clone();
        if let Some(v) = attrs.get("fill") {
            if v.eq_ignore_ascii_case("none") {
                s.fill = None;
            } else {
                s.fill = Some(v.clone());
            }
        }
        if let Some(v) = attrs.get("fill-opacity").and_then(|x| x.parse::<f32>().ok()) {
            s.fill_opacity = v.clamp(0.0, 1.0);
        }
        if let Some(v) = attrs.get("fill-rule") {
            s.fill_rule = if v.eq_ignore_ascii_case("evenodd") {
                FillRule::EvenOdd
            } else {
                FillRule::NonZero
            };
        }
        if let Some(v) = attrs.get("stroke") {
            if v.eq_ignore_ascii_case("none") {
                s.stroke = None;
            } else {
                s.stroke = Some(v.clone());
            }
        }
        if let Some(v) = attrs.get("stroke-width").and_then(|x| parse_length(x)) {
            s.stroke_width = v.max(0.0);
        }
        if let Some(v) = attrs.get("stroke-opacity").and_then(|x| x.parse::<f32>().ok()) {
            s.stroke_opacity = v.clamp(0.0, 1.0);
        }
        if let Some(v) = attrs.get("stroke-linecap") {
            s.line_cap = match v.to_ascii_lowercase().as_str() {
                "round" => LineCap::Round,
                "square" => LineCap::Square,
                _ => LineCap::Butt,
            };
        }
        if let Some(v) = attrs.get("stroke-linejoin") {
            s.line_join = match v.to_ascii_lowercase().as_str() {
                "round" => LineJoin::Round,
                "bevel" => LineJoin::Bevel,
                _ => LineJoin::Miter,
            };
        }
        if let Some(v) = attrs.get("stroke-dasharray") {
            if v.eq_ignore_ascii_case("none") {
                s.dash_array.clear();
            } else {
                s.dash_array = parse_numbers(v);
            }
        }
        if let Some(v) = attrs.get("opacity").and_then(|x| x.parse::<f32>().ok()) {
            s.opacity = (s.opacity * v.clamp(0.0, 1.0)).clamp(0.0, 1.0);
        }
        if let Some(v) = attrs.get("font-family") {
            let fam = v
                .split(',')
                .next()
                .unwrap_or(v)
                .trim()
                .trim_matches('"')
                .trim_matches('\'');
            if !fam.is_empty() {
                s.font_family = fam.to_string();
            }
        }
        if let Some(v) = attrs.get("font-size").and_then(|x| parse_length(x)) {
            s.font_size = v.max(4.0);
        }
        if let Some(v) = attrs.get("font-weight") {
            s.font_weight = match v.to_ascii_lowercase().as_str() {
                "bold" => 700,
                "normal" => 400,
                "lighter" => 300,
                "bolder" => 800,
                other => other.parse::<u16>().unwrap_or(s.font_weight).clamp(100, 900),
            };
        }
        if let Some(v) = attrs.get("font-style") {
            s.italic = v.eq_ignore_ascii_case("italic") || v.eq_ignore_ascii_case("oblique");
        }
        if let Some(v) = attrs.get("text-anchor") {
            s.text_align = match v.to_ascii_lowercase().as_str() {
                "middle" => TextAlign::Center,
                "end" => TextAlign::Right,
                _ => TextAlign::Left,
            };
        }
        s
    }

    fn resolve_paint(
        raw: &Option<String>,
        alpha_mul: f32,
        gradients: &HashMap<String, Paint>,
    ) -> Option<Paint> {
        let s = raw.as_deref()?.trim();
        if s.eq_ignore_ascii_case("none") {
            return None;
        }
        if let Some(url_inner) = s.strip_prefix("url(").and_then(|x| x.strip_suffix(')')) {
            let id = url_inner
                .trim()
                .trim_matches('"')
                .trim_matches('\'')
                .trim_start_matches('#');
            if let Some(grad) = gradients.get(id) {
                return Some(grad.clone());
            }
        }
        parse_svg_color(s, alpha_mul).map(Paint::Solid)
    }

    fn build_fill(&self, gradients: &HashMap<String, Paint>) -> Option<Bindable<Paint>> {
        Self::resolve_paint(&self.fill, self.fill_opacity, gradients).map(Bindable::Static)
    }

    fn build_stroke(
        &self,
        scale: f32,
        gradients: &HashMap<String, Paint>,
    ) -> Option<StrokeSpec> {
        let paint = Self::resolve_paint(&self.stroke, self.stroke_opacity, gradients)?;
        let w = (self.stroke_width * scale).max(0.5);
        let pattern: Vec<f32> = self.dash_array.iter().map(|d| d * scale).collect();
        Some(StrokeSpec {
            paint,
            width: w,
            line_cap: self.line_cap,
            line_join: self.line_join,
            dash: if pattern.is_empty() {
                None
            } else {
                Some(DashSpec {
                    pattern,
                    offset: 0.0,
                })
            },
            ..Default::default()
        })
    }
}

fn collect_gradients(doc: &roxmltree::Document<'_>) -> HashMap<String, Paint> {
    let mut grads = HashMap::new();
    for node in doc.descendants() {
        let tag = node.tag_name().name();
        if tag != "linearGradient" && tag != "radialGradient" {
            continue;
        }
        let Some(id) = node.attribute("id") else {
            continue;
        };
        let mut stops = Vec::new();
        for ch in node.children().filter(|c| c.tag_name().name() == "stop") {
            let attrs = parse_style_map(&ch);
            let offset = attrs
                .get("offset")
                .map(|o| parse_pct_or_unit(o, 0.0))
                .unwrap_or(0.0);
            let op = attrs
                .get("stop-opacity")
                .and_then(|o| o.parse::<f32>().ok())
                .unwrap_or(1.0);
            let col = attrs
                .get("stop-color")
                .and_then(|c| parse_svg_color(c, op))
                .unwrap_or_else(|| "#000000".to_string());
            stops.push(GradientStop { offset, color: col });
        }
        if stops.is_empty() {
            continue;
        }
        if tag == "linearGradient" {
            let x1 = node
                .attribute("x1")
                .map(|v| parse_pct_or_unit(v, 0.0))
                .unwrap_or(0.0);
            let y1 = node
                .attribute("y1")
                .map(|v| parse_pct_or_unit(v, 0.0))
                .unwrap_or(0.0);
            let x2 = node
                .attribute("x2")
                .map(|v| parse_pct_or_unit(v, 1.0))
                .unwrap_or(1.0);
            let y2 = node
                .attribute("y2")
                .map(|v| parse_pct_or_unit(v, 0.0))
                .unwrap_or(0.0);
            grads.insert(
                id.to_string(),
                Paint::LinearGradient {
                    start: [x1, y1],
                    end: [x2, y2],
                    stops,
                },
            );
        } else {
            let cx = node
                .attribute("cx")
                .map(|v| parse_pct_or_unit(v, 0.5))
                .unwrap_or(0.5);
            let cy = node
                .attribute("cy")
                .map(|v| parse_pct_or_unit(v, 0.5))
                .unwrap_or(0.5);
            let r = node
                .attribute("r")
                .map(|v| parse_pct_or_unit(v, 0.5))
                .unwrap_or(0.5);
            grads.insert(
                id.to_string(),
                Paint::RadialGradient {
                    center: [cx, cy],
                    focal: None,
                    radius: r,
                    stops,
                },
            );
        }
    }
    grads
}

/// Menggunakan `resvg::usvg` untuk meratakan 1 elemen `<path>`/`<polygon>`/`<polyline>` beserta
/// transformasinya menjadi path kurva kubik/garis akurat + bounding box lokal.
fn resolve_single_svg_path_geometry(
    tag: &str,
    geom_attr: &str,
    tf: Affine2D,
) -> Option<(String, f32, f32, f32, f32)> {
    use resvg::tiny_skia::PathSegment;
    use resvg::usvg::{NodeKind, TreeParsing};

    let mini_svg = format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="10000" height="10000"><{tag} {geom_attr} transform="{}" fill="#000000"/></svg>"##,
        tf.to_svg_matrix_attr()
    );
    let tree = resvg::usvg::Tree::from_str(&mini_svg, &resvg::usvg::Options::default()).ok()?;

    fn find_first_path(
        node: &resvg::usvg::Node,
        parent_tf: resvg::usvg::Transform,
    ) -> Option<(resvg::tiny_skia::Path, resvg::usvg::Transform)> {
        let kind = node.borrow();
        match &*kind {
            NodeKind::Group(g) => {
                let tf = parent_tf.pre_concat(g.transform);
                drop(kind);
                for ch in node.children() {
                    if let Some(hit) = find_first_path(&ch, tf) {
                        return Some(hit);
                    }
                }
                None
            }
            NodeKind::Path(p) => Some(((*p.data).clone(), parent_tf)),
            _ => None,
        }
    }

    let (path, ptf) = find_first_path(&tree.root, resvg::usvg::Transform::identity())?;
    let mut min_x = f32::INFINITY;
    let mut max_x = f32::NEG_INFINITY;
    let mut min_y = f32::INFINITY;
    let mut max_y = f32::NEG_INFINITY;
    for seg in path.segments() {
        let mut touch = |x: f32, y: f32| {
            let mut pt = resvg::tiny_skia::Point::from_xy(x, y);
            ptf.map_point(&mut pt);
            min_x = min_x.min(pt.x);
            max_x = max_x.max(pt.x);
            min_y = min_y.min(pt.y);
            max_y = max_y.max(pt.y);
        };
        match seg {
            PathSegment::MoveTo(p) | PathSegment::LineTo(p) => touch(p.x, p.y),
            PathSegment::QuadTo(p1, p2) => {
                touch(p1.x, p1.y);
                touch(p2.x, p2.y);
            }
            PathSegment::CubicTo(p1, p2, p3) => {
                touch(p1.x, p1.y);
                touch(p2.x, p2.y);
                touch(p3.x, p3.y);
            }
            PathSegment::Close => {}
        }
    }
    if !min_x.is_finite() || !min_y.is_finite() {
        return None;
    }
    let bw = (max_x - min_x).max(1.0);
    let bh = (max_y - min_y).max(1.0);
    let cx = min_x + bw * 0.5;
    let cy = min_y + bh * 0.5;

    let mut d = String::new();
    let map_xy = |x: f32, y: f32| -> (f32, f32) {
        let mut pt = resvg::tiny_skia::Point::from_xy(x, y);
        ptf.map_point(&mut pt);
        (pt.x - cx, pt.y - cy)
    };
    for seg in path.segments() {
        match seg {
            PathSegment::MoveTo(p) => {
                let (x, y) = map_xy(p.x, p.y);
                let _ = write!(d, "M {x:.2} {y:.2} ");
            }
            PathSegment::LineTo(p) => {
                let (x, y) = map_xy(p.x, p.y);
                let _ = write!(d, "L {x:.2} {y:.2} ");
            }
            PathSegment::QuadTo(p1, p2) => {
                let (x1, y1) = map_xy(p1.x, p1.y);
                let (x2, y2) = map_xy(p2.x, p2.y);
                let _ = write!(d, "Q {x1:.2} {y1:.2} {x2:.2} {y2:.2} ");
            }
            PathSegment::CubicTo(p1, p2, p3) => {
                let (x1, y1) = map_xy(p1.x, p1.y);
                let (x2, y2) = map_xy(p2.x, p2.y);
                let (x3, y3) = map_xy(p3.x, p3.y);
                let _ = write!(
                    d,
                    "C {x1:.2} {y1:.2} {x2:.2} {y2:.2} {x3:.2} {y3:.2} "
                );
            }
            PathSegment::Close => d.push_str("Z "),
        }
    }
    let d = d.trim().to_string();
    if d.is_empty() {
        return None;
    }
    Some((d, cx, cy, bw, bh))
}

fn node_label(node: &roxmltree::Node<'_, '_>, fallback: &str, idx: usize) -> String {
    if let Some(id) = node.attribute("id") {
        let t = id.trim();
        if !t.is_empty() {
            return t.to_string();
        }
    }
    format!("{fallback} {}", idx + 1)
}

fn collect_text_content(node: &roxmltree::Node<'_, '_>) -> String {
    let mut out = String::new();
    for ch in node.children() {
        if ch.is_text() {
            if let Some(t) = ch.text() {
                out.push_str(t);
            }
        } else if ch.tag_name().name() == "tspan" {
            if !out.is_empty() && !out.ends_with('\n') && ch.attribute("dy").is_some() {
                out.push('\n');
            }
            out.push_str(&collect_text_content(&ch));
        }
    }
    out.trim().to_string()
}

fn convert_svg_element(
    node: &roxmltree::Node<'_, '_>,
    parent_tf: Affine2D,
    parent_style: &InheritedStyle,
    gradients: &HashMap<String, Paint>,
    origin_cx: f32,
    origin_cy: f32,
    counter: &mut usize,
) -> Option<Rona> {
    if !node.is_element() {
        return None;
    }
    let tag = node.tag_name().name();
    if matches!(
        tag,
        "defs" | "style" | "metadata" | "title" | "desc" | "clipPath" | "mask" | "filter"
    ) {
        return None;
    }
    let attrs = parse_style_map(node);
    if attrs
        .get("display")
        .is_some_and(|v| v.eq_ignore_ascii_case("none"))
        || attrs
            .get("visibility")
            .is_some_and(|v| v.eq_ignore_ascii_case("hidden"))
    {
        return None;
    }

    let local_tf = attrs
        .get("transform")
        .map(|t| parse_transform(t))
        .unwrap_or_else(Affine2D::identity);
    let tf = parent_tf.mul(local_tf);
    let style = parent_style.apply(&attrs);
    let scale = tf.uniform_scale();

    match tag {
        "svg" | "g" => {
            let mut children = Vec::new();
            for ch in node.children() {
                if let Some(child_node) =
                    convert_svg_element(&ch, tf, &style, gradients, origin_cx, origin_cy, counter)
                {
                    children.push(child_node);
                }
            }
            if children.is_empty() {
                return None;
            }
            if tag == "g" && children.len() == 1 && node.attribute("id").is_none() {
                return Some(children.remove(0));
            }
            let (bw, bh) = compute_children_bounds(&children);
            let idx = *counter;
            *counter += 1;
            let mut grp = Rona::new(node_label(node, "Grup", idx), RonaBody::Empty);
            grp.placement.width = SizeSpec::px(bw);
            grp.placement.height = SizeSpec::px(bh);
            grp.style.opacity = 1.0;
            grp.children = children;
            Some(grp)
        }
        "rect" => {
            let x = attrs.get("x").and_then(|v| parse_length(v)).unwrap_or(0.0);
            let y = attrs.get("y").and_then(|v| parse_length(v)).unwrap_or(0.0);
            let w = attrs.get("width").and_then(|v| parse_length(v)).unwrap_or(0.0);
            let h = attrs.get("height").and_then(|v| parse_length(v)).unwrap_or(0.0);
            if w <= 0.0 || h <= 0.0 {
                return None;
            }
            let fill = style.build_fill(gradients);
            let stroke = style.build_stroke(scale, gradients);
            if fill.is_none() && stroke.is_none() {
                return None;
            }
            let rx = attrs
                .get("rx")
                .or_else(|| attrs.get("ry"))
                .and_then(|v| parse_length(v))
                .unwrap_or(0.0)
                .max(0.0);
            let idx = *counter;
            *counter += 1;
            if tf.is_axis_aligned_positive() {
                let (x0, y0) = tf.map_point(x, y);
                let (x1, y1) = tf.map_point(x + w, y + h);
                let rw = (x1 - x0).abs().max(1.0);
                let rh = (y1 - y0).abs().max(1.0);
                let r = (rx * scale).min(rw * 0.5).min(rh * 0.5);
                let mut layer = Rona::new(
                    node_label(node, "Kotak", idx),
                    RonaBody::Shape(ShapeGeometry::Rect {
                        width: rw,
                        height: rh,
                    }),
                );
                if let Some(f) = fill {
                    layer.style.fills.push(f);
                }
                if let Some(st) = stroke {
                    layer.style.strokes.push(st);
                }
                if r > 0.0 {
                    layer.style.corners = CornerSpec::all(r);
                }
                layer.placement.x = Length::Px((x0 + x1) * 0.5 - origin_cx);
                layer.placement.y = Length::Px((y0 + y1) * 0.5 - origin_cy);
                layer.placement.width = SizeSpec::px(rw);
                layer.placement.height = SizeSpec::px(rh);
                layer.style.opacity = style.opacity;
                Some(layer)
            } else {
                let geom = format!(r#"x="{x}" y="{y}" width="{w}" height="{h}" rx="{rx}""#);
                let (d, cx, cy, bw, bh) = resolve_single_svg_path_geometry("rect", &geom, tf)?;
                let mut layer = Rona::new(
                    node_label(node, "Kotak", idx),
                    RonaBody::Shape(ShapeGeometry::Path {
                        d: Bindable::Static(d),
                        trim_start: 0.0,
                        trim_end: 1.0,
                        trim_offset: 0.0,
                        fill_rule: style.fill_rule,
                    }),
                );
                if let Some(f) = fill {
                    layer.style.fills.push(f);
                }
                if let Some(st) = stroke {
                    layer.style.strokes.push(st);
                }
                layer.placement.x = Length::Px(cx - origin_cx);
                layer.placement.y = Length::Px(cy - origin_cy);
                layer.placement.width = SizeSpec::px(bw);
                layer.placement.height = SizeSpec::px(bh);
                layer.style.opacity = style.opacity;
                Some(layer)
            }
        }
        "circle" => {
            let cx = attrs.get("cx").and_then(|v| parse_length(v)).unwrap_or(0.0);
            let cy = attrs.get("cy").and_then(|v| parse_length(v)).unwrap_or(0.0);
            let r = attrs.get("r").and_then(|v| parse_length(v)).unwrap_or(0.0);
            if r <= 0.0 {
                return None;
            }
            let fill = style.build_fill(gradients);
            let stroke = style.build_stroke(scale, gradients);
            if fill.is_none() && stroke.is_none() {
                return None;
            }
            let idx = *counter;
            *counter += 1;
            let (mcx, mcy) = tf.map_point(cx, cy);
            let rx = r * (tf.a * tf.a + tf.b * tf.b).sqrt();
            let ry = r * (tf.c * tf.c + tf.d * tf.d).sqrt();
            let mut layer = if (rx - ry).abs() < 0.5 {
                Rona::new(
                    node_label(node, "Lingkaran", idx),
                    RonaBody::Shape(ShapeGeometry::Circle {
                        radius: rx.max(0.5),
                    }),
                )
            } else {
                Rona::new(
                    node_label(node, "Elips", idx),
                    RonaBody::Shape(ShapeGeometry::Ellipse {
                        rx: rx.max(0.5),
                        ry: ry.max(0.5),
                    }),
                )
            };
            if let Some(f) = fill {
                layer.style.fills.push(f);
            }
            if let Some(st) = stroke {
                layer.style.strokes.push(st);
            }
            layer.placement.x = Length::Px(mcx - origin_cx);
            layer.placement.y = Length::Px(mcy - origin_cy);
            layer.placement.width = SizeSpec::px((rx * 2.0).max(1.0));
            layer.placement.height = SizeSpec::px((ry * 2.0).max(1.0));
            layer.style.opacity = style.opacity;
            Some(layer)
        }
        "ellipse" => {
            let cx = attrs.get("cx").and_then(|v| parse_length(v)).unwrap_or(0.0);
            let cy = attrs.get("cy").and_then(|v| parse_length(v)).unwrap_or(0.0);
            let rx = attrs.get("rx").and_then(|v| parse_length(v)).unwrap_or(0.0);
            let ry = attrs.get("ry").and_then(|v| parse_length(v)).unwrap_or(0.0);
            if rx <= 0.0 || ry <= 0.0 {
                return None;
            }
            let fill = style.build_fill(gradients);
            let stroke = style.build_stroke(scale, gradients);
            if fill.is_none() && stroke.is_none() {
                return None;
            }
            let idx = *counter;
            *counter += 1;
            let (mcx, mcy) = tf.map_point(cx, cy);
            let srx = (rx * (tf.a * tf.a + tf.b * tf.b).sqrt()).max(0.5);
            let sry = (ry * (tf.c * tf.c + tf.d * tf.d).sqrt()).max(0.5);
            let mut layer = Rona::new(
                node_label(node, "Elips", idx),
                RonaBody::Shape(ShapeGeometry::Ellipse { rx: srx, ry: sry }),
            );
            if let Some(f) = fill {
                layer.style.fills.push(f);
            }
            if let Some(st) = stroke {
                layer.style.strokes.push(st);
            }
            layer.placement.x = Length::Px(mcx - origin_cx);
            layer.placement.y = Length::Px(mcy - origin_cy);
            layer.placement.width = SizeSpec::px((srx * 2.0).max(1.0));
            layer.placement.height = SizeSpec::px((sry * 2.0).max(1.0));
            layer.style.opacity = style.opacity;
            Some(layer)
        }
        "line" => {
            let x1 = attrs.get("x1").and_then(|v| parse_length(v)).unwrap_or(0.0);
            let y1 = attrs.get("y1").and_then(|v| parse_length(v)).unwrap_or(0.0);
            let x2 = attrs.get("x2").and_then(|v| parse_length(v)).unwrap_or(0.0);
            let y2 = attrs.get("y2").and_then(|v| parse_length(v)).unwrap_or(0.0);
            let stroke = style.build_stroke(scale, gradients)?;
            let (mx1, my1) = tf.map_point(x1, y1);
            let (mx2, my2) = tf.map_point(x2, y2);
            let cx = (mx1 + mx2) * 0.5;
            let cy = (my1 + my2) * 0.5;
            let idx = *counter;
            *counter += 1;
            let mut layer = Rona::new(
                node_label(node, "Garis", idx),
                RonaBody::Shape(ShapeGeometry::Line {
                    from: Vec2::new(mx1 - cx, my1 - cy),
                    to: Vec2::new(mx2 - cx, my2 - cy),
                }),
            );
            layer.style.strokes.push(stroke);
            layer.placement.x = Length::Px(cx - origin_cx);
            layer.placement.y = Length::Px(cy - origin_cy);
            layer.placement.width = SizeSpec::px((mx2 - mx1).abs().max(2.0));
            layer.placement.height = SizeSpec::px((my2 - my1).abs().max(2.0));
            layer.style.opacity = style.opacity;
            Some(layer)
        }
        "path" | "polygon" | "polyline" => {
            let fill = style.build_fill(gradients);
            let stroke = style.build_stroke(scale, gradients);
            if fill.is_none() && stroke.is_none() {
                return None;
            }
            let geom = if tag == "path" {
                let d = attrs.get("d")?.trim();
                if d.is_empty() {
                    return None;
                }
                format!(r#"d="{}""#, d.replace('"', "&quot;"))
            } else {
                let pts = attrs.get("points")?.trim();
                if pts.is_empty() {
                    return None;
                }
                format!(r#"points="{}""#, pts.replace('"', "&quot;"))
            };
            let (d, cx, cy, bw, bh) = resolve_single_svg_path_geometry(tag, &geom, tf)?;
            let idx = *counter;
            *counter += 1;
            let fallback = match tag {
                "polygon" => "Poligon",
                "polyline" => "Garis Path",
                _ => "Path",
            };
            let mut layer = Rona::new(
                node_label(node, fallback, idx),
                RonaBody::Shape(ShapeGeometry::Path {
                    d: Bindable::Static(d),
                    trim_start: 0.0,
                    trim_end: 1.0,
                    trim_offset: 0.0,
                    fill_rule: style.fill_rule,
                }),
            );
            if let Some(f) = fill {
                layer.style.fills.push(f);
            }
            if let Some(st) = stroke {
                layer.style.strokes.push(st);
            }
            layer.placement.x = Length::Px(cx - origin_cx);
            layer.placement.y = Length::Px(cy - origin_cy);
            layer.placement.width = SizeSpec::px(bw);
            layer.placement.height = SizeSpec::px(bh);
            layer.style.opacity = style.opacity;
            Some(layer)
        }
        "text" => {
            let content = collect_text_content(node);
            if content.is_empty() {
                return None;
            }
            let x = attrs.get("x").and_then(|v| parse_length(v)).unwrap_or(0.0);
            let y = attrs.get("y").and_then(|v| parse_length(v)).unwrap_or(0.0);
            let (mx, my) = tf.map_point(x, y);
            let font_size = (style.font_size * scale).max(8.0);
            let fill = InheritedStyle::resolve_paint(&style.fill, style.fill_opacity, gradients)
                .unwrap_or_else(|| Paint::Solid("#FFFFFF".to_string()));
            let mut span = TextSpan::plain(content.clone());
            span.italic = style.italic;
            let mut doc = TextDoc::default();
            doc.spans = vec![span];
            doc.font_family = style.font_family.clone();
            doc.font_size = font_size;
            doc.font_weight = style.font_weight;
            doc.align = style.text_align;
            doc.fill = fill;
            let est_w = (content.chars().count() as f32 * font_size * 0.62).max(font_size * 2.0);
            let est_h = (content.lines().count().max(1) as f32 * font_size * 1.25).max(font_size);
            let idx = *counter;
            *counter += 1;
            let mut layer = Rona::new(node_label(node, "Teks", idx), RonaBody::Text(doc));
            layer.placement.x = Length::Px(mx - origin_cx);
            layer.placement.y = Length::Px((my - font_size * 0.35) - origin_cy);
            layer.placement.width = SizeSpec::px(est_w);
            layer.placement.height = SizeSpec::px(est_h);
            layer.style.opacity = style.opacity;
            Some(layer)
        }
        _ => None,
    }
}

fn compute_children_bounds(children: &[Rona]) -> (f32, f32) {
    let mut min_x = f32::INFINITY;
    let mut max_x = f32::NEG_INFINITY;
    let mut min_y = f32::INFINITY;
    let mut max_y = f32::NEG_INFINITY;
    for ch in children {
        let w = ch.placement.width_px().unwrap_or(100.0);
        let h = ch.placement.height_px().unwrap_or(100.0);
        min_x = min_x.min(ch.placement.x_px() - w * 0.5);
        max_x = max_x.max(ch.placement.x_px() + w * 0.5);
        min_y = min_y.min(ch.placement.y_px() - h * 0.5);
        max_y = max_y.max(ch.placement.y_px() + h * 0.5);
    }
    if !min_x.is_finite() {
        return (100.0, 100.0);
    }
    ((max_x - min_x).max(1.0), (max_y - min_y).max(1.0))
}

/// Mengonversi string SVG menjadi pohon shape asli `Rona` (`Rect`, `Circle`, `Ellipse`, `Line`,
/// `Text`, `Path`) yang terstruktur rapi dalam grup `RonaBody::Empty`.
pub fn svg_to_rona(svg_str: &str, name: impl Into<String>) -> Result<Rona, String> {
    let doc = roxmltree::Document::parse(svg_str)
        .map_err(|e| format!("Gagal mem-parse XML SVG: {e}"))?;
    let root = doc.root_element();
    if root.tag_name().name() != "svg" {
        return Err("Dokumen bukan SVG yang valid (elemen akar bukan <svg>).".to_string());
    }

    let (vb_x, vb_y, vb_w, vb_h) = if let Some(vb) = root.attribute("viewBox") {
        let nums = parse_numbers(vb);
        if nums.len() >= 4 && nums[2] > 0.0 && nums[3] > 0.0 {
            (nums[0], nums[1], nums[2], nums[3])
        } else {
            let w = root.attribute("width").and_then(parse_length).unwrap_or(256.0);
            let h = root.attribute("height").and_then(parse_length).unwrap_or(256.0);
            (0.0, 0.0, w.max(1.0), h.max(1.0))
        }
    } else {
        let w = root.attribute("width").and_then(parse_length).unwrap_or(256.0);
        let h = root.attribute("height").and_then(parse_length).unwrap_or(256.0);
        (0.0, 0.0, w.max(1.0), h.max(1.0))
    };

    let origin_cx = vb_x + vb_w * 0.5;
    let origin_cy = vb_y + vb_h * 0.5;
    let gradients = collect_gradients(&doc);
    let root_attrs = parse_style_map(&root);
    let root_style = InheritedStyle::default().apply(&root_attrs);
    let mut counter = 0usize;

    let mut children = Vec::new();
    for ch in root.children() {
        if let Some(node) = convert_svg_element(
            &ch,
            Affine2D::identity(),
            &root_style,
            &gradients,
            origin_cx,
            origin_cy,
            &mut counter,
        ) {
            children.push(node);
        }
    }

    if children.is_empty() {
        return Err("SVG tidak mengandung elemen shape/vektor yang terlihat.".to_string());
    }

    let label = name.into();
    let group_name = if label.trim().is_empty() {
        "Grup SVG".to_string()
    } else {
        label
    };

    if children.len() == 1 && matches!(children[0].body, RonaBody::Empty) && !children[0].children.is_empty() {
        let mut grp = children.remove(0);
        grp.name = group_name;
        return Ok(grp);
    }

    let (bw, bh) = compute_children_bounds(&children);
    let mut group = Rona::new(group_name, RonaBody::Empty);
    group.placement.width = SizeSpec::px(bw.max(vb_w));
    group.placement.height = SizeSpec::px(bh.max(vb_h));
    group.children = children;
    Ok(group)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn svg_to_rona_preserves_native_shapes_text_gradients_and_groups() {
        let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="400" height="200" viewBox="0 0 400 200">
            <defs>
                <linearGradient id="bgGrad" x1="0%" y1="0%" x2="100%" y2="100%">
                    <stop offset="0%" stop-color="#6366f1"/>
                    <stop offset="100%" stop-color="#ec4899"/>
                </linearGradient>
            </defs>
            <rect id="card" x="20" y="20" width="360" height="160" rx="16" fill="url(#bgGrad)"/>
            <g id="badge">
                <circle id="dot" cx="80" cy="100" r="28" fill="#ffffff" stroke="#111111" stroke-width="3"/>
                <text id="label" x="140" y="108" font-family="Inter" font-size="32" font-weight="700" fill="#ffffff">Rona</text>
            </g>
            <path id="accent" d="M 300 40 L 350 100 L 300 160 Z" fill="#f59e0b"/>
        </svg>"##;

        let root = svg_to_rona(svg, "Banner SVG").expect("svg_to_rona should succeed");
        assert!(matches!(root.body, RonaBody::Empty));
        assert_eq!(root.name, "Banner SVG");
        assert_eq!(root.children.len(), 3);

        // 1. Native Rect with LinearGradient fill and corner_radius 16
        let rect_node = &root.children[0];
        match &rect_node.body {
            RonaBody::Shape(ShapeGeometry::Rect { width, height }) => {
                assert!((*width - 360.0).abs() < 0.1);
                assert!((*height - 160.0).abs() < 0.1);
                assert!((rect_node.style.corners.radius[0] - 16.0).abs() < 0.1);
                assert!(matches!(
                    rect_node.style.fills.first(),
                    Some(Bindable::Static(Paint::LinearGradient { .. }))
                ));
            }
            other => panic!("expected native Rect, got {other:?}"),
        }

        // 2. Nested <g id="badge"> preserving Circle + Text
        let badge = &root.children[1];
        assert!(matches!(badge.body, RonaBody::Empty));
        assert_eq!(badge.name, "badge");
        assert_eq!(badge.children.len(), 2);
        assert!(matches!(
            badge.children[0].body,
            RonaBody::Shape(ShapeGeometry::Circle { .. })
        ));
        match &badge.children[1].body {
            RonaBody::Text(doc) => {
                assert_eq!(doc.font_weight, 700);
                assert_eq!(doc.font_family, "Inter");
            }
            other => panic!("expected native Text, got {other:?}"),
        }

        // 3. Path element
        assert!(matches!(
            root.children[2].body,
            RonaBody::Shape(ShapeGeometry::Path { .. })
        ));
    }
}
