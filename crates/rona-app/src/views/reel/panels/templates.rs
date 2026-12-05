use crate::components::card::list_row_card;
use crate::components::icons::Icon;
use crate::components::panel::{empty_state, panel_content, panel_section};
use crate::recent_projects::{ProjectLibraryState, RecentTarget};
use crate::state::ReelActions;
use crate::theme;
use egui::{CornerRadius, Pos2, Rect, Stroke, Vec2};

struct ReelStarterPreset {
    name: &'static str,
    ratio: &'static str,
    desc: &'static str,
    w: u32,
    h: u32,
    fps: u32,
    bg: &'static str,
}

const REEL_STARTER_PRESETS: &[ReelStarterPreset] = &[
    ReelStarterPreset {
        name: "Reels / TikTok",
        ratio: "9:16",
        desc: "Vertikal HD 1080×1920 · 30fps",
        w: 1080,
        h: 1920,
        fps: 30,
        bg: "#0B0D12",
    },
    ReelStarterPreset {
        name: "YouTube / Lanskap",
        ratio: "16:9",
        desc: "Full HD 1920×1080 · 30fps",
        w: 1920,
        h: 1080,
        fps: 30,
        bg: "#0B0D12",
    },
    ReelStarterPreset {
        name: "Feed Persegi",
        ratio: "1:1",
        desc: "Promo 1080×1080 · 30fps",
        w: 1080,
        h: 1080,
        fps: 30,
        bg: "#11131A",
    },
    ReelStarterPreset {
        name: "Portrait Feed",
        ratio: "4:5",
        desc: "Instagram 1080×1350 · 30fps",
        w: 1080,
        h: 1350,
        fps: 30,
        bg: "#11131A",
    },
];

pub fn show(
    ui: &mut egui::Ui,
    projects: &ProjectLibraryState,
    actions: &mut ReelActions,
) {
    panel_content(ui, "reel_templates_scroll", |ui, avail_w| {
        panel_section(
            ui,
            "reel_tpl_starters",
            "Templat Dasar",
            true,
            |_| {},
            |ui| {
                let gap = 8.0;
                let card_w = ((avail_w - gap) * 0.5).floor().max(100.0);
                for pair in REEL_STARTER_PRESETS.chunks(2) {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = gap;
                        for preset in pair {
                            let (rect, resp) = ui.allocate_exact_size(
                                Vec2::new(card_w, 86.0),
                                egui::Sense::click(),
                            );
                            let hov = resp.hovered();
                            let t = ui.ctx().animate_bool(resp.id, hov);
                            let bg = theme::lerp_color(theme::CARD, theme::CARD_HOVER, t);
                            let border = theme::lerp_color(theme::BORDER, theme::BORDER_HOVER, t);
                            let p = ui.painter_at(rect);
                            p.rect(
                                rect,
                                CornerRadius::same(theme::RADIUS_MD),
                                bg,
                                Stroke::new(1.0, border),
                                egui::StrokeKind::Inside,
                            );

                            // Mini aspect preview box
                            let aspect = preset.w as f32 / preset.h as f32;
                            let max_h = 34.0_f32;
                            let max_w = 50.0_f32;
                            let (mw, mh) = if max_w / max_h > aspect {
                                (max_h * aspect, max_h)
                            } else {
                                (max_w, max_w / aspect)
                            };
                            let mini = Rect::from_center_size(
                                Pos2::new(rect.center().x, rect.min.y + 26.0),
                                Vec2::new(mw, mh),
                            );
                            p.rect(
                                mini,
                                CornerRadius::same(3),
                                theme::REEL_SURFACE,
                                Stroke::new(1.0, theme::REEL_INK.gamma_multiply(0.7)),
                                egui::StrokeKind::Inside,
                            );
                            p.text(
                                mini.center(),
                                egui::Align2::CENTER_CENTER,
                                preset.ratio,
                                egui::FontId::proportional(9.5),
                                theme::REEL_INK,
                            );

                            p.text(
                                Pos2::new(rect.center().x, rect.max.y - 24.0),
                                egui::Align2::CENTER_CENTER,
                                preset.name,
                                egui::FontId::proportional(11.0),
                                theme::FOREGROUND,
                            );
                            p.text(
                                Pos2::new(rect.center().x, rect.max.y - 10.0),
                                egui::Align2::CENTER_CENTER,
                                format!("{}×{}", preset.w, preset.h),
                                egui::FontId::proportional(9.5),
                                theme::MUTED_FOREGROUND,
                            );

                            if hov {
                                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                            }
                            if resp.on_hover_text(preset.desc).clicked() {
                                actions.update_document_settings = Some((
                                    preset.name.to_string(),
                                    preset.w,
                                    preset.h,
                                    preset.fps,
                                    Some(preset.bg.to_string()),
                                ));
                            }
                        }
                    });
                }
            },
        );

        panel_section(
            ui,
            "reel_tpl_library",
            "Templat .rona Tersimpan",
            true,
            |_| {},
            |ui| {
                let items: Vec<_> = projects
                    .library
                    .iter()
                    .filter(|e| matches!(e.target, RecentTarget::Reel | RecentTarget::Universal))
                    .collect();
                if items.is_empty() {
                    empty_state(
                        ui,
                        avail_w,
                        "Belum Ada Templat .rona",
                        Some("Simpan proyek Reel (.rona) ke Library untuk dipakai kembali sebagai templat."),
                    );
                    return;
                }
                ui.spacing_mut().item_spacing.y = 6.0;
                let row_w = (avail_w - 4.0).max(160.0);
                for item in items {
                    let meta = format!(
                        "{} · {}×{} · {}fps",
                        item.target.badge_label(),
                        item.width,
                        item.height,
                        item.fps
                    );
                    if list_row_card(
                        ui,
                        row_w,
                        50.0,
                        Icon::LayoutTemplate,
                        theme::REEL_INK,
                        theme::REEL_SURFACE,
                        &item.name,
                        &meta,
                        None,
                        Some("Buka templat .rona ini"),
                    ) {
                        actions.open_project_rona = Some(item.path.clone());
                    }
                }
            },
        );
    });
}
