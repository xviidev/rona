use rona_core::{
    Bindable, CanvasBackground, CanvasSpec, InputDef, InputKind, MotionPreset, MotionPresetKind,
    Paint, Rona, RonaAnimation, RonaBody, RonaPackage, RonaPlacement, RonaTarget,
    RonaTiming, TextAlign,
    TextDoc, TextSpan,
};

fn make_track(name: &str, track_kind: &str, z: i32) -> Rona {
    let mut tr = Rona::new(name, RonaBody::Empty);
    tr.placement.z = z;
    tr.extras.insert(
        "track_kind".to_string(),
        serde_json::Value::String(track_kind.to_string()),
    );
    tr
}

fn input_text(key: &str, label: &str, default_val: &str) -> InputDef {
    InputDef {
        key: key.to_string(),
        label: label.to_string(),
        kind: InputKind::Text,
        group: Some("Konten".to_string()),
        default_value: serde_json::Value::String(default_val.to_string()),
        description: None,
    }
}

fn input_color(key: &str, label: &str, default_hex: &str) -> InputDef {
    InputDef {
        key: key.to_string(),
        label: label.to_string(),
        kind: InputKind::Color,
        group: Some("Gaya".to_string()),
        default_value: serde_json::Value::String(default_hex.to_string()),
        description: None,
    }
}

fn bound_text_clip(
    name: &str,
    input_key: &str,
    fallback: &str,
    font_size: f32,
    weight: u16,
    fill_hex: &str,
    x: f32,
    y: f32,
    width: f32,
    start: f64,
    duration: f64,
    motion_in: Option<MotionPresetKind>,
) -> Rona {
    let doc = TextDoc {
        spans: vec![TextSpan {
            text: Bindable::Input {
                key: input_key.to_string(),
                fallback: fallback.to_string(),
            },
            ..Default::default()
        }],
        font_family: "Inter".to_string(),
        font_size,
        font_weight: weight,
        fill: Paint::Solid(fill_hex.to_string()),
        align: TextAlign::Center,
        line_height: 1.2,
        ..Default::default()
    };
    let mut node = Rona::new(name, RonaBody::Text(doc))
        .with_timing(RonaTiming {
            start,
            duration: Some(duration),
            ..Default::default()
        })
        .with_placement(RonaPlacement {
            x: rona_core::Length::Px(x),
            y: rona_core::Length::Px(y),
            width: rona_core::SizeSpec::px(width),
            ..Default::default()
        });
    if let Some(kind) = motion_in {
        node.anim = RonaAnimation::default().with_in_presets([MotionPreset::new(kind)]);
    }
    node
}

fn accent_bar_clip(
    name: &str,
    color_key: &str,
    fallback_hex: &str,
    w: f32,
    h: f32,
    radius: f32,
    x: f32,
    y: f32,
    start: f64,
    duration: f64,
) -> Rona {
    let mut node = Rona::new(name, RonaBody::Shape(rona_core::ShapeGeometry::Rect { width: w, height: h }))
        .with_timing(RonaTiming {
            start,
            duration: Some(duration),
            ..Default::default()
        })
        .with_placement(RonaPlacement {
            x: rona_core::Length::Px(x),
            y: rona_core::Length::Px(y),
            width: rona_core::SizeSpec::px(w),
            height: rona_core::SizeSpec::px(h),
            ..Default::default()
        });
    node.style.corners = rona_core::CornerSpec { radius: [radius; 4], smoothing: 0.0 };
    node.style.fills = vec![Bindable::Input {
        key: color_key.to_string(),
        fallback: Paint::Solid(fallback_hex.to_string()),
    }];
    node
}

fn build_pkg(
    name: &str,
    category: &str,
    w: u32,
    h: u32,
    fps: u32,
    bg_hex: &str,
    duration: f64,
    inputs: Vec<InputDef>,
    overlay_clips: Vec<Rona>,
) -> RonaPackage {
    let canvas = CanvasSpec {
        width: w,
        height: h,
        fps,
        background: Some(CanvasBackground::solid(bg_hex)),
    };
    let mut overlay = make_track("Overlay", "text", 30);
    overlay.children = overlay_clips;
    let video = make_track("Video Utama", "video", 20);
    let audio = make_track("Audio / Musik", "audio", 10);

    let mut root = Rona::new(name, RonaBody::Empty)
        .with_timing(RonaTiming {
            start: 0.0,
            duration: Some(duration),
            ..Default::default()
        })
        .with_canvas(canvas.clone());
    root.inputs = inputs;
    root.children = vec![overlay, video, audio];

    let mut pkg = RonaPackage::new(root);
    pkg.manifest.name = name.to_string();
    pkg.manifest.category = category.to_string();
    pkg.manifest.canvas = canvas;
    pkg.manifest.duration = Some(duration);
    pkg.manifest.targets = vec![RonaTarget::from_static("reel")];
    pkg.manifest.tags = vec!["reel-template".to_string()];
    pkg
}

/// Daftar template proyek Reel bawaan siap pakai dengan klip timeline & parameter input konten.
pub fn builtin_reel_templates() -> Vec<RonaPackage> {
    vec![
        build_pkg(
            "Promo Short",
            "Reels / TikTok",
            1080,
            1920,
            30,
            "#0D1017",
            8.0,
            vec![
                input_text("judul", "Judul Utama", "PROMO SPESIAL"),
                input_text("subjudul", "Subjudul", "Diskon hingga 50% hanya minggu ini"),
                input_text("cta", "Teks CTA", "Cek Keranjang Sekarang"),
                input_color("warna_aksen", "Warna Aksen", "#F97316"),
            ],
            vec![
                accent_bar_clip("Badge Aksen", "warna_aksen", "#F97316", 260.0, 10.0, 5.0, 0.0, -250.0, 0.0, 8.0),
                bound_text_clip(
                    "Judul Promo",
                    "judul",
                    "PROMO SPESIAL",
                    92.0,
                    800,
                    "#FFFFFF",
                    0.0,
                    -140.0,
                    920.0,
                    0.0,
                    8.0,
                    Some(MotionPresetKind::FadeIn),
                ),
                bound_text_clip(
                    "Subjudul Promo",
                    "subjudul",
                    "Diskon hingga 50% hanya minggu ini",
                    44.0,
                    500,
                    "#D4D4D8",
                    0.0,
                    20.0,
                    860.0,
                    0.4,
                    7.6,
                    Some(MotionPresetKind::FadeIn),
                ),
                accent_bar_clip("Tombol CTA", "warna_aksen", "#F97316", 620.0, 96.0, 48.0, 0.0, 560.0, 3.0, 5.0),
                bound_text_clip(
                    "Teks CTA",
                    "cta",
                    "Cek Keranjang Sekarang",
                    38.0,
                    700,
                    "#FFFFFF",
                    0.0,
                    560.0,
                    580.0,
                    3.0,
                    5.0,
                    Some(MotionPresetKind::FadeIn),
                ),
            ],
        ),
        build_pkg(
            "Hook & CTA 3 Babak",
            "Reels / TikTok",
            1080,
            1920,
            30,
            "#090B10",
            10.0,
            vec![
                input_text("hook", "Hook (0–3 dtk)", "Jangan skip kalau kamu sering mengalami ini!"),
                input_text("isi", "Poin Utama (3–7.5 dtk)", "Solusi praktis yang bisa langsung dicoba hari ini"),
                input_text("cta", "Penutup / CTA (7.5–10 dtk)", "Simpan & bagikan video ini"),
                input_color("warna_aksen", "Warna Aksen", "#38BDF8"),
            ],
            vec![
                bound_text_clip(
                    "Babak 1: Hook",
                    "hook",
                    "Jangan skip kalau kamu sering mengalami ini!",
                    72.0,
                    800,
                    "#FFFFFF",
                    0.0,
                    -60.0,
                    900.0,
                    0.0,
                    3.0,
                    Some(MotionPresetKind::FadeIn),
                ),
                accent_bar_clip("Garis Poin", "warna_aksen", "#38BDF8", 180.0, 8.0, 4.0, 0.0, -170.0, 3.0, 4.5),
                bound_text_clip(
                    "Babak 2: Isi",
                    "isi",
                    "Solusi praktis yang bisa langsung dicoba hari ini",
                    60.0,
                    700,
                    "#F4F4F5",
                    0.0,
                    -20.0,
                    900.0,
                    3.0,
                    4.5,
                    Some(MotionPresetKind::FadeIn),
                ),
                accent_bar_clip("Pil CTA", "warna_aksen", "#38BDF8", 680.0, 96.0, 48.0, 0.0, 0.0, 7.5, 2.5),
                bound_text_clip(
                    "Babak 3: CTA",
                    "cta",
                    "Simpan & bagikan video ini",
                    42.0,
                    700,
                    "#090B10",
                    0.0,
                    0.0,
                    640.0,
                    7.5,
                    2.5,
                    Some(MotionPresetKind::FadeIn),
                ),
            ],
        ),
        build_pkg(
            "Intro YouTube",
            "YouTube 16:9",
            1920,
            1080,
            30,
            "#0B0E14",
            6.0,
            vec![
                input_text("nama_channel", "Nama Channel", "NAMA CHANNEL"),
                input_text("tagline", "Tagline", "Tutorial · Review · Cerita Kreatif"),
                input_color("warna_aksen", "Warna Aksen", "#A855F7"),
            ],
            vec![
                accent_bar_clip("Garis Aksen", "warna_aksen", "#A855F7", 160.0, 8.0, 4.0, 0.0, -110.0, 0.2, 5.8),
                bound_text_clip(
                    "Judul Channel",
                    "nama_channel",
                    "NAMA CHANNEL",
                    96.0,
                    800,
                    "#FFFFFF",
                    0.0,
                    -20.0,
                    1440.0,
                    0.0,
                    6.0,
                    Some(MotionPresetKind::FadeIn),
                ),
                bound_text_clip(
                    "Tagline",
                    "tagline",
                    "Tutorial · Review · Cerita Kreatif",
                    38.0,
                    500,
                    "#A1A1AA",
                    0.0,
                    88.0,
                    1280.0,
                    0.6,
                    5.4,
                    Some(MotionPresetKind::FadeIn),
                ),
            ],
        ),
        build_pkg(
            "Quote & Testimoni",
            "Feed 4:5",
            1080,
            1350,
            30,
            "#12131A",
            8.0,
            vec![
                input_text("kutipan", "Kutipan", "\"Karya terbaik lahir dari iterasi kecil yang konsisten.\""),
                input_text("penulis", "Nama / Sumber", "— Kreator Rona"),
                input_color("warna_aksen", "Warna Aksen", "#22C55E"),
            ],
            vec![
                accent_bar_clip("Aksen Atas", "warna_aksen", "#22C55E", 120.0, 8.0, 4.0, 0.0, -240.0, 0.0, 8.0),
                bound_text_clip(
                    "Teks Kutipan",
                    "kutipan",
                    "\"Karya terbaik lahir dari iterasi kecil yang konsisten.\"",
                    58.0,
                    600,
                    "#FFFFFF",
                    0.0,
                    -40.0,
                    880.0,
                    0.0,
                    8.0,
                    Some(MotionPresetKind::FadeIn),
                ),
                bound_text_clip(
                    "Penulis",
                    "penulis",
                    "— Kreator Rona",
                    34.0,
                    500,
                    "#A1A1AA",
                    0.0,
                    180.0,
                    760.0,
                    0.6,
                    7.4,
                    Some(MotionPresetKind::FadeIn),
                ),
            ],
        ),
    ]
}
