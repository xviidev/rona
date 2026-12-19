//! `ViewportSession` — titik masuk utama `rona-viewport` yang menyatukan `Scene`,
//! `Camera2D`, `PlaybackClock`, `SnapEngine`, `GizmoController`, dan `RenderContext` (`rona-render`).

use std::collections::HashMap;
use std::sync::Arc;

use rona_core::anim::{prop as anim_prop, Animation, EasingKind, TrackKeyframe};
use rona_core::{
    evaluate_scene, EvalContext, Frame, Length, Node, Rect2D, RenderPlan, Scene, ScriptRuntime,
    Transform, Vec2,
};
use rona_render::{AssetStore, FrameProvider, RenderConfig, RenderContext, RenderError};
use serde_json::Value;
use thiserror::Error;
use uuid::Uuid;

use crate::camera::Camera2D;
use crate::clock::PlaybackClock;
use crate::gizmo::{CursorHint, GizmoController, NodeDelta, OverlayFrame};
use crate::input::{PreviewQuality, ViewportEvent, ViewportInput};
use crate::snap::SnapEngine;

#[derive(Debug, Error)]
pub enum ViewportError {
    #[error("Render backend error: {0}")]
    Render(#[from] RenderError),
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
    /// Grup/compound clip yang sedang diisolasi untuk diedit isinya (`None` = level root).
    pub edit_scope: Option<Uuid>,
    /// Jika `true`, transformasi di viewport otomatis membuat/memperbarui keyframe pada `clock.time`.
    pub auto_keyframe: bool,
    /// Tingkat kualitas preview (`Quarter`, `Half`, `Full`).
    pub preview_quality: PreviewQuality,
    /// Hint visual untuk host agar menampilkan wireframe/outline.
    pub wireframe: bool,
    /// Hint visual untuk host agar menampilkan grid kanvas.
    pub show_grid: bool,
    renderer: Option<RenderContext>,
    cached_plan: Option<RenderPlan>,
    last_pointer_screen: Option<Vec2>,
    last_cursor: CursorHint,
    drag_origin_nodes: Vec<(Uuid, Frame, Transform, Animation)>,
    dirty_eval: bool,
    dirty_render: bool,
    background_hex: Option<String>,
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
            edit_scope: None,
            auto_keyframe: false,
            preview_quality: PreviewQuality::Full,
            wireframe: false,
            show_grid: false,
            renderer: None,
            cached_plan: None,
            last_pointer_screen: None,
            last_cursor: CursorHint::Default,
            drag_origin_nodes: Vec::new(),
            dirty_eval: true,
            dirty_render: true,
            background_hex: None,
        }
    }

    /// Memasang `RenderContext` eksternal (mis. dari `eframe::wgpu`, Slint `wgpu`, atau WebGPU `<canvas>`).
    pub fn attach_renderer(&mut self, mut renderer: RenderContext) {
        if self.background_hex.is_some() {
            renderer.set_background_hex(self.background_hex.clone());
        }
        self.renderer = Some(renderer);
        self.dirty_render = true;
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

    /// Mengembalikan irisan area scene yang saat ini terlihat di layar (untuk culling/tiled render).
    pub fn visible_scene_crop(&self) -> Option<Rect2D> {
        self.camera
            .visible_scene_crop(self.scene.width, self.scene.height)
    }

    /// Menandai `Scene` berubah agar evaluasi & render dijalankan pada frame berikutnya.
    pub fn mark_dirty(&mut self) {
        self.dirty_eval = true;
        self.dirty_render = true;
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
            self.cached_plan = Some(evaluate_scene(&self.scene, self.clock.time, &ctx));
            self.dirty_eval = false;
            self.dirty_render = true;
        }
        self.cached_plan.as_ref().expect("cached_plan populated")
    }

    /// Menghasilkan data `OverlayFrame` dalam koordinat layar logis (px) untuk gizmo & garis magnet.
    pub fn overlay(&mut self) -> OverlayFrame {
        let _ = self.evaluate();
        let plan = self.cached_plan.as_ref().expect("cached_plan populated");
        self.gizmo
            .build_overlay(plan, &self.camera, self.last_pointer_screen)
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
        for &id in &self.gizmo.selected {
            if let Some(node) = find_node_ref(&self.scene.root, id) {
                self.drag_origin_nodes.push((
                    id,
                    node.frame.clone(),
                    node.transform.clone(),
                    node.anim.clone(),
                ));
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
            ViewportInput::Pan { delta } => {
                self.camera.pan_by(delta);
                events.push(ViewportEvent::CameraChanged {
                    pan: self.camera.pan,
                    zoom: self.camera.zoom,
                });
            }
            ViewportInput::ZoomAt { pos, factor } => {
                self.camera.zoom_at(pos, factor.clamp(0.1, 10.0));
                events.push(ViewportEvent::CameraChanged {
                    pan: self.camera.pan,
                    zoom: self.camera.zoom,
                });
            }
            ViewportInput::PointerDown {
                pos,
                pan,
                modifiers,
                ..
            } => {
                self.last_pointer_screen = Some(pos);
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
            ViewportInput::PointerMove { pos, modifiers } => {
                self.last_pointer_screen = Some(pos);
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
                if !deltas.is_empty() {
                    let scene_w = self.scene.width.max(1) as f32;
                    let scene_h = self.scene.height.max(1) as f32;
                    let scene_dur = self.scene.effective_duration().unwrap_or(6.0);
                    apply_deltas_to_scene(
                        &mut self.scene.root,
                        &deltas,
                        scene_w,
                        scene_h,
                        self.clock.time,
                        scene_dur,
                        self.auto_keyframe,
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
            ViewportInput::PointerUp { pos, .. } => {
                self.last_pointer_screen = Some(pos);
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
            ViewportInput::CancelDrag => {
                if self.gizmo.cancel_drag() {
                    let origins = std::mem::take(&mut self.drag_origin_nodes);
                    let mut restored = false;
                    for (id, frame, transform, anim) in origins {
                        if let Some(node) = find_node_mut(&mut self.scene.root, id) {
                            node.frame = frame;
                            node.transform = transform;
                            node.anim = anim;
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
                let world_pos = self.camera.screen_to_world(pos);
                let _ = self.evaluate();
                let plan = self.cached_plan.as_ref().expect("cached_plan populated");
                let hit_id = plan
                    .hit_test(world_pos.x, world_pos.y)
                    .filter(|i| !i.locked)
                    .map(|i| i.node_id);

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
                self.mark_dirty();
                events.push(ViewportEvent::TimeChanged {
                    time: self.clock.time,
                });
            }
            ViewportInput::SetPlaying { playing } => {
                if playing {
                    self.clock.play();
                } else {
                    self.clock.pause();
                }
            }
            ViewportInput::Tick { dt_secs } => {
                if self.clock.tick(dt_secs) {
                    self.mark_dirty();
                    events.push(ViewportEvent::TimeChanged {
                        time: self.clock.time,
                    });
                }
            }
            ViewportInput::SyncAudioClock { audio_time_secs } => {
                if self.clock.sync_audio_time(audio_time_secs) {
                    self.mark_dirty();
                    events.push(ViewportEvent::TimeChanged {
                        time: self.clock.time,
                    });
                }
            }
            ViewportInput::ClearSelection => {
                if !self.gizmo.selected.is_empty() {
                    self.gizmo.clear_selection();
                    events.push(ViewportEvent::SelectionChanged { ids: Vec::new() });
                }
            }
            ViewportInput::SelectNodes { ids } => {
                self.gizmo.set_selection(ids.clone());
                events.push(ViewportEvent::SelectionChanged { ids });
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
        let renderer = self.ensure_headless_renderer()?;
        renderer.render_to_texture(&plan, video_provider, assets, target_view)?;
        self.dirty_render = false;
        Ok(())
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

        let renderer = self.ensure_headless_renderer()?;
        renderer.resize(doc_w, doc_h, out_w, out_h);
        let rgba = renderer.render_to_rgba(&plan, video_provider, assets)?;
        self.dirty_render = false;
        Ok((out_w, out_h, rgba))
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

fn apply_deltas_to_scene(
    root: &mut Node,
    deltas: &[NodeDelta],
    scene_w: f32,
    scene_h: f32,
    clock_time: f64,
    scene_dur: f64,
    auto_keyframe: bool,
) {
    let root_ctx = ParentCtx {
        width: scene_w.max(1.0),
        height: scene_h.max(1.0),
        rot_deg: 0.0,
        scale_x: 1.0,
        scale_y: 1.0,
        abs_start: 0.0,
    };
    for d in deltas {
        apply_single_delta(root, d, root_ctx, clock_time, scene_dur, auto_keyframe);
    }
}

fn apply_single_delta(
    parent: &mut Node,
    d: &NodeDelta,
    ctx: ParentCtx,
    clock_time: f64,
    scene_dur: f64,
    auto_keyframe: bool,
) -> bool {
    for child in &mut parent.children {
        let child_abs_start = ctx.abs_start + child.timing.start.max(0.0);
        let child_w = child.frame.width.value.resolve_or(ctx.width, ctx.width).max(1.0);
        let child_h = child.frame.height.value.resolve_or(ctx.height, ctx.height).max(1.0);

        if child.id == d.node_id {
            // Konversi delta dunia (dx, dy) ke ruang lokal parent (inverse rotation + inverse scale)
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

            if local_dx != 0.0 {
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
            if local_dy != 0.0 {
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
            if local_dw != 0.0 {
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
            if local_dh != 0.0 {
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
            if d.drotation_deg != 0.0 {
                child.transform.rotation += d.drotation_deg;
                maybe_upsert_keyframe(
                    &mut child.anim,
                    anim_prop::TRANSFORM_ROTATION,
                    local_t,
                    node_dur,
                    child.transform.rotation,
                    auto_keyframe,
                );
            }
            if d.danchor_x != 0.0 || d.danchor_y != 0.0 {
                child.transform.anchor.x = (child.transform.anchor.x + d.danchor_x).clamp(0.0, 1.0);
                child.transform.anchor.y = (child.transform.anchor.y + d.danchor_y).clamp(0.0, 1.0);
                if d.danchor_x != 0.0 {
                    maybe_upsert_keyframe(
                        &mut child.anim,
                        anim_prop::TRANSFORM_ANCHOR_X,
                        local_t,
                        node_dur,
                        child.transform.anchor.x,
                        auto_keyframe,
                    );
                }
                if d.danchor_y != 0.0 {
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
            if apply_single_delta(child, d, child_ctx, clock_time, scene_dur, auto_keyframe) {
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
            .push(TrackKeyframe::new(local_t, value).with_easing(EasingKind::EaseInOut));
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
