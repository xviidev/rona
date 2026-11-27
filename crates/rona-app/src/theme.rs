use egui::{Color32, CornerRadius, Margin, Stroke, Style, Visuals};

// ============================================================================
// TEMA & TOKEN WARNA RESMI RONA (RHEA / SHADCN DARK THEME)
// ============================================================================

pub const BG: Color32 = Color32::from_rgb(0x11, 0x11, 0x14);
pub const SIDEBAR: Color32 = Color32::from_rgb(0x14, 0x14, 0x17);
pub const CARD: Color32 = Color32::from_rgb(0x18, 0x18, 0x1c);
pub const CARD_HOVER: Color32 = Color32::from_rgb(0x1e, 0x1e, 0x24);
pub const INPUT: Color32 = Color32::from_rgb(0x16, 0x16, 0x1a);
pub const POPOVER: Color32 = Color32::from_rgb(0x1c, 0x1c, 0x22);
pub const CANVAS: Color32 = Color32::from_rgb(0x0c, 0x0c, 0x0f);

pub const BORDER: Color32 = Color32::from_rgb(0x20, 0x20, 0x26);
pub const BORDER_SUBTLE: Color32 = Color32::from_rgb(0x1c, 0x1c, 0x22);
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

    visuals.widgets.inactive.bg_fill = Color32::from_rgb(0x2a, 0x2a, 0x34);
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

    ctx.set_style(style);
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

/// Daftarkan font sistem untuk pratinjau teks di Reel agar pilihan `font_family` dan `bold`
/// langsung terlihat di canvas monitor (bukan hanya saat export).
pub fn register_text_fonts(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    let prop_fallbacks = fonts
        .families
        .get(&egui::FontFamily::Proportional)
        .cloned()
        .unwrap_or_default();
    let mono_fallbacks = fonts
        .families
        .get(&egui::FontFamily::Monospace)
        .cloned()
        .unwrap_or_else(|| prop_fallbacks.clone());

    let specs: &[(&str, &str, Option<&str>, bool)] = &[
        ("Segoe UI", "segoeui.ttf", Some("segoeuib.ttf"), false),
        ("Arial", "arial.ttf", Some("arialbd.ttf"), false),
        ("Impact", "impact.ttf", None, false),
        ("Georgia", "georgia.ttf", Some("georgiab.ttf"), false),
        ("Trebuchet MS", "trebuc.ttf", Some("trebucbd.ttf"), false),
        ("Consolas", "consola.ttf", Some("consolab.ttf"), true),
    ];

    let font_dirs = [
        std::path::Path::new(r"C:\Windows\Fonts"),
        std::path::Path::new("/usr/share/fonts"),
    ];

    let load_font = |file: &str| -> Option<std::sync::Arc<egui::FontData>> {
        for dir in &font_dirs {
            let p = dir.join(file);
            if let Ok(bytes) = std::fs::read(&p) {
                return Some(std::sync::Arc::new(egui::FontData::from_owned(bytes)));
            }
        }
        None
    };

    for &(name, reg_file, bold_file, is_mono) in specs {
        let base_fb = if is_mono {
            &mono_fallbacks
        } else {
            &prop_fallbacks
        };

        let mut reg_list = Vec::new();
        if let Some(data) = load_font(reg_file) {
            let key = format!("rona_{name}_regular");
            fonts.font_data.insert(key.clone(), data);
            reg_list.push(key);
        }
        reg_list.extend(base_fb.iter().cloned());
        fonts
            .families
            .insert(egui::FontFamily::Name(name.into()), reg_list.clone());

        let mut bold_list = Vec::new();
        if let Some(bf) = bold_file {
            if let Some(data) = load_font(bf) {
                let key = format!("rona_{name}_bold");
                fonts.font_data.insert(key.clone(), data);
                bold_list.push(key);
            }
        }
        bold_list.extend(reg_list);
        fonts.families.insert(
            egui::FontFamily::Name(format!("{name}:bold").into()),
            bold_list,
        );
    }

    ctx.set_fonts(fonts);
}

/// Mengembalikan `FontFamily` egui yang sesuai dengan nama font & ketebalan klip teks.
pub fn resolve_text_font_family(font_family: &str, bold: bool) -> egui::FontFamily {
    let known = matches!(
        font_family,
        "Segoe UI" | "Arial" | "Impact" | "Georgia" | "Trebuchet MS" | "Consolas"
    );
    if !known {
        return egui::FontFamily::Proportional;
    }
    if bold {
        egui::FontFamily::Name(format!("{font_family}:bold").into())
    } else {
        egui::FontFamily::Name(font_family.to_string().into())
    }
}
