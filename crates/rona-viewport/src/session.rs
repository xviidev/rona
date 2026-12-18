//! `ViewportSession` — titik masuk utama `rona-viewport` yang menyatukan `Scene`,
//! `Camera2D`, `PlaybackClock`, `SnapEngine`, `GizmoController`, dan `RenderContext` (`rona-render`).

use std::collections::HashMap;
use std::sync::Arc;

use rona_core::{
    evaluate_scene, EvalContext, Length, Node, RenderPlan, Scene, ScriptRuntime, Vec2,
};
use rona_render::{AssetStore, RenderConfig, RenderContext, RenderError, FrameProvider};
use serde_json::Value;
use thiserror::Error;
use uuid::Uuid;

use crate::camera::Camera2D;
use crate::clock::PlaybackClock;
use crate::gizmo::{GizmoController, NodeDelta, OverlayFrame};
use crate::input::{PointerButton, ViewportEvent, ViewportInput};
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
    renderer: Option<RenderContext>,
    cached_plan: Option<RenderPlan>,
    last_pointer_screen: Option<Vec2>,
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
            renderer: None,
            cached_plan: None,
            last_pointer_screen: None,
            dirty_eval: true,
            dirty_render: true,
            background_hex: None,
        }
    }

    /// Memasang `RenderContext` eksternal (mis. dari `eframe::wgpu`, Slint `wgpu`, atau WebGPU `<canvas>`).
    pub fn attach_renderer(&mut self, renderer: RenderContext) {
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
        self.background_hex = bg_hex;
        self.dirty_render = true;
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
                self.dirty_render = true;
                events.push(ViewportEvent::CameraChanged {
                    pan: self.camera.pan,
                    zoom: self.camera.zoom,
                });
            }
            ViewportInput::FitScene { padding_px } => {
                self.camera
                    .fit_scene(self.scene.width, self.scene.height, padding_px);
                self.dirty_render = true;
                events.push(ViewportEvent::CameraChanged {
                    pan: self.camera.pan,
                    zoom: self.camera.zoom,
                });
            }
            ViewportInput::Wheel { pos, delta, zoom } => {
                if zoom {
                    let factor = (1.0 - delta.y * 0.002).clamp(0.5, 2.0);
                    self.camera.zoom_at(pos, factor);
                } else {
                    self.camera.pan_by(delta);
                }
                self.dirty_render = true;
                events.push(ViewportEvent::CameraChanged {
                    pan: self.camera.pan,
                    zoom: self.camera.zoom,
                });
            }
            ViewportInput::PointerDown {
                pos,
                button,
                modifiers,
            } => {
                self.last_pointer_screen = Some(pos);
                let _ = self.evaluate();
                let plan = self.cached_plan.as_ref().expect("cached_plan populated");
                let is_pan = button == PointerButton::Middle;
                let sel_changed =
                    self.gizmo
                        .pointer_down(pos, is_pan, modifiers, plan, &self.camera);
                if sel_changed {
                    events.push(ViewportEvent::SelectionChanged {
                        ids: self.gizmo.selected.clone(),
                    });
                }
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
                    self.dirty_render = true;
                    events.push(ViewportEvent::CameraChanged {
                        pan: self.camera.pan,
                        zoom: self.camera.zoom,
                    });
                }
                if !deltas.is_empty() {
                    apply_deltas_to_scene(&mut self.scene.root, &deltas);
                    self.mark_dirty();
                    events.push(ViewportEvent::NodesTransformed { deltas });
                }
                if hover_changed {
                    events.push(ViewportEvent::HoverChanged {
                        node_id: self.gizmo.hovered,
                    });
                }
            }
            ViewportInput::PointerUp { pos, .. } => {
                self.last_pointer_screen = Some(pos);
                let _ = self.evaluate();
                let plan = self.cached_plan.as_ref().expect("cached_plan populated");
                let (committed, sel_changed) = self.gizmo.pointer_up(plan, &self.camera);
                if sel_changed {
                    events.push(ViewportEvent::SelectionChanged {
                        ids: self.gizmo.selected.clone(),
                    });
                }
                if !committed.is_empty() {
                    events.push(ViewportEvent::TransformCommitted { deltas: committed });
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
        Ok(self.renderer.as_mut().expect("renderer initialized"))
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

    /// Merender frame aktif ke buffer RGBA8 (fallback universal & headless preview).
    pub fn render_to_rgba(
        &mut self,
        video_provider: Option<&mut dyn FrameProvider>,
        assets: &AssetStore<'_>,
    ) -> Result<Vec<u8>, ViewportError> {
        let _ = self.evaluate();
        let plan = self.cached_plan.clone().expect("cached_plan populated");
        let renderer = self.ensure_headless_renderer()?;
        let rgba = renderer.render_to_rgba(&plan, video_provider, assets)?;
        self.dirty_render = false;
        Ok(rgba)
    }
}

fn apply_deltas_to_scene(root: &mut Node, deltas: &[NodeDelta]) {
    for d in deltas {
        if let Some(node) = find_node_mut(root, d.node_id) {
            if d.dx != 0.0 {
                if let Length::Px(ref mut x) = node.frame.x {
                    *x += d.dx;
                }
            }
            if d.dy != 0.0 {
                if let Length::Px(ref mut y) = node.frame.y {
                    *y += d.dy;
                }
            }
            if d.dw != 0.0 {
                if let Length::Px(ref mut w) = node.frame.width.value {
                    *w = (*w + d.dw).max(1.0);
                }
            }
            if d.dh != 0.0 {
                if let Length::Px(ref mut h) = node.frame.height.value {
                    *h = (*h + d.dh).max(1.0);
                }
            }
            if d.drotation_deg != 0.0 {
                node.transform.rotation += d.drotation_deg;
            }
        }
    }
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
