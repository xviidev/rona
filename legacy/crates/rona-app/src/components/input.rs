use crate::components::icons::Icon;
use crate::theme;
use egui::{Color32, CornerRadius, RichText, Stroke, Vec2};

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
    let row_w = ui.available_width();
    ui.allocate_ui_with_layout(
        Vec2::new(row_w, 26.0),
        egui::Layout::left_to_right(egui::Align::Center),
        |ui| {
            ui.set_min_width(row_w);
            ui.set_max_width(row_w);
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
        let pill_size = Vec2::new(pill_w, 24.0);
        let bg_idx = ui.painter().add(egui::Shape::Noop);

        let resp = ui.allocate_ui_with_layout(
            pill_size,
            egui::Layout::left_to_right(egui::Align::Center),
            |ui| {
                ui.set_min_size(pill_size);
                ui.set_max_size(pill_size);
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
            },
        );

        let pill_rect = resp.response.rect;
        ui.painter().set(
            bg_idx,
            egui::Shape::rect_filled(
                pill_rect,
                CornerRadius::same(theme::RADIUS_SM),
                theme::INPUT,
            ),
        );
        ui.painter().rect_stroke(
            pill_rect,
            CornerRadius::same(theme::RADIUS_SM),
            Stroke::new(1.0, theme::BORDER),
            egui::StrokeKind::Inside,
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
pub fn combo_chevron_icon(
    ui: &egui::Ui,
    rect: egui::Rect,
    visuals: &egui::style::WidgetVisuals,
    _is_open: bool,
) {
    let icon_rect = egui::Rect::from_center_size(rect.center(), Vec2::splat(12.0));
    Icon::ChevronDown
        .image(12.0, visuals.fg_stroke.color)
        .paint_at(ui, icon_rect);
}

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
            .icon(combo_chevron_icon)
            .selected_text(RichText::new(selected_text).size(11.5).color(theme::FOREGROUND))
            .show_ui(ui, add_options);
    });
}

/// Kontainer segmented control tunggal (`INPUT` + `BORDER` + pill aktif simetris) dengan opsi ikon + label.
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
    let outer_h = 28.0;
    let (outer_rect, _) = ui.allocate_exact_size(Vec2::new(avail_w, outer_h), egui::Sense::hover());

    // Track luar: background INPUT + garis tepi halus
    ui.painter().rect(
        outer_rect,
        CornerRadius::same(theme::RADIUS_SM),
        theme::INPUT,
        Stroke::new(1.0, theme::BORDER),
        egui::StrokeKind::Inside,
    );

    // Hitung rect tiap segmen secara geometris persis (padding 3px simetris di semua sisi)
    let pad = 3.0;
    let gap = 2.0;
    let inner_rect = outer_rect.shrink(pad);
    let count = items.len() as f32;
    let total_gap = (items.len().saturating_sub(1) as f32) * gap;
    let item_w = ((inner_rect.width() - total_gap) / count).max(20.0);

    for (idx, &(icon, label, active)) in items.iter().enumerate() {
        let x0 = inner_rect.min.x + idx as f32 * (item_w + gap);
        let x1 = if idx + 1 == items.len() {
            inner_rect.max.x
        } else {
            x0 + item_w
        };
        let rect = egui::Rect::from_min_max(
            egui::pos2(x0, inner_rect.min.y),
            egui::pos2(x1, inner_rect.max.y),
        );
        let resp = ui.interact(rect, seg_id.with(("btn", idx)), egui::Sense::click());
        let act_t = ui
            .ctx()
            .animate_bool_with_time(seg_id.with(("act", idx)), active, 0.14);
        let hov_t = ui.ctx().animate_bool_with_time(
            seg_id.with(("hov", idx)),
            resp.hovered() && !active,
            0.10,
        );

        let bg = theme::lerp_color(
            theme::lerp_color(Color32::TRANSPARENT, theme::HOVER_SURFACE, hov_t),
            theme::CONTROL_BG,
            act_t,
        );
        let stroke_col = theme::lerp_color(Color32::TRANSPARENT, theme::BORDER_HOVER, act_t);
        let fg = theme::lerp_color(
            theme::lerp_color(theme::MUTED_FOREGROUND, theme::HOVER_TEXT, hov_t),
            theme::FOREGROUND,
            act_t,
        );
        if act_t > 0.01 || hov_t > 0.01 {
            ui.painter().rect(
                rect,
                CornerRadius::same(theme::RADIUS_SM.saturating_sub(2).max(3)),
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
                let g = ui
                    .painter()
                    .layout_no_wrap(label.to_string(), font.clone(), fg);
                let total_w = 12.0 + 5.0 + g.size().x;
                let start_x = rect.center().x - total_w * 0.5;
                let ir = egui::Rect::from_center_size(
                    egui::pos2(start_x + 6.0, rect.center().y),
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
    clicked_idx
}


/// Editor rich text berbasis Markdown standar (`**bold**`, `*italic*`, `__u__`, `~~s~~`, `==highlight==`,
/// list `- ` / `1. `) dan tag warna (`[color=#HEX]...[/color]`), dengan tombol toolbar Lucide
/// yang hanya aktif sesuai `features`.

fn parse_hex_color32_opt(hex: &str) -> Option<Color32> {
    let rgba = rona_core::parse_hex_rgba(hex)?;
    Some(Color32::from_rgba_unmultiplied(rgba[0], rgba[1], rgba[2], rgba[3]))
}

/// Mengonversi nilai input JSON (`Value::Array` berisi `Vec<TextSpan>` atau `Value::String` lama)
/// menjadi `Vec<rona_core::TextSpan>` murni tanpa parser Markdown.
pub fn spans_from_input_value(val: &serde_json::Value) -> Vec<rona_core::TextSpan> {
    if let Some(arr) = val.as_array() {
        if let Ok(spans) =
            serde_json::from_value::<Vec<rona_core::TextSpan>>(serde_json::Value::Array(arr.clone()))
        {
            if !spans.is_empty() {
                return spans;
            }
        }
    }
    let s = val.as_str().unwrap_or("").to_string();
    vec![rona_core::TextSpan::plain(s)]
}

fn span_text_str(sp: &rona_core::TextSpan) -> &str {
    match &sp.text {
        rona_core::Bindable::Static(s) => s.as_str(),
        rona_core::Bindable::Input { fallback, .. } => fallback.as_str(),
    }
}

fn span_style_eq(a: &rona_core::TextSpan, b: &rona_core::TextSpan) -> bool {
    a.fill == b.fill
        && a.font_family == b.font_family
        && a.font_size == b.font_size
        && a.font_weight == b.font_weight
        && a.italic == b.italic
        && a.underline == b.underline
        && a.strikethrough == b.strikethrough
        && a.highlight == b.highlight
}

fn normalize_spans(spans: &mut Vec<rona_core::TextSpan>) {
    spans.retain(|s| !span_text_str(s).is_empty());
    let mut merged: Vec<rona_core::TextSpan> = Vec::with_capacity(spans.len());
    for sp in spans.drain(..) {
        if let Some(last) = merged.last_mut() {
            if span_style_eq(last, &sp) {
                let mut combined = span_text_str(last).to_string();
                combined.push_str(span_text_str(&sp));
                last.text = rona_core::Bindable::Static(combined);
                continue;
            }
        }
        merged.push(sp);
    }
    if merged.is_empty() {
        merged.push(rona_core::TextSpan::plain(""));
    }
    *spans = merged;
}

fn split_spans_at_char(spans: &mut Vec<rona_core::TextSpan>, char_pos: usize) {
    let mut acc = 0usize;
    let mut i = 0usize;
    while i < spans.len() {
        let s = span_text_str(&spans[i]).to_string();
        let len = s.chars().count();
        if char_pos > acc && char_pos < acc + len {
            let cut = char_pos - acc;
            let byte_cut = s.char_indices().nth(cut).map(|(b, _)| b).unwrap_or(s.len());
            let left_str = s[..byte_cut].to_string();
            let right_str = s[byte_cut..].to_string();
            let mut right_sp = spans[i].clone();
            spans[i].text = rona_core::Bindable::Static(left_str);
            right_sp.text = rona_core::Bindable::Static(right_str);
            spans.insert(i + 1, right_sp);
            return;
        }
        acc += len;
        i += 1;
    }
}

fn apply_flat_text_diff_to_spans(
    spans: &mut Vec<rona_core::TextSpan>,
    old_flat: &str,
    new_flat: &str,
) {
    if old_flat == new_flat {
        return;
    }
    let old_chars: Vec<char> = old_flat.chars().collect();
    let new_chars: Vec<char> = new_flat.chars().collect();
    let mut prefix = 0usize;
    while prefix < old_chars.len()
        && prefix < new_chars.len()
        && old_chars[prefix] == new_chars[prefix]
    {
        prefix += 1;
    }
    let mut old_end = old_chars.len();
    let mut new_end = new_chars.len();
    while old_end > prefix
        && new_end > prefix
        && old_chars[old_end - 1] == new_chars[new_end - 1]
    {
        old_end -= 1;
        new_end -= 1;
    }

    split_spans_at_char(spans, prefix);
    split_spans_at_char(spans, old_end);

    let mut left_spans: Vec<rona_core::TextSpan> = Vec::new();
    let mut right_spans: Vec<rona_core::TextSpan> = Vec::new();
    let mut inherit: Option<rona_core::TextSpan> = None;

    let mut acc = 0usize;
    for sp in spans.drain(..) {
        let len = span_text_str(&sp).chars().count();
        let start = acc;
        let end = acc + len;
        acc = end;

        if len == 0 {
            if inherit.is_none() {
                inherit = Some(sp);
            }
            continue;
        }
        if end <= prefix {
            if end == prefix {
                inherit = Some(sp.clone());
            }
            left_spans.push(sp);
        } else if start >= old_end {
            if inherit.is_none() && start == old_end {
                inherit = Some(sp.clone());
            }
            right_spans.push(sp);
        } else if inherit.is_none() {
            inherit = Some(sp);
        }
    }

    let inserted_str: String = new_chars[prefix..new_end].iter().collect();
    if !inserted_str.is_empty() {
        let mut new_sp = inherit.unwrap_or_else(|| rona_core::TextSpan::plain(""));
        new_sp.text = rona_core::Bindable::Static(inserted_str);
        left_spans.push(new_sp);
    }
    left_spans.extend(right_spans);
    *spans = left_spans;
    normalize_spans(spans);
}

fn make_span_text_format(
    sp: &rona_core::TextSpan,
    normal_fam: &egui::FontFamily,
    bold_fam: &egui::FontFamily,
) -> egui::text::TextFormat {
    let is_bold = sp.font_weight.unwrap_or(400) >= 600;
    let fill_col = sp
        .fill
        .as_ref()
        .and_then(|b| match b {
            rona_core::Bindable::Static(p) => parse_hex_color32_opt(p.primary_hex()),
            rona_core::Bindable::Input { fallback, .. } => {
                parse_hex_color32_opt(fallback.primary_hex())
            }
        })
        .unwrap_or(if is_bold { Color32::WHITE } else { theme::FOREGROUND });
    let bg_col = sp
        .highlight
        .as_deref()
        .and_then(parse_hex_color32_opt)
        .unwrap_or(Color32::TRANSPARENT);

    egui::text::TextFormat {
        font_id: egui::FontId::new(
            12.5,
            if is_bold { bold_fam.clone() } else { normal_fam.clone() },
        ),
        color: fill_col,
        italics: sp.italic,
        underline: if sp.underline {
            Stroke::new(1.0, fill_col)
        } else {
            Stroke::NONE
        },
        strikethrough: if sp.strikethrough {
            Stroke::new(1.0, fill_col)
        } else {
            Stroke::NONE
        },
        background: bg_col,
        ..Default::default()
    }
}

fn append_with_script_highlight(
    job: &mut egui::text::LayoutJob,
    slice: &str,
    base_fmt: egui::text::TextFormat,
) {
    let mut rest = slice;
    while let Some(st) = rest.find("{{") {
        if st > 0 {
            job.append(&rest[..st], 0.0, base_fmt.clone());
        }
        let after = &rest[st + 2..];
        if let Some(en) = after.find("}}") {
            let expr_tok = &rest[st..st + 2 + en + 2];
            let mut expr_fmt = base_fmt.clone();
            expr_fmt.font_id = egui::FontId::monospace(11.5);
            expr_fmt.color = Color32::from_rgb(0x56, 0xB6, 0xC2);
            expr_fmt.background = Color32::from_rgba_unmultiplied(0x56, 0xB6, 0xC2, 28);
            job.append(expr_tok, 0.0, expr_fmt);
            rest = &after[en + 2..];
        } else {
            job.append(&rest[st..], 0.0, base_fmt.clone());
            rest = "";
            break;
        }
    }
    if !rest.is_empty() {
        job.append(rest, 0.0, base_fmt);
    }
}

/// Layouter WYSIWYG stabil: selalu merender tepat `live_text` (1:1 panjang byte dengan TextEdit
/// bahkan di tengah ketikan) menggunakan style dari `spans` dan font static Bold OS.
fn layout_pure_spans_wysiwyg(
    ctx: &egui::Context,
    live_text: &str,
    spans: &[rona_core::TextSpan],
    wrap_width: f32,
) -> egui::text::LayoutJob {
    let mut job = egui::text::LayoutJob::default();
    job.wrap.max_width = wrap_width;
    if live_text.is_empty() {
        return job;
    }

    let normal_fam = egui::FontFamily::Proportional;
    let bold_fam = theme::ui_bold_font_family(ctx);

    let char_bytes: Vec<usize> = live_text.char_indices().map(|(b, _)| b).collect();
    let total_chars = char_bytes.len();
    let byte_at = |c_idx: usize| -> usize {
        if c_idx >= total_chars {
            live_text.len()
        } else {
            char_bytes[c_idx]
        }
    };

    let mut cur_char = 0usize;
    let mut last_fmt = spans
        .last()
        .map(|sp| make_span_text_format(sp, &normal_fam, &bold_fam))
        .unwrap_or_else(|| {
            make_span_text_format(&rona_core::TextSpan::plain(""), &normal_fam, &bold_fam)
        });

    for sp in spans {
        if cur_char >= total_chars {
            break;
        }
        let sp_len = span_text_str(sp).chars().count();
        if sp_len == 0 {
            continue;
        }
        let end_char = (cur_char + sp_len).min(total_chars);
        let fmt = make_span_text_format(sp, &normal_fam, &bold_fam);
        let slice = &live_text[byte_at(cur_char)..byte_at(end_char)];
        append_with_script_highlight(&mut job, slice, fmt.clone());
        last_fmt = fmt;
        cur_char = end_char;
    }

    if cur_char < total_chars {
        let tail = &live_text[byte_at(cur_char)..];
        append_with_script_highlight(&mut job, tail, last_fmt);
    }

    job
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum RichListKind {
    Bullet,
    Numbered,
}

fn strip_rich_list_prefix(line: &str) -> (&str, Option<RichListKind>) {
    if let Some(rest) = line.strip_prefix("• ") {
        return (rest, Some(RichListKind::Bullet));
    }
    let bytes = line.as_bytes();
    let mut digits = 0usize;
    while digits < bytes.len() && bytes[digits].is_ascii_digit() {
        digits += 1;
    }
    if digits > 0 && bytes.get(digits) == Some(&b'.') && bytes.get(digits + 1) == Some(&b' ') {
        return (&line[digits + 2..], Some(RichListKind::Numbered));
    }
    (line, None)
}

/// Editor Rich Text WYSIWYG murni berbasis `Vec<rona_core::TextSpan>` (0% Markdown)
/// dengan toolbar ikon SVG asli, status aktif real-time, pop-up warna tema, dan pemulihan seleksi/fokus.
pub fn rich_text_spans_editor(
    ui: &mut egui::Ui,
    id_salt: impl std::hash::Hash + Copy + std::fmt::Debug,
    label: &str,
    spans: &mut Vec<rona_core::TextSpan>,
    features: &rona_core::RichTextFeatures,
    width: f32,
) -> bool {
    let mut changed = false;
    let ed_id = ui.scope_id().with(("rona_rich_span_ed", id_salt));
    let sel_id = ed_id.with("sel_range");
    let color_open_id = ed_id.with("color_popup_open");

    if spans.is_empty() {
        spans.push(rona_core::TextSpan::plain(""));
    }

    let mut flat_text: String = spans.iter().map(span_text_str).collect();
    let total_chars = flat_text.chars().count();

    let has_editor_focus = ui.memory(|m| m.has_focus(ed_id));
    let live_sel = egui::TextEdit::load_state(ui.ctx(), ed_id)
        .and_then(|st| st.cursor.char_range())
        .map(|cr| (usize::from(cr.primary.index), usize::from(cr.secondary.index)));
    let stored_sel = ui.ctx().data(|d| d.get_temp::<(usize, usize)>(sel_id));
    let resolved_sel = if has_editor_focus {
        live_sel.or(stored_sel)
    } else {
        match (stored_sel, live_sel) {
            (Some((sa, sb)), _) if sa != sb => Some((sa, sb)),
            (_, Some(l)) => Some(l),
            (Some(s), None) => Some(s),
            (None, None) => None,
        }
    };
    let (sel_lo, sel_hi) = resolved_sel
        .map(|(a, b)| (a.min(b).min(total_chars), a.max(b).min(total_chars)))
        .unwrap_or((total_chars, total_chars));

    // Deteksi status aktif pada rentang seleksi/kursor saat ini untuk menyorot tombol toolbar
    let sel_spans: Vec<&rona_core::TextSpan> = {
        let mut out = Vec::new();
        let mut acc = 0usize;
        for sp in spans.iter() {
            let len = span_text_str(sp).chars().count();
            let s0 = acc;
            let s1 = acc + len;
            if sel_lo < sel_hi {
                if s1 > sel_lo && s0 < sel_hi {
                    out.push(sp);
                }
            } else if (len > 0 && sel_lo >= s0 && sel_lo <= s1) || (total_chars == 0 && out.is_empty()) {
                out.push(sp);
                break;
            }
            acc = s1;
        }
        out
    };
    let is_bold_active = !sel_spans.is_empty()
        && sel_spans.iter().all(|s| s.font_weight.unwrap_or(400) >= 600);
    let is_italic_active = !sel_spans.is_empty() && sel_spans.iter().all(|s| s.italic);
    let is_underline_active = !sel_spans.is_empty() && sel_spans.iter().all(|s| s.underline);
    let is_strike_active = !sel_spans.is_empty() && sel_spans.iter().all(|s| s.strikethrough);
    let is_highlight_active = !sel_spans.is_empty() && sel_spans.iter().all(|s| s.highlight.is_some());
    let is_color_active = !sel_spans.is_empty() && sel_spans.iter().all(|s| s.fill.is_some());

    let (is_bullet_active, is_numbered_active) = if flat_text.is_empty() {
        (false, false)
    } else {
        let chars: Vec<char> = flat_text.chars().collect();
        let l0 = chars[..sel_lo]
            .iter()
            .rposition(|&c| c == '\n')
            .map(|p| p + 1)
            .unwrap_or(0);
        let l1 = chars[sel_hi..]
            .iter()
            .position(|&c| c == '\n')
            .map(|p| sel_hi + p)
            .unwrap_or(chars.len());
        let block: String = chars[l0..l1].iter().collect();
        let lines: Vec<&str> = block.split('\n').collect();
        let all_b = !lines.is_empty()
            && lines.iter().all(|l| strip_rich_list_prefix(l).1 == Some(RichListKind::Bullet));
        let all_n = !lines.is_empty()
            && lines.iter().all(|l| strip_rich_list_prefix(l).1 == Some(RichListKind::Numbered));
        (all_b, all_n)
    };

    enum SpanAction {
        ToggleBold,
        ToggleItalic,
        ToggleUnderline,
        ToggleStrike,
        ToggleHighlight,
        ToggleList(RichListKind),
        ApplyColor(&'static str),
        ClearColor,
    }

    let mut pending: Option<SpanAction> = None;
    let mut color_open = ui
        .ctx()
        .data(|d| d.get_temp::<bool>(color_open_id))
        .unwrap_or(false);
    let mut color_btn_rect: Option<egui::Rect> = None;
    let mut color_btn_clicked = false;

    let has_any_toolbar = features.bold
        || features.italic
        || features.underline
        || features.strikethrough
        || features.highlight
        || features.list
        || features.color;

    let card_w = width.max(140.0);

    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 4.0;
        if !label.is_empty() {
            ui.label(
                RichText::new(label)
                    .size(11.0)
                    .color(theme::MUTED_FOREGROUND),
            );
        }

        egui::Frame::NONE
            .fill(theme::INPUT)
            .stroke(Stroke::new(
                if has_editor_focus { 1.4 } else { 1.0 },
                if has_editor_focus { theme::FORMA_INK } else { theme::BORDER },
            ))
            .corner_radius(CornerRadius::same(theme::RADIUS_MD))
            .show(ui, |ui| {
                ui.set_min_width(card_w);
                ui.set_max_width(card_w);
                ui.spacing_mut().item_spacing.y = 0.0;

                if has_any_toolbar {
                    egui::Frame::NONE
                        .fill(theme::CONTROL_BG)
                        .inner_margin(egui::Margin::symmetric(6, 5))
                        .corner_radius(CornerRadius {
                            nw: theme::RADIUS_MD,
                            ne: theme::RADIUS_MD,
                            sw: 0,
                            se: 0,
                        })
                        .show(ui, |ui| {
                            ui.set_width((card_w - 12.0).max(100.0));
                            ui.horizontal_wrapped(|ui| {
                                ui.spacing_mut().item_spacing = Vec2::new(3.0, 3.0);
                                fn tool_btn(
                                    ui: &mut egui::Ui,
                                    icon: Icon,
                                    tip: &str,
                                    active: bool,
                                ) -> egui::Response {
                                    let (rect, resp) = ui.allocate_exact_size(
                                        Vec2::new(24.0, 22.0),
                                        egui::Sense::click(),
                                    );
                                    let hov = resp.hovered();
                                    let fill = if active {
                                        theme::FORMA_SURFACE
                                    } else if hov {
                                        theme::HOVER_SURFACE
                                    } else {
                                        Color32::TRANSPARENT
                                    };
                                    let stroke = if active {
                                        Stroke::new(1.0, theme::FORMA_INK)
                                    } else if hov {
                                        Stroke::new(1.0, theme::BORDER)
                                    } else {
                                        Stroke::NONE
                                    };
                                    ui.painter().rect(
                                        rect,
                                        CornerRadius::same(theme::RADIUS_SM),
                                        fill,
                                        stroke,
                                        egui::StrokeKind::Inside,
                                    );
                                    let fg = if active {
                                        theme::FORMA_INK
                                    } else if hov {
                                        Color32::WHITE
                                    } else {
                                        theme::MUTED_FOREGROUND
                                    };
                                    icon.image(13.0, fg).paint_at(
                                        ui,
                                        egui::Rect::from_center_size(
                                            rect.center(),
                                            Vec2::splat(13.0),
                                        ),
                                    );
                                    if hov {
                                        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                                    }
                                    resp.on_hover_text(tip)
                                }

                                if features.bold
                                    && tool_btn(ui, Icon::Bold, "Tebal", is_bold_active).clicked()
                                {
                                    pending = Some(SpanAction::ToggleBold);
                                }
                                if features.italic
                                    && tool_btn(ui, Icon::Italic, "Miring", is_italic_active)
                                        .clicked()
                                {
                                    pending = Some(SpanAction::ToggleItalic);
                                }
                                if features.underline
                                    && tool_btn(
                                        ui,
                                        Icon::Underline,
                                        "Garis Bawah",
                                        is_underline_active,
                                    )
                                    .clicked()
                                {
                                    pending = Some(SpanAction::ToggleUnderline);
                                }
                                if features.strikethrough
                                    && tool_btn(
                                        ui,
                                        Icon::Strikethrough,
                                        "Coret",
                                        is_strike_active,
                                    )
                                    .clicked()
                                {
                                    pending = Some(SpanAction::ToggleStrike);
                                }
                                if features.highlight
                                    && tool_btn(
                                        ui,
                                        Icon::Highlighter,
                                        "Sorot",
                                        is_highlight_active,
                                    )
                                    .clicked()
                                {
                                    pending = Some(SpanAction::ToggleHighlight);
                                }
                                if features.list {
                                    if tool_btn(ui, Icon::List, "Daftar Bullet", is_bullet_active)
                                        .clicked()
                                    {
                                        pending = Some(SpanAction::ToggleList(RichListKind::Bullet));
                                    }
                                    if tool_btn(
                                        ui,
                                        Icon::ListOrdered,
                                        "Daftar Bernomor",
                                        is_numbered_active,
                                    )
                                    .clicked()
                                    {
                                        pending =
                                            Some(SpanAction::ToggleList(RichListKind::Numbered));
                                    }
                                }
                                if features.color {
                                    let active = color_open || is_color_active;
                                    let resp = tool_btn(ui, Icon::Palette, "Warna Teks", active);
                                    color_btn_rect = Some(resp.rect);
                                    if resp.clicked() {
                                        color_open = !color_open;
                                        color_btn_clicked = true;
                                        ui.ctx().data_mut(|d| {
                                            d.insert_temp(color_open_id, color_open)
                                        });
                                    }
                                }
                            });
                        });

                    let (div_rect, _) = ui.allocate_exact_size(
                        Vec2::new(card_w, 1.0),
                        egui::Sense::hover(),
                    );
                    ui.painter().rect_filled(div_rect, 0.0, theme::BORDER);
                }

                // Pop-up pemilih warna melayang (identik dengan desain asli)
                if features.color && color_open {
                    if let Some(btn_rect) = color_btn_rect {
                        let popup_pos = egui::Pos2::new(
                            (btn_rect.right() - 124.0).max(4.0),
                            btn_rect.bottom() + 4.0,
                        );
                        let area_resp = egui::Area::new(ed_id.with("color_popup_area"))
                            .order(egui::Order::Foreground)
                            .fixed_pos(popup_pos)
                            .show(ui.ctx(), |ui| {
                                egui::Frame::NONE
                                    .fill(theme::SIDEBAR)
                                    .stroke(Stroke::new(1.0, theme::BORDER))
                                    .corner_radius(CornerRadius::same(theme::RADIUS_MD))
                                    .inner_margin(egui::Margin::same(4))
                                    .show(ui, |ui| {
                                        ui.set_min_width(116.0);
                                        ui.spacing_mut().item_spacing.y = 2.0;

                                        let mut add_theme_color =
                                            |ui: &mut egui::Ui, name: &str, hex: &'static str| {
                                                let rgb = parse_hex_color32_opt(hex)
                                                    .unwrap_or(Color32::WHITE);
                                                let (row_rect, row_resp) = ui.allocate_exact_size(
                                                    Vec2::new(116.0, 22.0),
                                                    egui::Sense::click(),
                                                );
                                                if row_resp.hovered() {
                                                    ui.painter().rect_filled(
                                                        row_rect,
                                                        CornerRadius::same(theme::RADIUS_SM),
                                                        theme::HOVER_SURFACE,
                                                    );
                                                    ui.ctx().set_cursor_icon(
                                                        egui::CursorIcon::PointingHand,
                                                    );
                                                }
                                                let sw_rect = egui::Rect::from_center_size(
                                                    egui::Pos2::new(
                                                        row_rect.left() + 11.0,
                                                        row_rect.center().y,
                                                    ),
                                                    Vec2::splat(10.0),
                                                );
                                                ui.painter().rect(
                                                    sw_rect,
                                                    CornerRadius::same(3),
                                                    rgb,
                                                    Stroke::new(1.0, theme::BORDER),
                                                    egui::StrokeKind::Inside,
                                                );
                                                ui.painter().text(
                                                    egui::Pos2::new(
                                                        row_rect.left() + 23.0,
                                                        row_rect.center().y,
                                                    ),
                                                    egui::Align2::LEFT_CENTER,
                                                    name,
                                                    egui::FontId::proportional(11.0),
                                                    theme::FOREGROUND,
                                                );
                                                if row_resp.clicked() {
                                                    pending = Some(SpanAction::ApplyColor(hex));
                                                    color_open = false;
                                                    ui.ctx().data_mut(|d| {
                                                        d.insert_temp(color_open_id, false)
                                                    });
                                                }
                                            };

                                        for pal in rona_files::COLOR_PALETTES {
                                            add_theme_color(ui, pal.label, pal.accent);
                                        }
                                        add_theme_color(ui, "Putih", "#FFFFFF");
                                        add_theme_color(ui, "Gelap", "#1C1917");

                                        let (sep_rect, _) = ui.allocate_exact_size(
                                            Vec2::new(116.0, 1.0),
                                            egui::Sense::hover(),
                                        );
                                        ui.painter().rect_filled(sep_rect, 0.0, theme::BORDER);

                                        let (rst_rect, rst_resp) = ui.allocate_exact_size(
                                            Vec2::new(116.0, 21.0),
                                            egui::Sense::click(),
                                        );
                                        if rst_resp.hovered() {
                                            ui.painter().rect_filled(
                                                rst_rect,
                                                CornerRadius::same(theme::RADIUS_SM),
                                                theme::HOVER_SURFACE,
                                            );
                                            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                                        }
                                        ui.painter().text(
                                            egui::Pos2::new(
                                                rst_rect.left() + 8.0,
                                                rst_rect.center().y,
                                            ),
                                            egui::Align2::LEFT_CENTER,
                                            "Hapus Warna",
                                            egui::FontId::proportional(11.0),
                                            theme::MUTED_FOREGROUND,
                                        );
                                        if rst_resp.clicked() {
                                            pending = Some(SpanAction::ClearColor);
                                            color_open = false;
                                            ui.ctx().data_mut(|d| {
                                                d.insert_temp(color_open_id, false)
                                            });
                                        }
                                    });
                            });
                        if ui.input(|i| i.key_pressed(egui::Key::Escape))
                            || (!color_btn_clicked
                                && ui.input(|i| i.pointer.any_pressed())
                                && !area_resp.response.rect.contains(
                                    ui.input(|i| i.pointer.interact_pos().unwrap_or_default()),
                                ))
                        {
                            ui.ctx().data_mut(|d| d.insert_temp(color_open_id, false));
                        }
                    }
                }

                // Terapkan aksi toolbar langsung pada `Vec<TextSpan>` + simpan seleksi untuk dipulihkan
                let mut restore_sel: Option<(usize, usize)> = None;
                if let Some(act) = pending {
                    match act {
                        SpanAction::ToggleList(kind) => {
                            let new_flat = if flat_text.is_empty() {
                                let res = match kind {
                                    RichListKind::Bullet => "• ".to_string(),
                                    RichListKind::Numbered => "1. ".to_string(),
                                };
                                let end = res.chars().count();
                                restore_sel = Some((end, end));
                                res
                            } else {
                                let chars: Vec<char> = flat_text.chars().collect();
                                let line_start = chars[..sel_lo]
                                    .iter()
                                    .rposition(|&c| c == '\n')
                                    .map(|p| p + 1)
                                    .unwrap_or(0);
                                let line_end = chars[sel_hi..]
                                    .iter()
                                    .position(|&c| c == '\n')
                                    .map(|p| sel_hi + p)
                                    .unwrap_or(chars.len());
                                let before: String = chars[..line_start].iter().collect();
                                let block: String = chars[line_start..line_end].iter().collect();
                                let after: String = chars[line_end..].iter().collect();
                                let lines: Vec<&str> = block.split('\n').collect();
                                let all_same = !lines.is_empty()
                                    && lines.iter().all(|l| strip_rich_list_prefix(l).1 == Some(kind));
                                let transformed: String = lines
                                    .iter()
                                    .enumerate()
                                    .map(|(idx, line)| {
                                        let (clean, _) = strip_rich_list_prefix(line);
                                        if all_same {
                                            clean.to_string()
                                        } else {
                                            match kind {
                                                RichListKind::Bullet => format!("• {clean}"),
                                                RichListKind::Numbered => {
                                                    format!("{}. {clean}", idx + 1)
                                                }
                                            }
                                        }
                                    })
                                    .collect::<Vec<_>>()
                                    .join("\n");
                                let new_end = line_start + transformed.chars().count();
                                if sel_lo < sel_hi {
                                    restore_sel = Some((line_start, new_end));
                                } else {
                                    restore_sel = Some((new_end, new_end));
                                }
                                format!("{before}{transformed}{after}")
                            };
                            apply_flat_text_diff_to_spans(spans, &flat_text, &new_flat);
                            flat_text = new_flat;
                            changed = true;
                        }
                        other => {
                            let (lo, hi) = if sel_lo < sel_hi {
                                (sel_lo, sel_hi)
                            } else {
                                (0, total_chars)
                            };
                            let target_indices: Vec<usize> = if lo < hi {
                                split_spans_at_char(spans, lo);
                                split_spans_at_char(spans, hi);
                                let mut acc = 0usize;
                                let mut idxs = Vec::new();
                                for (idx, sp) in spans.iter().enumerate() {
                                    let len = span_text_str(sp).chars().count();
                                    let s0 = acc;
                                    let s1 = acc + len;
                                    if s0 >= lo && s1 <= hi && len > 0 {
                                        idxs.push(idx);
                                    }
                                    acc = s1;
                                }
                                idxs
                            } else if !spans.is_empty() {
                                vec![0]
                            } else {
                                Vec::new()
                            };
                            if !target_indices.is_empty() {
                                match other {
                                    SpanAction::ToggleBold => {
                                        let all_on = target_indices
                                            .iter()
                                            .all(|&i| spans[i].font_weight.unwrap_or(400) >= 600);
                                        for i in target_indices {
                                            spans[i].font_weight =
                                                if all_on { None } else { Some(700) };
                                        }
                                    }
                                    SpanAction::ToggleItalic => {
                                        let all_on =
                                            target_indices.iter().all(|&i| spans[i].italic);
                                        for i in target_indices {
                                            spans[i].italic = !all_on;
                                        }
                                    }
                                    SpanAction::ToggleUnderline => {
                                        let all_on =
                                            target_indices.iter().all(|&i| spans[i].underline);
                                        for i in target_indices {
                                            spans[i].underline = !all_on;
                                        }
                                    }
                                    SpanAction::ToggleStrike => {
                                        let all_on = target_indices
                                            .iter()
                                            .all(|&i| spans[i].strikethrough);
                                        for i in target_indices {
                                            spans[i].strikethrough = !all_on;
                                        }
                                    }
                                    SpanAction::ToggleHighlight => {
                                        let all_on = target_indices
                                            .iter()
                                            .all(|&i| spans[i].highlight.is_some());
                                        for i in target_indices {
                                            spans[i].highlight = if all_on {
                                                None
                                            } else {
                                                Some("#F59E0B55".to_string())
                                            };
                                        }
                                    }
                                    SpanAction::ApplyColor(hex) => {
                                        for i in target_indices {
                                            spans[i].fill = Some(rona_core::Bindable::Static(
                                                rona_core::Paint::Solid(hex.to_string()),
                                            ));
                                        }
                                    }
                                    SpanAction::ClearColor => {
                                        for i in target_indices {
                                            spans[i].fill = None;
                                        }
                                    }
                                    SpanAction::ToggleList(_) => {}
                                }
                                normalize_spans(spans);
                                // Pertahankan seleksi jika user memang menyeleksi rentang;
                                // jika hanya kursor tanpa seleksi, jangan auto-select seluruh teks.
                                restore_sel = Some((sel_lo, sel_hi));
                                changed = true;
                            }
                        }
                    }
                }

                // Area TextEdit borderless yang menyatu di dalam kartu
                egui::Frame::NONE
                    .inner_margin(egui::Margin::symmetric(8, 6))
                    .show(ui, |ui| {
                        ui.visuals_mut().text_cursor.blink = true;
                        ui.visuals_mut().text_cursor.stroke = Stroke::new(1.6, theme::FORMA_INK);
                        let before_edit_flat = flat_text.clone();
                        let spans_snapshot = spans.clone();
                        let mut layouter =
                            |ui: &egui::Ui, string: &dyn egui::TextBuffer, wrap_width: f32| {
                                let job = layout_pure_spans_wysiwyg(
                                    ui.ctx(),
                                    string.as_str(),
                                    &spans_snapshot,
                                    wrap_width,
                                );
                                ui.fonts_mut(|f| f.layout_job(job))
                            };
                        let mut out = egui::TextEdit::multiline(&mut flat_text)
                            .id(ed_id)
                            .frame(egui::Frame::NONE)
                            .layouter(&mut layouter)
                            .hint_text("Ketik teks di sini...")
                            .desired_rows(3)
                            .desired_width((card_w - 16.0).max(100.0))
                            .show(ui);

                        if let Some((n_lo, n_hi)) = restore_sel {
                            out.state.cursor.set_char_range(Some(
                                egui::text::CCursorRange::two(
                                    egui::text::CCursor::new(n_lo),
                                    egui::text::CCursor::new(n_hi),
                                ),
                            ));
                            out.state.store(ui.ctx(), out.response.id);
                            out.response.request_focus();
                            ui.ctx().data_mut(|d| d.insert_temp(sel_id, (n_lo, n_hi)));
                        } else if out.response.has_focus() {
                            if let Some(cr) = out.cursor_range {
                                let p: usize = cr.primary.index.into();
                                let s: usize = cr.secondary.index.into();
                                ui.ctx().data_mut(|d| d.insert_temp(sel_id, (p, s)));
                            }
                        }

                        if out.response.changed() {
                            apply_flat_text_diff_to_spans(spans, &before_edit_flat, &flat_text);
                            changed = true;
                        }
                    });
            });
    });

    changed
}

/// Hasil interaksi pemilih aset media visual bersama (Forma & Reel).
pub enum AssetPickerOutcome {
    Selected(String),
    PickFile,
    PasteClipboard,
}

fn picker_icon_btn(
    ui: &mut egui::Ui,
    icon: Icon,
    active: bool,
    tip: &str,
) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(24.0, 22.0), egui::Sense::click());
    let hov = resp.hovered();
    let fill = if active {
        theme::ACCENT_ACTIVE
    } else if hov {
        theme::HOVER_SURFACE
    } else {
        theme::INPUT
    };
    let stroke = if active {
        Stroke::new(1.0, theme::PRIMARY)
    } else if hov {
        Stroke::new(1.0, theme::BORDER_HOVER)
    } else {
        Stroke::new(1.0, theme::BORDER)
    };
    ui.painter().rect(
        rect,
        CornerRadius::same(theme::RADIUS_SM),
        fill,
        stroke,
        egui::StrokeKind::Inside,
    );
    let fg = if active {
        Color32::WHITE
    } else if hov {
        Color32::WHITE
    } else {
        theme::MUTED_FOREGROUND
    };
    icon.image(13.0, fg).paint_at(
        ui,
        egui::Rect::from_center_size(rect.center(), Vec2::splat(13.0)),
    );
    if hov {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    resp.on_hover_text(tip)
}

fn paint_cover_thumbnail(
    ui: &mut egui::Ui,
    rect: egui::Rect,
    tex: Option<&egui::TextureHandle>,
    fallback_kind: Option<rona_core::AssetKind>,
    corner_radius: u8,
) {
    ui.painter()
        .rect_filled(rect, CornerRadius::same(corner_radius), theme::INPUT);
    if let Some(tex) = tex {
        let tex_size = tex.size_vec2();
        let src_aspect = (tex_size.x / tex_size.y.max(1.0)).max(0.01);
        let uv = if src_aspect > 1.0 {
            let w = 1.0 / src_aspect;
            let x0 = (1.0 - w) * 0.5;
            egui::Rect::from_min_max(egui::pos2(x0, 0.0), egui::pos2(x0 + w, 1.0))
        } else {
            let h = src_aspect;
            let y0 = (1.0 - h) * 0.5;
            egui::Rect::from_min_max(egui::pos2(0.0, y0), egui::pos2(1.0, y0 + h))
        };
        egui::Image::new((tex.id(), rect.size()))
            .uv(uv)
            .corner_radius(CornerRadius::same(corner_radius))
            .paint_at(ui, rect);
    } else {
        let ic = match fallback_kind {
            Some(rona_core::AssetKind::Video) => Icon::Video,
            Some(rona_core::AssetKind::Audio) => Icon::Music,
            Some(rona_core::AssetKind::Font) => Icon::Font,
            _ => Icon::Image,
        };
        let ic_rect = egui::Rect::from_center_size(rect.center(), Vec2::splat(15.0));
        ic.image(15.0, theme::MUTED_FOREGROUND)
            .paint_at(ui, ic_rect);
    }
}

/// Pemilih aset media visual terpadu (dipakai di Forma & Reel) dengan dukungan filter `kinds`.
pub fn visual_asset_picker(
    ui: &mut egui::Ui,
    id_salt: impl std::hash::Hash + Copy + std::fmt::Debug,
    cur_val: &str,
    media_items: &[crate::state::MediaItemUi],
    kinds: &[String],
) -> Option<AssetPickerOutcome> {
    let mut outcome: Option<AssetPickerOutcome> = None;
    let open_id = ui.scope_id().with(("rona_asset_picker_open", id_salt));
    let mut is_open = ui.ctx().data(|d| d.get_temp::<bool>(open_id).unwrap_or(false));

    let allow_paste = kinds.is_empty() || kinds.iter().any(|k| k.eq_ignore_ascii_case("image"));
    let filter_kind = rona_core::InputKind::Asset {
        kinds: kinds.to_vec(),
    };

    let matched_item = media_items
        .iter()
        .find(|m| m.id.to_string() == cur_val || m.title == cur_val);
    let display_title: String = matched_item
        .map(|m| m.title.clone())
        .unwrap_or_else(|| {
            if cur_val.is_empty() {
                "Belum dipilih".to_string()
            } else {
                std::path::Path::new(cur_val)
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or(cur_val)
                    .to_string()
            }
        });

    let avail_w = ui.available_width().max(140.0);
    egui::Frame::NONE
        .fill(theme::CARD)
        .stroke(Stroke::new(
            1.0,
            if is_open { theme::PRIMARY } else { theme::BORDER },
        ))
        .corner_radius(CornerRadius::same(theme::RADIUS_MD))
        .inner_margin(egui::Margin::symmetric(7, 6))
        .show(ui, |ui| {
            ui.set_width((avail_w - 14.0).max(120.0));
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 7.0;

                // Thumbnail 34x34
                let (thumb_rect, thumb_resp) =
                    ui.allocate_exact_size(Vec2::splat(34.0), egui::Sense::click());
                paint_cover_thumbnail(
                    ui,
                    thumb_rect,
                    matched_item.and_then(|m| m.thumbnail.as_ref()),
                    matched_item.map(|m| m.kind),
                    theme::RADIUS_SM,
                );
                if thumb_resp.on_hover_text("Buka daftar aset").clicked() {
                    is_open = !is_open;
                }

                // Judul & sub-label di tengah
                let btn_count = 2.0 + if allow_paste { 1.0 } else { 0.0 } + if cur_val.is_empty() { 0.0 } else { 1.0 };
                let right_reserved = btn_count * 27.0 + 4.0;
                let max_lbl_w = (ui.available_width() - right_reserved).max(40.0);
                ui.allocate_ui_with_layout(
                    Vec2::new(max_lbl_w, 34.0),
                    egui::Layout::top_down(egui::Align::Min),
                    |ui| {
                        ui.set_max_width(max_lbl_w);
                        ui.spacing_mut().item_spacing.y = 2.0;
                        let lbl_resp = ui.add(
                            egui::Label::new(
                                RichText::new(&display_title)
                                    .size(11.0)
                                    .color(if cur_val.is_empty() {
                                        theme::MUTED_FOREGROUND
                                    } else {
                                        theme::FOREGROUND
                                    }),
                            )
                            .truncate()
                            .sense(egui::Sense::click()),
                        );
                        if lbl_resp.clicked() {
                            is_open = !is_open;
                        }
                        let sub_lbl = matched_item.map(|m| m.meta.as_str()).unwrap_or(
                            if cur_val.is_empty() {
                                if kinds.is_empty() {
                                    "Pilih aset atau file"
                                } else {
                                    "Pilih aset sesuai tipe"
                                }
                            } else {
                                "File lokal"
                            },
                        );
                        ui.add(
                            egui::Label::new(
                                RichText::new(sub_lbl)
                                    .size(9.5)
                                    .color(theme::MUTED_FOREGROUND),
                            )
                            .truncate(),
                        );
                    },
                );

                // Tombol aksi ikon-only (kanan ke kiri)
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 3.0;
                    if !cur_val.is_empty()
                        && picker_icon_btn(ui, Icon::Close, false, "Kosongkan media").clicked()
                    {
                        outcome = Some(AssetPickerOutcome::Selected(String::new()));
                    }
                    if allow_paste
                        && picker_icon_btn(ui, Icon::Paste, false, "Tempel gambar dari clipboard")
                            .clicked()
                    {
                        outcome = Some(AssetPickerOutcome::PasteClipboard);
                        is_open = false;
                    }
                    if picker_icon_btn(ui, Icon::Open, false, "Pilih file dari komputer").clicked()
                    {
                        outcome = Some(AssetPickerOutcome::PickFile);
                        is_open = false;
                    }
                    if picker_icon_btn(
                        ui,
                        Icon::Assets,
                        is_open,
                        if is_open {
                            "Tutup daftar aset"
                        } else {
                            "Pilih dari daftar aset proyek"
                        },
                    )
                    .clicked()
                    {
                        is_open = !is_open;
                    }
                });
            });

            if is_open {
                ui.add_space(6.0);
                let filtered: Vec<&crate::state::MediaItemUi> = media_items
                    .iter()
                    .filter(|m| filter_kind.asset_matches(m.kind))
                    .collect();

                if filtered.is_empty() {
                    let empty_msg = match kinds {
                        [k] if k.eq_ignore_ascii_case("video") => {
                            "Belum ada video di proyek. Klik ikon Folder untuk memilih."
                        }
                        [k] if k.eq_ignore_ascii_case("audio") => {
                            "Belum ada audio di proyek. Klik ikon Folder untuk memilih."
                        }
                        [k] if k.eq_ignore_ascii_case("image") => {
                            "Belum ada gambar di proyek. Klik ikon Folder atau Tempel."
                        }
                        _ => "Belum ada aset yang cocok di proyek. Klik ikon Folder.",
                    };
                    ui.label(
                        RichText::new(empty_msg)
                            .size(10.0)
                            .color(theme::MUTED_FOREGROUND),
                    );
                } else {
                    egui::ScrollArea::vertical()
                        .id_salt(("rona_asset_list", id_salt))
                        .max_height(176.0)
                        .show(ui, |ui| {
                            ui.spacing_mut().item_spacing.y = 4.0;
                            let row_w = ui.available_width().max(116.0);
                            for item in filtered {
                                let id_str = item.id.to_string();
                                let is_sel = cur_val == id_str || cur_val == item.title;
                                let (rect, resp) = ui.allocate_exact_size(
                                    Vec2::new(row_w, 44.0),
                                    egui::Sense::click(),
                                );
                                let hov = resp.hovered();
                                ui.painter().rect(
                                    rect,
                                    CornerRadius::same(theme::RADIUS_SM),
                                    if is_sel {
                                        theme::ACCENT_ACTIVE
                                    } else if hov {
                                        theme::CARD_HOVER
                                    } else {
                                        theme::INPUT
                                    },
                                    Stroke::new(
                                        if is_sel { 1.3 } else { 1.0 },
                                        if is_sel {
                                            theme::PRIMARY
                                        } else if hov {
                                            theme::BORDER_HOVER
                                        } else {
                                            theme::BORDER
                                        },
                                    ),
                                    egui::StrokeKind::Inside,
                                );

                                let th_rect = egui::Rect::from_min_size(
                                    rect.min + Vec2::new(5.0, 5.0),
                                    Vec2::splat(34.0),
                                );
                                paint_cover_thumbnail(
                                    ui,
                                    th_rect,
                                    item.thumbnail.as_ref(),
                                    Some(item.kind),
                                    4,
                                );

                                let txt_rect = egui::Rect::from_min_max(
                                    egui::Pos2::new(th_rect.max.x + 8.0, rect.min.y + 4.0),
                                    egui::Pos2::new(rect.max.x - 8.0, rect.max.y - 4.0),
                                );
                                let p_txt = ui.painter_at(txt_rect);
                                p_txt.text(
                                    egui::Pos2::new(txt_rect.min.x, txt_rect.min.y + 10.0),
                                    egui::Align2::LEFT_CENTER,
                                    &item.title,
                                    egui::FontId::proportional(11.0),
                                    if is_sel {
                                        Color32::WHITE
                                    } else {
                                        theme::FOREGROUND
                                    },
                                );
                                p_txt.text(
                                    egui::Pos2::new(txt_rect.min.x, txt_rect.min.y + 26.0),
                                    egui::Align2::LEFT_CENTER,
                                    &item.meta,
                                    egui::FontId::proportional(9.5),
                                    theme::MUTED_FOREGROUND,
                                );

                                if hov {
                                    ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                                }
                                if resp.on_hover_text(&item.title).clicked() {
                                    outcome = Some(AssetPickerOutcome::Selected(id_str));
                                    is_open = false;
                                }
                            }
                        });
                }
            }
        });

    ui.ctx().data_mut(|d| {
        d.insert_temp(open_id, is_open);
    });
    outcome
}

fn vec2_axis_pill(ui: &mut egui::Ui, axis: &str, value: &mut f64, width: f32) -> bool {
    let pill_size = Vec2::new(width, 24.0);
    let bg_idx = ui.painter().add(egui::Shape::Noop);
    let mut changed = false;

    let resp = ui.allocate_ui_with_layout(
        pill_size,
        egui::Layout::left_to_right(egui::Align::Center),
        |ui| {
            ui.set_min_size(pill_size);
            ui.set_max_size(pill_size);
            ui.spacing_mut().item_spacing.x = 0.0;

            draw_unit_badge(ui, axis, UnitPlacement::Start);

            ui.scope(|ui| {
                let visuals = &mut ui.visuals_mut().widgets;
                visuals.inactive.bg_fill = Color32::TRANSPARENT;
                visuals.inactive.weak_bg_fill = Color32::TRANSPARENT;
                visuals.inactive.bg_stroke = Stroke::NONE;
                visuals.hovered.bg_fill = Color32::TRANSPARENT;
                visuals.hovered.weak_bg_fill = Color32::TRANSPARENT;
                visuals.hovered.bg_stroke = Stroke::NONE;
                visuals.active.bg_fill = Color32::TRANSPARENT;
                visuals.active.weak_bg_fill = Color32::TRANSPARENT;
                visuals.active.bg_stroke = Stroke::NONE;

                let dv_w = (width - 22.0).max(28.0);
                let drag = egui::DragValue::new(value)
                    .speed(1.0)
                    .max_decimals(2)
                    .min_decimals(0);
                let r = ui.add_sized(Vec2::new(dv_w, 22.0), drag);
                if r.changed() {
                    changed = true;
                }
                r.hovered() || r.has_focus()
            })
            .inner
        },
    );

    let active = resp.inner;
    let rect = resp.response.rect;
    ui.painter().set(
        bg_idx,
        egui::epaint::RectShape::new(
            rect,
            CornerRadius::same(theme::RADIUS_SM),
            theme::INPUT,
            Stroke::new(
                1.0,
                if active {
                    theme::PRIMARY
                } else {
                    theme::BORDER
                },
            ),
            egui::StrokeKind::Inside,
        ),
    );

    changed
}

/// Baris input koordinat `Vec2` (X & Y) rapi sejajar kolom kanan inspector (`theme::INSPECTOR_CONTROL_W`).
pub fn vec2_row(ui: &mut egui::Ui, label: &str, x: &mut f64, y: &mut f64) -> bool {
    let mut changed = false;
    labeled_row(ui, label, |ui| {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            let each_w = ((theme::INSPECTOR_CONTROL_W - 4.0) * 0.5).floor();
            // Right-to-left context di dalam labeled_row: urutan push Y dulu lalu X agar tampil [X | Y]
            if vec2_axis_pill(ui, "Y", y, each_w) {
                changed = true;
            }
            if vec2_axis_pill(ui, "X", x, each_w) {
                changed = true;
            }
        });
    });
    changed
}

/// Membuka dialog pemilih file OS yang difilter sesuai `kinds` (`image`, `video`, `audio`, atau semua).
pub fn pick_asset_file_dialog(kinds: &[String]) -> Option<std::path::PathBuf> {
    let mut exts: Vec<&str> = Vec::new();
    let has = |target: &str| kinds.is_empty() || kinds.iter().any(|k| k.eq_ignore_ascii_case(target));
    if has("image") {
        exts.extend(["png", "jpg", "jpeg", "webp", "bmp", "gif"]);
    }
    if has("video") {
        exts.extend(["mp4", "mov", "mkv", "webm", "avi"]);
    }
    if has("audio") {
        exts.extend(["mp3", "wav", "ogg", "m4a", "aac", "flac"]);
    }
    if has("font") && !kinds.is_empty() {
        exts.extend(["ttf", "otf", "woff", "woff2"]);
    }
    let title = match kinds {
        [k] if k.eq_ignore_ascii_case("image") => "Pilih Gambar",
        [k] if k.eq_ignore_ascii_case("video") => "Pilih Video",
        [k] if k.eq_ignore_ascii_case("audio") => "Pilih Audio",
        [k] if k.eq_ignore_ascii_case("font") => "Pilih Font",
        _ => "Pilih File Aset",
    };
    let mut dlg = rfd::FileDialog::new().set_title(title);
    if !exts.is_empty() {
        dlg = dlg.add_filter("Aset", &exts);
    }
    dlg.pick_file()
}
