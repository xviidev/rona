use crate::components::button::{icon_button, icon_button_bg, ButtonSize};
use crate::components::icons::Icon;
use crate::theme;
use egui::{Color32, CornerRadius, RichText, Stroke, Vec2};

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

/// Baris daftar interaktif standar di dalam panel:
/// pil ikon di kiri, judul + subjudul di tengah, dan tombol aksi opsional di kanan.
#[allow(clippy::too_many_arguments)]
pub fn list_row_card(
    ui: &mut egui::Ui,
    width: f32,
    height: f32,
    icon: Icon,
    icon_tint: Color32,
    icon_surface: Color32,
    title: &str,
    subtitle: &str,
    trailing_icon: Option<Icon>,
    tooltip: Option<&str>,
) -> bool {
    let row_w = width.max(160.0);
    let (row_rect, row_resp) =
        ui.allocate_exact_size(Vec2::new(row_w, height), egui::Sense::click());
    let hover_t = ui.ctx().animate_bool(row_resp.id, row_resp.hovered());
    let bg = theme::lerp_color(theme::CARD, theme::CARD_HOVER, hover_t);
    let border = theme::lerp_color(theme::BORDER, theme::BORDER_HOVER, hover_t);

    let p = ui.painter_at(row_rect);
    p.rect(
        row_rect,
        CornerRadius::same(theme::RADIUS_MD),
        bg,
        Stroke::new(1.0, border),
        egui::StrokeKind::Inside,
    );

    let pill_side = (height - 20.0).clamp(28.0, 36.0);
    let pill_rect = egui::Rect::from_min_size(
        egui::pos2(row_rect.min.x + 10.0, row_rect.center().y - pill_side * 0.5),
        Vec2::splat(pill_side),
    );
    p.rect_filled(pill_rect, CornerRadius::same(theme::RADIUS_SM), icon_surface);
    icon.image(16.0, icon_tint).paint_at(
        ui,
        egui::Rect::from_center_size(pill_rect.center(), Vec2::splat(16.0)),
    );

    let text_right = if let Some(t_icon) = trailing_icon {
        let add_rect = egui::Rect::from_center_size(
            egui::pos2(row_rect.max.x - 20.0, row_rect.center().y),
            Vec2::splat(26.0),
        );
        let add_bg = theme::lerp_color(theme::INPUT, theme::PRIMARY, hover_t);
        let add_tint = theme::lerp_color(theme::FOREGROUND, Color32::WHITE, hover_t);
        p.rect(
            add_rect,
            CornerRadius::same(theme::RADIUS_MD),
            add_bg,
            Stroke::new(1.0, theme::BORDER),
            egui::StrokeKind::Inside,
        );
        t_icon.image(14.0, add_tint).paint_at(
            ui,
            egui::Rect::from_center_size(add_rect.center(), Vec2::splat(14.0)),
        );
        add_rect.min.x - 8.0
    } else {
        row_rect.max.x - 10.0
    };

    let text_left = pill_rect.max.x + 10.0;
    let tp = ui.painter_at(egui::Rect::from_min_max(
        egui::pos2(text_left, row_rect.min.y),
        egui::pos2(text_right.max(text_left), row_rect.max.y),
    ));
    tp.text(
        egui::pos2(text_left, row_rect.center().y - 7.5),
        egui::Align2::LEFT_CENTER,
        title,
        egui::FontId::proportional(12.0),
        theme::FOREGROUND,
    );
    tp.text(
        egui::pos2(text_left, row_rect.center().y + 8.5),
        egui::Align2::LEFT_CENTER,
        subtitle,
        egui::FontId::proportional(10.5),
        theme::MUTED_FOREGROUND,
    );

    if row_resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    if let Some(tip) = tooltip {
        row_resp.on_hover_text(tip).clicked()
    } else {
        row_resp.clicked()
    }
}

/// Hasil interaksi dari `media_list_card`.
#[derive(Debug, Clone, Copy, Default)]
pub struct MediaCardResult {
    pub clicked: bool,
    pub add_clicked: bool,
    pub delete_clicked: bool,
}

/// Kartu item media/aset dengan thumbnail cover (aspect-fill) atau ikon fallback,
/// judul + meta terpotong elipsis, dan tombol aksi Tambah (+) / Hapus opsional.
#[allow(clippy::too_many_arguments)]
pub fn media_list_card(
    ui: &mut egui::Ui,
    id_salt: impl std::hash::Hash + std::fmt::Debug,
    width: f32,
    selected: bool,
    thumbnail: Option<&egui::TextureHandle>,
    fallback_icon: Icon,
    title: &str,
    meta: &str,
    add_tooltip: &str,
    delete_tooltip: Option<&str>,
    loading: bool,
) -> MediaCardResult {
    let row_w = width.max(180.0);
    let (row_rect, row_resp) =
        ui.allocate_exact_size(Vec2::new(row_w, 58.0), egui::Sense::click());
    let hover_t = ui.ctx().animate_bool(row_resp.id, row_resp.hovered());

    let row_bg = if selected {
        theme::ACCENT_ACTIVE
    } else {
        theme::lerp_color(Color32::TRANSPARENT, theme::CARD_HOVER, hover_t)
    };
    let row_border = if selected {
        Stroke::new(1.0, theme::PRIMARY)
    } else {
        Stroke::NONE
    };

    let p = ui.painter_at(row_rect);
    p.rect(
        row_rect,
        CornerRadius::same(theme::RADIUS_MD),
        row_bg,
        row_border,
        egui::StrokeKind::Inside,
    );

    let thumb_pad = 2.0;
    let thumb_side = row_rect.height() - thumb_pad * 2.0;
    let thumb_rect = egui::Rect::from_min_size(
        egui::pos2(row_rect.min.x + thumb_pad, row_rect.min.y + thumb_pad),
        Vec2::splat(thumb_side),
    );
    p.rect_filled(
        thumb_rect,
        CornerRadius::same(theme::RADIUS_SM),
        Color32::from_rgb(0x1c, 0x1c, 0x22),
    );

    if let Some(tex) = thumbnail {
        let tex_size = tex.size_vec2();
        let target_aspect = thumb_rect.width() / thumb_rect.height();
        let src_aspect = (tex_size.x / tex_size.y.max(1.0)).max(0.01);
        let uv = if src_aspect > target_aspect {
            let w = target_aspect / src_aspect;
            let x0 = (1.0 - w) * 0.5;
            egui::Rect::from_min_max(egui::pos2(x0, 0.0), egui::pos2(x0 + w, 1.0))
        } else {
            let h = src_aspect / target_aspect;
            let y0 = (1.0 - h) * 0.5;
            egui::Rect::from_min_max(egui::pos2(0.0, y0), egui::pos2(1.0, y0 + h))
        };
        egui::Image::new((tex.id(), thumb_rect.size()))
            .uv(uv)
            .corner_radius(CornerRadius::same(theme::RADIUS_SM))
            .paint_at(ui, thumb_rect);
    } else {
        fallback_icon
            .image(18.0, theme::MUTED_FOREGROUND)
            .paint_at(
                ui,
                egui::Rect::from_center_size(thumb_rect.center(), Vec2::splat(18.0)),
            );
    }

    let add_rect = egui::Rect::from_center_size(
        egui::pos2(row_rect.max.x - 22.0, row_rect.center().y),
        Vec2::splat(30.0),
    );
    let del_rect = egui::Rect::from_center_size(
        egui::pos2(add_rect.min.x - 19.0, row_rect.center().y),
        Vec2::splat(30.0),
    );

    let (add_resp, del_resp) = ui
        .push_id(id_salt, |ui| {
            let mut add_ui = ui.new_child(egui::UiBuilder::new().max_rect(add_rect));
            let add_resp = icon_button_bg(
                &mut add_ui,
                Icon::Plus,
                false,
                ButtonSize::Medium,
                theme::BG,
                add_tooltip,
            );
            let del_resp = if let Some(del_tip) = delete_tooltip {
                let mut del_ui = ui.new_child(egui::UiBuilder::new().max_rect(del_rect));
                Some(icon_button(
                    &mut del_ui,
                    Icon::Delete,
                    false,
                    ButtonSize::Medium,
                    del_tip,
                ))
            } else {
                None
            };
            (add_resp, del_resp)
        })
        .inner;

    let text_left = thumb_rect.max.x + 10.0;
    let text_right = if del_resp.is_some() {
        del_rect.min.x - 6.0
    } else {
        add_rect.min.x - 6.0
    };
    let text_w = (text_right - text_left).max(10.0);
    let text_rect = egui::Rect::from_min_max(
        egui::pos2(text_left, row_rect.min.y + 10.0),
        egui::pos2(text_left + text_w, row_rect.max.y - 8.0),
    );
    let mut text_ui = ui.new_child(egui::UiBuilder::new().max_rect(text_rect));
    text_ui.spacing_mut().item_spacing.y = 2.0;
    text_ui.add(
        egui::Label::new(
            RichText::new(title)
                .size(12.5)
                .color(theme::FOREGROUND),
        )
        .selectable(false)
        .truncate(),
    );
    text_ui.add(
        egui::Label::new(
            RichText::new(meta)
                .size(11.0)
                .color(theme::MUTED_FOREGROUND),
        )
        .selectable(false)
        .truncate(),
    );

    if loading {
        let bar_h = 2.5;
        let track_rect = egui::Rect::from_min_max(
            egui::pos2(row_rect.min.x + 6.0, row_rect.max.y - bar_h - 1.5),
            egui::pos2(row_rect.max.x - 6.0, row_rect.max.y - 1.5),
        );
        p.rect_filled(
            track_rect,
            CornerRadius::same(2),
            theme::PRIMARY.gamma_multiply(0.18),
        );
        let t = (ui.input(|i| i.time) as f32 * 0.95).fract();
        let seg_w = (track_rect.width() * 0.34).max(24.0);
        let travel = track_rect.width() + seg_w;
        let x0 = (track_rect.min.x - seg_w + travel * t).clamp(track_rect.min.x, track_rect.max.x);
        let x1 = (track_rect.min.x - seg_w + travel * t + seg_w)
            .clamp(track_rect.min.x, track_rect.max.x);
        if x1 > x0 + 1.0 {
            let fill_rect = egui::Rect::from_min_max(
                egui::pos2(x0, track_rect.min.y),
                egui::pos2(x1, track_rect.max.y),
            );
            p.rect_filled(fill_rect, CornerRadius::same(2), theme::PRIMARY);
        }
        ui.ctx().request_repaint();
    }

    let del_hovered = del_resp.as_ref().is_some_and(|r| r.hovered());
    if row_resp.hovered() || add_resp.hovered() || del_hovered {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }

    MediaCardResult {
        clicked: row_resp.clicked(),
        add_clicked: add_resp.clicked(),
        delete_clicked: del_resp.is_some_and(|r| r.clicked()),
    }
}

/// Kartu grid dengan area pratinjau di atas dan judul di bawah (untuk Transisi, Template, Bentuk).
pub fn preview_grid_card(
    ui: &mut egui::Ui,
    card_w: f32,
    preview_h: f32,
    title: &str,
    selected: bool,
    draw_preview: impl FnOnce(&egui::Painter, egui::Rect, bool),
) -> egui::Response {
    let card_h = preview_h + 30.0;
    let (card_rect, resp) =
        ui.allocate_exact_size(Vec2::new(card_w, card_h), egui::Sense::click());
    let hovered = resp.hovered();
    if hovered {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }

    let bg = if selected {
        theme::ACCENT_ACTIVE
    } else if hovered {
        theme::CARD_HOVER
    } else {
        theme::CARD
    };
    let border = if selected {
        theme::PRIMARY
    } else if hovered {
        theme::BORDER_HOVER
    } else {
        theme::BORDER
    };
    ui.painter().rect(
        card_rect,
        CornerRadius::same(theme::RADIUS_MD),
        bg,
        Stroke::new(if selected { 1.5 } else { 1.0 }, border),
        egui::StrokeKind::Inside,
    );

    let thumb_rect = egui::Rect::from_min_size(
        egui::pos2(card_rect.min.x + 5.0, card_rect.min.y + 5.0),
        Vec2::new(card_w - 10.0, preview_h),
    );
    draw_preview(ui.painter(), thumb_rect, hovered || selected);

    ui.painter().text(
        egui::pos2(card_rect.min.x + 8.0, thumb_rect.max.y + 12.0),
        egui::Align2::LEFT_CENTER,
        title,
        egui::FontId::proportional(11.0),
        if selected {
            theme::FOREGROUND
        } else {
            theme::MUTED_FOREGROUND
        },
    );

    resp
}

/// Render dan cache pratinjau langsung (`108x108` aspect-fit) untuk paket elemen/logo `.rona`
/// agar tampil utuh tanpa terpotong di dalam `media_list_card`.
pub fn element_preview_texture(
    ctx: &egui::Context,
    pkg: &rona_core::RonaPackage,
) -> Option<egui::TextureHandle> {
    use std::collections::HashMap;
    use uuid::Uuid;

    let key = pkg.manifest.id;
    let cache_id = egui::Id::unique("rona_element_preview_cache");
    if let Some(existing) = ctx.data(|d| {
        d.get_temp::<HashMap<Uuid, Option<egui::TextureHandle>>>(cache_id)
            .and_then(|m| m.get(&key).cloned())
    }) {
        return existing;
    }

    let (cw, ch) = pkg
        .root
        .canvas
        .as_ref()
        .map(|c| (c.width.max(1), c.height.max(1)))
        .unwrap_or((128, 128));

    const SIDE: usize = 108;
    const INNER: f32 = 90.0;
    let scale = (INNER / cw.max(ch) as f32).min(4.0);
    let rw = (cw as f32 * scale).round().clamp(16.0, INNER) as u32;
    let rh = (ch as f32 * scale).round().clamp(16.0, INNER) as u32;

    let mut defaults = HashMap::new();
    for inp in &pkg.root.inputs {
        defaults.insert(inp.key.clone(), inp.default_value.clone());
    }
    let sample_t = pkg
        .root
        .timing
        .duration
        .map(|d| (d * 0.5).clamp(0.0, 2.0))
        .unwrap_or(1.0);
    let plan = rona_core::evaluate_rona(&pkg.root, sample_t, &defaults);
    let store = rona_render::AssetStore::empty().with_bundled_assets(&pkg.assets);
    let cfg = rona_render::RenderConfig::scaled(cw, ch, rw, rh).with_background("#1c1c22");

    let handle_opt = rona_render::RenderContext::new_headless(cfg)
        .and_then(|mut rctx| rctx.render_to_rgba(&plan, None, &store))
        .ok()
        .filter(|rgba| rgba.len() == (rw * rh * 4) as usize)
        .map(|rgba| {
            let mut img = egui::ColorImage::filled([SIDE, SIDE], Color32::from_rgb(0x1c, 0x1c, 0x22));
            let ox = (SIDE - rw as usize) / 2;
            let oy = (SIDE - rh as usize) / 2;
            for y in 0..rh as usize {
                for x in 0..rw as usize {
                    let i = (y * rw as usize + x) * 4;
                    img[(ox + x, oy + y)] = Color32::from_rgba_unmultiplied(
                        rgba[i],
                        rgba[i + 1],
                        rgba[i + 2],
                        rgba[i + 3],
                    );
                }
            }
            ctx.load_texture(
                format!("rona_el_prev_{key}"),
                img,
                egui::TextureOptions::LINEAR,
            )
        });

    ctx.data_mut(|d| {
        let mut map = d
            .get_temp::<HashMap<Uuid, Option<egui::TextureHandle>>>(cache_id)
            .unwrap_or_default();
        map.insert(key, handle_opt.clone());
        d.insert_temp(cache_id, map);
    });
    handle_opt
}
