use crate::reel_command::ReelCommand;
use crate::state::{ActiveTool, ReelActions};
use rona_core::AssetKind;
use crate::RonaApp;
use eframe::egui;
use rona_reel::ReelWorkspace;
use std::time::Instant;
use uuid::Uuid;

impl RonaApp {
    pub(crate) fn handle_reel_actions(&mut self, ctx: &egui::Context, mut actions: ReelActions) {
        if let Some((key, kinds)) = actions.pick_project_asset.take() {
            if let Some(path) = crate::components::input::pick_asset_file_dialog(&kinds) {
                let path_str = path.to_string_lossy().into_owned();
                self.start_media_import(ctx, vec![path]);
                actions.set_project_input = Some((key, serde_json::Value::String(path_str)));
            }
        }
        if let Some(key) = actions.paste_project_asset.take() {
            match crate::components::clipboard_media::read_clipboard_media() {
                Ok(crate::components::clipboard_media::ClipboardMediaPayload::ImageFile(path)) => {
                    let path_str = path.to_string_lossy().into_owned();
                    self.start_media_import(ctx, vec![path]);
                    actions.set_project_input = Some((key, serde_json::Value::String(path_str)));
                    self.status_text = "Gambar dari clipboard berhasil ditempel.".into();
                }
                Ok(_) => {
                    self.status_text = "Clipboard tidak berisi gambar raster.".into();
                }
                Err(e) => self.status_text = e,
            }
        }
        if let Some((max_words, style, replace_existing, language)) = actions.auto_subtitle_ai.take() {
            self.start_ai_subtitle(ctx, max_words, style, replace_existing, language);
        }
        for cmd in actions.into_commands() {
            self.execute_reel_command(ctx, cmd);
        }
    }

    fn start_ai_subtitle(
        &mut self,
        ctx: &egui::Context,
        max_words: usize,
        style: rona_core::CaptionStyle,
        replace_existing: bool,
        editor_language: String,
    ) {
        if self.ai_subtitle_rx.is_some() {
            return;
        }
        if !self.app_settings.is_stt_active() {
            self.status_text = "Transcriber belum aktif — isi API Key di Pengaturan.".into();
            return;
        }
        // Cari file video/audio dari klip terpilih atau klip media pertama di timeline
        let selected_media = self
            .workspace
            .selected_clip_id
            .and_then(|id| self.workspace.find_clip(id))
            .and_then(|(_, clip)| match &clip.body {
                rona_core::RonaBody::Video { asset_id, .. }
                | rona_core::RonaBody::Audio { asset_id, .. } => asset_id
                    .as_ref()
                    .and_then(|aid| self.assets.get(aid))
                    .map(|a| (a.source_path.clone(), rona_reel::clip_duration(clip))),
                _ => None,
            });
        let fallback_media = selected_media.or_else(|| {
            self.workspace.tracks().iter().find_map(|tr| {
                tr.children.iter().find_map(|clip| match &clip.body {
                    rona_core::RonaBody::Video { asset_id, .. }
                    | rona_core::RonaBody::Audio { asset_id, .. } => asset_id
                        .as_ref()
                        .and_then(|aid| self.assets.get(aid))
                        .map(|a| (a.source_path.clone(), rona_reel::clip_duration(clip))),
                    _ => None,
                })
            })
        });

        let Some((audio_path, clip_dur)) = fallback_media else {
            self.status_text = "Tidak ada klip video/audio di timeline untuk ditranskripsi.".into();
            return;
        };

        let registry = self.app_settings.build_ai_registry();
        let provider_id = self.app_settings.preferred_stt_provider_id().to_string();
        let language = if !editor_language.trim().is_empty() {
            editor_language
        } else {
            self.app_settings.stt.language.clone()
        };
        let (tx, rx) = std::sync::mpsc::channel();
        self.ai_subtitle_rx = Some(rx);
        self.status_text = "Membuat subtitle dengan AI Transcriber...".into();
        let ctx_clone = ctx.clone();

        std::thread::spawn(move || {
            let req = rona_ai::AiRequest {
                capability: rona_ai::AiCapability::SpeechToText,
                provider_id: Some(provider_id),
                prompt: None,
                params: serde_json::json!({
                    "audio_path": audio_path.to_string_lossy(),
                    "language": if language.trim().is_empty() { "auto" } else { language.trim() },
                }),
                inputs: vec![rona_ai::AiMediaInput::FilePath(audio_path)],
            };
            let cancel = std::sync::atomic::AtomicBool::new(false);
            let res = registry
                .execute(&req, &cancel, &|_| {})
                .map_err(|e| e.to_string())
                .and_then(|out| match out {
                    rona_ai::AiOutput::Transcript { words, full_text } => {
                        let resolved_words: Vec<rona_core::WordTimestamp> = if !words.is_empty() {
                            words
                                .into_iter()
                                .map(|w| rona_core::WordTimestamp {
                                    word: w.word,
                                    start_sec: w.start_sec,
                                    end_sec: w.end_sec,
                                })
                                .collect()
                        } else if !full_text.trim().is_empty() {
                            rona_reel::parse_input_to_words(&full_text, 0.0, clip_dur.max(1.0))
                        } else {
                            Vec::new()
                        };
                        if resolved_words.is_empty() {
                            Err("Transkrip kosong (cek Response Mapping di Pengaturan > AI > Transcriber).".to_string())
                        } else {
                            Ok((resolved_words, max_words, style, replace_existing))
                        }
                    }
                    _ => Err("Provider tidak mengembalikan transkrip.".to_string()),
                });
            let _ = tx.send(res);
            ctx_clone.request_repaint();
        });
    }

    fn sync_ui_after_history_restore(&mut self) {
        self.reel_ui.transition_boundary = None;
        self.reel_ui.selected_clip_ids.clear();
        if let Some(mask_id) = self.reel_ui.selected_mask_id {
            let mask_still_exists = self
                .workspace
                .selected_clip_id
                .and_then(|cid| self.workspace.find_clip(cid))
                .is_some_and(|(_, clip)| {
                    clip.children
                        .iter()
                        .any(|ch| ch.id == mask_id)
                });
            if !mask_still_exists {
                self.reel_ui.selected_mask_id = None;
                self.reel_ui.mask_gizmo_active = false;
            }
        }
    }

    pub(crate) fn execute_reel_command(&mut self, ctx: &egui::Context, cmd: ReelCommand) {
        if let Some(spec) = cmd.undo_spec() {
            if let Some(key) = spec.coalesce_key {
                self.workspace.push_undo_coalesced(spec.label, &key);
            } else {
                self.workspace.push_undo(spec.label);
            }
        }
        match cmd {
            ReelCommand::Undo => {
                if let Some(label) = self.workspace.undo() {
                    self.sync_ui_after_history_restore();
                    self.status_text = format!("Diurungkan: {label}");
                    let cur_t = self.workspace.current_time;
                    self.render_current_frame(ctx, cur_t);
                }
            }
            ReelCommand::Redo => {
                if let Some(label) = self.workspace.redo() {
                    self.sync_ui_after_history_restore();
                    self.status_text = format!("Diulangi: {label}");
                    let cur_t = self.workspace.current_time;
                    self.render_current_frame(ctx, cur_t);
                }
            }
            ReelCommand::GoHome => {
                self.active_tool = ActiveTool::Launcher;
            }
            ReelCommand::ImportMedia => {
                self.import_media(ctx);
            }
            ReelCommand::PasteMedia => {
                match crate::components::clipboard_media::read_clipboard_media() {
                    Ok(crate::components::clipboard_media::ClipboardMediaPayload::ImageFile(p))
                    | Ok(crate::components::clipboard_media::ClipboardMediaPayload::MediaFile(p)) => {
                        self.start_media_import(ctx, vec![p]);
                    }
                    Ok(_) => {
                        self.status_text =
                            "Clipboard berisi vektor/JSON — tempel di Forma untuk mengimpor.".into();
                    }
                    Err(e) => {
                        self.status_text = e;
                    }
                }
            }
            ReelCommand::RefreshElements => {
                self.reel_ui.elements = rona_files::load_all_elements();
                self.status_text = format!("{} elemen dimuat", self.reel_ui.elements.len());
            }
            ReelCommand::ImportElementRnef => {
                if let Some(files) = rfd::FileDialog::new()
                    .set_title("Pilih File Elemen")
                    .add_filter("Rona File", &["rona"])
                    .pick_files()
                {
                    if let Some(dir) = rona_core::default_elements_dir() {
                        let _ = std::fs::create_dir_all(&dir);
                        for src in files {
                            if let Some(name) = src.file_name() {
                                let _ = std::fs::copy(&src, dir.join(name));
                            }
                        }
                    }
                    self.reel_ui.elements = rona_files::load_all_elements();
                    self.status_text = format!("{} elemen tersedia", self.reel_ui.elements.len());
                }
            }
            ReelCommand::AddElement(el_id) => {
                if let Some(el) = self
                    .reel_ui
                    .elements
                    .iter()
                    .find(|e| e.manifest.id == el_id)
                {
                    let dur = el.manifest.duration.unwrap_or(3.0).max(0.5);
                    let mut clip =
                        rona_reel::new_element_clip(el.manifest.name.clone(), el_id, dur);
                    clip.timing.start = self.workspace.current_time;
                    clip.style.opacity = el.root.style.opacity.clamp(0.0, 1.0);
                    let clip_id = clip.id;
                    let ov_idx = self.workspace.primary_overlay_track_idx().unwrap_or_else(|| self.workspace.add_track("Overlay", rona_reel::TrackKind::Text));
                    if let Some(track) = self.workspace.track_mut(ov_idx) {
                        track.children.push(clip);
                        self.workspace.recalculate_duration();
                        self.workspace.selected_track = ov_idx;
                        self.workspace.selected_clip_id = Some(clip_id);
                        self.status_text =
                            format!("Elemen '{}' ditambahkan ke timeline", el.manifest.name);
                    }
                }
            }
            ReelCommand::RemoveMediaAsset(asset_id) => {
                self.reel_ui.media_items.retain(|m| m.id != asset_id);
                self.assets.remove(&asset_id);
                if self.reel_ui.selected_media_id == Some(asset_id) {
                    self.reel_ui.selected_media_id = None;
                }
                self.status_text = "Media dihapus dari daftar".into();
            }
            ReelCommand::AddClipAsset(asset_id) => {
                if let Some(asset) = self.assets.get(&asset_id).cloned() {
                    let dur = asset.metadata.duration_seconds.max(3.0);
                    if self.reel_ui.add_media_as_overlay {
                        if asset.kind != AssetKind::Audio {
                            let ov_idx = self.workspace.primary_overlay_track_idx().unwrap_or_else(|| {
                                self.workspace.add_track("Overlay", rona_reel::TrackKind::Text)
                            });
                            let canvas = self.workspace.root.canvas.clone().unwrap_or_default();
                            let cw = canvas.width.max(1) as f32;
                            let ch = canvas.height.max(1) as f32;
                            let mw = (asset.metadata.width.max(1)) as f32;
                            let mh = (asset.metadata.height.max(1)) as f32;
                            let target_scale = (cw / mw).min(ch / mh);
                            let ow = (mw * target_scale).round().clamp(64.0, cw);
                            let oh = (mh * target_scale).round().clamp(64.0, ch);
                            let ox = ((cw - ow) * 0.5).round();
                            let oy = ((ch - oh) * 0.5).round();
                            let src_str = asset.source_path.to_string_lossy().into_owned();

                            let mut clip = if asset.kind == AssetKind::Image {
                                rona_core::Rona::new(
                                    asset.name.clone(),
                                    rona_core::RonaBody::Image {
                                        asset_id: Some(asset_id),
                                        src: rona_core::Bindable::Static(src_str),
                                        width: ow,
                                        height: oh,
                                        fit: rona_core::MediaFit::Contain,
                                        focal: rona_core::Vec2::new(0.5, 0.5),
                                    },
                                )
                            } else {
                                let mut vclip = rona_reel::new_video_clip(
                                    asset.name.clone(),
                                    Some(asset_id),
                                    dur,
                                );
                                if let rona_core::RonaBody::Video {
                                    src, width, height, ..
                                } = &mut vclip.body
                                {
                                    *src = rona_core::Bindable::Static(src_str);
                                    *width = ow;
                                    *height = oh;
                                }
                                vclip
                            };
                            clip.timing.start = self.workspace.current_time.max(0.0);
                            clip.timing.duration = Some(dur);
                            clip.placement.set_x_px(ox);
                            clip.placement.set_y_px(oy);
                            clip.placement.set_width_px(Some(ow));
                            clip.placement.set_height_px(Some(oh));
                            let clip_id = clip.id;
                            if let Some(track) = self.workspace.track_mut(ov_idx) {
                                track.children.push(clip);
                                self.workspace.recalculate_duration();
                                self.workspace.selected_track = ov_idx;
                                self.workspace.selected_clip_id = Some(clip_id);
                                self.status_text =
                                    format!("Overlay '{}' ditambahkan ke timeline", asset.name);
                            }
                            let t = self.workspace.current_time;
                            self.render_current_frame(ctx, t);
                        }
                    } else {
                        let (track_idx, clip) = if asset.kind == AssetKind::Audio {
                            let a_idx = self.workspace.primary_audio_track_idx().unwrap_or_else(|| {
                                self.workspace.add_track("Audio / Musik", rona_reel::TrackKind::Audio)
                            });
                            (
                                a_idx,
                                rona_reel::new_audio_clip(asset.name.clone(), Some(asset_id), dur),
                            )
                        } else {
                            let v_idx = self.workspace.primary_video_track_idx().unwrap_or_else(|| {
                                self.workspace.add_track("Video Utama", rona_reel::TrackKind::Video)
                            });
                            (
                                v_idx,
                                rona_reel::new_video_clip(asset.name.clone(), Some(asset_id), dur),
                            )
                        };
                        let clip_id = clip.id;
                        self.workspace.add_clip(track_idx, clip);
                        self.workspace.selected_clip_id = Some(clip_id);
                        self.status_text = format!("Klip '{}' ditambahkan ke timeline", asset.name);
                        let t = self.workspace.current_time;
                        self.render_current_frame(ctx, t);
                    }
                }
            }
            ReelCommand::SplitClip => {
                let cur_time = self.workspace.current_time;
                let track_idx = self.workspace.selected_track;
                let target = self
                    .workspace
                    .track(track_idx)
                    .and_then(|t| {
                        t.children
                            .iter()
                            .find(|c| rona_reel::clip_contains_time(c, cur_time))
                            .cloned()
                    })
                    .or_else(|| {
                        self.workspace
                            .find_active_video_clip(cur_time)
                            .map(|(c, _)| c.clone())
                    });
                if let Some(clip) = target {
                    let t_idx = if self
                        .workspace
                        .track(track_idx)
                        .is_some_and(|t| t.children.iter().any(|c| c.id == clip.id))
                    {
                        track_idx
                    } else {
                        self.workspace.primary_video_track_idx().unwrap_or(0)
                    };
                    match self.workspace.split_clip(t_idx, clip.id, cur_time) {
                        Ok((_l, r)) => {
                            self.workspace.selected_track = t_idx;
                            self.workspace.selected_clip_id = Some(r);
                            self.status_text =
                                format!("Klip dipisah menjadi 2 bagian pada {:.2}s", cur_time);
                        }
                        Err(e) => {
                            self.status_text = format!("Tidak dapat membagi klip: {}", e);
                        }
                    }
                } else {
                    self.status_text = "Arahkan scrubber ke dalam klip untuk membaginya".into();
                }
                self.render_current_frame(ctx, cur_time);
            }
            ReelCommand::DuplicateClip => {
                let cur_time = self.workspace.current_time;
                let multi_ids: Vec<Uuid> = self
                    .reel_ui
                    .selected_clip_ids
                    .iter()
                    .copied()
                    .filter(|id| self.workspace.find_clip(*id).is_some())
                    .collect();
                if multi_ids.len() > 1 {
                    let mut new_ids = Vec::new();
                    let mut last_track = self.workspace.selected_track;
                    for id in multi_ids {
                        if let Some((ti, _)) = self.workspace.find_clip(id) {
                            if let Some(nid) = self.workspace.duplicate_clip(ti, id) {
                                new_ids.push(nid);
                                last_track = ti;
                            }
                        }
                    }
                    if let Some(&first_new) = new_ids.first() {
                        self.workspace.selected_track = last_track;
                        self.workspace.selected_clip_id = Some(first_new);
                        self.reel_ui.selected_clip_ids = new_ids.clone();
                        self.status_text = format!("{} klip berhasil digandakan", new_ids.len());
                    }
                } else {
                    let target = self
                        .workspace
                        .selected_clip_id
                        .and_then(|id| {
                            let ti = self
                                .workspace
                                .find_clip(id)
                                .map(|(t, _)| t)
                                .unwrap_or(self.workspace.selected_track);
                            Some((ti, id))
                        })
                        .or_else(|| {
                            self.workspace
                                .find_active_video_clip(cur_time)
                                .map(|(c, _)| (1usize, c.id))
                        });
                    if let Some((track_idx, clip_id)) = target {
                        if let Some(new_id) = self.workspace.duplicate_clip(track_idx, clip_id) {
                            self.workspace.selected_track = track_idx;
                            self.workspace.selected_clip_id = Some(new_id);
                            self.reel_ui.selected_clip_ids = vec![new_id];
                            self.status_text = "Klip berhasil digandakan".into();
                        }
                    } else {
                        self.status_text = "Pilih klip yang ingin digandakan".into();
                    }
                }
            }
            ReelCommand::RemoveClip => {
                let cur_time = self.workspace.current_time;
                let mut targets: Vec<(usize, Uuid)> = self
                    .reel_ui
                    .selected_clip_ids
                    .iter()
                    .copied()
                    .filter_map(|id| self.workspace.find_clip(id).map(|(ti, _)| (ti, id)))
                    .collect();
                if targets.is_empty() {
                    if let Some(id) = self.workspace.selected_clip_id {
                        let ti = self
                            .workspace
                            .find_clip(id)
                            .map(|(t, _)| t)
                            .unwrap_or(self.workspace.selected_track);
                        targets.push((ti, id));
                    } else if let Some((c, _)) = self.workspace.find_active_video_clip(cur_time) {
                        targets.push((self.workspace.primary_video_track_idx().unwrap_or(1), c.id));
                    }
                }
                if !targets.is_empty() {
                    let mut removed_count = 0usize;
                    let mut reset_video = false;
                    for (track_idx, clip_id) in targets {
                        let was_active = self
                            .workspace
                            .find_clip(clip_id)
                            .is_some_and(|(_, c)| rona_reel::clip_contains_time(c, cur_time));
                        if self.reel_ui.active_compound_id == Some(clip_id) {
                            self.reel_ui.active_compound_id = None;
                        }
                        if self.workspace.delete_clip(track_idx, clip_id) {
                            removed_count += 1;
                            if was_active {
                                reset_video = true;
                            }
                        }
                    }
                    self.workspace.selected_clip_id = None;
                    self.reel_ui.selected_clip_ids.clear();
                    if removed_count > 0 {
                        if reset_video
                            || self
                                .workspace
                                .primary_video_track_idx()
                                .and_then(|i| self.workspace.track(i))
                                .is_none_or(|t| t.children.is_empty())
                            || self.workspace.find_active_video_clip(cur_time).is_none()
                        {
                            self.preview_texture = None;
                            self.preview_prev_texture = None;
                            self.preview_bg_texture = None;
                            self.preview_tex_key = None;
                            self.preview_prev_tex_key = None;
                            self.preview_bg_tex_key = None;
                            self.preview_rgba = None;
                            self.transition_gpu_rendered = false;
                            self.preview_worker.stop_stream();
                            self.audio_player.stop_all();
                        }
                        self.render_current_frame(ctx, cur_time);
                        self.status_text = if removed_count > 1 {
                            format!("{removed_count} klip dihapus dari timeline")
                        } else {
                            "Klip dihapus dari timeline".into()
                        };
                    }
                } else {
                    self.status_text = "Tidak ada klip terpilih untuk dihapus".into();
                }
            }
            ReelCommand::MoveClip { track_idx: t_idx, clip_id, new_start } => {
                if self.reel_ui.selected_clip_ids.len() > 1
                    && self.reel_ui.selected_clip_ids.contains(&clip_id)
                {
                    let old_start = self
                        .workspace
                        .find_clip(clip_id)
                        .map(|(_, c)| c.timing.start)
                        .unwrap_or(new_start);
                    let mut group: Vec<(usize, Uuid, f64)> = Vec::new();
                    for &sid in &self.reel_ui.selected_clip_ids {
                        if let Some((ti, c)) = self.workspace.find_clip(sid) {
                            group.push((ti, sid, c.timing.start));
                        }
                    }
                    let min_start = group
                        .iter()
                        .map(|(_, _, st)| *st)
                        .fold(f64::INFINITY, f64::min);
                    let delta = (new_start - old_start).max(-min_start);
                    for (ti, sid, st) in group {
                        self.workspace.move_clip(ti, sid, (st + delta).max(0.0));
                    }
                } else {
                    self.workspace.move_clip(t_idx, clip_id, new_start);
                }
                let cur_time = self.workspace.current_time;
                self.render_current_frame(ctx, cur_time);
            }
            ReelCommand::ReorderVideoClip { clip_id, target_idx } => {
                self.workspace.reorder_video_clip(clip_id, target_idx);
                let cur_time = self.workspace.current_time;
                self.render_current_frame(ctx, cur_time);
            }
            ReelCommand::TrimClip { track_idx: t_idx, clip_id, new_start, new_dur, new_in } => {
                self.workspace
                    .trim_clip(t_idx, clip_id, new_start, new_dur, new_in);
                let cur_time = self.workspace.current_time;
                self.render_current_frame(ctx, cur_time);
            }
            ReelCommand::TogglePlay => {
                let next = !self.workspace.is_playing;
                self.workspace.is_playing = next;
                if next && self.workspace.current_time >= self.workspace.duration() {
                    self.workspace.current_time = 0.0;
                }
                if !next {
                    self.audio_player.stop_all();
                    self.preview_worker.stop_stream();
                } else {
                    let cur_t = self.workspace.current_time;
                    self.render_current_frame(ctx, cur_t);
                }
                self.last_play_tick = Instant::now();
                self.status_text = if next {
                    "Memutar timeline...".into()
                } else {
                    "Pemutaran dijeda".into()
                };
            }
            ReelCommand::SkipStart => {
                self.audio_player.stop_all();
                self.preview_worker.stop_stream();
                self.workspace.current_time = 0.0;
                self.render_current_frame(ctx, 0.0);
            }
            ReelCommand::SkipEnd => {
                self.audio_player.stop_all();
                self.preview_worker.stop_stream();
                let dur = self.workspace.duration();
                self.workspace.current_time = dur;
                self.render_current_frame(ctx, dur);
            }
            ReelCommand::ToggleLoop => {
                self.workspace.is_looping = !self.workspace.is_looping;
            }
            ReelCommand::SeekTo(t) => {
                self.audio_player.stop_all();
                self.preview_worker.stop_stream();
                let bounded = t.clamp(0.0, self.workspace.duration());
                self.workspace.current_time = bounded;
                self.render_current_frame(ctx, bounded);
            }
            ReelCommand::SelectClip { track_idx, clip_idx: _clip_idx, clip_id } => {
                self.workspace.selected_track = track_idx;
                self.workspace.selected_clip_id = Some(clip_id);
                self.reel_ui.export_modal_open = false;
                let is_tr = self
                    .workspace
                    .find_clip(clip_id)
                    .is_some_and(|(_, c)| matches!(c.body, rona_core::RonaBody::Transition { .. }));
                if !is_tr {
                    self.reel_ui.transition_boundary = None;
                }
            }
            ReelCommand::DeselectClip => {
                self.workspace.selected_clip_id = None;
                self.reel_ui.transition_boundary = None;
            }
            ReelCommand::TransformClip { track_idx, clip_id, scale, pos_x, pos_y } => {
                let cur_t = self.workspace.current_time;
                if let Some(track) = self.workspace.track_mut(track_idx) {
                    if let Some(clip) = track.children.iter_mut().find(|c| c.id == clip_id) {
                        let old_tf = rona_reel::eval_clip_anim(clip, cur_t);
                        let s = scale.clamp(0.1, 5.0);
                        let sx = if clip.placement.scale.x < 0.0 { -s } else { s };
                        let sy = if clip.placement.scale.y < 0.0 { -s } else { s };
                        let dx = (pos_x - old_tf.x).abs() > 1e-3;
                        let dy = (pos_y - old_tf.y).abs() > 1e-3;
                        let dsx = (sx - old_tf.scale_x).abs() > 1e-4;
                        let dsy = (sy - old_tf.scale_y).abs() > 1e-4;
                        if dsx {
                            clip.placement.scale.x = sx;
                        }
                        if dsy {
                            clip.placement.scale.y = sy;
                        }
                        if dx {
                            clip.placement.set_x_px(pos_x);
                        }
                        if dy {
                            clip.placement.set_y_px(pos_y);
                        }
                        let dur = rona_reel::clip_duration(clip);
                        let local_t = (cur_t - clip.timing.start).clamp(0.0, dur);
                        if dx && rona_reel::has_prop_keyframes(clip, &rona_core::AnimProp::X) {
                            rona_reel::upsert_prop_keyframe(clip, local_t, rona_core::AnimProp::X, pos_x);
                        }
                        if dy && rona_reel::has_prop_keyframes(clip, &rona_core::AnimProp::Y) {
                            rona_reel::upsert_prop_keyframe(clip, local_t, rona_core::AnimProp::Y, pos_y);
                        }
                        if dsx && rona_reel::has_prop_keyframes(clip, &rona_core::AnimProp::ScaleX) {
                            rona_reel::upsert_prop_keyframe(clip, local_t, rona_core::AnimProp::ScaleX, sx);
                        }
                        if dsy && rona_reel::has_prop_keyframes(clip, &rona_core::AnimProp::ScaleY) {
                            rona_reel::upsert_prop_keyframe(clip, local_t, rona_core::AnimProp::ScaleY, sy);
                        }
                    }
                }
            }
            ReelCommand::UpdateClipProps { track_idx, clip_id, scale, pos_x, pos_y, opacity, volume, speed } => {
                let cur_t = self.workspace.current_time;
                if let Some(track) = self.workspace.track_mut(track_idx) {
                    if let Some(clip) = track.children.iter_mut().find(|c| c.id == clip_id) {
                        let s = scale.clamp(0.1, 5.0);
                        let sx = if clip.placement.scale.x < 0.0 { -s } else { s };
                        let sy = if clip.placement.scale.y < 0.0 { -s } else { s };
                        let op = opacity.clamp(0.0, 1.0);
                        clip.placement.scale = rona_core::Vec2::new(sx, sy);
                        clip.placement.set_x_px(pos_x);
                        clip.placement.set_y_px(pos_y);
                        clip.style.opacity = op;
                        rona_reel::set_clip_volume(clip, volume.clamp(0.0, 2.0));
                        let clamped_spd = speed.clamp(0.1, 8.0);
                        if rona_core::has_speed_ramp(&clip.anim) {
                            let local_t = (cur_t - clip.timing.start)
                                .clamp(0.0, rona_reel::clip_duration(clip));
                            rona_reel::upsert_prop_keyframe(
                                clip,
                                local_t,
                                rona_core::AnimProp::Speed,
                                clamped_spd as f32,
                            );
                        } else {
                            rona_reel::set_clip_speed(clip, clamped_spd);
                        }
                        let dur = rona_reel::clip_duration(clip);
                        let local_t = (cur_t - clip.timing.start).clamp(0.0, dur);
                        if rona_reel::has_prop_keyframes(clip, &rona_core::AnimProp::X) {
                            rona_reel::upsert_prop_keyframe(clip, local_t, rona_core::AnimProp::X, pos_x);
                        }
                        if rona_reel::has_prop_keyframes(clip, &rona_core::AnimProp::Y) {
                            rona_reel::upsert_prop_keyframe(clip, local_t, rona_core::AnimProp::Y, pos_y);
                        }
                        if rona_reel::has_prop_keyframes(clip, &rona_core::AnimProp::ScaleX) {
                            rona_reel::upsert_prop_keyframe(clip, local_t, rona_core::AnimProp::ScaleX, sx);
                        }
                        if rona_reel::has_prop_keyframes(clip, &rona_core::AnimProp::ScaleY) {
                            rona_reel::upsert_prop_keyframe(clip, local_t, rona_core::AnimProp::ScaleY, sy);
                        }
                        if rona_reel::has_prop_keyframes(clip, &rona_core::AnimProp::Opacity) {
                            rona_reel::upsert_prop_keyframe(clip, local_t, rona_core::AnimProp::Opacity, op);
                        }
                    }
                }
            }
            ReelCommand::SetClipInput { track_idx, clip_id, key, val } => {
                let cur_t = self.workspace.current_time;
                if let Some(track) = self.workspace.track_mut(track_idx) {
                    if let Some(clip) = track.children.iter_mut().find(|c| c.id == clip_id) {
                        if key == "color" && !clip.anim.keyframes.is_empty() {
                            if let Some(hex) = val.as_str() {
                                let dur = rona_reel::clip_duration(clip);
                                let local_t = (cur_t - clip.timing.start).clamp(0.0, dur);
                                rona_reel::upsert_clip_color_keyframe(clip, local_t, hex);
                            }
                        }
                        rona_reel::set_clip_input_value(clip, &key, val);
                    }
                }
                self.render_current_frame(ctx, cur_t);
            }
            ReelCommand::MoveKeyframe { track_idx, clip_id, kf_idx, new_local_time: new_t } => {
                let mut seek_target = None;
                if let Some(track) = self.workspace.track_mut(track_idx) {
                    if let Some(clip) = track.children.iter_mut().find(|c| c.id == clip_id) {
                        let dur = rona_reel::clip_duration(clip);
                        if let Some(kf) = clip.anim.keyframes.get_mut(kf_idx) {
                            let clamped = new_t.clamp(0.0, dur);
                            kf.time = clamped;
                            seek_target = Some(clip.timing.start + clamped);
                        }
                        clip.anim.keyframes.sort_by(|a, b| a.time.total_cmp(&b.time));
                    }
                }
                if let Some(st) = seek_target {
                    self.workspace.current_time = st;
                    self.render_current_frame(ctx, st);
                }
            }
            ReelCommand::ToggleClipFlags { track_idx, clip_id, muted, reversed } => {
                if let Some(track) = self.workspace.track_mut(track_idx) {
                    if let Some(clip) = track.children.iter_mut().find(|c| c.id == clip_id) {
                        rona_reel::set_clip_muted(clip, muted);
                        rona_reel::set_clip_reversed(clip, reversed);
                    }
                }
                let cur_t = self.workspace.current_time;
                self.render_current_frame(ctx, cur_t);
            }
            ReelCommand::SetClipRotation { track_idx, clip_id, rot_deg } => {
                let cur_t = self.workspace.current_time;
                if let Some(track) = self.workspace.track_mut(track_idx) {
                    if let Some(clip) = track.children.iter_mut().find(|c| c.id == clip_id) {
                        clip.placement.rotation = rot_deg;
                        if rona_reel::has_prop_keyframes(clip, &rona_core::AnimProp::RotationDeg) {
                            let dur = rona_reel::clip_duration(clip);
                            let local_t = (cur_t - clip.timing.start).clamp(0.0, dur);
                            rona_reel::upsert_prop_keyframe(
                                clip,
                                local_t,
                                rona_core::AnimProp::RotationDeg,
                                rot_deg,
                            );
                        }
                    }
                }
            }
            ReelCommand::SetKeyframeEasing { track_idx, clip_id, kf_time, easing } => {
                if let Some(track) = self.workspace.track_mut(track_idx) {
                    if let Some(clip) = track.children.iter_mut().find(|c| c.id == clip_id) {
                        rona_reel::set_keyframe_easing(clip, kf_time, easing);
                    }
                }
            }
            ReelCommand::TogglePropKeyframe { track_idx, clip_id, prop, value: val } => {
                let cur_t = self.workspace.current_time;
                if let Some(track) = self.workspace.track_mut(track_idx) {
                    if let Some(clip) = track.children.iter_mut().find(|c| c.id == clip_id) {
                        let local_t = (cur_t - clip.timing.start).max(0.0);
                        let is_scale_x = prop == rona_core::AnimProp::ScaleX;
                        let tf_now = rona_reel::eval_clip_anim(clip, cur_t);
                        rona_reel::toggle_clip_prop_keyframe(clip, local_t, prop, val);
                        if is_scale_x {
                            rona_reel::toggle_clip_prop_keyframe(
                                clip,
                                local_t,
                                rona_core::AnimProp::ScaleY,
                                tf_now.scale_y,
                            );
                        }
                    }
                }
                self.render_current_frame(ctx, cur_t);
            }
            ReelCommand::SetClipPlacement { track_idx, clip_id, placement } => {
                let cur_t = self.workspace.current_time;
                if let Some(track) = self.workspace.track_mut(track_idx) {
                    if let Some(clip) = track.children.iter_mut().find(|c| c.id == clip_id) {
                        let old_tf = rona_reel::eval_clip_anim(clip, cur_t);
                        let px = placement.x_px();
                        let py = placement.y_px();
                        let dx = (px - old_tf.x).abs() > 1e-3;
                        let dy = (py - old_tf.y).abs() > 1e-3;
                        let dsx = (placement.scale.x - old_tf.scale_x).abs() > 1e-4;
                        let dsy = (placement.scale.y - old_tf.scale_y).abs() > 1e-4;
                        let drot = (placement.rotation - old_tf.rotation_deg).abs() > 1e-3;
                        let dskx = (placement.skew.x - old_tf.skew_x).abs() > 1e-3;
                        let dsky = (placement.skew.y - old_tf.skew_y).abs() > 1e-3;
                        let dax = (placement.anchor.x - old_tf.anchor_x).abs() > 1e-4;
                        let day = (placement.anchor.y - old_tf.anchor_y).abs() > 1e-4;

                        if dx { clip.placement.x = placement.x; }
                        if dy { clip.placement.y = placement.y; }
                        if dsx { clip.placement.scale.x = placement.scale.x; }
                        if dsy { clip.placement.scale.y = placement.scale.y; }
                        if drot { clip.placement.rotation = placement.rotation; }
                        if dskx { clip.placement.skew.x = placement.skew.x; }
                        if dsky { clip.placement.skew.y = placement.skew.y; }
                        if dax { clip.placement.anchor.x = placement.anchor.x; }
                        if day { clip.placement.anchor.y = placement.anchor.y; }

                        let dur = rona_reel::clip_duration(clip);
                        let local_t = (cur_t - clip.timing.start).clamp(0.0, dur);
                        if dx && rona_reel::has_prop_keyframes(clip, &rona_core::AnimProp::X) {
                            rona_reel::upsert_prop_keyframe(clip, local_t, rona_core::AnimProp::X, px);
                        }
                        if dy && rona_reel::has_prop_keyframes(clip, &rona_core::AnimProp::Y) {
                            rona_reel::upsert_prop_keyframe(clip, local_t, rona_core::AnimProp::Y, py);
                        }
                        if dsx && rona_reel::has_prop_keyframes(clip, &rona_core::AnimProp::ScaleX) {
                            rona_reel::upsert_prop_keyframe(clip, local_t, rona_core::AnimProp::ScaleX, placement.scale.x);
                        }
                        if dsy && rona_reel::has_prop_keyframes(clip, &rona_core::AnimProp::ScaleY) {
                            rona_reel::upsert_prop_keyframe(clip, local_t, rona_core::AnimProp::ScaleY, placement.scale.y);
                        }
                        if drot && rona_reel::has_prop_keyframes(clip, &rona_core::AnimProp::RotationDeg) {
                            rona_reel::upsert_prop_keyframe(clip, local_t, rona_core::AnimProp::RotationDeg, placement.rotation);
                        }
                        if dskx && rona_reel::has_prop_keyframes(clip, &rona_core::AnimProp::SkewX) {
                            rona_reel::upsert_prop_keyframe(clip, local_t, rona_core::AnimProp::SkewX, placement.skew.x);
                        }
                        if dsky && rona_reel::has_prop_keyframes(clip, &rona_core::AnimProp::SkewY) {
                            rona_reel::upsert_prop_keyframe(clip, local_t, rona_core::AnimProp::SkewY, placement.skew.y);
                        }
                        if dax && rona_reel::has_prop_keyframes(clip, &rona_core::AnimProp::AnchorX) {
                            rona_reel::upsert_prop_keyframe(clip, local_t, rona_core::AnimProp::AnchorX, placement.anchor.x);
                        }
                        if day && rona_reel::has_prop_keyframes(clip, &rona_core::AnimProp::AnchorY) {
                            rona_reel::upsert_prop_keyframe(clip, local_t, rona_core::AnimProp::AnchorY, placement.anchor.y);
                        }
                    }
                }
                self.render_current_frame(ctx, cur_t);
            }
            ReelCommand::SetClipStyleProps { track_idx, clip_id, opacity, blend_mode, corner_radius, crop } => {
                let cur_t = self.workspace.current_time;
                if let Some(track) = self.workspace.track_mut(track_idx) {
                    if let Some(clip) = track.children.iter_mut().find(|c| c.id == clip_id) {
                        clip.style.opacity = opacity.clamp(0.0, 1.0);
                        clip.style.blend_mode = blend_mode;
                        clip.style.corners.radius = corner_radius;
                        clip.style.crop = crop;
                        if rona_reel::has_prop_keyframes(clip, &rona_core::AnimProp::Opacity) {
                            let dur = rona_reel::clip_duration(clip);
                            let local_t = (cur_t - clip.timing.start).clamp(0.0, dur);
                            rona_reel::upsert_prop_keyframe(
                                clip,
                                local_t,
                                rona_core::AnimProp::Opacity,
                                clip.style.opacity,
                            );
                        }
                    }
                }
                self.render_current_frame(ctx, cur_t);
            }
            ReelCommand::SetClipBlur { track_idx, clip_id, blur_radius } => {
                let cur_t = self.workspace.current_time;
                if let Some(track) = self.workspace.track_mut(track_idx) {
                    if let Some(clip) = track.children.iter_mut().find(|c| c.id == clip_id) {
                        clip.style
                            .filters
                            .retain(|f| !matches!(f, rona_core::FilterEffect::Blur { .. }));
                        if blur_radius > 0.05 {
                            clip.style
                                .filters
                                .push(rona_core::FilterEffect::Blur { radius: blur_radius });
                        }
                        if rona_reel::has_prop_keyframes(clip, &rona_core::AnimProp::Blur) {
                            let dur = rona_reel::clip_duration(clip);
                            let local_t = (cur_t - clip.timing.start).clamp(0.0, dur);
                            rona_reel::upsert_prop_keyframe(
                                clip,
                                local_t,
                                rona_core::AnimProp::Blur,
                                blur_radius,
                            );
                        }
                    }
                }
                self.render_current_frame(ctx, cur_t);
            }
            ReelCommand::AddClipMask { track_idx, clip_id, shape } => {
                let cur_t = self.workspace.current_time;
                let (cw, ch) = self
                    .workspace
                    .root
                    .canvas
                    .as_ref()
                    .map(|c| (c.width as f32, c.height as f32))
                    .unwrap_or((1080.0, 1920.0));
                if let Some(track) = self.workspace.track_mut(track_idx) {
                    if let Some(clip) = track.children.iter_mut().find(|c| c.id == clip_id) {
                        if shape != crate::state::MaskShapeKind::None {
                            let (mask_name, body, mask_corners) =
                                build_mask_shape_body(shape, cw, ch);
                            let mut mask_style = rona_core::RonaStyle {
                                corners: mask_corners,
                                ..Default::default()
                            };
                            mask_style.set_primary_fill(Some(rona_core::Bindable::Static(
                                rona_core::Paint::Solid("#ffffff".to_string()),
                            )));
                            let mask_node = rona_core::Rona::new(mask_name, body)
                                .with_style(mask_style)
                                .with_timing(rona_core::RonaTiming {
                                    start: 0.0,
                                    duration: clip.timing.duration,
                                    ..Default::default()
                                });
                            let mask_id = mask_node.id;
                            clip.children.push(mask_node);
                            clip.style.masks.push(rona_core::MaskSpec {
                                mask_node_id: Some(mask_id),
                                kind: rona_core::MaskKind::Alpha,
                                mode: rona_core::MaskCombineMode::Add,
                                feather: 0.0,
                                keep_mask_visible: false,
                            });
                            self.reel_ui.selected_mask_id = Some(mask_id);
                            self.reel_ui.mask_gizmo_active = true;
                            self.reel_ui.monitor_gizmo_active = false;
                        }
                    }
                }
                self.render_current_frame(ctx, cur_t);
            }
            ReelCommand::RemoveClipMask { track_idx, clip_id, mask_id } => {
                let cur_t = self.workspace.current_time;
                if let Some(track) = self.workspace.track_mut(track_idx) {
                    if let Some(clip) = track.children.iter_mut().find(|c| c.id == clip_id) {
                        clip.children.retain(|c| c.id != mask_id);
                        clip.style
                            .masks
                            .retain(|m| m.mask_node_id != Some(mask_id));
                        if self.reel_ui.selected_mask_id == Some(mask_id) {
                            self.reel_ui.selected_mask_id = clip
                                .children
                                .iter()
                                .find(|c| c.name.starts_with("__mask_"))
                                .map(|c| c.id);
                        }
                    }
                }
                self.render_current_frame(ctx, cur_t);
            }
            ReelCommand::SetClipMask(mp) => {
                let cur_t = self.workspace.current_time;
                let (cw, ch) = self
                    .workspace
                    .root
                    .canvas
                    .as_ref()
                    .map(|c| (c.width as f32, c.height as f32))
                    .unwrap_or((1080.0, 1920.0));
                if let Some(track) = self.workspace.track_mut(mp.track_idx) {
                    if let Some(clip) = track.children.iter_mut().find(|c| c.id == mp.clip_id) {
                        let target_id = mp.mask_id.or_else(|| {
                            clip.children
                                .iter()
                                .find(|c| c.name.starts_with("__mask_"))
                                .map(|c| c.id)
                        });

                        if mp.shape == crate::state::MaskShapeKind::None {
                            if let Some(tid) = target_id {
                                clip.children.retain(|c| c.id != tid);
                                clip.style.masks.retain(|m| m.mask_node_id != Some(tid));
                            } else {
                                clip.children.retain(|c| !c.name.starts_with("__mask_"));
                                clip.style.masks.clear();
                            }
                        } else {
                            let (mask_name, body, mask_corners) =
                                build_mask_shape_body(mp.shape, cw, ch);
                            let sx = (mp.width_pct / 100.0).clamp(0.05, 4.0);
                            let sy = (mp.height_pct / 100.0).clamp(0.05, 4.0);
                            let kind = mp.kind;
                            let white_fill = Some(rona_core::Bindable::Static(
                                rona_core::Paint::Solid("#ffffff".to_string()),
                            ));
                            let set_mask_blur = |style: &mut rona_core::RonaStyle, feather: f32| {
                                style
                                    .filters
                                    .retain(|f| !matches!(f, rona_core::FilterEffect::Blur { .. }));
                                let r = feather.max(0.0);
                                if r > 0.01 {
                                    style
                                        .filters
                                        .push(rona_core::FilterEffect::Blur { radius: r });
                                }
                            };
                            let resolved_id = if let Some(tid) = target_id {
                                let clip_dur = rona_reel::clip_duration(clip);
                                let local_t = (cur_t - clip.timing.start).clamp(0.0, clip_dur);
                                if let Some(node) = clip.children.iter_mut().find(|c| c.id == tid) {
                                    node.name = mask_name.to_string();
                                    node.body = body;
                                    node.placement.set_x_px(mp.x);
                                    node.placement.set_y_px(mp.y);
                                    node.placement.scale = rona_core::Vec2::new(sx, sy);
                                    node.placement.rotation = mp.rotation_deg;
                                    let op_clamped = mp.opacity.clamp(0.0, 1.0);
                                    node.style.opacity = op_clamped;
                                    node.style.set_primary_fill(white_fill);
                                    node.style.corners = mask_corners;
                                    set_mask_blur(&mut node.style, mp.feather);
                                    let mask_kf_pairs = [
                                        (rona_core::AnimProp::X, mp.x),
                                        (rona_core::AnimProp::Y, mp.y),
                                        (rona_core::AnimProp::ScaleX, sx),
                                        (rona_core::AnimProp::ScaleY, sy),
                                        (rona_core::AnimProp::RotationDeg, mp.rotation_deg),
                                        (rona_core::AnimProp::Blur, mp.feather.max(0.0)),
                                        (rona_core::AnimProp::Opacity, op_clamped),
                                    ];
                                    for (prop, val) in mask_kf_pairs {
                                        if rona_reel::has_prop_keyframes(node, &prop) {
                                            rona_reel::upsert_prop_keyframe(node, local_t, prop, val);
                                        }
                                    }
                                    tid
                                } else {
                                    let mut node = rona_core::Rona::new(mask_name, body);
                                    node.id = tid;
                                    node.placement.set_x_px(mp.x);
                                    node.placement.set_y_px(mp.y);
                                    node.placement.scale = rona_core::Vec2::new(sx, sy);
                                    node.placement.rotation = mp.rotation_deg;
                                    node.style.opacity = mp.opacity.clamp(0.0, 1.0);
                                    node.style.set_primary_fill(white_fill);
                                    node.style.corners = mask_corners;
                                    set_mask_blur(&mut node.style, mp.feather);
                                    node.timing.duration = clip.timing.duration;
                                    clip.children.push(node);
                                    tid
                                }
                            } else {
                                let mut mask_style = rona_core::RonaStyle {
                                    opacity: mp.opacity.clamp(0.0, 1.0),
                                    corners: mask_corners,
                                    ..Default::default()
                                };
                                mask_style.set_primary_fill(white_fill);
                                set_mask_blur(&mut mask_style, mp.feather);
                                let mut mask_pl = rona_core::RonaPlacement::at(mp.x, mp.y);
                                mask_pl.scale = rona_core::Vec2::new(sx, sy);
                                mask_pl.rotation = mp.rotation_deg;
                                let mask_node = rona_core::Rona::new(mask_name, body)
                                    .with_placement(mask_pl)
                                    .with_style(mask_style)
                                    .with_timing(rona_core::RonaTiming {
                                        start: 0.0,
                                        duration: clip.timing.duration,
                                        ..Default::default()
                                    });
                                let id = mask_node.id;
                                clip.children.push(mask_node);
                                id
                            };

                            if let Some(spec) = clip
                                .style
                                .masks
                                .iter_mut()
                                .find(|m| m.mask_node_id == Some(resolved_id))
                            {
                                spec.kind = kind;
                                spec.mode = mp.mode;
                                spec.feather = 0.0;
                            } else {
                                clip.style.masks.push(rona_core::MaskSpec {
                                    mask_node_id: Some(resolved_id),
                                    kind,
                                    mode: mp.mode,
                                    feather: 0.0,
                                    keep_mask_visible: false,
                                });
                            }
                            self.reel_ui.selected_mask_id = Some(resolved_id);
                        }
                    }
                }
                self.render_current_frame(ctx, cur_t);
            }
            ReelCommand::ToggleMaskPropKeyframe { track_idx, clip_id, mask_node_id: mask_id, prop, value: val } => {
                let cur_t = self.workspace.current_time;
                if let Some(track) = self.workspace.track_mut(track_idx) {
                    if let Some(clip) = track.children.iter_mut().find(|c| c.id == clip_id) {
                        let dur = rona_reel::clip_duration(clip);
                        let local_t = (cur_t - clip.timing.start).clamp(0.0, dur);
                        if let Some(mask_node) = clip.children.iter_mut().find(|c| c.id == mask_id) {
                            rona_reel::toggle_clip_prop_keyframe(mask_node, local_t, prop, val);
                        }
                    }
                }
                self.render_current_frame(ctx, cur_t);
            }
            ReelCommand::SetClipColorAdjust { track_idx, clip_id, adjust } => {
                if let Some(track) = self.workspace.track_mut(track_idx) {
                    if let Some(clip) = track.children.iter_mut().find(|c| c.id == clip_id) {
                        clip.style.set_color_adjust(if adjust.is_neutral() {
                            None
                        } else {
                            Some(adjust)
                        });
                    }
                }
                let cur_t = self.workspace.current_time;
                self.render_current_frame(ctx, cur_t);
            }
            ReelCommand::SetClipFxFilters { track_idx, clip_id, filters: fx_list } => {
                if let Some(track) = self.workspace.track_mut(track_idx) {
                    if let Some(clip) = track.children.iter_mut().find(|c| c.id == clip_id) {
                        // Pertahankan Blur (Tab Dasar) & ChromaKey, ganti filter FX GPU kreatif
                        clip.style.filters.retain(|f| {
                            matches!(
                                f,
                                rona_core::FilterEffect::Blur { .. }
                                    | rona_core::FilterEffect::ChromaKey { .. }
                            )
                        });
                        clip.style.filters.extend(fx_list);
                    }
                }
                let cur_t = self.workspace.current_time;
                self.render_current_frame(ctx, cur_t);
            }
            ReelCommand::SetClipChromaKey { track_idx, clip_id, chroma_key: ck_opt } => {
                if let Some(track) = self.workspace.track_mut(track_idx) {
                    if let Some(clip) = track.children.iter_mut().find(|c| c.id == clip_id) {
                        clip.style
                            .filters
                            .retain(|f| !matches!(f, rona_core::FilterEffect::ChromaKey { .. }));
                        if let Some((color, similarity, smoothness, spill)) = ck_opt {
                            clip.style.filters.push(rona_core::FilterEffect::ChromaKey {
                                color,
                                similarity,
                                smoothness,
                                spill,
                            });
                        }
                    }
                }
                let cur_t = self.workspace.current_time;
                self.render_current_frame(ctx, cur_t);
            }
            ReelCommand::SetClipDropShadow { track_idx: _, clip_id, enabled } => {
                if let Some((_, clip)) = self.workspace.find_clip_mut(clip_id) {
                    clip.style.shadows.retain(|s| s.inset);
                    if enabled {
                        clip.style.shadows.push(rona_core::ShadowSpec::default());
                    }
                }
            }
            ReelCommand::SetClipShadowsStroke { track_idx: _, clip_id, drop_shadow: drop_sh, inner_shadow: inner_sh, stroke: stroke_sp } => {
                if let Some((_, clip)) = self.workspace.find_clip_mut(clip_id) {
                    clip.style.shadows = drop_sh.into_iter().chain(inner_sh).collect();
                    clip.style.strokes = stroke_sp.into_iter().collect();
                }
                let cur_t = self.workspace.current_time;
                self.render_current_frame(ctx, cur_t);
            }
            ReelCommand::SetCanvasBackground(bg) => {
                let mut canvas = self.workspace.root.canvas.clone().unwrap_or_default();
                canvas.background = bg;
                self.workspace.root.canvas = Some(canvas);
                let cur_t = self.workspace.current_time;
                self.render_current_frame(ctx, cur_t);
            }
            ReelCommand::SetClipMeta { track_idx, clip_id, name, visible, locked, solo, media_fit: fit_opt, loop_media: loop_opt } => {
                if let Some(track) = self.workspace.track_mut(track_idx) {
                    if let Some(clip) = track.children.iter_mut().find(|c| c.id == clip_id) {
                        clip.name = name;
                        clip.visible = visible;
                        clip.locked = locked;
                        let _ = solo;
                        match &mut clip.body {
                            rona_core::RonaBody::Video {
                                fit, loop_media, ..
                            } => {
                                if let Some(f) = fit_opt {
                                    *fit = f;
                                }
                                if let Some(lm) = loop_opt {
                                    *loop_media = lm;
                                }
                            }
                            rona_core::RonaBody::Image { fit, .. } => {
                                if let Some(f) = fit_opt {
                                    *fit = f;
                                }
                            }
                            _ => {}
                        }
                    }
                }
                let cur_t = self.workspace.current_time;
                self.render_current_frame(ctx, cur_t);
            }
            ReelCommand::SetClipMotion { track_idx, clip_id, in_preset, out_preset, loop_preset } => {
                if let Some(track) = self.workspace.track_mut(track_idx) {
                    if let Some(clip) = track.children.iter_mut().find(|c| c.id == clip_id) {
                        clip.anim.presets.enter = in_preset.into_iter().collect();
                        clip.anim.presets.exit = out_preset.into_iter().collect();
                        clip.anim.presets.active = loop_preset.into_iter().collect();
                    }
                }
                let cur_t = self.workspace.current_time;
                self.render_current_frame(ctx, cur_t);
            }
            ReelCommand::OpenTransitionBoundary { left_clip_id: clip_a_id, right_clip_id: clip_b_id, boundary_time: cut_time, existing_transition_id: existing_tr_id } => {
                self.workspace.current_time = cut_time;
                self.reel_ui.transition_boundary = Some((clip_a_id, clip_b_id, cut_time));
                self.reel_ui.export_modal_open = false;
                if let Some(tid) = existing_tr_id {
                    self.workspace.selected_track = 1;
                    self.workspace.selected_clip_id = Some(tid);
                } else {
                    self.workspace.selected_clip_id = None;
                }
                self.render_current_frame(ctx, cut_time);
            }
            ReelCommand::GenerateSubtitles { input: raw_input, start_sec, dur_sec, max_words, style: cap_style, replace_existing } => {
                let words = rona_reel::parse_input_to_words(&raw_input, start_sec, dur_sec);
                let added = rona_reel::apply_caption_clips(
                    &mut self.workspace,
                    &words,
                    &cap_style,
                    max_words,
                    replace_existing,
                );
                if added > 0 {
                    let cur_t = self.workspace.current_time;
                    self.render_current_frame(ctx, cur_t);
                }
            }
            ReelCommand::ImportSrtFile { max_words, style: cap_style, replace_existing } => {
                if let Some(path) = rfd::FileDialog::new()
                    .add_filter("Subtitle (SRT / VTT / ASS)", &["srt", "vtt", "ass", "ssa"])
                    .pick_file()
                {
                    if let Ok(raw) = std::fs::read_to_string(&path) {
                        let words = rona_reel::parse_subtitle_to_words(&raw);
                        if !words.is_empty() {
                            self.workspace.push_undo("Impor Subtitle");
                        }
                        let added = rona_reel::apply_caption_clips(
                            &mut self.workspace,
                            &words,
                            &cap_style,
                            max_words,
                            replace_existing,
                        );
                        if added > 0 {
                            let cur_t = self.workspace.current_time;
                            self.render_current_frame(ctx, cur_t);
                        }
                    }
                }
            }
            ReelCommand::SetProjectScript(script_opt) => {
                self.workspace.root.script = script_opt;
                let t = self.workspace.current_time;
                self.render_current_frame(ctx, t);
                ctx.request_repaint();
            }
            ReelCommand::RunScriptInit => {
                if let Ok(res) = rona_core::run_script_init_force(&mut self.workspace.root) {
                    if res.ran {
                        for def in &self.workspace.root.inputs {
                            self.workspace
                                .input_values
                                .entry(def.key.clone())
                                .or_insert_with(|| def.default_value.clone());
                        }
                    }
                }
                let t = self.workspace.current_time;
                self.render_current_frame(ctx, t);
                ctx.request_repaint();
            }
            ReelCommand::SetProjectInput(key, val) => {
                self.workspace.input_values.insert(key, val);
                let t = self.workspace.current_time;
                self.render_current_frame(ctx, t);
                ctx.request_repaint();
            }
            ReelCommand::ExportSrtFile => {
                let srt_text = rona_reel::export_captions_to_srt(&self.workspace);
                if !srt_text.is_empty() {
                    if let Some(path) = rfd::FileDialog::new()
                        .add_filter("SubRip Subtitle", &["srt"])
                        .set_file_name("subtitle.srt")
                        .save_file()
                    {
                        let _ = std::fs::write(&path, srt_text);
                    }
                }
            }
            ReelCommand::RestyleAllSubtitles(cap_style) => {
                let updated = rona_reel::restyle_caption_clips(&mut self.workspace, &cap_style);
                if updated > 0 {
                    let cur_t = self.workspace.current_time;
                    self.render_current_frame(ctx, cur_t);
                }
            }
            ReelCommand::UpdateTransitionClip { track_idx, clip_id, kind, duration: dur, direction_deg: dir_deg, easing, custom_wgsl } => {
                let dur = dur.clamp(0.1, 5.0);
                if let Some(track) = self.workspace.track_mut(track_idx) {
                    if let Some(clip) = track.children.iter_mut().find(|c| c.id == clip_id) {
                        let old_dur = clip.timing.duration.unwrap_or(dur);
                        let mid = clip.timing.start + old_dur * 0.5;
                        clip.timing.start = (mid - dur * 0.5).max(0.0);
                        clip.timing.duration = Some(dur);
                        if let rona_core::RonaBody::Transition {
                            kind: k,
                            duration: d,
                            direction_deg: dd,
                            easing: e,
                            custom_wgsl: cw,
                            ..
                        } = &mut clip.body
                        {
                            *k = kind;
                            *d = dur;
                            *dd = dir_deg;
                            *e = easing;
                            *cw = custom_wgsl;
                        }
                    }
                }
                let cur_t = self.workspace.current_time;
                self.render_current_frame(ctx, cur_t);
            }
            ReelCommand::AddTransitionClip { name, kind, duration: dur, direction_deg: dir_deg, easing } => {
                let cur_t = self.workspace.current_time;
                let boundary = self.reel_ui.transition_boundary.or_else(|| {
                    let track = self.workspace.primary_video_track_idx().and_then(|i| self.workspace.track(i))?;
                    let mut vids: Vec<&rona_core::Rona> = track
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
                    vids.sort_by(|a, b| a.timing.start.total_cmp(&b.timing.start));
                    vids.windows(2)
                        .map(|w| {
                            let cut = w[0].timing.start + rona_reel::clip_duration(w[0]);
                            (w[0].id, w[1].id, cut)
                        })
                        .min_by_key(|(_, _, cut)| ((*cut - cur_t).abs() * 1000.0) as i64)
                });

                if let Some((clip_a_id, clip_b_id, cut_time)) = boundary {
                    if let Some(cid) = rona_reel::set_boundary_transition(
                        &mut self.workspace,
                        clip_a_id,
                        clip_b_id,
                        cut_time,
                        name.clone(),
                        kind,
                        dur,
                        dir_deg,
                        easing,
                    ) {
                        self.workspace.recalculate_duration();
                        self.workspace.selected_track = 1;
                        self.workspace.selected_clip_id = Some(cid);
                        self.workspace.current_time = cut_time;
                        self.reel_ui.transition_boundary = Some((clip_a_id, clip_b_id, cut_time));
                        self.render_current_frame(ctx, cut_time);
                        self.status_text =
                            format!("Transisi '{}' dipasang di batas {:.2}s", name, cut_time);
                    }
                } else {
                    self.status_text =
                        "Tambahkan minimal 2 klip Video/Gambar untuk memasang transisi antar klip"
                            .into();
                }
            }
            ReelCommand::SetAudioFadePan { track_idx, clip_id, fade_in, fade_out, pan } => {
                if let Some(track) = self.workspace.track_mut(track_idx) {
                    if let Some(clip) = track.children.iter_mut().find(|c| c.id == clip_id) {
                        rona_reel::set_audio_fade_and_pan(clip, fade_in, fade_out, pan);
                    }
                }
            }
            ReelCommand::UpdateDocumentSettings { title, width, height, fps, bg_hex } => {
                self.workspace.root.name = title;
                let prev_bg = self
                    .workspace
                    .root
                    .canvas
                    .as_ref()
                    .and_then(|c| c.background.clone());
                let new_bg = match (&prev_bg, bg_hex) {
                    (Some(existing), Some(ref hex))
                        if !matches!(
                            existing,
                            rona_core::CanvasBackground::Paint(rona_core::Paint::Solid(_))
                        ) && existing_bg_primary_hex(existing) == Some(hex.as_str()) =>
                    {
                        prev_bg
                    }
                    (Some(existing), None)
                        if !matches!(
                            existing,
                            rona_core::CanvasBackground::Paint(rona_core::Paint::Solid(_))
                        ) =>
                    {
                        prev_bg
                    }
                    (_, Some(hex)) => Some(rona_core::CanvasBackground::solid(hex)),
                    (_, None) => None,
                };
                self.workspace.root.canvas = Some(rona_core::CanvasSpec {
                    width,
                    height,
                    fps,
                    background: new_bg,
                });
                self.preview_tex_key = None;
                self.preview_bg_tex_key = None;
                let cur_t = self.workspace.current_time;
                self.render_current_frame(ctx, cur_t);
            }
            ReelCommand::SaveProjectRona => {
                self.save_reel_project(false, vec![rona_core::RonaTarget::from_static("reel")]);
            }
            ReelCommand::SaveProjectRonaAs => {
                self.save_reel_project(true, vec![rona_core::RonaTarget::from_static("reel")]);
            }
            ReelCommand::SaveProjectRonaUniversal => {
                self.save_reel_project(true, Vec::new());
            }
            ReelCommand::OpenProjectRonaDialog => {
                let default_dir = rona_core::default_rona_dir();
                if let Some(path) = rfd::FileDialog::new()
                    .set_title("Buka Proyek")
                    .set_directory(&default_dir)
                    .add_filter("Rona Project", &["rona"])
                    .pick_file()
                {
                    self.open_rona_project_auto(ctx, path, crate::state::ActiveTool::Reel);
                }
            }
            ReelCommand::OpenProjectRona(path) => {
                self.open_rona_project_auto(ctx, path, crate::state::ActiveTool::Reel);
            }
            ReelCommand::RenameProject(name) => {
                self.workspace.root.name = name;
            }
            ReelCommand::RefreshProjects => {
                self.project_library.reload_recent();
                self.project_library.refresh_library();
                self.status_text = format!(
                    "Pustaka proyek disegarkan ({} berkas)",
                    self.project_library.library.len()
                );
            }
            ReelCommand::NewProject => {
                self.reset_preview_and_audio();
                self.workspace = ReelWorkspace::default();
                self.reel_project_path = None;
                self.status_text = "Proyek Reel baru dibuat".into();
            }
            ReelCommand::AddTextPreset(pkg) => {
                let (cw, ch) = self
                    .workspace
                    .root
                    .canvas
                    .as_ref()
                    .map(|c| (c.width as f32, c.height as f32))
                    .unwrap_or((1080.0, 1920.0));
                let dur = pkg.root.timing.duration.unwrap_or(3.0).max(0.5);
                let mut clip = rona_reel::new_text_clip(pkg.manifest.name.clone(), pkg.root.body.clone(), dur);
                clip.timing.start = self.workspace.current_time;
                let mut pl = pkg.root.placement.clone();
                if !matches!(pl.x, rona_core::Length::Px(_))
                    || !matches!(pl.y, rona_core::Length::Px(_))
                {
                    let (rx, ry) = pl.resolve_offset_in(cw, ch);
                    pl.set_x_px(rx);
                    pl.set_y_px(ry);
                }
                clip.placement = pl;
                clip.style = pkg.root.style.clone();
                clip.anim = pkg.root.anim.clone();
                let cid = clip.id;
                let ov_idx = self.workspace.primary_overlay_track_idx().unwrap_or_else(|| self.workspace.add_track("Overlay", rona_reel::TrackKind::Text));
                if let Some(track) = self.workspace.track_mut(ov_idx) {
                    track.children.push(clip);
                    self.workspace.recalculate_duration();
                    self.workspace.selected_track = ov_idx;
                    self.workspace.selected_clip_id = Some(cid);
                    self.status_text = format!("Template teks '{}' ditambahkan", pkg.manifest.name);
                }
                let cur_t = self.workspace.current_time;
                self.render_current_frame(ctx, cur_t);
            }
            ReelCommand::ApplyTextTemplate { track_idx, clip_id, pkg } => {
                let (cw, ch) = self
                    .workspace
                    .root
                    .canvas
                    .as_ref()
                    .map(|c| (c.width as f32, c.height as f32))
                    .unwrap_or((1080.0, 1920.0));
                let cur_t = self.workspace.current_time;
                if let Some(track) = self.workspace.track_mut(track_idx) {
                    if let Some(clip) = track.children.iter_mut().find(|c| c.id == clip_id) {
                        if let rona_core::RonaBody::Text(tpl_doc) = &pkg.root.body {
                            let cur_text = match &clip.body {
                                rona_core::RonaBody::Text(doc) => doc.plain_text(),
                                _ => clip.name.clone(),
                            };
                            let mut new_doc = tpl_doc.clone();
                            new_doc.spans = vec![rona_core::TextSpan::plain(&cur_text)];
                            clip.body = rona_core::RonaBody::Text(new_doc);
                        }
                        clip.style.shadows = pkg.root.style.shadows.clone();
                        clip.anim.presets.enter = pkg.root.anim.presets.enter.clone();
                        clip.anim.presets.exit = pkg.root.anim.presets.exit.clone();
                        clip.anim.presets.active = pkg.root.anim.presets.active.clone();
                        if pkg.root.placement != rona_core::RonaPlacement::default() {
                            let mut pl = pkg.root.placement.clone();
                            if !matches!(pl.x, rona_core::Length::Px(_))
                                || !matches!(pl.y, rona_core::Length::Px(_))
                            {
                                let (rx, ry) = pl.resolve_offset_in(cw, ch);
                                pl.set_x_px(rx);
                                pl.set_y_px(ry);
                            }
                            clip.placement = pl;
                        }
                    }
                }
                self.render_current_frame(ctx, cur_t);
            }
            ReelCommand::UpdateTextClip { track_idx: _, clip_id, text, body } => {
                let cur_t = self.workspace.current_time;
                if let Some((_, clip)) = self.workspace.find_clip_mut(clip_id) {
                    {
                        let first_line: String = text
                            .lines()
                            .next()
                            .unwrap_or("Teks")
                            .chars()
                            .take(24)
                            .collect();
                        clip.name = if first_line.is_empty() {
                            "Teks".to_string()
                        } else {
                            first_line
                        };
                        if !clip.anim.keyframes.is_empty() {
                            if let rona_core::RonaBody::Text(ref doc) = body {
                                let target_hex = doc
                                    .spans
                                    .first()
                                    .and_then(|s| s.fill.as_ref().map(|f| f.fallback().primary_hex()))
                                    .unwrap_or_else(|| doc.fill.primary_hex());
                                let cur_hex = rona_reel::eval_clip_color(clip, cur_t)
                                    .map(|[r, g, b]| format!("#{:02x}{:02x}{:02x}", r, g, b));
                                if cur_hex.as_deref() != Some(target_hex) {
                                    let dur = rona_reel::clip_duration(clip);
                                    let local_t = (cur_t - clip.timing.start).clamp(0.0, dur);
                                    rona_reel::upsert_clip_color_keyframe(clip, local_t, target_hex);
                                }
                            }
                        }
                        clip.body = body;
                    }
                }
            }
            ReelCommand::ToggleKeyframe => {
                if let Some(sel_id) = self.workspace.selected_clip_id {
                    let cur_t = self.workspace.current_time;
                    if let Some(track) = self.workspace.track_mut(self.workspace.selected_track) {
                        if let Some(clip) = track.children.iter_mut().find(|c| c.id == sel_id) {
                            if rona_reel::clip_contains_time(clip, cur_t) {
                                let dur = rona_reel::clip_duration(clip);
                                let local_t = (cur_t - clip.timing.start).clamp(0.0, dur);
                                if !rona_reel::remove_clip_keyframe_near(clip, local_t) {
                                    let (s, px, py, op) = rona_reel::eval_clip_transform(clip, cur_t);
                                    rona_reel::upsert_clip_keyframe(clip, local_t, s, px, py, op);
                                }
                            }
                        }
                    }
                }
            }
            ReelCommand::ExportVideo => {
                self.start_export(ctx);
            }
            ReelCommand::CancelExport => {
                self.cancel_export();
            }
            ReelCommand::MoveTrack { track_idx, delta } => {
                if self.workspace.move_track(track_idx, delta).is_some() {
                    let cur_t = self.workspace.current_time;
                    self.render_current_frame(ctx, cur_t);
                }
            }
            ReelCommand::AddTrack { name, kind } => {
                let idx = self.workspace.add_track(name.clone(), kind);
                self.workspace.selected_track = idx;
                self.status_text = format!("Track '{}' ditambahkan", name);
                let cur_t = self.workspace.current_time;
                self.render_current_frame(ctx, cur_t);
            }
            ReelCommand::RemoveTrack(track_idx) => {
                if self.workspace.remove_track(track_idx) {
                    self.sync_ui_after_history_restore();
                    self.status_text = "Track dihapus".into();
                    let cur_t = self.workspace.current_time;
                    self.render_current_frame(ctx, cur_t);
                } else {
                    self.status_text = "Track Video utama terakhir tidak dapat dihapus".into();
                }
            }
            ReelCommand::ToggleTrackVisible(track_idx) => {
                if self.workspace.toggle_track_visible(track_idx) {
                    let cur_t = self.workspace.current_time;
                    self.render_current_frame(ctx, cur_t);
                }
            }
            ReelCommand::ToggleTrackLocked(track_idx) => {
                self.workspace.toggle_track_locked(track_idx);
            }
            ReelCommand::ToggleTrackSolo(track_idx) => {
                if self.workspace.toggle_track_solo(track_idx) {
                    let cur_t = self.workspace.current_time;
                    self.render_current_frame(ctx, cur_t);
                }
            }
            ReelCommand::AddAdjustmentClip => {
                let adj_t = self
                    .workspace
                    .primary_overlay_track_idx()
                    .or_else(|| self.workspace.primary_adjustment_track_idx())
                    .unwrap_or(0);
                let mut clip = rona_reel::new_adjustment_clip("Adjustment Layer", 4.0);
                clip.timing.start = self.workspace.current_time;
                let cid = clip.id;
                if let Some(track) = self.workspace.track_mut(adj_t) {
                    track.children.push(clip);
                    self.workspace.recalculate_duration();
                    self.workspace.selected_track = adj_t;
                    self.workspace.selected_clip_id = Some(cid);
                    self.status_text = "Adjustment Layer ditambahkan ke timeline".into();
                }
                let cur_t = self.workspace.current_time;
                self.render_current_frame(ctx, cur_t);
            }
            ReelCommand::SaveClipAsTemplate {
                track_idx,
                clip_id,
                name,
                category,
            } => {
                if let Some(clip) = self
                    .workspace
                    .track(track_idx)
                    .and_then(|t| t.children.iter().find(|c| c.id == clip_id))
                    .cloned()
                {
                    match rona_files::save_user_template(&name, category, &clip) {
                        Ok(entry) => {
                            self.reel_ui.user_templates = rona_files::load_user_templates(None);
                            self.status_text = format!(
                                "Template '{}' disimpan ke pustaka",
                                entry.package.manifest.name
                            );
                        }
                        Err(e) => {
                            self.status_text = format!("Gagal menyimpan template: {e}");
                        }
                    }
                }
            }
            ReelCommand::SaveProjectAsTemplate(name) => {
                match rona_files::save_reel_project_template(
                    &name,
                    &self.workspace.root,
                    &self.workspace.input_values,
                    &self.workspace.bundled_assets,
                ) {
                    Ok(entry) => {
                        self.reel_ui.user_templates = rona_files::load_user_templates(None);
                        self.status_text = format!(
                            "Template Reel '{}' disimpan ke pustaka",
                            entry.package.manifest.name
                        );
                    }
                    Err(e) => {
                        self.status_text = format!("Gagal menyimpan template Reel: {e}");
                    }
                }
            }
            ReelCommand::ApplyReelTemplate(pkg) => {
                let mut new_root = pkg.root.clone();
                new_root.id = Uuid::new_v4();
                let mut defaults = std::collections::HashMap::new();
                for inp in &new_root.inputs {
                    defaults.insert(inp.key.clone(), inp.default_value.clone());
                }
                self.workspace.root = new_root;
                self.workspace.input_values = defaults;
                self.workspace.bundled_assets = pkg.assets.clone();
                self.workspace.current_time = 0.0;
                self.workspace.is_playing = false;
                self.workspace.selected_clip_id = None;
                self.reel_ui.selected_clip_ids.clear();
                self.reel_ui.monitor_gizmo_active = false;
                self.reel_ui.mask_gizmo_active = false;
                self.reel_project_path = None;
                self.workspace.recalculate_duration();
                self.render_current_frame(ctx, 0.0);
                self.status_text = format!("Template '{}' diterapkan", pkg.manifest.name);
            }
            ReelCommand::DeleteUserTemplate(path) => {
                match rona_files::delete_user_template(&path) {
                    Ok(()) => {
                        self.reel_ui.user_templates = rona_files::load_user_templates(None);
                        self.status_text = "Template pengguna dihapus".into();
                    }
                    Err(e) => {
                        self.status_text = format!("Gagal menghapus template: {e}");
                    }
                }
            }
            ReelCommand::RefreshUserTemplates => {
                self.reel_ui.user_templates = rona_files::load_user_templates(None);
                self.status_text = format!(
                    "{} template pengguna dimuat",
                    self.reel_ui.user_templates.len()
                );
            }
            ReelCommand::ApplyAdjustmentTemplate {
                track_idx,
                clip_id,
                pkg,
            } => {
                if let Some(track) = self.workspace.track_mut(track_idx) {
                    if let Some(clip) = track.children.iter_mut().find(|c| c.id == clip_id) {
                        clip.style = pkg.root.style.clone();
                        clip.anim = pkg.root.anim.clone();
                        self.status_text =
                            format!("Preset Adjustment '{}' diterapkan", pkg.manifest.name);
                    }
                }
                let cur_t = self.workspace.current_time;
                self.render_current_frame(ctx, cur_t);
            }
            ReelCommand::AddAdjustmentPreset(pkg) => {
                let adj_t = self
                    .workspace
                    .primary_adjustment_track_idx()
                    .unwrap_or_else(|| {
                        self.workspace
                            .add_track("Adjustment", rona_reel::TrackKind::Adjustment)
                    });
                let dur = pkg.root.timing.duration.unwrap_or(4.0).max(0.5);
                let mut clip = rona_reel::new_adjustment_clip(pkg.manifest.name.clone(), dur);
                clip.timing.start = self.workspace.current_time;
                clip.style = pkg.root.style.clone();
                clip.anim = pkg.root.anim.clone();
                let cid = clip.id;
                if let Some(track) = self.workspace.track_mut(adj_t) {
                    track.children.push(clip);
                    self.workspace.recalculate_duration();
                    self.workspace.selected_track = adj_t;
                    self.workspace.selected_clip_id = Some(cid);
                    self.status_text =
                        format!("Preset Adjustment '{}' ditambahkan", pkg.manifest.name);
                }
                let cur_t = self.workspace.current_time;
                self.render_current_frame(ctx, cur_t);
            }
            ReelCommand::SetClipAudioEq {
                track_idx,
                clip_id,
                eq,
            } => {
                if let Some(track) = self.workspace.track_mut(track_idx) {
                    if let Some(clip) = track.children.iter_mut().find(|c| c.id == clip_id) {
                        clip.audio.eq = eq;
                    }
                }
            }
            ReelCommand::ApplySpeedRampPreset {
                track_idx,
                clip_id,
                preset,
            } => {
                if let Some(track) = self.workspace.track_mut(track_idx) {
                    if let Some(clip) = track.children.iter_mut().find(|c| c.id == clip_id) {
                        rona_reel::apply_speed_ramp_preset(clip, preset);
                        self.status_text = format!("Speed Ramp '{}' diterapkan", preset.label());
                    }
                }
                let cur_t = self.workspace.current_time;
                self.render_current_frame(ctx, cur_t);
            }
            ReelCommand::CreateCompoundClip { clip_ids, name } => {
                if let Some((_t_idx, comp_id)) =
                    self.workspace.create_compound_clip(&clip_ids, name.clone())
                {
                    self.reel_ui.selected_clip_ids = vec![comp_id];
                    self.status_text = format!("Compound Clip '{}' dibuat", name);
                    let cur_t = self.workspace.current_time;
                    self.render_current_frame(ctx, cur_t);
                } else {
                    self.status_text = "Pilih minimal 1 klip untuk dijadikan Compound Clip".into();
                }
            }
            ReelCommand::UngroupCompoundClip { track_idx, clip_id } => {
                if let Some(restored) = self.workspace.ungroup_compound_clip(track_idx, clip_id) {
                    self.reel_ui.selected_clip_ids = restored.clone();
                    self.status_text =
                        format!("Compound Clip diuraikan menjadi {} klip", restored.len());
                    let cur_t = self.workspace.current_time;
                    self.render_current_frame(ctx, cur_t);
                }
            }
            ReelCommand::SetClipTrackMatte {
                track_idx,
                clip_id,
                matte_clip_id,
                kind,
                feather,
            } => {
                if let Some(track) = self.workspace.track_mut(track_idx) {
                    if let Some(clip) = track.children.iter_mut().find(|c| c.id == clip_id) {
                        let child_ids: Vec<Uuid> = clip.children.iter().map(|c| c.id).collect();
                        // Pertahankan mask bentuk anak, hapus Track Matte eksternal sebelumnya
                        clip.style.masks.retain(|m| {
                            m.mask_node_id
                                .is_some_and(|mid| child_ids.contains(&mid))
                        });
                        if let Some(matte_id) = matte_clip_id {
                            let mode = if clip.style.masks.is_empty() {
                                rona_core::MaskCombineMode::Add
                            } else {
                                rona_core::MaskCombineMode::Intersect
                            };
                            clip.style.masks.push(rona_core::MaskSpec {
                                mask_node_id: Some(matte_id),
                                kind,
                                mode,
                                feather: feather.max(0.0),
                                keep_mask_visible: false,
                            });
                        }
                    }
                }
                let cur_t = self.workspace.current_time;
                self.render_current_frame(ctx, cur_t);
            }
            ReelCommand::AddShaderEffectClip(preset) => {
                let target_t = self
                    .workspace
                    .primary_overlay_track_idx()
                    .or_else(|| self.workspace.primary_adjustment_track_idx())
                    .unwrap_or(0);
                let mut clip = rona_reel::new_shader_effect_clip(preset, 4.0);
                clip.timing.start = self.workspace.current_time;
                let cid = clip.id;
                if let Some(track) = self.workspace.track_mut(target_t) {
                    track.children.push(clip);
                    self.workspace.recalculate_duration();
                    self.workspace.selected_track = target_t;
                    self.workspace.selected_clip_id = Some(cid);
                    self.status_text = format!("Efek '{}' ditambahkan", preset.label());
                }
                let cur_t = self.workspace.current_time;
                self.render_current_frame(ctx, cur_t);
            }
            ReelCommand::UpdateShaderEffect {
                track_idx,
                clip_id,
                mix,
                uniforms,
                source,
                inputs,
            } => {
                if let Some((_, clip)) = self.workspace.find_clip_mut(clip_id) {
                    if let rona_core::RonaBody::ShaderEffect {
                        mix: m,
                        uniforms: u,
                        source: s,
                        ..
                    } = &mut clip.body
                    {
                        *m = mix.clamp(0.0, 1.0);
                        *u = uniforms;
                        if let Some(new_src) = source {
                            *s = new_src;
                        }
                    }
                    if let Some(new_inputs) = inputs {
                        clip.inputs = new_inputs;
                    }
                } else {
                    let _ = track_idx;
                }
                let cur_t = self.workspace.current_time;
                self.render_current_frame(ctx, cur_t);
            }
        }
    }

}

fn existing_bg_primary_hex(bg: &rona_core::CanvasBackground) -> Option<&str> {
    match bg {
        rona_core::CanvasBackground::Paint(p) => Some(p.primary_hex()),
        _ => None,
    }
}


fn build_mask_shape_body(
    shape: crate::state::MaskShapeKind,
    cw: f32,
    ch: f32,
) -> (&'static str, rona_core::RonaBody, rona_core::CornerSpec) {
    let min_side = cw.min(ch) * 0.72;
    let span = cw.max(ch) * 2.5;
    let make_path = |d: String| {
        rona_core::RonaBody::Shape(rona_core::ShapeGeometry::Path {
            d: rona_core::Bindable::Static(d),
            fill_rule: rona_core::FillRule::NonZero,
            trim_start: 0.0,
            trim_end: 1.0,
            trim_offset: 0.0,
        })
    };
    let no_corners = rona_core::CornerSpec::default();
    match shape {
        crate::state::MaskShapeKind::Linear => {
            let h = span * 0.5;
            let d = format!("M -{h:.1} -{h:.1} L {h:.1} -{h:.1} L {h:.1} 0 L -{h:.1} 0 Z");
            ("__mask_linear", make_path(d), no_corners)
        }
        crate::state::MaskShapeKind::Mirror => (
            "__mask_mirror",
            rona_core::RonaBody::Shape(rona_core::ShapeGeometry::Rect {
                width: span,
                height: min_side * 0.5,
            }),
            no_corners,
        ),
        crate::state::MaskShapeKind::Circle => (
            "__mask_circle",
            rona_core::RonaBody::Shape(rona_core::ShapeGeometry::Circle {
                radius: min_side * 0.5,
            }),
            no_corners,
        ),
        crate::state::MaskShapeKind::Rect => (
            "__mask_rect",
            rona_core::RonaBody::Shape(rona_core::ShapeGeometry::Rect {
                width: min_side,
                height: min_side,
            }),
            no_corners,
        ),
        crate::state::MaskShapeKind::Capsule => (
            "__mask_capsule",
            rona_core::RonaBody::Shape(rona_core::ShapeGeometry::Rect {
                width: min_side,
                height: min_side * 0.65,
            }),
            rona_core::CornerSpec::all(min_side * 0.325),
        ),
        crate::state::MaskShapeKind::Triangle => (
            "__mask_triangle",
            rona_core::RonaBody::Shape(rona_core::ShapeGeometry::Polygon {
                sides: 3,
                radius: min_side * 0.55,
                inner_radius: None,
                corner_rounding: 0.0,
            }),
            no_corners,
        ),
        crate::state::MaskShapeKind::Star => {
            let outer = min_side * 0.52;
            let inner = min_side * 0.22;
            let mut d = String::new();
            for i in 0..10 {
                let angle = -std::f32::consts::FRAC_PI_2 + i as f32 * std::f32::consts::PI / 5.0;
                let r = if i % 2 == 0 { outer } else { inner };
                let x = angle.cos() * r;
                let y = angle.sin() * r;
                if i == 0 {
                    d.push_str(&format!("M {x:.2} {y:.2}"));
                } else {
                    d.push_str(&format!(" L {x:.2} {y:.2}"));
                }
            }
            d.push_str(" Z");
            ("__mask_star", make_path(d), no_corners)
        }
        crate::state::MaskShapeKind::Heart => {
            let s = min_side * 0.48;
            let d = format!(
                "M 0 {b:.2} C -{c1x:.2} {c1y:.2} -{w:.2} -{t1y:.2} -{t1x:.2} -{top:.2} \
                 C -{c2x:.2} -{c2y:.2} 0 -{dip:.2} 0 -{dip:.2} \
                 C 0 -{dip:.2} {c2x:.2} -{c2y:.2} {t1x:.2} -{top:.2} \
                 C {w:.2} -{t1y:.2} {c1x:.2} {c1y:.2} 0 {b:.2} Z",
                b = s * 0.85,
                c1x = s * 0.95,
                c1y = s * 0.25,
                w = s * 1.05,
                t1y = s * 0.45,
                t1x = s * 0.55,
                top = s * 0.82,
                c2x = s * 0.2,
                c2y = s * 0.82,
                dip = s * 0.35,
            );
            ("__mask_heart", make_path(d), no_corners)
        }
        crate::state::MaskShapeKind::None => ("__mask_none", rona_core::RonaBody::Empty, no_corners),
    }
}

fn fmt_srt_ts(sec: f64) -> String {
    let ms_total = (sec.max(0.0) * 1000.0).round() as u64;
    let ms = ms_total % 1000;
    let s = (ms_total / 1000) % 60;
    let m = (ms_total / 60_000) % 60;
    let h = ms_total / 3_600_000;
    format!("{h:02}:{m:02}:{s:02},{ms:03}")
}

fn transcript_to_srt(
    words: &[rona_ai::AiTranscriptWord],
    full_text: &str,
    max_words: usize,
) -> String {
    if words.is_empty() {
        return full_text.trim().to_string();
    }
    let chunk_size = max_words.max(1);
    let mut out = String::new();
    for (idx, chunk) in words.chunks(chunk_size).enumerate() {
        let start = chunk.first().map(|w| w.start_sec).unwrap_or(0.0);
        let end = chunk
            .last()
            .map(|w| w.end_sec.max(start + 0.15))
            .unwrap_or(start + 0.5);
        let line: String = chunk
            .iter()
            .map(|w| w.word.trim())
            .filter(|w| !w.is_empty())
            .collect::<Vec<_>>()
            .join(" ");
        if line.is_empty() {
            continue;
        }
        out.push_str(&format!(
            "{}
{} --> {}
{}

",
            idx + 1,
            fmt_srt_ts(start),
            fmt_srt_ts(end),
            line
        ));
    }
    out
}
