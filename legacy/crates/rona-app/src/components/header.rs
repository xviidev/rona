use crate::components::button::{icon_button, ButtonSize};
use crate::components::icons::Icon;
use crate::theme;
use egui::{
    Color32, CornerRadius, CursorIcon, Id, Margin, PointerButton, ResizeDirection, RichText, Sense,
    Vec2, ViewportCommand,
};

/// Menangani resize tepi & sudut untuk window frameless (`with_decorations(false)`).
pub fn handle_frameless_resize(ctx: &egui::Context) {
    let is_maximized = ctx.input(|i| i.viewport().maximized.unwrap_or(false));
    if is_maximized {
        return;
    }
    let screen = ctx.viewport_rect();
    let Some(pos) = ctx.input(|i| i.pointer.hover_pos()) else {
        return;
    };
    let border = 5.0;
    let left = pos.x <= screen.left() + border;
    let right = pos.x >= screen.right() - border;
    let top = pos.y <= screen.top() + border;
    let bottom = pos.y >= screen.bottom() - border;

    let dir = match (left, right, top, bottom) {
        (true, false, true, false) => Some((ResizeDirection::NorthWest, CursorIcon::ResizeNwSe)),
        (false, true, true, false) => Some((ResizeDirection::NorthEast, CursorIcon::ResizeNeSw)),
        (true, false, false, true) => Some((ResizeDirection::SouthWest, CursorIcon::ResizeNeSw)),
        (false, true, false, true) => Some((ResizeDirection::SouthEast, CursorIcon::ResizeNwSe)),
        (true, false, false, false) => Some((ResizeDirection::West, CursorIcon::ResizeHorizontal)),
        (false, true, false, false) => Some((ResizeDirection::East, CursorIcon::ResizeHorizontal)),
        (false, false, true, false) => Some((ResizeDirection::North, CursorIcon::ResizeVertical)),
        (false, false, false, true) => Some((ResizeDirection::South, CursorIcon::ResizeVertical)),
        _ => None,
    };

    if let Some((resize_dir, cursor)) = dir {
        ctx.set_cursor_icon(cursor);
        if ctx.input(|i| i.pointer.button_pressed(PointerButton::Primary)) {
            ctx.send_viewport_cmd(ViewportCommand::BeginResize(resize_dir));
        }
    }
}

/// Mengaktifkan drag & double-click maximize pada area kosong titlebar kustom.
/// Panggil SEBELUM widget di dalam bar agar tombol/kontrol di atasnya tetap menerima klik.
pub fn attach_titlebar_drag(ui: &mut egui::Ui, id: &'static str) {
    let rect = ui.max_rect();
    let resp = ui.interact(rect, ui.scope_id().with(id), Sense::click_and_drag());
    if resp.double_clicked() {
        let is_max = ui.ctx().input(|i| i.viewport().maximized.unwrap_or(false));
        ui.ctx()
            .send_viewport_cmd(ViewportCommand::Maximized(!is_max));
    } else if resp.drag_started_by(PointerButton::Primary) {
        ui.ctx().send_viewport_cmd(ViewportCommand::StartDrag);
    }
}

fn win_ctrl_btn(
    ui: &mut egui::Ui,
    icon: Icon,
    tooltip: &str,
    hover_bg: Color32,
    hover_fg: Color32,
) -> egui::Response {
    let size = Vec2::new(32.0, 28.0);
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    let hovered = resp.hovered();
    if hovered {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(theme::RADIUS_SM), hover_bg);
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    let tint = if hovered {
        hover_fg
    } else {
        theme::MUTED_FOREGROUND
    };
    let icon_rect = egui::Rect::from_center_size(rect.center(), Vec2::splat(13.0));
    icon.image(13.0, tint).paint_at(ui, icon_rect);
    resp.on_hover_text(tooltip)
}

/// Tombol kontrol window kustom (Minimize, Maximize/Restore, Close) untuk layout right-to-left.
pub fn window_controls(ui: &mut egui::Ui) {
    let ctx = ui.ctx().clone();
    let is_max = ctx.input(|i| i.viewport().maximized.unwrap_or(false));

    // Urutan right-to-left: Close paling kanan, lalu Maximize/Restore, lalu Minimize
    if win_ctrl_btn(
        ui,
        Icon::WindowClose,
        "Tutup",
        Color32::from_rgb(0xdc, 0x26, 0x26),
        Color32::WHITE,
    )
    .clicked()
    {
        ctx.send_viewport_cmd(ViewportCommand::Close);
    }

    let (max_icon, max_tip) = if is_max {
        (Icon::WindowRestore, "Pulihkan ukuran jendela")
    } else {
        (Icon::WindowMaximize, "Maksimalkan jendela")
    };
    if win_ctrl_btn(ui, max_icon, max_tip, theme::CONTROL_BG, theme::FOREGROUND).clicked() {
        ctx.send_viewport_cmd(ViewportCommand::Maximized(!is_max));
    }

    if win_ctrl_btn(
        ui,
        Icon::WindowMinimize,
        "Minimalkan jendela",
        theme::CONTROL_BG,
        theme::FOREGROUND,
    )
    .clicked()
    {
        ctx.send_viewport_cmd(ViewportCommand::Minimized(true));
    }

    // Pemisah tipis antara kontrol window dan tombol aksi editor
    ui.add_space(4.0);

    let settings_active = ctx.data(|d| {
        d.get_temp::<bool>(Id::unique("rona_settings_open"))
            .unwrap_or(false)
    });
    let in_editor = ctx.data(|d| {
        d.get_temp::<bool>(Id::unique("rona_in_editor"))
            .unwrap_or(false)
    });
    let assistant_active = in_editor
        && ctx.data(|d| {
            d.get_temp::<bool>(Id::unique("rona_assistant_open"))
                .unwrap_or(false)
        });

    if win_ctrl_btn(
        ui,
        Icon::Settings,
        "Pengaturan (Ctrl+,)",
        if settings_active {
            theme::PRIMARY.gamma_multiply(0.18)
        } else {
            theme::CONTROL_BG
        },
        if settings_active {
            theme::PRIMARY
        } else {
            theme::FOREGROUND
        },
    )
    .clicked()
    {
        ctx.data_mut(|d| d.insert_temp(Id::unique("rona_toggle_settings"), true));
    }

    if in_editor {
        if win_ctrl_btn(
            ui,
            Icon::Ai,
            "Rona Assistant (Ctrl+K)",
            if assistant_active {
                theme::FORMA_SURFACE
            } else {
                theme::CONTROL_BG
            },
            if assistant_active {
                theme::FORMA_INK
            } else {
                theme::FOREGROUND
            },
        )
        .clicked()
        {
            ctx.data_mut(|d| d.insert_temp(Id::unique("rona_toggle_assistant"), true));
        }
    }
    ui.add_space(4.0);
    let (sep_rect, _) = ui.allocate_exact_size(Vec2::new(1.0, 18.0), Sense::hover());
    ui.painter()
        .rect_filled(sep_rect, CornerRadius::ZERO, theme::BORDER);
    ui.add_space(4.0);
}

/// Header commandbar standar di bagian atas editor (`Reel`, `Forma`, dll.).
/// Berfungsi sekaligus sebagai custom titlebar (drag, double-click maximize, dan kontrol window).
pub fn editor_header(
    ui: &mut egui::Ui,
    id: &'static str,
    app_icon: Icon,
    title: &str,
    go_home: &mut bool,
    add_left: impl FnOnce(&mut egui::Ui),
    add_right: impl FnOnce(&mut egui::Ui),
) {
    let resp = egui::Panel::top(id)
        .exact_size(48.0)
        .show_separator_line(false)
        .frame(egui::Frame::NONE.fill(theme::SIDEBAR).inner_margin(Margin {
            left: 12,
            right: 10,
            top: 6,
            bottom: 6,
        }))
        .show(ui, |ui| {
            attach_titlebar_drag(ui, id);
            ui.horizontal_centered(|ui| {
                if icon_button(ui, Icon::Rona, false, ButtonSize::Medium, "Beranda").clicked() {
                    *go_home = true;
                }

                ui.add_space(4.0);
                ui.add(app_icon.image(16.0, theme::FOREGROUND));
                ui.label(
                    RichText::new(title)
                        .size(14.0)
                        .strong()
                        .color(theme::FOREGROUND),
                );

                add_left(ui);

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    window_controls(ui);
                    add_right(ui);
                });
            });
        });
    theme::draw_panel_border(ui.ctx(), &resp.response, theme::EdgeSide::Bottom);
}
