use crate::components::button::{symbol_button, ButtonSize};
use crate::components::panel::{panel_tab, panel_tabs, panel_title};
use crate::state::{FormaActions, MediaItemUi};
use crate::theme;
use crate::views::forma::panels::section_card;
use egui::{RichText, Stroke, Vec2};
use rona_core::rona::RonaPackage;

pub fn show(
    ui: &mut egui::Ui,
    avail_w: f32,
    media_items: &[MediaItemUi],
    elements: &[RonaPackage],
    actions: &mut FormaActions,
) {
    let tab_id = ui.id().with("forma_assets_tab");
    let mut tab = ui.ctx().data(|d| d.get_temp::<usize>(tab_id).unwrap_or(0));

    panel_tabs(ui, "forma_assets_tabs", |ui| {
        if panel_tab(ui, None, "Gambar", tab == 0) {
            tab = 0;
        }
        if panel_tab(ui, None, "Elemen .rnf", tab == 1) {
            tab = 1;
        }
    });
    ui.ctx().data_mut(|d| d.insert_temp(tab_id, tab));

    if tab == 0 {
        section_card(ui, avail_w, |ui| {
            ui.horizontal(|ui| {
                panel_title(ui, "Gambar Proyek");
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if symbol_button(ui, "+", false, ButtonSize::Small, "Impor gambar").clicked() {
                        actions.import_media = true;
                    }
                });
            });
            let imgs: Vec<&MediaItemUi> = media_items
                .iter()
                .filter(|m| m.kind == rona_core::AssetKind::Image)
                .collect();
            if imgs.is_empty() {
                ui.label(
                    RichText::new("Klik + untuk mengimpor gambar PNG/JPG")
                        .size(11.5)
                        .color(theme::MUTED_FOREGROUND),
                );
            }
            for m in imgs {
                if ui
                    .add(
                        egui::Button::new(RichText::new(&m.title).size(12.0).color(theme::FOREGROUND))
                            .fill(theme::INPUT)
                            .stroke(Stroke::new(1.0, theme::BORDER))
                            .min_size(Vec2::new(avail_w - 28.0, 32.0)),
                    )
                    .clicked()
                {
                    actions.add_image = Some(m.id);
                }
            }
        });
    } else {
        section_card(ui, avail_w, |ui| {
            panel_title(ui, "Elemen Vektor (.rnf)");
            if elements.is_empty() {
                ui.label(
                    RichText::new("Belum ada elemen .rnf di folder ronafiles")
                        .size(11.5)
                        .color(theme::MUTED_FOREGROUND),
                );
            }
            for el in elements {
                if ui
                    .add(
                        egui::Button::new(
                            RichText::new(&el.manifest.name)
                                .size(12.0)
                                .color(theme::FOREGROUND),
                        )
                        .fill(theme::INPUT)
                        .stroke(Stroke::new(1.0, theme::BORDER))
                        .min_size(Vec2::new(avail_w - 28.0, 32.0)),
                    )
                    .clicked()
                {
                    actions.add_element = Some(el.manifest.id);
                }
            }
        });
    }
}
