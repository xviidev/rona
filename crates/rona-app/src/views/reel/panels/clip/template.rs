use crate::components::card::preview_grid_card;
use crate::components::color_picker::parse_hex_color32;
use crate::state::ReelActions;
use crate::theme;
use crate::views::reel::panels::text::draw_text_template_thumb;
use egui::{Color32, CornerRadius, Vec2};
use rona_core::{Rona, RonaBody, TextSpan};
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
/// khusus Teks maupun khusus Subtitle untuk langsung diterapkan ke klip terpilih.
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
                        |painter, thumb_rect, _animate| {
                            draw_subtitle_template_thumb(painter, thumb_rect, pkg);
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
        let cur_text = match &clip.body {
            RonaBody::Text(doc) => doc.plain_text(),
            _ => clip.name.clone(),
        };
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
                        if let RonaBody::Text(tpl_doc) = &pkg.root.body {
                            let mut new_doc = tpl_doc.clone();
                            new_doc.spans = vec![TextSpan::plain(&cur_text)];
                            actions.update_text_clip =
                                Some((t_idx, clip.id, cur_text.clone(), RonaBody::Text(new_doc)));
                            if !pkg.root.style.drop_shadows.is_empty() {
                                actions.set_clip_shadows_stroke = Some((
                                    t_idx,
                                    clip.id,
                                    pkg.root.style.drop_shadows.first().cloned(),
                                    clip.style.inner_shadows.first().cloned(),
                                    clip.style.strokes.first().cloned(),
                                ));
                            }
                        }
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

        let font_id = egui::FontId::new(
            12.0,
            theme::resolve_text_font_family(p.ctx(), &doc.font_family, doc.font_weight >= 600),
        );

        let left_pos = egui::pos2(rect.center().x - 19.0, rect.center().y);
        let right_pos = egui::pos2(rect.center().x + 17.0, rect.center().y);

        if let Some(pc) = pill_col {
            let pill = egui::Rect::from_center_size(right_pos, Vec2::new(36.0, 20.0));
            p.rect_filled(pill, CornerRadius::same(5), pc);
        }

        if let Some(ref st) = doc.stroke {
            let sc = parse_hex_color32(st.paint.primary_hex());
            for (ox, oy) in [(-1.0, 0.0), (1.0, 0.0), (0.0, -1.0), (0.0, 1.0)] {
                p.text(left_pos + egui::vec2(ox, oy), egui::Align2::CENTER_CENTER, "Sub", font_id.clone(), sc);
                p.text(right_pos + egui::vec2(ox, oy), egui::Align2::CENTER_CENTER, "Aktif", font_id.clone(), sc);
            }
        }
        p.text(left_pos, egui::Align2::CENTER_CENTER, "Sub", font_id.clone(), base_col);
        p.text(right_pos, egui::Align2::CENTER_CENTER, "Aktif", font_id, act_col);
    }
}
