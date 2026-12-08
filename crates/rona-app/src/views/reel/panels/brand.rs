use crate::components::card::list_row_card;
use crate::components::color_picker::parse_hex_color32;
use crate::components::icons::Icon;
use crate::components::panel::{empty_state, panel_content, panel_tab, panel_tabs};
use crate::state::{ReelActions, ReelUiState};
use crate::theme;
use crate::views::forma::panels::brand::is_brand_package;
use egui::{Color32, CornerRadius, Pos2, Rect, RichText, Stroke, Vec2};
use rona_core::{CanvasBackground, RonaPackage, RonaTarget, COLOR_PALETTES};
use rona_reel::ReelWorkspace;

pub fn show(
    ui: &mut egui::Ui,
    ui_state: &ReelUiState,
    workspace: &ReelWorkspace,
    actions: &mut ReelActions,
) {
    let tab_id = ui.scope_id().with("reel_brand_tab");
    let mut tab = ui.ctx().data(|d| d.get_temp::<usize>(tab_id).unwrap_or(0));

    panel_tabs(ui, "reel_brand_tabs", |ui| {
        if panel_tab(ui, Some(Icon::Brand), "Logo", tab == 0) {
            tab = 0;
        }
        if panel_tab(ui, Some(Icon::Palette), "Warna", tab == 1) {
            tab = 1;
        }
        if panel_tab(ui, Some(Icon::Text), "Font", tab == 2) {
            tab = 2;
        }
    });
    ui.ctx().data_mut(|d| d.insert_temp(tab_id, tab));

    panel_content(ui, ("reel_brand_scroll", tab), |ui, avail_w| {
        if tab == 0 {
            let brand_els: Vec<&RonaPackage> = ui_state
                .elements
                .iter()
                .filter(|el| el.manifest.supports_target(RonaTarget::Reel) && is_brand_package(el))
                .collect();
            if brand_els.is_empty() {
                empty_state(
                    ui,
                    avail_w,
                    "Belum Ada Aset Brand",
                    Some("Beri tag 'brand' pada berkas .rona (mis. logo) agar tampil di sini."),
                );
                return;
            }
            ui.spacing_mut().item_spacing.y = 6.0;
            let row_w = (avail_w - 4.0).max(160.0);
            for el in brand_els {
                let m = &el.manifest;
                let meta = format!("{} · .rona", m.category);
                if list_row_card(
                    ui,
                    row_w,
                    56.0,
                    Icon::Brand,
                    theme::REEL_INK,
                    theme::REEL_SURFACE,
                    &m.name,
                    &meta,
                    Some(Icon::Plus),
                    Some(&m.description),
                ) {
                    actions.add_element_id = Some(m.id);
                }
            }
        } else if tab == 1 {
            let gap = 8.0;
            let card_w = ((avail_w - gap) * 0.5).floor().max(100.0);
            let cur_bg = workspace
                .root
                .canvas
                .as_ref()
                .and_then(|c| c.background.as_ref())
                .map(|b| b.primary_hex().to_ascii_lowercase())
                .unwrap_or_default();

            for pair in COLOR_PALETTES.chunks(2) {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = gap;
                    for pal in pair {
                        let active = cur_bg == pal.background;
                        let (rect, resp) =
                            ui.allocate_exact_size(Vec2::new(card_w, 64.0), egui::Sense::click());
                        let hovered = resp.hovered();
                        let hover_t = ui.ctx().animate_bool(resp.id, hovered);
                        let card_bg = if active {
                            theme::REEL_SURFACE
                        } else {
                            theme::lerp_color(theme::CARD, theme::CARD_HOVER, hover_t)
                        };
                        let border = if active {
                            theme::REEL_INK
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
                        let s2 = Rect::from_min_max(Pos2::new(s1.max.x, sw_rect.min.y), sw_rect.max);
                        painter.rect_filled(s0, CornerRadius { nw: 4, sw: 4, ne: 0, se: 0 }, parse_hex_color32(pal.background));
                        painter.rect_filled(s1, CornerRadius::ZERO, parse_hex_color32(pal.accent));
                        painter.rect_filled(s2, CornerRadius { nw: 0, sw: 0, ne: 4, se: 4 }, parse_hex_color32(pal.text));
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
                            if active { theme::REEL_INK } else { theme::FOREGROUND },
                        );
                        if hovered {
                            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                        }
                        if resp
                            .on_hover_text("Terapkan warna latar brand ke kanvas")
                            .clicked()
                        {
                            actions.set_canvas_background =
                                Some(Some(CanvasBackground::solid(pal.background)));
                        }
                    }
                });
            }
        } else {
            if workspace.root.fonts.is_empty() {
                empty_state(
                    ui,
                    avail_w,
                    "Belum Ada Font Brand",
                    Some("Font yang dipakai pada template atau teks proyek akan terdaftar otomatis di sini."),
                );
                return;
            }
            ui.spacing_mut().item_spacing.y = 6.0;
            for f in &workspace.root.fonts {
                egui::Frame::NONE
                    .fill(theme::CARD)
                    .stroke(Stroke::new(1.0, theme::BORDER))
                    .corner_radius(CornerRadius::same(theme::RADIUS_MD))
                    .inner_margin(egui::Margin::symmetric(10, 8))
                    .show(ui, |ui| {
                        ui.set_min_width((avail_w - 20.0).max(120.0));
                        ui.label(
                            RichText::new(&f.family)
                                .size(12.5)
                                .strong()
                                .color(theme::FOREGROUND),
                        );
                        ui.label(
                            RichText::new(format!(
                                "Weight {} {}",
                                f.weight,
                                if f.italic { "· Italic" } else { "" }
                            ))
                            .size(10.0)
                            .color(theme::MUTED_FOREGROUND),
                        );
                    });
            }
        }
    });
}
