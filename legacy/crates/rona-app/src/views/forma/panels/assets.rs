use crate::components::button::{full_width_button, icon_button_bg, ButtonSize};
use crate::components::card::{element_preview_texture, media_list_card};
use crate::components::icons::Icon;
use crate::components::panel::{
    empty_state, panel_content, panel_header, panel_tab, panel_tabs, search_input,
};
use crate::state::{FormaActions, MediaItemUi};
use crate::theme;
use crate::views::forma::panels::{brand::is_brand_package, shapes};
use egui::RichText;
use rona_core::{RonaPackage, RonaTarget};

pub fn show(
    ui: &mut egui::Ui,
    media_items: &[MediaItemUi],
    elements: &[RonaPackage],
    actions: &mut FormaActions,
) {
    let tab_id = ui.scope_id().with("forma_assets_tab");
    let mut tab = ui.ctx().data(|d| d.get_temp::<usize>(tab_id).unwrap_or(0));
    if tab > 1 {
        tab = 1;
    }

    panel_tabs(ui, "forma_assets_tabs", |ui| {
        if panel_tab(ui, Some(Icon::Media), "Media", tab == 0) {
            tab = 0;
        }
        if panel_tab(ui, Some(Icon::Element), "Elemen", tab == 1) {
            tab = 1;
        }
    });
    ui.ctx().data_mut(|d| d.insert_temp(tab_id, tab));

    match tab {
        0 => {
            panel_header(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    let (btn_h, _) = ButtonSize::Medium.square_dimensions();
                    let main_w = (ui.available_width() - btn_h - 6.0).max(100.0);
                    if full_width_button(
                        ui,
                        Some(Icon::Import),
                        "Impor Gambar",
                        true,
                        main_w,
                        btn_h,
                    )
                    .clicked()
                    {
                        actions.import_media = true;
                    }
                    if icon_button_bg(
                        ui,
                        Icon::Paste,
                        false,
                        ButtonSize::Medium,
                        theme::CONTROL_BG,
                        "Tempel gambar atau SVG dari clipboard",
                    )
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
                    empty_state(ui, avail_w, "Belum Ada Gambar", None);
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
                        Icon::Image,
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
        }
        _ => {
            let search_id = ui.scope_id().with("forma_assets_el_search");
            let mut query = ui
                .ctx()
                .data(|d| d.get_temp::<String>(search_id))
                .unwrap_or_default();

            panel_header(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 8.0;
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    let (btn_h, _) = ButtonSize::Medium.square_dimensions();
                    let main_w = (ui.available_width() - btn_h - 6.0).max(100.0);
                    if full_width_button(ui, Some(Icon::Import), "Impor SVG", true, main_w, btn_h)
                        .on_hover_text("Impor file .svg menjadi shape asli dalam grup")
                        .clicked()
                    {
                        actions.import_vector_file = true;
                    }
                    if icon_button_bg(
                        ui,
                        Icon::Paste,
                        false,
                        ButtonSize::Medium,
                        theme::CONTROL_BG,
                        "Tempel SVG dari clipboard menjadi shape dalam grup",
                    )
                    .clicked()
                    {
                        actions.paste_vector_clipboard = true;
                    }
                });
                search_input(ui, &mut query, "Cari bentuk atau elemen...");
            });
            ui.ctx().data_mut(|d| d.insert_temp(search_id, query.clone()));

            let q = query.trim().to_ascii_lowercase();
            panel_content(ui, "forma_assets_el_scroll", |ui, avail_w| {
                let forma_elements: Vec<&RonaPackage> = elements
                    .iter()
                    .filter(|el| {
                        el.manifest.supports_target(&RonaTarget::from_static("forma"))
                            && !is_brand_package(el)
                            && (q.is_empty()
                                || el.manifest.name.to_ascii_lowercase().contains(&q)
                                || el.manifest.category.to_ascii_lowercase().contains(&q)
                                || el
                                    .manifest
                                    .tags
                                    .iter()
                                    .any(|t| t.to_ascii_lowercase().contains(&q)))
                    })
                    .collect();

                let has_shapes = shapes::show_grid(ui, avail_w, &q, actions);

                if !forma_elements.is_empty() {
                    if has_shapes {
                        ui.add_space(12.0);
                    }
                    ui.label(
                        RichText::new("Elemen")
                            .size(11.0)
                            .strong()
                            .color(theme::MUTED_FOREGROUND),
                    );
                    ui.add_space(6.0);
                    ui.spacing_mut().item_spacing.y = 6.0;
                    for el in forma_elements {
                        let m = &el.manifest;
                        let thumb = element_preview_texture(ui.ctx(), el);
                        let res = media_list_card(
                            ui,
                            ("forma_el", m.id),
                            avail_w,
                            false,
                            thumb.as_ref(),
                            Icon::Element,
                            &m.name,
                            &m.category,
                            "Tambahkan ke halaman",
                            None,
                            false,
                        );
                        if res.clicked || res.add_clicked {
                            actions.add_element = Some(m.id);
                        }
                    }
                } else if !has_shapes {
                    empty_state(ui, avail_w, "Tidak Ditemukan", None);
                }
            });
        }
    }
}
