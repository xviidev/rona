use crate::components::card::preview_grid_card;
use crate::components::panel::panel_content;
use crate::state::FormaActions;
use crate::views::reel::panels::text::draw_text_template_thumb;

fn cached_text_presets() -> &'static [rona_core::RonaPackage] {
    static CACHE: std::sync::OnceLock<Vec<rona_core::RonaPackage>> = std::sync::OnceLock::new();
    CACHE.get_or_init(rona_files::text_presets::builtin_forma_text_presets)
}

pub fn show(ui: &mut egui::Ui, actions: &mut FormaActions) {
    let presets = cached_text_presets();
    panel_content(ui, "forma_text_presets_scroll", |ui, avail_w| {
        let gap = 8.0;
        let card_w = ((avail_w - gap) * 0.5).floor().max(90.0);
        let preview_h = 54.0;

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
