//! Backend Tauri v2 untuk Rona Studio (Schema v1) berbasis `rona-viewport`.

mod media_bridge;
mod studio;
mod studio_extra;

use std::sync::Mutex;

use rona_viewport::ViewportInput;
use serde_json::Value;
use tauri::ipc::Response;
use tauri::State;

use crate::studio::StudioController;

pub struct AppState(pub Mutex<StudioController>);

#[tauri::command]
fn get_state(state: State<'_, AppState>) -> Result<Value, String> {
    let mut ctrl = state.0.lock().map_err(|e| e.to_string())?;
    Ok(ctrl.snapshot())
}

#[tauri::command]
fn send_input(input: ViewportInput, state: State<'_, AppState>) -> Result<Value, String> {
    let mut ctrl = state.0.lock().map_err(|e| e.to_string())?;
    Ok(ctrl.handle_input(input))
}

/// Merender frame GPU aktif dari `ViewportSession` dan mengirimkannya sebagai biner mentah
/// `[width_u32_le, height_u32_le, rgba8_bytes...]` (`ArrayBuffer` di JS, nol overhead Base64/PNG).
#[tauri::command]
fn render_frame(scale: Option<f32>, state: State<'_, AppState>) -> Result<Response, String> {
    let mut ctrl = state.0.lock().map_err(|e| e.to_string())?;
    let bytes = ctrl.render_rgba_packet(scale.unwrap_or(1.0))?;
    Ok(Response::new(bytes))
}

#[tauri::command]
fn add_node(kind: String, name: Option<String>, state: State<'_, AppState>) -> Result<Value, String> {
    let mut ctrl = state.0.lock().map_err(|e| e.to_string())?;
    ctrl.add_node(&kind, name.as_deref())
}

#[tauri::command]
fn update_node(node_id: String, patch: Value, state: State<'_, AppState>) -> Result<Value, String> {
    let mut ctrl = state.0.lock().map_err(|e| e.to_string())?;
    ctrl.update_node(&node_id, &patch)
}

#[tauri::command]
fn delete_selected(state: State<'_, AppState>) -> Result<Value, String> {
    let mut ctrl = state.0.lock().map_err(|e| e.to_string())?;
    Ok(ctrl.delete_selected())
}

#[tauri::command]
fn set_snap_enabled(enabled: bool, state: State<'_, AppState>) -> Result<Value, String> {
    let mut ctrl = state.0.lock().map_err(|e| e.to_string())?;
    ctrl.set_snap_enabled(enabled);
    Ok(ctrl.snapshot())
}

#[tauri::command]
fn import_media(path: String, state: State<'_, AppState>) -> Result<Value, String> {
    let mut ctrl = state.0.lock().map_err(|e| e.to_string())?;
    ctrl.import_media(&path)
}

#[tauri::command]
async fn export_png(path: String, state: State<'_, AppState>) -> Result<String, String> {
    let snap = {
        let ctrl = state.0.lock().map_err(|e| e.to_string())?;
        ctrl.export_snapshot()
    };
    tauri::async_runtime::spawn_blocking(move || studio::run_export_png(snap, &path))
        .await
        .map_err(|e| format!("Export task gagal: {e}"))?
}

#[tauri::command]
fn undo(state: State<'_, AppState>) -> Result<Value, String> {
    let mut ctrl = state.0.lock().map_err(|e| e.to_string())?;
    ctrl.undo()
}

#[tauri::command]
fn redo(state: State<'_, AppState>) -> Result<Value, String> {
    let mut ctrl = state.0.lock().map_err(|e| e.to_string())?;
    ctrl.redo()
}

#[tauri::command]
fn save_project(path: Option<String>, state: State<'_, AppState>) -> Result<Value, String> {
    let mut ctrl = state.0.lock().map_err(|e| e.to_string())?;
    ctrl.save_project(path.as_deref())
}

#[tauri::command]
fn open_project(path: String, state: State<'_, AppState>) -> Result<Value, String> {
    let mut ctrl = state.0.lock().map_err(|e| e.to_string())?;
    ctrl.open_project(&path)
}

#[tauri::command]
fn reorder_node(node_id: String, target_index: usize, state: State<'_, AppState>) -> Result<Value, String> {
    let mut ctrl = state.0.lock().map_err(|e| e.to_string())?;
    ctrl.reorder_node(&node_id, target_index)
}

#[tauri::command]
fn duplicate_selected(state: State<'_, AppState>) -> Result<Value, String> {
    let mut ctrl = state.0.lock().map_err(|e| e.to_string())?;
    ctrl.duplicate_selected()
}

#[tauri::command]
fn group_selected(state: State<'_, AppState>) -> Result<Value, String> {
    let mut ctrl = state.0.lock().map_err(|e| e.to_string())?;
    ctrl.group_selected()
}

#[tauri::command]
fn ungroup_selected(state: State<'_, AppState>) -> Result<Value, String> {
    let mut ctrl = state.0.lock().map_err(|e| e.to_string())?;
    ctrl.ungroup_selected()
}

#[tauri::command]
fn set_node_timing(
    node_id: String,
    start: f64,
    duration: Option<f64>,
    state: State<'_, AppState>,
) -> Result<Value, String> {
    let mut ctrl = state.0.lock().map_err(|e| e.to_string())?;
    ctrl.set_node_timing(&node_id, start, duration)
}

#[tauri::command]
fn toggle_keyframe_at_playhead(node_id: String, state: State<'_, AppState>) -> Result<Value, String> {
    let mut ctrl = state.0.lock().map_err(|e| e.to_string())?;
    ctrl.toggle_keyframe_at_playhead(&node_id)
}

#[tauri::command]
fn move_keyframe(
    node_id: String,
    from_time: f64,
    to_time: f64,
    state: State<'_, AppState>,
) -> Result<Value, String> {
    let mut ctrl = state.0.lock().map_err(|e| e.to_string())?;
    ctrl.move_keyframe(&node_id, from_time, to_time)
}

#[tauri::command]
fn set_keyframe_easing(
    node_id: String,
    time: f64,
    easing: String,
    state: State<'_, AppState>,
) -> Result<Value, String> {
    let mut ctrl = state.0.lock().map_err(|e| e.to_string())?;
    ctrl.set_keyframe_easing(&node_id, time, &easing)
}

#[tauri::command]
fn reorder_video_clip(
    node_id: String,
    target_index: usize,
    state: State<'_, AppState>,
) -> Result<Value, String> {
    let mut ctrl = state.0.lock().map_err(|e| e.to_string())?;
    ctrl.reorder_video_clip(&node_id, target_index)
}

#[tauri::command]
fn update_scene_settings(patch: Value, state: State<'_, AppState>) -> Result<Value, String> {
    let mut ctrl = state.0.lock().map_err(|e| e.to_string())?;
    ctrl.update_scene_settings(&patch)
}

#[tauri::command]
async fn export_wav(path: String, state: State<'_, AppState>) -> Result<String, String> {
    let snap = {
        let ctrl = state.0.lock().map_err(|e| e.to_string())?;
        ctrl.export_snapshot()
    };
    tauri::async_runtime::spawn_blocking(move || studio::run_export_wav(snap, &path))
        .await
        .map_err(|e| format!("Export task gagal: {e}"))?
}

#[tauri::command]
async fn export_image_sequence(dir: String, state: State<'_, AppState>) -> Result<Value, String> {
    let snap = {
        let ctrl = state.0.lock().map_err(|e| e.to_string())?;
        ctrl.export_snapshot()
    };
    tauri::async_runtime::spawn_blocking(move || studio::run_export_image_sequence(snap, &dir))
        .await
        .map_err(|e| format!("Export task gagal: {e}"))?
}

#[tauri::command]
fn pump_audio(state: State<'_, AppState>) -> Result<usize, String> {
    let mut ctrl = state.0.lock().map_err(|e| e.to_string())?;
    Ok(ctrl.pump_audio())
}

#[tauri::command]
fn split_node_at_playhead(node_id: String, state: State<'_, AppState>) -> Result<Value, String> {
    let mut ctrl = state.0.lock().map_err(|e| e.to_string())?;
    ctrl.split_node_at_playhead(&node_id)
}

#[tauri::command]
fn import_media_bytes(name: String, bytes: Vec<u8>, state: State<'_, AppState>) -> Result<Value, String> {
    let mut ctrl = state.0.lock().map_err(|e| e.to_string())?;
    ctrl.import_media_bytes(&name, &bytes)
}

#[tauri::command]
fn set_snap_config(threshold_px: f32, angle_magnet_deg: f32, state: State<'_, AppState>) -> Result<Value, String> {
    let mut ctrl = state.0.lock().map_err(|e| e.to_string())?;
    Ok(ctrl.set_snap_config(threshold_px, angle_magnet_deg))
}

#[tauri::command]
async fn export_mp4(path: String, state: State<'_, AppState>) -> Result<String, String> {
    let snap = {
        let ctrl = state.0.lock().map_err(|e| e.to_string())?;
        ctrl.export_snapshot()
    };
    tauri::async_runtime::spawn_blocking(move || studio::run_export_mp4(snap, &path))
        .await
        .map_err(|e| format!("Export task gagal: {e}"))?
}

#[tauri::command]
fn apply_template(template_id: String, state: State<'_, AppState>) -> Result<Value, String> {
    let mut ctrl = state.0.lock().map_err(|e| e.to_string())?;
    ctrl.apply_template(&template_id)
}

#[tauri::command]
fn save_brand_kit(kit: studio_extra::BrandKit, state: State<'_, AppState>) -> Result<studio_extra::BrandKit, String> {
    let ctrl = state.0.lock().map_err(|e| e.to_string())?;
    ctrl.save_brand_kit(kit)
}

#[tauri::command]
fn get_settings(state: State<'_, AppState>) -> Result<Value, String> {
    let ctrl = state.0.lock().map_err(|e| e.to_string())?;
    Ok(ctrl.get_settings())
}

#[tauri::command]
fn save_settings(settings: Value, state: State<'_, AppState>) -> Result<Value, String> {
    let mut ctrl = state.0.lock().map_err(|e| e.to_string())?;
    ctrl.save_settings(settings)
}

#[tauri::command]
fn run_ai_command(prompt: String, state: State<'_, AppState>) -> Result<Value, String> {
    let mut ctrl = state.0.lock().map_err(|e| e.to_string())?;
    ctrl.run_ai_command(&prompt)
}

#[tauri::command]
fn reset_demo_scene(state: State<'_, AppState>) -> Result<Value, String> {
    let mut ctrl = state.0.lock().map_err(|e| e.to_string())?;
    ctrl.reset_demo();
    Ok(ctrl.snapshot())
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .manage(AppState(Mutex::new(StudioController::new_demo())))
        .invoke_handler(tauri::generate_handler![
            get_state,
            send_input,
            render_frame,
            add_node,
            update_node,
            delete_selected,
            set_snap_enabled,
            import_media,
            export_png,
            undo,
            redo,
            save_project,
            open_project,
            reorder_node,
            duplicate_selected,
            group_selected,
            ungroup_selected,
            set_node_timing,
            toggle_keyframe_at_playhead,
            move_keyframe,
            set_keyframe_easing,
            reorder_video_clip,
            update_scene_settings,
            export_wav,
            export_image_sequence,
            pump_audio,
            split_node_at_playhead,
            import_media_bytes,
            set_snap_config,
            export_mp4,
            apply_template,
            save_brand_kit,
            get_settings,
            save_settings,
            run_ai_command,
            reset_demo_scene,
        ])
        .run(tauri::generate_context!())
        .expect("error while running Rona Studio Tauri application");
}
