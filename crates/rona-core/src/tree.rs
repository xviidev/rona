use std::collections::HashMap;
use serde::{Deserialize, Serialize};
use uuid::Uuid;
use crate::anim::{MotionPreset, RonaAnimation};
use crate::node::{MediaFit, RonaBody};
use crate::style::{Bindable, InputDef, Paint, RonaStyle};

/// Peran semantik sebuah node `Rona` di dalam ekosistem "Everything is Rona".
///
/// Perilaku evaluasi & render sebuah node ditentukan sepenuhnya oleh `body`, `layout`,
/// `repeat`, `timing`, `style`, `audio`, dan `canvas`. `RonaKind` hanya menjadi petunjuk
/// peran struktural/semantik, dengan `Group` (alias `"node"` / `"container"`) sebagai
/// default kontainer universal.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum RonaKind {
    Project,
    Page,
    Layer,
    #[default]
    #[serde(alias = "node", alias = "container")]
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

impl RonaKind {
    /// Mengembalikan `true` jika peran ini adalah peran kontainer/dokumen struktural tingkat atas
    /// yang tidak seharusnya ditimpa otomatis oleh `body.inferred_kind()`.
    pub fn is_structural_role(&self) -> bool {
        matches!(
            self,
            Self::Project | Self::Page | Self::Template | Self::Custom(_)
        )
    }

    /// Mengembalikan `true` jika peran ini merepresentasikan grup/kontainer umum (`Group` atau `Layer` kosong).
    pub fn is_container_role(&self) -> bool {
        matches!(
            self,
            Self::Project | Self::Page | Self::Group | Self::Layer | Self::Template
        )
    }

    /// Menghasilkan `RonaKind` kanonis yang selaras dengan `body` (melebur pemborosan `Layer` pada
    /// kontainer `Empty` menjadi `Group`, sambil mempertahankan peran struktural dokumen).
    pub fn canonical_for_body(&self, body: &RonaBody) -> Self {
        if self.is_structural_role() {
            return self.clone();
        }
        body.inferred_kind()
    }
}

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

/// Properti audio node (mute, volume, fade, pan, equalizer) — satu pintu untuk Track, Group, Video, dan Audio.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct RonaAudio {
    #[serde(default, skip_serializing_if = "is_false")]
    pub muted: bool,
    #[serde(
        default = "default_audio_volume",
        skip_serializing_if = "is_default_audio_volume"
    )]
    pub volume: f32,
    #[serde(default, skip_serializing_if = "is_zero_f64")]
    pub fade_in: f64,
    #[serde(default, skip_serializing_if = "is_zero_f64")]
    pub fade_out: f64,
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
            fade_in: 0.0,
            fade_out: 0.0,
            pan: 0.0,
            eq: crate::AudioEq::default(),
        }
    }
}

impl RonaAudio {
    pub fn is_default(&self) -> bool {
        !self.muted
            && is_default_audio_volume(&self.volume)
            && self.fade_in == 0.0
            && self.fade_out == 0.0
            && self.pan == 0.0
            && self.eq.is_neutral()
    }
}

/// Posisi, skala, rotasi, dan jangkar dasar node di ruang parent-nya.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RonaPlacement {
    #[serde(default)]
    pub x: f32,
    #[serde(default)]
    pub y: f32,
    #[serde(default)]
    pub z_index: i32,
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
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub height_ratio: Option<f32>,
}

fn default_one() -> f32 {
    1.0
}

fn default_half() -> f32 {
    0.5
}

impl RonaPlacement {
    /// Menghitung offset pusat `(dx, dy)` dari `x_ratio`/`y_ratio` di dalam kanvas `canvas_w x canvas_h`.
    pub fn resolve_offset_in(&self, canvas_w: f32, canvas_h: f32) -> (f32, f32) {
        let rx = self.x_ratio.map(|xr| (xr - 0.5) * canvas_w).unwrap_or(0.0);
        let ry = self.y_ratio.map(|yr| (yr - 0.5) * canvas_h).unwrap_or(0.0);
        (rx, ry)
    }

    /// Menghitung skala rasio lebar dari `width_ratio` terhadap lebar alami `natural_w`.
    pub fn resolve_scale_in(&self, natural_w: f32, canvas_w: f32) -> f32 {
        self.width_ratio
            .map(|wr| (canvas_w * wr) / natural_w.max(1.0))
            .unwrap_or(1.0)
    }

    /// Menghitung skala rasio tinggi dari `height_ratio` terhadap tinggi alami `natural_h`.
    pub fn resolve_height_scale_in(&self, natural_h: f32, canvas_h: f32) -> f32 {
        self.height_ratio
            .map(|hr| (canvas_h * hr) / natural_h.max(1.0))
            .unwrap_or(1.0)
    }

    /// Menyelesaikan ukuran kotak efektif `(width, height)` dari piksel eksplisit atau rasio kanvas.
    pub fn resolve_size_in(
        &self,
        natural_w: f32,
        natural_h: f32,
        canvas_w: f32,
        canvas_h: f32,
    ) -> (f32, f32) {
        let w = self
            .width
            .or_else(|| self.width_ratio.map(|wr| canvas_w * wr))
            .unwrap_or(natural_w);
        let h = self
            .height
            .or_else(|| self.height_ratio.map(|hr| canvas_h * hr))
            .unwrap_or(natural_h);
        (w, h)
    }
}

impl Default for RonaPlacement {
    fn default() -> Self {
        Self {
            x: 0.0,
            y: 0.0,
            z_index: 0,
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
            height_ratio: None,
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

/// Spesifikasi tata letak otomatis (flex/stack/wrap) untuk kontainer `Rona` lintas aplikasi.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct LayoutSpec {
    #[serde(default)]
    pub direction: LayoutDirection,
    #[serde(default)]
    pub align: LayoutAlign,
    #[serde(default)]
    pub justify: LayoutJustify,
    #[serde(default)]
    pub gap: f32,
    /// Padding `[top, right, bottom, left]` dalam piksel.
    #[serde(default)]
    pub padding: [f32; 4],
    /// Jika `true` dan ukuran sumbu utama kontainer ditentukan (`placement.width`/`height`),
    /// anak yang melebihi ruang otomatis melipat ke baris/kolom berikutnya.
    #[serde(default, skip_serializing_if = "is_false")]
    pub wrap: bool,
}

impl LayoutSpec {
    pub fn row(gap: f32) -> Self {
        Self {
            direction: LayoutDirection::Row,
            gap,
            ..Default::default()
        }
    }

    pub fn column(gap: f32) -> Self {
        Self {
            direction: LayoutDirection::Column,
            gap,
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

    pub fn with_padding(mut self, padding: [f32; 4]) -> Self {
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
    #[serde(default)]
    pub step_x: f32,
    #[serde(default)]
    pub step_y: f32,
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
        self.step_x = step_x;
        self.step_y = step_y;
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
    #[serde(default)]
    pub kind: RonaKind,
    pub name: String,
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
    pub extra: HashMap<String, serde_json::Value>,
}

impl Rona {
    pub fn new(kind: RonaKind, name: impl Into<String>, body: RonaBody) -> Self {
        Self {
            id: Uuid::new_v4(),
            kind,
            name: name.into(),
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
            extra: HashMap::new(),
        }
    }

    /// Membangun node `Rona` dengan `RonaKind` yang diturunkan otomatis dari `body`
    /// (`Empty` -> `Group`, `Text` -> `Text`, `Video` -> `Clip`, `Audio` -> `Audio`, dst.).
    pub fn from_body(name: impl Into<String>, body: RonaBody) -> Self {
        let kind = body.inferred_kind();
        Self::new(kind, name, body)
    }

    /// Membangun kontainer/grup murni (`RonaKind::Group` + `RonaBody::Empty`).
    pub fn group(name: impl Into<String>) -> Self {
        Self::new(RonaKind::Group, name, RonaBody::Empty)
    }

    /// Membangun root dokumen berkanvas (`RonaKind::Project` + `CanvasSpec`).
    pub fn canvas_root(name: impl Into<String>, width: u32, height: u32, fps: u32) -> Self {
        Self::new(RonaKind::Project, name, RonaBody::Empty).with_canvas(CanvasSpec {
            width: width.max(1),
            height: height.max(1),
            fps: fps.max(1),
            background: None,
        })
    }

    /// Mengembalikan peran semantik kanonis node ini yang diselaraskan dengan `self.body`.
    pub fn effective_kind(&self) -> RonaKind {
        self.kind.canonical_for_body(&self.body)
    }

    /// Menormalisasi `self.kind` pada node ini dan seluruh keturunannya agar selaras dengan `body`
    /// (mis. melebur `Layer` ber-body `Empty` menjadi `Group`, sambil mempertahankan `Project`/`Page`/`Template`).
    pub fn normalize_kinds(&mut self) {
        self.kind = self.effective_kind();
        for child in &mut self.children {
            child.normalize_kinds();
        }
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
        self.anim.in_presets.push(preset);
        self
    }

    pub fn with_out_preset(mut self, preset: MotionPreset) -> Self {
        self.anim.out_presets.push(preset);
        self
    }

    pub fn with_loop_preset(mut self, preset: MotionPreset) -> Self {
        self.anim.loop_presets.push(preset);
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
