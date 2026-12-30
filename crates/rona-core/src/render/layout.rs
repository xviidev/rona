//! Hybrid layout engine (Free / Flex / Grid + Flow / Absolute) untuk Rona Schema v1.

use std::collections::HashMap;

use crate::content::{Content, ShapeGeometry};
use crate::primitives::{PositionMode, Vec2};
use crate::scene::{Layout, LayoutAlign, LayoutDirection, LayoutJustify, LayoutMode, Node};

use super::geometry::Rect2D;
use super::matrix::Mat2D;
use super::resolve::sanitize_f32;

pub(super) fn compute_hybrid_layout(
    layout: &Layout,
    children: &[Node],
    container_size: Vec2,
) -> HashMap<usize, (Vec2, Vec2)> {
    let mut out = HashMap::new();
    let inner_w = (container_size.x - layout.padding.left - layout.padding.right).max(0.0);
    let inner_h = (container_size.y - layout.padding.top - layout.padding.bottom).max(0.0);

    let flow_indices: Vec<usize> = children
        .iter()
        .enumerate()
        .filter(|(_, c)| c.visible && c.frame.position == PositionMode::Flow)
        .map(|(i, _)| i)
        .collect();

    if flow_indices.is_empty() {
        return out;
    }

    match layout.mode {
        LayoutMode::Grid => {
            let cols = layout.columns.unwrap_or(2).max(1) as usize;
            let gap_x = layout.gap.x.max(0.0);
            let gap_y = layout.gap.y.max(0.0);
            let cell_w = if inner_w > 0.0 {
                ((inner_w - gap_x * (cols.saturating_sub(1) as f32)) / cols as f32).max(0.0)
            } else {
                100.0
            };
            let rows = layout
                .rows
                .map(|r| r.max(1) as usize)
                .unwrap_or_else(|| flow_indices.len().div_ceil(cols).max(1));
            let cell_h = if inner_h > 0.0 {
                ((inner_h - gap_y * (rows.saturating_sub(1) as f32)) / rows as f32).max(0.0)
            } else {
                100.0
            };

            for (pos_i, &child_idx) in flow_indices.iter().enumerate() {
                let c = pos_i % cols;
                let r = pos_i / cols;
                let child = &children[child_idx];
                let mut w = child.frame.width.resolve(cell_w, cell_w);
                let mut h = child.frame.height.resolve(cell_h, cell_h);
                let cell_x = layout.padding.left + c as f32 * (cell_w + gap_x);
                let cell_y = layout.padding.top + r as f32 * (cell_h + gap_y);
                let x = match layout.justify {
                    LayoutJustify::Center => cell_x + (cell_w - w) * 0.5,
                    LayoutJustify::End => cell_x + (cell_w - w),
                    _ => cell_x,
                };
                let y = match layout.align {
                    LayoutAlign::Center => cell_y + (cell_h - h) * 0.5,
                    LayoutAlign::End => cell_y + (cell_h - h),
                    LayoutAlign::Stretch => {
                        w = cell_w;
                        h = cell_h;
                        cell_y
                    }
                    LayoutAlign::Start => cell_y,
                };
                out.insert(child_idx, (Vec2::new(x, y), Vec2::new(w, h)));
            }
        }
        LayoutMode::Flex => {
            let is_row = matches!(layout.direction, LayoutDirection::Row);
            let main_gap = if is_row { layout.gap.x } else { layout.gap.y }.max(0.0);
            let cross_gap = if is_row { layout.gap.y } else { layout.gap.x }.max(0.0);
            let main_limit = if is_row { inner_w } else { inner_h };
            let cross_limit = if is_row { inner_h } else { inner_w };

            // Ukur tiap anak flow.
            let mut sizes: Vec<(usize, f32, f32)> = flow_indices
                .iter()
                .map(|&idx| {
                    let child = &children[idx];
                    let fb = default_content_size(&child.content, Vec2::new(inner_w, inner_h));
                    let w = child.frame.width.resolve(inner_w, fb.x);
                    let h = child.frame.height.resolve(inner_h, fb.y);
                    (idx, w, h)
                })
                .collect();

            // Distribusikan flex.grow jika tidak wrap dan ada sisa ruang.
            if !layout.wrap && main_limit > 0.0 {
                let total_fixed: f32 = sizes
                    .iter()
                    .map(|(_, w, h)| if is_row { *w } else { *h })
                    .sum::<f32>()
                    + main_gap * (sizes.len().saturating_sub(1) as f32);
                let free = (main_limit - total_fixed).max(0.0);
                let total_grow: f32 = sizes
                    .iter()
                    .map(|(idx, _, _)| children[*idx].frame.flex.grow.max(0.0))
                    .sum();
                if free > 0.0 && total_grow > 0.0 {
                    for (idx, w, h) in &mut sizes {
                        let g = children[*idx].frame.flex.grow.max(0.0);
                        if g > 0.0 {
                            let add = free * (g / total_grow);
                            if is_row {
                                *w += add;
                            } else {
                                *h += add;
                            }
                        }
                    }
                }
            }

            // Pecah ke baris/kolom (lines) jika `wrap` aktif.
            let mut lines: Vec<Vec<(usize, f32, f32)>> = Vec::new();
            let mut cur_line: Vec<(usize, f32, f32)> = Vec::new();
            let mut cur_main = 0.0_f32;
            for item in sizes {
                let item_main = if is_row { item.1 } else { item.2 };
                let need = if cur_line.is_empty() {
                    item_main
                } else {
                    cur_main + main_gap + item_main
                };
                if layout.wrap && main_limit > 0.0 && !cur_line.is_empty() && need > main_limit {
                    lines.push(cur_line);
                    cur_line = vec![item];
                    cur_main = item_main;
                } else {
                    cur_line.push(item);
                    cur_main = need;
                }
            }
            if !cur_line.is_empty() {
                lines.push(cur_line);
            }

            let mut cross_cursor = 0.0_f32;
            for line in lines {
                let count = line.len();
                let sum_main: f32 = line
                    .iter()
                    .map(|(_, w, h)| if is_row { *w } else { *h })
                    .sum();
                let line_cross: f32 = line
                    .iter()
                    .map(|(_, w, h)| if is_row { *h } else { *w })
                    .fold(0.0_f32, f32::max);
                let effective_cross = if !layout.wrap && cross_limit > 0.0 {
                    cross_limit
                } else {
                    line_cross
                };

                let used_main = sum_main + main_gap * (count.saturating_sub(1) as f32);
                let free_main = (main_limit - used_main).max(0.0);
                let (mut main_cursor, step_gap) = match layout.justify {
                    LayoutJustify::Start => (0.0, main_gap),
                    LayoutJustify::Center => (free_main * 0.5, main_gap),
                    LayoutJustify::End => (free_main, main_gap),
                    LayoutJustify::SpaceBetween => {
                        if count > 1 {
                            (0.0, main_gap + free_main / (count - 1) as f32)
                        } else {
                            (0.0, main_gap)
                        }
                    }
                    LayoutJustify::SpaceAround => {
                        let extra = free_main / count as f32;
                        (extra * 0.5, main_gap + extra)
                    }
                    LayoutJustify::SpaceEvenly => {
                        let extra = free_main / (count + 1) as f32;
                        (extra, main_gap + extra)
                    }
                };

                for (idx, mut w, mut h) in line {
                    let item_main = if is_row { w } else { h };
                    let item_cross = if is_row { h } else { w };
                    let cross_off = match layout.align {
                        LayoutAlign::Start => 0.0,
                        LayoutAlign::Center => ((effective_cross - item_cross) * 0.5).max(0.0),
                        LayoutAlign::End => (effective_cross - item_cross).max(0.0),
                        LayoutAlign::Stretch => {
                            if effective_cross > 0.0 {
                                if is_row {
                                    h = effective_cross;
                                } else {
                                    w = effective_cross;
                                }
                            }
                            0.0
                        }
                    };

                    let (x, y) = if is_row {
                        (
                            layout.padding.left + main_cursor,
                            layout.padding.top + cross_cursor + cross_off,
                        )
                    } else {
                        (
                            layout.padding.left + cross_cursor + cross_off,
                            layout.padding.top + main_cursor,
                        )
                    };
                    out.insert(idx, (Vec2::new(x, y), Vec2::new(w, h)));
                    main_cursor += item_main + step_gap;
                }
                cross_cursor += line_cross + cross_gap;
            }
        }
    }

    out
}

pub(super) fn default_content_size(content: &Content, parent_size: Vec2) -> Vec2 {
    match content {
        Content::Empty => parent_size,
        Content::Effect(_) | Content::Transition(_) => parent_size,
        Content::Shape { geometry: ShapeGeometry::Line { from, to }, .. } => {
            Vec2::new((to.x - from.x).abs(), (to.y - from.y).abs())
        }
        Content::Composition { scene, .. } => scene
            .as_ref()
            .map(|sc| Vec2::new(sc.width.max(1) as f32, sc.height.max(1) as f32))
            .unwrap_or_else(|| Vec2::new(200.0, 200.0)),
        Content::Shape { .. } | Content::Image { .. } | Content::Video { .. } => Vec2::new(200.0, 200.0),
        Content::Text(doc) => {
            let plain = doc.plain_text();
            let lines: Vec<&str> = if plain.is_empty() {
                vec![""]
            } else {
                plain.lines().collect()
            };
            let max_chars = lines.iter().map(|l| l.chars().count()).max().unwrap_or(1).max(1);
            let w = (max_chars as f32 * doc.font_size * 0.58).max(doc.font_size);
            let h = (lines.len().max(1) as f32 * doc.font_size * doc.line_height).max(doc.font_size);
            Vec2::new(w, h)
        }
        Content::Audio { .. } => Vec2::ZERO,
    }
}

pub(super) fn compute_world_bounds(mat: &Mat2D, local: &Rect2D) -> Rect2D {
    let corners = local.corners();
    let p0 = mat.transform_point(corners[0][0], corners[0][1]);
    let mut min_x = p0[0];
    let mut max_x = p0[0];
    let mut min_y = p0[1];
    let mut max_y = p0[1];
    for c in &corners[1..] {
        let p = mat.transform_point(c[0], c[1]);
        min_x = min_x.min(p[0]);
        max_x = max_x.max(p[0]);
        min_y = min_y.min(p[1]);
        max_y = max_y.max(p[1]);
    }
    Rect2D::new(
        sanitize_f32(min_x),
        sanitize_f32(min_y),
        sanitize_f32(max_x),
        sanitize_f32(max_y),
    )
}

