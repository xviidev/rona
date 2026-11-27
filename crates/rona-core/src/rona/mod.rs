pub mod anim;
pub mod node;
pub mod package;
pub mod render;
pub mod style;

use std::collections::HashMap;

use serde::{Deserialize, Serialize};
use uuid::Uuid;

pub use anim::{
    apply_easing, eval_animation, eval_keyframes, resolve_loop_time, AnimProp, AnimValue,
    EasingKind, EvalTransform, Keyframe, LoopMode, MotionPreset, MotionPresetKind, RonaAnimation,
};
pub use node::{
    FillRule, MediaFit, RonaBody, ShaderUniform, TextAlign, TextBackground, TextSpan,
    TransitionKind, VerticalAlign,
};
pub use package::{
    default_elements_dir, default_rona_dir, load_rnf, load_rnf_bytes, save_rnf, scan_rnf_dir,
    RonaManifest, RonaPackage,
};
pub use render::{evaluate_rona, AudioMixItem, RenderItem, RenderPlan, ResolvedNodeBody};
pub use style::{
    format_rgba_hex, lerp_hex_color, parse_hex_rgba, Bindable, BlendMode, CropRect, DropShadow,
    FilterEffect, GradientStop, InnerShadow, LineCap, LineJoin, MaskKind, MaskSpec, Paint,
    ParamDef, ParamKind, RonaStyle, StrokeAlign, StrokeSpec,
};

/// Peran semantik sebuah node `Rona` di dalam ekosistem "Everything is Rona".
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum RonaKind {
    Project,
    Page,
    Layer,
    #[default]
    Group,
    Clip,
    Element,
    Text,
    Template,
    Transition,
    Effect,
    Audio,
    Custom(String),
}

/// Spesifikasi kanvas untuk node root (Project / Page / Template / Element).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CanvasSpec {
    #[serde(default = "default_canvas_w")]
    pub width: u32,
    #[serde(default = "default_canvas_h")]
    pub height: u32,
    #[serde(default = "default_fps")]
    pub fps: u32,
    #[serde(default)]
    pub background: Option<Paint>,
}

fn default_canvas_w() -> u32 {
    1080
}

fn default_canvas_h() -> u32 {
    1920
}

fn default_fps() -> u32 {
    30
}

impl Default for CanvasSpec {
    fn default() -> Self {
        Self {
            width: 1080,
            height: 1920,
            fps: 30,
            background: None,
        }
    }
}

/// Deklarasi font kustom yang dibundel di dalam paket `.rnf`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FontSpec {
    pub family: String,
    pub rel_path: String,
    #[serde(default = "default_font_weight")]
    pub weight: u16,
    #[serde(default)]
    pub italic: bool,
}

fn default_font_weight() -> u16 {
    400
}

/// Waktu & visibilitas node di timeline relatif terhadap parent-nya.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RonaTiming {
    #[serde(default)]
    pub start: f64,
    #[serde(default)]
    pub duration: Option<f64>,
    #[serde(default)]
    pub z_index: i32,
    #[serde(default = "default_true")]
    pub visible: bool,
    #[serde(default)]
    pub locked: bool,
    #[serde(default)]
    pub solo: bool,
    #[serde(default)]
    pub muted: bool,
}

fn default_true() -> bool {
    true
}

impl Default for RonaTiming {
    fn default() -> Self {
        Self {
            start: 0.0,
            duration: None,
            z_index: 0,
            visible: true,
            locked: false,
            solo: false,
            muted: false,
        }
    }
}

/// Posisi, skala, rotasi, dan jangkar dasar node di ruang parent-nya.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RonaPlacement {
    #[serde(default)]
    pub x: f32,
    #[serde(default)]
    pub y: f32,
    #[serde(default = "default_one")]
    pub scale_x: f32,
    #[serde(default = "default_one")]
    pub scale_y: f32,
    #[serde(default)]
    pub rotation_deg: f32,
    #[serde(default)]
    pub skew_x: f32,
    #[serde(default)]
    pub skew_y: f32,
    #[serde(default = "default_half")]
    pub anchor_x: f32,
    #[serde(default = "default_half")]
    pub anchor_y: f32,
    #[serde(default)]
    pub width: Option<f32>,
    #[serde(default)]
    pub height: Option<f32>,
    #[serde(default)]
    pub x_ratio: Option<f32>,
    #[serde(default)]
    pub y_ratio: Option<f32>,
    #[serde(default)]
    pub width_ratio: Option<f32>,
}

fn default_one() -> f32 {
    1.0
}

fn default_half() -> f32 {
    0.5
}

impl Default for RonaPlacement {
    fn default() -> Self {
        Self {
            x: 0.0,
            y: 0.0,
            scale_x: 1.0,
            scale_y: 1.0,
            rotation_deg: 0.0,
            skew_x: 0.0,
            skew_y: 0.0,
            anchor_x: 0.5,
            anchor_y: 0.5,
            width: None,
            height: None,
            x_ratio: None,
            y_ratio: None,
            width_ratio: None,
        }
    }
}

/// Unit inti universal di ekosistem Rona ("Everything is Rona").
/// Project, Page, Layer, Clip, Text, Element, Template, Transition, dan Effect
/// semuanya direpresentasikan sebagai pohon `Rona` yang komposabel.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Rona {
    pub id: Uuid,
    #[serde(default)]
    pub kind: RonaKind,
    pub name: String,
    #[serde(default)]
    pub timing: RonaTiming,
    #[serde(default)]
    pub placement: RonaPlacement,
    #[serde(default)]
    pub style: RonaStyle,
    #[serde(default)]
    pub anim: RonaAnimation,
    #[serde(default)]
    pub body: RonaBody,
    #[serde(default)]
    pub params: Vec<ParamDef>,
    #[serde(default)]
    pub fonts: Vec<FontSpec>,
    #[serde(default)]
    pub canvas: Option<CanvasSpec>,
    #[serde(default)]
    pub children: Vec<Rona>,
    #[serde(default)]
    pub extra: HashMap<String, serde_json::Value>,
}

impl Rona {
    pub fn new(kind: RonaKind, name: impl Into<String>, body: RonaBody) -> Self {
        Self {
            id: Uuid::new_v4(),
            kind,
            name: name.into(),
            timing: RonaTiming::default(),
            placement: RonaPlacement::default(),
            style: RonaStyle::default(),
            anim: RonaAnimation::default(),
            body,
            params: Vec::new(),
            fonts: Vec::new(),
            canvas: None,
            children: Vec::new(),
            extra: HashMap::new(),
        }
    }

    pub fn with_timing(mut self, timing: RonaTiming) -> Self {
        self.timing = timing;
        self
    }

    pub fn with_placement(mut self, placement: RonaPlacement) -> Self {
        self.placement = placement;
        self
    }

    pub fn with_style(mut self, style: RonaStyle) -> Self {
        self.style = style;
        self
    }

    pub fn with_anim(mut self, anim: RonaAnimation) -> Self {
        self.anim = anim;
        self
    }

    pub fn with_canvas(mut self, canvas: CanvasSpec) -> Self {
        self.canvas = Some(canvas);
        self
    }

    pub fn with_child(mut self, child: Rona) -> Self {
        self.children.push(child);
        self
    }

    pub fn with_children(mut self, children: Vec<Rona>) -> Self {
        self.children.extend(children);
        self
    }

    /// Mencari node secara rekursif berdasarkan `Uuid`.
    pub fn find_by_id(&self, id: Uuid) -> Option<&Rona> {
        if self.id == id {
            return Some(self);
        }
        for child in &self.children {
            if let Some(found) = child.find_by_id(id) {
                return Some(found);
            }
        }
        None
    }

    /// Mencari node secara rekursif (mutable) berdasarkan `Uuid`.
    pub fn find_by_id_mut(&mut self, id: Uuid) -> Option<&mut Rona> {
        if self.id == id {
            return Some(self);
        }
        for child in &mut self.children {
            if let Some(found) = child.find_by_id_mut(id) {
                return Some(found);
            }
        }
        None
    }

    /// Menghitung jumlah seluruh node di pohon (termasuk root).
    pub fn node_count(&self) -> usize {
        1 + self.children.iter().map(Rona::node_count).sum::<usize>()
    }
}

pub const CANVAS_PRESETS: &[(&str, u32, u32)] = &[
    ("Instagram Square (1:1)", 1080, 1080),
    ("Story / Reel (9:16)", 1080, 1920),
    ("Banner / YouTube (16:9)", 1920, 1080),
    ("Social Card (1200×628)", 1200, 628),
    ("Portrait Poster (4:5)", 1080, 1350),
];

/// Daftar keluarga font standar yang didukung di seluruh tool Rona.
pub const DEFAULT_FONT_FAMILIES: &[&str] = &[
    "Figtree",
    "Segoe UI",
    "Arial",
    "Impact",
    "Georgia",
    "Trebuchet MS",
    "Consolas",
];

pub struct ColorPaletteSpec {
    pub id: &'static str,
    pub label: &'static str,
    pub background: &'static str,
    pub accent: &'static str,
    pub text: &'static str,
}

pub const COLOR_PALETTES: &[ColorPaletteSpec] = &[
    ColorPaletteSpec {
        id: "arang",
        label: "Arang",
        background: "#161616",
        accent: "#f5b33d",
        text: "#ffffff",
    },
    ColorPaletteSpec {
        id: "indigo",
        label: "Indigo",
        background: "#181b3a",
        accent: "#a5b4fc",
        text: "#ffffff",
    },
    ColorPaletteSpec {
        id: "hutan",
        label: "Hutan",
        background: "#132b24",
        accent: "#b8d9a0",
        text: "#f4f7f2",
    },
    ColorPaletteSpec {
        id: "beri",
        label: "Beri",
        background: "#2f1727",
        accent: "#f4a6c8",
        text: "#fff5f9",
    },
    ColorPaletteSpec {
        id: "laut",
        label: "Laut",
        background: "#102a36",
        accent: "#7dd3fc",
        text: "#f0f9ff",
    },
    ColorPaletteSpec {
        id: "kertas",
        label: "Kertas",
        background: "#f5f0e8",
        accent: "#9d6747",
        text: "#1c1917",
    },
];

pub fn new_page(
    name: impl Into<String>,
    width: u32,
    height: u32,
    bg_hex: impl Into<String>,
) -> Rona {
    let mut page = Rona::new(RonaKind::Page, name, RonaBody::Empty);
    page.canvas = Some(CanvasSpec {
        width: width.max(64),
        height: height.max(64),
        fps: 30,
        background: Some(Paint::Solid(bg_hex.into())),
    });
    page
}

pub fn page_spec(page: &Rona) -> (u32, u32, &str) {
    if let Some(ref c) = page.canvas {
        let bg = c
            .background
            .as_ref()
            .map(Paint::primary_hex)
            .unwrap_or("#18181c");
        (c.width.max(64), c.height.max(64), bg)
    } else {
        (1080, 1080, "#18181c")
    }
}

pub fn new_rect_layer(
    name: impl Into<String>,
    w: f32,
    h: f32,
    fill_hex: impl Into<String>,
    corner_radius: f32,
) -> Rona {
    Rona::new(
        RonaKind::Layer,
        name,
        RonaBody::Rect {
            width: w,
            height: h,
            corner_radius: [corner_radius; 4],
            fill: Some(Bindable::Static(Paint::Solid(fill_hex.into()))),
            stroke: None,
        },
    )
    .with_placement(RonaPlacement::default())
}

pub fn new_circle_layer(
    name: impl Into<String>,
    diameter: f32,
    fill_hex: impl Into<String>,
) -> Rona {
    Rona::new(
        RonaKind::Layer,
        name,
        RonaBody::Circle {
            radius: diameter * 0.5,
            fill: Some(Bindable::Static(Paint::Solid(fill_hex.into()))),
            stroke: None,
        },
    )
    .with_placement(RonaPlacement::default())
}

pub fn new_polygon_layer(
    name: impl Into<String>,
    sides: u32,
    diameter: f32,
    fill_hex: impl Into<String>,
) -> Rona {
    Rona::new(
        RonaKind::Layer,
        name,
        RonaBody::Polygon {
            sides: sides.max(3),
            radius: diameter * 0.5,
            inner_radius: None,
            corner_rounding: 0.0,
            fill: Some(Bindable::Static(Paint::Solid(fill_hex.into()))),
            stroke: None,
        },
    )
    .with_placement(RonaPlacement::default())
}

pub fn new_text_layer(
    name: impl Into<String>,
    text: impl Into<String>,
    font_size: f32,
    fill_hex: impl Into<String>,
    font_weight: u16,
) -> Rona {
    Rona::new(
        RonaKind::Text,
        name,
        RonaBody::Text {
            text: Bindable::Static(text.into()),
            font_family: Bindable::Static("Inter".to_string()),
            font_size,
            font_weight,
            italic: false,
            underline: false,
            strikethrough: false,
            uppercase: false,
            line_height: 1.2,
            letter_spacing: 0.0,
            align: TextAlign::Center,
            vertical_align: VerticalAlign::Middle,
            wrap_width: Some(860.0),
            ellipsis: false,
            fill: Bindable::Static(Paint::Solid(fill_hex.into())),
            stroke: None,
            shadow: None,
            background: None,
        },
    )
    .with_placement(RonaPlacement::default())
}

pub fn new_image_layer(name: impl Into<String>, asset_id: Uuid, w: f32, h: f32) -> Rona {
    Rona::new(
        RonaKind::Layer,
        name,
        RonaBody::Image {
            asset_id: Some(asset_id),
            src: Bindable::Static(String::new()),
            width: w,
            height: h,
            fit: MediaFit::Contain,
            focal_point: [0.5, 0.5],
            corner_radius: [0.0; 4],
        },
    )
    .with_placement(RonaPlacement {
        width: Some(w),
        height: Some(h),
        ..Default::default()
    })
}

pub fn new_element_layer(name: impl Into<String>, element_id: Uuid, size: f32) -> Rona {
    Rona::new(
        RonaKind::Element,
        name,
        RonaBody::ComponentRef {
            target_id: element_id,
            package_rel_path: None,
            param_overrides: HashMap::new(),
        },
    )
    .with_placement(RonaPlacement {
        width: Some(size),
        height: Some(size),
        ..Default::default()
    })
}

pub fn node_bounds(node: &Rona) -> (f32, f32) {
    match &node.body {
        RonaBody::Rect { width, height, .. } => (*width, *height),
        RonaBody::Circle { radius, .. } => (radius * 2.0, radius * 2.0),
        RonaBody::Ellipse { rx, ry, .. } => (rx * 2.0, ry * 2.0),
        RonaBody::Polygon { radius, .. } => (radius * 2.0, radius * 2.0),
        RonaBody::Text {
            text,
            font_size,
            wrap_width,
            ..
        } => {
            let lines = text.fallback().lines().count().max(1) as f32;
            let approx_w = (text.fallback().chars().count() as f32 * font_size * 0.56)
                .clamp(80.0, wrap_width.unwrap_or(860.0));
            let approx_h = (lines * font_size * 1.25).max(font_size * 1.3);
            (approx_w, approx_h)
        }
        RonaBody::Image { width, height, .. } => (
            node.placement.width.unwrap_or(*width),
            node.placement.height.unwrap_or(*height),
        ),
        RonaBody::ComponentRef { .. } => (
            node.placement.width.unwrap_or(360.0),
            node.placement.height.unwrap_or(360.0),
        ),
        _ => (200.0, 200.0),
    }
}

pub fn set_node_fill_hex(node: &mut Rona, hex: &str) {
    let paint = Bindable::Static(Paint::Solid(hex.to_string()));
    match &mut node.body {
        RonaBody::Rect { fill, .. }
        | RonaBody::Circle { fill, .. }
        | RonaBody::Ellipse { fill, .. }
        | RonaBody::Polygon { fill, .. } => *fill = Some(paint),
        RonaBody::Text { fill, .. } => *fill = paint,
        _ => {}
    }
}

pub fn node_fill_hex(node: &Rona) -> Option<&str> {
    match &node.body {
        RonaBody::Rect { fill, .. }
        | RonaBody::Circle { fill, .. }
        | RonaBody::Ellipse { fill, .. }
        | RonaBody::Polygon { fill, .. } => fill.as_ref().map(|f| f.fallback().primary_hex()),
        RonaBody::Text { fill, .. } => Some(fill.fallback().primary_hex()),
        _ => None,
    }
}

pub fn set_node_stroke(node: &mut Rona, stroke_spec: Option<StrokeSpec>) {
    match &mut node.body {
        RonaBody::Rect { stroke, .. }
        | RonaBody::Circle { stroke, .. }
        | RonaBody::Ellipse { stroke, .. }
        | RonaBody::Polygon { stroke, .. }
        | RonaBody::Text { stroke, .. } => *stroke = stroke_spec,
        _ => {}
    }
}

pub fn node_stroke(node: &Rona) -> Option<&StrokeSpec> {
    match &node.body {
        RonaBody::Rect { stroke, .. }
        | RonaBody::Circle { stroke, .. }
        | RonaBody::Ellipse { stroke, .. }
        | RonaBody::Polygon { stroke, .. }
        | RonaBody::Text { stroke, .. } => stroke.as_ref(),
        _ => None,
    }
}

/// Mengekspor node `Page` (vektor, teks, & elemen `.rnf`) menjadi string SVG standar.
pub fn page_to_svg(page: &Rona, elements: &[RonaPackage]) -> String {
    let (w, h, bg_hex) = page_spec(page);
    let cx = w as f32 * 0.5;
    let cy = h as f32 * 0.5;

    let mut body_svg = format!(
        "<rect x=\"0\" y=\"0\" width=\"{}\" height=\"{}\" fill=\"{}\"/>",
        w,
        h,
        xml_escape(bg_hex)
    );

    for layer in &page.children {
        if !layer.timing.visible {
            continue;
        }
        let op = layer.style.opacity.clamp(0.0, 1.0);
        if op <= 0.005 {
            continue;
        }
        let lx = cx + layer.placement.x;
        let ly = cy + layer.placement.y;
        let sx = layer.placement.scale_x;
        let sy = layer.placement.scale_y;
        let rot = layer.placement.rotation_deg;
        let transform = format!(
            "translate({:.2},{:.2}) rotate({:.2}) scale({:.4},{:.4})",
            lx, ly, rot, sx, sy
        );

        match &layer.body {
            RonaBody::Rect {
                width,
                height,
                corner_radius,
                fill,
                stroke,
            } => {
                let (sc, sw) = stroke_attrs(stroke.as_ref());
                let fill_hex = fill
                    .as_ref()
                    .map(|f| f.fallback().primary_hex())
                    .unwrap_or("none");
                body_svg.push_str(&format!(
                    "<g transform=\"{}\" opacity=\"{:.3}\"><rect x=\"{:.2}\" y=\"{:.2}\" width=\"{:.2}\" height=\"{:.2}\" rx=\"{:.2}\" fill=\"{}\" {}/></g>",
                    transform,
                    op,
                    -width * 0.5,
                    -height * 0.5,
                    width,
                    height,
                    corner_radius[0],
                    xml_escape(fill_hex),
                    format_stroke(sc, sw)
                ));
            }
            RonaBody::Circle {
                radius,
                fill,
                stroke,
            } => {
                let (sc, sw) = stroke_attrs(stroke.as_ref());
                let fill_hex = fill
                    .as_ref()
                    .map(|f| f.fallback().primary_hex())
                    .unwrap_or("none");
                body_svg.push_str(&format!(
                    "<g transform=\"{}\" opacity=\"{:.3}\"><circle cx=\"0\" cy=\"0\" r=\"{:.2}\" fill=\"{}\" {}/></g>",
                    transform,
                    op,
                    radius,
                    xml_escape(fill_hex),
                    format_stroke(sc, sw)
                ));
            }
            RonaBody::Ellipse {
                rx,
                ry,
                fill,
                stroke,
            } => {
                let (sc, sw) = stroke_attrs(stroke.as_ref());
                let fill_hex = fill
                    .as_ref()
                    .map(|f| f.fallback().primary_hex())
                    .unwrap_or("none");
                body_svg.push_str(&format!(
                    "<g transform=\"{}\" opacity=\"{:.3}\"><ellipse cx=\"0\" cy=\"0\" rx=\"{:.2}\" ry=\"{:.2}\" fill=\"{}\" {}/></g>",
                    transform,
                    op,
                    rx,
                    ry,
                    xml_escape(fill_hex),
                    format_stroke(sc, sw)
                ));
            }
            RonaBody::Polygon {
                sides,
                radius,
                fill,
                stroke,
                ..
            } => {
                let (sc, sw) = stroke_attrs(stroke.as_ref());
                let fill_hex = fill
                    .as_ref()
                    .map(|f| f.fallback().primary_hex())
                    .unwrap_or("none");
                let count = (*sides).max(3);
                let pts = (0..count)
                    .map(|i| {
                        let a = -std::f32::consts::FRAC_PI_2
                            + (i as f32 / (count as f32)) * std::f32::consts::TAU;
                        format!("{:.2},{:.2}", radius * a.cos(), radius * a.sin())
                    })
                    .collect::<Vec<_>>()
                    .join(" ");
                body_svg.push_str(&format!(
                    "<g transform=\"{}\" opacity=\"{:.3}\"><polygon points=\"{}\" fill=\"{}\" {}/></g>",
                    transform,
                    op,
                    pts,
                    xml_escape(fill_hex),
                    format_stroke(sc, sw)
                ));
            }
            RonaBody::Text {
                text,
                font_size,
                font_weight,
                italic,
                align,
                fill,
                stroke,
                ..
            } => {
                let anchor = match align {
                    TextAlign::Left | TextAlign::Justify => "start",
                    TextAlign::Center => "middle",
                    TextAlign::Right => "end",
                };
                let style = if *italic { "italic" } else { "normal" };
                let (sc, sw) = stroke_attrs(stroke.as_ref());
                let lines: Vec<&str> = text.fallback().lines().collect();
                let line_h = font_size * 1.2;
                let y0 =
                    -((lines.len().saturating_sub(1) as f32) * line_h) * 0.5 + font_size * 0.35;
                body_svg.push_str(&format!(
                    "<g transform=\"{}\" opacity=\"{:.3}\">",
                    transform, op
                ));
                for (li, line) in lines.iter().enumerate() {
                    body_svg.push_str(&format!(
                        "<text x=\"0\" y=\"{:.2}\" text-anchor=\"{}\" font-family=\"sans-serif\" font-size=\"{:.2}\" font-weight=\"{}\" font-style=\"{}\" fill=\"{}\" {}>{}</text>",
                        y0 + li as f32 * line_h,
                        anchor,
                        font_size,
                        font_weight,
                        style,
                        xml_escape(fill.fallback().primary_hex()),
                        format_stroke(sc, sw),
                        xml_escape(line)
                    ));
                }
                body_svg.push_str("</g>");
            }
            RonaBody::ComponentRef { target_id, .. } => {
                if let Some(el) = elements.iter().find(|e| e.manifest.id == *target_id) {
                    let (bw, bh) = node_bounds(layer);
                    let cw = el.manifest.canvas.width.max(1) as f32;
                    let ch = el.manifest.canvas.height.max(1) as f32;
                    let sc = (bw / cw).min(bh / ch);
                    body_svg.push_str(&format!(
                        "<g transform=\"{} translate({:.2},{:.2}) scale({:.4})\" opacity=\"{:.3}\">",
                        transform,
                        -cw * sc * 0.5,
                        -ch * sc * 0.5,
                        sc,
                        op
                    ));
                    for el_layer in &el.root.children {
                        if !el_layer.timing.visible {
                            continue;
                        }
                        for node in &el_layer.children {
                            if let RonaBody::Path { d, fill, .. } = &node.body {
                                let hex = fill
                                    .as_ref()
                                    .map(|f| f.fallback().primary_hex())
                                    .unwrap_or("#ffffff");
                                body_svg.push_str(&format!(
                                    "<path d=\"{}\" fill=\"{}\"/>",
                                    xml_escape(d.fallback()),
                                    xml_escape(hex)
                                ));
                            }
                        }
                    }
                    body_svg.push_str("</g>");
                }
            }
            _ => {}
        }
    }

    format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{}\" height=\"{}\" viewBox=\"0 0 {} {}\">{}</svg>",
        w, h, w, h, body_svg
    )
}

fn stroke_attrs(stroke: Option<&StrokeSpec>) -> (&str, f32) {
    if let Some(s) = stroke {
        (s.paint.primary_hex(), s.width)
    } else {
        ("none", 0.0)
    }
}

fn format_stroke(color: &str, width: f32) -> String {
    if color == "none" || width <= 0.01 {
        "stroke=\"none\"".to_string()
    } else {
        format!("stroke=\"{}\" stroke-width=\"{:.2}\"", xml_escape(color), width)
    }
}

fn xml_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}
