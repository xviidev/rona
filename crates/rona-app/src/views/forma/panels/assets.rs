use crate::components::button::{full_width_button, symbol_button, ButtonSize};
use crate::components::card::media_list_card;
use crate::components::icons::Icon;
use crate::components::panel::{panel_tab, panel_tabs, panel_title, section_card};
use crate::state::{FormaActions, MediaItemUi};
use crate::theme;
use egui::RichText;
use rona_core::{RonaPackage, RonaTarget};

pub fn show(
    ui: &mut egui::Ui,
    avail_w: f32,
    media_items: &[MediaItemUi],
    elements: &[RonaPackage],
    actions: &mut FormaActions,
) {
    let tab_id = ui.scope_id().with("forma_assets_tab");
    let mut tab = ui.ctx().data(|d| d.get_temp::<usize>(tab_id).unwrap_or(0));

    panel_tabs(ui, "forma_assets_tabs", |ui| {
        if panel_tab(ui, None, "Gambar", tab == 0) {
            tab = 0;
        }
        if panel_tab(ui, None, "Elemen .rona", tab == 1) {
            tab = 1;
        }
    });
    ui.ctx().data_mut(|d| d.insert_temp(tab_id, tab));

    let btn_w = avail_w - 28.0;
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
                let res = media_list_card(
                    ui,
                    m.id,
                    btn_w,
                    false,
                    m.thumbnail.as_ref(),
                    Icon::Scan,
                    &m.title,
                    &m.meta,
                    "Tambahkan ke halaman",
                    None,
                    m.loading_bg,
                );
                if res.clicked || res.add_clicked {
                    actions.add_image = Some(m.id);
                }
            }
        });
    } else {
        section_card(ui, avail_w, |ui| {
            panel_title(ui, "Elemen Vektor (.rona)");
            let forma_elements: Vec<&RonaPackage> = elements
                .iter()
                .filter(|el| el.manifest.supports_target(RonaTarget::Forma))
                .collect();
            if forma_elements.is_empty() {
                ui.label(
                    RichText::new("Belum ada elemen .rona untuk Forma di folder ronafiles")
                        .size(11.5)
                        .color(theme::MUTED_FOREGROUND),
                );
            }
            for el in forma_elements {
                if full_width_button(ui, None, &el.manifest.name, false, btn_w, 32.0).clicked() {
                    actions.add_element = Some(el.manifest.id);
                }
            }
        });
    }
}
