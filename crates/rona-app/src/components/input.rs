use crate::components::icons::Icon;
use crate::theme;
use egui::{Color32, CornerRadius, Margin, RichText, Stroke, Vec2};

/// Posisi badge satuan pada baris input numerik.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum UnitPlacement {
    Start,
    #[default]
    End,
}

/// Status navigasi keyframe untuk satu properti (`‹ ◇ ›`).
#[derive(Debug, Clone, Copy, Default)]
pub struct KeyframeRowState {
    pub has_prev: bool,
    pub has_active: bool,
    pub has_next: bool,
}

/// Aksi yang dipicu tombol keyframe di kanan baris properti.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyframeRowAction {
    None,
    Prev,
    Toggle,
    Next,
}

/// Baris properti standar yang terpusat secara vertikal (label di kiri, kontrol di kanan).
pub fn labeled_row(ui: &mut egui::Ui, label: &str, add_right: impl FnOnce(&mut egui::Ui)) {
    ui.allocate_ui_with_layout(
        Vec2::new(ui.available_width(), 26.0),
        egui::Layout::left_to_right(egui::Align::Center),
        |ui| {
            ui.label(
                RichText::new(label)
                    .size(11.5)
                    .color(theme::MUTED_FOREGROUND),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                add_right(ui);
            });
        },
    );
}

/// Baris properti numerik ringkas ala inspektor profesional:
/// Label di kiri, kotak input angka (`DragValue` dengan `speed`) + badge satuan (`Start` atau `End`) di kanan.
#[allow(clippy::too_many_arguments)]
pub fn compact_number_row<Num: egui::emath::Numeric>(
    ui: &mut egui::Ui,
    label: &str,
    value: &mut Num,
    range: std::ops::RangeInclusive<Num>,
    speed: f64,
    unit: &str,
    unit_placement: UnitPlacement,
    max_decimals: usize,
) -> bool {
    number_row_inner(
        ui,
        label,
        value,
        range,
        speed,
        unit,
        unit_placement,
        max_decimals,
        None,
    )
    .0
}

/// Baris properti numerik dengan kontrol keyframe `‹ ◇ ›` di sebelah kanan.
#[allow(clippy::too_many_arguments)]
pub fn keyframed_number_row<Num: egui::emath::Numeric>(
    ui: &mut egui::Ui,
    label: &str,
    value: &mut Num,
    range: std::ops::RangeInclusive<Num>,
    speed: f64,
    unit: &str,
    unit_placement: UnitPlacement,
    max_decimals: usize,
    kf_state: KeyframeRowState,
) -> (bool, KeyframeRowAction) {
    number_row_inner(
        ui,
        label,
        value,
        range,
        speed,
        unit,
        unit_placement,
        max_decimals,
        Some(kf_state),
    )
}

#[allow(clippy::too_many_arguments)]
fn number_row_inner<Num: egui::emath::Numeric>(
    ui: &mut egui::Ui,
    label: &str,
    value: &mut Num,
    range: std::ops::RangeInclusive<Num>,
    speed: f64,
    unit: &str,
    unit_placement: UnitPlacement,
    max_decimals: usize,
    kf_state: Option<KeyframeRowState>,
) -> (bool, KeyframeRowAction) {
    let mut changed = false;
    let mut kf_action = KeyframeRowAction::None;

    labeled_row(ui, label, |ui| {
        // 1. Kontrol Keyframe (‹ ◇ ›) paling kanan jika diaktifkan
        if let Some(kf) = kf_state {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 1.0;
                if nav_arrow_btn(ui, "›", kf.has_next, "Keyframe berikutnya") {
                    kf_action = KeyframeRowAction::Next;
                }
                if diamond_toggle_btn(ui, kf.has_active) {
                    kf_action = KeyframeRowAction::Toggle;
                }
                if nav_arrow_btn(ui, "‹", kf.has_prev, "Keyframe sebelumnya") {
                    kf_action = KeyframeRowAction::Prev;
                }
            });
            ui.add_space(4.0);
        }

        // 2. Pil angka + badge satuan (layout left_to_right eksplisit agar urutan Start/End selalu benar)
        let has_unit = !unit.is_empty();
        let num_w = if kf_state.is_some() {
            if has_unit {
                54.0
            } else {
                76.0
            }
        } else if has_unit {
            64.0
        } else {
            86.0
        };
        let pill_w = num_w + if has_unit { 22.0 } else { 0.0 };

        ui.allocate_ui_with_layout(
            Vec2::new(pill_w, 24.0),
            egui::Layout::left_to_right(egui::Align::Center),
            |ui| {
                egui::Frame::NONE
                    .fill(theme::INPUT)
                    .stroke(Stroke::new(1.0, theme::BORDER))
                    .corner_radius(CornerRadius::same(theme::RADIUS_SM))
                    .inner_margin(Margin::same(0))
                    .show(ui, |ui| {
                        ui.set_width(pill_w);
                        ui.set_height(24.0);
                        ui.spacing_mut().item_spacing.x = 0.0;

                        if has_unit && unit_placement == UnitPlacement::Start {
                            draw_unit_badge(ui, unit, UnitPlacement::Start);
                        }

                        ui.scope(|ui| {
                            let visuals = &mut ui.visuals_mut().widgets;
                            visuals.inactive.bg_fill = Color32::TRANSPARENT;
                            visuals.inactive.weak_bg_fill = Color32::TRANSPARENT;
                            visuals.inactive.bg_stroke = Stroke::NONE;
                            visuals.hovered.bg_fill = theme::CARD_HOVER;
                            visuals.hovered.weak_bg_fill = theme::CARD_HOVER;
                            visuals.hovered.bg_stroke = Stroke::NONE;
                            visuals.active.bg_fill = theme::ACCENT_ACTIVE;
                            visuals.active.weak_bg_fill = theme::ACCENT_ACTIVE;
                            visuals.active.bg_stroke = Stroke::NONE;

                            if ui
                                .add_sized(
                                    Vec2::new(num_w, 24.0),
                                    egui::DragValue::new(value)
                                        .range(range)
                                        .speed(speed)
                                        .max_decimals(max_decimals),
                                )
                                .changed()
                            {
                                changed = true;
                            }
                        });

                        if has_unit && unit_placement == UnitPlacement::End {
                            draw_unit_badge(ui, unit, UnitPlacement::End);
                        }
                    });
            },
        );
    });

    (changed, kf_action)
}

fn draw_unit_badge(ui: &mut egui::Ui, unit: &str, placement: UnitPlacement) {
    let (u_rect, _) = ui.allocate_exact_size(Vec2::new(22.0, 24.0), egui::Sense::hover());
    let corner = match placement {
        UnitPlacement::Start => CornerRadius {
            nw: theme::RADIUS_SM,
            sw: theme::RADIUS_SM,
            ne: 0,
            se: 0,
        },
        UnitPlacement::End => CornerRadius {
            nw: 0,
            sw: 0,
            ne: theme::RADIUS_SM,
            se: theme::RADIUS_SM,
        },
    };
    ui.painter().rect_filled(u_rect, corner, theme::CARD);
    let border_line = match placement {
        UnitPlacement::Start => [u_rect.right_top(), u_rect.right_bottom()],
        UnitPlacement::End => [u_rect.left_top(), u_rect.left_bottom()],
    };
    ui.painter()
        .line_segment(border_line, Stroke::new(1.0, theme::BORDER));
    ui.painter().text(
        u_rect.center(),
        egui::Align2::CENTER_CENTER,
        unit,
        egui::FontId::proportional(10.5),
        theme::MUTED_FOREGROUND,
    );
}

fn nav_arrow_btn(ui: &mut egui::Ui, glyph: &str, enabled: bool, tooltip: &str) -> bool {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(14.0, 22.0), egui::Sense::click());
    let hovered = enabled && resp.hovered();
    let col = if !enabled {
        theme::SUBTLE_FOREGROUND.gamma_multiply(0.5)
    } else if hovered {
        theme::FOREGROUND
    } else {
        theme::MUTED_FOREGROUND
    };
    ui.painter().text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        glyph,
        egui::FontId::proportional(13.0),
        col,
    );
    if hovered {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    if enabled {
        resp.on_hover_text(tooltip).clicked()
    } else {
        false
    }
}

fn diamond_toggle_btn(ui: &mut egui::Ui, active: bool) -> bool {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(18.0, 22.0), egui::Sense::click());
    let hovered = resp.hovered();
    let amber = Color32::from_rgb(0xfb, 0xbf, 0x24);
    let tint = if active || hovered {
        amber
    } else {
        theme::MUTED_FOREGROUND
    };
    let icon = if active {
        Icon::DiamondFilled
    } else {
        Icon::Diamond
    };
    icon.image(11.5, tint)
        .paint_at(ui, egui::Rect::from_center_size(rect.center(), Vec2::splat(11.5)));
    if hovered {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    let tip = if active {
        "Hapus keyframe properti ini"
    } else {
        "Tambah keyframe properti ini"
    };
    resp.on_hover_text(tip).clicked()
}
