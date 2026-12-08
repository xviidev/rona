use crate::components::button::full_width_button;
use crate::components::card::list_row_card;
use crate::components::icons::Icon;
use crate::components::panel::{empty_state, panel_content, panel_header, panel_tab, panel_tabs};
use crate::state::{ReelActions, ReelUiState};
use crate::theme;
use crate::views::forma::panels::brand::is_brand_package;
use crate::views::reel::panels::{clip, media};
use rona_core::{RonaPackage, RonaTarget};
use rona_reel::ReelWorkspace;

pub fn show(
    ui: &mut egui::Ui,
    ui_state: &mut ReelUiState,
    _workspace: &ReelWorkspace,
    actions: &mut ReelActions,
) {
    let tab_id = ui.scope_id().with("reel_assets_tab");
    let mut tab = ui.ctx().data(|d| d.get_temp::<usize>(tab_id).unwrap_or(0));

    panel_tabs(ui, "reel_assets_tabs", |ui| {
        if panel_tab(ui, Some(Icon::Film), "Media", tab == 0) {
            tab = 0;
        }
        if panel_tab(ui, Some(Icon::Assets), "Elemen", tab == 1) {
            tab = 1;
        }
        if panel_tab(ui, Some(Icon::Effect), "Efek", tab == 2) {
            tab = 2;
        }
    });
    ui.ctx().data_mut(|d| d.insert_temp(tab_id, tab));

    match tab {
        0 => media::show(ui, ui_state, actions),
        1 => {
            let search_id = ui.scope_id().with("reel_assets_el_search");
            let mut query = ui
                .ctx()
                .data(|d| d.get_temp::<String>(search_id))
                .unwrap_or_default();

            panel_header(ui, |ui| {
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 6.0;
                    let w = ui.available_width();
                    if full_width_button(ui, Some(Icon::Export), "Impor .rona", true, w, 30.0)
                        .clicked()
                    {
                        actions.import_element_rnef = true;
                    }
                    ui.add(
                        egui::TextEdit::singleline(&mut query)
                            .desired_width(w)
                            .hint_text("Cari nama atau tag elemen..."),
                    );
                });
            });
            ui.ctx().data_mut(|d| d.insert_temp(search_id, query.clone()));

            let q = query.trim().to_ascii_lowercase();
            panel_content(ui, "reel_assets_el_scroll", |ui, avail_w| {
                let items: Vec<&RonaPackage> = ui_state
                    .elements
                    .iter()
                    .filter(|el| {
                        el.manifest.supports_target(RonaTarget::Reel)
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

                if items.is_empty() {
                    empty_state(
                        ui,
                        avail_w,
                        "Belum Ada Elemen Non-Brand",
                        Some("Elemen .rona untuk Reel (selain yang bertag 'brand') akan tampil di sini."),
                    );
                    return;
                }

                ui.spacing_mut().item_spacing.y = 6.0;
                let row_w = (avail_w - 4.0).max(160.0);
                for el in items {
                    let m = &el.manifest;
                    let meta = format!("{} · .rona", m.category);
                    if list_row_card(
                        ui,
                        row_w,
                        56.0,
                        Icon::Assets,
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
            });
        }
        _ => clip::show_effects_dock(ui, actions),
    }
}
