pub const CANVAS_PRESETS: &[(&str, u32, u32)] = &[
    ("Instagram Square (1:1)", 1080, 1080),
    ("Story / Reel (9:16)", 1080, 1920),
    ("Banner / YouTube (16:9)", 1920, 1080),
    ("Social Card (1200×628)", 1200, 628),
    ("Portrait Poster (4:5)", 1080, 1350),
];

/// Daftar keluarga font standar yang didukung di seluruh tool Rona.
pub const DEFAULT_FONT_FAMILIES: &[&str] = &[
    "Figtree",
    "Segoe UI",
    "Arial",
    "Impact",
    "Georgia",
    "Trebuchet MS",
    "Consolas",
];

pub struct ColorPaletteSpec {
    pub id: &'static str,
    pub label: &'static str,
    pub background: &'static str,
    pub accent: &'static str,
    pub text: &'static str,
}

pub const COLOR_PALETTES: &[ColorPaletteSpec] = &[
    ColorPaletteSpec {
        id: "arang",
        label: "Arang",
        background: "#161616",
        accent: "#f5b33d",
        text: "#ffffff",
    },
    ColorPaletteSpec {
        id: "indigo",
        label: "Indigo",
        background: "#181b3a",
        accent: "#a5b4fc",
        text: "#ffffff",
    },
    ColorPaletteSpec {
        id: "hutan",
        label: "Hutan",
        background: "#132b24",
        accent: "#b8d9a0",
        text: "#f4f7f2",
    },
    ColorPaletteSpec {
        id: "beri",
        label: "Beri",
        background: "#2f1727",
        accent: "#f4a6c8",
        text: "#fff5f9",
    },
    ColorPaletteSpec {
        id: "laut",
        label: "Laut",
        background: "#102a36",
        accent: "#7dd3fc",
        text: "#f0f9ff",
    },
    ColorPaletteSpec {
        id: "kertas",
        label: "Kertas",
        background: "#f5f0e8",
        accent: "#9d6747",
        text: "#1c1917",
    },
];
