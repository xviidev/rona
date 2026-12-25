use crate::components::color_picker::color_picker_field;
use crate::components::panel::{panel_content, panel_section};
use crate::components::slider::stacked_slider_row;
use crate::reel_command::ReelCommand;
use crate::state::ReelActions;
use crate::theme;
use egui::{Color32, ColorImage, CornerRadius, RichText, Stroke, TextureHandle, TextureOptions, Vec2};
use rona_core::{
    evaluate_rona, Paint, Rona, RonaBody, RonaTiming, ShaderUniform,
};
use rona_reel::ShaderStarterPreset;
use rona_render::{AssetStore, RenderConfig, RenderContext};
use std::collections::{HashMap, HashSet};
use std::sync::{mpsc, Mutex, OnceLock};

const PREV_W: u32 = 160;
const PREV_H: u32 = 96;

struct ShaderPreviewReq {
    preset: ShaderStarterPreset,
    time_sec: f32,
    ctx: egui::Context,
}

struct ShaderPreviewRes {
    preset: ShaderStarterPreset,
    rgba: Vec<u8>,
}

struct ShaderPreviewWorker {
    tx: mpsc::Sender<ShaderPreviewReq>,
    rx: mpsc::Receiver<ShaderPreviewRes>,
    textures: HashMap<ShaderStarterPreset, TextureHandle>,
    in_flight: HashSet<ShaderStarterPreset>,
    last_live_req: HashMap<ShaderStarterPreset, f64>,
}

/// Membangun adegan sampel warna-warni 160×96 + shader asli agar preview kartu benar-benar
/// hasil render WGSL nyata di GPU (bukan gambar vektor abstrak).
fn build_sample_shader_scene(preset: ShaderStarterPreset) -> Rona {
    let mut root = Rona::new("FxSample", RonaBody::Empty);

    let make_rect = |name: &str, x: f32, y: f32, w: f32, h: f32, r: f32, hex: &str| {
        let mut n = Rona::new(
            name,
            RonaBody::Shape(rona_core::ShapeGeometry::Rect {
                width: w,
                height: h,
            }),
        );
        n.style
            .set_primary_fill(Some(rona_core::Bindable::Static(Paint::Solid(
                hex.to_string(),
            ))));
        n.style.corners = rona_core::CornerSpec::all(r);
        n.placement.set_x_px(x);
        n.placement.set_y_px(y);
        n.timing = RonaTiming {
            start: 0.0,
            duration: Some(1000.0),
            ..Default::default()
        };
        n
    };
    let make_ellipse = |name: &str, x: f32, y: f32, w: f32, h: f32, hex: &str| {
        let mut n = Rona::new(
            name,
            RonaBody::Shape(rona_core::ShapeGeometry::Ellipse {
                rx: w * 0.5,
                ry: h * 0.5,
            }),
        );
        n.style
            .set_primary_fill(Some(rona_core::Bindable::Static(Paint::Solid(
                hex.to_string(),
            ))));
        n.placement.set_x_px(x + w * 0.5);
        n.placement.set_y_px(y + h * 0.5);
        n.timing = RonaTiming {
            start: 0.0,
            duration: Some(1000.0),
            ..Default::default()
        };
        n
    };

    root.children.push(make_rect("SkyTop", 0.0, 0.0, 160.0, 48.0, 0.0, "#1e1b4bff"));
    root.children.push(make_rect("SkyMid", 0.0, 32.0, 160.0, 34.0, 0.0, "#6d28d9ff"));
    root.children.push(make_rect("SkyLow", 0.0, 52.0, 160.0, 44.0, 0.0, "#ec4899ff"));
    root.children.push(make_ellipse("SunGlow", 54.0, 16.0, 52.0, 52.0, "#fde04788"));
    root.children.push(make_ellipse("Sun", 62.0, 24.0, 36.0, 36.0, "#fef08aff"));
    root.children.push(make_ellipse("HillL", -20.0, 56.0, 110.0, 64.0, "#0f172aff"));
    root.children.push(make_ellipse("HillR", 74.0, 52.0, 110.0, 68.0, "#1e293bff"));
    root.children.push(make_rect("Subject", 24.0, 30.0, 24.0, 38.0, 6.0, "#38bdf8ff"));
    root.children.push(make_rect("Highlight", 114.0, 22.0, 20.0, 20.0, 3.0, "#ffffffff"));

    let mut fx = Rona::new(preset.label(),
        RonaBody::ShaderEffect {
            name: preset.label().to_string(),
            source: rona_core::ShaderSource::wgsl(preset.wgsl()),
            uniforms: preset.default_uniforms(),
            mix: 1.0,
            requires: Vec::new(),
        },
    );
    fx.timing = RonaTiming {
        start: 0.0,
        duration: Some(1000.0),
        ..Default::default()
    };
    root.children.push(fx);
    root
}

impl ShaderPreviewWorker {
    fn new() -> Self {
        let (req_tx, req_rx) = mpsc::channel::<ShaderPreviewReq>();
        let (res_tx, res_rx) = mpsc::channel::<ShaderPreviewRes>();

        let _ = std::thread::Builder::new()
            .name("rona-fx-preview".to_string())
            .spawn(move || {
                let mut render_ctx: Option<RenderContext> = None;
                let assets = AssetStore::default();
                let empty_inputs = HashMap::new();

                while let Ok(mut req) = req_rx.recv() {
                    while let Ok(next) = req_rx.try_recv() {
                        if next.preset == req.preset {
                            req = next;
                        } else {
                            if render_ctx.is_none() {
                                render_ctx = RenderContext::new_headless(
                                    RenderConfig::new(PREV_W, PREV_H).with_background("#0f172a"),
                                )
                                .ok();
                            }
                            if let Some(ctx_opt) = render_ctx.as_mut() {
                                let scene = build_sample_shader_scene(req.preset);
                                let plan = evaluate_rona(&scene, req.time_sec as f64, &empty_inputs);
                                if let Ok(rgba) = ctx_opt.render_to_rgba(&plan, None, &assets) {
                                    let _ = res_tx.send(ShaderPreviewRes {
                                        preset: req.preset,
                                        rgba,
                                    });
                                    req.ctx.request_repaint();
                                }
                            }
                            req = next;
                        }
                    }

                    if render_ctx.is_none() {
                        render_ctx = RenderContext::new_headless(
                            RenderConfig::new(PREV_W, PREV_H).with_background("#0f172a"),
                        )
                        .ok();
                    }
                    if let Some(ctx_opt) = render_ctx.as_mut() {
                        let scene = build_sample_shader_scene(req.preset);
                        let plan = evaluate_rona(&scene, req.time_sec as f64, &empty_inputs);
                        if let Ok(rgba) = ctx_opt.render_to_rgba(&plan, None, &assets) {
                            let _ = res_tx.send(ShaderPreviewRes {
                                preset: req.preset,
                                rgba,
                            });
                            req.ctx.request_repaint();
                        }
                    }
                }
            });

        Self {
            tx: req_tx,
            rx: res_rx,
            textures: HashMap::new(),
            in_flight: HashSet::new(),
            last_live_req: HashMap::new(),
        }
    }

    fn drain_ready(&mut self, ctx: &egui::Context) {
        while let Ok(res) = self.rx.try_recv() {
            self.in_flight.remove(&res.preset);
            if res.rgba.len() == (PREV_W as usize) * (PREV_H as usize) * 4 {
                let img = ColorImage::from_rgba_unmultiplied(
                    [PREV_W as usize, PREV_H as usize],
                    &res.rgba,
                );
                if let Some(tex) = self.textures.get_mut(&res.preset) {
                    tex.set(img, TextureOptions::LINEAR);
                } else {
                    let tex = ctx.load_texture(
                        format!("fx_prev_{:?}", res.preset),
                        img,
                        TextureOptions::LINEAR,
                    );
                    self.textures.insert(res.preset, tex);
                }
            }
        }
    }

    fn texture_and_tick(
        &mut self,
        ctx: &egui::Context,
        preset: ShaderStarterPreset,
        hovered: bool,
        now: f64,
    ) -> Option<TextureHandle> {
        let needs_initial = !self.textures.contains_key(&preset);
        if needs_initial {
            if self.in_flight.insert(preset) {
                let _ = self.tx.send(ShaderPreviewReq {
                    preset,
                    time_sec: 0.65,
                    ctx: ctx.clone(),
                });
            }
        } else if hovered {
            let last = self.last_live_req.get(&preset).copied().unwrap_or(0.0);
            if now - last >= 0.065 && !self.in_flight.contains(&preset) {
                self.last_live_req.insert(preset, now);
                self.in_flight.insert(preset);
                let _ = self.tx.send(ShaderPreviewReq {
                    preset,
                    time_sec: (now % 30.0) as f32,
                    ctx: ctx.clone(),
                });
            }
            ctx.request_repaint_after(std::time::Duration::from_millis(65));
        }
        self.textures.get(&preset).cloned()
    }
}

fn preview_worker() -> &'static Mutex<ShaderPreviewWorker> {
    static WORKER: OnceLock<Mutex<ShaderPreviewWorker>> = OnceLock::new();
    WORKER.get_or_init(|| Mutex::new(ShaderPreviewWorker::new()))
}

fn draw_shader_preset_grid(
    ui: &mut egui::Ui,
    active_wgsl: Option<&str>,
) -> Option<ShaderStarterPreset> {
    let mut picked: Option<ShaderStarterPreset> = None;
    let now = ui.input(|i| i.time);
    let mut worker = preview_worker().lock().unwrap_or_else(|e| e.into_inner());
    worker.drain_ready(ui.ctx());

    let gap = 6.0_f32;
    let card_w = ((ui.available_width() - gap) * 0.5).max(90.0);
    let card_h = 74.0_f32;
    for pair in ShaderStarterPreset::all().chunks(2) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            for &preset in pair {
                let is_active = active_wgsl.is_some_and(|w| w.trim() == preset.wgsl().trim());
                let (rect, resp) =
                    ui.allocate_exact_size(Vec2::new(card_w, card_h), egui::Sense::click());
                let hovered = resp.hovered();
                let tex = worker.texture_and_tick(ui.ctx(), preset, hovered, now);

                let p = ui.painter();
                p.rect(
                    rect,
                    CornerRadius::same(theme::RADIUS_SM),
                    if is_active {
                        theme::PRIMARY.linear_multiply(0.14)
                    } else if hovered {
                        Color32::from_rgb(0x1b, 0x1b, 0x26)
                    } else {
                        Color32::from_rgb(0x13, 0x13, 0x1b)
                    },
                    Stroke::new(
                        if is_active { 1.5 } else { 1.0 },
                        if is_active || hovered {
                            theme::PRIMARY
                        } else {
                            theme::BORDER
                        },
                    ),
                    egui::StrokeKind::Inside,
                );

                let img_rect = egui::Rect::from_min_max(
                    egui::pos2(rect.min.x + 4.0, rect.min.y + 4.0),
                    egui::pos2(rect.max.x - 4.0, rect.max.y - 20.0),
                );
                if let Some(t) = tex {
                    egui::Image::new((t.id(), img_rect.size()))
                        .corner_radius(CornerRadius::same(4))
                        .paint_at(ui, img_rect);
                } else {
                    p.rect_filled(img_rect, CornerRadius::same(4), Color32::from_rgb(0x1a, 0x1a, 0x24));
                    p.text(
                        img_rect.center(),
                        egui::Align2::CENTER_CENTER,
                        "Memuat...",
                        egui::FontId::proportional(9.5),
                        theme::MUTED_FOREGROUND,
                    );
                }

                p.text(
                    egui::pos2(rect.center().x, rect.max.y - 10.0),
                    egui::Align2::CENTER_CENTER,
                    preset.label(),
                    egui::FontId::proportional(10.0),
                    if is_active || hovered {
                        theme::FOREGROUND
                    } else {
                        theme::MUTED_FOREGROUND
                    },
                );
                if resp.clicked() {
                    picked = Some(preset);
                }
            }
        });
        ui.add_space(gap);
    }
    picked
}


/// Panel Dock Kiri `Efek`: galeri efek global dengan preview GPU nyata (hover live).
/// Klik kartu efek langsung menambahkan klip efek ke track Overlay pada playhead.
pub fn show_effects_dock(ui: &mut egui::Ui, actions: &mut ReelActions) {
    panel_content(ui, "reel_effects_dock_scroll", |ui, _avail_w| {
        if let Some(preset) = draw_shader_preset_grid(ui, None) {
            actions.push(ReelCommand::AddShaderEffectClip(preset));
        }
    });
}

/// Tab Inspector `Efek`: galeri shader WGSL dengan preview gambar nyata yang dirender langsung
/// oleh GPU (serta live-animated saat di-hover), plus Auto-UI Uniform & editor WGSL untuk klip `ShaderEffect`.
pub(super) fn show(
    ui: &mut egui::Ui,
    _avail_w: f32,
    t_idx: usize,
    clip: &Rona,
    actions: &mut ReelActions,
) {
    if !matches!(clip.body, RonaBody::ShaderEffect { .. }) {
        let mut filters = clip.style.filters.clone();
        let mut fx_changed = false;

        let active_idx = filters
            .iter()
            .position(|f| matches!(f, rona_core::FilterEffect::Shader { .. }));
        let active_preset_wgsl = active_idx.and_then(|i| match &filters[i] {
            rona_core::FilterEffect::Shader { source, .. } => {
                source.inline_code().map(ToOwned::to_owned)
            }
            _ => None,
        });

        panel_section(
            ui,
            (clip.id, "sec_clip_fx_gallery"),
            "Pilih Efek",
            true,
            |_| {},
            |ui| {
                // Kartu "Tanpa Efek" + 6 kartu efek nyata (1 klip = 1 efek aktif ala CapCut)
                let gap = 6.0_f32;
                let card_w = ((ui.available_width() - gap) * 0.5).max(90.0);
                let card_h = 74.0_f32;
                let now = ui.input(|i| i.time);
                let mut worker = preview_worker().lock().unwrap_or_else(|e| e.into_inner());
                worker.drain_ready(ui.ctx());

                let mut choices: Vec<Option<ShaderStarterPreset>> = Vec::with_capacity(7);
                choices.push(None);
                for &p in ShaderStarterPreset::all() {
                    choices.push(Some(p));
                }

                for pair in choices.chunks(2) {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = gap;
                        for &choice in pair {
                            let is_active = match choice {
                                None => active_idx.is_none(),
                                Some(preset) => active_preset_wgsl
                                    .as_deref()
                                    .is_some_and(|w| w.trim() == preset.wgsl().trim()),
                            };
                            let (rect, resp) = ui.allocate_exact_size(
                                Vec2::new(card_w, card_h),
                                egui::Sense::click(),
                            );
                            let hovered = resp.hovered();
                            let p = ui.painter();
                            p.rect(
                                rect,
                                CornerRadius::same(theme::RADIUS_SM),
                                if is_active {
                                    theme::PRIMARY.linear_multiply(0.14)
                                } else if hovered {
                                    Color32::from_rgb(0x1b, 0x1b, 0x26)
                                } else {
                                    Color32::from_rgb(0x13, 0x13, 0x1b)
                                },
                                Stroke::new(
                                    if is_active { 1.5 } else { 1.0 },
                                    if is_active || hovered {
                                        theme::PRIMARY
                                    } else {
                                        theme::BORDER
                                    },
                                ),
                                egui::StrokeKind::Inside,
                            );

                            let img_rect = egui::Rect::from_min_max(
                                egui::pos2(rect.min.x + 4.0, rect.min.y + 4.0),
                                egui::pos2(rect.max.x - 4.0, rect.max.y - 20.0),
                            );
                            match choice {
                                None => {
                                    p.rect_filled(
                                        img_rect,
                                        CornerRadius::same(4),
                                        Color32::from_rgb(0x1a, 0x1a, 0x24),
                                    );
                                    let c = img_rect.center();
                                    let r = 9.0_f32;
                                    p.circle_stroke(c, r, Stroke::new(1.5, theme::MUTED_FOREGROUND));
                                    p.line_segment(
                                        [egui::pos2(c.x - 6.0, c.y + 6.0), egui::pos2(c.x + 6.0, c.y - 6.0)],
                                        Stroke::new(1.5, theme::MUTED_FOREGROUND),
                                    );
                                    p.text(
                                        egui::pos2(rect.center().x, rect.max.y - 10.0),
                                        egui::Align2::CENTER_CENTER,
                                        "Tanpa Efek",
                                        egui::FontId::proportional(10.0),
                                        if is_active || hovered {
                                            theme::FOREGROUND
                                        } else {
                                            theme::MUTED_FOREGROUND
                                        },
                                    );
                                }
                                Some(preset) => {
                                    let tex = worker.texture_and_tick(ui.ctx(), preset, hovered, now);
                                    if let Some(t) = tex {
                                        egui::Image::new((t.id(), img_rect.size()))
                                            .corner_radius(CornerRadius::same(4))
                                            .paint_at(ui, img_rect);
                                    } else {
                                        p.rect_filled(
                                            img_rect,
                                            CornerRadius::same(4),
                                            Color32::from_rgb(0x1a, 0x1a, 0x24),
                                        );
                                    }
                                    p.text(
                                        egui::pos2(rect.center().x, rect.max.y - 10.0),
                                        egui::Align2::CENTER_CENTER,
                                        preset.label(),
                                        egui::FontId::proportional(10.0),
                                        if is_active || hovered {
                                            theme::FOREGROUND
                                        } else {
                                            theme::MUTED_FOREGROUND
                                        },
                                    );
                                }
                            }

                            if resp.clicked() {
                                // Selalu maks 1 efek aktif per klip (tanpa menghapus filter Sesuaikan)
                                filters.retain(|f| !matches!(f, rona_core::FilterEffect::Shader { .. }));
                                if let Some(preset) = choice {
                                    filters.push(rona_core::FilterEffect::Shader {
                                        name: preset.label().to_string(),
                                        source: rona_core::ShaderSource::wgsl(preset.wgsl()),
                                        uniforms: preset.default_uniforms(),
                                        mix: 1.0,
                                        requires: Vec::new(),
                                    });
                                }
                                fx_changed = true;
                            }
                        }
                    });
                    ui.add_space(gap);
                }
            },
        );

        if let Some(idx) = filters
            .iter()
            .position(|f| matches!(f, rona_core::FilterEffect::Shader { .. }))
        {
            panel_section(
                ui,
                (clip.id, "sec_clip_fx_params"),
                "Pengaturan Efek",
                true,
                |_| {},
                |ui| {
                    let matched_inputs = if let rona_core::FilterEffect::Shader { source, .. } = &filters[idx] {
                        ShaderStarterPreset::all()
                            .iter()
                            .find(|p| {
                                source
                                    .inline_code()
                                    .is_some_and(|c| c.trim() == p.wgsl().trim())
                            })
                            .map(|p| p.default_inputs())
                            .unwrap_or_default()
                    } else {
                        Vec::new()
                    };

                    if let rona_core::FilterEffect::Shader {
                        uniforms,
                        mix,
                        ..
                    } = &mut filters[idx]
                    {
                        let mut mix_pct = (*mix * 100.0).clamp(0.0, 100.0);
                        if stacked_slider_row(ui, "Intensitas", &mut mix_pct, 0.0..=100.0, "%", 0) {
                            *mix = (mix_pct / 100.0).clamp(0.0, 1.0);
                            fx_changed = true;
                        }
                        let mut keys: Vec<String> = uniforms.keys().cloned().collect();
                        keys.sort();
                        for key in &keys {
                            let Some(val) = uniforms.get_mut(key) else {
                                continue;
                            };
                            let input_def = matched_inputs.iter().find(|d| d.key == *key);
                            let lbl = input_def.map(|d| d.label.as_str()).unwrap_or(key.as_str());
                            let range = input_def
                                .and_then(|d| match d.kind {
                                    rona_core::InputKind::Number { min, max, .. } => {
                                        Some((min as f32)..=(max as f32))
                                    }
                                    _ => None,
                                })
                                .unwrap_or(-10.0..=20.0);
                            match val {
                                ShaderUniform::Float(f) => {
                                    let mut v = *f;
                                    if stacked_slider_row(ui, lbl, &mut v, range, "", 2) {
                                        *f = v;
                                        fx_changed = true;
                                    }
                                }
                                ShaderUniform::Color(hex) => {
                                    if let Some(new_hex) = color_picker_field(
                                        ui,
                                        (clip.id, "clip_fx_col", idx, key.as_str()),
                                        lbl,
                                        hex,
                                    ) {
                                        *hex = new_hex;
                                        fx_changed = true;
                                    }
                                }
                                _ => {}
                            }
                        }
                    }
                },
            );
        }

        if fx_changed {
            actions.push(ReelCommand::SetClipFxFilters {
                track_idx: t_idx,
                clip_id: clip.id,
                filters,
            });
        }
        return;
    }

    let RonaBody::ShaderEffect {
        name: _,
        source: _,
        uniforms,
        mix,
        ..
    } = &clip.body
    else {
        return;
    };

    let mut cur_mix_pct = (*mix * 100.0).clamp(0.0, 100.0);
    let mut cur_uniforms = uniforms.clone();
    let mut changed = false;

    panel_section(
        ui,
        (clip.id, "sec_global_fx_params"),
        "Pengaturan Efek",
        true,
        |_| {},
        |ui| {
            if stacked_slider_row(ui, "Intensitas", &mut cur_mix_pct, 0.0..=100.0, "%", 0) {
                changed = true;
            }

            let mut keys: Vec<String> = cur_uniforms.keys().cloned().collect();
            keys.sort();
            for key in &keys {
                let Some(val) = cur_uniforms.get_mut(key) else {
                    continue;
                };
                let input_def = clip.inputs.iter().find(|d| d.key == *key);
                let display_label = input_def
                    .map(|d| d.label.as_str())
                    .unwrap_or(key.as_str());
                let float_range = input_def
                    .and_then(|d| match d.kind {
                        rona_core::InputKind::Number { min, max, .. } => {
                            Some((min as f32)..=(max as f32))
                        }
                        _ => None,
                    })
                    .unwrap_or(-10.0..=20.0);

                match val {
                    ShaderUniform::Float(f) => {
                        let mut v = *f;
                        if stacked_slider_row(ui, display_label, &mut v, float_range, "", 2) {
                            *f = v;
                            changed = true;
                        }
                    }
                    ShaderUniform::Color(hex) => {
                        if let Some(new_hex) = color_picker_field(
                            ui,
                            (clip.id, "shader_u_col", key.as_str()),
                            display_label,
                            hex,
                        ) {
                            *hex = new_hex;
                            changed = true;
                        }
                    }
                    ShaderUniform::Vec2(arr) => {
                        ui.label(RichText::new(display_label).size(10.5).color(theme::MUTED_FOREGROUND));
                        ui.horizontal(|ui| {
                            for (i, lbl) in ["X", "Y"].iter().enumerate() {
                                ui.label(RichText::new(*lbl).size(10.5).color(theme::MUTED_FOREGROUND));
                                if ui
                                    .add(egui::DragValue::new(&mut arr[i]).speed(0.02).range(-100.0..=100.0))
                                    .changed()
                                {
                                    changed = true;
                                }
                            }
                        });
                    }
                    ShaderUniform::Vec3(arr) => {
                        ui.label(RichText::new(display_label).size(10.5).color(theme::MUTED_FOREGROUND));
                        ui.horizontal(|ui| {
                            for (i, lbl) in ["X", "Y", "Z"].iter().enumerate() {
                                ui.label(RichText::new(*lbl).size(10.5).color(theme::MUTED_FOREGROUND));
                                if ui
                                    .add(egui::DragValue::new(&mut arr[i]).speed(0.02).range(-100.0..=100.0))
                                    .changed()
                                {
                                    changed = true;
                                }
                            }
                        });
                    }
                    ShaderUniform::Vec4(arr) => {
                        ui.label(RichText::new(display_label).size(10.5).color(theme::MUTED_FOREGROUND));
                        ui.horizontal(|ui| {
                            for (i, lbl) in ["X", "Y", "Z", "W"].iter().enumerate() {
                                ui.label(RichText::new(*lbl).size(10.5).color(theme::MUTED_FOREGROUND));
                                if ui
                                    .add(egui::DragValue::new(&mut arr[i]).speed(0.02).range(-100.0..=100.0))
                                    .changed()
                                {
                                    changed = true;
                                }
                            }
                        });
                    }
                }
            }
        },
    );

    if changed {
        actions.push(ReelCommand::UpdateShaderEffect {
            track_idx: t_idx,
            clip_id: clip.id,
            source: None,
            uniforms: cur_uniforms,
            inputs: None,
            mix: (cur_mix_pct / 100.0).clamp(0.0, 1.0),
        });
    }
}
