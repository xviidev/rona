#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod audio_player;
mod components;
mod gpu_preview;
mod preview_worker;
mod reel_command;
mod reel_executor;
mod recent_projects;
mod settings;
mod state;
mod theme;
mod views;

use audio_player::AudioPreviewPlayer;
use components::button::{icon_text_button, ButtonSize};
use components::icons::Icon;
use eframe::egui;
use rona_core::AssetKind;
use rona_forma::FormaWorkspace;
use rona_mcp::RonaMcpServer;
use rona_media::{active_backend, MediaManager, RealMediaAsset, ThumbnailGenerator};
use rona_reel::{ExportStats, ReelWorkspace, VideoExporter};
use preview_worker::{
    preview_dims_for_canvas, render_blurred_bg_preview, render_masked_or_blurred_preview,
    resize_rgba_nearest, PreviewWorker, PLAYBACK_STALE_BUCKETS,
};
use state::{ActiveTool, FormaActions, FormaUiState, MediaItemUi, ReelUiState};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tracing_subscriber::{layer::SubscriberExt, util::SubscriberInitExt};
use uuid::Uuid;

struct NavItem {
    id: ActiveTool,
    label: &'static str,
    icon: Icon,
}

const NAV_ITEMS: &[NavItem] = &[
    NavItem {
        id: ActiveTool::Launcher,
        label: "Beranda",
        icon: Icon::Home,
    },
    NavItem {
        id: ActiveTool::Forma,
        label: "Forma",
        icon: Icon::Forma,
    },
    NavItem {
        id: ActiveTool::Reel,
        label: "Reel",
        icon: Icon::Reel,
    },
];

enum ExportEvent {
    Progress(String, f32),
    Finished(Result<ExportStats, String>),
}

struct ImportedMediaPayload {
    asset: RealMediaAsset,
    thumb: Option<(u32, u32, Vec<u8>)>,
    needs_peaks: bool,
}

enum ImportEvent {
    AssetReady(ImportedMediaPayload),
    PeaksReady { asset_id: Uuid, peaks: Vec<f32> },
    Error(String),
    AllDone,
}

struct RonaApp {
    active_tool: ActiveTool,
    workspace: ReelWorkspace,
    forma_workspace: FormaWorkspace,
    forma_project_path: Option<PathBuf>,
    reel_project_path: Option<PathBuf>,
    project_library: recent_projects::ProjectLibraryState,
    assets: HashMap<Uuid, RealMediaAsset>,
    synced_script_assets_sig: u64,
    reel_ui: ReelUiState,
    forma_ui: FormaUiState,
    preview_texture: Option<egui::TextureHandle>,
    preview_prev_texture: Option<egui::TextureHandle>,
    preview_bg_texture: Option<egui::TextureHandle>,
    preview_tex_key: Option<(PathBuf, i64)>,
    preview_prev_tex_key: Option<(PathBuf, i64)>,
    preview_bg_tex_key: Option<(PathBuf, i64)>,
    preview_rgba: Option<(u32, u32, Arc<Vec<u8>>)>,
    /// Frame video mentah (belum di-mask/filter) + dimensi konten asli untuk `MonitorPreviewFrameProvider` jalur Unified.
    raw_preview_frame: Option<(uuid::Uuid, u32, u32, u32, u32, Arc<Vec<u8>>)>,
    /// Frame mentah overlay video aktif (asinkron dari `preview_worker`) untuk jalur Unified GPU.
    raw_overlay_frames: HashMap<Uuid, (u32, u32, u32, u32, Arc<Vec<u8>>)>,
    /// Pasangan frame mentah `(clip_a_id, clip_b_id, pw, ph, rgba_a, rgba_b)` untuk transisi jalur Unified.
    raw_transition_pair: Option<(Uuid, Uuid, u32, u32, Arc<Vec<u8>>, Arc<Vec<u8>>)>,
    gpu_preview: Option<Arc<Mutex<gpu_preview::ZeroCopyGpuPreview>>>,
    transition_gpu_rendered: bool,
    preview_worker: PreviewWorker,
    audio_player: AudioPreviewPlayer,
    status_text: String,
    export_status: String,
    is_exporting: bool,
    export_rx: Option<Receiver<ExportEvent>>,
    import_rx: Option<Receiver<ImportEvent>>,
    pub(crate) ai_subtitle_rx: Option<Receiver<Result<(Vec<rona_core::WordTimestamp>, usize, rona_core::CaptionStyle, bool), String>>>,
    last_play_tick: Instant,
    app_settings: settings::AppSettings,
    settings_modal: views::settings_view::SettingsModalState,
    assistant: components::assistant::AssistantState,
}

impl RonaApp {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let mut reel_ui = ReelUiState::default();
        reel_ui.elements = rona_files::load_all_elements();
        reel_ui.user_templates = rona_files::load_user_templates(None);

        let gpu_preview = cc
            .wgpu_render_state
            .clone()
            .and_then(gpu_preview::ZeroCopyGpuPreview::new)
            .map(|p| Arc::new(Mutex::new(p)));

        let app_settings = settings::AppSettings::load();
        app_settings.apply_runtime_preferences();

        Self {
            active_tool: ActiveTool::Launcher,
            workspace: ReelWorkspace::default(),
            forma_workspace: FormaWorkspace::default(),
            forma_project_path: None,
            reel_project_path: None,
            project_library: recent_projects::ProjectLibraryState::load_initial(),
            assets: HashMap::new(),
            synced_script_assets_sig: 0,
            reel_ui,
            forma_ui: FormaUiState::default(),
            preview_texture: None,
            preview_prev_texture: None,
            preview_bg_texture: None,
            preview_tex_key: None,
            preview_prev_tex_key: None,
            preview_bg_tex_key: None,
            preview_rgba: None,
            raw_preview_frame: None,
            raw_overlay_frames: HashMap::new(),
            raw_transition_pair: None,
            gpu_preview,
            transition_gpu_rendered: false,
            preview_worker: PreviewWorker::spawn(cc.egui_ctx.clone()),
            audio_player: AudioPreviewPlayer::new(),
            status_text: "Siap".into(),
            export_status: String::new(),
            is_exporting: false,
            export_rx: None,
            import_rx: None,
            ai_subtitle_rx: None,
            last_play_tick: Instant::now(),
            app_settings,
            settings_modal: views::settings_view::SettingsModalState::default(),
            assistant: components::assistant::AssistantState::default(),
        }
    }

    fn upload_preview_slot(
        ctx: &egui::Context,
        slot: &mut Option<egui::TextureHandle>,
        key_slot: &mut Option<(PathBuf, i64)>,
        tex_name: &str,
        key: Option<(PathBuf, i64)>,
        size: [usize; 2],
        raw_bytes: &[u8],
    ) {
        if key.is_some() && *key_slot == key && slot.is_some() {
            return;
        }
        if raw_bytes.len() != size[0] * size[1] * 4 {
            return;
        }
        *key_slot = key;
        let image = egui::ColorImage::from_rgba_unmultiplied(size, raw_bytes);
        match slot {
            Some(tex) => tex.set(image, egui::TextureOptions::LINEAR),
            None => *slot = Some(ctx.load_texture(tex_name, image, egui::TextureOptions::LINEAR)),
        }
    }

    /// Mengembalikan `true` jika monitor saat ini merender via jalur Unified GPU (`gpu_preview`),
    /// sehingga upload tekstur fallback `egui::TextureHandle` tidak perlu dilakukan ganda.
    fn is_unified_preview_active(&self) -> bool {
        self.gpu_preview.is_some() && !self.transition_gpu_rendered
    }

    fn set_preview_rgba(
        &mut self,
        ctx: &egui::Context,
        key: Option<(PathBuf, i64)>,
        size: [usize; 2],
        raw_bytes: &[u8],
    ) {
        Self::upload_preview_slot(
            ctx,
            &mut self.preview_texture,
            &mut self.preview_tex_key,
            "reel_preview",
            key,
            size,
            raw_bytes,
        );
    }

    fn set_preview_prev_rgba(
        &mut self,
        ctx: &egui::Context,
        key: Option<(PathBuf, i64)>,
        size: [usize; 2],
        raw_bytes: &[u8],
    ) {
        Self::upload_preview_slot(
            ctx,
            &mut self.preview_prev_texture,
            &mut self.preview_prev_tex_key,
            "reel_preview_prev",
            key,
            size,
            raw_bytes,
        );
    }

    fn set_preview_bg_rgba(
        &mut self,
        ctx: &egui::Context,
        key: Option<(PathBuf, i64)>,
        size: [usize; 2],
        raw_bytes: &[u8],
    ) {
        Self::upload_preview_slot(
            ctx,
            &mut self.preview_bg_texture,
            &mut self.preview_bg_tex_key,
            "reel_preview_bg",
            key,
            size,
            raw_bytes,
        );
    }

    fn reset_preview_and_audio(&mut self) {
        self.preview_texture = None;
        self.preview_prev_texture = None;
        self.preview_bg_texture = None;
        self.preview_tex_key = None;
        self.preview_prev_tex_key = None;
        self.preview_bg_tex_key = None;
        self.preview_rgba = None;
        self.raw_preview_frame = None;
        self.raw_overlay_frames.clear();
        self.raw_transition_pair = None;
        if let Some(ref gpu) = self.gpu_preview {
            if let Ok(mut guard) = gpu.lock() {
                guard.clear_slots();
            }
        }
        self.transition_gpu_rendered = false;
        self.preview_worker.clear_all();
        self.audio_player.clear_cache();
    }

    fn repopulate_assets_from_rona(&mut self, ctx: &egui::Context, root: &rona_core::Rona) {
        fn collect_refs(node: &rona_core::Rona, out: &mut Vec<(Option<Uuid>, PathBuf)>) {
            match &node.body {
                rona_core::RonaBody::Video { asset_id, src, .. }
                | rona_core::RonaBody::Image { asset_id, src, .. }
                | rona_core::RonaBody::Audio { asset_id, src, .. } => {
                    let s = src.fallback();
                    if !s.trim().is_empty() {
                        out.push((*asset_id, PathBuf::from(s)));
                    }
                }
                _ => {}
            }
            if let Some(bg) = node.canvas.as_ref().and_then(|c| c.background.as_ref()) {
                match bg {
                    rona_core::CanvasBackground::Image { asset_id, src, .. }
                    | rona_core::CanvasBackground::Video { asset_id, src, .. } => {
                        let s = src.fallback();
                        if !s.trim().is_empty() {
                            out.push((*asset_id, PathBuf::from(s)));
                        }
                    }
                    _ => {}
                }
            }
            for child in &node.children {
                collect_refs(child, out);
            }
        }

        let mut refs = Vec::new();
        collect_refs(root, &mut refs);

        for (aid_opt, path) in refs {
            if let Some(aid) = aid_opt {
                if self.assets.contains_key(&aid) {
                    continue;
                }
            }
            if !path.exists() {
                continue;
            }
            let Ok(mut asset) = MediaManager::import_media(&path, None) else {
                continue;
            };
            if let Some(aid) = aid_opt {
                asset.id = aid;
            }
            let asset_id = asset.id;
            if self.assets.contains_key(&asset_id) {
                continue;
            }
            let thumb_tex = if asset.kind != AssetKind::Audio {
                let (tw, th) = fit_thumb_dims(asset.metadata.width, asset.metadata.height, 160);
                decode_media_thumb(&path, asset.kind, tw, th)
                    .ok()
                    .map(|raw_bytes| {
                        let img = egui::ColorImage::from_rgba_unmultiplied(
                            [tw as usize, th as usize],
                            &raw_bytes,
                        );
                        ctx.load_texture(
                            format!("media_thumb_{}", asset_id),
                            img,
                            egui::TextureOptions::LINEAR,
                        )
                    })
            } else {
                None
            };
            let peaks = if asset.kind != AssetKind::Image {
                extract_audio_peaks(&path)
            } else {
                Vec::new()
            };
            let asset_name = asset.name.clone();
            let kind = asset.kind;
            let dur = asset.metadata.duration_seconds.max(0.1);
            let meta = match kind {
                AssetKind::Audio => {
                    format!("Audio · {:.1} dtk", asset.metadata.duration_seconds)
                }
                AssetKind::Image => {
                    format!("Gambar · {}×{}", asset.metadata.width, asset.metadata.height)
                }
                _ => format!(
                    "Video · {:.1} dtk · {}×{}",
                    asset.metadata.duration_seconds, asset.metadata.width, asset.metadata.height
                ),
            };
            self.assets.insert(asset_id, asset);
            if !self.reel_ui.media_items.iter().any(|m| m.id == asset_id) {
                self.reel_ui.media_items.push(MediaItemUi {
                    id: asset_id,
                    title: asset_name,
                    meta,
                    kind,
                    thumbnail: thumb_tex,
                    peaks,
                    duration_secs: dur,
                    loading_bg: false,
                });
            }
        }
    }

    fn poll_preview(&mut self, ctx: &egui::Context) {
        let mut received_any = false;
        while let Ok((path, bucket, pw, ph, bytes_opt)) = self.preview_worker.frame_rx.try_recv() {
            self.preview_worker
                .in_flight
                .retain(|(p, b, w, h)| !(p == &path && *b == bucket && *w == pw && *h == ph));
            if let Some(bytes) = bytes_opt {
                self.preview_worker
                    .cache
                    .insert(path, bucket, pw, ph, bytes);
                received_any = true;
            }
        }
        // Hindari render ganda per frame saat playback aktif (tick_playback akan merender frame di frame yang sama)
        if received_any && self.active_tool == ActiveTool::Reel && !self.workspace.is_playing {
            let cur_t = self.workspace.current_time;
            self.render_current_frame(ctx, cur_t);
        }
    }

    fn resolved_reel_root(&self, time: f64) -> std::borrow::Cow<'_, rona_core::Rona> {
        if self.workspace.root.script.is_some() {
            if let (Some(eval_root), _) = rona_core::resolve_rona_script_tree(
                &self.workspace.root,
                time,
                &self.workspace.input_values,
                &self.workspace.root.inputs,
                self.workspace.root.script.as_deref(),
            ) {
                return std::borrow::Cow::Owned(eval_root);
            }
        }
        std::borrow::Cow::Borrowed(&self.workspace.root)
    }

    fn collect_active_overlay_video_clips(
        &self,
        root: &rona_core::Rona,
        time: f64,
    ) -> Vec<(Uuid, Uuid, f64, f64)> {
        let mut out = Vec::new();
        for track in &root.children {
            if rona_reel::track_kind(track) == rona_reel::TrackKind::Video {
                continue;
            }
            if !track.visible {
                continue;
            }
            for clip in &track.children {
                if !clip.visible {
                    continue;
                }
                if matches!(clip.body, rona_core::RonaBody::Video { .. })
                    && rona_reel::clip_contains_time(clip, time)
                {
                    if let Some(asset_id) = rona_reel::clip_asset_id(clip) {
                        let src_t = rona_reel::clip_source_timestamp(clip, time);
                        let spd = rona_reel::clip_speed(clip);
                        out.push((clip.id, asset_id, src_t, spd));
                    }
                }
            }
        }
        out
    }

    fn refresh_overlay_video_frames(&mut self, root: &rona_core::Rona, time: f64) {
        let active = self.collect_active_overlay_video_clips(root, time);
        if active.is_empty() {
            self.raw_overlay_frames.clear();
            return;
        }
        let (pw, ph, fps) = preview_dims_for_canvas(self.workspace.root.canvas.as_ref());
        let mut next_map = HashMap::with_capacity(active.len());
        for (clip_id, asset_id, src_time, _spd) in active {
            let Some(asset) = self.assets.get(&asset_id).cloned() else {
                continue;
            };
            if asset.kind != AssetKind::Video {
                continue;
            }
            let path = asset.source_path.clone();
            let bucket = (src_time * fps as f64).round() as i64;
            let streaming = self.workspace.is_playing && self.preview_worker.streams.contains_key(&clip_id);
            let hit = if streaming {
                self.preview_worker
                    .cache
                    .get_nearest(&path, bucket, pw, ph)
            } else {
                self.preview_worker
                    .cache
                    .get_nearest_within(&path, bucket, pw, ph, 1)
                    .or_else(|| self.preview_worker.request_for_slot(&path, src_time, fps, pw, ph, true))
            };
            if let Some((_, cached)) = hit {
                next_map.insert(
                    asset_id,
                    (pw, ph, asset.metadata.width, asset.metadata.height, cached),
                );
            } else if let Some(prev) = self.raw_overlay_frames.get(&asset_id) {
                next_map.insert(asset_id, prev.clone());
            }
        }
        self.raw_overlay_frames = next_map;
    }

    fn render_current_frame(&mut self, ctx: &egui::Context, time: f64) {
        let eval_root = self.resolved_reel_root(time).into_owned();
        self.refresh_overlay_video_frames(&eval_root, time);
        if self.try_render_transition_pair(ctx, time) {
            return;
        }
        self.transition_gpu_rendered = false;
        self.preview_prev_texture = None;
        self.preview_prev_tex_key = None;
        let (pw, ph, fps) = preview_dims_for_canvas(eval_root.canvas.as_ref());
        if let Some((clip, src_time)) = rona_reel::find_active_video_clip_in(&eval_root, time) {
            if let Some(asset_id) = rona_reel::clip_asset_id(clip) {
                if let Some(asset) = self.assets.get(&asset_id).cloned() {
                    let req_t = if asset.kind == AssetKind::Image {
                        0.0
                    } else {
                        src_time
                    };
                    let streaming = self.workspace.is_playing
                        && self.preview_worker.streams.contains_key(&clip.id);
                    let bucket = (req_t * fps as f64).round() as i64;
                    let hit = if streaming {
                        self.preview_worker
                            .cache
                            .get_nearest_within(&asset.source_path, bucket, pw, ph, PLAYBACK_STALE_BUCKETS)
                    } else {
                        self.preview_worker
                            .cache
                            .get_nearest_within(&asset.source_path, bucket, pw, ph, 1)
                            .or_else(|| {
                                self.preview_worker
                                    .request_for_slot(&asset.source_path, req_t, fps, pw, ph, true)
                            })
                    };
                    if let Some((hit_b, cached)) = hit {
                        self.apply_cached_frame_to_preview(
                            ctx,
                            &clip.clone(),
                            &asset,
                            time,
                            hit_b,
                            pw,
                            ph,
                            &cached,
                        );
                    }
                }
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn apply_cached_frame_to_preview(
        &mut self,
        ctx: &egui::Context,
        clip: &rona_core::Rona,
        asset: &RealMediaAsset,
        time: f64,
        hit_b: i64,
        src_pw: u32,
        src_ph: u32,
        cached: &Arc<Vec<u8>>,
    ) {
        self.raw_preview_frame = Some((
            asset.id,
            src_pw,
            src_ph,
            asset.metadata.width,
            asset.metadata.height,
            Arc::clone(cached),
        ));

        let (doc_w, doc_h) = self
            .workspace
            .root
            .canvas
            .as_ref()
            .map(|c| (c.width.max(1), c.height.max(1)))
            .unwrap_or((1080, 1920));
        let has_blurred_bg = matches!(
            self.workspace
                .root
                .canvas
                .as_ref()
                .and_then(|c| c.background.as_ref()),
            Some(rona_core::CanvasBackground::BlurredSource { .. })
        );
        let tf = rona_reel::eval_clip_anim(clip, time);
        let has_mask = !clip.style.masks.is_empty();
        let has_blur = tf.blur > 0.5
            || clip.style.filters.iter().any(|f| {
                matches!(f, rona_core::FilterEffect::Blur { radius } if *radius > 0.5)
            });
        let has_filters = !clip.style.filters.is_empty();
        let has_adjust = clip.style.color_adjust().as_ref().is_some_and(|a| !a.is_neutral());
        let has_corner = clip.style.corner_radius.iter().any(|&r| r > 0.01);
        let has_custom_blend = clip.style.blend_mode != rona_core::BlendMode::Normal;
        let clip_fit = match &clip.body {
            rona_core::RonaBody::Video { fit, .. } | rona_core::RonaBody::Image { fit, .. } => *fit,
            _ => rona_core::MediaFit::Contain,
        };
        let has_non_contain_fit = !matches!(clip_fit, rona_core::MediaFit::Contain);

        if self.gpu_preview.is_none()
            && (has_mask
                || has_blur
                || has_filters
                || has_adjust
                || has_corner
                || has_custom_blend
                || has_blurred_bg
                || has_non_contain_fit)
        {
            let mask_sig: Vec<(u8, u8, i32)> = clip
                .style
                .masks
                .iter()
                .map(|m| (m.kind as u8, m.mode as u8, (m.feather * 10.0) as i32))
                .collect();
            let m_children: Vec<_> = clip
                .children
                .iter()
                .filter(|c| c.name.starts_with("__mask_"))
                .map(|c| {
                    let blur_r = c
                        .style
                        .filters
                        .iter()
                        .filter_map(|f| match f {
                            rona_core::FilterEffect::Blur { radius } => Some(*radius),
                            _ => None,
                        })
                        .fold(0.0_f32, f32::max);
                    (
                        c.id,
                        c.name.clone(),
                        (c.placement.x * 10.0) as i32,
                        (c.placement.y * 10.0) as i32,
                        (c.placement.scale_x * 100.0) as i32,
                        (c.placement.scale_y * 100.0) as i32,
                        (c.placement.rotation_deg * 10.0) as i32,
                        (c.style.opacity * 100.0) as i32,
                        (blur_r * 10.0) as i32,
                        if c.anim.is_empty() { 0i64 } else { (time * 60.0).round() as i64 },
                    )
                })
                .collect();
            let blur_i = (tf.blur * 10.0) as i32;
            let filter_sig = serde_json::to_string(&clip.style.filters).unwrap_or_default();
            let adj_sig = serde_json::to_string(&clip.style.color_adjust()).unwrap_or_default();
            let cr_sig = format!("{:?}", clip.style.corner_radius);
            let cache_key = (
                PathBuf::from(format!(
                    "{}|m:{:?}|mc:{:?}|b:{}|f:{}|a:{}|cr:{}|bm:{}|fit:{:?}|{}x{}",
                    asset.source_path.display(),
                    mask_sig,
                    m_children,
                    blur_i,
                    filter_sig,
                    adj_sig,
                    cr_sig,
                    clip.style.blend_mode as u8,
                    clip_fit,
                    doc_w,
                    doc_h
                )),
                hit_b,
            );
            if self.preview_tex_key.as_ref() != Some(&cache_key) || self.preview_texture.is_none() {
                if let Some((pw, ph, rendered)) = render_masked_or_blurred_preview(
                    clip,
                    asset.id,
                    doc_w,
                    doc_h,
                    src_pw,
                    src_ph,
                    asset.metadata.width,
                    asset.metadata.height,
                    time,
                    true,
                    cached,
                ) {
                    let rendered_arc = Arc::new(rendered);
                    self.set_preview_rgba(
                        ctx,
                        Some(cache_key),
                        [pw as usize, ph as usize],
                        &rendered_arc,
                    );
                    self.preview_rgba = Some((pw, ph, rendered_arc));
                } else {
                    self.set_preview_rgba(
                        ctx,
                        Some((asset.source_path.clone(), hit_b)),
                        [src_pw as usize, src_ph as usize],
                        cached,
                    );
                    self.preview_rgba = Some((src_pw, src_ph, Arc::clone(cached)));
                }
            }
        } else if !self.is_unified_preview_active() {
            self.set_preview_rgba(
                ctx,
                Some((asset.source_path.clone(), hit_b)),
                [src_pw as usize, src_ph as usize],
                cached,
            );
            self.preview_rgba = Some((src_pw, src_ph, Arc::clone(cached)));
        }

        if self.gpu_preview.is_none() {
        if let Some(rona_core::CanvasBackground::BlurredSource {
            blur,
            opacity,
            ref tint,
        }) = self
            .workspace
            .root
            .canvas
            .as_ref()
            .and_then(|c| c.background.as_ref())
        {
            let bg_key_str = format!(
                "{}|bg:{}|o:{}|t:{:?}|{}x{}",
                asset.source_path.display(),
                (blur * 10.0) as i32,
                (opacity * 100.0) as i32,
                tint,
                doc_w,
                doc_h
            );
            let bg_key = (PathBuf::from(bg_key_str), hit_b);
            if self.preview_bg_tex_key.as_ref() != Some(&bg_key) || self.preview_bg_texture.is_none() {
                if let Some((bw, bh, bg_rgba)) = render_blurred_bg_preview(
                    asset.id,
                    doc_w,
                    doc_h,
                    src_pw,
                    src_ph,
                    asset.metadata.width,
                    asset.metadata.height,
                    *blur,
                    *opacity,
                    tint.as_deref(),
                    cached,
                ) {
                    self.set_preview_bg_rgba(
                        ctx,
                        Some(bg_key),
                        [bw as usize, bh as usize],
                        &bg_rgba,
                    );
                }
            }
        } else {
            self.preview_bg_texture = None;
            self.preview_bg_tex_key = None;
        }
        } else {
            self.preview_bg_texture = None;
            self.preview_bg_tex_key = None;
        }
    }

    fn try_render_transition_pair(&mut self, ctx: &egui::Context, time: f64) -> bool {
        let Some(tr) = rona_reel::active_transition_info_at(&self.workspace, time) else {
            self.transition_gpu_rendered = false;
            self.raw_transition_pair = None;
            return false;
        };
        let Some(track) = self.workspace.primary_video_track_idx().and_then(|i| self.workspace.track(i)) else {
            self.transition_gpu_rendered = false;
            return false;
        };
        let mut videos: Vec<&rona_core::Rona> = track
            .children
            .iter()
            .filter(|c| {
                matches!(
                    c.body,
                    rona_core::RonaBody::Video { .. }
                        | rona_core::RonaBody::Image { .. }
                )
            })
            .collect();
        videos.sort_by(|a, b| a.timing.start.total_cmp(&b.timing.start));

        let mid = (tr.start + tr.end) * 0.5;
        let clip_a = tr
            .clip_a_id
            .and_then(|id| videos.iter().copied().find(|c| c.id == id))
            .or_else(|| {
                videos.iter().copied().min_by_key(|c| {
                    ((c.timing.start + rona_reel::clip_duration(c) - mid).abs() * 1000.0) as i64
                })
            })
            .cloned();
        let clip_b = tr
            .clip_b_id
            .and_then(|id| videos.iter().copied().find(|c| c.id == id))
            .or_else(|| {
                videos
                    .iter()
                    .copied()
                    .min_by_key(|c| ((c.timing.start - mid).abs() * 1000.0) as i64)
            })
            .cloned();

        let (Some(ca), Some(cb)) = (clip_a, clip_b) else {
            self.transition_gpu_rendered = false;
            return false;
        };
        if ca.id == cb.id {
            self.transition_gpu_rendered = false;
            return false;
        }

        let (pw, ph, fps) = preview_dims_for_canvas(self.workspace.root.canvas.as_ref());
        let (doc_w, doc_h) = self
            .workspace
            .root
            .canvas
            .as_ref()
            .map(|c| (c.width.max(1), c.height.max(1)))
            .unwrap_or((1080, 1920));

        let resolve_slot = |clip: &rona_core::Rona| -> Option<(Uuid, RealMediaAsset, f64, bool)> {
            let aid = rona_reel::clip_asset_id(clip)?;
            let asset = self.assets.get(&aid)?.clone();
            let end = clip.timing.start + rona_reel::clip_duration(clip);
            let clamp_t = time.clamp(clip.timing.start, (end - 0.02).max(clip.timing.start));
            let src_t = if asset.kind == AssetKind::Image {
                0.0
            } else {
                rona_reel::clip_source_timestamp(clip, clamp_t)
            };
            let streamable =
                asset.kind == AssetKind::Video && !rona_reel::clip_reversed(clip);
            Some((clip.id, asset, src_t, streamable))
        };

        let slot_a = resolve_slot(&ca);
        let slot_b = resolve_slot(&cb);

        if self.workspace.is_playing {
            let mut wanted = Vec::with_capacity(2);
            if let Some((cid, ref asset, st, true)) = slot_a {
                wanted.push((cid, asset.source_path.clone(), st, rona_reel::clip_speed(&ca)));
            }
            if let Some((cid, ref asset, st, true)) = slot_b {
                wanted.push((cid, asset.source_path.clone(), st, rona_reel::clip_speed(&cb)));
            }
            self.preview_worker.sync_streams(ctx, &wanted, fps, pw, ph);
        }

        let fetch_slot = |worker: &mut PreviewWorker,
                          is_playing: bool,
                          slot: &Option<(Uuid, RealMediaAsset, f64, bool)>|
         -> Option<(i64, Arc<Vec<u8>>)> {
            let (cid, asset, src_t, _) = slot.as_ref()?;
            let bucket = (*src_t * fps as f64).round() as i64;
            let streaming = is_playing && worker.streams.contains_key(cid);
            if streaming {
                worker
                    .cache
                    .get_nearest(&asset.source_path, bucket, pw, ph)
            } else {
                worker.request_for_slot(&asset.source_path, *src_t, fps, pw, ph, true)
            }
        };

        let hit_a = fetch_slot(&mut self.preview_worker, self.workspace.is_playing, &slot_a);
        let hit_b = fetch_slot(&mut self.preview_worker, self.workspace.is_playing, &slot_b);

        let clip_needs_fx = |c: &rona_core::Rona| -> bool {
            !c.style.masks.is_empty()
                || !c.style.filters.is_empty()
                || c.style.color_adjust().as_ref().is_some_and(|a| !a.is_neutral())
                || c.style.corner_radius.iter().any(|&r| r > 0.01)
                || matches!(
                    c.body,
                    rona_core::RonaBody::Video { fit: rona_core::MediaFit::Cover | rona_core::MediaFit::Fill, .. }
                        | rona_core::RonaBody::Image { fit: rona_core::MediaFit::Cover | rona_core::MediaFit::Fill, .. }
                )
        };
        let norm_dir = tr.direction_deg.rem_euclid(360.0);
        let is_angled = (norm_dir - 0.0).abs() > 1.0
            && (norm_dir - 180.0).abs() > 1.0
            && (norm_dir - 360.0).abs() > 1.0;
        let use_gpu_transition = matches!(
            tr.kind,
            rona_core::TransitionKind::Blur
                | rona_core::TransitionKind::CustomWgsl
                | rona_core::TransitionKind::Glitch
        ) || (matches!(
            tr.kind,
            rona_core::TransitionKind::Wipe
                | rona_core::TransitionKind::Slide
                | rona_core::TransitionKind::Push
        ) && is_angled)
            || clip_needs_fx(&ca)
            || clip_needs_fx(&cb);

        if use_gpu_transition || self.gpu_preview.is_some() {
            if let (Some((ba, bytes_a)), Some((bb, bytes_b))) = (&hit_a, &hit_b) {
                let prep_buf = |clip: &rona_core::Rona,
                                slot: &Option<(Uuid, RealMediaAsset, f64, bool)>,
                                raw: &Arc<Vec<u8>>|
                 -> Arc<Vec<u8>> {
                    if clip_needs_fx(clip) {
                        if let Some((_, asset, _, _)) = slot {
                            if let Some((rw, rh, rendered)) = render_masked_or_blurred_preview(
                                clip,
                                asset.id,
                                doc_w,
                                doc_h,
                                pw,
                                ph,
                                asset.metadata.width,
                                asset.metadata.height,
                                time,
                                true,
                                raw,
                            ) {
                                if rw == pw && rh == ph {
                                    return Arc::new(rendered);
                                }
                                return Arc::new(resize_rgba_nearest(&rendered, rw, rh, pw, ph));
                            }
                        }
                    }
                    Arc::clone(raw)
                };
                let _tr_key = (
                    PathBuf::from(format!(
                        "__gpu_tr|{:?}|{:.3}|{:.1}|{}|{}|{}x{}|{}",
                        tr.kind,
                        (tr.progress * 100.0).round() / 100.0,
                        tr.direction_deg,
                        ba,
                        bb,
                        pw,
                        ph,
                        tr.custom_wgsl.as_deref().unwrap_or("")
                    )),
                    (time * fps as f64).round() as i64,
                );
                if self.gpu_preview.is_some() {
                    let buf_a = prep_buf(&ca, &slot_a, bytes_a);
                    let buf_b = prep_buf(&cb, &slot_b, bytes_b);
                    self.raw_transition_pair = Some((ca.id, cb.id, pw, ph, buf_a, buf_b));
                    self.preview_prev_texture = None;
                    self.preview_prev_tex_key = None;
                    self.transition_gpu_rendered = false;
                    return true;
                }
                // Transitions always render 100% GPU-resident via RenderContext::render_to_texture
                let buf_a = prep_buf(&ca, &slot_a, bytes_a);
                let buf_b = prep_buf(&cb, &slot_b, bytes_b);
                self.raw_transition_pair = Some((ca.id, cb.id, pw, ph, buf_a, buf_b));
                self.preview_prev_texture = None;
                self.preview_prev_tex_key = None;
                self.transition_gpu_rendered = false;
                return true;
            }
        }

        self.transition_gpu_rendered = false;
        if let (Some((_, asset_a, _, _)), Some((b_hit, bytes))) = (&slot_a, hit_a) {
            self.set_preview_prev_rgba(
                ctx,
                Some((asset_a.source_path.clone(), b_hit)),
                [pw as usize, ph as usize],
                &bytes,
            );
        }
        if let (Some((_, asset_b, _, _)), Some((b_hit, bytes))) = (&slot_b, hit_b) {
            self.set_preview_rgba(
                ctx,
                Some((asset_b.source_path.clone(), b_hit)),
                [pw as usize, ph as usize],
                &bytes,
            );
            self.preview_rgba = Some((pw, ph, bytes));
        }
        true
    }

    pub(crate) fn save_forma_project(&mut self, force_dialog: bool, targets: Vec<rona_core::RonaTarget>) {
        let target_path = if !force_dialog {
            self.forma_project_path.clone()
        } else {
            None
        }
        .or_else(|| {
            let default_dir = rona_core::default_rona_dir();
            let _ = std::fs::create_dir_all(&default_dir);
            let title = if targets.is_empty() {
                "Simpan Proyek Universal"
            } else {
                "Simpan Proyek Forma"
            };
            rfd::FileDialog::new()
                .set_title(title)
                .set_directory(&default_dir)
                .set_file_name(format!("{}.rona", self.forma_workspace.root.name))
                .add_filter("Rona Project", &["rona"])
                .save_file()
        });
        let Some(path) = target_path else {
            return;
        };
        let asset_paths: HashMap<Uuid, PathBuf> = self
            .assets
            .iter()
            .map(|(id, a)| (*id, a.source_path.clone()))
            .collect();
        match self
            .forma_workspace
            .save_rona_with_assets(&path, targets, &asset_paths)
        {
            Ok(manifest) => {
                self.forma_project_path = Some(path.clone());
                self.project_library.record_opened(&path, &manifest);
                self.project_library.refresh_library();
                self.status_text = format!(
                    "Proyek '{}' disimpan ke {:?}",
                    manifest.name,
                    path.file_name().unwrap_or_default()
                );
            }
            Err(e) => self.status_text = format!("Gagal menyimpan proyek: {e}"),
        }
    }

    pub(crate) fn save_reel_project(&mut self, force_dialog: bool, targets: Vec<rona_core::RonaTarget>) {
        let target_path = if !force_dialog {
            self.reel_project_path.clone()
        } else {
            None
        }
        .or_else(|| {
            let default_dir = rona_core::default_rona_dir();
            let _ = std::fs::create_dir_all(&default_dir);
            let title = if targets.is_empty() {
                "Simpan Proyek Universal"
            } else {
                "Simpan Proyek Reel"
            };
            rfd::FileDialog::new()
                .set_title(title)
                .set_directory(&default_dir)
                .set_file_name(format!("{}.rona", self.workspace.root.name))
                .add_filter("Rona Project", &["rona"])
                .save_file()
        });
        let Some(path) = target_path else {
            return;
        };
        let asset_paths: HashMap<Uuid, PathBuf> = self
            .assets
            .iter()
            .map(|(id, a)| (*id, a.source_path.clone()))
            .collect();
        match self
            .workspace
            .save_rona_with_assets(&path, targets, &asset_paths)
        {
            Ok(manifest) => {
                self.reel_project_path = Some(path.clone());
                self.project_library.record_opened(&path, &manifest);
                self.project_library.refresh_library();
                self.status_text = format!(
                    "Proyek '{}' disimpan ke {:?}",
                    manifest.name,
                    path.file_name().unwrap_or_default()
                );
            }
            Err(e) => self.status_text = format!("Gagal menyimpan proyek: {e}"),
        }
    }

    fn unpack_bundled_pkg_assets(
        &mut self,
        ctx: &egui::Context,
        pkg: &rona_core::RonaPackage,
        root: &mut rona_core::Rona,
        input_values: &mut HashMap<String, serde_json::Value>,
    ) {
        if pkg.assets.is_empty() {
            return;
        }
        let unpack_dir = std::env::temp_dir()
            .join("rona_unpacked")
            .join(pkg.manifest.id.to_string());
        let _ = std::fs::create_dir_all(&unpack_dir);

        let mut rel_to_disk: HashMap<String, (Option<Uuid>, PathBuf)> = HashMap::new();
        for (rel, bytes) in &pkg.assets {
            let fname = std::path::Path::new(rel)
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("asset.bin");
            let dest = unpack_dir.join(fname);
            let need_write = std::fs::metadata(&dest)
                .map(|m| m.len() != bytes.len() as u64)
                .unwrap_or(true);
            if need_write && std::fs::write(&dest, bytes).is_err() {
                continue;
            }
            let parsed_id = std::path::Path::new(fname)
                .file_stem()
                .and_then(|s| s.to_str())
                .and_then(|s| Uuid::parse_str(s).ok());
            rel_to_disk.insert(rel.clone(), (parsed_id, dest.clone()));

            if let Ok(mut asset) = MediaManager::import_media(&dest, None) {
                if let Some(id) = parsed_id {
                    asset.id = id;
                }
                let asset_id = asset.id;
                if !self.assets.contains_key(&asset_id) {
                    let thumb_tex = if asset.kind != AssetKind::Audio {
                        let (tw, th) = fit_thumb_dims(
                            asset.metadata.width,
                            asset.metadata.height,
                            160,
                        );
                        decode_media_thumb(&dest, asset.kind, tw, th)
                            .ok()
                            .map(|rgba| {
                                let ci = egui::ColorImage::from_rgba_unmultiplied(
                                    [tw as usize, th as usize],
                                    &rgba,
                                );
                                ctx.load_texture(
                                    format!("bundle_thumb_{asset_id}"),
                                    ci,
                                    egui::TextureOptions::LINEAR,
                                )
                            })
                    } else {
                        None
                    };
                    let meta = if asset.kind == AssetKind::Image {
                        format!("{}×{}", asset.metadata.width, asset.metadata.height)
                    } else {
                        format!(
                            "{}×{} · {:.1}s",
                            asset.metadata.width, asset.metadata.height, asset.metadata.duration_seconds
                        )
                    };
                    self.reel_ui.media_items.push(crate::state::MediaItemUi {
                        id: asset_id,
                        title: asset.name.clone(),
                        meta,
                        kind: asset.kind,
                        duration_secs: asset.metadata.duration_seconds,
                        thumbnail: thumb_tex,
                        peaks: Vec::new(),
                        loading_bg: false,
                    });
                    self.assets.insert(asset_id, asset);
                }
            }
        }

        fn remap_tree(
            node: &mut rona_core::Rona,
            map: &HashMap<String, (Option<Uuid>, PathBuf)>,
        ) {
            let remap_bind = |aid: &mut Option<Uuid>, src: &mut rona_core::Bindable<String>| {
                let s = src.fallback().to_string();
                if let Some((parsed_id, disk)) = map.get(&s) {
                    if aid.is_none() {
                        *aid = *parsed_id;
                    }
                    *src = rona_core::Bindable::Static(disk.to_string_lossy().into_owned());
                }
            };
            match &mut node.body {
                rona_core::RonaBody::Image { asset_id, src, .. }
                | rona_core::RonaBody::Video { asset_id, src, .. }
                | rona_core::RonaBody::Audio { asset_id, src, .. } => {
                    remap_bind(asset_id, src);
                }
                _ => {}
            }
            if let Some(bg) = node.canvas.as_mut().and_then(|c| c.background.as_mut()) {
                match bg {
                    rona_core::CanvasBackground::Image { asset_id, src, .. }
                    | rona_core::CanvasBackground::Video { asset_id, src, .. } => {
                        remap_bind(asset_id, src);
                    }
                    _ => {}
                }
            }
            for inp in &mut node.inputs {
                if let Some(s) = inp.default_value.as_str() {
                    if let Some((parsed_id, disk)) = map.get(s) {
                        let repl = parsed_id
                            .map(|id| id.to_string())
                            .unwrap_or_else(|| disk.to_string_lossy().into_owned());
                        inp.default_value = serde_json::Value::String(repl);
                    }
                }
            }
            for ch in &mut node.children {
                remap_tree(ch, map);
            }
        }

        remap_tree(root, &rel_to_disk);
        for val in input_values.values_mut() {
            if let Some(s) = val.as_str() {
                if let Some((parsed_id, disk)) = rel_to_disk.get(s) {
                    let repl = parsed_id
                        .map(|id| id.to_string())
                        .unwrap_or_else(|| disk.to_string_lossy().into_owned());
                    *val = serde_json::Value::String(repl);
                }
            }
        }
    }

    pub(crate) fn open_rona_project_auto(
        &mut self,
        ctx: &egui::Context,
        path: PathBuf,
        preferred_tool: ActiveTool,
    ) {
        let pkg = match rona_core::load_rona(&path) {
            Ok(p) => p,
            Err(e) => {
                self.status_text = format!("Gagal membuka proyek: {e}");
                return;
            }
        };
        let target = recent_projects::RecentTarget::from_manifest(&pkg.manifest);
        let dest = match target {
            recent_projects::RecentTarget::Forma => ActiveTool::Forma,
            recent_projects::RecentTarget::Reel => ActiveTool::Reel,
            recent_projects::RecentTarget::Universal => match preferred_tool {
                ActiveTool::Forma => ActiveTool::Forma,
                ActiveTool::Reel => ActiveTool::Reel,
                _ => {
                    let has_track = pkg
                        .root
                        .children
                        .iter()
                        .any(|c| c.extra.contains_key("track_kind"));
                    if has_track {
                        ActiveTool::Reel
                    } else {
                        ActiveTool::Forma
                    }
                }
            },
        };
        let manifest = pkg.manifest.clone();
        match dest {
            ActiveTool::Forma => match FormaWorkspace::load_rona(&path) {
                Ok(mut ws) => {
                    self.unpack_bundled_pkg_assets(ctx, &pkg, &mut ws.root, &mut ws.input_values);
                    self.forma_workspace = ws;
                    self.forma_project_path = Some(path.clone());
                    let root_clone = self.forma_workspace.root.clone();
                    self.repopulate_assets_from_rona(ctx, &root_clone);
                    self.project_library.record_opened(&path, &manifest);
                    self.active_tool = ActiveTool::Forma;
                    self.status_text = format!("Proyek Forma '{}' dibuka", manifest.name);
                }
                Err(e) => self.status_text = format!("Gagal membuka proyek Forma: {e}"),
            },
            ActiveTool::Reel => match ReelWorkspace::load_rona(&path) {
                Ok(mut ws) => {
                    self.reset_preview_and_audio();
                    self.unpack_bundled_pkg_assets(ctx, &pkg, &mut ws.root, &mut ws.input_values);
                    self.workspace = ws;
                    self.reel_project_path = Some(path.clone());
                    let root_clone = self.workspace.root.clone();
                    self.repopulate_assets_from_rona(ctx, &root_clone);
                    let cur_t = self.workspace.current_time;
                    self.render_current_frame(ctx, cur_t);
                    self.project_library.record_opened(&path, &manifest);
                    self.active_tool = ActiveTool::Reel;
                    self.status_text = format!("Proyek Reel '{}' dibuka", manifest.name);
                }
                Err(e) => self.status_text = format!("Gagal membuka proyek Reel: {e}"),
            },
            _ => {}
        }
    }

    fn import_forma_images(&mut self, ctx: &egui::Context) {
        let files = rfd::FileDialog::new()
            .set_title("Pilih Gambar untuk Forma")
            .add_filter("Gambar", &["png", "jpg", "jpeg", "webp", "bmp"])
            .pick_files();
        if let Some(paths) = files {
            if paths.is_empty() {
                return;
            }
            self.start_media_import(ctx, paths);
        }
    }

    fn import_media(&mut self, ctx: &egui::Context) {
        let files = rfd::FileDialog::new()
            .set_title("Pilih Berkas Media (Video, Foto, atau Audio)")
            .add_filter(
                "Semua Media",
                &[
                    "mp4", "mov", "mkv", "webm", "avi", "png", "jpg", "jpeg", "webp", "bmp", "mp3",
                    "wav", "aac", "flac", "ogg",
                ],
            )
            .add_filter("Video", &["mp4", "mov", "mkv", "webm", "avi"])
            .add_filter("Foto & Gambar", &["png", "jpg", "jpeg", "webp", "bmp"])
            .add_filter("Audio", &["mp3", "wav", "aac", "flac", "ogg"])
            .pick_files();

        if let Some(paths) = files {
            if paths.is_empty() {
                return;
            }
            self.start_media_import(ctx, paths);
        }
    }

    fn start_media_import(&mut self, ctx: &egui::Context, paths: Vec<std::path::PathBuf>) {
        {
            tracing::info!("Mengimpor {} berkas media secara paralel", paths.len());
            self.status_text = format!("Memuat {} media...", paths.len());

            let (tx, rx) = mpsc::channel();
            self.import_rx = Some(rx);
            let ctx_clone = ctx.clone();

            std::thread::spawn(move || {
                let mut peak_queue: Vec<(Uuid, PathBuf)> = Vec::new();
                for path in paths {
                    // Stage 1: fast metadata probe + 1-frame thumbnail -> show card immediately
                    let asset = match MediaManager::import_media(&path, None) {
                        Ok(a) => a,
                        Err(e) => {
                            let _ = tx.send(ImportEvent::Error(e.to_string()));
                            ctx_clone.request_repaint();
                            continue;
                        }
                    };
                    let asset_id = asset.id;
                    let needs_peaks = asset.kind != AssetKind::Image;
                    let thumb = if asset.kind != AssetKind::Audio {
                        let (tw, th) = fit_thumb_dims(
                            asset.metadata.width,
                            asset.metadata.height,
                            160,
                        );
                        decode_media_thumb(&path, asset.kind, tw, th)
                            .ok()
                            .map(|bytes| (tw, th, bytes))
                    } else {
                        None
                    };
                    if needs_peaks {
                        peak_queue.push((asset_id, path));
                    }
                    let _ = tx.send(ImportEvent::AssetReady(ImportedMediaPayload {
                        asset,
                        thumb,
                        needs_peaks,
                    }));
                    ctx_clone.request_repaint();
                }

                // Stage 2: serialized background waveform extraction (1 file at a time, zero CPU/disk storm)
                for (asset_id, path) in peak_queue {
                    let peaks = extract_audio_peaks(&path);
                    let _ = tx.send(ImportEvent::PeaksReady { asset_id, peaks });
                    ctx_clone.request_repaint();
                }

                let _ = tx.send(ImportEvent::AllDone);
                ctx_clone.request_repaint();
            });
        }
    }

    fn poll_import(&mut self, ctx: &egui::Context) {
        let mut done = false;
        let mut events = Vec::new();
        if let Some(rx) = &self.import_rx {
            while let Ok(ev) = rx.try_recv() {
                events.push(ev);
            }
        }
        for ev in events {
            match ev {
                ImportEvent::AssetReady(payload) => {
                    let asset = payload.asset;
                    let asset_id = asset.id;
                    let asset_name = asset.name.clone();
                    let kind = asset.kind;
                    let dur = asset.metadata.duration_seconds.max(0.1);
                    let meta = match kind {
                        AssetKind::Audio => {
                            format!("Audio · {:.1} dtk", asset.metadata.duration_seconds)
                        }
                        AssetKind::Image => format!(
                            "Gambar · {}×{}",
                            asset.metadata.width, asset.metadata.height
                        ),
                        _ => format!(
                            "Video · {:.1} dtk · {}×{}",
                            asset.metadata.duration_seconds,
                            asset.metadata.width,
                            asset.metadata.height
                        ),
                    };

                    self.assets.insert(asset_id, asset);

                    let thumb_tex = payload.thumb.map(|(tw, th, raw_bytes)| {
                        let img = egui::ColorImage::from_rgba_unmultiplied(
                            [tw as usize, th as usize],
                            &raw_bytes,
                        );
                        ctx.load_texture(
                            format!("media_thumb_{}", asset_id),
                            img,
                            egui::TextureOptions::LINEAR,
                        )
                    });

                    self.reel_ui.media_items.push(MediaItemUi {
                        id: asset_id,
                        title: asset_name,
                        meta,
                        kind,
                        thumbnail: thumb_tex,
                        peaks: Vec::new(),
                        duration_secs: dur,
                        loading_bg: payload.needs_peaks,
                    });
                    self.reel_ui.selected_media_id = Some(asset_id);
                    self.status_text = if payload.needs_peaks {
                        "Media siap digunakan · memproses waveform di latar belakang...".into()
                    } else {
                        "Media dimuat ke daftar".into()
                    };
                }
                ImportEvent::PeaksReady { asset_id, peaks } => {
                    if let Some(item) = self.reel_ui.media_items.iter_mut().find(|m| m.id == asset_id) {
                        item.peaks = peaks;
                        item.loading_bg = false;
                    }
                    if !self.reel_ui.media_items.iter().any(|m| m.loading_bg) {
                        self.status_text = "Siap".into();
                    }
                }
                ImportEvent::Error(e) => {
                    tracing::error!("Error import media: {}", e);
                    self.status_text = format!("Gagal memproses media: {}", e);
                }
                ImportEvent::AllDone => {
                    done = true;
                }
            }
        }
        if done {
            self.import_rx = None;
        }
    }

    fn start_export(&mut self, ctx: &egui::Context) {
        if self.is_exporting {
            return;
        }
        let settings = self.reel_ui.export_settings.clone();
        let ext = settings.format.extension();
        let fmt_label = settings.format.label();
        let default_name = {
            let clean: String = self
                .workspace
                .root
                .name
                .chars()
                .map(|c| if c.is_alphanumeric() || c == '-' || c == '_' { c } else { '_' })
                .collect();
            if clean.is_empty() {
                format!("rona_export_reel.{}", ext)
            } else {
                format!("{}.{}", clean, ext)
            }
        };
        let Some(output_path) = rfd::FileDialog::new()
            .set_title(&format!("Simpan Ekspor {}", fmt_label))
            .set_file_name(&default_name)
            .add_filter(fmt_label, &[ext])
            .save_file()
        else {
            self.status_text = "Ekspor dibatalkan".into();
            return;
        };

        self.is_exporting = true;
        self.reel_ui.export_in_progress = true;
        self.reel_ui.export_progress_pct = 0.0;
        let init_msg = format!("Memulai render {}...", fmt_label);
        self.status_text = init_msg.clone();
        self.export_status = init_msg.clone();
        self.reel_ui.export_status = init_msg;

        let ws_snapshot = self.workspace.clone();
        let elements_snapshot = self.reel_ui.elements.clone();
        let path_map: HashMap<Uuid, PathBuf> = self
            .assets
            .iter()
            .map(|(id, asset)| (*id, asset.source_path.clone()))
            .collect();

        let (tx, rx) = mpsc::channel();
        self.export_rx = Some(rx);
        let ctx_clone = ctx.clone();

        std::thread::spawn(move || {
            let tx_prog = tx.clone();
            let ctx_prog = ctx_clone.clone();

            let res = VideoExporter::export_workspace_with_settings(
                &ws_snapshot,
                &path_map,
                &elements_snapshot,
                &settings,
                &output_path,
                move |cur, tot, elapsed| {
                    let frac = (cur as f64 / tot.max(1) as f64).clamp(0.0, 1.0) as f32;
                    let pct = (frac * 100.0).round() as u32;
                    let fps = cur as f64 / elapsed.max(0.001);
                    let msg = format!("{}/{} frame ({}%) • {:.1} fps", cur, tot, pct, fps);
                    let _ = tx_prog.send(ExportEvent::Progress(msg, frac));
                    ctx_prog.request_repaint();
                },
            );

            let _ = tx.send(ExportEvent::Finished(res.map_err(|e| e.to_string())));
            ctx_clone.request_repaint();
        });
    }

    fn cancel_export(&mut self) {
        if !self.is_exporting {
            return;
        }
        rona_reel::request_export_cancel();
        let msg = "Membatalkan ekspor...".to_string();
        self.status_text = msg.clone();
        self.export_status = msg.clone();
        self.reel_ui.export_status = msg;
    }

    fn poll_ai_subtitle(&mut self, ctx: &egui::Context) {
        let mut finished = None;
        if let Some(rx) = &self.ai_subtitle_rx {
            if let Ok(res) = rx.try_recv() {
                finished = Some(res);
            }
        }
        if let Some(res) = finished {
            self.ai_subtitle_rx = None;
            match res {
                Ok((words, max_words, style, replace_existing)) => {
                    if !words.is_empty() {
                        self.workspace.push_undo("Buat Subtitle AI");
                    }
                    let added = rona_reel::apply_caption_clips(
                        &mut self.workspace,
                        &words,
                        &style,
                        max_words,
                        replace_existing,
                    );
                    if added > 0 {
                        let cur_t = self.workspace.current_time;
                        self.render_current_frame(ctx, cur_t);
                    }
                    ctx.data_mut(|d| d.remove::<String>(egui::Id::unique("rona_ai_subtitle_error")));
                    self.status_text = format!("Subtitle AI berhasil dibuat ({added} klip)");
                }
                Err(err) => {
                    let msg = format!("Subtitle AI gagal: {err}");
                    ctx.data_mut(|d| {
                        d.insert_temp(egui::Id::unique("rona_ai_subtitle_error"), msg.clone());
                    });
                    self.status_text = msg;
                }
            }
        }
        ctx.data_mut(|d| {
            d.insert_temp(
                egui::Id::unique("rona_ai_subtitle_busy"),
                self.ai_subtitle_rx.is_some(),
            );
            d.insert_temp(
                egui::Id::unique("rona_ai_subtitle_active"),
                self.app_settings.is_stt_active(),
            );
        });
    }

    fn poll_export(&mut self) {
        let mut finished = false;
        if let Some(rx) = &self.export_rx {
            while let Ok(ev) = rx.try_recv() {
                match ev {
                    ExportEvent::Progress(msg, frac) => {
                        self.status_text = msg.clone();
                        self.export_status = msg.clone();
                        self.reel_ui.export_status = msg;
                        self.reel_ui.export_progress_pct = frac;
                    }
                    ExportEvent::Finished(res) => {
                        self.is_exporting = false;
                        self.reel_ui.export_in_progress = false;
                        finished = true;
                        match res {
                            Ok(stats) => {
                                let summary = format!(
                                    "Selesai! {} frame ({:.1} fps) via {}",
                                    stats.total_frames, stats.fps, stats.encoder_used
                                );
                                self.status_text = summary.clone();
                                self.export_status = summary.clone();
                                self.reel_ui.export_status = summary;
                                self.reel_ui.export_progress_pct = 1.0;
                            }
                            Err(e) => {
                                let msg = if e.contains("dibatalkan") {
                                    self.reel_ui.export_progress_pct = 0.0;
                                    "Ekspor dibatalkan.".to_string()
                                } else {
                                    format!("Gagal: {}", e)
                                };
                                self.status_text = msg.clone();
                                self.export_status = msg.clone();
                                self.reel_ui.export_status = msg;
                            }
                        }
                    }
                }
            }
        }
        if finished {
            self.export_rx = None;
        }
    }

    fn tick_playback(&mut self, ctx: &egui::Context) {
        if !self.workspace.is_playing {
            self.preview_worker.pause_streams();
            self.last_play_tick = Instant::now();
            return;
        }

        let dt = self.last_play_tick.elapsed().as_secs_f64().min(0.1);
        self.last_play_tick = Instant::now();

        let mut cur = self.workspace.current_time + dt;
        let dur = self.workspace.duration();

        if cur >= dur {
            if self.workspace.is_looping {
                cur = 0.0;
                self.preview_worker.stop_stream();
                self.audio_player.stop_all();
            } else {
                cur = dur;
                self.workspace.is_playing = false;
                self.preview_worker.stop_stream();
                self.audio_player.stop_all();
            }
        }
        self.workspace.current_time = cur;

        self.audio_player.sync(
            self.workspace.is_playing,
            cur,
            &self.workspace,
            &self.assets,
        );

        if self.workspace.is_playing {
            let eval_root = self.resolved_reel_root(cur).into_owned();
            if rona_reel::find_active_video_clip_in(&eval_root, cur).is_none() {
                let ov_clips = self.collect_active_overlay_video_clips(&eval_root, cur);
                if !ov_clips.is_empty() {
                    let mut ov_wanted = Vec::with_capacity(ov_clips.len());
                    for (ov_cid, ov_aid, ov_st, ov_spd) in ov_clips {
                        if let Some(ov_asset) = self.assets.get(&ov_aid) {
                            if ov_asset.kind == AssetKind::Video {
                                ov_wanted.push((
                                    ov_cid,
                                    ov_asset.source_path.clone(),
                                    ov_st,
                                    ov_spd,
                                ));
                            }
                        }
                    }
                    let (pw, ph, fps) =
                        preview_dims_for_canvas(self.workspace.root.canvas.as_ref());
                    self.preview_worker.sync_streams(ctx, &ov_wanted, fps, pw, ph);
                }
            }
            if !self.try_render_transition_pair(ctx, cur) {
                self.preview_prev_texture = None;
                self.preview_prev_tex_key = None;
                if let Some((clip, src_time)) = rona_reel::find_active_video_clip_in(&eval_root, cur) {
                    if let Some(asset_id) = rona_reel::clip_asset_id(clip) {
                        if let Some(asset) = self.assets.get(&asset_id).cloned() {
                            if asset.kind == AssetKind::Video && !rona_reel::clip_reversed(clip) {
                                let spd = rona_reel::clip_speed(clip);
                                let mut wanted = vec![(clip.id, asset.source_path.clone(), src_time, spd)];
                                // Pre-warm stream klip berikutnya saat mendekati transisi/cut
                                if let Some(track) = eval_root.children.iter().find(|t| rona_reel::track_kind(t) == rona_reel::TrackKind::Video) {
                                    let cur_end = clip.timing.start + rona_reel::clip_duration(clip);
                                    if cur_end - cur <= 1.0 {
                                        if let Some(next_clip) = track.children.iter().find(|c| {
                                            c.id != clip.id
                                                && matches!(c.body, rona_core::RonaBody::Video { .. })
                                                && c.timing.start >= clip.timing.start
                                                && c.timing.start <= cur_end + 0.5
                                                && !rona_reel::clip_reversed(c)
                                        }) {
                                            if let Some(naid) = rona_reel::clip_asset_id(next_clip) {
                                                if let Some(nasset) = self.assets.get(&naid) {
                                                    if nasset.kind == AssetKind::Video {
                                                        wanted.push((
                                                            next_clip.id,
                                                            nasset.source_path.clone(),
                                                            rona_reel::clip_in_point(next_clip).max(0.0),
                                                            rona_reel::clip_speed(next_clip),
                                                        ));
                                                    }
                                                }
                                            }
                                        }
                                    }
                                }
                                for (ov_cid, ov_aid, ov_st, ov_spd) in self.collect_active_overlay_video_clips(&eval_root, cur) {
                                    if let Some(ov_asset) = self.assets.get(&ov_aid) {
                                        if ov_asset.kind == AssetKind::Video {
                                            wanted.push((
                                                ov_cid,
                                                ov_asset.source_path.clone(),
                                                ov_st,
                                                ov_spd,
                                            ));
                                        }
                                    }
                                }
                                let (pw, ph, fps) =
                                    preview_dims_for_canvas(self.workspace.root.canvas.as_ref());
                                self.preview_worker.sync_streams(ctx, &wanted, fps, pw, ph);
                                let bucket = (src_time * fps as f64).round() as i64;
                                if let Some((b_hit, cached)) = self
                                    .preview_worker
                                    .cache
                                    .get_nearest(&asset.source_path, bucket, pw, ph)
                                    .or_else(|| {
                                        self.preview_worker.cache.get_nearest_within(
                                            &asset.source_path,
                                            bucket,
                                            pw,
                                            ph,
                                            16,
                                        )
                                    })
                                {
                                    let clip_owned = clip.clone();
                                    self.apply_cached_frame_to_preview(
                                        ctx,
                                        &clip_owned,
                                        &asset,
                                        cur,
                                        b_hit,
                                        pw,
                                        ph,
                                        &cached,
                                    );
                                }
                            } else {
                                self.preview_worker.stop_stream();
                                let (pw, ph, fps) =
                                    preview_dims_for_canvas(self.workspace.root.canvas.as_ref());
                                let req_t = if asset.kind == AssetKind::Image { 0.0 } else { src_time };
                                if let Some((b_hit, bytes)) = self
                                    .preview_worker
                                    .request_for_slot(&asset.source_path, req_t, fps, pw, ph, true)
                                {
                                    let clip_owned = clip.clone();
                                    self.apply_cached_frame_to_preview(
                                        ctx,
                                        &clip_owned,
                                        &asset,
                                        cur,
                                        b_hit,
                                        pw,
                                        ph,
                                        &bytes,
                                    );
                                }
                            }
                        }
                    }
                } else {
                    self.preview_worker.stop_stream();
                }
            }
            self.refresh_overlay_video_frames(&eval_root, cur);
        }

        ctx.request_repaint_after(Duration::from_millis(16));
    }

    fn handle_forma_actions(&mut self, ctx: &egui::Context, actions: FormaActions) {
        if actions.go_home {
            self.active_tool = ActiveTool::Launcher;
        }
        if actions.undo && self.forma_workspace.undo() {
            self.status_text = "Perubahan Forma diurungkan".into();
        }
        if actions.redo && self.forma_workspace.redo() {
            self.status_text = "Perubahan Forma diulangi".into();
        }
        if actions.new_project {
            self.forma_workspace = FormaWorkspace::default();
            self.forma_project_path = None;
            self.status_text = "Proyek Forma baru dibuat".into();
        }
        if let Some(name) = actions.rename_project {
            self.forma_workspace.root.name = name;
        }
        if actions.refresh_projects {
            self.project_library.reload_recent();
            self.project_library.refresh_library();
            self.status_text = format!(
                "Pustaka proyek disegarkan ({} berkas)",
                self.project_library.library.len()
            );
        }
        if let Some(tpl_id) = actions.apply_template {
            if self.forma_workspace.apply_template(&tpl_id) {
                self.status_text = "Template Forma diterapkan".into();
            }
        }
        if let Some(pal_id) = actions.apply_palette {
            if self.forma_workspace.apply_palette(pal_id) {
                self.status_text = "Palet warna diterapkan".into();
            }
        }
        if actions.import_media {
            self.import_forma_images(ctx);
        }
        if actions.paste_media {
            match crate::components::clipboard_media::read_clipboard_media() {
                Ok(crate::components::clipboard_media::ClipboardMediaPayload::ImageFile(p)) => {
                    self.start_media_import(ctx, vec![p]);
                }
                Ok(crate::components::clipboard_media::ClipboardMediaPayload::Svg(svg)) => {
                    match rona_forma::svg_to_rona(&svg, "Tempelan SVG") {
                        Ok(node) => {
                            self.forma_workspace.push_undo_labeled("Tempel SVG");
                            self.forma_workspace.add_layer(node);
                            self.status_text = "SVG dari clipboard berhasil ditambahkan ke kanvas.".into();
                        }
                        Err(e) => self.status_text = e,
                    }
                }
                Ok(_) => {
                    self.status_text = "Clipboard tidak berisi gambar untuk Forma.".into();
                }
                Err(e) => self.status_text = e,
            }
        }
        if let Some((key, kinds)) = actions.pick_input_image {
            if let Some(path) = crate::components::input::pick_asset_file_dialog(&kinds) {
                let path_str = path.to_string_lossy().into_owned();
                self.start_media_import(ctx, vec![path]);
                self.forma_workspace.push_undo_labeled("Ubah Gambar Konten");
                self.forma_workspace
                    .set_input_value(key, serde_json::Value::String(path_str));
            }
        }
        if let Some(key) = actions.paste_input_image {
            match crate::components::clipboard_media::read_clipboard_media() {
                Ok(crate::components::clipboard_media::ClipboardMediaPayload::ImageFile(path)) => {
                    let path_str = path.to_string_lossy().into_owned();
                    self.start_media_import(ctx, vec![path]);
                    self.forma_workspace.push_undo_labeled("Tempel Gambar Konten");
                    self.forma_workspace
                        .set_input_value(key, serde_json::Value::String(path_str));
                    self.status_text = "Gambar dari clipboard berhasil ditempel.".into();
                }
                Ok(_) => {
                    self.status_text = "Clipboard tidak berisi gambar raster.".into();
                }
                Err(e) => self.status_text = e,
            }
        }
        if actions.import_vector_file {
            if let Some(path) = rfd::FileDialog::new()
                .set_title("Impor SVG ke Bentuk Forma")
                .add_filter("SVG", &["svg"])
                .pick_file()
            {
                let stem = crate::components::clipboard_media::clipboard_file_stem(&path);
                match std::fs::read_to_string(&path) {
                    Ok(content) => match rona_forma::svg_to_rona(&content, stem) {
                        Ok(node) => {
                            self.forma_workspace.push_undo_labeled("Impor SVG");
                            self.forma_workspace.add_layer(node);
                            self.status_text = format!("SVG berhasil diimpor: {}", path.display());
                        }
                        Err(e) => self.status_text = e,
                    },
                    Err(e) => self.status_text = format!("Gagal membaca file SVG: {e}"),
                }
            }
        }
        if actions.paste_vector_clipboard {
            match crate::components::clipboard_media::read_clipboard_media() {
                Ok(crate::components::clipboard_media::ClipboardMediaPayload::Svg(svg)) => {
                    match rona_forma::svg_to_rona(&svg, "Tempelan SVG") {
                        Ok(node) => {
                            self.forma_workspace.push_undo_labeled("Tempel SVG");
                            self.forma_workspace.add_layer(node);
                            self.status_text = "SVG dari clipboard berhasil diimpor ke kanvas.".into();
                        }
                        Err(e) => self.status_text = e,
                    }
                }
                Ok(crate::components::clipboard_media::ClipboardMediaPayload::ImageFile(p)) => {
                    self.start_media_import(ctx, vec![p]);
                    self.status_text = "Gambar dari clipboard ditambahkan ke Aset.".into();
                }
                Ok(_) => {
                    self.status_text = "Clipboard tidak berisi SVG.".into();
                }
                Err(e) => self.status_text = e,
            }
        }
        if let Some((name, w, h, hex, rad)) = actions.add_rect {
            self.forma_workspace.push_undo_labeled("Tambah Bentuk");
            self.forma_workspace
                .add_layer(rona_forma::new_rect_layer(name, w, h, hex, rad));
        }
        if let Some((name, diam, hex)) = actions.add_circle {
            self.forma_workspace.push_undo_labeled("Tambah Lingkaran");
            self.forma_workspace
                .add_layer(rona_forma::new_circle_layer(name, diam, hex));
        }
        if let Some((name, sides, diam, hex)) = actions.add_polygon {
            self.forma_workspace.push_undo_labeled("Tambah Poligon");
            self.forma_workspace
                .add_layer(rona_forma::new_polygon_layer(name, sides, diam, hex));
        }
        if let Some((name, d, cx, cy, w, h, fill_hex, stroke_hex, stroke_w)) = actions.add_path {
            self.forma_workspace.push_undo_labeled("Gambar Path");
            let layer = rona_core::Rona::new(
                rona_core::RonaKind::Layer,
                name,
                rona_core::RonaBody::Path {
                    d: rona_core::Bindable::Static(d),
                    fill: fill_hex.map(|hex| rona_core::Bindable::Static(rona_core::Paint::Solid(hex))),
                    stroke: Some(rona_core::StrokeSpec {
                        paint: rona_core::Paint::Solid(stroke_hex),
                        width: stroke_w,
                        line_cap: rona_core::LineCap::Round,
                        line_join: rona_core::LineJoin::Round,
                        ..Default::default()
                    }),
                    trim_start: 0.0,
                    trim_end: 1.0,
                    trim_offset: 0.0,
                    fill_rule: rona_core::FillRule::NonZero,
                },
            )
            .with_placement(rona_core::RonaPlacement {
                x: cx,
                y: cy,
                width: Some(w),
                height: Some(h),
                ..Default::default()
            });
            self.forma_workspace.add_layer(layer);
        }
        if let Some((name, text, size, hex, weight)) = actions.add_text {
            self.forma_workspace.push_undo_labeled("Tambah Teks");
            self.forma_workspace
                .add_layer(rona_forma::new_text_layer(name, text, size, hex, weight));
        }
        if let Some(pkg) = actions.add_text_preset {
            self.forma_workspace.push_undo_labeled("Tambah Teks");
            let (pw, _ph) = self
                .forma_workspace
                .active_page()
                .map(|p| {
                    let (w, h, _) = rona_forma::page_spec(p);
                    (w as f32, h as f32)
                })
                .unwrap_or((1080.0, 1080.0));
            let mut layer = pkg.root.clone_with_new_ids();
            layer.kind = rona_core::RonaKind::Text;
            layer.name = pkg.manifest.name.clone();
            layer.timing = Default::default();
            layer.anim = Default::default();
            layer.placement.x = 0.0;
            layer.placement.y = 0.0;
            layer.placement.anchor_x = 0.5;
            layer.placement.anchor_y = 0.5;
            layer.placement.width = Some((pw * 0.8).clamp(320.0, 860.0));
            self.forma_workspace.add_layer(layer);
        }
        if let Some(asset_id) = actions.add_image {
            if let Some(asset) = self.assets.get(&asset_id) {
                self.forma_workspace.push_undo();
                let w = (asset.metadata.width as f32).clamp(120.0, 640.0);
                let aspect =
                    asset.metadata.height.max(1) as f32 / asset.metadata.width.max(1) as f32;
                self.forma_workspace.add_layer(rona_forma::new_image_layer(
                    asset.name.clone(),
                    asset_id,
                    w,
                    w * aspect,
                ));
            }
        }
        if let Some(el_id) = actions.add_element {
            if let Some(el) = self
                .reel_ui
                .elements
                .iter()
                .find(|e| e.manifest.id == el_id)
            {
                self.forma_workspace.push_undo();
                self.forma_workspace
                    .add_layer(rona_forma::new_element_layer(
                        el.manifest.name.clone(),
                        el_id,
                        320.0,
                    ));
            }
        }
        if let Some(lid) = actions.select_layer {
            self.forma_workspace.select_single(lid);
        }
        if let Some(lid) = actions.toggle_select_layer {
            self.forma_workspace.toggle_select(lid);
        }
        if let Some(ids) = actions.select_layers {
            self.forma_workspace.select_layers(ids);
        }
        if actions.deselect_layer {
            self.forma_workspace.clear_selection();
        }
        if let Some(batch) = actions.transform_layers_batch {
            if !batch.is_empty() {
                self.forma_workspace
                    .push_undo_coalesced("Transformasi Multi-Lapisan", "multi_tf");
                if let Some(page) = self.forma_workspace.active_page_mut() {
                    for (lid, x, y, sx, sy, rot) in batch {
                        if let Some(layer) = page.children.iter_mut().find(|l| l.id == lid) {
                            layer.placement.x = x;
                            layer.placement.y = y;
                            layer.placement.scale_x = sx;
                            layer.placement.scale_y = sy;
                            layer.placement.rotation_deg = rot;
                        }
                    }
                }
            }
        }
        if let Some((lid, x, y)) = actions.move_layer_pos {
            let changed = self
                .forma_workspace
                .active_page()
                .and_then(|p| p.children.iter().find(|l| l.id == lid))
                .is_some_and(|l| (l.placement.x - x).abs() > 1e-4 || (l.placement.y - y).abs() > 1e-4);
            if changed {
                self.forma_workspace
                    .push_undo_coalesced("Geser Lapisan", &format!("move_{lid}"));
                if let Some(page) = self.forma_workspace.active_page_mut() {
                    if let Some(layer) = page.children.iter_mut().find(|l| l.id == lid) {
                        layer.placement.x = x;
                        layer.placement.y = y;
                    }
                }
            }
        }
        if let Some((lid, sx, sy)) = actions.resize_layer {
            let changed = self
                .forma_workspace
                .active_page()
                .and_then(|p| p.children.iter().find(|l| l.id == lid))
                .is_some_and(|l| {
                    (l.placement.scale_x - sx).abs() > 1e-4
                        || (l.placement.scale_y - sy).abs() > 1e-4
                });
            if changed {
                self.forma_workspace
                    .push_undo_coalesced("Ubah Skala", &format!("scale_{lid}"));
                if let Some(page) = self.forma_workspace.active_page_mut() {
                    if let Some(layer) = page.children.iter_mut().find(|l| l.id == lid) {
                        layer.placement.scale_x = sx;
                        layer.placement.scale_y = sy;
                    }
                }
            }
        }
        if let Some((lid, w_opt, h_opt)) = actions.set_layer_geometry_size {
            self.forma_workspace
                .push_undo_coalesced("Ubah Ukuran", &format!("size_{lid}"));
            self.forma_workspace
                .set_layer_geometry_size(lid, w_opt, h_opt);
        }
        if let Some((lid, d, cx, cy, w, h)) = actions.update_path_layer {
            self.forma_workspace
                .push_undo_coalesced("Edit Path", &format!("path_{lid}"));
            if let Some(page) = self.forma_workspace.active_page_mut() {
                if let Some(layer) = page.children.iter_mut().find(|l| l.id == lid) {
                    let prev_fill = match &layer.body {
                        rona_core::RonaBody::Path { fill, .. }
                        | rona_core::RonaBody::Rect { fill, .. }
                        | rona_core::RonaBody::Circle { fill, .. }
                        | rona_core::RonaBody::Ellipse { fill, .. }
                        | rona_core::RonaBody::Polygon { fill, .. } => fill.clone(),
                        _ => None,
                    };
                    let prev_stroke = match &layer.body {
                        rona_core::RonaBody::Path { stroke, .. }
                        | rona_core::RonaBody::Rect { stroke, .. }
                        | rona_core::RonaBody::Circle { stroke, .. }
                        | rona_core::RonaBody::Ellipse { stroke, .. }
                        | rona_core::RonaBody::Polygon { stroke, .. } => stroke.clone(),
                        _ => None,
                    };
                    let (trim_start, trim_end, trim_offset, fill_rule) = match &layer.body {
                        rona_core::RonaBody::Path {
                            trim_start,
                            trim_end,
                            trim_offset,
                            fill_rule,
                            ..
                        } => (*trim_start, *trim_end, *trim_offset, *fill_rule),
                        _ => (0.0, 1.0, 0.0, rona_core::FillRule::NonZero),
                    };
                    layer.body = rona_core::RonaBody::Path {
                        d: rona_core::Bindable::Static(d),
                        fill: prev_fill,
                        stroke: prev_stroke,
                        trim_start,
                        trim_end,
                        trim_offset,
                        fill_rule,
                    };
                    layer.placement.x = cx;
                    layer.placement.y = cy;
                    layer.placement.width = Some(w);
                    layer.placement.height = Some(h);
                    layer.placement.scale_x = 1.0;
                    layer.placement.scale_y = 1.0;
                    layer.placement.rotation_deg = 0.0;
                }
            }
        }
        if let Some(ids) = actions.group_layers {
            if ids.len() >= 2 {
                self.forma_workspace.push_undo_labeled("Grupkan Lapisan");
                self.forma_workspace.group_layers(&ids);
            }
        }
        if let Some(gid) = actions.ungroup_layer {
            self.forma_workspace.push_undo_labeled("Pisahkan Grup");
            self.forma_workspace.ungroup_layer(gid);
        }
        if let Some(lid) = actions.duplicate_layer {
            self.forma_workspace.push_undo_labeled("Gandakan Lapisan");
            self.forma_workspace.duplicate_layer(lid);
        }
        if let Some(ids) = actions.duplicate_layers {
            if !ids.is_empty() {
                self.forma_workspace.push_undo_labeled("Gandakan Lapisan");
                self.forma_workspace.duplicate_layers(&ids);
            }
        }
        if let Some(lid) = actions.delete_layer {
            self.forma_workspace.push_undo_labeled("Hapus Lapisan");
            self.forma_workspace.delete_layer(lid);
        }
        if let Some(ids) = actions.delete_layers {
            if !ids.is_empty() {
                self.forma_workspace.push_undo_labeled("Hapus Lapisan");
                self.forma_workspace.delete_layers(&ids);
            }
        }
        if let Some((lid, delta)) = actions.reorder_layer {
            self.forma_workspace.push_undo_labeled("Urutkan Lapisan");
            self.forma_workspace.move_layer_order(lid, delta);
        }
        if let Some((lid, gid)) = actions.add_layer_to_group {
            self.forma_workspace.push_undo_labeled("Masukkan ke Grup");
            self.forma_workspace.add_layer_to_group(lid, gid);
        }
        if let Some((lid, mid)) = actions.clip_layer_to_mask {
            self.forma_workspace.push_undo_labeled("Masukkan ke Clipping Mask");
            self.forma_workspace.clip_layer_to_mask(lid, mid);
        }
        if let Some(lid) = actions.toggle_layer_visible {
            self.forma_workspace.push_undo();
            self.forma_workspace.toggle_layer_visible(lid);
        }
        if let Some((lid, fill_hex, opacity, rot, corner_rad, stroke_opt)) =
            actions.update_layer_style
        {
            self.forma_workspace
                .push_undo_coalesced("Ubah Gaya", &format!("style_{lid}"));
            if let Some(page) = self.forma_workspace.active_page_mut() {
                if let Some(layer) = page.children.iter_mut().find(|l| l.id == lid) {
                    if let Some(hex) = fill_hex {
                        rona_forma::set_layer_fill_hex(layer, &hex);
                    }
                    if let Some(op) = opacity {
                        layer.style.opacity = op.clamp(0.0, 1.0);
                    }
                    if let Some(r) = rot {
                        layer.placement.rotation_deg = r;
                    }
                    if let Some(rad) = corner_rad {
                        if let rona_core::RonaBody::Rect {
                            ref mut corner_radius,
                            ..
                        } = layer.body
                        {
                            *corner_radius = [rad; 4];
                        }
                    }
                    if let Some(st) = stroke_opt {
                        let spec = st.map(|(hex, w)| rona_core::StrokeSpec {
                            paint: rona_core::Paint::Solid(hex),
                            width: w,
                            ..Default::default()
                        });
                        rona_forma::set_layer_stroke(layer, spec);
                    }
                }
            }
        }
        if let Some((lid, txt, ff, fsize, fw, italic, align)) = actions.update_text_layer {
            self.forma_workspace.push_undo();
            if let Some(page) = self.forma_workspace.active_page_mut() {
                if let Some(layer) = page.children.iter_mut().find(|l| l.id == lid) {
                    if let rona_core::RonaBody::Text(ref mut doc) = layer.body {
                        doc.set_plain_text(txt);
                        doc.font_family = ff.clone();
                        doc.font_size = fsize;
                        doc.font_weight = fw;
                        doc.italic = italic;
                        doc.align = align;
                    }
                }
            }
            if !self
                .forma_workspace
                .root
                .fonts
                .iter()
                .any(|f| f.family == ff)
            {
                self.forma_workspace.root.fonts.push(rona_core::FontSpec {
                    family: ff,
                    rel_path: String::new(),
                    weight: fw,
                    italic,
                });
            }
        }
        if let Some((lid, doc)) = actions.update_text_doc {
            let ff = doc.font_family.clone();
            let fw = doc.font_weight;
            let italic = doc.italic;
            self.forma_workspace
                .push_undo_coalesced("Ubah Teks", &format!("text_{lid}"));
            if let Some(page) = self.forma_workspace.active_page_mut() {
                if let Some(layer) = page.children.iter_mut().find(|l| l.id == lid) {
                    layer.body = rona_core::RonaBody::Text(doc);
                }
            }
            if !self
                .forma_workspace
                .root
                .fonts
                .iter()
                .any(|f| f.family == ff)
            {
                self.forma_workspace.root.fonts.push(rona_core::FontSpec {
                    family: ff,
                    rel_path: String::new(),
                    weight: fw,
                    italic,
                });
            }
        }
        if let Some((lid, pl)) = actions.set_layer_placement {
            self.forma_workspace
                .push_undo_coalesced("Ubah Transformasi", &format!("place_{lid}"));
            if let Some(page) = self.forma_workspace.active_page_mut() {
                if let Some(layer) = page.children.iter_mut().find(|l| l.id == lid) {
                    layer.placement = pl;
                }
            }
        }
        if let Some((lid, clip_content, masks)) = actions.set_layer_masks {
            self.forma_workspace.push_undo_labeled("Ubah Mask");
            if let Some(page) = self.forma_workspace.active_page_mut() {
                if let Some(layer) = page.children.iter_mut().find(|l| l.id == lid) {
                    layer.style.clip_content = clip_content;
                    layer.style.masks = masks;
                }
            }
            self.forma_workspace.sync_active_clipping_masks();
        }
        if let Some(lid) = actions.toggle_clipping_mask {
            self.forma_workspace.push_undo_labeled("Clipping Mask");
            self.forma_workspace.toggle_clipping_mask(lid);
        }
        if let Some(ids) = actions.mask_layers {
            if ids.len() >= 2 {
                self.forma_workspace.push_undo_labeled("Clipping Mask Multi-Objek");
                self.forma_workspace.mask_selected_layers(&ids);
            }
        }
        if let Some((lid, fill_paint, opacity, blend, corner_rad, crop)) =
            actions.set_layer_appearance
        {
            self.forma_workspace
                .push_undo_coalesced("Ubah Tampilan", &format!("appear_{lid}"));
            if let Some(page) = self.forma_workspace.active_page_mut() {
                if let Some(layer) = page.children.iter_mut().find(|l| l.id == lid) {
                    if let Some(paint) = fill_paint {
                        match &mut layer.body {
                            rona_core::RonaBody::Rect { fill, .. }
                            | rona_core::RonaBody::Circle { fill, .. }
                            | rona_core::RonaBody::Ellipse { fill, .. }
                            | rona_core::RonaBody::Polygon { fill, .. }
                            | rona_core::RonaBody::Path { fill, .. } => {
                                *fill = Some(rona_core::Bindable::Static(paint));
                            }
                            rona_core::RonaBody::Text(doc) => {
                                doc.fill = paint;
                            }
                            _ => {}
                        }
                    }
                    layer.style.opacity = opacity.clamp(0.0, 1.0);
                    layer.style.blend_mode = blend;
                    layer.style.corner_radius = corner_rad;
                    layer.style.crop = crop;
                    match &mut layer.body {
                        rona_core::RonaBody::Rect { corner_radius, .. }
                        | rona_core::RonaBody::Image { corner_radius, .. } => {
                            *corner_radius = corner_rad;
                        }
                        _ => {}
                    }
                }
            }
        }
        if let Some((lid, ds, is_sh, st)) = actions.set_layer_shadows_stroke {
            self.forma_workspace.push_undo_labeled("Ubah Bayangan & Garis");
            if let Some(page) = self.forma_workspace.active_page_mut() {
                if let Some(layer) = page.children.iter_mut().find(|l| l.id == lid) {
                    layer.style.drop_shadows = ds.into_iter().collect();
                    layer.style.inner_shadows = is_sh.into_iter().collect();
                    match &mut layer.body {
                        rona_core::RonaBody::Rect { .. }
                        | rona_core::RonaBody::Circle { .. }
                        | rona_core::RonaBody::Ellipse { .. }
                        | rona_core::RonaBody::Polygon { .. }
                        | rona_core::RonaBody::Path { .. }
                        | rona_core::RonaBody::Text(_) => {
                            rona_forma::set_layer_stroke(layer, st);
                        }
                        _ => {
                            layer.style.strokes = st.into_iter().collect();
                        }
                    }
                }
            }
        }
        if let Some((lid, radius)) = actions.set_layer_blur {
            self.forma_workspace
                .push_undo_coalesced("Ubah Blur", &format!("blur_{lid}"));
            if let Some(page) = self.forma_workspace.active_page_mut() {
                if let Some(layer) = page.children.iter_mut().find(|l| l.id == lid) {
                    layer
                        .style
                        .filters
                        .retain(|f| !matches!(f, rona_core::FilterEffect::Blur { .. }));
                    if radius > 0.05 {
                        layer
                            .style
                            .filters
                            .push(rona_core::FilterEffect::Blur { radius });
                    }
                }
            }
        }
        if let Some((lid, adj)) = actions.set_layer_color_adjust {
            self.forma_workspace
                .push_undo_coalesced("Sesuaikan Warna", &format!("color_{lid}"));
            if let Some(page) = self.forma_workspace.active_page_mut() {
                if let Some(layer) = page.children.iter_mut().find(|l| l.id == lid) {
                    layer
                        .style
                        .set_color_adjust(if adj.is_neutral() { None } else { Some(adj) });
                }
            }
        }
        if let Some((lid, name, visible, locked)) = actions.set_layer_meta {
            self.forma_workspace.push_undo();
            if let Some(page) = self.forma_workspace.active_page_mut() {
                if let Some(layer) = page.children.iter_mut().find(|l| l.id == lid) {
                    layer.name = name;
                    layer.visible = visible;
                    layer.locked = locked;
                }
            }
        }
        if let Some(name) = actions.set_page_name {
            self.forma_workspace.push_undo();
            if let Some(page) = self.forma_workspace.active_page_mut() {
                page.name = name;
            }
        }
        if let Some(script_opt) = actions.set_project_script {
            self.forma_workspace.root.script = script_opt;
        }
        if actions.run_script_init {
            self.forma_workspace.push_undo();
            if let Ok(res) = rona_core::run_script_init_force(&mut self.forma_workspace.root) {
                if res.ran {
                    for def in &self.forma_workspace.root.inputs {
                        self.forma_workspace
                            .input_values
                            .entry(def.key.clone())
                            .or_insert_with(|| def.default_value.clone());
                    }
                }
            }
        }
        if actions.toggle_snap {
            self.forma_workspace.snap_enabled = !self.forma_workspace.snap_enabled;
        }
        if let Some((key, val)) = actions.set_forma_input {
            self.forma_workspace.set_input_value(key, val);
        }
        if let Some((w, h, bg)) = actions.set_page_spec {
            self.forma_workspace.push_undo();
            self.forma_workspace.set_page_spec(w, h, bg);
        }
        if let Some(idx) = actions.select_page {
            if idx < self.forma_workspace.pages().len() {
                self.forma_workspace.active_page_idx = idx;
                self.forma_workspace.selected_layer_id = None;
            }
        }
        if actions.add_page {
            self.forma_workspace.push_undo();
            let n = self.forma_workspace.pages().len() + 1;
            let (w, h, bg) = self
                .forma_workspace
                .active_page()
                .map(|p| {
                    let (w, h, b) = rona_forma::page_spec(p);
                    (w, h, b.to_string())
                })
                .unwrap_or((1080, 1080, "#18181c".to_string()));
            self.forma_workspace
                .add_page(format!("Halaman #{}", n), w, h, bg);
        }
        if actions.duplicate_page {
            self.forma_workspace.push_undo();
            self.forma_workspace.duplicate_active_page();
        }
        if let Some(idx) = actions.delete_page {
            self.forma_workspace.push_undo();
            self.forma_workspace.delete_page(idx);
        }
        if actions.save_rona {
            self.save_forma_project(false, vec![rona_core::RonaTarget::from_static("forma")]);
        }
        if actions.save_rona_as {
            self.save_forma_project(true, vec![rona_core::RonaTarget::from_static("forma")]);
        }
        if actions.save_rona_universal {
            self.save_forma_project(true, Vec::new());
        }
        if actions.open_rona {
            let default_dir = rona_core::default_rona_dir();
            if let Some(path) = rfd::FileDialog::new()
                .set_title("Buka Proyek")
                .set_directory(&default_dir)
                .add_filter("Rona File", &["rona"])
                .pick_file()
            {
                self.open_rona_project_auto(ctx, path, ActiveTool::Forma);
            }
        }
        if let Some(path) = actions.open_rona_path {
            self.open_rona_project_auto(ctx, path, ActiveTool::Forma);
        }
        if actions.run_export {
            let settings = self.forma_ui.export_settings;
            let path_map: HashMap<Uuid, PathBuf> = self
                .assets
                .iter()
                .map(|(id, asset)| (*id, asset.source_path.clone()))
                .collect();
            match settings.scope {
                rona_forma::FormaExportScope::ActivePage => {
                    let ext = settings.format.extension();
                    let label = settings.format.label();
                    let default_name = format!("{}.{}", self.forma_workspace.root.name, ext);
                    if let Some(path) = rfd::FileDialog::new()
                        .set_file_name(&default_name)
                        .add_filter(label, &[ext])
                        .save_file()
                    {
                        match rona_forma::export_page_to_path(
                            &self.forma_workspace,
                            self.forma_workspace.active_page_idx,
                            settings,
                            &path_map,
                            &self.reel_ui.elements,
                            &path,
                        ) {
                            Ok((w, h)) => {
                                self.status_text = format!(
                                    "Diekspor {} ({}×{}) ke {:?}",
                                    label,
                                    w,
                                    h,
                                    path.file_name().unwrap_or_default()
                                );
                            }
                            Err(e) => self.status_text = format!("Gagal ekspor {label}: {e}"),
                        }
                    }
                }
                rona_forma::FormaExportScope::AllPages => {
                    if let Some(dir) = rfd::FileDialog::new()
                        .set_title("Pilih folder tujuan ekspor semua halaman")
                        .pick_folder()
                    {
                        match rona_forma::export_all_pages_to_dir(
                            &self.forma_workspace,
                            settings,
                            &path_map,
                            &self.reel_ui.elements,
                            &dir,
                        ) {
                            Ok(paths) => {
                                self.status_text = format!(
                                    "{} halaman berhasil diekspor ({}) ke {:?}",
                                    paths.len(),
                                    settings.format.label(),
                                    dir.file_name().unwrap_or_default()
                                );
                            }
                            Err(e) => self.status_text = format!("Gagal ekspor semua halaman: {e}"),
                        }
                    }
                }
            }
        }
        if actions.export_png {
            if let Some(path) = rfd::FileDialog::new()
                .set_file_name("forma_banner.png")
                .add_filter("PNG Image", &["png"])
                .save_file()
            {
                let path_map: HashMap<Uuid, PathBuf> = self
                    .assets
                    .iter()
                    .map(|(id, asset)| (*id, asset.source_path.clone()))
                    .collect();
                match rona_forma::export_active_page_png(
                    &self.forma_workspace,
                    &path_map,
                    &self.reel_ui.elements,
                    &path,
                ) {
                    Ok((w, h)) => {
                        self.status_text = format!("PNG {}×{} berhasil diekspor", w, h);
                    }
                    Err(e) => {
                        self.status_text = format!("Gagal ekspor PNG: {e}");
                    }
                }
            }
        }
    }

    #[allow(dead_code)]
    fn show_desktop_sidebar(&mut self, ui: &mut egui::Ui) {
        let resp = egui::Panel::left("main_sidebar")
            .exact_size(232.0)
            .resizable(false)
            .show_separator_line(false)
            .frame(
                egui::Frame::NONE
                    .fill(theme::SIDEBAR)
                    .inner_margin(egui::Margin::symmetric(16, 22)),
            )
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    let (badge_rect, _) =
                        ui.allocate_exact_size(egui::vec2(26.0, 26.0), egui::Sense::hover());
                    ui.painter().rect_filled(
                        badge_rect,
                        egui::CornerRadius::same(theme::RADIUS_MD),
                        theme::PRIMARY,
                    );
                    let icon_rect = egui::Rect::from_center_size(badge_rect.center(), egui::vec2(16.0, 16.0));
                    Icon::Rona
                        .image(16.0, theme::PRIMARY_FOREGROUND)
                        .paint_at(ui, icon_rect);
                    ui.add_space(4.0);
                    ui.label(
                        egui::RichText::new("Evetry Rona")
                            .size(15.0)
                            .strong()
                            .color(theme::FOREGROUND),
                    );
                });

                ui.add_space(18.0);

                for item in NAV_ITEMS {
                    if item.id == ActiveTool::Forma {
                        ui.add_space(14.0);
                        ui.label(
                            egui::RichText::new("APLIKASI")
                                .size(11.0)
                                .strong()
                                .color(theme::SUBTLE_FOREGROUND),
                        );
                        ui.add_space(4.0);
                    }

                    let active = self.active_tool == item.id;
                    let fill = if active {
                        theme::ACCENT_ACTIVE
                    } else {
                        egui::Color32::TRANSPARENT
                    };
                    let tint = if active {
                        theme::REEL_INK
                    } else {
                        theme::MUTED_FOREGROUND
                    };
                    let text_color = if active {
                        egui::Color32::WHITE
                    } else {
                        egui::Color32::from_rgb(0xa1, 0xa1, 0xaa)
                    };

                    let btn = egui::Button::image_and_text(
                        item.icon.image(18.0, tint),
                        egui::RichText::new(item.label).size(13.0).color(text_color),
                    )
                    .fill(fill)
                    .stroke(egui::Stroke::NONE)
                    .min_size(egui::vec2(ui.available_width(), 38.0))
                    .corner_radius(egui::CornerRadius::same(theme::RADIUS_MD));

                    if ui.add(btn).clicked() {
                        self.active_tool = item.id;
                    }
                }

                // Footer Versi Native v0.1.0 di bagian bawah sidebar
                ui.with_layout(egui::Layout::bottom_up(egui::Align::Min), |ui| {
                    ui.horizontal(|ui| {
                        ui.label(
                            egui::RichText::new("Versi Native")
                                .size(10.0)
                                .color(theme::SUBTLE_FOREGROUND),
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.label(
                                egui::RichText::new("v0.1.0")
                                    .size(10.0)
                                    .color(theme::SUBTLE_FOREGROUND),
                            );
                        });
                    });
                    ui.add_space(8.0);
                    ui.separator();
                });
            });
        theme::draw_panel_border(ui.ctx(), &resp.response, theme::EdgeSide::Right);
    }

    fn show_global_topbar(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        let resp = egui::Panel::top("global_topbar")
            .exact_size(48.0)
            .show_separator_line(false)
            .frame(
                egui::Frame::NONE
                    .fill(theme::SIDEBAR)
                    .inner_margin(egui::Margin {
                        left: 16,
                        right: 10,
                        top: 6,
                        bottom: 6,
                    }),
            )
            .show(ui, |ui| {
                components::header::attach_titlebar_drag(ui, "global_topbar_drag");
                ui.horizontal_centered(|ui| {
                    ui.add(Icon::Rona.image(18.0, theme::FOREGROUND));
                    ui.add_space(4.0);
                    if ui
                        .add(
                            egui::Label::new(
                                egui::RichText::new("Rona")
                                    .size(13.5)
                                    .strong()
                                    .color(theme::FOREGROUND),
                            )
                            .sense(egui::Sense::click()),
                        )
                        .clicked()
                    {
                        self.active_tool = ActiveTool::Launcher;
                    }
                    ui.label(
                        egui::RichText::new("/")
                            .size(13.0)
                            .color(theme::SUBTLE_FOREGROUND),
                    );
                    ui.label(
                        egui::RichText::new(self.active_tool.studio_title())
                            .size(13.0)
                            .color(theme::MUTED_FOREGROUND),
                    );

                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        components::header::window_controls(ui);
                        if icon_text_button(
                            ui,
                            Icon::Import,
                            "Impor Proyek",
                            false,
                            ButtonSize::Medium,
                        )
                        .clicked()
                        {
                            if let Some(path) = rfd::FileDialog::new()
                                .set_title("Impor Proyek")
                                .add_filter("Rona Project", &["rona"])
                                .pick_file()
                            {
                                let is_forma = rona_core::load_rona(&path)
                                    .map(|pkg| {
                                        pkg.manifest
                                            .targets
                                            .contains(&rona_core::RonaTarget::from_static("forma"))
                                            && !pkg
                                                .manifest
                                                .targets
                                                .contains(&rona_core::RonaTarget::from_static("reel"))
                                    })
                                    .unwrap_or(false);
                                if is_forma {
                                    match FormaWorkspace::load_rona(&path) {
                                        Ok(ws) => {
                                            self.forma_workspace = ws;
                                            let root_clone = self.forma_workspace.root.clone();
                                            self.repopulate_assets_from_rona(&ctx, &root_clone);
                                            self.active_tool = ActiveTool::Forma;
                                            self.status_text = format!(
                                                "Proyek Forma '{}' dibuka",
                                                self.forma_workspace.root.name
                                            );
                                        }
                                        Err(e) => {
                                            self.status_text =
                                                format!("Gagal membuka proyek: {e}");
                                        }
                                    }
                                } else {
                                    match ReelWorkspace::load_rona(&path) {
                                        Ok(ws) => {
                                            self.reset_preview_and_audio();
                                            self.workspace = ws;
                                            let root_clone = self.workspace.root.clone();
                                            self.repopulate_assets_from_rona(&ctx, &root_clone);
                                            self.active_tool = ActiveTool::Reel;
                                            let cur_t = self.workspace.current_time;
                                            self.render_current_frame(&ctx, cur_t);
                                            self.status_text = format!(
                                                "Proyek '{}' dibuka",
                                                self.workspace.root.name
                                            );
                                        }
                                        Err(e) => {
                                            self.status_text =
                                                format!("Gagal membuka proyek: {e}");
                                        }
                                    }
                                }
                            }
                        }

                        if !self.status_text.is_empty() {
                            egui::Frame::NONE
                                .fill(theme::CARD_HOVER)
                                .corner_radius(egui::CornerRadius::same(theme::RADIUS_SM))
                                .inner_margin(egui::Margin::symmetric(8, 4))
                                .show(ui, |ui| {
                                    ui.label(
                                        egui::RichText::new(&self.status_text)
                                            .size(12.0)
                                            .color(egui::Color32::from_rgb(0xd4, 0xd4, 0xd8)),
                                    );
                                });
                        }
                    });
                });
            });
        theme::draw_panel_border(&ctx, &resp.response, theme::EdgeSide::Bottom);
    }
}

impl RonaApp {
    /// Sinkronkan daftar aset ter-import (`self.assets`) ke `rona_core::set_project_assets`
    /// agar `rona.asset.list()` dan `rona.asset("nama")` langsung mengenali aset sebelum jadi node.
    fn sync_script_project_assets(&mut self) {
        use std::hash::{Hash, Hasher};
        let mut keys: Vec<Uuid> = self.assets.keys().copied().collect();
        keys.sort();
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        keys.len().hash(&mut hasher);
        for id in &keys {
            id.hash(&mut hasher);
            if let Some(a) = self.assets.get(id) {
                a.name.hash(&mut hasher);
                a.metadata.width.hash(&mut hasher);
                a.metadata.height.hash(&mut hasher);
            }
        }
        let sig = hasher.finish();
        if sig == self.synced_script_assets_sig {
            return;
        }
        self.synced_script_assets_sig = sig;
        let list: Vec<rona_core::ScriptAssetInfo> = keys
            .iter()
            .filter_map(|id| self.assets.get(id))
            .map(|real| {
                let shared = MediaManager::to_shared_asset(real);
                rona_core::ScriptAssetInfo::from_shared_asset(&shared)
            })
            .collect();
        rona_core::set_project_assets(list);
    }

    fn handle_global_panel_toggles(&mut self, ctx: &egui::Context) {
        // Shortcut Ctrl+, (Pengaturan) dan Ctrl+K (Rona Assistant)
        // Penting: panggil egui_wants_keyboard_input() DI LUAR ctx.input(...) agar tidak deadlock RwLock.
        let wants_kb = ctx.egui_wants_keyboard_input();
        let (toggle_settings_key, toggle_assistant_key) = if wants_kb {
            (false, false)
        } else {
            ctx.input(|i| {
                (
                    i.modifiers.command && i.key_pressed(egui::Key::Comma),
                    i.modifiers.command && i.key_pressed(egui::Key::K),
                )
            })
        };
        let toggle_settings_btn = ctx.data_mut(|d| {
            d.remove_temp::<bool>(egui::Id::unique("rona_toggle_settings"))
                .unwrap_or(false)
        });
        let toggle_assistant_btn = ctx.data_mut(|d| {
            d.remove_temp::<bool>(egui::Id::unique("rona_toggle_assistant"))
                .unwrap_or(false)
        });

        let in_editor = matches!(self.active_tool, ActiveTool::Forma | ActiveTool::Reel);
        if !in_editor {
            self.assistant.open = false;
        }

        if toggle_settings_key || toggle_settings_btn {
            if self.settings_modal.open {
                self.settings_modal.open = false;
            } else {
                self.assistant.open = false;
                self.settings_modal.open_modal(&self.app_settings);
            }
        }
        if in_editor && (toggle_assistant_key || toggle_assistant_btn) {
            if self.assistant.open {
                self.assistant.open = false;
            } else {
                self.settings_modal.open = false;
                self.assistant.open = true;
            }
        }

        ctx.data_mut(|d| {
            d.insert_temp(egui::Id::unique("rona_in_editor"), in_editor);
            d.insert_temp(egui::Id::unique("rona_settings_open"), self.settings_modal.open);
            d.insert_temp(egui::Id::unique("rona_assistant_open"), self.assistant.open);
        });
    }

    fn apply_global_panel_outputs(
        &mut self,
        ctx: &egui::Context,
        assistant_out: components::assistant::AssistantUiOutput,
        settings_saved: bool,
    ) {
        if assistant_out.open_settings_requested {
            self.assistant.open = false;
            self.settings_modal.open_modal(&self.app_settings);
            self.settings_modal.active_tab = views::settings_view::SettingsTab::Ai;
        }
        if let Some(done) = assistant_out.completed {
            if done.mutated {
                match self.active_tool {
                    ActiveTool::Forma => {
                        self.forma_workspace.push_undo_labeled("Rona Assistant");
                        self.forma_workspace.root = done.updated_root;
                        let root_clone = self.forma_workspace.root.clone();
                        self.repopulate_assets_from_rona(ctx, &root_clone);
                    }
                    ActiveTool::Reel | ActiveTool::Launcher => {
                        self.workspace.push_undo("Rona Assistant");
                        self.workspace.root = done.updated_root;
                        let root_clone = self.workspace.root.clone();
                        self.repopulate_assets_from_rona(ctx, &root_clone);
                        let cur_t = self.workspace.current_time;
                        self.render_current_frame(ctx, cur_t);
                    }
                }
                if !done.generated_assets.is_empty() {
                    self.status_text = format!(
                        "Rona Assistant selesai ({} aset AI ditambahkan)",
                        done.generated_assets.len()
                    );
                } else {
                    self.status_text = "Perubahan Rona Assistant diterapkan (Ctrl+Z untuk Undo)".into();
                }
            }
        }
        if settings_saved {
            self.status_text = "Pengaturan disimpan".into();
        }
    }

}

impl eframe::App for RonaApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        components::header::handle_frameless_resize(&ctx);
        self.poll_import(&ctx);
        self.sync_script_project_assets();
        self.poll_preview(&ctx);
        self.poll_export();
        self.poll_ai_subtitle(&ctx);
        if self.active_tool == ActiveTool::Reel {
            self.tick_playback(&ctx);
        } else if self.workspace.is_playing {
            self.workspace.is_playing = false;
            self.preview_worker.stop_stream();
            self.audio_player.stop_all();
        }

        // Publikasikan peta path aset & buffer preview aktif ke egui::Context agar monitor & canvas Forma selalu sinkron
        let asset_paths_arc: Arc<HashMap<Uuid, PathBuf>> = Arc::new(
            self.assets
                .iter()
                .map(|(id, asset)| (*id, asset.source_path.clone()))
                .collect(),
        );
        ctx.data_mut(|d| {
            d.insert_temp(egui::Id::unique("rona_asset_paths"), Arc::clone(&asset_paths_arc));
            d.insert_temp(egui::Id::unique("rona_preview_rgba"), self.preview_rgba.clone());
            d.insert_temp(egui::Id::unique("rona_raw_preview_frame"), self.raw_preview_frame.clone());
            d.insert_temp(egui::Id::unique("rona_raw_overlay_frames"), Arc::new(self.raw_overlay_frames.clone()));
            d.insert_temp(egui::Id::unique("rona_raw_transition_pair"), self.raw_transition_pair.clone());
            d.insert_temp(
                egui::Id::unique("rona_transition_gpu_rendered"),
                self.transition_gpu_rendered,
            );
            if let Some(ref gpu) = self.gpu_preview {
                d.insert_temp(egui::Id::unique("rona_zero_copy_gpu"), Arc::clone(gpu));
            }
        });

        self.handle_global_panel_toggles(&ctx);

        if self.active_tool == ActiveTool::Forma {
            let override_title = if self.settings_modal.open {
                Some("Pengaturan")
            } else if self.assistant.open {
                Some("Rona Assistant")
            } else {
                None
            };
            let mut override_close = false;
            let mut assistant_out = components::assistant::AssistantUiOutput {
                completed: if !self.assistant.open {
                    self.assistant.poll_worker()
                } else {
                    None
                },
                open_settings_requested: false,
            };
            let mut settings_saved = false;
            let actions = views::forma::show(
                ui,
                &self.status_text,
                &mut self.forma_ui,
                &self.forma_workspace,
                &self.reel_ui.media_items,
                &self.reel_ui.elements,
                self.forma_project_path.as_deref(),
                &self.project_library,
                override_title,
                &mut override_close,
                |ui| {
                    if self.settings_modal.open {
                        settings_saved = views::settings_view::show_panel_contents(
                            ui,
                            &mut self.settings_modal,
                            &mut self.app_settings,
                        );
                    } else if self.assistant.open {
                        assistant_out = components::assistant::show_panel_contents(
                            ui,
                            &mut self.assistant,
                            &self.forma_workspace.root,
                            "Forma",
                            &self.app_settings,
                        );
                    }
                },
            );
            if override_close {
                self.settings_modal.open = false;
                self.assistant.open = false;
            }
            self.handle_forma_actions(&ctx, actions);
            self.apply_global_panel_outputs(&ctx, assistant_out, settings_saved);
            return;
        }

        if self.active_tool == ActiveTool::Reel {
            let override_title = if self.settings_modal.open {
                Some("Pengaturan")
            } else if self.assistant.open {
                Some("Rona Assistant")
            } else {
                None
            };
            let mut override_close = false;
            let mut assistant_out = components::assistant::AssistantUiOutput {
                completed: if !self.assistant.open {
                    self.assistant.poll_worker()
                } else {
                    None
                },
                open_settings_requested: false,
            };
            let mut settings_saved = false;
            let actions = views::reel::show(
                ui,
                &self.workspace.root.name,
                &self.status_text,
                &self.export_status,
                self.is_exporting,
                &mut self.reel_ui,
                &self.workspace,
                self.preview_texture.as_ref(),
                self.preview_prev_texture.as_ref(),
                self.preview_bg_texture.as_ref(),
                self.reel_project_path.as_deref(),
                &self.project_library,
                override_title,
                &mut override_close,
                |ui| {
                    if self.settings_modal.open {
                        settings_saved = views::settings_view::show_panel_contents(
                            ui,
                            &mut self.settings_modal,
                            &mut self.app_settings,
                        );
                    } else if self.assistant.open {
                        assistant_out = components::assistant::show_panel_contents(
                            ui,
                            &mut self.assistant,
                            &self.workspace.root,
                            "Reel",
                            &self.app_settings,
                        );
                    }
                },
            );
            if override_close {
                self.settings_modal.open = false;
                self.assistant.open = false;
            }
            self.handle_reel_actions(&ctx, actions);
            self.apply_global_panel_outputs(&ctx, assistant_out, settings_saved);
            return;
        }

        self.show_global_topbar(ui);
        let assistant_out = components::assistant::AssistantUiOutput {
            completed: self.assistant.poll_worker(),
            open_settings_requested: false,
        };
        let settings_saved = views::settings_view::show_home_panel(
            ui,
            &mut self.settings_modal,
            &mut self.app_settings,
        );

        egui::CentralPanel::default()
            .frame(egui::Frame::NONE.fill(theme::BG))
            .show(ui, |ui| match self.active_tool {
                ActiveTool::Launcher => {
                    if let Some(act) = views::launcher::show(ui, &self.project_library) {
                        match act {
                            views::launcher::LauncherAction::OpenTool(tool) => {
                                self.active_tool = tool;
                            }
                            views::launcher::LauncherAction::NewDocument(tool) => {
                                match tool {
                                    ActiveTool::Forma => {
                                        self.forma_workspace = FormaWorkspace::default();
                                        self.forma_project_path = None;
                                        self.status_text = "Dokumen Forma baru dibuat".into();
                                    }
                                    ActiveTool::Reel => {
                                        self.reset_preview_and_audio();
                                        self.workspace = ReelWorkspace::default();
                                        self.reel_project_path = None;
                                        self.status_text = "Dokumen Reel baru dibuat".into();
                                    }
                                    ActiveTool::Launcher => {}
                                }
                                self.active_tool = tool;
                            }
                            views::launcher::LauncherAction::OpenProject(path) => {
                                self.open_rona_project_auto(&ctx, path, ActiveTool::Launcher);
                            }
                            views::launcher::LauncherAction::BrowseOpenProject => {
                                let default_dir = rona_core::default_rona_dir();
                                if let Some(path) = rfd::FileDialog::new()
                                    .set_title("Buka Proyek")
                                    .set_directory(&default_dir)
                                    .add_filter("Rona Project", &["rona"])
                                    .pick_file()
                                {
                                    self.open_rona_project_auto(&ctx, path, ActiveTool::Launcher);
                                }
                            }
                            views::launcher::LauncherAction::RemoveRecent(path) => {
                                self.project_library.remove_recent(&path);
                            }
                        }
                    }
                }
                ActiveTool::Forma => {}
                ActiveTool::Reel => {}
            });
        self.apply_global_panel_outputs(&ctx, assistant_out, settings_saved);
    }
}

fn fit_thumb_dims(w: u32, h: u32, max_side: u32) -> (u32, u32) {
    let w = w.max(1) as f32;
    let h = h.max(1) as f32;
    let scale = (max_side as f32 / w.max(h)).min(1.0);
    let tw = ((w * scale).round() as u32).max(2) & !1;
    let th = ((h * scale).round() as u32).max(2) & !1;
    (tw.max(2), th.max(2))
}

fn decode_media_thumb(
    path: &std::path::Path,
    kind: AssetKind,
    tw: u32,
    th: u32,
) -> Result<Vec<u8>, rona_media::MediaError> {
    if kind == AssetKind::Image {
        ThumbnailGenerator::generate_image_thumbnail_rgba(path, tw, th)
    } else {
        let backend = active_backend().ok_or_else(|| {
            rona_media::MediaError::BackendUnavailable("Tidak ada MediaBackend aktif".to_string())
        })?;
        backend.generate_thumbnail(path, 0.0, tw, th)
    }
}

/// Mengekstrak peak audio ringan (40 sampel/detik) untuk waveform di klip timeline:
/// fast-path pure-Rust via `rona-audio` (`symphonia`), lalu fallback ke `MediaBackend` (`rona-media`).
fn extract_audio_peaks(path: &std::path::Path) -> Vec<f32> {
    if let Some(peaks) = rona_audio::extract_waveform_peaks_fast(path, 40) {
        return peaks;
    }
    let Some(backend) = active_backend() else {
        return Vec::new();
    };
    let Ok(pcm) = backend.decode_audio_pcm(path, 8_000, 1) else {
        return Vec::new();
    };
    rona_audio::compute_waveform_peaks(&pcm.samples, pcm.sample_rate, pcm.channels, 40)
}

fn main() -> eframe::Result {
    tracing_subscriber::registry()
        .with(
            tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into()),
        )
        .with(tracing_subscriber::fmt::layer())
        .init();

    let cli_args: Vec<String> = std::env::args().collect();
    if cli_args.iter().any(|a| a == "--mcp-stdio") {
        let project_arg = cli_args
            .iter()
            .skip(1)
            .find(|a| !a.starts_with('-'))
            .map(PathBuf::from);
        let app_settings = settings::AppSettings::load();
        app_settings.apply_runtime_preferences();

        let root = if let Some(ref path) = project_arg {
            rona_core::load_rona(path)
                .map(|pkg| pkg.root)
                .unwrap_or_else(|e| {
                    eprintln!("Gagal memuat {}: {e}, membuat proyek baru.", path.display());
                    rona_mcp::RonaMcpSession::default_project("MCP Session", 1920, 1080, 30).root
                })
        } else {
            rona_mcp::RonaMcpSession::default_project("MCP Session", 1920, 1080, 30).root
        };

        let mut session = rona_mcp::RonaMcpSession::with_ai_registry(
            root,
            app_settings.build_ai_registry(),
        );
        session.asset_output_dir = Some(app_settings.generated_assets_dir());
        session.preferred_stt_provider = Some(app_settings.preferred_stt_provider_id().to_string());

        if let Err(e) = session.serve_stdio_with_path(project_arg.as_deref()) {
            eprintln!("Rona MCP stdio error: {e}");
        }
        return Ok(());
    }

    tracing::info!("Memulai Rona (egui) — Studio Kreatif & Otomasi Konten Native");
    let mcp_tools = RonaMcpServer::standard_tools();
    tracing::info!(
        "MCP Server siap dengan {} tools untuk integrasi AI",
        mcp_tools.len()
    );
    let _ = std::any::type_name::<rona_core::RonaPackage>();

    let mut viewport = egui::ViewportBuilder::default()
        .with_title("Evetry Rona")
        .with_decorations(false)
        .with_inner_size([1240.0, 780.0])
        .with_min_inner_size([960.0, 620.0]);
    if let Some(icon) = load_app_icon() {
        viewport = viewport.with_icon(icon);
    }

    let options = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };

    eframe::run_native(
        "Evetry Rona",
        options,
        Box::new(|cc| {
            egui_extras::install_image_loaders(&cc.egui_ctx);
            theme::apply_theme(&cc.egui_ctx);
            theme::register_text_fonts(&cc.egui_ctx);
            Ok(Box::new(RonaApp::new(cc)))
        }),
    )
}

fn load_app_icon() -> Option<egui::IconData> {
    let bytes = include_bytes!("../assets/rona-icon.png");
    let img = image::load_from_memory(bytes).ok()?.into_rgba8();
    let (width, height) = img.dimensions();
    Some(egui::IconData {
        rgba: img.into_raw(),
        width,
        height,
    })
}
