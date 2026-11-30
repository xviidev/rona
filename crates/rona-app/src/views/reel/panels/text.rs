use crate::components::button::{icon_button, icon_text_button, primary_button, subtle_button, ButtonSize, IconButtonSize};
use crate::components::color_picker::{color_picker_field, parse_hex_color32};
use crate::components::icons::Icon;
use crate::components::input::{segmented_group, select_row, switch_row};
use crate::components::panel::{panel_content, panel_header_tabs, panel_section, panel_tab};
use crate::components::slider::stacked_slider_row;
use crate::components::typography::font_family_picker;
use crate::state::ReelActions;
use crate::theme;
use egui::{Color32, CornerRadius, Margin, RichText, Stroke, Vec2};
use rona_core::{Paint, Rona, RonaBody, TextAlign, TextBackgroundMode, TextDoc, TextSpan};
use rona_reel::{CaptionPresetKind, ReelWorkspace};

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
    fn from_node(node: &Rona) -> Self {
        if let RonaBody::Text(doc) = &node.body {
            let primary_col = doc
                .spans
                .first()
                .and_then(|s| s.fill.as_ref().map(|f| f.fallback().primary_hex()))
                .unwrap_or_else(|| doc.fill.primary_hex())
                .to_string();
            Self {
                font_family: doc.font_family.clone(),
                font_size: doc.font_size,
                font_weight: doc.font_weight,
                color: primary_col,
                bg_color: doc
                    .background
                    .as_ref()
                    .map(|b| b.paint.primary_hex().to_string()),
                bg_radius: doc.background.as_ref().map_or(10.0, |b| b.corner_radius),
                bg_mode: doc
                    .background
                    .as_ref()
                    .map_or(TextBackgroundMode::Box, |b| b.mode),
                stroke_color: doc
                    .stroke
                    .as_ref()
                    .map(|s| s.paint.primary_hex().to_string()),
                stroke_width: doc.stroke.as_ref().map_or(4.0, |s| s.width),
                shadow: !node.style.drop_shadows.is_empty(),
                align: doc.align,
                letter_spacing: doc.letter_spacing,
                line_height: doc.line_height,
                bold: doc.font_weight >= 600,
                italic: doc.italic,
            }
        } else {
            Self::default()
        }
    }

    fn into_body(&self, text: &str) -> RonaBody {
        let weight = if self.font_weight > 0 {
            self.font_weight
        } else if self.bold {
            700
        } else {
            400
        };
        RonaBody::Text(TextDoc {
            spans: vec![TextSpan::plain(text)],
            font_family: self.font_family.clone(),
            font_size: self.font_size,
            font_weight: weight,
            italic: self.italic,
            fill: Paint::Solid(self.color.clone()),
            stroke: self
                .stroke_color
                .as_deref()
                .map(|c| rona_reel::make_text_stroke(c, self.stroke_width)),
            align: self.align,
            line_height: self.line_height,
            letter_spacing: self.letter_spacing,
            wrap_width: Some(950.0),
            ellipsis: false,
            background: self.bg_color.as_deref().map(|c| {
                let mut bg = rona_reel::make_text_bg(c, self.bg_radius);
                bg.mode = self.bg_mode;
                bg
            }),
        })
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Default)]
enum TextEditorTab {
    #[default]
    Text,
    Style,
    Template,
    Subtitle,
}

#[derive(Clone)]
struct SubtitleDraft {
    preset: CaptionPresetKind,
    input_text: String,
    start_sec: f32,
    duration_sec: f32,
    max_words: usize,
    replace_existing: bool,
    font_size: f32,
    base_color: String,
    active_color: String,
    use_pill: bool,
    pill_color: String,
    active_scale: f32,
    y_offset: f32,
}

impl SubtitleDraft {
    fn from_preset(preset: CaptionPresetKind, cw: u32, ch: u32) -> Self {
        let st = preset.style(cw, ch);
        Self {
            preset,
            input_text: String::new(),
            start_sec: 0.0,
            duration_sec: 5.0,
            max_words: 4,
            replace_existing: true,
            font_size: st.font_size,
            base_color: st.base_fill.primary_hex().to_string(),
            active_color: st.active_fill.primary_hex().to_string(),
            use_pill: st.active_highlight.is_some(),
            pill_color: st
                .active_highlight
                .as_ref()
                .map(|p| p.primary_hex().to_string())
                .unwrap_or_else(|| "#6366F1".to_string()),
            active_scale: st.active_scale,
            y_offset: st.y_offset,
        }
    }

    fn apply_preset(&mut self, preset: CaptionPresetKind, cw: u32, ch: u32) {
        let st = preset.style(cw, ch);
        self.preset = preset;
        self.font_size = st.font_size;
        self.base_color = st.base_fill.primary_hex().to_string();
        self.active_color = st.active_fill.primary_hex().to_string();
        self.use_pill = st.active_highlight.is_some();
        if let Some(hl) = st.active_highlight {
            self.pill_color = hl.primary_hex().to_string();
        }
        self.active_scale = st.active_scale;
        self.y_offset = st.y_offset;
    }

    fn to_caption_style(&self, cw: u32, ch: u32) -> rona_core::CaptionStyle {
        let mut st = self.preset.style(cw, ch);
        st.font_size = self.font_size;
        st.base_fill = Paint::Solid(self.base_color.clone());
        st.active_fill = Paint::Solid(self.active_color.clone());
        st.active_highlight = if self.use_pill {
            Some(Paint::Solid(self.pill_color.clone()))
        } else {
            None
        };
        st.active_scale = self.active_scale;
        st.y_offset = self.y_offset;
        st
    }
}

fn cached_text_presets() -> &'static [rona_core::RonaPackage] {
    static CACHE: std::sync::OnceLock<Vec<rona_core::RonaPackage>> =
        std::sync::OnceLock::new();
    CACHE.get_or_init(rona_files::text_presets::builtin_text_templates)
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
                .find(|c| c.id == id && matches!(c.body, RonaBody::Text(_)))
        })
    });

    let tab_id = ui.scope_id().with("text_editor_active_tab");
    let draft_text_id = ui.scope_id().with("custom_text_draft");
    let draft_style_id = ui.scope_id().with("custom_style_draft");

    let mut active_tab = ui
        .ctx()
        .data(|d| d.get_temp::<TextEditorTab>(tab_id).unwrap_or_default());

    let (mut text_val, mut style, editing_clip_id) = if let Some(clip) = selected_text {
        let mut st = TextForm::from_node(clip);
        if let Some([r, g, b]) = rona_reel::eval_clip_color(clip, workspace.current_time) {
            st.color = format!("#{:02x}{:02x}{:02x}", r, g, b);
        }
        (
            match &clip.body {
                RonaBody::Text(doc) => doc.plain_text(),
                _ => String::new(),
            },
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
                                .frame(egui::Frame::NONE)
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
                (TextEditorTab::Subtitle, Some(Icon::Captions), "Subtitle"),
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

    panel_content(ui, "text_panel_scroll", |ui, _avail_w| {
        ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Wrap);

                    match active_tab {
                        TextEditorTab::Text => {
                            panel_section(ui, (scope_id, "text_sec_typo"), "Tipografi", true, |_| {}, |ui| {
                                ui.horizontal(|ui| {
                                    ui.label(
                                        RichText::new("Font")
                                            .size(11.0)
                                            .color(theme::MUTED_FOREGROUND),
                                    );
                                    ui.with_layout(
                                        egui::Layout::right_to_left(egui::Align::Center),
                                        |ui| {
                                            if font_family_picker(
                                                ui,
                                                (scope_id, "font_family"),
                                                theme::INSPECTOR_CONTROL_W,
                                                &mut style.font_family,
                                                &workspace.root.fonts,
                                            ) {
                                                changed = true;
                                            }
                                        },
                                    );
                                });

                                let cur_lbl = WEIGHT_CHOICES
                                    .iter()
                                    .find(|(w, _)| *w == style.font_weight)
                                    .map(|(_, l)| *l)
                                    .unwrap_or("Bold (700)");
                                select_row(ui, (scope_id, "font_weight"), "Ketebalan", cur_lbl, |ui| {
                                    for &(w, lbl) in WEIGHT_CHOICES {
                                        if ui
                                            .selectable_value(&mut style.font_weight, w, lbl)
                                            .clicked()
                                        {
                                            style.bold = w >= 600;
                                            changed = true;
                                        }
                                    }
                                });

                                if stacked_slider_row(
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
                                    if icon_text_button(
                                        &mut cols[0],
                                        Icon::Bold,
                                        "Tebal",
                                        style.bold,
                                        ButtonSize::Small,
                                    )
                                    .clicked()
                                    {
                                        style.bold = !style.bold;
                                        style.font_weight = if style.bold { 700 } else { 400 };
                                        changed = true;
                                    }
                                    if icon_text_button(
                                        &mut cols[1],
                                        Icon::Italic,
                                        "Miring",
                                        style.italic,
                                        ButtonSize::Small,
                                    )
                                    .clicked()
                                    {
                                        style.italic = !style.italic;
                                        changed = true;
                                    }
                                });

                                let align_opts = [TextAlign::Left, TextAlign::Center, TextAlign::Right];
                                if let Some(sel) = segmented_group(
                                    ui,
                                    "Perataan",
                                    &[
                                        (Some(Icon::AlignLeft), "Kiri", style.align == TextAlign::Left),
                                        (Some(Icon::AlignCenter), "Tengah", style.align == TextAlign::Center),
                                        (Some(Icon::AlignRight), "Kanan", style.align == TextAlign::Right),
                                    ],
                                ) {
                                    style.align = align_opts[sel];
                                    changed = true;
                                }

                                if stacked_slider_row(
                                    ui,
                                    "Jarak Huruf",
                                    &mut style.letter_spacing,
                                    -4.0..=20.0,
                                    " px",
                                    1,
                                ) {
                                    changed = true;
                                }
                                if stacked_slider_row(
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
                            panel_section(ui, (scope_id, "text_sec_color"), "Warna Teks", true, |_| {}, |ui| {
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

                            panel_section(ui, (scope_id, "text_sec_outline"), "Outline & Bayangan", true, |_| {}, |ui| {
                                let mut has_stroke = style.stroke_color.is_some();
                                if switch_row(ui, (scope_id, "text_outline_sw"), "Garis Pinggir (Outline)", &mut has_stroke) {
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
                                    if stacked_slider_row(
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

                                if switch_row(ui, (scope_id, "text_shadow_sw"), "Bayangan Teks", &mut style.shadow) {
                                    changed = true;
                                }
                            });

                            panel_section(ui, (scope_id, "text_sec_pill"), "Latar Belakang Pill", true, |_| {}, |ui| {
                                let mut has_bg = style.bg_color.is_some();
                                if switch_row(ui, (scope_id, "text_pill_sw"), "Aktifkan Latar Pill", &mut has_bg) {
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
                                    if stacked_slider_row(
                                        ui,
                                        "Radius Sudut",
                                        &mut style.bg_radius,
                                        0.0..=32.0,
                                        " px",
                                        0,
                                    ) {
                                        changed = true;
                                    }
                                    if let Some(sel) = segmented_group(
                                        ui,
                                        "Mode Latar",
                                        &[
                                            (None, "Kotak Utuh", style.bg_mode == TextBackgroundMode::Box),
                                            (None, "Per Baris", style.bg_mode == TextBackgroundMode::PerLine),
                                        ],
                                    ) {
                                        style.bg_mode = if sel == 0 {
                                            TextBackgroundMode::Box
                                        } else {
                                            TextBackgroundMode::PerLine
                                        };
                                        changed = true;
                                    }
                                });
                            });
                        }
                        TextEditorTab::Template => {
                            ui.spacing_mut().item_spacing.y = 4.0;
                            for pkg in cached_text_presets() {
                                if draw_preset_card(ui, pkg, editing_clip_id.is_some()) {
                                    let preset_style = TextForm::from_node(&pkg.root);
                                    if editing_clip_id.is_some() {
                                        style = preset_style;
                                        changed = true;
                                    } else {
                                        let default_txt = match &pkg.root.body {
                                            RonaBody::Text(doc) => doc.plain_text(),
                                            _ => pkg.manifest.name.clone(),
                                        };
                                        let final_text = if text_val.trim().is_empty() {
                                            default_txt
                                        } else {
                                            text_val.clone()
                                        };
                                        let body = preset_style.into_body(&final_text);
                                        actions.add_text_preset = Some((final_text, body));
                                    }
                                }
                            }
                        }
                        TextEditorTab::Subtitle => {
                            show_subtitle_tab(ui, workspace, actions);
                        }
                    }
    });

    if let Some(clip_id) = editing_clip_id {
        if changed {
            let body = style.into_body(&text_val);
            actions.update_text_clip = Some((0, clip_id, text_val, body));
            actions.set_clip_drop_shadow = Some((0, clip_id, style.shadow));
        }
    } else {
        ui.ctx().data_mut(|d| {
            d.insert_temp(draft_text_id, text_val);
            d.insert_temp(draft_style_id, style);
        });
    }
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

    let preset_style = TextForm::from_node(&pkg.root);
    let fg = parse_hex_color32(&preset_style.color);
    let is_bold = preset_style.bold || preset_style.font_weight >= 600;
    let font_id = egui::FontId::new(
        16.0,
        theme::resolve_text_font_family(ui.ctx(), &preset_style.font_family, is_bold),
    );
    let tp_prev = ui.painter_at(thumb_rect);
    if let Some(ref bg_hex) = preset_style.bg_color {
        let bg_c = parse_hex_color32(bg_hex);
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
        let sc = parse_hex_color32(sc_hex);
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


fn show_subtitle_tab(ui: &mut egui::Ui, workspace: &ReelWorkspace, actions: &mut ReelActions) {
    let (cw, ch) = workspace
        .root
        .canvas
        .as_ref()
        .map(|c| (c.width, c.height))
        .unwrap_or((1080, 1920));
    let draft_id = ui.scope_id().with("reel_subtitle_draft");
    let mut draft = ui
        .ctx()
        .data(|d| d.get_temp::<SubtitleDraft>(draft_id))
        .unwrap_or_else(|| SubtitleDraft::from_preset(CaptionPresetKind::HormoziPop, cw, ch));

    let caption_clips: Vec<&Rona> = workspace
        .track(0)
        .map(|t| {
            let mut v: Vec<&Rona> = t
                .children
                .iter()
                .filter(|c| rona_reel::is_caption_clip(c))
                .collect();
            v.sort_by(|a, b| a.timing.start.total_cmp(&b.timing.start));
            v
        })
        .unwrap_or_default();

    // 1. Impor / Ekspor SRT & Generator Cepat
    panel_section(
        ui,
        "sub_sec_gen",
        "Subtitle Karaoke (ala CapCut)",
        true,
        |_| {},
        |ui| {
            ui.columns(2, |cols| {
                if cols[0]
                    .add_sized(
                        Vec2::new(cols[0].available_width(), 28.0),
                        egui::Button::image_and_text(
                            Icon::Upload.image(12.0, theme::FOREGROUND),
                            RichText::new("Impor .SRT")
                                .size(11.0)
                                .color(theme::FOREGROUND),
                        )
                        .fill(theme::CONTROL_BG)
                        .stroke(Stroke::new(1.0, theme::BORDER))
                        .corner_radius(CornerRadius::same(theme::RADIUS_SM)),
                    )
                    .clicked()
                {
                    actions.import_srt_file = Some((
                        draft.max_words,
                        draft.to_caption_style(cw, ch),
                        draft.replace_existing,
                    ));
                }
                cols[1].add_enabled_ui(!caption_clips.is_empty(), |ui| {
                    if ui
                        .add_sized(
                            Vec2::new(ui.available_width(), 28.0),
                            egui::Button::image_and_text(
                                Icon::Download.image(12.0, theme::FOREGROUND),
                                RichText::new("Ekspor .SRT")
                                    .size(11.0)
                                    .color(theme::FOREGROUND),
                            )
                            .fill(theme::CONTROL_BG)
                            .stroke(Stroke::new(1.0, theme::BORDER))
                            .corner_radius(CornerRadius::same(theme::RADIUS_SM)),
                        )
                        .clicked()
                    {
                        actions.export_srt_file = true;
                    }
                });
            });

            ui.label(
                RichText::new("Tempel naskah atau isi SRT/VTT:")
                    .size(10.5)
                    .color(theme::MUTED_FOREGROUND),
            );
            ui.add(
                egui::TextEdit::multiline(&mut draft.input_text)
                    .hint_text("Ketik naskah atau tempel teks .srt di sini...")
                    .desired_rows(4)
                    .desired_width(ui.available_width()),
            );

            let is_srt = draft.input_text.contains("-->");
            if !is_srt {
                stacked_slider_row(ui, "Mulai", &mut draft.start_sec, 0.0..=120.0, " dtk", 1);
                stacked_slider_row(ui, "Durasi Naskah", &mut draft.duration_sec, 1.0..=120.0, " dtk", 1);
            }
            let mut mw = draft.max_words as f32;
            if stacked_slider_row(ui, "Maks Kata / Baris", &mut mw, 1.0..=8.0, " kata", 0) {
                draft.max_words = (mw.round() as usize).clamp(1, 8);
            }
            switch_row(
                ui,
                "sub_replace_sw",
                "Ganti Subtitle Lama",
                &mut draft.replace_existing,
            );

            ui.add_enabled_ui(!draft.input_text.trim().is_empty(), |ui| {
                if primary_button(ui, "Buat Subtitle Karaoke", ButtonSize::Medium).clicked() {
                    actions.generate_subtitles = Some((
                        draft.input_text.clone(),
                        draft.start_sec as f64,
                        draft.duration_sec as f64,
                        draft.max_words,
                        draft.to_caption_style(cw, ch),
                        draft.replace_existing,
                    ));
                }
            });
        },
    );

    // 2. Gaya Karaoke
    panel_section(
        ui,
        "sub_sec_style",
        "Gaya Karaoke",
        true,
        |_| {},
        |ui| {
            select_row(ui, "sub_preset_sel", "Preset Gaya", draft.preset.label(), |ui| {
                for p in CaptionPresetKind::ALL {
                    if ui.selectable_label(draft.preset == p, p.label()).clicked() {
                        draft.apply_preset(p, cw, ch);
                    }
                }
            });

            if let Some(nh) = color_picker_field(ui, "sub_base_col", "Warna Teks", &draft.base_color)
            {
                draft.base_color = nh;
            }
            if let Some(nh) =
                color_picker_field(ui, "sub_act_col", "Warna Kata Aktif", &draft.active_color)
            {
                draft.active_color = nh;
            }
            switch_row(ui, "sub_pill_sw", "Pill Sorotan Kata", &mut draft.use_pill);
            if draft.use_pill {
                if let Some(nh) =
                    color_picker_field(ui, "sub_pill_col", "Warna Pill", &draft.pill_color)
                {
                    draft.pill_color = nh;
                }
            }
            stacked_slider_row(ui, "Ukuran Font", &mut draft.font_size, 24.0..=110.0, " px", 0);
            stacked_slider_row(ui, "Pop Kata Aktif", &mut draft.active_scale, 1.0..=1.35, "x", 2);
            stacked_slider_row(ui, "Posisi Vertikal", &mut draft.y_offset, -400.0..=800.0, " px", 0);

            if !caption_clips.is_empty() && subtle_button(ui, "Terapkan Gaya ke Semua Subtitle") {
                actions.restyle_all_subtitles = Some(draft.to_caption_style(cw, ch));
            }
        },
    );

    // 3. Daftar Subtitle Aktif
    panel_section(
        ui,
        "sub_sec_list",
        &format!("Daftar Subtitle ({})", caption_clips.len()),
        !caption_clips.is_empty(),
        |_| {},
        |ui| {
            if caption_clips.is_empty() {
                ui.label(
                    RichText::new("Belum ada klip subtitle. Impor berkas .srt/.vtt atau ketik naskah di atas.")
                        .size(10.5)
                        .color(theme::SUBTLE_FOREGROUND),
                );
            } else {
                for clip in &caption_clips {
                    let text_preview = match &clip.body {
                        RonaBody::Text(doc) => doc.plain_text(),
                        _ => clip.name.clone(),
                    };
                    let start = clip.timing.start;
                    let end = start + rona_reel::clip_duration(clip);
                    let is_sel = workspace.selected_clip_id == Some(clip.id);
                    let row = egui::Frame::NONE
                        .fill(if is_sel { theme::ACCENT_ACTIVE } else { theme::INPUT })
                        .stroke(Stroke::new(
                            1.0,
                            if is_sel { theme::PRIMARY } else { theme::BORDER },
                        ))
                        .corner_radius(CornerRadius::same(6))
                        .inner_margin(Margin::symmetric(8, 5))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.vertical(|ui| {
                                    ui.label(
                                        RichText::new(format!("{start:.2}s – {end:.2}s"))
                                            .size(9.5)
                                            .color(theme::SUBTLE_FOREGROUND),
                                    );
                                    ui.add(
                                        egui::Label::new(
                                            RichText::new(text_preview)
                                                .size(11.0)
                                                .color(theme::FOREGROUND),
                                        )
                                        .truncate(),
                                    );
                                });
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        if icon_button(
                                            ui,
                                            Icon::Trash,
                                            false,
                                            IconButtonSize::Small,
                                            "Hapus subtitle ini",
                                        )
                                        .clicked()
                                        {
                                            actions.select_clip = Some((0, 0, clip.id));
                                            actions.remove_clip = true;
                                        }
                                    },
                                );
                            });
                        })
                        .response
                        .interact(egui::Sense::click());
                    if row.clicked() {
                        actions.select_clip = Some((0, 0, clip.id));
                        actions.seek_to = Some(start + 0.05);
                    }
                }
            }
        },
    );

    ui.ctx().data_mut(|d| d.insert_temp(draft_id, draft));
}
