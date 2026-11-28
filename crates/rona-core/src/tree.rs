use std::collections::HashMap;
use serde::{Deserialize, Serialize};
use uuid::Uuid;
use crate::anim::RonaAnimation;
use crate::node::RonaBody;
use crate::style::{Paint, ParamDef, RonaStyle};

/// Peran semantik sebuah node `Rona` di dalam ekosistem "Everything is Rona".
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum RonaKind {
    Project,
    Page,
    Layer,
    #[default]
    Group,
    Clip,
    Element,
    Text,
    Template,
    Transition,
    Effect,
    Audio,
    Custom(String),
}

/// Spesifikasi kanvas untuk node root (Project / Page / Template / Element).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CanvasSpec {
    #[serde(default = "default_canvas_w")]
    pub width: u32,
    #[serde(default = "default_canvas_h")]
    pub height: u32,
    #[serde(default = "default_fps")]
    pub fps: u32,
    #[serde(default)]
    pub background: Option<Paint>,
}

fn default_canvas_w() -> u32 {
    1080
}

fn default_canvas_h() -> u32 {
    1920
}

fn default_fps() -> u32 {
    30
}

impl Default for CanvasSpec {
    fn default() -> Self {
        Self {
            width: 1080,
            height: 1920,
            fps: 30,
            background: None,
        }
    }
}

/// Deklarasi font kustom yang dibundel di dalam paket `.rnf`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FontSpec {
    pub family: String,
    pub rel_path: String,
    #[serde(default = "default_font_weight")]
    pub weight: u16,
    #[serde(default)]
    pub italic: bool,
}

fn default_font_weight() -> u16 {
    400
}

/// Waktu & visibilitas node di timeline relatif terhadap parent-nya.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RonaTiming {
    #[serde(default)]
    pub start: f64,
    #[serde(default)]
    pub duration: Option<f64>,
    #[serde(default)]
    pub z_index: i32,
    #[serde(default = "default_true")]
    pub visible: bool,
    #[serde(default)]
    pub locked: bool,
    #[serde(default)]
    pub solo: bool,
    #[serde(default)]
    pub muted: bool,
}

fn default_true() -> bool {
    true
}

impl Default for RonaTiming {
    fn default() -> Self {
        Self {
            start: 0.0,
            duration: None,
            z_index: 0,
            visible: true,
            locked: false,
            solo: false,
            muted: false,
        }
    }
}

/// Posisi, skala, rotasi, dan jangkar dasar node di ruang parent-nya.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RonaPlacement {
    #[serde(default)]
    pub x: f32,
    #[serde(default)]
    pub y: f32,
    #[serde(default = "default_one")]
    pub scale_x: f32,
    #[serde(default = "default_one")]
    pub scale_y: f32,
    #[serde(default)]
    pub rotation_deg: f32,
    #[serde(default)]
    pub skew_x: f32,
    #[serde(default)]
    pub skew_y: f32,
    #[serde(default = "default_half")]
    pub anchor_x: f32,
    #[serde(default = "default_half")]
    pub anchor_y: f32,
    #[serde(default)]
    pub width: Option<f32>,
    #[serde(default)]
    pub height: Option<f32>,
    #[serde(default)]
    pub x_ratio: Option<f32>,
    #[serde(default)]
    pub y_ratio: Option<f32>,
    #[serde(default)]
    pub width_ratio: Option<f32>,
}

fn default_one() -> f32 {
    1.0
}

fn default_half() -> f32 {
    0.5
}

impl Default for RonaPlacement {
    fn default() -> Self {
        Self {
            x: 0.0,
            y: 0.0,
            scale_x: 1.0,
            scale_y: 1.0,
            rotation_deg: 0.0,
            skew_x: 0.0,
            skew_y: 0.0,
            anchor_x: 0.5,
            anchor_y: 0.5,
            width: None,
            height: None,
            x_ratio: None,
            y_ratio: None,
            width_ratio: None,
        }
    }
}

/// Unit inti universal di ekosistem Rona ("Everything is Rona").
/// Project, Page, Layer, Clip, Text, Element, Template, Transition, dan Effect
/// semuanya direpresentasikan sebagai pohon `Rona` yang komposabel.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Rona {
    pub id: Uuid,
    #[serde(default)]
    pub kind: RonaKind,
    pub name: String,
    #[serde(default)]
    pub timing: RonaTiming,
    #[serde(default)]
    pub placement: RonaPlacement,
    #[serde(default)]
    pub style: RonaStyle,
    #[serde(default)]
    pub anim: RonaAnimation,
    #[serde(default)]
    pub body: RonaBody,
    #[serde(default)]
    pub params: Vec<ParamDef>,
    #[serde(default)]
    pub fonts: Vec<FontSpec>,
    #[serde(default)]
    pub canvas: Option<CanvasSpec>,
    #[serde(default)]
    pub children: Vec<Rona>,
    #[serde(default)]
    pub extra: HashMap<String, serde_json::Value>,
}

impl Rona {
    pub fn new(kind: RonaKind, name: impl Into<String>, body: RonaBody) -> Self {
        Self {
            id: Uuid::new_v4(),
            kind,
            name: name.into(),
            timing: RonaTiming::default(),
            placement: RonaPlacement::default(),
            style: RonaStyle::default(),
            anim: RonaAnimation::default(),
            body,
            params: Vec::new(),
            fonts: Vec::new(),
            canvas: None,
            children: Vec::new(),
            extra: HashMap::new(),
        }
    }

    pub fn with_timing(mut self, timing: RonaTiming) -> Self {
        self.timing = timing;
        self
    }

    pub fn with_placement(mut self, placement: RonaPlacement) -> Self {
        self.placement = placement;
        self
    }

    pub fn with_style(mut self, style: RonaStyle) -> Self {
        self.style = style;
        self
    }

    pub fn with_anim(mut self, anim: RonaAnimation) -> Self {
        self.anim = anim;
        self
    }

    pub fn with_canvas(mut self, canvas: CanvasSpec) -> Self {
        self.canvas = Some(canvas);
        self
    }

    pub fn with_child(mut self, child: Rona) -> Self {
        self.children.push(child);
        self
    }

    pub fn with_children(mut self, children: Vec<Rona>) -> Self {
        self.children.extend(children);
        self
    }

    /// Mencari node secara rekursif berdasarkan `Uuid`.
    pub fn find_by_id(&self, id: Uuid) -> Option<&Rona> {
        if self.id == id {
            return Some(self);
        }
        for child in &self.children {
            if let Some(found) = child.find_by_id(id) {
                return Some(found);
            }
        }
        None
    }

    /// Mencari node secara rekursif (mutable) berdasarkan `Uuid`.
    pub fn find_by_id_mut(&mut self, id: Uuid) -> Option<&mut Rona> {
        if self.id == id {
            return Some(self);
        }
        for child in &mut self.children {
            if let Some(found) = child.find_by_id_mut(id) {
                return Some(found);
            }
        }
        None
    }

    /// Menghitung jumlah seluruh node di pohon (termasuk root).
    pub fn node_count(&self) -> usize {
        1 + self.children.iter().map(Rona::node_count).sum::<usize>()
    }
}
