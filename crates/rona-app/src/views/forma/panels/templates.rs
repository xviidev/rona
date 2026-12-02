use crate::components::icons::Icon;
use crate::components::input::select_row;
use crate::components::panel::{panel_content, panel_header, panel_tab, panel_tabs};
use crate::state::FormaActions;
use crate::theme;
use crate::views::forma::panels::parse_hex;
use egui::{Color32, CornerRadius, Pos2, Rect, Stroke, Vec2};
use rona_core::RonaPackage;
use rona_files::forma_presets::{builtin_forma_templates, FORMA_TEMPLATE_CATEGORIES};
use rona_forma::{layer_fill_hex, page_spec, FormaWorkspace, COLOR_PALETTES};

fn cached_forma_templates() -> &'static [RonaPackage] {
    static CACHE: std::sync::OnceLock<Vec<RonaPackage>> = std::sync::OnceLock::new();
    CACHE.get_or_init(builtin_forma_templates)
}

fn ratio_label(w: u32, h: u32) -> &'static str {
    if w == h {
        "1:1"
    } else if w * 5 == h * 4 {
        "4:5"
    } else if w * 16 == h * 9 {
        "9:16"
    } else if w * 9 == h * 16 {
        "16:9"
    } else {
        "Kustom"
    }
}

pub fn show(ui: &mut egui::Ui, workspace: &FormaWorkspace, actions: &mut FormaActions) {
    let tab_id = ui.scope_id().with("forma_tpl_tab");
    let mut tab = ui.ctx().data(|d| d.get_temp::<usize>(tab_id).unwrap_or(0));

    panel_tabs(ui, "forma_tpl_tabs", |ui| {
        if panel_tab(ui, Some(Icon::LayoutTemplate), "Template", tab == 0) {
            tab = 0;
        }
        if panel_tab(ui, Some(Icon::Palette), "Palet Warna", tab == 1) {
            tab = 1;
        }
    });
    ui.ctx().data_mut(|d| d.insert_temp(tab_id, tab));

    let cat_id = ui.scope_id().with("forma_tpl_category");
    let mut active_cat = ui
        .ctx()
        .data(|d| d.get_temp::<String>(cat_id))
        .unwrap_or_else(|| "Semua".to_string());

    if tab == 0 {
        panel_header(ui, |ui| {
            select_row(ui, "forma_tpl_cat_select", "Kategori", &active_cat, |ui| {
                if ui.selectable_label(active_cat == "Semua", "Semua").clicked() {
                    active_cat = "Semua".to_string();
                }
                for &cat in FORMA_TEMPLATE_CATEGORIES {
                    if ui.selectable_label(active_cat == cat, cat).clicked() {
                        active_cat = cat.to_string();
                    }
                }
            });
        });
        ui.ctx()
            .data_mut(|d| d.insert_temp(cat_id, active_cat.clone()));
    }

    panel_content(ui, ("forma_tpl_scroll", tab), |ui, avail_w| {
        let gap = 8.0;
        let card_w = ((avail_w - gap) * 0.5).floor().max(100.0);

        if tab == 0 {

            let cur_name = workspace
                .active_page()
                .map(|p| p.name.as_str())
                .unwrap_or("");

            let filtered: Vec<&RonaPackage> = cached_forma_templates()
                .iter()
                .filter(|pkg| active_cat == "Semua" || pkg.manifest.category == active_cat)
                .collect();

            for pair in filtered.chunks(2) {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = gap;
                    for pkg in pair {
                        let (pw, ph, bg_hex) = page_spec(&pkg.root);
                        let accent_hex = pkg
                            .root
                            .children
                            .first()
                            .and_then(layer_fill_hex)
                            .unwrap_or("#f5b33d");
                        let active = cur_name == pkg.root.name;
                        let bg = parse_hex(bg_hex);
                        let acc = parse_hex(accent_hex);
                        let light_bg = bg_hex.eq_ignore_ascii_case("#f5f0e8");
                        let fg_bar = if light_bg {
                            Color32::from_rgb(0x1c, 0x19, 0x17)
                        } else {
                            Color32::from_white_alpha(230)
                        };

                        let card_h = 152.0;
                        let (rect, resp) =
                            ui.allocate_exact_size(Vec2::new(card_w, card_h), egui::Sense::click());
                        let hovered = resp.hovered();
                        let hover_t = ui.ctx().animate_bool(resp.id, hovered);
                        let card_bg = if active {
                            theme::FORMA_SURFACE
                        } else {
                            theme::lerp_color(theme::CARD, theme::CARD_HOVER, hover_t)
                        };
                        let border = if active {
                            theme::FORMA_INK
                        } else {
                            theme::lerp_color(theme::BORDER, theme::BORDER_HOVER, hover_t)
                        };

                        let painter = ui.painter_at(rect);
                        painter.rect(
                            rect,
                            CornerRadius::same(theme::RADIUS_MD),
                            card_bg,
                            Stroke::new(1.0, border),
                            egui::StrokeKind::Inside,
                        );

                        let stage = Rect::from_min_max(
                            Pos2::new(rect.min.x + 8.0, rect.min.y + 8.0),
                            Pos2::new(rect.max.x - 8.0, rect.max.y - 42.0),
                        );
                        let aspect = pw as f32 / ph.max(1) as f32;
                        let (mw, mh) = if stage.width() / stage.height().max(1.0) > aspect {
                            (stage.height() * aspect, stage.height())
                        } else {
                            (stage.width(), stage.width() / aspect.max(0.1))
                        };
                        let mini = Rect::from_center_size(stage.center(), Vec2::new(mw, mh));
                        painter.rect(
                            mini,
                            CornerRadius::same(4),
                            bg,
                            Stroke::new(1.0, Color32::from_white_alpha(24)),
                            egui::StrokeKind::Inside,
                        );

                        let badge_r = Rect::from_center_size(
                            Pos2::new(mini.center().x, mini.min.y + mh * 0.16),
                            Vec2::new(mw * 0.34, (mh * 0.08).max(4.0)),
                        );
                        painter.rect_filled(badge_r, CornerRadius::same(3), acc);

                        let title_r = Rect::from_center_size(
                            Pos2::new(mini.center().x, mini.min.y + mh * 0.33),
                            Vec2::new(mw * 0.64, (mh * 0.08).max(4.0)),
                        );
                        painter.rect_filled(title_r, CornerRadius::same(2), fg_bar);

                        let box_r = Rect::from_center_size(
                            Pos2::new(mini.center().x, mini.min.y + mh * 0.62),
                            Vec2::new(mw * 0.72, mh * 0.32),
                        );
                        painter.rect_filled(
                            box_r,
                            CornerRadius::same(4),
                            Color32::from_rgba_unmultiplied(acc.r(), acc.g(), acc.b(), 64),
                        );

                        let sub_r = Rect::from_center_size(
                            Pos2::new(mini.center().x, mini.min.y + mh * 0.87),
                            Vec2::new(mw * 0.50, (mh * 0.05).max(2.5)),
                        );
                        painter.rect_filled(
                            sub_r,
                            CornerRadius::same(1),
                            Color32::from_rgba_unmultiplied(fg_bar.r(), fg_bar.g(), fg_bar.b(), 120),
                        );

                        painter.text(
                            Pos2::new(rect.min.x + 9.0, rect.max.y - 26.0),
                            egui::Align2::LEFT_CENTER,
                            &pkg.root.name,
                            egui::FontId::proportional(11.5),
                            theme::FOREGROUND,
                        );
                        painter.text(
                            Pos2::new(rect.min.x + 9.0, rect.max.y - 12.0),
                            egui::Align2::LEFT_CENTER,
                            format!("{} • {}", ratio_label(pw, ph), pkg.manifest.category),
                            egui::FontId::proportional(10.0),
                            if active {
                                theme::FORMA_INK
                            } else {
                                theme::MUTED_FOREGROUND
                            },
                        );

                        if hovered {
                            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                        }
                        if resp.clicked() {
                            actions.apply_template = Some(pkg.root.name.clone());
                        }
                    }
                });
            }
        } else {
            let cur_bg = workspace
                .active_page()
                .map(|p| page_spec(p).2.to_ascii_lowercase())
                .unwrap_or_default();

            for pair in COLOR_PALETTES.chunks(2) {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = gap;
                    for pal in pair {
                        let active = cur_bg == pal.background;
                        let card_h = 64.0;
                        let (rect, resp) =
                            ui.allocate_exact_size(Vec2::new(card_w, card_h), egui::Sense::click());
                        let hovered = resp.hovered();
                        let hover_t = ui.ctx().animate_bool(resp.id, hovered);
                        let card_bg = if active {
                            theme::FORMA_SURFACE
                        } else {
                            theme::lerp_color(theme::CARD, theme::CARD_HOVER, hover_t)
                        };
                        let border = if active {
                            theme::FORMA_INK
                        } else {
                            theme::lerp_color(theme::BORDER, theme::BORDER_HOVER, hover_t)
                        };

                        let painter = ui.painter_at(rect);
                        painter.rect(
                            rect,
                            CornerRadius::same(theme::RADIUS_MD),
                            card_bg,
                            Stroke::new(1.0, border),
                            egui::StrokeKind::Inside,
                        );

                        let sw_rect = Rect::from_min_max(
                            Pos2::new(rect.min.x + 8.0, rect.min.y + 8.0),
                            Pos2::new(rect.max.x - 8.0, rect.min.y + 34.0),
                        );
                        let sw_w = sw_rect.width();
                        let s0 = Rect::from_min_size(
                            sw_rect.min,
                            Vec2::new(sw_w * 0.54, sw_rect.height()),
                        );
                        let s1 = Rect::from_min_size(
                            Pos2::new(s0.max.x, sw_rect.min.y),
                            Vec2::new(sw_w * 0.26, sw_rect.height()),
                        );
                        let s2 =
                            Rect::from_min_max(Pos2::new(s1.max.x, sw_rect.min.y), sw_rect.max);

                        painter.rect_filled(
                            s0,
                            CornerRadius {
                                nw: 4,
                                sw: 4,
                                ne: 0,
                                se: 0,
                            },
                            parse_hex(pal.background),
                        );
                        painter.rect_filled(s1, CornerRadius::ZERO, parse_hex(pal.accent));
                        painter.rect_filled(
                            s2,
                            CornerRadius {
                                nw: 0,
                                sw: 0,
                                ne: 4,
                                se: 4,
                            },
                            parse_hex(pal.text),
                        );
                        painter.rect_stroke(
                            sw_rect,
                            CornerRadius::same(4),
                            Stroke::new(1.0, Color32::from_white_alpha(28)),
                            egui::StrokeKind::Inside,
                        );

                        painter.text(
                            Pos2::new(rect.min.x + 9.0, rect.max.y - 14.0),
                            egui::Align2::LEFT_CENTER,
                            pal.label,
                            egui::FontId::proportional(11.5),
                            if active {
                                theme::FORMA_INK
                            } else {
                                theme::FOREGROUND
                            },
                        );

                        if hovered {
                            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                        }
                        if resp.clicked() {
                            actions.apply_palette = Some(pal.id);
                        }
                    }
                });
            }
        }
    });
}
