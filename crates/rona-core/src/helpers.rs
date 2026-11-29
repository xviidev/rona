use std::collections::HashMap;
use crate::node::{MediaFit, RonaBody, TextAlign, VerticalAlign};
use crate::style::{Bindable, Paint, StrokeSpec};
use crate::tree::{CanvasBackground, CanvasSpec, Rona, RonaKind, RonaPlacement};
use uuid::Uuid;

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
        background: Some(CanvasBackground::solid(bg_hex)),
    });
    page
}

pub fn page_spec(page: &Rona) -> (u32, u32, &str) {
    if let Some(ref c) = page.canvas {
        let bg = c
            .background
            .as_ref()
            .map(CanvasBackground::primary_hex)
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
