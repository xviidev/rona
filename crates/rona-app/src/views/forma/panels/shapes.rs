use crate::components::button::full_width_button;
use crate::components::icons::Icon;
use crate::components::panel::{panel_content, panel_header};
use crate::state::{FormaActions, FormaCanvasTool, FormaUiState};
use crate::theme;
use crate::views::forma::panels::parse_hex;
use egui::{Color32, CornerRadius, Pos2, Rect, Stroke, Vec2};

#[derive(Clone, Copy)]
enum ShapePreview {
    Rect(f32),
    Pill,
    Circle,
    Polygon(u32),
    Line,
}

struct ShapeCatalogItem {
    label: &'static str,
    preview: ShapePreview,
    hex: &'static str,
    w: f32,
    h: f32,
    radius: f32,
}

const SHAPE_CATALOG: &[ShapeCatalogItem] = &[
    ShapeCatalogItem {
        label: "Kotak",
        preview: ShapePreview::Rect(3.0),
        hex: "#6366f1",
        w: 320.0,
        h: 220.0,
        radius: 0.0,
    },
    ShapeCatalogItem {
        label: "Kartu Bulat",
        preview: ShapePreview::Rect(10.0),
        hex: "#ec4899",
        w: 340.0,
        h: 220.0,
        radius: 28.0,
    },
    ShapeCatalogItem {
        label: "Pil / Badge",
        preview: ShapePreview::Pill,
        hex: "#8b5cf6",
        w: 320.0,
        h: 96.0,
        radius: 48.0,
    },
    ShapeCatalogItem {
        label: "Lingkaran",
        preview: ShapePreview::Circle,
        hex: "#10b981",
        w: 240.0,
        h: 240.0,
        radius: 0.0,
    },
    ShapeCatalogItem {
        label: "Segitiga",
        preview: ShapePreview::Polygon(3),
        hex: "#f59e0b",
        w: 240.0,
        h: 240.0,
        radius: 0.0,
    },
    ShapeCatalogItem {
        label: "Segi Lima",
        preview: ShapePreview::Polygon(5),
        hex: "#38bdf8",
        w: 240.0,
        h: 240.0,
        radius: 0.0,
    },
    ShapeCatalogItem {
        label: "Segi Enam",
        preview: ShapePreview::Polygon(6),
        hex: "#06b6d4",
        w: 240.0,
        h: 240.0,
        radius: 0.0,
    },
    ShapeCatalogItem {
        label: "Garis Aksen",
        preview: ShapePreview::Line,
        hex: "#f43f5e",
        w: 420.0,
        h: 12.0,
        radius: 6.0,
    },
];

fn regular_polygon_points(center: Pos2, radius: f32, sides: u32) -> Vec<Pos2> {
    let n = sides.max(3) as usize;
    let mut pts = Vec::with_capacity(n);
    for i in 0..n {
        let angle = -std::f32::consts::FRAC_PI_2
            + (i as f32) * std::f32::consts::TAU / (n as f32);
        pts.push(Pos2::new(
            center.x + radius * angle.cos(),
            center.y + radius * angle.sin(),
        ));
    }
    pts
}

pub fn show(ui: &mut egui::Ui, ui_state: &mut FormaUiState, actions: &mut FormaActions) {
    panel_header(ui, |ui| {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            let paste_w = 34.0;
            let main_w = (ui.available_width() - paste_w - 6.0).max(80.0);
            if full_width_button(
                ui,
                Some(Icon::Upload),
                "Impor SVG",
                true,
                main_w,
                32.0,
            )
            .on_hover_text("Impor file .svg menjadi shape asli dalam grup")
            .clicked()
            {
                actions.import_vector_file = true;
            }
            if full_width_button(ui, Some(Icon::Copy), "", false, paste_w, 32.0)
                .on_hover_text("Tempel SVG dari clipboard menjadi shape dalam grup")
                .clicked()
            {
                actions.paste_vector_clipboard = true;
            }
        });
    });

    panel_content(ui, "forma_shapes_scroll", |ui, avail_w| {
        let gap = 8.0;
        let card_w = ((avail_w - gap) * 0.5).floor().max(100.0);
        let card_h = 90.0;

        for pair in SHAPE_CATALOG.chunks(2) {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = gap;
                for item in pair {
                    let (rect, resp) =
                        ui.allocate_exact_size(Vec2::new(card_w, card_h), egui::Sense::click());
                    let hovered = resp.hovered();
                    let hover_t = ui.ctx().animate_bool(resp.id, hovered);
                    let fill_bg = theme::lerp_color(theme::CARD, theme::CARD_HOVER, hover_t);
                    let border = theme::lerp_color(theme::BORDER, theme::BORDER_HOVER, hover_t);
                    let painter = ui.painter_at(rect);

                    painter.rect(
                        rect,
                        CornerRadius::same(theme::RADIUS_MD),
                        fill_bg,
                        Stroke::new(1.0, border),
                        egui::StrokeKind::Inside,
                    );

                    let stage_rect = Rect::from_min_max(
                        Pos2::new(rect.min.x + 8.0, rect.min.y + 8.0),
                        Pos2::new(rect.max.x - 8.0, rect.max.y - 26.0),
                    );
                    let center = stage_rect.center();
                    let shape_col = parse_hex(item.hex);
                    let highlight_stroke = Stroke::new(1.0, Color32::from_white_alpha(40));

                    match item.preview {
                        ShapePreview::Rect(r) => {
                            let r_rect = Rect::from_center_size(center, Vec2::new(48.0, 32.0));
                            painter.rect(
                                r_rect,
                                CornerRadius::same(r.round() as u8),
                                shape_col,
                                highlight_stroke,
                                egui::StrokeKind::Inside,
                            );
                        }
                        ShapePreview::Pill => {
                            let p_rect = Rect::from_center_size(center, Vec2::new(56.0, 22.0));
                            painter.rect(
                                p_rect,
                                CornerRadius::same(11),
                                shape_col,
                                highlight_stroke,
                                egui::StrokeKind::Inside,
                            );
                        }
                        ShapePreview::Circle => {
                            painter.circle(center, 18.0, shape_col, highlight_stroke);
                        }
                        ShapePreview::Polygon(sides) => {
                            let pts = regular_polygon_points(center, 19.0, sides);
                            painter.add(egui::Shape::convex_polygon(
                                pts,
                                shape_col,
                                highlight_stroke,
                            ));
                        }
                        ShapePreview::Line => {
                            let l_rect = Rect::from_center_size(center, Vec2::new(58.0, 6.0));
                            painter.rect_filled(l_rect, CornerRadius::same(3), shape_col);
                        }
                    }

                    painter.text(
                        Pos2::new(rect.center().x, rect.max.y - 13.0),
                        egui::Align2::CENTER_CENTER,
                        item.label,
                        egui::FontId::proportional(11.5),
                        if hovered {
                            theme::FOREGROUND
                        } else {
                            theme::HOVER_TEXT
                        },
                    );

                    if hovered {
                        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                    }
                    if resp.clicked() {
                        ui_state.active_tool = FormaCanvasTool::Select;
                        match item.preview {
                            ShapePreview::Rect(_) | ShapePreview::Pill | ShapePreview::Line => {
                                actions.add_rect = Some((
                                    item.label.to_string(),
                                    item.w,
                                    item.h,
                                    item.hex,
                                    item.radius,
                                ));
                            }
                            ShapePreview::Circle => {
                                actions.add_circle =
                                    Some((item.label.to_string(), item.w, item.hex));
                            }
                            ShapePreview::Polygon(sides) => {
                                actions.add_polygon =
                                    Some((item.label.to_string(), sides, item.w, item.hex));
                            }
                        }
                    }
                }
            });
        }
    });
}
