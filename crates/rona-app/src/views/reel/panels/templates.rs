use crate::components::button::{primary_button, ButtonSize};
use crate::components::color_picker::parse_hex_color32;
use crate::components::icons::Icon;
use crate::components::panel::{empty_state, panel_content, panel_section, panel_tab, panel_tabs};
use crate::recent_projects::ProjectLibraryState;
use crate::reel_command::ReelCommand;
use crate::state::{ReelActions, ReelUiState};
use crate::theme;
use egui::{
    Color32, ColorImage, CornerRadius, Pos2, Rect, RichText, Stroke, TextureHandle, TextureOptions,
    Vec2,
};
use rona_core::RonaPackage;
use rona_reel::ReelWorkspace;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use uuid::Uuid;

struct ReelCanvasPreset {
    name: &'static str,
    ratio: &'static str,
    desc: &'static str,
    w: u32,
    h: u32,
    fps: u32,
    bg: &'static str,
}

const REEL_CANVAS_PRESETS: &[ReelCanvasPreset] = &[
    ReelCanvasPreset {
        name: "Reels / TikTok",
        ratio: "9:16",
        desc: "Vertikal HD 1080×1920 · 30fps",
        w: 1080,
        h: 1920,
        fps: 30,
        bg: "#0B0D12",
    },
    ReelCanvasPreset {
        name: "YouTube / Lanskap",
        ratio: "16:9",
        desc: "Full HD 1920×1080 · 30fps",
        w: 1920,
        h: 1080,
        fps: 30,
        bg: "#0B0D12",
    },
    ReelCanvasPreset {
        name: "Feed Persegi",
        ratio: "1:1",
        desc: "Promo 1080×1080 · 30fps",
        w: 1080,
        h: 1080,
        fps: 30,
        bg: "#11131A",
    },
    ReelCanvasPreset {
        name: "Portrait Feed",
        ratio: "4:5",
        desc: "Instagram 1080×1350 · 30fps",
        w: 1080,
        h: 1350,
        fps: 30,
        bg: "#11131A",
    },
];

fn cached_reel_templates() -> &'static [RonaPackage] {
    static CACHE: std::sync::OnceLock<Vec<RonaPackage>> = std::sync::OnceLock::new();
    CACHE.get_or_init(rona_files::reel_presets::builtin_reel_templates)
}

fn ratio_label(w: u32, h: u32) -> &'static str {
    if w == h {
        "1:1"
    } else if w * 5 == h * 4 {
        "4:5"
    } else if w * 16 == h * 9 {
        "9:16"
    } else if w * 9 == h * 16 {
        "16:9"
    } else {
        "Kustom"
    }
}

fn reel_tpl_thumb_size(pw: u32, ph: u32) -> (u32, u32) {
    let longest = pw.max(ph).max(1) as f32;
    let scale = (220.0 / longest).min(1.0);
    (
        (pw as f32 * scale).round().max(24.0) as u32,
        (ph as f32 * scale).round().max(24.0) as u32,
    )
}

fn resolve_reel_template_preview(
    ctx: &egui::Context,
    pkg: &RonaPackage,
    pw: u32,
    ph: u32,
    bg_hex: &str,
) -> Option<egui::TextureId> {
    let (tw, th) = reel_tpl_thumb_size(pw, ph);
    let key = pkg.manifest.id;
    let slot_name = format!("reel_tpl_prev_{key}");
    let sample_t = pkg
        .manifest
        .duration
        .map(|d| (d * 0.2).clamp(0.4, 1.5))
        .unwrap_or(1.0);

    let gpu_preview_opt: Option<Arc<Mutex<crate::gpu_preview::ZeroCopyGpuPreview>>> = ctx.data(|d| {
        d.get_temp::<Arc<Mutex<crate::gpu_preview::ZeroCopyGpuPreview>>>(egui::Id::unique(
            "rona_zero_copy_gpu",
        ))
    });
    if let Some(gpu) = gpu_preview_opt {
        if let Ok(guard) = gpu.lock() {
            if let Some((tex_id, _, _)) = guard.get_cached_slot(&slot_name, 1, tw, th) {
                return Some(tex_id);
            }
        }
        let mut defaults = HashMap::new();
        for inp in &pkg.root.inputs {
            defaults.insert(inp.key.clone(), inp.default_value.clone());
        }
        let plan = rona_core::evaluate_rona(&pkg.root, sample_t, &defaults);
        let store = rona_render::AssetStore::empty().with_bundled_assets(&pkg.assets);
        if let Ok(mut guard) = gpu.lock() {
            if let Some((tex_id, _, _)) = guard.render_plan_slot(
                &slot_name,
                1,
                &plan,
                pw,
                ph,
                tw,
                th,
                Some(bg_hex),
                &store,
                None,
            ) {
                return Some(tex_id);
            }
        }
    }

    let cache_id = egui::Id::unique("reel_tpl_live_preview_fb_cache");
    if let Some(existing) = ctx.data(|d| {
        d.get_temp::<HashMap<Uuid, Option<TextureHandle>>>(cache_id)
            .and_then(|m| m.get(&key).cloned())
    }) {
        return existing.map(|t| t.id());
    }

    let mut defaults = HashMap::new();
    for inp in &pkg.root.inputs {
        defaults.insert(inp.key.clone(), inp.default_value.clone());
    }
    let plan = rona_core::evaluate_rona(&pkg.root, sample_t, &defaults);
    let store = rona_render::AssetStore::empty().with_bundled_assets(&pkg.assets);
    let cfg = rona_render::RenderConfig::scaled(pw, ph, tw, th).with_background(bg_hex);
    let handle_opt = rona_render::RenderContext::new_headless(cfg)
        .and_then(|mut rctx| rctx.render_to_rgba(&plan, None, &store))
        .ok()
        .filter(|rgba| rgba.len() == (tw * th * 4) as usize)
        .map(|rgba| {
            let img = ColorImage::from_rgba_unmultiplied([tw as usize, th as usize], &rgba);
            ctx.load_texture(format!("reel_tpl_fb_{key}"), img, TextureOptions::LINEAR)
        });
    let tid = handle_opt.as_ref().map(|t| t.id());
    ctx.data_mut(|d| {
        let mut map = d
            .get_temp::<HashMap<Uuid, Option<TextureHandle>>>(cache_id)
            .unwrap_or_default();
        map.insert(key, handle_opt);
        d.insert_temp(cache_id, map);
    });
    tid
}

fn draw_reel_template_card(
    ui: &mut egui::Ui,
    card_w: f32,
    pkg: &RonaPackage,
    active: bool,
    subtitle: &str,
) -> egui::Response {
    let cw = pkg.manifest.canvas.width.max(1);
    let ch = pkg.manifest.canvas.height.max(1);
    let bg_hex = pkg
        .manifest
        .canvas
        .background
        .as_ref()
        .map(|b| b.primary_hex())
        .unwrap_or("#0B0D12");
    let bg = parse_hex_color32(bg_hex);

    let card_h = 152.0;
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(card_w, card_h), egui::Sense::click());
    if !ui.is_rect_visible(rect) {
        return resp;
    }
    let hovered = resp.hovered();
    let hover_t = ui.ctx().animate_bool(resp.id, hovered);
    let card_bg = if active {
        theme::REEL_SURFACE
    } else {
        theme::lerp_color(theme::CARD, theme::CARD_HOVER, hover_t)
    };
    let border = if active {
        theme::REEL_INK
    } else {
        theme::lerp_color(theme::BORDER, theme::BORDER_HOVER, hover_t)
    };

    let painter = ui.painter_at(rect);
    painter.rect(
        rect,
        CornerRadius::same(theme::RADIUS_MD),
        card_bg,
        Stroke::new(1.0, border),
        egui::StrokeKind::Inside,
    );

    let stage = Rect::from_min_max(
        Pos2::new(rect.min.x + 8.0, rect.min.y + 8.0),
        Pos2::new(rect.max.x - 8.0, rect.max.y - 42.0),
    );
    let aspect = cw as f32 / ch as f32;
    let (mw, mh) = if stage.width() / stage.height().max(1.0) > aspect {
        (stage.height() * aspect, stage.height())
    } else {
        (stage.width(), stage.width() / aspect.max(0.1))
    };
    let mini = Rect::from_center_size(stage.center(), Vec2::new(mw, mh));
    painter.rect_filled(mini, CornerRadius::same(4), bg);

    if let Some(tex_id) = resolve_reel_template_preview(ui.ctx(), pkg, cw, ch, bg_hex) {
        painter.image(
            tex_id,
            mini,
            Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
            Color32::WHITE,
        );
    } else {
        painter.text(
            mini.center(),
            egui::Align2::CENTER_CENTER,
            ratio_label(cw, ch),
            egui::FontId::proportional(10.0),
            theme::REEL_INK,
        );
    }
    painter.rect_stroke(
        mini,
        CornerRadius::same(4),
        Stroke::new(1.0, Color32::from_white_alpha(28)),
        egui::StrokeKind::Inside,
    );

    painter.text(
        Pos2::new(rect.min.x + 9.0, rect.max.y - 26.0),
        egui::Align2::LEFT_CENTER,
        &pkg.manifest.name,
        egui::FontId::proportional(11.5),
        theme::FOREGROUND,
    );
    painter.text(
        Pos2::new(rect.min.x + 9.0, rect.max.y - 12.0),
        egui::Align2::LEFT_CENTER,
        subtitle,
        egui::FontId::proportional(10.0),
        if active {
            theme::REEL_INK
        } else {
            theme::MUTED_FOREGROUND
        },
    );

    if hovered {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    resp
}

pub fn show(
    ui: &mut egui::Ui,
    ui_state: &ReelUiState,
    workspace: &ReelWorkspace,
    _projects: &ProjectLibraryState,
    actions: &mut ReelActions,
) {
    let tab_id = ui.scope_id().with("reel_tpl_tab");
    let mut tab = ui.ctx().data(|d| d.get_temp::<usize>(tab_id).unwrap_or(0));

    panel_tabs(ui, "reel_tpl_tabs", |ui| {
        if panel_tab(ui, Some(Icon::Template), "Template", tab == 0) {
            tab = 0;
        }
        if panel_tab(ui, Some(Icon::Canvas), "Kanvas", tab == 1) {
            tab = 1;
        }
    });
    ui.ctx().data_mut(|d| d.insert_temp(tab_id, tab));

    panel_content(ui, ("reel_templates_scroll", tab), |ui, avail_w| {
        let gap = 8.0;
        let card_w = ((avail_w - gap) * 0.5).floor().max(100.0);

        if tab == 0 {
            // 1. Simpan Proyek Aktif Sebagai Template Reusable
            let save_name_id = ui.scope_id().with("reel_save_tpl_name");
            let mut tpl_name = ui.ctx().data(|d| {
                d.get_temp::<String>(save_name_id)
                    .unwrap_or_else(|| workspace.root.name.clone())
            });
            panel_section(
                ui,
                "reel_tpl_save_current",
                "Simpan Sebagai Template",
                false,
                |_| {},
                |ui| {
                    ui.label(
                        RichText::new("Simpan timeline & input proyek aktif agar bisa dipakai ulang tanpa menimpa proyek asli.")
                            .size(10.5)
                            .color(theme::MUTED_FOREGROUND),
                    );
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        let btn_w = 64.0_f32;
                        let input_w = (avail_w - btn_w - 8.0).max(80.0);
                        ui.add(
                            egui::TextEdit::singleline(&mut tpl_name)
                                .desired_width(input_w)
                                .hint_text("Nama template..."),
                        );
                        if primary_button(ui, "Simpan", ButtonSize::Small).clicked() {
                            actions.push(ReelCommand::SaveProjectAsTemplate(tpl_name.clone()));
                        }
                    });
                },
            );
            ui.ctx().data_mut(|d| d.insert_temp(save_name_id, tpl_name));

            // 2. Template Bawaan (grid kartu live preview identik dengan Forma)
            panel_section(
                ui,
                "reel_tpl_builtin",
                "Template Bawaan",
                true,
                |_| {},
                |ui| {
                    let templates = cached_reel_templates();
                    for pair in templates.chunks(2) {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = gap;
                            for pkg in pair {
                                let cw = pkg.manifest.canvas.width.max(1);
                                let ch = pkg.manifest.canvas.height.max(1);
                                let dur = pkg.manifest.duration.unwrap_or(8.0);
                                let active = workspace.root.name == pkg.manifest.name;
                                let sub = format!("{} • {:.0} dtk", ratio_label(cw, ch), dur);
                                let resp = draw_reel_template_card(ui, card_w, pkg, active, &sub);
                                if resp
                                    .on_hover_text(format!(
                                        "Terapkan template '{}' ({}×{}, {:.0} dtk)",
                                        pkg.manifest.name, cw, ch, dur
                                    ))
                                    .clicked()
                                {
                                    actions.push(ReelCommand::ApplyReelTemplate(pkg.clone()));
                                }
                            }
                        });
                    }
                },
            );

            // 3. Template Saya (grid kartu live preview yang sama, klik kanan untuk hapus)
            let user_reel_tpls: Vec<&rona_files::UserTemplateEntry> = ui_state
                .user_templates
                .iter()
                .filter(|e| e.category == rona_files::UserTemplateCategory::Reel)
                .collect();
            panel_section(
                ui,
                "reel_tpl_user",
                &format!("Template Saya ({})", user_reel_tpls.len()),
                true,
                |_| {},
                |ui| {
                    if user_reel_tpls.is_empty() {
                        empty_state(
                            ui,
                            avail_w,
                            "Belum Ada Template Tersimpan",
                            Some("Klik 'Simpan Sebagai Template' di atas untuk menyimpan susunan proyek Reel aktif."),
                        );
                        return;
                    }
                    for pair in user_reel_tpls.chunks(2) {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = gap;
                            for entry in pair {
                                let pkg = &entry.package;
                                let cw = pkg.manifest.canvas.width.max(1);
                                let ch = pkg.manifest.canvas.height.max(1);
                                let dur = pkg.manifest.duration.unwrap_or(0.0);
                                let sub = if dur > 0.0 {
                                    format!("{} • {:.0} dtk", ratio_label(cw, ch), dur)
                                } else {
                                    format!("{} • {}×{}", ratio_label(cw, ch), cw, ch)
                                };
                                let active = workspace.root.name == pkg.manifest.name;
                                let resp = draw_reel_template_card(ui, card_w, pkg, active, &sub);
                                if resp
                                    .clone()
                                    .on_hover_text("Terapkan sebagai proyek baru (klik kanan untuk hapus)")
                                    .clicked()
                                {
                                    actions.push(ReelCommand::ApplyReelTemplate(pkg.clone()));
                                }
                                resp.context_menu(|ui| {
                                    if ui.button("Hapus Template").clicked() {
                                        actions.push(ReelCommand::DeleteUserTemplate(
                                            entry.path.clone(),
                                        ));
                                        ui.close();
                                    }
                                });
                            }
                        });
                    }
                },
            );
        } else {
            // Tab Kanvas: Preset Rasio tanpa menghapus timeline
            panel_section(
                ui,
                "reel_tpl_canvas_presets",
                "Preset Rasio Kanvas",
                true,
                |_| {},
                |ui| {
                    let (cur_w, cur_h) = workspace
                        .root
                        .canvas
                        .as_ref()
                        .map(|c| (c.width, c.height))
                        .unwrap_or((1080, 1920));
                    for pair in REEL_CANVAS_PRESETS.chunks(2) {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = gap;
                            for preset in pair {
                                let active = cur_w == preset.w && cur_h == preset.h;
                                let (rect, resp) = ui.allocate_exact_size(
                                    Vec2::new(card_w, 86.0),
                                    egui::Sense::click(),
                                );
                                let hov = resp.hovered();
                                let t = ui.ctx().animate_bool(resp.id, hov);
                                let bg = if active {
                                    theme::REEL_SURFACE
                                } else {
                                    theme::lerp_color(theme::CARD, theme::CARD_HOVER, t)
                                };
                                let border = if active {
                                    theme::REEL_INK
                                } else {
                                    theme::lerp_color(theme::BORDER, theme::BORDER_HOVER, t)
                                };
                                let p = ui.painter_at(rect);
                                p.rect(
                                    rect,
                                    CornerRadius::same(theme::RADIUS_MD),
                                    bg,
                                    Stroke::new(1.0, border),
                                    egui::StrokeKind::Inside,
                                );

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
                                        workspace.root.name.clone(),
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
        }
    });
}
