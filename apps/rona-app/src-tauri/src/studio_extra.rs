//! Penyimpanan lokal (Recent Projects, Brand Kit, Settings), Template bawaan,
//! dan parser perintah AI lokal (offline) untuk Rona Studio (Schema v1).

use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};

use std::time::{SystemTime, UNIX_EPOCH};
use rona_core::{
    Bindable, Content, CornerSpec, Frame, Node, Paint, Scene, ShapeGeometry, TextAlign, TextDoc,
    VerticalAlign,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

fn config_dir() -> PathBuf {
    if let Some(d) = std::env::var_os("APPDATA").or_else(|| std::env::var_os("XDG_CONFIG_HOME")) {
        let p = PathBuf::from(d).join("rona-studio");
        let _ = std::fs::create_dir_all(&p);
        return p;
    }
    if let Some(h) = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")) {
        let p = PathBuf::from(h).join(".rona-studio");
        let _ = std::fs::create_dir_all(&p);
        return p;
    }
    std::env::temp_dir().join("rona-studio")
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RecentProjectEntry {
    pub name: String,
    pub path: String,
    pub width: u32,
    pub height: u32,
    pub updated_at: i64,
}

static RECENT_CACHE: OnceLock<Mutex<Vec<RecentProjectEntry>>> = OnceLock::new();
static BRAND_KIT_CACHE: OnceLock<Mutex<BrandKit>> = OnceLock::new();

fn recent_cache() -> &'static Mutex<Vec<RecentProjectEntry>> {
    RECENT_CACHE.get_or_init(|| {
        let p = config_dir().join("recent_projects.json");
        let loaded = std::fs::read_to_string(p)
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default();
        Mutex::new(loaded)
    })
}

pub fn load_recent_projects() -> Vec<RecentProjectEntry> {
    recent_cache().lock().map(|g| g.clone()).unwrap_or_default()
}

pub fn record_recent_project(name: &str, path: &str, width: u32, height: u32) -> Vec<RecentProjectEntry> {
    let mut list = load_recent_projects();
    list.retain(|e| e.path != path);
    list.insert(
        0,
        RecentProjectEntry {
            name: name.to_string(),
            path: path.to_string(),
            width,
            height,
            updated_at: SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0),
        },
    );
    list.truncate(20);
    if let Ok(mut guard) = recent_cache().lock() {
        *guard = list.clone();
    }
    let p = config_dir().join("recent_projects.json");
    if let Ok(text) = serde_json::to_string_pretty(&list) {
        let _ = std::fs::write(p, text);
    }
    list
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BrandKit {
    pub brand_name: String,
    pub colors: Vec<String>,
    pub font_family: String,
}

impl Default for BrandKit {
    fn default() -> Self {
        Self {
            brand_name: "Rona Brand".to_string(),
            colors: vec![
                "#2563EB".to_string(),
                "#F43F5E".to_string(),
                "#10B981".to_string(),
                "#F59E0B".to_string(),
                "#0F172A".to_string(),
                "#F8FAFC".to_string(),
            ],
            font_family: "Inter".to_string(),
        }
    }
}

fn brand_kit_cache() -> &'static Mutex<BrandKit> {
    BRAND_KIT_CACHE.get_or_init(|| {
        let p = config_dir().join("brand_kit.json");
        let loaded = std::fs::read_to_string(p)
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default();
        Mutex::new(loaded)
    })
}

pub fn load_brand_kit() -> BrandKit {
    brand_kit_cache().lock().map(|g| g.clone()).unwrap_or_default()
}

pub fn save_brand_kit(kit: &BrandKit) -> Result<(), String> {
    if let Ok(mut guard) = brand_kit_cache().lock() {
        *guard = kit.clone();
    }
    let p = config_dir().join("brand_kit.json");
    let text = serde_json::to_string_pretty(kit).map_err(|e| e.to_string())?;
    std::fs::write(p, text).map_err(|e| e.to_string())
}

pub fn load_settings() -> Value {
    let p = config_dir().join("settings.json");
    std::fs::read_to_string(p)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_else(|| {
            json!({
                "default_mode": "forma",
                "snap_threshold_px": 5.5,
                "angle_magnet_deg": 3.5,
                "gizmo": {
                    "show_corner_handles": true,
                    "show_edge_handles": true,
                    "show_rotate_handle": true,
                    "show_pivot_handle": true,
                    "rotate_placement": "top",
                    "lock_aspect_ratio": false
                },
                "keymap": {
                    "additive_select": "shift",
                    "constrain": "shift",
                    "from_center": "alt",
                    "bypass_snap": "ctrl",
                    "edit_pivot": "alt",
                    "pan_button": "middle"
                }
            })
        })
}

pub fn save_settings(val: &Value) -> Result<(), String> {
    let p = config_dir().join("settings.json");
    let text = serde_json::to_string_pretty(val).map_err(|e| e.to_string())?;
    std::fs::write(p, text).map_err(|e| e.to_string())
}

pub fn list_templates() -> Value {
    json!([
        { "id": "youtube_thumb", "name": "YouTube Thumbnail", "category": "Social", "width": 1280, "height": 720, "duration": 6.0 },
        { "id": "reels_intro", "name": "Reels / TikTok Vertical", "category": "Video", "width": 1080, "height": 1920, "duration": 8.0 },
        { "id": "ig_square_promo", "name": "Instagram Square Promo", "category": "Social", "width": 1080, "height": 1080, "duration": 6.0 },
        { "id": "lower_third", "name": "Broadcast Lower Third", "category": "Motion", "width": 1280, "height": 720, "duration": 5.0 },
        { "id": "presentation_slide", "name": "Pitch Deck Slide", "category": "Deck", "width": 1920, "height": 1080, "duration": 6.0 }
    ])
}

pub fn build_template_scene(template_id: &str) -> Result<(Scene, String), String> {
    let (name, w, h, dur, bg) = match template_id {
        "youtube_thumb" => ("YouTube Thumbnail", 1280, 720, 6.0, "#090D16"),
        "reels_intro" => ("Reels Vertical Intro", 1080, 1920, 8.0, "#0B1020"),
        "ig_square_promo" => ("Instagram Square Promo", 1080, 1080, 6.0, "#111827"),
        "lower_third" => ("Lower Third", 1280, 720, 5.0, "#0F172A"),
        "presentation_slide" => ("Pitch Deck Slide", 1920, 1080, 6.0, "#09090B"),
        other => return Err(format!("Template '{other}' tidak ditemukan")),
    };

    let mut scene = Scene::new(name, w, h, 30);
    scene.root.timing.duration = Some(dur);

    match template_id {
        "youtube_thumb" => {
            let mut card = Node::new("Accent Panel", Content::Shape(ShapeGeometry::Rect))
                .with_frame(Frame::rect(64.0, 64.0, 560.0, 592.0))
                .with_timing(0.0, Some(dur));
            card.style.fills = vec![Bindable::Static(Paint::solid("#2563EB"))];
            card.style.corners = CornerSpec::all(32.0);
            card.anim = rona_base::presets::pop_in(0.6);
            scene.root.children.push(card);

            let mut title = TextDoc::plain("JUDUL BESAR\nMENARIK");
            title.font_size = 76.0;
            title.font_weight = 800;
            title.align = TextAlign::Left;
            title.vertical_align = VerticalAlign::Middle;
            let mut tn = Node::new("Main Title", Content::Text(title))
                .with_frame(Frame::rect(112.0, 180.0, 480.0, 260.0))
                .with_timing(0.15, Some(dur - 0.15));
            tn.style.fills = vec![Bindable::Static(Paint::solid("#FFFFFF"))];
            scene.root.children.push(tn);

            let mut orb = Node::new("Highlight Orb", Content::Shape(ShapeGeometry::Ellipse))
                .with_frame(Frame::rect(720.0, 160.0, 400.0, 400.0))
                .with_timing(0.0, Some(dur));
            orb.style.fills = vec![Bindable::Static(Paint::solid("#F43F5E"))];
            scene.root.children.push(orb);
        }
        "reels_intro" => {
            let mut bg_card = Node::new("Hero Frame", Content::Shape(ShapeGeometry::Rect))
                .with_frame(Frame::rect(80.0, 240.0, 920.0, 1440.0))
                .with_timing(0.0, Some(dur));
            bg_card.style.fills = vec![Bindable::Static(Paint::solid("#1E293B"))];
            bg_card.style.corners = CornerSpec::all(48.0);
            scene.root.children.push(bg_card);

            let mut pill = Node::new("Hook Badge", Content::Shape(ShapeGeometry::Rect))
                .with_frame(Frame::rect(340.0, 360.0, 400.0, 88.0))
                .with_timing(0.0, Some(dur));
            pill.style.fills = vec![Bindable::Static(Paint::solid("#F59E0B"))];
            pill.style.corners = CornerSpec::all(44.0);
            pill.anim = rona_base::presets::pop_in(0.5);
            scene.root.children.push(pill);

            let mut title = TextDoc::plain("HOOK UTAMA\n3 DETIK");
            title.font_size = 88.0;
            title.font_weight = 800;
            title.align = TextAlign::Center;
            title.vertical_align = VerticalAlign::Middle;
            let mut tn = Node::new("Hook Title", Content::Text(title))
                .with_frame(Frame::rect(120.0, 760.0, 840.0, 320.0))
                .with_timing(0.2, Some(dur - 0.2));
            tn.style.fills = vec![Bindable::Static(Paint::solid("#F8FAFC"))];
            tn.anim = rona_base::presets::fade_in(0.5);
            scene.root.children.push(tn);
        }
        "ig_square_promo" => {
            let mut frame = Node::new("Promo Card", Content::Shape(ShapeGeometry::Rect))
                .with_frame(Frame::rect(90.0, 90.0, 900.0, 900.0))
                .with_timing(0.0, Some(dur));
            frame.style.fills = vec![Bindable::Static(Paint::solid("#1D4ED8"))];
            frame.style.corners = CornerSpec::all(42.0);
            scene.root.children.push(frame);

            let mut title = TextDoc::plain("PROMO\nSPESIAL");
            title.font_size = 96.0;
            title.font_weight = 800;
            title.align = TextAlign::Center;
            title.vertical_align = VerticalAlign::Middle;
            let mut tn = Node::new("Promo Headline", Content::Text(title))
                .with_frame(Frame::rect(140.0, 360.0, 800.0, 320.0))
                .with_timing(0.0, Some(dur));
            tn.style.fills = vec![Bindable::Static(Paint::solid("#FFFFFF"))];
            scene.root.children.push(tn);
        }
        "lower_third" => {
            let mut bar = Node::new("Lower Third Bar", Content::Shape(ShapeGeometry::Rect))
                .with_frame(Frame::rect(72.0, 540.0, 560.0, 108.0))
                .with_timing(0.2, Some(dur - 0.4));
            bar.style.fills = vec![Bindable::Static(Paint::solid("#2563EB"))];
            bar.style.corners = CornerSpec::all(18.0);
            bar.anim = rona_base::presets::slide_in(72.0, 540.0, -180.0, 0.0, 0.45);
            scene.root.children.push(bar);

            let mut title = TextDoc::plain("Nama Pembicara");
            title.font_size = 38.0;
            title.font_weight = 700;
            title.align = TextAlign::Left;
            title.vertical_align = VerticalAlign::Middle;
            let mut tn = Node::new("Speaker Name", Content::Text(title))
                .with_frame(Frame::rect(104.0, 548.0, 500.0, 92.0))
                .with_timing(0.3, Some(dur - 0.5));
            tn.style.fills = vec![Bindable::Static(Paint::solid("#FFFFFF"))];
            scene.root.children.push(tn);
        }
        _ => {
            let mut title = TextDoc::plain("Rona Studio Presentation");
            title.font_size = 84.0;
            title.font_weight = 800;
            title.align = TextAlign::Left;
            title.vertical_align = VerticalAlign::Middle;
            let mut tn = Node::new("Slide Title", Content::Text(title))
                .with_frame(Frame::rect(140.0, 320.0, 1400.0, 200.0))
                .with_timing(0.0, Some(dur));
            tn.style.fills = vec![Bindable::Static(Paint::solid("#F8FAFC"))];
            scene.root.children.push(tn);

            let mut line = Node::new("Accent Bar", Content::Shape(ShapeGeometry::Rect))
                .with_frame(Frame::rect(140.0, 540.0, 320.0, 12.0))
                .with_timing(0.0, Some(dur));
            line.style.fills = vec![Bindable::Static(Paint::solid("#3B82F6"))];
            line.style.corners = CornerSpec::all(6.0);
            scene.root.children.push(line);
        }
    }

    Ok((scene, bg.to_string()))
}
