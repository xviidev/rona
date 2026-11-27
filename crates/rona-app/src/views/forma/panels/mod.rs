pub mod assets;
pub mod content;
pub mod layers;
pub mod projects;
pub mod shapes;
pub mod templates;
pub mod text;

use crate::components::panel::panel_content;
use crate::state::{FormaActions, FormaSection, FormaUiState, MediaItemUi};
use crate::theme;
use egui::{Color32, CornerRadius, Margin, RichText, Stroke};
use rona_core::rona::RonaPackage;
use rona_forma::FormaWorkspace;

pub fn show(
    ui: &mut egui::Ui,
    ui_state: &mut FormaUiState,
    workspace: &FormaWorkspace,
    media_items: &[MediaItemUi],
    elements: &[RonaPackage],
    actions: &mut FormaActions,
) {
    panel_content(ui, "forma_panel_scroll", |ui, avail_w| {
        match ui_state.active_section {
            FormaSection::Templates => templates::show(ui, avail_w, workspace, actions),
            FormaSection::Content => content::show(ui, avail_w, workspace, actions),
            FormaSection::Assets => assets::show(ui, avail_w, media_items, elements, actions),
            FormaSection::Text => text::show(ui, avail_w, workspace, actions),
            FormaSection::Shapes => shapes::show(ui, avail_w, workspace, actions),
            FormaSection::Layers => layers::show(ui, avail_w, workspace, actions),
            FormaSection::Projects => projects::show(ui, avail_w, workspace, actions),
        }
    });
}

pub fn section_card(ui: &mut egui::Ui, width: f32, add_contents: impl FnOnce(&mut egui::Ui)) {
    egui::Frame::NONE
        .fill(theme::CARD)
        .stroke(Stroke::new(1.0, theme::BORDER))
        .corner_radius(CornerRadius::same(theme::RADIUS_MD))
        .inner_margin(Margin::same(12))
        .show(ui, |ui| {
            ui.set_width((width - 24.0).max(140.0));
            ui.spacing_mut().item_spacing.y = 8.0;
            add_contents(ui);
        });
}

pub fn labeled_slider(
    ui: &mut egui::Ui,
    label: &str,
    value: &mut f32,
    range: std::ops::RangeInclusive<f32>,
    suffix: &str,
) -> bool {
    let mut changed = false;
    ui.horizontal(|ui| {
        ui.label(
            RichText::new(label)
                .size(11.5)
                .color(theme::MUTED_FOREGROUND),
        );
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.label(
                RichText::new(format!("{:.0}{}", *value, suffix))
                    .monospace()
                    .size(11.0)
                    .color(theme::FOREGROUND),
            );
        });
    });
    if ui
        .add(egui::Slider::new(value, range).show_value(false))
        .changed()
    {
        changed = true;
    }
    changed
}

pub fn parse_hex(hex: &str) -> Color32 {
    let s = hex.trim().trim_start_matches('#');
    if s.len() >= 6 {
        let r = u8::from_str_radix(&s[0..2], 16).unwrap_or(255);
        let g = u8::from_str_radix(&s[2..4], 16).unwrap_or(255);
        let b = u8::from_str_radix(&s[4..6], 16).unwrap_or(255);
        Color32::from_rgb(r, g, b)
    } else {
        Color32::WHITE
    }
}
