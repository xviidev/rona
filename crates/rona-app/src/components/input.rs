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

/// Layouter WYSIWYG untuk Rich Text di egui:
/// merender teks tebal, miring, garis bawah, coret, sorotan, warna, dan ekspresi `{{...}}`
/// secara visual langsung di dalam TextEdit sambil menyembunyikan simbol markup
/// (mempertahankan 1:1 indeks karakter agar kursor & seleksi tetap presisi).
fn layout_wysiwyg_rich_text(
    ctx: &egui::Context,
    text: &str,
    wrap_width: f32,
) -> egui::text::LayoutJob {
    use egui::text::{LayoutJob, TextFormat};
    let mut job = LayoutJob::default();
    job.wrap.max_width = wrap_width;

    let normal_fam = egui::FontFamily::Proportional;
    let bold_fam = theme::resolve_text_font_family(ctx, "Inter", true);
    let base_size = 12.5_f32;
    let hidden_fmt = TextFormat {
        font_id: egui::FontId::new(0.5, normal_fam.clone()),
        color: Color32::TRANSPARENT,
        ..Default::default()
    };

    let mut bold = false;
    let mut italic = false;
    let mut underline = false;
    let mut strike = false;
    let mut highlight = false;
    let mut color_stack: Vec<Color32> = Vec::new();

    let make_fmt = |bold: bool,
                    italic: bool,
                    underline: bool,
                    strike: bool,
                    highlight: bool,
                    col_opt: Option<Color32>|
     -> TextFormat {
        let col = col_opt.unwrap_or(if bold { Color32::WHITE } else { theme::FOREGROUND });
        TextFormat {
            font_id: egui::FontId::new(
                base_size,
                if bold { bold_fam.clone() } else { normal_fam.clone() },
            ),
            color: col,
            italics: italic,
            underline: if underline {
                Stroke::new(1.0, col)
            } else {
                Stroke::NONE
            },
            strikethrough: if strike {
                Stroke::new(1.0, col)
            } else {
                Stroke::NONE
            },
            background: if highlight {
                Color32::from_rgba_unmultiplied(0xF5, 0x9E, 0x0B, 72)
            } else {
                Color32::TRANSPARENT
            },
            ..Default::default()
        }
    };

    let bytes = text.as_bytes();
    let mut i = 0usize;
    let mut plain_start = 0usize;

    let flush_plain = |job: &mut LayoutJob,
                       s: usize,
                       e: usize,
                       bold: bool,
                       italic: bool,
                       underline: bool,
                       strike: bool,
                       highlight: bool,
                       col_opt: Option<Color32>| {
        if e > s {
            job.append(
                &text[s..e],
                0.0,
                make_fmt(bold, italic, underline, strike, highlight, col_opt),
            );
        }
    };

    while i < bytes.len() {
        let rest = &text[i..];

        // Ekspresi Rona Script `{{...}}` — tampilkan sebagai chip teks cyan yang rapi
        if rest.starts_with("{{") {
            if let Some(end_rel) = rest[2..].find("}}") {
                flush_plain(
                    &mut job,
                    plain_start,
                    i,
                    bold,
                    italic,
                    underline,
                    strike,
                    highlight,
                    color_stack.last().copied(),
                );
                let end = i + 2 + end_rel + 2;
                let expr_fmt = TextFormat {
                    font_id: egui::FontId::monospace(11.5),
                    color: Color32::from_rgb(0x56, 0xB6, 0xC2),
                    background: Color32::from_rgba_unmultiplied(0x56, 0xB6, 0xC2, 28),
                    ..Default::default()
                };
                job.append(&text[i..end], 0.0, expr_fmt);
                i = end;
                plain_start = i;
                continue;
            }
        }

        // `[color=#HEX]` & `[/color]`
        if rest.starts_with("[color=") {
            if let Some(br) = rest.find(']') {
                let hex = &rest[7..br];
                if let Some(col) = parse_hex_color32_opt(hex) {
                    if rest[br + 1..].contains("[/color]") {
                        flush_plain(
                            &mut job,
                            plain_start,
                            i,
                            bold,
                            italic,
                            underline,
                            strike,
                            highlight,
                            color_stack.last().copied(),
                        );
                        job.append(&text[i..i + br + 1], 0.0, hidden_fmt.clone());
                        color_stack.push(col);
                        i += br + 1;
                        plain_start = i;
                        continue;
                    }
                }
            }
        }
        if rest.starts_with("[/color]") && !color_stack.is_empty() {
            flush_plain(
                &mut job,
                plain_start,
                i,
                bold,
                italic,
                underline,
                strike,
                highlight,
                color_stack.last().copied(),
            );
            job.append(&text[i..i + 8], 0.0, hidden_fmt.clone());
            color_stack.pop();
            i += 8;
            plain_start = i;
            continue;
        }

        // Delimiter 2 karakter: **, __, ~~, ==
        let mut matched_delim: Option<(usize, &str)> = None;
        for d in ["**", "__", "~~", "=="] {
            if rest.starts_with(d) {
                let is_open = match d {
                    "**" => bold,
                    "__" => underline,
                    "~~" => strike,
                    "==" => highlight,
                    _ => false,
                };
                if is_open || rest[2..].contains(d) {
                    matched_delim = Some((2, d));
                    break;
                }
            }
        }
        if matched_delim.is_none() && rest.starts_with('*') && !rest.starts_with("**") {
            if italic || rest[1..].contains('*') {
                matched_delim = Some((1, "*"));
            }
        }

        if let Some((len, d)) = matched_delim {
            flush_plain(
                &mut job,
                plain_start,
                i,
                bold,
                italic,
                underline,
                strike,
                highlight,
                color_stack.last().copied(),
            );
            job.append(&text[i..i + len], 0.0, hidden_fmt.clone());
            match d {
                "**" => bold = !bold,
                "*" => italic = !italic,
                "__" => underline = !underline,
                "~~" => strike = !strike,
                "==" => highlight = !highlight,
                _ => {}
            }
            i += len;
            plain_start = i;
            continue;
        }

        let ch_len = rest.chars().next().map(char::len_utf8).unwrap_or(1);
        i += ch_len;
    }

    flush_plain(
        &mut job,
        plain_start,
        bytes.len(),
        bold,
        italic,
        underline,
        strike,
        highlight,
        color_stack.last().copied(),
    );
    job
}

pub fn rich_text_input_editor(
    ui: &mut egui::Ui,
    id_salt: impl std::hash::Hash + std::fmt::Debug,
    label: &str,
    value: &mut String,
    features: &rona_core::RichTextFeatures,
    width: f32,
) -> bool {
    rich_text_input_editor_with_params(ui, id_salt, label, value, features, width, &[])
}

/// Rich text editor terpadu dengan toolbar aktif, toggle format presisi pada teks terseleksi,
/// pemilih warna cepat, dan daftar parameter `{{key}}` opsional (untuk Inspector Teks Forma).
pub fn rich_text_input_editor_with_params(
    ui: &mut egui::Ui,
    id_salt: impl std::hash::Hash + std::fmt::Debug,
    label: &str,
    value: &mut String,
    features: &rona_core::RichTextFeatures,
    width: f32,
    _insert_params: &[(&str, &str)],
) -> bool {
    let mut changed = false;
    let ed_id = ui.scope_id().with(("rona_rich_ed", id_salt));
    let sel_id = ed_id.with("sel_range");
    let color_open_id = ed_id.with("color_popup_open");

    let live_sel = egui::TextEdit::load_state(ui.ctx(), ed_id)
        .and_then(|st| st.cursor.char_range())
        .map(|cr| (usize::from(cr.primary.index), usize::from(cr.secondary.index)));
    let saved_sel = live_sel.or_else(|| ui.ctx().data(|d| d.get_temp::<(usize, usize)>(sel_id)));
    let chars_snapshot: Vec<char> = value.chars().collect();
    let (sel_lo, sel_hi) = saved_sel
        .map(|(a, b)| (a.min(b).min(chars_snapshot.len()), a.max(b).min(chars_snapshot.len())))
        .unwrap_or((chars_snapshot.len(), chars_snapshot.len()));

    let is_wrapped = |open: &str, close: &str| -> bool {
        let prefix: String = chars_snapshot[..sel_lo].iter().collect();
        let mid: String = chars_snapshot[sel_lo..sel_hi].iter().collect();
        let suffix: String = chars_snapshot[sel_hi..].iter().collect();
        if sel_lo < sel_hi {
            (mid.starts_with(open) && mid.ends_with(close) && mid.len() >= open.len() + close.len())
                || (prefix.ends_with(open) && suffix.starts_with(close))
        } else {
            prefix.ends_with(open) && suffix.starts_with(close)
        }
    };

    let is_italic_active = || -> bool {
        let prefix: String = chars_snapshot[..sel_lo].iter().collect();
        let mid: String = chars_snapshot[sel_lo..sel_hi].iter().collect();
        let suffix: String = chars_snapshot[sel_hi..].iter().collect();
        let single_star_edge = (prefix.ends_with('*') && !prefix.ends_with("**"))
            && (suffix.starts_with('*') && !suffix.starts_with("**"));
        let mid_single_star = sel_lo < sel_hi
            && mid.starts_with('*')
            && !mid.starts_with("**")
            && mid.ends_with('*')
            && !mid.ends_with("**")
            && mid.len() >= 2;
        single_star_edge || mid_single_star
    };

    let is_color_active = || -> bool {
        let prefix: String = chars_snapshot[..sel_lo].iter().collect();
        let mid: String = chars_snapshot[sel_lo..sel_hi].iter().collect();
        let suffix: String = chars_snapshot[sel_hi..].iter().collect();
        (mid.starts_with("[color=") && mid.ends_with("[/color]"))
            || (prefix
                .rfind("[color=")
                .is_some_and(|p| prefix[p..].find("[/color]").is_none())
                && suffix.contains("[/color]"))
    };

    enum RichAction {
        ToggleWrap(&'static str, &'static str, &'static str),
        ToggleLinePrefix(&'static str, &'static str),
        ApplyColor(&'static str),
        ClearColor,
    }

    let mut pending: Option<RichAction> = None;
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

        let has_editor_focus = ui.memory(|m| m.has_focus(ed_id));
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
                                let mut tool_btn =
                                    |icon: Icon, tip: &str, active: bool| -> bool {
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
                                        resp.on_hover_text(tip).clicked()
                                    };

                                if features.bold
                                    && tool_btn(
                                        Icon::Bold,
                                        "Tebal (**...**)",
                                        is_wrapped("**", "**"),
                                    )
                                {
                                    pending = Some(RichAction::ToggleWrap("**", "**", "tebal"));
                                }
                                if features.italic
                                    && tool_btn(
                                        Icon::Italic,
                                        "Miring (*...*)",
                                        is_italic_active(),
                                    )
                                {
                                    pending = Some(RichAction::ToggleWrap("*", "*", "miring"));
                                }
                                if features.underline
                                    && tool_btn(
                                        Icon::Underline,
                                        "Garis Bawah (__...__)",
                                        is_wrapped("__", "__"),
                                    )
                                {
                                    pending = Some(RichAction::ToggleWrap("__", "__", "garis"));
                                }
                                if features.strikethrough
                                    && tool_btn(
                                        Icon::Strikethrough,
                                        "Coret (~~...~~)",
                                        is_wrapped("~~", "~~"),
                                    )
                                {
                                    pending = Some(RichAction::ToggleWrap("~~", "~~", "coret"));
                                }
                                if features.highlight
                                    && tool_btn(
                                        Icon::Highlighter,
                                        "Sorot (==...==)",
                                        is_wrapped("==", "=="),
                                    )
                                {
                                    pending = Some(RichAction::ToggleWrap("==", "==", "sorot"));
                                }
                                if features.list {
                                    if tool_btn(Icon::List, "Daftar Bullet (- item)", false) {
                                        pending =
                                            Some(RichAction::ToggleLinePrefix("- ", "Item daftar"));
                                    }
                                    if tool_btn(
                                        Icon::ListOrdered,
                                        "Daftar Bernomor (1. item)",
                                        false,
                                    ) {
                                        pending = Some(RichAction::ToggleLinePrefix(
                                            "1. ",
                                            "Item pertama",
                                        ));
                                    }
                                }
                                if features.color {
                                    let active = color_open || is_color_active();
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
                                    Icon::Palette.image(13.0, fg).paint_at(
                                        ui,
                                        egui::Rect::from_center_size(
                                            rect.center(),
                                            Vec2::splat(13.0),
                                        ),
                                    );
                                    if hov {
                                        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                                    }
                                    color_btn_rect = Some(rect);
                                    if resp.on_hover_text("Warna Teks").clicked() {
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
                                                let rgb = rona_core::parse_hex_rgba(hex)
                                                    .map(|[r, g, b, a]| {
                                                        Color32::from_rgba_unmultiplied(r, g, b, a)
                                                    })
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
                                                    pending = Some(RichAction::ApplyColor(hex));
                                                    color_open = false;
                                                    ui.ctx().data_mut(|d| {
                                                        d.insert_temp(color_open_id, false)
                                                    });
                                                }
                                            };

                                        for pal in rona_core::COLOR_PALETTES {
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
                                            ui.ctx().set_cursor_icon(
                                                egui::CursorIcon::PointingHand,
                                            );
                                        }
                                        ui.painter().text(
                                            egui::Pos2::new(
                                                rst_rect.left() + 8.0,
                                                rst_rect.center().y,
                                            ),
                                            egui::Align2::LEFT_CENTER,
                                            "Reset Warna",
                                            egui::FontId::proportional(10.5),
                                            theme::MUTED_FOREGROUND,
                                        );
                                        if rst_resp.clicked() {
                                            pending = Some(RichAction::ClearColor);
                                            color_open = false;
                                            ui.ctx().data_mut(|d| {
                                                d.insert_temp(color_open_id, false)
                                            });
                                        }
                                    });
                            });
                        if (!color_btn_clicked && area_resp.response.clicked_elsewhere())
                            || ui.input(|i| i.key_pressed(egui::Key::Escape))
                        {
                            color_open = false;
                            ui.ctx()
                                .data_mut(|d| d.insert_temp(color_open_id, false));
                        }
                    }
                }

                if has_editor_focus {
                    ui.input(|i| {
                        if i.modifiers.command || i.modifiers.ctrl {
                            if features.bold && i.key_pressed(egui::Key::B) {
                                pending = Some(RichAction::ToggleWrap("**", "**", "tebal"));
                            } else if features.italic && i.key_pressed(egui::Key::I) {
                                pending = Some(RichAction::ToggleWrap("*", "*", "miring"));
                            } else if features.underline && i.key_pressed(egui::Key::U) {
                                pending = Some(RichAction::ToggleWrap("__", "__", "garis bawah"));
                            }
                        }
                    });
                }

                let mut restore_sel: Option<(usize, usize)> = None;
                if let Some(act) = pending {
                    let chars: Vec<char> = value.chars().collect();
                    let lo = sel_lo.min(chars.len());
                    let hi = sel_hi.min(chars.len());
                    match act {
                        RichAction::ToggleWrap(open, close, sample) => {
                            let open_c = open.chars().count();
                            if lo < hi {
                                // Geser spasi di tepi seleksi keluar dari delimiter agar markup valid & posisi seleksi akurat
                                let mut t_lo = lo;
                                let mut t_hi = hi;
                                while t_lo < t_hi && chars[t_lo].is_whitespace() {
                                    t_lo += 1;
                                }
                                while t_hi > t_lo && chars[t_hi - 1].is_whitespace() {
                                    t_hi -= 1;
                                }
                                let (eff_lo, eff_hi) = if t_lo < t_hi { (t_lo, t_hi) } else { (lo, hi) };
                                let prefix: String = chars[..eff_lo].iter().collect();
                                let mid: String = chars[eff_lo..eff_hi].iter().collect();
                                let suffix: String = chars[eff_hi..].iter().collect();

                                let is_single_star = open == "*" && close == "*";
                                let trailing_stars = prefix.chars().rev().take_while(|&c| c == '*').count();
                                let leading_stars = suffix.chars().take_while(|&c| c == '*').count();
                                let mid_lead_stars = mid.chars().take_while(|&c| c == '*').count();
                                let mid_trail_stars = mid.chars().rev().take_while(|&c| c == '*').count();

                                let mid_already_wrapped = if is_single_star {
                                    mid.len() >= 2 && mid_lead_stars % 2 == 1 && mid_trail_stars % 2 == 1
                                } else {
                                    mid.starts_with(open)
                                        && mid.ends_with(close)
                                        && mid.len() >= open.len() + close.len()
                                };
                                let edge_already_wrapped = if is_single_star {
                                    trailing_stars % 2 == 1 && leading_stars % 2 == 1
                                } else {
                                    prefix.ends_with(open) && suffix.starts_with(close)
                                };

                                if mid_already_wrapped {
                                    let inner = &mid[open.len()..mid.len() - close.len()];
                                    let inner_c = inner.chars().count();
                                    *value = format!("{prefix}{inner}{suffix}");
                                    restore_sel = Some((eff_lo, eff_lo + inner_c));
                                } else if edge_already_wrapped {
                                    let new_prefix = &prefix[..prefix.len() - open.len()];
                                    let new_suffix = &suffix[close.len()..];
                                    let mid_c = mid.chars().count();
                                    *value = format!("{new_prefix}{mid}{new_suffix}");
                                    let new_lo = eff_lo.saturating_sub(open_c);
                                    restore_sel = Some((new_lo, new_lo + mid_c));
                                } else {
                                    let mid_c = mid.chars().count();
                                    *value = format!("{prefix}{open}{mid}{close}{suffix}");
                                    restore_sel = Some((eff_lo + open_c, eff_lo + open_c + mid_c));
                                }
                            } else {
                                let prefix: String = chars[..lo].iter().collect();
                                let suffix: String = chars[hi..].iter().collect();
                                let sample_c = sample.chars().count();
                                *value = format!("{prefix}{open}{sample}{close}{suffix}");
                                restore_sel = Some((lo + open_c, lo + open_c + sample_c));
                            }
                            changed = true;
                        }
                        RichAction::ApplyColor(hex) => {
                            let open = format!("[color={hex}]");
                            let close = "[/color]";
                            let open_c = open.chars().count();
                            let prefix: String = chars[..lo].iter().collect();
                            let mid: String = chars[lo..hi].iter().collect();
                            let suffix: String = chars[hi..].iter().collect();
                            if lo < hi {
                                // Bersihkan tag [color=...]...[/color] lama bila sudah membungkus pilihan
                                let clean_mid =
                                    if mid.starts_with("[color=") && mid.ends_with(close) {
                                        mid.find(']')
                                            .map(|br| &mid[br + 1..mid.len() - close.len()])
                                            .unwrap_or(mid.as_str())
                                    } else {
                                        mid.as_str()
                                    };
                                let inner_c = clean_mid.chars().count();
                                *value = format!("{prefix}{open}{clean_mid}{close}{suffix}");
                                restore_sel = Some((lo + open_c, lo + open_c + inner_c));
                            } else {
                                let sample = "teks";
                                *value = format!("{prefix}{open}{sample}{close}{suffix}");
                                restore_sel = Some((lo + open_c, lo + open_c + sample.chars().count()));
                            }
                            changed = true;
                        }
                        RichAction::ClearColor => {
                            let close = "[/color]";
                            let prefix: String = chars[..lo].iter().collect();
                            let mid: String = chars[lo..hi].iter().collect();
                            let suffix: String = chars[hi..].iter().collect();
                            if mid.starts_with("[color=") && mid.ends_with(close) {
                                if let Some(br) = mid.find(']') {
                                    let inner = &mid[br + 1..mid.len() - close.len()];
                                    let inner_c = inner.chars().count();
                                    *value = format!("{prefix}{inner}{suffix}");
                                    restore_sel = Some((lo, lo + inner_c));
                                    changed = true;
                                }
                            } else if let Some(tag_start) = prefix.rfind("[color=") {
                                if let Some(br_rel) = prefix[tag_start..].find(']') {
                                    if let Some(end_rel) = suffix.find(close) {
                                        let new_prefix = format!(
                                            "{}{}",
                                            &prefix[..tag_start],
                                            &prefix[tag_start + br_rel + 1..]
                                        );
                                        let new_suffix = format!(
                                            "{}{}",
                                            &suffix[..end_rel],
                                            &suffix[end_rel + close.len()..]
                                        );
                                        let removed_c =
                                            prefix[tag_start..tag_start + br_rel + 1]
                                                .chars()
                                                .count();
                                        let mid_c = mid.chars().count();
                                        *value = format!("{new_prefix}{mid}{new_suffix}");
                                        let new_lo = lo.saturating_sub(removed_c);
                                        restore_sel = Some((new_lo, new_lo + mid_c));
                                        changed = true;
                                    }
                                }
                            }
                        }
                        RichAction::ToggleLinePrefix(prefix_str, sample) => {
                            if value.is_empty() {
                                *value = format!("{prefix_str}{sample}");
                                restore_sel = Some((
                                    prefix_str.chars().count(),
                                    value.chars().count(),
                                ));
                            } else {
                                // Temukan awal baris dari `lo` dan akhir baris dari `hi`
                                let line_start = chars[..lo]
                                    .iter()
                                    .rposition(|&c| c == '\n')
                                    .map(|p| p + 1)
                                    .unwrap_or(0);
                                let line_end = chars[hi..]
                                    .iter()
                                    .position(|&c| c == '\n')
                                    .map(|p| hi + p)
                                    .unwrap_or(chars.len());
                                let before: String = chars[..line_start].iter().collect();
                                let block: String = chars[line_start..line_end].iter().collect();
                                let after: String = chars[line_end..].iter().collect();
                                let all_prefixed = block
                                    .lines()
                                    .all(|l| l.trim_start().starts_with(prefix_str));
                                let transformed: String = block
                                    .split('\n')
                                    .enumerate()
                                    .map(|(idx, line)| {
                                        if all_prefixed {
                                            line.strip_prefix(prefix_str)
                                                .unwrap_or(line)
                                                .to_string()
                                        } else if prefix_str == "1. " {
                                            format!("{}. {}", idx + 1, line)
                                        } else {
                                            format!("{prefix_str}{line}")
                                        }
                                    })
                                    .collect::<Vec<_>>()
                                    .join("\n");
                                let new_end = line_start + transformed.chars().count();
                                *value = format!("{before}{transformed}{after}");
                                restore_sel = Some((line_start, new_end));
                            }
                            changed = true;
                        }
                    }
                }

                // Area TextEdit borderless yang menyatu di dalam kartu

                egui::Frame::NONE
                    .inner_margin(egui::Margin::symmetric(8, 6))
                    .show(ui, |ui| {
                        ui.visuals_mut().text_cursor.blink = true;
                        ui.visuals_mut().text_cursor.stroke = Stroke::new(1.6, theme::FORMA_INK);
                        let mut wysiwyg_layouter =
                            |ui: &egui::Ui, string: &dyn egui::TextBuffer, wrap_width: f32| {
                                let job = layout_wysiwyg_rich_text(ui.ctx(), string.as_str(), wrap_width);
                                ui.fonts_mut(|f| f.layout_job(job))
                            };
                        let mut out = egui::TextEdit::multiline(value)
                            .id(ed_id)
                            .frame(egui::Frame::NONE)
                            .layouter(&mut wysiwyg_layouter)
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
                            ui.ctx().request_repaint_after(std::time::Duration::from_millis(250));
                            if let Some(cr) = out.cursor_range {
                                ui.ctx().data_mut(|d| {
                                    d.insert_temp(sel_id, (cr.primary.index, cr.secondary.index))
                                });
                            }
                        }

                        if out.response.changed() {
                            changed = true;
                        }
                    });

            });
    });

    changed
}
