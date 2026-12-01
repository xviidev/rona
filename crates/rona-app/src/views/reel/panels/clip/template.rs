use crate::components::card::preview_grid_card;
use crate::components::color_picker::parse_hex_color32;
use crate::state::ReelActions;
use crate::theme;
use crate::views::reel::panels::text::draw_text_template_thumb;
use egui::{Color32, CornerRadius, Vec2};
use rona_core::{Rona, RonaBody};
use rona_reel::ReelWorkspace;

fn cached_text_templates() -> &'static [rona_core::RonaPackage] {
    static CACHE: std::sync::OnceLock<Vec<rona_core::RonaPackage>> =
        std::sync::OnceLock::new();
    CACHE.get_or_init(rona_files::text_presets::builtin_text_templates)
}

fn cached_subtitle_templates() -> &'static [rona_core::RonaPackage] {
    static CACHE: std::sync::OnceLock<Vec<rona_core::RonaPackage>> =
        std::sync::OnceLock::new();
    CACHE.get_or_init(rona_files::subtitle_presets::builtin_subtitle_templates)
}

/// Tab Template di panel kanan: menampilkan daftar grid template `.rona` (dari `rona-files`)
/// khusus Teks maupun khusus Subtitle (dengan pratinjau animasi karaoke per-kata).
pub(super) fn show(
    ui: &mut egui::Ui,
    avail_w: f32,
    t_idx: usize,
    clip: &Rona,
    workspace: &ReelWorkspace,
    actions: &mut ReelActions,
) {
    let is_subtitle = rona_reel::is_caption_clip(clip);
    let gap = 8.0;
    let card_w = ((avail_w - gap) * 0.5).floor().max(80.0);
    let preview_h = 54.0;
    let now_sec = ui.ctx().input(|i| i.time);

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
                            let phase = if animate {
                                ((now_sec % 1.8) / 1.8) as f32
                            } else {
                                0.45
                            };
                            draw_subtitle_template_thumb(painter, thumb_rect, pkg, phase);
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

fn draw_subtitle_template_thumb(
    painter: &egui::Painter,
    rect: egui::Rect,
    pkg: &rona_core::RonaPackage,
    phase: f32,
) {
    let p = painter.with_clip_rect(rect);
    p.rect_filled(rect, CornerRadius::same(4), Color32::from_rgb(18, 18, 28));

    if let RonaBody::Text(doc) = &pkg.root.body {
        let base_col = parse_hex_color32(doc.fill.primary_hex());
        let active = doc.spans.iter().find_map(|s| s.active_style.as_ref());
        let act_col = active
            .and_then(|a| a.fill.as_ref())
            .map(|c| parse_hex_color32(c.primary_hex()))
            .unwrap_or(Color32::from_rgb(255, 230, 0));
        let pill_col = active
            .and_then(|a| a.highlight.as_ref())
            .map(|c| parse_hex_color32(c.primary_hex()));
        let act_scale = active.and_then(|a| a.scale).unwrap_or(1.12).clamp(1.0, 1.28);

        let words = ["Halo", "Rona", "Pro"];
        let active_idx = ((phase * words.len() as f32).floor() as usize).min(words.len() - 1);
        let word_local_t = (phase * words.len() as f32).fract();
        let pop_curve = 1.0 + (act_scale - 1.0) * (1.0 - (word_local_t * 2.0 - 1.0).powi(2)).max(0.0);

        let fam = theme::resolve_text_font_family(p.ctx(), &doc.font_family, doc.font_weight >= 600);
        let base_sz = 11.5_f32;
        let step_x = (rect.width() - 16.0) / words.len() as f32;
        let cy = rect.center().y;

        for (i, word) in words.iter().enumerate() {
            let is_act = i == active_idx;
            let cx = rect.min.x + 8.0 + step_x * (i as f32 + 0.5);
            let pos = egui::pos2(cx, cy);
            let sz = if is_act { base_sz * pop_curve } else { base_sz };
            let font_id = egui::FontId::new(sz, fam.clone());
            let fg = if is_act { act_col } else { base_col };

            if is_act {
                if let Some(pc) = pill_col {
                    let pill = egui::Rect::from_center_size(
                        pos,
                        Vec2::new((step_x - 2.0).max(24.0), 19.0 * pop_curve.min(1.15)),
                    );
                    p.rect_filled(pill, CornerRadius::same(5), pc);
                }
            }

            if !pkg.root.style.drop_shadows.is_empty() {
                p.text(
                    pos + egui::vec2(1.0, 1.5),
                    egui::Align2::CENTER_CENTER,
                    *word,
                    font_id.clone(),
                    Color32::from_black_alpha(170),
                );
            }
            if let Some(ref st) = doc.stroke {
                let sc = parse_hex_color32(st.paint.primary_hex());
                for (ox, oy) in [(-1.0, 0.0), (1.0, 0.0), (0.0, -1.0), (0.0, 1.0)] {
                    p.text(
                        pos + egui::vec2(ox, oy),
                        egui::Align2::CENTER_CENTER,
                        *word,
                        font_id.clone(),
                        sc,
                    );
                }
            }
            p.text(pos, egui::Align2::CENTER_CENTER, *word, font_id, fg);
        }
    }
}
