use crate::components::icons::Icon;
use crate::theme;
use egui::{Color32, CornerRadius, RichText, Stroke, Vec2};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ButtonSize {
    Small,
    #[default]
    Medium,
    Large,
}

pub type IconButtonSize = ButtonSize;

impl ButtonSize {
    pub fn square_dimensions(self) -> (f32, f32) {
        match self {
            Self::Small => (24.0, 13.0),
            Self::Medium => (30.0, 15.0),
            Self::Large => (36.0, 18.0),
        }
    }

    pub fn text_metrics(self) -> (f32, f32, f32, Vec2) {
        match self {
            Self::Small => (24.0, 13.0, 11.5, Vec2::new(8.0, 4.0)),
            Self::Medium => (30.0, 15.0, 12.5, Vec2::new(12.0, 6.0)),
            Self::Large => (36.0, 17.0, 13.5, Vec2::new(16.0, 8.0)),
        }
    }
}

fn apply_clean_visuals(
    ui: &mut egui::Ui,
    inactive_bg: Color32,
    hover_bg: Color32,
    active_bg: Color32,
) {
    let widgets = &mut ui.visuals_mut().widgets;
    widgets.inactive.bg_fill = inactive_bg;
    widgets.inactive.weak_bg_fill = inactive_bg;
    widgets.inactive.bg_stroke = Stroke::NONE;

    widgets.hovered.bg_fill = hover_bg;
    widgets.hovered.weak_bg_fill = hover_bg;
    widgets.hovered.bg_stroke = Stroke::NONE;

    widgets.active.bg_fill = active_bg;
    widgets.active.weak_bg_fill = active_bg;
    widgets.active.bg_stroke = Stroke::NONE;
}

pub fn primary_button(ui: &mut egui::Ui, label: &str, size: ButtonSize) -> egui::Response {
    let (height, _, font_size, padding) = size.text_metrics();
    ui.scope(|ui| {
        ui.spacing_mut().button_padding = padding;
        apply_clean_visuals(
            ui,
            theme::PRIMARY,
            theme::PRIMARY_HOVER,
            theme::PRIMARY_HOVER,
        );
        let btn = egui::Button::new(
            RichText::new(label)
                .color(theme::PRIMARY_FOREGROUND)
                .size(font_size)
                .strong(),
        )
        .min_size(Vec2::new(0.0, height))
        .corner_radius(CornerRadius::same(theme::RADIUS_MD));
        ui.add(btn)
    })
    .inner
}


pub fn secondary_button(ui: &mut egui::Ui, label: &str, size: ButtonSize) -> egui::Response {
    let (height, _, font_size, padding) = size.text_metrics();
    ui.scope(|ui| {
        ui.spacing_mut().button_padding = padding;
        let w = &mut ui.visuals_mut().widgets;
        w.inactive.bg_fill = theme::CARD;
        w.inactive.weak_bg_fill = theme::CARD;
        w.inactive.bg_stroke = Stroke::new(1.0, theme::BORDER);
        w.hovered.bg_fill = theme::CARD_HOVER;
        w.hovered.weak_bg_fill = theme::CARD_HOVER;
        w.hovered.bg_stroke = Stroke::new(1.0, theme::BORDER);
        w.active.bg_fill = theme::ACCENT_ACTIVE;
        w.active.weak_bg_fill = theme::ACCENT_ACTIVE;
        w.active.bg_stroke = Stroke::new(1.0, theme::BORDER);
        let btn = egui::Button::new(
            RichText::new(label)
                .color(theme::FOREGROUND)
                .size(font_size),
        )
        .min_size(Vec2::new(0.0, height))
        .corner_radius(CornerRadius::same(theme::RADIUS_MD));
        ui.add(btn)
    })
    .inner
}

pub fn danger_button(ui: &mut egui::Ui, label: &str, size: ButtonSize) -> egui::Response {
    let (height, _, font_size, padding) = size.text_metrics();
    let bg = Color32::from_rgb(86, 30, 35);
    let hover = Color32::from_rgb(116, 38, 45);
    let fg = Color32::from_rgb(255, 220, 224);
    let border = Color32::from_rgb(148, 52, 60);
    ui.scope(|ui| {
        ui.spacing_mut().button_padding = padding;
        let w = &mut ui.visuals_mut().widgets;
        w.inactive.bg_fill = bg;
        w.inactive.weak_bg_fill = bg;
        w.inactive.bg_stroke = Stroke::new(1.0, border);
        w.hovered.bg_fill = hover;
        w.hovered.weak_bg_fill = hover;
        w.hovered.bg_stroke = Stroke::new(1.0, border);
        w.active.bg_fill = hover;
        w.active.weak_bg_fill = hover;
        w.active.bg_stroke = Stroke::new(1.0, border);
        let btn = egui::Button::new(
            RichText::new(label)
                .color(fg)
                .size(font_size)
                .strong(),
        )
        .min_size(Vec2::new(0.0, height))
        .corner_radius(CornerRadius::same(theme::RADIUS_MD));
        ui.add(btn)
    })
    .inner
}

pub fn danger_icon_text_button(
    ui: &mut egui::Ui,
    icon: Icon,
    label: &str,
    size: ButtonSize,
) -> egui::Response {
    let (height, icon_size, font_size, padding) = size.text_metrics();
    let bg = Color32::from_rgb(86, 30, 35);
    let hover = Color32::from_rgb(116, 38, 45);
    let fg = Color32::from_rgb(255, 220, 224);
    let border = Color32::from_rgb(148, 52, 60);
    ui.scope(|ui| {
        ui.spacing_mut().button_padding = padding;
        let w = &mut ui.visuals_mut().widgets;
        w.inactive.bg_fill = bg;
        w.inactive.weak_bg_fill = bg;
        w.inactive.bg_stroke = Stroke::new(1.0, border);
        w.hovered.bg_fill = hover;
        w.hovered.weak_bg_fill = hover;
        w.hovered.bg_stroke = Stroke::new(1.0, border);
        w.active.bg_fill = hover;
        w.active.weak_bg_fill = hover;
        w.active.bg_stroke = Stroke::new(1.0, border);
        let btn = egui::Button::image_and_text(
            icon.image(icon_size, fg),
            RichText::new(label)
                .color(fg)
                .size(font_size)
                .strong(),
        )
        .min_size(Vec2::new(0.0, height))
        .corner_radius(CornerRadius::same(theme::RADIUS_MD));
        ui.add(btn)
    })
    .inner
}

pub fn icon_text_button(
    ui: &mut egui::Ui,
    icon: Icon,
    label: &str,
    primary: bool,
    size: ButtonSize,
) -> egui::Response {
    let (height, icon_size, font_size, padding) = size.text_metrics();
    let (inactive_bg, hover_bg, active_bg, text_color) = if primary {
        (
            theme::PRIMARY,
            theme::PRIMARY_HOVER,
            theme::PRIMARY_HOVER,
            theme::PRIMARY_FOREGROUND,
        )
    } else {
        (
            theme::CARD,
            theme::CARD_HOVER,
            theme::ACCENT_ACTIVE,
            theme::FOREGROUND,
        )
    };

    ui.scope(|ui| {
        ui.spacing_mut().button_padding = padding;
        apply_clean_visuals(ui, inactive_bg, hover_bg, active_bg);
        let btn = egui::Button::image_and_text(
            icon.image(icon_size, text_color),
            RichText::new(label).color(text_color).size(font_size),
        )
        .min_size(Vec2::new(0.0, height))
        .corner_radius(CornerRadius::same(theme::RADIUS_MD));

        ui.add(btn)
    })
    .inner
}

fn render_icon_button_frame(
    ui: &mut egui::Ui,
    active: bool,
    size: ButtonSize,
    default_bg: Color32,
) -> (egui::Rect, egui::Response, Color32, f32) {
    let (box_size, icon_size) = size.square_dimensions();
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(box_size), egui::Sense::click());
    let enabled = ui.is_enabled();

    let mut tint = if active {
        theme::REEL_INK
    } else {
        theme::FOREGROUND
    };
    if !enabled {
        tint = tint.gamma_multiply(0.4);
    }

    let bg = if active {
        theme::ACCENT_ACTIVE
    } else if enabled && resp.is_pointer_button_down_on() {
        theme::ACCENT_ACTIVE
    } else if enabled && resp.hovered() {
        theme::CARD_HOVER
    } else {
        default_bg
    };

    if bg != Color32::TRANSPARENT {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(theme::RADIUS_MD), bg);
    }

    (rect, resp, tint, icon_size)
}

fn render_icon_button(
    ui: &mut egui::Ui,
    icon: Icon,
    active: bool,
    size: ButtonSize,
    default_bg: Color32,
    tooltip: &str,
) -> egui::Response {
    let (rect, resp, tint, icon_size) = render_icon_button_frame(ui, active, size, default_bg);
    let icon_rect = egui::Rect::from_center_size(rect.center(), Vec2::splat(icon_size));
    icon.image(icon_size, tint).paint_at(ui, icon_rect);
    resp.on_hover_text(tooltip)
}

#[allow(dead_code)]
pub fn custom_icon_button(
    ui: &mut egui::Ui,
    active: bool,
    size: ButtonSize,
    tooltip: &str,
    paint_icon: impl FnOnce(&egui::Painter, egui::Pos2, Color32),
) -> egui::Response {
    let (rect, resp, tint, _) = render_icon_button_frame(ui, active, size, Color32::TRANSPARENT);
    paint_icon(ui.painter(), rect.center(), tint);
    resp.on_hover_text(tooltip)
}

pub fn icon_button(
    ui: &mut egui::Ui,
    icon: Icon,
    active: bool,
    size: ButtonSize,
    tooltip: &str,
) -> egui::Response {
    render_icon_button(ui, icon, active, size, Color32::TRANSPARENT, tooltip)
}

pub fn icon_button_bg(
    ui: &mut egui::Ui,
    icon: Icon,
    active: bool,
    size: ButtonSize,
    bg: Color32,
    tooltip: &str,
) -> egui::Response {
    render_icon_button(ui, icon, active, size, bg, tooltip)
}

pub fn symbol_button(
    ui: &mut egui::Ui,
    symbol: &str,
    active: bool,
    size: ButtonSize,
    tooltip: &str,
) -> egui::Response {
    let (box_size, icon_size) = size.square_dimensions();
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(box_size), egui::Sense::click());
    let enabled = ui.is_enabled();

    let mut text_color = if active {
        theme::REEL_INK
    } else {
        theme::FOREGROUND
    };
    if !enabled {
        text_color = text_color.gamma_multiply(0.4);
    }

    let bg = if active {
        theme::ACCENT_ACTIVE
    } else if enabled && resp.is_pointer_button_down_on() {
        theme::ACCENT_ACTIVE
    } else if enabled && resp.hovered() {
        theme::CARD_HOVER
    } else {
        Color32::TRANSPARENT
    };

    if bg != Color32::TRANSPARENT {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(theme::RADIUS_MD), bg);
    }

    ui.painter().text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        symbol,
        egui::FontId::proportional(icon_size),
        text_color,
    );

    resp.on_hover_text(tooltip)
}

/// Tombol lebar penuh (opsional ikon) untuk aksi utama atau daftar di dalam panel.
pub fn full_width_button(
    ui: &mut egui::Ui,
    icon: Option<Icon>,
    label: &str,
    primary: bool,
    width: f32,
    height: f32,
) -> egui::Response {
    let (fill, hover_fill, stroke_col, text_col) = if primary {
        (
            theme::PRIMARY,
            theme::PRIMARY_HOVER,
            theme::PRIMARY_HOVER,
            theme::PRIMARY_FOREGROUND,
        )
    } else {
        (
            theme::INPUT,
            theme::CARD_HOVER,
            theme::BORDER,
            theme::FOREGROUND,
        )
    };

    ui.scope(|ui| {
        apply_clean_visuals(ui, fill, hover_fill, hover_fill);
        let text = if primary {
            RichText::new(label).color(text_col).size(12.5).strong()
        } else {
            RichText::new(label).color(text_col).size(12.0)
        };
        let btn = if let Some(ic) = icon {
            egui::Button::image_and_text(ic.image(14.0, text_col), text)
        } else {
            egui::Button::new(text)
        }
        .fill(fill)
        .stroke(Stroke::new(1.0, stroke_col))
        .min_size(Vec2::new(width, height))
        .corner_radius(CornerRadius::same(theme::RADIUS_MD));
        ui.add(btn)
    })
    .inner
}

/// Tombol pil toggle selebar kolom (mis. Bold/Italic, Perataan, FPS, atau tab opsi).
#[allow(dead_code)]
pub fn pill_toggle(ui: &mut egui::Ui, label: &str, active: bool) -> bool {
    let btn = egui::Button::new(
        RichText::new(label)
            .size(11.0)
            .color(if active {
                theme::PRIMARY_FOREGROUND
            } else {
                theme::FOREGROUND
            }),
    )
    .fill(if active {
        theme::PRIMARY
    } else {
        theme::INPUT
    })
    .stroke(Stroke::new(
        1.0,
        if active {
            theme::PRIMARY_HOVER
        } else {
            theme::BORDER
        },
    ))
    .corner_radius(CornerRadius::same(theme::RADIUS_SM));
    ui.add_sized(Vec2::new(ui.available_width(), 26.0), btn)
        .clicked()
}

/// Tombol aksi kompak / subtle (mis. Reset, Pakai, Hapus kecil) yang seragam di header section.
pub fn subtle_button(ui: &mut egui::Ui, label: &str) -> bool {
    let font = egui::FontId::proportional(10.5);
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_string(), font.clone(), theme::MUTED_FOREGROUND);
    let desired = Vec2::new((galley.size().x + 14.0).max(40.0), 20.0);
    let (rect, resp) = ui.allocate_exact_size(desired, egui::Sense::click());
    let hov_t = ui.ctx().animate_bool_with_time(
        ui.scope_id().with(("subtle_btn", label)),
        resp.hovered(),
        0.10,
    );
    let bg = theme::lerp_color(theme::INPUT, theme::CONTROL_BG, hov_t);
    let fg = theme::lerp_color(theme::MUTED_FOREGROUND, theme::FOREGROUND, hov_t);
    ui.painter().rect(
        rect,
        CornerRadius::same(theme::RADIUS_SM),
        bg,
        Stroke::new(1.0, theme::BORDER),
        egui::StrokeKind::Inside,
    );
    ui.painter().text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        label,
        font,
        fg,
    );
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    resp.clicked()
}
