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
            panel_body(ui, title, Some(on_close), add_contents);
        });
    theme::draw_panel_border(ui.ctx(), &resp.response, theme::EdgeSide::Right);
}

/// Kontainer Panel kanan standar (Inspector / Properti), memakai `panel_body` yang sama dengan panel kiri.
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
            let fixed_rect = egui::Rect::from_min_size(
                ui.max_rect().min,
                Vec2::new(width, ui.available_height()),
            );
            let mut child_ui = ui.new_child(
                egui::UiBuilder::new()
                    .max_rect(fixed_rect)
                    .layout(egui::Layout::top_down(egui::Align::Min)),
            );
            child_ui.set_clip_rect(fixed_rect);
            child_ui.set_min_width(width);
            child_ui.set_max_width(width);
            panel_body(&mut child_ui, title, None, add_contents);
            ui.allocate_rect(fixed_rect, egui::Sense::hover());
        });
    theme::draw_panel_border(ui.ctx(), &resp.response, theme::EdgeSide::Left);
}

/// Kontainer Panel kanan standar dengan tombol tutup `x` di header 48px.
pub fn panel_right_closable(
    ui: &mut egui::Ui,
    id: &'static str,
    title: &str,
    width: f32,
    on_close: &mut bool,
    add_contents: impl FnOnce(&mut egui::Ui),
) {
    let resp = egui::Panel::right(id)
        .exact_size(width)
        .resizable(false)
        .show_separator_line(false)
        .frame(egui::Frame::NONE.fill(theme::SIDEBAR).inner_margin(Margin::same(0)))
        .show(ui, |ui| {
            let fixed_rect = egui::Rect::from_min_size(
                ui.max_rect().min,
                Vec2::new(width, ui.available_height()),
            );
            let mut child_ui = ui.new_child(
                egui::UiBuilder::new()
                    .max_rect(fixed_rect)
                    .layout(egui::Layout::top_down(egui::Align::Min)),
            );
            child_ui.set_clip_rect(fixed_rect);
            child_ui.set_min_width(width);
            child_ui.set_max_width(width);
            panel_body(&mut child_ui, title, Some(on_close), add_contents);
            ui.allocate_rect(fixed_rect, egui::Sense::hover());
        });
    theme::draw_panel_border(ui.ctx(), &resp.response, theme::EdgeSide::Left);
}

/// Isi Panel standar dengan header 48px dan tombol tutup `x` opsional.
pub fn panel_body(
    ui: &mut egui::Ui,
    title: &str,
    on_close: Option<&mut bool>,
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

    if let Some(close_flag) = on_close {
        let close_rect = egui::Rect::from_center_size(
            egui::pos2(header_rect.max.x - 26.0, header_rect.center().y),
            Vec2::splat(28.0),
        );
        let close_resp =
            ui.interact(close_rect, ui.scope_id().with("panel_close"), egui::Sense::click());
        let hover_t = ui.ctx().animate_bool(close_resp.id, close_resp.hovered());
        let bg = theme::lerp_color(Color32::TRANSPARENT, theme::HOVER_SURFACE, hover_t);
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
            *close_flag = true;
        }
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
    let resp = egui::Panel::bottom(ui.scope_id().with(id))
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

/// Area isi panel yang dapat di-scroll secara vertikal tanpa pergeseran horizontal.
/// `ScrollArea` membungkus `Frame` bermargin sehingga scrollbar tetap berada di tepi luar panel
/// dan tidak menimpa kontrol di sisi kanan maupun mendorong margin kiri saat konten bertambah.
pub fn panel_content(
    ui: &mut egui::Ui,
    id_salt: impl Hash + std::fmt::Debug,
    add_contents: impl FnOnce(&mut egui::Ui, f32),
) {
    let viewport_w = ui.available_width();
    let content_w = (viewport_w - 28.0).max(160.0);
    ui.spacing_mut().scroll = egui::style::ScrollStyle::floating();
    egui::ScrollArea::vertical()
        .id_salt(id_salt)
        .max_width(viewport_w)
        .auto_shrink([false, false])
        .horizontal_scroll_offset(0.0)
        .show(ui, |ui| {
            egui::Frame::NONE
                .inner_margin(Margin::symmetric(14, 10))
                .show(ui, |ui| {
                    ui.set_min_width(content_w);
                    ui.set_max_width(content_w);
                    ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Wrap);
                    ui.spacing_mut().item_spacing.y = 10.0;
                    add_contents(ui, content_w);
                });
        });
}

#[derive(Clone, Copy)]
struct ActiveTabBarCtx {
    active_rect: Option<egui::Rect>,
}

const ACTIVE_TAB_CTX_KEY: &str = "rona_active_tab_bar_ctx";

/// Kontainer tab panel dengan:
/// - Scroll horizontal menggunakan mouse wheel biasa (tanpa perlu Shift) & drag
/// - Indikator fade halus saat tab meluber ke kiri/kanan
/// - Garis indikator aktif yang berjalan (sliding underline) mengikuti tab aktif
pub fn panel_tabs(
    ui: &mut egui::Ui,
    id_salt: impl Hash + std::fmt::Debug,
    add_contents: impl FnOnce(&mut egui::Ui),
) {
    let full_w = ui.available_width();
    let bar_id = ui.scope_id().with(("panel_tabs_bar", &id_salt));
    let scroll_id = bar_id.with("scroll_x");

    ui.ctx().data_mut(|d| {
        d.insert_temp(
            bar_id.with("ctx_active_rect"),
            ActiveTabBarCtx { active_rect: None },
        );
        d.insert_temp(
            egui::Id::unique(ACTIVE_TAB_CTX_KEY),
            bar_id,
        );
    });

    let mut scroll_x = ui.ctx().data(|d| d.get_temp::<f32>(scroll_id)).unwrap_or(0.0);
    let mut content_w = 0.0_f32;
    let mut viewport_w = (full_w - 28.0).max(100.0);
    let mut inner_rect = egui::Rect::NOTHING;

    let resp = egui::Frame::NONE
        .fill(theme::SIDEBAR)
        .inner_margin(Margin {
            left: 14,
            right: 14,
            top: 0,
            bottom: 0,
        })
        .show(ui, |ui| {
            viewport_w = (full_w - 28.0).max(100.0);
            ui.set_min_width(viewport_w);
            ui.set_max_width(viewport_w);
            let sa_out = egui::ScrollArea::horizontal()
                .id_salt(id_salt)
                .max_width(viewport_w)
                .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
                .horizontal_scroll_offset(scroll_x)
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 14.0;
                        add_contents(ui);
                    });
                });
            scroll_x = sa_out.state.clamped_offset().x;
            content_w = sa_out.content_size.x;
            inner_rect = sa_out.inner_rect;
        });

    let r = resp.response.rect;
    let max_scroll = (content_w - viewport_w).max(0.0);
    let drag_active_id = bar_id.with("drag_active");
    let drag_dist_id = bar_id.with("drag_dist");
    let drag_suppress_id = bar_id.with("drag_suppress");

    let mut drag_active = ui.ctx().data(|d| d.get_temp::<bool>(drag_active_id).unwrap_or(false));
    let mut drag_dist = ui.ctx().data(|d| d.get_temp::<f32>(drag_dist_id).unwrap_or(0.0));
    let mut drag_suppress = false;

    if max_scroll > 1.0 {
        let (pressed, down, released, delta, smooth) = ui.ctx().input(|i| {
            (
                i.pointer.primary_pressed(),
                i.pointer.primary_down(),
                i.pointer.primary_released(),
                i.pointer.delta(),
                i.smooth_scroll_delta,
            )
        });

        if pressed && ui.rect_contains_pointer(r) {
            drag_active = true;
            drag_dist = 0.0;
        }
        if drag_active && down {
            drag_dist += delta.x.abs();
            if drag_dist > 3.5 && delta.x.abs() > 0.05 {
                scroll_x = (scroll_x - delta.x).clamp(0.0, max_scroll);
                drag_suppress = true;
                ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
                ui.ctx().request_repaint();
            }
        }
        if released || !down {
            if drag_active && drag_dist > 3.5 {
                drag_suppress = true;
            }
            drag_active = false;
            drag_dist = 0.0;
        }

        // Konversi mouse wheel vertikal menjadi scroll horizontal saat pointer berada di atas tab bar
        if ui.rect_contains_pointer(r) {
            let wheel_delta = if smooth.x.abs() > 0.1 { smooth.x } else { smooth.y };
            if wheel_delta.abs() > 0.1 {
                scroll_x = (scroll_x - wheel_delta).clamp(0.0, max_scroll);
                ui.ctx().request_repaint();
            }
        }
    } else {
        drag_active = false;
        drag_dist = 0.0;
    }

    scroll_x = scroll_x.clamp(0.0, max_scroll);
    ui.ctx().data_mut(|d| {
        d.insert_temp(scroll_id, scroll_x);
        d.insert_temp(drag_active_id, drag_active);
        d.insert_temp(drag_dist_id, drag_dist);
        d.insert_temp(drag_suppress_id, drag_suppress);
    });

    // Garis batas bawah kontainer (digambar sebelum sliding indicator agar tidak menimpanya)
    ui.painter().line_segment(
        [
            egui::pos2(r.min.x, r.max.y - 0.5),
            egui::pos2(r.max.x, r.max.y - 0.5),
        ],
        Stroke::new(1.0, theme::BORDER),
    );

    // Gambar sliding active underline dengan animasi posisi & lebar halus
    let active_rect_opt = ui
        .ctx()
        .data(|d| d.get_temp::<ActiveTabBarCtx>(bar_id.with("ctx_active_rect")))
        .and_then(|c| c.active_rect);
    if let Some(ar) = active_rect_opt {
        let rel_l = ar.min.x - inner_rect.min.x + scroll_x;
        let rel_r = ar.max.x - inner_rect.min.x + scroll_x;
        let anim_l = ui
            .ctx()
            .animate_value_with_time(bar_id.with("ind_l"), rel_l, 0.16);
        let anim_r = ui
            .ctx()
            .animate_value_with_time(bar_id.with("ind_r"), rel_r, 0.16);
        let x0 = inner_rect.min.x + anim_l - scroll_x;
        let x1 = inner_rect.min.x + anim_r - scroll_x;
        let clipped_painter = ui.painter().with_clip_rect(inner_rect.expand2(Vec2::new(0.0, 2.0)));
        let y = r.max.y - 1.5;
        clipped_painter.line_segment(
            [egui::pos2(x0, y), egui::pos2(x1, y)],
            Stroke::new(2.0, theme::PRIMARY),
        );
    }

    // Petunjuk overflow halus di tepi kiri / kanan ketika masih ada tab tersembunyi
    if max_scroll > 2.0 {
        let p = ui.painter();
        if scroll_x > 2.0 {
            let fade_l = egui::Rect::from_min_max(
                egui::pos2(inner_rect.min.x, r.min.y),
                egui::pos2((inner_rect.min.x + 14.0).min(inner_rect.max.x), r.max.y - 1.0),
            );
            p.rect_filled(fade_l, 0.0, theme::SIDEBAR.gamma_multiply(0.78));
            p.text(
                egui::pos2(inner_rect.min.x + 3.0, r.center().y),
                egui::Align2::LEFT_CENTER,
                "‹",
                egui::FontId::proportional(12.0),
                theme::MUTED_FOREGROUND,
            );
        }
        if scroll_x < max_scroll - 2.0 {
            let fade_r = egui::Rect::from_min_max(
                egui::pos2((inner_rect.max.x - 14.0).max(inner_rect.min.x), r.min.y),
                egui::pos2(inner_rect.max.x, r.max.y - 1.0),
            );
            p.rect_filled(fade_r, 0.0, theme::SIDEBAR.gamma_multiply(0.78));
            p.text(
                egui::pos2(inner_rect.max.x - 3.0, r.center().y),
                egui::Align2::RIGHT_CENTER,
                "›",
                egui::FontId::proportional(12.0),
                theme::MUTED_FOREGROUND,
            );
        }
    }
}

/// Item tab panel dengan transisi warna halus (`animate_bool` + `lerp_color`) dan dukungan sliding underline.
pub fn panel_tab(ui: &mut egui::Ui, icon: Option<Icon>, label: &str, active: bool) -> bool {
    let font_id = egui::FontId::proportional(12.0);
    let galley_measure = ui
        .painter()
        .layout_no_wrap(label.to_string(), font_id.clone(), theme::FOREGROUND);
    let icon_space = if icon.is_some() { 18.0 } else { 0.0 };
    let desired = Vec2::new(galley_measure.size().x + icon_space + 8.0, 30.0);
    let (rect, resp) = ui.allocate_exact_size(desired, egui::Sense::click());
    let hovered = resp.hovered();

    let tab_id = ui.scope_id().with(("panel_tab_anim", label));
    let active_t = ui
        .ctx()
        .animate_bool_with_time(tab_id.with("act"), active, 0.14);
    let hover_t = ui
        .ctx()
        .animate_bool_with_time(tab_id.with("hov"), hovered && !active, 0.10);

    let idle_or_hover = theme::lerp_color(theme::MUTED_FOREGROUND, theme::HOVER_TEXT, hover_t);
    let text_col = theme::lerp_color(idle_or_hover, theme::FOREGROUND, active_t);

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
        let bar_id_opt = ui
            .ctx()
            .data(|d| d.get_temp::<egui::Id>(egui::Id::unique(ACTIVE_TAB_CTX_KEY)));
        if let Some(bar_id) = bar_id_opt {
            ui.ctx().data_mut(|d| {
                d.insert_temp(
                    bar_id.with("ctx_active_rect"),
                    ActiveTabBarCtx {
                        active_rect: Some(rect),
                    },
                );
            });
        }
    }

    let bar_dragged = ui
        .ctx()
        .data(|d| d.get_temp::<egui::Id>(egui::Id::unique(ACTIVE_TAB_CTX_KEY)))
        .is_some_and(|bid| {
            ui.ctx()
                .data(|d| d.get_temp::<bool>(bid.with("drag_suppress")).unwrap_or(false))
        });
    let clicked = resp.clicked() && !bar_dragged;
    if clicked {
        ui.scroll_to_rect(rect, None);
    }
    if hovered {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    clicked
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
    let state_id = ui.scope_id().with(("panel_section_open", id_salt));
    let mut is_open = ui
        .ctx()
        .data(|d| d.get_temp::<bool>(state_id))
        .unwrap_or(default_open);

    let sec_w = ui.available_width().max(140.0);
    egui::Frame::NONE
        .inner_margin(Margin {
            left: 0,
            right: 0,
            top: 4,
            bottom: 8,
        })
        .show(ui, |ui| {
            ui.set_min_width(sec_w);
            ui.set_max_width(sec_w);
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
                        hdr_rect.center().y + 1.0,
                    );
                    let chev_rect = egui::Rect::from_center_size(chev_center, Vec2::splat(13.0));
                    let chev_col = if hdr_resp.hovered() {
                        theme::FOREGROUND
                    } else {
                        theme::MUTED_FOREGROUND
                    };
                    let open_t = ui.ctx().animate_bool_with_time(
                        state_id.with("chev"),
                        is_open,
                        0.12,
                    );
                    let angle = (1.0 - open_t) * -std::f32::consts::FRAC_PI_2;
                    let img = Icon::ChevronDown
                        .image(13.0, chev_col)
                        .rotate(angle, Vec2::splat(0.5));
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
        [
            sep_rect.left_top(),
            egui::pos2(sep_rect.min.x + sec_w, sep_rect.min.y),
        ],
        Stroke::new(1.0, theme::BORDER),
    );
    ui.add_space(2.0);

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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::components::input::{compact_number_row, UnitPlacement};

    #[test]
    fn right_panel_compact_number_rows_never_drift_or_clip_left_margin() {
        let ctx = egui::Context::default();
        let raw_input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::pos2(0.0, 0.0),
                egui::vec2(1280.0, 720.0),
            )),
            ..Default::default()
        };
        let mut vals = [0.0_f32; 24];

        for frame in 0..4 {
            let mut panel_rect = egui::Rect::NOTHING;
            let mut content_rect = egui::Rect::NOTHING;
            let mut scroll_min_rect = egui::Rect::NOTHING;
            let mut row_widths = Vec::new();

            let mut out = ctx.run_ui(raw_input.clone(), |ui| {
                panel_right(ui, "test_right_inspector", "Video", 300.0, |ui| {
                    panel_rect = ui.max_rect();
                    panel_content(ui, "test_right_scroll", |ui, _avail_w| {
                        content_rect = ui.max_rect();
                        for sec in 0..6 {
                            panel_section(
                                ui,
                                ("sec", sec),
                                "Crop",
                                true,
                                |_| {},
                                |ui| {
                                    for i in 0..4 {
                                        compact_number_row(
                                            ui,
                                            "Kiri",
                                            &mut vals[sec * 4 + i],
                                            0.0..=45.0,
                                            0.5,
                                            "%",
                                            UnitPlacement::End,
                                            0,
                                        );
                                        row_widths.push(ui.min_rect().width());
                                    }
                                },
                            );
                        }
                        scroll_min_rect = ui.min_rect();
                    });
                });
            });
            out.textures_delta.clear();

            if frame == 3 {
                assert!(
                    (panel_rect.width() - 300.0).abs() < 0.5,
                    "panel_right harus tetap 300px, got {}",
                    panel_rect.width()
                );
                assert!(
                    (content_rect.min.x - (panel_rect.min.x + 14.0)).abs() < 0.5,
                    "margin kiri 14px harus terjaga: panel_min_x={}, content_min_x={}",
                    panel_rect.min.x,
                    content_rect.min.x
                );
                assert!(
                    (scroll_min_rect.width() - 272.0).abs() < 0.5,
                    "lebar konten tidak boleh melebar melebihi 272px, got {}",
                    scroll_min_rect.width()
                );
                for w in row_widths {
                    assert!(
                        (w - 272.0).abs() < 0.5,
                        "tiap baris compact_number_row harus tetap 272px tanpa drift, got {}",
                        w
                    );
                }
            }
        }
    }
}
