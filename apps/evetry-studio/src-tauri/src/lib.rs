#![recursion_limit = "256"]
//! Backend Tauri v2 untuk Rona Studio (Schema v1) berbasis `rona-viewport`.

mod audio_engine;
mod media_bridge;
mod studio;
mod studio_extra;

use std::sync::Mutex;

use rona_viewport::{GizmoConfig, InteractionConfig, ViewportConfig, ViewportInput};
use serde_json::Value;
use tauri::ipc::Response;
use tauri::{AppHandle, Emitter, Manager, State, WindowEvent};

use crate::studio::StudioController;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EditorKind {
    Forma,
    Reel,
}

/// Dua editor terisolasi total dalam satu aplikasi (tanpa berbagi scene, media, undo, maupun file proyek).
pub struct MultiEditorState {
    pub active: EditorKind,
    pub forma: StudioController,
    pub reel: StudioController,
}

impl MultiEditorState {
    pub fn new() -> Self {
        Self {
            active: EditorKind::Forma,
            forma: StudioController::new_forma(),
            reel: StudioController::new_reel(),
        }
    }

    pub fn active(&self) -> &StudioController {
        match self.active {
            EditorKind::Forma => &self.forma,
            EditorKind::Reel => &self.reel,
        }
    }

    pub fn active_mut(&mut self) -> &mut StudioController {
        match self.active {
            EditorKind::Forma => &mut self.forma,
            EditorKind::Reel => &mut self.reel,
        }
    }

    pub fn switch(&mut self, mode: &str) -> &mut StudioController {
        // Hentikan playback di editor yang ditinggalkan agar audio/decoder tidak bocor lintas editor
        let prev = self.active_mut();
        prev.stop_playback();
        self.active = match mode {
            "reel" => EditorKind::Reel,
            _ => EditorKind::Forma,
        };
        self.active_mut()
    }
}

impl Default for MultiEditorState {
    fn default() -> Self {
        Self::new()
    }
}

pub struct AppState(pub Mutex<MultiEditorState>);

/// Runtime presenter native `wgpu::Surface` di belakang WebView transparan (nol readback & nol IPC frame).
pub struct NativeViewportRuntime {
    pub presenter: Option<rona_render::SurfacePresenter>,
    pub viewport_rect: [f32; 4],
    pub dpr: f32,
    pub show_canvas: bool,
    pub error: Option<String>,
}

impl Default for NativeViewportRuntime {
    fn default() -> Self {
        Self {
            presenter: None,
            viewport_rect: [0.0, 0.0, 1.0, 1.0],
            dpr: 1.0,
            show_canvas: false,
            error: None,
        }
    }
}

pub struct NativeViewportState(pub Mutex<NativeViewportRuntime>);

#[tauri::command]
fn set_active_editor(
    mode: String,
    state: State<'_, AppState>,
    native: State<'_, NativeViewportState>,
) -> Result<Value, String> {
    let mut editors = state.0.lock().map_err(|e| e.to_string())?;
    let ctrl = editors.switch(&mode);
    ctrl.session.mark_dirty();
    if let Ok(mut rt) = native.0.lock() {
        if let Some(presenter) = rt.presenter.as_mut() {
            presenter.invalidate_canvas();
        }
    }
    Ok(ctrl.snapshot())
}

/// Mengembalikan status apakah native `wgpu::Surface` aktif (bila tidak, frontend otomatis fallback ke Canvas 2D).
#[tauri::command]
fn get_viewport_backend(native: State<'_, NativeViewportState>) -> Result<Value, String> {
    let rt = native.0.lock().map_err(|e| e.to_string())?;
    if let Some(presenter) = rt.presenter.as_ref() {
        Ok(serde_json::json!({
            "native_gpu": true,
            "adapter": presenter.adapter_name(),
            "backend": presenter.backend_name(),
            "error": Value::Null,
        }))
    } else {
        Ok(serde_json::json!({
            "native_gpu": false,
            "adapter": Value::Null,
            "backend": "canvas2d",
            "error": rt.error,
        }))
    }
}

/// Memperbarui posisi/ukuran lubang viewport di WebView (koordinat CSS) dan langsung melakukan blit ulang.
#[tauri::command]
#[allow(clippy::too_many_arguments)]
fn set_viewport_surface_layout(
    x: f32,
    y: f32,
    width: f32,
    height: f32,
    dpr: f32,
    visible: bool,
    state: State<'_, AppState>,
    native: State<'_, NativeViewportState>,
) -> Result<bool, String> {
    let mut editors = state.0.lock().map_err(|e| e.to_string())?;
    let mut rt = native.0.lock().map_err(|e| e.to_string())?;
    let dpr_safe = dpr.max(1.0);
    rt.dpr = dpr_safe;
    rt.viewport_rect = [
        x.max(0.0) * dpr_safe,
        y.max(0.0) * dpr_safe,
        width.max(0.0) * dpr_safe,
        height.max(0.0) * dpr_safe,
    ];
    rt.show_canvas = visible && width > 1.0 && height > 1.0;

    let viewport_rect = rt.viewport_rect;
    let show_canvas = rt.show_canvas;
    let Some(presenter) = rt.presenter.as_mut() else {
        return Ok(false);
    };
    let ctrl = editors.active_mut();
    ctrl.render_to_surface(presenter, viewport_rect, dpr_safe, 1.0, show_canvas, false, false)?;
    Ok(true)
}

/// Merender frame aktif langsung ke tekstur GPU `SurfacePresenter` dan present ke `wgpu::Surface`
/// (nol CPU readback, nol transfer byte RGBA lewat IPC).
#[tauri::command]
fn present_native_frame(
    scale: Option<f32>,
    force: Option<bool>,
    defer_rerender: Option<bool>,
    state: State<'_, AppState>,
    native: State<'_, NativeViewportState>,
) -> Result<bool, String> {
    let mut editors = state.0.lock().map_err(|e| e.to_string())?;
    let mut rt = native.0.lock().map_err(|e| e.to_string())?;
    let viewport_rect = rt.viewport_rect;
    let dpr = rt.dpr;
    let show_canvas = rt.show_canvas;
    let Some(presenter) = rt.presenter.as_mut() else {
        return Ok(false);
    };
    let ctrl = editors.active_mut();
    ctrl.render_to_surface(
        presenter,
        viewport_rect,
        dpr,
        scale.unwrap_or(1.0),
        show_canvas,
        force.unwrap_or(false),
        defer_rerender.unwrap_or(false),
    )?;
    Ok(true)
}

#[tauri::command]
fn get_state(state: State<'_, AppState>) -> Result<Value, String> {
    let mut editors = state.0.lock().map_err(|e| e.to_string())?;
    let ctrl = editors.active_mut();
    Ok(ctrl.snapshot())
}

#[tauri::command]
fn send_input(
    input: ViewportInput,
    include_layers: Option<bool>,
    state: State<'_, AppState>,
) -> Result<Value, String> {
    let mut editors = state.0.lock().map_err(|e| e.to_string())?;
    let ctrl = editors.active_mut();
    Ok(ctrl.handle_input_opts(input, include_layers))
}

/// Memproses input viewport dan langsung present ke `wgpu::Surface` dalam 1× IPC + 1× Mutex lock.
#[tauri::command]
#[allow(clippy::too_many_arguments)]
fn send_input_and_present(
    input: ViewportInput,
    include_layers: Option<bool>,
    scale: Option<f32>,
    force: Option<bool>,
    defer_rerender: Option<bool>,
    state: State<'_, AppState>,
    native: State<'_, NativeViewportState>,
) -> Result<Value, String> {
    let mut editors = state.0.lock().map_err(|e| e.to_string())?;
    let mut rt = native.0.lock().map_err(|e| e.to_string())?;
    let viewport_rect = rt.viewport_rect;
    let dpr = rt.dpr;
    let show_canvas = rt.show_canvas;
    let ctrl = editors.active_mut();
    let Some(presenter) = rt.presenter.as_mut() else {
        let mut out = ctrl.handle_input_opts(input, include_layers);
        if let Some(obj) = out.as_object_mut() {
            obj.insert("presented".into(), serde_json::json!(false));
        }
        return Ok(out);
    };
    ctrl.handle_input_and_present(
        input,
        include_layers,
        presenter,
        viewport_rect,
        dpr,
        scale.unwrap_or(1.0),
        show_canvas,
        force.unwrap_or(false),
        defer_rerender.unwrap_or(false),
    )
}

#[tauri::command]
fn tick_playback(dt_secs: f64, state: State<'_, AppState>) -> Result<Value, String> {
    let mut editors = state.0.lock().map_err(|e| e.to_string())?;
    let ctrl = editors.active_mut();
    Ok(ctrl.tick_playback(dt_secs))
}

#[tauri::command]
fn tick_and_present(
    scale: Option<f32>,
    state: State<'_, AppState>,
    native: State<'_, NativeViewportState>,
) -> Result<Value, String> {
    let mut editors = state.0.lock().map_err(|e| e.to_string())?;
    let mut rt = native.0.lock().map_err(|e| e.to_string())?;
    let viewport_rect = rt.viewport_rect;
    let dpr = rt.dpr;
    let show_canvas = rt.show_canvas;
    let ctrl = editors.active_mut();
    let Some(presenter) = rt.presenter.as_mut() else {
        return Ok(ctrl.tick_playback(1.0 / (ctrl.core.session.clock.fps.max(1) as f64)));
    };
    ctrl.tick_and_present(
        presenter,
        viewport_rect,
        dpr,
        scale.unwrap_or(1.0),
        show_canvas,
    )
}

/// Merender frame GPU aktif dari `ViewportSession` dan mengirimkannya sebagai biner mentah
/// `[rgba8_bytes..., width_u32_le, height_u32_le]` (`ArrayBuffer` di JS, nol double-copy & nol Base64/PNG).
#[tauri::command]
fn render_frame(scale: Option<f32>, state: State<'_, AppState>) -> Result<Response, String> {
    let mut editors = state.0.lock().map_err(|e| e.to_string())?;
    let ctrl = editors.active_mut();
    let bytes = ctrl.render_rgba_packet(scale.unwrap_or(1.0))?;
    Ok(Response::new(bytes))
}

#[tauri::command]
fn add_node(
    kind: String,
    name: Option<String>,
    parent_id: Option<String>,
    role: Option<String>,
    select: Option<bool>,
    state: State<'_, AppState>,
) -> Result<Value, String> {
    let mut editors = state.0.lock().map_err(|e| e.to_string())?;
    let ctrl = editors.active_mut();
    ctrl.add_node(
        &kind,
        name.as_deref(),
        parent_id.as_deref(),
        role.as_deref(),
        select.unwrap_or(true),
    )
}

#[tauri::command]
fn apply_animation_preset(
    node_id: String,
    preset_id: Option<String>,
    phase: Option<String>,
    state: State<'_, AppState>,
) -> Result<Value, String> {
    let mut editors = state.0.lock().map_err(|e| e.to_string())?;
    editors
        .active_mut()
        .apply_animation_preset(&node_id, preset_id.as_deref(), phase.as_deref())
}

#[tauri::command]
fn render_package_preview(
    kind: String,
    id: String,
    progress: f32,
    width: u32,
    height: u32,
    state: State<'_, AppState>,
) -> Result<Response, String> {
    let mut editors = state.0.lock().map_err(|e| e.to_string())?;
    let rgba = editors
        .active_mut()
        .render_package_preview(&kind, &id, progress, width, height)?;
    Ok(Response::new(rgba))
}

#[tauri::command]
fn load_external_packages(
    dir: Option<String>,
    state: State<'_, AppState>,
) -> Result<Value, String> {
    let mut editors = state.0.lock().map_err(|e| e.to_string())?;
    editors.active_mut().load_external_packages(dir.as_deref())
}

#[tauri::command]
fn register_package_files(
    files: Vec<(String, String)>,
    state: State<'_, AppState>,
) -> Result<Value, String> {
    let mut editors = state.0.lock().map_err(|e| e.to_string())?;
    editors.active_mut().register_package_files(files)
}

#[tauri::command]
fn compact_children(parent_id: Option<String>, state: State<'_, AppState>) -> Result<Value, String> {
    let mut editors = state.0.lock().map_err(|e| e.to_string())?;
    editors.active_mut().compact_children(parent_id.as_deref())
}

#[tauri::command]
fn update_node(node_id: String, patch: Value, state: State<'_, AppState>) -> Result<Value, String> {
    let mut editors = state.0.lock().map_err(|e| e.to_string())?;
    let ctrl = editors.active_mut();
    ctrl.update_node(&node_id, &patch)
}

#[tauri::command]
fn attach_layer_effect(
    parent_id: String,
    effect_id: String,
    name: Option<String>,
    state: State<'_, AppState>,
) -> Result<Value, String> {
    let mut editors = state.0.lock().map_err(|e| e.to_string())?;
    editors
        .active_mut()
        .attach_layer_effect(&parent_id, &effect_id, name.as_deref())
}

#[tauri::command]
fn remove_node_by_id(
    node_id: String,
    state: State<'_, AppState>,
) -> Result<Value, String> {
    let mut editors = state.0.lock().map_err(|e| e.to_string())?;
    editors.active_mut().remove_node_by_id(&node_id)
}

#[tauri::command]
fn delete_selected(state: State<'_, AppState>) -> Result<Value, String> {
    let mut editors = state.0.lock().map_err(|e| e.to_string())?;
    let ctrl = editors.active_mut();
    Ok(ctrl.delete_selected())
}

#[tauri::command]
fn set_snap_enabled(enabled: bool, state: State<'_, AppState>) -> Result<Value, String> {
    let mut editors = state.0.lock().map_err(|e| e.to_string())?;
    let ctrl = editors.active_mut();
    ctrl.set_snap_enabled(enabled);
    Ok(ctrl.snapshot())
}

#[tauri::command]
async fn import_media(
    path: String,
    add_to_timeline: Option<bool>,
    as_overlay: Option<bool>,
    parent_id: Option<String>,
    start_time: Option<f64>,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<Value, String> {
    let valid_path = studio_extra::validate_input_file_path(&path, None)?;
    let job_id = uuid::Uuid::new_v4().to_string();
    let name = valid_path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("Media")
        .to_string();
    let kind_label = match media_bridge::StudioMediaStore::classify_path(&valid_path) {
        Some(rona_core::AssetKind::Audio) => "Audio",
        Some(rona_core::AssetKind::Video) => "Video",
        Some(rona_core::AssetKind::Image) => "Image",
        _ => "Media",
    }
    .to_string();
    let emit_prog = |stage: &str, percent: u8, done: bool, error: Option<String>| {
        let _ = app.emit(
            "media-import-progress",
            serde_json::json!({
                "job_id": job_id,
                "name": name,
                "kind": kind_label,
                "stage": stage,
                "percent": percent,
                "done": done,
                "error": error,
            }),
        );
    };
    emit_prog("Memulai impor...", 5, false, None);
    let app_bg = app.clone();
    let job_bg = job_id.clone();
    let name_bg = name.clone();
    let kind_bg = kind_label.clone();
    let path_bg = valid_path;
    let prepared = tauri::async_runtime::spawn_blocking(move || {
        media_bridge::StudioMediaStore::prepare_import_file(&path_bg, |stage, pct| {
            let _ = app_bg.emit(
                "media-import-progress",
                serde_json::json!({
                    "job_id": job_bg,
                    "name": name_bg,
                    "kind": kind_bg,
                    "stage": stage,
                    "percent": pct,
                    "done": false,
                    "error": Value::Null,
                }),
            );
        })
    })
    .await
    .map_err(|e| format!("Impor media dibatalkan: {e}"))?;

    let prepared = match prepared {
        Ok(p) => p,
        Err(err) => {
            emit_prog("Gagal mengimpor", 100, true, Some(err.clone()));
            return Err(err);
        }
    };

    let res = {
        let mut editors = state.0.lock().map_err(|e| e.to_string())?;
        let ctrl = editors.active_mut();
        ctrl.commit_prepared_media(
            prepared,
            add_to_timeline.unwrap_or(false),
            as_overlay.unwrap_or(false),
            parent_id.as_deref(),
            start_time,
        )
    };
    emit_prog("Selesai", 100, true, res.as_ref().err().cloned());
    res
}

#[tauri::command]
fn add_media_to_timeline(
    asset_id: String,
    as_overlay: Option<bool>,
    parent_id: Option<String>,
    start_time: Option<f64>,
    state: State<'_, AppState>,
) -> Result<Value, String> {
    let mut editors = state.0.lock().map_err(|e| e.to_string())?;
    let ctrl = editors.active_mut();
    ctrl.add_media_to_timeline(
        &asset_id,
        as_overlay.unwrap_or(false),
        parent_id.as_deref(),
        start_time,
    )
}

#[tauri::command]
fn remove_media_asset(asset_id: String, state: State<'_, AppState>) -> Result<Value, String> {
    let mut editors = state.0.lock().map_err(|e| e.to_string())?;
    let ctrl = editors.active_mut();
    ctrl.remove_media_asset(&asset_id)
}

/// Membebaskan VRAM RAM-preview cache & scratch GPU pool kedua editor sebelum export dimulai.
fn release_export_vram(
    editors: &mut MultiEditorState,
    native: &State<'_, NativeViewportState>,
) {
    editors.forma.session.trim_scratch_buffers();
    editors.reel.session.trim_scratch_buffers();
    if let Ok(mut rt) = native.0.lock() {
        if let Some(presenter) = rt.presenter.as_mut() {
            presenter.clear_ram_cache();
        }
    }
}

#[tauri::command]
async fn export_png(
    path: String,
    state: State<'_, AppState>,
    native: State<'_, NativeViewportState>,
) -> Result<String, String> {
    let snap = {
        let mut editors = state.0.lock().map_err(|e| e.to_string())?;
        release_export_vram(&mut editors, &native);
        let ctrl = editors.active();
        ctrl.export_snapshot()
    };
    tauri::async_runtime::spawn_blocking(move || studio::run_export_png(snap, &path))
        .await
        .map_err(|e| format!("Export task gagal: {e}"))?
}

#[tauri::command]
fn undo(state: State<'_, AppState>) -> Result<Value, String> {
    let mut editors = state.0.lock().map_err(|e| e.to_string())?;
    let ctrl = editors.active_mut();
    ctrl.undo()
}

#[tauri::command]
fn redo(state: State<'_, AppState>) -> Result<Value, String> {
    let mut editors = state.0.lock().map_err(|e| e.to_string())?;
    let ctrl = editors.active_mut();
    ctrl.redo()
}

fn invalidate_native_canvas(native: &State<'_, NativeViewportState>) {
    if let Ok(mut rt) = native.0.lock() {
        if let Some(presenter) = rt.presenter.as_mut() {
            presenter.invalidate_canvas();
        }
    }
}

#[tauri::command]
fn add_page(
    name: Option<String>,
    width: Option<u32>,
    height: Option<u32>,
    duplicate_current: Option<bool>,
    state: State<'_, AppState>,
    native: State<'_, NativeViewportState>,
) -> Result<Value, String> {
    let mut editors = state.0.lock().map_err(|e| e.to_string())?;
    let ctrl = editors.active_mut();
    ctrl.core
        .add_page(name, width, height, duplicate_current.unwrap_or(false));
    ctrl.session.mark_dirty();
    invalidate_native_canvas(&native);
    Ok(ctrl.snapshot())
}

#[tauri::command]
fn select_page(
    index: usize,
    state: State<'_, AppState>,
    native: State<'_, NativeViewportState>,
) -> Result<Value, String> {
    let mut editors = state.0.lock().map_err(|e| e.to_string())?;
    let ctrl = editors.active_mut();
    ctrl.core.select_page(index)?;
    ctrl.session.mark_dirty();
    invalidate_native_canvas(&native);
    Ok(ctrl.snapshot())
}

#[tauri::command]
fn duplicate_page(
    index: usize,
    state: State<'_, AppState>,
    native: State<'_, NativeViewportState>,
) -> Result<Value, String> {
    let mut editors = state.0.lock().map_err(|e| e.to_string())?;
    let ctrl = editors.active_mut();
    ctrl.core.duplicate_page(index)?;
    ctrl.session.mark_dirty();
    invalidate_native_canvas(&native);
    Ok(ctrl.snapshot())
}

#[tauri::command]
fn delete_page(
    index: usize,
    state: State<'_, AppState>,
    native: State<'_, NativeViewportState>,
) -> Result<Value, String> {
    let mut editors = state.0.lock().map_err(|e| e.to_string())?;
    let ctrl = editors.active_mut();
    ctrl.core.delete_page(index)?;
    ctrl.session.mark_dirty();
    invalidate_native_canvas(&native);
    Ok(ctrl.snapshot())
}

#[tauri::command]
fn rename_page(
    index: usize,
    name: String,
    state: State<'_, AppState>,
    native: State<'_, NativeViewportState>,
) -> Result<Value, String> {
    let mut editors = state.0.lock().map_err(|e| e.to_string())?;
    let ctrl = editors.active_mut();
    ctrl.core.rename_page(index, name)?;
    ctrl.session.mark_dirty();
    invalidate_native_canvas(&native);
    Ok(ctrl.snapshot())
}

#[tauri::command]
fn move_page(
    from: usize,
    to: usize,
    state: State<'_, AppState>,
    native: State<'_, NativeViewportState>,
) -> Result<Value, String> {
    let mut editors = state.0.lock().map_err(|e| e.to_string())?;
    let ctrl = editors.active_mut();
    ctrl.core.move_page(from, to)?;
    ctrl.session.mark_dirty();
    invalidate_native_canvas(&native);
    Ok(ctrl.snapshot())
}

#[tauri::command]
fn create_motion_track(
    source_node_id: String,
    mode: String,
    name: Option<String>,
    state: State<'_, AppState>,
) -> Result<Value, String> {
    let source_id = uuid::Uuid::parse_str(&source_node_id).map_err(|e| e.to_string())?;
    let track_mode = if mode == "point_2d" || mode == "point2_d" {
        rona_core::TrackMode::Point2D
    } else {
        rona_core::TrackMode::PlanarQuad
    };
    let mut editors = state.0.lock().map_err(|e| e.to_string())?;
    let ctrl = editors.active_mut();
    ctrl.core.create_motion_track(source_id, track_mode, name)?;
    Ok(ctrl.snapshot())
}

#[tauri::command]
fn rename_motion_track(
    track_id: String,
    name: String,
    state: State<'_, AppState>,
) -> Result<Value, String> {
    let tid = uuid::Uuid::parse_str(&track_id).map_err(|e| e.to_string())?;
    let mut editors = state.0.lock().map_err(|e| e.to_string())?;
    let ctrl = editors.active_mut();
    ctrl.core.rename_motion_track(tid, name)?;
    Ok(ctrl.snapshot())
}

#[tauri::command]
fn update_motion_track_quad(
    track_id: String,
    quad: rona_core::PlanarQuad,
    reference_time: Option<f64>,
    state: State<'_, AppState>,
) -> Result<Value, String> {
    let tid = uuid::Uuid::parse_str(&track_id).map_err(|e| e.to_string())?;
    let mut editors = state.0.lock().map_err(|e| e.to_string())?;
    let ctrl = editors.active_mut();
    ctrl.core.update_motion_track_quad(tid, quad, reference_time)?;
    Ok(ctrl.snapshot())
}

#[tauri::command]
fn delete_motion_track(
    track_id: String,
    state: State<'_, AppState>,
) -> Result<Value, String> {
    let tid = uuid::Uuid::parse_str(&track_id).map_err(|e| e.to_string())?;
    let mut editors = state.0.lock().map_err(|e| e.to_string())?;
    let ctrl = editors.active_mut();
    ctrl.core.delete_motion_track(tid)?;
    Ok(ctrl.snapshot())
}

#[tauri::command]
fn apply_motion_track(
    track_id: String,
    target_node_id: String,
    apply_mode: String,
    include_scale: bool,
    include_rotation: bool,
    state: State<'_, AppState>,
    native: State<'_, NativeViewportState>,
) -> Result<Value, String> {
    let tid = uuid::Uuid::parse_str(&track_id).map_err(|e| e.to_string())?;
    let target_id = uuid::Uuid::parse_str(&target_node_id).map_err(|e| e.to_string())?;
    let mode = if apply_mode == "corner_pin" {
        rona_core::TrackApplyMode::CornerPin
    } else {
        rona_core::TrackApplyMode::Transform
    };
    let mut editors = state.0.lock().map_err(|e| e.to_string())?;
    let ctrl = editors.active_mut();
    ctrl.core.apply_motion_track(tid, target_id, mode, include_scale, include_rotation)?;
    ctrl.session.mark_dirty();
    invalidate_native_canvas(&native);
    Ok(ctrl.snapshot())
}

#[tauri::command]
async fn run_motion_track(
    track_id: String,
    direction: String,
    state: State<'_, AppState>,
) -> Result<Value, String> {
    let tid = uuid::Uuid::parse_str(&track_id).map_err(|e| e.to_string())?;
    let (track, video_path, video_fit, clip_start, clip_end, in_point, speed, fps, scene_w, scene_h) = {
        let editors = state.0.lock().map_err(|e| e.to_string())?;
        let ctrl = editors.active();
        let tr = ctrl
            .get_motion_track_spec(tid)
            .ok_or_else(|| "Track not found".to_string())?;
        let src = ctrl
            .session
            .scene
            .find_node(tr.source_node_id)
            .ok_or_else(|| "Source layer not found".to_string())?;
        let (asset_id, path_str, fit, in_pt, spd) = match &src.content {
            rona_core::Content::Video {
                asset_id,
                src,
                fit,
                in_point,
                speed,
                ..
            } => (
                *asset_id,
                src.fallback().clone(),
                *fit,
                *in_point,
                speed.max(0.05),
            ),
            _ => return Err("Motion tracking requires a Video source layer".to_string()),
        };
        let resolved = asset_id
            .and_then(|aid| ctrl.media.asset_paths.get(&aid).cloned())
            .unwrap_or_else(|| std::path::PathBuf::from(&path_str));
        let start = src.timing.start;
        let dur = src
            .timing
            .duration
            .or_else(|| ctrl.session.scene.effective_duration())
            .unwrap_or(5.0);
        let fps = ctrl.session.scene.fps.max(1) as f64;
        (
            tr,
            resolved,
            fit,
            start,
            start + dur,
            in_pt,
            spd,
            fps,
            ctrl.session.scene.width,
            ctrl.session.scene.height,
        )
    };

    let backward = direction.eq_ignore_ascii_case("backward");
    let analysis_w = (scene_w.min(480).max(64) & !1).max(64);
    let analysis_h = (((analysis_w as f64 * scene_h as f64 / scene_w.max(1) as f64).round() as u32)
        .max(64)
        .min(480)
        & !1)
        .max(64);

    let samples = tauri::async_runtime::spawn_blocking(move || -> Result<Vec<rona_core::TrackSample>, String> {
        let dt = 1.0 / fps;
        let ref_t = track.reference_time.clamp(clip_start, clip_end);
        let mut times: Vec<f64> = Vec::new();
        let max_frames = 300usize;
        if backward {
            let mut t = ref_t;
            while t >= clip_start - 1e-4 && times.len() < max_frames {
                times.push(t.max(clip_start));
                if t <= clip_start {
                    break;
                }
                t -= dt;
            }
        } else {
            let mut t = ref_t;
            while t <= clip_end + 1e-4 && times.len() < max_frames {
                times.push(t.min(clip_end));
                if t >= clip_end {
                    break;
                }
                t += dt;
            }
        }
        if times.len() < 2 {
            return Err("Not enough frames to track in this direction".to_string());
        }
        let backend = rona_media::active_backend()
            .ok_or_else(|| "No active video decoder backend available".to_string())?;
        let mut frames: Vec<(f64, rona_core::LumaFrame)> = Vec::with_capacity(times.len());

        // Fast path: open ONE sequential decode stream instead of reopening/seeking per frame.
        let decode_times: Vec<f64> = if backward {
            times.iter().copied().rev().collect()
        } else {
            times.clone()
        };
        let start_media_t = (in_point + (decode_times[0] - clip_start).max(0.0) * speed).max(0.0);
        let fps_u32 = (fps.round() as u32).max(1);
        let req = rona_media::VideoDecodeRequest::new(
            &video_path,
            analysis_w,
            analysis_h,
            fps_u32,
        )
        .with_start_time(start_media_t)
        .with_speed(speed)
        .with_fit(video_fit);

        if let Ok(mut stream) = backend.open_decode_stream(&req) {
            for &t in &decode_times {
                let Some(frame) = stream.next_frame() else {
                    break;
                };
                let fw = frame.width;
                let fh = frame.height;
                if let Some(rgba) = frame.into_rgba8() {
                    frames.push((t, rona_core::LumaFrame::from_rgba8(fw, fh, rgba.as_slice())));
                }
            }
            if backward {
                frames.reverse();
            }
        }

        // Fallback if backend does not support streaming decode.
        if frames.len() < 2 {
            frames.clear();
            for t in times {
                let media_t = (in_point + (t - clip_start).max(0.0) * speed).max(0.0);
                if let Ok(rgba) = backend.decode_frame_at(&video_path, media_t, analysis_w, analysis_h) {
                    frames.push((t, rona_core::LumaFrame::from_rgba8(analysis_w, analysis_h, &rgba)));
                }
            }
        }
        if frames.len() < 2 {
            return Err("Could not decode enough video frames for motion tracking".to_string());
        }
        let mut out = rona_core::track_sequence(&frames, track.reference_quad, track.mode);
        out.sort_by(|a, b| a.time.partial_cmp(&b.time).unwrap_or(std::cmp::Ordering::Equal));
        Ok(out)
    })
    .await
    .map_err(|e| e.to_string())??;

    let mut editors = state.0.lock().map_err(|e| e.to_string())?;
    let ctrl = editors.active_mut();
    ctrl.core.set_motion_track_samples(tid, samples)?;
    Ok(ctrl.snapshot())
}

#[tauri::command]
async fn save_project(
    path: Option<String>,
    app: tauri::AppHandle,
    state: State<'_, AppState>,
) -> Result<Value, String> {
    let snap = {
        let editors = state.0.lock().map_err(|e| e.to_string())?;
        editors.active().prepare_save_project(path.as_deref())?
    };
    let app_prog = app.clone();
    let emit_prog = move |stage: &str, percent: u8, done: bool, error: Option<String>| {
        let _ = app_prog.emit(
            "project-io-progress",
            serde_json::json!({
                "op": "save",
                "stage": stage,
                "percent": percent,
                "done": done,
                "error": error,
            }),
        );
    };
    emit_prog("Preparing project...", 5, false, None);
    let app_bg = app.clone();
    let saved_path = tauri::async_runtime::spawn_blocking(move || {
        studio::StudioController::run_save_project_blocking(snap, |stage, percent| {
            let _ = app_bg.emit(
                "project-io-progress",
                serde_json::json!({
                    "op": "save",
                    "stage": stage,
                    "percent": percent,
                    "done": false,
                    "error": Value::Null,
                }),
            );
        })
    })
    .await
    .map_err(|e| format!("Task save_project gagal: {e}"))?;

    match saved_path {
        Ok(target) => {
            let res = {
                let mut editors = state.0.lock().map_err(|e| e.to_string())?;
                editors.active_mut().commit_save_project(target)
            };
            emit_prog("Project saved", 100, true, None);
            Ok(res)
        }
        Err(err) => {
            emit_prog("Save failed", 100, true, Some(err.clone()));
            Err(err)
        }
    }
}

#[tauri::command]
async fn open_project(
    path: String,
    expected_mode: Option<String>,
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    native: State<'_, NativeViewportState>,
) -> Result<Value, String> {
    let app_prog = app.clone();
    let emit_prog = move |stage: &str, percent: u8, done: bool, error: Option<String>| {
        let _ = app_prog.emit(
            "project-io-progress",
            serde_json::json!({
                "op": "open",
                "stage": stage,
                "percent": percent,
                "done": done,
                "error": error,
            }),
        );
    };
    emit_prog("Opening project...", 5, false, None);
    let app_bg = app.clone();
    let loaded = tauri::async_runtime::spawn_blocking(move || {
        studio::StudioController::run_open_project_blocking(&path, |stage, percent| {
            let _ = app_bg.emit(
                "project-io-progress",
                serde_json::json!({
                    "op": "open",
                    "stage": stage,
                    "percent": percent,
                    "done": false,
                    "error": Value::Null,
                }),
            );
        })
    })
    .await
    .map_err(|e| format!("Task open_project gagal: {e}"))?;

    match loaded {
        Ok(prepared) => {
            let file_mode = prepared.project_mode.clone();
            if let Some(ref expected) = expected_mode {
                let exp = expected.trim();
                if !exp.is_empty()
                    && !file_mode.is_empty()
                    && !rona_core::catalog::package_supports_mode(&file_mode, exp)
                {
                    let err = format!(
                        "Cannot open a '{}' project inside the '{}' editor. Switch to '{}' mode first.",
                        file_mode, exp, file_mode
                    );
                    emit_prog("Open failed", 100, true, Some(err.clone()));
                    return Err(err);
                }
            }
            let mut res = {
                let mut editors = state.0.lock().map_err(|e| e.to_string())?;
                if file_mode == "forma" || file_mode == "reel" {
                    let ctrl = editors.switch(&file_mode);
                    ctrl.commit_opened_project(prepared)
                } else {
                    editors.active_mut().commit_opened_project(prepared)
                }
            };
            if let Some(obj) = res.as_object_mut() {
                obj.insert("project_mode".to_string(), Value::String(file_mode));
            }
            if let Ok(mut rt) = native.0.lock() {
                if let Some(presenter) = rt.presenter.as_mut() {
                    presenter.invalidate_canvas();
                }
            }
            emit_prog("Project loaded", 100, true, None);
            Ok(res)
        }
        Err(err) => {
            emit_prog("Open failed", 100, true, Some(err.clone()));
            Err(err)
        }
    }
}

#[tauri::command]
fn reorder_node(node_id: String, target_index: usize, state: State<'_, AppState>) -> Result<Value, String> {
    let mut editors = state.0.lock().map_err(|e| e.to_string())?;
    let ctrl = editors.active_mut();
    ctrl.reorder_node(&node_id, target_index)
}

#[tauri::command]
fn duplicate_selected(state: State<'_, AppState>) -> Result<Value, String> {
    let mut editors = state.0.lock().map_err(|e| e.to_string())?;
    let ctrl = editors.active_mut();
    ctrl.duplicate_selected()
}

#[tauri::command]
fn group_selected(state: State<'_, AppState>) -> Result<Value, String> {
    let mut editors = state.0.lock().map_err(|e| e.to_string())?;
    let ctrl = editors.active_mut();
    ctrl.group_selected()
}

#[tauri::command]
fn ungroup_selected(state: State<'_, AppState>) -> Result<Value, String> {
    let mut editors = state.0.lock().map_err(|e| e.to_string())?;
    let ctrl = editors.active_mut();
    ctrl.ungroup_selected()
}

#[tauri::command]
fn boolean_op(op: String, state: State<'_, AppState>) -> Result<Value, String> {
    let mut editors = state.0.lock().map_err(|e| e.to_string())?;
    let ctrl = editors.active_mut();
    ctrl.boolean_op(&op)
}

#[tauri::command]
fn set_node_timing(
    node_id: String,
    start: f64,
    duration: Option<f64>,
    in_point: Option<f64>,
    preview: Option<bool>,
    state: State<'_, AppState>,
) -> Result<Value, String> {
    let mut editors = state.0.lock().map_err(|e| e.to_string())?;
    let ctrl = editors.active_mut();
    ctrl.set_node_timing(&node_id, start, duration, in_point, preview.unwrap_or(false))
}

#[tauri::command]
fn toggle_keyframe_at_playhead(node_id: String, state: State<'_, AppState>) -> Result<Value, String> {
    let mut editors = state.0.lock().map_err(|e| e.to_string())?;
    let ctrl = editors.active_mut();
    ctrl.toggle_keyframe_at_playhead(&node_id)
}

#[tauri::command]
fn toggle_prop_keyframe(
    node_id: String,
    prop: String,
    value: Option<f32>,
    state: State<'_, AppState>,
) -> Result<Value, String> {
    let mut editors = state.0.lock().map_err(|e| e.to_string())?;
    let ctrl = editors.active_mut();
    ctrl.toggle_prop_keyframe(&node_id, &prop, value)
}

#[tauri::command]
fn move_keyframe(
    node_id: String,
    from_time: f64,
    to_time: f64,
    state: State<'_, AppState>,
) -> Result<Value, String> {
    let mut editors = state.0.lock().map_err(|e| e.to_string())?;
    let ctrl = editors.active_mut();
    ctrl.move_keyframe(&node_id, from_time, to_time)
}

#[tauri::command]
fn set_keyframe_easing(
    node_id: String,
    time: f64,
    easing: String,
    state: State<'_, AppState>,
) -> Result<Value, String> {
    let mut editors = state.0.lock().map_err(|e| e.to_string())?;
    let ctrl = editors.active_mut();
    ctrl.set_keyframe_easing(&node_id, time, &easing)
}

#[tauri::command]
fn reorder_video_clip(
    node_id: String,
    target_index: usize,
    state: State<'_, AppState>,
) -> Result<Value, String> {
    let mut editors = state.0.lock().map_err(|e| e.to_string())?;
    let ctrl = editors.active_mut();
    ctrl.reorder_video_clip(&node_id, target_index)
}

#[tauri::command]
fn move_node(
    node_id: String,
    target_parent_id: Option<String>,
    target_index: Option<usize>,
    state: State<'_, AppState>,
) -> Result<Value, String> {
    let mut editors = state.0.lock().map_err(|e| e.to_string())?;
    let ctrl = editors.active_mut();
    ctrl.move_node(&node_id, target_parent_id.as_deref(), target_index)
}

#[tauri::command]
fn upsert_transition(
    clip_a_id: String,
    clip_b_id: String,
    transition_id: String,
    duration: Option<f64>,
    state: State<'_, AppState>,
) -> Result<Value, String> {
    let mut editors = state.0.lock().map_err(|e| e.to_string())?;
    let ctrl = editors.active_mut();
    ctrl.upsert_transition(&clip_a_id, &clip_b_id, &transition_id, duration)
}

#[tauri::command]
fn update_scene_settings(patch: Value, state: State<'_, AppState>) -> Result<Value, String> {
    let mut editors = state.0.lock().map_err(|e| e.to_string())?;
    let ctrl = editors.active_mut();
    ctrl.update_scene_settings(&patch)
}

#[tauri::command]
async fn export_wav(path: String, state: State<'_, AppState>) -> Result<String, String> {
    let snap = {
        let editors = state.0.lock().map_err(|e| e.to_string())?;
        let ctrl = editors.active();
        ctrl.export_snapshot()
    };
    tauri::async_runtime::spawn_blocking(move || studio::run_export_wav(snap, &path))
        .await
        .map_err(|e| format!("Export task gagal: {e}"))?
}

#[tauri::command]
async fn export_image_sequence(
    dir: String,
    app: AppHandle,
    state: State<'_, AppState>,
    native: State<'_, NativeViewportState>,
) -> Result<Value, String> {
    let snap = {
        let mut editors = state.0.lock().map_err(|e| e.to_string())?;
        release_export_vram(&mut editors, &native);
        let ctrl = editors.active();
        ctrl.export_snapshot()
    };
    let app_cb = app.clone();
    let res = tauri::async_runtime::spawn_blocking(move || {
        studio::run_export_image_sequence_with_progress(snap, &dir, |progress| {
            let _ = app_cb.emit("export-progress", &progress);
        })
    })
    .await
    .map_err(|e| format!("Export task gagal: {e}"))?;
    res
}

#[tauri::command]
fn pump_audio(state: State<'_, AppState>) -> Result<usize, String> {
    let mut editors = state.0.lock().map_err(|e| e.to_string())?;
    let ctrl = editors.active_mut();
    Ok(ctrl.pump_audio())
}

#[tauri::command]
fn split_node_at_playhead(node_id: String, state: State<'_, AppState>) -> Result<Value, String> {
    let mut editors = state.0.lock().map_err(|e| e.to_string())?;
    let ctrl = editors.active_mut();
    ctrl.split_node_at_playhead(&node_id)
}

#[tauri::command]
async fn import_media_bytes(
    name: String,
    bytes: Vec<u8>,
    add_to_timeline: Option<bool>,
    as_overlay: Option<bool>,
    parent_id: Option<String>,
    start_time: Option<f64>,
    state: State<'_, AppState>,
) -> Result<Value, String> {
    const MAX_CLIPBOARD_MEDIA_BYTES: usize = 256 * 1024 * 1024;
    if bytes.is_empty() {
        return Err("Data gambar kosong".to_string());
    }
    if bytes.len() > MAX_CLIPBOARD_MEDIA_BYTES {
        return Err("Ukuran media clipboard melebihi batas 256 MiB".to_string());
    }
    let prepared = tauri::async_runtime::spawn_blocking(move || {
        let safe_name = studio_extra::sanitize_single_filename(&name, "clipboard.png");
        let clip_dir = std::env::temp_dir().join("evetry-studio-clipboard");
        std::fs::create_dir_all(&clip_dir)
            .map_err(|e| format!("Gagal menyiapkan direktori clipboard sementara: {e}"))?;
        let tmp = clip_dir.join(format!("rona_clip_{}_{}", uuid::Uuid::new_v4(), safe_name));
        std::fs::write(&tmp, &bytes).map_err(|e| format!("Gagal menulis file sementara: {e}"))?;
        let res = media_bridge::StudioMediaStore::prepare_import_file(&tmp, |_, _| {});
        if res.is_err() {
            let _ = std::fs::remove_file(&tmp);
        }
        res
    })
    .await
    .map_err(|e| format!("Impor clipboard gagal: {e}"))??;
    let mut editors = state.0.lock().map_err(|e| e.to_string())?;
    let ctrl = editors.active_mut();
    ctrl.commit_prepared_media(
        prepared,
        add_to_timeline.unwrap_or(true),
        as_overlay.unwrap_or(false),
        parent_id.as_deref(),
        start_time,
    )
}

#[tauri::command]
fn set_snap_config(threshold_px: f32, angle_magnet_deg: f32, state: State<'_, AppState>) -> Result<Value, String> {
    let mut editors = state.0.lock().map_err(|e| e.to_string())?;
    let ctrl = editors.active_mut();
    Ok(ctrl.set_snap_config(threshold_px, angle_magnet_deg))
}

#[tauri::command]
fn set_gizmo_config(config: GizmoConfig, state: State<'_, AppState>) -> Result<Value, String> {
    let mut editors = state.0.lock().map_err(|e| e.to_string())?;
    let ctrl = editors.active_mut();
    Ok(ctrl.set_gizmo_config(config))
}

#[tauri::command]
fn set_interaction_config(config: InteractionConfig, state: State<'_, AppState>) -> Result<Value, String> {
    let mut editors = state.0.lock().map_err(|e| e.to_string())?;
    let ctrl = editors.active_mut();
    Ok(ctrl.set_interaction_config(config))
}

#[tauri::command]
fn set_viewport_config(config: ViewportConfig, state: State<'_, AppState>) -> Result<Value, String> {
    let mut editors = state.0.lock().map_err(|e| e.to_string())?;
    let ctrl = editors.active_mut();
    Ok(ctrl.set_viewport_config(config))
}

#[tauri::command]
async fn export_mp4(
    path: String,
    app: AppHandle,
    state: State<'_, AppState>,
    native: State<'_, NativeViewportState>,
) -> Result<String, String> {
    let snap = {
        let mut editors = state.0.lock().map_err(|e| e.to_string())?;
        release_export_vram(&mut editors, &native);
        let ctrl = editors.active();
        ctrl.export_snapshot()
    };
    let app_cb = app.clone();
    let res = tauri::async_runtime::spawn_blocking(move || {
        studio::run_export_mp4_with_progress(snap, &path, |progress| {
            let _ = app_cb.emit("export-progress", &progress);
        })
    })
    .await
    .map_err(|e| format!("Export task gagal: {e}"))?;
    res
}

#[tauri::command]
async fn export_image(
    path: String,
    options: studio::ImageExportParams,
    state: State<'_, AppState>,
    native: State<'_, NativeViewportState>,
) -> Result<String, String> {
    let snap = {
        let mut editors = state.0.lock().map_err(|e| e.to_string())?;
        release_export_vram(&mut editors, &native);
        editors.active().export_snapshot()
    };
    tauri::async_runtime::spawn_blocking(move || studio::run_export_image(snap, &path, options))
        .await
        .map_err(|e| format!("Export task gagal: {e}"))?
}

#[tauri::command]
async fn export_video(
    path: String,
    options: studio::VideoExportParams,
    app: AppHandle,
    state: State<'_, AppState>,
    native: State<'_, NativeViewportState>,
) -> Result<String, String> {
    // Bebaskan VRAM RAM-preview cache & scratch GPU pool kedua editor sebelum export dimulai
    // agar tidak memicu VRAM paging / Out of Memory di GPU.
    let snap = {
        let mut editors = state.0.lock().map_err(|e| e.to_string())?;
        release_export_vram(&mut editors, &native);
        editors.active().export_snapshot()
    };
    let app_cb = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        studio::run_export_video_with_progress(snap, &path, options, |progress| {
            let _ = app_cb.emit("export-progress", &progress);
        })
    })
    .await
    .map_err(|e| format!("Export task gagal: {e}"))?
}

#[tauri::command]
fn apply_template(template_id: String, state: State<'_, AppState>) -> Result<Value, String> {
    let mut editors = state.0.lock().map_err(|e| e.to_string())?;
    let ctrl = editors.active_mut();
    ctrl.apply_template(&template_id)
}

#[tauri::command]
fn save_brand_kit(kit: studio_extra::BrandKit, state: State<'_, AppState>) -> Result<studio_extra::BrandKit, String> {
    let editors = state.0.lock().map_err(|e| e.to_string())?;
        let ctrl = editors.active();
    ctrl.save_brand_kit(kit)
}

#[tauri::command]
fn get_settings(state: State<'_, AppState>) -> Result<Value, String> {
    let editors = state.0.lock().map_err(|e| e.to_string())?;
        let ctrl = editors.active();
    Ok(ctrl.get_settings())
}

#[tauri::command]
fn save_settings(settings: Value, state: State<'_, AppState>) -> Result<Value, String> {
    let mut editors = state.0.lock().map_err(|e| e.to_string())?;
    let ctrl = editors.active_mut();
    ctrl.save_settings(settings)
}

fn find_first_audio_or_video_node(node: &rona_core::Node, acc_start: f64) -> Option<(uuid::Uuid, f64)> {
    let start = acc_start + node.timing.start.max(0.0);
    match &node.content {
        rona_core::Content::Audio { asset_id: Some(id), .. }
        | rona_core::Content::Video { asset_id: Some(id), .. } => {
            return Some((*id, start));
        }
        _ => {}
    }
    for child in &node.children {
        if let Some(hit) = find_first_audio_or_video_node(child, start) {
            return Some(hit);
        }
    }
    None
}

#[tauri::command]
async fn ai_fetch_models(
    base_url: String,
    models_url: Option<String>,
    api_key: String,
    custom_headers: Option<String>,
) -> Result<Vec<String>, String> {
    let base_url = studio_extra::validate_http_endpoint_url(&base_url, "base_url")?;
    let valid_models_url = match models_url.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        Some(u) => Some(studio_extra::validate_http_endpoint_url(u, "models_url")?),
        None => None,
    };
    tauri::async_runtime::spawn_blocking(move || {
        let hdrs = rona_ai::parse_custom_headers(custom_headers.as_deref().unwrap_or(""));
        rona_ai::fetch_models_list(&base_url, valid_models_url.as_deref(), &api_key, &hdrs)
            .map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| format!("Task gagal: {e}"))?
}


#[tauri::command]
#[allow(clippy::too_many_arguments)]
async fn ai_agent_chat(
    messages: Vec<rona_mcp::AgentChatMessage>,
    base_url: String,
    api_key: String,
    model: String,
    custom_headers: Option<String>,
    http_spec: Option<rona_ai::HttpEndpointSpec>,
    max_steps: Option<usize>,
    state: State<'_, AppState>,
) -> Result<Value, String> {
    let base_url = studio_extra::validate_http_endpoint_url(&base_url, "base_url")?;
    let (scene_snapshot, catalog_snapshot, script_rt, selected_ids, playhead_time) = {
        let editors = state.0.lock().map_err(|e| e.to_string())?;
        let ctrl = editors.active();
        (
            ctrl.session.scene.clone(),
            ctrl.core.catalog.clone(),
            ctrl.session.script_runtime.clone(),
            ctrl.session
                .gizmo
                .selected
                .iter()
                .map(|id| id.to_string())
                .collect::<Vec<_>>(),
            ctrl.session.clock.time,
        )
    };

    let cfg = rona_mcp::AgentChatConfig {
        base_url,
        api_key,
        model,
        custom_headers,
        http_spec,
        max_steps,
        playhead_time,
        selected_ids,
    };

    let (out, updated_scene) = tauri::async_runtime::spawn_blocking(move || -> Result<(rona_mcp::AgentChatOutput, rona_core::Scene), String> {
        let mut mcp = rona_mcp::RonaMcpSession::new(scene_snapshot);
        mcp.catalog = catalog_snapshot;
        mcp.script_runtime = Some(
            script_rt.unwrap_or_else(|| std::sync::Arc::new(rona_script::BoaScriptRuntime::new())),
        );
        let out = rona_mcp::run_chat_agent(&mut mcp, &messages, &cfg)?;
        Ok((out, mcp.scene))
    })
    .await
    .map_err(|e| format!("AI agent task gagal: {e}"))??;

    let next_state = {
        let mut editors = state.0.lock().map_err(|e| e.to_string())?;
        let ctrl = editors.active_mut();
        if out.mutated {
            let prev = (ctrl.session.scene.clone(), ctrl.session.gizmo.selected.clone());
            ctrl.core.push_undo_state(prev);
            ctrl.session.scene = updated_scene;
            ctrl.session.mark_dirty();
        }
        ctrl.snapshot()
    };

    Ok(serde_json::json!({
        "reply": out.reply,
        "steps": out.steps,
        "mutated": out.mutated,
        "model": out.model,
        "state": next_state,
    }))
}

#[tauri::command]
async fn ai_test_chat(
    base_url: String,
    api_key: String,
    model: String,
    custom_headers: Option<String>,
) -> Result<String, String> {
    let base_url = studio_extra::validate_http_endpoint_url(&base_url, "base_url")?;
    tauri::async_runtime::spawn_blocking(move || {
        let mut client = rona_ai::OpenAiCompatLlmClient::new(base_url, api_key, model, Some(0.0));
        client.custom_headers =
            rona_ai::parse_custom_headers(custom_headers.as_deref().unwrap_or(""));
        client.test_connection().map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| format!("Task gagal: {e}"))?
}

#[tauri::command]
async fn ai_transcribe_timeline(
    provider_name: String,
    base_url: String,
    api_key: String,
    model: String,
    language: Option<String>,
    custom_headers: Option<String>,
    state: State<'_, AppState>,
) -> Result<Value, String> {
    let lower_name_check = provider_name.to_ascii_lowercase();
    let base_url = if base_url.trim().is_empty() && lower_name_check.contains("assembly") {
        String::new()
    } else {
        studio_extra::validate_http_endpoint_url(&base_url, "base_url")?
    };
    let (media_path, offset_sec) = {
        let editors = state.0.lock().map_err(|e| e.to_string())?;
        let ctrl = editors.active();
        let (asset_id, start_sec) =
            find_first_audio_or_video_node(&ctrl.session.scene.root, 0.0).ok_or_else(|| {
                "Tidak ada klip video atau audio di timeline untuk ditranskripsi.".to_string()
            })?;
        let path = ctrl
            .media
            .asset_paths
            .get(&asset_id)
            .cloned()
            .ok_or_else(|| "File sumber media untuk klip timeline tidak ditemukan.".to_string())?;
        (path, start_sec)
    };

    tauri::async_runtime::spawn_blocking(move || {
        use rona_ai::AiProvider;
        let tmp_wav = std::env::temp_dir().join(format!("rona_sub_{}.wav", uuid::Uuid::new_v4()));
        rona_ai::extract_audio_to_wav_16k_mono(&media_path, &tmp_wav)
            .map_err(|e| format!("Gagal mengekstrak audio dari media: {e}"))?;

        let lang_opt = language
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty() && !s.eq_ignore_ascii_case("auto"))
            .map(ToString::to_string);

        let cancel = std::sync::atomic::AtomicBool::new(false);
        let req = rona_ai::AiRequest {
            capability: rona_ai::AiCapability::SpeechToText,
            provider_id: None,
            prompt: None,
            params: serde_json::json!({ "language": lang_opt }),
            inputs: vec![rona_ai::AiMediaInput::FilePath(tmp_wav.clone())],
        };

        let lower_name = provider_name.to_ascii_lowercase();
        let lower_url = base_url.to_ascii_lowercase();
        let is_assembly = lower_name.contains("assembly") || lower_url.contains("assemblyai");

        let output = if is_assembly {
            let mut prov = rona_ai::AssemblyAiProvider::new(api_key, lang_opt);
            if !base_url.trim().is_empty() {
                prov.base_url = base_url;
            }
            prov.execute(&req, &cancel, &|_| {})
        } else {
            let mut prov = rona_ai::OpenAiWhisperProvider::new(
                base_url,
                api_key,
                if model.trim().is_empty() {
                    "whisper-1".to_string()
                } else {
                    model
                },
                lang_opt,
            );
            prov.custom_headers =
                rona_ai::parse_custom_headers(custom_headers.as_deref().unwrap_or(""));
            prov.execute(&req, &cancel, &|_| {})
        };

        let _ = std::fs::remove_file(&tmp_wav);

        match output.map_err(|e| e.to_string())? {
            rona_ai::AiOutput::Transcript { words, full_text } => Ok(serde_json::json!({
                "words": words,
                "full_text": full_text,
                "offset_sec": offset_sec,
            })),
            _ => Err("Provider tidak mengembalikan hasil transkrip.".to_string()),
        }
    })
    .await
    .map_err(|e| format!("Task gagal: {e}"))?
}

#[tauri::command]
fn run_ai_command(prompt: String, state: State<'_, AppState>) -> Result<Value, String> {
    let mut editors = state.0.lock().map_err(|e| e.to_string())?;
    let ctrl = editors.active_mut();
    ctrl.run_ai_command(&prompt)
}

#[tauri::command]
fn reset_demo_scene(state: State<'_, AppState>) -> Result<Value, String> {
    let mut editors = state.0.lock().map_err(|e| e.to_string())?;
    let ctrl = editors.active_mut();
    ctrl.reset_demo();
    Ok(ctrl.snapshot())
}

#[tauri::command]
fn list_system_fonts(state: State<'_, AppState>) -> Result<Vec<String>, String> {
    let mut editors = state.0.lock().map_err(|e| e.to_string())?;
    let ctrl = editors.active_mut();
    Ok(ctrl.session.system_font_families())
}

#[tauri::command]
fn list_font_weights(family: String, state: State<'_, AppState>) -> Result<Vec<u16>, String> {
    let mut editors = state.0.lock().map_err(|e| e.to_string())?;
    let ctrl = editors.active_mut();
    Ok(ctrl.session.available_font_weights(&family))
}

#[tauri::command]
fn register_font_bytes(bytes: Vec<u8>, state: State<'_, AppState>) -> Result<(), String> {
    const MAX_FONT_BYTES: usize = 64 * 1024 * 1024;
    if bytes.is_empty() {
        return Err("Data font kosong".to_string());
    }
    if bytes.len() > MAX_FONT_BYTES {
        return Err("Ukuran font melebihi batas 64 MiB".to_string());
    }
    let mut editors = state.0.lock().map_err(|e| e.to_string())?;
    editors.forma.session.register_font_bytes(bytes.clone());
    editors.reel.session.register_font_bytes(bytes);
    Ok(())
}

#[tauri::command]
fn get_script_catalog(state: State<'_, AppState>) -> Result<rona_script::ScriptCatalog, String> {
    let app = state.0.lock().map_err(|e| e.to_string())?;
    Ok(app.active().core.script_catalog())
}

#[tauri::command]
fn validate_script(source: String) -> rona_script::ScriptValidationResult {
    rona_script::validate_script_syntax(&source)
}

#[tauri::command]
fn run_script(
    source: String,
    time: Option<f64>,
    state: State<'_, AppState>,
) -> Result<serde_json::Value, String> {
    let app = state.0.lock().map_err(|e| e.to_string())?;
    Ok(app.active().core.run_script_eval(&source, time))
}

#[tauri::command]
fn bake_script(
    source: String,
    time: Option<f64>,
    state: State<'_, AppState>,
) -> Result<serde_json::Value, String> {
    let mut app = state.0.lock().map_err(|e| e.to_string())?;
    Ok(app.active_mut().core.bake_script_eval(&source, time))
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .manage(AppState(Mutex::new(MultiEditorState::new())))
        .manage(NativeViewportState(Mutex::new(NativeViewportRuntime::default())))
        .setup(|app| {
            if let Some(window) = app.get_webview_window("main") {
                let (w, h) = window
                    .inner_size()
                    .map(|s| (s.width.max(1), s.height.max(1)))
                    .unwrap_or((1440, 900));
                match rona_render::SurfacePresenter::new_for_window(window.clone(), w, h) {
                    Ok(mut presenter) => {
                        let _ = presenter.present(rona_render::PresentParams::default());
                        // Pasang RenderContext bersama pada kedua editor (Forma & Reel) agar 100% zero-copy
                        if let Ok(mut editors) = app.state::<AppState>().0.lock() {
                            let fw = editors.forma.session.scene.width.max(1);
                            let fh = editors.forma.session.scene.height.max(1);
                            if let Ok(ctx) = presenter.create_render_context(rona_render::RenderConfig::new(fw, fh)) {
                                editors.forma.attach_shared_renderer(ctx);
                            }
                            let rw = editors.reel.session.scene.width.max(1);
                            let rh = editors.reel.session.scene.height.max(1);
                            if let Ok(ctx) = presenter.create_render_context(rona_render::RenderConfig::new(rw, rh)) {
                                editors.reel.attach_shared_renderer(ctx);
                            }
                        }
                        if let Ok(mut rt) = app.state::<NativeViewportState>().0.lock() {
                            rt.presenter = Some(presenter);
                            rt.error = None;
                        }
                        let handle = app.handle().clone();
                        window.on_window_event(move |event| {
                            if let WindowEvent::Resized(size) = event {
                                if size.width > 0 && size.height > 0 {
                                    if let Ok(mut rt) = handle.state::<NativeViewportState>().0.lock() {
                                        if let Some(p) = rt.presenter.as_mut() {
                                            p.resize(size.width, size.height);
                                        }
                                    }
                                }
                            }
                        });
                    }
                    Err(err) => {
                        if let Ok(mut rt) = app.state::<NativeViewportState>().0.lock() {
                            rt.presenter = None;
                            rt.error = Some(err.to_string());
                        }
                    }
                }
            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            set_active_editor,
            get_viewport_backend,
            set_viewport_surface_layout,
            present_native_frame,
            get_state,
            send_input,
            send_input_and_present,
            tick_playback,
            tick_and_present,
            render_frame,
            add_node,
            compact_children,
            apply_animation_preset,
            render_package_preview,
            load_external_packages,
            register_package_files,
            update_node,
            attach_layer_effect,
            remove_node_by_id,
            delete_selected,
            set_snap_enabled,
            import_media,
            add_media_to_timeline,
            remove_media_asset,
            export_png,
            undo,
            redo,
            add_page,
            select_page,
            duplicate_page,
            delete_page,
            rename_page,
            move_page,
            create_motion_track,
            rename_motion_track,
            update_motion_track_quad,
            delete_motion_track,
            apply_motion_track,
            run_motion_track,
            save_project,
            open_project,
            reorder_node,
            duplicate_selected,
            group_selected,
            ungroup_selected,
            boolean_op,
            set_node_timing,
            toggle_keyframe_at_playhead,
            toggle_prop_keyframe,
            move_keyframe,
            set_keyframe_easing,
            reorder_video_clip,
            move_node,
            upsert_transition,
            update_scene_settings,
            export_wav,
            export_image_sequence,
            pump_audio,
            split_node_at_playhead,
            import_media_bytes,
            set_snap_config,
            set_gizmo_config,
            set_interaction_config,
            set_viewport_config,
            export_mp4,
            export_video,
            export_image,
            apply_template,
            save_brand_kit,
            get_settings,
            save_settings,
            ai_fetch_models,
            ai_agent_chat,
            ai_test_chat,
            ai_transcribe_timeline,
            run_ai_command,
            reset_demo_scene,
            list_system_fonts,
            list_font_weights,
            register_font_bytes,
            get_script_catalog,
            validate_script,
            run_script,
            bake_script,
        ])
        .run(tauri::generate_context!())
        .expect("error while running Evetry Studio Tauri application");
}
