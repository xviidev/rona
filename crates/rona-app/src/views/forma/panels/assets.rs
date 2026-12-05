use crate::components::button::full_width_button;
use crate::components::card::{list_row_card, media_list_card};
use crate::components::icons::Icon;
use crate::components::panel::{empty_state, panel_content, panel_header, panel_tab, panel_tabs};
use crate::state::{FormaActions, MediaItemUi};
use crate::theme;
use rona_core::{RonaPackage, RonaTarget};

pub fn show(
    ui: &mut egui::Ui,
    media_items: &[MediaItemUi],
    elements: &[RonaPackage],
    actions: &mut FormaActions,
) {
    let tab_id = ui.scope_id().with("forma_assets_tab");
    let mut tab = ui.ctx().data(|d| d.get_temp::<usize>(tab_id).unwrap_or(0));

    panel_tabs(ui, "forma_assets_tabs", |ui| {
        if panel_tab(ui, Some(Icon::Scan), "Gambar", tab == 0) {
            tab = 0;
        }
        if panel_tab(ui, Some(Icon::Sparkles), "Elemen .rona", tab == 1) {
            tab = 1;
        }
    });
    ui.ctx().data_mut(|d| d.insert_temp(tab_id, tab));

    if tab == 0 {
        panel_header(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                let paste_w = 34.0;
                let main_w = (ui.available_width() - paste_w - 6.0).max(80.0);
                if full_width_button(ui, Some(Icon::Upload), "Impor Gambar", true, main_w, 32.0)
                    .clicked()
                {
                    actions.import_media = true;
                }
                if full_width_button(ui, Some(Icon::Copy), "", false, paste_w, 32.0)
                    .on_hover_text("Tempel gambar atau SVG dari clipboard")
                    .clicked()
                {
                    actions.paste_media = true;
                }
            });
        });

        panel_content(ui, "forma_assets_imgs_scroll", |ui, avail_w| {
            let imgs: Vec<&MediaItemUi> = media_items
                .iter()
                .filter(|m| m.kind == rona_core::AssetKind::Image)
                .collect();
            if imgs.is_empty() {
                empty_state(
                    ui,
                    avail_w,
                    "Belum Ada Gambar",
                    Some("Klik Impor Gambar di atas untuk menambahkan PNG atau JPG ke proyek."),
                );
                return;
            }
            ui.spacing_mut().item_spacing.y = 6.0;
            for m in imgs {
                let res = media_list_card(
                    ui,
                    m.id,
                    avail_w,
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
        panel_content(ui, "forma_assets_el_scroll", |ui, avail_w| {
            let forma_elements: Vec<&RonaPackage> = elements
                .iter()
                .filter(|el| el.manifest.supports_target(RonaTarget::Forma))
                .collect();
            if forma_elements.is_empty() {
                empty_state(
                    ui,
                    avail_w,
                    "Belum Ada Elemen",
                    Some("Belum ada file .rona untuk Forma di folder elemen."),
                );
                return;
            }
            ui.spacing_mut().item_spacing.y = 6.0;
            let row_w = (avail_w - 4.0).max(160.0);
            for el in forma_elements {
                let m = &el.manifest;
                let meta = format!("{} · .rona", m.category);
                if list_row_card(
                    ui,
                    row_w,
                    58.0,
                    Icon::Sparkles,
                    theme::FORMA_INK,
                    theme::FORMA_SURFACE,
                    &m.name,
                    &meta,
                    Some(Icon::Plus),
                    Some(&m.description),
                ) {
                    actions.add_element = Some(m.id);
                }
            }
        });
    }
}
