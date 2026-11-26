use crate::components::icons::Icon;
use crate::theme;
use egui::{Color32, CornerRadius, Margin, RichText, Stroke, Vec2};

/// Kontainer Panel standar (`Panel` di `ui/views/reel/panel.slint`).
/// - Desktop: inline side panel lebar 310px, background `Theme.sidebar`, header 48px dengan tombol tutup `x`.
/// - Mobile: dirender di dalam `Sheet`, header 40px tanpa tombol tutup.
pub fn panel(
    ctx: &egui::Context,
    id: &'static str,
    title: &str,
    is_mobile: bool,
    on_close: &mut bool,
    add_contents: impl FnOnce(&mut egui::Ui),
) {
    if !is_mobile {
        let resp = egui::SidePanel::left(id)
            .exact_width(310.0)
            .resizable(false)
            .show_separator_line(false)
            .frame(egui::Frame::NONE.fill(theme::SIDEBAR).inner_margin(Margin::same(0)))
            .show(ctx, |ui| {
                panel_body(ui, title, false, on_close, add_contents);
            });
        theme::draw_panel_border(ctx, &resp.response, theme::EdgeSide::Right);
    }
}

/// Isi Panel (dipakai baik oleh desktop `SidePanel` maupun mobile `Sheet`).
pub fn panel_body(
    ui: &mut egui::Ui,
    title: &str,
    is_mobile: bool,
    on_close: &mut bool,
    add_contents: impl FnOnce(&mut egui::Ui),
) {
    let header_h = if is_mobile { 40.0 } else { 48.0 };
    let (header_rect, _) =
        ui.allocate_exact_size(Vec2::new(ui.available_width(), header_h), egui::Sense::hover());

    let hp = ui.painter_at(header_rect);
    hp.text(
        egui::pos2(header_rect.min.x + 16.0, header_rect.center().y),
        egui::Align2::LEFT_CENTER,
        title,
        egui::FontId::proportional(14.0),
        theme::FOREGROUND,
    );

    if !is_mobile {
        let close_rect = egui::Rect::from_center_size(
            egui::pos2(header_rect.max.x - 26.0, header_rect.center().y),
            Vec2::splat(28.0),
        );
        let close_resp = ui.interact(close_rect, ui.id().with("panel_close"), egui::Sense::click());
        let hover_t = ui.ctx().animate_bool(close_resp.id, close_resp.hovered());
        let bg = theme::lerp_color(Color32::TRANSPARENT, Color32::from_rgb(0x22, 0x22, 0x2a), hover_t);
        let tint = theme::lerp_color(theme::MUTED_FOREGROUND, Color32::WHITE, hover_t);

        ui.painter()
            .rect_filled(close_rect, CornerRadius::same(theme::RADIUS_SM), bg);
        Icon::Close
            .image(14.0, tint)
            .paint_at(ui, egui::Rect::from_center_size(close_rect.center(), Vec2::splat(14.0)));

        if close_resp.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        if close_resp.clicked() {
            *on_close = true;
        }
    }

    add_contents(ui);
}

/// Kotak section di dalam Panel (`PanelSection` di `ui/views/reel/panel.slint`).
pub fn panel_section(
    ui: &mut egui::Ui,
    title: &str,
    add_contents: impl FnOnce(&mut egui::Ui),
) {
    egui::Frame::NONE
        .fill(Color32::from_rgb(0x12, 0x12, 0x17))
        .stroke(Stroke::new(1.0, Color32::from_rgb(0x1e, 0x1e, 0x24)))
        .corner_radius(CornerRadius::same(theme::RADIUS_SM))
        .inner_margin(Margin::same(12))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            if !title.is_empty() {
                ui.label(
                    RichText::new(title)
                        .size(11.0)
                        .strong()
                        .color(Color32::from_rgb(0xd4, 0xd4, 0xd8)),
                );
                ui.add_space(6.0);
            }
            add_contents(ui);
        });
}
