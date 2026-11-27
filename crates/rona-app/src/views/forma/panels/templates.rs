use crate::components::panel::{panel_tab, panel_tabs, panel_title};
use crate::state::FormaActions;
use crate::theme;
use crate::views::forma::panels::{parse_hex, section_card};
use egui::{Color32, CornerRadius, RichText, Stroke, Vec2};
use rona_core::rona::RonaPackage;
use rona_forma::{builtin_forma_templates, layer_fill_hex, page_spec, FormaWorkspace, COLOR_PALETTES};

fn cached_forma_templates() -> &'static [RonaPackage] {
    static CACHE: std::sync::OnceLock<Vec<RonaPackage>> = std::sync::OnceLock::new();
    CACHE.get_or_init(builtin_forma_templates)
}

pub fn show(
    ui: &mut egui::Ui,
    avail_w: f32,
    workspace: &FormaWorkspace,
    actions: &mut FormaActions,
) {
    let tab_id = ui.id().with("forma_tpl_tab");
    let mut tab = ui.ctx().data(|d| d.get_temp::<usize>(tab_id).unwrap_or(0));

    panel_tabs(ui, "forma_tpl_tabs", |ui| {
        if panel_tab(ui, None, "Template", tab == 0) {
            tab = 0;
        }
        if panel_tab(ui, None, "Palet Warna", tab == 1) {
            tab = 1;
        }
    });
    ui.ctx().data_mut(|d| d.insert_temp(tab_id, tab));

    if tab == 0 {
        section_card(ui, avail_w, |ui| {
            panel_title(ui, "Template Desain");
        let cur_name = workspace
            .active_page()
            .map(|p| p.name.as_str())
            .unwrap_or("");
        for pkg in cached_forma_templates() {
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
            egui::Frame::NONE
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
                .corner_radius(CornerRadius::same(theme::RADIUS_SM))
                .inner_margin(egui::Margin::symmetric(10, 8))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        let (sw, _) = ui.allocate_exact_size(Vec2::splat(26.0), egui::Sense::hover());
                        ui.painter().rect_filled(sw, CornerRadius::same(5), bg);
                        ui.painter().circle_filled(sw.center(), 6.0, acc);
                        ui.vertical(|ui| {
                            ui.spacing_mut().item_spacing.y = 1.0;
                            ui.label(RichText::new(&pkg.root.name).size(12.0).strong().color(theme::FOREGROUND));
                            ui.label(
                                RichText::new(format!("{} • {}×{}", pkg.manifest.category, pw, ph))
                                    .size(10.5)
                                    .color(theme::MUTED_FOREGROUND),
                            );
                        });
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui
                                .add(
                                    egui::Button::new(
                                        RichText::new("Pakai").size(11.0).color(theme::FORMA_INK),
                                    )
                                    .fill(theme::FORMA_SURFACE)
                                    .corner_radius(CornerRadius::same(theme::RADIUS_SM))
                                    .min_size(Vec2::new(50.0, 24.0)),
                                )
                                .clicked()
                            {
                                actions.apply_template = Some(pkg.root.name.clone());
                            }
                        });
                    });
                });
        }
        });
    } else {
        section_card(ui, avail_w, |ui| {
            panel_title(ui, "Palet Warna Siap Pakai");
        let cur_bg = workspace
            .active_page()
            .map(|p| page_spec(p).2.to_ascii_lowercase())
            .unwrap_or_default();
        for pair in COLOR_PALETTES.chunks(2) {
            ui.horizontal(|ui| {
                let card_w = ((avail_w - 40.0) * 0.5).max(80.0);
                for pal in pair {
                    let active = cur_bg == pal.background;
                    let resp = ui.add(
                        egui::Button::new(
                            RichText::new(pal.label).size(11.5).color(Color32::WHITE),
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
                        .min_size(Vec2::new(card_w, 30.0)),
                    );
                    let p_rect = egui::Rect::from_min_size(
                        egui::pos2(resp.rect.min.x + 8.0, resp.rect.center().y - 6.0),
                        Vec2::splat(12.0),
                    );
                    ui.painter()
                        .rect_filled(p_rect, CornerRadius::same(3), parse_hex(pal.background));
                    ui.painter()
                        .circle_filled(p_rect.right_bottom(), 4.5, parse_hex(pal.accent));
                    if resp.clicked() {
                        actions.apply_palette = Some(pal.id);
                    }
                }
            });
        }
        });
    }
}
