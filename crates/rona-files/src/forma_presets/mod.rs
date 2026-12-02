use std::collections::HashMap;

use rona_core::{
    new_rect_layer, new_text_layer, CanvasBackground, CanvasSpec, Rona, RonaBody, RonaKind,
    RonaManifest, RonaPackage, RonaTarget,
};

/// Kategori resmi template desain bawaan Forma.
pub const FORMA_TEMPLATE_CATEGORIES: &[&str] = &[
    "Konten",
    "Produk",
    "Story & Cover",
    "Presentasi",
];

fn build_forma_template_package(
    name: &str,
    category: &str,
    width: u32,
    height: u32,
    background: &str,
    accent: &str,
) -> RonaPackage {
    let light_bg = background.eq_ignore_ascii_case("#f5f0e8")
        || background.eq_ignore_ascii_case("#f8fafc");
    let text_col = if light_bg { "#1c1917" } else { "#ffffff" };
    let sub_col = if light_bg { "#57534e" } else { "#d4d4d8" };

    let mut root = Rona::new(RonaKind::Template, name, RonaBody::Empty).with_canvas(CanvasSpec {
        width,
        height,
        fps: 30,
        background: Some(CanvasBackground::solid(background)),
    });

    let min_side = width.min(height) as f32;
    let badge_w = (width as f32 * 0.28).clamp(220.0, 340.0);
    let badge_h = (min_side * 0.052).clamp(44.0, 60.0);
    let mut badge = new_rect_layer("Badge Aksen", badge_w, badge_h, accent, badge_h * 0.5);
    badge.placement.y = -(height as f32 * 0.34);
    root.children.push(badge);

    let mut tag = new_text_layer(
        "Kategori",
        category.to_uppercase(),
        (min_side * 0.024).clamp(20.0, 28.0),
        "#18181b",
        700,
    );
    tag.placement.y = -(height as f32 * 0.34);
    root.children.push(tag);

    let mut title = new_text_layer(
        "Judul Template",
        name.to_uppercase(),
        (min_side * 0.078).clamp(56.0, 92.0),
        text_col,
        800,
    );
    title.placement.y = -(height as f32 * 0.14);
    root.children.push(title);

    let mut card = new_rect_layer(
        "Kartu Konten",
        width as f32 * 0.76,
        height as f32 * 0.36,
        accent,
        32.0,
    );
    card.placement.y = height as f32 * 0.12;
    card.style.opacity = 0.22;
    root.children.push(card);

    let mut sub = new_text_layer(
        "Subjudul",
        "Sesuaikan teks, warna, & foto katalog di sini",
        (min_side * 0.031).clamp(24.0, 36.0),
        sub_col,
        500,
    );
    sub.placement.y = height as f32 * 0.36;
    root.children.push(sub);

    let mut manifest = RonaManifest::from_root(&root);
    manifest.category = category.to_string();
    manifest.description = format!("{width}×{height} • {category}");
    manifest.targets = vec![RonaTarget::Forma];

    RonaPackage {
        manifest,
        root,
        assets: HashMap::new(),
        thumbnail_png: None,
    }
}

/// Kumpulan template desain Forma bawaan ber-kategori sebagai paket `.rona` (`RonaPackage`).
pub fn builtin_forma_templates() -> Vec<RonaPackage> {
    vec![
        // Konten
        build_forma_template_package("Editorial Look", "Konten", 1080, 1350, "#161616", "#f5b33d"),
        build_forma_template_package("Ranked List", "Konten", 1080, 1350, "#132b24", "#b8d9a0"),
        build_forma_template_package("Quote Card", "Konten", 1080, 1080, "#1e1b2e", "#c084fc"),
        // Produk
        build_forma_template_package("Product Cover", "Produk", 1080, 1080, "#181b3a", "#a5b4fc"),
        build_forma_template_package("Promo & CTA", "Produk", 1080, 1080, "#2f1727", "#f4a6c8"),
        build_forma_template_package("Minimalis Kertas", "Produk", 1080, 1080, "#f5f0e8", "#9d6747"),
        // Story & Cover
        build_forma_template_package(
            "TikTok / Reel Cover",
            "Story & Cover",
            1080,
            1920,
            "#102a36",
            "#7dd3fc",
        ),
        build_forma_template_package(
            "Event Poster",
            "Story & Cover",
            1080,
            1350,
            "#1c1917",
            "#fb923c",
        ),
        // Presentasi
        build_forma_template_package(
            "Slide Judul",
            "Presentasi",
            1920,
            1080,
            "#0f172a",
            "#38bdf8",
        ),
        build_forma_template_package(
            "Thumbnail YouTube",
            "Presentasi",
            1280,
            720,
            "#1f1229",
            "#f43f5e",
        ),
    ]
}
