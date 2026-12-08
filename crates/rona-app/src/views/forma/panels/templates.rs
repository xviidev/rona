use crate::components::color_picker::color_picker_field;
use crate::components::icons::Icon;
use crate::components::input::select_row;
use crate::components::panel::{panel_content, panel_header, panel_tab, panel_tabs};
use crate::state::FormaActions;
use crate::theme;
use crate::views::forma::panels::parse_hex;
use egui::{Color32, ColorImage, CornerRadius, Pos2, Rect, Stroke, TextureHandle, TextureOptions, Vec2};
use rona_core::{RonaBody, RonaPackage};
use rona_files::forma_presets::{builtin_forma_templates, FORMA_TEMPLATE_CATEGORIES};
use rona_forma::{layer_bounds, layer_fill_hex, page_spec, FormaWorkspace, CANVAS_PRESETS, COLOR_PALETTES};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use uuid::Uuid;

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

fn tpl_thumb_render_size(pw: u32, ph: u32) -> (u32, u32) {
    let longest = pw.max(ph).max(1) as f32;
    let scale = (220.0 / longest).min(1.0);
    (
        (pw as f32 * scale).round().max(24.0) as u32,
        (ph as f32 * scale).round().max(24.0) as u32,
    )
}

fn resolve_forma_template_preview(
    ctx: &egui::Context,
    pkg: &RonaPackage,
    pw: u32,
    ph: u32,
    bg_hex: &str,
) -> Option<egui::TextureId> {
    let (tw, th) = tpl_thumb_render_size(pw, ph);
    let key = pkg.manifest.id;
    let slot_name = format!("forma_tpl_prev_{key}");

    let gpu_preview_opt: Option<Arc<Mutex<crate::gpu_preview::ZeroCopyGpuPreview>>> = ctx.data(|d| {
        d.get_temp::<Arc<Mutex<crate::gpu_preview::ZeroCopyGpuPreview>>>(egui::Id::unique(
            "rona_zero_copy_gpu",
        ))
    });
    if let Some(gpu) = gpu_preview_opt {
        if let Ok(guard) = gpu.lock() {
            if let Some((tex_id, _, _)) = guard.get_cached_slot(&slot_name, 1, tw, th) {
                return Some(tex_id);
            }
        }
        let mut defaults = HashMap::new();
        for inp in &pkg.root.inputs {
            defaults.insert(inp.key.clone(), inp.default_value.clone());
        }
        let plan = rona_core::evaluate_rona(&pkg.root, 0.0, &defaults);
        let store = rona_render::AssetStore::empty().with_bundled_assets(&pkg.assets);
        if let Ok(mut guard) = gpu.lock() {
            if let Some((tex_id, _, _)) = guard.render_plan_slot(
                &slot_name,
                1,
                &plan,
                pw,
                ph,
                tw,
                th,
                Some(bg_hex),
                &store,
                None,
            ) {
                return Some(tex_id);
            }
        }
    }

    let cache_id = egui::Id::unique("forma_tpl_live_preview_fb_cache");
    if let Some(existing) = ctx.data(|d| {
        d.get_temp::<HashMap<Uuid, Option<TextureHandle>>>(cache_id)
            .and_then(|m| m.get(&key).cloned())
    }) {
        return existing.map(|t| t.id());
    }

    let mut defaults = HashMap::new();
    for inp in &pkg.root.inputs {
        defaults.insert(inp.key.clone(), inp.default_value.clone());
    }
    let plan = rona_core::evaluate_rona(&pkg.root, 0.0, &defaults);
    let store = rona_render::AssetStore::empty().with_bundled_assets(&pkg.assets);
    let cfg = rona_render::RenderConfig::scaled(pw, ph, tw, th).with_background(bg_hex);
    let handle_opt = rona_render::RenderContext::new_headless(cfg)
        .and_then(|mut rctx| rctx.render_to_rgba(&plan, None, &store))
        .ok()
        .filter(|rgba| rgba.len() == (tw * th * 4) as usize)
        .map(|rgba| {
            let img = ColorImage::from_rgba_unmultiplied([tw as usize, th as usize], &rgba);
            ctx.load_texture(format!("forma_tpl_fb_{key}"), img, TextureOptions::LINEAR)
        });
    let tid = handle_opt.as_ref().map(|t| t.id());
    ctx.data_mut(|d| {
        let mut map = d
            .get_temp::<HashMap<Uuid, Option<TextureHandle>>>(cache_id)
            .unwrap_or_default();
        map.insert(key, handle_opt);
        d.insert_temp(cache_id, map);
    });
    tid
}

fn draw_template_miniature_fallback(
    painter: &egui::Painter,
    mini: Rect,
    pkg: &RonaPackage,
    pw: u32,
    ph: u32,
    fg_bar: Color32,
) {
    let sx = mini.width() / pw.max(1) as f32;
    let sy = mini.height() / ph.max(1) as f32;
    let mini_painter = painter.with_clip_rect(mini);

    for layer in &pkg.root.children {
        let (lw, lh) = layer_bounds(layer);
        let cx = mini.center().x + layer.placement.x * sx;
        let cy = mini.center().y + layer.placement.y * sy;
        let rw = (lw * sx).max(1.5);
        let rh = (lh * sy).max(1.5);
        let lrect = Rect::from_center_size(Pos2::new(cx, cy), Vec2::new(rw, rh));

        match &layer.body {
            RonaBody::Rect { fill, stroke, .. } => {
                if let Some(hex) = layer_fill_hex(layer) {
                    if fill.is_some() {
                        let col = parse_hex(hex);
                        mini_painter.rect_filled(lrect, CornerRadius::same(1), col);
                    }
                } else if let Some(st) = stroke {
                    let col = parse_hex(st.paint.primary_hex());
                    mini_painter.rect_stroke(
                        lrect,
                        CornerRadius::ZERO,
                        Stroke::new(0.8, col),
                        egui::StrokeKind::Inside,
                    );
                }
            }
            RonaBody::Text(doc) => {
                let col = doc
                    .spans
                    .iter()
                    .find_map(|s| match &s.fill {
                        Some(rona_core::Bindable::Static(p)) => Some(parse_hex(p.primary_hex())),
                        _ => None,
                    })
                    .unwrap_or_else(|| {
                        let p = doc.fill.primary_hex();
                        if p.is_empty() {
                            fg_bar
                        } else {
                            parse_hex(p)
                        }
                    });
                let bar_h = (doc.font_size * sy * 0.85).clamp(1.5, rh.clamp(1.5, 8.0));
                let bar = Rect::from_min_size(
                    Pos2::new(lrect.min.x, lrect.min.y),
                    Vec2::new((rw * 0.78).max(6.0), bar_h),
                );
                mini_painter.rect_filled(
                    bar,
                    CornerRadius::same(1),
                    Color32::from_rgba_unmultiplied(col.r(), col.g(), col.b(), 210),
                );
            }
            RonaBody::Path { .. } => {
                let col = layer_fill_hex(layer).map(parse_hex).unwrap_or(fg_bar);
                mini_painter.rect_filled(lrect, CornerRadius::same(1), col);
            }
            _ => {}
        }
    }
}

pub fn show(ui: &mut egui::Ui, workspace: &FormaWorkspace, actions: &mut FormaActions) {
    let tab_id = ui.scope_id().with("forma_tpl_tab");
    let mut tab = ui.ctx().data(|d| d.get_temp::<usize>(tab_id).unwrap_or(0));

    panel_tabs(ui, "forma_tpl_tabs", |ui| {
        if panel_tab(ui, Some(Icon::Template), "Template", tab == 0) {
            tab = 0;
        }
        if panel_tab(ui, Some(Icon::Palette), "Palet", tab == 1) {
            tab = 1;
        }
        if panel_tab(ui, Some(Icon::Canvas), "Kanvas", tab == 2) {
            tab = 2;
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
            let selected_label = active_cat.clone();
            select_row(ui, "forma_tpl_cat_select", "Kategori", &selected_label, |ui| {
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
                        let active = cur_name == pkg.root.name;
                        let bg = parse_hex(bg_hex);
                        let light_bg = (bg.r() as u32 + bg.g() as u32 + bg.b() as u32) > 384;
                        let fg_bar = if light_bg {
                            Color32::from_rgb(0x1c, 0x19, 0x17)
                        } else {
                            Color32::from_white_alpha(230)
                        };

                        let card_h = 152.0;
                        let (rect, resp) =
                            ui.allocate_exact_size(Vec2::new(card_w, card_h), egui::Sense::click());
                        if !ui.is_rect_visible(rect) {
                            continue;
                        }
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
                        painter.rect_filled(mini, CornerRadius::same(4), bg);

                        if let Some(tex_id) =
                            resolve_forma_template_preview(ui.ctx(), pkg, pw, ph, bg_hex)
                        {
                            painter.image(
                                tex_id,
                                mini,
                                Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                                Color32::WHITE,
                            );
                        } else {
                            draw_template_miniature_fallback(&painter, mini, pkg, pw, ph, fg_bar);
                        }

                        painter.rect_stroke(
                            mini,
                            CornerRadius::same(4),
                            Stroke::new(1.0, Color32::from_white_alpha(28)),
                            egui::StrokeKind::Inside,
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
        } else if tab == 1 {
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
        } else if let Some(page) = workspace.active_page() {
            let (pw, ph, bg_hex) = page_spec(page);
            ui.spacing_mut().item_spacing.y = 8.0;
            if let Some(picked_bg) =
                color_picker_field(ui, ("forma_design_page_bg", page.id), "Warna Latar", bg_hex)
            {
                actions.set_page_spec = Some((pw, ph, picked_bg));
            }

            ui.add_space(4.0);
            ui.label(
                egui::RichText::new("Preset Ukuran Kanvas")
                    .size(11.0)
                    .color(theme::MUTED_FOREGROUND),
            );
            ui.spacing_mut().item_spacing.y = 5.0;
            for &(label, w, h) in CANVAS_PRESETS {
                let active = w == pw && h == ph;
                if ui
                    .add(
                        egui::Button::new(
                            egui::RichText::new(label).size(11.5).color(if active {
                                theme::FORMA_INK
                            } else {
                                theme::FOREGROUND
                            }),
                        )
                        .fill(if active {
                            theme::FORMA_SURFACE
                        } else {
                            theme::INPUT
                        })
                        .stroke(Stroke::new(
                            1.0,
                            if active {
                                theme::FORMA_INK
                            } else {
                                theme::BORDER
                            },
                        ))
                        .min_size(Vec2::new(avail_w, 30.0)),
                    )
                    .clicked()
                {
                    actions.set_page_spec = Some((w, h, bg_hex.to_string()));
                }
            }
        }
    });
}