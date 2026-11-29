use crate::components::icons::Icon;
use crate::theme;
use egui::{CornerRadius, Margin, Vec2};

/// Helper seragam untuk toggle buka/tutup panel dari tombol dock.
pub fn toggle_dock_section<T: PartialEq + Copy>(open: &mut bool, active: &mut T, target: T) {
    if *open && *active == target {
        *open = false;
    } else {
        *active = target;
        *open = true;
    }
}

/// Komponen tombol dock vertikal (58x52px, ikon 18px + label 10px).
pub fn dock_button(ui: &mut egui::Ui, icon: Icon, label: &str, is_active: bool) -> bool {
    let size = Vec2::new(58.0, 52.0);
    let (rect, resp) = ui.allocate_exact_size(size, egui::Sense::click());

    let hover_t = ui.ctx().animate_bool(resp.id, resp.hovered());
    let bg = if is_active {
        theme::PRIMARY
    } else {
        theme::lerp_color(egui::Color32::TRANSPARENT, theme::CARD_HOVER, hover_t)
    };

    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, CornerRadius::same(theme::RADIUS_MD), bg);

    let fg = if is_active {
        theme::PRIMARY_FOREGROUND
    } else {
        theme::MUTED_FOREGROUND
    };

    let icon_center = egui::pos2(rect.center().x, rect.min.y + 17.0);
    let icon_rect = egui::Rect::from_center_size(icon_center, Vec2::splat(18.0));
    icon.image(18.0, fg).paint_at(ui, icon_rect);

    painter.text(
        egui::pos2(rect.center().x, rect.max.y - 12.0),
        egui::Align2::CENTER_CENTER,
        label,
        egui::FontId::proportional(10.0),
        fg,
    );

    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }

    resp.clicked()
}

/// Kontainer Dock vertikal di sisi kiri lengkap dengan scroll otomatis.
pub fn dock(ctx: &egui::Context, id: &'static str, add_contents: impl FnOnce(&mut egui::Ui)) {
    let resp = egui::SidePanel::left(id)
        .exact_width(68.0)
        .resizable(false)
        .show_separator_line(false)
        .frame(
            egui::Frame::NONE
                .fill(theme::SIDEBAR)
                .inner_margin(Margin::symmetric(5, 8)),
        )
        .show(ctx, |ui| {
            egui::ScrollArea::vertical()
                .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
                .show(ui, |ui| {
                    ui.vertical_centered(|ui| {
                        ui.spacing_mut().item_spacing.y = 4.0;
                        add_contents(ui);
                    });
                });
        });
    theme::draw_panel_border(ctx, &resp.response, theme::EdgeSide::Right);
}
