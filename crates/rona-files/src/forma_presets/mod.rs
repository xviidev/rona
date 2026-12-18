use std::collections::HashMap;

use rona_core::{
    Bindable, CanvasBackground, CanvasSpec, FontSpec, GradientStop, InputDef, InputKind, MediaFit,
    Paint, RepeatSpec, RichTextFeatures, Rona, RonaBody, RonaKind, RonaManifest, RonaPackage,
    RonaPlacement, RonaTarget, RonaTiming, StrokeSpec, TextAlign, TextDoc, TextOverflow, TextSpan,
    VerticalAlign,
};

const W: f32 = 1080.0;
const H: f32 = 1350.0;

/// Kategori resmi template desain bawaan Forma (diselaraskan dengan Evetry Lab Forma).
pub const FORMA_TEMPLATE_CATEGORIES: &[&str] = &["Konten", "Produk", "Koleksi"];

fn pos_at(x: f32, y: f32, w: f32, h: f32) -> RonaPlacement {
    RonaPlacement {
        x: (x + w * 0.5) - W * 0.5,
        y: (y + h * 0.5) - H * 0.5,
        width: Some(w),
        height: Some(h),
        ..Default::default()
    }
}

fn rect_at(
    name: &str,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    fill_hex: &str,
    corner_radius: f32,
) -> Rona {
    Rona::new(
        RonaKind::Layer,
        name,
        RonaBody::Rect {
            width: w,
            height: h,
            corner_radius: [corner_radius; 4],
            fill: Some(Bindable::Static(Paint::Solid(fill_hex.to_string()))),
            stroke: None,
        },
    )
    .with_placement(pos_at(x, y, w, h))
}

fn stroke_rect_at(name: &str, x: f32, y: f32, w: f32, h: f32, stroke_hex: &str, width: f32) -> Rona {
    Rona::new(
        RonaKind::Layer,
        name,
        RonaBody::Rect {
            width: w,
            height: h,
            corner_radius: [0.0; 4],
            fill: None,
            stroke: Some(StrokeSpec {
                paint: Paint::Solid(stroke_hex.to_string()),
                width,
                ..Default::default()
            }),
        },
    )
    .with_placement(pos_at(x, y, w, h))
}

fn gradient_rect_at(
    name: &str,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    stops: Vec<(f32, &str)>,
) -> Rona {
    Rona::new(
        RonaKind::Layer,
        name,
        RonaBody::Rect {
            width: w,
            height: h,
            corner_radius: [0.0; 4],
            fill: Some(Bindable::Static(Paint::LinearGradient {
                start: [0.0, 0.0],
                end: [0.0, 1.0],
                stops: stops
                    .into_iter()
                    .map(|(offset, color)| GradientStop {
                        offset,
                        color: color.to_string(),
                    })
                    .collect(),
            })),
            stroke: None,
        },
    )
    .with_placement(pos_at(x, y, w, h))
}

#[allow(clippy::too_many_arguments)]
fn text_at(
    name: &str,
    spans: Vec<TextSpan>,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    font_family: &str,
    font_size: f32,
    font_weight: u16,
    fill_hex: &str,
    align: TextAlign,
    line_height: f32,
) -> Rona {
    let doc = TextDoc {
        spans,
        font_family: font_family.to_string(),
        font_size,
        font_weight,
        italic: false,
        fill: Paint::Solid(fill_hex.to_string()),
        stroke: None,
        align,
        vertical_align: VerticalAlign::Middle,
        line_height,
        letter_spacing: 0.0,
        overflow: TextOverflow::Wrap,
            text_transform: rona_core::TextTransform::None,
        background: None,
    };
    Rona::new(RonaKind::Text, name, RonaBody::Text(doc)).with_placement(pos_at(x, y, w, h))
}

fn with_text_fit(mut node: Rona, box_height: Option<f32>, overflow: TextOverflow) -> Rona {
    node.placement.height = box_height;
    if let RonaBody::Text(ref mut doc) = node.body {
        doc.overflow = overflow;
    }
    node
}

fn with_valign(mut node: Rona, valign: VerticalAlign) -> Rona {
    if let RonaBody::Text(ref mut doc) = node.body {
        doc.vertical_align = valign;
    }
    node
}

fn bound_rect_at(name: &str, x: f32, y: f32, w: f32, h: f32, input_key: &str, fallback_hex: &str) -> Rona {
    Rona::new(
        RonaKind::Layer,
        name,
        RonaBody::Rect {
            width: w,
            height: h,
            corner_radius: [0.0; 4],
            fill: Some(Bindable::input(input_key, Paint::Solid(fallback_hex.to_string()))),
            stroke: None,
        },
    )
    .with_placement(pos_at(x, y, w, h))
}

fn with_skew_x(mut node: Rona, skew_x_deg: f32) -> Rona {
    node.placement.skew_x = skew_x_deg;
    node
}

fn span(text: &str, color_hex: Option<&str>, weight: Option<u16>) -> TextSpan {
    TextSpan {
        text: Bindable::Static(text.to_string()),
        fill: color_hex.map(|c| Bindable::Static(Paint::Solid(c.to_string()))),
        font_weight: weight,
        ..Default::default()
    }
}

#[allow(clippy::too_many_arguments)]
fn logo_component_at(
    name: &str,
    pkg: &RonaPackage,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    fill_hex: &str,
) -> Rona {
    let cw = pkg.manifest.canvas.width.max(1) as f32;
    let ch = pkg.manifest.canvas.height.max(1) as f32;
    let ratio_scale = pkg.root.placement.resolve_scale_in(cw, W);
    let (rx_off, ry_off) = pkg.root.placement.resolve_offset_in(W, H);
    let target_cx = (x + w * 0.5) - W * 0.5;
    let target_cy = (y + h * 0.5) - H * 0.5;
    let placement = RonaPlacement {
        x: target_cx - rx_off,
        y: target_cy - ry_off,
        scale_x: w / (cw * ratio_scale).max(1.0),
        scale_y: h / (ch * ratio_scale).max(1.0),
        ..Default::default()
    };
    let mut input_overrides = HashMap::new();
    input_overrides.insert(
        "color".to_string(),
        serde_json::Value::String(fill_hex.to_string()),
    );
    Rona::new(
        RonaKind::Element,
        name,
        RonaBody::ComponentRef {
            target_id: pkg.manifest.id,
            package_rel_path: None,
            input_overrides,
        },
    )
    .with_timing(RonaTiming {
        // Offset ke fase full-logo hold (1.5s dari periode 3.35s) agar statis penuh pada t = 0.0 di Forma.
        start: -1.5,
        duration: Some(3.35),
        ..Default::default()
    })
    .with_placement(placement)
}

fn evetry_logo_at(x: f32, y: f32, w: f32, h: f32, fill_hex: &str) -> Rona {
    let pkg = crate::elements::evetry_logo::build();
    logo_component_at("Logo Evetry", &pkg, x, y, w, h, fill_hex)
}

fn caseflip_logo_at(x: f32, y: f32, w: f32, h: f32, fill_hex: &str) -> Rona {
    let pkg = crate::elements::caseflip_logo::build();
    logo_component_at("Logo Caseflip", &pkg, x, y, w, h, fill_hex)
}

fn image_slot_at(name: &str, input_key: &str, x: f32, y: f32, w: f32, h: f32) -> Rona {
    Rona::new(
        RonaKind::Layer,
        name,
        RonaBody::Image {
            asset_id: None,
            src: Bindable::input(input_key, String::new()),
            width: w,
            height: h,
            fit: MediaFit::Cover,
            focal_point: [0.5, 0.5],
            corner_radius: [0.0; 4],
        },
    )
    .with_placement(pos_at(x, y, w, h))
}

fn input_color(key: &str, label: &str, group: &str, default_hex: &str) -> InputDef {
    InputDef {
        key: key.to_string(),
        label: label.to_string(),
        kind: InputKind::Color,
        group: Some(group.to_string()),
        default_value: serde_json::Value::String(default_hex.to_string()),
        description: None,
    }
}

fn photo_slot(name: &str, x: f32, y: f32, w: f32, h: f32, fill_hex: &str, border_hex: Option<&str>) -> Vec<Rona> {
    let mut out = vec![
        rect_at(&format!("Latar {name}"), x, y, w, h, fill_hex, 0.0),
        image_slot_at(name, "photo", x, y, w, h),
    ];
    if let Some(b) = border_hex {
        out.push(stroke_rect_at(&format!("Bingkai {name}"), x, y, w, h, b, 1.0));
    }
    out
}

fn input_asset(key: &str, label: &str, group: &str) -> InputDef {
    InputDef {
        key: key.to_string(),
        label: label.to_string(),
        kind: InputKind::Asset { kinds: vec!["image".to_string()] },
        group: Some(group.to_string()),
        default_value: serde_json::Value::String(String::new()),
        description: None,
    }
}

fn input_text(key: &str, label: &str, group: &str, default_val: &str, multiline: bool) -> InputDef {
    InputDef {
        key: key.to_string(),
        label: label.to_string(),
        kind: if multiline {
            InputKind::RichText {
                features: RichTextFeatures::default(),
            }
        } else {
            InputKind::Text
        },
        group: Some(group.to_string()),
        default_value: serde_json::Value::String(default_val.to_string()),
        description: None,
    }
}

fn font(family: &str, weight: u16) -> FontSpec {
    FontSpec {
        family: family.to_string(),
        weight,
        italic: false,
        rel_path: String::new(),
    }
}

fn finish_template(
    name: &str,
    category: &str,
    description: &str,
    bg_hex: &str,
    layers: Vec<Rona>,
    inputs: Vec<InputDef>,
    fonts: Vec<FontSpec>,
) -> RonaPackage {
    let mut root = Rona::new(RonaKind::Template, name, RonaBody::Empty)
        .with_canvas(CanvasSpec {
            width: W as u32,
            height: H as u32,
            fps: 30,
            background: Some(CanvasBackground::solid(bg_hex)),
        })
        .with_inputs(inputs);
    root.fonts = fonts;
    root.children = layers;

    let mut manifest = RonaManifest::from_root(&root);
    manifest.category = category.to_string();
    manifest.description = description.to_string();
    manifest.targets = vec![RonaTarget::from_static("forma")];

    RonaPackage {
        manifest,
        root,
        assets: HashMap::new(),
        thumbnail_png: None,
    }
}

/// 1. Editorial Bebas (`../lab/packages/forma/src/templates/editorial`)
fn tpl_editorial_bebas() -> RonaPackage {
    let mut layers = Vec::new();
    layers.extend(photo_slot("Area Gambar", 64.0, 330.0, 952.0, 760.0, "#e7e5e4", Some("#d6d3d1")));
    layers.push(text_at(
        "Judul",
        vec![span("{{title}}", None, None)],
        64.0,
        80.0,
        952.0,
        220.0,
        "Figtree",
        64.0,
        600,
        "#292524",
        TextAlign::Left,
        1.12,
    ));
    layers.push(text_at(
        "Teks",
        vec![span("{{caption}}", None, None)],
        64.0,
        1140.0,
        952.0,
        150.0,
        "Figtree",
        28.0,
        400,
        "#292524",
        TextAlign::Left,
        1.4,
    ));

    finish_template(
        "Editorial Bebas",
        "Konten",
        "Judul, gambar, dan teks bebas untuk sampul atau cerita.",
        "#fafaf9",
        layers,
        vec![
            input_text("title", "Judul", "Konten Halaman", "Catatan Editorial", true),
            input_text(
                "caption",
                "Teks",
                "Konten Halaman",
                "Judul, gambar, dan teks bebas untuk sampul atau cerita.",
                true,
            ),
            input_asset("photo", "Gambar", "Media"),
        ],
        vec![font("Figtree", 400), font("Figtree", 600)],
    )
}

/// 2. CTA · Penutup (`../lab/packages/forma/src/templates/fly-cta`)
fn tpl_fly_cta() -> RonaPackage {
    let layers = vec![
        stroke_rect_at("Bingkai Luar", 60.0, 60.0, 960.0, 1230.0, "#2f2f35", 1.0),
        rect_at("Garis Header", 100.0, 148.0, 880.0, 1.0, "#2f2f35", 0.0),
        evetry_logo_at(100.0, 100.0, 128.0, 28.0, "#ffffff"),
        with_valign(
            with_text_fit(
                text_at(
                    "Judul Utama",
                    vec![span("{{title}}", None, None)],
                    100.0,
                    450.0,
                    880.0,
                    300.0,
                    "Bricolage Grotesque",
                    90.0,
                    700,
                    "#ffffff",
                    TextAlign::Left,
                    1.05,
                ),
                Some(300.0),
                TextOverflow::ShrinkToFit,
            ),
            VerticalAlign::Bottom,
        ),
        text_at(
            "Teks Penjelas",
            vec![span("{{body}}", None, None)],
            100.0,
            800.0,
            780.0,
            210.0,
            "Outfit",
            36.0,
            400,
            "#a1a1aa",
            TextAlign::Left,
            1.25,
        ),
        rect_at("Garis Aksen", 100.0, 1070.0, 80.0, 2.0, "#f5b33d", 0.0),
        text_at(
            "Label Aksi",
            vec![span("{{action}}", None, None)],
            100.0,
            1100.0,
            880.0,
            70.0,
            "Outfit",
            28.0,
            700,
            "#f5b33d",
            TextAlign::Left,
            1.2,
        ),
    ];

    finish_template(
        "CTA · Penutup",
        "Konten",
        "Ajakan singkat dengan judul, teks, dan label aksi.",
        "#161616",
        layers,
        vec![
            input_text(
                "title",
                "Judul",
                "Konten",
                "[color=#f5b33d]Simpan[/color] Dulu",
                true,
            ),
            input_text(
                "body",
                "Teks",
                "Konten",
                "Simpan agar mudah ditemukan saat dibutuhkan.",
                true,
            ),
            input_text("action", "Label aksi", "Konten", "SIMPAN POSTINGAN", false),
            input_color("background", "Warna latar", "Warna", "#161616"),
            input_color("accent", "Warna sorotan", "Warna", "#f5b33d"),
        ],
        vec![
            font("Bricolage Grotesque", 700),
            font("Outfit", 400),
            font("Outfit", 700),
        ],
    )
}

/// 3. List · Satu Item (`../lab/packages/forma/src/templates/ranked-list`)
fn tpl_ranked_list() -> RonaPackage {
    let mut layers = Vec::new();
    layers.extend(photo_slot("Area Foto Item", 100.0, 184.0, 880.0, 495.0, "#242428", None));
    layers.push(gradient_rect_at(
        "Gradasi Foto",
        100.0,
        479.0,
        880.0,
        200.0,
        vec![(0.0, "#00000000"), (1.0, "#00000099")],
    ));
    layers.push(rect_at("Aksen Foto", 100.0, 184.0, 80.0, 2.0, "#f5b33d", 0.0));
    layers.push(stroke_rect_at("Bingkai Luar", 60.0, 60.0, 960.0, 1230.0, "#2f2f35", 1.0));
    layers.push(rect_at("Garis Header", 100.0, 148.0, 880.0, 1.0, "#2f2f35", 0.0));
    layers.push(evetry_logo_at(100.0, 100.0, 128.0, 28.0, "#ffffff"));
    layers.push(text_at(
        "Penghitung Item",
        vec![span("{{item_number}} / {{item_total}}", None, None)],
        760.0,
        100.0,
        220.0,
        32.0,
        "Space Grotesk",
        26.0,
        700,
        "#f5b33d",
        TextAlign::Right,
        1.1,
    ));
    layers.push(text_at(
        "Nomor Besar",
        vec![span("{{item_number}}", None, None)],
        770.0,
        524.0,
        194.0,
        155.0,
        "Space Grotesk",
        150.0,
        700,
        "#ffffff",
        TextAlign::Right,
        1.0,
    ));
    layers.push(rect_at("Badge Label", 100.0, 714.0, 360.0, 40.0, "#f5b33d", 0.0));
    layers.push(text_at(
        "Label Item",
        vec![span("{{item_label}} {{item_number}}", None, None)],
        114.0,
        722.0,
        332.0,
        24.0,
        "Space Grotesk",
        18.0,
        700,
        "#161616",
        TextAlign::Left,
        1.1,
    ));
    layers.push(with_text_fit(
        text_at(
            "Judul Item",
            vec![span("{{title}}", None, None)],
            100.0,
            780.0,
            880.0,
            150.0,
            "Bricolage Grotesque",
            60.0,
            700,
            "#ffffff",
            TextAlign::Left,
            1.1,
        ),
        Some(150.0),
        TextOverflow::ShrinkToFit,
    ));
    layers.push(rect_at("Garis Pemisah", 100.0, 952.0, 60.0, 2.0, "#f5b33d", 0.0));
    layers.push(with_text_fit(
        text_at(
            "Penjelasan",
            vec![span("{{body}}", None, None)],
            100.0,
            980.0,
            880.0,
            230.0,
            "Outfit",
            32.0,
            400,
            "#ffffff",
            TextAlign::Left,
            1.2,
        ),
        Some(230.0),
        TextOverflow::Ellipsis,
    ));

    finish_template(
        "List · Satu Item",
        "Konten",
        "Satu item per halaman dengan nomor urut, foto, judul, dan penjelasan.",
        "#161616",
        layers,
        vec![
            input_text("item_number", "Nomor item", "Item", "01", false),
            input_text("item_total", "Total item", "Item", "05", false),
            input_text("item_label", "Label item", "Item", "PILIHAN", false),
            input_text(
                "title",
                "Judul item",
                "Item",
                "Pilih Bahan yang [color=#f5b33d]Nyaman[/color]",
                true,
            ),
            input_asset("photo", "Foto item", "Media"),
            input_text(
                "body",
                "Penjelasan",
                "Item",
                "Katun combed terasa ringan di kulit dan tetap rapi sepanjang hari.",
                true,
            ),
        ],
        vec![
            font("Bricolage Grotesque", 700),
            font("Outfit", 400),
            font("Space Grotesk", 700),
        ],
    )
}

/// 4. Sampul TikTok (`../lab/packages/forma/src/templates/tiktok-cover`)
fn tpl_tiktok_cover() -> RonaPackage {
    let layers = vec![
        rect_at("Latar Foto Penuh", 0.0, 0.0, W, H, "#1e2024", 0.0),
        image_slot_at("Foto Utama", "photo", 0.0, 0.0, W, H),
        gradient_rect_at(
            "Gradasi Bawah",
            0.0,
            0.0,
            W,
            H,
            vec![
                (0.0, "#00000000"),
                (0.6, "#00000080"),
                (1.0, "#000000e6"),
            ],
        ),
        gradient_rect_at(
            "Gradasi Header",
            0.0,
            0.0,
            W,
            280.0,
            vec![(0.0, "#00000059"), (1.0, "#00000000")],
        ),
        stroke_rect_at("Bingkai Luar", 60.0, 60.0, 960.0, 1230.0, "#ffffff59", 1.0),
        rect_at("Garis Header", 100.0, 148.0, 880.0, 1.0, "#ffffff40", 0.0),
        evetry_logo_at(100.0, 100.0, 128.0, 28.0, "#ffffff"),
        with_valign(
            with_text_fit(
                text_at(
                    "Judul Utama",
                    vec![span("{{title}}", None, None)],
                    100.0,
                    908.0,
                    880.0,
                    276.0,
                    "Bricolage Grotesque",
                    90.0,
                    700,
                    "#ffffff",
                    TextAlign::Left,
                    1.0,
                ),
                Some(276.0),
                TextOverflow::Ellipsis,
            ),
            VerticalAlign::Bottom,
        ),
        bound_rect_at("Garis Aksen", 100.0, 1200.0, 80.0, 2.0, "accent", "#f5b33d"),
        with_text_fit(
            text_at(
                "Subjudul",
                vec![span("{{subtitle}}", None, None)],
                100.0,
                1210.0,
                880.0,
                70.0,
                "Outfit",
                32.0,
                400,
                "#ffffffd9",
                TextAlign::Left,
                1.1,
            ),
            Some(70.0),
            TextOverflow::Ellipsis,
        ),
    ];

    finish_template(
        "Sampul TikTok",
        "Konten",
        "Foto penuh, bingkai tipis, logo Evetry, dan judul dengan gaya Full Banner.",
        "#161616",
        layers,
        vec![
            input_text(
                "title",
                "Judul",
                "Konten",
                "3 Cara [color=#f5b33d]Padukan[/color]\nOutfit Harian",
                true,
            ),
            input_asset("photo", "Foto Utama", "Media"),
            input_text(
                "subtitle",
                "Subjudul",
                "Konten",
                "Inspirasi gaya harian yang ringkas",
                true,
            ),
            input_color("background", "Warna latar", "Warna", "#161616"),
            input_color("accent", "Warna sorotan", "Warna", "#f5b33d"),
        ],
        vec![font("Bricolage Grotesque", 700), font("Outfit", 400)],
    )
}

/// 5. Cover Produk (`../lab/packages/forma/src/templates/product-cover`)
fn tpl_product_cover() -> RonaPackage {
    let layers = vec![
        rect_at("Latar Foto Penuh", 0.0, 0.0, W, H, "#1e2024", 0.0),
        image_slot_at("Foto Utama", "photo", 0.0, 0.0, W, H),
        gradient_rect_at(
            "Gradasi Bawah",
            0.0,
            0.0,
            W,
            H,
            vec![
                (0.0, "#00000000"),
                (0.6, "#00000080"),
                (1.0, "#000000e6"),
            ],
        ),
        gradient_rect_at(
            "Gradasi Header",
            0.0,
            0.0,
            W,
            280.0,
            vec![(0.0, "#00000059"), (1.0, "#00000000")],
        ),
        stroke_rect_at("Bingkai Luar", 60.0, 60.0, 960.0, 1230.0, "#ffffff59", 1.0),
        rect_at("Garis Header", 100.0, 148.0, 880.0, 1.0, "#ffffff40", 0.0),
        evetry_logo_at(100.0, 100.0, 128.0, 28.0, "#ffffff"),
        with_text_fit(
            text_at(
                "Label Atas",
                vec![span("{{label}}", None, None)],
                690.0,
                105.0,
                290.0,
                28.0,
                "Outfit",
                22.0,
                400,
                "#ffffffd9",
                TextAlign::Right,
                1.1,
            ),
            None,
            TextOverflow::Ellipsis,
        ),
        with_text_fit(
            text_at(
                "Kode Produk",
                vec![span("{{code}}", None, None)],
                690.0,
                170.0,
                290.0,
                28.0,
                "Outfit",
                22.0,
                400,
                "#ffffffd9",
                TextAlign::Right,
                1.1,
            ),
            None,
            TextOverflow::Ellipsis,
        ),
        with_valign(
            with_text_fit(
                text_at(
                    "Teks Hook",
                    vec![span("{{title}}", None, None)],
                    100.0,
                    756.0,
                    880.0,
                    428.0,
                    "Bricolage Grotesque",
                    82.0,
                    700,
                    "#ffffff",
                    TextAlign::Left,
                    1.08,
                ),
                Some(428.0),
                TextOverflow::ShrinkToFit,
            ),
            VerticalAlign::Bottom,
        ),
        bound_rect_at("Garis Aksen", 100.0, 1200.0, 80.0, 2.0, "accent", "#f5b33d"),
        with_text_fit(
            text_at(
                "Keterangan Produk",
                vec![span("{{subtitle}}", None, None)],
                100.0,
                1210.0,
                880.0,
                70.0,
                "Outfit",
                32.0,
                400,
                "#ffffffd9",
                TextAlign::Left,
                1.1,
            ),
            Some(70.0),
            TextOverflow::Ellipsis,
        ),
    ];

    finish_template(
        "Cover Produk",
        "Produk",
        "Foto penuh dengan teks hook, bingkai tipis, dan logo Evetry.",
        "#161616",
        layers,
        vec![
            input_text(
                "title",
                "Teks Hook",
                "Konten",
                "Nyari celana formal tapi nggak pengen kelihatan [color=#f5b33d]kaku?[/color]",
                true,
            ),
            input_asset("photo", "Foto Utama", "Media"),
            input_text(
                "subtitle",
                "Keterangan Produk",
                "Konten",
                "Cek detail bahan dan potongannya",
                true,
            ),
            input_text("label", "Label Atas", "Data Template", "", false),
            input_text("code", "Kode Produk", "Data Template", "", false),
            input_color("background", "Warna latar", "Warna", "#161616"),
            input_color("accent", "Warna sorotan", "Warna", "#f5b33d"),
        ],
        vec![font("Bricolage Grotesque", 700), font("Outfit", 400)],
    )
}

/// 6. Produk · Editorial Ringkas (`../lab/packages/forma/src/templates/product-minimal`)
fn tpl_product_minimal() -> RonaPackage {
    let mut layers = vec![evetry_logo_at(476.0, 64.0, 128.0, 28.0, "#292929")];
    layers.extend(photo_slot(
        "Foto Produk",
        200.0,
        136.0,
        680.0,
        850.0,
        "#e7e5e0",
        Some("#d6d3cd"),
    ));
    layers.push(text_at(
        "Judul Produk",
        vec![span("{{title}}", None, None)],
        120.0,
        1036.0,
        840.0,
        140.0,
        "Figtree",
        46.0,
        700,
        "#292929",
        TextAlign::Center,
        1.15,
    ));
    layers.push(text_at(
        "Metadata Produk",
        vec![span("{{meta}}", None, None)],
        120.0,
        1192.0,
        840.0,
        24.0,
        "Space Grotesk",
        16.0,
        500,
        "#78716c",
        TextAlign::Center,
        1.1,
    ));
    layers.push(text_at(
        "Harga Produk",
        vec![span("{{price}}", None, None)],
        120.0,
        1224.0,
        840.0,
        28.0,
        "Space Grotesk",
        20.0,
        600,
        "#292929",
        TextAlign::Center,
        1.1,
    ));

    finish_template(
        "Produk · Editorial Ringkas",
        "Produk",
        "Foto produk besar dengan detail ringkas dan palet hangat Evetry.",
        "#f3f3f1",
        layers,
        vec![
            input_text("title", "Judul", "Konten Halaman", "Kemeja Linen Relaxed", true),
            input_asset("photo", "Foto Halaman", "Media"),
            input_text("meta", "Brand & Kategori", "Data Template", "EVETRY · ATASAN", false),
            input_text("price", "Harga", "Data Template", "Rp 249.000", false),
        ],
        vec![
            font("Figtree", 700),
            font("Space Grotesk", 500),
            font("Space Grotesk", 600),
        ],
    )
}

/// 7. Template Dasar · Halaman Produk (`../lab/packages/forma/src/templates/starter-product-page`)
fn tpl_starter_product_page() -> RonaPackage {
    let mut layers = vec![
        stroke_rect_at("Bingkai Editorial", 56.0, 56.0, 968.0, 1238.0, "#d6cfc2", 1.0),
        rect_at("Garis Header", 56.0, 164.0, 968.0, 1.0, "#d6cfc2", 0.0),
        rect_at("Garis Bawah Foto", 56.0, 994.0, 968.0, 1.0, "#d6cfc2", 0.0),
        rect_at("Pembatas Kolom Kanan", 720.0, 164.0, 1.0, 830.0, "#d6cfc2", 0.0),
        rect_at("Pembatas Detail Kanan", 720.0, 430.0, 304.0, 1.0, "#d6cfc2", 0.0),
    ];
    layers.extend(photo_slot("Foto Produk", 56.0, 164.0, 664.0, 830.0, "#ebe4d8", None));
    layers.extend([
        evetry_logo_at(88.0, 96.0, 128.0, 28.0, "#1c1917"),
        text_at(
            "Penghitung Halaman",
            vec![span("{{counter}}", None, None)],
            752.0,
            100.0,
            240.0,
            28.0,
            "Space Grotesk",
            18.0,
            700,
            "#1c1917",
            TextAlign::Left,
            1.1,
        ),
        text_at(
            "Label Harga",
            vec![span("HARGA", None, None)],
            752.0,
            198.0,
            240.0,
            20.0,
            "Space Grotesk",
            13.0,
            600,
            "#78716c",
            TextAlign::Left,
            1.1,
        ),
        text_at(
            "Harga Produk",
            vec![span("{{price}}", None, None)],
            752.0,
            232.0,
            240.0,
            58.0,
            "Space Grotesk",
            24.0,
            600,
            "#1c1917",
            TextAlign::Left,
            1.15,
        ),
        text_at(
            "Label Rating",
            vec![span("RATING", None, None)],
            752.0,
            302.0,
            240.0,
            20.0,
            "Space Grotesk",
            12.0,
            600,
            "#78716c",
            TextAlign::Left,
            1.1,
        ),
        text_at(
            "Nilai Rating",
            vec![span("{{rating}}", None, None)],
            752.0,
            334.0,
            240.0,
            32.0,
            "Space Grotesk",
            20.0,
            600,
            "#9d6747",
            TextAlign::Left,
            1.1,
        ),
        text_at(
            "Label Kategori",
            vec![span("KATEGORI", None, None)],
            752.0,
            464.0,
            240.0,
            20.0,
            "Space Grotesk",
            13.0,
            600,
            "#78716c",
            TextAlign::Left,
            1.1,
        ),
        text_at(
            "Nama Kategori",
            vec![span("{{category}}", None, None)],
            752.0,
            498.0,
            240.0,
            60.0,
            "Space Grotesk",
            18.0,
            600,
            "#1c1917",
            TextAlign::Left,
            1.2,
        ),
        text_at(
            "Judul Produk",
            vec![span("{{title}}", None, None)],
            88.0,
            1038.0,
            904.0,
            215.0,
            "Figtree",
            52.0,
            700,
            "#1c1917",
            TextAlign::Left,
            1.12,
        ),
    ]);

    finish_template(
        "Template Dasar · Halaman Produk",
        "Produk",
        "Halaman produk dengan foto besar dan panel detail.",
        "#f5f0e8",
        layers,
        vec![
            input_asset("photo", "Foto halaman", "Media"),
            input_text("counter", "Nomor halaman", "Data Template", "01 / 04", false),
            input_text("price", "Harga", "Data Template", "Rp 189.000", false),
            input_text("rating", "Rating", "Data Template", "4.9 ★", false),
            input_text("category", "Kategori", "Data Template", "OUTERWEAR", false),
            input_text("title", "Judul produk", "Konten Halaman", "Jaket Kanvas Harian", true),
        ],
        vec![
            font("Figtree", 700),
            font("Space Grotesk", 600),
            font("Space Grotesk", 700),
        ],
    )
}

/// 8. Sampul Caseflip (`../lab/packages/forma/src/templates/studio-caseflip-cover`)
fn tpl_caseflip_cover() -> RonaPackage {
    let layers = vec![
        rect_at("Latar Foto Penuh", 0.0, 0.0, W, H, "#222328", 0.0),
        image_slot_at("Foto Utama", "photo", 0.0, 0.0, W, H),
        gradient_rect_at(
            "Gradasi Plum",
            0.0,
            0.0,
            W,
            H,
            vec![
                (0.0, "#1a0d174d"),
                (0.18, "#1a0d1700"),
                (0.5, "#1a0d1705"),
                (0.76, "#1a0d1787"),
                (1.0, "#1a0d17d9"),
            ],
        ),
        caseflip_logo_at(82.0, 858.0, 125.0, 40.0, "#fff1db"),
        with_skew_x(
            with_text_fit(
                text_at(
                    "Judul Produk",
                    vec![span("{{upper(title)}}", None, None)],
                    98.0,
                    918.0,
                    948.0,
                    139.0,
                    "Oswald",
                    124.0,
                    700,
                    "#fff1db",
                    TextAlign::Left,
                    1.08,
                ),
                None,
                TextOverflow::ShrinkToFit,
            ),
            -8.0,
        ),
        with_skew_x(
            with_text_fit(
                text_at(
                    "Varian Produk",
                    vec![span("{{upper(subtitle)}}", None, None)],
                    95.0,
                    1052.0,
                    948.0,
                    111.0,
                    "Oswald",
                    98.0,
                    600,
                    "#ffc19b",
                    TextAlign::Left,
                    1.08,
                ),
                None,
                TextOverflow::ShrinkToFit,
            ),
            -8.0,
        ),
    ];

    finish_template(
        "Sampul Caseflip",
        "Produk",
        "Foto penuh dengan logo Caseflip, judul, dan subjudul.",
        "#222328",
        layers,
        vec![
            input_text("title", "Judul", "Konten", "Nano Glaze", true),
            input_text("subtitle", "Subjudul", "Konten", "Red Wine", true),
            input_asset("photo", "Foto utama", "Media"),
        ],
        vec![font("Oswald", 600), font("Oswald", 700)],
    )
}

/// 9. Template Dasar · Sampul Pilihan (`../lab/packages/forma/src/templates/starter-collection-cover`)
fn tpl_starter_collection_cover() -> RonaPackage {
    let mut layers = vec![
        stroke_rect_at("Bingkai Editorial", 56.0, 56.0, 968.0, 1238.0, "#d6cfc2", 1.0),
        rect_at("Garis Header", 56.0, 164.0, 968.0, 1.0, "#d6cfc2", 0.0),
        rect_at("Garis Atas Foto", 56.0, 424.0, 968.0, 1.0, "#d6cfc2", 0.0),
        rect_at("Pembatas Kolom Kanan", 752.0, 424.0, 1.0, 870.0, "#d6cfc2", 0.0),
        rect_at("Garis Kode Kanan", 752.0, 710.0, 272.0, 1.0, "#d6cfc2", 0.0),
    ];
    layers.extend(photo_slot("Foto Sampul", 56.0, 424.0, 696.0, 870.0, "#ebe4d8", None));
    layers.extend([
        evetry_logo_at(88.0, 96.0, 128.0, 28.0, "#1c1917"),
        text_at(
            "Judul Sampul",
            vec![span("{{title}}", None, None)],
            80.0,
            200.0,
            904.0,
            200.0,
            "Figtree",
            68.0,
            700,
            "#1c1917",
            TextAlign::Left,
            1.1,
        ),
        rect_at("Aksen CTA", 776.0, 458.0, 24.0, 3.0, "#9d6747", 0.0),
        text_at(
            "Ajakan CTA",
            vec![span("{{cta_text}}", None, None)],
            776.0,
            480.0,
            224.0,
            24.0,
            "Space Grotesk",
            16.0,
            600,
            "#78716c",
            TextAlign::Left,
            1.1,
        ),
        text_at(
            "Label Kode",
            vec![span("{{code_label}}", None, None)],
            776.0,
            514.0,
            224.0,
            20.0,
            "Space Grotesk",
            13.0,
            500,
            "#78716c",
            TextAlign::Left,
            1.1,
        ),
        text_at(
            "Kode Tautan",
            vec![span("{{code}}", None, None)],
            774.0,
            550.0,
            228.0,
            140.0,
            "Figtree",
            112.0,
            800,
            "#9d6747",
            TextAlign::Left,
            1.0,
        ),
        text_at(
            "Judul Daftar Produk",
            vec![span("{{section_title}}", None, None)],
            776.0,
            742.0,
            224.0,
            24.0,
            "Oswald",
            14.0,
            600,
            "#1c1917",
            TextAlign::Left,
            1.1,
        ),
        text_at(
            "Daftar Produk",
            vec![span("01 · Kemeja Linen\n02 · Celana Chino\n03 · Tote Kanvas", None, None)],
            776.0,
            786.0,
            224.0,
            180.0,
            "Space Grotesk",
            16.0,
            500,
            "#57534e",
            TextAlign::Left,
            1.6,
        ),
    ]);

    finish_template(
        "Template Dasar · Sampul Pilihan",
        "Koleksi",
        "Sampul dengan gambar bebas, koleksi opsional, dan gabungan produk pilihan.",
        "#f5f0e8",
        layers,
        vec![
            input_text("title", "Judul", "Konten Halaman", "Pilihan Minggu Ini", true),
            input_asset("photo", "Foto halaman", "Media"),
            input_text("cta_text", "Ajakan", "Konten Halaman", "CEK LINK DI BIO", false),
            input_text("code_label", "Label kode", "Data Template", "CARI NOMOR", false),
            input_text("code", "Kode tautan", "Data Template", "01", false),
            input_text("section_title", "Judul daftar produk", "Konten Halaman", "PRODUK TERSEDIA", false),
        ],
        vec![
            font("Figtree", 700),
            font("Figtree", 800),
            font("Space Grotesk", 500),
            font("Space Grotesk", 600),
            font("Oswald", 600),
        ],
    )
}

/// 10. Collection · Detail Look (`../lab/packages/forma/src/templates/studio-collection-look`)
fn tpl_collection_look() -> RonaPackage {
    let mut layers = Vec::new();
    layers.extend(photo_slot("Foto Look Kiri", 0.0, 0.0, 560.0, H, "#e7e5e4", None));
    layers.push(rect_at("Garis Tepi Foto", 560.0, 0.0, 1.0, H, "#d6d3d1", 0.0));
    layers.push(stroke_rect_at("Bingkai Dalam", 32.0, 32.0, 1016.0, 1286.0, "#d6d3d1", 1.0));
    layers.push(evetry_logo_at(604.0, 64.0, 128.0, 28.0, "#1c1917"));
    layers.push(text_at(
        "Kode Look",
        vec![span("{{code}}", None, None)],
        816.0,
        68.0,
        212.0,
        24.0,
        "Space Grotesk",
        18.0,
        500,
        "#78716c",
        TextAlign::Right,
        1.1,
    ));
    layers.push(text_at(
        "Judul Koleksi",
        vec![
            span("Earth ", Some("#1c1917"), Some(700)),
            span("Tone", Some("#9d6747"), Some(700)),
        ],
        604.0,
        136.0,
        424.0,
        130.0,
        "Bricolage Grotesque",
        58.0,
        700,
        "#1c1917",
        TextAlign::Left,
        1.05,
    ));
    layers.push(text_at(
        "Subjudul Koleksi",
        vec![span("{{subtitle}}", None, None)],
        604.0,
        278.0,
        424.0,
        40.0,
        "Outfit",
        28.0,
        400,
        "#9d6747",
        TextAlign::Left,
        1.15,
    ));
    layers.push(text_at(
        "Tagline Koleksi",
        vec![span("{{tagline}}", None, None)],
        604.0,
        334.0,
        424.0,
        46.0,
        "Space Grotesk",
        16.0,
        500,
        "#78716c",
        TextAlign::Left,
        1.3,
    ));
    layers.push(text_at(
        "Judul Bagian Detail",
        vec![span("{{section_title}}", None, None)],
        604.0,
        382.0,
        424.0,
        24.0,
        "Space Grotesk",
        18.0,
        700,
        "#1c1917",
        TextAlign::Left,
        1.1,
    ));
    layers.push(rect_at("Garis Bagian Detail", 604.0, 404.0, 424.0, 1.0, "#d6d3d1", 0.0));

    let sample_items = [
        ("Kemeja Overshirt", "Katun twill hangat", "#8c6244"),
        ("Celana Pleated", "Potongan santai", "#3f3a36"),
        ("Tas Selempang", "Kanvas natural", "#c7b299"),
    ];
    for (idx, (item_name, item_note, dot_col)) in sample_items.iter().enumerate() {
        let row_y = 432.0 + (idx as f32) * 176.0;
        layers.extend(photo_slot(
            &format!("Foto Item {}", idx + 1),
            604.0,
            row_y,
            144.0,
            160.0,
            "#efede8",
            Some("#d6d3d1"),
        ));
        layers.push(text_at(
            &format!("Nama Item {}", idx + 1),
            vec![span(item_name, None, None)],
            768.0,
            row_y + 8.0,
            260.0,
            62.0,
            "Bricolage Grotesque",
            25.0,
            700,
            "#1c1917",
            TextAlign::Left,
            1.15,
        ));
        layers.push(text_at(
            &format!("Catatan Item {}", idx + 1),
            vec![span(item_note, None, None)],
            768.0,
            row_y + 78.0,
            260.0,
            60.0,
            "Outfit",
            17.0,
            400,
            "#78716c",
            TextAlign::Left,
            1.15,
        ));
        layers.push(rect_at(
            &format!("Warna Item {}", idx + 1),
            768.0,
            row_y + 145.0,
            16.0,
            16.0,
            dot_col,
            8.0,
        ));
    }

    layers.push(rect_at("Garis Palet", 604.0, 1170.0, 424.0, 1.0, "#d6d3d1", 0.0));
    layers.push(text_at(
        "Label Palet Warna",
        vec![span("PALET WARNA", None, None)],
        604.0,
        1200.0,
        424.0,
        24.0,
        "Space Grotesk",
        15.0,
        500,
        "#78716c",
        TextAlign::Left,
        1.1,
    ));
    let swatches = ["#fafaf9", "#9d6747", "#78716c", "#1c1917"];
    for (i, hex) in swatches.iter().enumerate() {
        layers.push(rect_at(
            &format!("Swatch {}", i + 1),
            604.0 + (i as f32) * 48.0,
            1242.0,
            26.0,
            26.0,
            hex,
            13.0,
        ));
    }

    let repeat_row = Rona::new(RonaKind::Group, "Daftar Produk Dinamis", RonaBody::Empty)
        .with_repeat(RepeatSpec {
            input_key: "look_products".to_string(),
            limit: 4,
            step_x: 0.0,
            step_y: 176.0,
            ..Default::default()
        })
        .with_child(image_slot_at("Foto Produk Item", "item.image", 604.0, 432.0, 144.0, 160.0))
        .with_child(with_text_fit(
            text_at(
                "Nama Produk Item",
                vec![span("{{item.name}}", None, None)],
                768.0,
                440.0,
                260.0,
                62.0,
                "Bricolage Grotesque",
                25.0,
                700,
                "#1c1917",
                TextAlign::Left,
                1.15,
            ),
            Some(62.0),
            TextOverflow::Ellipsis,
        ))
        .with_child(with_text_fit(
            text_at(
                "Catatan Produk Item",
                vec![span("{{item.note}}", None, None)],
                768.0,
                510.0,
                260.0,
                60.0,
                "Outfit",
                17.0,
                400,
                "#78716c",
                TextAlign::Left,
                1.15,
            ),
            Some(60.0),
            TextOverflow::Ellipsis,
        ));
    layers.push(repeat_row);

    finish_template(
        "Collection · Detail Look",
        "Koleksi",
        "Foto utama di kiri dan rincian hingga empat produk di kanan.",
        "#f5f0e8",
        layers,
        vec![
            input_asset("photo", "Foto utama", "Media"),
            input_text("code", "Kode look", "Konten", "LOOK 01", false),
            input_text("subtitle", "Subjudul koleksi", "Konten", "Paduan warna alami", false),
            input_text("tagline", "Tagline", "Konten", "Nyaman dipakai harian, mudah dipadukan.", true),
            input_text("section_title", "Judul detail", "Konten", "DETAIL LOOK", false),
            InputDef {
                key: "look_products".to_string(),
                label: "Produk dalam look".to_string(),
                kind: InputKind::List {
                    item_fields: vec![
                        input_text("name", "Nama produk", "Item", "Kemeja Linen", false),
                        input_text("note", "Catatan", "Item", "Relaxed fit", false),
                        input_asset("image", "Foto", "Item"),
                        input_color("color", "Warna", "Item", "#788366"),
                    ],
                },
                group: Some("Produk".to_string()),
                default_value: serde_json::json!([]),
                description: Some("Daftar produk dinamis (maks 4 baris).".to_string()),
            },
            input_color("background", "Warna latar", "Warna", "#f5f0e8"),
            input_color("accent", "Warna sorotan", "Warna", "#788366"),
        ],
        vec![
            font("Bricolage Grotesque", 700),
            font("Outfit", 400),
            font("Space Grotesk", 500),
            font("Space Grotesk", 700),
        ],
    )
}

/// Kumpulan template desain Forma bawaan ber-kategori sebagai paket `.rona` (`RonaPackage`),
/// mengadopsi desain template Forma di `../lab/packages/forma/src/templates`.
pub fn builtin_forma_templates() -> Vec<RonaPackage> {
    vec![
        // Konten
        tpl_editorial_bebas(),
        tpl_fly_cta(),
        tpl_ranked_list(),
        tpl_tiktok_cover(),
        // Produk
        tpl_product_cover(),
        tpl_product_minimal(),
        tpl_starter_product_page(),
        tpl_caseflip_cover(),
        // Koleksi
        tpl_starter_collection_cover(),
        tpl_collection_look(),
    ]
}
