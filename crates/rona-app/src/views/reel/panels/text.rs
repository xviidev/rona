use crate::components::color_picker::color_picker_field;
use crate::components::icons::Icon;
use crate::components::panel::{panel_content, panel_header_tabs, panel_tab};
use crate::state::ReelActions;
use crate::theme;
use egui::{Color32, CornerRadius, Margin, RichText, Stroke, Vec2};
use rona_core::{
    Bindable, Paint, RonaBody, TextAlign, TextBackgroundMode, DEFAULT_FONT_FAMILIES as FONT_CHOICES,
};
use rona_reel::ReelWorkspace;

#[derive(Clone)]
struct TextForm {
    font_family: String,
    font_size: f32,
    font_weight: u16,
    color: String,
    bg_color: Option<String>,
    bg_radius: f32,
    bg_mode: TextBackgroundMode,
    stroke_color: Option<String>,
    stroke_width: f32,
    shadow: bool,
    align: TextAlign,
    letter_spacing: f32,
    line_height: f32,
    bold: bool,
    italic: bool,
}

impl Default for TextForm {
    fn default() -> Self {
        Self {
            font_family: "Segoe UI".to_string(),
            font_size: 48.0,
            font_weight: 700,
            color: "#ffffff".to_string(),
            bg_color: None,
            bg_radius: 10.0,
            bg_mode: TextBackgroundMode::Box,
            stroke_color: None,
            stroke_width: 4.0,
            shadow: false,
            align: TextAlign::Center,
            letter_spacing: 0.0,
            line_height: 1.2,
            bold: true,
            italic: false,
        }
    }
}

impl TextForm {
    fn from_body(body: &RonaBody) -> Self {
        if let RonaBody::Text {
            font_family,
            font_size,
            font_weight,
            italic,
            letter_spacing,
            line_height,
            align,
            fill,
            stroke,
            background,
            shadow,
            ..
        } = body
        {
            Self {
                font_family: font_family.fallback().clone(),
                font_size: *font_size,
                font_weight: *font_weight,
                color: fill.fallback().primary_hex().to_string(),
                bg_color: background
                    .as_ref()
                    .map(|b| b.paint.primary_hex().to_string()),
                bg_radius: background.as_ref().map_or(10.0, |b| b.corner_radius),
                bg_mode: background.as_ref().map_or(TextBackgroundMode::Box, |b| b.mode),
                stroke_color: stroke.as_ref().map(|s| s.paint.primary_hex().to_string()),
                stroke_width: stroke.as_ref().map_or(4.0, |s| s.width),
                shadow: shadow.is_some(),
                align: *align,
                letter_spacing: *letter_spacing,
                line_height: *line_height,
                bold: *font_weight >= 600,
                italic: *italic,
            }
        } else {
            Self::default()
        }
    }

    fn into_body(&self, text: &str) -> RonaBody {
        let mut body = rona_reel::default_text_body(text);
        if let RonaBody::Text {
            ref mut font_family,
            ref mut font_size,
            ref mut font_weight,
            ref mut italic,
            ref mut letter_spacing,
            ref mut line_height,
            ref mut align,
            ref mut fill,
            ref mut stroke,
            ref mut background,
            ref mut shadow,
            ..
        } = body
        {
            *font_family = Bindable::Static(self.font_family.clone());
            *font_size = self.font_size;
            *font_weight = if self.font_weight > 0 {
                self.font_weight
            } else if self.bold {
                700
            } else {
                400
            };
            *italic = self.italic;
            *letter_spacing = self.letter_spacing;
            *line_height = self.line_height;
            *align = self.align;
            *fill = Bindable::Static(Paint::Solid(self.color.clone()));
            *stroke = self
                .stroke_color
                .as_deref()
                .map(|c| rona_reel::make_text_stroke(c, self.stroke_width));
            *background = self.bg_color.as_deref().map(|c| {
                let mut bg = rona_reel::make_text_bg(c, self.bg_radius);
                bg.mode = self.bg_mode;
                bg
            });
            *shadow = if self.shadow {
                Some(rona_reel::make_text_shadow())
            } else {
                None
            };
        }
        body
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Default)]
enum TextEditorTab {
    #[default]
    Text,
    Style,
    Template,
}

fn cached_text_presets() -> &'static [rona_core::RonaPackage] {
    static CACHE: std::sync::OnceLock<Vec<rona_core::RonaPackage>> =
        std::sync::OnceLock::new();
    CACHE.get_or_init(crate::ronafiles::text_presets::builtin_text_templates)
}

const WEIGHT_CHOICES: &[(u16, &str)] = &[
    (400, "Regular (400)"),
    (500, "Medium (500)"),
    (600, "SemiBold (600)"),
    (700, "Bold (700)"),
    (900, "Black (900)"),
];

pub fn show(ui: &mut egui::Ui, workspace: &ReelWorkspace, actions: &mut ReelActions) {
    let selected_text = workspace.selected_clip_id.and_then(|id| {
        workspace.track(0).and_then(|t| {
            t.children
                .iter()
                .find(|c| c.id == id && matches!(c.body, RonaBody::Text { .. }))
        })
    });

    let tab_id = ui.id().with("text_editor_active_tab");
    let draft_text_id = ui.id().with("custom_text_draft");
    let draft_style_id = ui.id().with("custom_style_draft");

    let mut active_tab = ui
        .ctx()
        .data(|d| d.get_temp::<TextEditorTab>(tab_id).unwrap_or_default());

    let (mut text_val, mut style, editing_clip_id) = if let Some(clip) = selected_text {
        let mut st = TextForm::from_body(&clip.body);
        if let Some([r, g, b]) = rona_reel::eval_clip_color(clip, workspace.current_time) {
            st.color = format!("#{:02x}{:02x}{:02x}", r, g, b);
        }
        (
            rona_reel::clip_text(clip).unwrap_or_default().to_string(),
            st,
            Some(clip.id),
        )
    } else {
        let d_text = ui
            .ctx()
            .data(|d| d.get_temp::<String>(draft_text_id))
            .unwrap_or_default();
        let d_style = ui
            .ctx()
            .data(|d| d.get_temp::<TextForm>(draft_style_id))
            .unwrap_or_default();
        (d_text, d_style, None)
    };

    let mut changed = false;

    panel_header_tabs(
        ui,
        "text_editor_tabs",
        |ui| {
            ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Wrap);
            ui.spacing_mut().item_spacing.y = 8.0;

            // 1. Tombol Aksi Utama / Status Klip
            if editing_clip_id.is_some() {
                ui.horizontal(|ui| {
                    ui.add(Icon::Type.image(14.0, theme::REEL_INK));
                    ui.label(
                        RichText::new("Mengedit Klip Teks")
                            .size(12.5)
                            .strong()
                            .color(theme::FOREGROUND),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui
                            .add(
                                egui::Button::image_and_text(
                                    Icon::Plus.image(12.0, theme::FOREGROUND),
                                    RichText::new("Teks Baru")
                                        .size(11.5)
                                        .color(theme::FOREGROUND),
                                )
                                .fill(theme::CARD)
                                .stroke(Stroke::new(1.0, theme::BORDER))
                                .corner_radius(CornerRadius::same(theme::RADIUS_SM)),
                            )
                            .on_hover_text("Batalkan seleksi untuk menambah teks baru")
                            .clicked()
                        {
                            actions.deselect_clip = true;
                        }
                    });
                });
            } else if ui
                .add(
                    egui::Button::image_and_text(
                        Icon::Plus.image(15.0, theme::PRIMARY_FOREGROUND),
                        RichText::new("Tambah Teks ke Timeline")
                            .color(theme::PRIMARY_FOREGROUND)
                            .size(13.0)
                            .strong(),
                    )
                    .fill(theme::PRIMARY)
                    .stroke(Stroke::new(1.0, theme::PRIMARY_HOVER))
                    .min_size(Vec2::new(ui.available_width(), 34.0))
                    .corner_radius(CornerRadius::same(theme::RADIUS_MD)),
                )
                .clicked()
            {
                let final_text = if text_val.trim().is_empty() {
                    "Teks Baru".to_string()
                } else {
                    text_val.clone()
                };
                let body = style.into_body(&final_text);
                actions.add_text_preset = Some((final_text, body));
            }

            // 2. Input Teks Melayang di Atas
            let mut input_focused = false;
            egui::Frame::NONE
                .fill(theme::INPUT)
                .stroke(Stroke::new(1.0, theme::BORDER))
                .corner_radius(CornerRadius::same(theme::RADIUS_MD))
                .inner_margin(Margin::symmetric(10, 7))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal_top(|ui| {
                        ui.add_space(1.0);
                        ui.vertical(|ui| {
                            ui.add_space(3.0);
                            ui.add(Icon::Type.image(13.0, theme::SUBTLE_FOREGROUND));
                        });
                        let edit_resp = ui.add(
                            egui::TextEdit::multiline(&mut text_val)
                                .hint_text("Ketik teks...")
                                .frame(false)
                                .desired_rows(2)
                                .desired_width(ui.available_width()),
                        );
                        input_focused = edit_resp.has_focus();
                        if edit_resp.changed() {
                            changed = true;
                        }
                    });
                });

            if editing_clip_id.is_none()
                && input_focused
                && ui.input(|i| i.modifiers.command && i.key_pressed(egui::Key::Enter))
            {
                let final_text = if text_val.trim().is_empty() {
                    "Teks Baru".to_string()
                } else {
                    text_val.clone()
                };
                let body = style.into_body(&final_text);
                actions.add_text_preset = Some((final_text, body));
            }
        },
        |ui| {
            for (target, icon, label) in [
                (TextEditorTab::Text, Some(Icon::Type), "Teks"),
                (TextEditorTab::Style, Some(Icon::Sparkles), "Gaya"),
                (TextEditorTab::Template, Some(Icon::Layers), "Template"),
            ] {
                if panel_tab(ui, icon, label, active_tab == target) {
                    active_tab = target;
                }
            }
        },
    );
    ui.ctx().data_mut(|d| d.insert_temp(tab_id, active_tab));

    // 4. Area Konten Scrollable
    let scope_id = editing_clip_id
        .map(|id| id.as_u128())
        .unwrap_or(0xDEAD_BEEF);

    panel_content(ui, "text_panel_scroll", |ui, avail_w| {
        ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Wrap);

                    match active_tab {
                        TextEditorTab::Text => {
                            section_card(ui, avail_w, |ui| {
                                ui.label(
                                    RichText::new("Tipografi")
                                        .size(11.5)
                                        .strong()
                                        .color(theme::FOREGROUND),
                                );

                                ui.horizontal(|ui| {
                                    ui.label(
                                        RichText::new("Font")
                                            .size(11.0)
                                            .color(theme::MUTED_FOREGROUND),
                                    );
                                    ui.with_layout(
                                        egui::Layout::right_to_left(egui::Align::Center),
                                        |ui| {
                                            egui::ComboBox::from_id_salt((scope_id, "font_family"))
                                                .width(154.0)
                                                .selected_text(&style.font_family)
                                                .show_ui(ui, |ui| {
                                                    if ui
                                                        .selectable_value(
                                                            &mut style.font_family,
                                                            "Default".to_string(),
                                                            "Default (Bawaan)",
                                                        )
                                                        .clicked()
                                                    {
                                                        changed = true;
                                                    }
                                                    for &f in FONT_CHOICES {
                                                        if ui
                                                            .selectable_value(
                                                                &mut style.font_family,
                                                                f.to_string(),
                                                                f,
                                                            )
                                                            .clicked()
                                                        {
                                                            changed = true;
                                                        }
                                                    }
                                                    for sys_fam in rona_render::list_system_font_families() {
                                                        if !FONT_CHOICES.contains(&sys_fam.as_str())
                                                            && ui
                                                                .selectable_value(
                                                                    &mut style.font_family,
                                                                    sys_fam.clone(),
                                                                    sys_fam,
                                                                )
                                                                .clicked()
                                                        {
                                                            changed = true;
                                                        }
                                                    }
                                                });
                                        },
                                    );
                                });

                                ui.horizontal(|ui| {
                                    ui.label(
                                        RichText::new("Ketebalan")
                                            .size(11.0)
                                            .color(theme::MUTED_FOREGROUND),
                                    );
                                    ui.with_layout(
                                        egui::Layout::right_to_left(egui::Align::Center),
                                        |ui| {
                                            let cur_lbl = WEIGHT_CHOICES
                                                .iter()
                                                .find(|(w, _)| *w == style.font_weight)
                                                .map(|(_, l)| *l)
                                                .unwrap_or("Bold (700)");
                                            egui::ComboBox::from_id_salt((scope_id, "font_weight"))
                                                .width(154.0)
                                                .selected_text(cur_lbl)
                                                .show_ui(ui, |ui| {
                                                    for &(w, lbl) in WEIGHT_CHOICES {
                                                        if ui
                                                            .selectable_value(
                                                                &mut style.font_weight,
                                                                w,
                                                                lbl,
                                                            )
                                                            .clicked()
                                                        {
                                                            style.bold = w >= 600;
                                                            changed = true;
                                                        }
                                                    }
                                                });
                                        },
                                    );
                                });

                                if text_slider_row(
                                    ui,
                                    "Ukuran Font",
                                    &mut style.font_size,
                                    16.0..=140.0,
                                    " px",
                                    0,
                                ) {
                                    changed = true;
                                }

                                ui.columns(2, |cols| {
                                    if toggle_pill_btn(
                                        &mut cols[0],
                                        "B  Tebal",
                                        style.bold,
                                    ) {
                                        style.bold = !style.bold;
                                        style.font_weight = if style.bold { 700 } else { 400 };
                                        changed = true;
                                    }
                                    if toggle_pill_btn(
                                        &mut cols[1],
                                        "I  Miring",
                                        style.italic,
                                    ) {
                                        style.italic = !style.italic;
                                        changed = true;
                                    }
                                });

                                ui.label(
                                    RichText::new("Perataan")
                                        .size(10.5)
                                        .color(theme::MUTED_FOREGROUND),
                                );
                                ui.columns(3, |cols| {
                                    let align_opts = [
                                        (TextAlign::Left, "Kiri"),
                                        (TextAlign::Center, "Tengah"),
                                        (TextAlign::Right, "Kanan"),
                                    ];
                                    for (i, (al, lbl)) in align_opts.iter().enumerate() {
                                        if toggle_pill_btn(&mut cols[i], lbl, style.align == *al) {
                                            style.align = *al;
                                            changed = true;
                                        }
                                    }
                                });

                                if text_slider_row(
                                    ui,
                                    "Jarak Huruf",
                                    &mut style.letter_spacing,
                                    -4.0..=20.0,
                                    " px",
                                    1,
                                ) {
                                    changed = true;
                                }
                                if text_slider_row(
                                    ui,
                                    "Tinggi Baris",
                                    &mut style.line_height,
                                    0.8..=2.2,
                                    "x",
                                    2,
                                ) {
                                    changed = true;
                                }
                            });
                        }
                        TextEditorTab::Style => {
                            section_card(ui, avail_w, |ui| {
                                ui.label(
                                    RichText::new("Warna Teks")
                                        .size(11.5)
                                        .strong()
                                        .color(theme::FOREGROUND),
                                );

                                if let Some(new_hex) = color_picker_field(
                                    ui,
                                    (scope_id, "text_color"),
                                    "Warna Utama",
                                    &style.color,
                                ) {
                                    style.color = new_hex;
                                    changed = true;
                                }
                            });

                            section_card(ui, avail_w, |ui| {
                                ui.label(
                                    RichText::new("Outline & Bayangan")
                                        .size(11.5)
                                        .strong()
                                        .color(theme::FOREGROUND),
                                );

                                let mut has_stroke = style.stroke_color.is_some();
                                if ui
                                    .checkbox(&mut has_stroke, "Garis Pinggir (Outline)")
                                    .changed()
                                {
                                    style.stroke_color = if has_stroke {
                                        Some("#0c0c0f".to_string())
                                    } else {
                                        None
                                    };
                                    changed = true;
                                }
                                let stroke_preview = style
                                    .stroke_color
                                    .clone()
                                    .unwrap_or_else(|| "#0c0c0f".to_string());
                                ui.add_enabled_ui(has_stroke, |ui| {
                                    if let Some(new_sc) = color_picker_field(
                                        ui,
                                        (scope_id, "text_stroke_color"),
                                        "Warna Outline",
                                        &stroke_preview,
                                    ) {
                                        style.stroke_color = Some(new_sc);
                                        changed = true;
                                    }
                                    if text_slider_row(
                                        ui,
                                        "Tebal Outline",
                                        &mut style.stroke_width,
                                        1.0..=16.0,
                                        " px",
                                        1,
                                    ) {
                                        changed = true;
                                    }
                                });

                                if ui
                                    .checkbox(&mut style.shadow, "Bayangan Teks (Shadow)")
                                    .changed()
                                {
                                    changed = true;
                                }
                            });

                            section_card(ui, avail_w, |ui| {
                                ui.label(
                                    RichText::new("Latar Belakang Pill")
                                        .size(11.5)
                                        .strong()
                                        .color(theme::FOREGROUND),
                                );

                                let mut has_bg = style.bg_color.is_some();
                                if ui.checkbox(&mut has_bg, "Aktifkan Latar Pill").changed() {
                                    style.bg_color = if has_bg {
                                        Some("#0c0c0f".to_string())
                                    } else {
                                        None
                                    };
                                    changed = true;
                                }
                                let bg_preview = style
                                    .bg_color
                                    .clone()
                                    .unwrap_or_else(|| "#0c0c0f".to_string());
                                ui.add_enabled_ui(has_bg, |ui| {
                                    if let Some(new_bg) = color_picker_field(
                                        ui,
                                        (scope_id, "text_bg_color"),
                                        "Warna Latar",
                                        &bg_preview,
                                    ) {
                                        style.bg_color = Some(new_bg);
                                        changed = true;
                                    }
                                    if text_slider_row(
                                        ui,
                                        "Radius Sudut",
                                        &mut style.bg_radius,
                                        0.0..=32.0,
                                        " px",
                                        0,
                                    ) {
                                        changed = true;
                                    }
                                    ui.add_space(4.0);
                                    ui.columns(2, |cols| {
                                        if toggle_pill_btn(
                                            &mut cols[0],
                                            "Kotak Utuh",
                                            style.bg_mode == TextBackgroundMode::Box,
                                        ) {
                                            style.bg_mode = TextBackgroundMode::Box;
                                            changed = true;
                                        }
                                        if toggle_pill_btn(
                                            &mut cols[1],
                                            "Per Baris",
                                            style.bg_mode == TextBackgroundMode::PerLine,
                                        ) {
                                            style.bg_mode = TextBackgroundMode::PerLine;
                                            changed = true;
                                        }
                                    });
                                });
                            });
                        }
                        TextEditorTab::Template => {
                            ui.spacing_mut().item_spacing.y = 4.0;
                            for pkg in cached_text_presets() {
                                if draw_preset_card(ui, pkg, editing_clip_id.is_some()) {
                                    let preset_style = TextForm::from_body(&pkg.root.body);
                                    if editing_clip_id.is_some() {
                                        style = preset_style;
                                        changed = true;
                                    } else {
                                        let default_txt = match &pkg.root.body {
                                            RonaBody::Text { text, .. } => text.fallback().as_str(),
                                            _ => pkg.manifest.name.as_str(),
                                        };
                                        let final_text = if text_val.trim().is_empty() {
                                            default_txt.to_string()
                                        } else {
                                            text_val.clone()
                                        };
                                        let body = preset_style.into_body(&final_text);
                                        actions.add_text_preset = Some((final_text, body));
                                    }
                                }
                            }
                        }
                    }
    });

    if let Some(clip_id) = editing_clip_id {
        if changed {
            let body = style.into_body(&text_val);
            actions.update_text_clip = Some((0, clip_id, text_val, body));
        }
    } else {
        ui.ctx().data_mut(|d| {
            d.insert_temp(draft_text_id, text_val);
            d.insert_temp(draft_style_id, style);
        });
    }
}

fn toggle_pill_btn(ui: &mut egui::Ui, label: &str, active: bool) -> bool {
    let btn = egui::Button::new(
        RichText::new(label)
            .size(11.0)
            .color(if active {
                theme::FOREGROUND
            } else {
                theme::MUTED_FOREGROUND
            }),
    )
    .fill(if active {
        theme::ACCENT_ACTIVE
    } else {
        theme::INPUT
    })
    .stroke(Stroke::new(
        1.0,
        if active { theme::PRIMARY } else { theme::BORDER },
    ))
    .corner_radius(CornerRadius::same(theme::RADIUS_SM));

    let resp = ui.add_sized(Vec2::new(ui.available_width(), 26.0), btn);
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    resp.clicked()
}

fn draw_preset_card(
    ui: &mut egui::Ui,
    pkg: &rona_core::RonaPackage,
    apply_mode: bool,
) -> bool {
    let row_w = ui.available_width().max(180.0);
    let (row_rect, row_resp) =
        ui.allocate_exact_size(Vec2::new(row_w, 58.0), egui::Sense::click());
    let hover_t = ui.ctx().animate_bool(row_resp.id, row_resp.hovered());

    let row_bg = theme::lerp_color(Color32::TRANSPARENT, theme::CARD_HOVER, hover_t);
    let row_border = theme::lerp_color(Color32::TRANSPARENT, theme::BORDER, hover_t);

    let p = ui.painter_at(row_rect);
    p.rect(
        row_rect,
        CornerRadius::same(theme::RADIUS_MD),
        row_bg,
        Stroke::new(1.0, row_border),
        egui::StrokeKind::Inside,
    );

    // 1. Mini Preview Gaya Teks (64x38px aspect-video, sejajar MediaCover di media.rs)
    let thumb_rect = egui::Rect::from_min_size(
        egui::pos2(row_rect.min.x + 8.0, row_rect.center().y - 19.0),
        Vec2::new(64.0, 38.0),
    );
    p.rect(
        thumb_rect,
        CornerRadius::same(theme::RADIUS_SM),
        Color32::from_rgb(0x1c, 0x1c, 0x22),
        Stroke::new(1.0, theme::BORDER),
        egui::StrokeKind::Inside,
    );

    let preset_style = TextForm::from_body(&pkg.root.body);
    let fg = parse_hex_color(&preset_style.color);
    let is_bold = preset_style.bold || preset_style.font_weight >= 600;
    let font_id = egui::FontId::new(
        16.0,
        theme::resolve_text_font_family(ui.ctx(), &preset_style.font_family, is_bold),
    );
    let tp_prev = ui.painter_at(thumb_rect);
    if let Some(ref bg_hex) = preset_style.bg_color {
        let bg_c = parse_hex_color(bg_hex);
        let pill = egui::Rect::from_center_size(thumb_rect.center(), Vec2::new(36.0, 22.0));
        tp_prev.rect_filled(pill, CornerRadius::same(4), bg_c);
    }
    if preset_style.shadow {
        tp_prev.text(
            thumb_rect.center() + egui::vec2(1.5, 1.5),
            egui::Align2::CENTER_CENTER,
            "Aa",
            font_id.clone(),
            Color32::from_black_alpha(180),
        );
    }
    if let Some(ref sc_hex) = preset_style.stroke_color {
        let sc = parse_hex_color(sc_hex);
        for (ox, oy) in [(-1.2, 0.0), (1.2, 0.0), (0.0, -1.2), (0.0, 1.2)] {
            tp_prev.text(
                thumb_rect.center() + egui::vec2(ox, oy),
                egui::Align2::CENTER_CENTER,
                "Aa",
                font_id.clone(),
                sc,
            );
        }
    }
    tp_prev.text(
        thumb_rect.center(),
        egui::Align2::CENTER_CENTER,
        "Aa",
        font_id,
        fg,
    );

    // 2. Tombol Aksi di kanan (sejajar tombol Add di media.rs)
    let add_rect = egui::Rect::from_center_size(
        egui::pos2(row_rect.max.x - 20.0, row_rect.center().y),
        Vec2::splat(26.0),
    );
    let add_bg = theme::lerp_color(theme::CARD, theme::PRIMARY, hover_t);
    let add_border = theme::lerp_color(theme::BORDER, theme::PRIMARY_HOVER, hover_t);
    let add_tint = theme::lerp_color(theme::FOREGROUND, theme::PRIMARY_FOREGROUND, hover_t);
    p.rect(
        add_rect,
        CornerRadius::same(theme::RADIUS_MD),
        add_bg,
        Stroke::new(1.0, add_border),
        egui::StrokeKind::Inside,
    );
    let action_icon = if apply_mode {
        Icon::Sparkles
    } else {
        Icon::Plus
    };
    action_icon
        .image(14.0, add_tint)
        .paint_at(ui, egui::Rect::from_center_size(add_rect.center(), Vec2::splat(14.0)));

    // 3. Judul + Subtitle
    let text_left = thumb_rect.max.x + 10.0;
    let text_right = add_rect.min.x - 8.0;
    let tp = ui.painter_at(egui::Rect::from_min_max(
        egui::pos2(text_left, row_rect.min.y),
        egui::pos2(text_right.max(text_left), row_rect.max.y),
    ));
    tp.text(
        egui::pos2(text_left, row_rect.center().y - 8.0),
        egui::Align2::LEFT_CENTER,
        &pkg.manifest.name,
        egui::FontId::proportional(12.5),
        theme::FOREGROUND,
    );
    tp.text(
        egui::pos2(text_left, row_rect.center().y + 9.0),
        egui::Align2::LEFT_CENTER,
        &pkg.manifest.description,
        egui::FontId::proportional(11.0),
        theme::MUTED_FOREGROUND,
    );

    if row_resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    let tip = if apply_mode {
        "Terapkan gaya ke klip terpilih"
    } else {
        "Tambahkan teks dengan gaya ini"
    };
    row_resp.on_hover_text(tip).clicked()
}

fn section_card(ui: &mut egui::Ui, width: f32, add_contents: impl FnOnce(&mut egui::Ui)) {
    egui::Frame::NONE
        .fill(theme::CARD)
        .stroke(Stroke::new(1.0, theme::BORDER))
        .corner_radius(CornerRadius::same(theme::RADIUS_MD))
        .inner_margin(Margin::same(12))
        .show(ui, |ui| {
            ui.set_width((width - 26.0).max(140.0));
            ui.spacing_mut().item_spacing.y = 8.0;
            add_contents(ui);
        });
}

fn text_slider_row<Num: egui::emath::Numeric>(
    ui: &mut egui::Ui,
    label: &str,
    value: &mut Num,
    range: std::ops::RangeInclusive<Num>,
    suffix: &str,
    max_decimals: usize,
) -> bool {
    let mut changed = false;
    let w = ui.available_width().max(120.0);
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 3.0;
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(label)
                    .size(10.5)
                    .color(theme::MUTED_FOREGROUND),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let mut v = *value;
                if ui
                    .add(
                        egui::DragValue::new(&mut v)
                            .range(range.clone())
                            .suffix(suffix)
                            .max_decimals(max_decimals),
                    )
                    .changed()
                {
                    *value = v;
                    changed = true;
                }
            });
        });
        ui.spacing_mut().slider_width = (w - 4.0).max(80.0);
        if ui
            .add(
                egui::Slider::new(value, range)
                    .show_value(false)
                    .trailing_fill(true),
            )
            .changed()
        {
            changed = true;
        }
    });
    changed
}

fn parse_hex_color(hex: &str) -> Color32 {
    let s = hex.trim().trim_start_matches('#');
    if s.len() >= 6 {
        let r = u8::from_str_radix(&s[0..2], 16).unwrap_or(255);
        let g = u8::from_str_radix(&s[2..4], 16).unwrap_or(255);
        let b = u8::from_str_radix(&s[4..6], 16).unwrap_or(255);
        Color32::from_rgb(r, g, b)
    } else {
        Color32::WHITE
    }
}
