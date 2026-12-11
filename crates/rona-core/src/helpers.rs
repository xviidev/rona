use std::collections::HashMap;

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::node::{
    MediaFit, RonaBody, SpanActiveStyle, SpanTiming, TextAlign, TextDoc, TextSpan, TextTransform,
};
use crate::style::{Bindable, Paint, StrokeSpec};
use crate::tree::{CanvasBackground, CanvasSpec, Rona, RonaKind, RonaPlacement, RonaTiming};

/// Satu kata beserta waktu mulai & selesai (detik) untuk generator caption karaoke.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WordTimestamp {
    pub word: String,
    pub start_sec: f64,
    pub end_sec: f64,
}

/// Konfigurasi gaya tipografi dan highlight untuk klip caption otomatis.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CaptionStyle {
    pub font_family: String,
    pub font_size: f32,
    pub font_weight: u16,
    #[serde(default)]
    pub italic: bool,
    #[serde(default)]
    pub letter_spacing: f32,
    #[serde(default = "default_caption_lh")]
    pub line_height: f32,
    #[serde(default = "default_caption_align")]
    pub align: TextAlign,
    #[serde(default)]
    pub text_transform: TextTransform,
    pub base_fill: Paint,
    pub active_fill: Paint,
    pub active_highlight: Option<Paint>,
    pub active_scale: f32,
    #[serde(default)]
    pub max_width: Option<f32>,
    pub stroke: Option<StrokeSpec>,
    #[serde(default)]
    pub background: Option<crate::TextBackground>,
    #[serde(default)]
    pub drop_shadows: Vec<crate::DropShadow>,
    #[serde(default)]
    pub active_style: Option<SpanActiveStyle>,
    pub y_offset: f32,
}

fn default_caption_lh() -> f32 {
    1.2
}

fn default_caption_align() -> TextAlign {
    TextAlign::Center
}

impl CaptionStyle {
    /// Mengembalikan `SpanActiveStyle` efektif (memakai `active_style` penuh bila ada,
    /// atau membangun fallback dari `active_fill`/`active_highlight`/`active_scale`).
    pub fn resolved_active_style(&self) -> SpanActiveStyle {
        self.active_style.clone().unwrap_or_else(|| SpanActiveStyle {
            fill: Some(self.active_fill.clone()),
            highlight: self.active_highlight.clone(),
            scale: Some(self.active_scale),
            ..Default::default()
        })
    }
}

impl Default for CaptionStyle {
    fn default() -> Self {
        Self {
            font_family: "Inter".to_string(),
            font_size: 64.0,
            font_weight: 800,
            italic: false,
            letter_spacing: 0.0,
            line_height: 1.2,
            align: TextAlign::Center,
            text_transform: TextTransform::None,
            base_fill: Paint::Solid("#FFFFFF".to_string()),
            active_fill: Paint::Solid("#FFE600".to_string()),
            active_highlight: None,
            active_scale: 1.12,
            max_width: Some(900.0),
            stroke: Some(StrokeSpec {
                paint: Paint::Solid("#000000".to_string()),
                width: 6.0,
                ..Default::default()
            }),
            background: None,
            drop_shadows: Vec::new(),
            active_style: None,
            y_offset: 560.0,
        }
    }
}

/// Mengelompokkan daftar `WordTimestamp` menjadi klip caption (`RonaKind::Clip`) dengan
/// `RonaBody::Text(TextDoc)` yang memiliki `SpanTiming` relatif terhadap awal klip & `SpanActiveStyle`.
pub fn build_caption_clips_from_words(
    words: &[WordTimestamp],
    style: &CaptionStyle,
    max_words_per_clip: usize,
) -> Vec<Rona> {
    if words.is_empty() {
        return Vec::new();
    }
    let chunk_size = max_words_per_clip.max(1);
    let mut clips = Vec::new();

    for (chunk_idx, chunk) in words.chunks(chunk_size).enumerate() {
        let clip_start = chunk.first().map(|w| w.start_sec).unwrap_or(0.0).max(0.0);
        let clip_end = chunk
            .last()
            .map(|w| w.end_sec)
            .unwrap_or(clip_start)
            .max(clip_start);
        let clip_dur = (clip_end - clip_start).max(0.05);

        let mut spans: Vec<TextSpan> = Vec::with_capacity(chunk.len() * 2);
        for (i, w) in chunk.iter().enumerate() {
            spans.push(TextSpan {
                text: Bindable::Static(w.word.clone()),
                timing: Some(SpanTiming {
                    start_sec: (w.start_sec - clip_start).max(0.0),
                    end_sec: (w.end_sec - clip_start).max(0.0),
                }),
                active_style: Some(style.resolved_active_style()),
                ..Default::default()
            });
            if i + 1 < chunk.len() {
                // Spasi pemisah disimpan di span terpisah tanpa timing/active_style agar pill & pop tidak ikut melebar ke spasi
                spans.push(TextSpan::plain(" "));
            }
        }

        let doc = TextDoc {
            spans,
            font_family: style.font_family.clone(),
            font_size: style.font_size,
            font_weight: style.font_weight,
            italic: style.italic,
            fill: style.base_fill.clone(),
            stroke: style.stroke.clone(),
            align: style.align,
            vertical_align: crate::VerticalAlign::Middle,
            line_height: style.line_height,
            letter_spacing: style.letter_spacing,
            overflow: crate::TextOverflow::Wrap,
            text_transform: style.text_transform,
            background: style.background.clone(),
        };

        let clip = Rona::new(
            RonaKind::Clip,
            format!("Caption {}", chunk_idx + 1),
            RonaBody::Text(doc),
        )
        .with_timing(RonaTiming {
            start: clip_start,
            duration: Some(clip_dur),
            ..Default::default()
        })
        .with_placement(RonaPlacement {
            y: style.y_offset,
            width: style.max_width,
            ..Default::default()
        })
        .with_style(crate::RonaStyle {
            drop_shadows: style.drop_shadows.clone(),
            ..Default::default()
        });

        clips.push(clip);
    }

    clips
}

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
    let doc = TextDoc {
        spans: vec![TextSpan::plain(text)],
        font_family: "Inter".to_string(),
        font_size,
        font_weight,
        italic: false,
        fill: Paint::Solid(fill_hex.into()),
        stroke: None,
        align: TextAlign::Center,
        vertical_align: crate::VerticalAlign::Middle,
        line_height: 1.2,
        letter_spacing: 0.0,
        overflow: crate::TextOverflow::Wrap,
        text_transform: TextTransform::None,
        background: None,
    };
    Rona::new(RonaKind::Text, name, RonaBody::Text(doc)).with_placement(RonaPlacement {
        width: Some(860.0),
        ..Default::default()
    })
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
            input_overrides: HashMap::new(),
        },
    )
    .with_placement(RonaPlacement {
        width: Some(size),
        height: Some(size),
        ..Default::default()
    })
}

/// Menghitung kotak batas lokal `(min_x, min_y, max_x, max_y)` seluruh anak dalam sebuah Group
/// (memperhitungkan posisi, skala, dan rotasi masing-masing anak secara rekursif).
pub fn group_local_bounds(node: &Rona) -> Option<(f32, f32, f32, f32)> {
    if node.children.is_empty() {
        return None;
    }
    let mut min_x = f32::INFINITY;
    let mut min_y = f32::INFINITY;
    let mut max_x = f32::NEG_INFINITY;
    let mut max_y = f32::NEG_INFINITY;
    let mut any = false;
    for ch in &node.children {
        if !ch.visible {
            continue;
        }
        let (lcx, lcy, hw, hh) = if matches!(ch.body, RonaBody::Empty) && !ch.children.is_empty() {
            if let Some((cmin_x, cmin_y, cmax_x, cmax_y)) = group_local_bounds(ch) {
                (
                    (cmin_x + cmax_x) * 0.5,
                    (cmin_y + cmax_y) * 0.5,
                    (cmax_x - cmin_x) * 0.5,
                    (cmax_y - cmin_y) * 0.5,
                )
            } else {
                continue;
            }
        } else {
            let (bw, bh) = node_bounds(ch);
            (0.0, 0.0, bw * 0.5, bh * 0.5)
        };
        let sx = ch.placement.scale_x;
        let sy = ch.placement.scale_y;
        let (sin_r, cos_r) = ch.placement.rotation_deg.to_radians().sin_cos();
        let corners = [
            (lcx - hw, lcy - hh),
            (lcx + hw, lcy - hh),
            (lcx + hw, lcy + hh),
            (lcx - hw, lcy + hh),
        ];
        for (lx, ly) in corners {
            let ex = lx * sx;
            let ey = ly * sy;
            let wx = ch.placement.x + ex * cos_r - ey * sin_r;
            let wy = ch.placement.y + ex * sin_r + ey * cos_r;
            min_x = min_x.min(wx);
            min_y = min_y.min(wy);
            max_x = max_x.max(wx);
            max_y = max_y.max(wy);
            any = true;
        }
    }
    if any {
        Some((min_x, min_y, max_x, max_y))
    } else {
        None
    }
}

pub fn node_bounds(node: &Rona) -> (f32, f32) {
    if matches!(node.body, RonaBody::Empty) && !node.children.is_empty() {
        if let Some((min_x, min_y, max_x, max_y)) = group_local_bounds(node) {
            return ((max_x - min_x).max(16.0), (max_y - min_y).max(16.0));
        }
    }
    match &node.body {
        RonaBody::Rect { width, height, .. } => (*width, *height),
        RonaBody::Circle { radius, .. } => (radius * 2.0, radius * 2.0),
        RonaBody::Ellipse { rx, ry, .. } => (rx * 2.0, ry * 2.0),
        RonaBody::Polygon { radius, .. } => (radius * 2.0, radius * 2.0),
        RonaBody::Text(doc) => {
            let full = doc.plain_text();
            let lines = full.lines().count().max(1) as f32;
            let approx_w = (full.chars().count() as f32 * doc.font_size * 0.56)
                .clamp(80.0, node.placement.width.unwrap_or(860.0));
            let approx_h = (lines * doc.font_size * 1.25).max(doc.font_size * 1.3);
            (approx_w, approx_h)
        }
        RonaBody::Image { width, height, .. } => (
            node.placement.width.unwrap_or(*width),
            node.placement.height.unwrap_or(*height),
        ),
        RonaBody::Path { .. } => (
            node.placement.width.unwrap_or(240.0),
            node.placement.height.unwrap_or(240.0),
        ),
        RonaBody::ComponentRef { .. } => (
            node.placement.width.unwrap_or(360.0),
            node.placement.height.unwrap_or(360.0),
        ),
        _ => (200.0, 200.0),
    }
}

pub fn set_node_fill_hex(node: &mut Rona, hex: &str) {
    let paint = Paint::Solid(hex.to_string());
    match &mut node.body {
        RonaBody::Rect { fill, .. }
        | RonaBody::Circle { fill, .. }
        | RonaBody::Ellipse { fill, .. }
        | RonaBody::Polygon { fill, .. }
        | RonaBody::Path { fill, .. } => *fill = Some(Bindable::Static(paint)),
        RonaBody::Text(doc) => doc.fill = paint,
        _ => {}
    }
}

pub fn node_fill_hex(node: &Rona) -> Option<&str> {
    match &node.body {
        RonaBody::Rect { fill, .. }
        | RonaBody::Circle { fill, .. }
        | RonaBody::Ellipse { fill, .. }
        | RonaBody::Polygon { fill, .. }
        | RonaBody::Path { fill, .. } => fill.as_ref().map(|f| f.fallback().primary_hex()),
        RonaBody::Text(doc) => Some(doc.fill.primary_hex()),
        _ => None,
    }
}

pub fn set_node_stroke(node: &mut Rona, stroke_spec: Option<StrokeSpec>) {
    match &mut node.body {
        RonaBody::Rect { stroke, .. }
        | RonaBody::Circle { stroke, .. }
        | RonaBody::Ellipse { stroke, .. }
        | RonaBody::Polygon { stroke, .. }
        | RonaBody::Path { stroke, .. } => *stroke = stroke_spec,
        RonaBody::Text(doc) => doc.stroke = stroke_spec,
        _ => {}
    }
}

pub fn node_stroke(node: &Rona) -> Option<&StrokeSpec> {
    match &node.body {
        RonaBody::Rect { stroke, .. }
        | RonaBody::Circle { stroke, .. }
        | RonaBody::Ellipse { stroke, .. }
        | RonaBody::Polygon { stroke, .. } => stroke.as_ref(),
        RonaBody::Path { stroke, .. } => stroke.as_ref(),
        RonaBody::Text(doc) => doc.stroke.as_ref(),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_build_caption_clips_from_words() {
        let words = vec![
            WordTimestamp {
                word: "Halo".into(),
                start_sec: 1.0,
                end_sec: 1.5,
            },
            WordTimestamp {
                word: "dunia".into(),
                start_sec: 1.5,
                end_sec: 2.0,
            },
            WordTimestamp {
                word: "Rona".into(),
                start_sec: 2.0,
                end_sec: 2.6,
            },
            WordTimestamp {
                word: "Studio".into(),
                start_sec: 3.0,
                end_sec: 3.8,
            },
        ];
        let style = CaptionStyle::default();
        let clips = build_caption_clips_from_words(&words, &style, 3);
        assert_eq!(clips.len(), 2);

        // Clip 1: 3 words, start=1.0, duration=1.6
        assert_eq!(clips[0].kind, RonaKind::Clip);
        assert!((clips[0].timing.start - 1.0).abs() < 1e-6);
        assert!((clips[0].timing.duration.unwrap() - 1.6).abs() < 1e-6);
        assert!((clips[0].placement.y - style.y_offset).abs() < 1e-4);

        match &clips[0].body {
            RonaBody::Text(doc) => {
                assert_eq!(doc.spans.len(), 5);
                assert_eq!(doc.plain_text(), "Halo dunia Rona");
                assert_eq!(doc.spans[1].timing, None);
                assert_eq!(doc.spans[1].active_style, None);
                let t0 = doc.spans[0].timing.expect("span 0 timing");
                assert!((t0.start_sec - 0.0).abs() < 1e-6);
                assert!((t0.end_sec - 0.5).abs() < 1e-6);
                let t2 = doc.spans[4].timing.expect("span 4 timing");
                assert!((t2.start_sec - 1.0).abs() < 1e-6);
                assert!((t2.end_sec - 1.6).abs() < 1e-6);
                let act = doc.spans[0].active_style.as_ref().expect("active style");
                assert_eq!(act.scale, Some(style.active_scale));
                assert_eq!(act.fill, Some(style.active_fill.clone()));
            }
            other => panic!("expected Text body, got {other:?}"),
        }

        // Clip 2: 1 word, start=3.0, duration=0.8
        assert!((clips[1].timing.start - 3.0).abs() < 1e-6);
        assert!((clips[1].timing.duration.unwrap() - 0.8).abs() < 1e-6);
        match &clips[1].body {
            RonaBody::Text(doc) => {
                assert_eq!(doc.spans.len(), 1);
                assert_eq!(doc.plain_text(), "Studio");
            }
            other => panic!("expected Text body, got {other:?}"),
        }
    }
}
