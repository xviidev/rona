use crate::components::icons::Icon;
use crate::theme;
use egui::{CornerRadius, RichText, Stroke, Vec2};

pub fn primary_button(ui: &mut egui::Ui, label: &str) -> egui::Response {
    let btn = egui::Button::new(
        RichText::new(label)
            .color(theme::PRIMARY_FOREGROUND)
            .size(13.0)
            .strong(),
    )
    .fill(theme::PRIMARY)
    .stroke(Stroke::new(1.0, theme::PRIMARY_HOVER))
    .corner_radius(CornerRadius::same(theme::RADIUS_MD));
    ui.add(btn)
}

pub fn icon_text_button(
    ui: &mut egui::Ui,
    icon: Icon,
    label: &str,
    primary: bool,
) -> egui::Response {
    let (fill, stroke, text_color) = if primary {
        (
            theme::PRIMARY,
            Stroke::new(1.0, theme::PRIMARY_HOVER),
            theme::PRIMARY_FOREGROUND,
        )
    } else {
        (
            theme::CARD,
            Stroke::new(1.0, theme::BORDER),
            theme::FOREGROUND,
        )
    };

    let btn = egui::Button::image_and_text(
        icon.image(15.0, text_color),
        RichText::new(label).color(text_color).size(12.5),
    )
    .fill(fill)
    .stroke(stroke)
    .corner_radius(CornerRadius::same(theme::RADIUS_MD));

    ui.add(btn)
}

pub fn icon_button(
    ui: &mut egui::Ui,
    icon: Icon,
    active: bool,
    tooltip: &str,
) -> egui::Response {
    let (fill, stroke, tint) = if active {
        (
            theme::ACCENT_ACTIVE,
            Stroke::new(1.0, theme::PRIMARY),
            theme::REEL_INK,
        )
    } else {
        (
            theme::CARD,
            Stroke::new(1.0, theme::BORDER),
            theme::FOREGROUND,
        )
    };

    let btn = egui::Button::image(icon.image(15.0, tint))
        .fill(fill)
        .stroke(stroke)
        .min_size(Vec2::new(32.0, 30.0))
        .corner_radius(CornerRadius::same(theme::RADIUS_MD));

    ui.add(btn).on_hover_text(tooltip)
}
