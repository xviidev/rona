use crate::components::icons::Icon;
use crate::components::panel::{panel_content, panel_header, panel_title};
use crate::state::ReelActions;
use crate::theme;
use egui::{CornerRadius, RichText, Stroke, Vec2};
use rona_core::rona::{default_rona_dir, scan_rnf_dir};

pub fn show(ui: &mut egui::Ui, actions: &mut ReelActions) {
    panel_header(ui, |ui| {
        ui.spacing_mut().item_spacing.y = 8.0;

        if ui
            .add(
                egui::Button::image_and_text(
                    Icon::Folder.image(15.0, theme::PRIMARY_FOREGROUND),
                    RichText::new("Simpan Proyek (.rnf)")
                        .color(theme::PRIMARY_FOREGROUND)
                        .size(12.5)
                        .strong(),
                )
                .fill(theme::PRIMARY)
                .stroke(Stroke::new(1.0, theme::PRIMARY_HOVER))
                .min_size(Vec2::new(ui.available_width(), 34.0))
                .corner_radius(CornerRadius::same(theme::RADIUS_MD)),
            )
            .clicked()
        {
            actions.save_project_rnf = true;
        }

        ui.columns(2, |cols| {
            let open_btn = egui::Button::image_and_text(
                Icon::Upload.image(13.0, theme::FOREGROUND),
                RichText::new("Buka .rnf").size(11.5).color(theme::FOREGROUND),
            )
            .fill(theme::CARD)
            .stroke(Stroke::new(1.0, theme::BORDER))
            .corner_radius(CornerRadius::same(theme::RADIUS_SM));
            if cols[0]
                .add_sized(Vec2::new(cols[0].available_width(), 28.0), open_btn)
                .clicked()
            {
                if let Some(path) = rfd::FileDialog::new()
                    .set_title("Buka Proyek Rona (.rnf)")
                    .add_filter("Rona Project", &["rnf"])
                    .pick_file()
                {
                    actions.open_project_rnf = Some(path);
                }
            }

            let new_btn = egui::Button::image_and_text(
                Icon::Plus.image(13.0, theme::FOREGROUND),
                RichText::new("Proyek Baru").size(11.5).color(theme::FOREGROUND),
            )
            .fill(theme::CARD)
            .stroke(Stroke::new(1.0, theme::BORDER))
            .corner_radius(CornerRadius::same(theme::RADIUS_SM));
            if cols[1]
                .add_sized(Vec2::new(cols[1].available_width(), 28.0), new_btn)
                .clicked()
            {
                actions.new_project = true;
            }
        });
    });

    panel_content(ui, "projects_panel_scroll", |ui, _| {
        panel_title(ui, "Pustaka .rnf (Documents/Rona/Library)");
                    let lib_dir = default_rona_dir();
                    let items = scan_rnf_dir(&lib_dir);
                    if items.is_empty() {
                        ui.label(
                            RichText::new("Belum ada proyek .rnf tersimpan di Library.")
                                .size(11.0)
                                .color(theme::SUBTLE_FOREGROUND),
                        );
                        return;
                    }
                    ui.spacing_mut().item_spacing.y = 6.0;
                    for (path, manifest) in items {
                        let row_w = (ui.available_width() - 4.0).max(160.0);
                        let (row_rect, row_resp) =
                            ui.allocate_exact_size(Vec2::new(row_w, 48.0), egui::Sense::click());
                        let hover_t = ui.ctx().animate_bool(row_resp.id, row_resp.hovered());
                        let p = ui.painter_at(row_rect);
                        p.rect(
                            row_rect,
                            CornerRadius::same(theme::RADIUS_MD),
                            theme::lerp_color(theme::CARD, theme::CARD_HOVER, hover_t),
                            Stroke::new(
                                1.0,
                                theme::lerp_color(theme::BORDER, theme::BORDER_HOVER, hover_t),
                            ),
                            egui::StrokeKind::Inside,
                        );
                        p.text(
                            egui::pos2(row_rect.min.x + 12.0, row_rect.center().y - 7.0),
                            egui::Align2::LEFT_CENTER,
                            &manifest.name,
                            egui::FontId::proportional(12.0),
                            theme::FOREGROUND,
                        );
                        p.text(
                            egui::pos2(row_rect.min.x + 12.0, row_rect.center().y + 8.0),
                            egui::Align2::LEFT_CENTER,
                            format!(
                                "{}×{} · {}fps",
                                manifest.canvas.width, manifest.canvas.height, manifest.canvas.fps
                            ),
                            egui::FontId::proportional(10.5),
                            theme::MUTED_FOREGROUND,
                        );
                        if row_resp.hovered() {
                            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                        }
                        if row_resp.clicked() {
                            actions.open_project_rnf = Some(path);
                        }
                    }
    });
}
