use crate::components::button::{icon_button, symbol_button, ButtonSize, IconButtonSize};
use crate::components::icons::Icon;
use crate::reel_command::ReelCommand;
use crate::state::{MediaItemUi, ReelActions, ReelUiState};
use crate::theme;
use egui::{Color32, CornerRadius, Margin, RichText, Stroke, Vec2};
use rona_reel::{ReelWorkspace, TrackKind};
use std::collections::HashMap;
use uuid::Uuid;

const TRACK_HEADER_W: f32 = 138.0;
const RULER_H: f32 = 24.0;
const TOOLBAR_H: f32 = 38.0;
const ACTIVE_DRAG_ID: &str = "reel_timeline_active_clip_drag";
const PRIORITY_CLIP_ID: &str = "reel_timeline_priority_clip";

#[derive(Clone, Copy)]
enum DragKind {
    Move,
    TrimLeft,
    TrimRight,
}

#[derive(Clone, Copy)]
struct ClipDragState {
    track_idx: usize,
    clip_id: Uuid,
    kind: DragKind,
    start_pointer_x: f32,
    orig_start_time: f64,
    orig_duration: f64,
    orig_in_point: f64,
    speed: f64,
    reorder_anchor_x: f32,
    orig_lane: usize,
    target_lane: usize,
}

struct TrackLayout {
    label: String,
    icon: Icon,
    kind: TrackKind,
    is_primary_video: bool,
    visible: bool,
    locked: bool,
    solo: bool,
    can_delete: bool,
    track_idx: usize,
    lane_h: f32,
    lane_count: usize,
    clip_lanes: HashMap<Uuid, usize>,
}

impl TrackLayout {
    fn total_height(&self) -> f32 {
        self.lane_h * self.lane_count.max(1) as f32
    }
}

fn intervals_overlap(intervals: &[(f64, f64)], start: f64, end: f64) -> bool {
    intervals
        .iter()
        .any(|&(s, e)| start < e - 1e-6 && end > s + 1e-6)
}

fn assign_stackable_lanes(
    track_idx: usize,
    track: &rona_core::Rona,
    clip_lanes_state: &mut HashMap<Uuid, usize>,
    active_drag: Option<ClipDragState>,
    priority_clip: Option<(usize, Uuid)>,
) -> (HashMap<Uuid, usize>, usize) {
    let mut clip_lanes = HashMap::new();
    let active_for_track = active_drag.filter(|d| d.track_idx == track_idx);

    if let Some(drag) = active_for_track {
        // Saat drag berlangsung, gunakan target_lane untuk klip yang di-drag dan kunci lane klip lain
        let mut lane_intervals: Vec<Vec<(f64, f64)>> = Vec::new();
        for clip in &track.children {
            let s = clip.timing.start;
            let e = s + rona_reel::clip_duration(clip);
            let lane = if clip.id == drag.clip_id && matches!(drag.kind, DragKind::Move) {
                drag.target_lane
            } else {
                clip_lanes_state.get(&clip.id).copied().unwrap_or_else(|| {
                    lane_intervals
                        .iter()
                        .position(|iv| !intervals_overlap(iv, s, e))
                        .unwrap_or(lane_intervals.len())
                })
            };
            if lane_intervals.len() <= lane {
                lane_intervals.resize_with(lane + 1, Vec::new);
            }
            lane_intervals[lane].push((s, e));
            clip_lanes.insert(clip.id, lane);
            if clip.id != drag.clip_id {
                clip_lanes_state.insert(clip.id, lane);
            }
        }
        let lane_count = clip_lanes.values().copied().max().map_or(1, |m| m + 1);
        return (clip_lanes, lane_count);
    }

    let prio_id = priority_clip
        .filter(|&(t, _)| t == track_idx)
        .map(|(_, id)| id);

    // Urutkan: klip yang baru saja dijatuhkan mendapat prioritas lane, lalu berdasarkan lane sebelumnya & urutan child
    let mut ordered: Vec<(usize, &rona_core::Rona, Option<usize>)> = track
        .children
        .iter()
        .enumerate()
        .map(|(idx, clip)| (idx, clip, clip_lanes_state.get(&clip.id).copied()))
        .collect();
    ordered.sort_by_key(|(idx, clip, prev)| {
        let is_not_prio = usize::from(prio_id != Some(clip.id));
        (is_not_prio, prev.unwrap_or(usize::MAX), *idx)
    });

    let mut lane_intervals: Vec<Vec<(f64, f64)>> = Vec::new();
    for (_, clip, prev_lane) in ordered {
        let s = clip.timing.start;
        let e = s + rona_reel::clip_duration(clip);

        let lane = if let Some(pref) = prev_lane {
            if pref < lane_intervals.len() && intervals_overlap(&lane_intervals[pref], s, e) {
                lane_intervals
                    .iter()
                    .position(|iv| !intervals_overlap(iv, s, e))
                    .unwrap_or(lane_intervals.len())
            } else {
                pref
            }
        } else {
            lane_intervals
                .iter()
                .position(|iv| !intervals_overlap(iv, s, e))
                .unwrap_or(lane_intervals.len())
        };

        if lane_intervals.len() <= lane {
            lane_intervals.resize_with(lane + 1, Vec::new);
        }
        lane_intervals[lane].push((s, e));
        clip_lanes.insert(clip.id, lane);
    }

    // Rapatkan lane yang benar-benar kosong (mis. setelah klip di lane atas dihapus)
    let mut used_lanes: Vec<usize> = clip_lanes.values().copied().collect();
    used_lanes.sort_unstable();
    used_lanes.dedup();
    let remap: HashMap<usize, usize> = used_lanes
        .iter()
        .enumerate()
        .map(|(new_idx, &old_idx)| (old_idx, new_idx))
        .collect();

    for lane in clip_lanes.values_mut() {
        *lane = remap[lane];
    }
    for (id, &lane) in &clip_lanes {
        clip_lanes_state.insert(*id, lane);
    }

    let lane_count = used_lanes.len().max(1);
    (clip_lanes, lane_count)
}

fn compute_track_layouts(
    ctx: &egui::Context,
    ui_state: &mut ReelUiState,
    workspace: &ReelWorkspace,
) -> Vec<TrackLayout> {
    let active_drag = ctx.data_mut(|d| d.get_temp::<ClipDragState>(egui::Id::unique(ACTIVE_DRAG_ID)));
    let priority_clip =
        ctx.data_mut(|d| d.get_temp::<(usize, Uuid)>(egui::Id::unique(PRIORITY_CLIP_ID)));

    // Bersihkan entri lane dari klip yang sudah dihapus
    ui_state
        .timeline_clip_lanes
        .retain(|id, _| workspace.find_clip(*id).is_some());

    let primary_video_idx = workspace.primary_video_track_idx();
    let video_track_count = workspace
        .tracks()
        .iter()
        .filter(|t| rona_reel::track_kind(t) == TrackKind::Video)
        .count();

    workspace
        .tracks()
        .iter()
        .enumerate()
        .map(|(track_idx, track)| {
            let kind = rona_reel::track_kind(track);
            let is_primary_video = primary_video_idx == Some(track_idx);
            let (icon, lane_h, stackable) = match kind {
                TrackKind::Text => (Icon::Layers, 34.0_f32, true),
                TrackKind::Adjustment => (Icon::Sparkles, 32.0_f32, true),
                TrackKind::Video => (Icon::Film, if is_primary_video { 48.0 } else { 38.0 }, !is_primary_video),
                TrackKind::Audio => (Icon::Music, 34.0_f32, true),
            };
            let mut clip_lanes = HashMap::new();
            let mut lane_count = 1usize;

            if stackable {
                (clip_lanes, lane_count) = assign_stackable_lanes(
                    track_idx,
                    track,
                    &mut ui_state.timeline_clip_lanes,
                    active_drag,
                    priority_clip,
                );
            } else {
                for clip in &track.children {
                    clip_lanes.insert(clip.id, 0);
                }
            }

            let can_delete = kind != TrackKind::Video || video_track_count > 1;
            TrackLayout {
                label: track.name.clone(),
                icon,
                kind,
                is_primary_video,
                visible: track.timing.visible,
                locked: track.timing.locked,
                solo: track.timing.solo,
                can_delete,
                track_idx,
                lane_h,
                lane_count,
                clip_lanes,
            }
        })
        .collect()
}

/// Menghitung tinggi konten timeline sebenarnya agar batas atas resize mentok di tinggi konten.
pub fn content_height(
    ctx: &egui::Context,
    ui_state: &mut ReelUiState,
    workspace: &ReelWorkspace,
) -> f32 {
    let layouts = compute_track_layouts(ctx, ui_state, workspace);
    let tracks_h: f32 = layouts.iter().map(TrackLayout::total_height).sum();
    TOOLBAR_H + RULER_H + tracks_h + 14.0
}

pub fn show(
    ui: &mut egui::Ui,
    ui_state: &mut ReelUiState,
    workspace: &ReelWorkspace,
    actions: &mut ReelActions,
) {
    if !ui.ctx().egui_wants_keyboard_input() {
        if ui.input(|i| i.key_pressed(egui::Key::Space)) {
            actions.toggle_play = true;
        }
        if ui_state.active_compound_id.is_some()
            && ui.input(|i| i.key_pressed(egui::Key::Escape))
        {
            if let Some(pid) = ui_state.active_compound_id.take() {
                if let Some((pt, _)) = workspace.find_clip(pid) {
                    actions.select_clip = Some((pt, 0, pid));
                }
            }
        }
        if workspace.selected_clip_id.is_some()
            && ui.input(|i| i.key_pressed(egui::Key::Delete) || i.key_pressed(egui::Key::Backspace))
        {
            if ui_state.mask_gizmo_active {
                if let (Some(cid), Some(mid)) = (workspace.selected_clip_id, ui_state.selected_mask_id) {
                    if let Some((t_idx, _)) = workspace.find_clip(cid) {
                        actions.remove_clip_mask = Some((t_idx, cid, mid));
                        ui_state.selected_mask_id = None;
                    }
                }
            } else {
                actions.remove_clip = true;
            }
        }
    }

    let selected_pair = workspace
        .selected_clip_id
        .and_then(|id| workspace.find_clip(id));
    let selected_clip = selected_pair.map(|(_, c)| c);
    let is_visual_clip = selected_pair.is_some_and(|(t_idx, c)| {
        !workspace.is_audio_track(t_idx) && !matches!(c.body, rona_core::RonaBody::Transition { .. })
    });
    let can_split = selected_clip.is_some_and(|c| {
        let dur = rona_reel::clip_duration(c);
        workspace.current_time > c.timing.start + 0.05
            && workspace.current_time < c.timing.start + dur - 0.05
    });
    let has_selected = selected_clip.is_some();
    let can_keyframe = is_visual_clip
        && selected_clip.is_some_and(|c| rona_reel::clip_contains_time(c, workspace.current_time));
    let has_kf_here = can_keyframe
        && selected_clip.is_some_and(|c| {
            rona_reel::has_clip_keyframe_near(
                c,
                (workspace.current_time - c.timing.start).max(0.0),
            )
        });
    let curve_target = crate::views::reel::panels::clip::active_curve_target(workspace);

    let total_clips: usize = workspace.tracks().iter().map(|t| t.children.len()).sum();
    let duration = workspace.duration().max(10.0);

    // 1. Toolbar Kontrol Klip & Zoom
    egui::Frame::NONE
        .fill(theme::SIDEBAR)
        .inner_margin(Margin::symmetric(12, 6))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.add_enabled_ui(can_split, |ui| {
                    if icon_button(
                        ui,
                        Icon::Scissors,
                        false,
                        IconButtonSize::Medium,
                        "Pisah klip pada playhead",
                    )
                    .clicked()
                    {
                        actions.split_clip = true;
                    }
                });
                ui.add_enabled_ui(has_selected, |ui| {
                    if icon_button(
                        ui,
                        Icon::Copy,
                        false,
                        IconButtonSize::Medium,
                        "Gandakan klip terpilih",
                    )
                    .clicked()
                    {
                        actions.duplicate_clip = true;
                    }

                    if icon_button(
                        ui,
                        Icon::Trash,
                        false,
                        IconButtonSize::Medium,
                        "Hapus klip terpilih (Del)",
                    )
                    .clicked()
                    {
                        actions.remove_clip = true;
                    }
                });

                ui.add_enabled_ui(can_keyframe, |ui| {
                    let kf_icon = if has_kf_here {
                        Icon::DiamondMinus
                    } else {
                        Icon::DiamondPlus
                    };
                    let kf_tip = if has_kf_here {
                        "Hapus keyframe pada playhead"
                    } else {
                        "Tambah keyframe pada playhead"
                    };
                    if icon_button(ui, kf_icon, has_kf_here, IconButtonSize::Medium, kf_tip)
                        .clicked()
                    {
                        actions.toggle_keyframe = true;
                    }
                });

                let can_ease = curve_target.is_some();
                if !can_ease {
                    ui_state.keyframe_curve_mode = false;
                }
                let ease_resp = ui
                    .add_enabled_ui(can_ease, |ui| {
                        let tip = match &curve_target {
                            Some(crate::views::reel::panels::clip::CurveTarget::Transition { .. }) => {
                                "Pilih kurva easing transisi di panel kanan"
                            }
                            Some(crate::views::reel::panels::clip::CurveTarget::Keyframe { .. }) => {
                                "Pilih kurva easing keyframe di panel kanan"
                            }
                            None => {
                                "Arahkan playhead ke keyframe, segmen animasi, atau transisi untuk mengatur kurva"
                            }
                        };
                        icon_button(
                            ui,
                            Icon::Spline,
                            can_ease && ui_state.keyframe_curve_mode,
                            IconButtonSize::Medium,
                            tip,
                        )
                    })
                    .inner;
                if can_ease && ease_resp.clicked() {
                    ui_state.keyframe_curve_mode = !ui_state.keyframe_curve_mode;
                }

                ui.add_space(6.0);
                ui.menu_button(
                    RichText::new("+ Track")
                        .size(11.0)
                        .color(theme::FOREGROUND),
                    |ui| {
                        let track_count = workspace.tracks().len() + 1;
                        if ui.button("Track Overlay / Teks").clicked() {
                            actions.push(ReelCommand::AddTrack {
                                name: format!("Overlay {track_count}"),
                                kind: TrackKind::Text,
                            });
                            ui.close();
                        }
                        if ui.button("Track Adjustment").clicked() {
                            actions.push(ReelCommand::AddTrack {
                                name: format!("Adjustment {track_count}"),
                                kind: TrackKind::Adjustment,
                            });
                            ui.close();
                        }
                        if ui.button("Track Video").clicked() {
                            actions.push(ReelCommand::AddTrack {
                                name: format!("Video {track_count}"),
                                kind: TrackKind::Video,
                            });
                            ui.close();
                        }
                        if ui.button("Track Audio").clicked() {
                            actions.push(ReelCommand::AddTrack {
                                name: format!("Audio {track_count}"),
                                kind: TrackKind::Audio,
                            });
                            ui.close();
                        }
                    },
                );

                if icon_button(
                    ui,
                    Icon::Sparkles,
                    false,
                    IconButtonSize::Medium,
                    "Tambah Adjustment Layer di playhead",
                )
                .clicked()
                {
                    actions.push(ReelCommand::AddAdjustmentClip);
                }

                if crate::components::button::subtle_button(ui, "+ Shader") {
                    actions.push(ReelCommand::AddShaderEffectClip(
                        rona_reel::ShaderStarterPreset::CrtScanline,
                    ));
                }

                // Gabung (Compound Clip / Pre-Comp) & Pisah Comp
                let mut compound_ids: Vec<Uuid> = ui_state
                    .selected_clip_ids
                    .iter()
                    .copied()
                    .filter(|id| workspace.find_clip(*id).is_some())
                    .collect();
                if let Some(sel_id) = workspace.selected_clip_id {
                    if !compound_ids.contains(&sel_id) && workspace.find_clip(sel_id).is_some() {
                        compound_ids.push(sel_id);
                    }
                }
                let same_track = {
                    let mut first_t: Option<usize> = None;
                    let mut ok = !compound_ids.is_empty();
                    for id in &compound_ids {
                        if let Some((ti, _)) = workspace.find_clip(*id) {
                            if let Some(ft) = first_t {
                                if ft != ti {
                                    ok = false;
                                    break;
                                }
                            } else {
                                first_t = Some(ti);
                            }
                        }
                    }
                    ok
                };
                let can_compound = !compound_ids.is_empty() && same_track;
                let selected_compound = selected_pair
                    .filter(|(_, c)| rona_reel::is_compound_clip(c))
                    .map(|(t_idx, c)| (t_idx, c.id));
                ui.add_enabled_ui(can_compound, |ui| {
                    let lbl = if compound_ids.len() > 1 {
                        format!("Gabung ({})", compound_ids.len())
                    } else {
                        "Pre-Comp".to_string()
                    };
                    if crate::components::button::subtle_button(ui, &lbl) {
                        actions.push(ReelCommand::CreateCompoundClip {
                            clip_ids: compound_ids.clone(),
                            name: "Compound Clip".to_string(),
                        });
                    }
                });
                if let Some((et_idx, ecid)) = ui
                    .ctx()
                    .data_mut(|d| d.remove_temp::<(usize, uuid::Uuid)>(egui::Id::unique("rona_enter_compound_req")))
                {
                    ui_state.active_compound_id = Some(ecid);
                    if let Some((_, comp)) = workspace.find_clip(ecid) {
                        if let Some(first) = comp.children.first() {
                            actions.select_clip = Some((et_idx, 0, first.id));
                        }
                    }
                }
                if ui_state.active_compound_id.is_some() {
                    if crate::components::button::subtle_button(ui, "← Keluar Grup") {
                        let parent_id = ui_state.active_compound_id.take();
                        if let Some(pid) = parent_id {
                            if let Some((pt, _)) = workspace.find_clip(pid) {
                                actions.select_clip = Some((pt, 0, pid));
                            }
                        }
                    }
                } else {
                    ui.add_enabled_ui(selected_compound.is_some(), |ui| {
                        if crate::components::button::subtle_button(ui, "Edit Isi") {
                            if let Some((ct_idx, cid)) = selected_compound {
                                ui_state.active_compound_id = Some(cid);
                                if let Some((_, comp)) = workspace.find_clip(cid) {
                                    if let Some(first) = comp.children.first() {
                                        actions.select_clip = Some((ct_idx, 0, first.id));
                                    }
                                }
                            }
                        }
                    });
                }
                ui.add_enabled_ui(selected_compound.is_some(), |ui| {
                    if crate::components::button::subtle_button(ui, "Uraikan") {
                        if let Some((ct_idx, cid)) = selected_compound {
                            if ui_state.active_compound_id == Some(cid) {
                                ui_state.active_compound_id = None;
                            }
                            actions.push(ReelCommand::UngroupCompoundClip {
                                track_idx: ct_idx,
                                clip_id: cid,
                            });
                        }
                    }
                });

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if symbol_button(ui, "+", false, ButtonSize::Small, "Perbesar timeline")
                        .clicked()
                    {
                        ui_state.timeline_px_per_sec =
                            (ui_state.timeline_px_per_sec * 1.25).min(400.0);
                    }
                    let zoom_pct = (ui_state.timeline_px_per_sec / 56.0 * 100.0).round() as u32;
                    if ui
                        .add(
                            egui::Button::new(
                                RichText::new(format!("{}%", zoom_pct))
                                    .monospace()
                                    .size(11.0)
                                    .color(theme::MUTED_FOREGROUND),
                            )
                            .fill(Color32::TRANSPARENT)
                            .stroke(Stroke::NONE)
                            .min_size(Vec2::new(40.0, 22.0)),
                        )
                        .on_hover_text("Reset zoom (100%)")
                        .clicked()
                    {
                        ui_state.timeline_px_per_sec = 56.0;
                    }
                    if symbol_button(ui, "−", false, ButtonSize::Small, "Perkecil timeline")
                        .clicked()
                    {
                        ui_state.timeline_px_per_sec =
                            (ui_state.timeline_px_per_sec / 1.25).max(16.0);
                    }

                    ui.add_space(10.0);
                    ui.label(
                        RichText::new(format!("{} klip", total_clips))
                            .size(11.5)
                            .color(theme::MUTED_FOREGROUND),
                    );
                });
            });
        });

    let sep_rect = ui.available_rect_before_wrap();
    ui.painter().line_segment(
        [sep_rect.left_top(), sep_rect.right_top()],
        Stroke::new(1.0, theme::BORDER),
    );
    ui.spacing_mut().item_spacing.y = 0.0;

    if let Some(active_comp_id) = ui_state.active_compound_id {
        if workspace
            .find_clip(active_comp_id)
            .is_none_or(|(_, c)| !rona_reel::is_compound_clip(c))
        {
            ui_state.active_compound_id = None;
        }
    }

    let avail_w = ui.available_width();
    let avail_lane_w = (avail_w - TRACK_HEADER_W).max(120.0);

    let scroll_x_id = ui.scope_id().with("timeline_scroll_x");
    let mut scroll_x = ui.ctx().data_mut(|d| d.get_temp::<f32>(scroll_x_id).unwrap_or(0.0));
    let mut pending_scroll_x: Option<f32> = None;

    // Zoom dengan cubitan layar (Android/touch) atau scroll mouse hanya saat posisi pointer di mistar waktu
    let ruler_zoom_rect = egui::Rect::from_min_max(
        egui::pos2(sep_rect.min.x + TRACK_HEADER_W, sep_rect.min.y),
        egui::pos2(sep_rect.max.x, sep_rect.min.y + RULER_H),
    );
    let mut zoom_event: Option<(f32, f32)> = None;
    if let Some(mt) = ui.input(|i| i.multi_touch()) {
        if ruler_zoom_rect.contains(mt.center_pos) && (mt.zoom_delta - 1.0).abs() > 0.001 {
            zoom_event = Some((mt.zoom_delta, mt.center_pos.x));
        }
    }
    if zoom_event.is_none() && ui.rect_contains_pointer(ruler_zoom_rect) {
        let z_delta = ui.input(|i| i.zoom_delta());
        if (z_delta - 1.0).abs() > 0.001 {
            let anchor_x = ui
                .ctx()
                .pointer_latest_pos()
                .map(|p| p.x)
                .unwrap_or(ruler_zoom_rect.min.x);
            zoom_event = Some((z_delta, anchor_x));
        } else {
            let wheel_y = ui.input(|i| {
                if !i.modifiers.shift {
                    i.smooth_scroll_delta.y
                } else {
                    0.0
                }
            });
            if wheel_y.abs() > 0.01 {
                let factor = (1.0 + wheel_y * 0.003).clamp(0.75, 1.35);
                let anchor_x = ui
                    .ctx()
                    .pointer_latest_pos()
                    .map(|p| p.x)
                    .unwrap_or(ruler_zoom_rect.min.x);
                zoom_event = Some((factor, anchor_x));
                ui.input_mut(|i| {
                    i.smooth_scroll_delta.y = 0.0;
                });
            }
        }
    }
    if let Some((factor, anchor_x)) = zoom_event {
        let old_zoom = ui_state.timeline_px_per_sec;
        let new_zoom = (old_zoom * factor).clamp(16.0, 400.0);
        if (new_zoom - old_zoom).abs() > 0.01 {
            let rel_x = anchor_x - ruler_zoom_rect.min.x;
            let time_at_anchor = ((rel_x + scroll_x) / old_zoom).max(0.0);
            let new_scroll_x = (time_at_anchor * new_zoom - rel_x).max(0.0);
            ui_state.timeline_px_per_sec = new_zoom;
            scroll_x = new_scroll_x;
            pending_scroll_x = Some(new_scroll_x);
        }
    }

    let zoom = ui_state.timeline_px_per_sec;
    let content_w = ((duration as f32 + 2.0) * zoom).max(avail_lane_w);
    let (major_step, sub_divs) = ruler_step_spec(zoom);
    let minor_step = major_step / sub_divs as f32;
    let show_minor = minor_step * zoom >= 9.0;

    let track_layouts = compute_track_layouts(ui.ctx(), ui_state, workspace);
    ui.ctx()
        .data_mut(|d| d.remove::<(usize, Uuid)>(egui::Id::unique(PRIORITY_CLIP_ID)));

    // 2. Baris Ruler Waktu (pinned di atas)
    let (ruler_row_rect, _) =
        ui.allocate_exact_size(Vec2::new(avail_w, RULER_H), egui::Sense::hover());
    let corner_rect = egui::Rect::from_min_size(
        ruler_row_rect.min,
        Vec2::new(TRACK_HEADER_W, RULER_H),
    );
    let ruler_view_rect = egui::Rect::from_min_max(
        egui::pos2(ruler_row_rect.min.x + TRACK_HEADER_W, ruler_row_rect.min.y),
        ruler_row_rect.max,
    );

    let cp = ui.painter_at(corner_rect);
    cp.rect_filled(corner_rect, CornerRadius::ZERO, theme::SIDEBAR);
    cp.line_segment(
        [corner_rect.right_top(), corner_rect.right_bottom()],
        Stroke::new(1.0, theme::BORDER),
    );
    cp.line_segment(
        [corner_rect.left_bottom(), corner_rect.right_bottom()],
        Stroke::new(1.0, theme::BORDER),
    );

    let rp = ui.painter_at(ruler_view_rect);
    rp.rect_filled(ruler_view_rect, CornerRadius::ZERO, theme::INPUT);
    rp.line_segment(
        [ruler_view_rect.left_bottom(), ruler_view_rect.right_bottom()],
        Stroke::new(1.0, theme::BORDER),
    );

    let max_sec = (content_w / zoom).ceil();
    let total_minor_ticks = (max_sec / minor_step).ceil() as usize;
    for tick_idx in 0..=total_minor_ticks {
        let is_major = tick_idx % sub_divs == 0;
        if !is_major && !show_minor {
            continue;
        }
        let t = tick_idx as f32 * minor_step;
        let x = (ruler_view_rect.min.x + t * zoom - scroll_x).round() + 0.5;
        if x >= ruler_view_rect.min.x - 48.0 && x <= ruler_view_rect.max.x + 48.0 {
            if is_major {
                rp.line_segment(
                    [
                        egui::pos2(x, ruler_view_rect.max.y - 8.0),
                        egui::pos2(x, ruler_view_rect.max.y),
                    ],
                    Stroke::new(1.0, theme::BORDER_HOVER),
                );
                rp.text(
                    egui::pos2(x + 4.0, ruler_view_rect.min.y + 3.0),
                    egui::Align2::LEFT_TOP,
                    format_ruler_time(t, major_step),
                    egui::FontId::proportional(10.5),
                    theme::MUTED_FOREGROUND,
                );
            } else {
                rp.line_segment(
                    [
                        egui::pos2(x, ruler_view_rect.max.y - 4.0),
                        egui::pos2(x, ruler_view_rect.max.y),
                    ],
                    Stroke::new(1.0, theme::BORDER),
                );
            }
        }
    }

    // Playhead di ruler digambar setelah ScrollArea memakai ph_x yang sama persis dengan track.

    let ruler_resp = ui.interact(
        ruler_view_rect,
        ui.scope_id().with("pinned_ruler"),
        egui::Sense::click_and_drag(),
    );
    if ruler_resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::Crosshair);
    }
    if ruler_resp.clicked() || ruler_resp.dragged() {
        if let Some(pos) = ruler_resp.interact_pointer_pos() {
            let seek_t = ((pos.x - ruler_view_rect.min.x + scroll_x) / zoom) as f64;
            actions.seek_to = Some(seek_t.clamp(0.0, duration));
        }
    }

    let mut snap_guide_time: Option<f64> = None;
    let mut track_ph_x: Option<f32> = None;

    // 3. Area 3 Track (Elemen, Video, Audio) dengan lane bersusun untuk Elemen & Audio
    egui::ScrollArea::vertical()
        .id_salt("timeline_vertical_scroll")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing = Vec2::ZERO;

                // Kolom Kiri: Track Headers
                ui.vertical(|ui| {
                    ui.set_width(TRACK_HEADER_W);
                    ui.spacing_mut().item_spacing = Vec2::ZERO;

                    for tl in &track_layouts {
                        let h = tl.total_height();
                        let (h_rect, _) = ui.allocate_exact_size(
                            Vec2::new(TRACK_HEADER_W, h),
                            egui::Sense::hover(),
                        );
                        let hp = ui.painter_at(h_rect);
                        let bg = if !tl.visible {
                            Color32::from_rgb(0x12, 0x12, 0x17)
                        } else {
                            theme::SIDEBAR
                        };
                        hp.rect_filled(h_rect, CornerRadius::ZERO, bg);
                        hp.line_segment(
                            [h_rect.right_top(), h_rect.right_bottom()],
                            Stroke::new(1.0, theme::BORDER),
                        );
                        hp.line_segment(
                            [h_rect.left_bottom(), h_rect.right_bottom()],
                            Stroke::new(1.0, Color32::from_rgb(0x1a, 0x1a, 0x22)),
                        );
                        let label_color = if tl.visible {
                            theme::MUTED_FOREGROUND
                        } else {
                            Color32::from_rgb(0x52, 0x52, 0x5b)
                        };
                        let row_y = h_rect.min.y + (tl.lane_h * 0.5).min(17.0);
                        tl.icon.image(12.0, label_color).paint_at(
                            ui,
                            egui::Rect::from_center_size(
                                egui::pos2(h_rect.min.x + 12.0, row_y),
                                Vec2::splat(12.0),
                            ),
                        );
                        let short_label: String = tl.label.chars().take(8).collect();
                        hp.text(
                            egui::pos2(h_rect.min.x + 22.0, row_y),
                            egui::Align2::LEFT_CENTER,
                            short_label,
                            egui::FontId::proportional(10.5),
                            label_color,
                        );

                        // Tombol kontrol track: Visibilitas (V), Kunci (L), Solo (S), Hapus (×)
                        let btn_w = 15.0_f32;
                        let btn_h = 15.0_f32;
                        let gap = 2.0_f32;
                        let total_tracks = workspace.tracks().len();
                        let can_up = tl.track_idx > 0;
                        let can_down = tl.track_idx + 1 < total_tracks;
                        let btn_w = 13.5_f32;
                        let gap = 1.5_f32;
                        let base_x = h_rect.max.x - 4.0 - (btn_w * 6.0 + gap * 5.0);
                        let base_y = row_y - btn_h * 0.5;
                        let track_btns = [
                            (
                                "↑",
                                false,
                                can_up,
                                "Naikkan Track",
                                Color32::from_rgb(0x94, 0xa3, 0xb8),
                                4u8,
                            ),
                            (
                                "↓",
                                false,
                                can_down,
                                "Turunkan Track",
                                Color32::from_rgb(0x94, 0xa3, 0xb8),
                                5u8,
                            ),
                            (
                                "V",
                                tl.visible,
                                true,
                                if tl.visible {
                                    "Sembunyikan Track"
                                } else {
                                    "Tampilkan Track"
                                },
                                Color32::from_rgb(0x38, 0xbd, 0xf8),
                                0u8,
                            ),
                            (
                                "L",
                                tl.locked,
                                true,
                                if tl.locked {
                                    "Buka Kunci Track"
                                } else {
                                    "Kunci Track"
                                },
                                Color32::from_rgb(0xf5, 0x9e, 0x0b),
                                1u8,
                            ),
                            (
                                "S",
                                tl.solo,
                                true,
                                if tl.solo {
                                    "Matikan Solo Track"
                                } else {
                                    "Solo Track"
                                },
                                Color32::from_rgb(0xa8, 0x55, 0xf7),
                                2u8,
                            ),
                            (
                                "×",
                                false,
                                tl.can_delete,
                                if tl.can_delete {
                                    "Hapus Track"
                                } else {
                                    "Track Video terakhir tidak dapat dihapus"
                                },
                                Color32::from_rgb(0xef, 0x44, 0x44),
                                3u8,
                            ),
                        ];
                        for (bi, (sym, active, enabled, tip, accent, kind_id)) in
                            track_btns.into_iter().enumerate()
                        {
                            let bx = base_x + bi as f32 * (btn_w + gap);
                            let brect = egui::Rect::from_min_size(
                                egui::pos2(bx, base_y),
                                Vec2::new(btn_w, btn_h),
                            );
                            let resp = ui
                                .interact(
                                    brect,
                                    ui.scope_id().with(("tr_hdr_btn", tl.track_idx, kind_id)),
                                    if enabled {
                                        egui::Sense::click()
                                    } else {
                                        egui::Sense::hover()
                                    },
                                )
                                .on_hover_text(tip);
                            let fill = if active {
                                accent.linear_multiply(0.32)
                            } else if enabled && resp.hovered() {
                                Color32::from_rgb(0x27, 0x27, 0x33)
                            } else {
                                Color32::TRANSPARENT
                            };
                            let fg = if !enabled {
                                Color32::from_rgb(0x3f, 0x3f, 0x46)
                            } else if active {
                                accent
                            } else {
                                theme::MUTED_FOREGROUND
                            };
                            hp.rect_filled(brect, CornerRadius::same(3), fill);
                            hp.text(
                                brect.center(),
                                egui::Align2::CENTER_CENTER,
                                sym,
                                egui::FontId::proportional(9.5),
                                fg,
                            );
                            if enabled && resp.clicked() {
                                match kind_id {
                                    0 => actions.push(ReelCommand::ToggleTrackVisible(tl.track_idx)),
                                    1 => actions.push(ReelCommand::ToggleTrackLocked(tl.track_idx)),
                                    2 => actions.push(ReelCommand::ToggleTrackSolo(tl.track_idx)),
                                    3 => actions.push(ReelCommand::RemoveTrack(tl.track_idx)),
                                    4 => actions.push(ReelCommand::MoveTrack { track_idx: tl.track_idx, delta: -1 }),
                                    5 => actions.push(ReelCommand::MoveTrack { track_idx: tl.track_idx, delta: 1 }),
                                    _ => {}
                                }
                            }
                        }
                    }
                });

                // Kolom Kanan: ScrollArea horizontal
                let mut h_scroll = egui::ScrollArea::horizontal()
                    .id_salt("timeline_lanes_scroll")
                    .auto_shrink([false, true]);
                if let Some(sx) = pending_scroll_x {
                    h_scroll = h_scroll.horizontal_scroll_offset(sx);
                }
                let h_scroll_out = h_scroll.show(ui, |ui| {
                        ui.vertical(|ui| {
                            ui.set_min_width(content_w);
                            ui.spacing_mut().item_spacing = Vec2::ZERO;

                            let mut lanes_top = None;
                            let mut lanes_bottom = 0.0_f32;
                            let mut lanes_left = 0.0_f32;

                            for tl in &track_layouts {
                                let h = tl.total_height();
                                let (lane_rect, lane_resp) = ui.allocate_exact_size(
                                    Vec2::new(content_w, h),
                                    egui::Sense::click(),
                                );
                                if lanes_top.is_none() {
                                    lanes_top = Some(lane_rect.min.y);
                                    lanes_left = lane_rect.min.x;
                                }
                                lanes_bottom = lane_rect.max.y;

                                let lp = ui.painter_at(lane_rect);
                                lp.rect_filled(
                                    lane_rect,
                                    CornerRadius::ZERO,
                                    Color32::from_rgb(0x0e, 0x0e, 0x12),
                                );

                                for tick_idx in 1..=total_minor_ticks {
                                    let is_major = tick_idx % sub_divs == 0;
                                    if !is_major && !show_minor {
                                        continue;
                                    }
                                    let gx = (lane_rect.min.x + tick_idx as f32 * minor_step * zoom).round() + 0.5;
                                    let grid_color = if is_major {
                                        Color32::from_rgb(0x1b, 0x1b, 0x24)
                                    } else {
                                        Color32::from_rgb(0x13, 0x13, 0x19)
                                    };
                                    lp.line_segment(
                                        [
                                            egui::pos2(gx, lane_rect.min.y),
                                            egui::pos2(gx, lane_rect.max.y),
                                        ],
                                        Stroke::new(1.0, grid_color),
                                    );
                                }

                                lp.line_segment(
                                    [lane_rect.left_bottom(), lane_rect.right_bottom()],
                                    Stroke::new(1.0, Color32::from_rgb(0x1a, 0x1a, 0x22)),
                                );

                                draw_track_clips(
                                    ui,
                                    &lp,
                                    lane_rect,
                                    tl,
                                    zoom,
                                    scroll_x,
                                    &ui_state.media_items,
                                    &mut ui_state.timeline_clip_lanes,
                                    &mut ui_state.selected_clip_ids,
                                    ui_state.active_compound_id,
                                    &mut ui_state.monitor_gizmo_active,
                                    &mut ui_state.mask_gizmo_active,
                                    workspace,
                                    actions,
                                    &mut snap_guide_time,
                                );

                                if lane_resp.clicked() {
                                    if let Some(pos) = lane_resp.interact_pointer_pos() {
                                        let seek_t = ((pos.x - lane_rect.min.x) / zoom) as f64;
                                        actions.seek_to = Some(seek_t.clamp(0.0, duration));
                                    }
                                }
                            }

                            // Snap guide line tipis (1px) dengan animasi fade-in/out yang halus
                            let last_snap_id = ui.scope_id().with("last_snap_t");
                            if let Some(st) = snap_guide_time {
                                ui.ctx().data_mut(|d| d.insert_temp(last_snap_id, st));
                            }
                            let snap_alpha = ui.ctx().animate_bool_with_time(
                                ui.scope_id().with("snap_guide_alpha"),
                                snap_guide_time.is_some(),
                                0.14,
                            );
                            if snap_alpha > 0.01 {
                                if let Some(top_y) = lanes_top {
                                    let st = snap_guide_time.unwrap_or_else(|| {
                                        ui.ctx()
                                            .data_mut(|d| d.get_temp::<f64>(last_snap_id).unwrap_or(0.0))
                                    });
                                    let sx = lanes_left + st as f32 * zoom;
                                    let color = Color32::from_rgba_unmultiplied(
                                        theme::SPARK_INK.r(),
                                        theme::SPARK_INK.g(),
                                        theme::SPARK_INK.b(),
                                        (210.0 * snap_alpha).round() as u8,
                                    );
                                    ui.painter().line_segment(
                                        [egui::pos2(sx, top_y), egui::pos2(sx, lanes_bottom)],
                                        Stroke::new(1.0, color),
                                    );
                                }
                            }

                            if let Some(top_y) = lanes_top {
                                let ph_x = (lanes_left + workspace.current_time as f32 * zoom).round() + 0.5;
                                track_ph_x = Some(ph_x);
                                ui.painter().line_segment(
                                    [egui::pos2(ph_x, top_y), egui::pos2(ph_x, lanes_bottom)],
                                    Stroke::new(1.5, theme::PRIMARY),
                                );
                            }
                        });
                    });

                let new_sx = h_scroll_out.state.clamped_offset().x;
                if (new_sx - scroll_x).abs() > 0.25 {
                    ui.ctx().request_repaint();
                }
                ui.ctx()
                    .data_mut(|d| d.insert_temp(scroll_x_id, new_sx));
            });
        });

    let ruler_ph_x = track_ph_x
        .unwrap_or_else(|| (ruler_view_rect.min.x + workspace.current_time as f32 * zoom - scroll_x).round() + 0.5);
    if ruler_ph_x >= ruler_view_rect.min.x && ruler_ph_x <= ruler_view_rect.max.x {
        let rp_top = ui.painter_at(ruler_view_rect);
        rp_top.line_segment(
            [
                egui::pos2(ruler_ph_x, ruler_view_rect.min.y),
                egui::pos2(ruler_ph_x, ruler_view_rect.max.y),
            ],
            Stroke::new(1.5, theme::PRIMARY),
        );
        rp_top.circle_filled(
            egui::pos2(ruler_ph_x, ruler_view_rect.min.y + 5.0),
            4.0,
            theme::REEL_INK,
        );
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_track_clips(
    ui: &mut egui::Ui,
    painter: &egui::Painter,
    lane_rect: egui::Rect,
    tl: &TrackLayout,
    zoom: f32,
    scroll_x: f32,
    media_items: &[MediaItemUi],
    timeline_clip_lanes: &mut HashMap<Uuid, usize>,
    selected_clip_ids: &mut Vec<Uuid>,
    active_compound_id: Option<Uuid>,
    monitor_gizmo_active: &mut bool,
    mask_gizmo_active: &mut bool,
    workspace: &ReelWorkspace,
    actions: &mut ReelActions,
    snap_guide_time: &mut Option<f64>,
) {
    let t_idx = tl.track_idx;
    let Some(track) = workspace.track(t_idx) else {
        return;
    };

    let drag_id = egui::Id::unique(ACTIVE_DRAG_ID);
    let mut active_drag = ui.ctx().data_mut(|d| d.get_temp::<ClipDragState>(drag_id));

    let snap_threshold_sec = (10.0 / zoom) as f64;

    // Daftarkan interaksi background SEBELUM klip agar bar klip tetap berada di lapisan paling atas (hit-test)
    let bg_resp = ui.interact(
        lane_rect,
        ui.scope_id().with(("track_bg_blur", tl.track_idx)),
        egui::Sense::click(),
    );
    if bg_resp.clicked() {
        selected_clip_ids.clear();
        actions.deselect_clip = true;
    }

    // Mode Susun Ulang ala CapCut: saat klip Video pada Track 1 di-drag (Move),
    // semua bar video mengecil jadi kotak thumbnail & bergeser halus memberi ruang.
    if tl.is_primary_video {
        if let Some(drag) = active_drag {
            let is_video_drag = drag.track_idx == t_idx
                && matches!(drag.kind, DragKind::Move)
                && track.children.iter().any(|c| {
                    c.id == drag.clip_id
                        && matches!(
                            c.body,
                            rona_core::RonaBody::Video { .. } | rona_core::RonaBody::Image { .. }
                        )
                });
            if is_video_drag {
                let keep_dragging = draw_video_reorder_mode(
                    ui,
                    painter,
                    lane_rect,
                    tl,
                    track,
                    drag,
                    media_items,
                    actions,
                );
                if !keep_dragging {
                    active_drag = None;
                }
                ui.ctx().data_mut(|d| {
                    if let Some(drag) = active_drag {
                        d.insert_temp(drag_id, drag);
                    } else {
                        d.remove::<ClipDragState>(drag_id);
                    }
                });
                return;
            }
        }
    }

    // Highlight lane target saat klip Overlay/Audio digeser vertikal
    if !tl.is_primary_video {
        if let Some(drag) = active_drag {
            if drag.track_idx == t_idx && matches!(drag.kind, DragKind::Move) {
                let target_y = lane_rect.min.y + drag.target_lane as f32 * tl.lane_h;
                let target_band = egui::Rect::from_min_size(
                    egui::pos2(lane_rect.min.x, target_y),
                    Vec2::new(lane_rect.width(), tl.lane_h),
                );
                painter.rect_filled(
                    target_band,
                    CornerRadius::ZERO,
                    Color32::from_rgba_unmultiplied(0x28, 0x28, 0x32, 36),
                );
            }
        }
    }

    let mut draw_order: Vec<usize> = (0..track.children.len()).collect();
    if let Some(drag) = active_drag {
        if drag.track_idx == t_idx {
            if let Some(pos) = draw_order
                .iter()
                .position(|&i| track.children[i].id == drag.clip_id)
            {
                let idx = draw_order.remove(pos);
                draw_order.push(idx);
            }
        }
    }

    // Kumpulkan snap points SEKALI di luar loop klip dan hanya saat ada klip pada track ini yang sedang di-drag
    let snap_points: Vec<f64> = if let Some(drag) = active_drag.filter(|d| d.track_idx == t_idx) {
        let mut pts = vec![0.0_f64, workspace.current_time];
        for t in workspace.tracks() {
            for c in &t.children {
                if c.id != drag.clip_id {
                    pts.push(c.timing.start);
                    pts.push(c.timing.start + rona_reel::clip_duration(c));
                }
            }
        }
        pts
    } else {
        Vec::new()
    };

    for c_idx in draw_order {
        let clip = &track.children[c_idx];
        if tl.is_primary_video && matches!(clip.body, rona_core::RonaBody::Transition { .. }) {
            continue;
        }
        let lane_idx = tl.clip_lanes.get(&clip.id).copied().unwrap_or(0);
        let lane_top = lane_rect.min.y + lane_idx as f32 * tl.lane_h;

        let clip_dur = rona_reel::clip_duration(clip);
        let x0 = lane_rect.min.x + clip.timing.start as f32 * zoom + 1.0;
        let w = (clip_dur as f32 * zoom - 2.0).max(20.0);

        let clip_rect = egui::Rect::from_min_size(
            egui::pos2(x0, lane_top + 4.0),
            Vec2::new(w, tl.lane_h - 8.0),
        );

        let is_selected = workspace.selected_clip_id == Some(clip.id) || selected_clip_ids.contains(&clip.id);
        let is_comp = rona_reel::is_compound_clip(clip);
        let is_isolated_target = active_compound_id == Some(clip.id) && is_comp;
        let is_dimmed_by_isolation = active_compound_id.is_some() && !is_isolated_target;
        let (clip_bg, clip_ink) = if is_comp {
            (
                Color32::from_rgb(0x13, 0x4e, 0x4a),
                Color32::from_rgb(0x5e, 0xea, 0xd4),
            )
        } else if matches!(clip.body, rona_core::RonaBody::ShaderEffect { .. }) {
            (
                Color32::from_rgb(0x16, 0x3b, 0x52),
                Color32::from_rgb(0x7d, 0xd3, 0xfc),
            )
        } else if matches!(clip.body, rona_core::RonaBody::Adjustment) {
            (
                Color32::from_rgb(0x2e, 0x1a, 0x47),
                Color32::from_rgb(0xd8, 0xb4, 0xfe),
            )
        } else if matches!(clip.body, rona_core::RonaBody::Transition { .. }) {
            (theme::RELAY_SURFACE, theme::RELAY_INK)
        } else {
            match tl.kind {
                TrackKind::Text | TrackKind::Adjustment => {
                    if matches!(clip.body, rona_core::RonaBody::Text(_)) {
                        (theme::FORMA_SURFACE, theme::FORMA_INK)
                    } else {
                        (theme::SPARK_SURFACE, theme::SPARK_INK)
                    }
                }
                TrackKind::Audio => (theme::STILL_SURFACE, theme::STILL_INK),
                TrackKind::Video => (theme::REEL_SURFACE, theme::REEL_INK),
            }
        };

        painter.rect_filled(clip_rect, CornerRadius::same(theme::RADIUS_SM), clip_bg);

        let media_info = rona_reel::clip_asset_id(clip)
            .and_then(|id| media_items.iter().find(|m| m.id == id));

        if tl.kind == TrackKind::Video {
            if let Some(tex) = media_info.and_then(|m| m.thumbnail.as_ref()) {
                let tex_size = tex.size_vec2();
                let src_aspect = (tex_size.x / tex_size.y.max(1.0)).max(0.05);
                let tile_w = 48.0_f32;
                let target_aspect = tile_w / clip_rect.height().max(1.0);
                let base_uv = if src_aspect > target_aspect {
                    let uv_w = target_aspect / src_aspect;
                    let x0 = (1.0 - uv_w) * 0.5;
                    egui::Rect::from_min_max(egui::pos2(x0, 0.0), egui::pos2(x0 + uv_w, 1.0))
                } else {
                    let uv_h = src_aspect / target_aspect;
                    let y0 = (1.0 - uv_h) * 0.5;
                    egui::Rect::from_min_max(egui::pos2(0.0, y0), egui::pos2(1.0, y0 + uv_h))
                };

                let mut tx = clip_rect.min.x;
                let cp = ui.painter_at(clip_rect);
                while tx < clip_rect.max.x {
                    let tw = tile_w.min(clip_rect.max.x - tx);
                    let tile_rect = egui::Rect::from_min_size(
                        egui::pos2(tx, clip_rect.min.y),
                        Vec2::new(tw, clip_rect.height()),
                    );
                    let frac = (tw / tile_w).clamp(0.05, 1.0);
                    let uv = egui::Rect::from_min_max(
                        base_uv.min,
                        egui::pos2(
                            base_uv.min.x + base_uv.width() * frac,
                            base_uv.max.y,
                        ),
                    );
                    cp.image(
                        tex.id(),
                        tile_rect,
                        uv,
                        Color32::from_rgba_premultiplied(200, 200, 210, 210),
                    );
                    tx += tile_w;
                }
                cp.rect_filled(
                    clip_rect,
                    CornerRadius::same(theme::RADIUS_SM),
                    Color32::from_black_alpha(110),
                );
            }
        }

        if let Some(info) = media_info {
            if !info.peaks.is_empty() && matches!(tl.kind, TrackKind::Video | TrackKind::Audio) {
                let is_audio_track = tl.kind == TrackKind::Audio;
                let wave_h = if is_audio_track {
                    (clip_rect.height() - 4.0).max(16.0)
                } else {
                    12.0
                };
                let wave_rect = if is_audio_track {
                    egui::Rect::from_center_size(
                        clip_rect.center(),
                        Vec2::new(clip_rect.width(), wave_h),
                    )
                } else {
                    egui::Rect::from_min_max(
                        egui::pos2(clip_rect.min.x, (clip_rect.max.y - wave_h).max(clip_rect.min.y)),
                        clip_rect.max,
                    )
                };
                let muted = rona_reel::clip_muted(clip) || rona_reel::clip_volume(clip) <= 0.01;
                let reversed = rona_reel::clip_reversed(clip);
                let wp = ui.painter_at(wave_rect);
                if !is_audio_track {
                    wp.rect_filled(
                        wave_rect,
                        CornerRadius::ZERO,
                        Color32::from_black_alpha(165),
                    );
                }
                let bar_color = if muted {
                    Color32::from_rgba_unmultiplied(129, 140, 248, 70)
                } else if tl.kind == TrackKind::Audio {
                    theme::STILL_INK
                } else {
                    theme::REEL_INK
                };

                let total_peaks = info.peaks.len();
                let dur = info.duration_secs.max(0.1);
                let in_pt = rona_reel::clip_in_point(clip);
                let spd = rona_reel::clip_speed(clip);
                let vol = if muted { 0.35 } else { rona_reel::clip_volume(clip) };
                let mut x = 0.0_f32;
                while x < wave_rect.width() {
                    let local_t = x as f64 / zoom as f64;
                    let src_t = if reversed {
                        in_pt + (clip_dur - local_t).max(0.0) * spd
                    } else {
                        in_pt + local_t * spd
                    };
                    let norm = (src_t / dur).clamp(0.0, 0.999);
                    let idx = ((norm * total_peaks as f64) as usize).min(total_peaks - 1);
                    let amp = (info.peaks[idx] * vol)
                        .sqrt()
                        .clamp(0.08, 1.0);
                    let bar_h = amp * (wave_h - 2.0);
                    let bx = wave_rect.min.x + x + 0.5;
                    let cy = wave_rect.center().y;
                    wp.line_segment(
                        [egui::pos2(bx, cy - bar_h * 0.5), egui::pos2(bx, cy + bar_h * 0.5)],
                        Stroke::new(1.0, bar_color),
                    );
                    x += 2.0;
                }
            }
        }

        let border = if is_selected {
            Stroke::new(1.5, theme::PRIMARY)
        } else {
            Stroke::new(1.0, clip_ink)
        };
        painter.rect_stroke(
            clip_rect,
            CornerRadius::same(theme::RADIUS_SM),
            border,
            egui::StrokeKind::Inside,
        );

        let handle_w = 7.0_f32.min(clip_rect.width() * 0.22);
        let left_handle = egui::Rect::from_min_size(
            clip_rect.min,
            Vec2::new(handle_w, clip_rect.height()),
        );
        let right_handle = egui::Rect::from_min_size(
            egui::pos2(clip_rect.max.x - handle_w, clip_rect.min.y),
            Vec2::new(handle_w, clip_rect.height()),
        );
        let body_rect = egui::Rect::from_min_max(
            egui::pos2(left_handle.max.x, clip_rect.min.y),
            egui::pos2(right_handle.min.x, clip_rect.max.y),
        );

        // Native child clip colors helper so grouped children render identically to normal clips
        let child_colors = |ch: &rona_core::Rona| -> (Color32, Color32) {
            if matches!(ch.body, rona_core::RonaBody::ShaderEffect { .. }) {
                (Color32::from_rgb(0x16, 0x3b, 0x52), Color32::from_rgb(0x7d, 0xd3, 0xfc))
            } else if matches!(ch.body, rona_core::RonaBody::Adjustment) {
                (Color32::from_rgb(0x2e, 0x1a, 0x47), Color32::from_rgb(0xd8, 0xb4, 0xfe))
            } else {
                match tl.kind {
                    TrackKind::Text | TrackKind::Adjustment => {
                        if matches!(ch.body, rona_core::RonaBody::Text(_)) {
                            (theme::FORMA_SURFACE, theme::FORMA_INK)
                        } else {
                            (theme::SPARK_SURFACE, theme::SPARK_INK)
                        }
                    }
                    TrackKind::Audio => (theme::STILL_SURFACE, theme::STILL_INK),
                    TrackKind::Video => (theme::REEL_SURFACE, theme::REEL_INK),
                }
            }
        };

        // 1-level native child bars inside collapsed Composition wrapper (no custom UI hiding children)
        if is_comp && !is_isolated_target && !clip.children.is_empty() {
            // Subtle translucent group tint over the wrapper
            painter.rect(
                clip_rect,
                CornerRadius::same(theme::RADIUS_SM),
                Color32::from_rgba_unmultiplied(28, 72, 62, 130),
                if is_selected {
                    Stroke::new(1.5, theme::PRIMARY)
                } else {
                    Stroke::new(1.0, Color32::from_rgba_unmultiplied(94, 234, 212, 110))
                },
                egui::StrokeKind::Inside,
            );
            for child in &clip.children {
                let cx0 = clip_rect.min.x + child.timing.start as f32 * zoom + 1.0;
                let cw = (rona_reel::clip_duration(child) as f32 * zoom - 2.0).max(12.0);
                let gx0 = cx0.max(clip_rect.min.x + 2.0);
                let gx1 = (cx0 + cw).min(clip_rect.max.x - 2.0);
                if gx1 <= gx0 + 2.0 {
                    continue;
                }
                let crect = egui::Rect::from_min_max(
                    egui::pos2(gx0, clip_rect.min.y + 2.0),
                    egui::pos2(gx1, clip_rect.max.y - 2.0),
                );
                let (c_bg, c_ink) = child_colors(child);
                painter.rect(
                    crect,
                    CornerRadius::same(theme::RADIUS_SM),
                    c_bg.linear_multiply(0.92),
                    Stroke::new(1.0, c_ink.linear_multiply(0.55)),
                    egui::StrokeKind::Inside,
                );
                if crect.width() > 26.0 {
                    let cp = ui.painter_at(crect.shrink2(Vec2::new(5.0, 0.0)));
                    cp.text(
                        egui::pos2(crect.min.x + 5.0, crect.center().y),
                        egui::Align2::LEFT_CENTER,
                        &child.name,
                        egui::FontId::proportional(10.5),
                        Color32::from_rgba_unmultiplied(235, 240, 240, 215),
                    );
                }
            }
        }

        // Illustrator-style Isolation Mode: dim all other clips in-place and lock interaction
        if is_dimmed_by_isolation {
            painter.rect_filled(
                clip_rect,
                CornerRadius::same(theme::RADIUS_SM),
                Color32::from_rgba_unmultiplied(9, 9, 13, 175),
            );
            continue;
        }

        // Illustrator-style Isolation Mode: render each child natively with FULL move + left/right trim handles!
        if is_isolated_target {
            painter.rect(
                clip_rect.expand(1.5),
                CornerRadius::same(theme::RADIUS_SM),
                Color32::from_rgba_unmultiplied(22, 62, 54, 155),
                Stroke::new(1.5, Color32::from_rgb(0x5e, 0xea, 0xd4)),
                egui::StrokeKind::Outside,
            );
            for (child_idx, child) in clip.children.iter().enumerate() {
                let child_abs_start = clip.timing.start + child.timing.start;
                let child_dur = rona_reel::clip_duration(child);
                let cx0 = lane_rect.min.x + child_abs_start as f32 * zoom + 1.0;
                let cw = (child_dur as f32 * zoom - 2.0).max(20.0);
                let child_rect = egui::Rect::from_min_size(
                    egui::pos2(cx0, clip_rect.min.y + 2.0),
                    Vec2::new(cw, (clip_rect.height() - 4.0).max(12.0)),
                );
                let is_child_sel = workspace.selected_clip_id == Some(child.id);
                let (c_bg, c_ink) = child_colors(child);
                let ch_hw = (child_rect.width() * 0.2).clamp(6.0, 9.0);
                let ch_left = egui::Rect::from_min_size(
                    child_rect.min,
                    Vec2::new(ch_hw, child_rect.height()),
                );
                let ch_right = egui::Rect::from_min_size(
                    egui::pos2(child_rect.max.x - ch_hw, child_rect.min.y),
                    Vec2::new(ch_hw, child_rect.height()),
                );
                let ch_body = egui::Rect::from_min_max(
                    egui::pos2(ch_left.max.x, child_rect.min.y),
                    egui::pos2(ch_right.min.x, child_rect.max.y),
                );
                let ch_l_resp = ui.interact(
                    ch_left,
                    ui.scope_id().with(("comp_ch_tl", clip.id, child.id)),
                    egui::Sense::drag(),
                );
                let ch_r_resp = ui.interact(
                    ch_right,
                    ui.scope_id().with(("comp_ch_tr", clip.id, child.id)),
                    egui::Sense::drag(),
                );
                let ch_b_resp = ui.interact(
                    ch_body,
                    ui.scope_id().with(("comp_ch_bd", clip.id, child.id)),
                    egui::Sense::click_and_drag(),
                );

                painter.rect(
                    child_rect,
                    CornerRadius::same(theme::RADIUS_SM),
                    c_bg,
                    if is_child_sel {
                        Stroke::new(1.5, theme::PRIMARY)
                    } else if ch_b_resp.hovered() {
                        Stroke::new(1.0, c_ink)
                    } else {
                        Stroke::new(1.0, c_ink.linear_multiply(0.65))
                    },
                    egui::StrokeKind::Inside,
                );
                if is_child_sel || ch_l_resp.hovered() || ch_r_resp.hovered() {
                    let pill_col = if is_child_sel { Color32::WHITE } else { c_ink };
                    let p_h = (child_rect.height() * 0.45).max(8.0);
                    painter.rect_filled(
                        egui::Rect::from_center_size(
                            egui::pos2(child_rect.min.x + 3.0, child_rect.center().y),
                            Vec2::new(2.5, p_h),
                        ),
                        CornerRadius::same(1),
                        pill_col,
                    );
                    painter.rect_filled(
                        egui::Rect::from_center_size(
                            egui::pos2(child_rect.max.x - 3.0, child_rect.center().y),
                            Vec2::new(2.5, p_h),
                        ),
                        CornerRadius::same(1),
                        pill_col,
                    );
                }
                if child_rect.width() > 26.0 {
                    let cp = ui.painter_at(child_rect.shrink2(Vec2::new(8.0, 0.0)));
                    cp.text(
                        egui::pos2(child_rect.min.x + 8.0, child_rect.center().y),
                        egui::Align2::LEFT_CENTER,
                        &child.name,
                        egui::FontId::proportional(11.0),
                        Color32::WHITE,
                    );
                }
                if ch_l_resp.hovered() || ch_r_resp.hovered() {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
                } else if ch_b_resp.hovered() {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::Grab);
                }
                if ch_b_resp.clicked() {
                    actions.select_clip = Some((t_idx, child_idx, child.id));
                    actions.seek_to = Some(child_abs_start + 0.05);
                }

                let started = if ch_l_resp.drag_started() {
                    Some(DragKind::TrimLeft)
                } else if ch_r_resp.drag_started() {
                    Some(DragKind::TrimRight)
                } else if ch_b_resp.drag_started() {
                    Some(DragKind::Move)
                } else {
                    None
                };
                if let Some(kind) = started.filter(|_| !tl.locked) {
                    if let Some(pos) = ui.ctx().pointer_interact_pos() {
                        actions.select_clip = Some((t_idx, child_idx, child.id));
                        active_drag = Some(ClipDragState {
                            track_idx: t_idx,
                            clip_id: child.id,
                            kind,
                            start_pointer_x: pos.x,
                            orig_start_time: child_abs_start,
                            orig_duration: child_dur,
                            orig_in_point: rona_reel::clip_in_point(child),
                            speed: rona_reel::clip_speed(child),
                            reorder_anchor_x: 0.0,
                            orig_lane: lane_idx,
                            target_lane: lane_idx,
                        });
                    }
                }
                if let Some(drag) = active_drag {
                    if drag.track_idx == t_idx && drag.clip_id == child.id {
                        if ch_l_resp.dragged() || ch_r_resp.dragged() || ch_b_resp.dragged() {
                            if let Some(pos) = ui.ctx().pointer_interact_pos() {
                                let dt = ((pos.x - drag.start_pointer_x) / zoom) as f64;
                                match drag.kind {
                                    DragKind::Move => {
                                        let new_st = (drag.orig_start_time + dt).max(0.0);
                                        actions.move_clip = Some((t_idx, child.id, new_st));
                                    }
                                    DragKind::TrimLeft => {
                                        let min_dt = -drag.orig_start_time;
                                        let max_dt = drag.orig_duration - 0.2;
                                        let clamped = dt.clamp(min_dt, max_dt);
                                        let ns = (drag.orig_start_time + clamped).max(0.0);
                                        let nd = (drag.orig_duration - clamped).max(0.2);
                                        let ni = (drag.orig_in_point + clamped * drag.speed).max(0.0);
                                        actions.trim_clip = Some((t_idx, child.id, ns, nd, ni));
                                    }
                                    DragKind::TrimRight => {
                                        let nd = (drag.orig_duration + dt).max(0.2);
                                        actions.trim_clip = Some((
                                            t_idx,
                                            child.id,
                                            drag.orig_start_time,
                                            nd,
                                            drag.orig_in_point,
                                        ));
                                    }
                                }
                            }
                        } else if ch_l_resp.drag_stopped()
                            || ch_r_resp.drag_stopped()
                            || ch_b_resp.drag_stopped()
                        {
                            active_drag = None;
                        }
                    }
                }
            }
            continue;
        }

        let left_resp = ui.interact(
            left_handle,
            ui.scope_id().with(("trim_l", t_idx, clip.id)),
            egui::Sense::drag(),
        );
        let right_resp = ui.interact(
            right_handle,
            ui.scope_id().with(("trim_r", t_idx, clip.id)),
            egui::Sense::drag(),
        );
        let body_resp = ui.interact(
            body_rect,
            ui.scope_id().with(("clip_body", t_idx, clip.id)),
            egui::Sense::click_and_drag(),
        );

        // Gambar & daftarkan interaksi keyframe SETELAH body_resp agar diamond di lapisan paling atas (bisa di-drag)
        let mut kf_hovered = false;
        if !clip.anim.keyframes.is_empty() {
            let ky = clip_rect.center().y;
            for (kf_idx, kf) in clip.anim.keyframes.iter().enumerate() {
                let kx = (clip_rect.min.x + (kf.time as f32 * zoom))
                    .clamp(clip_rect.min.x + 5.0, clip_rect.max.x - 5.0);
                let kc = egui::pos2(kx, ky);
                let kf_rect = egui::Rect::from_center_size(kc, Vec2::splat(16.0));
                let kf_resp = ui.interact(
                    kf_rect,
                    ui.scope_id().with(("kf", clip.id, kf_idx)),
                    egui::Sense::click_and_drag(),
                );
                let is_active_kf =
                    (workspace.current_time - (clip.timing.start + kf.time)).abs() <= 0.05;
                let is_hot = kf_resp.hovered() || kf_resp.dragged();
                if is_hot {
                    kf_hovered = true;
                }

                painter.line_segment(
                    [
                        egui::pos2(kx, clip_rect.min.y + 3.0),
                        egui::pos2(kx, clip_rect.max.y - 3.0),
                    ],
                    Stroke::new(
                        1.0,
                        if is_active_kf || is_hot {
                            Color32::from_rgba_unmultiplied(251, 191, 36, 150)
                        } else {
                            Color32::from_white_alpha(80)
                        },
                    ),
                );

                let r = if is_active_kf || is_hot { 7.2 } else { 6.0 };
                let diamond = vec![
                    egui::pos2(kc.x, kc.y - r),
                    egui::pos2(kc.x + r, kc.y),
                    egui::pos2(kc.x, kc.y + r),
                    egui::pos2(kc.x - r, kc.y),
                ];
                painter.add(egui::Shape::convex_polygon(
                    diamond,
                    if is_active_kf || is_hot {
                        Color32::from_rgb(0xfb, 0xbf, 0x24)
                    } else {
                        Color32::WHITE
                    },
                    Stroke::new(1.5, Color32::from_rgb(0x0c, 0x0c, 0x0f)),
                ));

                if kf_resp.dragged() {
                    if let Some(pos) = kf_resp.interact_pointer_pos() {
                        let new_local_t = ((pos.x - clip_rect.min.x) / zoom)
                            .clamp(0.0, clip_dur as f32) as f64;
                        actions.move_keyframe = Some((t_idx, clip.id, kf_idx, new_local_t));
                    }
                } else if kf_resp.clicked() {
                    actions.seek_to = Some(clip.timing.start + kf.time);
                }
            }
        }

        if is_selected || left_resp.hovered() || right_resp.hovered() {
            let grip_color = if is_selected {
                Color32::WHITE
            } else {
                clip_ink
            };
            for h_rect in [left_handle, right_handle] {
                let pill = egui::Rect::from_center_size(
                    h_rect.center(),
                    Vec2::new(2.5, (clip_rect.height() * 0.45).max(8.0)),
                );
                painter.rect_filled(pill, CornerRadius::same(2), grip_color);
            }
        }

        if kf_hovered || left_resp.hovered() || right_resp.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
        } else if body_resp.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::Grab);
        }

        let label_text = if clip_rect.width() > 95.0 {
            format!("{} ({:.1}s)", clip.name, clip_dur)
        } else {
            clip.name.clone()
        };
        let clip_text_rect = clip_rect.shrink2(egui::vec2(8.0, 2.0));
        let display_label = if is_comp {
            format!("[Comp · {}] {}", clip.children.len(), label_text)
        } else {
            label_text.to_string()
        };
        if !(is_comp && !clip.children.is_empty()) {
            let tp = ui.painter_at(clip_text_rect);
            tp.text(
                egui::pos2(clip_text_rect.min.x, clip_text_rect.center().y),
                egui::Align2::LEFT_CENTER,
                display_label,
                egui::FontId::proportional(11.0),
                Color32::WHITE,
            );
        }

        if body_resp.double_clicked() && is_comp {
            ui.ctx().data_mut(|d| {
                d.insert_temp(egui::Id::unique("rona_enter_compound_req"), (t_idx, clip.id));
            });
        }

        if body_resp.clicked() {
            let shift = ui.ctx().input(|i| i.modifiers.shift);
            if shift {
                if let Some(prev) = workspace.selected_clip_id {
                    if !selected_clip_ids.contains(&prev) {
                        selected_clip_ids.push(prev);
                    }
                }
                if let Some(pos) = selected_clip_ids.iter().position(|&id| id == clip.id) {
                    selected_clip_ids.remove(pos);
                } else {
                    selected_clip_ids.push(clip.id);
                }
            } else {
                selected_clip_ids.clear();
                selected_clip_ids.push(clip.id);
            }
            actions.select_clip = Some((t_idx, c_idx, clip.id));
            *monitor_gizmo_active = false;
            *mask_gizmo_active = false;
        }

        let started_kind = if left_resp.drag_started() {
            Some(DragKind::TrimLeft)
        } else if right_resp.drag_started() {
            Some(DragKind::TrimRight)
        } else if body_resp.drag_started() {
            Some(DragKind::Move)
        } else {
            None
        };

        if let Some(kind) = started_kind.filter(|_| !tl.locked) {
            if let Some(pos) = ui.ctx().pointer_interact_pos() {
                actions.select_clip = Some((t_idx, c_idx, clip.id));
                *monitor_gizmo_active = false;
                *mask_gizmo_active = false;
                let reorder_anchor_x = if tl.is_primary_video
                    && matches!(kind, DragKind::Move)
                    && matches!(
                        clip.body,
                        rona_core::RonaBody::Video { .. } | rona_core::RonaBody::Image { .. }
                    )
                {
                    lane_rect.min.x + scroll_x + 8.0
                } else {
                    0.0
                };
                active_drag = Some(ClipDragState {
                    track_idx: t_idx,
                    clip_id: clip.id,
                    kind,
                    start_pointer_x: pos.x,
                    orig_start_time: clip.timing.start,
                    orig_duration: clip_dur,
                    orig_in_point: rona_reel::clip_in_point(clip),
                    speed: rona_reel::clip_speed(clip),
                    reorder_anchor_x,
                    orig_lane: lane_idx,
                    target_lane: lane_idx,
                });
            }
        }

        let mut hit_left_limit = false;
        let mut hit_right_limit = false;

        if let Some(drag) = active_drag {
            if drag.track_idx == t_idx && drag.clip_id == clip.id {
                let is_dragging =
                    left_resp.dragged() || right_resp.dragged() || body_resp.dragged();
                if is_dragging {
                    if let Some(pos) = ui.ctx().pointer_interact_pos() {
                        let dt = ((pos.x - drag.start_pointer_x) / zoom) as f64;
                        let fixed_source_dur = media_info.and_then(|m| {
                            if m.kind != rona_core::AssetKind::Image {
                                Some(m.duration_secs.max(0.2))
                            } else {
                                None
                            }
                        });

                        match drag.kind {
                            DragKind::Move => {
                                let raw_start = (drag.orig_start_time + dt).max(0.0);
                                let (snapped, guide) = snap_time(
                                    raw_start,
                                    drag.orig_duration,
                                    &snap_points,
                                    snap_threshold_sec,
                                );
                                *snap_guide_time = guide;
                                actions.move_clip = Some((t_idx, clip.id, snapped));

                                if !tl.is_primary_video {
                                    let other_max_lane = tl
                                        .clip_lanes
                                        .iter()
                                        .filter(|(&id, _)| id != clip.id)
                                        .map(|(_, &l)| l)
                                        .max();
                                    let max_allowed_lane = other_max_lane.map_or(0, |m| m + 1);
                                    let rel_y = pos.y - lane_rect.min.y;
                                    let target_lane = ((rel_y / tl.lane_h).floor().max(0.0) as usize)
                                        .min(max_allowed_lane);
                                    if target_lane != drag.target_lane {
                                        let mut updated = drag;
                                        updated.target_lane = target_lane;
                                        active_drag = Some(updated);
                                    }
                                }
                            }
                            DragKind::TrimLeft => {
                                let min_dt_by_start = -drag.orig_start_time;
                                let min_dt_by_in = -(drag.orig_in_point / drag.speed.max(0.05));
                                let min_dt = min_dt_by_start.max(min_dt_by_in);
                                let max_dt = drag.orig_duration - 0.2;

                                let raw_start = drag.orig_start_time + dt.clamp(min_dt, max_dt);
                                let (snapped_start, guide) =
                                    snap_edge(raw_start, &snap_points, snap_threshold_sec);
                                let clamped_dt =
                                    (snapped_start - drag.orig_start_time).clamp(min_dt, max_dt);
                                if guide.is_some() && (drag.orig_start_time + clamped_dt - snapped_start).abs() < 1e-4 {
                                    *snap_guide_time = guide;
                                }
                                if dt <= min_dt_by_in + 0.001 && fixed_source_dur.is_some() {
                                    hit_left_limit = true;
                                }
                                let new_start = drag.orig_start_time + clamped_dt;
                                let new_dur = drag.orig_duration - clamped_dt;
                                let new_in =
                                    (drag.orig_in_point + clamped_dt * drag.speed).max(0.0);
                                actions.trim_clip =
                                    Some((t_idx, clip.id, new_start, new_dur, new_in));
                            }
                            DragKind::TrimRight => {
                                let max_dur = fixed_source_dur
                                    .map(|src_d| {
                                        ((src_d - drag.orig_in_point).max(0.2))
                                            / drag.speed.max(0.05)
                                    })
                                    .unwrap_or(f64::MAX);
                                let raw_end = drag.orig_start_time + (drag.orig_duration + dt).max(0.2);
                                let (snapped_end, guide) =
                                    snap_edge(raw_end, &snap_points, snap_threshold_sec);
                                let raw_dur = snapped_end - drag.orig_start_time;
                                if guide.is_some() && raw_dur >= 0.2 && raw_dur <= max_dur {
                                    *snap_guide_time = guide;
                                }
                                if (drag.orig_duration + dt) >= max_dur - 0.001
                                    && fixed_source_dur.is_some()
                                {
                                    hit_right_limit = true;
                                }
                                let new_dur = raw_dur.clamp(0.2, max_dur);
                                actions.trim_clip = Some((
                                    t_idx,
                                    clip.id,
                                    drag.orig_start_time,
                                    new_dur,
                                    drag.orig_in_point,
                                ));
                            }
                        }
                    }
                } else if left_resp.drag_stopped()
                    || right_resp.drag_stopped()
                    || body_resp.drag_stopped()
                {
                    if !tl.is_primary_video && matches!(drag.kind, DragKind::Move) {
                        let lane_delta = drag.target_lane as isize - drag.orig_lane as isize;
                        timeline_clip_lanes.insert(clip.id, drag.target_lane);
                        if lane_delta != 0 && selected_clip_ids.len() > 1 && selected_clip_ids.contains(&clip.id) {
                            for &sid in selected_clip_ids.iter() {
                                if sid != clip.id && track.children.iter().any(|c| c.id == sid) {
                                    let cur_l = timeline_clip_lanes.get(&sid).copied().unwrap_or(0) as isize;
                                    timeline_clip_lanes.insert(sid, (cur_l + lane_delta).max(0) as usize);
                                }
                            }
                        }
                        ui.ctx().data_mut(|d| {
                            d.insert_temp(egui::Id::unique(PRIORITY_CLIP_ID), (t_idx, clip.id));
                        });
                    }
                    active_drag = None;
                }
            }
        }

        if hit_left_limit {
            painter.line_segment(
                [clip_rect.left_top(), clip_rect.left_bottom()],
                Stroke::new(2.0, theme::RELAY_INK),
            );
        }
        if hit_right_limit {
            painter.line_segment(
                [clip_rect.right_top(), clip_rect.right_bottom()],
                Stroke::new(2.0, theme::RELAY_INK),
            );
        }
    }

    // Tombol batas transisi `[|]` di setiap sambungan antar klip pada Track Video (Track 1)
    if tl.is_primary_video {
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

        for pair in videos.windows(2) {
            let clip_a = pair[0];
            let clip_b = pair[1];
            let cut_time = clip_a.timing.start + rona_reel::clip_duration(clip_a);
            if (clip_b.timing.start - cut_time).abs() > 0.1 {
                continue;
            }
            let cx = lane_rect.min.x + cut_time as f32 * zoom;
            let cy = lane_rect.center().y;
            let btn_rect = egui::Rect::from_center_size(egui::pos2(cx, cy), Vec2::splat(20.0));
            let btn_resp = ui.interact(
                btn_rect,
                ui.scope_id().with(("tr_seam", clip_a.id, clip_b.id)),
                egui::Sense::click(),
            );
            let existing_tr = track.children.iter().find(|c| {
                if let rona_core::RonaBody::Transition {
                    target_a,
                    target_b,
                    ..
                } = &c.body
                {
                    let same_pair = *target_a == Some(clip_a.id) && *target_b == Some(clip_b.id);
                    let same_seam =
                        (c.timing.start + rona_reel::clip_duration(c) * 0.5 - cut_time).abs()
                            < 0.08;
                    same_pair || same_seam
                } else {
                    false
                }
            });
            let is_assigned = existing_tr.is_some();
            let is_selected_tr =
                existing_tr.is_some_and(|t| workspace.selected_clip_id == Some(t.id));

            painter.rect_filled(
                btn_rect.translate(Vec2::new(0.0, 1.0)),
                CornerRadius::same(5),
                Color32::from_black_alpha(110),
            );
            let fill = if btn_resp.hovered() {
                Color32::from_rgb(0xf4, 0xf4, 0xf5)
            } else {
                Color32::WHITE
            };
            painter.rect_filled(btn_rect, CornerRadius::same(5), fill);
            if is_selected_tr {
                painter.rect_stroke(
                    btn_rect.expand(1.0),
                    CornerRadius::same(6),
                    Stroke::new(1.5, theme::PRIMARY),
                    egui::StrokeKind::Outside,
                );
            }
            let icon = if is_assigned {
                Icon::TransitionFade
            } else {
                Icon::Transition
            };
            icon.image(13.0, Color32::from_rgb(0x18, 0x18, 0x1b))
                .paint_at(
                    ui,
                    egui::Rect::from_center_size(egui::pos2(cx, cy), Vec2::splat(13.0)),
                );
            if btn_resp.hovered() {
                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            }
            if btn_resp
                .on_hover_text(if is_assigned {
                    "Ubah transisi antar klip"
                } else {
                    "Tambah transisi antar klip"
                })
                .clicked()
            {
                actions.open_transition_boundary = Some((
                    clip_a.id,
                    clip_b.id,
                    cut_time,
                    existing_tr.map(|t| t.id),
                ));
            }
        }
    }

    ui.ctx().data_mut(|d| {
        if let Some(drag) = active_drag {
            d.insert_temp(drag_id, drag);
        } else {
            d.remove::<ClipDragState>(drag_id);
        }
    });
}

fn snap_edge(raw_t: f64, snap_points: &[f64], threshold: f64) -> (f64, Option<f64>) {
    for &pt in snap_points {
        if (raw_t - pt).abs() <= threshold {
            return (pt.max(0.0), Some(pt));
        }
    }
    (raw_t, None)
}

fn snap_time(
    raw_start: f64,
    clip_dur: f64,
    snap_points: &[f64],
    threshold: f64,
) -> (f64, Option<f64>) {
    let raw_end = raw_start + clip_dur;
    for &pt in snap_points {
        if (raw_start - pt).abs() <= threshold {
            return (pt.max(0.0), Some(pt));
        }
        if (raw_end - pt).abs() <= threshold {
            return ((pt - clip_dur).max(0.0), Some(pt));
        }
    }
    (raw_start, None)
}

#[allow(clippy::too_many_arguments)]
fn draw_video_reorder_mode(
    ui: &mut egui::Ui,
    painter: &egui::Painter,
    lane_rect: egui::Rect,
    tl: &TrackLayout,
    track: &rona_core::Rona,
    drag: ClipDragState,
    media_items: &[MediaItemUi],
    actions: &mut ReelActions,
) -> bool {
    let mut videos: Vec<&rona_core::Rona> = track
        .children
        .iter()
        .filter(|c| {
            matches!(
                c.body,
                rona_core::RonaBody::Video { .. } | rona_core::RonaBody::Image { .. }
            )
        })
        .collect();
    videos.sort_by(|a, b| a.timing.start.total_cmp(&b.timing.start));

    let Some(dragged_clip) = videos.iter().copied().find(|c| c.id == drag.clip_id) else {
        return false;
    };

    let card_size = (tl.lane_h - 6.0).max(36.0);
    let gap = 6.0_f32;
    let step = card_size + gap;
    let anchor_x = drag.reorder_anchor_x;
    let center_y = lane_rect.center().y;

    let pointer_x = ui
        .ctx()
        .pointer_interact_pos()
        .map(|p| p.x)
        .unwrap_or(drag.start_pointer_x);

    let max_slot = videos.len().saturating_sub(1);
    let target_idx = ((pointer_x - (anchor_x + card_size * 0.5)) / step)
        .round()
        .clamp(0.0, max_slot as f32) as usize;

    // 1. Slot kosong penanda tujuan perpindahan
    let slot_x = anchor_x + target_idx as f32 * step;
    let slot_rect = egui::Rect::from_center_size(
        egui::pos2(slot_x + card_size * 0.5, center_y),
        Vec2::splat(card_size),
    );
    painter.rect_filled(
        slot_rect,
        CornerRadius::same(6),
        Color32::from_rgba_unmultiplied(
            theme::REEL_SURFACE.r(),
            theme::REEL_SURFACE.g(),
            theme::REEL_SURFACE.b(),
            65,
        ),
    );
    draw_dashed_rounded_rect(
        painter,
        slot_rect.shrink(0.75),
        6.0,
        Stroke::new(1.5, theme::PRIMARY),
        5.0,
        4.0,
    );

    // 2. Kartu video lainnya bergeser halus memberi ruang di posisi target
    let mut other_idx = 0usize;
    for clip in &videos {
        if clip.id == drag.clip_id {
            continue;
        }
        let slot = if other_idx < target_idx {
            other_idx
        } else {
            other_idx + 1
        };
        other_idx += 1;

        let target_x = anchor_x + slot as f32 * step;
        let anim_x =
            ui.ctx()
                .animate_value_with_time(ui.scope_id().with(("reorder_x", clip.id)), target_x, 0.14);
        let card_rect = egui::Rect::from_center_size(
            egui::pos2(anim_x + card_size * 0.5, center_y),
            Vec2::splat(card_size),
        );
        draw_compact_video_card(ui, painter, card_rect, clip, media_items, false);
    }

    // 3. Kartu yang sedang di-drag mengambang di lapisan atas mengikuti pointer
    let lift_size = card_size * 1.10;
    let drag_cx = pointer_x.clamp(
        lane_rect.min.x + lift_size * 0.5,
        lane_rect.max.x - lift_size * 0.5,
    );
    let drag_rect =
        egui::Rect::from_center_size(egui::pos2(drag_cx, center_y - 4.0), Vec2::splat(lift_size));

    let drag_resp = ui.interact(
        drag_rect,
        ui.scope_id().with(("clip_body", 1usize, drag.clip_id)),
        egui::Sense::click_and_drag(),
    );

    let fg_painter = ui.ctx().layer_painter(egui::LayerId::new(
        egui::Order::Foreground,
        ui.scope_id().with("video_drag_ghost"),
    ));
    fg_painter.rect_filled(
        drag_rect.translate(Vec2::new(0.0, 4.0)),
        CornerRadius::same(7),
        Color32::from_black_alpha(130),
    );
    draw_compact_video_card(ui, &fg_painter, drag_rect, dragged_clip, media_items, true);
    ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);

    let still_down = ui.input(|i| i.pointer.primary_down());
    if drag_resp.drag_stopped() || !still_down {
        actions.reorder_video_clip = Some((drag.clip_id, target_idx));
        return false;
    }
    true
}

fn draw_compact_video_card(
    ui: &egui::Ui,
    painter: &egui::Painter,
    rect: egui::Rect,
    clip: &rona_core::Rona,
    media_items: &[MediaItemUi],
    is_dragged: bool,
) {
    let radius = CornerRadius::same(6);
    painter.rect_filled(rect, radius, theme::REEL_SURFACE);

    let media_info = rona_reel::clip_asset_id(clip)
        .and_then(|id| media_items.iter().find(|m| m.id == id));

    if let Some(tex) = media_info.and_then(|m| m.thumbnail.as_ref()) {
        let tex_size = tex.size_vec2();
        let src_aspect = (tex_size.x / tex_size.y.max(1.0)).max(0.05);
        let uv = if src_aspect > 1.0 {
            let uv_w = 1.0 / src_aspect;
            let x0 = (1.0 - uv_w) * 0.5;
            egui::Rect::from_min_max(egui::pos2(x0, 0.0), egui::pos2(x0 + uv_w, 1.0))
        } else {
            let uv_h = src_aspect;
            let y0 = (1.0 - uv_h) * 0.5;
            egui::Rect::from_min_max(egui::pos2(0.0, y0), egui::pos2(1.0, y0 + uv_h))
        };
        let cp = painter.with_clip_rect(rect.shrink(1.0));
        cp.image(tex.id(), rect.shrink(1.0), uv, Color32::WHITE);
    } else {
        Icon::Film.image(16.0, theme::REEL_INK).paint_at(
            ui,
            egui::Rect::from_center_size(rect.center(), Vec2::splat(16.0)),
        );
    }

    let badge_h = 13.0_f32;
    let badge_rect = egui::Rect::from_min_max(
        egui::pos2(rect.min.x + 1.0, rect.max.y - badge_h - 1.0),
        egui::pos2(rect.max.x - 1.0, rect.max.y - 1.0),
    );
    painter.rect_filled(
        badge_rect,
        CornerRadius {
            nw: 0,
            ne: 0,
            sw: 5,
            se: 5,
        },
        Color32::from_black_alpha(165),
    );
    painter.text(
        badge_rect.center(),
        egui::Align2::CENTER_CENTER,
        format!("{:.1}s", rona_reel::clip_duration(clip)),
        egui::FontId::proportional(9.5),
        Color32::WHITE,
    );

    let border = if is_dragged {
        Stroke::new(2.0, theme::PRIMARY)
    } else {
        Stroke::new(1.0, theme::REEL_INK)
    };
    painter.rect_stroke(rect, radius, border, egui::StrokeKind::Inside);
}

fn draw_dashed_rounded_rect(
    painter: &egui::Painter,
    rect: egui::Rect,
    radius: f32,
    stroke: Stroke,
    dash_len: f32,
    gap_len: f32,
) {
    let r = radius.min(rect.width() * 0.5).min(rect.height() * 0.5);
    let corners = [
        (
            egui::pos2(rect.max.x - r, rect.min.y + r),
            -std::f32::consts::FRAC_PI_2,
            0.0,
        ),
        (
            egui::pos2(rect.max.x - r, rect.max.y - r),
            0.0,
            std::f32::consts::FRAC_PI_2,
        ),
        (
            egui::pos2(rect.min.x + r, rect.max.y - r),
            std::f32::consts::FRAC_PI_2,
            std::f32::consts::PI,
        ),
        (
            egui::pos2(rect.min.x + r, rect.min.y + r),
            std::f32::consts::PI,
            std::f32::consts::PI * 1.5,
        ),
    ];
    let steps = 4usize;
    let mut pts = Vec::with_capacity(corners.len() * (steps + 1) + 1);
    for (center, a0, a1) in corners {
        for s in 0..=steps {
            let a = a0 + (a1 - a0) * (s as f32 / steps as f32);
            pts.push(egui::pos2(center.x + r * a.cos(), center.y + r * a.sin()));
        }
    }
    if let Some(&first) = pts.first() {
        pts.push(first);
    }
    painter.extend(egui::Shape::dashed_line(&pts, stroke, dash_len, gap_len));
}

fn ruler_step_spec(zoom: f32) -> (f32, usize) {
    const CANDIDATES: &[(f32, usize)] = &[
        (0.1, 5),
        (0.2, 4),
        (0.5, 5),
        (1.0, 5),
        (2.0, 4),
        (5.0, 5),
        (10.0, 5),
        (15.0, 3),
        (30.0, 6),
        (60.0, 6),
    ];
    for &(major, divs) in CANDIDATES {
        if major * zoom >= 56.0 {
            return (major, divs);
        }
    }
    (60.0, 6)
}

fn format_ruler_time(t: f32, major_step: f32) -> String {
    if major_step < 1.0 {
        format!("{:.1}s", t)
    } else if t >= 60.0 {
        let mins = (t / 60.0).floor() as u32;
        let secs = (t % 60.0).round() as u32;
        format!("{}:{:02}", mins, secs)
    } else {
        format!("{:.0}s", t)
    }
}
