use crate::components::icons::Icon;
use crate::theme;
use egui::{Color32, CornerRadius, Margin, RichText, Stroke, Vec2};
use std::hash::Hash;

/// Kontainer Panel kiri standar (lebar 310px, background `SIDEBAR`, header 48px dengan tombol tutup `x`).
pub fn panel(
    ui: &mut egui::Ui,
    id: &'static str,
    title: &str,
    on_close: &mut bool,
    add_contents: impl FnOnce(&mut egui::Ui),
) {
    let resp = egui::Panel::left(id)
        .exact_size(310.0)
        .resizable(false)
        .show_separator_line(false)
        .frame(egui::Frame::NONE.fill(theme::SIDEBAR).inner_margin(Margin::same(0)))
        .show(ui, |ui| {
            panel_body(ui, title, on_close, add_contents);
        });
    theme::draw_panel_border(ui.ctx(), &resp.response, theme::EdgeSide::Right);
}

/// Kontainer Panel kanan standar (Inspector / Properti).
pub fn panel_right(
    ui: &mut egui::Ui,
    id: &'static str,
    title: &str,
    width: f32,
    add_contents: impl FnOnce(&mut egui::Ui),
) {
    let resp = egui::Panel::right(id)
        .exact_size(width)
        .resizable(false)
        .show_separator_line(false)
        .frame(egui::Frame::NONE.fill(theme::SIDEBAR).inner_margin(Margin::same(0)))
        .show(ui, |ui| {
            let (header_rect, _) =
                ui.allocate_exact_size(Vec2::new(ui.available_width(), 48.0), egui::Sense::hover());
            ui.painter_at(header_rect).text(
                egui::pos2(header_rect.min.x + 16.0, header_rect.center().y),
                egui::Align2::LEFT_CENTER,
                title,
                egui::FontId::proportional(14.0),
                theme::FOREGROUND,
            );
            add_contents(ui);
        });
    theme::draw_panel_border(ui.ctx(), &resp.response, theme::EdgeSide::Left);
}

/// Isi Panel dengan header 48px dan tombol tutup `x`.
pub fn panel_body(
    ui: &mut egui::Ui,
    title: &str,
    on_close: &mut bool,
    add_contents: impl FnOnce(&mut egui::Ui),
) {
    let (header_rect, _) =
        ui.allocate_exact_size(Vec2::new(ui.available_width(), 48.0), egui::Sense::hover());

    let hp = ui.painter_at(header_rect);
    hp.text(
        egui::pos2(header_rect.min.x + 16.0, header_rect.center().y),
        egui::Align2::LEFT_CENTER,
        title,
        egui::FontId::proportional(14.0),
        theme::FOREGROUND,
    );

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

    add_contents(ui);
}

/// Judul konsisten untuk sub-bagian atau header di dalam panel.
pub fn panel_title(ui: &mut egui::Ui, title: &str) {
    ui.label(
        RichText::new(title)
            .size(12.0)
            .strong()
            .color(theme::FOREGROUND),
    );
}

/// Header melayang di bagian atas panel (tidak ikut ter-scroll).
pub fn panel_header(ui: &mut egui::Ui, add_contents: impl FnOnce(&mut egui::Ui)) {
    let resp = egui::Frame::NONE
        .fill(theme::SIDEBAR)
        .inner_margin(Margin::symmetric(14, 10))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            add_contents(ui);
        });
    let r = resp.response.rect;
    ui.painter().line_segment(
        [r.left_bottom(), r.right_bottom()],
        Stroke::new(1.0, theme::BORDER),
    );
}

/// Header melayang dengan tab menempel tepat di garis batas bawah (tanpa garis berlapis).
pub fn panel_header_tabs(
    ui: &mut egui::Ui,
    tabs_id: impl Hash + std::fmt::Debug,
    add_header: impl FnOnce(&mut egui::Ui),
    add_tabs: impl FnOnce(&mut egui::Ui),
) {
    egui::Frame::NONE
        .fill(theme::SIDEBAR)
        .inner_margin(Margin {
            left: 14,
            right: 14,
            top: 10,
            bottom: 0,
        })
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            add_header(ui);
            ui.add_space(6.0);
        });
    panel_tabs(ui, tabs_id, add_tabs);
}

/// Footer melayang di bagian bawah panel (tidak ikut ter-scroll).
/// Panggil sebelum `panel_content` agar ruang bawah otomatis dipesan.
pub fn panel_footer(
    ui: &mut egui::Ui,
    id: impl Hash + std::fmt::Debug,
    add_contents: impl FnOnce(&mut egui::Ui),
) {
    let resp = egui::Panel::bottom(ui.id().with(id))
        .show_separator_line(false)
        .frame(
            egui::Frame::NONE
                .fill(theme::SIDEBAR)
                .inner_margin(Margin::symmetric(14, 10)),
        )
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            add_contents(ui);
        });
    let r = resp.response.rect;
    ui.painter().line_segment(
        [r.left_top(), r.right_top()],
        Stroke::new(1.0, theme::BORDER),
    );
}

/// Area isi panel yang dapat di-scroll secara vertikal.
pub fn panel_content(
    ui: &mut egui::Ui,
    id_salt: impl Hash + std::fmt::Debug,
    add_contents: impl FnOnce(&mut egui::Ui, f32),
) {
    egui::Frame::NONE
        .inner_margin(Margin::symmetric(14, 12))
        .show(ui, |ui| {
            egui::ScrollArea::vertical()
                .id_salt(id_salt)
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    let avail_w = ui.available_width().max(180.0);
                    ui.set_width(avail_w);
                    ui.spacing_mut().item_spacing.y = 10.0;
                    add_contents(ui, avail_w);
                });
        });
}

/// Kontainer tab sederhana khusus panel dengan scroll horizontal tak terlihat & garis batas bawah tunggal.
pub fn panel_tabs(
    ui: &mut egui::Ui,
    id_salt: impl Hash + std::fmt::Debug,
    add_contents: impl FnOnce(&mut egui::Ui),
) {
    let full_w = ui.available_width();
    let resp = egui::Frame::NONE
        .fill(theme::SIDEBAR)
        .inner_margin(Margin {
            left: 14,
            right: 14,
            top: 0,
            bottom: 0,
        })
        .show(ui, |ui| {
            ui.set_width((full_w - 28.0).max(100.0));
            egui::ScrollArea::horizontal()
                .id_salt(id_salt)
                .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 14.0;
                        add_contents(ui);
                    });
                });
        });
    let r = resp.response.rect;
    ui.painter().line_segment(
        [r.left_bottom(), r.right_bottom()],
        Stroke::new(1.0, theme::BORDER),
    );
}

/// Item tab panel sederhana (opsional ikon); tab aktif ditandai dengan garis bawah tepat di batas panel.
pub fn panel_tab(ui: &mut egui::Ui, icon: Option<Icon>, label: &str, active: bool) -> bool {
    let font_id = egui::FontId::proportional(12.0);
    let galley = ui.painter().layout_no_wrap(
        label.to_string(),
        font_id.clone(),
        if active {
            theme::FOREGROUND
        } else {
            theme::MUTED_FOREGROUND
        },
    );
    let icon_space = if icon.is_some() { 18.0 } else { 0.0 };
    let desired = Vec2::new(galley.size().x + icon_space + 8.0, 30.0);
    let (rect, resp) = ui.allocate_exact_size(desired, egui::Sense::click());
    let hovered = resp.hovered();

    let text_col = if active {
        theme::FOREGROUND
    } else if hovered {
        Color32::from_rgb(0xd4, 0xd4, 0xd8)
    } else {
        theme::MUTED_FOREGROUND
    };

    let mut text_x = rect.min.x + 4.0;
    if let Some(ic) = icon {
        let icon_rect = egui::Rect::from_center_size(
            egui::pos2(text_x + 6.5, rect.center().y - 1.0),
            Vec2::splat(13.0),
        );
        ic.image(13.0, text_col).paint_at(ui, icon_rect);
        text_x += 18.0;
    }

    ui.painter().text(
        egui::pos2(text_x, rect.center().y - 1.0),
        egui::Align2::LEFT_CENTER,
        label,
        font_id,
        text_col,
    );

    if active {
        ui.painter().line_segment(
            [
                egui::pos2(rect.min.x, rect.max.y - 1.0),
                egui::pos2(rect.max.x, rect.max.y - 1.0),
            ],
            Stroke::new(2.0, theme::PRIMARY),
        );
    }

    if hovered {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    resp.clicked()
}

/// Section yang dapat dilipat (collapsible) di dalam Panel tanpa kotak card (flat dengan garis pemisah).
/// Header menampilkan judul + chevron (`v` / `›`) dan slot aksi opsional di kanan (mis. tombol Reset).
pub fn panel_section(
    ui: &mut egui::Ui,
    id_salt: impl Hash + std::fmt::Debug,
    title: &str,
    default_open: bool,
    add_header_right: impl FnOnce(&mut egui::Ui),
    add_contents: impl FnOnce(&mut egui::Ui),
) {
    let state_id = ui.id().with(("panel_section_open", id_salt));
    let mut is_open = ui
        .ctx()
        .data(|d| d.get_temp::<bool>(state_id))
        .unwrap_or(default_open);

    egui::Frame::NONE
        .inner_margin(Margin::symmetric(0, 4))
        .show(ui, |ui| {
            ui.set_width(ui.available_width().max(140.0));
            ui.spacing_mut().item_spacing.y = 6.0;

            ui.allocate_ui_with_layout(
                Vec2::new(ui.available_width(), 24.0),
                egui::Layout::left_to_right(egui::Align::Center),
                |ui| {
                    let title_galley = ui.painter().layout_no_wrap(
                        title.to_string(),
                        egui::FontId::proportional(12.5),
                        theme::FOREGROUND,
                    );
                    let toggle_w = (title_galley.size().x + 22.0).min(ui.available_width());
                    let (hdr_rect, hdr_resp) =
                        ui.allocate_exact_size(Vec2::new(toggle_w, 24.0), egui::Sense::click());

                    let text_col = if hdr_resp.hovered() {
                        Color32::WHITE
                    } else {
                        theme::FOREGROUND
                    };
                    ui.painter().text(
                        egui::pos2(hdr_rect.min.x, hdr_rect.center().y),
                        egui::Align2::LEFT_CENTER,
                        title,
                        egui::FontId::proportional(12.5),
                        text_col,
                    );

                    let chev_center = egui::pos2(
                        hdr_rect.min.x + title_galley.size().x + 12.0,
                        hdr_rect.center().y,
                    );
                    let chev_rect = egui::Rect::from_center_size(chev_center, Vec2::splat(13.0));
                    let chev_col = if hdr_resp.hovered() {
                        theme::FOREGROUND
                    } else {
                        theme::MUTED_FOREGROUND
                    };
                    let mut img = Icon::ChevronDown.image(13.0, chev_col);
                    if !is_open {
                        img = img.rotate(-std::f32::consts::FRAC_PI_2, Vec2::splat(0.5));
                    }
                    img.paint_at(ui, chev_rect);

                    if hdr_resp.hovered() {
                        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                    }
                    if hdr_resp.clicked() {
                        is_open = !is_open;
                    }

                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        add_header_right(ui);
                    });
                },
            );

            if is_open {
                ui.add_space(2.0);
                ui.spacing_mut().item_spacing.y = 7.0;
                add_contents(ui);
            }
        });

    let sep_rect = ui.available_rect_before_wrap();
    ui.painter().line_segment(
        [sep_rect.left_top(), sep_rect.right_top()],
        Stroke::new(1.0, theme::BORDER),
    );
    ui.add_space(4.0);

    ui.ctx().data_mut(|d| d.insert_temp(state_id, is_open));
}

/// Kartu section standar di dalam panel (`CARD` + `BORDER` + `RADIUS_MD`).
pub fn section_card(ui: &mut egui::Ui, width: f32, add_contents: impl FnOnce(&mut egui::Ui)) {
    egui::Frame::NONE
        .fill(theme::CARD)
        .stroke(Stroke::new(1.0, theme::BORDER))
        .corner_radius(CornerRadius::same(theme::RADIUS_MD))
        .inner_margin(Margin::same(11))
        .show(ui, |ui| {
            ui.set_width((width - 24.0).max(140.0));
            ui.spacing_mut().item_spacing.y = 8.0;
            add_contents(ui);
        });
}

/// Kotak pencarian standar di dalam panel header.
pub fn search_input(ui: &mut egui::Ui, query: &mut String, hint: &str) -> bool {
    let mut changed = false;
    egui::Frame::NONE
        .fill(theme::INPUT)
        .stroke(Stroke::new(1.0, theme::BORDER))
        .corner_radius(CornerRadius::same(theme::RADIUS_MD))
        .inner_margin(Margin::symmetric(10, 6))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.add(Icon::Search.image(13.0, theme::SUBTLE_FOREGROUND));
                if ui
                    .add(
                        egui::TextEdit::singleline(query)
                            .hint_text(hint)
                            .frame(egui::Frame::NONE)
                            .desired_width(ui.available_width()),
                    )
                    .changed()
                {
                    changed = true;
                }
            });
        });
    changed
}

/// Tampilan keadaan kosong di dalam panel (judul + subjudul opsional).
pub fn empty_state(ui: &mut egui::Ui, avail_w: f32, title: &str, subtitle: Option<&str>) {
    section_card(ui, avail_w, |ui| {
        ui.label(
            RichText::new(title)
                .size(12.0)
                .strong()
                .color(theme::FOREGROUND),
        );
        if let Some(sub) = subtitle {
            ui.label(
                RichText::new(sub)
                    .size(11.0)
                    .color(theme::MUTED_FOREGROUND),
            );
        }
    });
}
