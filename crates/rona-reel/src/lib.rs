pub mod captions;
pub use captions::*;
pub mod history;
pub use history::{ReelHistory, ReelSnapshot};

pub mod export;
pub use export::{
    ClipDecoderBackend, ClipDecoderStream, ExportEncoderPreference, ExportError, ExportFormat,
    ExportFpsPreset, ExportQuality, ExportResolutionPreset, ExportSettings, ExportStats,
    is_export_cancelled, request_export_cancel, reset_export_cancel, MediaBackendClipAdapter, MediaEncodeSinkAdapter, VideoExporter, VideoFrameSink,
};

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use rona_core::{
    apply_easing, eval_animation, evaluate_rona, load_rona as core_load_rona, parse_hex_rgba,
    save_rona as core_save_rona, AnimProp, Bindable, CanvasSpec, DropShadow, EasingKind,
    EvalTransform, Keyframe, Paint, RenderPlan, Rona, RonaBody, RonaKind, RonaPackage, RonaTarget,
    RonaTiming, ShaderUniform, StrokeSpec, TextAlign, TextBackground, TextDoc, TextSpan, TransitionKind,
};
use rona_core::RonaError;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// Jenis jalur track di timeline `rona-reel`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TrackKind {
    Video,
    Audio,
    Text,
    Adjustment,
}

const EXTRA_TRACK_KIND: &str = "track_kind";
const EXTRA_COMPOUND_SRC_KIND: &str = "compound_src_track_kind";

/// State sesi editor Reel (menyimpan dokumen proyek langsung sebagai `root: Rona`).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReelWorkspace {
    /// Pohon dokumen Rona tunggal (`RonaKind::Project` -> children = Layer track -> children = Klip).
    pub root: Rona,
    pub current_time: f64,
    pub is_playing: bool,
    pub is_looping: bool,
    pub selected_track: usize,
    pub selected_clip_id: Option<Uuid>,
    /// Aset tertanam dari arsip `.rona` (font, gambar, shader WGSL) yang dimuat di memori.
    #[serde(skip)]
    pub bundled_assets: HashMap<String, Vec<u8>>,
    /// Nilai input proyek Reel (termasuk input virtual dari skrip `rona.input(...)`).
    #[serde(default)]
    pub input_values: HashMap<String, serde_json::Value>,
    /// Tumpukan riwayat Undo/Redo proyek Reel (tidak disimpan ke file `.rona`).
    #[serde(skip)]
    pub history: ReelHistory,
}

impl Default for ReelWorkspace {
    fn default() -> Self {
        let mut root = Rona::new(RonaKind::Project, "Proyek Reel", RonaBody::Empty)
            .with_timing(RonaTiming {
                start: 0.0,
                duration: Some(15.0),
                ..Default::default()
            })
            .with_canvas(CanvasSpec {
                width: 1080,
                height: 1920,
                fps: 30,
                background: None,
            });

        root.children = vec![
            make_track("Overlay", TrackKind::Text, 30),
            make_track("Video Utama", TrackKind::Video, 20),
            make_track("Audio / Musik", TrackKind::Audio, 10),
        ];

        Self {
            root,
            current_time: 0.0,
            is_playing: false,
            is_looping: false,
            selected_track: 1, // Track video utama default
            selected_clip_id: None,
            bundled_assets: HashMap::new(),
            input_values: HashMap::new(),
            history: ReelHistory::default(),
        }
    }
}


fn bundle_media_tree_assets(
    node: &mut Rona,
    asset_paths: &HashMap<Uuid, PathBuf>,
    pkg_assets: &mut HashMap<String, Vec<u8>>,
) {
    let mut bundle_ref = |aid: &mut Option<Uuid>, src: &mut rona_core::Bindable<String>| {
        let src_str = src.fallback().to_string();
        let disk_path: Option<PathBuf> = aid
            .and_then(|id| asset_paths.get(&id).cloned())
            .filter(|p| p.is_file())
            .or_else(|| {
                let p = PathBuf::from(&src_str);
                if p.is_file() { Some(p) } else { None }
            });
        let Some(path) = disk_path else {
            return;
        };
        let id = aid.unwrap_or_else(Uuid::new_v4);
        *aid = Some(id);
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.to_ascii_lowercase())
            .filter(|e| !e.is_empty())
            .unwrap_or_else(|| "bin".to_string());
        let rel = format!("assets/{id}.{ext}");
        if !pkg_assets.contains_key(&rel) {
            if let Ok(bytes) = std::fs::read(&path) {
                pkg_assets.insert(rel.clone(), bytes);
            } else {
                return;
            }
        }
        *src = rona_core::Bindable::Static(rel);
    };

    match &mut node.body {
        RonaBody::Image { asset_id, src, .. }
        | RonaBody::Video { asset_id, src, .. }
        | RonaBody::Audio { asset_id, src, .. } => {
            bundle_ref(asset_id, src);
        }
        _ => {}
    }
    if let Some(bg) = node.canvas.as_mut().and_then(|c| c.background.as_mut()) {
        match bg {
            rona_core::CanvasBackground::Image { asset_id, src, .. }
            | rona_core::CanvasBackground::Video { asset_id, src, .. } => {
                bundle_ref(asset_id, src);
            }
            _ => {}
        }
    }
    for inp in &mut node.inputs {
        if inp.kind == rona_core::InputKind::Asset {
            if let Some(s) = inp.default_value.as_str() {
                let mut aid = Uuid::parse_str(s).ok();
                let mut bind = rona_core::Bindable::Static(s.to_string());
                bundle_ref(&mut aid, &mut bind);
                let new_s = bind.fallback().to_string();
                if new_s.starts_with("assets/") {
                    inp.default_value = serde_json::Value::String(new_s);
                }
            }
        }
    }
    for ch in &mut node.children {
        bundle_media_tree_assets(ch, asset_paths, pkg_assets);
    }
}

pub fn make_track(name: impl Into<String>, kind: TrackKind, z_index: i32) -> Rona {
    let mut layer = Rona::new(RonaKind::Layer, name, RonaBody::Empty);
    layer.placement.z_index = z_index;
    set_track_kind(&mut layer, kind);
    layer
}

pub fn set_track_kind(track: &mut Rona, kind: TrackKind) {
    if let Ok(val) = serde_json::to_value(kind) {
        track.extra.insert(EXTRA_TRACK_KIND.to_string(), val);
    }
}

pub fn track_kind(track: &Rona) -> TrackKind {
    if let Some(val) = track.extra.get(EXTRA_TRACK_KIND) {
        if let Ok(kind) = serde_json::from_value::<TrackKind>(val.clone()) {
            return kind;
        }
    }
    match track.kind {
        RonaKind::Audio => TrackKind::Audio,
        RonaKind::Text => TrackKind::Text,
        _ => TrackKind::Video,
    }
}

/// Membuat `RonaBody::Text(TextDoc)` standar dengan parameter tipografi siap pakai.
pub fn default_text_body(text: impl Into<String>) -> RonaBody {
    RonaBody::Text(TextDoc {
        spans: vec![TextSpan::plain(text)],
        font_family: "Segoe UI".to_string(),
        font_size: 48.0,
        font_weight: 700,
        italic: false,
        fill: Paint::Solid("#ffffff".to_string()),
        stroke: None,
        align: TextAlign::Center,
        vertical_align: rona_core::VerticalAlign::Middle,
        line_height: 1.2,
        letter_spacing: 0.0,
        overflow: rona_core::TextOverflow::Wrap,
        background: None,
    })
}

/// Mengecek apakah node klip merupakan Compound Clip / Pre-Comp (`RonaKind::Group` dengan anak).
pub fn is_compound_clip(clip: &Rona) -> bool {
    clip.kind == RonaKind::Group
        && matches!(clip.body, RonaBody::Empty)
        && !clip.children.is_empty()
}

/// Preset starter shader WGSL compute siap pakai untuk `RonaBody::ShaderEffect`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ShaderStarterPreset {
    Blank,
    CrtScanline,
    RgbGlitch,
    VhsRetro,
    CameraShake,
    PrismSplit,
    ColorWash,
}

impl ShaderStarterPreset {
    pub fn label(self) -> &'static str {
        match self {
            Self::Blank => "Efek Custom",
            Self::CrtScanline => "CRT Scanline",
            Self::RgbGlitch => "RGB Glitch",
            Self::VhsRetro => "VHS Retro",
            Self::CameraShake => "Camera Shake",
            Self::PrismSplit => "Prism Split",
            Self::ColorWash => "Color Wash",
        }
    }

    pub fn all() -> &'static [Self] {
        &[
            Self::CrtScanline,
            Self::RgbGlitch,
            Self::VhsRetro,
            Self::CameraShake,
            Self::PrismSplit,
            Self::ColorWash,
        ]
    }

    pub fn default_uniforms(self) -> HashMap<String, ShaderUniform> {
        let mut m = HashMap::new();
        match self {
            Self::Blank => {}
            Self::CrtScanline => {
                m.insert("a_density".into(), ShaderUniform::Float(1.4));
                m.insert("b_strength".into(), ShaderUniform::Float(0.45));
            }
            Self::RgbGlitch => {
                m.insert("a_shift".into(), ShaderUniform::Float(7.0));
                m.insert("b_speed".into(), ShaderUniform::Float(8.0));
            }
            Self::VhsRetro => {
                m.insert("a_jitter".into(), ShaderUniform::Float(5.0));
                m.insert("b_grain".into(), ShaderUniform::Float(0.28));
            }
            Self::CameraShake => {
                m.insert("a_amount".into(), ShaderUniform::Float(8.0));
                m.insert("b_speed".into(), ShaderUniform::Float(10.0));
            }
            Self::PrismSplit => {
                m.insert("a_spread".into(), ShaderUniform::Float(10.0));
                m.insert("b_speed".into(), ShaderUniform::Float(3.0));
            }
            Self::ColorWash => {
                m.insert("a_tint".into(), ShaderUniform::Color("#38bdf8ff".into()));
            }
        }
        m
    }

    pub fn default_inputs(self) -> Vec<rona_core::InputDef> {
        let num = |key: &str, label: &str, min: f64, max: f64, step: f64, def: f64| {
            rona_core::InputDef {
                key: key.to_string(),
                label: label.to_string(),
                kind: rona_core::InputKind::Number { min, max, step },
                default_value: serde_json::json!(def),
                group: None,
                description: None,
            }
        };
        let col = |key: &str, label: &str, def: &str| rona_core::InputDef {
            key: key.to_string(),
            label: label.to_string(),
            kind: rona_core::InputKind::Color,
            default_value: serde_json::json!(def),
            group: None,
            description: None,
        };
        match self {
            Self::Blank => Vec::new(),
            Self::CrtScanline => vec![
                num("a_density", "Kepadatan Garis", 0.25, 4.0, 0.05, 1.4),
                num("b_strength", "Kekuatan Scanline", 0.0, 1.0, 0.02, 0.45),
            ],
            Self::RgbGlitch => vec![
                num("a_shift", "Jarak Pergeseran RGB", 0.0, 30.0, 0.5, 7.0),
                num("b_speed", "Kecepatan Glitch", 0.0, 25.0, 0.5, 8.0),
            ],
            Self::VhsRetro => vec![
                num("a_jitter", "Getaran Pita VHS", 0.0, 25.0, 0.5, 5.0),
                num("b_grain", "Noise / Grain", 0.0, 1.0, 0.02, 0.28),
            ],
            Self::CameraShake => vec![
                num("a_amount", "Kekuatan Guncangan", 0.0, 30.0, 0.5, 8.0),
                num("b_speed", "Kecepatan Guncangan", 0.0, 30.0, 0.5, 10.0),
            ],
            Self::PrismSplit => vec![
                num("a_spread", "Lebar Prisma", 0.0, 35.0, 0.5, 10.0),
                num("b_speed", "Kecepatan Putar", 0.0, 15.0, 0.25, 3.0),
            ],
            Self::ColorWash => vec![col("a_tint", "Warna Wash", "#38bdf8ff")],
        }
    }

    pub fn wgsl(self) -> &'static str {
        match self {
            Self::Blank => r#"
// Efek Custom WGSL — tulis shader dari 0 di sini
// params: x = width, y = height, z = time (detik), w = mix (0..1)
// extra: array<vec4<f32>, 4> diisi berurutan dari parameter yang kamu tambah
@group(0) @binding(0) var<storage, read_write> pixels: array<u32>;
@group(0) @binding(1) var<uniform> params: vec4<f32>;
@group(0) @binding(2) var<uniform> extra: array<vec4<f32>, 4>;

@compute @workgroup_size(8, 8, 1)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    let w = u32(params.x);
    let h = u32(params.y);
    if (gid.x >= w || gid.y >= h) { return; }
    let idx = gid.y * w + gid.x;
    // Passthrough: ubah nilai pixels[idx] (format RGBA8 packed u32)
    let px = pixels[idx];
    pixels[idx] = px;
}
"#,
            Self::CrtScanline => r#"
@group(0) @binding(0) var<storage, read_write> pixels: array<u32>;
@group(0) @binding(1) var<uniform> params: vec4<f32>;
@group(0) @binding(2) var<uniform> extra: array<vec4<f32>, 4>;

@compute @workgroup_size(8, 8, 1)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    let w = u32(params.x);
    let h = u32(params.y);
    if (gid.x >= w || gid.y >= h) { return; }
    let idx = gid.y * w + gid.x;
    let px = pixels[idx];
    let r = f32(px & 255u) / 255.0;
    let g = f32((px >> 8u) & 255u) / 255.0;
    let b = f32((px >> 16u) & 255u) / 255.0;
    let a = (px >> 24u) & 255u;
    let density = max(extra[0].x, 0.25);
    let strength = clamp(extra[0].y, 0.0, 1.0) * params.w;
    let scan = 0.5 + 0.5 * sin(f32(gid.y) * density + params.z * 6.0);
    let mul = 1.0 - strength * (1.0 - scan);
    let nr = u32(clamp(r * mul, 0.0, 1.0) * 255.0);
    let ng = u32(clamp(g * mul, 0.0, 1.0) * 255.0);
    let nb = u32(clamp(b * mul, 0.0, 1.0) * 255.0);
    pixels[idx] = nr | (ng << 8u) | (nb << 16u) | (a << 24u);
}
"#,
            Self::RgbGlitch => r#"
@group(0) @binding(0) var<storage, read_write> pixels: array<u32>;
@group(0) @binding(1) var<uniform> params: vec4<f32>;
@group(0) @binding(2) var<uniform> extra: array<vec4<f32>, 4>;
@group(0) @binding(3) var<storage, read> aux: array<u32>;

@compute @workgroup_size(8, 8, 1)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    let w = i32(params.x);
    let h = i32(params.y);
    if (i32(gid.x) >= w || i32(gid.y) >= h) { return; }
    let shift = i32(extra[0].x * sin(params.z * extra[0].y + f32(gid.y) * 0.06) * params.w);
    let xr = clamp(i32(gid.x) + shift, 0, w - 1);
    let xb = clamp(i32(gid.x) - shift, 0, w - 1);
    let row = i32(gid.y) * w;
    let pr = aux[u32(row + xr)];
    let pg = aux[u32(row + i32(gid.x))];
    let pb = aux[u32(row + xb)];
    pixels[u32(row + i32(gid.x))] = (pr & 255u) | (pg & 0x0000FF00u) | (pb & 0x00FF0000u) | (pg & 0xFF000000u);
}
"#,
            Self::VhsRetro => r#"
@group(0) @binding(0) var<storage, read_write> pixels: array<u32>;
@group(0) @binding(1) var<uniform> params: vec4<f32>;
@group(0) @binding(2) var<uniform> extra: array<vec4<f32>, 4>;
@group(0) @binding(3) var<storage, read> aux: array<u32>;

@compute @workgroup_size(8, 8, 1)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    let w = i32(params.x);
    let h = i32(params.y);
    if (i32(gid.x) >= w || i32(gid.y) >= h) { return; }
    let band = sin(f32(gid.y) * 0.12 - params.z * 7.0);
    let jitter = i32(extra[0].x * step(0.82, band) * sin(params.z * 23.0 + f32(gid.y)) * params.w);
    let bleed = i32(2.0 * params.w);
    let row = i32(gid.y) * w;
    let pr = aux[u32(row + clamp(i32(gid.x) + jitter + bleed, 0, w - 1))];
    let pg = aux[u32(row + clamp(i32(gid.x) + jitter, 0, w - 1))];
    let pb = aux[u32(row + clamp(i32(gid.x) + jitter - bleed, 0, w - 1))];
    let hash = fract(sin(f32(gid.x) * 12.9898 + f32(gid.y) * 78.233 + params.z * 37.0) * 43758.5453);
    let grain = (hash - 0.5) * extra[0].y * params.w;
    let r = clamp(f32(pr & 255u) / 255.0 + grain + 0.03 * params.w, 0.0, 1.0);
    let g = clamp(f32((pg >> 8u) & 255u) / 255.0 + grain, 0.0, 1.0);
    let b = clamp(f32((pb >> 16u) & 255u) / 255.0 + grain - 0.02 * params.w, 0.0, 1.0);
    let a = (pg >> 24u) & 255u;
    pixels[u32(row + i32(gid.x))] = u32(r * 255.0) | (u32(g * 255.0) << 8u) | (u32(b * 255.0) << 16u) | (a << 24u);
}
"#,
            Self::CameraShake => r#"
@group(0) @binding(0) var<storage, read_write> pixels: array<u32>;
@group(0) @binding(1) var<uniform> params: vec4<f32>;
@group(0) @binding(2) var<uniform> extra: array<vec4<f32>, 4>;
@group(0) @binding(3) var<storage, read> aux: array<u32>;

@compute @workgroup_size(8, 8, 1)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    let w = i32(params.x);
    let h = i32(params.y);
    if (i32(gid.x) >= w || i32(gid.y) >= h) { return; }
    let t = params.z * extra[0].y;
    let amp = extra[0].x * params.w;
    let dx = i32((sin(t) * 0.65 + sin(t * 2.3 + 1.1) * 0.35) * amp);
    let dy = i32((cos(t * 1.4 + 0.5) * 0.65 + cos(t * 2.9) * 0.35) * amp * 0.7);
    let sx = clamp(i32(gid.x) + dx, 0, w - 1);
    let sy = clamp(i32(gid.y) + dy, 0, h - 1);
    pixels[u32(i32(gid.y) * w + i32(gid.x))] = aux[u32(sy * w + sx)];
}
"#,
            Self::PrismSplit => r#"
@group(0) @binding(0) var<storage, read_write> pixels: array<u32>;
@group(0) @binding(1) var<uniform> params: vec4<f32>;
@group(0) @binding(2) var<uniform> extra: array<vec4<f32>, 4>;
@group(0) @binding(3) var<storage, read> aux: array<u32>;

@compute @workgroup_size(8, 8, 1)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    let w = i32(params.x);
    let h = i32(params.y);
    if (i32(gid.x) >= w || i32(gid.y) >= h) { return; }
    let ang = params.z * extra[0].y;
    let sp = extra[0].x * params.w;
    let dx1 = i32(cos(ang) * sp);
    let dy1 = i32(sin(ang) * sp);
    let dx2 = i32(cos(ang + 2.094) * sp);
    let dy2 = i32(sin(ang + 2.094) * sp);
    let p0 = aux[u32(i32(gid.y) * w + i32(gid.x))];
    let p1 = aux[u32(clamp(i32(gid.y) + dy1, 0, h - 1) * w + clamp(i32(gid.x) + dx1, 0, w - 1))];
    let p2 = aux[u32(clamp(i32(gid.y) + dy2, 0, h - 1) * w + clamp(i32(gid.x) + dx2, 0, w - 1))];
    let r = (f32(p0 & 255u) * 0.45 + f32(p1 & 255u) * 0.35 + f32(p2 & 255u) * 0.20);
    let g = (f32((p0 >> 8u) & 255u) * 0.45 + f32((p1 >> 8u) & 255u) * 0.20 + f32((p2 >> 8u) & 255u) * 0.35);
    let b = (f32((p0 >> 16u) & 255u) * 0.45 + f32((p1 >> 16u) & 255u) * 0.30 + f32((p2 >> 16u) & 255u) * 0.25);
    let a = (p0 >> 24u) & 255u;
    pixels[u32(i32(gid.y) * w + i32(gid.x))] = u32(clamp(r, 0.0, 255.0)) | (u32(clamp(g, 0.0, 255.0)) << 8u) | (u32(clamp(b, 0.0, 255.0)) << 16u) | (a << 24u);
}
"#,
            Self::ColorWash => r#"
@group(0) @binding(0) var<storage, read_write> pixels: array<u32>;
@group(0) @binding(1) var<uniform> params: vec4<f32>;
@group(0) @binding(2) var<uniform> extra: array<vec4<f32>, 4>;

@compute @workgroup_size(8, 8, 1)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    let w = u32(params.x);
    let h = u32(params.y);
    if (gid.x >= w || gid.y >= h) { return; }
    let idx = gid.y * w + gid.x;
    let px = pixels[idx];
    let src = vec3<f32>(
        f32(px & 255u) / 255.0,
        f32((px >> 8u) & 255u) / 255.0,
        f32((px >> 16u) & 255u) / 255.0,
    );
    let a = (px >> 24u) & 255u;
    let tint = extra[0].xyz;
    let m = clamp(params.w * extra[0].w * 0.5, 0.0, 1.0);
    let out = mix(src, tint, m);
    let nr = u32(clamp(out.x, 0.0, 1.0) * 255.0);
    let ng = u32(clamp(out.y, 0.0, 1.0) * 255.0);
    let nb = u32(clamp(out.z, 0.0, 1.0) * 255.0);
    pixels[idx] = nr | (ng << 8u) | (nb << 16u) | (a << 24u);
}
"#,
        }
    }
}

/// Membuat node klip efek shader WGSL berbasis `RonaBody::ShaderEffect`.
pub fn new_shader_effect_clip(preset: ShaderStarterPreset, duration: f64) -> Rona {
    let mut node = Rona::new(
        RonaKind::Clip,
        preset.label(),
        RonaBody::ShaderEffect {
            name: preset.label().to_string(),
            source: rona_core::ShaderSource::wgsl(preset.wgsl()),
            uniforms: preset.default_uniforms(),
            mix: 1.0,
            requires: Vec::new(),
        },
    )
    .with_timing(RonaTiming {
        start: 0.0,
        duration: Some(duration.max(0.2)),
        ..Default::default()
    });
    node.inputs = preset.default_inputs();
    node
}

/// Membuat node klip Adjustment Layer berbasis `RonaBody::Adjustment`.
pub fn new_adjustment_clip(name: impl Into<String>, duration: f64) -> Rona {
    Rona::new(RonaKind::Clip, name, RonaBody::Adjustment).with_timing(RonaTiming {
        start: 0.0,
        duration: Some(duration.max(0.2)),
        ..Default::default()
    })
}

/// Membuat node klip video/elemen berbasis `Rona`.
pub fn new_video_clip(name: impl Into<String>, asset_id: Option<Uuid>, duration: f64) -> Rona {
    let name_s = name.into();
    Rona::new(
        RonaKind::Clip,
        name_s,
        RonaBody::Video {
            asset_id,
            src: Bindable::Static(String::new()),
            width: 1080.0,
            height: 1920.0,
            fit: Default::default(),
            in_point: 0.0,
            speed: 1.0,
            volume: 1.0,
            muted: false,
            reversed: false,
            loop_media: false,
            freeze_frame: None,
        },
    )
    .with_timing(RonaTiming {
        start: 0.0,
        duration: Some(duration.max(0.1)),
        ..Default::default()
    })
}

/// Membuat node klip audio berbasis `Rona`.
pub fn new_audio_clip(name: impl Into<String>, asset_id: Option<Uuid>, duration: f64) -> Rona {
    Rona::new(
        RonaKind::Audio,
        name,
        RonaBody::Audio {
            asset_id,
            src: Bindable::Static(String::new()),
            in_point: 0.0,
            speed: 1.0,
            volume: 1.0,
            muted: false,
            fade_in: 0.0,
            fade_out: 0.0,
            pan: 0.0,
            loop_media: false,
        },
    )
    .with_timing(RonaTiming {
        start: 0.0,
        duration: Some(duration.max(0.1)),
        ..Default::default()
    })
}

/// Membuat node klip teks berbasis `Rona`.
pub fn new_text_clip(text: impl Into<String>, body: RonaBody, duration: f64) -> Rona {
    let text_s = text.into();
    let label: String = text_s.lines().next().unwrap_or("Teks").chars().take(24).collect();
    let final_body = match body {
        RonaBody::Text(mut doc) => {
            doc.set_plain_text(text_s);
            RonaBody::Text(doc)
        }
        other => other,
    };

    Rona::new(
        RonaKind::Text,
        if label.is_empty() {
            "Teks".to_string()
        } else {
            label
        },
        final_body,
    )
    .with_timing(RonaTiming {
        start: 0.0,
        duration: Some(duration.max(0.1)),
        ..Default::default()
    })
}

/// Mengambil waktu mulai klip (detik).
#[inline]
pub fn clip_start(clip: &Rona) -> f64 {
    clip.timing.start
}

/// Mengambil durasi klip (detik).
#[inline]
pub fn clip_duration(clip: &Rona) -> f64 {
    clip.timing.duration.unwrap_or(5.0)
}

#[inline]
/// Membuat node klip elemen `.rona` berbasis `RonaBody::ComponentRef`.
pub fn new_element_clip(name: impl Into<String>, element_id: Uuid, duration: f64) -> Rona {
    Rona::new(
        RonaKind::Clip,
        name,
        RonaBody::ComponentRef {
            target_id: element_id,
            package_rel_path: None,
            input_overrides: HashMap::new(),
        },
    )
    .with_timing(RonaTiming {
        start: 0.0,
        duration: Some(duration.max(0.1)),
        ..Default::default()
    })
}

pub fn clip_asset_id(clip: &Rona) -> Option<Uuid> {
    match &clip.body {
        RonaBody::Video { asset_id, .. }
        | RonaBody::Audio { asset_id, .. }
        | RonaBody::Image { asset_id, .. } => *asset_id,
        RonaBody::ComponentRef { target_id, .. } => Some(*target_id),
        _ => None,
    }
}

#[inline]
pub fn clip_in_point(clip: &Rona) -> f64 {
    match &clip.body {
        RonaBody::Video { in_point, .. } | RonaBody::Audio { in_point, .. } => *in_point,
        _ => 0.0,
    }
}

#[inline]
pub fn clip_speed(clip: &Rona) -> f64 {
    match &clip.body {
        RonaBody::Video { speed, .. } | RonaBody::Audio { speed, .. } => *speed,
        _ => 1.0,
    }
}

#[inline]
pub fn clip_volume(clip: &Rona) -> f32 {
    match &clip.body {
        RonaBody::Video { volume, .. } | RonaBody::Audio { volume, .. } => *volume,
        _ => 1.0,
    }
}

#[inline]
pub fn clip_muted(clip: &Rona) -> bool {
    if clip.audio.muted {
        return true;
    }
    match &clip.body {
        RonaBody::Video { muted, .. } | RonaBody::Audio { muted, .. } => *muted,
        _ => false,
    }
}

#[inline]
pub fn clip_reversed(clip: &Rona) -> bool {
    match &clip.body {
        RonaBody::Video { reversed, .. } => *reversed,
        _ => false,
    }
}

pub fn set_clip_in_point(clip: &mut Rona, val: f64) {
    match &mut clip.body {
        RonaBody::Video { in_point, .. } | RonaBody::Audio { in_point, .. } => {
            *in_point = val.max(0.0);
        }
        _ => {}
    }
}

pub fn set_clip_speed(clip: &mut Rona, val: f64) {
    match &mut clip.body {
        RonaBody::Video { speed, .. } | RonaBody::Audio { speed, .. } => {
            *speed = val.clamp(0.1, 10.0);
        }
        _ => {}
    }
}

pub fn set_clip_volume(clip: &mut Rona, val: f32) {
    match &mut clip.body {
        RonaBody::Video { volume, .. } | RonaBody::Audio { volume, .. } => {
            *volume = val.clamp(0.0, 2.0);
        }
        _ => {}
    }
}

pub fn set_clip_muted(clip: &mut Rona, val: bool) {
    clip.audio.muted = val;
    match &mut clip.body {
        RonaBody::Video { muted, .. } | RonaBody::Audio { muted, .. } => *muted = val,
        _ => {}
    }
}

pub fn set_clip_reversed(clip: &mut Rona, val: bool) {
    if let RonaBody::Video { reversed, .. } = &mut clip.body {
        *reversed = val;
    }
}

/// Mengambil `(fade_in, fade_out, pan)` dari klip audio.
pub fn clip_audio_params(clip: &Rona) -> (f64, f64, f32) {
    if let RonaBody::Audio {
        fade_in,
        fade_out,
        pan,
        ..
    } = &clip.body
    {
        (*fade_in, *fade_out, *pan)
    } else {
        (0.0, 0.0, 0.0)
    }
}

pub fn set_audio_fade_and_pan(clip: &mut Rona, fade_in_val: f64, fade_out_val: f64, pan_val: f32) {
    if let RonaBody::Audio {
        fade_in,
        fade_out,
        pan,
        ..
    } = &mut clip.body
    {
        *fade_in = fade_in_val.max(0.0);
        *fade_out = fade_out_val.max(0.0);
        *pan = pan_val.clamp(-1.0, 1.0);
    }
}

/// Membuat node transisi berbasis `Rona`.
pub fn new_transition_clip(
    name: impl Into<String>,
    kind: TransitionKind,
    duration: f64,
    direction_deg: f32,
    easing: EasingKind,
) -> Rona {
    let dur = duration.clamp(0.15, 5.0);
    Rona::new(
        RonaKind::Transition,
        name,
        RonaBody::Transition {
            kind,
            duration: dur,
            direction_deg,
            easing,
            target_a: None,
            target_b: None,
            custom_wgsl: None,
            uniforms: HashMap::new(),
        },
    )
    .with_timing(RonaTiming {
        start: 0.0,
        duration: Some(dur),
        ..Default::default()
    })
}

#[derive(Debug, Clone)]
pub struct ActiveTransitionInfo {
    pub kind: TransitionKind,
    pub progress: f32,
    pub direction_deg: f32,
    pub clip_a_id: Option<Uuid>,
    pub clip_b_id: Option<Uuid>,
    pub start: f64,
    pub end: f64,
    pub custom_wgsl: Option<String>,
}

/// Mengecek transisi aktif pada Track Video (Track 1) di waktu `time` beserta ID klip sebelum (`target_a`) dan sesudah (`target_b`).
pub fn active_transition_info_at(
    workspace: &ReelWorkspace,
    time: f64,
) -> Option<ActiveTransitionInfo> {
    let video_track = workspace.primary_video_track_idx().and_then(|i| workspace.track(i))?;
    if !video_track.visible {
        return None;
    }
    for clip in &video_track.children {
        if !clip.visible {
            continue;
        }
        if let RonaBody::Transition {
            kind,
            duration,
            direction_deg,
            easing,
            target_a,
            target_b,
            custom_wgsl,
            ..
        } = &clip.body
        {
            let dur = clip.timing.duration.unwrap_or(*duration).max(0.01);
            if time >= clip.timing.start && time <= clip.timing.start + dur {
                let raw = ((time - clip.timing.start) / dur).clamp(0.0, 1.0) as f32;
                let progress = apply_easing(easing, raw);
                return Some(ActiveTransitionInfo {
                    kind: *kind,
                    progress,
                    direction_deg: *direction_deg,
                    clip_a_id: *target_a,
                    clip_b_id: *target_b,
                    start: clip.timing.start,
                    end: clip.timing.start + dur,
                    custom_wgsl: custom_wgsl.clone(),
                });
            }
        }
    }
    None
}

/// Mengecek transisi aktif pada Track Video (Track 1) di waktu `time` dan mengembalikan `(TransitionKind, progress_0_1, direction_deg)`.
pub fn active_transition_at(workspace: &ReelWorkspace, time: f64) -> Option<(TransitionKind, f32, f32)> {
    active_transition_info_at(workspace, time).map(|t| (t.kind, t.progress, t.direction_deg))
}

/// Memasang atau mengganti transisi pada batas antara `clip_a_id` dan `clip_b_id` di `cut_time`.
#[allow(clippy::too_many_arguments)]
pub fn set_boundary_transition(
    workspace: &mut ReelWorkspace,
    clip_a_id: Uuid,
    clip_b_id: Uuid,
    cut_time: f64,
    name: impl Into<String>,
    kind: TransitionKind,
    duration: f64,
    direction_deg: f32,
    easing: EasingKind,
) -> Option<Uuid> {
    let v_idx = workspace.primary_video_track_idx()?;
    let track = workspace.track_mut(v_idx)?;
    let dur_a = track
        .children
        .iter()
        .find(|c| c.id == clip_a_id)
        .map(clip_duration)
        .unwrap_or(duration);
    let dur_b = track
        .children
        .iter()
        .find(|c| c.id == clip_b_id)
        .map(clip_duration)
        .unwrap_or(duration);
    let max_dur = (dur_a.min(dur_b) * 0.9).max(0.15);
    let dur = duration.clamp(0.15, max_dur);

    track.children.retain(|c| {
        if let RonaBody::Transition {
            target_a,
            target_b,
            ..
        } = &c.body
        {
            let same_pair = *target_a == Some(clip_a_id) && *target_b == Some(clip_b_id);
            let same_seam = (c.timing.start + clip_duration(c) * 0.5 - cut_time).abs() < 0.05;
            !(same_pair || same_seam)
        } else {
            true
        }
    });

    let mut tr = new_transition_clip(name, kind, dur, direction_deg, easing);
    tr.timing.start = (cut_time - dur * 0.5).max(0.0);
    if let RonaBody::Transition {
        ref mut target_a,
        ref mut target_b,
        ..
    } = tr.body
    {
        *target_a = Some(clip_a_id);
        *target_b = Some(clip_b_id);
    }
    let id = tr.id;
    track.children.push(tr);
    Some(id)
}

/// Membaca nilai teks jika klip bertipe `RonaBody::Text`.
pub fn clip_text(clip: &Rona) -> Option<String> {
    if let RonaBody::Text(doc) = &clip.body {
        Some(doc.plain_text())
    } else {
        None
    }
}

/// Mengambil nilai input klip dari `ComponentRef.input_overrides` (atau fallback `clip.extra["input_values"]` / `clip.extra["param_values"]`).
pub fn clip_input_values(clip: &Rona) -> HashMap<String, serde_json::Value> {
    if let RonaBody::ComponentRef {
        input_overrides, ..
    } = &clip.body
    {
        if !input_overrides.is_empty() {
            return input_overrides.clone();
        }
    }
    clip.extra
        .get("input_values")
        .or_else(|| clip.extra.get("param_values"))
        .and_then(|v| serde_json::from_value(v.clone()).ok())
        .unwrap_or_default()
}

pub fn set_clip_input_value(clip: &mut Rona, key: &str, value: serde_json::Value) {
    if let RonaBody::ComponentRef {
        input_overrides, ..
    } = &mut clip.body
    {
        input_overrides.insert(key.to_string(), value);
        return;
    }
    let mut map = clip_input_values(clip);
    map.insert(key.to_string(), value);
    if let Ok(v) = serde_json::to_value(map) {
        clip.extra.insert("input_values".to_string(), v);
    }
}

/// Mengevaluasi seluruh properti animasi `EvalTransform` klip pada waktu timeline tertentu.
pub fn eval_clip_anim(clip: &Rona, timeline_time: f64) -> EvalTransform {
    let dur = clip_duration(clip);
    let local_t = (timeline_time - clip.timing.start).clamp(0.0, dur);
    let base = EvalTransform {
        x: clip.placement.x,
        y: clip.placement.y,
        scale_x: clip.placement.scale_x,
        scale_y: clip.placement.scale_y,
        rotation_deg: clip.placement.rotation_deg,
        skew_x: clip.placement.skew_x,
        skew_y: clip.placement.skew_y,
        anchor_x: clip.placement.anchor_x,
        anchor_y: clip.placement.anchor_y,
        opacity: clip.style.opacity.clamp(0.0, 1.0),
        volume: Some(clip_volume(clip)),
        ..Default::default()
    };
    eval_animation(&clip.anim, local_t, dur, &base)
}

/// Mengevaluasi `(scale, position_x, position_y, opacity)` klip pada waktu timeline tertentu.
pub fn eval_clip_transform(clip: &Rona, timeline_time: f64) -> (f32, f32, f32, f32) {
    let tf = eval_clip_anim(clip, timeline_time);
    (tf.scale_x, tf.x, tf.y, tf.opacity)
}

/// Mengevaluasi warna RGB teranimasi dari `clip.anim` pada waktu timeline tertentu.
pub fn eval_clip_color(clip: &Rona, timeline_time: f64) -> Option<[u8; 3]> {
    if clip.anim.keyframes.is_empty() {
        return None;
    }
    let dur = clip_duration(clip);
    let local_t = (timeline_time - clip.timing.start).clamp(0.0, dur);
    let tf = eval_animation(&clip.anim, local_t, dur, &EvalTransform::default());
    let hex = tf.color?;
    let [r, g, b, _] = parse_hex_rgba(&hex)?;
    Some([r, g, b])
}

pub fn has_clip_keyframe_near(clip: &Rona, local_t: f64) -> bool {
    clip.anim
        .keyframes
        .iter()
        .any(|k| (k.time - local_t).abs() <= 0.05)
}

pub fn set_keyframe_easing(clip: &mut Rona, local_t: f64, easing: EasingKind) -> bool {
    let dur = clip_duration(clip);
    let clamped_t = local_t.clamp(0.0, dur);
    if let Some(existing) = clip
        .anim
        .keyframes
        .iter_mut()
        .find(|k| (k.time - clamped_t).abs() <= 0.05)
    {
        existing.easing = easing;
        return true;
    }
    false
}

pub fn upsert_clip_keyframe(
    clip: &mut Rona,
    local_t: f64,
    scale: f32,
    pos_x: f32,
    pos_y: f32,
    opacity: f32,
) {
    let dur = clip_duration(clip);
    let clamped_t = local_t.clamp(0.0, dur);
    let rot = clip.placement.rotation_deg;
    let vol = clip_volume(clip);
    if let Some(existing) = clip
        .anim
        .keyframes
        .iter_mut()
        .find(|k| (k.time - clamped_t).abs() <= 0.05)
    {
        existing.set_f32(AnimProp::ScaleX, scale);
        existing.set_f32(AnimProp::ScaleY, scale);
        existing.set_f32(AnimProp::X, pos_x);
        existing.set_f32(AnimProp::Y, pos_y);
        existing.set_f32(AnimProp::RotationDeg, rot);
        existing.set_f32(AnimProp::Opacity, opacity);
        existing.set_f32(AnimProp::Volume, vol);
        return;
    }
    let default_color = match &clip.body {
        RonaBody::Text(doc) => Some(doc.fill.primary_hex().to_string()),
        _ => clip_input_values(clip)
            .get("color")
            .and_then(|v| v.as_str())
            .map(ToOwned::to_owned),
    };
    let mut kf = Keyframe::at(clamped_t)
        .with_f32(AnimProp::X, pos_x)
        .with_f32(AnimProp::Y, pos_y)
        .with_f32(AnimProp::ScaleX, scale)
        .with_f32(AnimProp::ScaleY, scale)
        .with_f32(AnimProp::RotationDeg, rot)
        .with_f32(AnimProp::Opacity, opacity)
        .with_f32(AnimProp::Volume, vol)
        .with_easing(EasingKind::EaseInOut);
    if let Some(col) = default_color {
        kf.set_color(AnimProp::Color, col);
    }
    clip.anim.keyframes.push(kf);
    clip.anim.keyframes.sort_by(|a, b| a.time.total_cmp(&b.time));
}

pub fn upsert_clip_color_keyframe(clip: &mut Rona, local_t: f64, hex: &str) {
    let dur = clip_duration(clip);
    let clamped_t = local_t.clamp(0.0, dur);
    if let Some(existing) = clip
        .anim
        .keyframes
        .iter_mut()
        .find(|k| (k.time - clamped_t).abs() <= 0.05)
    {
        existing.set_color(AnimProp::Color, hex);
        return;
    }
    let (s, px, py, op) = eval_clip_transform(clip, clip.timing.start + clamped_t);
    let kf = Keyframe::at(clamped_t)
        .with_f32(AnimProp::X, px)
        .with_f32(AnimProp::Y, py)
        .with_f32(AnimProp::ScaleX, s)
        .with_f32(AnimProp::ScaleY, s)
        .with_f32(AnimProp::Opacity, op)
        .with_color(AnimProp::Color, hex)
        .with_easing(EasingKind::EaseInOut);
    clip.anim.keyframes.push(kf);
    clip.anim.keyframes.sort_by(|a, b| a.time.total_cmp(&b.time));
}

pub fn remove_clip_keyframe_near(clip: &mut Rona, local_t: f64) -> bool {
    let before = clip.anim.keyframes.len();
    clip.anim
        .keyframes
        .retain(|k| (k.time - local_t).abs() > 0.05);
    clip.anim.keyframes.len() != before
}

/// Memeriksa apakah klip memiliki minimal satu keyframe untuk properti `prop`.
pub fn has_prop_keyframes(clip: &Rona, prop: &AnimProp) -> bool {
    clip.anim.keyframes.iter().any(|k| k.values.contains_key(prop))
}

/// Memperbarui atau menyisipkan keyframe hanya untuk satu `AnimProp` pada `local_t`
/// tanpa memicu auto-keyframe pada properti lain.
pub fn upsert_prop_keyframe(clip: &mut Rona, local_t: f64, prop: AnimProp, val: f32) {
    let dur = clip_duration(clip);
    let clamped_t = local_t.clamp(0.0, dur);
    if let Some(existing) = clip
        .anim
        .keyframes
        .iter_mut()
        .find(|k| (k.time - clamped_t).abs() <= 0.05)
    {
        existing.set_f32(prop, val);
        return;
    }
    let kf = Keyframe::at(clamped_t)
        .with_f32(prop, val)
        .with_easing(EasingKind::EaseInOut);
    clip.anim.keyframes.push(kf);
    clip.anim.keyframes.sort_by(|a, b| a.time.total_cmp(&b.time));
}

/// Mengembalikan `(prev_local_t, is_active_here, next_local_t)` untuk satu properti `AnimProp`.
pub fn prop_keyframe_nav(
    clip: &Rona,
    local_t: f64,
    prop: &AnimProp,
) -> (Option<f64>, bool, Option<f64>) {
    let mut prev = None;
    let mut active = false;
    let mut next = None;
    for k in &clip.anim.keyframes {
        if !k.values.contains_key(prop) {
            continue;
        }
        if (k.time - local_t).abs() <= 0.05 {
            active = true;
        } else if k.time < local_t - 0.05 {
            if prev.is_none_or(|p| k.time > p) {
                prev = Some(k.time);
            }
        } else if k.time > local_t + 0.05 && next.is_none_or(|n| k.time < n) {
            next = Some(k.time);
        }
    }
    (prev, active, next)
}

/// Toggle keyframe untuk satu properti `AnimProp` pada waktu lokal `local_t`.
pub fn toggle_clip_prop_keyframe(clip: &mut Rona, local_t: f64, prop: AnimProp, val: f32) {
    let dur = clip_duration(clip);
    let clamped_t = local_t.clamp(0.0, dur);
    if let Some(idx) = clip
        .anim
        .keyframes
        .iter()
        .position(|k| (k.time - clamped_t).abs() <= 0.05)
    {
        if clip.anim.keyframes[idx].values.contains_key(&prop) {
            clip.anim.keyframes[idx].values.remove(&prop);
            if clip.anim.keyframes[idx].values.is_empty() {
                clip.anim.keyframes.remove(idx);
            }
        } else {
            clip.anim.keyframes[idx].set_f32(prop, val);
        }
        return;
    }
    let kf = Keyframe::at(clamped_t)
        .with_f32(prop, val)
        .with_easing(EasingKind::EaseInOut);
    clip.anim.keyframes.push(kf);
    clip.anim.keyframes.sort_by(|a, b| a.time.total_cmp(&b.time));
}

/// Mengembalikan kecepatan efektif klip pada waktu timeline `timeline_time` (mendukung kurva Speed Ramp).
pub fn clip_speed_at(clip: &Rona, timeline_time: f64) -> f64 {
    let dur = clip_duration(clip);
    let local_t = (timeline_time - clip.timing.start).clamp(0.0, dur);
    rona_core::eval_speed_at(&clip.anim, local_t, clip_speed(clip))
}

/// Menerapkan preset Speed Ramp (`Normal`, `Montage`, `Hero`, `Bullet`, `FlashIn`, `FlashOut`) pada klip.
pub fn apply_speed_ramp_preset(clip: &mut Rona, preset: rona_core::SpeedRampPreset) {
    // Hapus keyframe AnimProp::Speed sebelumnya
    for kf in &mut clip.anim.keyframes {
        kf.values.remove(&AnimProp::Speed);
    }
    clip.anim.keyframes.retain(|kf| !kf.values.is_empty());

    let pts = preset.control_points();
    if pts.is_empty() {
        set_clip_speed(clip, 1.0);
        return;
    }
    let dur = clip_duration(clip).max(0.2);
    for &(norm_t, spd) in pts {
        let local_t = (norm_t.clamp(0.0, 1.0) * dur).clamp(0.0, dur);
        upsert_prop_keyframe(clip, local_t, AnimProp::Speed, spd.clamp(0.1, 8.0));
    }
    set_clip_speed(clip, 1.0);
}

pub fn clip_source_timestamp(clip: &Rona, timeline_time: f64) -> f64 {
    let dur = clip_duration(clip);
    let offset = (timeline_time - clip.timing.start).clamp(0.0, dur);
    let in_pt = clip_in_point(clip);
    let spd = clip_speed(clip);
    if clip_reversed(clip) {
        let rel = rona_core::integrate_speed_curve(&clip.anim, (dur - offset).max(0.0), spd);
        in_pt + rel
    } else {
        let rel = rona_core::integrate_speed_curve(&clip.anim, offset, spd);
        in_pt + rel
    }
}

pub fn clip_contains_time(clip: &Rona, timeline_time: f64) -> bool {
    let dur = clip_duration(clip);
    timeline_time >= clip.timing.start && timeline_time < (clip.timing.start + dur)
}

impl ReelWorkspace {
    pub fn tracks(&self) -> &[Rona] {
        &self.root.children
    }

    /// Mengembalikan indeks track Video utama (pertama dengan `TrackKind::Video`).
    pub fn primary_video_track_idx(&self) -> Option<usize> {
        self.root
            .children
            .iter()
            .position(|t| track_kind(t) == TrackKind::Video)
    }

    /// Mengembalikan indeks track Overlay/Teks utama (pertama dengan `TrackKind::Text`).
    pub fn primary_overlay_track_idx(&self) -> Option<usize> {
        self.root
            .children
            .iter()
            .position(|t| track_kind(t) == TrackKind::Text)
    }

    /// Mengembalikan indeks track Audio utama (pertama dengan `TrackKind::Audio`).
    pub fn primary_audio_track_idx(&self) -> Option<usize> {
        self.root
            .children
            .iter()
            .position(|t| track_kind(t) == TrackKind::Audio)
    }

    /// Mengembalikan indeks track Adjustment pertama (jika ada).
    pub fn primary_adjustment_track_idx(&self) -> Option<usize> {
        self.root
            .children
            .iter()
            .position(|t| track_kind(t) == TrackKind::Adjustment)
    }

    pub fn track_kind_at(&self, track_idx: usize) -> Option<TrackKind> {
        self.track(track_idx).map(track_kind)
    }

    pub fn is_video_track(&self, track_idx: usize) -> bool {
        self.track_kind_at(track_idx) == Some(TrackKind::Video)
    }

    pub fn is_audio_track(&self, track_idx: usize) -> bool {
        self.track_kind_at(track_idx) == Some(TrackKind::Audio)
    }

    pub fn is_overlay_track(&self, track_idx: usize) -> bool {
        matches!(
            self.track_kind_at(track_idx),
            Some(TrackKind::Text | TrackKind::Adjustment)
        )
    }

    /// Menyelaraskan `z_index` seluruh track agar urutan atas-ke-bawah di timeline selalu identik
    /// dengan urutan komposit depan-ke-belakang di `evaluate_rona` (track paling atas = z_index tertinggi).
    pub fn sync_track_z_indices(&mut self) {
        let total = self.root.children.len() as i32;
        for (idx, tr) in self.root.children.iter_mut().enumerate() {
            tr.placement.z_index = (total - idx as i32) * 10;
            for child in &mut tr.children {
                if matches!(child.body, RonaBody::Transition { .. }) && child.placement.z_index >= 10 {
                    child.placement.z_index = 1;
                }
            }
        }
    }

    /// Menambahkan track baru pada posisi z-order yang sesuai dengan `TrackKind`, lalu mengembalikan indeks barunya.
    pub fn add_track(&mut self, name: impl Into<String>, kind: TrackKind) -> usize {
        let insert_idx = match kind {
            TrackKind::Adjustment | TrackKind::Text => 0,
            TrackKind::Video => self
                .primary_video_track_idx()
                .unwrap_or(self.root.children.len()),
            TrackKind::Audio => self.root.children.len(),
        };
        let track = make_track(name, kind, 0);
        self.root.children.insert(insert_idx, track);
        if self.selected_track >= insert_idx {
            self.selected_track = (self.selected_track + 1).min(self.root.children.len() - 1);
        }
        self.sync_track_z_indices();
        insert_idx
    }

    /// Menghapus track pada `track_idx`. Melindungi track Video terakhir agar proyek tetap valid.
    pub fn remove_track(&mut self, track_idx: usize) -> bool {
        let Some(kind) = self.track_kind_at(track_idx) else {
            return false;
        };
        if kind == TrackKind::Video {
            let video_count = self
                .root
                .children
                .iter()
                .filter(|t| track_kind(t) == TrackKind::Video)
                .count();
            if video_count <= 1 {
                return false;
            }
        }
        let removed = self.root.children.remove(track_idx);
        if let Some(sel_id) = self.selected_clip_id {
            if removed.children.iter().any(|c| c.id == sel_id) {
                self.selected_clip_id = None;
            }
        }
        if self.root.children.is_empty() {
            self.selected_track = 0;
        } else if self.selected_track == track_idx {
            self.selected_track = track_idx.min(self.root.children.len() - 1);
        } else if self.selected_track > track_idx {
            self.selected_track -= 1;
        }
        self.sync_track_z_indices();
        self.recalculate_duration();
        true
    }

    pub fn toggle_track_visible(&mut self, track_idx: usize) -> bool {
        if let Some(tr) = self.root.children.get_mut(track_idx) {
            tr.visible = !tr.visible;
            true
        } else {
            false
        }
    }

    pub fn toggle_track_locked(&mut self, track_idx: usize) -> bool {
        if let Some(tr) = self.root.children.get_mut(track_idx) {
            tr.locked = !tr.locked;
            true
        } else {
            false
        }
    }

    pub fn toggle_track_solo(&mut self, track_idx: usize) -> bool {
        if let Some(tr) = self.root.children.get_mut(track_idx) {
            true
        } else {
            false
        }
    }

    /// Memindahkan klip antar track sekaligus mengatur `timing.start`.
    pub fn move_clip_to_track(
        &mut self,
        from_track: usize,
        clip_id: Uuid,
        to_track: usize,
        new_start: f64,
    ) -> bool {
        if from_track >= self.root.children.len() || to_track >= self.root.children.len() {
            return false;
        }
        if from_track == to_track {
            return self.move_clip(from_track, clip_id, new_start);
        }
        let pos = self.root.children[from_track]
            .children
            .iter()
            .position(|c| c.id == clip_id);
        let Some(pos) = pos else {
            return false;
        };
        let mut clip = self.root.children[from_track].children.remove(pos);
        clip.timing.start = new_start.max(0.0);
        self.root.children[to_track].children.push(clip);
        if self.selected_clip_id == Some(clip_id) {
            self.selected_track = to_track;
        }
        if self.primary_video_track_idx() == Some(from_track)
            || self.primary_video_track_idx() == Some(to_track)
        {
            self.pack_video_track();
        }
        self.recalculate_duration();
        true
    }

    /// Menggabungkan satu atau lebih klip (lintas maupun sesama track) menjadi satu Compound Clip / Pre-Comp.
    /// Mengembalikan `(target_track_idx, compound_clip_id)` jika berhasil.
    pub fn create_compound_clip(
        &mut self,
        clip_ids: &[Uuid],
        name: impl Into<String>,
    ) -> Option<(usize, Uuid)> {
        if clip_ids.is_empty() {
            return None;
        }
        let mut unique_ids: Vec<Uuid> = Vec::new();
        for &id in clip_ids {
            if !unique_ids.contains(&id) {
                unique_ids.push(id);
            }
        }
        // Only clips on the same non-Video track can be grouped into a Compound Clip.
        let mut source_track_idx: Option<usize> = None;
        for &id in &unique_ids {
            let (ti, _) = self.find_clip(id)?;
            if track_kind(&self.root.children[ti]) == TrackKind::Video {
                return None;
            }
            if let Some(prev) = source_track_idx {
                if prev != ti {
                    return None;
                }
            } else {
                source_track_idx = Some(ti);
            }
        }

        let mut collected: Vec<(usize, TrackKind, i32, Rona)> = Vec::new();
        for (t_idx, tr) in self.root.children.iter().enumerate() {
            let kind = track_kind(tr);
            let z = tr.placement.z_index;
            for clip in &tr.children {
                if unique_ids.contains(&clip.id)
                    && !matches!(clip.body, RonaBody::Transition { .. })
                {
                    collected.push((t_idx, kind, z, clip.clone()));
                }
            }
        }
        if collected.is_empty() {
            return None;
        }

        let min_start = collected
            .iter()
            .map(|(_, _, _, c)| c.timing.start)
            .fold(f64::INFINITY, f64::min);
        let max_end = collected
            .iter()
            .map(|(_, _, _, c)| c.timing.start + clip_duration(c))
            .fold(0.0_f64, f64::max);
        let comp_dur = (max_end - min_start).max(0.2);

        let removed_ids: Vec<Uuid> = collected.iter().map(|(_, _, _, c)| c.id).collect();
        let primary_v = self.primary_video_track_idx();
        let mut touched_primary_video = false;
        for (t_idx, tr) in self.root.children.iter_mut().enumerate() {
            let before = tr.children.len();
            tr.children.retain(|c| !removed_ids.contains(&c.id));
            if tr.children.len() != before && primary_v == Some(t_idx) {
                touched_primary_video = true;
            }
        }

        let mut children: Vec<Rona> = Vec::with_capacity(collected.len());
        for (_, kind, tr_z, mut clip) in collected {
            clip.timing.start = (clip.timing.start - min_start).max(0.0);
            clip.placement.z_index = tr_z;
            if let Ok(val) = serde_json::to_value(kind) {
                clip.extra.insert(EXTRA_COMPOUND_SRC_KIND.to_string(), val);
            }
            children.push(clip);
        }

        let mut comp = Rona::new(RonaKind::Group, name, RonaBody::Empty).with_timing(RonaTiming {
            start: min_start.max(0.0),
            duration: Some(comp_dur),
            ..Default::default()
        });
        comp.children = children;
        let comp_id = comp.id;

        let target_track = source_track_idx.unwrap_or_else(|| {
            self.primary_overlay_track_idx()
                .unwrap_or_else(|| self.add_track("Overlay", TrackKind::Text))
        });
        if let Some(tr) = self.root.children.get_mut(target_track) {
            tr.children.push(comp);
        }
        if touched_primary_video {
            self.pack_video_track();
        }
        self.selected_track = target_track;
        self.selected_clip_id = Some(comp_id);
        self.recalculate_duration();
        Some((target_track, comp_id))
    }

    /// Menguraikan Compound Clip kembali ke klip-klip aslinya pada track yang sesuai.
    pub fn ungroup_compound_clip(&mut self, track_idx: usize, clip_id: Uuid) -> Option<Vec<Uuid>> {
        let tr = self.root.children.get_mut(track_idx)?;
        let pos = tr
            .children
            .iter()
            .position(|c| c.id == clip_id && is_compound_clip(c))?;
        let comp = tr.children.remove(pos);
        let base_start = comp.timing.start;
        let mut restored_ids = Vec::with_capacity(comp.children.len());
        let mut first_target: Option<(usize, Uuid)> = None;
        let mut touched_primary_video = false;

        for mut child in comp.children {
            let src_kind = child
                .extra
                .remove(EXTRA_COMPOUND_SRC_KIND)
                .and_then(|v| serde_json::from_value::<TrackKind>(v).ok());
            child.timing.start = (base_start + child.timing.start).max(0.0);
            let target_idx = match src_kind {
                Some(TrackKind::Video) => self.primary_video_track_idx().unwrap_or(track_idx),
                Some(TrackKind::Audio) => self.primary_audio_track_idx().unwrap_or(track_idx),
                Some(TrackKind::Adjustment) => {
                    self.primary_adjustment_track_idx().unwrap_or(track_idx)
                }
                Some(TrackKind::Text) => self.primary_overlay_track_idx().unwrap_or(track_idx),
                None => track_idx,
            };
            let cid = child.id;
            if self.primary_video_track_idx() == Some(target_idx) {
                touched_primary_video = true;
            }
            if let Some(dest) = self.root.children.get_mut(target_idx) {
                dest.children.push(child);
                restored_ids.push(cid);
                if first_target.is_none() {
                    first_target = Some((target_idx, cid));
                }
            }
        }

        if touched_primary_video {
            self.pack_video_track();
        }
        if let Some((t_idx, cid)) = first_target {
            self.selected_track = t_idx;
            self.selected_clip_id = Some(cid);
        } else {
            self.selected_clip_id = None;
        }
        self.recalculate_duration();
        Some(restored_ids)
    }

    pub fn tracks_mut(&mut self) -> &mut Vec<Rona> {
        &mut self.root.children
    }

    pub fn track(&self, idx: usize) -> Option<&Rona> {
        self.root.children.get(idx)
    }

    pub fn track_mut(&mut self, idx: usize) -> Option<&mut Rona> {
        self.root.children.get_mut(idx)
    }

    pub fn duration(&self) -> f64 {
        self.root.timing.duration.unwrap_or(15.0)
    }

    pub fn fps(&self) -> u32 {
        self.root.canvas.as_ref().map_or(30, |c| c.fps)
    }

    /// Memindahkan urutan track ke atas (`delta < 0`) atau ke bawah (`delta > 0`) dan menyinkronkan z-index.
    pub fn move_track(&mut self, track_idx: usize, delta: isize) -> Option<usize> {
        let len = self.root.children.len();
        if track_idx >= len || delta == 0 {
            return None;
        }
        let target = track_idx as isize + delta;
        if target < 0 || target >= len as isize {
            return None;
        }
        let new_idx = target as usize;
        self.root.children.swap(track_idx, new_idx);
        let total = self.root.children.len();
        for (i, tr) in self.root.children.iter_mut().enumerate() {
            tr.placement.z_index = ((total - i) as i32) * 10;
        }
        if self.selected_track == track_idx {
            self.selected_track = new_idx;
        } else if self.selected_track == new_idx {
            self.selected_track = track_idx;
        }
        Some(new_idx)
    }

    pub fn find_clip(&self, clip_id: Uuid) -> Option<(usize, &Rona)> {
        fn find_in_slice(nodes: &[Rona], id: Uuid) -> Option<&Rona> {
            for c in nodes {
                if c.id == id {
                    return Some(c);
                }
                if is_compound_clip(c) {
                    if let Some(hit) = find_in_slice(&c.children, id) {
                        return Some(hit);
                    }
                }
            }
            None
        }
        self.root
            .children
            .iter()
            .enumerate()
            .find_map(|(t_idx, t)| find_in_slice(&t.children, clip_id).map(|c| (t_idx, c)))
    }

    pub fn find_clip_mut(&mut self, clip_id: Uuid) -> Option<(usize, &mut Rona)> {
        fn find_in_slice_mut(nodes: &mut [Rona], id: Uuid) -> Option<&mut Rona> {
            for c in nodes {
                if c.id == id {
                    return Some(c);
                }
                if is_compound_clip(c) {
                    if let Some(hit) = find_in_slice_mut(&mut c.children, id) {
                        return Some(hit);
                    }
                }
            }
            None
        }
        self.root.children.iter_mut().enumerate().find_map(|(t_idx, t)| {
            find_in_slice_mut(&mut t.children, clip_id).map(|c| (t_idx, c))
        })
    }

    /// Menghitung ulang total durasi dari semua klip di seluruh track.
    pub fn recalculate_duration(&mut self) -> f64 {
        let max_end = self
            .root
            .children
            .iter()
            .flat_map(|t| t.children.iter())
            .map(|c| c.timing.start + clip_duration(c))
            .fold(0.0, f64::max);
        let dur = max_end.max(5.0);
        self.root.timing.duration = Some(dur);
        dur
    }

    /// Menambahkan klip `Rona` ke track tertentu.
    pub fn add_clip(&mut self, track_idx: usize, mut clip: Rona) -> Uuid {
        if let Some(track) = self.root.children.get_mut(track_idx) {
            if track.children.is_empty() {
                clip.timing.start = 0.0;
            } else {
                let last_end = track
                    .children
                    .iter()
                    .map(|c| c.timing.start + clip_duration(c))
                    .fold(0.0, f64::max);
                clip.timing.start = last_end;
            }
            let clip_id = clip.id;
            track.children.push(clip);
            self.recalculate_duration();
            clip_id
        } else {
            Uuid::nil()
        }
    }

    /// Membagi klip pada titik waktu `split_time`.
    pub fn split_clip(
        &mut self,
        track_idx: usize,
        clip_id: Uuid,
        split_time: f64,
    ) -> Result<(Uuid, Uuid), String> {
        let track = self
            .root
            .children
            .get_mut(track_idx)
            .ok_or_else(|| "Track tidak ditemukan".to_string())?;

        let clip_pos = track
            .children
            .iter()
            .position(|c| c.id == clip_id)
            .ok_or_else(|| "Klip tidak ditemukan".to_string())?;

        let original = &track.children[clip_pos];
        let orig_dur = clip_duration(original);
        if split_time <= original.timing.start
            || split_time >= (original.timing.start + orig_dur)
        {
            return Err("Titik pisah berada di luar durasi klip".to_string());
        }

        let left_duration = split_time - original.timing.start;
        let right_duration = orig_dur - left_duration;
        let right_in_point = clip_in_point(original) + rona_core::integrate_speed_curve(&original.anim, left_duration, clip_speed(original));

        let mut left_clip = original.clone();
        left_clip.timing.duration = Some(left_duration);

        let mut right_clip = original.clone();
        right_clip.id = Uuid::new_v4();
        right_clip.name = format!("{}_part2", original.name);
        right_clip.timing.start = split_time;
        right_clip.timing.duration = Some(right_duration);
        right_clip.anim.keyframes.clear();
        set_clip_in_point(&mut right_clip, right_in_point);

        let left_id = left_clip.id;
        let right_id = right_clip.id;

        track.children[clip_pos] = left_clip;
        track.children.insert(clip_pos + 1, right_clip);
        self.recalculate_duration();

        Ok((left_id, right_id))
    }

    /// Menyelaraskan ulang posisi transisi di Track 1 mengikuti celah antar-klip yang masih bersebelahan
    /// dan menghapus transisi yatim (orphaned) ketika klip target dihapus atau diurut ulang.
    fn align_track_transitions(visuals: &[Rona], transitions: Vec<Rona>, total_dur: f64) -> Vec<Rona> {
        let mut aligned = Vec::new();
        for mut tr in transitions {
            if tr.placement.z_index >= 10 {
                tr.placement.z_index = 1;
            }
            let (target_a, target_b, tr_dur) = match &tr.body {
                RonaBody::Transition {
                    target_a,
                    target_b,
                    duration,
                    ..
                } => (*target_a, *target_b, (*duration).max(0.05)),
                _ => continue,
            };
            match (target_a, target_b) {
                (Some(id_a), Some(id_b)) => {
                    if let Some(pair) = visuals
                        .windows(2)
                        .find(|w| w[0].id == id_a && w[1].id == id_b)
                    {
                        let cut_time = pair[1].timing.start;
                        let max_dur = (clip_duration(&pair[0]).min(clip_duration(&pair[1])) * 0.9)
                            .max(0.15);
                        let clamped_dur = tr_dur.min(max_dur);
                        tr.timing.start = (cut_time - clamped_dur * 0.5).max(0.0);
                        tr.timing.duration = Some(clamped_dur);
                        if let RonaBody::Transition {
                            ref mut duration, ..
                        } = tr.body
                        {
                            *duration = clamped_dur;
                        }
                        aligned.push(tr);
                    }
                }
                _ => {
                    if visuals.len() >= 2 && tr.timing.start < total_dur {
                        aligned.push(tr);
                    }
                }
            }
        }
        aligned
    }

    /// Merapatkan semua klip Video & Image di Track 1 secara magnetik agar tidak ada celah kosong,
    /// sekaligus menyelaraskan/membersihkan node Transition yang terkait.
    pub fn pack_video_track(&mut self) {
        let Some(v_idx) = self.primary_video_track_idx() else {
            return;
        };
        if let Some(track) = self.root.children.get_mut(v_idx) {
            let mut visuals: Vec<Rona> = Vec::new();
            let mut transitions: Vec<Rona> = Vec::new();
            let mut others: Vec<Rona> = Vec::new();
            for c in track.children.drain(..) {
                if matches!(c.body, RonaBody::Video { .. } | RonaBody::Image { .. }) {
                    visuals.push(c);
                } else if matches!(c.body, RonaBody::Transition { .. }) {
                    transitions.push(c);
                } else {
                    others.push(c);
                }
            }
            visuals.sort_by(|a, b| a.timing.start.total_cmp(&b.timing.start));
            let mut cursor = 0.0_f64;
            for v in &mut visuals {
                let dur = clip_duration(v);
                v.timing.start = cursor;
                cursor += dur;
            }
            let aligned_transitions = Self::align_track_transitions(&visuals, transitions, cursor);
            track.children.extend(visuals);
            track.children.extend(aligned_transitions);
            track.children.extend(others);
        }
    }

    /// Menghapus klip berdasarkan ID (termasuk membersihkan transisi yatim pada Track 1).
    pub fn delete_clip(&mut self, track_idx: usize, clip_id: Uuid) -> bool {
        let is_primary_video = self.primary_video_track_idx() == Some(track_idx);
        if let Some(track) = self.root.children.get_mut(track_idx) {
            let initial_len = track.children.len();
            track.children.retain(|c| {
                if c.id == clip_id {
                    return false;
                }
                if is_primary_video {
                    if let RonaBody::Transition {
                        target_a, target_b, ..
                    } = &c.body
                    {
                        if *target_a == Some(clip_id) || *target_b == Some(clip_id) {
                            return false;
                        }
                    }
                }
                true
            });
            if track.children.len() != initial_len {
                if is_primary_video {
                    self.pack_video_track();
                }
                self.recalculate_duration();
                return true;
            }
        }
        false
    }

    /// Menggandakan klip (Duplicate).
    pub fn duplicate_clip(&mut self, track_idx: usize, clip_id: Uuid) -> Option<Uuid> {
        let track = self.root.children.get_mut(track_idx)?;
        let clip_pos = track.children.iter().position(|c| c.id == clip_id)?;
        let original = track.children[clip_pos].clone();
        let orig_dur = clip_duration(&original);

        let new_id = Uuid::new_v4();
        let mut dup_clip = original.clone();
        dup_clip.id = new_id;
        dup_clip.name = format!("{}_copy", original.name);
        dup_clip.timing.start = original.timing.start + orig_dur;
        dup_clip.anim.keyframes.clear();

        track.children.insert(clip_pos + 1, dup_clip);
        if self.primary_video_track_idx() == Some(track_idx) {
            self.pack_video_track();
        }
        self.recalculate_duration();
        Some(new_id)
    }

    /// Menggeser posisi awal klip pada track (Track Video otomatis merapat ke klip sebelumnya).
    fn refit_compound_bounds(comp: &mut Rona, abs_starts: &[(Uuid, f64)]) {
        if comp.children.is_empty() {
            return;
        }
        let mut min_start = f64::INFINITY;
        let mut max_end = 0.0_f64;
        for c in &comp.children {
            let st = abs_starts
                .iter()
                .find(|(id, _)| *id == c.id)
                .map(|(_, s)| *s)
                .unwrap_or(comp.timing.start + c.timing.start)
                .max(0.0);
            let en = st + clip_duration(c);
            min_start = min_start.min(st);
            max_end = max_end.max(en);
        }
        let min_start = if min_start.is_finite() { min_start.max(0.0) } else { 0.0 };
        comp.timing.start = min_start;
        comp.timing.duration = Some((max_end - min_start).max(0.2));
        for c in &mut comp.children {
            let st = abs_starts
                .iter()
                .find(|(id, _)| *id == c.id)
                .map(|(_, s)| *s)
                .unwrap_or(min_start + c.timing.start)
                .max(0.0);
            c.timing.start = (st - min_start).max(0.0);
        }
    }

    pub fn move_clip(&mut self, track_idx: usize, clip_id: Uuid, new_start_time: f64) -> bool {
        let mut moved = false;
        if let Some(track) = self.root.children.get_mut(track_idx) {
            if let Some(clip) = track.children.iter_mut().find(|c| c.id == clip_id) {
                clip.timing.start = new_start_time.max(0.0);
                moved = true;
            } else {
                for comp in &mut track.children {
                    if is_compound_clip(comp) && comp.children.iter().any(|c| c.id == clip_id) {
                        let base = comp.timing.start;
                        let abs_starts: Vec<(Uuid, f64)> = comp
                            .children
                            .iter()
                            .map(|c| {
                                if c.id == clip_id {
                                    (c.id, new_start_time.max(0.0))
                                } else {
                                    (c.id, (base + c.timing.start).max(0.0))
                                }
                            })
                            .collect();
                        Self::refit_compound_bounds(comp, &abs_starts);
                        moved = true;
                        break;
                    }
                }
            }
        }
        if moved {
            if self.primary_video_track_idx() == Some(track_idx) {
                self.pack_video_track();
            }
            self.recalculate_duration();
        }
        moved
    }

    /// Memindahkan urutan klip Video/Image pada Track 1 ke indeks target lalu merapatkan posisi secara magnetik
    /// dan menyelaraskan/membersihkan transisi yatim.
    pub fn reorder_video_clip(&mut self, clip_id: Uuid, target_index: usize) -> bool {
        let Some(v_idx) = self.primary_video_track_idx() else {
            return false;
        };
        let Some(track) = self.root.children.get_mut(v_idx) else {
            return false;
        };
        let mut visuals: Vec<Rona> = Vec::new();
        let mut transitions: Vec<Rona> = Vec::new();
        let mut others: Vec<Rona> = Vec::new();
        for c in track.children.drain(..) {
            if matches!(c.body, RonaBody::Video { .. } | RonaBody::Image { .. }) {
                visuals.push(c);
            } else if matches!(c.body, RonaBody::Transition { .. }) {
                transitions.push(c);
            } else {
                others.push(c);
            }
        }
        visuals.sort_by(|a, b| a.timing.start.total_cmp(&b.timing.start));

        let Some(cur_idx) = visuals.iter().position(|c| c.id == clip_id) else {
            track.children.extend(visuals);
            track.children.extend(transitions);
            track.children.extend(others);
            return false;
        };

        let clip = visuals.remove(cur_idx);
        let insert_idx = target_index.min(visuals.len());
        visuals.insert(insert_idx, clip);

        let mut cursor = 0.0_f64;
        for v in &mut visuals {
            let dur = clip_duration(v);
            v.timing.start = cursor;
            cursor += dur;
        }
        let aligned_transitions = Self::align_track_transitions(&visuals, transitions, cursor);
        track.children.extend(visuals);
        track.children.extend(aligned_transitions);
        track.children.extend(others);
        self.recalculate_duration();
        true
    }

    /// Mengatur trim kiri/kanan klip pada track (Track Video otomatis merapat tanpa celah).
    pub fn trim_clip(
        &mut self,
        track_idx: usize,
        clip_id: Uuid,
        new_start_time: f64,
        new_duration: f64,
        new_in_point: f64,
    ) -> bool {
        let mut trimmed = false;
        if let Some(track) = self.root.children.get_mut(track_idx) {
            if let Some(clip) = track.children.iter_mut().find(|c| c.id == clip_id) {
                clip.timing.start = new_start_time.max(0.0);
                clip.timing.duration = Some(new_duration.max(0.2));
                set_clip_in_point(clip, new_in_point);
                trimmed = true;
            } else {
                for comp in &mut track.children {
                    if is_compound_clip(comp) && comp.children.iter().any(|c| c.id == clip_id) {
                        let base = comp.timing.start;
                        let abs_starts: Vec<(Uuid, f64)> = comp
                            .children
                            .iter()
                            .map(|c| {
                                if c.id == clip_id {
                                    (c.id, new_start_time.max(0.0))
                                } else {
                                    (c.id, (base + c.timing.start).max(0.0))
                                }
                            })
                            .collect();
                        if let Some(child) = comp.children.iter_mut().find(|c| c.id == clip_id) {
                            child.timing.duration = Some(new_duration.max(0.2));
                            set_clip_in_point(child, new_in_point);
                        }
                        Self::refit_compound_bounds(comp, &abs_starts);
                        trimmed = true;
                        break;
                    }
                }
            }
        }
        if trimmed {
            if self.primary_video_track_idx() == Some(track_idx) {
                self.pack_video_track();
            }
            self.recalculate_duration();
        }
        trimmed
    }

    /// Mencari klip video aktif pada titik waktu tertentu (menghormati `visible` dan `solo`).
    pub fn find_active_video_clip(&self, time: f64) -> Option<(&Rona, f64)> {
        let video_track = self
            .root
            .children
            .iter()
            .find(|t| track_kind(t) == TrackKind::Video)?;
        if !video_track.visible {
            return None;
        }
        for clip in &video_track.children {
            if !clip.visible {
                continue;
            }
            if matches!(clip.body, RonaBody::Video { .. } | RonaBody::Image { .. })
                && clip_contains_time(clip, time)
            {
                let src_time = clip_source_timestamp(clip, time);
                return Some((clip, src_time));
            }
        }
        None
    }

    /// Mengevaluasi seluruh proyek Reel pada waktu `time` via `rona_core::evaluate_rona`.
    pub fn evaluate_at(&self, time: f64) -> RenderPlan {
        evaluate_rona(&self.root, time, &self.input_values)
    }

    /// Menyimpan proyek Reel langsung ke file `.rona`.
    pub fn save_rona(&self, path: &Path) -> Result<(), RonaError> {
        self.save_rona_with_targets(path, vec![RonaTarget::Reel])
            .map(|_| ())
    }

    pub fn save_rona_with_targets(
        &self,
        path: &Path,
        targets: Vec<RonaTarget>,
    ) -> Result<rona_core::RonaManifest, RonaError> {
        self.save_rona_with_assets(path, targets, &HashMap::new())
    }

    pub fn save_rona_with_assets(
        &self,
        path: &Path,
        targets: Vec<RonaTarget>,
        asset_paths: &HashMap<Uuid, PathBuf>,
    ) -> Result<rona_core::RonaManifest, RonaError> {
        let mut save_root = self.root.clone();
        for inp in &mut save_root.inputs {
            if let Some(v) = self.input_values.get(&inp.key) {
                inp.default_value = v.clone();
            }
        }
        let mut pkg = RonaPackage::new(save_root);
        pkg.manifest.targets = targets;
        for (k, v) in &self.bundled_assets {
            pkg.assets.insert(k.clone(), v.clone());
        }
        bundle_media_tree_assets(&mut pkg.root, asset_paths, &mut pkg.assets);
        rona_render::FontRegistry::new().bundle_used_fonts(&mut pkg);
        core_save_rona(path, &pkg)?;
        Ok(pkg.manifest)
    }

    /// Memuat proyek Reel dari file `.rona`.
    pub fn load_rona(path: &Path) -> Result<Self, RonaError> {
        let pkg = core_load_rona(path)?;
        Ok(Self {
            root: pkg.root,
            current_time: 0.0,
            is_playing: false,
            is_looping: false,
            selected_track: 1,
            selected_clip_id: None,
            bundled_assets: pkg.assets,
            input_values: HashMap::new(),
            history: ReelHistory::default(),
        })
    }

    /// Mengambil snapshot keadaan dokumen saat ini untuk disimpan ke riwayat Undo/Redo.
    fn capture_snapshot(&self, label: impl Into<String>) -> ReelSnapshot {
        ReelSnapshot {
            label: label.into(),
            root: self.root.clone(),
            selected_track: self.selected_track,
            selected_clip_id: self.selected_clip_id,
        }
    }

    /// Memulihkan dokumen dan seleksi klip secara aman dari snapshot.
    fn restore_snapshot(&mut self, snap: ReelSnapshot) {
        self.root = snap.root;
        let track_count = self.root.children.len();
        if track_count == 0 {
            self.selected_track = 0;
            self.selected_clip_id = None;
        } else {
            self.selected_track = snap.selected_track.min(track_count - 1);
            if let Some(cid) = snap.selected_clip_id {
                if let Some((t_idx, _)) = self.find_clip(cid) {
                    self.selected_track = t_idx;
                    self.selected_clip_id = Some(cid);
                } else {
                    self.selected_clip_id = None;
                }
            } else {
                self.selected_clip_id = None;
            }
        }
        let max_dur = self.duration();
        if self.current_time > max_dur {
            self.current_time = max_dur;
        }
    }

    /// Menyimpan titik Undo diskrit sebelum melakukan mutasi proyek.
    pub fn push_undo(&mut self, label: impl Into<String>) {
        let snap = self.capture_snapshot(label);
        self.history.push(snap);
    }

    /// Menyimpan titik Undo dengan coalescing untuk aksi kontinu (slider/drag/typing).
    pub fn push_undo_coalesced(&mut self, label: impl Into<String>, coalesce_key: &str) {
        let snap = self.capture_snapshot(label);
        self.history.push_coalesced(snap, coalesce_key);
    }

    /// Mengurungkan perubahan terakhir dan mengembalikan label aksi yang diurungkan.
    pub fn undo(&mut self) -> Option<String> {
        let current = self.capture_snapshot("");
        let prev = self.history.undo(current)?;
        let label = prev.label.clone();
        self.restore_snapshot(prev);
        Some(label)
    }

    /// Mengulangi perubahan yang baru diurungkan dan mengembalikan label aksinya.
    pub fn redo(&mut self) -> Option<String> {
        let current = self.capture_snapshot("");
        let next = self.history.redo(current)?;
        let label = next.label.clone();
        self.restore_snapshot(next);
        Some(label)
    }

    pub fn can_undo(&self) -> bool {
        self.history.can_undo()
    }

    pub fn can_redo(&self) -> bool {
        self.history.can_redo()
    }

    pub fn undo_label(&self) -> Option<&str> {
        self.history.undo_label()
    }

    pub fn redo_label(&self) -> Option<&str> {
        self.history.redo_label()
    }

    pub fn clear_history(&mut self) {
        self.history.clear();
    }
}

/// Helper builder cepat untuk `TextBackground` dan `StrokeSpec` dari UI.
pub fn make_text_bg(color: &str, radius: f32) -> TextBackground {
    TextBackground {
        paint: Paint::Solid(color.to_string()),
        padding_x: 16.0,
        padding_y: 8.0,
        corner_radius: radius,
        mode: Default::default(),
    }
}

pub fn make_text_stroke(color: &str, width: f32) -> StrokeSpec {
    StrokeSpec {
        paint: Paint::Solid(color.to_string()),
        width,
        ..Default::default()
    }
}

pub fn make_text_shadow() -> DropShadow {
    DropShadow {
        color: "#000000AA".to_string(),
        offset_x: 2.0,
        offset_y: 2.0,
        blur: 4.0,
        spread: 0.0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rona_core::MotionPresetKind;

    #[test]
    fn rona_native_workspace_clip_lifecycle_and_rona_roundtrip() {
        let mut ws = ReelWorkspace::default();
        assert_eq!(ws.tracks().len(), 3);

        let v_id = ws.add_clip(1, new_video_clip("Intro.mp4", Some(Uuid::new_v4()), 4.0));
        assert_ne!(v_id, Uuid::nil());

        let (left_id, right_id) = ws.split_clip(1, v_id, 1.5).expect("split should succeed");
        assert_ne!(left_id, right_id);
        assert_eq!(ws.track(1).unwrap().children.len(), 2);

        let dup_id = ws.duplicate_clip(1, right_id).expect("dup should succeed");
        assert_eq!(ws.track(1).unwrap().children.len(), 3);
        assert!(ws.move_clip(1, dup_id, 50.0));
        // Magnetic track video: tidak boleh ada celah kosong, dup_id otomatis menempel di akhir klip sebelumnya
        let v_clips = &ws.track(1).unwrap().children;
        assert!((v_clips[2].timing.start - (v_clips[1].timing.start + clip_duration(&v_clips[1]))).abs() < 1e-6);
        assert!(ws.trim_clip(1, left_id, 0.0, 1.2, 0.2));

        let mut text_clip = new_text_clip("Halo Rona", default_text_body("Halo Rona"), 3.0);
        text_clip.anim.in_presets.push(rona_core::MotionPreset {
            kind: MotionPresetKind::PopIn,
            duration: 0.5,
            ..Default::default()
        });
        let t_id = ws.add_clip(0, text_clip);
        let (_, tc) = ws.find_clip_mut(t_id).unwrap();
        upsert_clip_keyframe(tc, 0.0, 1.0, 0.0, 0.0, 1.0);
        upsert_clip_keyframe(tc, 1.0, 1.5, 50.0, -20.0, 0.8);
        assert!(set_keyframe_easing(tc, 0.0, EasingKind::EaseOutBack));

        let (_, tc_ref) = ws.find_clip(t_id).unwrap();
        let tf = eval_clip_anim(tc_ref, 0.5);
        assert!(tf.scale_x > 1.0);

        let plan = ws.evaluate_at(0.5);
        assert!(!plan.items.is_empty());

        let tmp = std::env::temp_dir().join(format!("reel_ws_{}.rona", Uuid::new_v4()));
        ws.save_rona(&tmp).expect("save_rona should succeed");
        let loaded = ReelWorkspace::load_rona(&tmp).expect("load_rona should succeed");
        let _ = std::fs::remove_file(&tmp);

        assert_eq!(loaded.tracks().len(), 3);
        assert!(ws.delete_clip(1, dup_id));

        // Uji reorder_video_clip pada Track 1
        assert!(ws.reorder_video_clip(right_id, 0));
        let v_after = &ws.track(1).unwrap().children;
        assert_eq!(v_after[0].id, right_id);
        assert!((v_after[0].timing.start - 0.0).abs() < 1e-6);
        assert_eq!(v_after[1].id, left_id);
        assert!((v_after[1].timing.start - clip_duration(&v_after[0])).abs() < 1e-6);
    }

    #[test]
    fn workspace_undo_redo_restores_clips_and_selection() {
        let mut ws = ReelWorkspace::default();
        assert!(!ws.can_undo());
        assert!(!ws.can_redo());

        ws.push_undo("Tambah Klip Video");
        let cid = ws.add_clip(1, new_video_clip("Scene1.mp4", None, 4.0));
        ws.selected_track = 1;
        ws.selected_clip_id = Some(cid);
        assert_eq!(ws.track(1).unwrap().children.len(), 1);

        ws.push_undo("Potong Klip");
        let (_l, r) = ws.split_clip(1, cid, 2.0).expect("split ok");
        ws.selected_clip_id = Some(r);
        assert_eq!(ws.track(1).unwrap().children.len(), 2);
        assert_eq!(ws.undo_label(), Some("Potong Klip"));

        // Undo potong klip -> kembali ke 1 klip dengan seleksi cid
        assert_eq!(ws.undo().as_deref(), Some("Potong Klip"));
        assert_eq!(ws.track(1).unwrap().children.len(), 1);
        assert_eq!(ws.selected_clip_id, Some(cid));
        assert_eq!(ws.redo_label(), Some("Potong Klip"));

        // Undo tambah klip -> kembali kosong tanpa seleksi
        assert_eq!(ws.undo().as_deref(), Some("Tambah Klip Video"));
        assert_eq!(ws.track(1).unwrap().children.len(), 0);
        assert_eq!(ws.selected_clip_id, None);
        assert!(!ws.can_undo());

        // Redo 2x -> kembali ke 2 klip dengan seleksi r
        assert_eq!(ws.redo().as_deref(), Some("Tambah Klip Video"));
        assert_eq!(ws.track(1).unwrap().children.len(), 1);
        assert_eq!(ws.redo().as_deref(), Some("Potong Klip"));
        assert_eq!(ws.track(1).unwrap().children.len(), 2);
        assert_eq!(ws.selected_clip_id, Some(r));
        assert!(!ws.can_redo());
    }

    #[test]
    fn transition_z_index_stays_below_overlay_track() {
        let mut ws = ReelWorkspace::default();
        // Track 0 = Text/Overlay (z=30 or 20), Track 1 = Video (z=20 or 10)
        let v_idx = ws.primary_video_track_idx().expect("video track");
        let ov_idx = v_idx.saturating_sub(1);
        let mut legacy_tr = new_transition_clip(
            "Crossfade",
            TransitionKind::Crossfade,
            1.0,
            0.0,
            EasingKind::Linear,
        );
        assert_eq!(legacy_tr.placement.z_index, 1, "new transitions must have z_index == 1");
        // Simulate legacy saved project with z_index = 10
        legacy_tr.placement.z_index = 10;
        let tr_id = legacy_tr.id;
        ws.root.children[v_idx].children.push(legacy_tr);

        let ov_node = rona_core::Rona::new(
            rona_core::RonaKind::Element,
            "OverlayBox",
            rona_core::RonaBody::Rect {
                width: 100.0,
                height: 40.0,
                corner_radius: [0.0; 4],
                fill: Some(rona_core::Bindable::Static(rona_core::Paint::Solid("#FFFFFF".into()))),
                stroke: None,
            },
        )
        .with_timing(rona_core::RonaTiming {
            start: 0.0,
            duration: Some(2.0),
            ..Default::default()
        });
        let ov_id = ov_node.id;
        ws.root.children[ov_idx].children.push(ov_node);

        ws.sync_track_z_indices();
        let plan = rona_core::evaluate_rona(&ws.root, 0.5, &HashMap::new());
        let tr_pos = plan.items.iter().position(|it| it.node_id == tr_id).expect("transition in plan");
        let ov_pos = plan.items.iter().position(|it| it.node_id == ov_id).expect("overlay in plan");
        assert!(
            tr_pos < ov_pos,
            "overlay track (pos={ov_pos}) must render AFTER transition (pos={tr_pos}) so transitions never overwrite overlays"
        );
    }

    #[test]
    fn dynamic_multi_track_and_adjustment_layer_lifecycle() {
        let mut ws = ReelWorkspace::default();
        assert_eq!(ws.tracks().len(), 3);
        assert_eq!(ws.primary_video_track_idx(), Some(1));

        // Tambah Adjustment track di posisi paling atas (indeks 0) -> Video utama bergeser ke indeks 2
        let adj_t = ws.add_track("Adjustment 1", TrackKind::Adjustment);
        assert_eq!(adj_t, 0);
        assert_eq!(ws.tracks().len(), 4);
        assert_eq!(ws.primary_video_track_idx(), Some(2));
        assert!(ws.track(0).unwrap().placement.z_index > ws.track(2).unwrap().placement.z_index);

        let mut adj_clip = new_adjustment_clip("Grade Sinematik", 4.0);
        adj_clip.style.set_color_adjust(Some(rona_core::ColorAdjust {
            contrast: 1.2,
            saturation: 1.15,
            ..Default::default()
        }));
        let adj_id = ws.add_clip(adj_t, adj_clip);
        assert!(ws.find_clip(adj_id).is_some());

        // Evaluasi plan memuat ResolvedNodeBody::Adjustment
        let plan = ws.evaluate_at(1.0);
        assert!(plan
            .items
            .iter()
            .any(|it| matches!(it.body, rona_core::ResolvedNodeBody::Adjustment)));

        // Tambah Audio track baru & pastikan tidak bisa menghapus Video track terakhir
        let audio2 = ws.add_track("SFX", TrackKind::Audio);
        assert_eq!(ws.track_kind_at(audio2), Some(TrackKind::Audio));
        assert!(!ws.remove_track(ws.primary_video_track_idx().unwrap()));

        // Hapus Adjustment track -> Video utama kembali ke indeks 1
        assert!(ws.remove_track(adj_t));
        assert_eq!(ws.primary_video_track_idx(), Some(1));
    }

    #[test]
    fn compound_clip_create_evaluate_and_ungroup_roundtrip() {
        let mut ws = ReelWorkspace::default();
        let t1_id = ws.add_clip(0, new_text_clip("Judul", default_text_body("Judul"), 3.0));
        assert!(ws.move_clip(0, t1_id, 1.0));

        let t2_id = ws.add_clip(0, new_text_clip("Subjudul", default_text_body("Subjudul"), 2.0));
        assert!(ws.move_clip(0, t2_id, 2.5));

        let (comp_track, comp_id) = ws
            .create_compound_clip(&[t1_id, t2_id], "Intro Pre-Comp")
            .expect("create compound clip");
        let (_, comp) = ws.find_clip(comp_id).expect("compound exists");
        assert!(is_compound_clip(comp));
        assert!((comp.timing.start - 1.0).abs() < 1e-6);
        assert!((clip_duration(comp) - 3.5).abs() < 1e-6);
        assert_eq!(comp.children.len(), 2);

        let plan = ws.evaluate_at(3.0);
        assert!(plan.items.len() >= 2);

        let restored = ws
            .ungroup_compound_clip(comp_track, comp_id)
            .expect("ungroup ok");
        assert_eq!(restored.len(), 2);
        assert!(ws.find_clip(comp_id).is_none());
        let (_, r1) = ws.find_clip(t1_id).expect("t1 restored");
        let (_, r2) = ws.find_clip(t2_id).expect("t2 restored");
        assert!((r1.timing.start - 1.0).abs() < 1e-6);
        assert!((r2.timing.start - 2.5).abs() < 1e-6);
    }
}

/// Collects active audio & video-audio clips from a `ReelWorkspace` and renders a pure-Rust
/// 48 kHz stereo mixdown via `rona-audio` (identical DSP engine to live preview, zero FFmpeg CLI).
pub fn mixdown_workspace_audio_f32(
    workspace: &ReelWorkspace,
    asset_paths: &HashMap<Uuid, std::path::PathBuf>,
) -> Result<(Vec<f32>, rona_audio::AudioMeter), rona_audio::AudioError> {
    let mut decoded_cache: HashMap<std::path::PathBuf, std::sync::Arc<rona_audio::AudioSampleBuffer>> =
        HashMap::new();
    let mut clips: Vec<rona_audio::AudioTrackClip> = Vec::new();

    for track in &workspace.root.children {
        if track.audio.muted {
            continue;
        }
        for node in &track.children {
            if !node.visible || node.audio.muted {
                continue;
            }
            let (aid_opt, in_pt, speed, vol, muted, loop_m, fade_in, fade_out, pan) = match &node.body {
                RonaBody::Audio {
                    asset_id,
                    in_point,
                    speed,
                    volume,
                    muted,
                    loop_media,
                    fade_in,
                    fade_out,
                    pan,
                    ..
                } => (
                    *asset_id, *in_point, *speed, *volume, *muted, *loop_media, *fade_in, *fade_out, *pan,
                ),
                RonaBody::Video {
                    asset_id,
                    in_point,
                    speed,
                    volume,
                    muted,
                    loop_media,
                    ..
                } => (*asset_id, *in_point, *speed, *volume, *muted, *loop_media, 0.0, 0.0, 0.0),
                _ => continue,
            };
            if muted || vol <= 0.0001 {
                continue;
            }
            let Some(aid) = aid_opt else { continue };
            let Some(path) = asset_paths.get(&aid) else { continue };
            let buf = if let Some(hit) = decoded_cache.get(path) {
                std::sync::Arc::clone(hit)
            } else {
                let Ok(decoded) = rona_audio::decode_file_to_48k_stereo(path) else {
                    continue;
                };
                let arc = std::sync::Arc::new(decoded);
                decoded_cache.insert(path.clone(), std::sync::Arc::clone(&arc));
                arc
            };
            let dur = clip_duration(node);
            clips.push(rona_audio::AudioTrackClip {
                id: node.id,
                buffer: buf,
                start_sec: node.timing.start,
                duration_sec: dur,
                in_point_sec: in_pt,
                speed: speed.max(0.01),
                reversed: clip_reversed(node),
                volume: vol,
                pan,
                muted: false,
                loop_media: loop_m,
                fade_in_sec: fade_in,
                fade_out_sec: fade_out,
                fade_curve: rona_audio::CrossfadeCurve::EqualPower,
                eq: node.audio.eq,
                volume_keyframes: rona_audio::AudioTrackClip::volume_keyframes_from_rona(node),
            });
        }
    }

    Ok(rona_audio::render_mixdown_f32(
        &clips,
        workspace.duration(),
        rona_audio::TARGET_SAMPLE_RATE,
    ))
}
