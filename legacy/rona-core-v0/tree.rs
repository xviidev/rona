use std::collections::HashMap;
use serde::{Deserialize, Serialize};
use uuid::Uuid;
use crate::anim::{MotionPreset, RonaAnimation};
use crate::node::{MediaFit, RonaBody};
use crate::primitives::{Edges, FlexItem, Length, PositionMode, SizeSpec, Vec2};
use crate::style::{Bindable, InputDef, Paint, RonaStyle};

/// Latar belakang kanvas yang fleksibel: warna/gradien, gambar, video, atau pantulan sumber blur.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum CanvasBackground {
    Paint(Paint),
    Image {
        #[serde(default)]
        asset_id: Option<Uuid>,
        src: Bindable<String>,
        #[serde(default = "default_bg_fit")]
        fit: MediaFit,
        #[serde(default)]
        blur: f32,
        #[serde(default = "default_one")]
        opacity: f32,
    },
    Video {
        #[serde(default)]
        asset_id: Option<Uuid>,
        src: Bindable<String>,
        #[serde(default = "default_bg_fit")]
        fit: MediaFit,
        #[serde(default)]
        in_point: f64,
        #[serde(default = "default_bg_speed")]
        speed: f64,
        #[serde(default)]
        blur: f32,
        #[serde(default = "default_one")]
        opacity: f32,
        #[serde(default = "default_true")]
        loop_media: bool,
    },
    /// Memantulkan sumber media utama di kanvas sebagai background blur (ala video vertikal).
    BlurredSource {
        #[serde(default = "default_bg_blur")]
        blur: f32,
        #[serde(default = "default_one")]
        opacity: f32,
        #[serde(default)]
        tint: Option<String>,
    },
}

fn default_bg_fit() -> MediaFit {
    MediaFit::Cover
}

fn default_bg_speed() -> f64 {
    1.0
}

fn default_bg_blur() -> f32 {
    24.0
}

impl From<Paint> for CanvasBackground {
    fn from(paint: Paint) -> Self {
        Self::Paint(paint)
    }
}

impl CanvasBackground {
    pub fn solid(hex: impl Into<String>) -> Self {
        Self::Paint(Paint::Solid(hex.into()))
    }

    pub fn primary_hex(&self) -> &str {
        match self {
            Self::Paint(p) => p.primary_hex(),
            Self::BlurredSource { tint: Some(t), .. } => t.as_str(),
            _ => "#18181c",
        }
    }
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
    pub background: Option<CanvasBackground>,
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

/// Deklarasi font kustom yang dibundel di dalam paket `.rona`.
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

fn default_true() -> bool {
    true
}

fn is_false(v: &bool) -> bool {
    !*v
}

/// Waktu murni node di timeline relatif terhadap parent-nya.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct RonaTiming {
    #[serde(default)]
    pub start: f64,
    #[serde(default)]
    pub duration: Option<f64>,
}

fn default_audio_volume() -> f32 {
    1.0
}

fn is_default_audio_volume(v: &f32) -> bool {
    (*v - 1.0).abs() <= f32::EPSILON
}

fn is_zero_f64(v: &f64) -> bool {
    *v == 0.0
}

fn is_zero_f32(v: &f32) -> bool {
    *v == 0.0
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
    pub const ZERO: Self = Self { in_sec: 0.0, out_sec: 0.0 };

    pub const fn new(in_sec: f64, out_sec: f64) -> Self {
        Self { in_sec, out_sec }
    }

    pub fn is_zero(&self) -> bool {
        self.in_sec == 0.0 && self.out_sec == 0.0
    }
}

/// Properti audio node (mute, volume, fade, pan, equalizer) — satu pintu untuk seluruh node audio/video/kontainer.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct RonaAudio {
    #[serde(default, skip_serializing_if = "is_false")]
    pub muted: bool,
    #[serde(
        default = "default_audio_volume",
        skip_serializing_if = "is_default_audio_volume"
    )]
    pub volume: f32,
    #[serde(default, skip_serializing_if = "AudioFade::is_zero")]
    pub fade: AudioFade,
    #[serde(default, skip_serializing_if = "is_zero_f32")]
    pub pan: f32,
    #[serde(default, skip_serializing_if = "crate::AudioEq::is_neutral")]
    pub eq: crate::AudioEq,
}

impl Default for RonaAudio {
    fn default() -> Self {
        Self {
            muted: false,
            volume: 1.0,
            fade: AudioFade::ZERO,
            pan: 0.0,
            eq: crate::AudioEq::default(),
        }
    }
}

impl RonaAudio {
    pub fn is_default(&self) -> bool {
        !self.muted
            && is_default_audio_volume(&self.volume)
            && self.fade.is_zero()
            && self.pan == 0.0
            && self.eq.is_neutral()
    }
}

fn default_one() -> f32 {
    1.0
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

fn is_zero_i32(v: &i32) -> bool {
    *v == 0
}

/// Posisi, ukuran, transformasi, dan perilaku flex/flow node di ruang parent-nya (Skema v2).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RonaPlacement {
    #[serde(default, skip_serializing_if = "is_absolute_position")]
    pub position: PositionMode,
    #[serde(default = "default_length_zero", skip_serializing_if = "Length::is_zero_px")]
    pub x: Length,
    #[serde(default = "default_length_zero", skip_serializing_if = "Length::is_zero_px")]
    pub y: Length,
    #[serde(default, skip_serializing_if = "is_zero_i32")]
    pub z: i32,
    #[serde(default, skip_serializing_if = "SizeSpec::is_auto")]
    pub width: SizeSpec,
    #[serde(default, skip_serializing_if = "SizeSpec::is_auto")]
    pub height: SizeSpec,
    #[serde(default = "default_vec2_one", skip_serializing_if = "Vec2::is_one")]
    pub scale: Vec2,
    #[serde(default, skip_serializing_if = "is_zero_f32")]
    pub rotation: f32,
    #[serde(default, skip_serializing_if = "Vec2::is_zero")]
    pub skew: Vec2,
    #[serde(default = "default_vec2_half", skip_serializing_if = "Vec2::is_half")]
    pub anchor: Vec2,
    #[serde(default, skip_serializing_if = "FlexItem::is_default")]
    pub flex: FlexItem,
}

impl RonaPlacement {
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

    /// Nilai `x` dalam piksel (`0.0` jika memakai `Percent`/`Auto`).
    pub fn x_px(&self) -> f32 {
        self.x.px_or_zero()
    }

    /// Nilai `y` dalam piksel (`0.0` jika memakai `Percent`/`Auto`).
    pub fn y_px(&self) -> f32 {
        self.y.px_or_zero()
    }

    pub fn set_x_px(&mut self, x: f32) {
        self.x = Length::Px(x);
    }

    pub fn set_y_px(&mut self, y: f32) {
        self.y = Length::Px(y);
    }

    pub fn width_px(&self) -> Option<f32> {
        self.width.as_px()
    }

    pub fn height_px(&self) -> Option<f32> {
        self.height.as_px()
    }

    pub fn set_width_px(&mut self, w: Option<f32>) {
        self.width.value = w.map(Length::Px).unwrap_or(Length::Auto);
    }

    pub fn set_height_px(&mut self, h: Option<f32>) {
        self.height.value = h.map(Length::Px).unwrap_or(Length::Auto);
    }

    /// Menghitung offset pusat `(dx, dy)` dari `x`/`y` bertipe `Length::Percent` di dalam kanvas `canvas_w x canvas_h`.
    pub fn resolve_offset_in(&self, canvas_w: f32, canvas_h: f32) -> (f32, f32) {
        let rx = match self.x {
            Length::Percent(p) => (p / 100.0 - 0.5) * canvas_w,
            _ => 0.0,
        };
        let ry = match self.y {
            Length::Percent(p) => (p / 100.0 - 0.5) * canvas_h,
            _ => 0.0,
        };
        (rx, ry)
    }

    /// Menghitung skala rasio lebar dari `width.value = Length::Percent(p)` terhadap lebar alami `natural_w`.
    pub fn resolve_scale_in(&self, natural_w: f32, canvas_w: f32) -> f32 {
        match self.width.value {
            Length::Percent(p) => (canvas_w * (p / 100.0)) / natural_w.max(1.0),
            _ => 1.0,
        }
    }

    /// Menghitung skala rasio tinggi dari `height.value = Length::Percent(p)` terhadap tinggi alami `natural_h`.
    pub fn resolve_height_scale_in(&self, natural_h: f32, canvas_h: f32) -> f32 {
        match self.height.value {
            Length::Percent(p) => (canvas_h * (p / 100.0)) / natural_h.max(1.0),
            _ => 1.0,
        }
    }

    /// Menyelesaikan ukuran kotak efektif `(width, height)` dari piksel eksplisit, persentase, dan batas `min`/`max`.
    pub fn resolve_size_in(
        &self,
        natural_w: f32,
        natural_h: f32,
        canvas_w: f32,
        canvas_h: f32,
    ) -> (f32, f32) {
        (
            self.width.resolve(canvas_w, natural_w),
            self.height.resolve(canvas_h, natural_h),
        )
    }
}

impl Default for RonaPlacement {
    fn default() -> Self {
        Self {
            position: PositionMode::Absolute,
            x: Length::Px(0.0),
            y: Length::Px(0.0),
            z: 0,
            width: SizeSpec::AUTO,
            height: SizeSpec::AUTO,
            scale: Vec2::ONE,
            rotation: 0.0,
            skew: Vec2::ZERO,
            anchor: Vec2::HALF,
            flex: FlexItem::default(),
        }
    }
}

/// Arah susunan anak pada kontainer auto-layout.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum LayoutDirection {
    #[default]
    None,
    Row,
    Column,
}

/// Perataan anak di sumbu silang (cross-axis) pada kontainer auto-layout.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum LayoutAlign {
    #[default]
    Start,
    Center,
    End,
}

/// Distribusi anak di sumbu utama (main-axis) pada kontainer auto-layout.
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

/// Mode engine tata letak untuk kontainer auto-layout (Taffy-ready).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum LayoutMode {
    #[default]
    Flex,
    Grid,
}

fn is_flex_mode(m: &LayoutMode) -> bool {
    matches!(m, LayoutMode::Flex)
}

/// Spesifikasi tata letak otomatis (flex/grid/wrap) untuk kontainer `Rona` lintas aplikasi.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct LayoutSpec {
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
    /// Padding 4 sisi (`top`, `right`, `bottom`, `left`) dalam piksel.
    #[serde(default, skip_serializing_if = "Edges::is_zero")]
    pub padding: Edges,
    /// Jika `true` dan ukuran sumbu utama kontainer ditentukan (`placement.width`/`height`),
    /// anak yang melebihi ruang otomatis melipat ke baris/kolom berikutnya.
    #[serde(default, skip_serializing_if = "is_false")]
    pub wrap: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub columns: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rows: Option<u32>,
}

impl LayoutSpec {
    pub fn row(gap: f32) -> Self {
        Self {
            direction: LayoutDirection::Row,
            gap: Vec2::splat(gap),
            ..Default::default()
        }
    }

    pub fn column(gap: f32) -> Self {
        Self {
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

fn is_zero_usize(v: &usize) -> bool {
    *v == 0
}

/// Spesifikasi pengulangan anak node berdasarkan array JSON pada `inputs[input_key]`.
///
/// Mendukung pengulangan linear (`step_x`, `step_y`), grid (`columns > 0`), maupun
/// komposisi langsung dengan auto-layout (`LayoutSpec`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct RepeatSpec {
    pub input_key: String,
    /// Batas maksimum item yang dirender (`0` = tanpa batas).
    #[serde(default)]
    pub limit: usize,
    #[serde(default, skip_serializing_if = "Vec2::is_zero")]
    pub step: Vec2,
    /// Jumlah kolom grid (`0` = linear tanpa lipatan kolom; `> 0` = lipat setiap `columns` item).
    #[serde(default, skip_serializing_if = "is_zero_usize")]
    pub columns: usize,
}

impl RepeatSpec {
    pub fn new(input_key: impl Into<String>) -> Self {
        Self {
            input_key: input_key.into(),
            ..Default::default()
        }
    }

    pub fn with_limit(mut self, limit: usize) -> Self {
        self.limit = limit;
        self
    }

    pub fn with_step(mut self, step_x: f32, step_y: f32) -> Self {
        self.step = Vec2::new(step_x, step_y);
        self
    }

    pub fn with_columns(mut self, columns: usize) -> Self {
        self.columns = columns;
        self
    }
}

/// Unit inti universal di ekosistem Rona ("Everything is Rona").
///
/// Kontainer, kanvas, bentuk vektor, teks, gambar, video, audio, transisi, efek shader,
/// maupun komponen parametrik semuanya direpresentasikan sebagai pohon `Rona` yang komposabel.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Rona {
    pub id: Uuid,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub role: Option<String>,
    #[serde(default = "default_true")]
    pub visible: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub locked: bool,
    #[serde(default)]
    pub timing: RonaTiming,
    #[serde(default)]
    pub placement: RonaPlacement,
    #[serde(default)]
    pub layout: Option<LayoutSpec>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub repeat: Option<RepeatSpec>,
    #[serde(default)]
    pub style: RonaStyle,
    #[serde(default, skip_serializing_if = "RonaAudio::is_default")]
    pub audio: RonaAudio,
    #[serde(default)]
    pub anim: RonaAnimation,
    #[serde(default)]
    pub body: RonaBody,
    #[serde(default)]
    pub inputs: Vec<InputDef>,
    #[serde(default)]
    pub bindings: HashMap<String, String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub script: Option<String>,
    #[serde(default, skip_serializing_if = "is_false")]
    pub script_initialized: bool,
    #[serde(default)]
    pub fonts: Vec<FontSpec>,
    #[serde(default)]
    pub canvas: Option<CanvasSpec>,
    #[serde(default)]
    pub children: Vec<Rona>,
    #[serde(default)]
    pub extras: HashMap<String, serde_json::Value>,
}

impl Rona {
    pub fn new(name: impl Into<String>, body: RonaBody) -> Self {
        Self {
            id: Uuid::new_v4(),
            name: name.into(),
            role: None,
            visible: true,
            locked: false,
            timing: RonaTiming::default(),
            placement: RonaPlacement::default(),
            layout: None,
            repeat: None,
            style: RonaStyle::default(),
            audio: RonaAudio::default(),
            anim: RonaAnimation::default(),
            body,
            inputs: Vec::new(),
            bindings: HashMap::new(),
            script: None,
            script_initialized: false,
            fonts: Vec::new(),
            canvas: None,
            children: Vec::new(),
            extras: HashMap::new(),
        }
    }

    pub fn with_role(mut self, role: impl Into<String>) -> Self {
        self.role = Some(role.into());
        self
    }

    pub fn has_role(&self, role: &str) -> bool {
        self.role.as_deref() == Some(role)
    }

    /// Membangun kontainer/grup murni (`RonaBody::Empty`).
    pub fn group(name: impl Into<String>) -> Self {
        Self::new(name, RonaBody::Empty)
    }

    /// Membangun root dokumen berkanvas (`role = "project"` + `CanvasSpec`).
    pub fn canvas_root(name: impl Into<String>, width: u32, height: u32, fps: u32) -> Self {
        Self::new(name, RonaBody::Empty)
            .with_role("project")
            .with_canvas(CanvasSpec {
                width: width.max(1),
                height: height.max(1),
                fps: fps.max(1),
                background: None,
            })
    }

    pub fn with_audio(mut self, audio: RonaAudio) -> Self {
        self.audio = audio;
        self
    }

    pub fn with_repeat(mut self, repeat: RepeatSpec) -> Self {
        self.repeat = Some(repeat);
        self
    }

    pub fn with_script(mut self, script: impl Into<String>) -> Self {
        self.script = Some(script.into());
        self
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

    pub fn with_in_preset(mut self, preset: MotionPreset) -> Self {
        self.anim.presets.enter.push(preset);
        self
    }

    pub fn with_out_preset(mut self, preset: MotionPreset) -> Self {
        self.anim.presets.exit.push(preset);
        self
    }

    pub fn with_loop_preset(mut self, preset: MotionPreset) -> Self {
        self.anim.presets.active.push(preset);
        self
    }

    pub fn with_layout(mut self, layout: LayoutSpec) -> Self {
        self.layout = Some(layout);
        self
    }

    pub fn with_input(mut self, input: InputDef) -> Self {
        self.inputs.push(input);
        self
    }

    pub fn with_inputs(mut self, inputs: impl IntoIterator<Item = InputDef>) -> Self {
        self.inputs.extend(inputs);
        self
    }

    /// Mengikat properti node (mis. `"width"`, `"font_size"`, `"x"`, `"opacity"`, `"visible"`) ke nama input.
    pub fn with_binding(
        mut self,
        property: impl Into<String>,
        input_name: impl Into<String>,
    ) -> Self {
        self.bindings.insert(property.into(), input_name.into());
        self
    }

    pub fn with_bindings(
        mut self,
        bindings: impl IntoIterator<Item = (String, String)>,
    ) -> Self {
        self.bindings.extend(bindings);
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

    /// Menghitung durasi efektif pohon berdasarkan `timing.duration` atau rentang maksimum anak-anaknya.
    pub fn effective_duration(&self) -> Option<f64> {
        if let Some(d) = self.timing.duration {
            return Some(d);
        }
        let mut max_end: Option<f64> = None;
        for child in &self.children {
            if let Some(cd) = child.effective_duration() {
                let end = (child.timing.start + cd).max(0.0);
                max_end = Some(max_end.map_or(end, |m| m.max(end)));
            }
        }
        max_end
    }

    /// Mengumpulkan seluruh `Uuid` aset media/komponen yang dirujuk di dalam pohon.
    pub fn collect_asset_ids(&self) -> Vec<Uuid> {
        let mut ids = Vec::new();
        self.collect_asset_ids_inner(&mut ids);
        ids
    }

    fn collect_asset_ids_inner(&self, out: &mut Vec<Uuid>) {
        if let Some(bg) = self.canvas.as_ref().and_then(|c| c.background.as_ref()) {
            let bg_id = match bg {
                CanvasBackground::Image { asset_id, .. }
                | CanvasBackground::Video { asset_id, .. } => *asset_id,
                _ => None,
            };
            if let Some(id) = bg_id {
                if !out.contains(&id) {
                    out.push(id);
                }
            }
        }
        let maybe_id = match &self.body {
            RonaBody::Image { asset_id, .. }
            | RonaBody::Video { asset_id, .. }
            | RonaBody::Audio { asset_id, .. } => *asset_id,
            RonaBody::ComponentRef { target_id, .. } => Some(*target_id),
            _ => None,
        };
        if let Some(id) = maybe_id {
            if !out.contains(&id) {
                out.push(id);
            }
        }
        for child in &self.children {
            child.collect_asset_ids_inner(out);
        }
    }

    /// Menggandakan subtree node dengan `Uuid` baru pada setiap node (siap untuk duplikasi layer/klip).
    pub fn clone_with_new_ids(&self) -> Rona {
        let mut id_map = HashMap::new();
        let mut cloned = self.clone_collecting_ids(&mut id_map);
        cloned.remap_internal_ids(&id_map);
        cloned
    }

    fn clone_collecting_ids(&self, id_map: &mut HashMap<Uuid, Uuid>) -> Rona {
        let mut cloned = self.clone();
        let new_id = Uuid::new_v4();
        id_map.insert(self.id, new_id);
        cloned.id = new_id;
        cloned.children = self
            .children
            .iter()
            .map(|child| child.clone_collecting_ids(id_map))
            .collect();
        cloned
    }

    fn remap_internal_ids(&mut self, id_map: &HashMap<Uuid, Uuid>) {
        for mask in &mut self.style.masks {
            if let Some(ref mut mask_id) = mask.mask_node_id {
                if let Some(&new_id) = id_map.get(mask_id) {
                    *mask_id = new_id;
                }
            }
        }
        match &mut self.body {
            RonaBody::Transition {
                target_a, target_b, ..
            } => {
                if let Some(ref mut id) = target_a {
                    if let Some(&new_id) = id_map.get(id) {
                        *id = new_id;
                    }
                }
                if let Some(ref mut id) = target_b {
                    if let Some(&new_id) = id_map.get(id) {
                        *id = new_id;
                    }
                }
            }
            RonaBody::ComponentRef { target_id, .. } => {
                if let Some(&new_id) = id_map.get(target_id) {
                    *target_id = new_id;
                }
            }
            _ => {}
        }
        for child in &mut self.children {
            child.remap_internal_ids(id_map);
        }
    }
}
