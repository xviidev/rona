use crate::theme;
use egui::{Color32, CornerRadius, Margin, Order, Stroke, Vec2};

/// Bottom Sheet mengambang (`Sheet` di `ui/components/sheet.slint`):
/// - Berada di `Order::Middle` (di atas workspace, di bawah `Dock` yang di `Order::Foreground`)
/// - Backdrop gelap full-screen tanpa border (klik menutup sheet)
/// - Transisi buka/tutup mulus tanpa melompat naik saat dilepas untuk menutup
pub fn sheet(
    ctx: &egui::Context,
    id: &'static str,
    is_open: bool,
    offset_bottom: f32,
    max_height: f32,
    on_close: &mut bool,
    add_contents: impl FnOnce(&mut egui::Ui),
) {
    let base_id = egui::Id::new(id);
    let open_t = ctx.animate_bool_with_time(base_id.with("open"), is_open, 0.22);

    if !is_open && open_t <= 0.001 {
        ctx.data_mut(|d| {
            d.remove::<f32>(base_id.with("drag"));
            d.remove::<f32>(base_id.with("drag_start_y"));
            d.remove::<bool>(base_id.with("dragging"));
        });
        return;
    }

    if (is_open && open_t < 0.999) || (!is_open && open_t > 0.001) {
        ctx.request_repaint();
    }

    let screen = ctx.screen_rect();
    let sheet_w = screen.width();
    let sheet_h = max_height.min((screen.height() - offset_bottom - 40.0).max(180.0));

    let drag_id = base_id.with("drag");
    let drag_start_id = base_id.with("drag_start_y");
    let dragging_id = base_id.with("dragging");

    let mut drag_offset = ctx.data_mut(|d| d.get_temp::<f32>(drag_id).unwrap_or(0.0));
    let mut drag_start_y = ctx.data_mut(|d| d.get_temp::<f32>(drag_start_id).unwrap_or(0.0));
    let mut is_dragging = ctx.data_mut(|d| d.get_temp::<bool>(dragging_id).unwrap_or(false));

    // Hanya pantulkan kembali ke 0 jika masih terbuka (tidak sedang menutup)
    if is_open && !is_dragging && drag_offset > 0.5 {
        drag_offset *= 0.78;
        ctx.request_repaint();
    } else if is_open && !is_dragging {
        drag_offset = 0.0;
    }

    let ease = 1.0 - (1.0 - open_t).powi(3);
    let total_travel = sheet_h + offset_bottom;
    let slide_down = if is_open {
        total_travel * (1.0 - ease) + drag_offset
    } else {
        // Lanjutkan turun dari posisi `drag_offset` terakhir, jangan naik lagi
        drag_offset + (total_travel - drag_offset).max(0.0) * (1.0 - ease)
    };

    let progress_visible = (1.0 - (slide_down / total_travel)).clamp(0.0, 1.0);
    let backdrop_alpha = (140.0 * progress_visible).round() as u8;

    // 1. Backdrop Full-Screen (Order::Middle, dirender sebelum sheet)
    egui::Area::new(base_id.with("backdrop"))
        .fixed_pos(screen.min)
        .constrain(false)
        .order(Order::Middle)
        .interactable(is_open)
        .show(ctx, |ui| {
            let (_, resp) = ui.allocate_exact_size(screen.size(), egui::Sense::click());
            ui.painter().rect_filled(
                screen,
                CornerRadius::ZERO,
                Color32::from_black_alpha(backdrop_alpha),
            );
            if is_open && resp.clicked() {
                *on_close = true;
            }
        });

    // 2. Lembar Sheet (Order::Middle, di atas backdrop tapi tetap di bawah Dock Order::Foreground)
    let base_y = screen.max.y - offset_bottom - sheet_h;
    let sheet_pos = egui::pos2(screen.min.x, base_y + slide_down);

    let corner = CornerRadius {
        nw: 14,
        ne: 14,
        sw: 0,
        se: 0,
    };

    egui::Area::new(base_id)
        .fixed_pos(sheet_pos)
        .constrain(false)
        .order(Order::Middle)
        .show(ctx, |ui| {
            egui::Frame::NONE
                .fill(theme::SIDEBAR)
                .stroke(Stroke::new(1.0, theme::BORDER))
                .corner_radius(corner)
                .inner_margin(Margin::same(0))
                .show(ui, |ui| {
                    ui.set_width(sheet_w);
                    ui.set_height(sheet_h);

                    let (handle_rect, handle_resp) = ui.allocate_exact_size(
                        Vec2::new(sheet_w, 28.0),
                        egui::Sense::click_and_drag(),
                    );

                    if handle_resp.drag_started() {
                        is_dragging = true;
                        if let Some(pos) = ctx.pointer_interact_pos() {
                            drag_start_y = pos.y - drag_offset;
                        }
                    }
                    if handle_resp.dragged() {
                        is_dragging = true;
                        if let Some(pos) = ctx.pointer_interact_pos() {
                            drag_offset = (pos.y - drag_start_y).clamp(0.0, total_travel);
                        }
                    }
                    if handle_resp.drag_stopped() {
                        is_dragging = false;
                        if drag_offset > (sheet_h * 0.25).max(75.0) {
                            *on_close = true;
                        }
                    } else if handle_resp.clicked() && drag_offset < 4.0 {
                        *on_close = true;
                    }

                    let pill_w = if handle_resp.is_pointer_button_down_on() {
                        52.0
                    } else if handle_resp.hovered() {
                        44.0
                    } else {
                        36.0
                    };
                    let pill_color = if handle_resp.is_pointer_button_down_on() {
                        Color32::from_rgb(0xa1, 0xa1, 0xaa)
                    } else if handle_resp.hovered() {
                        Color32::from_rgb(0x71, 0x71, 0x7a)
                    } else {
                        Color32::from_rgb(0x3f, 0x3f, 0x46)
                    };
                    let pill_rect = egui::Rect::from_center_size(
                        handle_rect.center(),
                        Vec2::new(pill_w, 4.0),
                    );
                    ui.painter()
                        .rect_filled(pill_rect, CornerRadius::same(2), pill_color);

                    if handle_resp.hovered() {
                        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                    }

                    add_contents(ui);
                });
        });

    ctx.data_mut(|d| {
        d.insert_temp(drag_id, drag_offset);
        d.insert_temp(drag_start_id, drag_start_y);
        d.insert_temp(dragging_id, is_dragging);
    });
}
