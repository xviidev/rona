use crate::components::icons::Icon;
use crate::theme;
use egui::{Color32, CornerRadius, Stroke, Vec2};

pub struct AppCardSpec<T: Copy> {
    pub id: T,
    pub title: &'static str,
    pub description: &'static str,
    pub icon: Icon,
    pub surface: Color32,
    pub ink: Color32,
}

/// Kartu aplikasi mengikuti `ui/views/app-card.slint` (min-height 140px, tombol "Buka ... ->" di kanan bawah).
pub fn app_card<T: Copy>(ui: &mut egui::Ui, spec: &AppCardSpec<T>, width: f32) -> bool {
    let desired_size = Vec2::new(width, 140.0);
    let (rect, resp) = ui.allocate_exact_size(desired_size, egui::Sense::click());

    let hovered = resp.hovered();
    let hover_t = ui.ctx().animate_bool(resp.id, hovered);
    let border = theme::lerp_color(theme::BORDER, theme::BORDER_HOVER, hover_t);

    let painter = ui.painter_at(rect);
    painter.rect(
        rect,
        CornerRadius::same(theme::RADIUS_LG),
        theme::CARD,
        Stroke::new(1.0, border),
        egui::StrokeKind::Inside,
    );

    // Header: Pill ikon 36x36 + Judul & Deskripsi
    let pill_rect = egui::Rect::from_min_size(
        rect.min + egui::vec2(20.0, 20.0),
        egui::vec2(36.0, 36.0),
    );
    painter.rect_filled(
        pill_rect,
        CornerRadius::same(theme::RADIUS_MD),
        spec.surface,
    );
    let icon_rect = egui::Rect::from_center_size(pill_rect.center(), Vec2::splat(18.0));
    spec.icon.image(18.0, spec.ink).paint_at(ui, icon_rect);

    let text_x = pill_rect.max.x + 12.0;
    painter.text(
        egui::pos2(text_x, rect.min.y + 20.0),
        egui::Align2::LEFT_TOP,
        spec.title,
        egui::FontId::proportional(16.0),
        theme::FOREGROUND,
    );
    painter.text(
        egui::pos2(text_x, rect.min.y + 42.0),
        egui::Align2::LEFT_TOP,
        spec.description,
        egui::FontId::proportional(12.0),
        theme::MUTED_FOREGROUND,
    );

    // Footer kanan bawah: Tombol outline "Buka <Title> ->"
    let btn_label = format!("Buka {}", spec.title);
    let btn_w = 104.0;
    let btn_h = 30.0;
    let btn_rect = egui::Rect::from_min_size(
        egui::pos2(rect.max.x - 20.0 - btn_w, rect.max.y - 20.0 - btn_h),
        egui::vec2(btn_w, btn_h),
    );
    let btn_bg = if hovered {
        theme::CARD_HOVER
    } else {
        theme::INPUT
    };
    painter.rect(
        btn_rect,
        CornerRadius::same(theme::RADIUS_MD),
        btn_bg,
        Stroke::new(1.0, border),
        egui::StrokeKind::Inside,
    );
    painter.text(
        egui::pos2(btn_rect.min.x + 12.0, btn_rect.center().y),
        egui::Align2::LEFT_CENTER,
        &btn_label,
        egui::FontId::proportional(12.0),
        theme::FOREGROUND,
    );
    let arrow_rect = egui::Rect::from_center_size(
        egui::pos2(btn_rect.max.x - 16.0, btn_rect.center().y),
        Vec2::splat(13.0),
    );
    Icon::ArrowRight
        .image(13.0, theme::MUTED_FOREGROUND)
        .paint_at(ui, arrow_rect);

    if hovered {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }

    resp.clicked()
}
