use crate::components::icons::Icon;
use crate::theme;
use egui::{CornerRadius, Margin, Vec2};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DockOrientation {
    Vertical,
    Horizontal,
}

/// Komponen tombol dock (`DockButton` di `ui/components/dock.slint`).
/// - Vertical: 58x52px, ikon 18px + label 10px
/// - Horizontal: 52x48px, ikon 16px + label 9px
pub fn dock_button(
    ui: &mut egui::Ui,
    icon: Icon,
    label: &str,
    is_active: bool,
    orientation: DockOrientation,
) -> bool {
    let horizontal = orientation == DockOrientation::Horizontal;
    let size = if horizontal {
        Vec2::new(52.0, 48.0)
    } else {
        Vec2::new(58.0, 52.0)
    };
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
    let icon_size = if horizontal { 16.0 } else { 18.0 };
    let font_size = if horizontal { 9.0 } else { 10.0 };

    let icon_center = egui::pos2(rect.center().x, rect.min.y + if horizontal { 15.0 } else { 17.0 });
    let icon_rect = egui::Rect::from_center_size(icon_center, Vec2::splat(icon_size));
    icon.image(icon_size, fg).paint_at(ui, icon_rect);

    painter.text(
        egui::pos2(rect.center().x, rect.max.y - if horizontal { 11.0 } else { 12.0 }),
        egui::Align2::CENTER_CENTER,
        label,
        egui::FontId::proportional(font_size),
        fg,
    );

    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }

    resp.clicked()
}

/// Kontainer Dock (`Dock` di `ui/components/dock.slint`) lengkap dengan scroll otomatis
/// dan distribusi jarak merata (`space-around`) saat horizontal.
pub fn dock(
    ctx: &egui::Context,
    id: &'static str,
    orientation: DockOrientation,
    item_count: usize,
    add_contents: impl FnOnce(&mut egui::Ui),
) {
    let frame = egui::Frame::NONE.fill(theme::SIDEBAR);

    match orientation {
        DockOrientation::Vertical => {
            let resp = egui::SidePanel::left(id)
                .exact_width(68.0)
                .resizable(false)
                .show_separator_line(false)
                .frame(frame.inner_margin(Margin::symmetric(5, 8)))
                .show(ctx, |ui| {
                    egui::ScrollArea::vertical()
                        .scroll_bar_visibility(
                            egui::scroll_area::ScrollBarVisibility::AlwaysHidden,
                        )
                        .show(ui, |ui| {
                            ui.vertical_centered(|ui| {
                                ui.spacing_mut().item_spacing.y = 4.0;
                                add_contents(ui);
                            });
                        });
                });
            theme::draw_panel_border(ctx, &resp.response, theme::EdgeSide::Right);
        }
        DockOrientation::Horizontal => {
            // Reservasi ruang 60px di layout bawah, lalu render Dock di Order::Foreground
            // agar selalu berada di atas Sheet & Backdrop (`Order::Middle`).
            egui::TopBottomPanel::bottom(egui::Id::new((id, "spacer")))
                .exact_height(60.0)
                .show_separator_line(false)
                .frame(egui::Frame::NONE)
                .show(ctx, |_| {});

            let screen = ctx.screen_rect();
            let bar_rect = egui::Rect::from_min_max(
                egui::pos2(screen.min.x, screen.max.y - 60.0),
                screen.max,
            );
            let resp = egui::Area::new(egui::Id::new(id))
                .fixed_pos(bar_rect.min)
                .constrain(false)
                .order(egui::Order::Foreground)
                .show(ctx, |ui| {
                    egui::Frame::NONE
                        .fill(theme::SIDEBAR)
                        .inner_margin(Margin::symmetric(8, 5))
                        .show(ui, |ui| {
                            ui.set_width(bar_rect.width() - 16.0);
                            ui.set_height(50.0);

                            let avail = ui.available_width();
                            let total_items_w = item_count as f32 * 52.0;
                            let gap =
                                ((avail - total_items_w) / (item_count as f32 + 1.0)).max(6.0);

                            egui::ScrollArea::horizontal()
                                .scroll_bar_visibility(
                                    egui::scroll_area::ScrollBarVisibility::AlwaysHidden,
                                )
                                .show(ui, |ui| {
                                    ui.horizontal_centered(|ui| {
                                        ui.spacing_mut().item_spacing.x = gap;
                                        ui.add_space(gap);
                                        add_contents(ui);
                                    });
                                });
                        });
                });
            theme::draw_panel_border(ctx, &resp.response, theme::EdgeSide::Top);
        }
    }
}
