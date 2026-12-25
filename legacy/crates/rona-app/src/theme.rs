use egui::{Color32, CornerRadius, Margin, Stroke, Style, Visuals};

// ============================================================================
// TEMA & TOKEN WARNA RESMI RONA (RHEA / SHADCN DARK THEME)
// ============================================================================

pub const BG: Color32 = Color32::from_rgb(0x11, 0x11, 0x14);
pub const SIDEBAR: Color32 = Color32::from_rgb(0x14, 0x14, 0x17);
pub const CARD: Color32 = Color32::from_rgb(0x18, 0x18, 0x1c);
pub const CARD_HOVER: Color32 = Color32::from_rgb(0x1e, 0x1e, 0x24);
pub const INPUT: Color32 = Color32::from_rgb(0x16, 0x16, 0x1a);
#[allow(dead_code)]
pub const POPOVER: Color32 = Color32::from_rgb(0x1c, 0x1c, 0x22);
pub const CANVAS: Color32 = Color32::from_rgb(0x0c, 0x0c, 0x0f);

pub const BORDER: Color32 = Color32::from_rgb(0x20, 0x20, 0x26);
#[allow(dead_code)]
pub const BORDER_SUBTLE: Color32 = Color32::from_rgb(0x1c, 0x1c, 0x22);
pub const CONTROL_BG: Color32 = Color32::from_rgb(0x2a, 0x2a, 0x34);
pub const HOVER_SURFACE: Color32 = Color32::from_rgb(0x22, 0x22, 0x2a);
pub const HOVER_TEXT: Color32 = Color32::from_rgb(0xd4, 0xd4, 0xd8);
pub const KEYFRAME_ACTIVE: Color32 = Color32::from_rgb(0xfb, 0xbf, 0x24);
pub const INSPECTOR_CONTROL_W: f32 = 128.0;
pub const BORDER_HOVER: Color32 = Color32::from_rgb(0x38, 0x38, 0x45);

pub const FOREGROUND: Color32 = Color32::from_rgb(0xfa, 0xfa, 0xfa);
pub const MUTED_FOREGROUND: Color32 = Color32::from_rgb(0x8a, 0x8a, 0x93);
pub const SUBTLE_FOREGROUND: Color32 = Color32::from_rgb(0x52, 0x52, 0x5b);

pub const PRIMARY: Color32 = Color32::from_rgb(0x4f, 0x46, 0xe5);
pub const PRIMARY_HOVER: Color32 = Color32::from_rgb(0x43, 0x38, 0xca);
pub const PRIMARY_FOREGROUND: Color32 = Color32::WHITE;
pub const ACCENT_ACTIVE: Color32 = Color32::from_rgb(0x25, 0x25, 0x2e);

// App Distinct Surfaces (Pill Khas Lab)
pub const FORMA_SURFACE: Color32 = Color32::from_rgb(0x29, 0x23, 0x3b);
pub const FORMA_INK: Color32 = Color32::from_rgb(0xc0, 0x84, 0xfc);

pub const SPARK_SURFACE: Color32 = Color32::from_rgb(0x1c, 0x2a, 0x38);
pub const SPARK_INK: Color32 = Color32::from_rgb(0x38, 0xbd, 0xf8);

pub const REEL_SURFACE: Color32 = Color32::from_rgb(0x22, 0x24, 0x36);
pub const REEL_INK: Color32 = Color32::from_rgb(0x81, 0x8c, 0xf8);

pub const STILL_SURFACE: Color32 = Color32::from_rgb(0x1e, 0x2c, 0x24);
pub const STILL_INK: Color32 = Color32::from_rgb(0x4a, 0xde, 0x80);

pub const RELAY_SURFACE: Color32 = Color32::from_rgb(0x2b, 0x25, 0x1e);
pub const RELAY_INK: Color32 = Color32::from_rgb(0xfb, 0xbf, 0x24);

pub const RADIUS_SM: u8 = 4;
pub const RADIUS_MD: u8 = 7;
pub const RADIUS_LG: u8 = 9;

/// Menerapkan tema gelap modern Rona ke egui Context.
pub fn apply_theme(ctx: &egui::Context) {
    let mut style = Style::default();
    let mut visuals = Visuals::dark();

    visuals.window_fill = BG;
    visuals.panel_fill = BG;
    visuals.faint_bg_color = SIDEBAR;
    visuals.extreme_bg_color = CANVAS;
    visuals.code_bg_color = INPUT;

    visuals.override_text_color = Some(FOREGROUND);
    visuals.hyperlink_color = REEL_INK;
    visuals.selection.bg_fill = PRIMARY;
    visuals.selection.stroke = Stroke::new(1.0, PRIMARY_FOREGROUND);
    visuals.slider_trailing_fill = true;

    visuals.widgets.noninteractive.bg_fill = CARD;
    visuals.widgets.noninteractive.weak_bg_fill = SIDEBAR;
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0, BORDER);
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0, MUTED_FOREGROUND);
    visuals.widgets.noninteractive.corner_radius = CornerRadius::same(RADIUS_SM);

    visuals.widgets.inactive.bg_fill = CONTROL_BG;
    visuals.widgets.inactive.weak_bg_fill = CARD;
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0, BORDER);
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.0, FOREGROUND);
    visuals.widgets.inactive.corner_radius = CornerRadius::same(RADIUS_SM);

    visuals.widgets.hovered.bg_fill = CARD_HOVER;
    visuals.widgets.hovered.weak_bg_fill = CARD_HOVER;
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0, BORDER_HOVER);
    visuals.widgets.hovered.fg_stroke = Stroke::new(1.0, FOREGROUND);
    visuals.widgets.hovered.corner_radius = CornerRadius::same(RADIUS_SM);

    visuals.widgets.active.bg_fill = ACCENT_ACTIVE;
    visuals.widgets.active.weak_bg_fill = ACCENT_ACTIVE;
    visuals.widgets.active.bg_stroke = Stroke::new(1.0, PRIMARY);
    visuals.widgets.active.fg_stroke = Stroke::new(1.0, FOREGROUND);
    visuals.widgets.active.corner_radius = CornerRadius::same(RADIUS_SM);

    style.visuals = visuals;
    style.spacing.item_spacing = egui::vec2(8.0, 8.0);
    style.spacing.button_padding = egui::vec2(12.0, 7.0);
    style.spacing.interact_size.y = 12.0;
    style.spacing.slider_rail_height = 3.0;
    style.spacing.icon_width = 14.0;
    style.spacing.icon_spacing = 6.0;
    style.spacing.window_margin = Margin::same(0);

    ctx.set_global_style(style);
}

/// Menggambar garis batas 1px tepat di tepi dalam panel (`resp.rect` dengan inset 0.5px)
/// agar tidak tertimpa panel sebelahnya dan tidak terpotong inner_margin.
pub fn draw_panel_border(ctx: &egui::Context, resp: &egui::Response, side: EdgeSide) {
    let p = ctx.layer_painter(resp.layer_id);
    let edge = resp.rect;
    let stroke = Stroke::new(1.0, BORDER);
    match side {
        EdgeSide::Left => {
            let x = edge.min.x + 0.5;
            p.line_segment([egui::pos2(x, edge.min.y), egui::pos2(x, edge.max.y)], stroke);
        }
        EdgeSide::Right => {
            let x = edge.max.x - 0.5;
            p.line_segment([egui::pos2(x, edge.min.y), egui::pos2(x, edge.max.y)], stroke);
        }
        EdgeSide::Bottom => {
            let y = edge.max.y - 0.5;
            p.line_segment([egui::pos2(edge.min.x, y), egui::pos2(edge.max.x, y)], stroke);
        }
        EdgeSide::Top => {
            let y = edge.min.y + 0.5;
            p.line_segment([egui::pos2(edge.min.x, y), egui::pos2(edge.max.x, y)], stroke);
        }
    };
}

#[derive(Debug, Clone, Copy)]
pub enum EdgeSide {
    Left,
    Right,
    Bottom,
    Top,
}

/// Interpolasi linear antara dua warna untuk animasi hover yang halus.
pub fn lerp_color(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    Color32::from_rgba_premultiplied(
        (a.r() as f32 + (b.r() as f32 - a.r() as f32) * t).round() as u8,
        (a.g() as f32 + (b.g() as f32 - a.g() as f32) * t).round() as u8,
        (a.b() as f32 + (b.b() as f32 - a.b() as f32) * t).round() as u8,
        (a.a() as f32 + (b.a() as f32 - a.a() as f32) * t).round() as u8,
    )
}

fn egui_font_state() -> &'static std::sync::Mutex<(
    egui::FontDefinitions,
    std::collections::HashSet<(String, bool)>,
)> {
    static STATE: std::sync::OnceLock<
        std::sync::Mutex<(
            egui::FontDefinitions,
            std::collections::HashSet<(String, bool)>,
        )>,
    > = std::sync::OnceLock::new();
    STATE.get_or_init(|| {
        std::sync::Mutex::new((
            egui::FontDefinitions::default(),
            std::collections::HashSet::new(),
        ))
    })
}

/// Daftarkan font default bawaan saat startup; font sistem lainnya dimuat secara lazy saat dipakai.
pub fn register_text_fonts(ctx: &egui::Context) {
    if let Ok(guard) = egui_font_state().lock() {
        ctx.set_fonts(guard.0.clone());
    }
}

struct FontLoadReq {
    ctx: egui::Context,
    family: String,
    bold: bool,
}

struct FontLoadRes {
    fam_name: String,
    bytes: Option<Vec<u8>>,
}

struct AsyncFontLoader {
    tx: std::sync::mpsc::Sender<FontLoadReq>,
    rx: std::sync::mpsc::Receiver<FontLoadRes>,
}

fn async_font_loader() -> &'static std::sync::Mutex<AsyncFontLoader> {
    static LOADER: std::sync::OnceLock<std::sync::Mutex<AsyncFontLoader>> =
        std::sync::OnceLock::new();
    LOADER.get_or_init(|| {
        let (req_tx, req_rx) = std::sync::mpsc::channel::<FontLoadReq>();
        let (res_tx, res_rx) = std::sync::mpsc::channel::<FontLoadRes>();
        let _ = std::thread::Builder::new()
            .name("rona-font-loader".to_string())
            .spawn(move || {
                while let Ok(req) = req_rx.recv() {
                    let fam_name = if req.bold {
                        format!("{}:bold", req.family)
                    } else {
                        req.family.clone()
                    };
                    let bytes = with_shared_font_registry(|reg| {
                        reg.load_font_family_bytes(&req.family, req.bold, false)
                    });
                    let _ = res_tx.send(FontLoadRes { fam_name, bytes });
                    req.ctx.request_repaint();
                }
            });
        std::sync::Mutex::new(AsyncFontLoader {
            tx: req_tx,
            rx: res_rx,
        })
    })
}

/// Memuat font sistem (Windows/Android/dll.) ke `egui` secara async di background agar tidak memblokir UI.
pub fn ensure_text_font_loaded(ctx: &egui::Context, font_family: &str, bold: bool) {
    let mut newly_applied = false;
    if let Ok(loader) = async_font_loader().lock() {
        while let Ok(res) = loader.rx.try_recv() {
            if let Ok(mut guard) = egui_font_state().lock() {
                let (ref mut fonts, _) = *guard;
                let prop_fallbacks = fonts
                    .families
                    .get(&egui::FontFamily::Proportional)
                    .cloned()
                    .unwrap_or_default();
                let mut list = Vec::new();
                if let Some(bytes) = res.bytes {
                    let data_key = format!("rona_sys_{}", res.fam_name);
                    fonts.font_data.insert(
                        data_key.clone(),
                        std::sync::Arc::new(egui::FontData::from_owned(bytes)),
                    );
                    list.push(data_key);
                }
                list.extend(prop_fallbacks);
                fonts
                    .families
                    .insert(egui::FontFamily::Name(res.fam_name.into()), list);
                newly_applied = true;
            }
        }
    }
    if newly_applied {
        if let Ok(guard) = egui_font_state().lock() {
            ctx.set_fonts(guard.0.clone());
        }
    }

    let trimmed = font_family.trim();
    if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("Default") {
        return;
    }
    let key_pair = (trimmed.to_string(), bold);
    let Ok(mut guard) = egui_font_state().lock() else {
        return;
    };
    if !guard.1.insert(key_pair) {
        return;
    }
    drop(guard);

    if let Ok(loader) = async_font_loader().lock() {
        let _ = loader.tx.send(FontLoadReq {
            ctx: ctx.clone(),
            family: trimmed.to_string(),
            bold,
        });
    }
}

/// Mengembalikan `FontFamily` egui yang aman (memastikan family sudah terikat di frame saat ini).
pub fn resolve_text_font_family(
    ctx: &egui::Context,
    font_family: &str,
    bold: bool,
) -> egui::FontFamily {
    let trimmed = font_family.trim();
    if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("Default") {
        return egui::FontFamily::Proportional;
    }
    ensure_text_font_loaded(ctx, trimmed, bold);
    let target = if bold {
        egui::FontFamily::Name(format!("{trimmed}:bold").into())
    } else {
        egui::FontFamily::Name(trimmed.to_string().into())
    };
    if ctx.fonts(|f| f.families().contains(&target)) {
        target
    } else {
        egui::FontFamily::Proportional
    }
}

/// Persistent UI-side `FontRegistry` shared by `rona-app` so system font discovery
/// runs once per process instead of rescanning OS font directories on every frame.

/// Mengembalikan `FontFamily` tebal (static Bold) yang pasti tersedia di OS untuk preview WYSIWYG di `egui`.
pub fn ui_bold_font_family(ctx: &egui::Context) -> egui::FontFamily {
    for fam in [
        "Arial",
        "Segoe UI",
        "DejaVu Sans",
        "Liberation Sans",
        "Noto Sans",
        "Helvetica Neue",
    ] {
        let resolved = resolve_text_font_family(ctx, fam, true);
        if resolved != egui::FontFamily::Proportional {
            return resolved;
        }
    }
    egui::FontFamily::Proportional
}

pub fn with_shared_font_registry<R>(f: impl FnOnce(&mut rona_render::FontRegistry) -> R) -> R {
    static SHARED_FONTS: std::sync::OnceLock<std::sync::Mutex<rona_render::FontRegistry>> =
        std::sync::OnceLock::new();
    let lock = SHARED_FONTS.get_or_init(|| std::sync::Mutex::new(rona_render::FontRegistry::new()));
    let mut guard = lock.lock().unwrap_or_else(|e| e.into_inner());
    f(&mut guard)
}
