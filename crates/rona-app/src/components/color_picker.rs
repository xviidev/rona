use crate::components::button::{icon_button_bg, ButtonSize};
use crate::components::icons::Icon;
use crate::theme;
use egui::{Color32, CornerRadius, Margin, Mesh, Pos2, RichText, Stroke, Vec2};
use std::hash::Hash;

#[derive(Default, Clone, Copy)]
struct EyedropperState {
    active: bool,
    armed: bool,
}

#[derive(Clone, Copy)]
struct HsvState {
    h: f32, // 0.0 .. 1.0
    s: f32, // 0.0 .. 1.0
    v: f32, // 0.0 .. 1.0
    last_rgb: [u8; 3],
}

/// Komponen pemilih warna full-custom:
/// - Baris utama: label rata kiri + pill aktif (swatch toggle + input hex langsung) di ujung kanan
/// - Kartu picker: SV Square 2D halus, baris Pipet + Hue Bar, dan 8 preset warna
pub fn color_picker_field(
    ui: &mut egui::Ui,
    id_salt: impl Hash + std::fmt::Debug,
    label: &str,
    current_hex: &str,
) -> Option<String> {
    color_picker_field_inner(ui, id_salt, label, current_hex, false)
}

/// Varian pemilih warna dengan dukungan kanal Alpha (`#RRGGBBAA`) dan slider opasitas.
pub fn color_picker_field_rgba(
    ui: &mut egui::Ui,
    id_salt: impl Hash + std::fmt::Debug,
    label: &str,
    current_hex: &str,
) -> Option<String> {
    color_picker_field_inner(ui, id_salt, label, current_hex, true)
}

fn color_picker_field_inner(
    ui: &mut egui::Ui,
    id_salt: impl Hash + std::fmt::Debug,
    label: &str,
    current_hex: &str,
    allow_alpha: bool,
) -> Option<String> {
    let mut result: Option<String> = None;
    let base_id = ui.scope_id().with(id_salt);
    let open_id = base_id.with("open");
    let drop_id = base_id.with("eyedropper");
    let hsv_id = base_id.with("hsv");
    let hex_buf_id = base_id.with("hex_buf");

    let mut is_open = ui
        .ctx()
        .data(|d| d.get_temp::<bool>(open_id).unwrap_or(false));
    let mut drop_state = ui
        .ctx()
        .data(|d| d.get_temp::<EyedropperState>(drop_id).unwrap_or_default());

    let [cr, cg, cb, mut cur_alpha] = parse_hex_rgba(current_hex);
    if !allow_alpha {
        cur_alpha = 255;
    }
    let rgba = Color32::from_rgba_unmultiplied(cr, cg, cb, cur_alpha);
    let cur_rgb = [cr, cg, cb];
    let mut hsv = ui
        .ctx()
        .data(|d| d.get_temp::<HsvState>(hsv_id))
        .unwrap_or_else(|| {
            let (h, s, v) = rgb_to_hsv(cur_rgb);
            HsvState {
                h,
                s,
                v,
                last_rgb: cur_rgb,
            }
        });
    if hsv.last_rgb != cur_rgb {
        let (nh, ns, nv) = rgb_to_hsv(cur_rgb);
        if ns > 0.01 && nv > 0.01 {
            hsv.h = nh;
        }
        hsv.s = ns;
        hsv.v = nv;
        hsv.last_rgb = cur_rgb;
    }

    let mut hex_buf = ui
        .ctx()
        .data(|d| d.get_temp::<String>(hex_buf_id))
        .unwrap_or_else(|| current_hex.to_string());

    // Baris utama: Label rata kiri + Pill aktif [Swatch | Input Hex] di ujung kanan
    ui.horizontal(|ui| {
        ui.set_width(ui.available_width());
        ui.label(
            RichText::new(label)
                .size(11.0)
                .color(theme::MUTED_FOREGROUND),
        );

        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            egui::Frame::NONE
                .fill(theme::INPUT)
                .stroke(Stroke::new(
                    1.0,
                    if is_open {
                        theme::PRIMARY
                    } else {
                        theme::BORDER
                    },
                ))
                .corner_radius(CornerRadius::same(6))
                .inner_margin(Margin::symmetric(5, 3))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 6.0;

                        // Swatch (klik untuk buka/tutup picker)
                        let (sw_rect, sw_resp) =
                            ui.allocate_exact_size(Vec2::splat(18.0), egui::Sense::click());
                        if allow_alpha && cur_alpha < 255 {
                            paint_checkerboard(ui.painter(), sw_rect, 4.5);
                        }
                        ui.painter().rect(
                            sw_rect,
                            CornerRadius::same(4),
                            rgba,
                            Stroke::new(1.0, Color32::from_white_alpha(65)),
                            egui::StrokeKind::Inside,
                        );
                        if sw_resp.hovered() {
                            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                        }
                        if sw_resp
                            .on_hover_text("Buka / tutup pemilih warna")
                            .clicked()
                        {
                            is_open = !is_open;
                            ui.ctx().data_mut(|d| d.insert_temp(open_id, is_open));
                        }

                        // Input Hex aktif langsung di baris utama
                        let hex_w = if allow_alpha { 78.0 } else { 66.0 };
                        let hex_edit = ui.add_sized(
                            Vec2::new(hex_w, 20.0),
                            egui::TextEdit::singleline(&mut hex_buf)
                                .frame(egui::Frame::NONE)
                                .font(egui::TextStyle::Monospace)
                                .align(egui::Align2::LEFT_CENTER),
                        );
                        if !hex_edit.has_focus() {
                            hex_buf = format_hex_color(cur_rgb, cur_alpha, allow_alpha).to_ascii_uppercase();
                        }
                        if hex_edit.changed() {
                            if let Some(valid) = normalize_hex_input(&hex_buf, allow_alpha) {
                                result = Some(valid);
                            }
                        }
                        if hex_edit.lost_focus() {
                            if let Some(valid) = normalize_hex_input(&hex_buf, allow_alpha) {
                                hex_buf = valid.to_ascii_uppercase();
                                result = Some(valid);
                            } else {
                                hex_buf = format_hex_color(cur_rgb, cur_alpha, allow_alpha).to_ascii_uppercase();
                            }
                        }
                    });
                });
        });
    });

    ui.ctx().data_mut(|d| d.insert_temp(hex_buf_id, hex_buf));

    // Mode Eyedropper aktif: sampling warna di bawah kursor OS secara real-time
    if drop_state.active {
        ui.ctx().request_repaint();
        ui.ctx().set_cursor_icon(egui::CursorIcon::Crosshair);

        let (lbtn_down, rbtn_or_esc) = poll_screen_mouse_buttons();
        if !drop_state.armed {
            if !lbtn_down {
                drop_state.armed = true;
            }
        } else if rbtn_or_esc {
            drop_state.active = false;
            drop_state.armed = false;
        } else if let Some(sampled) = sample_screen_pixel_under_cursor() {
            let sampled_hex = format_hex_color([sampled.r(), sampled.g(), sampled.b()], cur_alpha, allow_alpha);

            if let Some(p) = ui.ctx().pointer_latest_pos() {
                let hud_center = Pos2::new(p.x + 50.0, p.y - 26.0);
                let hud_rect = egui::Rect::from_center_size(hud_center, Vec2::new(96.0, 26.0));
                let fg_painter = ui.ctx().layer_painter(egui::LayerId::new(
                    egui::Order::Tooltip,
                    drop_id.with("hud"),
                ));
                fg_painter.rect(
                    hud_rect,
                    CornerRadius::same(13),
                    Color32::from_rgba_unmultiplied(15, 15, 22, 238),
                    Stroke::new(1.0, theme::BORDER_HOVER),
                    egui::StrokeKind::Inside,
                );
                fg_painter.circle(
                    Pos2::new(hud_rect.min.x + 14.0, hud_rect.center().y),
                    7.5,
                    sampled,
                    Stroke::new(1.2, Color32::WHITE),
                );
                fg_painter.text(
                    Pos2::new(hud_rect.min.x + 28.0, hud_rect.center().y),
                    egui::Align2::LEFT_CENTER,
                    sampled_hex.to_ascii_uppercase(),
                    egui::FontId::monospace(10.5),
                    Color32::WHITE,
                );
            }

            if lbtn_down {
                result = Some(sampled_hex);
                drop_state.active = false;
                drop_state.armed = false;
            }
        }
    }

    ui.ctx().data_mut(|d| d.insert_temp(drop_id, drop_state));

    if is_open {
        let card_w = ui.available_width().max(160.0);
        egui::Frame::NONE
            .fill(theme::SIDEBAR)
            .stroke(Stroke::new(1.0, theme::BORDER))
            .corner_radius(CornerRadius::same(8))
            .inner_margin(Margin::same(10))
            .show(ui, |ui| {
                let inner_w = (card_w - 22.0).max(120.0);
                ui.set_width(inner_w);
                ui.spacing_mut().item_spacing.y = 12.0;

                // 1. Kotak 2D Saturation / Value
                let sv_radius = 10.0_f32;
                let (sv_rect, sv_resp) = ui
                    .allocate_exact_size(Vec2::new(inner_w, 132.0), egui::Sense::click_and_drag());
                paint_sv_square(ui.painter(), sv_rect, hsv.h);
                paint_rounded_corner_mask(ui.painter(), sv_rect, sv_radius, theme::SIDEBAR);
                ui.painter().rect_stroke(
                    sv_rect,
                    CornerRadius::same(sv_radius as u8),
                    Stroke::new(1.0, theme::BORDER),
                    egui::StrokeKind::Inside,
                );

                if sv_resp.dragged() || sv_resp.clicked() {
                    if let Some(pos) = sv_resp.interact_pointer_pos() {
                        hsv.s = ((pos.x - sv_rect.min.x) / sv_rect.width()).clamp(0.0, 1.0);
                        hsv.v = (1.0 - (pos.y - sv_rect.min.y) / sv_rect.height()).clamp(0.0, 1.0);
                        let new_rgb = hsv_to_rgb(hsv.h, hsv.s, hsv.v);
                        hsv.last_rgb = new_rgb;
                        result = Some(format_hex_color(new_rgb, cur_alpha, allow_alpha));
                    }
                }

                let sv_pos = Pos2::new(
                    sv_rect.min.x + hsv.s * sv_rect.width(),
                    sv_rect.min.y + (1.0 - hsv.v) * sv_rect.height(),
                );
                ui.painter().circle(
                    sv_pos,
                    6.0,
                    Color32::from_rgb(hsv.last_rgb[0], hsv.last_rgb[1], hsv.last_rgb[2]),
                    Stroke::new(2.0, Color32::WHITE),
                );
                ui.painter().circle_stroke(
                    sv_pos,
                    7.2,
                    Stroke::new(1.0, Color32::from_black_alpha(170)),
                );

                // 2. Baris Pipet (Eyedropper) + Bar Spektrum Hue
                ui.allocate_ui_with_layout(
                    Vec2::new(inner_w, 30.0),
                    egui::Layout::left_to_right(egui::Align::Center),
                    |ui| {
                    ui.spacing_mut().item_spacing.x = 12.0;

                    if icon_button_bg(
                        ui,
                        Icon::Eyedropper,
                        drop_state.active,
                        ButtonSize::Medium,
                        theme::BG,
                        "Ambil warna dari layar (Eyedropper)",
                    )
                    .clicked()
                    {
                        drop_state.active = !drop_state.active;
                        drop_state.armed = false;
                        ui.ctx().data_mut(|d| d.insert_temp(drop_id, drop_state));
                    }

                    let hue_h = 12.0_f32;
                    let hue_r = hue_h * 0.5;
                    let hue_w = (inner_w - 30.0 - 12.0 - 6.0).max(60.0);
                    let (hue_rect, hue_resp) = ui.allocate_exact_size(
                        Vec2::new(hue_w, hue_h),
                        egui::Sense::click_and_drag(),
                    );
                    paint_hue_bar(ui.painter(), hue_rect);
                    paint_rounded_corner_mask(ui.painter(), hue_rect, hue_r, theme::SIDEBAR);
                    ui.painter().rect_stroke(
                        hue_rect,
                        CornerRadius::same(hue_r as u8),
                        Stroke::new(1.0, theme::BORDER),
                        egui::StrokeKind::Inside,
                    );

                    if hue_resp.dragged() || hue_resp.clicked() {
                        if let Some(pos) = hue_resp.interact_pointer_pos() {
                            hsv.h = ((pos.x - hue_rect.min.x) / hue_rect.width()).clamp(0.0, 1.0);
                            let new_rgb = hsv_to_rgb(hsv.h, hsv.s, hsv.v);
                            hsv.last_rgb = new_rgb;
                            result = Some(format!(
                                "#{:02x}{:02x}{:02x}",
                                new_rgb[0], new_rgb[1], new_rgb[2]
                            ));
                        }
                    }

                    let hue_x = hue_rect.min.x + hsv.h * hue_rect.width();
                    let hue_rgb = hsv_to_rgb(hsv.h, 1.0, 1.0);
                    ui.painter().circle(
                        Pos2::new(hue_x, hue_rect.center().y),
                        7.5,
                        Color32::from_rgb(hue_rgb[0], hue_rgb[1], hue_rgb[2]),
                        Stroke::new(2.0, Color32::WHITE),
                    );
                },
                );

                // 2b. Bar Opasitas (Alpha) khusus mode RGBA
                if allow_alpha {
                    ui.allocate_ui_with_layout(
                        Vec2::new(inner_w, 20.0),
                        egui::Layout::left_to_right(egui::Align::Center),
                        |ui| {
                            ui.spacing_mut().item_spacing.x = 8.0;
                            let alpha_h = 12.0_f32;
                            let alpha_r = alpha_h * 0.5;
                            let alpha_w = (inner_w - 42.0).max(60.0);
                            let (a_rect, a_resp) = ui.allocate_exact_size(
                                Vec2::new(alpha_w, alpha_h),
                                egui::Sense::click_and_drag(),
                            );
                            paint_checkerboard(ui.painter(), a_rect, 4.0);
                            paint_alpha_bar(ui.painter(), a_rect, hsv.last_rgb);
                            paint_rounded_corner_mask(ui.painter(), a_rect, alpha_r, theme::SIDEBAR);
                            ui.painter().rect_stroke(
                                a_rect,
                                CornerRadius::same(alpha_r as u8),
                                Stroke::new(1.0, theme::BORDER),
                                egui::StrokeKind::Inside,
                            );

                            if a_resp.dragged() || a_resp.clicked() {
                                if let Some(pos) = a_resp.interact_pointer_pos() {
                                    let t = ((pos.x - a_rect.min.x) / a_rect.width()).clamp(0.0, 1.0);
                                    cur_alpha = (t * 255.0).round().clamp(0.0, 255.0) as u8;
                                    result = Some(format_hex_color(hsv.last_rgb, cur_alpha, true));
                                }
                            }

                            let a_t = cur_alpha as f32 / 255.0;
                            let a_x = a_rect.min.x + a_t * a_rect.width();
                            ui.painter().circle(
                                Pos2::new(a_x, a_rect.center().y),
                                6.5,
                                Color32::from_rgba_unmultiplied(
                                    hsv.last_rgb[0],
                                    hsv.last_rgb[1],
                                    hsv.last_rgb[2],
                                    cur_alpha,
                                ),
                                Stroke::new(2.0, Color32::WHITE),
                            );

                            let pct = (a_t * 100.0).round() as u32;
                            ui.label(
                                RichText::new(format!("{pct}%"))
                                    .size(10.5)
                                    .monospace()
                                    .color(theme::MUTED_FOREGROUND),
                            );
                        },
                    );
                }

                // 3. Preset Warna Cepat
                let presets = [
                    "#ffffff", "#0c0c0f", "#3b82f6", "#fbbf24", "#ef4444", "#10b981", "#a855f7",
                    "#ec4899",
                ];
                ui.horizontal(|ui| {
                    let gap = ((inner_w - presets.len() as f32 * 20.0)
                        / (presets.len() - 1) as f32)
                        .clamp(4.0, 14.0);
                    ui.spacing_mut().item_spacing.x = gap;
                    for preset in presets {
                        let pc = parse_hex_color32(preset);
                        let is_cur = current_hex.eq_ignore_ascii_case(preset);
                        let (pr, presp) =
                            ui.allocate_exact_size(Vec2::splat(20.0), egui::Sense::click());
                        ui.painter().rect(
                            pr.shrink(1.0),
                            CornerRadius::same(5),
                            pc,
                            Stroke::new(
                                if is_cur { 2.0 } else { 1.0 },
                                if is_cur {
                                    Color32::WHITE
                                } else {
                                    theme::BORDER_HOVER
                                },
                            ),
                            egui::StrokeKind::Inside,
                        );
                        if presp.clicked() {
                            let [pr, pg, pb, _] = parse_hex_rgba(preset);
                            result = Some(format_hex_color([pr, pg, pb], cur_alpha, allow_alpha));
                        }
                    }
                });
            });
    }

    ui.ctx().data_mut(|d| d.insert_temp(hsv_id, hsv));
    result
}

fn format_hex_color(rgb: [u8; 3], alpha: u8, allow_alpha: bool) -> String {
    if allow_alpha {
        format!("#{:02x}{:02x}{:02x}{:02x}", rgb[0], rgb[1], rgb[2], alpha)
    } else {
        format!("#{:02x}{:02x}{:02x}", rgb[0], rgb[1], rgb[2])
    }
}

fn normalize_hex_input(raw: &str, allow_alpha: bool) -> Option<String> {
    let s = raw.trim().trim_start_matches('#');
    if allow_alpha && s.len() == 8 && s.chars().all(|c| c.is_ascii_hexdigit()) {
        Some(format!("#{}", s.to_ascii_lowercase()))
    } else if s.len() == 6 && s.chars().all(|c| c.is_ascii_hexdigit()) {
        if allow_alpha {
            Some(format!("#{}ff", s.to_ascii_lowercase()))
        } else {
            Some(format!("#{}", s.to_ascii_lowercase()))
        }
    } else if s.len() == 3 && s.chars().all(|c| c.is_ascii_hexdigit()) {
        let mut out = String::from("#");
        for c in s.chars() {
            let lc = c.to_ascii_lowercase();
            out.push(lc);
            out.push(lc);
        }
        if allow_alpha {
            out.push_str("ff");
        }
        Some(out)
    } else {
        None
    }
}

fn paint_checkerboard(painter: &egui::Painter, rect: egui::Rect, cell: f32) {
    let cols = (rect.width() / cell).ceil().max(1.0) as i32;
    let rows = (rect.height() / cell).ceil().max(1.0) as i32;
    let light = Color32::from_rgb(0x4a, 0x4a, 0x56);
    let dark = Color32::from_rgb(0x28, 0x28, 0x30);
    for r in 0..rows {
        for c in 0..cols {
            let x0 = rect.min.x + c as f32 * cell;
            let y0 = rect.min.y + r as f32 * cell;
            let x1 = (x0 + cell).min(rect.max.x);
            let y1 = (y0 + cell).min(rect.max.y);
            let col = if (r + c) % 2 == 0 { light } else { dark };
            painter.rect_filled(
                egui::Rect::from_min_max(Pos2::new(x0, y0), Pos2::new(x1, y1)),
                0.0,
                col,
            );
        }
    }
}

fn paint_alpha_bar(painter: &egui::Painter, rect: egui::Rect, rgb: [u8; 3]) {
    let mut mesh = Mesh::default();
    let left_col = Color32::from_rgba_unmultiplied(rgb[0], rgb[1], rgb[2], 0);
    let right_col = Color32::from_rgba_unmultiplied(rgb[0], rgb[1], rgb[2], 255);
    mesh.colored_vertex(rect.left_top(), left_col);
    mesh.colored_vertex(rect.right_top(), right_col);
    mesh.colored_vertex(rect.right_bottom(), right_col);
    mesh.colored_vertex(rect.left_bottom(), left_col);
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(0, 2, 3);
    painter.add(egui::Shape::mesh(mesh));
}

fn paint_rounded_corner_mask(
    painter: &egui::Painter,
    rect: egui::Rect,
    radius: f32,
    bg_color: Color32,
) {
    let r = radius.min(rect.width() * 0.5).min(rect.height() * 0.5);
    if r <= 0.0 {
        return;
    }
    const SEGMENTS: usize = 8;
    let corners = [
        (
            Pos2::new(rect.min.x, rect.min.y),
            Pos2::new(rect.min.x + r, rect.min.y + r),
            std::f32::consts::PI,
            std::f32::consts::FRAC_PI_2 * 3.0,
        ),
        (
            Pos2::new(rect.max.x, rect.min.y),
            Pos2::new(rect.max.x - r, rect.min.y + r),
            std::f32::consts::FRAC_PI_2 * 3.0,
            std::f32::consts::TAU,
        ),
        (
            Pos2::new(rect.max.x, rect.max.y),
            Pos2::new(rect.max.x - r, rect.max.y - r),
            0.0,
            std::f32::consts::FRAC_PI_2,
        ),
        (
            Pos2::new(rect.min.x, rect.max.y),
            Pos2::new(rect.min.x + r, rect.max.y - r),
            std::f32::consts::FRAC_PI_2,
            std::f32::consts::PI,
        ),
    ];

    let mut mesh = Mesh::default();
    for (outer, center, start_a, end_a) in corners {
        let outer_idx = mesh.vertices.len() as u32;
        mesh.colored_vertex(outer, bg_color);
        for i in 0..=SEGMENTS {
            let t = i as f32 / SEGMENTS as f32;
            let a = start_a + (end_a - start_a) * t;
            let pt = Pos2::new(center.x + r * a.cos(), center.y + r * a.sin());
            mesh.colored_vertex(pt, bg_color);
        }
        for i in 0..SEGMENTS as u32 {
            mesh.add_triangle(outer_idx, outer_idx + 1 + i, outer_idx + 2 + i);
        }
    }
    painter.add(egui::Shape::mesh(mesh));
}

fn paint_sv_square(painter: &egui::Painter, rect: egui::Rect, hue: f32) {
    const COLS: usize = 16;
    const ROWS: usize = 12;
    let mut mesh = Mesh::default();
    for r in 0..=ROWS {
        let v = 1.0 - (r as f32 / ROWS as f32);
        let y = rect.min.y + (r as f32 / ROWS as f32) * rect.height();
        for c in 0..=COLS {
            let s = c as f32 / COLS as f32;
            let x = rect.min.x + s * rect.width();
            let rgb = hsv_to_rgb(hue, s, v);
            mesh.colored_vertex(Pos2::new(x, y), Color32::from_rgb(rgb[0], rgb[1], rgb[2]));
        }
    }
    let stride = COLS + 1;
    for r in 0..ROWS {
        for c in 0..COLS {
            let i0 = (r * stride + c) as u32;
            let i1 = i0 + 1;
            let i2 = i0 + stride as u32;
            let i3 = i2 + 1;
            mesh.add_triangle(i0, i1, i3);
            mesh.add_triangle(i0, i3, i2);
        }
    }
    painter.add(egui::Shape::mesh(mesh));
}

fn paint_hue_bar(painter: &egui::Painter, rect: egui::Rect) {
    let stops = [
        Color32::from_rgb(255, 0, 0),
        Color32::from_rgb(255, 255, 0),
        Color32::from_rgb(0, 255, 0),
        Color32::from_rgb(0, 255, 255),
        Color32::from_rgb(0, 0, 255),
        Color32::from_rgb(255, 0, 255),
        Color32::from_rgb(255, 0, 0),
    ];
    let mut mesh = Mesh::default();
    let n = stops.len() - 1;
    for (i, &c) in stops.iter().enumerate() {
        let x = rect.min.x + (i as f32 / n as f32) * rect.width();
        mesh.colored_vertex(Pos2::new(x, rect.min.y), c);
        mesh.colored_vertex(Pos2::new(x, rect.max.y), c);
    }
    for i in 0..n {
        let base = (i * 2) as u32;
        mesh.add_triangle(base, base + 2, base + 3);
        mesh.add_triangle(base, base + 3, base + 1);
    }
    painter.add(egui::Shape::mesh(mesh));
}

fn rgb_to_hsv(rgb: [u8; 3]) -> (f32, f32, f32) {
    let r = rgb[0] as f32 / 255.0;
    let g = rgb[1] as f32 / 255.0;
    let b = rgb[2] as f32 / 255.0;
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let d = max - min;
    let s = if max == 0.0 { 0.0 } else { d / max };
    let v = max;
    let h = if d == 0.0 {
        0.0
    } else if max == r {
        ((g - b) / d + if g < b { 6.0 } else { 0.0 }) / 6.0
    } else if max == g {
        ((b - r) / d + 2.0) / 6.0
    } else {
        ((r - g) / d + 4.0) / 6.0
    };
    (h, s, v)
}

fn hsv_to_rgb(h: f32, s: f32, v: f32) -> [u8; 3] {
    let i = (h * 6.0).floor() as i32;
    let f = h * 6.0 - i as f32;
    let p = v * (1.0 - s);
    let q = v * (1.0 - f * s);
    let t = v * (1.0 - (1.0 - f) * s);
    let (r, g, b) = match i.rem_euclid(6) {
        0 => (v, t, p),
        1 => (q, v, p),
        2 => (p, v, t),
        3 => (p, q, v),
        4 => (t, p, v),
        _ => (v, p, q),
    };
    [
        (r * 255.0).round().clamp(0.0, 255.0) as u8,
        (g * 255.0).round().clamp(0.0, 255.0) as u8,
        (b * 255.0).round().clamp(0.0, 255.0) as u8,
    ]
}

pub fn parse_hex_rgba(hex: &str) -> [u8; 4] {
    let s = hex.trim().trim_start_matches('#');
    if s.len() >= 8 {
        let r = u8::from_str_radix(&s[0..2], 16).unwrap_or(255);
        let g = u8::from_str_radix(&s[2..4], 16).unwrap_or(255);
        let b = u8::from_str_radix(&s[4..6], 16).unwrap_or(255);
        let a = u8::from_str_radix(&s[6..8], 16).unwrap_or(255);
        [r, g, b, a]
    } else if s.len() >= 6 {
        let r = u8::from_str_radix(&s[0..2], 16).unwrap_or(255);
        let g = u8::from_str_radix(&s[2..4], 16).unwrap_or(255);
        let b = u8::from_str_radix(&s[4..6], 16).unwrap_or(255);
        [r, g, b, 255]
    } else {
        [255, 255, 255, 255]
    }
}

pub fn parse_hex_color32(hex: &str) -> Color32 {
    let [r, g, b, a] = parse_hex_rgba(hex);
    Color32::from_rgba_unmultiplied(r, g, b, a)
}

#[allow(dead_code)]
fn paint_eyedropper_icon(painter: &egui::Painter, center: Pos2, color: Color32) {
    let s = Stroke::new(1.3, color);
    painter.line_segment(
        [
            Pos2::new(center.x - 4.5, center.y + 4.5),
            Pos2::new(center.x + 1.5, center.y - 1.5),
        ],
        s,
    );
    painter.line_segment(
        [
            Pos2::new(center.x - 0.5, center.y - 3.5),
            Pos2::new(center.x + 3.5, center.y + 0.5),
        ],
        s,
    );
    painter.line_segment(
        [
            Pos2::new(center.x + 1.5, center.y - 1.5),
            Pos2::new(center.x + 4.5, center.y - 4.5),
        ],
        Stroke::new(2.2, color),
    );
}

#[cfg(windows)]
fn poll_screen_mouse_buttons() -> (bool, bool) {
    #[link(name = "user32")]
    extern "system" {
        fn GetAsyncKeyState(v_key: i32) -> i16;
    }
    const VK_LBUTTON: i32 = 0x01;
    const VK_RBUTTON: i32 = 0x02;
    const VK_ESCAPE: i32 = 0x1B;
    unsafe {
        let l = (GetAsyncKeyState(VK_LBUTTON) as u16 & 0x8000) != 0;
        let cancel = ((GetAsyncKeyState(VK_RBUTTON) as u16 & 0x8000) != 0)
            || ((GetAsyncKeyState(VK_ESCAPE) as u16 & 0x8000) != 0);
        (l, cancel)
    }
}

#[cfg(windows)]
fn sample_screen_pixel_under_cursor() -> Option<Color32> {
    use std::ffi::c_void;
    use std::ptr::null_mut;

    #[repr(C)]
    struct Point {
        x: i32,
        y: i32,
    }

    #[link(name = "user32")]
    extern "system" {
        fn GetCursorPos(lp_point: *mut Point) -> i32;
        fn GetDC(hwnd: *mut c_void) -> *mut c_void;
        fn ReleaseDC(hwnd: *mut c_void, hdc: *mut c_void) -> i32;
    }

    #[link(name = "gdi32")]
    extern "system" {
        fn GetPixel(hdc: *mut c_void, x: i32, y: i32) -> u32;
    }

    unsafe {
        let mut pt = Point { x: 0, y: 0 };
        if GetCursorPos(&mut pt) == 0 {
            return None;
        }
        let hdc = GetDC(null_mut());
        if hdc.is_null() {
            return None;
        }
        let cr = GetPixel(hdc, pt.x, pt.y);
        ReleaseDC(null_mut(), hdc);
        if cr == 0xFFFF_FFFF {
            return None;
        }
        let r = (cr & 0xFF) as u8;
        let g = ((cr >> 8) & 0xFF) as u8;
        let b = ((cr >> 16) & 0xFF) as u8;
        Some(Color32::from_rgb(r, g, b))
    }
}

#[cfg(not(windows))]
fn poll_screen_mouse_buttons() -> (bool, bool) {
    (false, false)
}

#[cfg(not(windows))]
fn sample_screen_pixel_under_cursor() -> Option<Color32> {
    None
}


/// Pemilih `rona_core::Paint` lengkap (Solid RGBA, Gradien Linear dengan sudut, & Gradien Radial).
/// Memakai swatch gradien live di baris utama dan panel editor inline yang menjaga lebar panel tetap statis.
pub fn paint_picker_field(
    ui: &mut egui::Ui,
    id_salt: impl Hash + std::fmt::Debug,
    label: &str,
    current: &rona_core::Paint,
) -> Option<rona_core::Paint> {
    use rona_core::{GradientStop, Paint};

    let base_id = ui.scope_id().with(id_salt);
    let open_id = base_id.with("paint_open");
    let mut is_open = ui
        .ctx()
        .data(|d| d.get_temp::<bool>(open_id).unwrap_or(false));

    let (mode_idx, mut c0, mut c1, mut angle_deg, mut radius) = match current {
        Paint::Solid(hex) => (0usize, hex.clone(), "#6366F1FF".to_string(), 90.0_f32, 0.85_f32),
        Paint::LinearGradient { start, end, stops } => {
            let s0 = stops
                .first()
                .map(|s| s.color.clone())
                .unwrap_or_else(|| "#FFFFFF".to_string());
            let s1 = stops
                .last()
                .map(|s| s.color.clone())
                .unwrap_or_else(|| "#6366F1".to_string());
            let dx = end[0] - start[0];
            let dy = end[1] - start[1];
            let ang = dy.atan2(dx).to_degrees().rem_euclid(360.0);
            (1usize, s0, s1, ang, 0.85_f32)
        }
        Paint::RadialGradient { radius, stops, .. } => {
            let s0 = stops
                .first()
                .map(|s| s.color.clone())
                .unwrap_or_else(|| "#FFFFFF".to_string());
            let s1 = stops
                .last()
                .map(|s| s.color.clone())
                .unwrap_or_else(|| "#6366F1".to_string());
            (2usize, s0, s1, 90.0_f32, *radius)
        }
        Paint::ConicGradient { stops, .. } => {
            let s0 = stops
                .first()
                .map(|s| s.color.clone())
                .unwrap_or_else(|| "#FFFFFF".to_string());
            let s1 = stops
                .last()
                .map(|s| s.color.clone())
                .unwrap_or_else(|| "#6366F1".to_string());
            (1usize, s0, s1, 90.0_f32, 0.85_f32)
        }
    };

    let build_linear = |a_hex: &str, b_hex: &str, deg: f32| -> Paint {
        let rad = deg.to_radians();
        let dx = rad.cos() * 0.5;
        let dy = rad.sin() * 0.5;
        Paint::LinearGradient {
            start: [(0.5 - dx).clamp(0.0, 1.0), (0.5 - dy).clamp(0.0, 1.0)],
            end: [(0.5 + dx).clamp(0.0, 1.0), (0.5 + dy).clamp(0.0, 1.0)],
            stops: vec![
                GradientStop {
                    offset: 0.0,
                    color: a_hex.to_string(),
                },
                GradientStop {
                    offset: 1.0,
                    color: b_hex.to_string(),
                },
            ],
        }
    };

    let build_radial = |a_hex: &str, b_hex: &str, r: f32| -> Paint {
        Paint::RadialGradient {
            center: [0.5, 0.5],
            radius: r.clamp(0.15, 2.0),
            focal: None,
            stops: vec![
                GradientStop {
                    offset: 0.0,
                    color: a_hex.to_string(),
                },
                GradientStop {
                    offset: 1.0,
                    color: b_hex.to_string(),
                },
            ],
        }
    };

    let mut out: Option<Paint> = None;

    // Baris utama: Label + Pill [Swatch live | Tipe/Hex]
    ui.horizontal(|ui| {
        ui.set_width(ui.available_width());
        ui.label(
            RichText::new(label)
                .size(11.0)
                .color(theme::MUTED_FOREGROUND),
        );
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let pill_resp = egui::Frame::NONE
                .fill(theme::INPUT)
                .stroke(Stroke::new(
                    1.0,
                    if is_open { theme::PRIMARY } else { theme::BORDER },
                ))
                .corner_radius(CornerRadius::same(6))
                .inner_margin(Margin::symmetric(6, 3))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 6.0;
                        let (sw_rect, sw_r) =
                            ui.allocate_exact_size(Vec2::new(28.0, 18.0), egui::Sense::click());
                        let [r0, g0, b0, a0] = parse_hex_rgba(&c0);
                        let [r1, g1, b1, a1] = parse_hex_rgba(&c1);
                        let col0 = Color32::from_rgba_unmultiplied(r0, g0, b0, a0);
                        let col1 = Color32::from_rgba_unmultiplied(r1, g1, b1, a1);
                        if a0 < 255 || (mode_idx > 0 && a1 < 255) {
                            paint_checkerboard(ui.painter(), sw_rect, 4.5);
                        }
                        if mode_idx == 0 {
                            ui.painter().rect_filled(sw_rect, CornerRadius::same(4), col0);
                        } else {
                            let mut mesh = Mesh::default();
                            mesh.colored_vertex(sw_rect.left_top(), col0);
                            mesh.colored_vertex(sw_rect.right_top(), col1);
                            mesh.colored_vertex(sw_rect.right_bottom(), col1);
                            mesh.colored_vertex(sw_rect.left_bottom(), col0);
                            mesh.add_triangle(0, 1, 2);
                            mesh.add_triangle(0, 2, 3);
                            ui.painter().add(egui::Shape::mesh(mesh));
                        }
                        ui.painter().rect_stroke(
                            sw_rect,
                            CornerRadius::same(4),
                            Stroke::new(1.0, Color32::from_white_alpha(65)),
                            egui::StrokeKind::Inside,
                        );
                        let tag = match mode_idx {
                            0 => c0.to_ascii_uppercase(),
                            1 => format!("Linear {}°", angle_deg.round() as i32),
                            _ => "Radial".to_string(),
                        };
                        let lbl_r = ui.add(
                            egui::Label::new(
                                RichText::new(tag)
                                    .size(11.0)
                                    .monospace()
                                    .color(theme::FOREGROUND),
                            )
                            .sense(egui::Sense::click()),
                        );
                        sw_r.union(lbl_r)
                    })
                    .inner
                })
                .inner;
            if pill_resp.hovered() {
                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            }
            if pill_resp
                .on_hover_text("Klik untuk memilih Solid / Gradien")
                .clicked()
            {
                is_open = !is_open;
                ui.ctx().data_mut(|d| d.insert_temp(open_id, is_open));
            }
        });
    });

    if is_open {
        egui::Frame::NONE
            .fill(theme::CONTROL_BG)
            .stroke(Stroke::new(1.0, theme::BORDER))
            .corner_radius(CornerRadius::same(8))
            .inner_margin(Margin::same(8))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.spacing_mut().item_spacing.y = 6.0;

                // Switcher Solid / Linear / Radial
                if let Some(sel) = crate::components::input::segmented_group(
                    ui,
                    base_id.with("paint_mode"),
                    &[
                        (None, "Solid", mode_idx == 0),
                        (None, "Linear", mode_idx == 1),
                        (None, "Radial", mode_idx == 2),
                    ],
                ) {
                    out = Some(match sel {
                        0 => Paint::Solid(c0.clone()),
                        1 => build_linear(&c0, &c1, angle_deg),
                        _ => build_radial(&c0, &c1, radius),
                    });
                }

                if mode_idx == 0 {
                    if let Some(nh) = color_picker_field_rgba(
                        ui,
                        base_id.with("solid_col"),
                        "Warna",
                        &c0,
                    ) {
                        out = Some(Paint::Solid(nh));
                    }
                } else {
                    let mut g_changed = false;
                    if let Some(nh) = color_picker_field_rgba(
                        ui,
                        base_id.with("grad_c0"),
                        if mode_idx == 1 { "Warna Awal" } else { "Warna Pusat" },
                        &c0,
                    ) {
                        c0 = nh;
                        g_changed = true;
                    }
                    if let Some(nh) = color_picker_field_rgba(
                        ui,
                        base_id.with("grad_c1"),
                        if mode_idx == 1 { "Warna Akhir" } else { "Warna Tepi" },
                        &c1,
                    ) {
                        c1 = nh;
                        g_changed = true;
                    }
                    if mode_idx == 1 {
                        if crate::components::input::compact_number_row(
                            ui,
                            "Sudut",
                            &mut angle_deg,
                            0.0..=360.0,
                            1.0,
                            "°",
                            crate::components::input::UnitPlacement::End,
                            0,
                        ) {
                            g_changed = true;
                        }
                    } else if crate::components::input::compact_number_row(
                        ui,
                        "Radius",
                        &mut radius,
                        0.15..=1.8,
                        0.02,
                        "x",
                        crate::components::input::UnitPlacement::End,
                        2,
                    ) {
                        g_changed = true;
                    }

                    // 4 preset gradien cepat
                    let presets: &[(&str, &str, &str)] = &[
                        ("Sunset", "#FF512F", "#F09819"),
                        ("Ocean", "#06B6D4", "#3B82F6"),
                        ("Neon", "#A855F7", "#EC4899"),
                        ("Emas", "#FDE047", "#F59E0B"),
                    ];
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 4.0;
                        let w = ((ui.available_width() - 12.0) / 4.0).max(24.0);
                        for (name, p0, p1) in presets {
                            let (r, resp) =
                                ui.allocate_exact_size(Vec2::new(w, 16.0), egui::Sense::click());
                            let [ar, ag, ab, _] = parse_hex_rgba(p0);
                            let [br, bg, bb, _] = parse_hex_rgba(p1);
                            let mut mesh = Mesh::default();
                            mesh.colored_vertex(r.left_top(), Color32::from_rgb(ar, ag, ab));
                            mesh.colored_vertex(r.right_top(), Color32::from_rgb(br, bg, bb));
                            mesh.colored_vertex(r.right_bottom(), Color32::from_rgb(br, bg, bb));
                            mesh.colored_vertex(r.left_bottom(), Color32::from_rgb(ar, ag, ab));
                            mesh.add_triangle(0, 1, 2);
                            mesh.add_triangle(0, 2, 3);
                            ui.painter().add(egui::Shape::mesh(mesh));
                            ui.painter().rect_stroke(
                                r,
                                CornerRadius::same(3),
                                Stroke::new(1.0, Color32::from_white_alpha(45)),
                                egui::StrokeKind::Inside,
                            );
                            if resp.on_hover_text(*name).clicked() {
                                c0 = (*p0).to_string();
                                c1 = (*p1).to_string();
                                g_changed = true;
                            }
                        }
                    });

                    if g_changed {
                        out = Some(if mode_idx == 1 {
                            build_linear(&c0, &c1, angle_deg)
                        } else {
                            build_radial(&c0, &c1, radius)
                        });
                    }
                }
            });
    }

    out
}
