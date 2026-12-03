use crate::components::card::preview_grid_card;
use crate::components::color_picker::parse_hex_color32;
use crate::components::button::{primary_button, ButtonSize};
use crate::reel_command::ReelCommand;
use crate::state::{ReelActions, ReelUiState};
use crate::theme;
use crate::views::reel::panels::text::draw_text_template_thumb;
use egui::{Color32, ColorImage, CornerRadius, Rect, TextureHandle, TextureOptions, Vec2};
use rona_core::{
    Bindable, Rona, RonaBody, RonaPackage, RonaPlacement, SpanTiming, TextAlign, TextSpan,
};
use rona_reel::ReelWorkspace;
use std::collections::HashMap;
use uuid::Uuid;

const SUBTITLE_SAMPLE_WORDS: &[&str] = &["Lazy", "fox", "jumps", "over", "the", "brown", "dog"];
const SUBTITLE_WORD_STEP_SEC: f64 = 0.4;

fn cached_text_templates() -> &'static [RonaPackage] {
    static CACHE: std::sync::OnceLock<Vec<RonaPackage>> = std::sync::OnceLock::new();
    CACHE.get_or_init(rona_files::text_presets::builtin_text_templates)
}

fn cached_subtitle_templates() -> &'static [RonaPackage] {
    static CACHE: std::sync::OnceLock<Vec<RonaPackage>> = std::sync::OnceLock::new();
    CACHE.get_or_init(rona_files::subtitle_presets::builtin_subtitle_templates)
}

/// Bangun pohon `Rona` pratinjau untuk template subtitle dengan teks standar
/// `"Lazy fox jumps over the brown dog"` dan span spasi terpisah agar sorotan kata aktif tidak membawa spasi.
fn build_subtitle_preview_rona(pkg: &RonaPackage) -> Rona {
    let mut root = pkg.root.clone();
    root.placement = RonaPlacement::default();
    root.timing.start = 0.0;
    root.timing.duration = Some(SUBTITLE_SAMPLE_WORDS.len() as f64 * SUBTITLE_WORD_STEP_SEC + 0.5);

    if let RonaBody::Text(doc) = &mut root.body {
        let tpl_active = doc
            .spans
            .iter()
            .find_map(|s| s.active_style.clone());
        let mut spans = Vec::with_capacity(SUBTITLE_SAMPLE_WORDS.len() * 2);
        for (i, w) in SUBTITLE_SAMPLE_WORDS.iter().enumerate() {
            let start = i as f64 * SUBTITLE_WORD_STEP_SEC;
            let end = (i + 1) as f64 * SUBTITLE_WORD_STEP_SEC;
            spans.push(TextSpan {
                text: Bindable::Static((*w).to_string()),
                timing: Some(SpanTiming {
                    start_sec: start,
                    end_sec: end,
                }),
                active_style: tpl_active.clone(),
                ..Default::default()
            });
            if i + 1 < SUBTITLE_SAMPLE_WORDS.len() {
                spans.push(TextSpan::plain(" "));
            }
        }
        doc.spans = spans;
        // Skala ukuran font & wrap agar 7 kata tampil rapi 2 baris di kanvas pratinjau 520x236
        let ratio = (doc.font_size / 64.0).clamp(0.75, 1.12);
        doc.font_size = (34.0 * ratio).clamp(26.0, 38.0);
        if let Some(st) = doc.stroke.as_mut() {
            st.width = (st.width * (doc.font_size / 60.0)).clamp(1.5, 5.5);
        }
        doc.align = TextAlign::Center;
        doc.line_height = 1.24;
    }
    root.placement.width = Some(460.0);
    root
}

/// Mengambil (atau merender secara malas 1x via `rona-render`) tekstur pratinjau nyata untuk
/// `(template_id, active_word_idx)`. Mengembalikan `None` bila berjalan tanpa GPU (mis. unit test headless).
fn get_or_render_subtitle_preview_tex(
    ctx: &egui::Context,
    pkg: &RonaPackage,
    word_idx: usize,
) -> Option<TextureHandle> {
    let cache_id = egui::Id::unique("rona_subtitle_tpl_real_preview_cache");
    let key = (pkg.manifest.id, word_idx);
    if let Some(existing) = ctx.data(|d| {
        d.get_temp::<HashMap<(Uuid, usize), Option<TextureHandle>>>(cache_id)
            .and_then(|m| m.get(&key).cloned())
    }) {
        return existing;
    }

    let preview_root = build_subtitle_preview_rona(pkg);
    let sample_t = word_idx as f64 * SUBTITLE_WORD_STEP_SEC + SUBTITLE_WORD_STEP_SEC * 0.5;
    let out_w: u32 = 260;
    let out_h: u32 = 118;
    let plan = rona_core::evaluate_rona(&preview_root, sample_t, &HashMap::new());
    let cfg = rona_render::RenderConfig::scaled(520, 236, out_w, out_h).with_background("#14151B");
    let rendered = rona_render::RenderContext::new_headless(cfg)
        .and_then(|mut ctx| ctx.render_to_rgba(&plan, None, &rona_render::AssetStore::empty()));

    let handle_opt = match rendered {
        Ok(rgba) if rgba.len() == (out_w * out_h * 4) as usize => {
            let img = ColorImage::from_rgba_unmultiplied([out_w as usize, out_h as usize], &rgba);
            Some(ctx.load_texture(
                format!("sub_tpl_prev_{}_{}", pkg.manifest.id, word_idx),
                img,
                TextureOptions::LINEAR,
            ))
        }
        _ => None,
    };

    ctx.data_mut(|d| {
        let mut map = d
            .get_temp::<HashMap<(Uuid, usize), Option<TextureHandle>>>(cache_id)
            .unwrap_or_default();
        map.insert(key, handle_opt.clone());
        d.insert_temp(cache_id, map);
    });
    handle_opt
}

/// Tab Template di panel kanan: menampilkan daftar grid template `.rona` (dari `rona-files`)
/// khusus Teks maupun khusus Subtitle (dengan pratinjau real `rona-render` yang beranimasi saat hover).
pub(super) fn show(
    ui: &mut egui::Ui,
    avail_w: f32,
    t_idx: usize,
    clip: &Rona,
    ui_state: &ReelUiState,
    workspace: &ReelWorkspace,
    actions: &mut ReelActions,
) {
    let is_subtitle = rona_reel::is_caption_clip(clip);
    let cat = if is_subtitle {
        rona_files::UserTemplateCategory::Subtitle
    } else {
        rona_files::UserTemplateCategory::Text
    };
    let gap = 8.0;
    let card_w = ((avail_w - gap) * 0.5).floor().max(80.0);
    let preview_h = 58.0;
    let now_sec = ui.ctx().input(|i| i.time);

    // Bagian simpan klip aktif sebagai template .rona lokal
    let name_state_id = ui.scope_id().with(("save_tpl_name", clip.id));
    let mut tpl_name = ui.ctx().data(|d| {
        d.get_temp::<String>(name_state_id)
            .unwrap_or_else(|| clip.name.trim_start_matches("[Sub] ").to_string())
    });
    ui.label(
        egui::RichText::new("Simpan ke Pustaka (.rona)")
            .size(11.0)
            .color(theme::MUTED_FOREGROUND),
    );
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        let btn_w = 64.0_f32;
        let input_w = (avail_w - btn_w - 6.0).max(80.0);
        ui.add(
            egui::TextEdit::singleline(&mut tpl_name)
                .desired_width(input_w)
                .hint_text("Nama template..."),
        );
        if primary_button(ui, "Simpan", ButtonSize::Small).clicked() {
            actions.push(ReelCommand::SaveClipAsTemplate {
                track_idx: t_idx,
                clip_id: clip.id,
                name: tpl_name.clone(),
                category: cat,
            });
        }
    });
    ui.ctx().data_mut(|d| d.insert_temp(name_state_id, tpl_name));
    ui.add_space(10.0);

    // Bagian Template Saya
    let user_tpls: Vec<&rona_files::UserTemplateEntry> = ui_state
        .user_templates
        .iter()
        .filter(|e| e.category == cat)
        .collect();
    ui.label(
        egui::RichText::new(format!("Template Saya ({})", user_tpls.len()))
            .size(11.0)
            .color(theme::MUTED_FOREGROUND),
    );
    ui.add_space(4.0);
    if user_tpls.is_empty() {
        ui.label(
            egui::RichText::new("Belum ada template tersimpan di kategori ini.")
                .size(10.5)
                .color(theme::MUTED_FOREGROUND),
        );
    } else {
        let (cw, ch) = workspace
            .root
            .canvas
            .as_ref()
            .map(|c| (c.width, c.height))
            .unwrap_or((1080, 1920));
        for pair in user_tpls.chunks(2) {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = gap;
                for entry in pair {
                    let pkg = &entry.package;
                    let resp = preview_grid_card(
                        ui,
                        card_w,
                        preview_h,
                        &pkg.manifest.name,
                        false,
                        |painter, thumb_rect, animate| {
                            if is_subtitle {
                                if animate {
                                    painter.ctx().request_repaint();
                                }
                                let active_idx = if animate {
                                    ((now_sec / 0.38) as usize) % SUBTITLE_SAMPLE_WORDS.len()
                                } else {
                                    2
                                };
                                if let Some(tex) =
                                    get_or_render_subtitle_preview_tex(painter.ctx(), pkg, active_idx)
                                {
                                    painter.image(
                                        tex.id(),
                                        thumb_rect,
                                        Rect::from_min_max(
                                            egui::pos2(0.0, 0.0),
                                            egui::pos2(1.0, 1.0),
                                        ),
                                        Color32::WHITE,
                                    );
                                } else {
                                    draw_subtitle_template_thumb_fallback(
                                        painter,
                                        thumb_rect,
                                        pkg,
                                        active_idx,
                                    );
                                }
                            } else {
                                draw_text_template_thumb(painter, thumb_rect, pkg);
                            }
                        },
                    );
                    if resp.clicked() {
                        if is_subtitle {
                            let style = rona_files::subtitle_presets::caption_style_from_template(
                                pkg, cw, ch,
                            );
                            actions.restyle_all_subtitles = Some(style);
                        } else {
                            actions.apply_text_template = Some((t_idx, clip.id, pkg.clone()));
                        }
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
    }
    ui.add_space(10.0);
    ui.label(
        egui::RichText::new("Template Bawaan")
            .size(11.0)
            .color(theme::MUTED_FOREGROUND),
    );
    ui.add_space(4.0);

    if is_subtitle {
        let (cw, ch) = workspace
            .root
            .canvas
            .as_ref()
            .map(|c| (c.width, c.height))
            .unwrap_or((1080, 1920));
        let templates = cached_subtitle_templates();
        for pair in templates.chunks(2) {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = gap;
                for pkg in pair {
                    let resp = preview_grid_card(
                        ui,
                        card_w,
                        preview_h,
                        &pkg.manifest.name,
                        false,
                        |painter, thumb_rect, animate| {
                            if animate {
                                painter.ctx().request_repaint();
                            }
                            let active_idx = if animate {
                                ((now_sec / 0.38) as usize) % SUBTITLE_SAMPLE_WORDS.len()
                            } else {
                                2 // "jumps" aktif saat diam
                            };
                            if let Some(tex) =
                                get_or_render_subtitle_preview_tex(painter.ctx(), pkg, active_idx)
                            {
                                painter.image(
                                    tex.id(),
                                    thumb_rect,
                                    Rect::from_min_max(
                                        egui::pos2(0.0, 0.0),
                                        egui::pos2(1.0, 1.0),
                                    ),
                                    Color32::WHITE,
                                );
                            } else {
                                draw_subtitle_template_thumb_fallback(
                                    painter,
                                    thumb_rect,
                                    pkg,
                                    active_idx,
                                );
                            }
                        },
                    );
                    if resp.clicked() {
                        let style =
                            rona_files::subtitle_presets::caption_style_from_template(pkg, cw, ch);
                        actions.restyle_all_subtitles = Some(style);
                    }
                }
            });
        }
    } else {
        let templates = cached_text_templates();
        for pair in templates.chunks(2) {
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
                        actions.apply_text_template = Some((t_idx, clip.id, pkg.clone()));
                    }
                }
            });
        }
    }
}

/// Fallback prosedural apabila GPU/adapter tidak tersedia (mis. lingkungan test headless).
fn draw_subtitle_template_thumb_fallback(
    painter: &egui::Painter,
    rect: Rect,
    pkg: &RonaPackage,
    active_idx: usize,
) {
    let RonaBody::Text(doc) = &pkg.root.body else {
        return;
    };
    let base_col = parse_hex_color32(doc.fill.primary_hex());
    let act_col = doc
        .spans
        .iter()
        .find_map(|s| s.active_style.as_ref()?.fill.as_ref())
        .map(|p| parse_hex_color32(p.primary_hex()))
        .unwrap_or(Color32::from_rgb(255, 230, 0));
    let pill_col = doc
        .spans
        .iter()
        .find_map(|s| s.active_style.as_ref()?.highlight.as_ref())
        .map(|p| parse_hex_color32(p.primary_hex()));

    painter.rect_filled(rect, CornerRadius::same(4), Color32::from_rgb(20, 21, 27));
    let lines: &[&[(usize, &str)]] = &[
        &[(0, "Lazy"), (1, "fox"), (2, "jumps"), (3, "over")],
        &[(4, "the"), (5, "brown"), (6, "dog")],
    ];
    let font = egui::FontId::proportional(9.5);
    let row_ys = [rect.center().y - 8.0, rect.center().y + 8.0];
    for (row_i, row) in lines.iter().enumerate() {
        let mut galleys = Vec::new();
        let mut total_w = 0.0_f32;
        for &(idx, w) in *row {
            let col = if idx == active_idx { act_col } else { base_col };
            let g = painter.layout_no_wrap(w.to_string(), font.clone(), col);
            total_w += g.size().x + 4.0;
            galleys.push((idx, g));
        }
        let mut x = rect.center().x - (total_w - 4.0) * 0.5;
        for (idx, g) in galleys {
            let sz = g.size();
            let pos = egui::pos2(x, row_ys[row_i] - sz.y * 0.5);
            if idx == active_idx {
                if let Some(pc) = pill_col {
                    painter.rect_filled(
                        Rect::from_min_size(pos - Vec2::new(2.5, 1.0), sz + Vec2::new(5.0, 2.0)),
                        CornerRadius::same(3),
                        pc,
                    );
                }
            }
            painter.galley(pos, g, Color32::WHITE);
            x += sz.x + 4.0;
        }
    }
}
