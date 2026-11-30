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
            ui.add(
                egui::Label::new(
                    RichText::new(label)
                        .size(11.5)
                        .color(theme::MUTED_FOREGROUND),
                )
                .truncate(),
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
    let amber = theme::KEYFRAME_ACTIVE;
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


/// Kontrol keyframe publik (`‹ ◇ ›`) agar dapat dipakai ulang pada properti non-angka (warna, slider, dll.).
#[allow(dead_code)]
pub fn keyframe_controls(ui: &mut egui::Ui, kf: KeyframeRowState) -> KeyframeRowAction {
    let mut kf_action = KeyframeRowAction::None;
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
    kf_action
}

/// Toggle switch animasi modern (track pill + sliding knob) dalam baris berlabel standar `26px`.
pub fn switch_row(
    ui: &mut egui::Ui,
    id_salt: impl std::hash::Hash + std::fmt::Debug,
    label: &str,
    value: &mut bool,
) -> bool {
    let mut changed = false;
    labeled_row(ui, label, |ui| {
        if toggle_switch(ui, id_salt, value) {
            changed = true;
        }
    });
    changed
}

/// Widget toggle switch mandiri (34x18px) dengan animasi warna dan pergeseran knob halus.
pub fn toggle_switch(
    ui: &mut egui::Ui,
    id_salt: impl std::hash::Hash + std::fmt::Debug,
    value: &mut bool,
) -> bool {
    let desired = Vec2::new(34.0, 18.0);
    let (rect, resp) = ui.allocate_exact_size(desired, egui::Sense::click());
    let clicked = resp.clicked();
    if clicked {
        *value = !*value;
    }
    let sw_id = ui.scope_id().with(("rona_switch", id_salt));
    let t = ui.ctx().animate_bool_with_time(sw_id, *value, 0.14);
    let hov_t = ui
        .ctx()
        .animate_bool_with_time(sw_id.with("hov"), resp.hovered(), 0.10);

    let off_bg = theme::lerp_color(theme::CONTROL_BG, theme::HOVER_SURFACE, hov_t);
    let bg = theme::lerp_color(off_bg, theme::PRIMARY, t);
    let border = theme::lerp_color(theme::BORDER, theme::PRIMARY, t);
    let track_r = CornerRadius::same(theme::RADIUS_SM);

    let p = ui.painter();
    p.rect(
        rect,
        track_r,
        bg,
        Stroke::new(1.0, border),
        egui::StrokeKind::Inside,
    );

    let knob_sz = Vec2::splat(12.0);
    let pad = 3.0;
    let x_off = rect.min.x + pad + knob_sz.x * 0.5;
    let x_on = rect.max.x - pad - knob_sz.x * 0.5;
    let knob_x = x_off + (x_on - x_off) * t;
    let knob_rect = egui::Rect::from_center_size(egui::pos2(knob_x, rect.center().y), knob_sz);
    let knob_col = theme::lerp_color(theme::HOVER_TEXT, Color32::WHITE, t);
    p.rect_filled(
        knob_rect,
        CornerRadius::same(theme::RADIUS_SM.saturating_sub(1)),
        knob_col,
    );

    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    clicked
}

/// Baris dropdown / select standar sejajar grid kolom kanan inspector (`theme::INSPECTOR_CONTROL_W`).
pub fn select_row(
    ui: &mut egui::Ui,
    id_salt: impl std::hash::Hash + std::fmt::Debug,
    label: &str,
    selected_text: &str,
    add_options: impl FnOnce(&mut egui::Ui),
) {
    labeled_row(ui, label, |ui| {
        egui::ComboBox::from_id_salt(id_salt)
            .width(theme::INSPECTOR_CONTROL_W)
            .selected_text(RichText::new(selected_text).size(11.5).color(theme::FOREGROUND))
            .show_ui(ui, add_options);
    });
}

/// Kontainer segmented control tunggal (`INPUT` + `BORDER` + indikator aktif) dengan opsi ikon + label.
pub fn segmented_group(
    ui: &mut egui::Ui,
    id_salt: impl std::hash::Hash + std::fmt::Debug,
    items: &[(Option<Icon>, &str, bool)],
) -> Option<usize> {
    if items.is_empty() {
        return None;
    }
    let mut clicked_idx = None;
    let avail_w = ui.available_width().max(100.0);
    let seg_id = ui.scope_id().with(("rona_seg", id_salt));
    egui::Frame::NONE
        .fill(theme::INPUT)
        .stroke(Stroke::new(1.0, theme::BORDER))
        .corner_radius(CornerRadius::same(theme::RADIUS_SM))
        .inner_margin(Margin::same(2))
        .show(ui, |ui| {
            let inner_w = (avail_w - 4.0).max(80.0);
            let item_w = (inner_w - (items.len().saturating_sub(1) as f32) * 2.0) / items.len() as f32;
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                for (idx, &(icon, label, active)) in items.iter().enumerate() {
                    let (rect, resp) =
                        ui.allocate_exact_size(Vec2::new(item_w.max(24.0), 22.0), egui::Sense::click());
                    let act_t = ui
                        .ctx()
                        .animate_bool_with_time(seg_id.with(("act", idx)), active, 0.14);
                    let hov_t = ui
                        .ctx()
                        .animate_bool_with_time(seg_id.with(("hov", idx)), resp.hovered() && !active, 0.10);
                    let bg = theme::lerp_color(
                        theme::lerp_color(Color32::TRANSPARENT, theme::HOVER_SURFACE, hov_t),
                        theme::CONTROL_BG,
                        act_t,
                    );
                    let stroke_col = theme::lerp_color(Color32::TRANSPARENT, theme::PRIMARY, act_t);
                    let fg = theme::lerp_color(
                        theme::lerp_color(theme::MUTED_FOREGROUND, theme::HOVER_TEXT, hov_t),
                        theme::FOREGROUND,
                        act_t,
                    );
                    if act_t > 0.01 || hov_t > 0.01 {
                        ui.painter().rect(
                            rect,
                            CornerRadius::same(theme::RADIUS_SM.saturating_sub(1)),
                            bg,
                            Stroke::new(1.0, stroke_col),
                            egui::StrokeKind::Inside,
                        );
                    }
                    let font = egui::FontId::proportional(11.0);
                    if let Some(ic) = icon {
                        if label.is_empty() {
                            let ir = egui::Rect::from_center_size(rect.center(), Vec2::splat(13.0));
                            ic.image(13.0, fg).paint_at(ui, ir);
                        } else {
                            let g = ui.painter().layout_no_wrap(label.to_string(), font.clone(), fg);
                            let total_w = 13.0 + 5.0 + g.size().x;
                            let start_x = rect.center().x - total_w * 0.5;
                            let ir = egui::Rect::from_center_size(
                                egui::pos2(start_x + 6.5, rect.center().y),
                                Vec2::splat(12.0),
                            );
                            ic.image(12.0, fg).paint_at(ui, ir);
                            ui.painter().text(
                                egui::pos2(start_x + 17.0, rect.center().y),
                                egui::Align2::LEFT_CENTER,
                                label,
                                font,
                                fg,
                            );
                        }
                    } else {
                        ui.painter().text(
                            rect.center(),
                            egui::Align2::CENTER_CENTER,
                            label,
                            font,
                            fg,
                        );
                    }
                    if resp.hovered() {
                        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                    }
                    if resp.clicked() {
                        clicked_idx = Some(idx);
                    }
                }
            });
        });
    clicked_idx
}


/// Editor rich text berbasis Markdown standar (`**bold**`, `*italic*`, `__u__`, `~~s~~`, `==highlight==`,
/// list `- ` / `1. `) dan gaya XML (`<span style="color:#HEX">...</span>`), dengan tombol toolbar Lucide
/// yang hanya aktif sesuai `features`.
pub fn rich_text_input_editor(
    ui: &mut egui::Ui,
    id_salt: impl std::hash::Hash + std::fmt::Debug,
    label: &str,
    value: &mut String,
    features: &rona_core::RichTextFeatures,
    width: f32,
) -> bool {
    let mut changed = false;
    let ed_id = ui.scope_id().with(("rona_rich_ed", id_salt));
    let sel_id = ed_id.with("sel_range");

    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 4.0;
        ui.label(
            RichText::new(label)
                .size(11.0)
                .color(theme::MUTED_FOREGROUND),
        );

        enum RichAction {
            Wrap(&'static str, &'static str, &'static str),
            LinePrefix(&'static str, &'static str),
        }

        let mut pending: Option<RichAction> = None;
        let has_any_toolbar = features.bold
            || features.italic
            || features.underline
            || features.strikethrough
            || features.highlight
            || features.list
            || features.color;

        if has_any_toolbar {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = Vec2::new(4.0, 4.0);
                let mut tool_btn = |icon: Icon, tip: &str| -> bool {
                    let (rect, resp) =
                        ui.allocate_exact_size(Vec2::new(24.0, 22.0), egui::Sense::click());
                    let hov = resp.hovered();
                    ui.painter().rect(
                        rect,
                        CornerRadius::same(theme::RADIUS_SM),
                        if hov { theme::HOVER_SURFACE } else { theme::CONTROL_BG },
                        Stroke::new(1.0, if hov { theme::PRIMARY } else { theme::BORDER }),
                        egui::StrokeKind::Inside,
                    );
                    let fg = if hov { Color32::WHITE } else { theme::FOREGROUND };
                    icon.image(13.0, fg)
                        .paint_at(ui, egui::Rect::from_center_size(rect.center(), Vec2::splat(13.0)));
                    if hov {
                        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                    }
                    resp.on_hover_text(tip).clicked()
                };

                if features.bold && tool_btn(Icon::Bold, "Tebal (**...**)") {
                    pending = Some(RichAction::Wrap("**", "**", "tebal"));
                }
                if features.italic && tool_btn(Icon::Italic, "Miring (*...*)") {
                    pending = Some(RichAction::Wrap("*", "*", "miring"));
                }
                if features.underline && tool_btn(Icon::Underline, "Garis Bawah (__...__)") {
                    pending = Some(RichAction::Wrap("__", "__", "garis"));
                }
                if features.strikethrough && tool_btn(Icon::Strikethrough, "Coret (~~...~~)") {
                    pending = Some(RichAction::Wrap("~~", "~~", "coret"));
                }
                if features.highlight && tool_btn(Icon::Highlighter, "Sorot (==...==)") {
                    pending = Some(RichAction::Wrap("==", "==", "sorot"));
                }
                if features.list {
                    if tool_btn(Icon::List, "Daftar Bullet (- item)") {
                        pending = Some(RichAction::LinePrefix("- ", "Item daftar"));
                    }
                    if tool_btn(Icon::ListOrdered, "Daftar Bernomor (1. item)") {
                        pending = Some(RichAction::LinePrefix("1. ", "Item pertama"));
                    }
                }
                if features.color && tool_btn(Icon::Palette, "Warna XML (<span style=\"color:#FFE600\">...</span>)") {
                    pending = Some(RichAction::Wrap(
                        "<span style=\"color:#FFE600\">",
                        "</span>",
                        "teks",
                    ));
                }
            });
        }

        if let Some(act) = pending {
            match act {
                RichAction::Wrap(open, close, sample) => {
                    let sel = ui.ctx().data(|d| d.get_temp::<(usize, usize)>(sel_id));
                    if let Some((a, b)) = sel {
                        let chars: Vec<char> = value.chars().collect();
                        let lo = a.min(b).min(chars.len());
                        let hi = a.max(b).min(chars.len());
                        if lo < hi {
                            let prefix: String = chars[..lo].iter().collect();
                            let mid: String = chars[lo..hi].iter().collect();
                            let suffix: String = chars[hi..].iter().collect();
                            *value = format!("{prefix}{open}{mid}{close}{suffix}");
                        } else {
                            if !value.is_empty() && !value.ends_with(' ') && !value.ends_with('\n') {
                                value.push(' ');
                            }
                            value.push_str(&format!("{open}{sample}{close}"));
                        }
                    } else {
                        if !value.is_empty() && !value.ends_with(' ') && !value.ends_with('\n') {
                            value.push(' ');
                        }
                        value.push_str(&format!("{open}{sample}{close}"));
                    }
                    changed = true;
                }
                RichAction::LinePrefix(prefix, sample) => {
                    if !value.is_empty() && !value.ends_with('\n') {
                        value.push('\n');
                    }
                    value.push_str(prefix);
                    value.push_str(sample);
                    changed = true;
                }
            }
        }

        let out = egui::TextEdit::multiline(value)
            .id(ed_id)
            .desired_rows(3)
            .desired_width(width.max(120.0))
            .show(ui);
        if let Some(cr) = out.cursor_range {
            let p_idx = cr.primary.index;
            let s_idx = cr.secondary.index;
            ui.ctx().data_mut(|d| d.insert_temp(sel_id, (p_idx, s_idx)));
        }
        if out.response.changed() {
            changed = true;
        }
    });

    changed
}
