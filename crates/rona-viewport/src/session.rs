//! `ViewportSession` — titik masuk utama `rona-viewport` yang menyatukan `Scene`,
//! `Camera2D`, `PlaybackClock`, `SnapEngine`, `GizmoController`, dan `RenderContext` (`rona-render`).

use std::collections::HashMap;
use std::sync::Arc;

use rona_core::anim::{prop as anim_prop, Animation, EasingKind, TrackKeyframe};
use rona_core::{
    evaluate_scene, Bindable, Content, EvalContext, Frame, Length, Node, Rect2D, RenderPlan,
    Scene, ScriptRuntime, ShapeGeometry, SizeSpec, TextMeasurer, Transform, Vec2,
};
use rona_render::{AssetStore, FrameProvider, RenderConfig, RenderContext, RenderError};
use serde_json::Value;
use thiserror::Error;
use uuid::Uuid;

use crate::camera::Camera2D;
use crate::clock::PlaybackClock;
use crate::config::{CameraConfig, InteractionConfig, TextResizeBehavior, ViewportConfig};
use crate::crop_edit::CropEditState;
use crate::gizmo::{CursorHint, GizmoConfig, GizmoController, NodeDelta, OverlayFrame};
use crate::input::{PreviewQuality, ViewportEvent, ViewportInput};
use crate::snap::{SnapConfig, SnapEngine};
use crate::vector_edit::{VectorEditState, VectorEditTool, VectorTransform};

#[derive(Debug, Error)]
pub enum ViewportError {
    #[error("Render backend error: {0}")]
    Render(#[from] RenderError),
}

/// Computed camera-crop render plan shared by Desktop (`SurfacePresenter`) and Web/WASM.
#[derive(Debug, Clone, Copy)]
pub struct ViewportCropPlan {
    pub visible: bool,
    pub out_w: u32,
    pub out_h: u32,
    pub canvas_rect: [f32; 4],
    pub view_rect: Option<[f64; 4]>,
    pub cache_key: (u32, u32, Option<[u64; 4]>),
}

#[derive(Debug, Clone)]
struct TextDragOrigin {
    font_size: f32,
    span_font_sizes: Vec<Option<f32>>,
    letter_spacing: f32,
    bg_padding: Option<Vec2>,
    bg_corner_radius: Option<f32>,
}

#[derive(Debug, Clone)]
struct StyleDragOrigin {
    stroke_widths: Vec<f32>,
    corner_radii: [f32; 4],
    shadows: Vec<(Vec2, f32, f32)>,
}

#[derive(Debug, Clone)]
struct NodeDragSnapshot {
    id: Uuid,
    frame: Frame,
    transform: Transform,
    anim: Animation,
    eval_w: f32,
    eval_h: f32,
    text_origin: Option<TextDragOrigin>,
    style_origin: StyleDragOrigin,
}

/// Sesi preview universal yang siap ditempel ke HTML `<canvas>`, egui, Slint, Flutter, atau headless.
pub struct ViewportSession {
    pub scene: Scene,
    pub inputs: HashMap<String, Value>,
    pub script_runtime: Option<Arc<dyn ScriptRuntime>>,
    pub camera: Camera2D,
    pub clock: PlaybackClock,
    pub snap: SnapEngine,
    pub gizmo: GizmoController,
    /// Token gaya visual gizmo untuk renderer GPU Vello (dapat dikustomisasi runtime dari UI).
    pub gizmo_style: crate::overlay_render::GizmoStyle,
    /// Grup/compound clip yang sedang diisolasi untuk diedit isinya (`None` = level root).
    pub edit_scope: Option<Uuid>,
    /// State aktif Vector Edit Mode ala Figma (`None` = mode normal).
    pub vector_edit: Option<VectorEditState>,
    /// State aktif Interactive Crop Mode langsung di viewport (`None` = mode normal).
    pub crop_edit: Option<CropEditState>,
    /// Jika `true`, transformasi di viewport otomatis membuat/memperbarui keyframe pada `clock.time`.
    pub auto_keyframe: bool,
    /// Tingkat kualitas preview (`Quarter`, `Half`, `Full`).
    pub preview_quality: PreviewQuality,
    /// Hint visual untuk host agar menampilkan wireframe/outline.
    pub wireframe: bool,
    /// Hint visual untuk host agar menampilkan grid kanvas.
    pub show_grid: bool,
    /// Padding default (px) untuk `Camera2D::fit_scene`.
    pub fit_padding_px: f32,
    renderer: Option<RenderContext>,
    cached_plan: Option<RenderPlan>,
    last_pointer_screen: Option<Vec2>,
    last_cursor: CursorHint,
    drag_origin_nodes: Vec<NodeDragSnapshot>,
    dirty_eval: bool,
    dirty_render: bool,
    content_revision: u64,
    vector_edit_dirty: bool,
    /// `true` saat Pen Tool aktif menunggu klik pertama di kanvas untuk membuat node Path baru.
    pub pen_drawing_armed: bool,
    pub direct_selection_armed: bool,
    pub shape_builder: Option<crate::shape_builder::MultiShapeBuilderState>,
    background_hex: Option<String>,
    registered_fonts: Vec<Vec<u8>>,
}

impl ViewportSession {
    /// Membuat sesi viewport baru tanpa langsung mengalokasikan GPU (lazy/headless-ready).
    pub fn new(scene: Scene, viewport_w: u32, viewport_h: u32) -> Self {
        let mut camera = Camera2D::new(viewport_w, viewport_h);
        camera.fit_scene(scene.width, scene.height, 32.0);
        let clock = PlaybackClock::new(scene.fps, scene.effective_duration());
        Self {
            scene,
            inputs: HashMap::new(),
            script_runtime: None,
            camera,
            clock,
            snap: SnapEngine::default(),
            gizmo: GizmoController::new(),
            gizmo_style: crate::overlay_render::GizmoStyle::default(),
            edit_scope: None,
            vector_edit: None,
            crop_edit: None,
            auto_keyframe: false,
            preview_quality: PreviewQuality::Full,
            wireframe: false,
            show_grid: false,
            fit_padding_px: 32.0,
            renderer: None,
            cached_plan: None,
            last_pointer_screen: None,
            last_cursor: CursorHint::Default,
            drag_origin_nodes: Vec::new(),
            dirty_eval: true,
            dirty_render: true,
            content_revision: 1,
            vector_edit_dirty: false,
            pen_drawing_armed: false,
            direct_selection_armed: false,
            shape_builder: None,
            background_hex: None,
            registered_fonts: Vec::new(),
        }
    }

    /// Memasang `RenderContext` eksternal (mis. dari `eframe::wgpu`, Slint `wgpu`, atau WebGPU `<canvas>`).
    pub fn attach_renderer(&mut self, mut renderer: RenderContext) {
        if self.background_hex.is_some() {
            renderer.set_background_hex(self.background_hex.clone());
        }
        for font_bytes in &self.registered_fonts {
            renderer.fonts_mut().load_font_bytes(font_bytes);
        }
        self.renderer = Some(renderer);
        self.dirty_render = true;
    }

    /// Mengembalikan daftar nama font sistem OS yang tersedia di `FontRegistry`.
    pub fn system_font_families(&mut self) -> Vec<String> {
        if let Some(ref mut renderer) = self.renderer {
            return renderer.fonts_mut().system_font_families().to_vec();
        }
        let mut reg = rona_render::FontRegistry::new();
        reg.system_font_families().to_vec()
    }

    /// Mengembalikan daftar font weight (100..=900) yang tersedia untuk `family` di `FontRegistry`.
    pub fn available_font_weights(&mut self, family: &str) -> Vec<u16> {
        if let Some(ref mut renderer) = self.renderer {
            return renderer.fonts_mut().available_weights(family);
        }
        let mut reg = rona_render::FontRegistry::new();
        reg.available_weights(family)
    }

    /// Mendaftarkan byte font `.ttf`/`.otf` (mis. dari Fontsource atau file lokal) ke `FontRegistry`
    /// sekaligus menyimpannya agar tetap aktif jika `RenderContext` dipasang ulang.
    pub fn register_font_bytes(&mut self, bytes: Vec<u8>) {
        if bytes.is_empty() {
            return;
        }
        if let Some(ref mut renderer) = self.renderer {
            renderer.fonts_mut().load_font_bytes(&bytes);
        }
        if !self.registered_fonts.iter().any(|b| b.len() == bytes.len() && b == &bytes) {
            self.registered_fonts.push(bytes);
        }
        self.dirty_eval = true;
        self.dirty_render = true;
    }

    /// Mengembalikan `true` bila `RenderContext` (termasuk shared surface device) sudah terpasang.
    pub fn has_renderer(&self) -> bool {
        self.renderer.is_some()
    }

    /// Mengambil kepemilikan `RenderContext` agar bisa dipindahkan saat `ViewportSession` diganti
    /// (mis. `apply_template`, `open_project`, `reset_demo`) tanpa memutus shared `wgpu::Device`.
    pub fn take_renderer(&mut self) -> Option<RenderContext> {
        self.renderer.take()
    }

    /// Menyuntikkan `ScriptRuntime` secara *stateless* (mis. `BoaScriptRuntime` dari `rona-script`).
    pub fn with_script_runtime(mut self, runtime: Arc<dyn ScriptRuntime>) -> Self {
        self.script_runtime = Some(runtime);
        self.dirty_eval = true;
        self
    }

    pub fn set_background_hex(&mut self, bg_hex: Option<String>) {
        self.background_hex = bg_hex.clone();
        if let Some(ref mut renderer) = self.renderer {
            renderer.set_background_hex(bg_hex);
        }
        self.dirty_render = true;
    }

    pub fn set_safe_area_ratio(&mut self, ratio: Option<f32>) {
        self.snap.config.safe_area_ratio = ratio.map(|r| r.clamp(0.01, 0.4));
    }

    pub fn set_grid_step(&mut self, step_px: Option<f32>) {
        self.snap.config.grid_step_px = step_px.filter(|v| v.is_finite() && *v >= 1.0);
        self.show_grid = self.snap.config.grid_step_px.is_some();
    }

    /// Mengembalikan snapshot konfigurasi terpadu `ViewportConfig` (interaksi, gizmo, snap, kamera).
    pub fn config(&self) -> ViewportConfig {
        ViewportConfig {
            interaction: self.gizmo.interaction,
            gizmo: self.gizmo.config,
            snap: self.snap.config,
            camera: CameraConfig {
                min_zoom: self.camera.min_zoom,
                max_zoom: self.camera.max_zoom,
                fit_padding_px: self.fit_padding_px,
            },
        }
    }

    /// Menerapkan seluruh konfigurasi `ViewportConfig` secara atomik (termasuk preset).
    pub fn apply_config(&mut self, cfg: ViewportConfig) {
        self.set_interaction_config(cfg.interaction);
        self.set_gizmo_config(cfg.gizmo);
        self.set_snap_config(cfg.snap);
        self.set_camera_config(cfg.camera);
    }

    /// Mengatur aturan izin & perilaku interaksi viewport secara langsung.
    pub fn set_interaction_config(&mut self, interaction: InteractionConfig) {
        self.gizmo.interaction = interaction;
        if !interaction.can_select() {
            self.gizmo.cancel_drag();
            self.gizmo.clear_selection();
            self.gizmo.hovered = None;
        } else if !interaction.can_multiselect() && self.gizmo.selected.len() > 1 {
            self.gizmo.selected.truncate(1);
        }
    }

    /// Mengatur konfigurasi visual & geometri gizmo viewport.
    pub fn set_gizmo_config(&mut self, mut gizmo: GizmoConfig) {
        gizmo.handle_hit_radius_px = gizmo.handle_hit_radius_px.clamp(4.0, 48.0);
        gizmo.rotate_stem_px = gizmo.rotate_stem_px.clamp(8.0, 120.0);
        self.gizmo.config = gizmo;
    }

    /// Mengatur konfigurasi magnet & smart guides.
    pub fn set_snap_config(&mut self, snap: SnapConfig) {
        self.snap.config = snap;
        self.show_grid = self.snap.config.grid_step_px.is_some();
    }

    /// Mengatur batas zoom & padding default kamera.
    pub fn set_camera_config(&mut self, camera: CameraConfig) {
        let min_z = camera.min_zoom.clamp(0.01, 4.0);
        let max_z = camera.max_zoom.clamp(min_z.max(0.5), 64.0);
        self.camera.min_zoom = min_z;
        self.camera.max_zoom = max_z;
        self.camera.zoom = self.camera.zoom.clamp(min_z, max_z);
        self.fit_padding_px = camera.fit_padding_px.clamp(0.0, 256.0);
    }

    /// Mengembalikan irisan area scene yang saat ini terlihat di layar (untuk culling/tiled render).
    pub fn visible_scene_crop(&self) -> Option<Rect2D> {
        self.camera
            .visible_scene_crop(self.scene.width, self.scene.height)
    }

    /// Menandai `Scene` berubah (edit konten/struktur) agar evaluasi, render, dan RAM Preview Cache diinvalidasi.
    pub fn mark_dirty(&mut self) {
        self.dirty_eval = true;
        self.dirty_render = true;
        self.content_revision = self.content_revision.wrapping_add(1);
    }

    /// Menandai waktu/playhead berubah tanpa menginvalidasi RAM Preview Cache.
    pub fn mark_time_dirty(&mut self) {
        self.dirty_eval = true;
        self.dirty_render = true;
    }

    /// Revisi konten scene saat ini (bertambah hanya saat isi scene/aset diedit, bukan saat playback/seek).
    pub fn content_revision(&self) -> u64 {
        self.content_revision
    }

    /// Mengembalikan `true` bila viewport perlu merender ulang (0% GPU saat diam di mode desain).
    pub fn needs_render(&self) -> bool {
        self.dirty_eval || self.dirty_render || self.clock.is_playing
    }

    /// Memastikan `RenderPlan` pada `clock.time` mutakhir dan mengembalikannya.
    pub fn evaluate(&mut self) -> &RenderPlan {
        if self.dirty_eval || self.cached_plan.is_none() {
            let mut ctx = EvalContext::new().with_inputs(self.inputs.clone());
            if let Some(ref rt) = self.script_runtime {
                ctx = ctx.with_script_runtime(rt.as_ref());
            }
            let plan = if let Some(ref mut renderer) = self.renderer {
                struct RendererTextMeasurer<'r>(std::cell::RefCell<&'r mut RenderContext>);
                impl TextMeasurer for RendererTextMeasurer<'_> {
                    fn measure_text(&self, doc: &rona_core::TextDoc, max_width: Option<f32>) -> Vec2 {
                        self.0.borrow_mut().measure_text_doc_for_layout(doc, max_width)
                    }
                }
                let measurer = RendererTextMeasurer(std::cell::RefCell::new(renderer));
                ctx = ctx.with_text_measurer(&measurer);
                evaluate_scene(&self.scene, self.clock.time, &ctx)
            } else {
                evaluate_scene(&self.scene, self.clock.time, &ctx)
            };
            self.cached_plan = Some(plan);
            self.dirty_eval = false;
            self.dirty_render = true;
        }
        self.cached_plan.as_ref().expect("cached_plan populated")
    }

    /// Menghasilkan data `OverlayFrame` dalam koordinat layar logis (px) untuk gizmo & garis magnet.
    /// Saat playback aktif (`clock.is_playing`), seluruh kontrol seleksi, gizmo, hover, dan garis bantu
    /// disembunyikan agar preview video bersih penuh hingga pengguna menekan Pause.
    pub fn overlay(&mut self) -> OverlayFrame {
        let _ = self.evaluate();
        if self.clock.is_playing {
            let sw = self.scene.width.max(1) as f32;
            let sh = self.scene.height.max(1) as f32;
            let p0 = self.camera.world_to_screen(Vec2::new(0.0, 0.0));
            let p1 = self.camera.world_to_screen(Vec2::new(sw, sh));
            return OverlayFrame {
                scene_rect: Rect2D::new(
                    p0.x.min(p1.x),
                    p0.y.min(p1.y),
                    p0.x.max(p1.x),
                    p0.y.max(p1.y),
                ),
                hover_outline: None,
                selection_box: None,
                member_outlines: Vec::new(),
                handles: Vec::new(),
                guides: Vec::new(),
                path_guides: Vec::new(),
                hud: None,
                marquee_rect: None,
                vector_edit: None,
                shape_builder: None,
                crop_edit: None,
                pen_drawing_armed: false,
                direct_selection_armed: false,
                cursor: if self.gizmo.is_panning() {
                    CursorHint::Grabbing
                } else {
                    CursorHint::Default
                },
            };
        }
        let plan = self.cached_plan.as_ref().expect("cached_plan populated");
        let mut ov = self
            .gizmo
            .build_overlay(plan, &self.camera, self.last_pointer_screen);
        if let Some(ref ce) = self.crop_edit {
            if let Some(item) = plan.items.iter().find(|i| i.node_id == ce.node_id) {
                ov.selection_box = None;
                ov.hover_outline = None;
                ov.member_outlines.clear();
                ov.handles.clear();
                ov.crop_edit = Some(ce.build_overlay(item, &self.camera));
                if !self.gizmo.is_panning() {
                    ov.cursor = ce.cursor_hint(item.rotation);
                }
                return ov;
            }
        }
        if let Some(ref sb) = self.shape_builder {
            ov.selection_box = None;
            ov.hover_outline = None;
            ov.member_outlines.clear();
            ov.handles.clear();
            ov.shape_builder = Some(sb.build_overlay(&self.camera));
            if !self.gizmo.is_panning() {
                ov.cursor = CursorHint::Crosshair;
            }
            return ov;
        }
        if self.pen_drawing_armed && self.vector_edit.is_none() {
            ov.pen_drawing_armed = true;
            ov.selection_box = None;
            ov.hover_outline = None;
            ov.handles.clear();
            if !self.gizmo.is_panning() {
                ov.cursor = CursorHint::Crosshair;
            }
        } else if self.direct_selection_armed && self.vector_edit.is_none() {
            ov.direct_selection_armed = true;
        }
        if let Some(ref ve) = self.vector_edit {
            if let Some((xf, net)) = self.vector_edit_context_ref(ve.node_id) {
                ov.selection_box = None;
                ov.hover_outline = None;
                ov.member_outlines.clear();
                ov.handles.clear();
                ov.vector_edit = Some(ve.build_overlay(
                    net,
                    &xf,
                    &self.camera,
                    self.last_pointer_screen,
                ));
                if !self.gizmo.is_panning() {
                    ov.cursor = ve.cursor();
                }
            }
        }
        ov
    }

    fn vector_edit_context_ref(&self, node_id: Uuid) -> Option<(VectorTransform, &rona_core::VectorNetwork)> {
        let plan = self.cached_plan.as_ref()?;
        let item = plan.items.iter().find(|i| i.node_id == node_id)?;
        let node = find_node_ref(&self.scene.root, node_id)?;
        if let Content::Shape { geometry: ShapeGeometry::Path {
            view_box,
            network: Some(ref net),
            ..
        }, .. } = node.content
        {
            Some((VectorTransform::from_item(item, view_box), net))
        } else {
            None
        }
    }

    fn enter_crop_edit(&mut self, node_id: Uuid, events: &mut Vec<ViewportEvent>) -> bool {
        self.exit_vector_edit(events);
        if self.crop_edit.as_ref().is_some_and(|c| c.node_id == node_id) {
            return true;
        }
        if self.crop_edit.is_some() {
            self.apply_crop_edit(events);
        }
        let Some(node) = find_node_ref(&self.scene.root, node_id) else {
            return false;
        };
        if matches!(node.content, Content::Audio { .. }) {
            return false;
        }
        let ce = CropEditState::new(node);
        self.gizmo.cancel_drag();
        self.drag_origin_nodes.clear();
        self.pen_drawing_armed = false;
        self.direct_selection_armed = false;
        self.shape_builder = None;
        self.gizmo.set_selection(vec![node_id]);
        self.crop_edit = Some(ce);
        self.mark_dirty();
        events.push(ViewportEvent::SelectionChanged { ids: vec![node_id] });
        events.push(ViewportEvent::CropEditChanged { node_id: Some(node_id) });
        true
    }

    fn apply_crop_edit(&mut self, events: &mut Vec<ViewportEvent>) {
        let Some(ce) = self.crop_edit.take() else {
            return;
        };
        let node_id = ce.node_id;
        let dirty = ce.dirty;
        self.mark_dirty();
        if dirty {
            events.push(ViewportEvent::CropCommitted { node_id });
        }
        events.push(ViewportEvent::CropEditChanged { node_id: None });
    }

    fn cancel_crop_edit(&mut self, events: &mut Vec<ViewportEvent>) {
        let Some(ce) = self.crop_edit.take() else {
            return;
        };
        if let Some(node) = find_node_mut(&mut self.scene.root, ce.node_id) {
            ce.cancel(node);
        }
        self.mark_dirty();
        events.push(ViewportEvent::DragCancelled);
        events.push(ViewportEvent::CropEditChanged { node_id: None });
    }

    fn enter_vector_edit(&mut self, node_id: Uuid, tool: VectorEditTool, events: &mut Vec<ViewportEvent>) -> bool {
        let _ = self.evaluate();
        let (eval_w, eval_h) = self
            .cached_plan
            .as_ref()
            .and_then(|p| p.items.iter().find(|i| i.node_id == node_id))
            .map(|it| {
                let (du, dv) = crate::gizmo::warp_scale_factors(it);
                (it.local_bounds.width() / du, it.local_bounds.height() / dv)
            })
            .unwrap_or((160.0, 160.0));
        let ok = find_node_mut(&mut self.scene.root, node_id)
            .is_some_and(|n| VectorEditState::ensure_node_network(n, eval_w, eval_h));
        if !ok {
            return false;
        }
        self.gizmo.cancel_drag();
        self.drag_origin_nodes.clear();
        self.gizmo.set_selection(vec![node_id]);
        self.vector_edit = Some(VectorEditState::new(node_id, tool));
        self.vector_edit_dirty = false;
        self.mark_dirty();
        events.push(ViewportEvent::SelectionChanged { ids: vec![node_id] });
        events.push(ViewportEvent::VectorEditChanged {
            node_id: Some(node_id),
            tool: Some(tool),
        });
        true
    }

    /// Menghitung ulang `frame` dan `view_box` node Path agar gizmo selalu pas 100%
    /// dengan bentuk kurva terbaru tanpa menggeser posisi visualnya di kanvas.
    fn recompute_path_frame_bounds(&mut self, node_id: Uuid) -> bool {
        let Some(node) = find_node_mut(&mut self.scene.root, node_id) else {
            return false;
        };
        let Content::Shape { geometry: ShapeGeometry::Path {
            ref mut d,
            ref mut view_box,
            network: Some(ref mut net),
            ..
        }, .. } = node.content
        else {
            return false;
        };
        let Some([min_x, min_y, new_vb_w, new_vb_h]) = net.tight_bounding_box() else {
            return false;
        };
        let [old_vx, old_vy, old_vw, old_vh] = view_box.unwrap_or([0.0, 0.0, new_vb_w, new_vb_h]);
        let old_vw = old_vw.max(1.0);
        let old_vh = old_vh.max(1.0);

        let scene_w = self.scene.width.max(1) as f32;
        let scene_h = self.scene.height.max(1) as f32;
        let cur_fw = node.frame.width.value.resolve_or(scene_w, old_vw).max(1.0);
        let cur_fh = node.frame.height.value.resolve_or(scene_h, old_vh).max(1.0);

        let sx = cur_fw / old_vw;
        let sy = cur_fh / old_vh;
        let new_fw = (new_vb_w * sx).max(2.0);
        let new_fh = (new_vb_h * sy).max(2.0);

        // Delta posisi sudut kiri-atas di ruang lokal frame sebelum rotasi/skala
        let dx_local = (min_x - old_vx) * sx;
        let dy_local = (min_y - old_vy) * sy;

        // Koreksi pergeseran akibat anchor/rotasi/skala agar titik dunia tetap terkunci 1:1
        let ax = node.transform.anchor.x;
        let ay = node.transform.anchor.y;
        let d_pivot_local_x = dx_local + ax * (new_fw - cur_fw);
        let d_pivot_local_y = dy_local + ay * (new_fh - cur_fh);
        let rad = node.transform.rotation.to_radians();
        let (sin_r, cos_r) = rad.sin_cos();
        let scx = node.transform.scale.x;
        let scy = node.transform.scale.y;
        let px_scaled = d_pivot_local_x * scx;
        let py_scaled = d_pivot_local_y * scy;
        let world_dp_x = px_scaled * cos_r - py_scaled * sin_r;
        let world_dp_y = px_scaled * sin_r + py_scaled * cos_r;

        let new_fx_delta = world_dp_x - ax * (new_fw - cur_fw);
        let new_fy_delta = world_dp_y - ay * (new_fh - cur_fh);

        if min_x.abs() > 1e-4 || min_y.abs() > 1e-4 {
            net.translate(-min_x, -min_y);
        }
        *view_box = Some([0.0, 0.0, new_vb_w, new_vb_h]);
        *d = Bindable::static_val(net.to_svg_path());

        match node.frame.x {
            Length::Px(ref mut x) => *x += new_fx_delta,
            Length::Percent(ref mut p) => *p += (new_fx_delta / scene_w) * 100.0,
            Length::Auto => {}
        }
        match node.frame.y {
            Length::Px(ref mut y) => *y += new_fy_delta,
            Length::Percent(ref mut p) => *p += (new_fy_delta / scene_h) * 100.0,
            Length::Auto => {}
        }
        node.frame.width = SizeSpec::px(new_fw);
        node.frame.height = SizeSpec::px(new_fh);
        true
    }

    fn spawn_pen_path_node(&mut self, world_pt: Vec2, events: &mut Vec<ViewportEvent>) -> Uuid {
        let sw = self.scene.width.max(1) as f32;
        let sh = self.scene.height.max(1) as f32;
        let mut net = rona_core::VectorNetwork::new();
        let v0 = net.add_vertex(world_pt.x, world_pt.y, 0.0);
        let mut node = Node::new(
            "Path",
            Content::Shape { geometry: ShapeGeometry::Path {
                d: Bindable::static_val(net.to_svg_path()),
                view_box: Some([0.0, 0.0, sw, sh]),
                trim_start: 0.0,
                trim_end: 1.0,
                trim_offset: 0.0,
                fill_rule: rona_core::FillRule::NonZero,
                network: Some(net),
            }, morph: None },
        );
        node.frame = Frame::rect(0.0, 0.0, sw, sh);
        node.style.strokes.push(rona_core::StrokeSpec {
            paint: Bindable::static_val(rona_core::Paint::solid("#f4f4f5")),
            width: 2.5,
            ..Default::default()
        });
        let nid = node.id;
        self.scene.root.children.push(node);
        self.gizmo.set_selection(vec![nid]);
        let mut ve = VectorEditState::new(nid, VectorEditTool::Pen);
        ve.begin_pen_pull(v0);
        ve.drawing_new_path = true;
        self.vector_edit = Some(ve);
        self.pen_drawing_armed = false;
        self.direct_selection_armed = false;
        self.vector_edit_dirty = true;
        self.mark_dirty();
        events.push(ViewportEvent::SelectionChanged { ids: vec![nid] });
        events.push(ViewportEvent::VectorEditChanged {
            node_id: Some(nid),
            tool: Some(VectorEditTool::Pen),
        });
        nid
    }

    fn exit_vector_edit(&mut self, events: &mut Vec<ViewportEvent>) {
        self.pen_drawing_armed = false;
        self.direct_selection_armed = false;
        self.shape_builder = None;
        if let Some(ve) = self.vector_edit.take() {
            if self.recompute_path_frame_bounds(ve.node_id) {
                self.mark_dirty();
            }
            self.vector_edit_dirty = false;
            events.push(ViewportEvent::VectorEditChanged {
                node_id: None,
                tool: None,
            });
        }
    }

    fn sync_cursor_event(&mut self, events: &mut Vec<ViewportEvent>) {
        let ov = self.overlay();
        if ov.cursor != self.last_cursor {
            self.last_cursor = ov.cursor;
            events.push(ViewportEvent::CursorChanged { cursor: ov.cursor });
        }
    }

    fn capture_drag_origins(&mut self) {
        self.drag_origin_nodes.clear();
        let eval_map: HashMap<Uuid, (f32, f32)> = self
            .cached_plan
            .as_ref()
            .map(|p| {
                p.items
                    .iter()
                    .map(|it| {
                        let (du, dv) = crate::gizmo::warp_scale_factors(it);
                        (
                            it.node_id,
                            (
                                (it.local_bounds.width() / du).max(1.0),
                                (it.local_bounds.height() / dv).max(1.0),
                            ),
                        )
                    })
                    .collect()
            })
            .unwrap_or_default();

        for &id in &self.gizmo.selected {
            if let Some(node) = find_node_ref(&self.scene.root, id) {
                let (eval_w, eval_h) = eval_map.get(&id).copied().unwrap_or((100.0, 100.0));
                let text_origin = if let Content::Text(ref doc) = node.content {
                    Some(TextDragOrigin {
                        font_size: doc.font_size,
                        span_font_sizes: doc.spans.iter().map(|sp| sp.font_size).collect(),
                        letter_spacing: doc.letter_spacing,
                        bg_padding: doc.background.as_ref().map(|bg| bg.padding),
                        bg_corner_radius: doc.background.as_ref().map(|bg| bg.corner_radius),
                    })
                } else {
                    None
                };
                let style_origin = StyleDragOrigin {
                    stroke_widths: node.style.strokes.iter().map(|s| s.width).collect(),
                    corner_radii: node.style.corners.radius,
                    shadows: node
                        .style
                        .shadows
                        .iter()
                        .map(|sh| (sh.offset, sh.blur, sh.spread))
                        .collect(),
                };
                self.drag_origin_nodes.push(NodeDragSnapshot {
                    id,
                    frame: node.frame,
                    transform: node.transform,
                    anim: node.anim.clone(),
                    eval_w,
                    eval_h,
                    text_origin,
                    style_origin,
                });
            }
        }
    }

    /// Memproses satu `ViewportInput` netral dari host UI dan mengembalikan daftar `ViewportEvent`.
    pub fn apply_input(&mut self, input: ViewportInput) -> Vec<ViewportEvent> {
        let mut events = Vec::new();
        match input {
            ViewportInput::Resize {
                width,
                height,
                scale_factor,
            } => {
                self.camera.set_viewport(width, height, scale_factor);
                events.push(ViewportEvent::CameraChanged {
                    pan: self.camera.pan,
                    zoom: self.camera.zoom,
                });
            }
            ViewportInput::FitScene { padding_px } => {
                self.camera
                    .fit_scene(self.scene.width, self.scene.height, padding_px);
                events.push(ViewportEvent::CameraChanged {
                    pan: self.camera.pan,
                    zoom: self.camera.zoom,
                });
            }
            ViewportInput::ZoomToSelection { padding_px } => {
                let _ = self.evaluate();
                let target_rect = self
                    .cached_plan
                    .as_ref()
                    .and_then(|plan| plan.selection_bounds(&self.gizmo.selected));
                if let Some(rect) = target_rect {
                    self.camera.fit_rect(rect, padding_px);
                } else {
                    self.camera
                        .fit_scene(self.scene.width, self.scene.height, padding_px);
                }
                self.dirty_render = true;
                events.push(ViewportEvent::CameraChanged {
                    pan: self.camera.pan,
                    zoom: self.camera.zoom,
                });
            }
            ViewportInput::SetZoom { zoom } => {
                self.camera.set_zoom_centered(zoom);
                self.dirty_render = true;
                events.push(ViewportEvent::CameraChanged {
                    pan: self.camera.pan,
                    zoom: self.camera.zoom,
                });
            }
            ViewportInput::Pan { delta } => {
                if self.gizmo.interaction.allow_pan {
                    self.camera.pan_by(delta);
                    events.push(ViewportEvent::CameraChanged {
                        pan: self.camera.pan,
                        zoom: self.camera.zoom,
                    });
                }
            }
            ViewportInput::ZoomAt { pos, factor } => {
                if self.gizmo.interaction.allow_zoom {
                    self.camera.zoom_at(pos, factor.clamp(0.1, 10.0));
                    events.push(ViewportEvent::CameraChanged {
                        pan: self.camera.pan,
                        zoom: self.camera.zoom,
                    });
                }
            }
            ViewportInput::PointerDown {
                pos,
                pan,
                modifiers,
                ..
            } => {
                self.last_pointer_screen = Some(pos);
                if self.clock.is_playing && !pan {
                    self.sync_cursor_event(&mut events);
                } else if !pan && self.crop_edit.is_some() {
                    let _ = self.evaluate();
                    let node_id = self.crop_edit.as_ref().unwrap().node_id;
                    let item_opt = self
                        .cached_plan
                        .as_ref()
                        .and_then(|p| p.items.iter().find(|i| i.node_id == node_id))
                        .cloned();
                    let hit = match (item_opt, find_node_ref(&self.scene.root, node_id)) {
                        (Some(item), Some(node)) => self
                            .crop_edit
                            .as_mut()
                            .unwrap()
                            .pointer_down(pos, &item, node, &self.camera),
                        _ => false,
                    };
                    if !hit {
                        self.apply_crop_edit(&mut events);
                    }
                    self.sync_cursor_event(&mut events);
                } else if !pan && self.shape_builder.is_some() {
                    if let Some(ref mut sb) = self.shape_builder {
                        sb.pointer_down(pos, modifiers, &self.camera);
                    }
                    self.sync_cursor_event(&mut events);
                } else if !pan && self.pen_drawing_armed && self.vector_edit.is_none() {
                    let _ = self.evaluate();
                    let world_pt = self.camera.screen_to_world(pos);
                    // Gaya Illustrator: bila mengklik tepat di atas anchor/handle/segmen path yang sudah ada,
                    // masuk ke mode edit Pen pada path tersebut daripada membuat layer path baru.
                    let existing_hit = self.cached_plan.as_ref().and_then(|plan| {
                        let probe = VectorEditState::new(Uuid::nil(), VectorEditTool::Pen);
                        for item in plan.items.iter().rev() {
                            if item.locked {
                                continue;
                            }
                            let Some(node) = find_node_ref(&self.scene.root, item.node_id) else {
                                continue;
                            };
                            let Content::Shape { geometry: ShapeGeometry::Path {
                                view_box,
                                network: Some(net),
                                ..
                            }, .. } = &node.content
                            else {
                                continue;
                            };
                            let xf = VectorTransform::from_item(item, *view_box);
                            if probe.hit_test(pos, net, &xf, &self.camera).is_some() {
                                return Some((item.node_id, xf));
                            }
                        }
                        None
                    });
                    if let Some((nid, xf)) = existing_hit {
                        self.gizmo.set_selection(vec![nid]);
                        let mut ve = VectorEditState::new(nid, VectorEditTool::Pen);
                        // Masuk ke mode edit Pen secara non-destruktif: tampilkan anchor/handle dulu
                        // tanpa menghapus vertex atau membelah segmen pada klik pertama.
                        // Bila yang diklik adalah ujung terbuka (degree <= 1), langsung siapkan sambungan rantai.
                        if let Some(node) = find_node_ref(&self.scene.root, nid) {
                            if let Content::Shape { geometry: ShapeGeometry::Path {
                                network: Some(net),
                                ..
                            }, .. } = &node.content
                            {
                                if let Some(crate::vector_edit::VectorHit::Vertex(v_idx)) =
                                    ve.hit_test(pos, net, &xf, &self.camera)
                                {
                                    ve.selected_vertices = vec![v_idx];
                                    let degree = net
                                        .segments
                                        .iter()
                                        .filter(|s| s.start == v_idx || s.end == v_idx)
                                        .count();
                                    if degree <= 1 {
                                        ve.active_pen_vertex = Some(v_idx);
                                    }
                                }
                            }
                        }
                        self.vector_edit = Some(ve);
                        self.pen_drawing_armed = false;
                        let _ = self.evaluate();
                        events.push(ViewportEvent::SelectionChanged { ids: vec![nid] });
                        events.push(ViewportEvent::VectorEditChanged {
                            node_id: Some(nid),
                            tool: Some(VectorEditTool::Pen),
                        });
                    } else {
                        let _nid = self.spawn_pen_path_node(world_pt, &mut events);
                        // Evaluasi segera agar drag pertama Pen langsung bisa tarik outgoing handle
                        let _ = self.evaluate();
                    }
                    self.sync_cursor_event(&mut events);
                } else if !pan && self.direct_selection_armed && self.vector_edit.is_none() {
                    let _ = self.evaluate();
                    let world_pt = self.camera.screen_to_world(pos);
                    let hit_id = self
                        .cached_plan
                        .as_ref()
                        .and_then(|p| p.items.iter().rev().find(|it| !it.locked && it.world_bounds.min_x <= world_pt.x && world_pt.x <= it.world_bounds.max_x && it.world_bounds.min_y <= world_pt.y && world_pt.y <= it.world_bounds.max_y).map(|it| it.node_id));
                    if let Some(nid) = hit_id {
                        let is_shape = find_node_ref(&self.scene.root, nid)
                            .is_some_and(|n| matches!(n.content, Content::Shape { .. }));
                        if is_shape {
                            let (ew, eh) = self
                                .cached_plan
                                .as_ref()
                                .and_then(|p| p.items.iter().find(|i| i.node_id == nid))
                                .map(|i| (i.local_bounds.width(), i.local_bounds.height()))
                                .unwrap_or((100.0, 100.0));
                            if let Some(node) = find_node_mut(&mut self.scene.root, nid) {
                                VectorEditState::ensure_node_network(node, ew, eh);
                            }
                            self.gizmo.set_selection(vec![nid]);
                            self.vector_edit = Some(VectorEditState::new(nid, VectorEditTool::Move));
                            self.direct_selection_armed = false;
                            self.mark_dirty();
                            let _ = self.evaluate();
                            events.push(ViewportEvent::SelectionChanged { ids: vec![nid] });
                            events.push(ViewportEvent::VectorEditChanged {
                                node_id: Some(nid),
                                tool: Some(VectorEditTool::Move),
                            });
                            let xf_opt = self.cached_plan.as_ref().and_then(|p| {
                                let item = p.items.iter().find(|i| i.node_id == nid)?;
                                let node = find_node_ref(&self.scene.root, nid)?;
                                if let Content::Shape { geometry: ShapeGeometry::Path { view_box, .. }, .. } = node.content {
                                    Some(VectorTransform::from_item(item, view_box))
                                } else {
                                    None
                                }
                            });
                            if let (Some(xf), Some(ref mut ve)) = (xf_opt, self.vector_edit.as_mut()) {
                                if let Some(node) = find_node_mut(&mut self.scene.root, nid) {
                                    if let Content::Shape { geometry: ShapeGeometry::Path {
                                        ref mut d,
                                        network: Some(ref mut net),
                                        ..
                                    }, .. } = node.content
                                    {
                                        if ve.pointer_down(pos, modifiers, net, &xf, &self.camera) {
                                            *d = Bindable::static_val(net.to_svg_path());
                                            self.vector_edit_dirty = true;
                                            self.mark_dirty();
                                        }
                                    }
                                }
                            }
                            self.sync_cursor_event(&mut events);
                        } else {
                            self.gizmo.set_selection(vec![nid]);
                            events.push(ViewportEvent::SelectionChanged { ids: vec![nid] });
                            self.sync_cursor_event(&mut events);
                        }
                    } else {
                        self.gizmo.set_selection(Vec::new());
                        events.push(ViewportEvent::SelectionChanged { ids: Vec::new() });
                        self.sync_cursor_event(&mut events);
                    }
                } else if !pan && self.vector_edit.is_some() {
                    let _ = self.evaluate();
                    let node_id = self.vector_edit.as_ref().unwrap().node_id;
                    let active_tool = self.vector_edit.as_ref().unwrap().tool;
                    let xf_opt = self.cached_plan.as_ref().and_then(|p| {
                        let item = p.items.iter().find(|i| i.node_id == node_id)?;
                        let node = find_node_ref(&self.scene.root, node_id)?;
                        if let Content::Shape { geometry: ShapeGeometry::Path { view_box, .. }, .. } = node.content {
                            Some(VectorTransform::from_item(item, view_box))
                        } else {
                            None
                        }
                    });
                    // Direct Selection (`Move`): klik di luar titik/handle/segmen node aktif =
                    // pindah langsung ke node shape lain, pilih node non-shape, atau blur (keluar edit mode)
                    let mut switch_or_exit = false;
                    if active_tool == VectorEditTool::Move {
                        let hit_current = match (xf_opt.as_ref(), self.vector_edit.as_ref()) {
                            (Some(xf), Some(ve)) => find_node_ref(&self.scene.root, node_id)
                                .and_then(|n| match n.content {
                                    Content::Shape { geometry: ShapeGeometry::Path {
                                        network: Some(ref net),
                                        ..
                                    }, .. } => Some(ve.hit_test(pos, net, xf, &self.camera).is_some()),
                                    _ => None,
                                })
                                .unwrap_or(false),
                            _ => false,
                        };
                        if !hit_current {
                            switch_or_exit = true;
                        }
                    }
                    if switch_or_exit {
                        let world_pt = self.camera.screen_to_world(pos);
                        let other_hit = self.cached_plan.as_ref().and_then(|p| {
                            p.items
                                .iter()
                                .rev()
                                .find(|it| {
                                    !it.locked
                                        && it.node_id != node_id
                                        && it.world_bounds.min_x <= world_pt.x
                                        && world_pt.x <= it.world_bounds.max_x
                                        && it.world_bounds.min_y <= world_pt.y
                                        && world_pt.y <= it.world_bounds.max_y
                                })
                                .map(|it| it.node_id)
                        });
                        // Selesaikan & rapikan bounds node sebelumnya
                        self.exit_vector_edit(&mut events);
                        if let Some(new_id) = other_hit {
                            let is_shape = find_node_ref(&self.scene.root, new_id)
                                .is_some_and(|n| matches!(n.content, Content::Shape { .. }));
                            self.gizmo.set_selection(vec![new_id]);
                            events.push(ViewportEvent::SelectionChanged { ids: vec![new_id] });
                            if is_shape {
                                let _ = self.evaluate();
                                let (ew, eh) = self
                                    .cached_plan
                                    .as_ref()
                                    .and_then(|p| p.items.iter().find(|i| i.node_id == new_id))
                                    .map(|i| (i.local_bounds.width(), i.local_bounds.height()))
                                    .unwrap_or((100.0, 100.0));
                                if let Some(node) = find_node_mut(&mut self.scene.root, new_id) {
                                    VectorEditState::ensure_node_network(node, ew, eh);
                                }
                                self.vector_edit =
                                    Some(VectorEditState::new(new_id, VectorEditTool::Move));
                                self.mark_dirty();
                                events.push(ViewportEvent::VectorEditChanged {
                                    node_id: Some(new_id),
                                    tool: Some(VectorEditTool::Move),
                                });
                            }
                        } else {
                            self.gizmo.set_selection(Vec::new());
                            events.push(ViewportEvent::SelectionChanged { ids: Vec::new() });
                        }
                        self.sync_cursor_event(&mut events);
                    } else {
                        let mut mutated = false;
                        let mut is_dragging = false;
                        if let (Some(xf), Some(ref mut ve)) = (xf_opt, self.vector_edit.as_mut()) {
                            if let Some(node) = find_node_mut(&mut self.scene.root, node_id) {
                                if let Content::Shape { geometry: ShapeGeometry::Path {
                                    ref mut d,
                                    network: Some(ref mut net),
                                    ..
                                }, .. } = node.content
                                {
                                    mutated = ve.pointer_down(pos, modifiers, net, &xf, &self.camera);
                                    is_dragging = ve.is_dragging();
                                    if mutated {
                                        *d = Bindable::static_val(net.to_svg_path());
                                    }
                                }
                            }
                        }
                        if mutated {
                            self.mark_dirty();
                            if is_dragging {
                                self.vector_edit_dirty = true;
                            } else {
                                events.push(ViewportEvent::VectorNetworkCommitted { node_id });
                            }
                        }
                        self.sync_cursor_event(&mut events);
                    }
                } else {
                    let _ = self.evaluate();
                    let plan = self.cached_plan.as_ref().expect("cached_plan populated");
                    let sel_changed =
                        self.gizmo
                            .pointer_down(pos, pan, modifiers, plan, &self.camera);
                    self.capture_drag_origins();
                    if sel_changed {
                        events.push(ViewportEvent::SelectionChanged {
                            ids: self.gizmo.selected.clone(),
                        });
                    }
                    self.sync_cursor_event(&mut events);
                }
            }
            ViewportInput::PointerMove { pos, modifiers } => {
                self.last_pointer_screen = Some(pos);
                if self.clock.is_playing && !self.gizmo.is_panning() {
                    self.sync_cursor_event(&mut events);
                } else if !self.gizmo.is_panning() && self.crop_edit.is_some() {
                    let _ = self.evaluate();
                    let node_id = self.crop_edit.as_ref().unwrap().node_id;
                    let item_opt = self
                        .cached_plan
                        .as_ref()
                        .and_then(|p| p.items.iter().find(|i| i.node_id == node_id))
                        .cloned();
                    let scene_w = self.scene.width.max(1) as f32;
                    let scene_h = self.scene.height.max(1) as f32;
                    let mut mutated = false;
                    if let (Some(item), Some(ce)) = (item_opt, self.crop_edit.as_mut()) {
                        if let Some(node) = find_node_mut(&mut self.scene.root, node_id) {
                            mutated = ce.pointer_move(
                                pos,
                                modifiers,
                                &item,
                                node,
                                &self.camera,
                                scene_w,
                                scene_h,
                            );
                        }
                    }
                    if mutated {
                        self.mark_dirty();
                    }
                    self.sync_cursor_event(&mut events);
                } else if !self.gizmo.is_panning() && self.shape_builder.is_some() {
                    if let Some(ref mut sb) = self.shape_builder {
                        sb.pointer_move(pos, modifiers, &self.camera);
                    }
                    self.sync_cursor_event(&mut events);
                } else if !self.gizmo.is_panning() && self.vector_edit.is_some() {
                    let _ = self.evaluate();
                    let node_id = self.vector_edit.as_ref().unwrap().node_id;
                    let xf_opt = self.cached_plan.as_ref().and_then(|p| {
                        let item = p.items.iter().find(|i| i.node_id == node_id)?;
                        let node = find_node_ref(&self.scene.root, node_id)?;
                        if let Content::Shape { geometry: ShapeGeometry::Path { view_box, .. }, .. } = node.content {
                            Some(VectorTransform::from_item(item, view_box))
                        } else {
                            None
                        }
                    });
                    let mut mutated = false;
                    if let (Some(xf), Some(ref mut ve)) = (xf_opt, self.vector_edit.as_mut()) {
                        if let Some(node) = find_node_mut(&mut self.scene.root, node_id) {
                            if let Content::Shape { geometry: ShapeGeometry::Path {
                                ref mut d,
                                network: Some(ref mut net),
                                ..
                            }, .. } = node.content
                            {
                                mutated = ve.pointer_move(pos, modifiers, net, &xf, &self.camera);
                                if mutated {
                                    *d = Bindable::static_val(net.to_svg_path());
                                }
                            }
                        }
                    }
                    if mutated {
                        self.vector_edit_dirty = true;
                        self.mark_dirty();
                    }
                    self.sync_cursor_event(&mut events);
                } else {
                    let _ = self.evaluate();
                    let plan = self.cached_plan.as_ref().expect("cached_plan populated");
                    let (pan_delta, deltas, hover_changed) =
                        self.gizmo
                            .pointer_move(pos, modifiers, plan, &self.camera, &self.snap);
                    if let Some(dp) = pan_delta {
                        self.camera.pan_by(dp);
                        events.push(ViewportEvent::CameraChanged {
                            pan: self.camera.pan,
                            zoom: self.camera.zoom,
                        });
                    }
                    let total_deltas = self.gizmo.active_total_deltas().to_vec();
                    if !total_deltas.is_empty() && !self.drag_origin_nodes.is_empty() {
                        let scene_w = self.scene.width.max(1) as f32;
                        let scene_h = self.scene.height.max(1) as f32;
                        let scene_dur = self.scene.effective_duration().unwrap_or(6.0);
                        apply_total_deltas_from_snapshots(
                            &mut self.scene.root,
                            &total_deltas,
                            &self.drag_origin_nodes,
                            scene_w,
                            scene_h,
                            self.clock.time,
                            scene_dur,
                            self.auto_keyframe,
                            self.gizmo.interaction.text_resize_behavior,
                        );
                        self.mark_dirty();
                        events.push(ViewportEvent::NodesTransformed { deltas });
                    }
                    if hover_changed {
                        events.push(ViewportEvent::HoverChanged {
                            node_id: self.gizmo.hovered,
                        });
                    }
                    self.sync_cursor_event(&mut events);
                }
            }
            ViewportInput::PointerUp { pos, .. } => {
                self.last_pointer_screen = Some(pos);
                if self.clock.is_playing && !self.gizmo.is_panning() {
                    self.sync_cursor_event(&mut events);
                } else if !self.gizmo.is_panning() && self.crop_edit.is_some() {
                    if let Some(ref mut ce) = self.crop_edit {
                        ce.pointer_up();
                    }
                    self.sync_cursor_event(&mut events);
                } else if !self.gizmo.is_panning() && self.shape_builder.is_some() {
                    if let Some(ref mut sb) = self.shape_builder {
                        sb.pointer_up();
                    }
                    self.sync_cursor_event(&mut events);
                } else if !self.gizmo.is_panning() && self.vector_edit.is_some() {
                    let _ = self.evaluate();
                    let node_id = self.vector_edit.as_ref().unwrap().node_id;
                    let xf_opt = self.cached_plan.as_ref().and_then(|p| {
                        let item = p.items.iter().find(|i| i.node_id == node_id)?;
                        let node = find_node_ref(&self.scene.root, node_id)?;
                        if let Content::Shape { geometry: ShapeGeometry::Path { view_box, .. }, .. } = node.content {
                            Some(VectorTransform::from_item(item, view_box))
                        } else {
                            None
                        }
                    });
                    let mut up_mutated = false;
                    if let (Some(xf), Some(ref mut ve)) = (xf_opt, self.vector_edit.as_mut()) {
                        if let Some(node) = find_node_mut(&mut self.scene.root, node_id) {
                            if let Content::Shape { geometry: ShapeGeometry::Path {
                                ref mut d,
                                network: Some(ref mut net),
                                ..
                            }, .. } = node.content
                            {
                                up_mutated = ve.pointer_up(net, &xf, &self.camera);
                                if up_mutated {
                                    *d = Bindable::static_val(net.to_svg_path());
                                }
                            }
                        }
                    } else if let Some(ref mut ve) = self.vector_edit {
                        ve.cancel_drag();
                    }
                    if up_mutated {
                        self.vector_edit_dirty = true;
                        self.mark_dirty();
                    }
                    if self.vector_edit_dirty {
                        let is_pen_chaining = self.vector_edit.as_ref().is_some_and(|ve| {
                            ve.tool == VectorEditTool::Pen && ve.active_pen_vertex.is_some()
                        });
                        if !is_pen_chaining {
                            if self.recompute_path_frame_bounds(node_id) {
                                self.mark_dirty();
                            }
                            // Jika Pen baru saja menutup loop pada path baru, keluar rapi ke mode normal
                            if self.vector_edit.as_ref().is_some_and(|ve| {
                                ve.drawing_new_path
                                    && ve.tool == VectorEditTool::Pen
                                    && ve.active_pen_vertex.is_none()
                            }) {
                                self.vector_edit = None;
                                events.push(ViewportEvent::VectorEditChanged {
                                    node_id: None,
                                    tool: None,
                                });
                            }
                        }
                        self.vector_edit_dirty = false;
                        events.push(ViewportEvent::VectorNetworkCommitted { node_id });
                    }
                    self.sync_cursor_event(&mut events);
                } else {
                    let _ = self.evaluate();
                    let plan = self.cached_plan.as_ref().expect("cached_plan populated");
                    let (committed, sel_changed) = self.gizmo.pointer_up(plan, &self.camera);
                    self.drag_origin_nodes.clear();
                    if sel_changed {
                        events.push(ViewportEvent::SelectionChanged {
                            ids: self.gizmo.selected.clone(),
                        });
                    }
                    if !committed.is_empty() {
                        events.push(ViewportEvent::TransformCommitted { deltas: committed });
                    }
                    self.sync_cursor_event(&mut events);
                }
            }
            ViewportInput::CancelDrag => {
                if self.crop_edit.is_some() {
                    self.cancel_crop_edit(&mut events);
                    self.sync_cursor_event(&mut events);
                    return events;
                }
                if let Some(ref mut ve) = self.vector_edit {
                    if ve.is_dragging() {
                        ve.cancel_drag();
                        self.vector_edit_dirty = false;
                        events.push(ViewportEvent::DragCancelled);
                        self.sync_cursor_event(&mut events);
                        return events;
                    }
                }
                if self.gizmo.cancel_drag() {
                    let origins = std::mem::take(&mut self.drag_origin_nodes);
                    let mut restored = false;
                    for snap in origins {
                        if let Some(node) = find_node_mut(&mut self.scene.root, snap.id) {
                            node.frame = snap.frame;
                            node.transform = snap.transform;
                            node.anim = snap.anim;
                            if let (Content::Text(ref mut doc), Some(torig)) = (&mut node.content, snap.text_origin) {
                                doc.font_size = torig.font_size;
                                doc.letter_spacing = torig.letter_spacing;
                                for (sp, ofs) in doc.spans.iter_mut().zip(torig.span_font_sizes) {
                                    sp.font_size = ofs;
                                }
                                if let (Some(ref mut bg), Some(pad), Some(cr)) = (&mut doc.background, torig.bg_padding, torig.bg_corner_radius) {
                                    bg.padding = pad;
                                    bg.corner_radius = cr;
                                }
                            }
                            for (st, w) in node.style.strokes.iter_mut().zip(snap.style_origin.stroke_widths) {
                                st.width = w;
                            }
                            node.style.corners.radius = snap.style_origin.corner_radii;
                            for (sh, (off, blur, spread)) in node.style.shadows.iter_mut().zip(snap.style_origin.shadows) {
                                sh.offset = off;
                                sh.blur = blur;
                                sh.spread = spread;
                            }
                            restored = true;
                        }
                    }
                    if restored {
                        self.mark_dirty();
                    }
                    events.push(ViewportEvent::DragCancelled);
                    self.sync_cursor_event(&mut events);
                }
            }
            ViewportInput::DoubleClick { pos } => {
                self.last_pointer_screen = Some(pos);
                if !self.gizmo.interaction.can_double_click_scope() {
                    return events;
                }
                let world_pos = self.camera.screen_to_world(pos);
                let _ = self.evaluate();
                let plan = self.cached_plan.as_ref().expect("cached_plan populated");
                let hit_id = crate::gizmo::hit_test_spatial(plan, world_pos.x, world_pos.y)
                    .map(|i| i.node_id);

                if self.crop_edit.is_some() {
                    self.apply_crop_edit(&mut events);
                    self.sync_cursor_event(&mut events);
                    return events;
                }
                if self.vector_edit.is_some() {
                    let node_id = self.vector_edit.as_ref().unwrap().node_id;
                    let xf_opt = self.cached_plan.as_ref().and_then(|p| {
                        let item = p.items.iter().find(|i| i.node_id == node_id)?;
                        let node = find_node_ref(&self.scene.root, node_id)?;
                        if let Content::Shape { geometry: ShapeGeometry::Path { view_box, .. }, .. } = node.content {
                            Some(VectorTransform::from_item(item, view_box))
                        } else {
                            None
                        }
                    });
                    let mut toggled = false;
                    if let (Some(xf), Some(ref mut ve)) = (xf_opt, self.vector_edit.as_mut()) {
                        if let Some(node) = find_node_mut(&mut self.scene.root, node_id) {
                            if let Content::Shape { geometry: ShapeGeometry::Path {
                                ref mut d,
                                network: Some(ref mut net),
                                ..
                            }, .. } = node.content
                            {
                                toggled = ve.double_click(pos, net, &xf, &self.camera);
                                if toggled {
                                    *d = Bindable::static_val(net.to_svg_path());
                                }
                            }
                        }
                    }
                    if toggled {
                        self.mark_dirty();
                        events.push(ViewportEvent::VectorNetworkCommitted { node_id });
                        self.sync_cursor_event(&mut events);
                        return events;
                    }
                    if hit_id.is_none() || hit_id != Some(node_id) {
                        self.exit_vector_edit(&mut events);
                        self.sync_cursor_event(&mut events);
                    }
                    return events;
                }
                if let Some(id) = hit_id {
                    if let Some(n) = find_node_ref(&self.scene.root, id) {
                        if matches!(n.content, Content::Shape { .. }) {
                            self.enter_vector_edit(id, VectorEditTool::Move, &mut events);
                            self.sync_cursor_event(&mut events);
                            return events;
                        }
                        if matches!(n.content, Content::Image { .. } | Content::Video { .. }) {
                            self.enter_crop_edit(id, &mut events);
                            self.sync_cursor_event(&mut events);
                            return events;
                        }
                    }
                }

                let next_scope = match hit_id {
                    Some(id) => {
                        if find_node_ref(&self.scene.root, id)
                            .is_some_and(|n| !n.children.is_empty())
                        {
                            Some(id)
                        } else {
                            find_parent_group_id(&self.scene.root, id)
                        }
                    }
                    None => None,
                };
                if next_scope != self.edit_scope {
                    self.edit_scope = next_scope;
                    events.push(ViewportEvent::EditScopeChanged {
                        group_id: next_scope,
                    });
                }
            }
            ViewportInput::SetEditScope { group_id } => {
                let valid = group_id.filter(|id| {
                    find_node_ref(&self.scene.root, *id).is_some_and(|n| !n.children.is_empty())
                });
                if valid != self.edit_scope {
                    self.edit_scope = valid;
                    events.push(ViewportEvent::EditScopeChanged { group_id: valid });
                }
            }
            ViewportInput::SetAutoKeyframe { enabled } => {
                self.auto_keyframe = enabled;
            }
            ViewportInput::SetPreviewQuality { quality } => {
                if self.preview_quality != quality {
                    self.preview_quality = quality;
                    self.dirty_render = true;
                }
            }
            ViewportInput::Seek { time } => {
                self.clock.seek(time);
                self.mark_time_dirty();
                events.push(ViewportEvent::TimeChanged {
                    time: self.clock.time,
                });
            }
            ViewportInput::SetPlaying { playing } => {
                if playing {
                    if self.crop_edit.is_some() {
                        self.apply_crop_edit(&mut events);
                    }
                    self.clock.play();
                    self.gizmo.cancel_drag();
                    self.drag_origin_nodes.clear();
                    self.gizmo.hovered = None;
                } else {
                    self.clock.pause();
                }
                self.sync_cursor_event(&mut events);
            }
            ViewportInput::Tick { dt_secs } => {
                if self.clock.tick(dt_secs) {
                    self.mark_time_dirty();
                    events.push(ViewportEvent::TimeChanged {
                        time: self.clock.time,
                    });
                }
            }
            ViewportInput::SyncAudioClock { audio_time_secs } => {
                if self.clock.sync_audio_time(audio_time_secs) {
                    self.mark_time_dirty();
                    events.push(ViewportEvent::TimeChanged {
                        time: self.clock.time,
                    });
                }
            }
            ViewportInput::ClearSelection => {
                self.apply_crop_edit(&mut events);
                self.exit_vector_edit(&mut events);
                if !self.gizmo.selected.is_empty() {
                    self.gizmo.clear_selection();
                    events.push(ViewportEvent::SelectionChanged { ids: Vec::new() });
                }
            }
            ViewportInput::SelectNodes { mut ids } => {
                if self.crop_edit.as_ref().is_some_and(|ce| !ids.contains(&ce.node_id)) {
                    self.apply_crop_edit(&mut events);
                }
                if self.vector_edit.as_ref().is_some_and(|ve| !ids.contains(&ve.node_id)) {
                    self.exit_vector_edit(&mut events);
                }
                if !self.gizmo.interaction.can_select() {
                    ids.clear();
                } else if !self.gizmo.interaction.can_multiselect() && ids.len() > 1 {
                    ids.truncate(1);
                }
                self.gizmo.set_selection(ids.clone());
                events.push(ViewportEvent::SelectionChanged { ids });
            }
            ViewportInput::EnterVectorEdit { node_id, tool } => {
                self.enter_vector_edit(node_id, tool.unwrap_or(VectorEditTool::Move), &mut events);
                self.sync_cursor_event(&mut events);
            }
            ViewportInput::StartPenDrawing => {
                // Jika sedang edit path lain, selesaikan & rapikan bounds-nya dulu
                self.exit_vector_edit(&mut events);
                self.pen_drawing_armed = true;
                self.sync_cursor_event(&mut events);
            }
            ViewportInput::StartDirectSelection => {
                self.pen_drawing_armed = false;
                if let Some(ref mut ve) = self.vector_edit {
                    ve.tool = VectorEditTool::Move;
                    events.push(ViewportEvent::VectorEditChanged {
                        node_id: Some(ve.node_id),
                        tool: Some(VectorEditTool::Move),
                    });
                } else {
                    let selected_shape = self.gizmo.selected.first().copied().filter(|id| {
                        find_node_ref(&self.scene.root, *id)
                            .is_some_and(|n| matches!(n.content, Content::Shape { .. }))
                    });
                    if let Some(nid) = selected_shape {
                        let _ = self.evaluate();
                        let (ew, eh) = self
                            .cached_plan
                            .as_ref()
                            .and_then(|p| p.items.iter().find(|i| i.node_id == nid))
                            .map(|i| (i.local_bounds.width(), i.local_bounds.height()))
                            .unwrap_or((100.0, 100.0));
                        if let Some(node) = find_node_mut(&mut self.scene.root, nid) {
                            VectorEditState::ensure_node_network(node, ew, eh);
                        }
                        self.vector_edit = Some(VectorEditState::new(nid, VectorEditTool::Move));
                        self.mark_dirty();
                        events.push(ViewportEvent::VectorEditChanged {
                            node_id: Some(nid),
                            tool: Some(VectorEditTool::Move),
                        });
                    } else {
                        self.direct_selection_armed = true;
                    }
                }
                self.sync_cursor_event(&mut events);
            }
            ViewportInput::StartMultiShapeBuilder => {
                self.exit_vector_edit(&mut events);
                let selected = self.gizmo.selected.clone();
                if selected.len() >= 2 {
                    let plan = self.evaluate().clone();
                    let mut ordered_ids: Vec<Uuid> = plan
                        .items
                        .iter()
                        .filter(|it| selected.contains(&it.node_id))
                        .map(|it| it.node_id)
                        .collect();
                    ordered_ids.dedup();
                    let mut operands = Vec::new();
                    let mut source_ids = Vec::new();
                    for nid in ordered_ids {
                        let Some(item) = plan.items.iter().find(|it| it.node_id == nid) else {
                            continue;
                        };
                        let Some(node) = self.scene.root.children.iter().find(|n| n.id == nid) else {
                            continue;
                        };
                        let Content::Shape { geometry: ref geom, .. } = node.content else {
                            continue;
                        };
                        let lbw = item.local_bounds.width().max(1.0);
                        let lbh = item.local_bounds.height().max(1.0);
                        let (mut net, view_box) = match geom {
                            ShapeGeometry::Path { d, view_box, network, .. } => {
                                let net = network
                                    .clone()
                                    .unwrap_or_else(|| rona_core::VectorNetwork::from_svg_path(d.fallback()));
                                let vb = (*view_box).or_else(|| net.bounding_box());
                                (net, vb)
                            }
                            other => {
                                let net = rona_core::VectorNetwork::from_shape_geometry(
                                    other,
                                    lbw,
                                    lbh,
                                    node.style.corners.radius[0],
                                );
                                (net, Some([0.0, 0.0, lbw, lbh]))
                            }
                        };
                        let (sx, sy, ox, oy) = if let Some([vx, vy, vw, vh]) = view_box {
                            if vw > 1e-3 && vh > 1e-3 {
                                (lbw / vw, lbh / vh, -vx, -vy)
                            } else {
                                (1.0, 1.0, 0.0, 0.0)
                            }
                        } else {
                            (1.0, 1.0, 0.0, 0.0)
                        };
                        let wm = item.world_matrix;
                        net.transform_affine([
                            wm[0] * sx,
                            wm[1] * sx,
                            wm[2] * sy,
                            wm[3] * sy,
                            wm[0] * (ox * sx) + wm[2] * (oy * sy) + wm[4],
                            wm[1] * (ox * sx) + wm[3] * (oy * sy) + wm[5],
                        ]);
                        source_ids.push(nid);
                        operands.push(net);
                    }
                    if operands.len() >= 2 {
                        self.shape_builder =
                            crate::shape_builder::MultiShapeBuilderState::from_operands(
                                source_ids,
                                &operands,
                            );
                    }
                }
                self.sync_cursor_event(&mut events);
            }
            ViewportInput::ApplyMultiShapeBuilder => {
                if let Some(sb) = self.shape_builder.take() {
                    let results = sb.build_result_networks();
                    if !results.is_empty() {
                        let source_ids = sb.source_node_ids;
                        let mut base_style = rona_core::Style::default();
                        let mut base_role: Option<String> = None;
                        let mut base_z: i32 = 0;
                        let mut base_start: f64 = 0.0;
                        let mut base_duration: Option<f64> = None;
                        let mut found_base = false;
                        let mut insert_at = self.scene.root.children.len();
                        let mut remaining = Vec::with_capacity(self.scene.root.children.len());
                        for (idx, child) in self.scene.root.children.drain(..).enumerate() {
                            if source_ids.contains(&child.id) {
                                insert_at = insert_at.min(idx);
                                if !found_base {
                                    base_style = child.style.clone();
                                    base_role = child.role.clone();
                                    base_z = child.frame.z;
                                    base_start = child.timing.start;
                                    base_duration = child.timing.duration;
                                    found_base = true;
                                }
                            } else {
                                remaining.push(child);
                            }
                        }
                        insert_at = insert_at.min(remaining.len());
                        let multi = results.len() > 1;
                        let mut new_ids = Vec::with_capacity(results.len());
                        for (i, mut net) in results.into_iter().enumerate() {
                            let Some([min_x, min_y, w, h]) = net.tight_bounding_box() else {
                                continue;
                            };
                            let w = w.max(1.0);
                            let h = h.max(1.0);
                            net.translate(-min_x, -min_y);
                            let name = if multi {
                                format!("Shape {}", i + 1)
                            } else {
                                "Shape".to_string()
                            };
                            let mut node = Node::new(
                                name,
                                Content::Shape { geometry: ShapeGeometry::Path {
                                    d: Bindable::static_val(net.to_svg_path()),
                                    view_box: Some([0.0, 0.0, w, h]),
                                    trim_start: 0.0,
                                    trim_end: 1.0,
                                    trim_offset: 0.0,
                                    fill_rule: rona_core::FillRule::EvenOdd,
                                    network: Some(net),
                                }, morph: None },
                            );
                            node.frame = Frame::rect(min_x, min_y, w, h);
                            node.frame.z = base_z;
                            node.style = base_style.clone();
                            node.role = base_role.clone();
                            node.timing.start = base_start;
                            node.timing.duration = base_duration;
                            new_ids.push(node.id);
                            remaining.insert(insert_at + i, node);
                        }
                        self.scene.root.children = remaining;
                        self.gizmo.set_selection(new_ids.clone());
                        self.mark_dirty();
                        events.push(ViewportEvent::SelectionChanged { ids: new_ids });
                    }
                }
                self.sync_cursor_event(&mut events);
            }
            ViewportInput::CancelMultiShapeBuilder => {
                self.shape_builder = None;
                self.sync_cursor_event(&mut events);
            }
            ViewportInput::ExitVectorEdit => {
                self.exit_vector_edit(&mut events);
                self.sync_cursor_event(&mut events);
            }
            ViewportInput::SetVectorTool { tool } => {
                if let Some(ref mut ve) = self.vector_edit {
                    if ve.tool != tool {
                        ve.tool = tool;
                        ve.cancel_drag();
                        let nid = ve.node_id;
                        events.push(ViewportEvent::VectorEditChanged {
                            node_id: Some(nid),
                            tool: Some(tool),
                        });
                    }
                }
                self.sync_cursor_event(&mut events);
            }
            ViewportInput::SetSelectedVertexRadius { radius } => {
                if let Some(ref ve) = self.vector_edit {
                    let nid = ve.node_id;
                    let selected = ve.selected_vertices.clone();
                    let r = radius.max(0.0);
                    let mut changed = false;
                    if let Some(node) = find_node_mut(&mut self.scene.root, nid) {
                        if let Content::Shape { geometry: ShapeGeometry::Path {
                            ref mut d,
                            network: Some(ref mut net),
                            ..
                        }, .. } = node.content
                        {
                            for vi in selected {
                                net.set_vertex_radius(vi, r);
                                changed = true;
                            }
                            if changed {
                                *d = Bindable::static_val(net.to_svg_path());
                            }
                        }
                    }
                    if changed {
                        self.mark_dirty();
                        events.push(ViewportEvent::VectorNetworkCommitted { node_id: nid });
                    }
                }
            }
            ViewportInput::SetSelectedVertexMirroring { mirroring } => {
                if let Some(ref ve) = self.vector_edit {
                    let nid = ve.node_id;
                    let selected = ve.selected_vertices.clone();
                    let mut changed = false;
                    if let Some(node) = find_node_mut(&mut self.scene.root, nid) {
                        if let Content::Shape { geometry: ShapeGeometry::Path {
                            network: Some(ref mut net),
                            ..
                        }, .. } = node.content
                        {
                            for vi in selected {
                                net.set_vertex_mirroring(vi, mirroring);
                                changed = true;
                            }
                        }
                    }
                    if changed {
                        self.mark_dirty();
                        events.push(ViewportEvent::VectorNetworkCommitted { node_id: nid });
                    }
                }
            }
            ViewportInput::DeleteSelectedVertices => {
                if let Some(ref mut ve) = self.vector_edit {
                    let nid = ve.node_id;
                    let mut indices = ve.selected_vertices.clone();
                    indices.sort_unstable();
                    indices.dedup();
                    let mut changed = false;
                    if !indices.is_empty() {
                        if let Some(node) = find_node_mut(&mut self.scene.root, nid) {
                            if let Content::Shape { geometry: ShapeGeometry::Path {
                                ref mut d,
                                network: Some(ref mut net),
                                ..
                            }, .. } = node.content
                            {
                                // Hapus dari indeks terbesar ke terkecil agar indeks tidak bergeser
                                for vi in indices.into_iter().rev() {
                                    net.remove_vertex(vi);
                                    changed = true;
                                }
                                if changed {
                                    *d = Bindable::static_val(net.to_svg_path());
                                }
                            }
                        }
                        ve.selected_vertices.clear();
                        ve.active_pen_vertex = None;
                    }
                    if changed {
                        self.mark_dirty();
                        events.push(ViewportEvent::VectorNetworkCommitted { node_id: nid });
                    }
                }
                self.sync_cursor_event(&mut events);
            }
            ViewportInput::EnterCropEdit { node_id } => {
                self.enter_crop_edit(node_id, &mut events);
                self.sync_cursor_event(&mut events);
            }
            ViewportInput::ApplyCropEdit => {
                self.apply_crop_edit(&mut events);
                self.sync_cursor_event(&mut events);
            }
            ViewportInput::CancelCropEdit => {
                self.cancel_crop_edit(&mut events);
                self.sync_cursor_event(&mut events);
            }
        }
        events
    }

    fn ensure_headless_renderer(&mut self) -> Result<&mut RenderContext, ViewportError> {
        let doc_w = self.scene.width.max(1);
        let doc_h = self.scene.height.max(1);
        if self.renderer.is_none() {
            let cfg = RenderConfig::new(doc_w, doc_h)
                .with_background_opt(self.background_hex.clone());
            self.renderer = Some(RenderContext::new_headless(cfg)?);
        }
        let renderer = self.renderer.as_mut().expect("renderer initialized");
        if renderer.config().background_hex != self.background_hex {
            renderer.set_background_hex(self.background_hex.clone());
        }
        Ok(renderer)
    }

    /// Merender frame aktif langsung ke `wgpu::Texture` milik host (zero-copy untuk egui, Slint, Flutter, WebGPU).
    pub fn render_to_texture(
        &mut self,
        video_provider: Option<&mut dyn FrameProvider>,
        assets: &AssetStore<'_>,
        target_view: &wgpu::TextureView,
    ) -> Result<(), ViewportError> {
        let _ = self.evaluate();
        let plan = self.cached_plan.clone().expect("cached_plan populated");
        let _ = self.ensure_headless_renderer()?;
        let mut tr_provider = rona_render::SceneTransitionProvider::new(&self.scene, video_provider);
        let renderer = self.renderer.as_mut().expect("renderer initialized");
        renderer.render_to_texture(&plan, Some(&mut tr_provider), assets, target_view)?;
        self.dirty_render = false;
        Ok(())
    }

    /// Merender `OverlayFrame` (gizmo, bounding box, guides, vector edit, shape builder) langsung
    /// ke tekstur GPU overlay menggunakan Vello pada pass yang sama dengan scene (0-frame desync).
    pub fn render_overlay_to_texture(
        &mut self,
        width: u32,
        height: u32,
        dpr: f32,
        target_view: &wgpu::TextureView,
    ) -> Result<(), ViewportError> {
        self.render_overlay_to_texture_ex(width, height, dpr, target_view, true)
    }

    /// Varian fleksibel yang dapat melewatkan gambar handle standar ketika handle sudah
    /// dirender via shader SDF analitik di `SurfacePresenter`.
    /// Returns `true` while any viewport pointer drag (gizmo, vector edit, crop, shape builder) is active.
    pub fn is_interactive_dragging(&self) -> bool {
        self.gizmo.is_dragging()
            || self.vector_edit.as_ref().is_some_and(|v| v.is_dragging())
            || self.crop_edit.as_ref().is_some_and(|c| c.is_dragging())
            || self.shape_builder.as_ref().is_some_and(|s| s.is_dragging())
    }

    /// Returns `true` when the active evaluated scene contains heavy media or shaders
    /// (video, transitions, effects, masks, or blurred shadows) that benefit from deferred blit during zoom.
    /// Pure vector & text scenes return `false` so zoom stays 100% live resolution-independent vector.
    pub fn has_heavy_media_or_effects(&self) -> bool {
        let Some(plan) = self.cached_plan.as_ref() else {
            return false;
        };
        plan.items.iter().any(|it| {
            if it.opacity <= 0.004 {
                return false;
            }
            matches!(
                it.content,
                rona_core::ResolvedContent::Video { .. }
                    | rona_core::ResolvedContent::Transition(_)
                    | rona_core::ResolvedContent::Effect(_)
            ) || !it.effects.is_empty()
                || !it.masks.is_empty()
                || it.style.shadows.iter().any(|sh| sh.blur > 0.5)
        })
    }

    pub fn render_overlay_to_texture_ex(
        &mut self,
        width: u32,
        height: u32,
        dpr: f32,
        target_view: &wgpu::TextureView,
        include_handles: bool,
    ) -> Result<(), ViewportError> {
        let overlay = self.overlay();
        self.render_overlay_from_frame(&overlay, width, height, dpr, target_view, include_handles)
    }

    /// Renders a precomputed `OverlayFrame` into `target_view` without recomputing `self.overlay()`.
    pub fn render_overlay_from_frame(
        &mut self,
        overlay: &OverlayFrame,
        width: u32,
        height: u32,
        dpr: f32,
        target_view: &wgpu::TextureView,
        include_handles: bool,
    ) -> Result<(), ViewportError> {
        let vello_scene = crate::overlay_render::build_overlay_vello_scene_ex(
            overlay,
            dpr.max(1.0),
            &self.gizmo_style,
            include_handles,
        );
        let _ = self.ensure_headless_renderer()?;
        let renderer = self.renderer.as_mut().expect("renderer initialized");
        renderer.render_vello_scene_to_texture_with_aa(
            &vello_scene,
            target_view,
            width.max(1),
            height.max(1),
            [0.0, 0.0, 0.0, 0.0],
            vello::AaConfig::Msaa16,
        )?;
        Ok(())
    }

    /// Mengekstrak handle gizmo standar dalam koordinat piksel fisik viewport untuk shader SDF GPU.
    pub fn extract_sdf_handles(
        &mut self,
        viewport_origin: [f32; 2],
        dpr: f32,
    ) -> (
        [rona_render::GizmoHandleGpu; rona_render::MAX_SDF_GIZMO_HANDLES],
        u32,
    ) {
        let overlay = self.overlay();
        self.extract_sdf_handles_from_frame(&overlay, viewport_origin, dpr)
    }

    /// Extracts SDF gizmo handles from a precomputed `OverlayFrame` without recomputing `self.overlay()`.
    pub fn extract_sdf_handles_from_frame(
        &self,
        overlay: &OverlayFrame,
        viewport_origin: [f32; 2],
        dpr: f32,
    ) -> (
        [rona_render::GizmoHandleGpu; rona_render::MAX_SDF_GIZMO_HANDLES],
        u32,
    ) {
        crate::overlay_render::extract_sdf_gizmo_handles(
            overlay,
            viewport_origin,
            dpr,
            &self.gizmo_style,
        )
    }

    /// Computes the exact integer-snapped visible camera crop (`scene_rect ∩ viewport_rect`)
    /// so zoomed-in viewports render only visible physical pixels (0-pixel drift vs SDF gizmos).
    /// When `interactive` is `false` (settled idle view), applies 2x SSAA (up to 2048px) for crisp vectors.
    pub fn compute_viewport_crop(
        &mut self,
        viewport_rect: [f32; 4],
        scene_rect: [f32; 4],
        scale: f32,
        interactive: bool,
    ) -> ViewportCropPlan {
        let _ = self.evaluate();
        let has_active_transition = self.cached_plan.as_ref().is_some_and(|p| {
            p.items.iter().any(|it| {
                it.opacity > 0.004 && matches!(it.content, rona_core::ResolvedContent::Transition(_))
            })
        });
        let vx0 = viewport_rect[0];
        let vy0 = viewport_rect[1];
        let vx1 = vx0 + viewport_rect[2].max(0.0);
        let vy1 = vy0 + viewport_rect[3].max(0.0);
        let sx0 = scene_rect[0];
        let sy0 = scene_rect[1];
        let sw = scene_rect[2].max(1.0);
        let sh = scene_rect[3].max(1.0);
        let sx1 = sx0 + sw;
        let sy1 = sy0 + sh;

        if sx1 <= vx0 || sy1 <= vy0 || sx0 >= vx1 || sy0 >= vy1 {
            return ViewportCropPlan {
                visible: false,
                out_w: 1,
                out_h: 1,
                canvas_rect: [0.0; 4],
                view_rect: None,
                cache_key: (0, 0, None),
            };
        }

        // Phase 1 (After Effects-style Composition Cache):
        // During playback, always render/cache at stable composition resolution * preview_quality
        // with `view_rect = None` so zooming, panning, or entering/leaving transitions NEVER
        // invalidate the VRAM/RAM/Disk playback cache. Pausing immediately switches back to
        // zoomed pure-vector 2x SSAA below.
        if self.clock.is_playing {
            let doc_w = self.scene.width.max(1) as f32;
            let doc_h = self.scene.height.max(1) as f32;
            let q = self.preview_quality.factor().clamp(0.25, 1.0);
            let max_edge = 1280.0_f32;
            let scaled_max = doc_w.max(doc_h) * q;
            let fit = if scaled_max > max_edge {
                max_edge / scaled_max
            } else {
                1.0
            };
            let out_w = (doc_w * q * fit).round().clamp(1.0, 1920.0) as u32;
            let out_h = (doc_h * q * fit).round().clamp(1.0, 1920.0) as u32;
            return ViewportCropPlan {
                visible: true,
                out_w,
                out_h,
                canvas_rect: scene_rect,
                view_rect: None,
                cache_key: (out_w, out_h, None),
            };
        }

        let overflows_viewport =
            sx0 < vx0 - 1.0 || sy0 < vy0 - 1.0 || sx1 > vx1 + 1.0 || sy1 > vy1 + 1.0;

        if overflows_viewport && !has_active_transition {
            let cx0 = sx0.max(vx0).floor();
            let cy0 = sy0.max(vy0).floor();
            let cx1 = sx1.min(vx1).ceil();
            let cy1 = sy1.min(vy1).ceil();
            if cx1 <= cx0 || cy1 <= cy0 {
                return ViewportCropPlan {
                    visible: false,
                    out_w: 1,
                    out_h: 1,
                    canvas_rect: [0.0; 4],
                    view_rect: None,
                    cache_key: (0, 0, None),
                };
            }
            let vis_w = (cx1 - cx0).max(1.0);
            let vis_h = (cy1 - cy0).max(1.0);
            let doc_w = self.scene.width.max(1) as f64;
            let doc_h = self.scene.height.max(1) as f64;
            let doc_x0 = ((cx0 - sx0) as f64 / sw as f64) * doc_w;
            let doc_y0 = ((cy0 - sy0) as f64 / sh as f64) * doc_h;
            let doc_vw = ((cx1 - cx0) as f64 / sw as f64) * doc_w;
            let doc_vh = ((cy1 - cy0) as f64 / sh as f64) * doc_h;
            let s = if scale.is_finite() {
                (scale * self.preview_quality.factor()).clamp(0.25, 2.0)
            } else {
                self.preview_quality.factor()
            };
            // 2x SSAA (maks 2048px) saat pause: dikombinasikan dengan Msaa16 -> 64x effective AA,
            // bebas gerigi di zoom kecil/normal & bebas artefak kotak horizontal fine_area.
            let w1 = (vis_w * s).max(1.0);
            let h1 = (vis_h * s).max(1.0);
            let max1 = w1.max(h1);
            let fast_interact = interactive || self.clock.is_playing || self.is_interactive_dragging();
            let boost = if !fast_interact && max1 < 2048.0 {
                (2048.0 / max1).min(2.0)
            } else {
                1.0
            };
            let out_w = (w1 * boost).round().clamp(1.0, 3840.0) as u32;
            let out_h = (h1 * boost).round().clamp(1.0, 3840.0) as u32;
            let q = |v: f64| -> u64 { (v * 10_000.0).round() as i64 as u64 };
            let vr = [doc_x0, doc_y0, doc_vw, doc_vh];
            return ViewportCropPlan {
                visible: true,
                out_w,
                out_h,
                canvas_rect: [cx0, cy0, vis_w, vis_h],
                view_rect: Some(vr),
                cache_key: (out_w, out_h, Some([q(vr[0]), q(vr[1]), q(vr[2]), q(vr[3])])),
            };
        }

        // Render 1:1 terhadap piksel fisik `scene_rect` saat dokumen masih muat di viewport
        // agar vektor & teks tetap tajam di zoom rendah/menengah (tanpa blur upscale maupun aliasing downscale).
        let s = if scale.is_finite() {
            (scale * self.preview_quality.factor()).clamp(0.25, 2.0)
        } else {
            self.preview_quality.factor()
        };
        let w1 = (sw * s).max(1.0);
        let h1 = (sh * s).max(1.0);
        let max1 = w1.max(h1);
        let fast_interact = interactive || self.clock.is_playing || self.is_interactive_dragging();
        let boost = if !fast_interact && max1 < 2048.0 {
            (2048.0 / max1).min(2.0)
        } else {
            1.0
        };
        let target_w = w1 * boost;
        let target_h = h1 * boost;
        let max_dim = target_w.max(target_h);
        let fit = if max_dim > 3840.0 {
            3840.0 / max_dim
        } else {
            1.0
        };
        let out_w = (target_w * fit).round().max(1.0) as u32;
        let out_h = (target_h * fit).round().max(1.0) as u32;
        ViewportCropPlan {
            visible: true,
            out_w,
            out_h,
            canvas_rect: scene_rect,
            view_rect: None,
            cache_key: (out_w, out_h, None),
        }
    }

    /// Merender frame aktif langsung ke `wgpu::TextureView` pada ukuran output tertentu `(out_w, out_h)`
    /// (zero-copy, zero CPU readback — untuk native `SurfacePresenter` Tauri & WebGPU).
    pub fn render_to_texture_scaled(
        &mut self,
        out_w: u32,
        out_h: u32,
        video_provider: Option<&mut dyn FrameProvider>,
        assets: &AssetStore<'_>,
        target_view: &wgpu::TextureView,
    ) -> Result<(), ViewportError> {
        self.render_to_texture_view(out_w, out_h, None, video_provider, assets, target_view)
    }

    /// Merender area kamera `view_rect` (atau seluruh dokumen bila `None`) langsung ke `wgpu::TextureView`.
    pub fn render_to_texture_view(
        &mut self,
        out_w: u32,
        out_h: u32,
        view_rect: Option<[f64; 4]>,
        video_provider: Option<&mut dyn FrameProvider>,
        assets: &AssetStore<'_>,
        target_view: &wgpu::TextureView,
    ) -> Result<(), ViewportError> {
        let _ = self.evaluate();
        let plan = self.cached_plan.clone().expect("cached_plan populated");
        let doc_w = self.scene.width.max(1);
        let doc_h = self.scene.height.max(1);
        let _ = self.ensure_headless_renderer()?;
        let mut tr_provider = rona_render::SceneTransitionProvider::new(&self.scene, video_provider);
        let renderer = self.renderer.as_mut().expect("renderer initialized");
        renderer.resize(doc_w, doc_h, out_w.max(1), out_h.max(1));
        renderer.set_view_rect(view_rect);
        renderer.render_to_texture(&plan, Some(&mut tr_provider), assets, target_view)?;
        self.dirty_render = false;
        Ok(())
    }

    /// Menghitung dimensi tekstur preview `(out_w, out_h)` berdasarkan faktor skala dan `preview_quality`.
    pub fn compute_scaled_dims(&self, scale: f32) -> (u32, u32) {
        let doc_w = self.scene.width.max(1);
        let doc_h = self.scene.height.max(1);
        let effective_scale = if scale.is_finite() {
            (scale * self.preview_quality.factor()).clamp(0.25, 3.0)
        } else {
            self.preview_quality.factor()
        };
        let max_dim = doc_w.max(doc_h) as f32;
        let cap_scale = (3840.0 / max_dim).min(effective_scale).max(0.25);
        let out_w = ((doc_w as f32 * cap_scale).round() as u32).max(1);
        let out_h = ((doc_h as f32 * cap_scale).round() as u32).max(1);
        (out_w, out_h)
    }

    /// Merender frame aktif ke buffer RGBA8 pada resolusi dokumen 1:1 (dikalikan `preview_quality`).
    pub fn render_to_rgba(
        &mut self,
        video_provider: Option<&mut dyn FrameProvider>,
        assets: &AssetStore<'_>,
    ) -> Result<Vec<u8>, ViewportError> {
        let (_, _, rgba) = self.render_to_rgba_scaled(1.0, video_provider, assets)?;
        Ok(rgba)
    }

    /// Merender frame aktif ke buffer RGBA8 dengan faktor supersampling (mis. 1.5x–3.0x saat zoom berhenti)
    /// dikalikan `preview_quality`, dibatasi maksimal 3840px pada sisi terpanjang agar aman di RAM/GPU.
    pub fn render_to_rgba_scaled(
        &mut self,
        scale: f32,
        video_provider: Option<&mut dyn FrameProvider>,
        assets: &AssetStore<'_>,
    ) -> Result<(u32, u32, Vec<u8>), ViewportError> {
        let _ = self.evaluate();
        let plan = self.cached_plan.clone().expect("cached_plan populated");
        let doc_w = self.scene.width.max(1);
        let doc_h = self.scene.height.max(1);
        let effective_scale = if scale.is_finite() {
            (scale * self.preview_quality.factor()).clamp(0.25, 3.0)
        } else {
            self.preview_quality.factor()
        };
        let max_dim = doc_w.max(doc_h) as f32;
        let cap_scale = (3840.0 / max_dim).min(effective_scale).max(0.25);
        let out_w = ((doc_w as f32 * cap_scale).round() as u32).max(1);
        let out_h = ((doc_h as f32 * cap_scale).round() as u32).max(1);

        let _ = self.ensure_headless_renderer()?;
        let mut tr_provider = rona_render::SceneTransitionProvider::new(&self.scene, video_provider);
        let renderer = self.renderer.as_mut().expect("renderer initialized");
        renderer.resize(doc_w, doc_h, out_w, out_h);
        let rgba = renderer.render_to_rgba(&plan, Some(&mut tr_provider), assets)?;
        self.dirty_render = false;
        Ok((out_w, out_h, rgba))
    }

    /// Menyinkronkan `PackageCatalog` terbaru (termasuk paket eksternal user) ke `EffectRegistry` GPU.
    pub fn sync_catalog(&mut self, catalog: &rona_base::PackageCatalog) {
        if let Some(renderer) = self.renderer.as_mut() {
            renderer.registry_mut().register_catalog(catalog);
        }
    }

    /// Merender real GPU preview (RGBA8) untuk paket transisi, efek visual, atau preset animasi.
    pub fn render_package_preview(
        &mut self,
        catalog: &rona_base::PackageCatalog,
        kind: &str,
        id: &str,
        progress: f32,
        width: u32,
        height: u32,
    ) -> Result<Vec<u8>, ViewportError> {
        let _ = self.ensure_headless_renderer()?;
        let doc_w = self.scene.width.max(1);
        let doc_h = self.scene.height.max(1);
        let renderer = self.renderer.as_mut().expect("renderer initialized");
        let res = crate::preview::render_package_preview_rgba(
            renderer, catalog, kind, id, progress, width, height,
        );
        // Kembalikan ukuran target renderer ke ukuran dokumen aktif
        renderer.resize(doc_w, doc_h, doc_w, doc_h);
        res.map_err(|msg| ViewportError::Render(rona_render::RenderError::Gpu(msg)))
    }

    /// Releases temporary GPU scratch pools & caches held by the headless viewport renderer
    /// (e.g. right before starting a separate headless export `RenderContext`).
    pub fn trim_scratch_buffers(&mut self) {
        if let Some(renderer) = self.renderer.as_mut() {
            renderer.trim_memory();
        }
    }

    /// Zero-CPU WebGPU variant: merender preview paket langsung ke `wgpu::TextureView`.
    #[allow(clippy::too_many_arguments)]
    pub fn render_package_preview_to_texture(
        &mut self,
        catalog: &rona_base::PackageCatalog,
        kind: &str,
        id: &str,
        progress: f32,
        width: u32,
        height: u32,
        target_view: &rona_render::wgpu::TextureView,
    ) -> Result<(), ViewportError> {
        let _ = self.ensure_headless_renderer()?;
        let doc_w = self.scene.width.max(1);
        let doc_h = self.scene.height.max(1);
        let renderer = self.renderer.as_mut().expect("renderer initialized");
        let res = crate::preview::render_package_preview_to_texture(
            renderer,
            catalog,
            kind,
            id,
            progress,
            width,
            height,
            target_view,
        );
        renderer.resize(doc_w, doc_h, doc_w, doc_h);
        res.map_err(|msg| ViewportError::Render(rona_render::RenderError::Gpu(msg)))
    }
}

#[derive(Clone, Copy)]
struct ParentCtx {
    width: f32,
    height: f32,
    rot_deg: f32,
    scale_x: f32,
    scale_y: f32,
    abs_start: f64,
}

#[allow(clippy::too_many_arguments)]
fn apply_total_deltas_from_snapshots(
    root: &mut Node,
    total_deltas: &[NodeDelta],
    snapshots: &[NodeDragSnapshot],
    scene_w: f32,
    scene_h: f32,
    clock_time: f64,
    scene_dur: f64,
    auto_keyframe: bool,
    text_resize_behavior: TextResizeBehavior,
) {
    let root_ctx = ParentCtx {
        width: scene_w.max(1.0),
        height: scene_h.max(1.0),
        rot_deg: 0.0,
        scale_x: 1.0,
        scale_y: 1.0,
        abs_start: 0.0,
    };
    for d in total_deltas {
        if let Some(snap) = snapshots.iter().find(|s| s.id == d.node_id) {
            apply_single_from_snapshot(
                root,
                d,
                snap,
                root_ctx,
                clock_time,
                scene_dur,
                auto_keyframe,
                text_resize_behavior,
            );
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn apply_single_from_snapshot(
    parent: &mut Node,
    d: &NodeDelta,
    snap: &NodeDragSnapshot,
    ctx: ParentCtx,
    clock_time: f64,
    scene_dur: f64,
    auto_keyframe: bool,
    text_resize_behavior: TextResizeBehavior,
) -> bool {
    for child in &mut parent.children {
        let child_abs_start = ctx.abs_start + child.timing.start.max(0.0);
        let child_w = child.frame.width.value.resolve_or(ctx.width, ctx.width).max(1.0);
        let child_h = child.frame.height.value.resolve_or(ctx.height, ctx.height).max(1.0);

        if child.id == d.node_id {
            // Mulai dari snapshot asal drag (nol feedback-loop, nol floating-point drift)
            child.frame = snap.frame;
            child.transform = snap.transform;
            child.anim = snap.anim.clone();

            // Konversi delta dunia kumulatif ke ruang lokal parent (inverse rotation + inverse scale)
            let rad = (-ctx.rot_deg).to_radians();
            let (sin_r, cos_r) = rad.sin_cos();
            let rot_dx = d.dx * cos_r - d.dy * sin_r;
            let rot_dy = d.dx * sin_r + d.dy * cos_r;
            let sx = if ctx.scale_x.abs() > 1e-4 { ctx.scale_x } else { 1.0 };
            let sy = if ctx.scale_y.abs() > 1e-4 { ctx.scale_y } else { 1.0 };
            let local_dx = rot_dx / sx;
            let local_dy = rot_dy / sy;
            let local_dw = d.dw / sx.abs();
            let local_dh = d.dh / sy.abs();

            let node_dur = child.timing.duration.unwrap_or(scene_dur).max(0.05);
            let local_t = (clock_time - child_abs_start).clamp(0.0, node_dur);

            if local_dx.abs() > 1e-6 {
                let next_x = match child.frame.x {
                    Length::Px(ref mut x) => {
                        *x += local_dx;
                        Some(*x)
                    }
                    Length::Percent(ref mut p) => {
                        *p += (local_dx / ctx.width.max(1.0)) * 100.0;
                        Some(*p)
                    }
                    Length::Auto => None,
                };
                if let Some(val) = next_x {
                    maybe_upsert_keyframe(&mut child.anim, anim_prop::FRAME_X, local_t, node_dur, val, auto_keyframe);
                }
            }
            if local_dy.abs() > 1e-6 {
                let next_y = match child.frame.y {
                    Length::Px(ref mut y) => {
                        *y += local_dy;
                        Some(*y)
                    }
                    Length::Percent(ref mut p) => {
                        *p += (local_dy / ctx.height.max(1.0)) * 100.0;
                        Some(*p)
                    }
                    Length::Auto => None,
                };
                if let Some(val) = next_y {
                    maybe_upsert_keyframe(&mut child.anim, anim_prop::FRAME_Y, local_t, node_dur, val, auto_keyframe);
                }
            }

            let orig_w = snap.eval_w.max(1.0);
            let orig_h = snap.eval_h.max(1.0);
            let mut handled_text_resize = false;

            if let Some(target_sc) = d.target_scale_xy {
                // Illustrator Point Type: ubah `transform.scale` secara langsung (bebas stretch & flip),
                // tanpa mengubah `frame.width`/`frame.height` dari Auto dan tanpa reflow glyph.
                let min_sc = 0.005_f32;
                let sx_val = if target_sc.x.abs() < min_sc {
                    if target_sc.x < 0.0 { -min_sc } else { min_sc }
                } else {
                    target_sc.x.clamp(-50.0, 50.0)
                };
                let sy_val = if target_sc.y.abs() < min_sc {
                    if target_sc.y < 0.0 { -min_sc } else { min_sc }
                } else {
                    target_sc.y.clamp(-50.0, 50.0)
                };
                child.transform.scale = Vec2::new(sx_val, sy_val);
                maybe_upsert_keyframe(
                    &mut child.anim,
                    anim_prop::TRANSFORM_SCALE_X,
                    local_t,
                    node_dur,
                    sx_val,
                    auto_keyframe,
                );
                maybe_upsert_keyframe(
                    &mut child.anim,
                    anim_prop::TRANSFORM_SCALE_Y,
                    local_t,
                    node_dur,
                    sy_val,
                    auto_keyframe,
                );
                handled_text_resize = true;
            } else if d.flip_x || d.flip_y {
                // Flip bersih ala Figma saat handle melewati sisi berlawanan
                if d.flip_x {
                    child.transform.scale.x = -snap.transform.scale.x;
                    maybe_upsert_keyframe(
                        &mut child.anim,
                        anim_prop::TRANSFORM_SCALE_X,
                        local_t,
                        node_dur,
                        child.transform.scale.x,
                        auto_keyframe,
                    );
                }
                if d.flip_y {
                    child.transform.scale.y = -snap.transform.scale.y;
                    maybe_upsert_keyframe(
                        &mut child.anim,
                        anim_prop::TRANSFORM_SCALE_Y,
                        local_t,
                        node_dur,
                        child.transform.scale.y,
                        auto_keyframe,
                    );
                }
            }

            if !handled_text_resize
                && (local_dw.abs() > 1e-6 || local_dh.abs() > 1e-6 || d.target_scale.is_some())
                && matches!(child.content, Content::Text(_))
            {
                let has_path = matches!(&child.content, Content::Text(doc) if doc.path.is_some());
                let w_auto = snap.frame.width.is_auto();
                let h_auto = snap.frame.height.is_auto();
                let scale_text_font = d.is_scale_tool
                    || d.is_group_resize
                    || (d.is_corner_resize && text_resize_behavior == TextResizeBehavior::Hybrid);

                if scale_text_font {
                    let scale = d.target_scale.unwrap_or_else(|| {
                        let rw = (orig_w + local_dw) / orig_w;
                        let rh = (orig_h + local_dh) / orig_h;
                        if (rw - 1.0).abs() >= (rh - 1.0).abs() { rw } else { rh }
                    });
                    if scale.is_finite() && scale >= 0.005 {
                        let scale = scale.clamp(0.01, 50.0);
                        if let (Content::Text(ref mut doc), Some(torig)) = (&mut child.content, &snap.text_origin) {
                            doc.font_size = (torig.font_size * scale).clamp(4.0, 800.0);
                            for (sp, ofs) in doc.spans.iter_mut().zip(torig.span_font_sizes.iter()) {
                                if let Some(base_sfs) = ofs {
                                    sp.font_size = Some((base_sfs * scale).clamp(4.0, 800.0));
                                }
                            }
                            if d.is_scale_tool {
                                doc.letter_spacing = torig.letter_spacing * scale;
                                if let (Some(ref mut bg), Some(pad), Some(cr)) =
                                    (&mut doc.background, torig.bg_padding, torig.bg_corner_radius)
                                {
                                    bg.padding.x = (pad.x * scale).clamp(0.0, 400.0);
                                    bg.padding.y = (pad.y * scale).clamp(0.0, 400.0);
                                    bg.corner_radius = (cr * scale).clamp(0.0, 400.0);
                                }
                            }
                            maybe_upsert_keyframe(&mut child.anim, anim_prop::TEXT_FONT_SIZE, local_t, node_dur, doc.font_size, auto_keyframe);
                        }
                        if has_path || !w_auto {
                            let base_w = snap.frame.width.value.resolve_or(ctx.width, orig_w).max(1.0);
                            let nw = (base_w + local_dw).max(1.0);
                            child.frame.width = SizeSpec::px(nw);
                            maybe_upsert_keyframe(&mut child.anim, anim_prop::FRAME_WIDTH, local_t, node_dur, nw, auto_keyframe);
                        }
                        if has_path || !h_auto {
                            let base_h = snap.frame.height.value.resolve_or(ctx.height, orig_h).max(1.0);
                            let nh = (base_h + local_dh).max(1.0);
                            child.frame.height = SizeSpec::px(nh);
                            maybe_upsert_keyframe(&mut child.anim, anim_prop::FRAME_HEIGHT, local_t, node_dur, nh, auto_keyframe);
                        }
                    }
                    handled_text_resize = true;
                } else if !d.is_corner_resize && local_dw.abs() > 1e-6 && w_auto {
                    let nw = (orig_w + local_dw).max(1.0);
                    child.frame.width = SizeSpec::px(nw);
                    maybe_upsert_keyframe(&mut child.anim, anim_prop::FRAME_WIDTH, local_t, node_dur, nw, auto_keyframe);
                    handled_text_resize = true;
                } else if !d.is_corner_resize && local_dh.abs() > 1e-6 && h_auto {
                    if w_auto {
                        child.frame.width = SizeSpec::px(orig_w.max(1.0));
                    }
                    let nh = (orig_h + local_dh).max(1.0);
                    child.frame.height = SizeSpec::px(nh);
                    maybe_upsert_keyframe(&mut child.anim, anim_prop::FRAME_HEIGHT, local_t, node_dur, nh, auto_keyframe);
                    handled_text_resize = true;
                }
            }

            if !handled_text_resize && local_dw.abs() > 1e-6 {
                let next_w = match child.frame.width.value {
                    Length::Px(ref mut w) => {
                        *w = (*w + local_dw).max(1.0);
                        Some(*w)
                    }
                    Length::Percent(ref mut p) => {
                        *p = (*p + (local_dw / ctx.width.max(1.0)) * 100.0).max(0.1);
                        Some(*p)
                    }
                    Length::Auto => None,
                };
                if let Some(val) = next_w {
                    maybe_upsert_keyframe(&mut child.anim, anim_prop::FRAME_WIDTH, local_t, node_dur, val, auto_keyframe);
                }
            }
            if !handled_text_resize && local_dh.abs() > 1e-6 {
                let next_h = match child.frame.height.value {
                    Length::Px(ref mut h) => {
                        *h = (*h + local_dh).max(1.0);
                        Some(*h)
                    }
                    Length::Percent(ref mut p) => {
                        *p = (*p + (local_dh / ctx.height.max(1.0)) * 100.0).max(0.1);
                        Some(*p)
                    }
                    Length::Auto => None,
                };
                if let Some(val) = next_h {
                    maybe_upsert_keyframe(&mut child.anim, anim_prop::FRAME_HEIGHT, local_t, node_dur, val, auto_keyframe);
                }
            }

            if d.is_scale_tool && (local_dw.abs() > 1e-6 || local_dh.abs() > 1e-6 || d.target_scale.is_some()) {
                let scale = d.target_scale.unwrap_or_else(|| {
                    let rw = (orig_w + local_dw) / orig_w;
                    let rh = (orig_h + local_dh) / orig_h;
                    if (rw - 1.0).abs() >= (rh - 1.0).abs() { rw } else { rh }
                });
                if scale.is_finite() && scale >= 0.01 {
                    let scale = scale.clamp(0.05, 50.0);
                    for (stroke, base_w) in child.style.strokes.iter_mut().zip(snap.style_origin.stroke_widths.iter()) {
                        stroke.width = (base_w * scale).clamp(0.25, 400.0);
                    }
                    for (r, base_r) in child.style.corners.radius.iter_mut().zip(snap.style_origin.corner_radii.iter()) {
                        if *base_r > 0.0 {
                            *r = (base_r * scale).clamp(0.0, 2000.0);
                        }
                    }
                    for (sh, (base_off, base_blur, base_spread)) in
                        child.style.shadows.iter_mut().zip(snap.style_origin.shadows.iter())
                    {
                        sh.offset.x = base_off.x * scale;
                        sh.offset.y = base_off.y * scale;
                        sh.blur = (base_blur * scale).clamp(0.0, 500.0);
                        sh.spread = base_spread * scale;
                    }
                }
            }

            if d.drotation_deg.abs() > 1e-6 {
                child.transform.rotation = snap.transform.rotation + d.drotation_deg;
                maybe_upsert_keyframe(
                    &mut child.anim,
                    anim_prop::TRANSFORM_ROTATION,
                    local_t,
                    node_dur,
                    child.transform.rotation,
                    auto_keyframe,
                );
            }

            if d.danchor_x.abs() > 1e-6 || d.danchor_y.abs() > 1e-6 {
                child.transform.anchor.x = (snap.transform.anchor.x + d.danchor_x).clamp(0.0, 1.0);
                child.transform.anchor.y = (snap.transform.anchor.y + d.danchor_y).clamp(0.0, 1.0);
                if d.danchor_x.abs() > 1e-6 {
                    maybe_upsert_keyframe(
                        &mut child.anim,
                        anim_prop::TRANSFORM_ANCHOR_X,
                        local_t,
                        node_dur,
                        child.transform.anchor.x,
                        auto_keyframe,
                    );
                }
                if d.danchor_y.abs() > 1e-6 {
                    maybe_upsert_keyframe(
                        &mut child.anim,
                        anim_prop::TRANSFORM_ANCHOR_Y,
                        local_t,
                        node_dur,
                        child.transform.anchor.y,
                        auto_keyframe,
                    );
                }
            }
            return true;
        }

        if !child.children.is_empty() {
            let child_ctx = ParentCtx {
                width: child_w,
                height: child_h,
                rot_deg: ctx.rot_deg + child.transform.rotation,
                scale_x: ctx.scale_x * child.transform.scale.x,
                scale_y: ctx.scale_y * child.transform.scale.y,
                abs_start: child_abs_start,
            };
            if apply_single_from_snapshot(
                child,
                d,
                snap,
                child_ctx,
                clock_time,
                scene_dur,
                auto_keyframe,
                text_resize_behavior,
            ) {
                return true;
            }
        }
    }
    false
}

/// Memperbarui keyframe aktif pada `local_t` (atau menyisipkan keyframe baru bila track sudah dianimasikan
/// atau `auto_keyframe == true`) agar transformasi di viewport selalu sinkron dengan kurva animasi.
fn maybe_upsert_keyframe(
    anim: &mut Animation,
    prop_path: &str,
    local_t: f64,
    node_dur: f64,
    value: f32,
    auto_keyframe: bool,
) {
    let has_track = anim
        .tracks
        .get(prop_path)
        .is_some_and(|tr| !tr.keyframes.is_empty());
    if !has_track && !auto_keyframe {
        return;
    }
    let tr = anim.tracks.entry(prop_path.to_string()).or_default();
    if let Some(existing) = tr
        .keyframes
        .iter_mut()
        .find(|kf| (kf.resolved_time(node_dur) - local_t).abs() <= 0.05)
    {
        existing.value = value.into();
    } else {
        tr.keyframes
            .push(TrackKeyframe::new(local_t, value).with_easing(EasingKind::CubicBezier([0.42, 0.0, 0.58, 1.0])));
        tr.keyframes.sort_by(|a, b| {
            a.resolved_time(node_dur)
                .total_cmp(&b.resolved_time(node_dur))
        });
    }
}

fn find_node_ref(node: &Node, id: Uuid) -> Option<&Node> {
    if node.id == id {
        return Some(node);
    }
    for child in &node.children {
        if let Some(hit) = find_node_ref(child, id) {
            return Some(hit);
        }
    }
    None
}

fn find_parent_group_id(root: &Node, target: Uuid) -> Option<Uuid> {
    for child in &root.children {
        if child.id == target {
            return None;
        }
        if find_node_ref(child, target).is_some() {
            return Some(child.id);
        }
    }
    None
}

fn find_node_mut(node: &mut Node, id: Uuid) -> Option<&mut Node> {
    if node.id == id {
        return Some(node);
    }
    for child in &mut node.children {
        if let Some(hit) = find_node_mut(child, id) {
            return Some(hit);
        }
    }
    None
}
