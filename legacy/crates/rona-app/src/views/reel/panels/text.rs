use crate::components::button::{icon_button, IconButtonSize};
use crate::components::card::preview_grid_card;
use crate::components::color_picker::parse_hex_color32;
use crate::components::icons::Icon;
use crate::components::input::{labeled_row, switch_row};
use crate::components::panel::{panel_content, panel_footer, panel_tab, panel_tabs, panel_title};
use crate::components::slider::stacked_slider_row;
use crate::reel_command::ReelCommand;
use crate::state::{ReelActions, ReelUiState};
use crate::theme;
use egui::{Color32, CornerRadius, Margin, RichText, Stroke, Vec2};
use rona_core::{Rona, RonaBody};
use rona_reel::ReelWorkspace;

#[derive(Clone, Copy, PartialEq, Eq, Default)]
enum LeftTextTab {
    #[default]
    Text,
    Subtitle,
}

#[derive(Clone)]
struct SubtitleDraft {
    input_text: String,
    language: String,
    start_sec: f32,
    duration_sec: f32,
    max_words: usize,
    replace_existing: bool,
}

impl Default for SubtitleDraft {
    fn default() -> Self {
        Self {
            input_text: String::new(),
            language: "id".to_string(),
            start_sec: 0.0,
            duration_sec: 5.0,
            max_words: 4,
            replace_existing: true,
        }
    }
}

fn cached_text_presets() -> &'static [rona_core::RonaPackage] {
    static CACHE: std::sync::OnceLock<Vec<rona_core::RonaPackage>> =
        std::sync::OnceLock::new();
    CACHE.get_or_init(rona_files::text_presets::builtin_text_templates)
}

fn default_subtitle_style(cw: u32, ch: u32) -> rona_core::CaptionStyle {
    rona_files::subtitle_presets::builtin_subtitle_templates()
        .first()
        .map(|pkg| rona_files::subtitle_presets::caption_style_from_template(pkg, cw, ch))
        .unwrap_or_default()
}

/// Panel kiri Teks: hanya dua tab (Teks & Subtitle) tanpa kotak input di header.
/// - Tab Teks: daftar grid template teks `.rona` yang langsung ditambahkan ke monitor saat diklik.
/// - Tab Subtitle: area input/impor subtitle datar tanpa `panel_section` + tombol panjang "Tambah Subtitle" di footer.
pub fn show(ui: &mut egui::Ui, ui_state: &ReelUiState, workspace: &ReelWorkspace, actions: &mut ReelActions) {
    let tab_id = ui.scope_id().with("left_text_panel_tab");
    let mut active_tab = ui
        .ctx()
        .data(|d| d.get_temp::<LeftTextTab>(tab_id).unwrap_or_default());

    panel_tabs(ui, "text_panel_tabs", |ui| {
        if panel_tab(ui, Some(Icon::Text), "Teks", active_tab == LeftTextTab::Text) {
            active_tab = LeftTextTab::Text;
        }
        if panel_tab(
            ui,
            Some(Icon::Subtitle),
            "Subtitle",
            active_tab == LeftTextTab::Subtitle,
        ) {
            active_tab = LeftTextTab::Subtitle;
        }
    });
    ui.ctx().data_mut(|d| d.insert_temp(tab_id, active_tab));

    match active_tab {
        LeftTextTab::Text => show_text_templates_tab(ui, ui_state, actions),
        LeftTextTab::Subtitle => show_subtitle_tab(ui, workspace, actions),
    }
}

fn show_text_templates_tab(ui: &mut egui::Ui, ui_state: &ReelUiState, actions: &mut ReelActions) {
    let presets = cached_text_presets();
    let user_text_tpls: Vec<&rona_files::UserTemplateEntry> = ui_state
        .user_templates
        .iter()
        .filter(|e| e.category == rona_files::UserTemplateCategory::Text)
        .collect();
    panel_content(ui, "text_templates_left_scroll", |ui, avail_w| {
        let gap = 8.0;
        let card_w = ((avail_w - gap) * 0.5).floor().max(90.0);
        let preview_h = 54.0;

        if !user_text_tpls.is_empty() {
            ui.label(
                RichText::new("Template Saya")
                    .size(11.0)
                    .color(theme::MUTED_FOREGROUND),
            );
            ui.add_space(4.0);
            for pair in user_text_tpls.chunks(2) {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = gap;
                    for entry in pair {
                        let resp = preview_grid_card(
                            ui,
                            card_w,
                            preview_h,
                            &entry.package.manifest.name,
                            false,
                            |painter, thumb_rect, _animate| {
                                draw_text_template_thumb(painter, thumb_rect, &entry.package);
                            },
                        );
                        if resp.clicked() {
                            actions.add_text_preset = Some(entry.package.clone());
                        }
                        resp.context_menu(|ui| {
                            if ui.button("Hapus Template").clicked() {
                                actions.push(ReelCommand::DeleteUserTemplate(entry.path.clone()));
                                ui.close();
                            }
                        });
                    }
                });
            }
            ui.add_space(10.0);
            ui.label(
                RichText::new("Bawaan")
                    .size(11.0)
                    .color(theme::MUTED_FOREGROUND),
            );
            ui.add_space(4.0);
        }

        for pair in presets.chunks(2) {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = gap;
                for pkg in pair {
                    let resp = preview_grid_card(
                        ui,
                        card_w,
                        preview_h,
                        &pkg.manifest.name,
                        false,
                        |painter, thumb_rect, _animate| {
                            draw_text_template_thumb(painter, thumb_rect, pkg);
                        },
                    );
                    if resp.clicked() {
                        actions.add_text_preset = Some(pkg.clone());
                    }
                }
            });
        }
    });
}

pub(crate) fn draw_text_template_thumb(
    painter: &egui::Painter,
    rect: egui::Rect,
    pkg: &rona_core::RonaPackage,
) {
    let p = painter.with_clip_rect(rect);
    p.rect_filled(rect, CornerRadius::same(4), Color32::from_rgb(18, 18, 28));

    if let RonaBody::Text(doc) = &pkg.root.body {
        let fg = parse_hex_color32(doc.fill.primary_hex());
        let is_bold = doc.font_weight >= 600;
        let font_id = egui::FontId::new(
            16.0,
            theme::resolve_text_font_family(p.ctx(), &doc.font_family, is_bold),
        );

        if let Some(ref bg) = doc.background {
            let bg_c = parse_hex_color32(bg.paint.primary_hex());
            let pill = egui::Rect::from_center_size(rect.center(), Vec2::new(46.0, 26.0));
            p.rect_filled(pill, CornerRadius::same(bg.corner_radius.min(10.0) as u8), bg_c);
        }
        if pkg.root.style.shadows.iter().any(|s| !s.inset) {
            p.text(
                rect.center() + egui::vec2(1.5, 1.5),
                egui::Align2::CENTER_CENTER,
                "Aa",
                font_id.clone(),
                Color32::from_black_alpha(180),
            );
        }
        if let Some(ref st) = doc.stroke {
            let sc = parse_hex_color32(st.paint.primary_hex());
            for (ox, oy) in [(-1.2, 0.0), (1.2, 0.0), (0.0, -1.2), (0.0, 1.2)] {
                p.text(
                    rect.center() + egui::vec2(ox, oy),
                    egui::Align2::CENTER_CENTER,
                    "Aa",
                    font_id.clone(),
                    sc,
                );
            }
        }
        p.text(rect.center(), egui::Align2::CENTER_CENTER, "Aa", font_id, fg);
    }
}

fn show_subtitle_tab(ui: &mut egui::Ui, workspace: &ReelWorkspace, actions: &mut ReelActions) {
    let (cw, ch) = workspace
        .root
        .canvas
        .as_ref()
        .map(|c| (c.width, c.height))
        .unwrap_or((1080, 1920));

    let draft_id = ui.scope_id().with("reel_subtitle_draft_v2");
    let mut draft = ui
        .ctx()
        .data(|d| d.get_temp::<SubtitleDraft>(draft_id))
        .unwrap_or_default();

    let caption_clips: Vec<&Rona> = workspace
        .primary_overlay_track_idx().and_then(|i| workspace.track(i))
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

    let can_add = !draft.input_text.trim().is_empty();
    let mut trigger_add = false;

    // Tombol panjang "Tambah Subtitle" di panel footer (dipanggil sebelum panel_content)
    panel_footer(ui, "subtitle_panel_footer", |ui| {
        ui.add_enabled_ui(can_add, |ui| {
            if ui
                .add_sized(
                    Vec2::new(ui.available_width(), 32.0),
                    egui::Button::new(
                        RichText::new("Tambah Subtitle")
                            .size(12.0)
                            .strong()
                            .color(theme::PRIMARY_FOREGROUND),
                    )
                    .fill(theme::PRIMARY)
                    .stroke(Stroke::new(1.0, theme::PRIMARY_HOVER))
                    .corner_radius(CornerRadius::same(theme::RADIUS_MD)),
                )
                .clicked()
            {
                trigger_add = true;
            }
        });
    });

    // Konten Subtitle datar tanpa panel_section
    panel_content(ui, "subtitle_panel_scroll", |ui, _avail_w| {
        ui.columns(2, |cols| {
            if cols[0]
                .add_sized(
                    Vec2::new(cols[0].available_width(), 28.0),
                    egui::Button::image_and_text(
                        Icon::Import.image(12.0, theme::FOREGROUND),
                        RichText::new("Impor Subtitle")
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
                    default_subtitle_style(cw, ch),
                    draft.replace_existing,
                ));
            }
            cols[1].add_enabled_ui(!caption_clips.is_empty(), |ui| {
                if ui
                    .add_sized(
                        Vec2::new(ui.available_width(), 28.0),
                        egui::Button::image_and_text(
                            Icon::Export.image(12.0, theme::FOREGROUND),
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

        labeled_row(ui, "Bahasa AI", |ui| {
            egui::ComboBox::from_id_salt("sub_ai_lang_preset")
                .width(72.0)
                .selected_text(if draft.language.trim().is_empty() {
                    "auto"
                } else {
                    draft.language.trim()
                })
                .show_ui(ui, |ui| {
                    for (code, label) in [
                        ("auto", "auto (Deteksi)"),
                        ("id", "id (Indonesia)"),
                        ("en", "en (English)"),
                        ("ms", "ms (Melayu)"),
                        ("ja", "ja (Jepang)"),
                        ("ko", "ko (Korea)"),
                        ("zh", "zh (Mandarin)"),
                    ] {
                        if ui.selectable_label(draft.language.trim() == code, label).clicked() {
                            draft.language = code.to_string();
                        }
                    }
                });
            ui.add(
                egui::TextEdit::singleline(&mut draft.language)
                    .desired_width(44.0)
                    .hint_text("auto"),
            );
        });

        let (ai_sub_busy, ai_sub_active) = ui.ctx().data(|d| {
            (
                d.get_temp::<bool>(egui::Id::unique("rona_ai_subtitle_busy"))
                    .unwrap_or(false),
                d.get_temp::<bool>(egui::Id::unique("rona_ai_subtitle_active"))
                    .unwrap_or(false),
            )
        });
        if ai_sub_busy {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(
                    RichText::new("Membuat subtitle AI...")
                        .size(11.0)
                        .color(theme::SPARK_INK),
                );
            });
        } else {
            let btn_resp = ui
                .add_enabled_ui(ai_sub_active, |ui| {
                    ui.add_sized(
                        Vec2::new(ui.available_width(), 28.0),
                        egui::Button::image_and_text(
                            Icon::Ai.image(
                                13.0,
                                if ai_sub_active {
                                    theme::FORMA_INK
                                } else {
                                    theme::SUBTLE_FOREGROUND
                                },
                            ),
                            RichText::new("Buat Subtitle AI").size(11.5).color(
                                if ai_sub_active {
                                    theme::FOREGROUND
                                } else {
                                    theme::MUTED_FOREGROUND
                                },
                            ),
                        )
                        .fill(theme::CARD)
                        .stroke(Stroke::new(1.0, theme::BORDER))
                        .corner_radius(CornerRadius::same(theme::RADIUS_SM)),
                    )
                })
                .inner
                .on_disabled_hover_text("Nonaktif — atur API Key Transcriber di Pengaturan");
            if ai_sub_active && btn_resp.clicked() {
                ui.ctx()
                    .data_mut(|d| d.remove::<String>(egui::Id::unique("rona_ai_subtitle_error")));
                actions.auto_subtitle_ai = Some((
                    draft.max_words,
                    default_subtitle_style(cw, ch),
                    draft.replace_existing,
                    draft.language.clone(),
                ));
            }
        }
        if let Some(err_msg) = ui
            .ctx()
            .data(|d| d.get_temp::<String>(egui::Id::unique("rona_ai_subtitle_error")))
        {
            ui.label(
                RichText::new(err_msg)
                    .size(10.5)
                    .color(Color32::from_rgb(0xf8, 0x71, 0x71)),
            );
        }

        ui.label(
            RichText::new("Tempel naskah atau isi SRT / VTT / ASS:")
                .size(10.5)
                .color(theme::MUTED_FOREGROUND),
        );
        ui.add(
            egui::TextEdit::multiline(&mut draft.input_text)
                .hint_text("Ketik naskah atau tempel .srt / .vtt / .ass di sini...")
                .desired_rows(5)
                .desired_width(ui.available_width()),
        );

        let has_timestamps = draft.input_text.contains("-->")
            || draft.input_text.contains("Dialogue:")
            || draft.input_text.contains("[Events]");
        ui.add_enabled_ui(!has_timestamps, |ui| {
            stacked_slider_row(ui, "Mulai", &mut draft.start_sec, 0.0..=120.0, " dtk", 1);
            stacked_slider_row(
                ui,
                "Durasi Naskah",
                &mut draft.duration_sec,
                1.0..=120.0,
                " dtk",
                1,
            );
        });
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

        if !caption_clips.is_empty() {
            ui.add_space(4.0);
            panel_title(ui, &format!("Daftar Subtitle ({})", caption_clips.len()));
            for clip in &caption_clips {
                let text_preview = match &clip.body {
                    RonaBody::Text(doc) => doc.plain_text(),
                    _ => clip.name.clone(),
                };
                let start = clip.timing.start;
                let end = start + rona_reel::clip_duration(clip);
                let is_sel = workspace.selected_clip_id == Some(clip.id);
                let row = egui::Frame::NONE
                    .fill(if is_sel {
                        theme::ACCENT_ACTIVE
                    } else {
                        theme::INPUT
                    })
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
                                        Icon::Delete,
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
    });

    if trigger_add && can_add {
        actions.generate_subtitles = Some((
            draft.input_text.clone(),
            draft.start_sec as f64,
            draft.duration_sec as f64,
            draft.max_words,
            default_subtitle_style(cw, ch),
            draft.replace_existing,
        ));
    }

    ui.ctx().data_mut(|d| d.insert_temp(draft_id, draft));
}
