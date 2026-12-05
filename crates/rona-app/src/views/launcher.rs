use crate::components::button::{icon_text_button, ButtonSize};
use crate::components::card::{app_card, AppCardSpec};
use crate::components::icons::Icon;
use crate::recent_projects::{shorten_display_path, ProjectLibraryState, RecentTarget};
use crate::state::ActiveTool;
use crate::theme;
use egui::{CornerRadius, Margin, Pos2, Rect, RichText, Stroke, Vec2};
use std::path::PathBuf;

pub enum LauncherAction {
    OpenTool(ActiveTool),
    OpenProject(PathBuf),
    BrowseOpenProject,
    RemoveRecent(PathBuf),
}

const MAIN_APPS: &[AppCardSpec<ActiveTool>] = &[
    AppCardSpec {
        id: ActiveTool::Forma,
        title: "Forma",
        description: "Banner & desain promosi",
        icon: Icon::Layers,
        surface: theme::FORMA_SURFACE,
        ink: theme::FORMA_INK,
    },
    AppCardSpec {
        id: ActiveTool::Reel,
        title: "Reel",
        description: "Video editor timeline native",
        icon: Icon::Clapperboard,
        surface: theme::REEL_SURFACE,
        ink: theme::REEL_INK,
    },
];

const TOOLS: &[AppCardSpec<ActiveTool>] = &[
    AppCardSpec {
        id: ActiveTool::Spark,
        title: "Spark",
        description: "Prompt foto dan video AI",
        icon: Icon::Sparkles,
        surface: theme::SPARK_SURFACE,
        ink: theme::SPARK_INK,
    },
    AppCardSpec {
        id: ActiveTool::Still,
        title: "Still",
        description: "Ambil gambar presisi dari video",
        icon: Icon::Scan,
        surface: theme::STILL_SURFACE,
        ink: theme::STILL_INK,
    },
    AppCardSpec {
        id: ActiveTool::Relay,
        title: "Relay",
        description: "Kirim teks antarperangkat",
        icon: Icon::ArrowLeftRight,
        surface: theme::RELAY_SURFACE,
        ink: theme::RELAY_INK,
    },
];

fn render_card_section(
    ui: &mut egui::Ui,
    title: &str,
    items: &[AppCardSpec<ActiveTool>],
    action: &mut Option<LauncherAction>,
) {
    ui.horizontal(|ui| {
        ui.label(
            RichText::new(title)
                .size(14.0)
                .strong()
                .color(theme::FOREGROUND),
        );
        ui.label(
            RichText::new(items.len().to_string())
                .size(12.0)
                .color(theme::SUBTLE_FOREGROUND),
        );
    });

    ui.add_space(10.0);

    let avail_w = ui.available_width();
    let cols = if avail_w >= 620.0 { 2 } else { 1 };
    let gap = 20.0;
    let card_w = ((avail_w - gap * (cols as f32 - 1.0)) / cols as f32).max(220.0);

    for row in items.chunks(cols) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            for item in row {
                if app_card(ui, item, card_w) {
                    *action = Some(LauncherAction::OpenTool(item.id));
                }
            }
        });
        ui.add_space(12.0);
    }
}

fn target_badge_style(target: RecentTarget) -> (Icon, egui::Color32, egui::Color32) {
    match target {
        RecentTarget::Forma => (Icon::Layers, theme::FORMA_INK, theme::FORMA_SURFACE),
        RecentTarget::Reel => (Icon::Clapperboard, theme::REEL_INK, theme::REEL_SURFACE),
        RecentTarget::Universal => (Icon::Folder, theme::SPARK_INK, theme::SPARK_SURFACE),
    }
}

fn render_recent_section(
    ui: &mut egui::Ui,
    projects: &ProjectLibraryState,
    action: &mut Option<LauncherAction>,
) {
    ui.horizontal(|ui| {
        ui.label(
            RichText::new("Proyek Terbaru")
                .size(14.0)
                .strong()
                .color(theme::FOREGROUND),
        );
        if !projects.recent.is_empty() {
            ui.label(
                RichText::new(projects.recent.len().to_string())
                    .size(12.0)
                    .color(theme::SUBTLE_FOREGROUND),
            );
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if icon_text_button(ui, Icon::Folder, "Buka .rona", false, ButtonSize::Small)
                .on_hover_text("Buka file proyek .rona dari komputer")
                .clicked()
            {
                *action = Some(LauncherAction::BrowseOpenProject);
            }
        });
    });

    ui.add_space(10.0);

    if projects.recent.is_empty() {
        egui::Frame::NONE
            .fill(theme::CARD)
            .stroke(Stroke::new(1.0, theme::BORDER))
            .corner_radius(CornerRadius::same(theme::RADIUS_MD))
            .inner_margin(Margin::symmetric(14, 12))
            .show(ui, |ui| {
                ui.set_min_width((ui.available_width() - 28.0).max(200.0));
                ui.label(
                    RichText::new(
                        "Belum ada proyek terbaru. Simpan proyek .rona di Forma atau Reel agar muncul di sini.",
                    )
                    .size(12.0)
                    .color(theme::MUTED_FOREGROUND),
                );
            });
        return;
    }

    let avail_w = ui.available_width();
    let cols = if avail_w >= 720.0 { 2 } else { 1 };
    let gap = 14.0;
    let card_w = ((avail_w - gap * (cols as f32 - 1.0)) / cols as f32).max(220.0);

    for row in projects.recent.chunks(cols) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            for entry in row {
                let (icon, ink, surface) = target_badge_style(entry.target);
                let (rect, resp) =
                    ui.allocate_exact_size(Vec2::new(card_w, 60.0), egui::Sense::click());
                let hovered = resp.hovered();
                let hover_t = ui.ctx().animate_bool(resp.id, hovered);
                let fill = theme::lerp_color(theme::CARD, theme::CARD_HOVER, hover_t);
                let border = theme::lerp_color(theme::BORDER, theme::BORDER_HOVER, hover_t);

                let painter = ui.painter_at(rect);
                painter.rect(
                    rect,
                    CornerRadius::same(theme::RADIUS_MD),
                    fill,
                    Stroke::new(1.0, border),
                    egui::StrokeKind::Inside,
                );

                // Ikon target di kiri
                let badge = Rect::from_min_size(rect.min + Vec2::new(12.0, 13.0), Vec2::splat(34.0));
                painter.rect_filled(badge, CornerRadius::same(theme::RADIUS_SM), surface);
                icon.image(16.0, ink)
                    .paint_at(ui, Rect::from_center_size(badge.center(), Vec2::splat(16.0)));

                // Area tombol hapus riwayat (kanan atas)
                let rm_rect = Rect::from_center_size(
                    Pos2::new(rect.max.x - 18.0, rect.min.y + 18.0),
                    Vec2::splat(20.0),
                );
                let rm_resp = ui.interact(
                    rm_rect,
                    ui.make_persistent_id(("launcher_rm_recent", &entry.path)),
                    egui::Sense::click(),
                );
                if hovered || rm_resp.hovered() {
                    if rm_resp.hovered() {
                        painter.rect_filled(
                            rm_rect,
                            CornerRadius::same(4),
                            theme::HOVER_SURFACE,
                        );
                    }
                    Icon::Close
                        .image(11.0, theme::MUTED_FOREGROUND)
                        .paint_at(ui, Rect::from_center_size(rm_rect.center(), Vec2::splat(11.0)));
                }

                // Teks nama + badge target + metadata
                let text_x = badge.max.x + 12.0;
                let text_max_x = (rect.max.x - 36.0).max(text_x + 40.0);
                let txt_clip = Rect::from_min_max(
                    Pos2::new(text_x, rect.min.y + 6.0),
                    Pos2::new(text_max_x, rect.max.y - 6.0),
                );
                let tp = ui.painter_at(txt_clip);
                tp.text(
                    Pos2::new(text_x, rect.min.y + 20.0),
                    egui::Align2::LEFT_CENTER,
                    &entry.name,
                    egui::FontId::proportional(13.0),
                    theme::FOREGROUND,
                );
                let meta = format!(
                    "{} · {}×{} · {}",
                    entry.target.badge_label(),
                    entry.width,
                    entry.height,
                    shorten_display_path(&entry.path),
                );
                tp.text(
                    Pos2::new(text_x, rect.min.y + 40.0),
                    egui::Align2::LEFT_CENTER,
                    meta,
                    egui::FontId::proportional(11.0),
                    theme::MUTED_FOREGROUND,
                );

                let rm_hov = rm_resp.hovered();
                if rm_resp.on_hover_text("Hapus dari daftar terbaru").clicked() {
                    *action = Some(LauncherAction::RemoveRecent(entry.path.clone()));
                } else if resp.clicked() {
                    *action = Some(LauncherAction::OpenProject(entry.path.clone()));
                }
                if hovered || rm_hov {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                }
            }
        });
        ui.add_space(10.0);
    }
}

pub fn show(ui: &mut egui::Ui, projects: &ProjectLibraryState) -> Option<LauncherAction> {
    let mut action = None;
    let pad_x = 36;

    egui::ScrollArea::vertical().show(ui, |ui| {
        egui::Frame::NONE
            .inner_margin(Margin {
                left: pad_x,
                right: pad_x,
                top: 32,
                bottom: 36,
            })
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 8.0;
                ui.label(
                    RichText::new("Evetry Rona")
                        .size(28.0)
                        .strong()
                        .color(theme::FOREGROUND),
                );
                ui.label(
                    RichText::new(
                        "Ruang kerja aplikasi kreatif native berbasis Rust, egui, dan GPU acceleration.",
                    )
                    .size(13.0)
                    .color(theme::MUTED_FOREGROUND),
                );

                ui.add_space(24.0);

                render_card_section(ui, "Aplikasi", MAIN_APPS, &mut action);

                ui.add_space(16.0);

                render_recent_section(ui, projects, &mut action);

                ui.add_space(18.0);

                render_card_section(ui, "Alat", TOOLS, &mut action);
            });
    });

    action
}
