//! Model dokumen `Scene` dan pohon universal `Node` untuk Rona Schema v1.

use std::collections::HashMap;

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::anim::Animation;
use crate::content::Content;
use crate::primitives::{Edges, FlexItem, Length, PositionMode, SizeSpec, Vec2};
use crate::style::{InputDef, Style};

/// Deklarasi font kustom yang dibundel di dalam paket `.rona`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FontSpec {
    pub family: String,
    pub rel_path: String,
    #[serde(default = "default_font_weight")]
    pub weight: u16,
    #[serde(default, skip_serializing_if = "is_false")]
    pub italic: bool,
}

fn default_font_weight() -> u16 {
    400
}

fn default_true() -> bool {
    true
}

fn is_false(v: &bool) -> bool {
    !*v
}

fn is_zero_f64(v: &f64) -> bool {
    *v == 0.0
}

fn is_zero_f32(v: &f32) -> bool {
    *v == 0.0
}

fn is_zero_i32(v: &i32) -> bool {
    *v == 0
}

fn is_zero_usize(v: &usize) -> bool {
    *v == 0
}

/// Spesifikasi satu halaman (page/artboard) di dalam dokumen multipage `Scene`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PageSpec {
    pub id: Uuid,
    pub name: String,
    pub width: u32,
    pub height: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bg_hex: Option<String>,
    pub root: Node,
}

fn default_audio_volume() -> f32 {
    1.0
}

fn is_default_audio_volume(v: &f32) -> bool {
    (*v - 1.0).abs() <= f32::EPSILON
}

fn default_length_zero() -> Length {
    Length::Px(0.0)
}

fn default_vec2_one() -> Vec2 {
    Vec2::ONE
}

fn default_vec2_half() -> Vec2 {
    Vec2::HALF
}

fn is_absolute_position(p: &PositionMode) -> bool {
    matches!(p, PositionMode::Absolute)
}

fn is_flex_mode(m: &LayoutMode) -> bool {
    matches!(m, LayoutMode::Flex)
}

/// Waktu murni node di timeline relatif terhadap induknya.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, Default)]
pub struct Timing {
    #[serde(default, skip_serializing_if = "is_zero_f64")]
    pub start: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub duration: Option<f64>,
}

impl Timing {
    pub fn is_default(&self) -> bool {
        self.start == 0.0 && self.duration.is_none()
    }
}

/// Durasi fade masuk & keluar audio dalam detik.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, Default)]
pub struct AudioFade {
    #[serde(default, skip_serializing_if = "is_zero_f64")]
    pub in_sec: f64,
    #[serde(default, skip_serializing_if = "is_zero_f64")]
    pub out_sec: f64,
}

impl AudioFade {
    pub const ZERO: Self = Self {
        in_sec: 0.0,
        out_sec: 0.0,
    };

    pub const fn new(in_sec: f64, out_sec: f64) -> Self {
        Self { in_sec, out_sec }
    }

    pub fn is_zero(&self) -> bool {
        self.in_sec == 0.0 && self.out_sec == 0.0
    }
}

/// Kontrol audio dasar pada setiap `Node` (efek audio lanjutan seperti EQ/Reverb memakai `Content::Effect`).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Audio {
    #[serde(default, skip_serializing_if = "is_false")]
    pub muted: bool,
    #[serde(
        default = "default_audio_volume",
        skip_serializing_if = "is_default_audio_volume"
    )]
    pub volume: f32,
    #[serde(default, skip_serializing_if = "is_zero_f32")]
    pub pan: f32,
    #[serde(default, skip_serializing_if = "AudioFade::is_zero")]
    pub fade: AudioFade,
}

impl Default for Audio {
    fn default() -> Self {
        Self {
            muted: false,
            volume: 1.0,
            pan: 0.0,
            fade: AudioFade::ZERO,
        }
    }
}

impl Audio {
    pub fn is_default(&self) -> bool {
        !self.muted
            && is_default_audio_volume(&self.volume)
            && self.pan == 0.0
            && self.fade.is_zero()
    }
}

/// Kotak tata letak dan dimensi node (satu-satunya sumber kebenaran untuk posisi & ukuran kotak).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Frame {
    #[serde(default, skip_serializing_if = "is_absolute_position")]
    pub position: PositionMode,
    #[serde(default = "default_length_zero", skip_serializing_if = "Length::is_zero_px")]
    pub x: Length,
    #[serde(default = "default_length_zero", skip_serializing_if = "Length::is_zero_px")]
    pub y: Length,
    #[serde(default, skip_serializing_if = "SizeSpec::is_auto")]
    pub width: SizeSpec,
    #[serde(default, skip_serializing_if = "SizeSpec::is_auto")]
    pub height: SizeSpec,
    #[serde(default, skip_serializing_if = "is_zero_i32")]
    pub z: i32,
    #[serde(default, skip_serializing_if = "FlexItem::is_default")]
    pub flex: FlexItem,
}

impl Default for Frame {
    fn default() -> Self {
        Self {
            position: PositionMode::Absolute,
            x: Length::Px(0.0),
            y: Length::Px(0.0),
            width: SizeSpec::AUTO,
            height: SizeSpec::AUTO,
            z: 0,
            flex: FlexItem::default(),
        }
    }
}

impl Frame {
    pub fn at(x: f32, y: f32) -> Self {
        Self {
            x: Length::Px(x),
            y: Length::Px(y),
            ..Default::default()
        }
    }

    pub fn sized(w: f32, h: f32) -> Self {
        Self {
            width: SizeSpec::px(w),
            height: SizeSpec::px(h),
            ..Default::default()
        }
    }

    pub fn rect(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self {
            x: Length::Px(x),
            y: Length::Px(y),
            width: SizeSpec::px(w),
            height: SizeSpec::px(h),
            ..Default::default()
        }
    }

    pub fn full() -> Self {
        Self {
            width: SizeSpec::percent(100.0),
            height: SizeSpec::percent(100.0),
            ..Default::default()
        }
    }

    pub fn with_z(mut self, z: i32) -> Self {
        self.z = z;
        self
    }

    pub fn with_position(mut self, position: PositionMode) -> Self {
        self.position = position;
        self
    }
}

/// Transformasi affine 2D murni di atas kotak `Frame` (tidak merusak kalkulasi arus Flex/Grid).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Transform {
    #[serde(default = "default_vec2_one", skip_serializing_if = "Vec2::is_one")]
    pub scale: Vec2,
    #[serde(default, skip_serializing_if = "is_zero_f32")]
    pub rotation: f32,
    #[serde(default, skip_serializing_if = "Vec2::is_zero")]
    pub skew: Vec2,
    #[serde(default = "default_vec2_half", skip_serializing_if = "Vec2::is_half")]
    pub anchor: Vec2,
}

impl Default for Transform {
    fn default() -> Self {
        Self {
            scale: Vec2::ONE,
            rotation: 0.0,
            skew: Vec2::ZERO,
            anchor: Vec2::HALF,
        }
    }
}

impl Transform {
    pub fn is_default(&self) -> bool {
        self.scale.is_one()
            && self.rotation == 0.0
            && self.skew.is_zero()
            && self.anchor.is_half()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum LayoutMode {
    #[default]
    Flex,
    Grid,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum LayoutDirection {
    #[default]
    Row,
    Column,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum LayoutAlign {
    #[default]
    Start,
    Center,
    End,
    Stretch,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum LayoutJustify {
    #[default]
    Start,
    Center,
    End,
    SpaceBetween,
    SpaceAround,
    SpaceEvenly,
}

/// Spesifikasi tata letak otomatis (`Flex` / `Grid`) untuk anak ber-`PositionMode::Flow`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct Layout {
    #[serde(default, skip_serializing_if = "is_flex_mode")]
    pub mode: LayoutMode,
    #[serde(default)]
    pub direction: LayoutDirection,
    #[serde(default)]
    pub align: LayoutAlign,
    #[serde(default)]
    pub justify: LayoutJustify,
    #[serde(default, skip_serializing_if = "Vec2::is_zero")]
    pub gap: Vec2,
    #[serde(default, skip_serializing_if = "Edges::is_zero")]
    pub padding: Edges,
    #[serde(default, skip_serializing_if = "is_false")]
    pub wrap: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub columns: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rows: Option<u32>,
}

impl Layout {
    pub fn row(gap: f32) -> Self {
        Self {
            mode: LayoutMode::Flex,
            direction: LayoutDirection::Row,
            gap: Vec2::splat(gap),
            ..Default::default()
        }
    }

    pub fn column(gap: f32) -> Self {
        Self {
            mode: LayoutMode::Flex,
            direction: LayoutDirection::Column,
            gap: Vec2::splat(gap),
            ..Default::default()
        }
    }

    pub fn grid(columns: u32, gap: Vec2) -> Self {
        Self {
            mode: LayoutMode::Grid,
            gap,
            columns: Some(columns),
            ..Default::default()
        }
    }

    pub fn with_align(mut self, align: LayoutAlign) -> Self {
        self.align = align;
        self
    }

    pub fn with_justify(mut self, justify: LayoutJustify) -> Self {
        self.justify = justify;
        self
    }

    pub fn with_padding(mut self, padding: Edges) -> Self {
        self.padding = padding;
        self
    }

    pub fn with_wrap(mut self, wrap: bool) -> Self {
        self.wrap = wrap;
        self
    }
}

/// Unit pohon universal Rona Schema v1. Semua entitas (background, container, shape, teks,
/// gambar, video, audio, efek, transisi) adalah `Node` yang semuanya boleh memiliki `children`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Node {
    pub id: Uuid,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub role: Option<String>,
    #[serde(default = "default_true")]
    pub visible: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub locked: bool,
    #[serde(default, skip_serializing_if = "Timing::is_default")]
    pub timing: Timing,
    #[serde(default)]
    pub frame: Frame,
    #[serde(default, skip_serializing_if = "Transform::is_default")]
    pub transform: Transform,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub layout: Option<Layout>,
    #[serde(default)]
    pub style: Style,
    #[serde(default, skip_serializing_if = "Audio::is_default")]
    pub audio: Audio,
    #[serde(default, skip_serializing_if = "Animation::is_empty")]
    pub anim: Animation,
    #[serde(default)]
    pub content: Content,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub morph: Option<crate::morph::ShapeMorph>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub script: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub children: Vec<Node>,
    #[serde(default, skip_serializing_if = "HashMap::is_empty")]
    pub extras: HashMap<String, serde_json::Value>,
}

impl Node {
    pub fn new(name: impl Into<String>, content: Content) -> Self {
        Self {
            id: Uuid::new_v4(),
            name: name.into(),
            role: None,
            visible: true,
            locked: false,
            timing: Timing::default(),
            frame: Frame::default(),
            transform: Transform::default(),
            layout: None,
            style: Style::default(),
            audio: Audio::default(),
            anim: Animation::default(),
            content,
            morph: None,
            script: None,
            children: Vec::new(),
            extras: HashMap::new(),
        }
    }

    pub fn empty(name: impl Into<String>) -> Self {
        Self::new(name, Content::Empty)
    }

    pub fn with_role(mut self, role: impl Into<String>) -> Self {
        self.role = Some(role.into());
        self
    }

    pub fn with_frame(mut self, frame: Frame) -> Self {
        self.frame = frame;
        self
    }

    pub fn with_transform(mut self, transform: Transform) -> Self {
        self.transform = transform;
        self
    }

    pub fn with_layout(mut self, layout: Layout) -> Self {
        self.layout = Some(layout);
        self
    }

    pub fn with_style(mut self, style: Style) -> Self {
        self.style = style;
        self
    }

    pub fn with_timing(mut self, start: f64, duration: Option<f64>) -> Self {
        self.timing = Timing { start, duration };
        self
    }

    pub fn with_child(mut self, child: Node) -> Self {
        self.children.push(child);
        self
    }

    pub fn with_children(mut self, children: impl IntoIterator<Item = Node>) -> Self {
        self.children.extend(children);
        self
    }

    pub fn find(&self, id: Uuid) -> Option<&Node> {
        if self.id == id {
            return Some(self);
        }
        for child in &self.children {
            if let Some(found) = child.find(id) {
                return Some(found);
            }
        }
        None
    }

    pub fn find_mut(&mut self, id: Uuid) -> Option<&mut Node> {
        if self.id == id {
            return Some(self);
        }
        for child in &mut self.children {
            if let Some(found) = child.find_mut(id) {
                return Some(found);
            }
        }
        None
    }

    /// Menghitung durasi efektif maksimum dari node ini dan seluruh turunannya.
    pub fn effective_duration(&self) -> Option<f64> {
        let mut max_end = self.timing.duration.map(|d| self.timing.start + d);
        for child in &self.children {
            if let Some(child_end) = child.effective_duration() {
                let abs_end = self.timing.start + child_end;
                max_end = Some(max_end.map_or(abs_end, |cur| cur.max(abs_end)));
            }
        }
        max_end
    }
}

/// Dokumen/komposisi ruang-waktu utama di `rona-core` (Schema v1).
///
/// Buffer render awal selalu transparan; latar belakang direpresentasikan sebagai `Node` biasa di `root.children`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Scene {
    #[serde(default = "default_scene_w")]
    pub width: u32,
    #[serde(default = "default_scene_h")]
    pub height: u32,
    #[serde(default = "default_scene_fps")]
    pub fps: u32,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub fonts: Vec<FontSpec>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub inputs: Vec<InputDef>,
    pub root: Node,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pages: Vec<PageSpec>,
    #[serde(default, skip_serializing_if = "is_zero_usize")]
    pub active_page_index: usize,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tracks: Vec<crate::tracker::MotionTrack>,
}

fn default_scene_w() -> u32 {
    1080
}

fn default_scene_h() -> u32 {
    1920
}

fn default_scene_fps() -> u32 {
    30
}

impl Default for Scene {
    fn default() -> Self {
        Self::new("Untitled Scene", 1080, 1920, 30)
    }
}

impl Scene {
    pub fn new(name: impl Into<String>, width: u32, height: u32, fps: u32) -> Self {
        let mut root = Node::empty(name);
        root.frame = Frame::sized(width as f32, height as f32);
        root.style.clip_content = true;
        Self {
            width,
            height,
            fps,
            fonts: Vec::new(),
            inputs: Vec::new(),
            root,
            pages: Vec::new(),
            active_page_index: 0,
            tracks: Vec::new(),
        }
    }

    /// Jika `pages` masih kosong, snapshot `root`/`width`/`height`/`bg_hex` aktif sebagai Page 1.
    pub fn ensure_pages_initialized(&mut self, active_bg_hex: Option<String>) {
        if self.pages.is_empty() {
            self.pages.push(PageSpec {
                id: Uuid::new_v4(),
                name: "Page 1".to_string(),
                width: self.width,
                height: self.height,
                bg_hex: active_bg_hex,
                root: self.root.clone(),
            });
            self.active_page_index = 0;
        } else if self.active_page_index >= self.pages.len() {
            self.active_page_index = self.pages.len() - 1;
        }
    }

    /// Menulis ulang `root`/`width`/`height`/`bg_hex` aktif kembali ke `pages[active_page_index]` bila `pages` tidak kosong.
    pub fn sync_active_page(&mut self, active_bg_hex: Option<String>) {
        if let Some(page) = self.pages.get_mut(self.active_page_index) {
            page.width = self.width;
            page.height = self.height;
            if active_bg_hex.is_some() {
                page.bg_hex = active_bg_hex;
            }
            page.root = self.root.clone();
        }
    }

    /// Mengkloning pohon `Node` secara rekursif dengan `Uuid::new_v4()` baru pada setiap node & anak.
    pub fn clone_node_with_new_ids(node: &Node) -> Node {
        let mut cloned = node.clone();
        cloned.id = Uuid::new_v4();
        cloned.children = node
            .children
            .iter()
            .map(Self::clone_node_with_new_ids)
            .collect();
        cloned
    }

    pub fn find_node(&self, id: Uuid) -> Option<&Node> {
        self.root.find(id)
    }

    pub fn find_node_mut(&mut self, id: Uuid) -> Option<&mut Node> {
        self.root.find_mut(id)
    }

    pub fn effective_duration(&self) -> Option<f64> {
        self.root.effective_duration()
    }
}

#[cfg(test)]
mod multipage_tests {
    use super::*;

    #[test]
    fn scene_multipage_roundtrip_and_sync() {
        let mut scene = Scene::new("Deck", 1080, 1080, 30);
        let child1 = Node::empty("Layer A");
        let child1_id = child1.id;
        scene.root.children.push(child1);

        // Ensure initializes Page 1 from active root
        scene.ensure_pages_initialized(Some("#18181C".to_string()));
        assert_eq!(scene.pages.len(), 1);
        assert_eq!(scene.active_page_index, 0);
        assert_eq!(scene.pages[0].name, "Page 1");
        assert_eq!(scene.pages[0].width, 1080);
        assert_eq!(scene.pages[0].height, 1080);
        assert_eq!(scene.pages[0].bg_hex.as_deref(), Some("#18181C"));
        assert_eq!(scene.pages[0].root.children.len(), 1);

        // Add Page 2 via clone_node_with_new_ids
        let dup_root = Scene::clone_node_with_new_ids(&scene.root);
        assert_ne!(dup_root.id, scene.root.id);
        assert_ne!(dup_root.children[0].id, child1_id);
        scene.pages.push(PageSpec {
            id: Uuid::new_v4(),
            name: "Page 2".to_string(),
            width: 1920,
            height: 1080,
            bg_hex: Some("#000000".to_string()),
            root: dup_root,
        });

        // Mutate active page and sync
        scene.root.children.push(Node::empty("Layer B"));
        scene.sync_active_page(Some("#222226".to_string()));
        assert_eq!(scene.pages[0].root.children.len(), 2);
        assert_eq!(scene.pages[0].bg_hex.as_deref(), Some("#222226"));
        assert_eq!(scene.pages[1].root.children.len(), 1);

        // Roundtrip JSON
        let json = serde_json::to_string(&scene).expect("serialize scene");
        let decoded: Scene = serde_json::from_str(&json).expect("deserialize scene");
        assert_eq!(decoded, scene);
    }

    #[test]
    fn scene_backwards_compat_without_pages_field() {
        let mut legacy_scene = Scene::new("Legacy", 800, 600, 30);
        legacy_scene.root.children.push(Node::empty("Only Layer"));
        let mut val = serde_json::to_value(&legacy_scene).expect("to_value");
        let obj = val.as_object_mut().expect("object");
        assert!(!obj.contains_key("pages"));
        assert!(!obj.contains_key("active_page_index"));

        let decoded: Scene = serde_json::from_value(val).expect("deserialize legacy");
        assert!(decoded.pages.is_empty());
        assert_eq!(decoded.active_page_index, 0);
        assert_eq!(decoded.width, 800);
        assert_eq!(decoded.height, 600);
        assert_eq!(decoded.root.children.len(), 1);
    }
}
