mod adjust;
mod basic;
mod properties;
mod text;

use crate::components::color_picker::color_picker_field;
use crate::components::icons::Icon;
use crate::components::panel::{panel_content, panel_section, panel_tab, panel_tabs};
use crate::state::{FormaActions, MediaItemUi};
use crate::theme;
use crate::views::forma::panels::content::render_input_control;
use egui::{RichText, Stroke, Vec2};
use rona_core::{InputDef, Rona, RonaBody};
use rona_forma::{page_spec, FormaWorkspace, CANVAS_PRESETS};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum FormaInspectorTab {
    Teks,
    Dasar,
    Adjust,
    Properti,
}

impl FormaInspectorTab {
    fn label(self) -> &'static str {
        match self {
            Self::Teks => "Teks",
            Self::Dasar => "Dasar",
            Self::Adjust => "Sesuaikan",
            Self::Properti => "Properti",
        }
    }

    fn icon(self) -> Icon {
        match self {
            Self::Teks => Icon::Text,
            Self::Dasar => Icon::Basic,
            Self::Adjust => Icon::Palette,
            Self::Properti => Icon::Properties,
        }
    }
}

pub fn panel_title_for_selection(workspace: &FormaWorkspace) -> &'static str {
    let Some(layer) = workspace.selected_layer() else {
        return "Halaman";
    };
    if layer.kind == rona_core::RonaKind::Group || !layer.children.is_empty() {
        return "Grup";
    }
    match &layer.body {
        RonaBody::Text(_) => "Teks",
        RonaBody::Image { .. } => "Gambar",
        RonaBody::Rect { .. }
        | RonaBody::Circle { .. }
        | RonaBody::Ellipse { .. }
        | RonaBody::Polygon { .. } => "Bentuk",
        RonaBody::Path { .. } => "Path",
        RonaBody::ComponentRef { .. } => "Elemen",
        _ => "Objek",
    }
}

fn tabs_for_layer(layer: &Rona) -> &'static [FormaInspectorTab] {
    match &layer.body {
        RonaBody::Text(_) => &[
            FormaInspectorTab::Teks,
            FormaInspectorTab::Dasar,
            FormaInspectorTab::Properti,
        ],
        RonaBody::Image { .. }
        | RonaBody::ComponentRef { .. }
        | RonaBody::Rect { .. }
        | RonaBody::Circle { .. }
        | RonaBody::Ellipse { .. }
        | RonaBody::Polygon { .. }
        | RonaBody::Path { .. } => &[
            FormaInspectorTab::Dasar,
            FormaInspectorTab::Adjust,
            FormaInspectorTab::Properti,
        ],
        _ => &[FormaInspectorTab::Dasar, FormaInspectorTab::Properti],
    }
}

pub fn show(
    ui: &mut egui::Ui,
    workspace: &FormaWorkspace,
    media_items: &[MediaItemUi],
    actions: &mut FormaActions,
) {
    let Some(layer) = workspace.selected_layer() else {
        show_page_inspector(ui, workspace, media_items, actions);
        return;
    };

    let tabs = tabs_for_layer(layer);
    let tab_state_id = ui.scope_id().with(("forma_inspector_tab", layer.id));
    let mut active_tab = ui
        .ctx()
        .data(|d| d.get_temp::<FormaInspectorTab>(tab_state_id))
        .unwrap_or(tabs[0]);
    if !tabs.contains(&active_tab) {
        active_tab = tabs[0];
    }

    panel_tabs(ui, ("forma_inspector_tabs", layer.id), |ui| {
        for &tab in tabs {
            if panel_tab(ui, Some(tab.icon()), tab.label(), active_tab == tab) {
                active_tab = tab;
            }
        }
    });
    ui.ctx()
        .data_mut(|d| d.insert_temp(tab_state_id, active_tab));

    panel_content(
        ui,
        ("forma_inspector_scroll", layer.id, active_tab as u8),
        |ui, avail_w| match active_tab {
            FormaInspectorTab::Teks => text::show(ui, avail_w, layer, workspace, actions),
            FormaInspectorTab::Dasar => basic::show(ui, avail_w, layer, workspace, actions),
            FormaInspectorTab::Adjust => adjust::show(ui, avail_w, layer, actions),
            FormaInspectorTab::Properti => properties::show(ui, avail_w, layer, actions),
        },
    );
}

fn show_page_inspector(
    ui: &mut egui::Ui,
    workspace: &FormaWorkspace,
    media_items: &[MediaItemUi],
    actions: &mut FormaActions,
) {
    let Some(page) = workspace.active_page() else {
        return;
    };
    let (pw, ph, bg_hex) = page_spec(page);

    panel_content(ui, ("forma_page_inspector_scroll", page.id), |ui, avail_w| {
        panel_section(
            ui,
            (page.id, "sec_page_general"),
            "Halaman Aktif",
            true,
            |_| {},
            |ui| {
                ui.label(
                    RichText::new("Nama Halaman")
                        .size(11.0)
                        .color(theme::MUTED_FOREGROUND),
                );
                let mut page_name = page.name.clone();
                if ui
                    .add(
                        egui::TextEdit::singleline(&mut page_name)
                            .id_salt(("forma_page_name", page.id))
                            .desired_width(avail_w),
                    )
                    .changed()
                {
                    actions.set_page_name = Some(page_name);
                }

                if let Some(picked_bg) =
                    color_picker_field(ui, ("forma_insp_page_bg", page.id), "Warna Latar", bg_hex)
                {
                    actions.set_page_spec = Some((pw, ph, picked_bg));
                }
            },
        );

        panel_section(
            ui,
            (page.id, "sec_page_presets"),
            "Ukuran Kanvas",
            true,
            |_| {},
            |ui| {
                for &(label, w, h) in CANVAS_PRESETS {
                    let active = w == pw && h == ph;
                    if ui
                        .add(
                            egui::Button::new(RichText::new(label).size(11.5).color(if active {
                                theme::FORMA_INK
                            } else {
                                theme::FOREGROUND
                            }))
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
                            .min_size(Vec2::new(avail_w, 28.0)),
                        )
                        .clicked()
                    {
                        actions.set_page_spec = Some((w, h, bg_hex.to_string()));
                    }
                }
            },
        );

        // Data Template (InputDef) jika halaman/proyek memilikinya
        let mut all_inputs: Vec<&InputDef> = Vec::new();
        for inp in &page.inputs {
            if !all_inputs.iter().any(|existing| existing.key == inp.key) {
                all_inputs.push(inp);
            }
        }
        for inp in &workspace.root.inputs {
            if !all_inputs.iter().any(|existing| existing.key == inp.key) {
                all_inputs.push(inp);
            }
        }

        if !all_inputs.is_empty() {
            let eff_inputs = workspace.effective_inputs();
            panel_section(
                ui,
                (page.id, "sec_page_inputs"),
                "Data Template",
                true,
                |_| {},
                |ui| {
                    for inp in &all_inputs {
                        let cur_val = eff_inputs.get(&inp.key).unwrap_or(&inp.default_value);
                        render_input_control(
                            ui,
                            avail_w + 28.0,
                            workspace,
                            media_items,
                            inp,
                            cur_val,
                            actions,
                        );
                    }
                },
            );
        }
    });
}
